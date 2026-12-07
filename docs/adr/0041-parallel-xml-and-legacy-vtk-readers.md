# ADR-0041: Parallel XML (`.pvtu`, `.pvtp`, `.pvti`) and legacy `.vtk` readers

- **Status**: Accepted
- **Date**: 2026-12-07

## Context

Stage 7 (ROADMAP.md §2) opened `Q-013` to decide the return type and scope of `viskit-io`'s
parallel XML readers (`.pvtu`, `.pvtp`, `.pvti`) and legacy `.vtk` reader under `1.x`
semantic versioning (TESTING.md V2, V9).

Measured on 2026-12-07 with VTK 9.7.2 (`out/vtk-venv/bin/python`):

- `vtkXMLPUnstructuredGridWriter`, `vtkXMLPPolyDataWriter` and `vtkXMLPImageDataWriter`
  write `<VTKFile type="PUnstructuredGrid" | "PPolyData" | "PImageData" version="0.1">`
  holding `<PPointData>`, `<PCellData>`, `<PPoints>` (for grids and polydata), optional
  `<FieldData>`, and one `<Piece Source="..."/>` element per piece file.
- When `vtkXMLPImageDataWriter` splits an image across multiple pieces (measured with
  `vtkRTAnalyticSource` and `SetNumberOfPieces(2)`), the second piece `.vti` file carries
  a non-zero starting `WholeExtent` (e.g. `WholeExtent="1 3 0 2 0 1"` with
  `Origin="0 0 0"`, `Spacing="1 1 1"`).

On 2026-12-07, the owner decided all three points of Stage 7 in the session.

## Decision

1. **Parallel XML readers (`read_pvtu`, `read_pvtp`, `read_pvti`)**:
   - Return `Result<MultiBlock, Error>`, loading each `<Piece Source="..."/>` in order as a
     named block (`Source` string as block name) without altering or merging boundary points
     or ghost cells.
   - Enforce the same directory containment and shared allocation `Budget` across the
     parallel file and all piece files as `read_vtm` (docs/formats.md §8, §9).
   - Within `read_pvti`, a piece `.vti` whose `WholeExtent` starts at `first != 0` shifts
     the block's `ImageData` origin to `origin[a] + first * spacing[a]` while keeping
     single-file `read_vti`'s `1.0` refusal of shifted extents unchanged.
2. **Legacy `.vtk` reader (`read_vtk`)**:
   - Single entry point `read_vtk(input: impl Read, options: &ReadOptions) -> Result<DataObject, Error>`,
     returning `DataObject::Image` (`STRUCTURED_POINTS`), `DataObject::Poly` (`POLYDATA`),
     or `DataObject::Unstructured` (`UNSTRUCTURED_GRID`).
   - Supports VTK legacy versions 2.0 to 5.1, both `ASCII` and big-endian `BINARY`, both
     pre-5.1 (`CELLS`) and 5.1 (`OFFSETS` / `CONNECTIVITY`) cell layouts, and `SCALARS`,
     `VECTORS`, `NORMALS`, `TCOORDS`, `TENSORS` and `FIELD` attributes (`LOOKUP_TABLE
     default` accepted; custom lookup tables refused with `Error::Unsupported`).
3. **Semver and verification**:
   - Reuse existing `viskit_io::Error` variants so `1.x` compatibility holds (TESTING.md V9).
   - Extend `scripts/audit/vtk_golden.py` to generate VTK 9.7.2 golden files for parallel
     and legacy formats and `scripts/audit/vtk_oracle.py` to read `.vtk` via
     `vtkGenericDataObjectReader` (TESTING.md T13), and add `fuzz/` targets for every new
     reader entry point (TESTING.md T6).

## Consequences

- Downstream users can read parallel solver outputs and legacy VTK files in pure safe Rust
  with no C++ dependencies and no breaking changes to `viskit-io` 1.x.
- `scripts/audit/vtk_golden.py` is updated alongside this ADR to generate and verify the
  new golden files.
