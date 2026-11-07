# ADR-0015: A unit's mutants run before its commit

- **Status**: Accepted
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
