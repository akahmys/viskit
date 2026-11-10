# Changelog

Each version, newest first, with the stages it closed and every change that breaks a user
(TESTING.md V2, V3). A change to the VTK versions a writer writes or a reader accepts is
recorded here (V6).

## 0.3.0 (2026-11-10)

Closes stage 2, brodo's grids (ROADMAP.md §2). Nothing breaks a user. The minimum Rust
version stays 1.98 (ADR-0005).

- `viskit-brodo`, a new crate on brodo 1.2: `to_multiblock` converts a frozen brodo grid,
  read without thawing, to a `MultiBlock` of `ImageData` leaves and tiles in index space,
  its values one array of cell data; `Blocks` gathers several fields on one topology into
  the same blocks, an array each (ARCHITECTURE.md §10, ADR-0018).

## 0.2.0 (2026-11-08)

Closes stage 1, the data model and VTK files (ROADMAP.md §2), `.pvd` held for a use and an
oracle. The minimum Rust version stays 1.98 (ADR-0005).

- `viskit-io`: `read_vtu`, `read_vtp` and `read_vti` read VTK's XML files in every
  encoding, header width, byte order and compression docs/formats.md §7 lists, under the
  limit `ReadOptions` sets (ADR-0013); VTK 9.7.2's versions 0.1 and 1.0 are accepted.
  `read_vtm` reads a `.vtm` and the datasets' files it names, within its directory
  (docs/formats.md §8).
- Breaking: `viskit_io::Error` has new variants for what a reader refuses (`Limit`,
  `NotUtf8`, `Xml`, `Unsupported`, `Missing`, `Invalid`, `Values`, `Dataset`), so a
  `match` over it that names every variant no longer compiles; `Error::Io` now names
  reading as well as writing.

## 0.1.0 (2026-11-07)

Closes stage 0, the map and the rules (ROADMAP.md §2), and holds what stage 1 has built
so far. The first release: nothing in it breaks a user, there being none before it. The
minimum Rust version is 1.98 (ADR-0005).

- `viskit-core`: the data model, `DataArray`, `Array`, `Points`, `Attributes`, `CellType`
  (VTK's linear cells, 1 to 14), `CellArray`, `ImageData`, `PolyData`, `UnstructuredGrid`,
  `MultiBlock` and `DataObject`, each refusing what would make it inconsistent.
- `viskit-io`: `write_vtu`, `write_vtp`, `write_vti` and `write_vtm`, VTK's XML formats as
  appended raw data with `UInt64` headers, uncompressed or by zlib or LZ4, as
  docs/formats.md §2 to §6 state; VTK 9.7.2 reads each back with the same values. Nothing
  is read yet, and `.pvd` is not written.
