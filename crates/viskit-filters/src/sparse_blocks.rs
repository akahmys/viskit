//! Expand a [`SparseVolume`] into a [`MultiBlock`] of [`ImageData`] leaf and tile blocks
//! (ADR-0034).

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{
    Array, Attribute, Attributes, DataArray, ImageData, LEAF_VALUES, MultiBlock, SparseVolume,
};

use crate::{Error, Filter};

/// Points along each axis of a leaf block: 8 voxels plus 1 point.
const LEAF_POINTS: usize = 9;

/// Points along each axis of a uniform tile block: 1 cell across its extent.
const TILE_POINTS: usize = 2;

/// Expands a [`SparseVolume`] into a two-child [`MultiBlock`] (`"leaves"` and `"tiles"`)
/// holding [`ImageData`] cell-scalar blocks for each leaf (`[9, 9, 9]` points) and tile
/// (`[2, 2, 2]` points) while omitting background voxels (ARCHITECTURE.md §6, ADR-0034).
#[derive(Debug, Clone, PartialEq)]
pub struct SparseToBlocks {
    name: String,
    origin: [f64; 3],
    voxel_size: f64,
    include_tiles: bool,
}

impl SparseToBlocks {
    /// Creates a filter storing each block's active `Float32` cell scalars under `name`.
    ///
    /// Defaults to index-space coordinates (`origin = [0.0; 3]`, `voxel_size = 1.0`) and
    /// `include_tiles = true`.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), origin: [0.0; 3], voxel_size: 1.0, include_tiles: true }
    }

    /// Sets the world-space origin corresponding to index voxel `[0, 0, 0]`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::NonFiniteOrigin`] if any component of `origin` is `NaN` or infinite.
    pub fn origin(mut self, origin: [f64; 3]) -> Result<Self, Error> {
        if !origin.iter().all(|c| c.is_finite()) {
            return Err(Error::NonFiniteOrigin);
        }
        self.origin = origin;
        Ok(self)
    }

    /// Sets the edge length of one index-space voxel in world units.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidVoxelSize`] if `size` is non-finite or less than or equal to
    /// zero.
    pub fn voxel_size(mut self, size: f64) -> Result<Self, Error> {
        if !size.is_finite() || size <= 0.0 {
            return Err(Error::InvalidVoxelSize(size));
        }
        self.voxel_size = size;
        Ok(self)
    }

    /// Controls whether [`SparseVolume::tiles`] are emitted into the `"tiles"` child block.
    #[must_use]
    pub fn include_tiles(mut self, include: bool) -> Self {
        self.include_tiles = include;
        self
    }

    fn world_origin(&self, coord: [i32; 3]) -> [f64; 3] {
        [0, 1, 2].map(|axis| self.origin[axis] + f64::from(coord[axis]) * self.voxel_size)
    }
}

fn build_block(
    dimensions: [usize; 3],
    origin: [f64; 3],
    spacing: [f64; 3],
    name: &str,
    values: Arc<[f32]>,
) -> Result<ImageData, Error> {
    let mut cell_data = Attributes::new();
    let idx = cell_data.push(Array::new(name, 1, DataArray::F32(values))?);
    cell_data.set_active(Attribute::Scalars, idx)?;
    Ok(ImageData::new(dimensions, origin, spacing)?.with_cell_data(cell_data)?)
}

impl Filter<SparseVolume> for SparseToBlocks {
    type Output = MultiBlock;

    fn execute(&self, input: &SparseVolume) -> Result<MultiBlock, Error> {
        let leaf_images = input
            .leaves()
            .par_iter()
            .enumerate()
            .map(|(n, &origin)| {
                let values: Arc<[f32]> =
                    Arc::from(input.leaf(n).map_or(&[][..], <[f32; LEAF_VALUES]>::as_slice));
                build_block(
                    [LEAF_POINTS; 3],
                    self.world_origin(origin),
                    [self.voxel_size; 3],
                    &self.name,
                    values,
                )
            })
            .collect::<Result<Vec<_>, _>>()?;

        let tile_images = if self.include_tiles {
            input
                .tiles()
                .par_iter()
                .map(|tile| {
                    build_block(
                        [TILE_POINTS; 3],
                        self.world_origin(tile.origin()),
                        [f64::from(tile.edge()) * self.voxel_size; 3],
                        &self.name,
                        Arc::from([tile.value()]),
                    )
                })
                .collect::<Result<Vec<_>, _>>()?
        } else {
            Vec::new()
        };

        let mut leaves = MultiBlock::new();
        for (n, image) in leaf_images.into_iter().enumerate() {
            leaves.push(format!("leaf {n}"), image);
        }
        let mut tiles = MultiBlock::new();
        for (n, image) in tile_images.into_iter().enumerate() {
            tiles.push(format!("tile {n}"), image);
        }
        let mut root = MultiBlock::new();
        root.push("leaves", leaves);
        root.push("tiles", tiles);
        Ok(root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use viskit_core::{DataObject, Tile};

    #[test]
    fn constructor_refuses_non_finite_origin_and_invalid_voxel_size() {
        for bad in [[f64::NAN, 0.0, 0.0], [0.0, f64::INFINITY, 0.0], [0.0, 0.0, f64::NEG_INFINITY]]
        {
            assert_eq!(SparseToBlocks::new("s").origin(bad), Err(Error::NonFiniteOrigin));
        }
        for bad in [f64::INFINITY, f64::NEG_INFINITY, 0.0, -0.0, -1.5] {
            assert_eq!(SparseToBlocks::new("s").voxel_size(bad), Err(Error::InvalidVoxelSize(bad)));
        }
        assert!(matches!(
            SparseToBlocks::new("s").voxel_size(f64::NAN),
            Err(Error::InvalidVoxelSize(v)) if v.is_nan()
        ));
        let ok = SparseToBlocks::new("s").origin([1.0, -2.0, 3.5]).and_then(|f| f.voxel_size(0.5));
        assert!(ok.is_ok());
    }

    #[test]
    fn empty_volume_and_extreme_coordinates_build_valid_blocks() {
        let empty = SparseVolume::new(9.0, Vec::new(), Arc::from([]), Vec::new()).expect("s");
        let empty_out = SparseToBlocks::new("val").execute(&empty).expect("exec");
        assert_eq!(empty_out.len(), 2);
        let DataObject::Multi(leaves) = empty_out.blocks()[0].data() else { panic!("l") };
        let DataObject::Multi(tiles) = empty_out.blocks()[1].data() else { panic!("t") };
        assert!(leaves.is_empty() && tiles.is_empty());

        let leaf_origin = [i32::MIN, -8, -16];
        let max_tile = Tile::new([0, 0, i32::MIN], 1 << 31, -2.5).expect("tile");
        let extreme = SparseVolume::new(
            0.0,
            vec![leaf_origin],
            Arc::from(vec![1.25_f32; 512]),
            vec![max_tile],
        )
        .expect("s");
        let out = SparseToBlocks::new("val").execute(&extreme).expect("exec");
        let DataObject::Multi(out_leaves) = out.blocks()[0].data() else { panic!("l") };
        let DataObject::Image(leaf_img) = out_leaves.blocks()[0].data() else { panic!("li") };
        assert_eq!(
            leaf_img.origin().map(f64::to_bits),
            [f64::from(i32::MIN), -8.0, -16.0].map(f64::to_bits)
        );
        let DataObject::Multi(out_tiles) = out.blocks()[1].data() else { panic!("t") };
        let DataObject::Image(img) = out_tiles.blocks()[0].data() else { panic!("i") };
        assert_eq!(
            img.origin().map(f64::to_bits),
            [0.0, 0.0, f64::from(i32::MIN)].map(f64::to_bits)
        );
        assert_eq!(img.spacing().map(f64::to_bits), [f64::from(1_u32 << 31); 3].map(f64::to_bits));
    }
}
