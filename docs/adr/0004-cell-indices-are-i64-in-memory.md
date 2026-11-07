# ADR-0004: Cell offsets and connectivity are `i64` in memory

- **Status**: Accepted
- **Date**: 2026-11-07

## Context

ROADMAP.md §3 held Q-002: whether a `CellArray`'s offsets and connectivity are `i64` only,
or `i32` too for smaller files. VTK's XML formats write them as `Int32` or `Int64`. One
type in memory spares `CellArray`, and every piece of code that walks cells, a dispatch on
the index type; an `Int32` array read from a file is widened, which doubles its memory.

The owner chose `i64` in memory and either in files, when asked on 2026-11-07.

## Decision

- A `CellArray`'s offsets and connectivity are `Arc<[i64]>`, with no other index type in
  memory.
- `viskit-io` reads both `Int32` and `Int64` offsets and connectivity, widening the
  former. Which of the two a writer writes, and when, is decided with the writer.

## Consequences

- A cell's points are reached without a dispatch on the index type.
- A dataset read from a file of `Int32` indices holds twice their bytes in memory.
