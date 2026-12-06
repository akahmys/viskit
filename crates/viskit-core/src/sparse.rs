//! A sparse volume of `f32` scalars: leaves of 8³ voxels, tiles of one value, and a
//! background everywhere else (ADR-0026).

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::Error;

/// The voxels along each edge of a leaf.
pub const LEAF_EDGE: u32 = 8;

/// The values of a leaf: 8³, x fastest, then y, then z.
pub const LEAF_VALUES: usize = 512;

/// The log2 of a leaf's edge, its level among cubes.
const LEAF_LOG2: u32 = 3;

/// A cube of voxels holding one value: `edge` voxels along each axis from `origin`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tile {
    origin: [i32; 3],
    edge: u32,
    value: f32,
}

impl Tile {
    /// A tile of `edge` voxels a side from `origin`, every voxel `value`.
    ///
    /// # Errors
    ///
    /// [`Error::TileEdge`] unless `edge` is a power of two of at least 8, and
    /// [`Error::TileOrigin`] unless each coordinate of `origin` is a multiple of `edge`.
    pub fn new(origin: [i32; 3], edge: u32, value: f32) -> Result<Self, Error> {
        if !edge.is_power_of_two() || edge < LEAF_EDGE {
            return Err(Error::TileEdge(edge));
        }
        if origin.iter().any(|&c| i64::from(c) % i64::from(edge) != 0) {
            return Err(Error::TileOrigin { origin, edge });
        }
        Ok(Self { origin, edge, value })
    }

    /// The voxel at the tile's lowest corner.
    #[must_use]
    pub fn origin(&self) -> [i32; 3] {
        self.origin
    }

    /// The voxels along each edge.
    #[must_use]
    pub fn edge(&self) -> u32 {
        self.edge
    }

    /// The value of every voxel of the tile.
    #[must_use]
    pub fn value(&self) -> f32 {
        self.value
    }
}

/// A sparse volume of `f32` scalars on integer voxels: leaves of 8³ values each at an
/// origin, tiles each one value over a cube, and a background at every voxel neither
/// holds. No two leaves or tiles share a voxel (ADR-0026; ARCHITECTURE.md §5.4).
///
/// It holds no attributes: its values are its one field.
#[derive(Debug, Clone, PartialEq)]
pub struct SparseVolume {
    background: f32,
    leaves: Vec<[i32; 3]>,
    values: Arc<[f32]>,
    tiles: Vec<Tile>,
}

impl SparseVolume {
    /// A volume of `background`, the leaves at `leaves` holding `values`, 512 a leaf in the
    /// leaves' order, and `tiles`.
    ///
    /// # Errors
    ///
    /// [`Error::LeafOrigin`] at the first leaf whose origin is not a multiple of 8,
    /// [`Error::LeafValues`] unless `values` holds 512 for each leaf, and
    /// [`Error::Overlap`] at the first leaf or tile, leaves first, that shares a voxel
    /// with one before it.
    pub fn new(
        background: f32,
        leaves: Vec<[i32; 3]>,
        values: Arc<[f32]>,
        tiles: Vec<Tile>,
    ) -> Result<Self, Error> {
        if let Some(&origin) = leaves.iter().find(|o| o.iter().any(|&c| c % 8 != 0)) {
            return Err(Error::LeafOrigin(origin));
        }
        if Some(values.len()) != leaves.len().checked_mul(LEAF_VALUES) {
            return Err(Error::LeafValues { leaves: leaves.len(), values: values.len() });
        }
        let max_level = tiles.iter().map(|t| t.edge.trailing_zeros()).max().unwrap_or(LEAF_LOG2);
        let cubes = leaves
            .iter()
            .map(|&o| (LEAF_LOG2, o))
            .chain(tiles.iter().map(|t| (t.edge.trailing_zeros(), t.origin)));
        // Two aligned cubes share a voxel only when one holds the other.
        let (mut held, mut around) = (BTreeSet::new(), BTreeSet::new());
        for (level, origin) in cubes {
            let inside = (level..=max_level).any(|l| held.contains(&(l, align(origin, l))));
            if inside || around.contains(&(level, origin)) {
                return Err(Error::Overlap(origin));
            }
            held.insert((level, origin));
            around.extend((level + 1..=max_level).map(|l| (l, align(origin, l))));
        }
        Ok(Self { background, leaves, values, tiles })
    }

    /// The value of every voxel no leaf or tile holds.
    #[must_use]
    pub fn background(&self) -> f32 {
        self.background
    }

    /// The origin of each leaf, in order.
    #[must_use]
    pub fn leaves(&self) -> &[[i32; 3]] {
        &self.leaves
    }

    /// The 512 values of leaf `n`, x fastest, then y, then z, or `None` past the last.
    #[must_use]
    pub fn leaf(&self, n: usize) -> Option<&[f32; LEAF_VALUES]> {
        let start = n.checked_mul(LEAF_VALUES)?;
        self.values.get(start..start.checked_add(LEAF_VALUES)?)?.try_into().ok()
    }

    /// The tiles, in order.
    #[must_use]
    pub fn tiles(&self) -> &[Tile] {
        &self.tiles
    }
}

/// The origin of the cube of edge 2^`level` holding voxel `v`.
fn align(v: [i32; 3], level: u32) -> [i32; 3] {
    let mask = (-1_i64) << level;
    v.map(|c| i32::try_from(i64::from(c) & mask).unwrap_or(i32::MIN))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(leaves: usize) -> Arc<[f32]> {
        (0..leaves * LEAF_VALUES).map(|i| f32::from(u16::try_from(i).unwrap_or(0))).collect()
    }

    fn tile(origin: [i32; 3], edge: u32) -> Tile {
        Tile::new(origin, edge, 2.5).unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn leaves_and_tiles_are_kept_in_order_with_their_values() -> Result<(), Error> {
        let leaves = vec![[8, -16, 0], [0, 0, 0]];
        let tiles = vec![tile([128, 0, 0], 128), tile([-8, 0, 0], 8)];
        let volume = SparseVolume::new(-3.0, leaves.clone(), values(2), tiles.clone())?;
        assert_eq!(volume.background().to_bits(), (-3.0_f32).to_bits());
        assert_eq!(volume.leaves(), leaves.as_slice());
        assert_eq!(volume.tiles(), tiles.as_slice());
        let second = volume.leaf(1).map(|v| (v[0], v[511]));
        assert_eq!(
            second.map(|(a, b)| (a.to_bits(), b.to_bits())),
            Some((512.0_f32.to_bits(), 1023.0_f32.to_bits()))
        );
        assert!(volume.leaf(2).is_none() && volume.leaf(usize::MAX).is_none());
        let tile = tiles.first().copied();
        assert_eq!(
            tile.map(|t| (t.origin(), t.edge(), t.value().to_bits())),
            Some(([128, 0, 0], 128, 2.5_f32.to_bits()))
        );
        Ok(())
    }

    #[test]
    fn a_tile_refuses_an_edge_or_origin_by_value() {
        for edge in [0, 1, 4, 7, 12, 24, 3 << 20] {
            assert_eq!(Tile::new([0; 3], edge, 0.0), Err(Error::TileEdge(edge)));
        }
        for origin in [[4, 0, 0], [0, -8, 0], [0, 0, 136], [i32::MAX, 0, 0]] {
            assert_eq!(Tile::new(origin, 16, 0.0), Err(Error::TileOrigin { origin, edge: 16 }));
        }
        assert!(Tile::new([i32::MIN, 0, -16], 16, 0.0).is_ok());
        assert!(Tile::new([i32::MIN, 0, 0], 1 << 31, 0.0).is_ok());
        assert!(Tile::new([0, 0, 0], 8, 0.0).is_ok());
    }

    #[test]
    fn a_volume_refuses_a_leaf_s_origin_or_values_by_value() {
        for origin in [[1, 0, 0], [0, -4, 0], [0, 0, 7]] {
            let refused = SparseVolume::new(0.0, vec![[0; 3], origin], values(2), Vec::new());
            assert_eq!(refused, Err(Error::LeafOrigin(origin)));
        }
        for n in [0, 1, 3] {
            let refused = SparseVolume::new(0.0, vec![[0; 3], [8, 0, 0]], values(n), Vec::new());
            assert_eq!(refused, Err(Error::LeafValues { leaves: 2, values: n * LEAF_VALUES }));
        }
        let short: Arc<[f32]> = Arc::from(vec![0.0; 511]);
        let refused = SparseVolume::new(0.0, vec![[0; 3]], short, Vec::new());
        assert_eq!(refused, Err(Error::LeafValues { leaves: 1, values: 511 }));
    }

    #[test]
    fn a_volume_refuses_a_leaf_or_tile_sharing_a_voxel_by_its_origin() {
        let none = Vec::new;
        let refused = |leaves: Vec<[i32; 3]>, tiles: Vec<Tile>| {
            let n = leaves.len();
            SparseVolume::new(0.0, leaves, values(n), tiles)
        };
        // The same leaf twice; a leaf in a tile; a tile over a leaf; nested tiles, either
        // way round; the same tile twice.
        assert_eq!(refused(vec![[8, 0, 0], [8, 0, 0]], none()), Err(Error::Overlap([8, 0, 0])));
        assert_eq!(
            refused(vec![[-8, 8, 0]], vec![tile([-128, 0, 0], 128)]),
            Err(Error::Overlap([-128, 0, 0]))
        );
        assert_eq!(
            refused(vec![], vec![tile([0; 3], 4096), tile([256, 128, 0], 128)]),
            Err(Error::Overlap([256, 128, 0]))
        );
        assert_eq!(
            refused(vec![], vec![tile([24, 8, 8], 8), tile([0; 3], 32)]),
            Err(Error::Overlap([0; 3]))
        );
        assert_eq!(
            refused(vec![], vec![tile([0; 3], 8), tile([0; 3], 8)]),
            Err(Error::Overlap([0; 3]))
        );
        let whole = vec![tile([i32::MIN; 3], 1 << 31), tile([-8, -8, -8], 8)];
        assert_eq!(refused(vec![], whole), Err(Error::Overlap([-8; 3])));
        // Cubes side by side share no voxel.
        let beside = refused(
            vec![[120, 0, 0], [128, 0, 0]],
            vec![tile([0, 128, 0], 128), tile([-8, 0, 0], 8)],
        );
        assert!(beside.is_ok(), "{beside:?}");
    }

    #[test]
    fn a_cube_s_origin_is_its_coordinates_rounded_down() {
        assert_eq!(align([9, -1, 130], 3), [8, -8, 128]);
        assert_eq!(align([i32::MIN, i32::MAX, -129], 31), [i32::MIN, 0, i32::MIN]);
        assert_eq!(align([5, 6, 7], 0), [5, 6, 7]);
    }
}
