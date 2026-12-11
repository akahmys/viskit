# ADR-0015: A unit's mutants run before its commit

- **Status**: Amended
- **Date**: 2026-11-08

## Context

TESTING.md T11 ran every mutant before a stage closed. Stage 0's run, its first, missed 37
mutants, each needing a test (ROADMAP.md §1). In stage 1 the mutants of `read/` were run
before each unit's commit, unasked: the first run missed 17, among them an accessor no test
read and a default no test relied on, each killed by a test before the commit, and the last
run of `read/` missed none. A missed mutant found within a unit is fixed while its code is
fresh; found at the stage's close, it is a backlog.

The owner chose, when asked in stage 1's retrospective on 2026-11-08, to make it the rule.

## Decision

TESTING.md T11: before a unit's commit, the mutants of each file under `crates/*/src/` it
changes are run through `scripts/audit/mutants.py --run`, naming the files with `-f`, and
the run passes as the stage's run does. Nothing enforces it; the stage's run still closes
each stage.

## Consequences

A unit takes longer by the run of its files' mutants. The stage's run should find little.

## Amendment, 2026-11-10

TESTING.md §3 showed the command for a mutant applied by hand (T3) with `--lib` only.
Every hand-applied mutant of Stage 2 was guarded by a test in `tests/`, run with
`--test <target>` instead; Stage 2's retrospective found the command did not say so. The
owner chose, when asked in that retrospective, that it should: §3 says a test in `tests/`
runs the same way with `--test <target>` for `--lib`.

## Amendment, 2026-12-11

Filling the test gaps of `mesh_ops.rs` and `calculator.rs` left four mutants no test could
tell from the original. The owner chose, when asked on 2026-12-11, to delete the code two
of them stood on, a guard and a bound that changed nothing, and to exclude the other in
`.cargo/mutants.toml` as `[same]`: `||` → `&&` in `cluster_key`, where either condition
alone already gives index 0. It was the file's first exclusion.
