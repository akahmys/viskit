# ADR-0051: Benchmarks use brodo's harness for `viskit-io`, `viskit-filters` and `viskit-render`

- **Status**: Accepted
- **Date**: 2026-12-22

## Context

`TESTING.md` T5 and T10 carried brodo's benchmark rules from the start (ADR-0001), and
`scripts/hooks/commit_msg_check.py` already checked `Benchmarks` lines and
`out/bench/<crate>/report.tsv` for any crate with `crates/<crate>/benches/<crate>.rs`, but
viskit had not yet copied the harness or added a benchmark for any crate. Performance
changes in VTK I/O, parallel filters and headless rendering therefore had no dated
baselines to hold them to.

## Decision

1. Copy brodo's std-only benchmark harness (`crates/brodo/benches/harness/mod.rs`, commit
   `7e1a392b78433ba0b9e7571acdeb047672652ccb`) into
   `crates/viskit-core/benches/harness/mod.rs` (AGENTS.md S2), adapted only for viskit's
   Rule 22 (`or_fun_call`) and doc links. `viskit-core` itself has no benchmark target; the
   benchmarked crates include the shared module via `#[path]`.
2. Add a `[[bench]]` target (`harness = false`) and dated `benches/baseline.tsv` to each of:
   - `viskit-io` (`crates/viskit-io/benches/viskit-io.rs`): in-memory `.vti` (raw, LZ4,
     zlib), `.vtu` (raw, LZ4) and `.vtp` (raw) write and read on realistic grids.
   - `viskit-filters` (`crates/viskit-filters/benches/viskit-filters.rs`): `Contour`,
     `Threshold`, `Slice` on a 64³ `ImageData`, `Clip` and `ExtractSurface` on a 24³-cell
     hexahedral `UnstructuredGrid`, and `PolyDataNormals` on the contoured sphere.
   - `viskit-render` (`crates/viskit-render/benches/viskit-render.rs`): `512×512` headless
     rendering of shaded `PolyData`, an `ImageData` slice and a `SparseVolume` ray-marched
     isosurface.
3. Update `TESTING.md` T5 to name `crates/viskit-core/benches/harness/mod.rs` as the
   enforcing harness.

## Consequences

- `commit_msg_check.py` enforces T10 on every commit touching `src/` of `viskit-io`,
  `viskit-filters` or `viskit-render`: either a fresh `out/bench/<crate>/report.tsv` with
  every item `ok` (and pair spread within 10 %) or `Benchmarks: not on a timed path`.
- `viskit-io` and `viskit-render` gain `rayon` as a `dev-dependency` only, so the shared
  harness configures rayon's pool size uniformly without affecting published library
  dependencies.
- Published crates remain free of benchmark files (`Cargo.toml` `include`, TESTING.md V8).
