//! Integration, reference, manifold and determinism tests for `Contour` (ADR-0030).

pub mod common;

use std::collections::BTreeMap;
use std::sync::Arc;

use common::{cross, dot, norm, points_f64, sub};
use rayon::ThreadPoolBuilder;
use viskit_core::{Array, Association, Attribute, Attributes, DataArray, ImageData, PolyData};
use viskit_filters::{Contour, Error, Filter, ScalarSource};

const PLANE_TOL: f64 = 1e-12;
const FLOAT_TOL: f64 = 1e-6;

fn manifold_stats(poly: &PolyData) -> (usize, usize, usize, f64, f64) {
    let pts = points_f64(poly);
    let mut dir_edges: BTreeMap<(i64, i64), usize> = BTreeMap::new();
    let mut undir_edges: BTreeMap<(i64, i64), usize> = BTreeMap::new();
    let mut area = 0.0;
    let mut vol = 0.0;
    for tri in poly.polys().iter() {
        assert_eq!(tri.len(), 3);
        let [i0, i1, i2] = [tri[0], tri[1], tri[2]];
        for (u, v) in [(i0, i1), (i1, i2), (i2, i0)] {
            *dir_edges.entry((u, v)).or_default() += 1;
            *undir_edges.entry((u.min(v), u.max(v))).or_default() += 1;
        }
        let p0 = pts[usize::try_from(i0).expect("idx")];
        let p1 = pts[usize::try_from(i1).expect("idx")];
        let p2 = pts[usize::try_from(i2).expect("idx")];
        area += 0.5 * norm(cross(sub(p1, p0), sub(p2, p0)));
        vol += dot(p0, cross(p1, p2)) / 6.0;
    }
    let boundary = undir_edges.values().filter(|&&c| c == 1).count();
    let nonmanifold = undir_edges.values().filter(|&&c| c > 2).count();
    let bad_orient = dir_edges.values().filter(|&&c| c > 1).count();
    (boundary, nonmanifold, bad_orient, area, vol.abs())
}

fn image_from_fn(
    dims: [usize; 3],
    origin: [f64; 3],
    spacing: [f64; 3],
    f: impl Fn([f64; 3]) -> f64,
) -> ImageData {
    let [nx, ny, nz] = dims;
    let mut vals = Vec::with_capacity(nx * ny * nz);
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let p = [
                    origin[0] + f64::from(u32::try_from(i).expect("u32")) * spacing[0],
                    origin[1] + f64::from(u32::try_from(j).expect("u32")) * spacing[1],
                    origin[2] + f64::from(u32::try_from(k).expect("u32")) * spacing[2],
                ];
                vals.push(f(p));
            }
        }
    }
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("s", 1, DataArray::F64(Arc::from(vals))).expect("arr"));
    pd.set_active(Attribute::Scalars, si).expect("active");
    ImageData::new(dims, origin, spacing).expect("img").with_point_data(pd).expect("pd")
}

fn sphere_fixture() -> ImageData {
    let dims = [10, 9, 8];
    let origin = [1.5, -2.0, 0.5];
    let spacing = [0.5, 0.6, 0.7];
    let c =
        [origin[0] + 4.5 * spacing[0], origin[1] + 4.0 * spacing[1], origin[2] + 3.5 * spacing[2]];
    image_from_fn(dims, origin, spacing, |p| norm(sub(p, c)) - 1.4)
}

fn closed_noise_fixture() -> ImageData {
    let dims = [12, 12, 12];
    let [nx, ny, nz] = dims;
    let mut vals = vec![1.0_f64; nx * ny * nz];
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    for k in 1..(nz - 1) {
        for j in 1..(ny - 1) {
            for i in 1..(nx - 1) {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                let frac =
                    f64::from(u32::try_from(state >> 32).expect("u32")) / f64::from(u32::MAX);
                vals[i + nx * (j + ny * k)] = 2.0 * frac - 1.0;
            }
        }
    }
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("s", 1, DataArray::F64(Arc::from(vals))).expect("arr"));
    pd.set_active(Attribute::Scalars, si).expect("active");
    ImageData::new(dims, [0.0; 3], [1.0; 3]).expect("img").with_point_data(pd).expect("pd")
}

#[test]
fn analytical_planes_satisfy_equation_and_negative_gradient_winding() {
    let plane = |p: [f64; 3]| 2.0 * p[0] - 3.0 * p[1] + 4.0 * p[2] - 5.0;
    let (origin, spacing) = ([1.25, -2.5, 0.5], [0.5, 0.75, 1.25]);
    let mut cd = Attributes::new();
    cd.push(
        Array::new("cid", 1, DataArray::I32(Arc::from((0..24).collect::<Vec<_>>()))).expect("c"),
    );
    let img = image_from_fn([5, 4, 3], origin, spacing, plane).with_cell_data(cd).expect("cd");
    let iso = 10.5;
    let poly = Contour::value(ScalarSource::Active(Association::Point), iso)
        .expect("contour")
        .execute(&img)
        .expect("run");
    assert!(poly.verts().is_empty() && poly.lines().is_empty() && poly.strips().is_empty());
    assert!(poly.n_cells() > 10);
    let pts = points_f64(&poly);
    for &p in &pts {
        assert!((plane(p) - iso).abs() < PLANE_TOL, "residual at {p:?}");
    }
    let DataArray::I32(cids) = poly.cell_data().get("cid").expect("cid").data() else {
        panic!("i32")
    };
    let neg_grad = [-2.0, 3.0, -4.0];
    for (ti, tri) in poly.polys().iter().enumerate() {
        let [p0, p1, p2] = [0, 1, 2].map(|k| pts[usize::try_from(tri[k]).expect("idx")]);
        assert!(dot(cross(sub(p1, p0), sub(p2, p0)), neg_grad) > 0.0, "wrong winding");
        let c = cids[ti];
        let ijk = [f64::from(c % 4), f64::from((c / 4) % 3), f64::from(c / 12)];
        for a in 0..3 {
            let ctr = (p0[a] + p1[a] + p2[a]) / 3.0;
            let lo = origin[a] + ijk[a] * spacing[a];
            assert!(ctr >= lo - PLANE_TOL && ctr <= lo + spacing[a] + PLANE_TOL, "cid={c}");
        }
    }
}

#[test]
fn sphere_sdf_is_closed_two_manifold_with_euler_two() {
    let img = sphere_fixture();
    let poly = Contour::value(ScalarSource::Active(Association::Point), 0.0)
        .expect("c")
        .execute(&img)
        .expect("run");
    let (boundary, nonmanifold, bad_orient, area, vol) = manifold_stats(&poly);
    assert_eq!((boundary, nonmanifold, bad_orient), (0, 0, 0));
    let f = poly.n_cells();
    let v = poly.n_points();
    let e = (3 * f) / 2;
    assert_eq!(v + f - e, 2, "Euler characteristic for V={v}, E={e}, F={f}");
    assert!(area > 20.0 && area < 26.0, "area={area}");
    assert!(vol > 8.0 && vol < 12.0, "vol={vol}");
}

#[test]
fn random_closed_noise_grid_is_watertight_manifold() {
    let img = closed_noise_fixture();
    let poly = Contour::value(ScalarSource::Active(Association::Point), 0.0)
        .expect("c")
        .execute(&img)
        .expect("run");
    assert!(poly.n_points() > 500 && poly.n_cells() > 1000);
    let (boundary, nonmanifold, bad_orient, _, _) = manifold_stats(&poly);
    assert_eq!((boundary, nonmanifold, bad_orient), (0, 0, 0));
}

fn corner_equality_image(vals: [f64; 8]) -> ImageData {
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("s", 1, DataArray::F64(Arc::from(vals.to_vec()))).expect("s"));
    pd.set_active(Attribute::Scalars, si).expect("active");
    let big = (1_i64 << 53) + 1;
    pd.push(
        Array::new("big", 1, DataArray::I64(Arc::from([0, big, 0, 0, 0, 0, 0, 0]))).expect("b"),
    );
    let aux = [1.0, f64::NAN, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0];
    pd.push(Array::new("aux", 1, DataArray::F64(Arc::from(aux))).expect("a"));
    let mut vec3 = vec![0_i32; 24];
    vec3[3..6].copy_from_slice(&[10, 20, 30]);
    pd.push(Array::new("vec3", 3, DataArray::I32(Arc::from(vec3))).expect("v3"));
    ImageData::new([2, 2, 2], [1.5, -2.0, 0.5], [2.0, 3.0, 4.0])
        .expect("i")
        .with_point_data(pd)
        .expect("pd")
}

#[test]
fn exact_corner_equality_drops_degenerate_triangles_and_preserves_corner_bits() {
    let cases: &[([f64; 8], usize, usize)] = &[
        ([0.0, -1.0, -1.0, -1.0, -1.0, -1.0, -1.0, -1.0], 0, 0),
        ([-1.0, -1.0, -1.0, -1.0, -1.0, 0.0, -1.0, 0.0], 0, 0),
        ([-1.0, -1.0, -1.0, -1.0, -1.0, -1.0, 0.0, 0.0], 0, 0),
        ([0.0, 1.0, -1.0, -1.0, -1.0, -1.0, -1.0, -1.0], 3, 1),
        ([0.0, -1.0, 1.0, -1.0, -1.0, -1.0, -1.0, -1.0], 3, 1),
        ([-1.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0], 3, 1),
    ];
    let contour = Contour::value(ScalarSource::Active(Association::Point), 0.0).expect("c");
    for &(vals, exp_pts, exp_tris) in cases {
        let poly = contour.execute(&corner_equality_image(vals)).expect("r");
        assert_eq!((poly.n_points(), poly.n_cells()), (exp_pts, exp_tris));
    }
    let poly = contour.execute(&corner_equality_image(cases[5].0)).expect("r");
    let pts = points_f64(&poly);
    assert!(pts.iter().any(|p| (p[0] - 3.5).abs() < PLANE_TOL
        && (p[1] + 2.0).abs() < PLANE_TOL
        && (p[2] - 0.5).abs() < PLANE_TOL));
    let DataArray::I64(b) = poly.point_data().get("big").expect("big").data() else {
        panic!("i64")
    };
    assert!(b.contains(&((1_i64 << 53) + 1)));
    let DataArray::F64(a) = poly.point_data().get("aux").expect("aux").data() else {
        panic!("f64")
    };
    assert!(a.iter().any(|x| x.is_nan()));
    let DataArray::I32(v3) = poly.point_data().get("vec3").expect("vec3").data() else {
        panic!("i32")
    };
    assert!(v3.as_chunks::<3>().0.contains(&[10, 20, 30]));
}

#[test]
fn nan_corners_skip_only_affected_voxels() {
    let vals = [-1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, f64::NAN];
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("s", 1, DataArray::F64(Arc::from(vals))).expect("s"));
    pd.set_active(Attribute::Scalars, si).expect("active");
    let img =
        ImageData::new([3, 2, 2], [0.0; 3], [1.0; 3]).expect("i").with_point_data(pd).expect("pd");
    let poly = Contour::value(ScalarSource::Active(Association::Point), 0.0)
        .expect("c")
        .execute(&img)
        .expect("r");
    assert_eq!((poly.n_points(), poly.n_cells()), (3, 1));
    assert!(points_f64(&poly).into_iter().flatten().all(f64::is_finite));
}

#[test]
fn infinite_corners_skip_only_affected_voxels() {
    // The second voxel has an infinite corner on an edge with -1, at either end of it, (2, 0, 0)
    // or (2, 1, 0): the voxel goes, and the first's one triangle, cut near (0, 0, 0), stays.
    for (corner, [at, minus]) in [f64::INFINITY, f64::NEG_INFINITY]
        .into_iter()
        .flat_map(|corner| [(corner, [2, 5]), (corner, [5, 2])])
    {
        let mut vals = [-1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0];
        vals[at] = corner;
        vals[minus] = -1.0;
        let mut pd = Attributes::new();
        let si = pd.push(Array::new("s", 1, DataArray::F64(Arc::from(vals))).expect("s"));
        pd.set_active(Attribute::Scalars, si).expect("active");
        let img = ImageData::new([3, 2, 2], [0.0; 3], [1.0; 3])
            .expect("i")
            .with_point_data(pd)
            .expect("pd");
        let poly = Contour::value(ScalarSource::Active(Association::Point), 0.0)
            .expect("c")
            .execute(&img)
            .expect("r");
        assert!(points_f64(&poly).into_iter().flatten().all(f64::is_finite), "{corner} at {at}");
        assert_eq!((poly.n_points(), poly.n_cells()), (3, 1), "{corner} at {at}");
    }
}

#[test]
fn negative_spacing_multiple_isos_and_empty_output_preserve_schema() {
    let mut pd = Attributes::new();
    let si = pd.push(
        Array::new("s", 1, DataArray::F64(Arc::from([-1.0, 2.0, 2.0, 2.0, 2.0, 2.0, 2.0, 2.0])))
            .expect("s"),
    );
    pd.set_active(Attribute::Scalars, si).expect("active");
    let mut cd = Attributes::new();
    let ci = cd.push(Array::new("cid", 1, DataArray::I32(Arc::from([77]))).expect("c"));
    cd.set_active(Attribute::Scalars, ci).expect("active");
    let img = ImageData::new([2, 2, 2], [0.0; 3], [1.0, 1.0, -1.0])
        .expect("i")
        .with_point_data(pd)
        .expect("pd")
        .with_cell_data(cd)
        .expect("cd");
    let multi =
        Contour::values(ScalarSource::Named(Association::Point, "s".to_owned()), [0.0, 1.0])
            .expect("c")
            .execute(&img)
            .expect("r");
    assert_eq!((multi.n_points(), multi.n_cells()), (6, 2));
    let pts = points_f64(&multi);
    let tri0 = multi.polys().cell(0).expect("tri0");
    let tri1 = multi.polys().cell(1).expect("tri1");
    assert!(tri1.iter().all(|&id| (3..6).contains(&id)));
    assert!(tri1[0] != tri1[1] && tri1[1] != tri1[2] && tri1[2] != tri1[0]);
    let [p0, p1, p2] = [0, 1, 2].map(|k| pts[usize::try_from(tri0[k]).expect("idx")]);
    let n0 = cross(sub(p1, p0), sub(p2, p0));
    assert!(n0[0] > 0.0 && n0[1] > 0.0 && n0[2] < 0.0, "normal={n0:?}");
    let DataArray::F64(s_out) = multi.point_data().get("s").expect("s").data() else {
        panic!("f64")
    };
    assert!((s_out[0] - 0.0).abs() < FLOAT_TOL && (s_out[3] - 1.0).abs() < FLOAT_TOL);
    let empty = Contour::value(ScalarSource::Active(Association::Point), 50.0)
        .expect("c")
        .execute(&img)
        .expect("r");
    assert_eq!((empty.n_points(), empty.n_cells()), (0, 0));
    assert!(empty.point_data().active(Attribute::Scalars).is_some());
    assert!(empty.cell_data().active(Attribute::Scalars).is_some());
}

fn push_all_types_to_point_data(pd: &mut Attributes) {
    let pos0 = (1_i64 << 33) + 2;
    let pos1 = (1_i64 << 33) + 5;
    let neg0 = -(1_i64 << 33) - 2;
    let neg1 = -(1_i64 << 33) - 5;
    let u0 = (1_u64 << 33) + 2;
    let u1 = (1_u64 << 33) + 5;
    let pair = |a: i64, b: i64| vec![a, b, b, b, b, b, b, b];
    let specs: [(&str, DataArray); 10] = [
        ("a_f32", DataArray::F32(Arc::from([2.0_f32, 5.0, 5.0, 5.0, 5.0, 5.0, 5.0, 5.0]))),
        ("a_f64", DataArray::F64(Arc::from([2.0_f64, 5.0, 5.0, 5.0, 5.0, 5.0, 5.0, 5.0]))),
        ("a_i8", DataArray::I8(Arc::from([2_i8, 5, -2, 5, 5, 5, 5, 5]))),
        ("a_i16", DataArray::I16(Arc::from([2_i16, 5, -2, 5, 5, 5, 5, 5]))),
        ("a_i32", DataArray::I32(Arc::from([-2_i32, -5, 2, 5, 5, 5, 5, 5]))),
        ("a_i64", DataArray::I64(Arc::from(pair(neg0, neg1)))),
        ("a_u8", DataArray::U8(Arc::from([2_u8, 5, 5, 5, 5, 5, 5, 5]))),
        ("a_u16", DataArray::U16(Arc::from([2_u16, 5, 5, 5, 5, 5, 5, 5]))),
        ("a_u32", DataArray::U32(Arc::from([2_u32, 5, 5, 5, 5, 5, 5, 5]))),
        ("a_u64", DataArray::U64(Arc::from([u0, u1, u1, u1, u1, u1, u1, u1]))),
    ];
    for (name, arr) in specs {
        pd.push(Array::new(name, 1, arr).expect("arr"));
    }
    pd.push(Array::new("a_i64_pos", 1, DataArray::I64(Arc::from(pair(pos0, pos1)))).expect("p"));
}

fn check_interpolated_point_arrays(poly: &PolyData) {
    let pd = poly.point_data();
    assert!(
        matches!(pd.get("a_f32").expect("f32").data(), DataArray::F32(v) if (f64::from(v[0]) - 3.5).abs() < FLOAT_TOL)
    );
    assert!(
        matches!(pd.get("a_f64").expect("f64").data(), DataArray::F64(v) if (v[0] - 3.5).abs() < FLOAT_TOL)
    );
    assert!(matches!(pd.get("a_i8").expect("i8").data(), DataArray::I8(v) if v[0] == 4));
    assert!(matches!(pd.get("a_i16").expect("i16").data(), DataArray::I16(v) if v[0] == 4));
    assert!(matches!(pd.get("a_i32").expect("i32").data(), DataArray::I32(v) if v[0] == -4));
    assert!(
        matches!(pd.get("a_i64").expect("i64").data(), DataArray::I64(v) if v[0] == -(1_i64 << 33) - 4)
    );
    assert!(
        matches!(pd.get("a_i64_pos").expect("i64p").data(), DataArray::I64(v) if v[0] == (1_i64 << 33) + 4)
    );
    assert!(matches!(pd.get("a_u8").expect("u8").data(), DataArray::U8(v) if v[0] == 4));
    assert!(matches!(pd.get("a_u16").expect("u16").data(), DataArray::U16(v) if v[0] == 4));
    assert!(matches!(pd.get("a_u32").expect("u32").data(), DataArray::U32(v) if v[0] == 4));
    assert!(
        matches!(pd.get("a_u64").expect("u64").data(), DataArray::U64(v) if v[0] == (1_u64 << 33) + 4)
    );
    assert!(matches!(
        pd.active(Attribute::Vectors).expect("vec").data(),
        DataArray::F32(v) if (f64::from(v[0]) - 1.5).abs() < FLOAT_TOL
            && (f64::from(v[1]) - 2.5).abs() < FLOAT_TOL
            && (f64::from(v[2]) - 3.5).abs() < FLOAT_TOL
    ));
}

#[test]
fn interpolates_all_ten_element_types_copies_cell_data_and_keeps_active_roles() {
    let mut pd = Attributes::new();
    let si = pd.push(
        Array::new("s", 1, DataArray::F64(Arc::from([-1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0])))
            .expect("s"),
    );
    pd.set_active(Attribute::Scalars, si).expect("s");
    push_all_types_to_point_data(&mut pd);
    let vec_vals: Vec<f32> = (0..24).map(|i| f32::from(u8::try_from(i).expect("u8"))).collect();
    let vec_idx = pd.push(Array::new("v", 3, DataArray::F32(Arc::from(vec_vals))).expect("v"));
    pd.set_active(Attribute::Vectors, vec_idx).expect("v");
    let mut cd = Attributes::new();
    let ci = cd.push(Array::new("cid", 1, DataArray::I32(Arc::from([42]))).expect("c"));
    cd.set_active(Attribute::Scalars, ci).expect("c");
    let mut fd = Attributes::new();
    fd.push(Array::new("fld", 1, DataArray::I32(Arc::from([9]))).expect("f"));
    let img = ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3])
        .expect("i")
        .with_point_data(pd)
        .expect("pd")
        .with_cell_data(cd)
        .expect("cd")
        .with_field_data(fd);
    let poly = Contour::value(ScalarSource::Active(Association::Point), 0.0)
        .expect("c")
        .execute(&img)
        .expect("r");
    check_interpolated_point_arrays(&poly);
    let DataArray::I32(cid) = poly.cell_data().active(Attribute::Scalars).expect("c").data() else {
        panic!("cid")
    };
    assert_eq!(cid.as_ref(), &[42]);
    assert!(poly.point_data().active(Attribute::Vectors).is_some());
    assert_eq!(poly.field_data(), img.field_data());
}

#[test]
fn contours_all_ten_scalar_element_types() {
    let scalar_arrays: [(DataArray, f64); 10] = [
        (DataArray::F32(Arc::from([-1.0_f32, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0])), 0.0),
        (DataArray::F64(Arc::from([-1.0_f64, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0])), 0.0),
        (DataArray::I8(Arc::from([-2_i8, 2, 2, 2, 2, 2, 2, 2])), 0.0),
        (DataArray::I16(Arc::from([-2_i16, 2, 2, 2, 2, 2, 2, 2])), 0.0),
        (DataArray::I32(Arc::from([-2_i32, 2, 2, 2, 2, 2, 2, 2])), 0.0),
        (DataArray::I64(Arc::from([-2_i64, 2, 2, 2, 2, 2, 2, 2])), 0.0),
        (DataArray::U8(Arc::from([0_u8, 4, 4, 4, 4, 4, 4, 4])), 2.0),
        (DataArray::U16(Arc::from([0_u16, 4, 4, 4, 4, 4, 4, 4])), 2.0),
        (DataArray::U32(Arc::from([0_u32, 4, 4, 4, 4, 4, 4, 4])), 2.0),
        (DataArray::U64(Arc::from([0_u64, 4, 4, 4, 4, 4, 4, 4])), 2.0),
    ];
    for (arr, iso) in scalar_arrays {
        let mut pd = Attributes::new();
        let si = pd.push(Array::new("s", 1, arr).expect("s"));
        pd.set_active(Attribute::Scalars, si).expect("s");
        let img = ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3])
            .expect("i")
            .with_point_data(pd)
            .expect("pd");
        let poly = Contour::value(ScalarSource::Active(Association::Point), iso)
            .expect("c")
            .execute(&img)
            .expect("r");
        assert_eq!((poly.n_points(), poly.n_cells()), (3, 1));
    }
}

#[test]
fn errors_cover_missing_and_multicomponent_point_arrays() {
    let mut pd = Attributes::new();
    pd.push(Array::new("vec", 3, DataArray::F32(Arc::from(vec![0.0; 24]))).expect("v"));
    let img =
        ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3]).expect("i").with_point_data(pd).expect("pd");
    assert_eq!(
        Contour::value(ScalarSource::Active(Association::Point), 0.0).expect("c").execute(&img),
        Err(Error::MissingActiveScalars(Association::Point))
    );
    assert_eq!(
        Contour::value(ScalarSource::Named(Association::Point, "none".to_owned()), 0.0)
            .expect("c")
            .execute(&img),
        Err(Error::MissingArray { association: Association::Point, name: "none".to_owned() })
    );
    assert_eq!(
        Contour::value(ScalarSource::Named(Association::Point, "vec".to_owned()), 0.0)
            .expect("c")
            .execute(&img),
        Err(Error::ScalarComponents { name: "vec".to_owned(), components: 3 })
    );
}

#[test]
fn thread_count_does_not_change_contour_output() {
    let sphere = sphere_fixture();
    let noise = closed_noise_fixture();
    let filter = Contour::value(ScalarSource::Active(Association::Point), 0.0).expect("c");
    let pool1 = ThreadPoolBuilder::new().num_threads(1).build().expect("p1");
    let pool4 = ThreadPoolBuilder::new().num_threads(4).build().expect("p4");
    let (s1, n1) = pool1
        .install(|| (filter.execute(&sphere).expect("s1"), filter.execute(&noise).expect("n1")));
    let (s4, n4) = pool4
        .install(|| (filter.execute(&sphere).expect("s4"), filter.execute(&noise).expect("n4")));
    assert_eq!(s1, s4);
    assert_eq!(n1, n4);
}
