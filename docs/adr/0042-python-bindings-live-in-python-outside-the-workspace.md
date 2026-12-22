# ADR-0042: Python bindings live in `python/` outside the Rust crates.io workspace

- **Status**: Amended
- **Date**: 2026-12-07

## Context

Stage 8 (`ROADMAP.md` §2) opened `Q-014`: where the `pyo3` Python bindings should live
(`crates/` or a separate directory outside the Rust crates.io workspace), how wheels
should be built, how NumPy arrays should be exchanged, and how `CODING.md` L1, Rule 12
and `TESTING.md` V8 apply to them.

Placing a `cdylib` Python extension crate inside `crates/` as a Rust workspace member
conflicts with three rules that govern the crates.io workspace:

1. `TESTING.md` V8 requires every workspace member to set `publish.workspace = true`
   (publishing to crates.io) and restricts each packaged crate to `Cargo.toml`,
   `README.md`, `LICENSE-*`, `src/` and `examples/`. A Python extension is distributed as
   wheels via `pyproject.toml`, not as a Rust library crate on crates.io.
2. `TESTING.md` V9 runs `cargo-semver-checks` against every workspace member's Rust
   library API, which does not apply to a `cdylib` Python module.
3. `cargo test --workspace` and `cargo clippy --workspace --all-targets` would require
   Python development headers and linking on every Rust-only build and CI job.

`TESTING.md` T6 already established the pattern for a non-member standalone Cargo
workspace in the repository (`fuzz/`).

## Decision

1. **Location (`CODING.md` L1, L3, L4)**: The `pyo3` Python bindings live in `python/` at
   the repository root as their own standalone Cargo workspace (`[workspace]`), outside
   the Rust crates.io workspace (`crates/`). `python/` depends on `../crates/viskit`
   (with `features = ["render"]`) by path, keeping bindings a thin user of the Rust
   crates (`ARCHITECTURE.md` §4).
   - `ARCHITECTURE.md` §3 lists `python/` in the repository layout tree (`CODING.md` L3).
   - `CODING.md` L1 names `python/` alongside `spikes/` and `fuzz/` as never a workspace
     member.
   - `CODING.md` L4 and `scripts/audit/workspace.py` (`SCRIPT_HOMES`) allow `.py` files
     under `python/` for the Python package and its `pytest` suite.
   - `.gitignore` and `.betterleaks.toml` ignore `python/target/`, `python/.pytest_cache/`
     and Python bytecode caches (`__pycache__/`, `*.py[cod]`).
2. **Wheel builds and dependencies (`CODING.md` Rule 12, L2, Rule 20)**:
   - Wheels are built with `maturin` (`python/pyproject.toml`, `build-backend = "maturin"`),
     targeting `target/wheels/` (`CODING.md` L2) and tested in `out/vtk-venv` alongside
     VTK 9.7.2 and NumPy (`TESTING.md` T13).
   - New external dependencies approved by the owner (`CODING.md` Rule 20): `pyo3`
     (MIT OR Apache-2.0) and `numpy` (`rust-numpy`, BSD-2-Clause), both on `deny.toml`'s
     allow-list.
   - `CODING.md` Rule 12 continues to hold for the Rust workspace (`crates/*`), and
     `python/` compiles no C or C++ build dependencies (`cc`).
3. **Distribution (`TESTING.md` V8)**: `TESTING.md` V8 applies to the crates.io workspace
   members (`crates/*`). `python/` is distributed as Python wheels; its `Cargo.toml` and
   `pyproject.toml` versions stay synchronised with the workspace version.
4. **NumPy interop and Python API surface**:
   - All ten VTK numeric types (`f32`, `f64`, `i8`..`i64`, `u8`..`u64`) map one-to-one to
     NumPy dtypes (`(N,)` for 1-component scalars, `(N, C)` for multi-component tuples).
   - Headless `Renderer.draw(scene, width, height)` returns an RGBA8 `numpy.ndarray` of
     shape `(height, width, 4)` and dtype `uint8`.
   - The extension exposes core datasets (`ImageData`, `PolyData`, `UnstructuredGrid`,
     `MultiBlock`, `CellType`), VTK readers and writers (`read_vti`/`vtp`/`vtu`/`vtm`/
     `pvti`/`pvtp`/`pvtu`/`vtk`, `write_vti`/`vtp`/`vtu`/`vtm` with explicit `limit` and
     `compression`), filters (`Threshold`, `Contour`, `Plane`, `Slice`, `Clip`, `Glyph`),
     `Pipeline`, and headless rendering (`ColourMap`, `Camera`, `Actor`, `Scene`,
     `Renderer`).

## Consequences

- The Rust crates.io workspace (`crates/*`), its audit gate (`verify_compliance.sh`),
  `cargo-semver-checks`, and `cargo publish --workspace` remain unaffected by Python
  tooling.
- Python users can build wheels from `python/` with `maturin` and exchange data directly
  with NumPy and VTK's Python.
- `python/` has its own `Cargo.lock` and is built and tested with `maturin` and `pytest`
  against VTK 9.7.2 in `out/vtk-venv`.

## Amendment (2026-12-22)

Keeping `python/` outside the Rust crates.io workspace left its manifest versions,
formatting, lints, dependency rules and `pytest` suite outside `verify_compliance.sh` and
`.github/workflows/audit.yml`, so a drift in `python/src/render.rs` formatting went
unnoticed until measured.

The audit gate now checks `python/` directly without making it a Rust workspace member:

1. `scripts/audit/workspace.py` verifies that `python/Cargo.toml` and
   `python/pyproject.toml` state the workspace version.
2. `scripts/audit/verify_compliance.sh` runs a `[Python]` step checking `cargo fmt`,
   `cargo clippy --all-targets -- -D warnings`, Rule 12 (`cargo tree` pulls no `cc`),
   Rule 13 (`cargo deny check`), pinned `maturin` and `pytest` versions in `out/vtk-venv`
   matching `.github/workflows/audit.yml`, `maturin develop`, and `pytest -q python/tests`.
3. `.github/workflows/audit.yml` installs pinned `maturin==1.16.0` and `pytest==9.2.0`
   into `out/vtk-venv` alongside VTK so the same `[Python]` step runs on GitHub Actions.
