# ADR-0003: Points are `f32` or `f64`, held in the type they are given

- **Status**: Accepted
- **Date**: 2026-11-07

## Context

ROADMAP.md §3 held Q-001: whether a dataset's points are `f32`, `f64`, or either. VTK's
XML formats write a dataset's `Points` as a `DataArray` of `Float32` or `Float64`, and a
solver may write either. Holding one type in memory would convert the other on every read
and turn a round trip through viskit into a change of type (ARCHITECTURE.md §2, P4), and
`f32` alone would lose double-precision coordinates. Holding either costs a dispatch on
the element type in code that reads points.

The owner chose "either", when asked on 2026-11-07.

## Decision

- A dataset's points are a `DataArray` of `F32` or `F64`, three components per point, held
  in the type they were read or given in. Nothing in `viskit-core` converts them.
- Points of any other element type are refused with a typed error naming the type
  (CODING.md Rule 21).
- A filter that needs one type converts its input itself.

## Consequences

- Code over points dispatches on two element types, not on all ten of `DataArray`.
- A file's points are written back in the type they were read in.
