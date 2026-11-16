//! A frozen grid of `f32` to a `SparseVolume`, held to brodo's own reading of the grid,
//! voxel by voxel (ADR-0026).

use brodo::tree::{Coord, TileLevel};
use brodo::view::GridView;
use viskit_brodo::to_sparse;
use viskit_core::{LEAF_VALUES, SparseVolume};

/// brodo's golden grid of `f32` (PROVENANCE.md): leaves either side of a root's boundary
/// and a tile at each level.
const F32: &[u8] = include_bytes!("data/frozen_v2_f32.bin");

/// A 32-byte aligned copy of `bytes`, as brodo's view asks, within `buffer`.
fn aligned<'a>(bytes: &[u8], buffer: &'a mut Vec<u8>) -> &'a [u8] {
    *buffer = vec![0; bytes.len() + 31];
    let start = buffer.as_ptr().align_offset(32);
    assert!(start < 32, "no aligned start");
    let copy = &mut buffer[start..start + bytes.len()];
    copy.copy_from_slice(bytes);
    copy
}

fn add(a: Coord, b: Coord) -> Coord {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// What the volume holds at voxel `v`, found by a search of its leaves and tiles alone.
fn value_at(volume: &SparseVolume, v: Coord) -> f32 {
    for (n, origin) in volume.leaves().iter().enumerate() {
        let local = [0, 1, 2].map(|a| v[a] - origin[a]);
        if local.iter().all(|&c| (0..8).contains(&c)) {
            let i = usize::try_from(local[0] + 8 * local[1] + 64 * local[2]).unwrap();
            return volume.leaf(n).unwrap()[i];
        }
    }
    for tile in volume.tiles() {
        let edge = i64::from(tile.edge());
        let inside = (0..3).all(|a| {
            let d = i64::from(v[a]) - i64::from(tile.origin()[a]);
            (0..edge).contains(&d)
        });
        if inside {
            return tile.value();
        }
    }
    volume.background()
}

#[test]
fn every_voxel_is_brodo_s_value_by_bits() {
    let mut buffer = Vec::new();
    let view = GridView::<f32>::new(aligned(F32, &mut buffer)).expect("view");
    let volume = to_sparse(&view).expect("volume");
    let regions = view.regions().expect("regions");
    assert_eq!(volume.leaves(), regions.leaves());
    assert_eq!(volume.background().to_bits(), view.background().to_bits());
    let tiles: Vec<_> =
        volume.tiles().iter().map(|t| (t.origin(), t.edge(), t.value().to_bits())).collect();
    let expected: Vec<_> = regions
        .tiles()
        .iter()
        .map(|&(level, origin, value)| {
            (origin, u32::try_from(level.edge()).unwrap(), value.to_bits())
        })
        .collect();
    assert_eq!(tiles, expected);
    // A tile at each level, each read back at its corners and centre.
    let levels: Vec<TileLevel> = regions.tiles().iter().map(|t| t.0).collect();
    for level in [TileLevel::Root, TileLevel::Upper, TileLevel::Lower] {
        assert!(levels.contains(&level), "no tile at {level:?}");
    }
    let mut voxels: Vec<Coord> = Vec::new();
    for origin in regions.leaves() {
        for i in 0..LEAF_VALUES {
            let i = i32::try_from(i).unwrap();
            voxels.push(add(*origin, [i % 8, i / 8 % 8, i / 64]));
        }
    }
    for &(level, origin, _) in regions.tiles() {
        let e = level.edge();
        for corner in [[0, 0, 0], [e - 1, 0, 0], [0, e - 1, e - 1], [e - 1; 3], [e / 2; 3]] {
            voxels.push(add(origin, corner));
        }
    }
    // Voxels beside each leaf and tile, background or another's.
    let beside: Vec<Coord> = voxels.iter().map(|&v| add(v, [-1, 8, 1])).collect();
    voxels.extend(beside);
    for v in voxels {
        let got = value_at(&volume, v).to_bits();
        assert_eq!(got, view.get(v).expect("get").to_bits(), "voxel {v:?}");
    }
}
