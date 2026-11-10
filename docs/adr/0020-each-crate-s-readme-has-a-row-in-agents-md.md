# ADR-0020: Each crate's README has a row in AGENTS.md's table of documents, checked

- **Status**: Accepted
- **Date**: 2026-11-10

## Context

AGENTS.md said that each crate's README is added to its table of documents with the crate.
Stage 2's retrospective, on 2026-11-10, found no row for any of the three crates,
`viskit-core` and `viskit-io` since stage 0 and `viskit-brodo` since its first commit;
`scripts/audit/documents.py` checked that each README existed and was read in, not that
the table named it.

The owner chose, when asked in that retrospective, to add the rows and check them.

## Decision

AGENTS.md's table has a row linking each crate's README, and `scripts/audit/documents.py`
fails a crate in `project.py`'s `LAYERS` without one.

## Consequences

A new crate's README is reached from AGENTS.md from its first commit; the audit says so
when it is not.
