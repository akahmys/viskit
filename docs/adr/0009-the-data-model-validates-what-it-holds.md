# ADR-0009: The data model's types validate what they hold

- **Status**: Amended
- **Date**: 2026-11-07

## Context

ARCHITECTURE.md §5 had drawn `Array` and `CellArray` with public fields. With public
fields no type can hold an invariant: that an array's length is a whole number of tuples,
that offsets start at 0 and never decrease, that connectivity names only points that
exist, that an attribute array has one tuple per point or cell. Every user of the types,
`viskit-io` first, would have to check them again.

ADR-0006 had left to `viskit-core`'s design whether `CellType` is `#[non_exhaustive]`.
Marking the public enums so would make every user's `match` need a wildcard arm, losing
outside the crate what CODING.md Rule 7 gains inside it; before 1.0 a new variant breaks no
promise (TESTING.md V2).

ARCHITECTURE.md §5.4 had named a `DataSet` trait and variants of `DataObject` for held
kinds, none of which anything yet calls (ARCHITECTURE.md §2, P1).

The owner chose each point below, when asked on 2026-11-07.

## Decision

- The fields of `viskit-core`'s types are private. Each type is made by a constructor that
  refuses what breaks its invariants with a typed error, and read through accessors. The
  refusals are stated in each item's rustdoc.
- No public enum of `viskit-core` is `#[non_exhaustive]`. The question is taken up again
  by the survey before 1.0 (TESTING.md T14).
- The `DataSet` trait, and `DataObject`'s variants for the held kinds, are written when
  something calls them.

## Consequences

- A dataset that exists is consistent: code over it indexes through ids its constructor
  checked (CODING.md Rule 3).
- Building a dataset is fallible, and a reader maps a constructor's error into its own.

## Amendment (2026-11-07)

The first oracle test, VTK 9.7.2 reading back a `.vtu` viskit wrote (ADR-0010), found an
active `Normals` of two components dropped: VTK's attributes accept an active array only
of certain numbers of components. Measured with VTK 9.7.2's Python on 2026-11-07, setting
each role active on arrays of 1 to 10 components: scalars took any, vectors and normals 3,
texture coordinates 1 to 3, and tensors 6 or 9. The owner chose, when asked on
2026-11-07, that `viskit-core` refuses the rest, so that no dataset holds an active array
VTK would drop: `Attributes::set_active` refuses an array whose components its role does
not take.
