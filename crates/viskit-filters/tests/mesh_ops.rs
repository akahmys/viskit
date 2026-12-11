//! The mesh filters' results, value by value: `TransformFilter`, `AppendDatasets`,
//! `CleanPolyData`, `Connectivity`, `Smooth` and `Decimate` (ADR-0046).

use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use viskit_core::{
    Array, Attributes, CellArray, CellType, DataArray, ImageData, Points, PolyData,
    UnstructuredGrid,
};
use viskit_filters::{
    AppendDatasets, CleanPolyData, Connectivity, Decimate, Filter, Smooth, TransformFilter,
};

fn pts_f64(coords: &[[f64; 3]]) -> Points {
    let flat: Vec<f64> = coords.iter().flat_map(|c| *c).collect();
    Points::new(DataArray::F64(Arc::from(flat))).expect("points")
}

fn pts_f32(coords: &[[f32; 3]]) -> Points {
    let flat: Vec<f32> = coords.iter().flat_map(|c| *c).collect();
    Points::new(DataArray::F32(Arc::from(flat))).expect("points")
}

fn cells(list: &[&[i64]]) -> CellArray {
    let mut offsets = vec![0_i64];
    let mut conn = Vec::new();
    for cell in list {
        conn.extend_from_slice(cell);
        offsets.push(i64::try_from(conn.len()).expect("offset"));
    }
    CellArray::new(Arc::from(offsets), Arc::from(conn)).expect("cells")
}

fn cell_lists(ca: &CellArray) -> Vec<Vec<i64>> {
    ca.iter().map(<[i64]>::to_vec).collect()
}

fn i32_attrs(name: &str, values: &[i32]) -> Attributes {
    let mut attrs = Attributes::new();
    attrs.push(Array::new(name, 1, DataArray::I32(Arc::from(values))).expect("array"));
    attrs
}

fn i32_values(attrs: &Attributes, name: &str) -> Vec<i32> {
    let DataArray::I32(v) = attrs.get(name).expect("array").data() else {
        panic!("{name} is not I32");
    };
    v.to_vec()
}

fn f64_coords(points: &Points) -> Vec<f64> {
    let DataArray::F64(v) = points.data() else {
        panic!("points are not F64");
    };
    v.to_vec()
}

fn field() -> Attributes {
    i32_attrs("tag", &[7])
}

// Every entry differs, and no coordinate is 0 or 1, so that each product and sum shows.
const MATRIX: [[f64; 4]; 4] = [
    [2.0, 3.0, 5.0, 7.0],
    [11.0, 13.0, 17.0, 19.0],
    [23.0, 29.0, 31.0, 37.0],
    [0.0, 0.0, 0.0, 1.0],
];
const P: [f64; 3] = [0.5, -2.0, 0.25];
const Q: [f64; 3] = [4.0, 0.25, -3.0];
const P_OUT: [f64; 3] = [3.25, 2.75, -1.75];
const Q_OUT: [f64; 3] = [0.75, 15.25, 43.25];

fn affine(p: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|r| {
        MATRIX[r][0] * p[0] + MATRIX[r][1] * p[1] + MATRIX[r][2] * p[2] + MATRIX[r][3]
    })
}

#[test]
fn transform_maps_each_f64_point_of_poly_data_and_keeps_its_cells_and_arrays() {
    let input = PolyData::new(
        pts_f64(&[P, Q]),
        cells(&[&[0]]),
        cells(&[&[0, 1]]),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("poly")
    .with_point_data(i32_attrs("p", &[1, 2]))
    .expect("pd")
    .with_cell_data(i32_attrs("c", &[3, 4]))
    .expect("cd")
    .with_field_data(field());
    let out = TransformFilter::new(MATRIX).expect("tf").execute(&input).expect("exec");
    let mut expected = P_OUT.to_vec();
    expected.extend_from_slice(&Q_OUT);
    assert_eq!(f64_coords(out.points()), expected);
    assert_eq!(cell_lists(out.verts()), [[0]]);
    assert_eq!(cell_lists(out.lines()), [[0, 1]]);
    assert_eq!(i32_values(out.point_data(), "p"), [1, 2]);
    assert_eq!(i32_values(out.cell_data(), "c"), [3, 4]);
    assert_eq!(i32_values(out.field_data(), "tag"), [7]);
}

#[test]
fn transform_keeps_f32_points_f32_in_an_unstructured_grid() {
    #[expect(clippy::cast_possible_truncation, reason = "the test's values are exact in f32")]
    let f32_of = |p: [f64; 3]| p.map(|c| c as f32);
    let input = UnstructuredGrid::new(
        pts_f32(&[f32_of(P), f32_of(Q)]),
        cells(&[&[1, 0]]),
        Arc::from([CellType::Line]),
    )
    .expect("grid")
    .with_point_data(i32_attrs("p", &[1, 2]))
    .expect("pd")
    .with_cell_data(i32_attrs("c", &[3]))
    .expect("cd")
    .with_field_data(field());
    let out = TransformFilter::new(MATRIX).expect("tf").execute(&input).expect("exec");
    let DataArray::F32(got) = out.points().data() else {
        panic!("F32 points became another type");
    };
    let mut expected = f32_of(P_OUT).to_vec();
    expected.extend_from_slice(&f32_of(Q_OUT));
    assert_eq!(got.as_ref(), expected.as_slice());
    assert_eq!(cell_lists(out.cells()), [[1, 0]]);
    assert_eq!(out.types(), [CellType::Line]);
    assert_eq!(i32_values(out.point_data(), "p"), [1, 2]);
    assert_eq!(i32_values(out.cell_data(), "c"), [3]);
    assert_eq!(i32_values(out.field_data(), "tag"), [7]);
}

#[test]
fn transform_turns_image_data_into_its_explicit_cells() {
    let image = ImageData::new([3, 2, 1], [0.5, -2.0, 0.25], [3.5, 2.25, 1.0])
        .expect("image")
        .with_point_data(i32_attrs("p", &[1, 2, 3, 4, 5, 6]))
        .expect("pd")
        .with_cell_data(i32_attrs("c", &[8, 9]))
        .expect("cd")
        .with_field_data(field());
    let out = TransformFilter::new(MATRIX).expect("tf").execute(&image).expect("exec");
    let mut expected = Vec::new();
    for j in 0..2_u8 {
        for i in 0..3_u8 {
            let p = [0.5 + 3.5 * f64::from(i), -2.0 + 2.25 * f64::from(j), 0.25];
            expected.extend_from_slice(&affine(p));
        }
    }
    assert_eq!(f64_coords(out.points()), expected);
    assert_eq!(cell_lists(out.cells()), [[0, 1, 3, 4], [1, 2, 4, 5]]);
    assert_eq!(out.types(), [CellType::Pixel, CellType::Pixel]);
    assert_eq!(i32_values(out.point_data(), "p"), [1, 2, 3, 4, 5, 6]);
    assert_eq!(i32_values(out.cell_data(), "c"), [8, 9]);
    assert_eq!(i32_values(out.field_data(), "tag"), [7]);

    let voxel = ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3]).expect("image");
    let out = TransformFilter::new(MATRIX).expect("tf").execute(&voxel).expect("exec");
    assert_eq!(cell_lists(out.cells()), [[0, 1, 2, 3, 4, 5, 6, 7]]);
    assert_eq!(out.types(), [CellType::Voxel]);
}

#[test]
fn transform_refuses_a_non_finite_entry() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut m = MATRIX;
        m[2][1] = bad;
        assert!(TransformFilter::new(m).is_err());
    }
}

#[test]
fn append_offsets_each_grid_s_point_ids_by_the_points_before_it() {
    let g1 = UnstructuredGrid::new(
        pts_f64(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]),
        cells(&[&[0, 1, 2]]),
        Arc::from([CellType::Triangle]),
    )
    .expect("g1")
    .with_field_data(field());
    let g2 = UnstructuredGrid::new(
        pts_f32(&[[2.0, 0.0, 0.0], [3.0, 0.0, 0.0], [2.0, 1.0, 0.0], [2.0, 0.0, 1.0]]),
        cells(&[&[0, 1, 2, 3]]),
        Arc::from([CellType::Tetra]),
    )
    .expect("g2");
    let g3 = UnstructuredGrid::new(
        pts_f64(&[[5.0, 5.0, 5.0], [6.0, 5.0, 5.0]]),
        cells(&[&[1, 0]]),
        Arc::from([CellType::Line]),
    )
    .expect("g3");
    let out = AppendDatasets::new().execute(&vec![g1, g2, g3]).expect("append");
    assert_eq!(
        f64_coords(out.points()),
        [
            0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 2.0, 0.0, 0.0, 3.0, 0.0, 0.0, 2.0, 1.0,
            0.0, 2.0, 0.0, 1.0, 5.0, 5.0, 5.0, 6.0, 5.0, 5.0
        ]
    );
    assert_eq!(cell_lists(out.cells()), vec![vec![0, 1, 2], vec![3, 4, 5, 6], vec![8, 7]]);
    assert_eq!(out.types(), [CellType::Triangle, CellType::Tetra, CellType::Line]);
    assert_eq!(i32_values(out.field_data(), "tag"), [7]);

    let none = AppendDatasets::new().execute(&Vec::<UnstructuredGrid>::new()).expect("none");
    assert_eq!(none.n_points(), 0);
    assert_eq!(none.n_cells(), 0);
}

#[test]
fn append_offsets_every_kind_of_poly_data_cell() {
    let p1 = PolyData::new(
        pts_f64(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]),
        cells(&[&[2]]),
        cells(&[&[0, 1]]),
        cells(&[&[0, 1, 2]]),
        cells(&[&[2, 1, 0]]),
    )
    .expect("p1")
    .with_field_data(field());
    let p2 = PolyData::new(
        pts_f64(&[[4.0, 0.0, 0.0], [5.0, 0.0, 0.0], [4.0, 1.0, 0.0], [4.0, 0.0, 1.0]]),
        cells(&[&[3]]),
        cells(&[&[1, 3]]),
        cells(&[&[0, 1, 2, 3]]),
        cells(&[&[3, 2, 1]]),
    )
    .expect("p2");
    let p3 = PolyData::new(
        pts_f64(&[[9.0, 9.0, 9.0], [8.0, 9.0, 9.0]]),
        cells(&[&[0]]),
        cells(&[&[1, 0]]),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("p3");
    let out = AppendDatasets::new().execute(&vec![p1, p2, p3]).expect("append");
    assert_eq!(out.n_points(), 9);
    assert_eq!(cell_lists(out.verts()), vec![vec![2], vec![6], vec![7]]);
    assert_eq!(cell_lists(out.lines()), vec![vec![0, 1], vec![4, 6], vec![8, 7]]);
    assert_eq!(cell_lists(out.polys()), vec![vec![0, 1, 2], vec![3, 4, 5, 6]]);
    assert_eq!(cell_lists(out.strips()), vec![vec![2, 1, 0], vec![6, 5, 4]]);
    assert_eq!(i32_values(out.field_data(), "tag"), [7]);
}

#[test]
fn clean_merges_only_bit_equal_points_at_tolerance_zero() {
    let next_up = f64::from_bits(1.0_f64.to_bits() + 1);
    let input = PolyData::new(
        pts_f64(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [next_up, 0.0, 0.0]]),
        cells(&[&[0], &[1], &[2], &[3]]),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("poly");
    let out = CleanPolyData::new().tolerance(0.0).expect("tol").execute(&input).expect("clean");
    assert_eq!(f64_coords(out.points()), [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, next_up, 0.0, 0.0]);
    assert_eq!(cell_lists(out.verts()), vec![vec![0], vec![1], vec![0], vec![2]]);
}

#[test]
fn clean_merges_points_in_one_tolerance_bucket_and_keeps_far_ones_apart() {
    let input = PolyData::new(
        pts_f64(&[
            [0.0, 0.0, 0.0],
            [3.0, 0.0, 0.0],
            [3.04, 0.0, 0.0],
            [0.02, 0.0, 0.0],
            [0.0, 3.0, 0.0],
            [0.0, 0.0, 3.0],
        ]),
        cells(&[&[0], &[1], &[2], &[3], &[4], &[5]]),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("poly")
    .with_point_data(i32_attrs("p", &[10, 20, 30, 40, 50, 60]));
    let input = input.expect("pd");
    let out = CleanPolyData::new().tolerance(0.1).expect("tol").execute(&input).expect("clean");
    assert_eq!(
        f64_coords(out.points()),
        [0.0, 0.0, 0.0, 3.0, 0.0, 0.0, 0.0, 3.0, 0.0, 0.0, 0.0, 3.0]
    );
    assert_eq!(cell_lists(out.verts()), vec![vec![0], vec![1], vec![1], vec![0], vec![2], vec![3]]);
    assert_eq!(i32_values(out.point_data(), "p"), [10, 20, 50, 60]);

    // The default tolerance, 1e-9, keeps these apart.
    let out = CleanPolyData::default().execute(&input).expect("clean");
    assert_eq!(out.n_points(), 6);
    assert_eq!(CleanPolyData::default(), CleanPolyData::new());
}

#[test]
fn clean_drops_cells_that_merging_makes_degenerate_and_keeps_their_neighbours_data() {
    let input = PolyData::new(
        pts_f64(&[
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
        ]),
        cells(&[&[0], &[4]]),
        cells(&[&[0, 1], &[0, 4], &[0, 1, 4]]),
        cells(&[&[0, 1, 2, 3], &[0, 1, 2, 4], &[0, 5, 1], &[0, 1, 2, 3, 4]]),
        cells(&[&[0, 1, 2], &[0, 4, 1]]),
    )
    .expect("poly")
    .with_cell_data(i32_attrs("c", &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]))
    .expect("cd")
    .with_field_data(field());
    let out = CleanPolyData::new().tolerance(0.0).expect("tol").execute(&input).expect("clean");
    assert_eq!(out.n_points(), 4);
    assert_eq!(cell_lists(out.verts()), vec![vec![0], vec![0]]);
    assert_eq!(cell_lists(out.lines()), vec![vec![0, 1], vec![0, 1, 0]]);
    assert_eq!(cell_lists(out.polys()), vec![vec![0, 1, 2, 3], vec![0, 1, 2], vec![0, 1, 2, 3]]);
    assert_eq!(cell_lists(out.strips()), vec![vec![0, 1, 2]]);
    assert_eq!(i32_values(out.cell_data(), "c"), [0, 1, 2, 4, 5, 6, 8, 9]);
    assert_eq!(i32_values(out.field_data(), "tag"), [7]);
}

#[test]
fn clean_refuses_a_negative_or_non_finite_tolerance() {
    for bad in [-0.1, -f64::MIN_POSITIVE, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(CleanPolyData::new().tolerance(bad).is_err(), "{bad}");
    }
    for good in [0.0, 0.1, 5.0] {
        assert!(CleanPolyData::new().tolerance(good).is_ok(), "{good}");
    }
}

/// Runs `f` on another thread and fails after five seconds, far past the microseconds it
/// takes, so that a search that never ends fails a test.
fn in_time<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || send.send(f()).expect("send"));
    receive.recv_timeout(Duration::from_secs(5)).expect("the filter never ended")
}

#[test]
fn connectivity_labels_regions_in_cell_order_and_leaves_isolated_points_unlabelled() {
    let coords = [
        [0.0; 3],
        [1.0, 0.0, 0.0],
        [5.0, 0.0, 0.0],
        [6.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [9.0, 9.0, 9.0],
    ];
    let grid = UnstructuredGrid::new(
        pts_f64(&coords),
        cells(&[&[0, 1], &[2, 3], &[1, 4]]),
        Arc::from([CellType::Line, CellType::Line, CellType::Line]),
    )
    .expect("grid")
    .with_point_data(i32_attrs("p", &[1, 2, 3, 4, 5, 6]))
    .expect("pd")
    .with_field_data(field());
    let out = in_time(move || Connectivity::new().execute(&grid).expect("conn"));
    assert_eq!(i32_values(out.cell_data(), "RegionId"), [0, 1, 0]);
    assert_eq!(i32_values(out.point_data(), "RegionId"), [0, 0, 1, 1, 0, -1]);
    assert_eq!(i32_values(out.point_data(), "p"), [1, 2, 3, 4, 5, 6]);
    assert_eq!(i32_values(out.field_data(), "tag"), [7]);

    let poly = PolyData::new(
        pts_f64(&coords),
        cells(&[&[5]]),
        cells(&[&[2, 3]]),
        cells(&[&[0, 1, 4]]),
        CellArray::empty(),
    )
    .expect("poly")
    .with_cell_data(i32_attrs("c", &[7, 8, 9]))
    .expect("cd");
    let out = in_time(move || Connectivity::new().execute(&poly).expect("conn"));
    assert_eq!(i32_values(out.cell_data(), "RegionId"), [0, 1, 2]);
    assert_eq!(i32_values(out.cell_data(), "c"), [7, 8, 9]);
    assert_eq!(i32_values(out.point_data(), "RegionId"), [2, 2, 1, 1, 2, 0]);
}

#[test]
fn smooth_moves_each_point_toward_its_edge_neighbours_mean() {
    let input = PolyData::new(
        pts_f64(&[[0.0, 0.0, 0.0], [4.0, 0.0, 2.0], [0.0, 8.0, 6.0], [5.0, 5.0, 5.0]]),
        cells(&[&[3]]),
        CellArray::empty(),
        cells(&[&[0, 1, 2]]),
        CellArray::empty(),
    )
    .expect("poly")
    .with_point_data(i32_attrs("p", &[1, 2, 3, 4]))
    .expect("pd")
    .with_cell_data(i32_attrs("c", &[5, 6]))
    .expect("cd")
    .with_field_data(field());
    let once = Smooth::new(1, 0.5).expect("smooth").execute(&input).expect("exec");
    assert_eq!(
        f64_coords(once.points()),
        [1.0, 2.0, 2.0, 2.0, 2.0, 2.5, 1.0, 4.0, 3.5, 5.0, 5.0, 5.0]
    );
    let twice = Smooth::new(2, 0.5).expect("smooth").execute(&input).expect("exec");
    assert_eq!(
        f64_coords(twice.points()),
        [1.25, 2.5, 2.5, 1.5, 2.5, 2.625, 1.25, 3.0, 2.875, 5.0, 5.0, 5.0]
    );
    assert_eq!(cell_lists(twice.verts()), [[3]]);
    assert_eq!(cell_lists(twice.polys()), [[0, 1, 2]]);
    assert_eq!(i32_values(twice.point_data(), "p"), [1, 2, 3, 4]);
    assert_eq!(i32_values(twice.cell_data(), "c"), [5, 6]);
    assert_eq!(i32_values(twice.field_data(), "tag"), [7]);

    let none = Smooth::new(0, 0.5).expect("smooth").execute(&input).expect("exec");
    assert_eq!(f64_coords(none.points()), f64_coords(input.points()));
}

#[test]
fn smooth_takes_neighbours_once_across_the_closing_edge_and_skips_repeated_ids() {
    // A quad 0-1-2-3 and a polygon 0-0-2 sharing point 0, a one-point polygon at 4 and a
    // two-point one joining 4 and 5.
    let input = PolyData::new(
        pts_f64(&[
            [0.0, 0.0, 0.0],
            [4.0, 0.0, 0.0],
            [4.0, 4.0, 0.0],
            [0.0, 4.0, 0.0],
            [8.0, 8.0, 8.0],
            [12.0, 8.0, 4.0],
        ]),
        CellArray::empty(),
        CellArray::empty(),
        cells(&[&[0, 1, 2, 3], &[0, 0, 2], &[4], &[5, 4]]),
        CellArray::empty(),
    )
    .expect("poly");
    let out = Smooth::new(1, 1.0).expect("smooth").execute(&input).expect("exec");
    // 0: neighbours 1, 2 and 3; 1: 0 and 2; 2: 0, 1 and 3; 3: 0 and 2; 4: 5; 5: 4.
    let third = 8.0 / 3.0;
    let expected = [
        [third, third, 0.0],
        [2.0, 2.0, 0.0],
        [4.0 / 3.0, 4.0 / 3.0, 0.0],
        [2.0, 2.0, 0.0],
        [12.0, 8.0, 4.0],
        [8.0, 8.0, 8.0],
    ];
    let got = f64_coords(out.points());
    for (i, e) in expected.iter().enumerate() {
        for a in 0..3 {
            assert!(
                (got[i * 3 + a] - e[a]).abs() < 1e-12,
                "point {i} axis {a}: {}",
                got[i * 3 + a]
            );
        }
    }
}

#[test]
fn smooth_refuses_a_relaxation_outside_zero_to_one() {
    for bad in [-0.1, 1.1, f64::NAN, f64::INFINITY] {
        assert!(Smooth::new(1, bad).is_err(), "{bad}");
    }
    for good in [0.0, 0.5, 1.0] {
        assert!(Smooth::new(1, good).is_ok(), "{good}");
    }
}

#[test]
fn decimate_averages_each_cluster_of_the_bounding_box_grid() {
    let o = [10.0, -5.0, 3.0];
    let at = |x: f64, y: f64, z: f64| [o[0] + x, o[1] + y, o[2] + z];
    let input = PolyData::new(
        pts_f64(&[
            at(0.0, 0.0, 0.0),
            at(0.75, 0.0, 0.0),
            at(2.0, 0.0, 0.0),
            at(4.0, 0.0, 0.0),
            at(0.0, 2.0, 0.0),
            at(2.0, 2.0, 0.0),
            at(4.0, 1.5, 0.0),
            at(4.0, 0.5, 2.0),
            at(4.0, 0.5, 0.875),
        ]),
        cells(&[&[0]]),
        cells(&[&[7, 8]]),
        cells(&[&[0, 1, 4], &[1, 2, 5], &[2, 3, 6, 5]]),
        CellArray::empty(),
    )
    .expect("poly")
    .with_point_data(i32_attrs("p", &[0, 1, 2, 3, 4, 5, 6, 7, 8]))
    .expect("pd")
    .with_cell_data(i32_attrs("c", &[100, 150, 200, 300, 400]))
    .expect("cd")
    .with_field_data(field());
    // The box spans 4, 2 and 2 from (10, -5, 3). Along x, 3 divisions: round(2 x / 4); along
    // y, 2: round(y / 2); along z, 2: round(z / 2). So 3 and 8 share a cluster, 7 has its own.
    let out = Decimate::new([3, 2, 2]).expect("decimate").execute(&input).expect("exec");
    assert_eq!(
        f64_coords(out.points()),
        [
            10.375, -5.0, 3.0, 12.0, -5.0, 3.0, 14.0, -4.75, 3.4375, 10.0, -3.0, 3.0, 12.0, -3.0,
            3.0, 14.0, -3.5, 3.0, 14.0, -4.5, 5.0
        ]
    );
    assert_eq!(out.verts().len(), 0);
    assert_eq!(out.lines().len(), 0);
    assert_eq!(cell_lists(out.polys()), vec![vec![0, 1, 4], vec![1, 2, 5, 4]]);
    assert_eq!(i32_values(out.point_data(), "p"), [0, 2, 3, 4, 5, 6, 7]);
    assert_eq!(i32_values(out.cell_data(), "c"), [300, 400]);
    assert_eq!(i32_values(out.field_data(), "tag"), [7]);
}

#[test]
fn decimate_refuses_zero_divisions() {
    for bad in [[0, 1, 1], [1, 0, 1], [1, 1, 0]] {
        assert!(Decimate::new(bad).is_err());
    }
    assert!(Decimate::new([1, 1, 1]).is_ok());
}
