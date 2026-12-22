# ADR-0056: Audit self-test and clean-tree `pre-push` gate hook

- **Status**: Accepted
- **Date**: 2026-12-22

## Context

`scripts/audit/verify_compliance.sh` ran each hand-written audit and hook script only on
the clean working tree, so a script accidentally broken into passing everything would go
unnoticed until someone broke a rule by hand (TESTING.md T3).

Separately, nothing mechanically prevented `git push` from pushing a commit whose working
tree was dirty or for which `verify_compliance.sh` had not passed on the committed tree.

`brodo` 3.0.0 (`7e1a392`) closed both gaps with `scripts/audit/selftest.py` and
`scripts/hooks/pre-push` backed by `target/gate-passed/<sha>`.

## Decision

1. Copy and adapt `scripts/audit/selftest.py` from `brodo` (`7e1a392`, AGENTS.md S2) and
   run it in `scripts/audit/verify_compliance.sh` as the `[T3]` step. It runs each
   hand-written audit and hook script on a copy of the working tree in `target/selftest/`
   once clean (must exit 0) and once with an injected defect (must exit with its expected
   non-zero status), covering `documents.py`, `source.py` (including `--errors` and
   `--ignores`), `mutants.py`, `paths.py`, `lint_filter.py`, `commit_msg_check.py`
   (missing ADR and S5 closing keyword), `claude_guard.py`, `provenance_guard.py`,
   `pre-push`, and `rss_guard.py`.
2. Copy `scripts/hooks/pre-push` from `brodo` (`7e1a392`, AGENTS.md S2) and record
   `target/gate-passed/<sha>` at the end of `scripts/audit/verify_compliance.sh` only when
   the working tree was clean and `HEAD` unchanged from the gate's start to its end.
   `pre-push` refuses any push while the working tree has changes or when any pushed
   commit lacks `target/gate-passed/<commit>`.

## Consequences

- Every gate run verifies that the hand-written audit scripts and hooks still catch the
  defects they exist to find, and `selftest.py` itself is exercised on GitHub Actions as
  well as locally.
- Pushing to `origin` now requires committing first and running
  `./scripts/audit/verify_compliance.sh` on the clean committed tree so
  `target/gate-passed/<sha>` is recorded before `git push`.
