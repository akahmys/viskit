# ADR-0033: `Glyph` places oriented and scaled source geometry at points

- **Status**: Accepted
- **Date**: 2026-11-23

## Context

Stage 4 of [ROADMAP.md](../../ROADMAP.md) §2 lists `glyph` as the next candidate filter in
`viskit-filters` after `Threshold` (ADR-0029), `Contour` (ADR-0030), `Slice` (ADR-0031) and
`Clip` (ADR-0032). Filtering and rendering pipelines need a way to place scaled, oriented
marker geometry (arrows, cones, spheres, markers) at every point of an `ImageData`,
`UnstructuredGrid` or `PolyData` dataset.

What was measured on VTK 9.7.2 (`out/vtk-venv/bin/python`) on 2026-11-23 using
`vtkGlyph3D`:

- **Scaling, orientation and zero vectors**: on a 4-point `PolyData` with scalars
  `[2.0, 0.5, 1.0, -1.0]` and vectors `[(0,2,0), (-3,0,0), (0,0,0), (1,1,1)]`,
  `VTK_SCALE_BY_SCALAR`, `VTK_SCALE_BY_VECTOR` and `VTK_DATA_SCALING_OFF` scaled source
  geometry by scalar, vector norm and `ScaleFactor` respectively; when `Orient=True` and
  a vector was `(0, 0, 0)` without vector-magnitude scaling (`pt2`), VTK kept identity
  orientation.
- **Rotation matrix and `+X` roll discontinuity**: evaluating `vtkGlyph3D` on unit basis
  inputs revealed VTK uses a 180° bisector reflection (`2 h h^T - I`) aligning `+X` with
  `v/|v|`, which agrees with shortest-arc rotation up to a roll around `v` (`det = +1`)
  except for an abrupt 180° roll jump near `+X` between `diag(1, -1, -1)` and `I`.
- **Cells and attributes**: VTK grouped replicated `verts`, `lines` and `polys` across all
  glyph instances (`verts = 2, lines = 2, polys = 2` for 2 points), replicated `point_data`
  across glyph vertices, and dropped `cell_data`. Under `ScaleMode::Scalar` with negative
  scalars or `ScaleMode::VectorMagnitude` on `(0, 0, 0)`, VTK emitted inverted or
  zero-area collapsed cells.

## Decision

The owner accepted all six design points on 2026-11-23:

1. **API and configuration.** [`Glyph`](../../crates/viskit-filters/src/glyph.rs) is
   constructed from a template source `PolyData` via `Glyph::new(source)` (defaulting to
   [`ScaleMode::Off`](../../crates/viskit-filters/src/glyph.rs), `scale_factor = 1.0`, and
   `orient = None`), configured with `.scale_mode(ScaleMode)` (`Off`,
   `Scalar(ScalarSource)` refusing `Association::Cell` via
   `Error::UnsupportedAssociation`, or `VectorMagnitude` requiring `orient` via
   `Error::VectorMagnitudeWithoutOrient`), `.scale_factor(f64)` (refusing non-finite values
   with `Error::NonFiniteScaleFactor`), and `.orient(Option<VectorSource>)`
   (`ActiveVectors`, `ActiveNormals`, or `Named(String)`, refusing missing arrays or
   component counts != 3 with `Error::MissingActiveVectors`, `Error::MissingActiveNormals`,
   `Error::MissingArray`, or `Error::VectorComponents`).
2. **Supported datasets and precision.** `Glyph` implements
   `Filter<ImageData, Output = PolyData>` (`F64` output points, handling 3D–0D, negative
   spacing and empty grids), `Filter<UnstructuredGrid, Output = PolyData>` and
   `Filter<PolyData, Output = PolyData>` (preserving input `F32` or `F64` point storage).
   Array and option validation always runs before empty-input or empty-source early exit.
3. **Smooth shortest-arc rotation.** Rather than VTK's bisector 180° reflection, viskit
   uses shortest-arc Rodrigues rotation mapping `+X` onto `v/|v|` (and 180° around `+Y`,
   `diag(-1, 1, -1)`, at `-X`), eliminating VTK's roll discontinuity near `+X` while
   remaining geometrically identical to VTK for axisymmetric sources (cones, arrows,
   spheres). Zero vectors keep identity orientation when `scale > 0.0`.
4. **Non-finite and non-positive-scale skipping.** Points with non-finite coordinates,
   vectors, or scales, and points whose final scale `<= 0.0`, are skipped cleanly in
   ascending point order without emitting degenerate or inverted cells.
5. **Topology, attribute replication and determinism.** Template `verts`, `lines`, `polys`
   and `strips` replicate across kept instances in VTK `verts`/`lines`/`polys`/`strips`
   bucket order with contiguous vertex offsets; input `point_data` (all ten element types
   and all five active roles) replicates per vertex; source `cell_data` replicates per
   bucket; input `field_data` is shared via `Arc`. Transforms, replication and attribute
   gathers run deterministically in parallel via `rayon`.
6. **Verification.** Unit tests verify rotation orthogonality, `det = +1`, `+X` continuity
   and validation errors; integration tests cover all three datasets, `F32`/`F64`, negative
   spacing, skipping rules, all ten element types, all four source buckets, empty inputs
   and thread-count determinism; VTK 9.7.2 oracle tests match axisymmetric glyphs against
   `vtkGlyph3D` and `scripts/audit/vtk_oracle.py`; T8 renders a 3D swirl vector field
   offscreen for visual inspection; T3 verifies five hand-applied defects; T11 clears all
   mutants across changed source files with zero `.cargo/mutants.toml` exclusions.

## Consequences

- `viskit-filters` gains [`Glyph`](../../crates/viskit-filters/src/glyph.rs),
  [`ScaleMode`](../../crates/viskit-filters/src/glyph.rs), and
  [`VectorSource`](../../crates/viskit-filters/src/glyph.rs).
- Users receive clean, positive-scale, non-degenerate `PolyData` glyphs without roll jumps
  near `+X`, while matching VTK `vtkGlyph3D` on axisymmetric vector and scalar glyphs.
