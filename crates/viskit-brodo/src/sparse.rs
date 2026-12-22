//! A frozen grid of `f32` to a `SparseVolume`, for drawing (ADR-0026).

use std::sync::Arc;

use brodo::topology::LeafNumber;
use brodo::view::GridView;
use viskit_core::{LEAF_VALUES, SparseVolume, Tile};

use crate::Error;

/// A grid of `f32` as a `SparseVolume`, read from `view` without thawing it: its background,
/// its leaves in `GridView::regions`' order with their values copied once, and its tiles,
/// each the edge of its level, in index space as [`to_multiblock`](crate::to_multiblock)
/// places them (ARCHITECTURE.md §10).
///
/// # Errors
///
/// [`Error::Grid`] if brodo cannot read the view's leaves, tiles or values, and
/// [`Error::Block`] if viskit's data model refuses the volume, which it does not for a
/// grid brodo froze.
pub fn to_sparse(view: &GridView<'_, f32>) -> Result<SparseVolume, Error> {
    let regions = view.regions()?;
    let leaves = regions.leaves().to_vec();
    let mut values = Vec::with_capacity(leaves.len().saturating_mul(LEAF_VALUES));
    for n in (0_u32..).take(leaves.len()) {
        values.extend_from_slice(view.leaf(LeafNumber::new(n))?);
    }
    let mut tiles = Vec::with_capacity(regions.tiles().len());
    for &(level, origin, value) in regions.tiles() {
        // brodo's edges are 8, 128 and 4096, which a u32 holds.
        let edge = u32::try_from(level.edge()).unwrap_or(0);
        tiles.push(Tile::new(origin, edge, value)?);
    }
    Ok(SparseVolume::new(view.background(), leaves, Arc::from(values), tiles)?)
}
