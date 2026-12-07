# ADR-0046: Stage 11 flow, field analysis, sampling, mesh processing and implicit-function filters

- **Status**: Accepted
- **Date**: 2026-12-08

## Context

After Stage 10 (`1.5.0`) closed core unstructured contouring, deformation, normals and edge
extraction, Stage 11 in `ROADMAP.md` §2 specifies the remaining high-priority scientific
filters: field derivatives (`GradientFilter`), streamline integration (`StreamTracer`),
spatial sampling (`ProbeFilter`, `PlotOverLine`, `ResampleToImage`), general mesh
processing (`TransformFilter`, `AppendDatasets`, `CleanPolyData`, `Connectivity`, `Smooth`,
`Decimate`, `Calculator`), and implicit-function cutting (`Sphere`, `Cylinder` with
`ImplicitSlice` and `ImplicitClip`).

Because `viskit_filters::Error` is an exhaustive public enum (ADR-0009), Stage 11 must
reuse existing `Error` variants rather than adding new variants so `1.x` semver
compatibility is preserved (`TESTING.md` V9).

On 2026-12-08, the owner approved proceeding into Stage 11.

## Decision

1. **`GradientFilter`**:
   - Computes spatial gradients of 1-component (3-comp output) or 3-component (9-comp
     Jacobian output) point arrays on `ImageData` (central/one-sided finite differences) and
     `UnstructuredGrid` (linear cell gradients averaged to points), with optional
     `Divergence`, `Vorticity` and `Q-criterion` outputs for 3-component vectors.
2. **`StreamTracer`**:
   - Integrates streamlines from caller-supplied seed points via fixed-step RK4 over
     `ImageData` with trilinear velocity interpolation, supporting `Forward`, `Backward` and
     `Both` directions, stopping at domain boundaries, zero/non-finite velocity or
     `max_steps` (CODING.md Rule 16), and outputting line `PolyData` with interpolated
     `point_data`.
3. **`ProbeFilter`, `PlotOverLine` and `ResampleToImage`**:
   - Sample `ImageData` fields via trilinear interpolation onto arbitrary points
     (`ProbeFilter`), a uniform line segment with `"arc_length"` (`PlotOverLine`), or a
     target `ImageData` grid (`ResampleToImage`), emitting a `U8` `"vtkValidPointMask"` array
     matching VTK's convention.
4. **Mesh processing and `Calculator`**:
   - `TransformFilter`: 4×4 affine point transform over `PolyData`, `UnstructuredGrid` and
     `ImageData`.
   - `AppendDatasets`: merges a `Vec<PolyData>` or `Vec<UnstructuredGrid>` into one dataset
     preserving common point and cell arrays.
   - `CleanPolyData`: merges duplicate points within a caller-set tolerance via
     deterministic quantized grid bucketing (`BTreeMap`) and drops collapsed cells.
   - `Connectivity`: labels connected components with `"RegionId"` (`I32`) on `point_data`
     and `cell_data` using an explicit BFS stack (CODING.md Rule 15).
   - `Smooth`: iterative double-buffered Laplacian smoothing over `PolyData`.
   - `Decimate`: deterministic vertex-clustering simplification over `PolyData`.
   - `Calculator`: non-recursive shunting-yard + RPN arithmetic evaluator (`+`, `-`, `*`,
     `/`, `^`, unary `-`, `abs`, `sqrt`, `sin`, `cos`) producing an `F64` point or cell
     array over `ImageData`, `UnstructuredGrid` and `PolyData`.
5. **Implicit-function cutting (`Sphere`, `Cylinder`, `ImplicitSlice`, `ImplicitClip`)**:
   - `Sphere` and `Cylinder` define signed distance fields (`ImplicitFunction`).
   - `ImplicitSlice` reuses `slice_mesh::contour_indexed_cells`; `ImplicitClip` evaluates
     the implicit function at vertices and delegates to `Clip`'s scalar clipping path.
6. **Semver compatibility**:
   - All Stage 11 APIs are strictly additive over `1.5.0` and reuse existing
     `viskit_filters::Error` variants.

## Consequences

- Complete fluid-flow, field-derivative, probing, mesh-cleanup, expression-evaluation and
  implicit-cutting pipelines run deterministically in pure Rust.
- `cargo-semver-checks` remains green against `v1.5.0`.
