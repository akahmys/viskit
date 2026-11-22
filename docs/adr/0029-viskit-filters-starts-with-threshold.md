# ADR-0029: `viskit-filters` starts with `Threshold` over `UnstructuredGrid` and `ImageData`

- **Status**: Accepted
- **Date**: 2026-11-22

## Context

Stage 4 of [ROADMAP.md](../../ROADMAP.md) §2 introduces `viskit-filters`, pure functional
filters running in parallel inside with deterministic output and tested against VTK's
filter of the same name where outputs are comparable. [ARCHITECTURE.md](../../ARCHITECTURE.md)
§4 places `viskit-filters` above `viskit-core` alone and §6 sketches the `Filter` trait,
naming slice, threshold, contour, and sparse-to-blocks among candidates.

What was read and measured on 2026-11-22:

- **`rayon` 1.12.0** was already present in `Cargo.lock` through `brodo` 1.2.0 (`MIT OR
  Apache-2.0`, `rust-version = "1.80"`, pure Rust depending on `either`, `rayon-core`,
  `crossbeam-deque`, and `crossbeam-utils` with no C or C++ build step). Per its
  `README.md`, when targeting `wasm32-unknown-unknown` without multithreading adapters,
  `rayon` falls back to sequential iteration and compiles without source changes.
- **VTK 9.7.2's `vtkThreshold`** was run through `out/vtk-venv/bin/python` on
  `vtkUnstructuredGrid` and `vtkImageData` datasets across modes, boundary values, `NaN`,
  zero-point cells, `Int64` precision, active attributes, point compaction, and image
  dimensions:
  - `THRESHOLD_BETWEEN` (`lower <= v <= upper`), `THRESHOLD_LOWER` (`v <= lower`), and
    `THRESHOLD_UPPER` (`v >= upper`) all include endpoints. A `NaN` fails every predicate
    and is kept when `Invert` is true because `Invert` negates the per-cell decision.
  - On point scalars, `AllScalars` defaults to true (all cell vertices pass) and false
    selects cells where any vertex passes; `Invert` negates that per-cell result.
  - A variable-length cell with zero points (`VTK_POLYGON` of 0 points) is always dropped
    for both point and cell scalars and under both `Invert = false` and `Invert = true`.
  - Surviving cells keep ascending original cell order; surviving points are compacted to
    only referenced points in ascending original point index order, with connectivity
    remapped.
  - Integer values including `Int64` (`2^53` and `2^53 + 1` against `[2^53, 2^53]`) are
    converted to `f64` for comparison.
  - On non-empty outputs, all five active attributes (`Scalars`, `Vectors`, `Normals`,
    `TCoords`, `Tensors`) on point and cell data and `FieldData` are preserved; when zero
    cells survive, VTK retains point and cell array definitions with zero tuples and
    clears active attribute markers.
  - `vtkImageData` produces `Voxel` (3D), `Pixel` (2D in xy, xz, or yz), `Line` (1D), or
    `Vertex` (0D) cells in ascending cell index order, and outputs `Float64` point
    coordinates when `SetOutputPointsPrecision(DOUBLE_PRECISION)` is selected.

## Decision

The owner approved starting Stage 4 with `viskit-filters` and accepted the six design
points on 2026-11-22:

1. **Crate, governance settings, and `Filter` trait.** `crates/viskit-filters` joins the
   workspace and `scripts/audit/project.py`'s `LAYERS` (between `viskit-brodo` and
   `viskit-render`) and `WASM_CRATES`. It depends on `viskit-core`, `rayon = "1.12"`, and
   `thiserror` (with `viskit-io` as a dev-dependency for Oracle tests). Because
   ARCHITECTURE.md §6's earlier sketch had `Input` as an associated type—which in Rust
   allows only one `impl Filter` per struct—`lib.rs` and ARCHITECTURE.md §6 parameterize
   `pub trait Filter<Input>: Send + Sync + 'static { type Output; fn execute(&self, input: &Input) -> Result<Self::Output, Error>; }`,
   as approved by the owner on 2026-11-22, so one filter type implements `Filter` for
   multiple dataset kinds.
2. **Inputs and output of `Threshold`.** `Threshold` implements
   `Filter<UnstructuredGrid, Output = UnstructuredGrid>` and
   `Filter<ImageData, Output = UnstructuredGrid>`. `UnstructuredGrid` preserves
   point element precision (`F32` or `F64`, ADR-0003) including on empty output; `ImageData`
   outputs `F64` points (matching `origin` and `spacing`) and `Voxel`, `Pixel`, `Line`, or
   `Vertex` cells matching the non-singleton axes. `PolyData` input is held until a use
   needs it.
3. **Predicates, inversion, and edge cases.** Avoiding sentinel infinities (CODING.md
   Rule 5), `Threshold` provides `Threshold::between(source, lower, upper)`,
   `Threshold::below(source, upper)`, and `Threshold::above(source, lower)`, returning typed
   errors for non-finite bounds or `lower > upper`. `.invert(bool)` defaults to `false` and
   negates the per-cell decision; `NaN` fails every range predicate and zero-point cells
   are always dropped, matching VTK 9.7.2.
4. **Scalar selection and point scalar mode.** Avoiding silent fallbacks (CODING.md
   Rule 21), `ScalarSource::Active(Association)` or `ScalarSource::Named(Association, String)`
   names the association and array explicitly. All 10 `DataArray` element types are read as
   `f64`; only single-component arrays are accepted, refusing missing active scalars,
   missing named arrays, and multi-component arrays with typed errors. `.point_mode(PointMode)`
   defaults to `PointMode::All` and supports `PointMode::Any`.
5. **Output layout, attributes, and parallel determinism.** Surviving cells remain in
   ascending cell index order and surviving points are compacted in ascending original point
   index order. All arrays and all five active attribute roles on `point_data` and
   `cell_data` are gathered onto the surviving points and cells (preserving array metadata
   and active roles even when zero cells survive), and `field_data` is shared via `Arc`
   (ARCHITECTURE.md §2, P2). Cell evaluation and tuple gathering run in parallel with
   `rayon`, producing bit-identical output independent of thread count.
6. **Verification.** Unit, integration, thread-count determinism (1 vs 4 threads), and
   Oracle-tier tests (bit-exact comparison against VTK 9.7.2 `vtkThreshold` via
   `scripts/audit/vtk_oracle.py`), plus T3 mutation checks, per-file T11 mutation testing
   (ADR-0015), WebAssembly build checks, and the full audit gate.

## Consequences

`viskit-filters` becomes the fifth member of `LAYERS` and the fourth member of
`WASM_CRATES`, adding `rayon = "1.12"` and `viskit-filters` to root `[workspace.dependencies]`.
`ARCHITECTURE.md` §4 and §6 reflect `viskit-filters` as built in part, `AGENTS.md` links
`crates/viskit-filters/README.md`, `PROVENANCE.md` records `VTK-THR` and the new source
files, and Stage 4 opens in `ROADMAP.md`. Subsequent Stage 4 filters (contour, slice, clip,
glyph, sparse-to-blocks) will build on the same crate and `Filter` trait.
