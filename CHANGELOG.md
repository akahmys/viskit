# Changelog

Each version, newest first, with the stages it closed and every change that breaks a user
(TESTING.md V2, V3). A change to the VTK versions a writer writes or a reader accepts is
recorded here (V6).

## 2.0.0 (2026-12-22)

Upgrades `viskit-brodo` to `brodo` 3.0.0 and replaces overloaded `Error::NonFiniteBound`
uses in `viskit-filters` with dedicated typed error variants (ADR-0054). Raises MAJOR for
the breaking changes below (TESTING.md V2, V9). The minimum Rust version stays 1.98
(ADR-0005).

### Breaking

- `viskit-brodo` (and `viskit` with the `brodo` feature): upgraded `brodo` dependency from
  `1.2` to `3.0` (`brodo 3.0.0`, ADR-0054); public APIs (`to_multiblock`, `to_sparse`,
  `Blocks`, `Error::Grid`) now take and expose `brodo` 3.0 types.
- `viskit-filters`: added three variants to the non-exhaustive-free `Error` enum
  (`Error::InvalidExpression(String)`, `Error::InvalidTolerance(f64)`,
  `Error::InvalidRelaxation(f64)`), replacing `Error::NonFiniteBound` in `Calculator`,
  `CleanPolyData::tolerance` and `Smooth::new` (ADR-0054, CODING.md Rule 21).

## 1.8.1 (2026-12-22)

Maintenance and quality patch release following the post-1.8.0 refactoring pass. Nothing
breaks `1.8.0`'s public API (`cargo-semver-checks` passes against `v1.8.0`, TESTING.md V9).
The minimum Rust version stays 1.98 (TESTING.md V7).

### Fixed

- `viskit-filters`, `viskit-render`, `viskit`: eliminated all 18 Rule 22 clippy hits of
  wasted work (`or_fun_call`, `unnecessary_wraps`, `needless_pass_by_value`,
  `significant_drop_in_scrutinee`, `unused_self`, ADR-0050), simplified redundant guards in
  `edges.rs`, `lighting.rs`, `scene.rs`, `stream.rs`, `surface.rs`, `texture.rs` and
  `calculator::tokenize`, and achieved 0 missed mutants across the entire workspace.
- `viskit`: added `[package.metadata.docs.rs] all-features = true` so docs.rs documents
  optional `render` and `brodo` modules (ADR-0053).
- Updated `ARCHITECTURE.md`, `README.md`, crate READMEs (`viskit`, `viskit-io`,
  `viskit-filters`, `viskit-render`) and `python/README.md` to match stages 7–13.

### Tooling & Tests

- Added std-only benchmark harness (`crates/viskit-core/benches/harness/mod.rs`) and dated
  `Apple M5` baselines for `viskit-io`, `viskit-filters` and `viskit-render` (ADR-0051).
- Brought `python/` formatting, clippy, Rule 12/13 checks, `maturin` and `pytest` into the
  audit gate (ADR-0042, amended).
- Added mechanical gate checks for release tags (ADR-0049), working-tree personal secret
  scanning (ADR-0014, amended), S4 `brodo` isolation, S5 closing-keyword ban and V8
  crates.io/docs.rs metadata (ADR-0053), and tightened rule documents (ADR-0052).

## 1.8.0 (2026-12-08)

Closes stage 13, viskit-unique capabilities and Python parity (ROADMAP.md §2, ADR-0048).
Nothing breaks `1.7.0`'s public API (`cargo-semver-checks` passes against `v1.4.0`,
TESTING.md V9). The minimum Rust version stays 1.98 (ADR-0005).

### Added

- `viskit-filters`: `CsgOp`, `SparseCsg` (`Union`, `Intersection`, `Difference`) and
  `SparseGradient` operating directly on active 8³ leaves of `SparseVolume` in parallel via
  `rayon` without expanding background voxels (ADR-0048).
- `viskit-render`: native `DataObject::Sparse(SparseVolume)` support in
  `Actor::oblique_slice` and WebGPU compute-shader gradient magnitude filter
  `Renderer::compute_gradient_magnitude` (`compute_grad.wgsl`, ADR-0048).
- `viskit`: `viskit::live` module (`LiveError`, `load_vtk_bytes`, `LiveSession`) for
  memory-bounded browser/WASM VTK byte loading and zero-copy in-situ solver visualization
  backed by `viskit-pipeline` (ADR-0048).
- `python/`: bindings for Stage 9–12 filters (`extract_surface`, `triangulate`,
  `cell_data_to_point_data`, `point_data_to_cell_data`, `warp_by_vector`, `warp_by_scalar`,
  `poly_data_normals`, `extract_edges`, `gradient`, `stream_tracer`, `probe`,
  `plot_over_line`, `resample_to_image`, `transform`, `append_datasets`, `clean_poly_data`,
  `connectivity`, `smooth`, `decimate`, `calculator`) and render APIs (`Actor.lines`,
  `Actor.points`, `Actor.oblique_slice`, `Actor.volume`, `Actor.opacity`, `Actor.transform`,
  `Scene.pick`, `Scene.set_scalar_bar`, `Scene.set_axes_overlay`, ADR-0048).

## 1.7.0 (2026-12-08)

Closes stage 12, advanced `viskit-render` drawing (ROADMAP.md §2, ADR-0047). Nothing breaks
`1.6.0`'s public API (`cargo-semver-checks` passes against `v1.4.0`, TESTING.md V9). The
minimum Rust version stays 1.98 (ADR-0005).

### Added

- `viskit-render`: `ScalarBar` and `AxesOverlay` 2D screen-space overlays with crisp 5×7
  bitmap labels, `Actor::oblique_slice` for arbitrary-plane slicing, `Light` / `Material` /
  `Scene::add_light` / `Actor::material` / `Actor::transform`, `TransferFunction` and
  `Actor::volume` for WebGPU Direct Volume Rendering (`volume.wgsl`) over `ImageData` and
  `SparseVolume`, `Texture` and `Actor::textured` for `TCoords` mapping, and `Scene::pick`
  for exact `f64` CPU raycast picking (ADR-0047).

## 1.6.0 (2026-12-08)

Closes stage 11, flow, field analysis, sampling, mesh processing and implicit-function
filters (ROADMAP.md §2, ADR-0046). Nothing breaks `1.5.0`'s public API
(`cargo-semver-checks` passes against `v1.5.0`, TESTING.md V9). The minimum Rust version
stays 1.98 (ADR-0005).

### Added

- `viskit-filters`: `GradientFilter` (gradient, divergence, vorticity, Q-criterion),
  `StreamTracer` (RK4 streamline integration), `ProbeFilter`, `PlotOverLine`,
  `ResampleToImage`, `TransformFilter`, `AppendDatasets`, `CleanPolyData`, `Connectivity`,
  `Smooth`, `Decimate`, `Calculator` (non-recursive arithmetic evaluator), and
  `Sphere` / `Cylinder` with `ImplicitSlice` and `ImplicitClip` (ADR-0046).

## 1.5.0 (2026-12-08)

Closes stage 10, unstructured contouring, deformation, normals and edges (ROADMAP.md §2,
ADR-0045). Nothing breaks `1.4.0`'s public API (`cargo-semver-checks` passes against
`v1.4.0`, TESTING.md V9). The minimum Rust version stays 1.98 (ADR-0005).

### Added

- `viskit-filters`: `Contour` over `UnstructuredGrid` (all linear 3D cell types),
  `WarpByVector` and `WarpByScalar` over `PolyData`, `UnstructuredGrid` and `ImageData`,
  `PointDataToCellData` over `ImageData`, `UnstructuredGrid` and `PolyData`,
  `PolyDataNormals` (point and optional cell normals), and `ExtractEdges` over `PolyData`,
  `UnstructuredGrid` and `ImageData` — all deterministic in parallel via `rayon` and
  verified against VTK 9.7.2 (ADR-0045).
- `viskit-render`: smooth per-vertex headlight shading on lit triangle actors when active
  point `Normals` are present on `PolyData` (ADR-0045).

## 1.4.0 (2026-12-07)

Closes stage 9, surface extraction, triangulation, cell-to-point averaging and render
primitives (ROADMAP.md §2, ADR-0043, ADR-0044). Nothing breaks `1.3.0`'s public API
(`cargo-semver-checks` passes against `v1.3.0`, TESTING.md V9). The minimum Rust version
stays 1.98 (ADR-0005).

### Added

- `viskit-filters`: `ExtractSurface` over `UnstructuredGrid` and `ImageData` into `PolyData`,
  `Triangulate` over `PolyData` (reusing shared Newell-plane ear clipping in `grid.rs`), and
  `CellDataToPointData` over `ImageData`, `UnstructuredGrid` and `PolyData` — all
  deterministic in parallel via `rayon` and verified against VTK 9.7.2 (ADR-0043).
- `viskit-render`: `Actor::lines`, `Actor::lines_scalars`, `Actor::points` and
  `Actor::points_scalars` (screen-space quad expansion in `f64` NDC) plus `Actor::opacity`
  (back-to-front sorted alpha-blended pass after opaque geometry and marched isosurfaces;
  ADR-0044).

## 1.3.0 (2026-12-07)

Closes stage 8, Python bindings (ROADMAP.md §2, ADR-0042). Nothing breaks `1.2.0`'s
public Rust API (`cargo-semver-checks` passes against `v1.2.0`, TESTING.md V9). The
minimum Rust version stays 1.98 (ADR-0005).

### Added

- `python/`: standalone `pyo3` + `numpy` Python extension built with `maturin` (no C/C++
  build dependencies) exposing `viskit-core` (`ImageData`, `PolyData`, `UnstructuredGrid`,
  `MultiBlock`, `CellType` with 1-to-1 NumPy dtype exchange across all ten VTK scalar
  types), `viskit-io` (`read_vti`/`vtp`/`vtu`/`vtm`/`pvti`/`pvtp`/`pvtu`/`vtk` and
  `write_vti`/`vtp`/`vtu`/`vtm`), `viskit-filters` (`Threshold`, `Contour`, `Plane`,
  `Slice`, `Clip`, `Glyph`), `viskit-pipeline` (`Pipeline`) and headless `viskit-render`
  (`ColourMap`, `Camera`, `Actor`, `Scene`, `Renderer` returning RGBA8 `uint8` NumPy
  arrays), verified by a `pytest` suite against VTK 9.7.2 Python (ADR-0042).

## 1.2.0 (2026-12-07)

Closes stage 7, parallel and legacy VTK readers (ROADMAP.md §2, ADR-0041). Nothing breaks
`1.1.0`'s public API (`cargo-semver-checks` passes against `v1.1.0`, TESTING.md V9). The
minimum Rust version stays 1.98 (ADR-0005).

### Added

- `viskit-io`: parallel XML piece readers (`read_pvtu`, `read_pvtp`, `read_pvti`)
  returning a `MultiBlock` of named pieces under a shared allocation limit and strict
  parent-directory containment, with automatic origin shifting for non-zero starting
  `.vti` piece extents (docs/formats.md §9, ADR-0041).
- `viskit-io`: legacy `.vtk` reader (`read_vtk`) supporting versions `2.0` to `5.1`,
  `ASCII` and big-endian `BINARY`, both pre-5.1 (`CELLS`) and 5.1 (`OFFSETS`/
  `CONNECTIVITY`) cell layouts, `STRUCTURED_POINTS`, `POLYDATA` and `UNSTRUCTURED_GRID`,
  all ten VTK numeric types, and `SCALARS`, `VECTORS`, `NORMALS`, `TEXTURE_COORDINATES`,
  `TENSORS` and `FIELD` attributes (docs/formats.md §10, ADR-0041).

### Changed

- Expanded `viskit` facade crate README and root README with facade installation and
  feature documentation.

## 1.1.0 (2026-12-07)

Closes stage 6, facade and drawing usability (ROADMAP.md §2, ADR-0040). Nothing breaks
`1.0.0`'s public API (`cargo-semver-checks` passes against `v1.0.0`, TESTING.md V9). The
minimum Rust version stays 1.98 (ADR-0005).

### Added

- `viskit`: new top-level facade crate re-exporting `viskit::core` unconditionally,
  `io`, `filters` and `pipeline` by default, and opt-in `render` (`wgpu`) and `brodo`
  (64-bit targets only) features (ADR-0040).
- `viskit-render`: `ColourMap` presets (`viridis`, `plasma`, `coolwarm`, `grayscale`),
  active point-scalar colouring in `Actor::slice`, `Actor::scalars(poly, &map)` for active
  point/cell scalar colouring on `PolyData`, `Actor::lit(bool)` camera-headlight shading,
  `Camera::perspective`, and input-event-agnostic `OrbitController` (`orbit`, `pan`,
  `zoom`) shared across `examples/view.rs` and `examples/web.rs` (ADR-0040).

### Fixed

- `viskit-render`: clip projected triangles to the image in `f64` before rounding to
  `f32` so vertices beyond `f32`'s range (such as `1e39`) draw as computed instead of
  overflowing to infinity.
- Updated `brodo` in `Cargo.lock` to `1.4.0`.

## 1.0.0 (2026-12-06)

First stable release across all six workspace crates (`viskit-core`, `viskit-io`,
`viskit-brodo`, `viskit-filters`, `viskit-render`, `viskit-pipeline`), as decided by the
owner (ADR-0039). Semantic versioning and `cargo-semver-checks` (TESTING.md V2, V9) now
hold across all public APIs. The minimum Rust version stays 1.98 (ADR-0005).

### Breaking

- `viskit-render`: `Screen::resize` now returns `Result<(), Error>`, wrapping surface
  configuration in an error scope (and `Screen::resize_async` is added for async and
  WebAssembly callers). `Screen` chooses `Opaque` alpha mode when offered, falling back to
  the first offered mode or `Auto`.
- `viskit-io`: `write_vtm` refuses a path with no extension (where the dataset directory
  would share the `.vtm` file path) with `Error::PathName` before creating any directory.

### Changed

- All six crates carry crates.io `keywords` and `categories` metadata (TESTING.md V8),
  updated `Cargo.lock` (`pin-project-lite` 0.2.19), and cleaned internal allocations and
  duplication across the workspace.

## 0.6.1 (2026-12-06)

Fixes what a review of 0.6.0 found. The API is unchanged. The minimum Rust version stays
1.98 (ADR-0005).

- `viskit-core`: `ImageData::new` gives no point when any dimension is 0, whatever the
  order; `[usize::MAX, 2, 0]` was refused.
- `viskit-io`: the `Int32` indices a `.vtu` or `.vtp` reader widens to `i64` and the cell
  types it converts are counted against the limit before they are made, and a base64
  block's header is dropped in place, not copied; a `.vtu` of `Int32` cells allocated 1.48
  times the least limit it read under (docs/formats.md §7, ADR-0013).
- `viskit-filters`: `Glyph` no longer panics on a source cell of no point, which it copies
  for each instance as VTK 9.7.2 does; orients toward a vector near -X, such as
  `[-1, 1e-154, 0]`, which gave `NaN`; and keeps vectors of extreme length, such as
  `[1e200, 0, 0]`, which it dropped (ADR-0033). `Contour` skips a voxel with an infinite
  corner, which gave `NaN` points (ADR-0030).
- `viskit-render`: the isosurface march keeps the range it clamps a root to from inverting,
  where WGSL's `clamp` may give either bound.
- `viskit-pipeline`: `set_filter` and `set_input` refuse by `Error::TypeMismatch` a handle,
  of another pipeline, whose output kind is not the node's, as `set_filter`'s rustdoc
  promised.
- Breaking, for files alone, each refused as docs/formats.md §7 and §8 list: an
  uncompressed base64 block decoding to fewer bytes than its header declares; a point or
  cell array whose `NumberOfTuples` is not the piece's count; a cell array of more than one
  component; and a `.vtm`'s dataset reached outside its directory through a symbolic link.
  VTK 9.7.2 writes none of them.

## 0.6.0 (2026-11-29)

Closes stage 5, pipeline (ROADMAP.md §2). Nothing breaks a user. The minimum Rust version
stays 1.98 (ADR-0005).

- `viskit-pipeline`, a new crate providing a `slotmap`-backed, pull-based DAG of filters
  and `MultiBlock` fan-in nodes (ARCHITECTURE.md §7, ADR-0035):
  - Typed handles `Node<T>` (with opaque `NodeId`), `Dataset` trait (`ImageData`,
    `PolyData`, `UnstructuredGrid`, `SparseVolume`, `MultiBlock`, `DataObject`), `Request`,
    and `Error`.
  - `Pipeline` (`add_source`, `set_source`, `add_filter`, `set_filter`, `set_input` with
    explicit-stack cycle detection, `add_multiblock`, `remove`, `invalidate`, `revision`,
    `executions`, `update`, `update_object`, `update_all`).
  - Caching keyed by `(revision, input_output_revisions)` with explicit-stack topological
    level grouping, `rayon` parallel execution of stale independent branches within each
    level, and deterministic output across thread counts.

## 0.5.0 (2026-11-28)

Closes stage 4, filters (ROADMAP.md §2). Nothing breaks a user. The minimum Rust version
stays 1.98 (ADR-0005).

- `viskit-filters`, a new crate of deterministic parallel filters (`rayon`) implementing
  `Filter<Input>` (ARCHITECTURE.md §6):
  - `Threshold` (`between`, `below`, `above`, `PointMode`, `ScalarSource`, `invert`)
    extracts cells of an `UnstructuredGrid` or `ImageData` into an `UnstructuredGrid`
    (ADR-0029).
  - `Contour` (`value`, `values`) extracts triangle isosurfaces (`PolyData`) from 3D
    `ImageData` by clean-room Marching Cubes with Montani face disambiguation (ADR-0030).
  - `Plane` and `Slice` (`plane`, `offsets`) cut `ImageData`, `UnstructuredGrid` (all 14
    linear cell types) and `PolyData` along oriented planes into `PolyData` (ADR-0031).
  - `Clip` (`plane`, `scalar`, `invert`) extracts conforming half-space and point-scalar
    regions of `ImageData`, `UnstructuredGrid` and `PolyData` using Dompierre (1999)
    tetrahedralization and centroid frustums (ADR-0032).
  - `Glyph` (`new`, `scale_mode`, `scale_factor`, `orient`, `ScaleMode`, `VectorSource`)
    places scaled and shortest-arc `+X`-oriented source `PolyData` at kept points of
    `ImageData`, `UnstructuredGrid` and `PolyData` (ADR-0033).
  - `SparseToBlocks` (`new`, `origin`, `voxel_size`, `include_tiles`) expands a
    `SparseVolume` into a two-child `MultiBlock` (`"leaves"` and `"tiles"`) of `ImageData`
    cell-scalar blocks (ADR-0034).

## 0.4.0 (2026-11-22)

Closes stage 3, drawing (ROADMAP.md §2). The minimum Rust version stays 1.98 (ADR-0005).

- `viskit-render`, a new crate on wgpu 30: `Renderer::headless` draws a `Scene` of a
  parallel `Camera`, background and `Actor`s (flat `PolyData` triangles, ADR-0023;
  axis-aligned slices of `ImageData` or `MultiBlock` coloured by a `ColourMap`, ADR-0025;
  and ray-marched isosurfaces of a `SparseVolume`, ADR-0026) to an RGBA8 `Image`;
  `Screen` (`new`, `new_async`, `resize`, `draw`, `draw_async`) draws the same `Scene` to a
  `wgpu::SurfaceTarget` on desktop and in WebAssembly (ADR-0027, ADR-0028), with desktop
  (`view`) and browser (`web`) examples.
- `viskit-core`: `SparseVolume` and `Tile`, a sparse volume of `f32` scalars (leaves, tiles
  and background), held as `DataObject::Sparse` (ARCHITECTURE.md §5.4, ADR-0026).
- `viskit-brodo`: `to_sparse` converts a frozen `f32` brodo `GridView` to a `SparseVolume`
  without thawing (ARCHITECTURE.md §10, ADR-0026).
- Breaking: `viskit_core::DataObject` has a new variant, `Sparse(SparseVolume)`, and
  `viskit_core::Error` new variants for what `SparseVolume` and `Tile` refuse
  (ARCHITECTURE.md §5.4, ADR-0026).
- Breaking: `viskit_io::Error` has a new variant, `NotWritten`: `write_vtm` refuses a tree
  holding a `SparseVolume`, which no VTK file holds, before writing anything
  (docs/formats.md §6).

## 0.3.1 (2026-11-11)

Fixes 0.3.0's readers, which a file could make spend memory or time out of all
proportion to it, under any limit (SECURITY.md). The API is unchanged. The minimum Rust
version stays 1.98 (ADR-0005).

- `viskit-io`: before parsing, a reader refuses by `Error::Xml` a namespace declaration,
  elements nested more than 64 deep and an element of more than 64 attributes. The XML
  tree is counted against the limit as 16384 bytes plus 32 for each byte of its text, not
  4096 plus 32 (docs/formats.md §7, ADR-0013).
- Breaking, for files alone: a `.vtm` whose blocks nest so deep that its elements pass 64,
  which 0.3.0 read, is refused. VTK 9.7.2 writes none of the rest.

## 0.3.0 (2026-11-10)

Closes stage 2, brodo's grids (ROADMAP.md §2). Nothing breaks a user. The minimum Rust
version stays 1.98 (ADR-0005).

- `viskit-brodo`, a new crate on brodo 1.2: `to_multiblock` converts a frozen brodo grid,
  read without thawing, to a `MultiBlock` of `ImageData` leaves and tiles in index space,
  its values one array of cell data; `Blocks` gathers several fields on one topology into
  the same blocks, an array each (ARCHITECTURE.md §10, ADR-0018).

## 0.2.0 (2026-11-08)

Closes stage 1, the data model and VTK files (ROADMAP.md §2), `.pvd` held for a use and an
oracle. The minimum Rust version stays 1.98 (ADR-0005).

- `viskit-io`: `read_vtu`, `read_vtp` and `read_vti` read VTK's XML files in every
  encoding, header width, byte order and compression docs/formats.md §7 lists, under the
  limit `ReadOptions` sets (ADR-0013); VTK 9.7.2's versions 0.1 and 1.0 are accepted.
  `read_vtm` reads a `.vtm` and the datasets' files it names, within its directory
  (docs/formats.md §8).
- Breaking: `viskit_io::Error` has new variants for what a reader refuses (`Limit`,
  `NotUtf8`, `Xml`, `Unsupported`, `Missing`, `Invalid`, `Values`, `Dataset`), so a
  `match` over it that names every variant no longer compiles; `Error::Io` now names
  reading as well as writing.

## 0.1.0 (2026-11-07)

Closes stage 0, the map and the rules (ROADMAP.md §2), and holds what stage 1 has built
so far. The first release: nothing in it breaks a user, there being none before it. The
minimum Rust version is 1.98 (ADR-0005).

- `viskit-core`: the data model, `DataArray`, `Array`, `Points`, `Attributes`, `CellType`
  (VTK's linear cells, 1 to 14), `CellArray`, `ImageData`, `PolyData`, `UnstructuredGrid`,
  `MultiBlock` and `DataObject`, each refusing what would make it inconsistent.
- `viskit-io`: `write_vtu`, `write_vtp`, `write_vti` and `write_vtm`, VTK's XML formats as
  appended raw data with `UInt64` headers, uncompressed or by zlib or LZ4, as
  docs/formats.md §2 to §6 state; VTK 9.7.2 reads each back with the same values. Nothing
  is read yet, and `.pvd` is not written.
