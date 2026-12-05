//! An isosurface of a sparse volume: the tables its march reads on the GPU (ADR-0026
//! point 3), built once on the CPU.
//!
//! Regions of 128 voxels are found through a hash keyed by their origin, open addressed and
//! at most half full. A region is a tile, its entry `TILE + n`, or holds blocks of 8, its
//! entry `SUB + n` naming the `n`th table of its 16³ blocks; a region absent is the
//! background. A block's entry is 0 for the background, `TILE + n` for tile `n`, or
//! `1 + n` for leaf `n`.

use std::collections::BTreeMap;

use viskit_core::{DataObject, LEAF_VALUES, SparseVolume, Tile};

use crate::camera::Frame;
use crate::scene::to_f32;
use crate::{Actor, Error};

/// The weight of the light that does not depend on the surface's angle.
const AMBIENT: f32 = 0.2;

impl Actor {
    /// An actor drawing the surface where `data`'s field equals `iso`, in `colour`, red,
    /// green and blue, lit by a light at the camera (ADR-0026).
    ///
    /// The field is the trilinear interpolation between voxel centres, voxel `v` at
    /// `v + ½` in world coordinates, leaves, tiles and the background alike. Each pixel
    /// shows the first crossing along its ray, behind the camera's position or in front of
    /// it, within half a voxel of the leaves and tiles, so the background makes a crossing
    /// only beside them. The colour is scaled by 0.2 plus 0.8 times the cosine between the
    /// direction of projection and the field's gradient there; where the gradient is zero,
    /// by 0.2. A volume of no leaf or tile draws nothing.
    ///
    /// # Errors
    ///
    /// [`Error::NotSparse`] if `data` is not a `SparseVolume`, naming its kind,
    /// [`Error::IsoNotFinite`] if `iso` is not finite, and [`Error::VolumeTooLarge`] if the
    /// volume holds more than 65536 leaves, 2^25 tiles, 8192 regions of 128 voxels holding
    /// leaves or smaller tiles, or 2^22 regions of 128 voxels holding anything, which is
    /// what wgpu's default limits hold.
    pub fn isosurface(data: &DataObject, iso: f32, colour: [u8; 3]) -> Result<Self, Error> {
        let volume = match data {
            DataObject::Sparse(volume) => volume,
            DataObject::Image(_) => return Err(Error::NotSparse("ImageData")),
            DataObject::Poly(_) => return Err(Error::NotSparse("PolyData")),
            DataObject::Unstructured(_) => return Err(Error::NotSparse("UnstructuredGrid")),
            DataObject::Multi(_) => return Err(Error::NotSparse("MultiBlock")),
        };
        if !iso.is_finite() {
            return Err(Error::IsoNotFinite);
        }
        Ok(match Surface::new(volume, iso, colour)? {
            Some(surface) => Self::surface(surface),
            None => Self::triangles(Vec::new(), Vec::new()),
        })
    }
}

/// A region's or block's entry: a tile, by its place among the volume's tiles.
pub(crate) const TILE: u32 = 1 << 31;
/// A region's entry: a table of its blocks, by its place among the tables.
pub(crate) const SUB: u32 = 1 << 30;
/// The voxels along a region's edge.
const REGION: u32 = 128;
/// The blocks of a region's table.
const BLOCKS: usize = 4096;

/// What the default limits of wgpu, 128 MiB a storage buffer, let one volume hold: its
/// leaves' values, its regions' tables of blocks, the hash's entries of four words at most
/// half full, and its tiles' values.
const MOST_LEAVES: usize = 65_536;
const MOST_TABLES: usize = 8192;
const MOST_REGIONS: usize = 1 << 22;
const MOST_TILES: usize = 1 << 25;

/// The values the march reads, and where it may find a crossing.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Surface {
    pub(crate) iso: f32,
    pub(crate) colour: [u8; 3],
    pub(crate) background: f32,
    /// The voxels the leaves and tiles cover: lowest, and one past the highest.
    pub(crate) lo: [i64; 3],
    pub(crate) hi: [i64; 3],
    /// The hash, four words an entry: a region's origin, and its entry (0 where empty).
    pub(crate) hash: Vec<u32>,
    pub(crate) blocks: Vec<u32>,
    pub(crate) leaves: Vec<f32>,
    pub(crate) tiles: Vec<f32>,
}

impl Surface {
    /// The surface of `volume` at `iso`, or `None` if the volume holds no leaf or tile.
    pub(crate) fn new(
        volume: &SparseVolume,
        iso: f32,
        colour: [u8; 3],
    ) -> Result<Option<Self>, Error> {
        let (leaves, tiles) = (volume.leaves(), volume.tiles());
        at_most("leaves", leaves.len(), MOST_LEAVES)?;
        at_most("tiles", tiles.len(), MOST_TILES)?;
        let Some((lo, hi)) = bounds(volume) else { return Ok(None) };
        let small = tiles.iter().filter(|t| t.edge() < REGION).map(Tile::origin);
        let mut tables = BTreeMap::new();
        for origin in leaves.iter().copied().chain(small) {
            let next = tables.len();
            tables.entry(origin.map(|c| c & !127)).or_insert(next);
        }
        at_most("regions holding blocks", tables.len(), MOST_TABLES)?;
        let regions = tiles
            .iter()
            .filter(|t| t.edge() >= REGION)
            .map(|t| u64::from(t.edge() / REGION).saturating_pow(3))
            .fold(to_u64(tables.len()), u64::saturating_add);
        at_most("regions", to_usize(regions), MOST_REGIONS)?;
        let blocks = block_tables(volume, &tables);
        let hash = hash_table(&region_entries(tiles, &tables));
        let values = (0..leaves.len()).filter_map(|n| volume.leaf(n));
        let leaves: Vec<f32> = values.flat_map(|v| v.iter().copied()).collect();
        debug_assert_eq!(leaves.len(), LEAF_VALUES * volume.leaves().len(), "512 a leaf");
        let tiles = tiles.iter().map(Tile::value).collect();
        let background = volume.background();
        Ok(Some(Self { iso, colour, background, lo, hi, hash, blocks, leaves, tiles }))
    }

    /// The corners of the box a crossing may lie in, in world coordinates: the voxel
    /// centres beside the leaves and tiles.
    pub(crate) fn corners(&self) -> [[f64; 3]; 8] {
        let (lo, hi) = (self.lo.map(to_f64), self.hi.map(to_f64));
        std::array::from_fn(|i| {
            [0, 1, 2].map(|a| if (i >> a) & 1 == 0 { lo[a] - 0.5 } else { hi[a] + 0.5 })
        })
    }

    /// The bytes of the march's parameters, as `march.wgsl`'s `Params` lays them out, for
    /// the camera's `frame`, `depth`'s offset and scale, and the image's `size`.
    pub(crate) fn params(&self, frame: &Frame, depth: [f64; 2], size: [u32; 2]) -> Vec<u8> {
        let origin = frame.focal_point.map(region_near);
        // A position less ½, from the origin, so that cells lie between integers.
        let position = |v: [f64; 3], less: f64| {
            let v = [0, 1, 2].map(|a| v[a] - f64::from(origin[a]) - less);
            [v[0], v[1], v[2], 0.0].map(to_f32)
        };
        let direction = |v: [f64; 3]| [v[0], v[1], v[2], 0.0].map(to_f32);
        let colour = self.colour.map(|c| f32::from(c) / 255.0);
        let floats: [[f32; 4]; 9] = [
            position(frame.focal_point, 0.5),
            direction(frame.right),
            direction(frame.up),
            direction(frame.forward),
            // The cells beside the leaves and tiles, positions already less ½.
            position(self.lo.map(|c| to_f64(c - 1)), 0.0),
            position(self.hi.map(to_f64), 0.0),
            [self.iso, self.background, AMBIENT, 0.0],
            [colour[0], colour[1], colour[2], 0.0],
            [depth[0], depth[1], 0.0, 0.0].map(to_f32),
        ];
        // The regions a ray may cross: along each axis, those the box spans, and one more.
        let regions: i64 = (0..3).map(|a| (self.hi[a] - self.lo[a] + 1) / 128 + 2).sum();
        let regions = u32::try_from(regions + 3).unwrap_or(u32::MAX);
        let counts = [size[0], size[1], to_u32(self.capacity()), regions];
        let mut bytes = Vec::with_capacity(176);
        for f in floats.iter().flatten() {
            bytes.extend_from_slice(&f.to_le_bytes());
        }
        for c in counts {
            bytes.extend_from_slice(&c.to_le_bytes());
        }
        for c in [origin[0], origin[1], origin[2], 0] {
            bytes.extend_from_slice(&c.to_le_bytes());
        }
        bytes
    }

    /// The hash's entries: a power of two, at least two.
    pub(crate) fn capacity(&self) -> usize {
        self.hash.len() / 4
    }
}

/// The multiple of 128 nearest `c`, within an `i32`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the value is rounded and clamped to i32's range first"
)]
fn region_near(c: f64) -> i32 {
    let regions = (c / 128.0).round().clamp(f64::from(i32::MIN / 128), f64::from(i32::MAX / 128));
    128 * (regions as i32)
}

/// A voxel coordinate, within twice `i32`'s range, as f64: its two halves are exact, and
/// so is their sum.
fn to_f64(c: i64) -> f64 {
    let high = i32::try_from(c.div_euclid(1 << 16)).unwrap_or(0);
    let low = i32::try_from(c.rem_euclid(1 << 16)).unwrap_or(0);
    f64::from(high) * 65536.0 + f64::from(low)
}

/// Refuses `count` of `what` beyond `most`.
fn at_most(what: &'static str, count: usize, most: usize) -> Result<(), Error> {
    if count > most { Err(Error::VolumeTooLarge { what, count, most }) } else { Ok(()) }
}

/// The voxels the leaves and tiles cover, or `None` if there are none.
fn bounds(volume: &SparseVolume) -> Option<([i64; 3], [i64; 3])> {
    let leaves = volume.leaves().iter().map(|&o| (o, 8));
    let cubes = leaves.chain(volume.tiles().iter().map(|t| (t.origin(), t.edge())));
    cubes.fold(None, |found, (origin, edge)| {
        let low = origin.map(i64::from);
        let high = low.map(|c| c + i64::from(edge));
        Some(match found {
            None => (low, high),
            Some((lo, hi)) => {
                ([0, 1, 2].map(|a| low[a].min(lo[a])), [0, 1, 2].map(|a| high[a].max(hi[a])))
            }
        })
    })
}

/// The tables of blocks, one for each region in `tables`, holding the leaves and the tiles
/// smaller than a region.
fn block_tables(volume: &SparseVolume, tables: &BTreeMap<[i32; 3], usize>) -> Vec<u32> {
    let mut blocks = vec![0_u32; BLOCKS * tables.len()];
    let mut set = |block: [i32; 3], entry: u32| {
        let Some(&n) = tables.get(&block.map(|c| c & !127)) else {
            debug_assert!(false, "every leaf's and small tile's region has a table");
            return;
        };
        let local = block.map(|c| to_usize_i32((c >> 3) & 15));
        if let Some(slot) = blocks.get_mut(BLOCKS * n + local[0] + 16 * local[1] + 256 * local[2]) {
            *slot = entry;
        }
    };
    for (n, tile) in volume.tiles().iter().enumerate().filter(|(_, t)| t.edge() < REGION) {
        let steps = i32::try_from(tile.edge() / 8).unwrap_or(0);
        let o = tile.origin();
        for k in 0..steps * steps * steps {
            let block = [
                o[0] + 8 * (k % steps),
                o[1] + 8 * (k / steps % steps),
                o[2] + 8 * (k / steps / steps),
            ];
            set(block, TILE + to_u32(n));
        }
    }
    for (n, &origin) in volume.leaves().iter().enumerate() {
        set(origin, 1 + to_u32(n));
    }
    blocks
}

/// Each region's key and entry: the regions holding blocks, and each region of 128 the
/// tiles of a region or more cover.
fn region_entries(tiles: &[Tile], tables: &BTreeMap<[i32; 3], usize>) -> Vec<([u32; 3], u32)> {
    let key = |origin: [i64; 3]| origin.map(|c| i32::try_from(c).unwrap_or(0).cast_unsigned());
    let mut entries: Vec<_> =
        tables.iter().map(|(o, &n)| (key(o.map(i64::from)), SUB + to_u32(n))).collect();
    for (n, tile) in tiles.iter().enumerate().filter(|(_, t)| t.edge() >= REGION) {
        let steps = i64::from(tile.edge() / REGION);
        let o = tile.origin().map(i64::from);
        for k in 0..steps * steps * steps {
            let at = [k % steps, k / steps % steps, k / steps / steps];
            entries.push((key([0, 1, 2].map(|a| o[a] + 128 * at[a])), TILE + to_u32(n)));
        }
    }
    entries
}

/// The keys' terms mixed, then MurmurHash3's finaliser, so that keys aligned to 128
/// spread over the table, as the march's shader hashes them.
fn hash(key: [u32; 3]) -> u32 {
    let mut h = key[0].wrapping_mul(73_856_093)
        ^ key[1].wrapping_mul(19_349_663)
        ^ key[2].wrapping_mul(83_492_791);
    h ^= h >> 16;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    h
}

/// Open addressing with linear probing, at most half full: four words an entry, the key's
/// three and the entry.
fn hash_table(entries: &[([u32; 3], u32)]) -> Vec<u32> {
    let capacity = (2 * entries.len()).next_power_of_two().max(2);
    let mask = capacity - 1;
    let mut table = vec![0_u32; 4 * capacity];
    for &(key, entry) in entries {
        let mut i = to_usize(u64::from(hash(key))) & mask;
        // At most half full, so an empty slot is met within `capacity` probes.
        for _ in 0..capacity {
            if table.get(4 * i + 3) == Some(&0) {
                break;
            }
            i = (i + 1) & mask;
        }
        if let Some(slot) = table.get_mut(4 * i..4 * i + 4) {
            slot.copy_from_slice(&[key[0], key[1], key[2], entry]);
        }
    }
    table
}

/// A count of leaves, tiles or tables, all within the limits above, as a `u32`.
fn to_u32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn to_u64(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

fn to_usize(n: u64) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

/// A block's place along an axis of its region, 0 to 15.
fn to_usize_i32(n: i32) -> usize {
    usize::try_from(n).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_count_beyond_the_most_is_refused_by_what_and_how_many() {
        assert_eq!(at_most("tiles", MOST_TILES, MOST_TILES), Ok(()));
        let refused = at_most("tiles", MOST_TILES + 1, MOST_TILES);
        let most = MOST_TILES;
        assert_eq!(refused, Err(Error::VolumeTooLarge { what: "tiles", count: most + 1, most }));
        assert_eq!((MOST_LEAVES, MOST_TABLES, MOST_REGIONS), (65_536, 8192, 1 << 22));
    }

    /// The table is at most half full, a power of two of entries, and each key is found
    /// by probing from its hash, as the shader probes.
    #[test]
    fn the_hash_is_at_most_half_full_and_finds_every_key() {
        let entries: Vec<([u32; 3], u32)> =
            (0..5_u32).map(|k| ([128 * k, 0, 128 * k], SUB + k)).collect();
        let table = hash_table(&entries);
        assert_eq!(table.len(), 4 * 16);
        let mask = 15;
        for (key, entry) in entries {
            let mut i = usize::try_from(hash(key)).expect("u32 fits in usize") & mask;
            while table[4 * i..4 * i + 3] != key {
                assert_ne!(table[4 * i + 3], 0, "{key:?} not found");
                i = (i + 1) & mask;
            }
            assert_eq!(table[4 * i + 3], entry);
        }
        assert_eq!(hash_table(&[]).len(), 8);
    }

    fn surface(lo: [i64; 3], hi: [i64; 3]) -> Surface {
        let none = Vec::new;
        let (blocks, leaves, tiles) = (none(), Vec::new(), Vec::new());
        Surface {
            iso: 0.0,
            colour: [0; 3],
            background: 0.0,
            lo,
            hi,
            hash: vec![0; 8],
            blocks,
            leaves,
            tiles,
        }
    }

    /// The box's corners are the voxel centres beside the leaves and tiles, one at each
    /// combination of its low and high sides, x the lowest bit.
    #[test]
    fn the_box_s_corners_lie_half_a_voxel_beyond_the_volume() {
        let corners = surface([-8, 0, 16], [128, 8, 4096]).corners();
        let expected = [
            [-8.5, -0.5, 15.5],
            [128.5, -0.5, 15.5],
            [-8.5, 8.5, 15.5],
            [128.5, 8.5, 15.5],
            [-8.5, -0.5, 4096.5],
            [128.5, -0.5, 4096.5],
            [-8.5, 8.5, 4096.5],
            [128.5, 8.5, 4096.5],
        ];
        assert_eq!(corners.map(|c| c.map(f64::to_bits)), expected.map(|c| c.map(f64::to_bits)));
    }

    /// The march is given, among its counts, the regions a ray may cross: along each axis
    /// those the cells beside the volume span, two more, and three.
    #[test]
    fn the_march_may_cross_each_region_the_box_spans() {
        let frame = Frame {
            focal_point: [0.0; 3],
            forward: [0.0, 0.0, 1.0],
            right: [1.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
        };
        let bytes = surface([0, -128, 5], [383, 0, 6]).params(&frame, [0.0, 1.0], [7, 9]);
        let word =
            |i: usize| u32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap_or([0; 4]));
        // (384 / 128 + 2) + (129 / 128 + 2) + (2 / 128 + 2) + 3 = 5 + 3 + 2 + 3
        assert_eq!([word(36), word(37), word(38), word(39)], [7, 9, 2, 13]);
        assert_eq!(bytes.len(), 176);
    }

    /// The hash agrees with MurmurHash3's finaliser over the mixed terms, worked by hand.
    #[test]
    fn the_hash_is_the_finaliser_over_the_mixed_terms() {
        assert_eq!(hash([0, 0, 0]), 0);
        let mixed: u32 = 73_856_093 ^ (2 * 19_349_663) ^ (3 * 83_492_791);
        let mut h = mixed ^ (mixed >> 16);
        h = h.wrapping_mul(0x85eb_ca6b);
        h ^= h >> 13;
        h = h.wrapping_mul(0xc2b2_ae35);
        assert_eq!(hash([1, 2, 3]), h ^ (h >> 16));
    }
}
