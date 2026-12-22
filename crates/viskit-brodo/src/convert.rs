//! A frozen grid to a `MultiBlock` of `ImageData` leaves and tiles, in index space
//! (ARCHITECTURE.md §10, ADR-0018).

use brodo::topology::LeafNumber;
use brodo::tree::{Coord, TileLevel};
use brodo::view::GridView;
use viskit_core::{Array, Attributes, ImageData, MultiBlock};

use crate::Error;
use crate::value::Value;

/// The points along each axis of a leaf's block: its 8 voxels and one more.
const LEAF_POINTS: usize = 9;

/// A grid's leaves and tiles as a `MultiBlock` of two, `leaves` and `tiles`, each a
/// `MultiBlock` of `ImageData`, read from `view` without thawing it, its values one array
/// named `name`, as ARCHITECTURE.md §10 states: [`Blocks`] of one view.
///
/// # Errors
///
/// [`Error::Grid`] if brodo cannot read the view's leaves, tiles or values.
pub fn to_multiblock<T: Value>(view: &GridView<'_, T>, name: &str) -> Result<MultiBlock, Error> {
    Blocks::new(view, name)?.into_multiblock()
}

/// The blocks of a grid's leaves and tiles, gathering an array from each view of a field on
/// one topology, as ARCHITECTURE.md §10 states.
///
/// Leaves are named `leaf N` by leaf number, tiles `tile N` by their place among the tile
/// values. Voxel `v` is the cell from `v` to `v + 1`: the grid's voxel size and affine map
/// are not applied, and its background is not written. Each view added is one more array of
/// each block, in the order added; the first array of each role, scalar or vector, is the
/// active one.
#[derive(Debug, Clone)]
pub struct Blocks {
    leaves: Vec<(Coord, Attributes)>,
    tiles: Vec<(TileLevel, Coord, Attributes)>,
}

impl Blocks {
    /// The blocks of `view`'s leaves and tiles, its values the array `name`, read without
    /// thawing it.
    ///
    /// # Errors
    ///
    /// [`Error::Grid`] if brodo cannot read the view's leaves, tiles or values.
    pub fn new<T: Value>(view: &GridView<'_, T>, name: &str) -> Result<Self, Error> {
        let regions = view.regions()?;
        let leaves = regions.leaves().iter().map(|&o| (o, Attributes::new())).collect();
        let tiles = regions.tiles().iter().map(|&(l, o, _)| (l, o, Attributes::new())).collect();
        let mut blocks = Self { leaves, tiles };
        blocks.push_values(view, regions.tiles(), name)?;
        Ok(blocks)
    }

    /// Adds `view`'s values as the array `name` of each block.
    ///
    /// # Errors
    ///
    /// [`Error::Topology`], naming `name`, unless `view`'s leaves and tiles lie where the
    /// first view's do, in the same order and at the same levels, and then nothing is
    /// added; [`Error::Grid`] if brodo cannot read the view's leaves, tiles or values.
    pub fn add<T: Value>(&mut self, view: &GridView<'_, T>, name: &str) -> Result<(), Error> {
        let regions = view.regions()?;
        let leaves_alike = regions.leaves().iter().eq(self.leaves.iter().map(|(o, _)| o));
        let tiles_alike = regions
            .tiles()
            .iter()
            .map(|&(l, o, _)| (l, o))
            .eq(self.tiles.iter().map(|&(l, o, _)| (l, o)));
        if !(leaves_alike && tiles_alike) {
            return Err(Error::Topology(name.to_owned()));
        }
        self.push_values(view, regions.tiles(), name)
    }

    fn push_values<T: Value>(
        &mut self,
        view: &GridView<'_, T>,
        tiles: &[(TileLevel, Coord, T)],
        name: &str,
    ) -> Result<(), Error> {
        let mut arrays = Vec::with_capacity(self.leaves.len());
        for n in (0_u32..).take(self.leaves.len()) {
            arrays.push(array(name, view.leaf(LeafNumber::new(n))?)?);
        }
        for ((_, data), a) in self.leaves.iter_mut().zip(arrays) {
            push::<T>(data, a)?;
        }
        for ((_, _, data), &(_, _, value)) in self.tiles.iter_mut().zip(tiles) {
            push::<T>(data, array(name, &[value])?)?;
        }
        Ok(())
    }

    /// The `MultiBlock` of two, `leaves` and `tiles`, each a `MultiBlock` of `ImageData`.
    ///
    /// # Errors
    ///
    /// [`Error::Block`] if viskit's data model refuses a block, which it does not for blocks
    /// `Blocks` made.
    pub fn into_multiblock(self) -> Result<MultiBlock, Error> {
        let mut leaves = MultiBlock::new();
        for (n, (origin, data)) in self.leaves.into_iter().enumerate() {
            let image = ImageData::new([LEAF_POINTS; 3], corner(origin), [1.0; 3])?;
            leaves.push(format!("leaf {n}"), image.with_cell_data(data)?);
        }
        let mut tiles = MultiBlock::new();
        for (n, (level, origin, data)) in self.tiles.into_iter().enumerate() {
            let edge = f64::from(level.edge());
            let image = ImageData::new([2; 3], corner(origin), [edge; 3])?;
            tiles.push(format!("tile {n}"), image.with_cell_data(data)?);
        }
        let mut grid = MultiBlock::new();
        grid.push("leaves", leaves);
        grid.push("tiles", tiles);
        Ok(grid)
    }
}

/// A voxel's lowest corner, in index space.
fn corner(v: Coord) -> [f64; 3] {
    v.map(f64::from)
}

/// The values as an array named `name`.
fn array<T: Value>(name: &str, values: &[T]) -> Result<Array, Error> {
    Ok(Array::new(name, T::COMPONENTS, T::data(values))?)
}

/// Adds `array` to a block's cell data, active in its type's role if none is yet.
fn push<T: Value>(data: &mut Attributes, array: Array) -> Result<(), Error> {
    let first = data.active(T::ATTRIBUTE).is_none();
    let index = data.push(array);
    if first {
        data.set_active(T::ATTRIBUTE, index)?;
    }
    Ok(())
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
