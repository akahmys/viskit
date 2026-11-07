# Provenance

What each source file under `crates/*/src/` drew on, and for what (AGENTS.md S3), and what
was read of VTK and ParaView (S1). Only papers, public documentation, permissively
licensed code read as S1 allows, and brodo may appear here. Every file also draws on the
public API documentation of the dependencies its crate's `Cargo.toml` names, at the
versions `Cargo.lock` pins; a row names what else it draws on.

## References

| Key | Reference |
| :--- | :--- |
| VTK-FF | VTK's documentation of its file formats, the legacy and the XML pages, as https://docs.vtk.org/en/latest/vtk_file_formats/ served them on 2026-11-07 under VTK 9.7: the element types' names, and the point counts of the linear cells its examples show |

## The rules and the harness, from brodo

The governance and phase documents, the tool configuration and every script under
`scripts/audit/` and `scripts/hooks/` were copied from brodo's working tree at commit
`0d15bca20ba8e050fa7cebe5e6de47feff577e4c` and changed for viskit (ADR-0001, AGENTS.md S2).

## VTK and ParaView, read at a tag

What was read, and for what (AGENTS.md S1, ADR-0002). Their code is neither copied nor
translated; a format is written in docs/formats.md.

| Project | Tag | Commit | File | For |
| :--- | :--- | :--- | :--- | :--- |
| VTK | v9.7.2 | `0558d4d4e4bc86c4b4bf7af2f2488011a4de9e0f` | `Common/DataModel/vtkCellType.h` | the numbers of the linear cell types, 1 to 14, and their names |
| VTK | v9.7.2 | `0558d4d4e4bc86c4b4bf7af2f2488011a4de9e0f` | `Common/DataModel/vtkStructuredData.h` | how a structured grid's cells are counted from its points, an axis of one point counting one cell |
| VTK | v9.7.2 | `0558d4d4e4bc86c4b4bf7af2f2488011a4de9e0f` | `Common/DataModel/vtkStructuredData.cxx` | the same; it holds no count of its own |

## Source files

| File | Draws on |
| :--- | :--- |
| `crates/viskit-core/src/lib.rs` | nothing else |
| `crates/viskit-core/src/error.rs` | nothing else |
| `crates/viskit-core/src/array.rs` | VTK-FF, for the element types and their names |
| `crates/viskit-core/src/points.rs` | nothing else |
| `crates/viskit-core/src/attributes.rs` | nothing else |
| `crates/viskit-core/src/cells.rs` | VTK's `vtkCellType.h` at v9.7.2, for the cell numbers and names; VTK-FF, for the point counts of the linear cells |
| `crates/viskit-core/src/image.rs` | VTK's `vtkStructuredData.h` at v9.7.2, for how cells are counted |
| `crates/viskit-core/src/poly.rs` | nothing else |
| `crates/viskit-core/src/unstructured.rs` | nothing else |
| `crates/viskit-core/src/object.rs` | nothing else |
