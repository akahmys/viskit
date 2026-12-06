# ADR-0038: Deduplicate the audit gate, CI workflows and rule documents

- **Status**: Accepted
- **Date**: 2026-12-06

## Context

An audit of `scripts/audit/`, `scripts/hooks/`, `.github/workflows/` and the phase documents
after 0.6.1 found repeated work that slowed every gate and CI run without adding coverage:

1. `.github/workflows/mutants.yml` compiled `cargo-mutants@27.1.0` from source inside every
   `shard`, `verdict` and `patient` runner (up to 180 builds per run).
2. `scripts/audit/verify_compliance.sh` ran `cargo metadata` seven times, ran two separate
   JSON `cargo clippy --lib --bins --all-features` passes for Rules 2 and 3, invoked
   `cargo clippy --target wasm32-unknown-unknown` once per crate, and dumped the entire
   working tree and git history twice locally when scanning with `.betterleaks.toml` and
   `$PERSONAL`.
3. `scripts/audit/source.py` invoked `git ls-files` four times per crate and re-lexed every
   `src/*.rs` file four times per run; `scripts/audit/leak_input.py` read every tree file
   twice; `scripts/audit/workspace.py` called `git ls-files` twice in `layout()` and re-read
   the root licence files for each crate; `scripts/hooks/pre-commit` ran `paths.py` twice on
   failure; and `.claude/settings.json` split two `"matcher": "*"` hooks across two blocks.
4. `scripts/audit/mutants.py`'s `count()` omitted `--all-features`, disagreeing with
   `mutants()` and `listing()`.
5. Minor wording drift existed in `CODING.md` (L4 omitting Antigravity hooks), `TESTING.md`
   (stale pre-0.1 bootstrap qualifiers and §4 vs PLANNING.md §1 wording), `AUDITING.md`
   (Rule 3 step description), and `.betterleaks.toml` (stale 100-rule comment).

## Decision

1. `.github/workflows/mutants.yml` builds `cargo-mutants@27.1.0` once in `plan`, uploads the
   binary as an artifact (`cargo-mutants-bin`), and downloads it in `shard`, `verdict` and
   `patient`. `.github/workflows/audit.yml` combines its two `apt-get install` commands.
2. `scripts/audit/verify_compliance.sh` caches `cargo metadata` once, combines Rule 2's
   panic lints and Rule 3's `clippy::indexing_slicing` into one JSON `cargo clippy` pass
   filtered by `lint_filter.py` for each step, batches `WASM_CRATES` into one wasm32
   `cargo clippy` invocation, dumps `leak_input.py --tree` and `--history` once to a
   temporary file under `target/` reused by `.betterleaks.toml` and `$PERSONAL`, and fixes
   its stdin failure hint to include `-c .betterleaks.toml` and `--history`.
3. `scripts/audit/source.py` caches `committable()`, raw file text and blanked code per
   process; `scripts/audit/leak_input.py`, `scripts/audit/workspace.py` and
   `scripts/hooks/pre-commit` avoid redundant reads and subprocesses; `scripts/audit/mutants.py`'s
   `count()` passes `--all-features`; `.claude/settings.json` merges its two `*` matcher
   blocks; and `.betterleaks.toml`, `CODING.md`, `TESTING.md` and `AUDITING.md` are aligned.

## Consequences

- Every check enforces the same rules as before with fewer subprocesses, less redundant
  compilation on GitHub Actions, and consistent `--all-features` mutant counting.
- Rule 2 and Rule 3 remain independent steps in `verify_compliance.sh`, each failing on its
  own lints.
