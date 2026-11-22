# ADR-0032: `Clip` extracts half-space and scalar-threshold regions

- **Status**: Accepted
- **Date**: 2026-11-23

## Context

Stage 4 of [ROADMAP.md](../../ROADMAP.md) §2 lists `clip` as the next candidate filter in
`viskit-filters` after `Threshold` (ADR-0029), `Contour` (ADR-0030) and `Slice` (ADR-0031).
Under AGENTS.md S1, no external lookup tables may be copied or translated; all 3D and 2D
cell clipping decompositions are clean-room constructions derived from VTK's linear cell
topologies and Dompierre et al. (1999).

What was measured on VTK 9.7.2 (`out/vtk-venv/bin/python`) on 2026-11-23:

- **Default kept side and complementarity**: `vtkClipDataSet`, `vtkTableBasedClipDataSet`
  and `vtkClipPolyData` keep `f >= value` (`+normal` side for `vtkPlane`) with
  `InsideOut=False`, and `f < value` (`< value`, excluding boundary `f == value`) with
  `InsideOut=True`. Vertices at `[0, 0.5, 1]` clipped at `x = 0.5` produced `[0.5, 1.0]`
  when `InsideOut=False` and `[0.0]` when `InsideOut=True`; an on-plane `Quad` and `Line`
  were kept when `InsideOut=False` and dropped when `InsideOut=True`; a `4×4×4` `ImageData`
  clipped at `x = 1.3` produced total volumes `15.3` and `11.7`.
- **Output cell types and precision**: `vtkTableBasedClipDataSet` kept unclipped 3D cells
  and 2D `ImageData` cells as `Hexahedron` and `Quad` (mapping unclipped `Voxel` cells in
  `UnstructuredGrid` to `Hexahedron`), `vtkClipPolyData` expanded `TriangleStrip` cells
  into `polys` (`strips = 0`), and `Float32` `UnstructuredGrid` points kept `Float32`
  precision. Diagonal `Quad` clipping produced `Quad + Triangle` for `InsideOut=False` and
  `Triangle` for `InsideOut=True`. Concave U-polygon clipping produced exact areas `1.0`
  and `1.2`.
- **Defects in VTK's clippers avoided by viskit**: VTK produced negative volumes (`-2.0`) on
  negative-spacing `ImageData`, zero-volume `Hexahedron` cells at boundary planes in
  `vtkTableBasedClipDataSet`, `[NaN, NaN, NaN]` output vertices on `NaN` scalars, `2` open
  edges on a mixed `2-Hex` mesh in `vtkClipDataSet`, and `1`–`8` `vtkCellValidator` invalid
  cells on `5×5×5` oblique plane and sphere SDF grids.
- **Clean-room hybrid conforming decomposition**: evaluating Dompierre et al. (1999)
  minimum-vertex-index face-diagonal tetrahedralization across all `720` `Wedge` and `40,320`
  `Hexahedron` ID permutations yielded `0` invalid or negative-volume tetrahedra. Combining
  it with centroid pyramids/frustums on straddling cells that retain an unclipped quad face
  yielded `0` non-positive volumes across all `7,614` ternary `{-1, 0, +1}` corner masks
  (`81` `Tetra`, `243` `Pyramid`, `729` `Wedge`, `6,561` `Hexahedron`), exact VTK volume
  agreement (`36.160492` oblique `5×5×5`, `53.588000` SDF, `0.815438`/`1.427214`/`1.791667`
  mixed `Hex+Wedge+Pyramid`), `0` degenerate cells, `0` `vtkCellValidator` invalid cells, and
  `0` open or non-manifold surface edges.

## Decision

The owner accepted all six design points on 2026-11-23:

1. **Public constructors and `.invert(bool)`.** `Clip::plane(plane)` clips by a reusable
   unit [`Plane`](../../crates/viskit-filters/src/plane.rs) (keeping `d(p) >= 0.0`).
   `Clip::scalar(source, value)` clips by a single-component `Point` array via `ScalarSource`
   (keeping `s(p) >= value`), refusing `Association::Cell` with
   `Error::UnsupportedAssociation` and non-finite `value` with `Error::NonFiniteClipValue`,
   avoiding `fn new` (which `cargo-mutants` skips by default). `.invert(bool)` flips the kept
   half-space (`invert = false` keeps `all >= 0`; `invert = true` keeps `all <= 0` with at
   least one `< 0`, dropping all-`==` boundary cells so both halves partition space without
   overlap).
2. **All three dataset types.** `Clip` implements `Filter<ImageData, Output = UnstructuredGrid>`
   (3D -> `Hexahedron`/`Pyramid`/`Tetra` with negative-spacing parity correction so volumes
   stay positive, 2D -> `Quad`/`Triangle`, 1D -> `Line`, 0D -> `Vertex`, empty -> empty `F64`
   `UnstructuredGrid` preserving schema), `Filter<UnstructuredGrid, Output = UnstructuredGrid>`
   (all 14 linear `CellType`s, mapping unclipped `Voxel` -> `Hexahedron` and `Pixel` -> `Quad`,
   preserving `F32`/`F64` points), and `Filter<PolyData, Output = PolyData>` (`verts`,
   `lines`, `polys`, expanding `strips` into `polys`, preserving `F32`/`F64` points and
   `verts`/`lines`/`polys` `cell_data` order).
3. **Clean-room hybrid conforming 3D clipping (`AGENTS.md S1`).** Fully kept cells stay intact.
   Straddling `Tetra` cells clip directly into `Tetra` or a min-key 3-`Tetra` `Wedge`.
   Straddling `Pyramid`/`Wedge`/`Hexahedron`/`Voxel` cells without an all-kept quad face use
   Dompierre et al. (1999) min-vertex-ID tetrahedralization (0 Steiner points) and clip each
   tetrahedron; straddling cells with an all-kept quad face form a conforming `Pyramid` or
   pyramid-plus-tetrahedra frustum around the cell centroid (or pyramid apex) and tetrahedralize
   remaining faces across shared min-ID diagonals.
4. **Lower-dimensional cells, concave polygons and non-finite inputs.** `Vertex`/`PolyVertex`
   keep matching vertices; `Line`/`PolyLine` clip segments without bridging removed spans;
   `Triangle`, `Quad`/`Pixel` (including Montani 2-opposite split and 3-kept `Quad + Triangle`),
   and `TriangleStrip` clip cleanly; straddling `Polygon`s (`n > 4`) project onto their
   Newell normal plane, ear-clip into triangles, and clip each triangle. Any cell with a
   non-finite coordinate or clip scalar (`NaN`/`Inf`) is skipped.
5. **Exact topological welding, attribute blending and determinism.** Generated vertices weld
   by exact topological keys (`Point`, `Edge`, `Centroid`, `CentroidEdge`, `FrustumTop`)
   without epsilons; degenerate cells and unreferenced points are dropped. Coordinates and all
   10 `point_data` element types blend linearly by convex weights (integers rounded half away
   from zero; `Point` copies bits verbatim); `cell_data` copies from source cells; all five
   active `Attribute` roles and `Arc`-shared `field_data` are preserved. Execution is
   deterministic in parallel via `rayon`.
6. **Verification.** Unit tests covering constructors and all `7,614` ternary 3D corner signs;
   integration/reference/determinism tests across `ImageData` (3D–0D, negative spacing, empty
   schema), `UnstructuredGrid` (all 14 `CellType`s, steep frustum), `PolyData` (sphere contour,
   concave U/G polygons, strips, on-plane complementarity), all 10 array types, `F32`/`F64`,
   and 1- vs 4-thread determinism; VTK 9.7.2 Oracle tests (`TESTING.md` T13) via
   `scripts/audit/vtk_oracle.py`, `vtkTableBasedClipDataSet` and `vtkClipPolyData`; T8 visual
   inspection; T3 manual breaks; T11 per-file mutation testing (0 missed / 0 exclusions); Wasm;
   full compliance gate; and CI (ADR-0019).

## Consequences

`viskit-filters` gains `Clip` over `Plane` and point `ScalarSource` across all three mesh
types, completing Stage 4's plane-based spatial extraction filters alongside `Slice`.
[ARCHITECTURE.md](../../ARCHITECTURE.md) §6 and [PROVENANCE.md](../../PROVENANCE.md) record
the design, `DOMP-99` and `VTK-CLIP`.
