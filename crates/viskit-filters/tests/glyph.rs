//! Integration, reference and determinism tests for `Glyph` (ADR-0033).

pub mod common;

use std::sync::Arc;

use common::points_as_f64;
use rayon::ThreadPoolBuilder;
use viskit_core::{
    Array, Association, Attribute, Attributes, CellArray, CellType, DataArray, ImageData, Points,
    PolyData, UnstructuredGrid,
};
use viskit_filters::{Filter, Glyph, ScalarSource, ScaleMode, VectorSource};

const TOL: f64 = 1e-10;
const FLOAT_TOL: f64 = 1e-5;

fn mixed_bucket_source(f32_pts: bool) -> PolyData {
    let raw = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0];
    let points = if f32_pts {
        #[expect(clippy::cast_possible_truncation, reason = "test F32 template coordinates")]
        let f: Vec<f32> = raw.into_iter().map(|v| v as f32).collect();
        Points::new(DataArray::F32(Arc::from(f))).expect("p")
    } else {
        Points::new(DataArray::F64(Arc::from(raw))).expect("p")
    };
    let mut cd = Attributes::new();
    let cid =
        cd.push(Array::new("tag", 1, DataArray::I32(Arc::from([10, 20, 30, 40]))).expect("t"));
    cd.set_active(Attribute::Scalars, cid).expect("a");
    PolyData::new(
        points,
        CellArray::new(Arc::from([0, 1]), Arc::from([0])).expect("v"),
        CellArray::new(Arc::from([0, 2]), Arc::from([0, 1])).expect("l"),
        CellArray::new(Arc::from([0, 3]), Arc::from([0, 1, 2])).expect("p"),
        CellArray::new(Arc::from([0, 4]), Arc::from([0, 1, 2, 3])).expect("s"),
    )
    .expect("pd")
    .with_cell_data(cd)
    .expect("cd")
}

fn arrow_tip_source() -> PolyData {
    let pts = Points::new(DataArray::F64(Arc::from([1.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5])))
        .expect("p");
    PolyData::new(
        pts,
        CellArray::empty(),
        CellArray::empty(),
        CellArray::new(Arc::from([0, 3]), Arc::from([0, 1, 2])).expect("c"),
        CellArray::empty(),
    )
    .expect("pd")
}

fn push_all_pd_types(pd: &mut Attributes, big: i64, ubig: u64) {
    let specs: [(&str, DataArray); 10] = [
        ("f32", DataArray::F32(Arc::from([1.5_f32, 2.5]))),
        ("f64", DataArray::F64(Arc::from([3.0, 4.0]))),
        ("i8", DataArray::I8(Arc::from([-3, 7]))),
        ("i16", DataArray::I16(Arc::from([-100, 200]))),
        ("i32", DataArray::I32(Arc::from([-500, 900]))),
        ("i64", DataArray::I64(Arc::from([big, big + 1]))),
        ("u8", DataArray::U8(Arc::from([11, 22]))),
        ("u16", DataArray::U16(Arc::from([300, 400]))),
        ("u32", DataArray::U32(Arc::from([1000, 2000]))),
        ("u64", DataArray::U64(Arc::from([ubig, ubig + 2]))),
    ];
    for (n, a) in specs {
        pd.push(Array::new(n, 1, a).expect("a"));
    }
    let si = pd.push(Array::new("sc", 1, DataArray::F64(Arc::from([1.0, 2.0]))).expect("s"));
    let vi =
        pd.push(Array::new("v", 3, DataArray::I32(Arc::from([0, 3, 0, -4, 0, 0]))).expect("v"));
    let ni = pd.push(
        Array::new("n", 3, DataArray::F64(Arc::from([1.0, 0.0, 0.0, 0.0, 1.0, 0.0]))).expect("n"),
    );
    let ti =
        pd.push(Array::new("tc", 2, DataArray::F32(Arc::from([0.1, 0.2, 0.3, 0.4]))).expect("tc"));
    let t9 = pd.push(Array::new("ten", 9, DataArray::F64(Arc::from(vec![0.5; 18]))).expect("t"));
    pd.set_active(Attribute::Scalars, si).expect("s");
    pd.set_active(Attribute::Vectors, vi).expect("v");
    pd.set_active(Attribute::Normals, ni).expect("n");
    pd.set_active(Attribute::TCoords, ti).expect("tc");
    pd.set_active(Attribute::Tensors, t9).expect("ten");
}

fn glyph_test_image() -> ImageData {
    let mut pd = Attributes::new();
    let si =
        pd.push(Array::new("s", 1, DataArray::F64(Arc::from([2.0, 4.0, 1.0, 3.0]))).expect("s"));
    let v_vals = [0.0, 2.0, 0.0, -3.0, 0.0, 0.0, 0.0, 0.0, 4.0, 1.0, 0.0, 0.0];
    let vi = pd.push(Array::new("vec", 3, DataArray::F64(Arc::from(v_vals))).expect("v"));
    let n_vals = [1.0_f32, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, -1.0, 0.0, 0.0];
    let ni = pd.push(Array::new("nrm", 3, DataArray::F32(Arc::from(n_vals))).expect("n"));
    pd.set_active(Attribute::Scalars, si).expect("s");
    pd.set_active(Attribute::Vectors, vi).expect("v");
    pd.set_active(Attribute::Normals, ni).expect("n");
    ImageData::new([2, 2, 1], [1.0, 2.0, 3.0], [-0.5, 1.0, 1.0])
        .expect("i")
        .with_point_data(pd)
        .expect("pd")
}

#[test]
fn image_data_dims_negative_spacing_and_all_modes() {
    let img = glyph_test_image();
    let src = arrow_tip_source();
    let out_mag = Glyph::new(src.clone())
        .orient(Some(VectorSource::ActiveVectors))
        .scale_mode(ScaleMode::VectorMagnitude)
        .scale_factor(0.5)
        .expect("sf")
        .execute(&img)
        .expect("ok");
    let pts = points_as_f64(out_mag.points());
    assert!(matches!(out_mag.points().data(), DataArray::F64(_)));
    assert_eq!(out_mag.n_cells(), 4);
    assert!((pts[0][1] - 3.0).abs() < TOL && (pts[3][0] - (-1.0)).abs() < TOL);
    assert!((pts[6][2] - 5.0).abs() < TOL && (pts[9][0] - 1.0).abs() < TOL);

    let out_nrm = Glyph::new(src)
        .orient(Some(VectorSource::ActiveNormals))
        .scale_mode(ScaleMode::Scalar(ScalarSource::Active(Association::Point)))
        .execute(&img)
        .expect("nrm");
    let npts = points_as_f64(out_nrm.points());
    assert!((npts[0][0] - 3.0).abs() < TOL && (npts[3][1] - 6.0).abs() < TOL);
    assert!((npts[6][2] - 4.0).abs() < TOL && (npts[9][0] - (-2.5)).abs() < TOL);

    let mut dpd = Attributes::new();
    let dsi = dpd.push(Array::new("s", 1, DataArray::F64(Arc::from([2.0]))).expect("s"));
    let dvi = dpd.push(Array::new("v", 3, DataArray::F64(Arc::from([2.0, 3.0, 6.0]))).expect("v"));
    dpd.set_active(Attribute::Scalars, dsi).expect("s");
    dpd.set_active(Attribute::Vectors, dvi).expect("v");
    let diag_img = ImageData::new([1, 1, 1], [1.0, 2.0, -1.0], [1.0, 1.0, 1.0])
        .expect("i")
        .with_point_data(dpd)
        .expect("pd");
    let d_out = Glyph::new(arrow_tip_source())
        .orient(Some(VectorSource::ActiveVectors))
        .scale_mode(ScaleMode::Scalar(ScalarSource::Active(Association::Point)))
        .scale_factor(2.5)
        .expect("sf")
        .execute(&diag_img)
        .expect("d");
    let dp = points_as_f64(d_out.points());
    assert!((dp[0][0] - 17.0 / 7.0).abs() < TOL && (dp[0][1] - 29.0 / 7.0).abs() < TOL);
    assert!((dp[1][0] - (-1.0 / 14.0)).abs() < TOL && (dp[1][1] - 58.0 / 14.0).abs() < TOL);
    assert!((dp[2][0] - (-16.0 / 14.0)).abs() < TOL && (dp[2][2] - 1.0 / 14.0).abs() < TOL);
}

#[test]
fn image_zero_dim_empty_keeps_schema_after_validation() {
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("s", 1, DataArray::F64(Arc::from([]))).expect("s"));
    pd.set_active(Attribute::Scalars, si).expect("a");
    let mut fd = Attributes::new();
    fd.push(Array::new("meta", 1, DataArray::I32(Arc::from([7]))).expect("m"));
    let emp = ImageData::new([0, 2, 2], [0.0; 3], [1.0; 3])
        .expect("i")
        .with_point_data(pd)
        .expect("pd")
        .with_field_data(fd);
    let src = mixed_bucket_source(false);
    let out = Glyph::new(src.clone())
        .scale_mode(ScaleMode::Scalar(ScalarSource::Active(Association::Point)))
        .execute(&emp)
        .expect("empty");
    assert_eq!((out.n_points(), out.n_cells(), out.field_data().len()), (0, 0, 1));
    assert!(out.point_data().active(Attribute::Scalars).is_some());
    assert!(out.cell_data().active(Attribute::Scalars).is_some());
    assert!(matches!(
        Glyph::new(src).orient(Some(VectorSource::ActiveVectors)).execute(&emp),
        Err(viskit_filters::Error::MissingActiveVectors)
    ));
}

#[test]
fn unstructured_and_polydata_preserve_f32_and_f64_precision() {
    let f32_pts =
        Points::new(DataArray::F32(Arc::from([1.0_f32, 2.0, 3.0, 4.0, 5.0, 6.0]))).expect("p");
    let ug = UnstructuredGrid::new(
        f32_pts.clone(),
        CellArray::new(Arc::from([0, 2]), Arc::from([0, 1])).expect("c"),
        Arc::from([CellType::Line]),
    )
    .expect("ug");
    let out_ug = Glyph::new(mixed_bucket_source(true))
        .scale_factor(2.0)
        .expect("s")
        .execute(&ug)
        .expect("o");
    assert!(matches!(out_ug.points().data(), DataArray::F32(_)));
    assert_eq!(
        (out_ug.verts().len(), out_ug.lines().len(), out_ug.polys().len(), out_ug.strips().len()),
        (2, 2, 2, 2)
    );
    assert_eq!(out_ug.verts().offsets(), &[0, 1, 2]);
    assert_eq!(out_ug.verts().connectivity(), &[0, 4]);
    assert_eq!(out_ug.lines().connectivity(), &[0, 1, 4, 5]);
    assert_eq!(out_ug.polys().connectivity(), &[0, 1, 2, 4, 5, 6]);
    assert_eq!(out_ug.strips().connectivity(), &[0, 1, 2, 3, 4, 5, 6, 7]);
    let DataArray::I32(tags) = out_ug.cell_data().get("tag").expect("tag").data() else {
        panic!("i32")
    };
    assert_eq!(tags.as_ref(), &[10, 10, 20, 20, 30, 30, 40, 40]);

    let p_f32 = points_as_f64(out_ug.points());
    assert!((p_f32[1][0] - 3.0).abs() < FLOAT_TOL && (p_f32[5][0] - 6.0).abs() < FLOAT_TOL);

    let pd_in = PolyData::new(
        Points::new(DataArray::F64(Arc::from([0.0, 0.0, 0.0, 10.0, 0.0, 0.0]))).expect("p"),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("pd");
    let out_pd = Glyph::new(mixed_bucket_source(true)).execute(&pd_in).expect("o");
    assert!(matches!(out_pd.points().data(), DataArray::F64(_)));
    assert!((points_as_f64(out_pd.points())[5][0] - 11.0).abs() < TOL);
}

fn skip_fixture() -> PolyData {
    let raw: Vec<f64> = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [3.0, 0.0, 0.0],
        [f64::NAN, 0.0, 0.0],
        [5.0, 0.0, 0.0],
        [10.0, f64::NAN, 0.0],
        [11.0, 0.0, f64::NAN],
    ]
    .into_iter()
    .flatten()
    .collect();
    let s_raw = [2.0, 0.0, -1.0, f64::INFINITY, 1.0, 3.0, 1.0, 1.0];
    let v_raw: Vec<f64> = [0.0, 1.0, 1.0, 1.0, 1.0, f64::NAN, 1.0, 1.0]
        .into_iter()
        .flat_map(|x| [x, 0.0, 0.0])
        .collect();
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("s", 1, DataArray::F64(Arc::from(s_raw))).expect("s"));
    let vi = pd.push(Array::new("v", 3, DataArray::F64(Arc::from(v_raw))).expect("v"));
    pd.set_active(Attribute::Scalars, si).expect("s");
    pd.set_active(Attribute::Vectors, vi).expect("v");
    PolyData::new(
        Points::new(DataArray::F64(Arc::from(raw))).expect("p"),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("pd")
    .with_point_data(pd)
    .expect("d")
}

#[test]
fn skips_non_finite_zero_and_negative_scales_and_keeps_zero_vector_identity() {
    let ds = skip_fixture();
    let src = arrow_tip_source();
    let out = Glyph::new(src.clone())
        .orient(Some(VectorSource::ActiveVectors))
        .scale_mode(ScaleMode::Scalar(ScalarSource::Active(Association::Point)))
        .execute(&ds)
        .expect("ok");
    assert_eq!(out.n_cells(), 1);
    assert!((points_as_f64(out.points())[0][0] - 2.0).abs() < TOL);
    let zero_out = Glyph::new(src.clone()).scale_factor(0.0).expect("z").execute(&ds).expect("zo");
    assert_eq!((zero_out.n_points(), zero_out.n_cells()), (0, 0));
    let mag_out = Glyph::new(src)
        .orient(Some(VectorSource::ActiveVectors))
        .scale_mode(ScaleMode::VectorMagnitude)
        .execute(&ds)
        .expect("m");
    assert_eq!(mag_out.n_cells(), 3);
}

/// One point at the origin carrying `vector` as its active vectors.
fn one_vector(vector: [f64; 3]) -> PolyData {
    let mut pd = Attributes::new();
    let vi = pd.push(Array::new("v", 3, DataArray::F64(Arc::from(vector))).expect("v"));
    pd.set_active(Attribute::Vectors, vi).expect("v");
    PolyData::new(
        Points::new(DataArray::F64(Arc::from([0.0; 3]))).expect("p"),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("pd")
    .with_point_data(pd)
    .expect("d")
}

#[test]
fn vectors_near_minus_x_or_of_extreme_length_orient_and_scale_exactly() {
    // The tip of `arrow_tip_source`, at +X, is placed along each vector's direction.
    for (vector, want) in [
        ([-1.0, 1e-154, 0.0], [-1.0, 1e-154, 0.0]),
        ([-1.0, 0.0, -1e-160], [-1.0, 0.0, -1e-160]),
        ([1e200, 0.0, 0.0], [1.0, 0.0, 0.0]),
        ([0.0, 1e200, 0.0], [0.0, 1.0, 0.0]),
        ([-1e200, 0.0, 1e200], [-0.5_f64.sqrt(), 0.0, 0.5_f64.sqrt()]),
        ([0.0, 1e-200, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1e-310], [0.0, 0.0, -1.0]),
    ] {
        let out = Glyph::new(arrow_tip_source())
            .orient(Some(VectorSource::ActiveVectors))
            .execute(&one_vector(vector))
            .expect("glyph");
        let points = points_as_f64(out.points());
        assert!(points.iter().flatten().all(|c| c.is_finite()), "{vector:?}: {points:?}");
        assert_eq!(out.n_cells(), 1, "{vector:?}");
        for axis in 0..3 {
            assert!((points[0][axis] - want[axis]).abs() < TOL, "{vector:?}: {:?}", points[0]);
        }
    }
    // The vector's length scales it, though its squares overflow or underflow.
    for (vector, factor, want) in [
        ([0.0, 1e-200, 0.0], 1e200, [0.0, 1.0, 0.0]),
        ([3e200, 4e200, 0.0], 1e-200, [3.0, 4.0, 0.0]),
    ] {
        let out = Glyph::new(arrow_tip_source())
            .orient(Some(VectorSource::ActiveVectors))
            .scale_mode(ScaleMode::VectorMagnitude)
            .scale_factor(factor)
            .expect("factor")
            .execute(&one_vector(vector))
            .expect("glyph");
        let tip = points_as_f64(out.points())[0];
        for axis in 0..3 {
            assert!((tip[axis] - want[axis]).abs() < 1e-9, "{vector:?}: {tip:?}");
        }
    }
}

/// A source of `n_points` points at the origin whose every bucket holds one cell of no point.
fn empty_cell_source(n_points: usize) -> PolyData {
    let empty = || CellArray::new(Arc::from([0, 0]), Arc::from([])).expect("cell");
    PolyData::new(
        Points::new(DataArray::F64(Arc::from(vec![0.0; 3 * n_points]))).expect("p"),
        empty(),
        empty(),
        empty(),
        empty(),
    )
    .expect("pd")
}

#[test]
fn cells_of_no_point_are_replicated_for_each_instance() {
    let input = one_vector([1.0, 0.0, 0.0]);
    let two = PolyData::new(
        Points::new(DataArray::F64(Arc::from([0.0, 0.0, 0.0, 1.0, 0.0, 0.0]))).expect("p"),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("pd");
    for n_points in [1] {
        for (name, dataset) in [("one point", &input), ("two points", &two)] {
            let out = Glyph::new(empty_cell_source(n_points)).execute(dataset).expect("glyph");
            let n_inst = dataset.n_points();
            assert_eq!(out.n_points(), n_inst * n_points, "{name}, {n_points}");
            for bucket in [out.verts(), out.lines(), out.polys(), out.strips()] {
                assert_eq!(bucket.len(), n_inst, "{name}, {n_points}");
                assert!(bucket.connectivity().is_empty(), "{name}, {n_points}");
            }
        }
    }
}

#[test]
fn replicates_all_ten_point_data_types_roles_and_field_data() {
    let big = 9_007_199_254_740_992_i64 + 2048;
    let ubig = 9_007_199_254_740_992_u64 + 4096;
    let pts = Points::new(DataArray::F64(Arc::from([0.0, 0.0, 0.0, 5.0, 0.0, 0.0]))).expect("p");
    let mut pd = Attributes::new();
    push_all_pd_types(&mut pd, big, ubig);
    let mut fd = Attributes::new();
    fd.push(Array::new("meta", 1, DataArray::I32(Arc::from([99]))).expect("f"));
    let ug = UnstructuredGrid::new(pts, CellArray::empty(), Arc::from([]))
        .expect("u")
        .with_point_data(pd)
        .expect("pd")
        .with_field_data(fd);
    let out = Glyph::new(arrow_tip_source())
        .orient(Some(VectorSource::Named("v".to_owned())))
        .scale_mode(ScaleMode::Scalar(ScalarSource::Named(Association::Point, "sc".to_owned())))
        .execute(&ug)
        .expect("ok");
    let opd = out.point_data();
    assert!(opd.active(Attribute::Scalars).is_some() && opd.active(Attribute::Tensors).is_some());
    assert!(opd.active(Attribute::Vectors).is_some() && opd.active(Attribute::Normals).is_some());
    assert!(opd.active(Attribute::TCoords).is_some() && out.field_data().len() == 1);
    let DataArray::I64(i64a) = opd.get("i64").expect("i").data() else { panic!("i64") };
    let DataArray::U64(u64a) = opd.get("u64").expect("u").data() else { panic!("u64") };
    assert_eq!(i64a.as_ref(), &[big, big, big, big + 1, big + 1, big + 1]);
    assert_eq!(u64a.as_ref(), &[ubig, ubig, ubig, ubig + 2, ubig + 2, ubig + 2]);
}

#[test]
fn empty_source_validates_and_returns_empty_schema() {
    let empty_src = PolyData::new(
        Points::new(DataArray::F64(Arc::from([]))).expect("p"),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("s");
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("s", 1, DataArray::F64(Arc::from([1.0]))).expect("s"));
    pd.set_active(Attribute::Scalars, si).expect("a");
    let ds = PolyData::new(
        Points::new(DataArray::F64(Arc::from([1.0, 2.0, 3.0]))).expect("p"),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("d")
    .with_point_data(pd)
    .expect("pd");
    let out = Glyph::new(empty_src.clone()).execute(&ds).expect("o");
    assert_eq!((out.n_points(), out.n_cells()), (0, 0));
    assert!(out.point_data().active(Attribute::Scalars).is_some());
    assert!(matches!(
        Glyph::new(empty_src).orient(Some(VectorSource::ActiveVectors)).execute(&ds),
        Err(viskit_filters::Error::MissingActiveVectors)
    ));
}

#[test]
fn thread_count_does_not_change_glyph_output() {
    let mut pd = Attributes::new();
    let si =
        pd.push(Array::new("s", 1, DataArray::F64(Arc::from([0.5, 1.0, 1.5, 2.0]))).expect("s"));
    let vi = pd.push(
        Array::new(
            "v",
            3,
            DataArray::F64(Arc::from([
                1.0, 2.0, 3.0, -1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, -1.0,
            ])),
        )
        .expect("v"),
    );
    pd.set_active(Attribute::Scalars, si).expect("s");
    pd.set_active(Attribute::Vectors, vi).expect("v");
    let img =
        ImageData::new([2, 2, 1], [0.0; 3], [1.0; 3]).expect("i").with_point_data(pd).expect("pd");
    let flt = Glyph::new(mixed_bucket_source(false))
        .orient(Some(VectorSource::ActiveVectors))
        .scale_mode(ScaleMode::VectorMagnitude);
    let p1 = ThreadPoolBuilder::new().num_threads(1).build().expect("p1");
    let p4 = ThreadPoolBuilder::new().num_threads(4).build().expect("p4");
    assert_eq!(p1.install(|| flt.execute(&img)), p4.install(|| flt.execute(&img)));
}
