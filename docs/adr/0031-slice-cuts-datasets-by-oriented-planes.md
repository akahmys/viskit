# ADR-0031: `Slice` cuts `ImageData`, `UnstructuredGrid` and `PolyData` by oriented planes

- **Status**: Amended
- **Date**: 2026-11-22

## Context

Stage 4 of [ROADMAP.md](../../ROADMAP.md) §2 lists `slice` as the next candidate filter in
`viskit-filters` after `Threshold` (ADR-0029) and `Contour` (ADR-0030). Under AGENTS.md S1,
no external lookup tables may be copied or translated; all 3D cell cutting tables are
derived in `const fn` from VTK's documented linear cell topologies using the clean-room
face-cycle, Montani disambiguation and interior-diagonal ear-clipping construction from
ADR-0030.

What was measured on VTK 9.7.2 (`out/vtk-venv/bin/python`) on 2026-11-22:

- **`vtkPlane` normalization and `vtkCutter` offset discrepancy**: `vtkPlane` stores a
  non-unit normal unnormalized; with `normal = (2, 0, 0)` and offsets `(0.25, 0.75)`,
  `vtkPlane::EvaluateFunction` (used by `vtkCutter` on `UnstructuredGrid`) placed cuts at
  `x = 1.125, 1.375` while `vtkCutter`'s `ImageData` fast path placed them at `x = 1.5, 2.5`.
- **Shared-face single emission**: `vtkCutter` on `UnstructuredGrid` and `vtkPlaneCutter` on
  `ImageData` and `UnstructuredGrid` classify corners as `d >= offset` versus `d < offset`,
  emitting only one cell when a cut plane coincides with an interior shared face and emitting
  only the `x_max` boundary face for outward `+normal` (none for `-normal`). (`vtkCutter`'s
  `ImageData` path alone has an asymmetric special case at `x_min`.)
- **All 624 3D cell configurations**: evaluating clean-room face-cycle + Montani + interior
  ear-clipping across all `16` `Tetra`, `32` `Pyramid`, `64` `Wedge`, `256` `Hexahedron` and
  `256` `Voxel` masks against `vtkContourFilter` on 1-cell `vtkUnstructuredGrid`s gave 0
  mismatches in triangle count and directed face-boundary edges, with `-normal` triangle
  winding matching `vtkCutter`.
- **Lower-dimensional cells, precision and `NaN`**: `vtkCutter` maps 3D cells to triangle
  `polys`, 2D cells (`Triangle`, `Quad`, `Pixel`, `Polygon`, `TriangleStrip`) to `lines`,
  and 1D/0D cells (`Line`, `PolyLine`, `Vertex`, `PolyVertex`) to `verts`, preserves
  `Float32`/`Float64` point precision on `UnstructuredGrid`, and produces `[NaN, NaN, NaN]`
  points when cutting a cell with a `NaN` coordinate. In VTK 9.7.2 `vtkCutter`, mixing an
  on-plane `VTK_VERTEX` with a `VTK_TETRA` or `VTK_QUAD` in the same `vtkUnstructuredGrid`
  substitutes the vertex into the other cell's output connectivity, and placing `VTK_LINE`
  before `VTK_QUAD` zeroes out the quad's output `CellData` entry, so the oracle compares
  standalone `Vertex`, `[Quad, Line]` and 3D+`Quad`+`Line` grids separately.

## Decision

The owner accepted all six design points on 2026-11-22:

1. **Reusable `Plane` type and `Slice` constructors.** `Plane::from_origin_normal(origin, normal)`
   refuses non-finite components (`Error::NonFinitePlane`) and zero normals
   (`Error::ZeroNormal`) and normalizes `normal` with largest-component scaling so `offset`
   is always Euclidean signed distance in world coordinates. `Slice::plane(plane)` cuts at
   `offset = 0.0`, and `Slice::offsets(plane, offsets)` refuses empty offset iterators
   (`Error::NoSliceOffsets`) and non-finite offsets (`Error::NonFiniteOffset`), avoiding
   `fn new` (which `cargo-mutants` skips by default).
2. **All three dataset types.** `Slice` implements `Filter<ImageData, Output = PolyData>`
   (3D -> `polys`, 2D -> `lines`, 1D/0D -> `verts`, empty dimension -> empty `F64`
   `PolyData`), `Filter<UnstructuredGrid, Output = PolyData>` (all 14 linear `CellType`s,
   preserving `F32` or `F64` points), and `Filter<PolyData, Output = PolyData>` (all four
   polygonal cell arrays, preserving `F32` or `F64` points).
3. **Uniform `d >= offset` classification, clean-room cell tables, concave polygons and `NaN`.**
   Every dataset uses `d(p) >= offset` versus `d(p) < offset`, emitting `-normal`-wound
   triangles in 3D, eliminating duplicate faces across shared cell boundaries. `Tetra` (16),
   `Pyramid` (32) and `Wedge` (64) tables are derived in `const fn` alongside `Voxel` /
   `Hexahedron` (`marching_cubes::TABLE`, `AGENTS.md S1`). Concave `Polygon`s with multiple
   crossings are sorted along their widest coordinate span into alternating entry/exit
   pairs. Cells with any non-finite point coordinate (`NaN` or `Inf`) are skipped.
4. **Topological welding and degenerate removal.** 3D `ImageData` welds points by exact
   `VertexKey` without storing full-grid point coordinates or distances. `UnstructuredGrid`,
   `PolyData`, and 2D–0D `ImageData` weld points by exact unordered point-pair keys
   (`CutKey::Point(p)` or `CutKey::Edge(min, max)`). Degenerate triangles, zero-length
   segments and unreferenced vertices are dropped.
5. **Attributes, VTK cell order and deterministic parallelism.** All `point_data` arrays (all
   10 element types) are linearly interpolated (integers rounded half away from zero;
   on-point crossings copied bit-for-bit); `cell_data` arrays are copied from source cells in
   VTK `PolyData` order (`verts`, `lines`, then `polys`, ascending offset and source cell
   index); all five active `Attribute` roles are preserved and `field_data` is shared via
   `Arc`. Parallel slices/cells run deterministically via `rayon`.
6. **Verification.** Unit/integration/reference/manifold/determinism tests across all 14 linear
   `CellType`s, concave polygons, shared faces, `F32`/`F64` precision, all 10 array types,
   and 1- vs 4-thread determinism; VTK 9.7.2 Oracle tests across all 624 3D cell masks plus
   `ImageData`, `UnstructuredGrid` and `PolyData` via `vtk_oracle.py`; T8 visual inspection
   of shaded scalar slices; T3 manual breaks; per-file T11 mutation testing (ADR-0015);
   WebAssembly check; full compliance gate; and CI (ADR-0019).

## Consequences

`viskit-filters` gains reusable `Plane` (ready for `Clip`) and `Slice`, whose 3D slice
output feeds `viskit-render::Actor::new` and whose `PolyData` output feeds
`viskit-io::write_vtp`. [ARCHITECTURE.md](../../ARCHITECTURE.md) §6 and
[PROVENANCE.md](../../PROVENANCE.md) record the design and `VTK-CUT`.

## Amendment (2026-12-06)

Measured on 2026-12-06 with VTK 9.7.2: `vtkCutter`'s triangles cut from an `ImageData`
faced along the plane's normal or against it as the number of axes of negative spacing was
odd or even, and `Slice` gave the same on the four spacings ADR-0030's amendment lists. Its
winding under negative spacing was kept, as VTK's, and
`oracle_contour_and_slice_wind_as_vtk_on_negative_spacing` holds it. The owner accepted
this amendment on 2026-12-06.
