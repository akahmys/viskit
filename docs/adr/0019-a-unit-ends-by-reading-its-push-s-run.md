# ADR-0019: A unit ends by reading its push's run on GitHub Actions

- **Status**: Accepted
- **Date**: 2026-11-10

## Context

TESTING.md §4 asked that the last push's run on GitHub Actions be read, every job, before
the next commit landed (brodo ADR-0034). Stage 2's retrospective, on 2026-11-10, found it
done for none of the four commits from 6f86845 to 32076bb: each next commit landed with the
previous run unread. Read afterwards, all five runs from 6f86845 to 8d93f36 had passed. The
rule named no point in a unit's work at which the run is read, so it was left to memory.

The owner chose, when asked in that retrospective, to make it a unit's last step.

## Decision

PLANNING.md §1, item 3: once a unit is pushed, its run on GitHub Actions is read, every
job, by `gh run watch`, before the next unit starts. Nothing enforces it; the gate needs
no GitHub access.

## Consequences

A unit ends a run's length later, about the time GitHub Actions takes, and a failure on
Linux or Windows is met before more work rests on it.
