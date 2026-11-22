//! Integration, reference, manifold and determinism tests for `Plane` and `Slice` (ADR-0031).

use std::collections::BTreeMap;
use std::sync::Arc;

use rayon::ThreadPoolBuilder;
use viskit_core::{
    Array, Association, Attribute, Attributes, CellArray, CellType, DataArray, ImageData, Points,
    PolyData, UnstructuredGrid,
};
use viskit_filters::{Contour, Filter, Plane, ScalarSource, Slice};

const PLANE_TOL: f64 = 1e-11;
const FLOAT_TOL: f64 = 1e-6;

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn points_f64(poly: &PolyData) -> Vec<[f64; 3]> {
    let DataArray::F64(flat) = poly.points().data() else { panic!("expected F64 points") };
    flat.as_chunks::<3>().0.to_vec()
}

fn points_f32_as_f64(poly: &PolyData) -> Vec<[f64; 3]> {
    let DataArray::F32(flat) = poly.points().data() else { panic!("expected F32 points") };
    flat.as_chunks::<3>().0.iter().map(|&p| p.map(f64::from)).collect()
}

fn grid_image(dims: [usize; 3], origin: [f64; 3], spacing: [f64; 3]) -> ImageData {
    let [nx, ny, nz] = dims;
    let np = nx * ny * nz;
    let mut vals = Vec::with_capacity(np);
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let p = [
                    origin[0] + f64::from(u32::try_from(i).expect("u")) * spacing[0],
                    origin[1] + f64::from(u32::try_from(j).expect("u")) * spacing[1],
                    origin[2] + f64::from(u32::try_from(k).expect("u")) * spacing[2],
                ];
                vals.push(p[0] + 2.0 * p[1] - 3.0 * p[2]);
            }
        }
    }
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("p", 1, DataArray::F64(Arc::from(vals))).expect("s"));
    pd.set_active(Attribute::Scalars, si).expect("active");
    let mut cd = Attributes::new();
    let nc: usize =
        dims.iter().map(|&d| if d == 0 { 0 } else { d.saturating_sub(1).max(1) }).product();
    let ci = cd.push(
        Array::new(
            "cid",
            1,
            DataArray::I32(Arc::from((0..i32::try_from(nc).expect("c")).collect::<Vec<_>>())),
        )
        .expect("c"),
    );
    cd.set_active(Attribute::Scalars, ci).expect("c");
    ImageData::new(dims, origin, spacing)
        .expect("img")
        .with_point_data(pd)
        .expect("pd")
        .with_cell_data(cd)
        .expect("cd")
}

#[test]
fn image_3d_oblique_slice_plane_winding_and_cell_indices() {
    let (origin, spacing) = ([1.25, -2.5, 0.5], [0.5, 0.75, 1.25]);
    let img = grid_image([5, 4, 3], origin, spacing);
    let plane = Plane::from_origin_normal([2.25, -1.375, 1.75], [2.0, 3.0, 6.0]).expect("plane");
    let poly = Slice::plane(plane).execute(&img).expect("slice");
    assert!(poly.verts().is_empty() && poly.lines().is_empty() && poly.strips().is_empty());
    assert!(poly.n_cells() > 10);
    let pts = points_f64(&poly);
    let DataArray::F64(ps) = poly.point_data().get("p").expect("p").data() else { panic!("f64") };
    for (&p, &val) in pts.iter().zip(ps.as_ref()) {
        assert!(plane.signed_distance(p).abs() < PLANE_TOL, "dist at {p:?}");
        assert!((val - (p[0] + 2.0 * p[1] - 3.0 * p[2])).abs() < PLANE_TOL);
    }
    let DataArray::I32(cids) = poly.cell_data().get("cid").expect("cid").data() else {
        panic!("i32")
    };
    for (ti, tri) in poly.polys().iter().enumerate() {
        let [p0, p1, p2] = [0, 1, 2].map(|k| pts[usize::try_from(tri[k]).expect("idx")]);
        assert!(dot(cross(sub(p1, p0), sub(p2, p0)), plane.normal()) < 0.0);
        let c = cids[ti];
        let ijk = [f64::from(c % 4), f64::from((c / 4) % 3), f64::from(c / 12)];
        for a in 0..3 {
            let ctr = (p0[a] + p1[a] + p2[a]) / 3.0;
            let lo = origin[a] + ijk[a] * spacing[a];
            assert!(ctr >= lo - PLANE_TOL && ctr <= lo + spacing[a] + PLANE_TOL);
        }
    }
}

#[test]
fn image_3d_shared_grid_planes_negative_spacing_offsets_nan_and_empty_schema() {
    let img = grid_image([4, 3, 3], [1.0, 2.0, 0.0], [0.5, -1.0, 1.0]);
    let pos = Plane::from_origin_normal([1.5, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("p");
    let neg = Plane::from_origin_normal([1.5, 0.0, 0.0], [-1.0, 0.0, 0.0]).expect("n");
    let out_pos = Slice::plane(pos).execute(&img).expect("sp");
    let out_neg = Slice::plane(neg).execute(&img).expect("sn");
    let DataArray::I32(cp) = out_pos.cell_data().get("cid").expect("cid").data() else {
        panic!("i32")
    };
    let DataArray::I32(cn) = out_neg.cell_data().get("cid").expect("cid").data() else {
        panic!("i32")
    };
    assert_eq!(cp.as_ref(), &[0, 0, 3, 3, 6, 6, 9, 9]);
    assert_eq!(cn.as_ref(), &[1, 1, 4, 4, 7, 7, 10, 10]);

    let multi = Slice::offsets(pos, [0.0, 0.5]).expect("m").execute(&img).expect("r");
    assert_eq!((multi.n_points(), multi.n_cells()), (18, 16));
    let tri8 = multi.polys().cell(8).expect("t8");
    assert!(tri8.iter().all(|&id| (9..18).contains(&id)));

    let nan_img = ImageData::new([3, 3, 3], [f64::NAN, 0.0, 0.0], [1.0; 3]).expect("nan");
    assert_eq!(Slice::plane(pos).execute(&nan_img).expect("ok").n_cells(), 0);
    for empty_dims in [[0, 3, 2], [3, 0, 2], [3, 2, 0]] {
        let emp = grid_image(empty_dims, [0.0; 3], [1.0; 3]);
        let res = Slice::plane(pos).execute(&emp).expect("ok");
        assert_eq!((res.n_points(), res.n_cells()), (0, 0));
        assert!(res.point_data().active(Attribute::Scalars).is_some());
        assert!(res.cell_data().active(Attribute::Scalars).is_some());
    }
}

#[test]
fn image_2d_1d_and_0d_slices_produce_lines_and_verts() {
    for (dims, orig, norm) in [
        ([4, 3, 1], [1.75, 0.0, 0.0], [1.0, 0.0, 0.0]),
        ([4, 1, 3], [0.0, 0.0, 1.25], [0.0, 0.0, 1.0]),
        ([1, 4, 3], [0.0, 0.25, 0.0], [0.0, 1.0, 0.0]),
    ] {
        let img = grid_image(dims, [1.0, -1.0, 0.0], [0.5, 1.0, 1.0]);
        let plane = Plane::from_origin_normal(orig, norm).expect("p");
        let poly = Slice::plane(plane).execute(&img).expect("r");
        assert!(poly.verts().is_empty() && !poly.lines().is_empty() && poly.polys().is_empty());
        assert!(points_f64(&poly).into_iter().all(|p| plane.signed_distance(p).abs() < PLANE_TOL));
    }
    for (dims, orig, norm) in [
        ([4, 1, 1], [1.75, 0.0, 0.0], [1.0, 0.0, 0.0]),
        ([1, 4, 1], [0.0, 0.5, 0.0], [0.0, 1.0, 0.0]),
        ([1, 1, 4], [0.0, 0.0, 1.5], [0.0, 0.0, 1.0]),
    ] {
        let img = grid_image(dims, [1.0, -1.0, 0.0], [0.5, 1.0, 1.0]);
        let plane = Plane::from_origin_normal(orig, norm).expect("p");
        let poly = Slice::plane(plane).execute(&img).expect("r");
        assert_eq!((poly.verts().len(), poly.lines().len(), poly.polys().len()), (1, 0, 0));
    }
    let pt_img = grid_image([1, 1, 1], [2.0, -3.0, 4.0], [1.0; 3]);
    let hit = Plane::from_origin_normal([2.0, -3.0, 4.0], [1.0, 2.0, 3.0]).expect("h");
    assert_eq!(Slice::plane(hit).execute(&pt_img).expect("h").verts().len(), 1);
    assert_eq!(Slice::offsets(hit, [1.0]).expect("m").execute(&pt_img).expect("m").n_cells(), 0);
}

#[test]
fn image_2d_large_grid_crosses_chunk_boundary_deterministically() {
    let img = grid_image([20, 20, 1], [0.0; 3], [1.0; 3]);
    let plane = Plane::from_origin_normal([0.0, 9.5, 0.0], [0.0, 1.0, 0.0]).expect("p");
    let poly = Slice::offsets(plane, [0.0, 5.0]).expect("o").execute(&img).expect("r");
    assert_eq!((poly.n_points(), poly.lines().len()), (40, 38));
    let DataArray::I32(cids) = poly.cell_data().get("cid").expect("cid").data() else {
        panic!("i32")
    };
    let expected: Vec<i32> = (9 * 19..9 * 19 + 19).chain(14 * 19..14 * 19 + 19).collect();
    assert_eq!(cids.as_ref(), expected.as_slice());
}

fn check_ug_cell_cut(
    cell_type: CellType,
    coords: &[[f64; 3]],
    conn: &[i64],
    plane: Plane,
    expected: (usize, usize, usize),
) {
    let flat: Vec<f64> = coords.iter().flat_map(|p| *p).collect();
    let pts = Points::new(DataArray::F64(Arc::from(flat))).expect("pts");
    let off = Arc::from([0_i64, i64::try_from(conn.len()).expect("len")]);
    let cells = CellArray::new(off, Arc::from(conn)).expect("cells");
    let ug = UnstructuredGrid::new(pts, cells, Arc::from([cell_type])).expect("ug");
    let out = Slice::plane(plane).execute(&ug).expect("slice");
    assert_eq!((out.verts().len(), out.lines().len(), out.polys().len()), expected);
    let out_pts = points_f64(&out);
    for &p in &out_pts {
        assert!(plane.signed_distance(p).abs() < PLANE_TOL);
    }
    for tri in out.polys().iter() {
        let [p0, p1, p2] = [0, 1, 2].map(|k| out_pts[usize::try_from(tri[k]).expect("idx")]);
        assert!(dot(cross(sub(p1, p0), sub(p2, p0)), plane.normal()) < 0.0);
    }
}

const HEX_PTS: [[f64; 3]; 8] = [
    [0.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
    [1.0, 1.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
    [1.0, 0.0, 1.0],
    [1.0, 1.0, 1.0],
    [0.0, 1.0, 1.0],
];

const VOX_PTS: [[f64; 3]; 8] = [
    [0.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [1.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
    [1.0, 0.0, 1.0],
    [0.0, 1.0, 1.0],
    [1.0, 1.0, 1.0],
];

const PYR_PTS: [[f64; 3]; 5] =
    [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0], [0.5, 0.5, 1.0]];

#[test]
fn unstructured_3d_cell_types_and_pyramid_apex() {
    let px = Plane::from_origin_normal([0.4, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("px");
    let tet = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let wed = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [0.0, 1.0, 1.0],
    ];
    check_ug_cell_cut(CellType::Tetra, &tet, &[0, 1, 2, 3], px, (0, 0, 1));
    check_ug_cell_cut(CellType::Wedge, &wed, &[0, 1, 2, 3, 4, 5], px, (0, 0, 2));
    check_ug_cell_cut(CellType::Hexahedron, &HEX_PTS, &[0, 1, 2, 3, 4, 5, 6, 7], px, (0, 0, 2));
    check_ug_cell_cut(CellType::Voxel, &VOX_PTS, &[0, 1, 2, 3, 4, 5, 6, 7], px, (0, 0, 2));
    let pyr_apex_17 = Plane::from_origin_normal([0.5, 0.5, 1.0], [-1.0, -1.0, 0.5]).expect("pa");
    check_ug_cell_cut(CellType::Pyramid, &PYR_PTS, &[0, 1, 2, 3, 4], pyr_apex_17, (0, 0, 1));
    let pyr_apex_22 = Plane::from_origin_normal([0.5, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("pb");
    check_ug_cell_cut(CellType::Pyramid, &PYR_PTS, &[0, 1, 2, 3, 4], pyr_apex_22, (0, 0, 1));
}

#[test]
fn unstructured_shared_hex_face_emits_single_side() {
    let extra = [[2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [2.0, 0.0, 1.0], [2.0, 1.0, 1.0]];
    let coords: Vec<f64> = HEX_PTS.into_iter().chain(extra).flatten().collect();
    let cells = CellArray::new(
        Arc::from([0, 8, 16]),
        Arc::from([0, 1, 2, 3, 4, 5, 6, 7, 1, 8, 9, 2, 5, 10, 11, 6]),
    )
    .expect("c");
    let mut cd = Attributes::new();
    cd.push(Array::new("cid", 1, DataArray::I32(Arc::from([10, 20]))).expect("c"));
    let ug = UnstructuredGrid::new(
        Points::new(DataArray::F64(Arc::from(coords))).expect("p"),
        cells,
        Arc::from([CellType::Hexahedron; 2]),
    )
    .expect("ug")
    .with_cell_data(cd)
    .expect("cd");
    let mid_p = Plane::from_origin_normal([1.0, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("mp");
    let mid_n = Plane::from_origin_normal([1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]).expect("mn");
    assert!(
        matches!(Slice::plane(mid_p).execute(&ug).expect("sp").cell_data().get("cid").expect("c").data(), DataArray::I32(v) if v.as_ref() == [10, 10])
    );
    assert!(
        matches!(Slice::plane(mid_n).execute(&ug).expect("sn").cell_data().get("cid").expect("c").data(), DataArray::I32(v) if v.as_ref() == [20, 20])
    );
}

#[test]
fn unstructured_0d_1d_and_2d_cells() {
    let px = Plane::from_origin_normal([0.4, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("px");
    let sq = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
    let pix = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]];
    let strip = [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]];
    check_ug_cell_cut(CellType::Vertex, &[[0.4, 1.0, 2.0]], &[0], px, (1, 0, 0));
    check_ug_cell_cut(
        CellType::PolyVertex,
        &[[0.4, 0.0, 0.0], [0.8, 0.0, 0.0]],
        &[0, 1],
        px,
        (1, 0, 0),
    );
    check_ug_cell_cut(CellType::Line, &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]], &[0, 1], px, (1, 0, 0));
    check_ug_cell_cut(
        CellType::PolyLine,
        &[[0.0, 0.0, 0.0], [0.6, 0.0, 0.0], [0.2, 1.0, 0.0]],
        &[0, 1, 2],
        px,
        (2, 0, 0),
    );
    check_ug_cell_cut(
        CellType::Triangle,
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        &[0, 1, 2],
        px,
        (0, 1, 0),
    );
    check_ug_cell_cut(
        CellType::Triangle,
        &[[0.0, 0.0, 0.0], [0.4, 0.0, 0.0], [0.0, 1.0, 0.0]],
        &[0, 1, 2],
        px,
        (0, 0, 0),
    );
    check_ug_cell_cut(CellType::Quad, &sq, &[0, 1, 2, 3], px, (0, 1, 0));
    check_ug_cell_cut(CellType::Pixel, &pix, &[0, 1, 2, 3], px, (0, 1, 0));
    check_ug_cell_cut(CellType::TriangleStrip, &strip, &[0, 1, 2, 3], px, (0, 2, 0));
    check_ug_cell_cut(
        CellType::Polygon,
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        &[0, 1],
        px,
        (0, 0, 0),
    );
}

#[test]
fn oblique_concave_polygon_emits_disjoint_segments() {
    let p_st = |s: f64, t: f64| [s + 2.0 * t, 2.0 * s - t, s];
    let u_coords = [
        p_st(0.0, 0.0),
        p_st(3.0, 0.0),
        p_st(3.0, 1.0),
        p_st(2.0, 1.0),
        p_st(2.0, 0.2),
        p_st(1.0, 0.2),
        p_st(1.0, 1.0),
        p_st(0.0, 1.0),
    ];
    let u_flat: Vec<f64> = u_coords.into_iter().flatten().collect();
    let ug = UnstructuredGrid::new(
        Points::new(DataArray::F64(Arc::from(u_flat))).expect("p"),
        CellArray::new(Arc::from([0, 8]), Arc::from([0, 1, 2, 3, 4, 5, 6, 7])).expect("c"),
        Arc::from([CellType::Polygon]),
    )
    .expect("ug");
    let ob_plane = Plane::from_origin_normal(p_st(0.0, 0.5), [2.0, -1.0, 0.0]).expect("op");
    let out = Slice::plane(ob_plane).execute(&ug).expect("slice");
    assert_eq!(out.lines().len(), 2);
    let out_pts = points_f64(&out);
    let mut xs: Vec<f64> = out
        .lines()
        .iter()
        .map(|seg| {
            0.5 * (out_pts[usize::try_from(seg[0]).expect("0")][0]
                + out_pts[usize::try_from(seg[1]).expect("1")][0])
        })
        .collect();
    xs.sort_by(f64::total_cmp);
    assert!((xs[0] - 1.5).abs() < FLOAT_TOL && (xs[1] - 3.5).abs() < FLOAT_TOL, "midpoints={xs:?}");
}

fn check_concave_axis(pts: [[f32; 3]; 8], orig: [f64; 3], norm_v: [f64; 3], axis: usize) {
    let flat: Vec<f32> = pts.into_iter().flatten().collect();
    let ug = UnstructuredGrid::new(
        Points::new(DataArray::F32(Arc::from(flat))).expect("p"),
        CellArray::new(Arc::from([0, 8]), Arc::from([0, 1, 2, 3, 4, 5, 6, 7])).expect("c"),
        Arc::from([CellType::Polygon]),
    )
    .expect("ug");
    let out =
        Slice::plane(Plane::from_origin_normal(orig, norm_v).expect("pl")).execute(&ug).expect("s");
    assert_eq!(out.lines().len(), 2);
    let op = points_f32_as_f64(&out);
    let mut mids: Vec<f64> = out
        .lines()
        .iter()
        .map(|l| {
            0.5 * (op[usize::try_from(l[0]).expect("0")][axis]
                + op[usize::try_from(l[1]).expect("1")][axis])
        })
        .collect();
    mids.sort_by(f64::total_cmp);
    assert!((mids[0] - 0.5).abs() < FLOAT_TOL && (mids[1] - 2.5).abs() < FLOAT_TOL);
}

#[test]
fn concave_polygons_along_all_axes_f32_emit_disjoint_segments() {
    let u_x = [
        [0.0, 10.0, 10.0],
        [3.0, 10.0, 10.0],
        [3.0, 11.0, 10.0],
        [2.0, 11.0, 10.0],
        [2.0, 10.2, 10.0],
        [1.0, 10.2, 10.0],
        [1.0, 11.0, 10.0],
        [0.0, 11.0, 10.0],
    ];
    let u_y = [
        [10.0, 0.0, 10.0],
        [10.0, 3.0, 10.0],
        [11.0, 3.0, 10.0],
        [11.0, 2.0, 10.0],
        [10.2, 2.0, 10.0],
        [10.2, 1.0, 10.0],
        [11.0, 1.0, 10.0],
        [11.0, 0.0, 10.0],
    ];
    let u_z = [
        [10.0, 10.0, 0.0],
        [10.0, 10.0, 3.0],
        [10.0, 11.0, 3.0],
        [10.0, 11.0, 2.0],
        [10.0, 10.2, 2.0],
        [10.0, 10.2, 1.0],
        [10.0, 11.0, 1.0],
        [10.0, 11.0, 0.0],
    ];
    check_concave_axis(u_x, [0.0, 10.5, 10.0], [0.0, 1.0, 0.0], 0);
    check_concave_axis(u_y, [10.5, 0.0, 10.0], [1.0, 0.0, 0.0], 1);
    check_concave_axis(u_z, [10.0, 10.5, 0.0], [0.0, 1.0, 0.0], 2);
}

#[test]
fn non_monotonic_concave_polygon_sorts_crossings() {
    let g_shape = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 2.0, 0.0],
        [2.0, 2.0, 0.0],
        [2.0, 1.0, 0.0],
        [3.0, 1.0, 0.0],
        [3.0, 3.0, 0.0],
        [0.0, 3.0, 0.0],
    ];
    check_concave_axis(g_shape, [0.0, 1.5, 0.0], [0.0, 1.0, 0.0], 0);
}

#[test]
fn f64_slanted_concave_polygon_sorts_narrow_y_span() {
    let pts = [
        [10.55, 10.18, 10.0],
        [10.70, 10.14, 10.0],
        [10.30, 10.02, 10.0],
        [10.20, 10.00, 10.0],
        [11.40, 10.00, 10.0],
        [11.40, 10.24, 10.0],
        [10.40, 10.24, 10.0],
        [10.05, 10.18, 10.0],
    ];
    let flat: Vec<f64> = pts.into_iter().flatten().collect();
    let ug = UnstructuredGrid::new(
        Points::new(DataArray::F64(Arc::from(flat))).expect("p"),
        CellArray::new(Arc::from([0, 8]), Arc::from([0, 1, 2, 3, 4, 5, 6, 7])).expect("c"),
        Arc::from([CellType::Polygon]),
    )
    .expect("ug");
    let out =
        Slice::plane(Plane::from_origin_normal([10.5, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("p"))
            .execute(&ug)
            .expect("s");
    assert_eq!(out.lines().len(), 2);
    let op = points_f64(&out);
    let mut mids: Vec<f64> = out
        .lines()
        .iter()
        .map(|l| {
            0.5 * (op[usize::try_from(l[0]).expect("0")][1]
                + op[usize::try_from(l[1]).expect("1")][1])
        })
        .collect();
    mids.sort_by(f64::total_cmp);
    assert!(
        (mids[0] - 10.04).abs() < PLANE_TOL && (mids[1] - 10.21).abs() < PLANE_TOL,
        "mids={mids:?}"
    );
}

#[test]
fn single_pair_degenerate_corners_and_exact_corner_position_on_image_and_voxel() {
    let img = grid_image([2, 2, 2], [1.5, -2.0, 0.5], [2.0, 3.0, 4.0]);
    let mut vcoords = Vec::with_capacity(24);
    for c in 0..8 {
        vcoords.extend_from_slice(&[
            1.5 + f64::from(c & 1) * 2.0,
            -2.0 + f64::from((c >> 1) & 1) * 3.0,
            0.5 + f64::from((c >> 2) & 1) * 4.0,
        ]);
    }
    let ug = UnstructuredGrid::new(
        Points::new(DataArray::F64(Arc::from(vcoords))).expect("p"),
        CellArray::new(Arc::from([0, 8]), Arc::from([0, 1, 2, 3, 4, 5, 6, 7])).expect("c"),
        Arc::from([CellType::Voxel]),
    )
    .expect("u");
    let planes = [
        Plane::from_origin_normal([1.5, -2.0, 0.5], [-6.0, 2.0, -3.0]).expect("05"),
        Plane::from_origin_normal([1.5, -2.0, 0.5], [3.0, -6.0, -3.0]).expect("03"),
        Plane::from_origin_normal([3.5, -2.0, 0.5], [3.0, 4.0, 4.0]).expect("fe"),
    ];
    for pl in planes {
        let oi = Slice::plane(pl).execute(&img).expect("i");
        let ou = Slice::plane(pl).execute(&ug).expect("u");
        assert_eq!((oi.n_points(), oi.n_cells(), ou.n_points(), ou.n_cells()), (3, 1, 3, 1));
    }
    let out = Slice::plane(planes[2]).execute(&img).expect("fe");
    assert!(points_f64(&out).iter().any(|p| (p[0] - 3.5).abs() < PLANE_TOL
        && (p[1] + 2.0).abs() < PLANE_TOL
        && (p[2] - 0.5).abs() < PLANE_TOL));
}

fn push_all_pd_types(pd: &mut Attributes, big: i64) {
    let pair_f32 = |a: f32, b: f32| DataArray::F32(Arc::from([a, b, b, b]));
    let pair_i64 = |a: i64, b: i64| DataArray::I64(Arc::from([a, b, b, b]));
    let specs: [(&str, DataArray); 10] = [
        ("a_f32", pair_f32(2.0, 5.0)),
        ("a_f64", DataArray::F64(Arc::from([2.0, 5.0, 5.0, 5.0]))),
        ("a_i8", DataArray::I8(Arc::from([2, 5, -2, 5]))),
        ("a_i16", DataArray::I16(Arc::from([2, 5, -2, 5]))),
        ("a_i32", DataArray::I32(Arc::from([-2, -5, 2, 5]))),
        ("a_i64", pair_i64(0, big)),
        ("a_u8", DataArray::U8(Arc::from([2, 5, 5, 5]))),
        ("a_u16", DataArray::U16(Arc::from([2, 5, 5, 5]))),
        ("a_u32", DataArray::U32(Arc::from([2, 5, 5, 5]))),
        ("a_u64", DataArray::U64(Arc::from([2, 5, 5, 5]))),
    ];
    for (name, arr) in specs {
        pd.push(Array::new(name, 1, arr).expect("arr"));
    }
    let vec3: Vec<i32> = vec![0, 0, 0, 10, 20, 30, 0, 0, 0, 0, 0, 0];
    let vi = pd.push(Array::new("vec3", 3, DataArray::I32(Arc::from(vec3))).expect("v3"));
    let ti =
        pd.push(Array::new("ten", 9, DataArray::F32(Arc::from(vec![1.0_f32; 36]))).expect("t"));
    let si = pd.push(
        Array::new("aux", 1, DataArray::F64(Arc::from([1.0, f64::NAN, 1.0, 1.0]))).expect("aux"),
    );
    pd.set_active(Attribute::Scalars, si).expect("s");
    pd.set_active(Attribute::Vectors, vi).expect("v");
    pd.set_active(Attribute::Normals, vi).expect("n");
    pd.set_active(Attribute::TCoords, vi).expect("t");
    pd.set_active(Attribute::Tensors, ti).expect("m");
}

#[test]
fn unstructured_precision_f32_attributes_and_vtk_cell_ordering() {
    let big = (1_i64 << 53) + 1;
    let pts = Points::new(DataArray::F32(Arc::from([
        0.0_f32, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0,
    ])))
    .expect("pts");
    let cells =
        CellArray::new(Arc::from([0, 4, 7, 8]), Arc::from([0, 1, 2, 3, 0, 1, 2, 1])).expect("c");
    let mut pd = Attributes::new();
    push_all_pd_types(&mut pd, big);
    let mut cd = Attributes::new();
    cd.push(Array::new("cid", 1, DataArray::I32(Arc::from([100, 200, 300]))).expect("cid"));
    let mut fd = Attributes::new();
    fd.push(Array::new("fld", 1, DataArray::I32(Arc::from([9]))).expect("f"));
    let ug = UnstructuredGrid::new(
        pts,
        cells,
        Arc::from([CellType::Tetra, CellType::Triangle, CellType::Vertex]),
    )
    .expect("ug")
    .with_point_data(pd)
    .expect("pd")
    .with_cell_data(cd)
    .expect("cd")
    .with_field_data(fd);
    let plane = Plane::from_origin_normal([0.25, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("p");
    let out = Slice::offsets(plane, [0.0, -0.125, 0.25]).expect("s").execute(&ug).expect("r");
    assert!(matches!(out.points().data(), DataArray::F32(_)));
    let _f32_pts = points_f32_as_f64(&out);
    assert_eq!((out.verts().len(), out.lines().len(), out.polys().len()), (1, 2, 2));
    let DataArray::I32(cids) = out.cell_data().get("cid").expect("cid").data() else {
        panic!("i32")
    };
    assert_eq!(cids.as_ref(), &[300, 200, 200, 100, 100]);
    let DataArray::F32(af) = out.point_data().get("a_f32").expect("f32").data() else {
        panic!("f32")
    };
    assert!(af.iter().any(|&v| (f64::from(v) - 3.5).abs() < FLOAT_TOL));
    let DataArray::I64(b) = out.point_data().get("a_i64").expect("i64").data() else {
        panic!("i64")
    };
    assert!(b.contains(&big));
    let DataArray::I32(v3) = out.point_data().get("vec3").expect("vec3").data() else {
        panic!("v3")
    };
    assert!(v3.as_chunks::<3>().0.contains(&[10, 20, 30]));
    assert!(out.point_data().active(Attribute::Tensors).is_some());
    assert_eq!(out.field_data(), ug.field_data());
}

#[test]
fn unstructured_non_finite_coordinates_skipped() {
    let coords = [
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
        0.0,
        0.0,
        1.0,
        f64::NAN,
        0.0,
        1.0,
        f64::INFINITY,
        0.0,
        1.0,
    ];
    let cells =
        CellArray::new(Arc::from([0, 4, 8, 12]), Arc::from([0, 1, 2, 4, 0, 1, 2, 5, 0, 1, 2, 3]))
            .expect("c");
    let ug = UnstructuredGrid::new(
        Points::new(DataArray::F64(Arc::from(coords))).expect("p"),
        cells,
        Arc::from([CellType::Tetra; 3]),
    )
    .expect("ug");
    let plane = Plane::from_origin_normal([0.5, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("p");
    let out = Slice::plane(plane).execute(&ug).expect("r");
    assert_eq!((out.n_points(), out.n_cells()), (3, 1));
    assert!(points_f64(&out).into_iter().flatten().all(f64::is_finite));
}

#[test]
fn polydata_slice_cuts_contour_sphere_and_mixed_cells_preserving_precision() {
    let img = ImageData::new([10, 10, 10], [-2.0; 3], [4.0 / 9.0; 3]).expect("i");
    let mut vals = Vec::with_capacity(1000);
    for k in 0..10 {
        for j in 0..10 {
            for i in 0..10 {
                let p = [
                    -2.0 + f64::from(i) * (4.0 / 9.0),
                    -2.0 + f64::from(j) * (4.0 / 9.0),
                    -2.0 + f64::from(k) * (4.0 / 9.0),
                ];
                vals.push(norm(p) - 1.3);
            }
        }
    }
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("s", 1, DataArray::F64(Arc::from(vals))).expect("s"));
    pd.set_active(Attribute::Scalars, si).expect("active");
    let sphere = Contour::value(ScalarSource::Active(Association::Point), 0.0)
        .expect("c")
        .execute(&img.with_point_data(pd).expect("pd"))
        .expect("iso");
    let plane = Plane::from_origin_normal([0.0, 0.0, 0.0], [1.0, 2.0, 3.0]).expect("p");
    let cut = Slice::plane(plane).execute(&sphere).expect("cut");
    assert!(cut.verts().is_empty() && !cut.lines().is_empty() && cut.polys().is_empty());
    let mut deg: BTreeMap<i64, usize> = BTreeMap::new();
    for seg in cut.lines().iter() {
        *deg.entry(seg[0]).or_default() += 1;
        *deg.entry(seg[1]).or_default() += 1;
    }
    assert!(deg.values().all(|&d| d == 2), "non-closed loop degrees: {deg:?}");

    let fpts = Points::new(DataArray::F32(Arc::from([
        0.5_f32, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0,
    ])))
    .expect("p");
    let mixed = PolyData::new(
        fpts,
        CellArray::new(Arc::from([0, 1]), Arc::from([0])).expect("v"),
        CellArray::new(Arc::from([0, 2]), Arc::from([1, 2])).expect("l"),
        CellArray::new(Arc::from([0, 3]), Arc::from([1, 2, 3])).expect("p"),
        CellArray::new(Arc::from([0, 4]), Arc::from([1, 3, 2, 4])).expect("s"),
    )
    .expect("poly");
    let out =
        Slice::plane(Plane::from_origin_normal([0.5, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("px"))
            .execute(&mixed)
            .expect("r");
    assert!(matches!(out.points().data(), DataArray::F32(_)));
    assert_eq!((out.verts().len(), out.lines().len(), out.polys().len()), (2, 3, 0));
}

#[test]
fn thread_count_does_not_change_slice_output() {
    let img = grid_image([8, 7, 6], [-1.0, 0.5, -2.0], [0.5, 0.6, 0.7]);
    let ug_pts: Vec<f64> = (0..64)
        .flat_map(|i| [f64::from(i % 4), f64::from((i / 4) % 4), f64::from(i / 16)])
        .collect();
    let mut off = vec![0_i64];
    let mut conn = Vec::new();
    let mut types = Vec::new();
    for k in 0..3_i64 {
        for j in 0..3_i64 {
            for i in 0..3_i64 {
                let b = i + 4 * (j + 4 * k);
                conn.extend_from_slice(&[b, b + 1, b + 4, b + 5, b + 16, b + 17, b + 20, b + 21]);
                off.push(i64::try_from(conn.len()).expect("len"));
                types.push(CellType::Voxel);
            }
        }
    }
    let ug = UnstructuredGrid::new(
        Points::new(DataArray::F64(Arc::from(ug_pts))).expect("p"),
        CellArray::new(Arc::from(off), Arc::from(conn)).expect("c"),
        Arc::from(types),
    )
    .expect("ug");
    let plane = Plane::from_origin_normal([0.5, 1.5, 0.5], [1.0, 2.0, 3.0]).expect("p");
    let slice = Slice::offsets(plane, [-0.5, 0.5]).expect("s");
    let sphere = Contour::value(ScalarSource::Active(Association::Point), 0.0)
        .expect("c")
        .execute(&img)
        .expect("iso");
    let p1 = ThreadPoolBuilder::new().num_threads(1).build().expect("p1");
    let p4 = ThreadPoolBuilder::new().num_threads(4).build().expect("p4");
    let r1 = p1.install(|| {
        (
            slice.execute(&img).expect("i1"),
            slice.execute(&ug).expect("u1"),
            slice.execute(&sphere).expect("p1"),
        )
    });
    let r4 = p4.install(|| {
        (
            slice.execute(&img).expect("i4"),
            slice.execute(&ug).expect("u4"),
            slice.execute(&sphere).expect("p4"),
        )
    });
    assert_eq!(r1, r4);
}
