# Changelog

Each version, newest first, with the stages it closed and every change that breaks a user
(TESTING.md V2, V3). A change to the VTK versions a writer writes or a reader accepts is
recorded here (V6).

## Unreleased

Nothing yet.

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
