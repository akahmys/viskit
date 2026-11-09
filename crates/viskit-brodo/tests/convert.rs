//! A frozen grid to a `MultiBlock` of `ImageData` leaves and tiles, held to brodo's own
//! reading of the grid (ARCHITECTURE.md §10, ADR-0018).

use std::fs;
use std::path::Path;

use brodo::field::{Field, Stored};
use brodo::frozen::{FrozenGrid, freeze};
use brodo::topology::Topology;
use brodo::tree::{Coord, TileLevel};
use brodo::view::GridView;
use viskit_brodo::{Blocks, Error, to_multiblock};
use viskit_core::{Attribute, DataArray, DataObject, ImageData, MultiBlock};
use viskit_io::{ReadOptions, WriteOptions, read_vtm, write_vtm};

/// Leaves at origins that differ along every axis, negative ones among them, and a tile
/// at each of the two lower levels, so that a leaf, a tile and their levels are told apart
/// (TESTING.md T15).
const LEAVES: [Coord; 3] = [[0, 0, 0], [8, -16, 24], [-8, 8, -32]];
const TILES: [(TileLevel, Coord); 2] =
    [(TileLevel::Lower, [16, 0, 0]), (TileLevel::Upper, [128, -128, 0])];

/// A value told apart from every other voxel's: the voxel's coordinates, weighted so that
/// no two voxels of the grid share one, exact in `f32`.
fn voxel_value(v: Coord) -> f64 {
    f64::from(v[0]) + 100.0 * f64::from(v[1]) + 10_000.0 * f64::from(v[2])
}

/// The grid of `LEAVES` and `TILES`, each voxel's value `value` of `voxel_value`, each
/// tile's of its origin's.
fn grid<T: Stored>(value: impl Fn(f64) -> T) -> FrozenGrid {
    grid_on(&LEAVES, &TILES, value)
}

/// The grid of `leaves` and `tiles`, its values as `grid` gives them.
fn grid_on<T: Stored>(
    leaves: &[Coord],
    tiles: &[(TileLevel, Coord)],
    value: impl Fn(f64) -> T,
) -> FrozenGrid {
    let empty = Topology::new();
    let mut edit = empty.edit();
    for &v in leaves {
        edit.activate(v).expect("activate");
    }
    for &(level, v) in tiles {
        edit.add_tile(level, v).expect("tile");
    }
    let (t, _) = edit.commit().expect("commit");
    let mut field = Field::new(&t, value(-1.0));
    for n in t.leaf_numbers() {
        let voxels: Vec<Coord> = t.leaf_voxels(n).expect("voxels").collect();
        for (slot, v) in field.leaf_mut(&t, n).expect("leaf").iter_mut().zip(voxels) {
            *slot = value(voxel_value(v));
        }
    }
    let origins: Vec<Coord> = t.tile_numbers().map(|n| t.tile(n).expect("tile").1).collect();
    for (n, origin) in t.tile_numbers().zip(origins) {
        field.set_tile(&t, n, value(voxel_value(origin))).expect("set tile");
    }
    freeze(&t, &field).expect("freeze")
}

/// A point's coordinates by their bits, compared exactly.
fn bits(p: [f64; 3]) -> [u64; 3] {
    p.map(f64::to_bits)
}

fn children(object: &DataObject) -> &MultiBlock {
    let DataObject::Multi(m) = object else { panic!("not a multiblock: {object:?}") };
    m
}

fn image(object: &DataObject) -> &ImageData {
    let DataObject::Image(i) = object else { panic!("not an image: {object:?}") };
    i
}

/// The `leaves` and `tiles` of a converted grid, checked to be the two blocks.
fn parts(grid: &MultiBlock) -> (&MultiBlock, &MultiBlock) {
    let names: Vec<&str> = grid.blocks().iter().map(|b| b.name()).collect();
    assert_eq!(names, ["leaves", "tiles"]);
    (children(grid.blocks()[0].data()), children(grid.blocks()[1].data()))
}

/// The voxel of a leaf's cell `c`, VTK numbering an `ImageData`'s cells x fastest.
fn voxel_of(origin: [f64; 3], c: usize) -> Coord {
    let local = [c % 8, c / 8 % 8, c / 64].map(|k| i32::try_from(k).expect("small"));
    let o = origin.map(|x| {
        let r = x.round();
        assert!((x - r).abs() < f64::EPSILON, "an origin of whole voxels");
        #[expect(clippy::cast_possible_truncation, reason = "a whole number within i32")]
        let i = r as i32;
        i
    });
    [o[0] + local[0], o[1] + local[1], o[2] + local[2]]
}

/// The `f32` values of a block's array `name`, active as scalars.
fn scalars<'a>(block: &'a ImageData, name: &str) -> &'a [f32] {
    let array = block.cell_data().active(Attribute::Scalars).expect("active scalars");
    assert_eq!((array.name(), array.components()), (name, 1));
    let DataArray::F32(values) = array.data() else { panic!("not Float32") };
    values
}

/// Every leaf voxel holds the value brodo reads at it, at the cell VTK numbers it by; each
/// leaf is 8³ cells of edge 1 from its origin, in leaf-number order.
#[test]
fn each_leaf_voxel_is_the_cell_vtk_numbers_it_by_with_brodo_s_value() {
    #[expect(clippy::cast_possible_truncation, reason = "the values are exact in f32")]
    let frozen = grid(|x| x as f32);
    let view: GridView<'_, f32> = frozen.view().expect("view");
    let converted = to_multiblock(&view, "u").expect("convert");
    let (leaves, _) = parts(&converted);
    let regions = view.regions().expect("regions");
    assert_eq!(leaves.len(), LEAVES.len());
    for ((n, block), origin) in leaves.blocks().iter().enumerate().zip(regions.leaves()) {
        assert_eq!(block.name(), format!("leaf {n}"));
        let leaf = image(block.data());
        assert_eq!(leaf.dimensions(), [9, 9, 9]);
        assert_eq!(bits(leaf.spacing()), bits([1.0; 3]));
        assert_eq!(bits(leaf.origin()), bits(origin.map(f64::from)));
        let values = scalars(leaf, "u");
        assert_eq!(values.len(), 512);
        for (c, &value) in values.iter().enumerate() {
            let v = voxel_of(leaf.origin(), c);
            assert_eq!(value.to_bits(), view.get(v).expect("get").to_bits(), "voxel {v:?}");
        }
    }
}

/// Each tile is one cell from its origin, spacing its region's edge, holding brodo's value
/// at both its corners; the background is not written.
#[test]
fn each_tile_is_one_cell_of_its_region_with_brodo_s_value() {
    #[expect(clippy::cast_possible_truncation, reason = "the values are exact in f32")]
    let frozen = grid(|x| x as f32);
    let view: GridView<'_, f32> = frozen.view().expect("view");
    let converted = to_multiblock(&view, "u").expect("convert");
    let (_, tiles) = parts(&converted);
    assert_eq!(tiles.len(), TILES.len());
    let mut found = Vec::new();
    for (n, block) in tiles.blocks().iter().enumerate() {
        assert_eq!(block.name(), format!("tile {n}"));
        let tile = image(block.data());
        assert_eq!(tile.dimensions(), [2, 2, 2]);
        let edge = tile.spacing()[0];
        assert_eq!(bits(tile.spacing()), bits([edge; 3]));
        let origin = voxel_of(tile.origin(), 0);
        #[expect(clippy::cast_possible_truncation, reason = "an edge of 8 or 128")]
        let last = origin.map(|o| o + edge as i32 - 1);
        let [value] = scalars(tile, "u") else { panic!("one cell") };
        assert_eq!(value.to_bits(), view.get(origin).expect("get").to_bits());
        assert_eq!(value.to_bits(), view.get(last).expect("get").to_bits());
        found.push((edge.to_bits(), origin));
    }
    found.sort_by_key(|&(_, o)| o);
    let mut expected: Vec<(u64, Coord)> =
        TILES.iter().map(|&(level, o)| (f64::from(level.edge()).to_bits(), o)).collect();
    expected.sort_by_key(|&(_, o)| o);
    assert_eq!(found, expected);
}

/// A value of three components is an array of three, interleaved, active as vectors.
#[test]
fn a_vector_field_is_three_components_active_as_vectors() {
    let frozen = grid(|x| [x, -x, x + 0.5]);
    let view: GridView<'_, [f64; 3]> = frozen.view().expect("view");
    let converted = to_multiblock(&view, "velocity").expect("convert");
    let (leaves, _) = parts(&converted);
    let leaf = image(leaves.blocks()[1].data());
    let array = leaf.cell_data().active(Attribute::Vectors).expect("active vectors");
    assert_eq!((array.name(), array.components()), ("velocity", 3));
    assert!(leaf.cell_data().active(Attribute::Scalars).is_none());
    let DataArray::F64(values) = array.data() else { panic!("not Float64") };
    for (c, tuple) in values.chunks(3).enumerate() {
        let expected = view.get(voxel_of(leaf.origin(), c)).expect("get");
        assert_eq!(
            tuple.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            expected.map(f64::to_bits)
        );
    }
}

/// Each element type brodo freezes keeps its type: `u8` as `UInt8`, `u32` as `UInt32`.
#[test]
fn integer_values_keep_their_type() {
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a byte")]
    let bytes = grid(|x| x.rem_euclid(251.0) as u8);
    let leaves = to_multiblock(&bytes.view::<u8>().expect("view"), "b").expect("convert");
    let leaf = image(parts(&leaves).0.blocks()[0].data());
    assert!(matches!(leaf.cell_data().get("b").expect("b").data(), DataArray::U8(_)));
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a word")]
    let words = grid(|x| (x + 400_000.0) as u32);
    let leaves = to_multiblock(&words.view::<u32>().expect("view"), "w").expect("convert");
    let leaf = image(parts(&leaves).0.blocks()[0].data());
    assert!(matches!(leaf.cell_data().get("w").expect("w").data(), DataArray::U32(_)));
}

/// A grid of no leaf and no tile is the two blocks, each empty.
#[test]
fn an_empty_grid_is_two_empty_blocks() {
    let t = Topology::new();
    let frozen = freeze(&t, &Field::new(&t, 7.0_f32)).expect("freeze");
    let converted = to_multiblock(&frozen.view::<f32>().expect("view"), "u").expect("convert");
    let (leaves, tiles) = parts(&converted);
    assert!(leaves.is_empty() && tiles.is_empty());
}

/// The result is written as `.vtm` by viskit-io and read back the same.
#[test]
fn the_result_is_written_as_vtm_and_read_back_the_same() {
    #[expect(clippy::cast_possible_truncation, reason = "the values are exact in f32")]
    let frozen = grid(|x| x as f32);
    let converted = to_multiblock(&frozen.view::<f32>().expect("view"), "u").expect("convert");
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("brodo");
    fs::create_dir_all(&dir).expect("directory");
    let path = dir.join("grid.vtm");
    write_vtm(&converted, &WriteOptions::default(), &path).expect("write");
    let read = read_vtm(&path, &ReadOptions::new(1 << 24)).expect("read");
    assert_eq!(read, converted);
}

/// Each block's arrays, by name, in the order their views were added.
fn names(block: &ImageData) -> Vec<&str> {
    block.cell_data().arrays().iter().map(|a| a.name()).collect()
}

/// Every field on one topology is an array of the same blocks, in the order added, each
/// holding its own view's values; the first of each role is the active one.
#[test]
fn several_fields_are_arrays_of_the_same_blocks() {
    #[expect(clippy::cast_possible_truncation, reason = "the values are exact in f32")]
    let u = grid(|x| x as f32);
    let v = grid(|x| [x, -x, x + 0.5]);
    #[expect(clippy::cast_possible_truncation, reason = "the values are exact in f32")]
    let w = grid(|x| (x * 2.0 + 1.0) as f32);
    let (u, v, w) = (
        u.view::<f32>().expect("u"),
        v.view::<[f64; 3]>().expect("v"),
        w.view::<f32>().expect("w"),
    );
    let mut blocks = Blocks::new(&u, "u").expect("u");
    blocks.add(&v, "v").expect("v");
    blocks.add(&w, "w").expect("w");
    let converted = blocks.into_multiblock().expect("convert");
    let (leaves, tiles) = parts(&converted);
    let all = leaves.blocks().iter().chain(tiles.blocks()).map(|b| image(b.data()));
    for block in all {
        assert_eq!(names(block), ["u", "v", "w"]);
        let data = block.cell_data();
        assert_eq!(data.active(Attribute::Scalars).expect("scalars").name(), "u");
        assert_eq!(data.active(Attribute::Vectors).expect("vectors").name(), "v");
        let DataArray::F32(us) = data.get("u").expect("u").data() else { panic!("u") };
        let DataArray::F64(vs) = data.get("v").expect("v").data() else { panic!("v") };
        let DataArray::F32(ws) = data.get("w").expect("w").data() else { panic!("w") };
        for (c, ((a, b), d)) in us.iter().zip(vs.chunks(3)).zip(ws.iter()).enumerate() {
            let voxel = voxel_of(block.origin(), c);
            assert_eq!(a.to_bits(), u.get(voxel).expect("u").to_bits());
            let expected = v.get(voxel).expect("v").map(f64::to_bits);
            assert_eq!(b.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), expected);
            assert_eq!(d.to_bits(), w.get(voxel).expect("w").to_bits());
        }
    }
}

/// A field whose leaves or tiles lie elsewhere, a leaf moved or a tile at another level, is
/// refused naming its array, and nothing of it is added.
#[test]
fn a_field_on_other_leaves_or_tiles_is_refused() {
    #[expect(clippy::cast_possible_truncation, reason = "the values are exact in f32")]
    let u = grid(|x| x as f32);
    let u = u.view::<f32>().expect("u");
    let before = Blocks::new(&u, "u").expect("u").into_multiblock().expect("convert");
    let moved = [LEAVES[0], LEAVES[1], [-8, 8, -24]];
    let level = [TILES[0], (TileLevel::Lower, TILES[1].1)];
    for (name, other) in
        [("moved", grid_on(&moved, &TILES, |x| x)), ("level", grid_on(&LEAVES, &level, |x| x))]
    {
        let mut blocks = Blocks::new(&u, "u").expect("u");
        let refused = blocks.add(&other.view::<f64>().expect("other"), name);
        assert_eq!(refused, Err(Error::Topology(name.to_owned())));
        assert_eq!(blocks.into_multiblock().expect("convert"), before);
    }
}
