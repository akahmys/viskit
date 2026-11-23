//! Integration, reference and determinism tests for `SparseToBlocks` (ADR-0034).

use std::sync::Arc;

use rayon::ThreadPoolBuilder;
use viskit_core::{
    Association, Attribute, DataArray, DataObject, ImageData, LEAF_VALUES, MultiBlock,
    SparseVolume, Tile,
};
use viskit_filters::{Filter, Plane, ScalarSource, Slice, SparseToBlocks, Threshold};

fn leaf_pattern(base: f32) -> Vec<f32> {
    (0..LEAF_VALUES)
        .map(|i| {
            let x = f32::from(u8::try_from(i % 8).expect("x"));
            let y = f32::from(u8::try_from((i / 8) % 8).expect("y"));
            let z = f32::from(u8::try_from(i / 64).expect("z"));
            base + x * 1.0 + y * 10.0 + z * 100.0
        })
        .collect()
}

fn sample_volume() -> SparseVolume {
    let mut vals = leaf_pattern(1.0);
    vals.extend(leaf_pattern(2000.0));
    let tiles = vec![
        Tile::new([16, -8, 24], 8, -3.5).expect("t0"),
        Tile::new([32, 0, -16], 16, 7.25).expect("t1"),
    ];
    SparseVolume::new(999.0, vec![[8, -16, 0], [0, 8, -24]], Arc::from(vals), tiles).expect("sv")
}

fn child_multi<'a>(mb: &'a MultiBlock, idx: usize, name: &str) -> &'a MultiBlock {
    let b = &mb.blocks()[idx];
    assert_eq!(b.name(), name);
    let DataObject::Multi(child) = b.data() else { panic!("expected MultiBlock") };
    child
}

fn block_image<'a>(mb: &'a MultiBlock, idx: usize, name: &str) -> &'a ImageData {
    let b = &mb.blocks()[idx];
    assert_eq!(b.name(), name);
    let DataObject::Image(img) = b.data() else { panic!("expected ImageData") };
    img
}

#[test]
fn default_index_space_matches_brodo_block_layout() {
    let sv = sample_volume();
    let out = SparseToBlocks::new("density").execute(&sv).expect("ok");
    assert_eq!(out.len(), 2);
    let leaves = child_multi(&out, 0, "leaves");
    let tiles = child_multi(&out, 1, "tiles");
    assert_eq!((leaves.len(), tiles.len()), (2, 2));

    let l0 = block_image(leaves, 0, "leaf 0");
    let l1 = block_image(leaves, 1, "leaf 1");
    assert_eq!(l0.dimensions(), [9, 9, 9]);
    assert_eq!(l1.dimensions(), [9, 9, 9]);
    assert_eq!(l0.origin().map(f64::to_bits), [8.0, -16.0, 0.0].map(f64::to_bits));
    assert_eq!(l1.origin().map(f64::to_bits), [0.0, 8.0, -24.0].map(f64::to_bits));
    assert_eq!(l0.spacing().map(f64::to_bits), [1.0; 3].map(f64::to_bits));
    assert!(l0.point_data().is_empty() && l0.field_data().is_empty());
    let scal = l0.cell_data().active(Attribute::Scalars).expect("active");
    assert_eq!(scal.name(), "density");
    let DataArray::F32(d0) = scal.data() else { panic!("f32") };
    assert_eq!(d0.len(), LEAF_VALUES);
    assert_eq!(d0[1 + 2 * 8 + 3 * 64].to_bits(), (1.0 + 1.0 + 20.0 + 300.0_f32).to_bits());

    let t0 = block_image(tiles, 0, "tile 0");
    let t1 = block_image(tiles, 1, "tile 1");
    assert_eq!((t0.dimensions(), t1.dimensions()), ([2, 2, 2], [2, 2, 2]));
    assert_eq!(t0.origin().map(f64::to_bits), [16.0, -8.0, 24.0].map(f64::to_bits));
    assert_eq!(t1.spacing().map(f64::to_bits), [16.0; 3].map(f64::to_bits));
    let DataArray::F32(tv) = t0.cell_data().get("density").expect("tv").data() else {
        panic!("f32")
    };
    assert_eq!(
        tv.as_ref().iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        vec![(-3.5_f32).to_bits()]
    );
    assert_ne!(tv[0].to_bits(), 999.0_f32.to_bits());
}

#[test]
fn world_transform_and_tile_exclusion() {
    let sv = sample_volume();
    let f = SparseToBlocks::new("temp")
        .origin([1.5, -2.5, 4.0])
        .expect("o")
        .voxel_size(0.25)
        .expect("v")
        .include_tiles(true);
    let out = f.execute(&sv).expect("ok");
    let leaves = child_multi(&out, 0, "leaves");
    let tiles = child_multi(&out, 1, "tiles");
    let l0 = block_image(leaves, 0, "leaf 0");
    let t0 = block_image(tiles, 0, "tile 0");
    let t1 = block_image(tiles, 1, "tile 1");
    assert_eq!(l0.origin().map(f64::to_bits), [3.5, -6.5, 4.0].map(f64::to_bits));
    assert_eq!(l0.spacing().map(f64::to_bits), [0.25; 3].map(f64::to_bits));
    assert_eq!(t0.origin().map(f64::to_bits), [5.5, -4.5, 10.0].map(f64::to_bits));
    assert_eq!(t0.spacing().map(f64::to_bits), [2.0; 3].map(f64::to_bits));
    assert_eq!(t1.spacing().map(f64::to_bits), [4.0; 3].map(f64::to_bits));

    let no_tiles = SparseToBlocks::new("temp")
        .origin([1.5, -2.5, 4.0])
        .expect("o")
        .voxel_size(0.25)
        .expect("v")
        .include_tiles(false)
        .execute(&sv)
        .expect("ok");
    assert_eq!(child_multi(&no_tiles, 0, "leaves").len(), 2);
    assert!(child_multi(&no_tiles, 1, "tiles").is_empty());
}

#[test]
fn downstream_threshold_and_slice_consume_output_blocks() {
    let sv = sample_volume();
    let out = SparseToBlocks::new("rho").voxel_size(0.5).expect("v").execute(&sv).expect("ok");
    let l0 = block_image(child_multi(&out, 0, "leaves"), 0, "leaf 0");
    let t1 = block_image(child_multi(&out, 1, "tiles"), 1, "tile 1");

    let thr = Threshold::above(ScalarSource::Active(Association::Cell), 5.0).expect("thr");
    let kept_leaf = thr.execute(l0).expect("leaf thr");
    let kept_tile = thr.execute(t1).expect("tile thr");
    assert!(kept_leaf.n_cells() > 0 && kept_leaf.n_cells() < 512);
    assert_eq!(kept_tile.n_cells(), 1);

    let plane = Plane::from_origin_normal([6.0, -6.0, 2.0], [1.0, 0.0, 0.0]).expect("p");
    let sliced = Slice::plane(plane).execute(l0).expect("slice");
    assert_eq!(sliced.n_cells(), 128);
}

#[test]
fn thread_count_does_not_change_sparse_to_blocks_output() {
    let mut leaves = Vec::new();
    let mut vals = Vec::new();
    for k in 0..4 {
        for j in 0..3 {
            for i in 0..2 {
                leaves.push([i * 8, j * 8, k * 8]);
                vals.extend(leaf_pattern(f32::from(u8::try_from(i + j * 2 + k * 6).expect("b"))));
            }
        }
    }
    let tiles: Vec<Tile> = (0..8)
        .map(|t| {
            Tile::new([96 + t * 8, -16, 0], 8, f32::from(i8::try_from(t - 3).expect("v")))
                .expect("t")
        })
        .collect();
    let sv = SparseVolume::new(-1.0, leaves, Arc::from(vals), tiles).expect("sv");
    let filter =
        SparseToBlocks::new("s").origin([-2.0, 3.0, 0.5]).expect("o").voxel_size(0.5).expect("v");

    let run = |threads| {
        ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .expect("pool")
            .install(|| filter.execute(&sv).expect("ok"))
    };
    assert_eq!(run(1), run(4));
}
