# ADR-0006: Cell types are VTK's linear cells until a use needs more

- **Status**: Accepted
- **Date**: 2026-11-07

## Context

ROADMAP.md §3 held Q-004: when higher-order cells and polyhedra join `CellType`. VTK's
linear cells are numbered 1 to 14. A higher-order cell with a fixed number of points fits
`CellArray` as it is, so adding one later costs a variant, its point count, its section in
docs/formats.md and its oracle tests; CODING.md Rule 7 makes every `match` over
`CellType` fail to compile until it handles the variant. A polyhedron needs its faces held
apart from its points, which changes `UnstructuredGrid` and its reading and writing.
Before 1.0 a new variant breaks no promise (TESTING.md V2); from 1.0 one added to an
exhaustive public enum raises MAJOR.

The owner chose to add them when a use needs them, when asked on 2026-11-07, after asking
what adding them later would cost.

## Decision

- `CellType` holds VTK's linear cells, 1 to 14, and no other.
- A cell type outside them is refused with a typed error naming its number (CODING.md
  Rule 21).
- A higher-order cell or the polyhedron joins `CellType` when a use needs it, by an
  amendment of this record.

## Consequences

- A file holding higher-order cells or polyhedra is refused, never read in part.
- Whether `CellType` is `#[non_exhaustive]` is left to the design of `viskit-core`.
