# ADR-0013: `viskit-io` reads VTK's XML files under a limit the caller sets

- **Status**: Accepted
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
