# ADR-0055: Benchmarks compile in one codegen unit and audit scripts share `ROOT`

- **Status**: Accepted
- **Date**: 2026-12-22

## Context

`Cargo.toml` declared no `[profile.bench]`, so benchmark binaries were built with cargo's
default `codegen-units = 16`. Across runs or minor unrelated edits, Rust's default codegen
unit partitioning can shift inlining decisions and add noise to benchmark measurements.
`brodo` 3.0.0 (`7e1a392`) pinned `codegen-units = 1` in `[profile.bench]` for reproducible
benchmark code generation.

Separately, eight scripts under `scripts/audit/` and `scripts/hooks/commit_msg_check.py`
each repeated `ROOT = Path(__file__).resolve().parent.parent.parent` even though they
already import shared constants from `scripts/audit/project.py`.

## Decision

1. Set `codegen-units = 1` under `[profile.bench]` in the workspace `Cargo.toml`, and
   state it in `TESTING.md` T5.
2. Define `ROOT = Path(__file__).resolve().parent.parent.parent` once in
   `scripts/audit/project.py` and import it in the eight audit and hook scripts that
   already import from `scripts/audit/`. `scripts/audit/vtk_golden.py`, which runs under
   `python -I` (isolated mode without the script directory on `sys.path`), keeps its own
   definition.

## Consequences

- Benchmark binaries are compiled in a single codegen unit, reducing codegen-partition
  variance at a modest compile-time cost limited to `cargo bench`.
- The repository root path is defined in one place for the audit suite and hooks,
  simplifying maintenance and `selftest.py` integration.
