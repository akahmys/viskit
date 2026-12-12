//! `Actor::oblique_slice`'s triangles, corner by corner: where each plane cuts a voxel's
//! edges, the order the cut's corners are fanned in, the colour each corner takes, and what
//! is refused (ADR-0047, ADR-0048).
//!
//! Each plane lies across one axis, so that every cut point and every interpolated value is
//! exact, and the expected actor is built by `Actor::scalars` from the triangles written
//! out here, so that the two compare equal only if every corner and colour agrees.

use std::sync::Arc;

use viskit_core::{
    Array, Attribute, Attributes, CellArray, DataArray, DataObject, ImageData, LEAF_VALUES,
    MultiBlock, Points, PolyData, SparseVolume, UnstructuredGrid,
};
use viskit_render::{Actor, ColourMap, Error};

/// A grey ramp over 0 to 255, so that each whole value has its own colour.
fn grey() -> ColourMap {
    ColourMap::new(vec![(0.0, [0, 0, 0]), (1.0, [255, 255, 255])], [0.0, 255.0], [255, 0, 0])
        .expect("map")
}

/// The actor `Actor::scalars` makes of `corners`, three a triangle, each with its value.
fn expected(corners: &[([f64; 3], f64)]) -> Actor {
    let flat: Vec<f64> = corners.iter().flat_map(|(p, _)| *p).collect();
    let values: Vec<f64> = corners.iter().map(|&(_, v)| v).collect();
    let n = i64::try_from(corners.len()).expect("n");
    let offsets: Vec<i64> = (0..=n / 3).map(|t| t * 3).collect();
    let conn: Vec<i64> = (0..n).collect();
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("s", 1, DataArray::F64(Arc::from(values))).expect("s"));
    pd.set_active(Attribute::Scalars, si).expect("active");
    let poly = PolyData::new(
        Points::new(DataArray::F64(Arc::from(flat))).expect("points"),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::new(Arc::from(offsets), Arc::from(conn)).expect("polys"),
        CellArray::empty(),
    )
    .expect("poly")
    .with_point_data(pd)
    .expect("pd");
    Actor::scalars(&poly, &grey()).expect("expected actor")
}

/// The two triangles fanned from the first of a cut's four corners, in the order given.
fn quad(out: &mut Vec<([f64; 3], f64)>, hits: [([f64; 3], f64); 4]) {
    out.extend([hits[0], hits[1], hits[2], hits[0], hits[2], hits[3]]);
}

fn slice(data: &DataObject, origin: [f64; 3], normal: [f64; 3]) -> Result<Actor, Error> {
    Actor::oblique_slice(data, origin, normal, &grey())
}

// A 3 by 2 by 2 image: two voxels along x, 0.5 by 2 by 4 each, from (1, 3, 2). Every
// point's value differs, so that a corner read from the wrong point shows.
const ORIGIN: [f64; 3] = [1.0, 3.0, 2.0];
const SPACING: [f64; 3] = [0.5, 2.0, 4.0];
const VALUES: [f64; 12] = [3.0, 17.0, 8.0, 41.0, 29.0, 12.0, 55.0, 70.0, 2.0, 93.0, 61.0, 24.0];

fn value(i: usize, j: usize, k: usize) -> f64 {
    VALUES[i + 3 * j + 6 * k]
}

fn at(i: usize, j: usize, k: usize) -> [f64; 3] {
    let c = |n: usize| f64::from(u32::try_from(n).expect("small"));
    [ORIGIN[0] + c(i) * SPACING[0], ORIGIN[1] + c(j) * SPACING[1], ORIGIN[2] + c(k) * SPACING[2]]
}

fn point_image() -> DataObject {
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("p", 1, DataArray::F64(Arc::from(VALUES))).expect("p"));
    pd.set_active(Attribute::Scalars, si).expect("active");
    DataObject::Image(
        ImageData::new([3, 2, 2], ORIGIN, SPACING).expect("image").with_point_data(pd).expect("pd"),
    )
}

/// The value a quarter of the way from `a` to `b`, or a half.
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + t * (b - a)
}

#[test]
fn a_plane_across_z_cuts_each_voxel_s_z_edges_and_fans_them_by_the_plane_s_basis() {
    // z = 3 is a quarter of the way up the voxels' z edges, from z = 2 to z = 6.
    let mut want = Vec::new();
    for i in 0..2 {
        let hit = |di: usize, j: usize| {
            let [x, y, _] = at(i + di, j, 0);
            ([x, y, 3.0], lerp(value(i + di, j, 0), value(i + di, j, 1), 0.25))
        };
        // Seen along +z with u = +y and v = -x: (x1, y0), (x1, y1), (x0, y1), (x0, y0).
        quad(&mut want, [hit(1, 0), hit(1, 1), hit(0, 1), hit(0, 0)]);
    }
    assert_eq!(slice(&point_image(), [7.0, 9.0, 3.0], [0.0, 0.0, 1.0]), Ok(expected(&want)));

    // Along -z, u = -y and v = -x, so the same corners turn the other way; the normal's
    // length does not matter.
    let mut want = Vec::new();
    for i in 0..2 {
        let hit = |di: usize, j: usize| {
            let [x, y, _] = at(i + di, j, 0);
            ([x, y, 3.0], lerp(value(i + di, j, 0), value(i + di, j, 1), 0.25))
        };
        quad(&mut want, [hit(1, 1), hit(1, 0), hit(0, 0), hit(0, 1)]);
    }
    assert_eq!(slice(&point_image(), [-5.0, 4.0, 3.0], [0.0, 0.0, -2.0]), Ok(expected(&want)));
}

#[test]
fn a_plane_across_x_or_y_cuts_those_edges() {
    // x = 1.25 is half way along the first voxel's x edges; the second lies past it.
    let hit = |j: usize, k: usize| {
        let [_, y, z] = at(0, j, k);
        ([1.25, y, z], lerp(value(0, j, k), value(1, j, k), 0.5))
    };
    let mut want = Vec::new();
    // Seen along +x with u = +z and v = -y: (y1, z0), (y1, z1), (y0, z1), (y0, z0).
    quad(&mut want, [hit(1, 0), hit(1, 1), hit(0, 1), hit(0, 0)]);
    assert_eq!(slice(&point_image(), [1.25, 30.0, -8.0], [3.0, 0.0, 0.0]), Ok(expected(&want)));

    // y = 4.5 is three quarters of the way along every y edge, from y = 3 to y = 5.
    let mut want = Vec::new();
    for i in 0..2 {
        let hit = |di: usize, k: usize| {
            let [x, _, z] = at(i + di, 0, k);
            ([x, 4.5, z], lerp(value(i + di, 0, k), value(i + di, 1, k), 0.75))
        };
        // Seen along +y with u = -z and v = -x: (x1, z1), (x1, z0), (x0, z0), (x0, z1).
        quad(&mut want, [hit(1, 1), hit(1, 0), hit(0, 0), hit(0, 1)]);
    }
    assert_eq!(slice(&point_image(), [0.0, 4.5, 11.0], [0.0, 1.0, 0.0]), Ok(expected(&want)));
}

#[test]
fn a_corner_on_the_plane_counts_as_in_front_of_it() {
    // At z = 6, the top corners lie on the plane: the voxels are cut there, at their tops.
    let mut want = Vec::new();
    for i in 0..2 {
        let hit = |di: usize, j: usize| (at(i + di, j, 1), value(i + di, j, 1));
        quad(&mut want, [hit(1, 0), hit(1, 1), hit(0, 1), hit(0, 0)]);
    }
    assert_eq!(slice(&point_image(), [0.0, 0.0, 6.0], [0.0, 0.0, 1.0]), Ok(expected(&want)));
    // At z = 2, no corner lies behind the plane, and at z = 7 none in front.
    for z in [2.0, 7.0] {
        assert_eq!(slice(&point_image(), [0.0, 0.0, z], [0.0, 0.0, 1.0]), Ok(expected(&[])));
    }
}

#[test]
fn cell_scalars_colour_the_whole_cut_of_their_voxel_before_point_scalars() {
    let mut pd = Attributes::new();
    let pi = pd.push(Array::new("p", 1, DataArray::F64(Arc::from(VALUES))).expect("p"));
    pd.set_active(Attribute::Scalars, pi).expect("active");
    let mut cd = Attributes::new();
    let ci = cd.push(Array::new("c", 1, DataArray::I32(Arc::from([200, 40]))).expect("c"));
    cd.set_active(Attribute::Scalars, ci).expect("active");
    let image = ImageData::new([3, 2, 2], ORIGIN, SPACING)
        .expect("image")
        .with_point_data(pd)
        .expect("pd")
        .with_cell_data(cd)
        .expect("cd");
    let mut want = Vec::new();
    for (i, c) in [(0, 200.0), (1, 40.0)] {
        let hit = |di: usize, j: usize| {
            let [x, y, _] = at(i + di, j, 0);
            ([x, y, 3.0], c)
        };
        quad(&mut want, [hit(1, 0), hit(1, 1), hit(0, 1), hit(0, 0)]);
    }
    let data = DataObject::Image(image);
    assert_eq!(slice(&data, [0.0, 0.0, 3.0], [0.0, 0.0, 1.0]), Ok(expected(&want)));
}

fn cell_image(origin: [f64; 3], value: i32) -> ImageData {
    let mut cd = Attributes::new();
    let ci = cd.push(Array::new("c", 1, DataArray::I32(Arc::from([value]))).expect("c"));
    cd.set_active(Attribute::Scalars, ci).expect("active");
    ImageData::new([2, 2, 2], origin, [1.0; 3]).expect("image").with_cell_data(cd).expect("cd")
}

fn unit_cut(out: &mut Vec<([f64; 3], f64)>, o: [f64; 3], z: f64, value: f64) {
    let hit = |dx: f64, dy: f64| ([o[0] + dx, o[1] + dy, z], value);
    quad(out, [hit(1.0, 0.0), hit(1.0, 1.0), hit(0.0, 1.0), hit(0.0, 0.0)]);
}

#[test]
fn a_multi_block_is_cut_block_by_block_in_order_and_nested_blocks_with_it() {
    let mut inner = MultiBlock::new();
    inner.push("b", cell_image([5.0, 0.0, 0.0], 20));
    inner.push("empty", MultiBlock::new());
    let mut outer = MultiBlock::new();
    outer.push("a", cell_image([0.0, 0.0, 0.0], 10));
    outer.push("inner", inner);
    outer.push("c", cell_image([-5.0, 2.0, 0.0], 30));
    let mut want = Vec::new();
    unit_cut(&mut want, [0.0, 0.0, 0.0], 0.5, 10.0);
    unit_cut(&mut want, [5.0, 0.0, 0.0], 0.5, 20.0);
    unit_cut(&mut want, [-5.0, 2.0, 0.0], 0.5, 30.0);
    let data = DataObject::Multi(outer);
    assert_eq!(slice(&data, [0.0, 0.0, 0.5], [0.0, 0.0, 1.0]), Ok(expected(&want)));
}

#[test]
fn a_sparse_volume_s_leaves_are_cut_voxel_by_voxel_in_their_own_values() {
    // Each voxel's value differs from every other's in the cut layer, z = 3 to 4.
    let voxel = |leaf: usize, i: usize, j: usize, k: usize| (i * 29 + j * 3 + k * 7 + leaf) % 256;
    let leaves = [[8, -16, 0], [0, 0, 0]];
    let mut values = Vec::with_capacity(2 * LEAF_VALUES);
    for leaf in 0..2 {
        for k in 0..8 {
            for j in 0..8 {
                for i in 0..8 {
                    values.push(f32::from(u8::try_from(voxel(leaf, i, j, k)).expect("u8")));
                }
            }
        }
    }
    let sparse =
        SparseVolume::new(0.0, leaves.to_vec(), Arc::from(values), Vec::new()).expect("sparse");
    let mut want = Vec::new();
    for (leaf, o) in leaves.iter().enumerate() {
        for j in 0..8 {
            for i in 0..8 {
                let c = |n: i32| f64::from(n);
                let v0 = [c(o[0]) + i as f64, c(o[1]) + j as f64, c(o[2])];
                let value = voxel(leaf, i, j, 3) as f64;
                unit_cut(&mut want, v0, 3.25, value);
            }
        }
    }
    let data = DataObject::Sparse(sparse);
    assert_eq!(slice(&data, [100.0, -7.0, 3.25], [0.0, 0.0, 1.0]), Ok(expected(&want)));
}

#[test]
fn a_flat_image_gives_no_triangles_but_still_needs_scalars() {
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("p", 1, DataArray::F64(Arc::from([0.0; 6]))).expect("p"));
    pd.set_active(Attribute::Scalars, si).expect("active");
    for dims in [[3, 2, 1], [3, 1, 2], [1, 3, 2]] {
        let image = ImageData::new(dims, [0.0; 3], [1.0; 3]).expect("image");
        let with = DataObject::Image(image.clone().with_point_data(pd.clone()).expect("pd"));
        assert_eq!(slice(&with, [0.0, 0.0, 0.5], [1.0, 1.0, 1.0]), Ok(expected(&[])));
        let without = DataObject::Image(image);
        assert_eq!(slice(&without, [0.0, 0.0, 0.5], [1.0, 1.0, 1.0]), Err(Error::NoScalars));
    }
}

#[test]
fn a_plane_or_grid_that_is_not_finite_or_a_zero_normal_is_refused() {
    let image = point_image();
    for bad in [f64::NAN, f64::INFINITY] {
        assert_eq!(slice(&image, [0.0, bad, 0.0], [0.0, 0.0, 1.0]), Err(Error::CameraNotFinite));
        assert_eq!(slice(&image, [0.0; 3], [0.0, 0.0, bad]), Err(Error::CameraNotFinite));
        let grid = |origin: [f64; 3], spacing: [f64; 3]| {
            let mut pd = Attributes::new();
            let si = pd.push(Array::new("p", 1, DataArray::F64(Arc::from(VALUES))).expect("p"));
            pd.set_active(Attribute::Scalars, si).expect("active");
            DataObject::Image(
                ImageData::new([3, 2, 2], origin, spacing)
                    .expect("image")
                    .with_point_data(pd)
                    .expect("pd"),
            )
        };
        for data in [grid([0.0, 0.0, bad], SPACING), grid(ORIGIN, [0.5, bad, 4.0])] {
            assert_eq!(slice(&data, [0.0; 3], [0.0, 0.0, 1.0]), Err(Error::GridNotFinite));
        }
    }
    assert_eq!(slice(&image, [0.0; 3], [0.0; 3]), Err(Error::NoDirection));
}

#[test]
fn scalars_of_other_than_one_component_and_data_other_than_images_are_refused() {
    let two =
        |n: usize| Array::new("v", 2, DataArray::F64(Arc::from(vec![0.0; n * 2]))).expect("v");
    let mut pd = Attributes::new();
    let vi = pd.push(two(12));
    pd.set_active(Attribute::Scalars, vi).expect("active");
    let points_two = ImageData::new([3, 2, 2], ORIGIN, SPACING).expect("image");
    let points_two = DataObject::Image(points_two.with_point_data(pd).expect("pd"));
    assert_eq!(slice(&points_two, [0.0; 3], [0.0, 0.0, 1.0]), Err(Error::ScalarComponents(2)));
    let mut cd = Attributes::new();
    let ci = cd.push(two(2));
    cd.set_active(Attribute::Scalars, ci).expect("active");
    let cells_two = ImageData::new([3, 2, 2], ORIGIN, SPACING).expect("image");
    let cells_two = DataObject::Image(cells_two.with_cell_data(cd).expect("cd"));
    assert_eq!(slice(&cells_two, [0.0; 3], [0.0, 0.0, 1.0]), Err(Error::ScalarComponents(2)));

    let poly = PolyData::new(
        Points::new(DataArray::F64(Arc::from([]))).expect("points"),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("poly");
    let mut multi = MultiBlock::new();
    multi.push("image", cell_image([0.0; 3], 1));
    multi.push("poly", poly);
    let multi = DataObject::Multi(multi);
    assert_eq!(slice(&multi, [0.0; 3], [0.0, 0.0, 1.0]), Err(Error::NotSliced("PolyData")));
    let grid = UnstructuredGrid::new(
        Points::new(DataArray::F64(Arc::from([]))).expect("points"),
        CellArray::empty(),
        Arc::from([]),
    )
    .expect("grid");
    let grid = DataObject::Unstructured(grid);
    assert_eq!(slice(&grid, [0.0; 3], [0.0, 0.0, 1.0]), Err(Error::NotSliced("UnstructuredGrid")));
}

#[test]
fn each_voxel_takes_its_own_cell_s_value_across_y_and_z() {
    let cells = [10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0];
    let mut cd = Attributes::new();
    let ci = cd.push(Array::new("c", 1, DataArray::F64(Arc::from(cells))).expect("c"));
    cd.set_active(Attribute::Scalars, ci).expect("active");
    let image = ImageData::new([3, 3, 3], [0.0; 3], [1.0; 3]).expect("image");
    let data = DataObject::Image(image.with_cell_data(cd).expect("cd"));
    // z = 1.5 cuts the upper layer of voxels, cells 4 to 7, x fastest.
    let mut want = Vec::new();
    for j in 0..2_u8 {
        for i in 0..2_u8 {
            let cell = usize::from(i + 2 * j + 4);
            unit_cut(&mut want, [f64::from(i), f64::from(j), 1.0], 1.5, cells[cell]);
        }
    }
    assert_eq!(slice(&data, [0.0, 0.0, 1.5], [0.0, 0.0, 1.0]), Ok(expected(&want)));
}

#[test]
fn an_image_with_no_points_along_an_axis_gives_no_triangles() {
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("p", 1, DataArray::F64(Arc::from([]))).expect("p"));
    pd.set_active(Attribute::Scalars, si).expect("active");
    for dims in [[0, 2, 2], [2, 0, 2], [2, 2, 0]] {
        let image = ImageData::new(dims, [0.0; 3], [1.0; 3]).expect("image");
        let data = DataObject::Image(image.with_point_data(pd.clone()).expect("pd"));
        assert_eq!(slice(&data, [0.5; 3], [1.0, 2.0, 3.0]), Ok(expected(&[])), "{dims:?}");
    }
}

#[test]
fn a_sparse_volume_is_cut_across_x_and_y_too() {
    let voxel = |i: usize, j: usize, k: usize| (i * 29 + j * 3 + k * 7) % 256;
    let mut values = Vec::with_capacity(LEAF_VALUES);
    for k in 0..8 {
        for j in 0..8 {
            for i in 0..8 {
                values.push(f32::from(u8::try_from(voxel(i, j, k)).expect("u8")));
            }
        }
    }
    let sparse =
        SparseVolume::new(0.0, vec![[8, -16, 0]], Arc::from(values), Vec::new()).expect("sparse");
    let data = DataObject::Sparse(sparse);
    let c = |n: usize| f64::from(u8::try_from(n).expect("small"));

    // x = 11.25 is a quarter of the way along the x edges of the voxels at i = 3.
    let mut want = Vec::new();
    for k in 0..8 {
        for j in 0..8 {
            let (y, z, v) = (-16.0 + c(j), c(k), c(voxel(3, j, k)));
            let hit = |dy: f64, dz: f64| ([11.25, y + dy, z + dz], v);
            quad(&mut want, [hit(1.0, 0.0), hit(1.0, 1.0), hit(0.0, 1.0), hit(0.0, 0.0)]);
        }
    }
    assert_eq!(slice(&data, [11.25, 50.0, -9.0], [1.0, 0.0, 0.0]), Ok(expected(&want)));

    // y = -12.75 is a quarter of the way along the y edges of the voxels at j = 3.
    let mut want = Vec::new();
    for k in 0..8 {
        for i in 0..8 {
            let (x, z, v) = (8.0 + c(i), c(k), c(voxel(i, 3, k)));
            let hit = |dx: f64, dz: f64| ([x + dx, -12.75, z + dz], v);
            quad(&mut want, [hit(1.0, 1.0), hit(1.0, 0.0), hit(0.0, 0.0), hit(0.0, 1.0)]);
        }
    }
    assert_eq!(slice(&data, [-40.0, -12.75, 6.0], [0.0, 1.0, 0.0]), Ok(expected(&want)));
}

/// One unit voxel from `origin`, each of its corners' values different.
fn unit_voxel(origin: [f64; 3]) -> DataObject {
    let values = [3.0, 17.0, 8.0, 41.0, 29.0, 12.0, 55.0, 70.0];
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("p", 1, DataArray::F64(Arc::from(values))).expect("p"));
    pd.set_active(Attribute::Scalars, si).expect("active");
    DataObject::Image(
        ImageData::new([2, 2, 2], origin, [1.0; 3])
            .expect("image")
            .with_point_data(pd)
            .expect("pd"),
    )
}

#[test]
fn an_oblique_plane_through_four_corners_cuts_there_in_its_own_basis() {
    // The voxel spans z = 10 to 11, so that the cut's centre lies far from z = 0. x + z = 11
    // holds corners 1, 3, 4 and 6, which count as in front, so each edge from corner 0 or
    // 2, behind, is cut at its far end. Seen along (1, 0, 1), u = +y and
    // v = (-1, 0, 1) / √2 fan them from corner 1: 1, 3, 6, 4.
    let corner = |p: [f64; 3], v: f64| (p, v);
    let want = [
        corner([1.0, 0.0, 10.0], 17.0),
        corner([1.0, 1.0, 10.0], 41.0),
        corner([0.0, 1.0, 11.0], 55.0),
        corner([1.0, 0.0, 10.0], 17.0),
        corner([0.0, 1.0, 11.0], 55.0),
        corner([0.0, 0.0, 11.0], 29.0),
    ];
    let data = unit_voxel([0.0, 0.0, 10.0]);
    assert_eq!(slice(&data, [0.5, 7.0, 10.5], [1.0, 0.0, 1.0]), Ok(expected(&want)));
}

#[test]
fn an_oblique_plane_cutting_one_corner_off_gives_one_triangle() {
    // x + y + z = 0.5 has only corner 0 behind it, and cuts its three edges half way.
    let want = [
        ([0.5, 0.0, 0.0], lerp(3.0, 17.0, 0.5)),
        ([0.0, 0.5, 0.0], lerp(3.0, 8.0, 0.5)),
        ([0.0, 0.0, 0.5], lerp(3.0, 29.0, 0.5)),
    ];
    assert_eq!(slice(&unit_voxel([0.0; 3]), [0.5, 0.0, 0.0], [1.0, 1.0, 1.0]), Ok(expected(&want)));
}
