# ADR-0037: The mutation run's downloads are tried three times

- **Status**: Accepted
- **Date**: 2026-12-06

## Context

Run 47523231657 of `.github/workflows/mutants.yml`, started on 2026-12-05 on commit
19076e1, failed in its first attempt: one `patient` job stopped in
`actions/download-artifact` with `Failed to ListArtifacts: Unable to make request:
ETIMEDOUT`, before it ran any mutant. Running the failed jobs again passed. The action, at
v8.0.2 (commit 9000827), takes no input for trying again: its `action.yml`, read on
2026-12-06, lists `name`, `artifact-ids`, `path`, `pattern`, `merge-multiple`,
`github-token`, `repository`, `run-id`, `skip-decompress` and `digest-mismatch`.

The workflow's header did not say that, with `patient` on (the default), `verdict` is
skipped and each `patient` job gives the verdict for its part.

## Decision

1. In `verdict` and in `patient`, the download is tried at most three times, with the
   same pinned action: the first two attempts carry `continue-on-error: true`; after a
   failed attempt a step removes `shards/` and waits 60 s; the third attempt fails the
   job. No action, permission or tool is added.
2. The header says that with `patient` on `verdict` is skipped, each `patient` job
   holding its part of the reports to every mutant listed.

## Consequences

- A download failing for a moment costs at most two minutes instead of a run again.
- A failure that lasts still fails the job, after the third attempt.
- Checked once (TESTING.md T3) on the branch `t3-download-retry`, pushed by the owner and
  then deleted, nothing of it reaching `main`: its first two attempts named an artifact
  that did not exist. In run 47581198351, on 2026-12-06, two shards over
  `crates/viskit-core/src/error.rs`, each of the 20 `patient` jobs failed both, ran both
  waits, and downloaded the two shards' reports on the third. The jobs then failed as
  `mutants.py` fails a list of no mutant, that file having none.
