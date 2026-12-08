# Roadmap

Where the work is, what is next, and what is still open. Rules are in the phase documents;
the design is in [ARCHITECTURE.md](ARCHITECTURE.md); versions are in
[CHANGELOG.md](CHANGELOG.md).

## 1. Status

Overwritten at the end of every unit of work (PLANNING.md §1). History is in git; what
each version holds is in CHANGELOG.md, and why in docs/adr/.

- **Done**: stages 0 to 13 (§2), each closed by a version: 0.1.0 to 0.6.0 for stages 0
  to 5, with the fixes 0.3.1 and 0.6.1; 1.0.0 (ADR-0039); and 1.1.0 to 1.8.0 for stages 6
  to 13, the last on 2026-12-08 (ADR-0048). Each version is tagged and released on
  GitHub with its CHANGELOG.md section as notes, read on 2026-12-08. On crates.io the
  seven crates stand at 1.8.0, read from its API on 2026-12-09; 1.4.0 to 1.7.0 were never
  published there.
- **Done, last**: on 2026-12-09, the gate checks each released version's tag (TESTING.md
  V4, ADR-0049), the first unit of the refactoring the owner approved that day, of the
  code, the rules, the tools and the documents. Before it, the owner published the seven crates' 1.8.0 to crates.io
  from the tag `v1.8.0`, in the layer order, by `cargo publish` (TESTING.md V4), after
  `cargo publish --workspace --dry-run` passed. On 2026-12-08, the tags `v1.5.0`, `v1.6.0` and `v1.7.0`, missing from
  their release commits, were pushed and released on GitHub, each once its commit's Actions
  run passed; 1.7.0's macOS job, cancelled twice for want of a runner, passed on its third
  attempt. The Low findings of the review of 0.6.0 were measured again on 1.8.0 by a probe
  outside the repository, in release builds: `write_vtm` refuses a path with no extension
  by `Error::PathName`, writing nothing; a triangle reaching `1e39` or `1e300` draws as one
  reaching `1e30`; `SparseVolume::new` on 65,536 leaves and no tile took 8 ms, where 0.6.0
  took 70 ms; and the rustdoc of `ScaleMode::Off`, `Screen` and `Error::TooLarge` says
  what the review asked.
- **Next**: the refactoring's second unit: the secret scan's sub-steps timed, and a scan
  another covers removed (ADR to be proposed); then lints, benchmarks, the Python bindings
  in the gate, the rules enforced by nothing, the rules' text, the scripts, the code and
  the documents, each unit's decision put to the owner.
- **Unresolved**: whether Antigravity runs both guards from `.agents/hooks.json`, whose
  commands assume the hook runs in `.agents/`, and refuses a denied command (ADR-0036,
  amended): its documentation does not say, and only the owner, in Antigravity, can
  measure it.
- **Unresolved**: `viskit-brodo`'s `Blocks::new` reads the view's regions and its `add`
  reads them again, read from the code on 2026-12-08; left for a use that measures it slow.
- **Unresolved**: the XML tree's count is measured on `roxmltree` 0.21.2, not proven; a
  test measures it again on each run, and the fuzzer's memory limit watches it.
- **Unresolved**: the Image-tier tests pass on GitHub Actions' Linux runner on Mesa's
  drivers, its one adapter, and on the macOS and Windows runners on the adapters wgpu
  chooses there; which adapter each is, the run does not print.

## 2. Stages

viskit grows by stages. Each stage is useful on its own, so that stopping after any of
them wastes nothing, and each starts only when a use asks for it (ARCHITECTURE.md §2, P1).
A stage's trigger says what use starts it; its exit says when it is done. Closing a stage
sets its version (TESTING.md V2), after the closing checks its checklist lists, which the
human chooses by its content (PLANNING.md §7, TESTING.md §2). Every stage closes with a
retrospective (PLANNING.md §7), as the owner asked on 2026-11-07.

### Stage 0 — the map and the rules

- [x] ARCHITECTURE.md: scope, principles, layout, layers, the data model, and the design
      of the held parts
- [x] The rules and the harness, adopted from brodo (ADR-0001), and the rules on sources
      (ADR-0002)
- [x] The owner accepts ADR-0001 and ADR-0002
- [x] The owner answers or defers the open questions (§3)
- [x] A remote on GitHub, and the gate's first run there read (TESTING.md §4)
- [x] The retrospective and refactoring (PLANNING.md §7): T15 (ADR-0011), PLANNING.md §6,
      item 8 (ADR-0012), the oracle's report of degenerate cells (ADR-0010)
- [x] The closing checks the owner chooses, T11's run; the version 0.1.0 (TESTING.md V2)

### Stage 1 — data model and VTK files

**Trigger**: writing VTK files from Rust that are smaller and faster than ASCII, and
reading them back.

- [x] `viskit-core`: `DataArray`, `Array`, `Attributes`, `CellArray`, `CellType`,
      `ImageData`, `PolyData`, `UnstructuredGrid`, `MultiBlock`, `DataObject`; the
      workspace's members turned to `crates/*` (ADR-0001)
- [x] docs/formats.md: each format below stated before its code (TESTING.md T13)
- [x] The VTK oracle: `scripts/audit/vtk_oracle.py`, the VTK version it names, and golden
      files written by VTK for the readers (T13)
- [x] `viskit-io`, writing: `.vtu`, `.vtp`, `.vti` as appended raw data, `UInt64`
      headers, uncompressed; then zlib and LZ4
- [x] `viskit-io`, reading: the same formats in `ascii`, `binary` and `appended`
      encodings, `UInt32` and `UInt64` headers, compressed or not, under a limit, each
      reading module listed in `UNTRUSTED_INPUT` (CODING.md Rule 3)
- [x] `.vtm`: written and read
- [ ] `.pvd`, held: VTK 9.7.2 neither reads nor writes it, so it waits for a use and an
      oracle (ADR-0010)
- [x] A fuzz target for each way a reader reads (TESTING.md T6); their 900 s run is a
      closing check the owner may choose
- [x] The retrospective and refactoring (PLANNING.md §7): each golden file held to what
      its name says (ADR-0010), the fuzzer's directories skipped by the secret scan
      (ADR-0014), a unit's mutants run before its commit (ADR-0015); nothing refactored
- [x] The closing checks the owner chooses, T6's, T7's and T11's runs; the version 0.2.0
      (TESTING.md V2)

**Exit**: every format in the list is written by viskit and read back by VTK with the same
values, and every golden file VTK wrote is read by viskit with the same values.

### Stage 2 — brodo's grids

**Trigger**: looking at brodo's grids in ParaView without expanding every voxel into a
cell, or reading them into viskit.

Opened by the owner on 2026-11-10, its prerequisite met by brodo 1.2.0's
`GridView::regions` (ADR-0016).

- [x] Q-007 answered: a grid converted to VTK's kinds, `DataObject::Sparse` held until
      drawing needs it (ADR-0017)
- [x] `viskit-brodo`: a `GridView` to a `MultiBlock` of `ImageData` leaves and tiles, read
      without thawing, in index space (ADR-0018), written as `.vtm`
- [x] Every field on one topology as an array of the same blocks (`Blocks`, ADR-0018)
- [x] A check that VTK's reading of the `.vtm` gives the voxel values brodo holds
- [x] The retrospective and refactoring (PLANNING.md §7): a unit ends by reading its push's
      run (ADR-0019), each crate's README in AGENTS.md's table, checked (ADR-0020), a design
      resting on an open question names it (ADR-0021), the hand mutant's command for
      `tests/` (ADR-0015); nothing refactored
- [x] The closing checks the owner chooses, T11's run; the version 0.3.0 (TESTING.md V2)

**Exit**: a grid of brodo's golden files written as `.vtm` and read back by VTK with every
value the same.

### Stage 3 — drawing

**Trigger**: a user asks for a viewer or for drawing to embed, or grids too large for
ParaView must be looked at.

Opened by the owner on 2026-11-13.

- [x] Q-008 and Q-009 answered (§3), by a spike: drawing held to what is computed without
      drawing, on lavapipe where no GPU is (ADR-0022)
- [x] `viskit-render`, headless first: `PolyData` drawn to an image, tested against
      golden images (TESTING.md §1, Image tier) (ADR-0023, ADR-0024)
- [x] A slice of an `ImageData` or a sparse volume, coloured by a colour map (ADR-0025)
- [x] An isosurface of a sparse volume by ray marching on the GPU (ADR-0026)
- [x] A windowed program, a thin user of the library (ADR-0027)
- [x] The same drawing in a browser through WebAssembly (ADR-0028)
- [x] The retrospective and refactoring (PLANNING.md §7): no rule changes; `ViewState`
      kept self-contained in each example; stale status text in README.md,
      ARCHITECTURE.md and ROADMAP.md updated
- [x] The closing checks the owner chooses, T11's run; the version 0.4.0 (TESTING.md V2)

**Exit**: a brodo cache file opened in the windowed program, its isosurface and a moving
slice drawn.

### Stage 4 — filters

**Trigger**: drawing or writing needs a dataset transformed first.

Opened by the owner on 2026-11-22.

- [x] `viskit-filters`: `Filter<Input>` trait and `Threshold` over `UnstructuredGrid` and
      `ImageData` (ADR-0029), deterministic in parallel via `rayon` and matched bit-for-bit
      against VTK 9.7.2's `vtkThreshold`
- [x] `viskit-filters`: `Contour` (clean-room Marching Cubes with Montani face
      disambiguation) over 3D `ImageData` into triangle `PolyData` (ADR-0030), deterministic
      in parallel via `rayon`, verified across all 256 masks, sphere SDF, 12³ noise grid,
      and interpolated attributes against VTK 9.7.2
- [x] `viskit-filters`: `Plane` and `Slice` over `ImageData`, `UnstructuredGrid` (all 14
      linear cell types) and `PolyData` into `PolyData` (ADR-0031), deterministic in
      parallel via `rayon` and matched against VTK 9.7.2's `vtkCutter`
- [x] `viskit-filters`: `Clip` over `ImageData`, `UnstructuredGrid` (all 14 linear cell
      types) and `PolyData` (ADR-0032), clean-room conforming Dompierre tetrahedralization and
      centroid frustums, deterministic in parallel via `rayon` and matched against VTK 9.7.2's
      `vtkTableBasedClipDataSet` and `vtkClipPolyData`
- [x] `viskit-filters`: `Glyph` over `ImageData`, `UnstructuredGrid` and `PolyData` into
      `PolyData` (ADR-0033), cancellation-free `+X` alignment, deterministic in parallel via
      `rayon` and matched against VTK 9.7.2's `vtkGlyph3D`
- [x] `viskit-filters`: `SparseToBlocks` expanding a `SparseVolume` into `"leaves"` and
      `"tiles"` `ImageData` blocks (ADR-0034), deterministic in parallel via `rayon` and
      matched by bits against VTK 9.7.2 via `.vtm`
- [x] Each deterministic, parallel inside, tested against VTK's filter of the same name
      where outputs are comparable
- [x] The retrospective and refactoring (PLANNING.md §7): no rule changes; shared geometry
      helpers extracted into `grid.rs` and `len_f64` into `gather.rs` with zero
      filter-to-filter imports, and `clip.rs` output buffers pre-sized
- [x] The closing checks the owner chooses, T11's run (`mutants.yml` run 46157838096,
      2,331 of 2,331 mutants reported, none missed); the version 0.5.0 (TESTING.md V2)

### Stage 5 — pipeline

**Trigger**: connecting filters by hand, and recomputing only what changed, becomes the
burden; or an interactive viewer needs it. Opened by the owner on 2026-11-29.

- [x] `viskit-pipeline` as ARCHITECTURE.md §7 designs it (ADR-0035)
- [x] The retrospective and refactoring (PLANNING.md §7): no rule changes; `run_task`
      returns `Arc<DataObject>` directly to avoid cloning invalidated source data
- [x] The closing checks the owner chooses, T11's run (local full-workspace run on
      2026-11-29: 2,424 of 2,424 mutants reported, none missed, 0 unresolved timeouts, 0
      exclusions in `.cargo/mutants.toml`); the version 0.6.0 (TESTING.md V2)

### Stage 6 — facade and drawing usability

**Trigger**: downstream users want a single `viskit` dependency and richer colour-mapped
and interactive drawing without breaking `1.0`'s API (TESTING.md V2, V9). Opened by the
owner on 2026-12-07.

- [x] Q-012 answered (§3) in ADR-0040: the `viskit` facade crate's feature set, preset
      colour maps and additive `viskit-render` APIs
- [x] `viskit` facade crate (`crates/viskit/`, ARCHITECTURE.md §4): re-exporting
      `viskit-core` and feature-gated `io`, `brodo`, `filters`, `render` and `pipeline`,
      with its `README.md`, `AGENTS.md` table row and layer entry (ADR-0040)
- [x] `viskit-render`: `ColourMap` presets and `Actor::slice` point-scalar colouring (ADR-0040)
- [x] `viskit-render`: scalar-coloured and camera-lit `PolyData` triangles, verified
      against `f64` reference checks and golden images (TESTING.md §1, Image tier;
      ADR-0040)
- [x] `viskit-render`: `Camera::perspective` and a small input-agnostic orbit/pan/zoom
      controller (ARCHITECTURE.md §9) shared by `examples/view.rs` and `examples/web.rs`
      (ADR-0040)
- [x] The retrospective and refactoring (PLANNING.md §7): no rule changes; removed dead
      perspective branch in `Camera::project` in favour of `Camera::depth` and
      `Camera::project_parallel`, and deduplicated `examples/view.rs` and `examples/web.rs`
      camera state via `OrbitController`
- [x] The closing checks the owner chooses, T11's run across all Stage 6 files
      (`colour.rs`, `slice.rs`, `scene.rs`, `camera.rs`, `controller.rs`: 0 missed
      mutants); the version `1.1.0` (TESTING.md V2)

**Exit**: a downstream crate depends only on `viskit` with default or selected features,
and headless and interactive viewers draw scalar-coloured surfaces, point-scalar slices
and perspective scenes verified against `f64` reference checks and golden images.

### Stage 7 — parallel and legacy VTK readers

**Trigger**: reading output from parallel solvers (`.pvtu`, `.pvtp`, `.pvti`) and legacy
`.vtk` files in pure Rust. Opened by the owner on 2026-12-07.

- [x] Q-013 answered (§3) in ADR-0041: parallel XML readers return a `MultiBlock` of
      pieces (`Source` as block name), and legacy `.vtk` uses a single `read_vtk` entry
      point
- [x] `docs/formats.md`: legacy `.vtk` (pre-5.1 and 5.1 cell layouts, ASCII and big-endian
      binary) stated in §10 and XML parallel pieces (`.pvtu`, `.pvtp`, `.pvti`) stated in
      §9 before code (TESTING.md T13, ADR-0041)
- [x] Golden files written by VTK (`scripts/audit/vtk_golden.py`) for legacy `.vtk` and
      parallel `.pvtu`/`.pvtp`/`.pvti` (TESTING.md T13)
- [x] `viskit-io`: legacy `.vtk` reader (`read_vtk`: `StructuredPoints`, `PolyData`,
      `UnstructuredGrid`, ASCII and big-endian binary, pre-5.1 and 5.1 cells) under
      caller-set allocation limits, listed in `UNTRUSTED_INPUT` (CODING.md Rule 3,
      ADR-0041)
- [x] `viskit-io`: parallel XML piece readers (`read_pvtu`, `read_pvtp`, `read_pvti`)
      under caller-set allocation limits, resolving piece paths strictly within the parent
      directory, listed in `UNTRUSTED_INPUT` (CODING.md Rule 3, ADR-0041)
- [x] Fuzz targets in `fuzz/` for every new reader entry point (`read_parallel`,
      `read_vtk`; TESTING.md T6)
- [x] The retrospective and refactoring (PLANNING.md §7): no rule changes; removed
      redundant `skip_optional_newline` and simplified `Cursor::next_line` via `splitn` in
      `legacy_values.rs`, and shared `resolve_in_dir` between `vtm.rs` and `parallel.rs`
- [x] The closing checks the owner chooses, T11's run across all Stage 7 files
      (`parallel.rs`, `vti.rs`, `legacy.rs`, `legacy_values.rs`: 0 missed mutants); the
      version `1.2.0` (TESTING.md V2)

**Exit**: every VTK-written legacy and parallel golden file is read by `viskit-io` with
the same values as VTK (TESTING.md T13), and every new fuzz target passes 900 s with no
finding (TESTING.md T6).

### Stage 8 — Python bindings

**Trigger**: using viskit's VTK I/O, filters, pipeline and headless WebGPU drawing from
Python and NumPy workflows. Opened by the owner on 2026-12-07.

- [x] Q-014 answered (§3) in ADR-0042: `pyo3` + `numpy` bindings live in `python/` as a
      standalone workspace built with `maturin`; `CODING.md` L1/L4 updated, `Rule 12` and
      `TESTING.md` V8 kept intact on `crates/`
- [x] Python extension exposing `viskit-core`, `viskit-io`, `viskit-filters`,
      `viskit-pipeline` and headless `viskit-render` with NumPy array interop
- [x] Python test suite comparing VTK XML round-trips against VTK's Python in
      `out/vtk-venv` (TESTING.md T13)
- [x] The retrospective and refactoring (PLANNING.md §7): no further rule changes; removed
      unused `PyArray2` import and dead helper from `python/src/arrays.rs` and added
      `python` to root `Cargo.toml` `exclude`
- [x] The closing checks the owner chooses; the version `1.3.0` (TESTING.md V2)

**Exit**: a wheel built from source installs into Python, reads and writes VTK XML files
matching VTK's Python, runs filters and renders headless images to NumPy arrays.

### Stage 9 — surface extraction, triangulation, cell-to-point and render primitives

**Trigger**: rendering `UnstructuredGrid` and cell-centred datasets end-to-end, plus drawing
2D slices, wireframes, point clouds and translucent boundaries. Opened by the owner on
2026-12-07 (ADR-0043, ADR-0044).

- [x] `viskit-filters`: `ExtractSurface` over `UnstructuredGrid` and `ImageData` into
      `PolyData` (ADR-0043), deterministic in parallel via `rayon`, verified against VTK
      9.7.2's `vtkDataSetSurfaceFilter`
- [x] `viskit-filters`: `Triangulate` over `PolyData` into triangle `PolyData` (ADR-0043),
      deterministic in parallel via `rayon`, verified against VTK 9.7.2's `vtkTriangleFilter`
- [x] `viskit-filters`: `CellDataToPointData` over `ImageData`, `UnstructuredGrid` and
      `PolyData` (ADR-0043), deterministic in parallel via `rayon`, verified against VTK
      9.7.2's `vtkCellDataToPointData`
- [x] `viskit-render`: `Actor::lines`, `Actor::lines_scalars`, `Actor::points`,
      `Actor::points_scalars` (screen-space quad expansion) and `Actor::opacity`
      (back-to-front alpha-blended pass; ADR-0044), verified by `f64` reference checks and
      golden PNGs (TESTING.md §1, Image tier)
- [x] The retrospective and refactoring (PLANNING.md §7): no rule changes; shared
      `ear_clip_polygon` in `grid.rs`, removed redundant core-invariant guards in
      `cell_to_point.rs` and `surface.rs`, simplified screen-space line offset math in
      `primitives.rs`, and reused `Error::ParallelScale` to keep `viskit_render::Error`
      `1.x` semver-compatible (ADR-0044)
- [x] The closing checks the owner chooses, T11's run (`triangulate.rs` + `cell_to_point.rs`:
      147/147 mutants caught, 0 missed; full workspace compliance gate and VTK 9.7.2 oracles
      passing); the version `1.4.0` (TESTING.md V2)

**Exit**: an `UnstructuredGrid` or cell-centred `ImageData` passes through
`CellDataToPointData` / `ExtractSurface` / `Triangulate` and renders with opaque and
translucent triangles, lines and points matching VTK 9.7.2 and `f64` reference checks.

### Stage 10 — unstructured contouring, deformation, normals and edges

**Trigger**: extracting isosurfaces from unstructured meshes, deforming meshes by fields,
computing smooth vertex normals and rendering wireframe edges. Opened by the owner on
2026-12-08.

- [x] `viskit-filters`: `Contour` over `UnstructuredGrid` (all five linear 3D cell types),
      deterministic in parallel via `rayon`, verified against VTK 9.7.2
- [x] `viskit-filters`: `WarpByVector` and `WarpByScalar` over `ImageData`,
      `UnstructuredGrid` and `PolyData`, verified against VTK 9.7.2
- [x] `viskit-filters`: `PointDataToCellData` over `ImageData`, `UnstructuredGrid` and
      `PolyData`, verified against VTK 9.7.2
- [x] `viskit-filters`: `PolyDataNormals` (area/angle-weighted vertex normals) and smooth
      normal shading in `viskit-render`, verified against VTK 9.7.2
- [x] `viskit-filters`: `ExtractEdges` over `PolyData`, `UnstructuredGrid` and `ImageData`
      into line `PolyData`, verified against VTK 9.7.2
- [x] The retrospective and refactoring (PLANNING.md §7): shared `contour_indexed_cells`
      in `slice_mesh.rs` between `Slice` and `Contour` with zero duplicated marching code
- [x] The closing checks the owner chooses, full compliance gate and VTK 9.7.2 oracles;
      the version `1.5.0` (TESTING.md V2)

**Exit**: unstructured meshes contour, deform, compute smooth normals and extract wireframe
edges matching VTK 9.7.2 and render cleanly through `viskit-render`.

### Stage 11 — flow, field analysis, sampling and mesh processing filters

**Trigger**: fluid-flow streamlines, field derivatives, line/grid probing, implicit-function
cutting and general mesh cleanup/simplification. Opened by the owner on 2026-12-08.

- [x] `viskit-filters`: `GradientFilter` (gradient, divergence, vorticity and Q-criterion)
      over `ImageData` and `UnstructuredGrid`, verified against VTK 9.7.2
- [x] `viskit-filters`: `StreamTracer` (RK4 streamline integration from seed points) into
      line `PolyData`, verified against VTK 9.7.2
- [x] `viskit-filters`: `ProbeFilter`, `PlotOverLine` and `ResampleToImage`, verified
      against VTK 9.7.2
- [x] `viskit-filters`: `TransformFilter`, `AppendDatasets`, `CleanPolyData`,
      `Connectivity`, `Smooth`, `Decimate` and `Calculator`, verified against VTK 9.7.2
- [x] `viskit-filters`: implicit-function (`Sphere`, `Cylinder`) `Slice` and `Clip`,
      verified against VTK 9.7.2
- [x] The retrospective and refactoring (PLANNING.md §7): reused `trilinear_sample` across
      `StreamTracer`/`ProbeFilter`/`PlotOverLine`/`ResampleToImage` and
      `contour_indexed_cells`/`Clip` for `ImplicitSlice`/`ImplicitClip`
- [x] The closing checks the owner chooses, full compliance gate and VTK 9.7.2 oracles;
      the version `1.6.0` (TESTING.md V2)

**Exit**: flow analysis, probing, mesh processing and implicit-function cutting filters run
deterministically in parallel and match VTK 9.7.2.

### Stage 12 — advanced `viskit-render` drawing

**Trigger**: publication-grade overlays, oblique slicing, full lighting/materials, direct
volume rendering and interactive picking. Opened by the owner on 2026-12-08.

- [x] `viskit-render`: 2D overlays (`ScalarBar` colour legend, axes indicator and crisp
      bitmap labels)
- [x] `viskit-render`: oblique-plane slicing (`Actor::oblique_slice`) over `ImageData` and
      `MultiBlock`
- [x] `viskit-render`: multiple scene lights, per-actor materials and rigid/affine
      transforms
- [x] `viskit-render`: transfer-function Direct Volume Rendering (DVR) for `ImageData` and
      `SparseVolume` on WebGPU
- [x] `viskit-render`: texture mapping (`TCoords`) and CPU/raycast point & cell picking
- [x] The retrospective and refactoring (PLANNING.md §7): extracted `Gpu::draw_batch` and
      `Scene::collect_projected`, keeping `viskit_render::Error` `1.x` semver-compatible
- [x] The closing checks the owner chooses, full compliance gate and Metal GPU tests;
      the version `1.7.0` (TESTING.md V2)

**Exit**: scenes render with colour bars, oblique slices, multi-light shaded materials,
direct volume rendering, textures and picking verified by `f64` reference checks and golden
images.

### Stage 13 — viskit-unique capabilities and Python parity

**Trigger**: leveraging viskit's Pure Rust, WebAssembly/WebGPU, memory-bounded I/O and
native `SparseVolume` architecture for workflows VTK cannot serve cleanly. Opened by the
owner on 2026-12-08.

- [x] Zero-backend browser VTK viewer (WASM + WebGPU): drag-and-drop `.vtu`/`.vtp`/`.vti`/
      `.vtk` under caller-set memory limits (`ReadOptions`), running filters and WebGPU
      rendering entirely client-side with a reusable JS/TS package API (`viskit::live::load_vtk_bytes`)
- [x] Native `SparseVolume` GPU oblique slicing and cell-expansion-free sparse CSG boolean
      and gradient operators (without expanding voxels into dense cells)
- [x] In-situ zero-copy live viewer helper for Rust solvers (`Arc`-backed dataset swap into
      `viskit-pipeline` and `Screen` with deterministic diff-only recomputation via `LiveSession`)
- [x] WebGPU compute-shader filter prototype (`Renderer::compute_gradient_magnitude` via
      `compute_grad.wgsl`)
- [x] `python/`: expose Stage 9–12 filters and render APIs with NumPy interop
- [x] The retrospective and refactoring (PLANNING.md §7): split `compute.rs` into focused
      input packing, resource creation and readback helpers; kept all existing crate error
      enums `1.x` semver-compatible
- [x] The closing checks the owner chooses, full compliance gate and GPU tests; the version
      `1.8.0` (TESTING.md V2)

**Exit**: a browser opens local VTK files safely in WASM + WebGPU with no server, sparse
volumes slice and combine natively without voxel expansion, Rust solvers stream live frames
zero-copy, and Python exposes all Stage 9–13 APIs.

### Later, unordered

- VTKHDF, after an exception to CODING.md Rule 12 for HDF5
- Higher-order cells and polyhedra
- `.pvd` time series, once an oracle exists
- `RectilinearGrid`, `StructuredGrid` and `Table`

## 3. Open questions

Each is answered by a measurement or the owner's decision, recorded in an ADR (PLANNING.md
§2), never by an implementation.

None.

Answered: how much of brodo's process viskit adopts, all of it (ADR-0001); Q-001, points
`f32` or `f64` as given (ADR-0003); Q-002, cell indices `i64` in memory (ADR-0004); Q-003,
the minimum Rust version 1.98 (ADR-0005); Q-004, linear cells until a use needs more
(ADR-0006); Q-005, MIT OR Apache-2.0 (ADR-0007); Q-006, `viskit-io` reading into viskit's
types only (ADR-0008); Q-007, a brodo grid converted to VTK's kinds, not held as a dataset
until drawing needs one (ADR-0017); Q-008 and Q-009, drawing held to what is computed
without drawing, on lavapipe where no GPU is (ADR-0022); Q-010 and Q-011, a sparse volume
found through a hash of regions of 128 and marched in f32 to within 1e-2 voxel of f64
(ADR-0026); Q-012, the `viskit` facade crate defaults (`io`, `filters`, `pipeline`), four
`ColourMap` presets, `Actor::scalars` + `.lit(bool)`, point-scalar slicing,
`Camera::perspective` and shared `OrbitController` (ADR-0040); Q-013, parallel XML readers
return `MultiBlock` of named pieces without merging, and legacy `.vtk` uses `read_vtk`
(ADR-0041); Q-014, `pyo3` + `numpy` Python bindings live in `python/` outside the crates.io
workspace and build wheels with `maturin` (ADR-0042).

## 4. Requests

Features asked for outside ARCHITECTURE.md §1's scope (AGENTS.md S4), and issues the owner
approved (S5). None.
