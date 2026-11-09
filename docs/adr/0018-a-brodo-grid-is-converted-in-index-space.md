# ADR-0018: A brodo grid is converted in index space, a block per leaf and per tile

- **Status**: Amended
- **Date**: 2026-11-10

## Context

ADR-0017 had `viskit-brodo` convert a `GridView` straight to a `MultiBlock` of `ImageData`
leaves and tiles, but left open where the blocks lie. A brodo grid's metadata places voxels
in the world by a voxel size and a 3×4 affine map (brodo's ARCHITECTURE.md, section 4.7,
at v1.2.0), while viskit's `ImageData` holds an origin and a spacing, no direction
(ADR-0013), so an affine map that rotates or shears has no `ImageData` to hold it. brodo's
own `.vtu` puts each leaf voxel and tile in index space, a voxel a cell of edge 1 at its
lowest corner, a tile one cell of its region's size, values as cell data, leaves by leaf
number and then tiles (brodo's `crates/brodo/src/vtk.rs`, at v1.2.0).

Two answers were put to the owner on 2026-11-10: index space, as brodo's `.vtu`; or world
coordinates from the voxel size and the affine map's translation, refusing an affine map
that rotates or shears. The owner chose index space.

## Decision

- A grid is converted in index space: voxel `v` is the cell from `v` to `v + 1` along each
  axis. Its metadata, voxel size and affine map, is not applied.
- A leaf is an `ImageData` of 9³ points from the leaf's origin, spacing 1, its 512 values
  cell data in `GridView::leaf`'s order, x fastest, as VTK numbers an `ImageData`'s cells.
- A tile is an `ImageData` of 2³ points from the tile's origin, spacing its region's edge,
  its value one cell's data.
- The result is a `MultiBlock` of two, `leaves` and `tiles`, each a `MultiBlock` of the
  blocks in `GridView::regions`' order, leaves by leaf number and tiles by their place
  among the tile values. The background is not written.
- The values are one array, named by the caller, a scalar active as `Scalars` and a value
  of three components as `Vectors`.

## Consequences

A converted grid lies where brodo's `.vtu` puts it, so the two can be compared in ParaView,
and is shown in voxels, not in the world, whatever its metadata. Placing it in the world is
a later decision, taken with a use.

## Amendment, 2026-11-10

brodo holds any number of fields on one topology, each frozen as a view of its own, of
its own value type (brodo's ARCHITECTURE.md, section 4.2, at v1.2.0), and Stage 2 asked
for every field of a grid as an array of the same blocks. The owner asked for it on
2026-11-10.

- `Blocks` gathers several views into one set of blocks: the first view sets where the
  leaves and tiles lie, and each view added is refused, naming its array, unless its
  `GridView::regions` give the same leaves and tiles, in the same order, at the same
  levels. Each view is one array of each block, in the order added, and the first array
  of each role, scalar or vector, is the active one. `to_multiblock` is `Blocks` of one
  view.
- The regions are compared rather than `GridView::same_topology`, which would keep the
  first view borrowed; two trees whose leaves and tiles lie alike convert to the same
  blocks.
