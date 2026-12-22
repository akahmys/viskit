# ADR-0053: Mechanize S4 `brodo` isolation, S5 closing-keyword ban and V8 package metadata

- **Status**: Accepted
- **Date**: 2026-12-22

## Context

Surveying every rule marked as enforced by `nothing` in `AGENTS.md`, `CODING.md` and
`TESTING.md` showed that most require semantic or human judgment, while three can be
checked mechanically offline with zero false positives:

1. `AGENTS.md` S5 forbids closing keywords (`close`/`fix`/`resolve` + `#<n>`) in commit
   messages; `commit_msg_check.py` did not check for them.
2. `AGENTS.md` S4 restricts `brodo` to `viskit-brodo` in library code (allowing `brodo`
   in tests, examples and benchmarks); `workspace.py` did not check normal/build
   dependencies for `brodo`.
3. `TESTING.md` V8 expects crates.io metadata (`keywords`, `categories`, and
   `[package.metadata.docs.rs]` for crates with features); `crates/viskit/Cargo.toml`
   lacked `[package.metadata.docs.rs]`, and `workspace.py` did not check them.

## Decision

1. **`scripts/hooks/commit_msg_check.py` (AGENTS.md S5)**: reject any commit message
   matching a GitHub closing keyword (`close[sd]?`, `fix(?:e[sd])?`, `resolve[sd]?`)
   followed by `#<n>` (or `<owner>/<repo>#<n>`), in both the `commit-msg` hook and the
   `--commits` audit.
2. **`scripts/audit/workspace.py` (AGENTS.md S4)**: fail any workspace member other than
   `viskit-brodo` that declares `brodo` as a normal or build dependency (leaving
   `dev-dependencies` permitted per S4).
3. **`scripts/audit/workspace.py` and `crates/viskit/Cargo.toml` (TESTING.md V8)**:
   - Require every published crate to declare 1–5 `keywords` and 1–5 `categories`.
   - Require every published crate that declares `[features]` to set
     `[package.metadata.docs.rs] all-features = true`, and add that table to
     `crates/viskit/Cargo.toml`.
4. Update the `Enforced by` columns of `AGENTS.md` (S4, S5) and `TESTING.md` (V8), and
   the step summaries in `AUDITING.md`.

## Consequences

- S4 `brodo` isolation, S5 closing-keyword prohibition and V8 crates.io/docs.rs metadata
  are enforced automatically on every commit and gate run.
- Rules that remain inherently semantic (S1–S3 truth, Rule 5, 16, 21, T3, T4, T8, T9,
  T12, T14, T15, V2, V5) stay held by human review without brittle heuristics.
