# ADR-0030: `Contour` extracts triangle isosurfaces from `ImageData` by Marching Cubes

- **Status**: Amended
- **Date**: 2026-11-22

## Context

Stage 4 of [ROADMAP.md](../../ROADMAP.md) §2 lists `contour (marching cubes)` as a candidate
filter, and [ARCHITECTURE.md](../../ARCHITECTURE.md) §6 specifies Marching Cubes on
`ImageData`. Under AGENTS.md S1, VTK's own lookup tables are never copied or translated;
the triangulation table is derived from first principles from Lorensen and Cline (1987)
with Montani, Scateni and Scopigno's (1994) topological face disambiguation so adjacent
cells never produce cracks across ambiguous faces.

What was measured on VTK 9.7.2 (`out/vtk-venv/bin/python`) and verified across all 256
Marching Cubes corner configurations on 2026-11-22:

- **`vtkMarchingCubes`, `vtkContourFilter`, and `vtkFlyingEdges3D`** classify cube corners
  as `v >= iso` versus `v < iso` and orient triangles so `(p1 - p0) x (p2 - p0)` points
  along `-nabla f` (from `>= iso` toward `< iso`), including under negative spacing when
  evaluated in index space.
- **All 256 sign masks** constructed by Montani et al. (1994) implicit face disambiguation
  (separating `>= iso` corners on ambiguous faces) followed by strictly interior-diagonal
  ear clipping of the resulting face-edge cycles produced 0 mismatches in triangle count
  and 0 mismatches in directed face-boundary segments against VTK 9.7.2's
  `vtkMarchingCubes`, with at most 5 triangles per cell and zero zero-area midpoint
  triangles.
- **Closed 12³ random noise grid** (bordered by `+1`) yielded 1676 vertices and 3512
  triangles in both `vtkMarchingCubes` and this clean-room construction, with 0 boundary
  edges, 0 non-manifold edges, and 0 misoriented edges.
- **Exact equality, `NaN`, and dimensions**: on `c0 == 0` with other corners `-1`, VTK
  drops degenerate triangles (`ntris = 0`, keeping 1 orphan point); on `NaN` corners
  `vtkMarchingCubes` emits `[NaN, NaN, NaN]` coordinates; and `vtkMarchingCubes` refuses
  grids whose dimension is not 3.
- **Attributes and precision**: `vtkContourFilter` (`ComputeNormals = false`) linearly
  interpolates every `point_data` array along crossed edges (rounding integers half away
  from zero, matching `f64::round()`), copies `cell_data` from each source voxel to its
  emitted triangles, preserves all five active attribute roles and `FieldData`, and emits
  `Float32` points on 3D `ImageData` even under `DOUBLE_PRECISION`.

## Decision

The owner accepted all six design points on 2026-11-22:

1. **Input, output, and 3D validation.** `Contour` implements
   `Filter<ImageData, Output = PolyData>`, emitting a triangle-only `PolyData` (`polys`
   populated; `verts`, `lines`, and `strips` empty) with `DataArray::F64` points matching
   `ImageData`'s `f64` `origin` and `spacing` (ADR-0029). Any `ImageData` with
   `dims[0] < 2 || dims[1] < 2 || dims[2] < 2` is refused with
   `Error::NotThreeDimensional([usize; 3])` (CODING.md Rule 21).
2. **Scalar source and iso-value API.** Reusing `ScalarSource` (ADR-0029), `Contour`
   accepts `Association::Point` only (refusing `Association::Cell` with
   `Error::UnsupportedAssociation`). All 10 `DataArray` element types are read as `f64`;
   single-component arrays only are accepted. Constructors `Contour::value(source, value)`
   and `Contour::values(source, values)` avoid `fn new` (which `cargo-mutants` skips by
   default) and refuse empty iso lists (`Error::NoIsoValues`) or non-finite values
   (`Error::NonFiniteIso(f64)`). Multiple iso-values append vertices and triangles in caller
   order.
3. **Clean-room Marching Cubes, exact topological merging, and `NaN`.** The 256-entry
   triangulation table is derived in `const fn` from cube topology, Montani implicit face
   disambiguation, and strictly interior-diagonal ear clipping with `-nabla f` winding (no
   copied external tables, AGENTS.md S1). Vertices are deduplicated by exact integer grid
   keys without floating-point epsilons: `Corner(pt_idx)` when the crossing lands at an
   endpoint (`t <= 0.0` or `t >= 1.0`), or `Edge { axis, p0 }` interpolated low-to-high
   index. Triangles with repeated vertices are dropped and only vertices referenced by
   surviving triangles are emitted (no orphan points). Voxels with any `NaN` corner are
   skipped so no non-finite points are emitted.
4. **Attribute propagation and normals.** All `point_data` arrays are linearly interpolated
   along crossed edges (`f32`/`f64` floats, `f64::round()` saturating to target bounds for
   integers), all `cell_data` arrays are copied from each source voxel to its triangles, all
   five active `Attribute` roles are preserved, and `field_data` is shared via `Arc`.
   Optional gradient normals stay held until lit rendering needs them (ARCHITECTURE.md §2,
   P1).
5. **Parallelism and determinism.** Slice classification and vertex/attribute computation
   run in parallel with `rayon`, producing bit-identical `PolyData` independent of thread
   count (ordered by iso-level, ascending `VertexKey`, and ascending voxel `(k, j, i)`).
6. **Verification.** Unit/reference/manifold/determinism tests, VTK 9.7.2 Oracle tests
   (all 256 masks, sphere SDF, 12³ noise grid, and `vtk_oracle.py` `.vtp` verification),
   T8 visual inspection of a rendered sphere contour, T3 mutation checks, per-file T11
   mutation testing (ADR-0015), WebAssembly build checks, the full audit gate, and CI.

## Consequences

`viskit-filters` gains `Contour`, ready to feed directly into `viskit-render::Actor::new`
and `viskit-io::write_vtp`. [ARCHITECTURE.md](../../ARCHITECTURE.md) §6 and
[PROVENANCE.md](../../PROVENANCE.md) record the design and references (`MC-LC`, `MC-MON`,
`VTK-MC`). Gradient-normal generation and `UnstructuredGrid` contouring remain deferred
until a use calls for them.

## Amendment (2026-12-06)

1. **Non-finite corners.** A voxel with an infinite corner made `Contour` emit non-finite
   points: on an edge from `+inf` to `-1`, the crossing's `t` was `inf / inf`, so `NaN`,
   as measured on 2026-12-06. Point 3's skip was widened from a `NaN` corner to any
   non-finite corner, as the other filters skip them, so that no non-finite point is
   emitted, as point 3 promised.
2. **Negative spacing.** Measured on 2026-12-06 with VTK 9.7.2 on a sphere's signed
   distance on a 12³ grid: the signed volume of `vtkMarchingCubes`' and
   `vtkContourFilter`'s surface changed sign with the spacing of one axis negated, and
   came back with two, as the Context's "in index space" said. `Contour` gave the same
   signs on the four spacings `(1, 1, 1)`, `(-1, 1, 1)`, `(-1, -1, 1)` and `(1, 1, -1)`, so
   its winding under negative spacing was kept, not corrected as `Clip`'s is (ADR-0032).
   `oracle_contour_and_slice_wind_as_vtk_on_negative_spacing` holds it to VTK's.

The owner accepted this amendment on 2026-12-06.
