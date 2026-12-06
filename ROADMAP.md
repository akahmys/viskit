# Roadmap

Where the work is, what is next, and what is still open. Rules are in the phase documents;
the design is in [ARCHITECTURE.md](ARCHITECTURE.md); versions are in
[CHANGELOG.md](CHANGELOG.md).

## 1. Status

Overwritten at the end of every unit of work (PLANNING.md §1). History is in git; what
each version holds is in CHANGELOG.md, and why in docs/adr/.

- **Done**: stages 0 to 5 (§2), each closed by its retrospective, the closing checks the
  owner chose and a version released on GitHub with its CHANGELOG.md section as notes:
  0.1.0 (the map and the rules), 0.2.0 and the fix 0.3.1 (data model and VTK files),
  0.3.0 (brodo's grids), 0.4.0 (drawing), 0.5.0 (filters) and 0.6.0 (pipeline), the
  last on 2026-11-29. 0.6.0's T11 run, on the owner's machine, reported 2,424 of 2,424
  mutants, none missed, none excluded; `mutants.yml` run 47523231657 found the same on
  2026-12-05.
- **Done, last**: a refactoring the owner asked for on 2026-12-05 before viskit is
  published (PLANNING.md §7), on 2026-12-06, no test's name or body changed:
  - `viskit-filters`: `grid::poly_cells` lists a `PolyData`'s cells for `Clip` and
    `Slice`, `gather::image_triangles` builds the triangles `Contour` and `Slice` cut from
    an `ImageData`, and `Threshold`'s two kinds share `output_grid`; its 637 mutants: 550
    caught, 81 unviable and 6 timed out, each caught under the patient timeout.
  - `viskit-render`: its two pipelines built by one `render_pipeline`; its 48 mutants in
    `renderer.rs`: 33 caught, 15 unviable.
  - The vector arithmetic and point reading repeated across the tests of each of those
    two crates moved into its `tests/common`.
  - The gate's path for a workspace with no member removed (ADR-0001, amended).
  - ADR-0036 amended from Antigravity's hooks page: its `"allow"` delegates rather than
    approves, and the hook's working directory is not documented.
  - This section and ARCHITECTURE.md's and README.md's statements of what is built
    brought up to date.
  - The packages' examples stay out, as ADR-0028 decided, the owner having chosen so on
    2026-12-06.
  - `mutants.yml`'s downloads tried three times, a minute apart (ADR-0037, accepted by
    the owner on 2026-12-06), shown to retry by run 47581198351.
- **Done, last**: the first fix of 0.6.1, on 2026-12-06: `ImageData::new` gives no point
  when a dimension is 0, whatever the order, as it refused `[usize::MAX, 2, 0]` and took
  `[0, usize::MAX, 2]`; its 18 mutants in `image.rs`: 15 caught, 3 unviable.
- **Done, last**: `Glyph`'s fixes of 0.6.1, on 2026-12-06: a source cell of no point is
  copied for each instance, as `vtkGlyph3D` 9.7.2 copies it, where it panicked; the
  rotation toward -X stays finite as its yz part's squares underflow, where
  `[-1, 1e-154, 0]` gave `NaN`; and a vector is scaled by its largest component before
  its length is taken, so that `[1e200, 0, 0]` is placed and `[0, 1e-200, 0]` faces +Y.
  Its 184 mutants in `glyph.rs`: 171 caught, 13 unviable.
- **Done, last**: `Pipeline::set_filter` and `set_input` refuse a handle whose output kind
  is not the node's, as `set_filter`'s rustdoc promised, on 2026-12-06; a handle of
  another pipeline had passed. Its 75 mutants in `pipeline.rs`: 52 caught, 23 unviable.
- **Done, last**: the march's shader keeps the upper end of the range it cuts its cubic's
  roots to at least 0, on 2026-12-06, as WGSL's `clamp` with its low above its high gives
  either bound as the backend chooses; that the end is ever negative was not shown, so no
  test fails without it.
- **Done, last**: `Contour` skips a voxel with any non-finite corner, where an infinite one
  gave `NaN` points, and its and `Slice`'s winding under negative spacing is held to VTK
  9.7.2's, which it was found to match (ADR-0030 and ADR-0031, amended), on 2026-12-06. Its
  138 mutants in `contour.rs`: 127 caught, 11 unviable.
- **Done, last**: the readers' fixes of 0.6.1 (ADR-0013, amended), on 2026-12-06: refused,
  an uncompressed base64 block decoding short of its header, a point or cell array whose
  `NumberOfTuples` is not the piece's, a cell array of more than one component, and a
  `.vtm`'s dataset reached outside its directory through a link; and counted before they
  are made, the `Int32` indices widened and the cell types, where a read had allocated
  1.48 times its least limit. Mutants of the four files: 109, 89 caught, 20 unviable.
- **Done, last**: 0.6.1 closed on 2026-12-06, its CHANGELOG.md section written and the
  version set: each fix's mutants run with its unit, none missed; the four readers' fuzz
  targets run 900 s each, seeded with the golden files, with no finding (T6); finding 12
  left for 0.7 (ADR-0027, amended) and the Low findings recorded below.
- **Next**: preparing viskit to be published.
- **Unresolved**: for 0.7 (ADR-0027, amended), as the owner decided on 2026-12-05:
  `Screen::resize` and the reconfigure in `Screen::draw` configure the surface outside an
  error scope, so its error is not returned, and the alpha mode is `Opaque` whatever the
  surface offers; returning the error changes `resize`'s signature.
- **Unresolved**: the review's Low findings on 0.6.0, left for a use or a later version,
  as the owner decided on 2026-12-05; measured on 2026-12-06 by a probe outside the
  repository, in release builds, or read from the code:
  - `write_vtm` given a path with no extension makes the directory of that name, writes
    the datasets into it, and then fails with `Error::Io` creating the `.vtm` file over
    the directory, leaving the datasets. A stem holding `<` and `&` writes and reads back.
  - `SparseVolume::new` records each leaf's enclosing cubes at every level even with no
    tile: 65,536 leaves took 70 ms.
  - `viskit-brodo`'s `Blocks::new` reads the view's regions, and its `add` reads them
    again; a vector array is collected through `flatten` into an `Arc<[T]>`.
  - A `PolyData` point beyond `f32`'s range is drawn as nothing, its triangles dropped
    without an error: a triangle reaching `1e39` drew none of its pixels.
  - Not shown: a voxel and the same hexahedron clipped by a plane and by a scalar gave
    the same points to the bit; a `NaN` or infinite voxel drew as many pixels of a march
    as a finite one; a tile of edge 128 at x = 2,147,483,392 drew as one at the origin;
    the filters on an `ImageData` with a zero dimension returned without a panic.
  - Not reachable: `renderer.rs`'s `vertices.len() * 16` cannot overflow on `wasm32`, a
    `Vec` of 16-byte vertices holding at most `isize::MAX` bytes.
  - Rustdoc: `ScaleMode::Off` does not say that a `scale_factor` not above 0 or not finite
    places no glyph; `Screen::new` and `resize` do not say that a side is cut to the
    device's largest texture; `Error::TooLarge`'s says less than its writers' rustdoc.
- **Unresolved**: whether Antigravity runs both guards from `.agents/hooks.json`, whose
  commands assume the hook runs in `.agents/`, and refuses a denied command (ADR-0036,
  amended): its documentation does not say, and only the owner, in Antigravity, can
  measure it.
- **Unresolved**: the repository is private, and pull requests are opened by
  collaborators only (AGENTS.md S5), read from the API on 2026-12-06. Private
  vulnerability reporting, where SECURITY.md sends a report, was on when read on
  2026-11-07; on 2026-12-06 the API answered 404 for it, the repository being private, so
  it is read again once the owner makes the repository public.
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
