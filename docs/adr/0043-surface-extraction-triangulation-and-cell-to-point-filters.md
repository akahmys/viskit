# ADR-0043: `ExtractSurface`, `Triangulate` and `CellDataToPointData` filters

- **Status**: Accepted
- **Date**: 2026-12-07

## Context

After Stage 8 completed, users reading `.vtu` meshes or running `Threshold` and `Clip`
received `UnstructuredGrid` outputs that could not be passed directly to `viskit-render`,
which draws triangle-only `PolyData`. Likewise, solvers producing cell-centred arrays
(`cell_data`) could not feed `Contour` or scalar `Clip`, which require `point_data`.

Measurements against VTK 9.7.2 on 2026-12-07 established:

- `vtkDataSetSurfaceFilter` emits outward-oriented boundary faces for all five linear 3D
  cell types (`Tetra`, `Voxel`, `Hexahedron`, `Wedge`, `Pyramid`), cancels interior faces
  shared by two cells, passes 2D/1D/0D cells through, and on `ImageData` emits boundary
  quads for 3D and 2D grids and empty `PolyData` for 1D and 0D grids.
- `vtkTriangleFilter` keeps `verts` and `lines` by default (`PassVerts = 1`, `PassLines = 1`)
  and splits `polys` and `strips` into triangles.
- `vtkCellDataToPointData` averages incident cell tuples uniformly at each point (filling
  isolated points with `0`), maps `Float64` arrays to `Float64` and all other numeric types
  to `Float32`, drops `cell_data` by default (`PassCellData = False`), overwrites any
  same-named `point_data` array with the converted array, and promotes active `cell_data`
  roles onto `point_data`.

On 2026-12-07, the owner approved adding Stage 9 to `ROADMAP.md` and starting
implementation.

## Decision

1. **`ExtractSurface` (`viskit-filters`)**:
   - Implements `Filter<UnstructuredGrid, Output = PolyData>` and
     `Filter<ImageData, Output = PolyData>`.
   - On `UnstructuredGrid`, enumerates outward-oriented faces of 3D linear cells, cancels
     interior faces shared by two cells (keeping faces whose canonical sorted point-ID key
     occurs once), passes 2D cells (`Triangle`, `Quad`, `Pixel` reordered to `Quad` winding,
     `Polygon`, `TriangleStrip`) to `polys`/`strips` and 1D/0D cells to `lines`/`verts`,
     compacts surviving points in ascending point-ID order, preserves `F32`/`F64` point
     precision, gathers `point_data` and `cell_data` in VTK `verts`/`lines`/`polys`/`strips`
     order, preserves active roles and shares `field_data`.
   - On `ImageData`, emits the exterior boundary quads directly (6 faces in 3D, 1 plane in
     2D, empty in 1D/0D) with compacted `F64` points, gathered `point_data` and `cell_data`,
     preserved active roles and shared `field_data`.
2. **`Triangulate` (`viskit-filters`)**:
   - Implements `Filter<PolyData, Output = PolyData>`.
   - Keeps `verts` and `lines` by default (configurable via `.pass_verts(bool)` and
     `.pass_lines(bool)`), passes `Triangle` cells through, splits quads into two triangles,
     triangulates higher polygons by Newell-plane ear clipping, expands `TriangleStrip` into
     triangles with alternating winding, shares `points`, `point_data` and `field_data`, and
     replicates `cell_data` in VTK bucket order.
3. **`CellDataToPointData` (`viskit-filters`)**:
   - Implements `Filter<ImageData, Output = ImageData>`,
     `Filter<UnstructuredGrid, Output = UnstructuredGrid>` and
     `Filter<PolyData, Output = PolyData>`.
   - Averages all `cell_data` arrays across incident cells per point in `f64` (zero for
     isolated points), emitting `F64` for `F64` inputs and `F32` for all other numeric
     types, matching VTK 9.7.2.
   - Drops `cell_data` by default (`.pass_cell_data(bool)` retains it), replaces any
     existing `point_data` array of the same name, promotes active `cell_data` roles when
     the converted array is active, and shares geometry and `field_data`.
4. **Determinism and parallelism**:
   - All three filters run in parallel internally via `rayon` and produce bit-identical
     output regardless of thread count.

## Consequences

- `UnstructuredGrid` and `ImageData` datasets can flow through `ExtractSurface -> Triangulate`
  straight into `viskit-render`.
- Cell-centred fields can be converted to `point_data` to feed `Contour`, scalar `Clip` and
  smooth rendering.
- All additions are additive over `1.3.0` (TESTING.md V9).
