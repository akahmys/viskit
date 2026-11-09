# ADR-0017: A brodo grid is converted to VTK's kinds, not held as a dataset, until drawing needs one

- **Status**: Accepted
- **Date**: 2026-11-10

## Context

ROADMAP.md §3 held Q-007: how a sparse volume is held. ARCHITECTURE.md §5.4 put
`DataObject::Sparse(SparseVolume)` in `viskit-core`, and §10 had it hold a
`brodo::GridView`; but §4 and AGENTS.md S4 let only `viskit-brodo` depend on brodo, and
`GridView<'a, T>` borrows its bytes and is generic over its value type (brodo v1.2.0,
`crates/brodo/src/view.rs`), while a `DataObject` owns its data.

Three answers were put to the owner on 2026-11-10: converting a view straight to VTK's
kinds, leaving `DataObject::Sparse` until drawing needs it; a trait in `viskit-core`, free
of brodo, that `viskit-brodo` implements over bytes it owns; or `viskit-core` depending on
brodo, which changes S4. Stage 2's exit asks only that a grid be written as `.vtm` and read
back by VTK with every value the same (ROADMAP.md §2); a sparse tree held as a dataset is
what ray marching on the GPU needs (§9, Stage 3). ADR-0009 already has a held variant
written when something calls it.

The owner chose the first on 2026-11-10.

## Decision

- `viskit-brodo` converts a `GridView` straight to VTK's kinds, as §10 lists them, reading
  where its leaves and tiles lie by `GridView::regions` and a leaf's values by
  `GridView::leaf`, without thawing the grid; the only values copied are those of the
  arrays the result holds.
- `DataObject::Sparse` stays held: how a sparse volume is held as a dataset is decided when
  drawing needs one (Stage 3), by an ADR of its own.

## Consequences

Stage 2's first item is the conversion, not a `DataObject::Sparse`. A grid read into viskit
is a `MultiBlock` of `ImageData` (or an unstructured grid), as large as its leaves and tiles
make it; a grid is not held whole, without expanding it, until Stage 3.
