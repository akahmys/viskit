# Roadmap

Where the work is, what is next, and what is still open. Rules are in the phase documents;
the design is in [ARCHITECTURE.md](ARCHITECTURE.md); versions are in
[CHANGELOG.md](CHANGELOG.md).

## 1. Status

Overwritten at the end of every unit of work (PLANNING.md §1). History is in git.

- **Done**: `viskit-io` writes `.vtu`, `.vtp`, `.vti` and `.vtm`, appended raw, `UInt64`
  headers, uncompressed or by zlib or LZ4 as `WriteOptions` say (docs/formats.md §2 to
  §6), and VTK 9.7.2 reads each back with every value the same, by
  `scripts/audit/vtk_oracle.py`, which the gate runs on the owner's machine and which now
  fails on any error or warning VTK gives (ADR-0010). Compression rests on `miniz_oxide`
  and `lz4_flex`, pure Rust and without `unsafe`; `lz4_flex` has no acceleration to set,
  so LZ4's pieces differ in size from VTK's, not in what they hold.
- **Done, last**: stage 0's retrospective (PLANNING.md §7). It added TESTING.md T15,
  test data that tells apart what a test could confuse (ADR-0011); PLANNING.md §6, item
  8, a question to the owner citing what it rests on (ADR-0012); and the oracle's report
  of cells collapsed or inside out, which no test expects (ADR-0010). The XML writers
  share one line helper.
- **Done, closing stage 0**: T11's run, the closing check the owner chose (T6 and T7 had
  nothing to run: no reader, no `unsafe` path), passed on 2026-11-07: 198 mutants, 167
  caught, 31 unviable, none missed, in 84 s. Its first run had missed 37 and timed out on
  1, viskit-core's tests reading back little of what its types were given; each was
  killed by a test, and the `.vtm` walk's frames became iterators, leaving no index a
  mutant could stop.
- **Done, last**: 0.1.0, closing stage 0 (CHANGELOG.md): its commit 0cc5948 passed the gate
  on the owner's machine and every job on GitHub Actions, and carries the tag `v0.1.0`,
  released on GitHub on 2026-11-07 with its CHANGELOG.md section as notes (TESTING.md V4).
- **Done, last**: reading `.vtu`, `.vtp` and `.vti` (docs/formats.md §7, ADR-0013):
  `read_vtu`, `read_vtp` and `read_vti` under the limit `ReadOptions` sets, through
  `roxmltree` and `base64`, the module `crates/viskit-io/src/read/` listed in
  `UNTRUSTED_INPUT`. The 72 golden files `scripts/audit/vtk_golden.py` had VTK 9.7.2 write
  (ADR-0010) are each read with the values VTK reads, by a test that needs no VTK; a fuzz
  target per reader ran 60 s with no finding, and the Miri test of `memchr`'s path passed,
  on 2026-11-07, and every mutant of `read/` is caught. VTK 9.7.2 writes names unescaped, and infinite or subnormal values in
  ascii, that it cannot read back itself, so the golden files hold none of them.
- **Done, last**: reading `.vtm` (docs/formats.md §8): `read_vtm` reads a tree and each
  dataset's file it names under one limit, a path refused that leaves the `.vtm` file's
  directory; the two golden trees VTK 9.7.2 wrote are read as VTK reads them, its fuzz
  target ran 60 s, and every mutant of `read/` is caught, on 2026-11-07.
- **Done, last**: stage 1's retrospective (PLANNING.md §7), on 2026-11-08. `vtk_golden.py`
  fails unless each golden file declares what its name says, as the `Int32` cells had
  passed while written `Int64` (ADR-0010); the secret scan skips `fuzz/corpus/`,
  `fuzz/artifacts/` and `fuzz/coverage/`, as the fuzzer's inputs had failed it, and
  `paths.py` holds them to `.gitignore` (ADR-0014); a unit's mutants run before its commit
  (TESTING.md T11, ADR-0015). Every item of stage 1 is done.
- **Done, closing stage 1**: the closing checks the owner chose, all three, passed on
  2026-11-08. T7: `miri_a_file_of_each_encoding_is_parsed_and_read` under Stacked Borrows,
  on `rustc 1.99.0-nightly (0e29c21d9 2026-07-21)`. T11: 369 mutants, 305 caught, 64
  unviable, none missed, in 4 min 46 s. T6: each of the four targets ran 900 s, seeded with
  the golden files, with no finding: `read_vtu` 24912716 runs, `read_vtp` 23153959,
  `read_vti` 27294461, `read_vtm` 13804383.
- **Done, last**: 0.2.0, closing stage 1 (CHANGELOG.md): its commit d807c5c passed the gate
  on the owner's machine and every job on GitHub Actions, and carries the tag `v0.2.0`,
  released on GitHub on 2026-11-08 with its CHANGELOG.md section as notes (TESTING.md V4).
- **Done, last**: Stage 2 opened on brodo 1.2.0 (ADR-0016), and Q-007 answered: a grid
  converted to VTK's kinds, `DataObject::Sparse` held until drawing needs it (ADR-0017).
- **Done, last**: `viskit-brodo` (ADR-0018): `to_multiblock` turns a `GridView` into a
  `MultiBlock` of `leaves` and `tiles`, each an `ImageData`, in index space, reading where
  they lie by `GridView::regions` without thawing. Every leaf voxel and tile is held to
  brodo's own `GridView::get`, for `f32`, `f64`, `u8`, `u32` and `[f64; 3]`, and the result
  is written as `.vtm` and read back the same. brodo is a dependency without its default
  `mmap`.
- **Done, last**: every field on one topology as an array of the same blocks (ADR-0018,
  amended): `Blocks` adds views whose `GridView::regions` give the first view's leaves and
  tiles, and refuses another with `Error::Topology`, naming its array; the first array of
  each role is active.
- **Done, last**: VTK's reading held to brodo's values (T13): brodo's two golden frozen
  grids of v1.2.0, `f32` and `[f64; 3]` on one topology, leaves either side of a root's
  boundary and a tile at each level, are written as one `.vtm` and read by VTK 9.7.2 with
  every leaf voxel's and tile's value `GridView::get` gives, by bits, at the place and size
  in index space ADR-0018 sets. Stage 2's exit is met.
- **Done, last**: Stage 2's retrospective (PLANNING.md §7), on 2026-11-10. A unit ends by
  reading its push's run on GitHub Actions (ADR-0019), as four of Stage 2's had not before
  the next commit, every run passing when read after; each crate's README has a row in
  AGENTS.md's table, which `documents.py` checks (ADR-0020); a part of ARCHITECTURE.md
  resting on an open question names it and states no design for it (ADR-0021), as
  `DataObject::Sparse` had before Q-007; TESTING.md §3's hand-mutant command covers
  `tests/` (ADR-0015). Nothing was refactored: the one repetition, the oracle's run in
  two crates' tests, is a dozen lines.
- **Done, closing stage 2**: the closing check the owner chose, T11, passed on 2026-11-10:
  379 mutants, 314 caught, 65 unviable, none missed, in 5 min. The workspace takes 0.3.0
  (TESTING.md V2); every item of Stage 2 is done.
- **Done, last**: 0.3.0, closing stage 2 (CHANGELOG.md): its commit 1f6e304 passed the gate
  on the owner's machine and every job on GitHub Actions, and carries the tag `v0.3.0`,
  released on GitHub on 2026-11-10 with its CHANGELOG.md section as notes, as the owner
  approved (TESTING.md V4).
- **Done, last**: two of the problems left unresolved, read again on 2026-11-10. An empty
  grid's offsets written with their leading 0, which VTK 9.7.2 reads without a warning, is
  caught without VTK: kept by hand for an empty cell array alone, the writer failed
  `every_grid_written_is_read_back_the_same` and
  `every_polygonal_data_written_is_read_back_the_same`, the readers adding a second 0. A
  `.vti` whose extent does not start at 0, or whose direction is not the identity, is
  refused as docs/formats.md §7 states, a limit the owner chose on 2026-11-10 to keep
  until a use asks for more.
- **Done, last**: the oracle on GitHub Actions (ADR-0010, amended): `audit.yml` installs
  VTK's Python at the version `vtk_oracle.py` names, and the gate no longer skips the
  Oracle-tier tests there. The gate's T13 step, run as on GitHub Actions on 2026-11-10,
  failed without `out/vtk-venv` and passed its 16 tests with VTK 9.7.2 installed.
- **Done, last**: what made `roxmltree` 0.21.2 spend memory or time out of all proportion
  to a file, under any limit, is refused before parsing (ADR-0013, amended), in private as
  SECURITY.md asks, the repository made private by the owner: a namespace declaration,
  elements nested more than 64 deep, an element of more than 64 attributes. The tree is
  counted as 16384 bytes plus 32 for each byte of its text, and
  `the_tree_is_never_more_than_the_bytes_a_reader_counts_it_as` measures `roxmltree`'s
  peak by `peak_alloc`, a dev-dependency, against it on every kind of document and golden
  file, failing with the count at 4096; refused, the inputs that had taken 59 MB from
  114 KB and 8.4 s from 790 KB fail with `Error::Xml` before parsing.
- **Done, last**: 0.3.1, a PATCH of 0.3.0 with the fix (TESTING.md V2, SECURITY.md): the
  workspace takes it, and CHANGELOG.md's section states the fix and the one file it
  breaks, a `.vtm` nested past 64 elements. Its commit 12e7ce6 passed the gate on the
  owner's machine and every job on GitHub Actions, the oracle's 16 tests among them, and
  carries the tag `v0.3.1`, released on GitHub on 2026-11-13 with its CHANGELOG.md
  section as notes, as the owner asked (TESTING.md V4).
- **Done, last**: Stage 3, drawing, opened by the owner on 2026-11-13, the repository
  staying private until the owner chooses. Its open questions, Q-008 and Q-009 (§3), were
  measured by the spike `spikes/q008-drawing/` the owner asked for, on wgpu 30.0.2: on
  Metal, on lavapipe (Linux arm64, and GitHub Actions' x86_64 runner by a workflow started
  by hand, approved by the owner, run 43311564093, then removed) and by VTK 9.7.2
  offscreen, every pixel placed differently from coverage computed in f64 lay within
  1/256 px of an edge, colour was within 1, depth exact, and one 512x512 scene was the
  same bytes on every run and on all four.
- **Done, last**: Q-008 and Q-009 answered (ADR-0022, accepted by the owner on 2026-11-13):
  TESTING.md's Image tier holds a drawing to coverage, colour and depth computed in f64,
  a pixel within 1/256 px of an edge not judged and a channel 1 off allowed, and to golden
  images looked at by eye; it runs on lavapipe where no GPU is, `audit.yml` installing
  Mesa's Vulkan drivers. The owner approved wgpu 30 as `viskit-render`'s dependency.
- **Done, last**: `viskit-render`'s first unit (ADR-0023, its six points accepted by the
  owner on 2026-11-13, `pollster` 1 approved with it): `Renderer::headless` draws a
  `Scene` of a parallel `Camera`, a background and `Actor`s, each a `PolyData`'s triangles
  in one colour, to an RGBA8 `Image`, refusing other cells by name and returning wgpu's
  errors from error scopes. Its Image-tier test holds three seeded scenes of 75 triangles,
  one actor's points `F32` and one camera among the triangles, and one scene at 1e8 from
  the origin, to coverage, colour and the nearer depth computed in f64 at every pixel
  centre, on Metal; six breaks (points rounded to f32 before the camera, the farther kept,
  the image flipped, blue 3 off, the rows' padding kept, depth reversed) each fail it at
  the assertion that guards them (T3). Its 146 mutants: 140 caught, 6 unviable, none
  missed, on 2026-11-13. VTK
  9.7.2's `WorldToView` gives the camera's projection to within 2.3e-16, and one scene was
  looked at by eye (T8).
- **Done, last**: golden images (ADR-0024, accepted by the owner on 2026-11-13, PNG files
  written and read by the test itself on `miniz_oxide`, no dependency added, as the owner
  chose after first answering `png` 0.18 by mistake): the computed check's five scenes, drawn 256x256 on Metal, written
  by `VISKIT_BLESS_IMAGES=1` and looked at (T8), are committed under
  `crates/viskit-render/tests/data/`, and each is drawn again within 1 a channel, at most
  0.5% of pixels beyond; blue 2 off fails all four scenes holding triangles, and a missing
  file fails (T3). The CRC is held to Python's `zlib.crc32`, and VTK 9.7.2's
  `vtkPNGReader` reads each file to the test's pixels, an Oracle-tier test; a wrong CRC
  fails both, libpng refusing the file. The Image tier is whole for triangles, and Stage 3's first item done.
- **Done, last**: a slice coloured by a colour map (ADR-0025, its seven points accepted
  by the owner on 2026-11-16): `Actor::slice` cuts an `ImageData` or nested `MultiBlock`s
  of them by an axis plane, half-open, each cut cell's rectangle in its active cell
  scalar's colour from a `ColourMap`. Its Image-tier test holds a grid and three blocks
  of different and negative spacing sharing faces, planes on shared and outer faces among
  them, seen along each axis and obliquely, and grids of all ten element types, 64-bit values beyond 32 bits among them, to the
  cut cells and their colours computed in f64 at every pixel centre, on Metal; the
  colour map is held to values worked by hand, its clamping to VTK 9.7.2's. Seven breaks
  (the upper face cut, the lower not, the cells' order, negative spacing, a flat axis,
  rounding down, three components taken) each fail at the assertion that guards them
  (T3); a slice of the grid and one of the blocks are golden images, looked at (T8).
  Its 120 mutants in the four files changed: 116 caught, 4 unviable, none missed, on
  2026-11-16.
- **Done, last**: ADR-0026's points 1, 2, 5, 6 and 7 accepted by the owner on
  2026-11-16, and the spike `spikes/q010-isosurface/` run on Metal and on lavapipe the same
  day ([report](spikes/q010-isosurface/REPORT.md)). Points 3 and 4 are amended with its
  answers, accepted by the owner on 2026-11-17:
  - Q-010: a hash of regions of 128 over dense tables of their blocks.
  - Q-011: a march restarted from indices, coverage the same as f64's, depth within 1e-2
    voxel and colour within 1.
- **Done, last**: an isosurface of a sparse volume (ADR-0026, accepted by the owner on
  2026-11-16 and 2026-11-17): `viskit-core`'s `SparseVolume`, `DataObject::Sparse`, of
  leaves, tiles and a background, refusing cubes misaligned or sharing a voxel;
  `viskit-brodo`'s `to_sparse`, held to brodo's `GridView::get` at every leaf voxel and
  at tiles of each level of its golden grid; and `Actor::isosurface`, ray marched in a
  fragment shader that writes depth, through a hash of regions of 128 over tables of
  their blocks. Its Image-tier test holds, at every pixel centre on Metal, a sphere's SDF
  near the origin and 20000 voxels from it (its silhouette within a voxel of the circle),
  crossings in leaves, tiles and the background seen from outside and from within, a
  plane through the sphere and triangles before and behind it, and brodo's golden grid
  converted by `viskit-brodo`, to the same march in f64, to ADR-0026's tolerance. Seven
  breaks (iso moved by 0.01 on the GPU, no origin near the focal point, a depth bias,
  the CPU's hash without its last step, the ambient weight, small tiles left out, a large
  tile's first region alone) each fail it (T3); three scenes are golden images, looked at
  (T8). `write_vtm` refuses a `SparseVolume`. Mutants over the eight source files
  changed, on 2026-11-17: 474, of which 406 caught, 21 unviable, 4 timed out and 43
  missed, in the box's corners, the regions a ray may cross, tiles of edge 16 to 256 and an
  image wider than high; a judging of jumps by slope, which let 1435 centres of brodo's
  grid go unjudged, was found by them and changed to the second difference. Tests added
  for each, the three files again: 319, of which 304 caught, 10 unviable, 4 timed out and 1
  missed, a table more than half full, then killed by a unit test.
- **Done, last**: `Screen` and the windowed viewer example (ADR-0027, accepted by the owner
  on 2026-11-22, `winit` 0.30.13 approved as a dev-dependency of `viskit-render`):
  `viskit-render` gains `Screen` (`new`, `resize`, `draw`), drawing a `Scene` to a
  `wgpu::SurfaceTarget<'static>` by the same pass as `Renderer::draw` in `Bgra8Unorm` or
  `Rgba8Unorm` (refusing others with `Error::NoFormat`), and `crates/viskit-render/examples/view.rs`
  opens a brodo `f32` grid to draw its isosurface and a moving slice. Its 62 mutants in
  `renderer.rs` and `screen.rs` (with `Screen`'s surface operations tested through a mock
  backend in unit tests): 45 caught, 17 unviable, none missed, on 2026-11-22. Verified on
  `crates/viskit-brodo/tests/data/frozen_v2_f32.bin` by the owner on 2026-11-22.
- **Done, last**: async `Screen` and browser WebAssembly viewer (ADR-0028, accepted by the
  owner on 2026-11-22): `viskit-render` adds `Screen::new_async` and `Screen::draw_async`
  (backed by `scoped_async`, `Gpu::from_device_async` and `Gpu::draw_to_view_async`), while
  `Screen::new` and `Screen::draw` delegate through `pollster::block_on`;
  `crates/viskit-render/examples/web.rs` and `web.html` draw a 16³ sphere SDF
  `SparseVolume` isosurface and `ImageData` slice to a `<canvas>` via `SurfaceTarget::Canvas`
  using `wasm-bindgen`, `wasm-bindgen-futures` and `web-sys` under `wasm32` dev-dependencies
  (`brodo`, `viskit-brodo` and `winit` kept on `not(wasm32)` targets). The `[Wasm]` gate
  step (`WASM_CRATES` in `project.py`, and `wasm32-unknown-unknown` in `.github/workflows/audit.yml`)
  was shown to fail on a `wasm32`-only `compile_error!` (T3) and then pass; `web.wasm`
  builds cleanly. Its 72 mutants in `renderer.rs` and `screen.rs`: 48 caught, 24 unviable,
  none missed, on 2026-11-22. Verified by the owner in a WebGPU browser on 2026-11-22.
- **Done, last**: Stage 3's retrospective and refactoring (PLANNING.md §7), on 2026-11-22:
  nothing was refactored in library code; `ViewState` stays self-contained in
  `examples/view.rs` and `examples/web.rs` rather than expanding `viskit-render`'s API;
  stale status text in `README.md`, `ARCHITECTURE.md` and `ROADMAP.md` is updated; and no
  rule was changed (the gate already runs full `cargo deny check`). Every item of Stage 3
  is done.
- **Done, closing stage 3**: the closing check the owner chose, T11, passed on 2026-11-22
  on GitHub Actions (`mutants.yml` run 44988451092, 40 shards, after amending ADR-0022 to
  install Mesa's Vulkan drivers in `mutants.yml` too): 945 of 945 mutants reported, none
  missed, none timing out before a failed test. The workspace takes 0.4.0 (TESTING.md V2);
  every item of Stage 3 is done.
- **Done, last**: 0.4.0, closing stage 3 (CHANGELOG.md): its commit 8959d13 passed the gate
  on the owner's machine and every job on GitHub Actions, and carries the tag `v0.4.0`,
  released on GitHub on 2026-11-22 with its CHANGELOG.md section as notes, as the owner
  approved (TESTING.md V4).
- **Done, last**: Stage 4 opened on 2026-11-22 with `viskit-filters` (`LAYERS` and
  `WASM_CRATES` updated, `rayon = "1.12"` added): `Filter<Input>` trait and `Threshold`
  over `UnstructuredGrid` and `ImageData` (ADR-0029). Tested with 3 unit, 10 integration
  and 1 doctest (covering inclusive `between`/`below`/`above`, `invert`, `PointMode::All`/
  `Any`, `NaN`, zero-point cells, ascending point compaction, all 10 element types, all 5
  active roles, `ImageData` 3D–0D/empty, error paths, and 1- vs 4-thread determinism) plus
  2 VTK 9.7.2 Oracle tests comparing `scripts/audit/vtk_oracle.py` output bit-for-bit
  against `vtkThreshold`; five hand-applied breaks and the `wasm32` rule check each failed
  at their guarding assertions (T3). Mutants over all 4 files in `crates/viskit-filters/src/`
  on 2026-11-22: 145 tested in 84 s, 124 caught, 21 unviable, none missed.
- **Done, last**: `viskit-filters` gained `Contour` (ADR-0030): clean-room `const fn`
  Marching Cubes with Montani implicit face disambiguation, exact topological `VertexKey`
  merging, degenerate-triangle dropping, `NaN` voxel skipping, all-type `point_data`
  interpolation and `cell_data` copying over 3D `ImageData` -> triangle `PolyData`.
  Verified on 2026-11-22 with 4 new unit tests (`contour` + `marching_cubes`) and 10
  integration/reference/manifold/determinism tests plus 2 VTK 9.7.2 Oracle tests (all 256
  masks vs `vtkMarchingCubes`, smooth sphere SDF, closed 12³ random noise grid, `t = 0.25`
  attribute interpolation vs `vtkContourFilter`, and `scripts/audit/vtk_oracle.py`), T8
  visual inspection of a rendered 16³ sphere contour PNG (456 vertices, 908 triangles, zero
  holes or red backfaces), and five hand-applied breaks each failing at its guarding
  assertion (T3). Mutants over all 5 changed files (`lib.rs`, `error.rs`, `gather.rs`,
  `marching_cubes.rs`, `contour.rs`) on 2026-11-22: 376 tested in 4m, 224 caught, 152
  unviable, none missed.
- **Done, last**: `viskit-filters` gained `Plane` and `Slice` (ADR-0031): oriented plane
  normalization, uniform `d >= offset` cutting across `ImageData` (3D–0D/empty),
  `UnstructuredGrid` (all 14 linear `CellType`s preserving `F32`/`F64` points) and `PolyData`
  into `PolyData`, clean-room `const fn` `Tetra` (16), `Pyramid` (32) and `Wedge` (64)
  tables alongside `Voxel`/`Hexahedron` (`TABLE`, 256), non-monotonic concave polygon
  sorting, exact corner/point/edge welding, degenerate geometry dropping, all-type
  `point_data` interpolation and `verts`/`lines`/`polys` `cell_data` ordering. Verified on
  2026-11-22 with 3 new unit tests (`plane` + `slice`), 4-table verification in
  `marching_cubes`, 16 integration/reference/manifold/determinism tests in `tests/slice.rs`,
  the README doctest, and 2 VTK 9.7.2 Oracle tests (35 3D cell sweeps plus `ImageData`, mixed
  `UnstructuredGrid`, `PolyData`, standalone `Vertex`, `[Quad, Line]` and shared-face
  `2-Hex`), T8 visual inspection of rendered oblique slices (16³ `ImageData`: 520 points,
  950 triangles; mixed `UnstructuredGrid`: 17 points, 7 triangles, 1 line, 1 vertex; zero
  holes or red backfaces), and five hand-applied breaks each failing at its guarding
  assertion (T3). Mutants over all 8 files in `crates/viskit-filters/src/` (`lib.rs`,
  `error.rs`, `gather.rs`, `threshold.rs`, `marching_cubes.rs`, `plane.rs`, `slice.rs`,
  `slice_mesh.rs`) on 2026-11-22: 636 tested in 15m, 454 caught, 182 unviable, none missed.
- **Done, last**: `viskit-filters` gained `Clip` (ADR-0032): `Clip::plane` (`d >= 0.0`) and
  `Clip::scalar` (`s >= value`, rejecting cell scalars and non-finite bounds) with
  complementary `.invert(bool)` partition across `ImageData` (with negative-spacing parity
  flip), `UnstructuredGrid` (all 14 linear cell types) into `UnstructuredGrid`, and
  `PolyData` (verts/lines/polys plus strips expanded to polys in VTK `cell_data` order) into
  `PolyData`, using clean-room Dompierre (1999) min-ID tetrahedralization, conforming
  centroid pyramid/frustum cells, Newell 2D ear clipping, power-of-two `EDGE_SNAP` (`2^-40`)
  key snapping, all-type `WeightedSample` attribute blending, and deterministic `rayon`
  parallelism. Verified on 2026-11-23 with 6 new unit tests (`clip` + `clip_cells`,
  including all 720 wedge and 40,320 hex permutations plus all 7,614 ternary 3D masks), 19
  integration/reference/conformal/determinism tests in `tests/clip.rs`, 2 VTK 9.7.2 Oracle
  tests (14 `ImageData`, mixed `UnstructuredGrid` and `PolyData` cases vs
  `vtkTableBasedClipDataSet`, `vtkClipPolyData` and `scripts/audit/vtk_oracle.py`), T8
  visual inspection of rendered oblique clips (12³ radial-scalar `ImageData` and 16³
  sphere contour `PolyData`, zero holes or inverted backfaces), and five hand-applied breaks
  each failing at its guarding assertion (T3). Mutants over all 6 changed files in
  `crates/viskit-filters/src/` (`lib.rs`, `error.rs`, `gather.rs`, `slice_mesh.rs`,
  `clip.rs`, `clip_cells.rs`) on 2026-11-23: 607 tested in 24m, 565 caught, 42 unviable, none
  missed.
- **Done, last**: `viskit-filters` gained `Glyph` (ADR-0033): places transformed,
  oriented and scaled source `PolyData` geometry (`verts`/`lines`/`polys`/`strips` in VTK
  bucket order) at each finite active point of `ImageData` (3D–0D/empty, `F64` output),
  `UnstructuredGrid` and `PolyData` (preserving input `F32`/`F64` point storage) using a
  cancellation-free shortest-arc rotation from `+X`, `ScaleMode` (`Off`, Scalar,
  `VectorMagnitude`), scalar/vector point validation before empty early exits, zero-vector
  identity orientation, non-positive/non-finite point skipping, all-type point and bucket
  `cell_data` replication, shared `field_data`, and deterministic `rayon` parallelism.
  Verified on 2026-11-23 with 2 unit tests (`glyph`), 7 integration/reference/determinism
  tests in `tests/glyph.rs`, 1 VTK 9.7.2 Oracle test (`oracle_glyph_matches_vtk_datasets`
  across `ImageData`, `UnstructuredGrid` and `PolyData`), T8 visual inspection of a rendered
  5³ swirl vector field (124 closed cones, 2,232 points, 3,968 triangles, zero
  degenerate or red backfaces), and five hand-applied breaks each failing at its guarding
  assertion (T3). Mutants over all 3 changed files in `crates/viskit-filters/src/`
  (`lib.rs`, `error.rs`, `glyph.rs`) on 2026-11-23: 153 tested in 4m, 140 caught, 13
  unviable, none missed.
- **Done, last**: `viskit-filters` gained `SparseToBlocks` (ADR-0034): expands a
  `SparseVolume` into a two-child `MultiBlock` (`"leaves"` holding `[9, 9, 9]`-point
  `ImageData` `"leaf N"` blocks of 512 `Float32` active cell scalars, and `"tiles"`
  holding `[2, 2, 2]`-point `ImageData` `"tile N"` blocks of 1 `Float32` active cell
  scalar unless `.include_tiles(false)` clears `"tiles"`), configurable via finite
  `.origin([f64; 3])` and finite positive `.voxel_size(f64)`, omitting background voxels,
  and computing block arrays deterministically in parallel via `rayon`. Verified on
  2026-11-23 with 2 unit tests (`sparse_blocks`), 4 integration/reference/determinism tests
  in `tests/sparse_blocks.rs`, 1 VTK 9.7.2 Oracle test (`oracle_sparse_to_blocks_matches_vtk_vtm`
  via `scripts/audit/vtk_oracle.py`), T8 visual inspection of a rendered sphere SDF
  leaf-and-tile cross section (80 leaves, 8 tiles, 3,920 surface polygons, seamless
  abutment and zero red backfaces), and five hand-applied breaks each failing at its
  guarding assertion (T3). Mutants over all 3 changed files in `crates/viskit-filters/src/`
  (`lib.rs`, `error.rs`, `sparse_blocks.rs`) on 2026-11-23: 18 tested in 34s, 14 caught,
  4 unviable, none missed.
- **Done, last**: Stage 4 retrospective and refactoring (PLANNING.md §7): no rule changes;
  shared dataset-geometry helpers (`ImageTopology`, `image_points_f64`, `IndexedCell`,
  `mesh_point_xyz`, `mesh_distances`) extracted into `crates/viskit-filters/src/grid.rs`
  and `len_f64` moved to `crates/viskit-filters/src/gather.rs` leaving zero filter-to-filter
  imports; `clip_to_unstructured` pre-sizes output buffers; mutants over all 9 changed
  files (`lib.rs`, `grid.rs`, `gather.rs`, `threshold.rs`, `slice.rs`, `slice_mesh.rs`,
  `clip.rs`, `clip_cells.rs`, `glyph.rs`) on 2026-11-23: 1,018 tested (928 caught with
  patient re-run of 186 timeouts, 90 unviable, none missed).
- **Done, last**: `0.5.0`, closing stage 4 (filters, §2), on 2026-11-28: T11's run of every
  mutant on GitHub Actions (`mutants.yml` run 46157838096, 80 shards: 2,331 of 2,331
  mutants reported, none missed, none timing out before a failed test, 0 exclusions in
  `.cargo/mutants.toml`); workspace and internal dependencies raised to `0.5.0`
  (TESTING.md V1, V2) with `CHANGELOG.md` updated (V3).
- **Done, last**: Stage 5 (`viskit-pipeline`, ADR-0035), on 2026-11-29: `slotmap`-backed
  pull-based DAG (`Pipeline`, typed `Node<T>` handles, `NodeId`, `Dataset`, `Request`,
  `Error`) with explicit-stack topological level grouping and cycle detection, `rayon`
  parallel execution of stale independent branches within each level, deterministic output
  and caching keyed by `(revision, input_output_revisions)` across all six filters and
  `MultiBlock` fan-in; 3 unit tests, 6 integration tests (including a two-thread `Barrier`
  parallelism check and 1-vs-4-thread determinism), 1 README doctest, and five hand-applied
  breaks each failing at its guarding assertion (T3). Mutants over all 4 files in
  `crates/viskit-pipeline/src/` (`lib.rs`, `error.rs`, `dataset.rs`, `pipeline.rs`) on
  2026-11-29: 93 tested in 45s, 59 caught, 34 unviable, none missed.
- **Done, last**: Stage 5 retrospective and refactoring (PLANNING.md §7), on 2026-11-29:
  no rule changes; `run_task` in `crates/viskit-pipeline/src/pipeline.rs` returns
  `Arc<DataObject>` directly to avoid cloning invalidated source data before re-caching;
  mutants over `crates/viskit-pipeline/src/pipeline.rs` on 2026-11-29: 73 tested in 39s,
  50 caught, 23 unviable, none missed.
- **Done, last**: Antigravity PreToolUse hooks (ADR-0036), on 2026-11-29: added
  `.agents/hooks.json` and `--antigravity` mode to `scripts/hooks/claude_guard.py` and
  `scripts/hooks/provenance_guard.py`, registered `.agents/hooks.json` as a rule file in
  AGENTS.md, `scripts/audit/project.py`, ARCHITECTURE.md §3 and AUDITING.md §2, and
  verified both Antigravity and Claude Code hook modes from `.agents/`.
- **Done, last**: `0.6.0`, closing stage 5 (pipeline, §2), on 2026-11-29: local full-workspace
  T11 run (`scripts/audit/mutants.py --run` + `--run --patient`: 2,424 of 2,424 mutants
  reported, none missed, 119 of 121 patient timeouts caught and the remaining 2
  `viskit-render/src/surface.rs::to_usize` timeouts caught in 29s after fixing
  `the_hash_is_at_most_half_full_and_finds_every_key` not to call `to_usize` itself, 0
  exclusions in `.cargo/mutants.toml`); workspace and internal dependencies raised to
  `0.6.0` (TESTING.md V1, V2) with `CHANGELOG.md` updated (V3).
- **Done, last**: refactoring of `viskit-filters` (PLANNING.md §7), on 2026-12-06, the
  first of a refactoring the owner asked for on 2026-12-05 before viskit is published:
  `grid::poly_cells` lists a `PolyData`'s cells for `Clip` and `Slice`,
  `gather::image_triangles` builds the triangles `Contour` and `Slice` cut from an
  `ImageData`, and `Threshold`'s two kinds share `output_grid`. No test changed. Mutants
  over the six files: 637, of which 550 caught, 81 unviable and 6 timed out, each of
  the 6 caught under the patient timeout; none missed.
- **Done, last**: `viskit-render`'s two pipelines, the triangles' and the march's, built
  by one `render_pipeline`, on 2026-12-06, no test changed; its 48 mutants in
  `renderer.rs`: 33 caught, 15 unviable, none missed.
- **Done, last**: the vector arithmetic and point reading repeated across the tests of
  `viskit-filters` and of `viskit-render` moved into each crate's `tests/common`, on
  2026-12-06; no test's name or body changed, the list of tests is the same.
- **Done, last**: the gate's path for a workspace with no member removed (ADR-0001,
  amended), on 2026-12-06, the owner having chosen it: it could not run again.
- **Done, last**: ADR-0036 amended, on 2026-12-06, from Antigravity's hooks page: its
  `"allow"` delegates rather than approves, and the hook's working directory is not
  documented.
- **Next**: the rest of the refactoring (the mutation run's downloads, this section), then 0.6.1, fixing what a review of 0.6.0 found, then preparing viskit to be
  published. The packages' examples stay out, as ADR-0028 decided, the owner having
  chosen so on 2026-12-06.
- **Unresolved**: whether Antigravity runs both guards from `.agents/hooks.json`, whose
  commands assume the hook runs in `.agents/`, and refuses a denied command (ADR-0036,
  amended): its documentation does not say, and only the owner, in Antigravity, can
  measure it.
- **Unresolved**: the gate's first run on GitHub Actions, on commit 9a2d12e on
  2026-11-07, passed every job: the gate on Linux, skipping V9, the list of forbidden
  sources and the oracle, and the tests on macOS and Windows. Pull requests are opened by
  collaborators only (AGENTS.md S5), and private vulnerability reporting, where SECURITY.md
  sends a report, is on; both set by the owner and read back from the API on 2026-11-07. The
  XML tree's count is measured on `roxmltree` 0.21.2, not proven; a test measures it again
  on each run, and the fuzzer's memory limit watches it. The Image-tier test passed on
  every job of run 43349351584, on commit ca18caf on 2026-11-13: the gate's Linux runner
  drawing on Mesa's drivers, the one adapter it has, and the macOS and Windows runners on
  the adapters wgpu chose there; which adapter each was, the run does not print.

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

### Later, unordered

- Python bindings (pyo3)
- VTKHDF, after an exception to CODING.md Rule 12 for HDF5
- Legacy `.vtk` reading
- Parallel pieces (`.pvtu` and the like)
- Higher-order cells and polyhedra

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
(ADR-0026).

## 4. Requests

Features asked for outside ARCHITECTURE.md §1's scope (AGENTS.md S4), and issues the owner
approved (S5). None.
