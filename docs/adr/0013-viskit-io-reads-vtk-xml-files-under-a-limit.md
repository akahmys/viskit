# ADR-0013: `viskit-io` reads VTK's XML files under a limit the caller sets

- **Status**: Amended
- **Date**: 2026-11-07

## Context

Stage 1 (ROADMAP.md §2) asked for `.vtu`, `.vtp` and `.vti` to be read, then `.vtm`, in
the `ascii`, `binary` and `appended` encodings, with `UInt32` or `UInt64` headers,
compressed or not, under a limit (ARCHITECTURE.md §8). Nothing in `viskit-io` read a file,
and `UNTRUSTED_INPUT` (`scripts/audit/project.py`) listed no module.

Measured on 2026-11-07, with VTK 9.7.2's Python and crates.io:

- VTK 9.7.2's XML writers wrote `version="0.1"` with `UInt32` headers and `version="1.0"`
  with `UInt64` headers, for `.vtu`, `.vtp` and `.vti` alike, with 32-bit and 64-bit ids.
- They wrote a file compressed by `vtkLZMADataCompressor` as well as by zlib and LZ4.
- An image of extent `2 5 -1 1 0 0` and a direction other than the identity was written
  with `WholeExtent="2 5 -1 1 0 0"`, its `Origin` left the position of index 0, not of the
  extent's first point, and `Direction="0 -1 0 1 0 0 0 0 1"`. `ImageData` holds its
  dimensions, origin and spacing, and neither an extent nor a direction (ARCHITECTURE.md
  §5.4).
- Appended data encoded `raw` is binary between the `_` that opens it and the closing
  `</AppendedData>`, so no XML parser takes a whole file.
- `roxmltree` 0.21.2 (MIT OR Apache-2.0, released 2026-10-24) builds a read-only tree,
  and offers `nodes_limit` (its documentation on docs.rs); its 0.21.1 source starts
  `#![forbid(unsafe_code)]` (`lib.rs:17`). `quick-xml` 0.42.0 (MIT) reads events, also
  `#![forbid(unsafe_code)]` (`lib.rs:47`). Both depend on `memchr` 2, whose 2.8.3 source
  has 340 lines naming `unsafe`; no dependency of the workspace had taken an `unsafe`
  path before (ROADMAP.md §1, stage 0's closing checks).
- `base64` 0.23.1 (MIT OR Apache-2.0) has no dependency, and is
  `#![forbid(unsafe_code)]` unless its feature `simd-unsafe` is on (`lib.rs:284`).
- `lzma-rs` 0.3.0 (MIT), last released 2023-01-04, was not measured against what VTK
  writes.
- `libfuzzer-sys` 0.4.13 is licensed `(MIT OR Apache-2.0) AND NCSA` and builds libFuzzer,
  which is C++.
- The memory `roxmltree` 0.21.2 allocated while parsing, at its peak, was measured by a
  counting allocator over 795 documents of empty elements, elements with an attribute,
  one element of up to 20 000 attributes, text and nesting, each repeated 1 to 400 000
  times, and over comments, entities and namespaces: never more than 2048 bytes plus
  29.32 for each byte of text, the most per byte, about 1.8 KB, on a document of a few
  bytes, and at most 26.74 per byte on those of 10 000 bytes or more.

The owner chose each point below, when asked on 2026-11-07.

## Decision

- **The parser** is `roxmltree`, given the XML text with any appended data cut out: the
  bytes from the `_` after `<AppendedData encoding="raw">` to the last `</AppendedData>`
  are held apart and read by offset, and the rest is parsed as one document. A DTD is
  refused, as `roxmltree` does by default.
- **Base64** is decoded by `base64`, without `simd-unsafe`.
- **The reading modules** are one directory, `crates/viskit-io/src/read/`, listed in
  `UNTRUSTED_INPUT` in the commit that creates it (CODING.md Rule 3, TESTING.md T6). Each
  public reader has a fuzz target in `fuzz/`, which depends on `libfuzzer-sys`, outside
  the workspace and so outside `deny.toml` and CODING.md Rule 12.
- **The limit.** A reader takes `ReadOptions`, made by `ReadOptions::new(limit)`, a
  number of bytes, with no default. Every buffer a reader makes from the file, the input
  it reads, the XML tree, each block decoded or decompressed and each array's values, is
  counted against the limit before it is made, from the sizes the file declares, the tree
  as 4096 bytes plus 32 for each byte of its text, above every peak measured; that bound
  is measured, not proven, and the fuzzer's memory limit (TESTING.md §3) watches it. A
  read whose count would pass the limit stops with an error naming what it needed and the
  limit.
- **What is read**: the versions VTK 9.7.2 writes, `0.1` and `1.0`; `LittleEndian` and
  `BigEndian`; `UInt32` and `UInt64` headers; no compressor, zlib and LZ4; `Int32` and
  `Int64` connectivity and offsets, held as `i64` (ADR-0004). Each other value is refused
  by an error naming it (CODING.md Rule 21, TESTING.md V6), LZMA among them until a use
  asks for it.
- **An image** whose extent does not start at 0 on every axis, whose piece's extent is
  not the whole extent, or whose direction is not the identity, is refused by an error
  naming it, since `ImageData` holds none of them. A `.vti` without `Direction` is read as
  the identity. Holding an extent or a direction is a change to `ImageData`, made when a
  use asks for it.

## Consequences

- `memchr`'s `unsafe` is the workspace's first `unsafe` path in a dependency, so tests
  named `miri_*` read a small file of each kind under Miri (TESTING.md T7), from the first
  reader, and a stage's closing checks may list their run.
- A caller states how much a file may make it allocate; a hostile header or a compressed
  piece that would pass it fails before the allocation.
- A file VTK reads that viskit refuses, an LZMA one, a shifted or rotated image, a version
  2 file, is refused whole, never read in part.
- The reader's internals, the XML tree included, stay private (ADR-0008).

## Amendment (2026-11-11)

Measured on 2026-11-10 and 2026-11-11 with `peak_alloc` 0.3.0, a counting allocator, on
`roxmltree` 0.21.2: the tree's count did not hold every peak. Elements nested in one
another took about 36 bytes for each byte of text, and nested and left open about 80;
namespace declarations at every depth took more with each level, a text of 114 KB nested
5000 deep allocating 59 MB, and one of 225 KB 20 000 deep still parsing after 500 s; and
one element of 80 000 attributes, 790 KB, took 8.4 s to parse, the time growing with the
square of their number. Each was in SECURITY.md's scope: a file under any limit could make
a reader spend memory or time out of all proportion to it. The files VTK 9.7.2 wrote nest
at most 7 deep, and declare no namespace; a `.vtm` nests as deep as its tree.

With namespaces refused, at most 64 elements nested and 64 attributes to an element, the
peak over every kind of document measured, from a few bytes to about a megabyte, was at
most 30.85 bytes for each byte of text beyond 4096, flat elements the most, and at most
10 184 bytes beside 32 for each, 64 elements nested and left open the most.

The owner chose, when asked on 2026-11-11, to fix it in private, the repository made
private while the fix is made (SECURITY.md), and:

- Before parsing, a reader walks the text and refuses, by `Error::Xml` naming it, a start
  tag holding `xmlns` outside its attributes' values, which declares a namespace;
  elements nested more than 64 deep, the root counted; and an element of more than 64
  attributes, counted by the `=` outside their values. Comments, CDATA sections,
  processing instructions and declarations are skipped; at one left open the walk stops,
  the parser refusing it.
- The tree is counted as 16384 bytes plus 32 for each byte of its text.
- A test, alone in its binary with `peak_alloc` as its allocator, a dev-dependency of
  `viskit-io` the owner approved, measures the peak `roxmltree` reaches on every kind of
  document above and every golden file, and fails if one passes the count, so that a
  version of `roxmltree` that takes more fails the gate.

## Amendment (2026-12-06)

A review of 0.6.0 found four files the readers took that docs/formats.md refused, each
measured on 2026-12-05. Each was then refused, and docs/formats.md §7 and §8 list them:

1. **Inline base64 shorter than it declared.** A `FieldData` array declaring four tuples,
   its base64 two bytes short by padding, was read as three values. The decoded bytes of an
   uncompressed base64 block had to be its header and exactly the bytes it declared;
   otherwise `Error::Values`.
2. **A point or cell array whose `NumberOfTuples` disagreed with the piece.** With no other
   array, a `Piece` of 7 points read 8. An array whose count of tuples the piece set (the
   points, the cell arrays, point and cell data) was refused when it carried a
   `NumberOfTuples` that differed, by `Error::Invalid`; `FieldData` still took its count
   from `NumberOfTuples`. VTK 9.7.2 writes `NumberOfTuples` on such arrays, equal to the
   piece's, and every golden file was still read.
3. **A cell array of more than one component.** A `.vtp` whose offsets had two components
   read four polygons where `NumberOfPolys` said two. `connectivity`, `offsets` and `types`
   had to have one component; otherwise `Error::Invalid`.
4. **A `.vtm` reaching outside its directory through a symbolic link.** A link inside the
   directory to a directory outside let `link/secret.vtu` be read. Before a dataset's file
   was opened, both its path and the `.vtm` file's directory were made canonical, and a
   file not inside the directory was refused; a link that stayed inside was followed. The
   owner chose this on 2026-12-05 over refusing every link.

The bytes a reader allocated beyond its limit, 1.12 times the limit on an appended raw
file of `Int32` cells as measured on 2026-12-05 and 1.48 times on one of 100,000 triangles
on 2026-12-06, came from the `Int32` indices widened to `i64` and the cell types converted,
neither counted; both were then counted before they were made, and an uncompressed base64
block's header was dropped in place rather than its values copied. The limit's promise was
unchanged; `a_read_allocates_no_more_than_its_least_limit` holds every golden file and two
made files to it. The owner accepted this amendment on 2026-12-06.
