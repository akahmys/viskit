# ADR-0014: The secret scan skips the fuzzer's inputs and findings

- **Status**: Accepted
- **Date**: 2026-11-08

## Context

`.betterleaks.toml` skipped only the directories `.gitignore` ignores for build and run
output, among them `fuzz/target/`, and not `fuzz/corpus/`, `fuzz/artifacts/` or
`fuzz/coverage/`, which `.gitignore` also ignores and where cargo-fuzz keeps its inputs,
findings and coverage (TESTING.md T6). During stage 1 the gate's scan of the tree found
keys in the fuzzer's random inputs twice, and passed only once the corpus was deleted; a
fuzz run before the gate, as T6 asks before a stage closes, would fail it each time.

The owner chose, when asked in stage 1's retrospective on 2026-11-08, to skip them.

## Decision

- The three directories join `.betterleaks.toml`'s path allow-list, each at the root
  alone, as the allow-list's other entries are, so that a directory of the same name
  deeper in the tree is still read.
- `FUZZ_DIRS` in `scripts/audit/project.py` lists cargo-fuzz's four directories, and
  `scripts/audit/paths.py` fails unless each is git-ignored at the root and in the
  allow-list, as it does for `OUTPUT_DIRS` (CODING.md L2).

A path into a home directory planted in `fuzz/corpus/` failed the scan without the
allow-list's entries and passed with them; removing them failed `paths.py`.

## Consequences

Nothing in those directories is scanned, a real secret written there included. They are
git-ignored, so none of it can be committed, and the scan of what git would commit, and of
the history, is unchanged.
