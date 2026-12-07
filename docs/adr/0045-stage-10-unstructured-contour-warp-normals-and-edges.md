# ADR-0045: Stage 10 unstructured `Contour`, warp, point-to-cell, normals and edge filters

- **Status**: Accepted
- **Date**: 2026-12-08

## Context

Stage 9 (`1.4.0`) enabled extracting surfaces, triangulating polygons, averaging cell data
onto points, and rendering lines, points and translucent surfaces. Five high-priority
capabilities remained to complete core unstructured-mesh and surface-analysis workflows:
contouring `UnstructuredGrid`, warping geometry by vector or scalar fields, averaging point
data onto cells, computing smooth vertex normals (and shading with them in `viskit-render`),
and extracting unique wireframe edges.

Measurements against VTK 9.7.2 on 2026-12-08 established:

- `vtkPointDataToCellData` clears `point_data` by default (`PassPointData = False`),
  averages each cell's vertex values uniformly, maps `Float64` arrays to `Float64` and all
  other numeric types to `Float32`, and promotes active `point_data` roles onto `cell_data`.
- `vtkWarpVector` and `vtkWarpScalar` displace each point by `scale * vector` and
  `scale * scalar * normal` respectively.
- `vtkPolyDataNormals` emits a 3-component `Float32` active `Normals` array named
  `"Normals"` on `point_data`.
- `vtkExtractEdges` extracts unique undirected edges as line cells in a `PolyData`
  (5 unique lines for two triangles sharing an edge).

On 2026-12-08, the owner approved Stage 10 in `ROADMAP.md` and started implementation.

## Decision

1. **`Contour` over `UnstructuredGrid` (`viskit-filters`)**:
   - Implement `Filter<UnstructuredGrid, Output = PolyData>` on `Contour` by sharing the
     deterministic indexed-cell marching engine in `slice_mesh.rs` with `Slice`, using the
     selected single-component point scalar array as the field and `self.values` as iso
     levels.
2. **`WarpByVector` and `WarpByScalar` (`viskit-filters`)**:
   - Implement `Filter<PolyData, Output = PolyData>`,
     `Filter<UnstructuredGrid, Output = UnstructuredGrid>` and
     `Filter<ImageData, Output = UnstructuredGrid>` for both filters.
   - `WarpByVector::new(VectorSource)` displaces points by `scale * v` (default `scale = 1.0`,
     refusing non-finite scale via `Error::NonFiniteScaleFactor`).
   - `WarpByScalar::new(ScalarSource)` (refusing `Cell` association) displaces points by
     `scale * s * n` along a unit normal (default `[0.0, 0.0, 1.0]`, configurable via
     `.normal([f64; 3])` or active point normals via `.use_point_normals(bool)`).
3. **`PointDataToCellData` (`viskit-filters`)**:
   - Mirror `CellDataToPointData` (ADR-0043) over `ImageData`, `UnstructuredGrid` and
     `PolyData`, averaging each cell's point tuples into `F64` (for `F64` inputs) or `F32`
     (for all other numeric types), dropping `point_data` by default (`.pass_point_data(bool)`),
     overwriting same-named `cell_data` arrays and promoting active roles.
4. **`PolyDataNormals` and smooth normal shading (`viskit-filters`, `viskit-render`)**:
   - `PolyDataNormals` implements `Filter<PolyData, Output = PolyData>`, computing
     area-weighted unit vertex normals as a 3-component `F32` active `Normals` array named
     `"Normals"` on `point_data` (and optional cell normals via `.compute_cell_normals(bool)`).
   - `viskit-render`'s `Actor::new` and `Actor::scalars` capture active 3-component point
     `Normals` when present on `PolyData`; when `.lit(true)` is set, corners with finite
     non-zero normals shade per-vertex (`0.2 + 0.8 * |n_corner · forward|`), falling back
     to flat triangle normals when absent. Existing scenes without `Normals` are unchanged.
5. **`ExtractEdges` (`viskit-filters`)**:
   - Implements `Filter<PolyData, Output = PolyData>`,
     `Filter<UnstructuredGrid, Output = PolyData>` and `Filter<ImageData, Output = PolyData>`,
     emitting deduplicated undirected edges `(u < v)` in sorted deterministic order as line
     cells, compacting surviving points, gathering `point_data` and sharing `field_data`.

## Consequences

- Unstructured meshes can be contoured, deformed, edge-extracted and smooth-shaded end to
  end in pure Rust and WebGPU.
- All additions are additive over `1.4.0`, preserving `1.x` semver compatibility
  (TESTING.md V9).
