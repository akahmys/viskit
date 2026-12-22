# ADR-0052: Tighten rule documents to their declared roles

- **Status**: Accepted
- **Date**: 2026-12-22

## Context

An audit of `AGENTS.md`, `PLANNING.md`, `CODING.md`, `TESTING.md` and `AUDITING.md`
against `AGENTS.md`'s document table and Writing Rule 1 ("One fact, one home") found three
kinds of drift:

1. `TESTING.md` §3 still carried a 30-line `fuzz/Cargo.toml` creation template even though
   `fuzz/Cargo.toml` has existed since Stage 1, while lacking run commands for the
   benchmarks (ADR-0051) and Python bindings (ADR-0042).
2. `TESTING.md` §4 restated `PLANNING.md` §1's end-of-unit requirements (`ROADMAP.md` §1
   and reading the push's GitHub Actions run).
3. `AUDITING.md` §2 and §3 restated rules owned by `AGENTS.md` (S1), `CODING.md` (Rule 13),
   `PLANNING.md` (§1) and `TESTING.md` (T2, T10), and its description of `.betterleaks.toml`'s
   allow-list had fallen behind `fuzz/` and `python/` entries.

## Decision

1. Keep every rule's substance unchanged; remove restatements and replace them with links
   to each rule's single home (`AGENTS.md` Writing Rule 1).
2. In `TESTING.md` §3, replace the `fuzz/Cargo.toml` template with a reference to the
   existing manifest, and add the commands for benchmarks and `python/`.
3. In `TESTING.md` §4, link to `PLANNING.md` §1 for `ROADMAP.md` §1 and reading the push's
   CI run rather than restating them.
4. In `AUDITING.md` §2 and §3, describe only what each script and tool checks, linking to
   the rule documents for the rules themselves, and bring the `.betterleaks.toml`
   allow-list summary in line with `.betterleaks.toml`.

## Consequences

- No rule is added, removed or loosened; `verify_compliance.sh` and `scripts/audit/documents.py`
  continue to pass with all links and section references verified.
- `AUDITING.md` and `TESTING.md` are shorter and stay accurate as rules and ignore lists
  evolve.
