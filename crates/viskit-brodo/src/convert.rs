//! A frozen grid to a `MultiBlock` of `ImageData` leaves and tiles, in index space
//! (ARCHITECTURE.md §10, ADR-0018).

use brodo::tree::Coord;
use brodo::view::GridView;
use viskit_core::{Array, Attributes, ImageData, MultiBlock};

use crate::Error;
use crate::value::Value;

/// The points along each axis of a leaf's block: its 8 voxels and one more.
const LEAF_POINTS: usize = 9;

/// A grid's leaves and tiles as a `MultiBlock` of two, `leaves` and `tiles`, each a
/// `MultiBlock` of `ImageData`, read from `view` without thawing it, its values one array
/// named `name`, as ARCHITECTURE.md §10 states.
///
/// Leaves are named `leaf N` by leaf number, tiles `tile N` by their place among the tile
/// values. Voxel `v` is the cell from `v` to `v + 1`: the grid's voxel size and affine map
/// are not applied, and its background is not written.
///
/// # Errors
///
/// [`Error::Grid`] if brodo cannot read the view's leaves, tiles or values.
pub fn to_multiblock<T: Value>(view: &GridView<'_, T>, name: &str) -> Result<MultiBlock, Error> {
    let regions = view.regions()?;
    let mut leaves = MultiBlock::new();
    for (n, &origin) in (0_u32..).zip(regions.leaves()) {
        let values = view.leaf(n)?;
        let image = ImageData::new([LEAF_POINTS; 3], corner(origin), [1.0; 3])?;
        leaves.push(format!("leaf {n}"), image.with_cell_data(cell_data(name, values.to_vec())?)?);
    }
    let mut tiles = MultiBlock::new();
    for (n, &(level, origin, value)) in regions.tiles().iter().enumerate() {
        let edge = f64::from(level.edge());
        let image = ImageData::new([2; 3], corner(origin), [edge; 3])?;
        tiles.push(format!("tile {n}"), image.with_cell_data(cell_data(name, vec![value])?)?);
    }
    let mut grid = MultiBlock::new();
    grid.push("leaves", leaves);
    grid.push("tiles", tiles);
    Ok(grid)
}

/// A voxel's lowest corner, in index space.
fn corner(v: Coord) -> [f64; 3] {
    v.map(f64::from)
}

/// The values as the one array of a block's cell data, active as their type's attribute.
fn cell_data<T: Value>(name: &str, values: Vec<T>) -> Result<Attributes, Error> {
    let mut attributes = Attributes::new();
    let index = attributes.push(Array::new(name, T::COMPONENTS, T::data(values))?);
    attributes.set_active(T::ATTRIBUTE, index)?;
    Ok(attributes)
}

#[cfg(test)]
mod tests {
    use super::corner;

    /// Index space: a voxel's corner is its coordinates, the least `i32` included
    /// (ARCHITECTURE.md §10).
    #[test]
    fn a_corner_is_the_voxel_coordinates() {
        let bits = corner([-3, 0, i32::MIN]).map(f64::to_bits);
        assert_eq!(bits, [-3.0, 0.0, f64::from(i32::MIN)].map(f64::to_bits));
    }
}
