# ADR-0014: The secret scan skips the fuzzer's inputs and findings

- **Status**: Amended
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

## Amendment (2026-12-09): the personal rules skip the same paths

The gate's scan of secrets, personal data and paths took 140 s of its 494 s, timed step
by step on 2026-12-09 at `650e258`. Of it, `betterleaks dir .` with the personal rules
took 75.7 s, reading 28.45 GB, where the same scan with `.betterleaks.toml` read 3.43 MB in
0.1 s: the personal rule file, which stays on the owner's machine, holds no allow-list,
so it read `target/` (55 GB on disk) and `out/`. Every other step of the scan took under
0.5 s; the steps timed one by one sum to 77 s, and the rest of the 140 s was not traced.

The directory scan is not covered by the scan through standard input: a committable file
that is not UTF-8, planted in a clone, failed `betterleaks dir .` and passed
`leak_input.py --tree | betterleaks stdin`, which leaves out what is not text.

Decision: the gate writes, under `target/`, a configuration that `[extend]`s the personal
rule file and holds `.betterleaks.toml`'s `[[allowlists]]` as the gate reads them, and the
directory scan with the personal rules runs on it. The gate fails unless it loads as
many rules as the personal file alone. Every other scan is unchanged. A trial on 2026-12-09,
skipping `target/` and `out/` alone, loaded the personal file's 3 rules and read
815.83 MB in 2.26 s.

The owner approved it on 2026-12-09. With a stand-in personal rule file, the derived
configuration loaded its one rule; a match planted in `target/` passed, where the bare file
failed it, and one planted in an untracked file at the root failed; a derived
configuration extending a missing file loaded no rules, which the count check fails.

What is skipped is git-ignored output, which cannot be committed (CODING.md Rule 14 names
what is committed), as the Consequences above say for the fuzzer's directories.
