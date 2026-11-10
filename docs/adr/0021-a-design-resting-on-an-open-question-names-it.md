# ADR-0021: A part of the design resting on an open question names it, and states no design for it

- **Status**: Accepted
- **Date**: 2026-11-10

## Context

From stage 0, ARCHITECTURE.md §5.4 put `DataObject::Sparse(SparseVolume)` in
`viskit-core`, and §10 had it hold a `brodo::GridView`, while Q-007, how a sparse volume
is held, was open. The design could not be built: only `viskit-brodo` may depend on brodo
(§4, AGENTS.md S4), and a `GridView` borrows its bytes. It was found when Stage 2 began the
code, and answered by ADR-0017. Stage 2's retrospective, on 2026-11-10, found that a held
part had stated, as the design, what an open question left open.

The owner chose, when asked in that retrospective, to make it a rule.

## Decision

PLANNING.md §2, item 2: until an open question is answered, a part of ARCHITECTURE.md
that rests on it names it (`Q-NNN`) and states no design for what it leaves open. Held by
review alone.

## Consequences

ARCHITECTURE.md says less of a held part until its question is answered, and what it does
say is not to be built on as settled.
