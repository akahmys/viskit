# ADR-0048: Stage 13 viskit-unique capabilities and Python parity

- **Status**: Accepted
- **Date**: 2026-12-08

## Context

With Stages 9–12 complete (`1.4.0`–`1.7.0`), viskit covers the high-priority scientific
filter and rendering capabilities of VTK in pure Rust and WebGPU. Stage 13 in `ROADMAP.md`
§2 adds capabilities unique to viskit's architecture — native `SparseVolume` operators
without dense cell expansion, WebGPU compute-shader filtering, an in-situ zero-copy live
pipeline/viewer session and safe memory-bounded VTK byte loader for browser/WASM and Rust
solvers — together with Python bindings parity for Stages 9–12.

On 2026-12-08, the owner approved proceeding into Stage 13.

## Decision

1. **Native `SparseVolume` CSG boolean and gradient operators (`viskit-filters`)**:
   - `SparseCsg` (`CsgOp::Union`, `CsgOp::Intersection`, `CsgOp::Difference`) implements
     `Filter<(SparseVolume, SparseVolume), Output = SparseVolume>`, evaluating `min(a, b)`,
     `max(a, b)` and `max(a, -b)` directly across the union of active leaf origins without
     expanding background voxels into dense grids or cells.
   - `SparseGradient` implements `Filter<SparseVolume, Output = SparseVolume>`, computing
     central-difference gradient magnitude `|∇f|` directly across active leaves using
     neighbour lookup across leaves, tiles and background.
2. **Native `SparseVolume` oblique slicing (`viskit-render`)**:
   - Extend `Actor::oblique_slice` to accept `DataObject::Sparse(SparseVolume)`, slicing
     only active 8³ leaf voxels against the arbitrary oriented plane without expanding
     background voxels.
3. **WebGPU compute-shader filter (`viskit-render`)**:
   - Add `Renderer::compute_gradient_magnitude(&self, image: &ImageData) -> Result<ImageData, Error>`
     executing `compute_grad.wgsl` (`@compute @workgroup_size(4, 4, 4)`) directly on the
     `wgpu::Device` over active point scalars, returning a new `ImageData` with a
     `"GradientMagnitude"` `F32` active scalar array.
4. **Zero-copy in-situ live session & safe browser VTK byte loader (`viskit` facade)**:
   - Add `viskit::live::LiveSession` (behind `features = ["io", "filters", "pipeline", "render"]`)
     providing:
     - `load_vtk_bytes(ext, bytes, limit)` to parse `.vtu`, `.vtp`, `.vti` or `.vtk` safely
       under a caller-set `ReadOptions` memory bound (suitable for drag-and-drop WASM
       browser viewers with zero backend).
     - `LiveSession` wrapping a cached `viskit-pipeline` DAG (`UnstructuredGrid`/`ImageData`
       -> `ExtractSurface` -> `Triangulate`, or `PolyData` -> `Triangulate`) with zero-copy
       `Arc<DataObject>` frame swaps (`update_dataset`) and `render_scene` for in-situ Rust
       solver visualization.
5. **Python bindings parity (`python/`)**:
   - Expose Stage 9–12 filters (`ExtractSurface`, `Triangulate`, `CellDataToPointData`,
     `PointDataToCellData`, `WarpByVector`, `WarpByScalar`, `PolyDataNormals`,
     `ExtractEdges`, `GradientFilter`, `Calculator`, `Smooth`, `CleanPolyData`,
     `Connectivity`, `Decimate`, `SparseCsg`, `SparseGradient`) and render APIs
     (`Actor.lines`, `Actor.points`, `Actor.opacity`, `ScalarBar`, `AxesOverlay`,
     `Scene.pick`) in `python/`.

## Consequences

- Sparse volumes can be combined, differentiated and obliquely sliced without dense cell
  expansion.
- WebGPU compute shaders run natively and in browsers alongside rendering.
- Rust solvers and WASM browser apps share a single zero-copy, memory-bounded loading and
  live visualization session.
- All Rust additions are strictly additive over `1.7.0`, keeping `cargo-semver-checks`
  green.
