<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/logo/viskit-logo-dark.svg">
  <img alt="viskit: Scientific Visualization Kit" src="docs/logo/viskit-logo-light.svg" width="410">
</picture>

# viskit

Scientific data in pure Rust, in the style of VTK. Hold structured grids, unstructured
meshes, polydata and sparse volumes with named arrays on them, transform them with
deterministic parallel filters and cached pipelines, read and write VTK's XML formats, and
draw scenes natively or in the browser with WebGPU — with no C or C++ to build or link.

- **[viskit](crates/viskit/README.md)**: facade crate re-exporting all layers from one
  dependency (`core`, `io`, `filters`, `pipeline` by default; opt-in `render` and `brodo`),
  plus `viskit::live` (`load_vtk_bytes` and `LiveSession`) for browser and in-situ viewers.
- **[viskit-core](crates/viskit-core/README.md)**: the immutable, reference-counted data
  model (`ImageData`, `PolyData`, `UnstructuredGrid`, `SparseVolume`, `MultiBlock`,
  `DataObject`), named `Array`s across VTK's ten element types, `Attributes`, and VTK's
  linear `CellType` numbering.
- **[viskit-io](crates/viskit-io/README.md)**: pure-Rust readers and writers for VTK's XML
  formats (`.vtu`, `.vtp`, `.vti`, `.vtm`), parallel piece readers (`.pvtu`, `.pvtp`,
  `.pvti`) and legacy `.vtk` (ASCII and binary, v2.0–v5.1), supporting appended raw and
  base64 encodings and zlib or LZ4 compression; what viskit writes, VTK reads back with the
  same values.
- **[viskit-brodo](crates/viskit-brodo/README.md)**: converts frozen `brodo` sparse grids
  without thawing them into `MultiBlock` datasets for VTK/ParaView or into `SparseVolume`
  for direct ray-marched rendering.
- **[viskit-filters](crates/viskit-filters/README.md)**: pure, deterministic parallel
  filters (`Threshold`, `Contour`, `Slice`, `Clip`, `Glyph`, `ExtractSurface`,
  `Triangulate`, `CellDataToPointData`, `PointDataToCellData`, `WarpByVector`,
  `WarpByScalar`, `PolyDataNormals`, `ExtractEdges`, `StreamTracer`, `GradientFilter`,
  `ProbeFilter`, `PlotOverLine`, `ResampleToImage`, mesh ops, `Calculator`, implicit
  slice/clip, `SparseToBlocks`, `SparseCsg`, `SparseGradient`) that run directly without
  mutable pipeline state.
- **[viskit-render](crates/viskit-render/README.md)**: WebGPU (`wgpu`) drawing of
  surfaces, lines, points, translucency, multi-light Blinn-Phong materials, textures,
  axis-aligned and oblique slices, direct volume rendering (DVR), ray-marched sparse-volume
  isosurfaces, overlays, picking and GPU compute gradients — off-screen to an RGBA8 `Image`
  or live to a native window or WebAssembly canvas.
- **[viskit-pipeline](crates/viskit-pipeline/README.md)**: a cached, pull-based DAG over
  `viskit-filters` with typed node handles that recomputes only stale branches in parallel.
- **[python/](python/README.md)**: `pyo3` + `numpy` Python bindings built with `maturin`
  and tested against VTK 9.7.2 in the gate (outside the crates.io workspace).

Each crate's README has an example that runs as a test.

## How it differs from VTK

viskit borrows VTK's data model, cell type numbering and XML file formats at the boundary
so that ParaView opens what viskit writes and viskit reads what VTK writes, but it is not
a Rust port of VTK or ParaView (ARCHITECTURE.md §1):

- **Pure safe Rust**: a normal Cargo dependency with no C or C++ toolchain to build or
  link, and no `unsafe` code in library crates (ARCHITECTURE.md §2).
- **WebAssembly and WebGPU**: the same crates compile to `wasm32-unknown-unknown` and draw
  to a browser canvas with `wgpu`, alongside native off-screen and windowed rendering.
- **Immutable data and pure filters**: arrays are reference-counted (`Arc<[T]>`), datasets
  are `Send + Sync`, and filters are pure functions (`Filter::execute`) that run directly
  without mutable pipeline state; cached DAG execution (`viskit-pipeline`) is optional.
- **Native sparse volumes**: sparse trees such as `brodo`'s are held as `SparseVolume` and
  ray-marched directly rather than expanded into unstructured cells.
- **Focused scope**: no general GUI application, plugin system, MPI parallelism or solvers;
  VTK and ParaView already cover general interactive visualisation.

## Using it

Depend on the `viskit` facade crate from crates.io:

```toml
[dependencies]
viskit = "1"
# Or opt into WebGPU drawing and/or brodo sparse-grid conversions:
# viskit = { version = "1", features = ["render", "brodo"] }
```

Or depend on individual layer crates directly:

```toml
[dependencies]
viskit-core = "1"
viskit-io = "1"
viskit-filters = "1"
viskit-pipeline = "1"
viskit-render = "1"
viskit-brodo = "1"
```

- Needs Rust 1.98 or later (Edition 2024), with no C or C++ build dependencies.
- `viskit` (with default features or `render`), `viskit-core`, `viskit-io`,
  `viskit-filters`, `viskit-render` and `viskit-pipeline` build for
  `wasm32-unknown-unknown`; `viskit-render` includes a browser canvas example alongside
  native windowed and off-screen drawing.
- Tests run on Linux (x86-64), macOS (arm64) and Windows (x86-64) after each push, and VTK
  reads back every `.vtu`, `.vtp`, `.vti` and `.vtm` file the writers produce
  (TESTING.md T13).
- Follows semantic versioning: a minor version (`1.0` to `1.1`) adds, a patch version
  (`1.0.0` to `1.0.1`) only fixes, and only a major version (`1` to `2`) breaks what the
  crates promise. [CHANGELOG.md](CHANGELOG.md) lists what each release changes and anything
  it breaks.

## Documentation

- API reference on docs.rs:
  [viskit](https://docs.rs/viskit),
  [viskit-core](https://docs.rs/viskit-core),
  [viskit-io](https://docs.rs/viskit-io),
  [viskit-brodo](https://docs.rs/viskit-brodo),
  [viskit-filters](https://docs.rs/viskit-filters),
  [viskit-render](https://docs.rs/viskit-render) and
  [viskit-pipeline](https://docs.rs/viskit-pipeline).
- Architecture, scope and design map: [ARCHITECTURE.md](ARCHITECTURE.md) (purpose and scope
  in §1, layers in §4).
- VTK XML formats read and written, byte by byte: [docs/formats.md](docs/formats.md).
- What is built, what is next and open design questions: [ROADMAP.md](ROADMAP.md).

## How it is written

viskit is written by a human, its owner, together with AI coding agents. The owner sets
the direction, decides every rule and design question, and approves each release; the
agents write code, tests and documents under the rules in [AGENTS.md](AGENTS.md), which
are brodo's, adopted (ADR-0001). Every change lands only through the gate of static
checks, VTK oracle checks and tests (TESTING.md §4).

## Issues and pull requests

[Issues](https://github.com/akahmys/viskit/issues) are welcome: a bug report with steps to
reproduce and the expected result, or a feature request. An issue is worked on once the
owner applies the `owner-approved` label, and is closed by the owner (AGENTS.md S5). Do
not report a vulnerability in a public issue; report it privately as
[SECURITY.md](SECURITY.md) describes.

Pull requests from outside the repository are not accepted, and only collaborators can open
one. viskit is MIT OR Apache-2.0 and must hold no code derived from a copyleft project,
not even by translation or from memory (AGENTS.md S1). Because that cannot be established
for external patches, fixes are written here from an issue's steps and expected result,
never from code an issue carries (AGENTS.md S5).

## Working on viskit

Contributors, human or agent, start with [AGENTS.md](AGENTS.md). To build and test:

```bash
cargo build --workspace
cargo test --workspace --all-features
```

To set up a clone that can land a change:

1. Install the git hooks:

   ```bash
   git config core.hooksPath scripts/hooks
   ```

2. Install what the gate needs: `rustup` (selecting the toolchain pinned in
   `rust-toolchain.toml` plus the `wasm32-unknown-unknown` target), `cargo-deny`,
   `cargo-mutants`, `cargo-semver-checks`, `betterleaks` and `uv` (for the VTK Python
   oracle environment) at the versions `.github/workflows/audit.yml` installs, along with
   `python3` and `git`; for fuzzing and Miri, a nightly toolchain, `cargo-fuzz` and the
   `miri` component (TESTING.md §3).
3. Configure the local personal leak rules (AUDITING.md §2) at
   `~/.config/betterleaks/personal.toml` or `$PERSONAL_LEAKS`, and the local list of
   forbidden sources (AGENTS.md S1) at `~/.config/viskit/forbidden-sources` or
   `$VISKIT_FORBIDDEN_SOURCES` (falling back to brodo's list if present).
4. Run the gate:

   ```bash
   ./scripts/audit/verify_compliance.sh      # must end "=== AUDIT PASSED ==="
   ```

## Licence

MIT OR Apache-2.0, at your option: [LICENSE-MIT](LICENSE-MIT),
[LICENSE-APACHE](LICENSE-APACHE).
