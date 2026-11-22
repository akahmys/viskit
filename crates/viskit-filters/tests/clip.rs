//! Integration, reference, conformance and determinism tests for `Clip` (ADR-0032).

use std::collections::BTreeMap;
use std::sync::Arc;

use rayon::ThreadPoolBuilder;
use viskit_core::{
    Array, Association, Attribute, Attributes, CellArray, CellType, DataArray, ImageData, Points,
    PolyData, UnstructuredGrid,
};
use viskit_filters::{Clip, Contour, Error, Filter, Plane, ScalarSource};

const TOL: f64 = 1e-10;
const FLOAT_TOL: f64 = 1e-5;

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn points_as_f64(points: &Points) -> Vec<[f64; 3]> {
    match points.data() {
        DataArray::F64(flat) => flat.as_chunks::<3>().0.to_vec(),
        DataArray::F32(flat) => flat.as_chunks::<3>().0.iter().map(|&p| p.map(f64::from)).collect(),
        DataArray::I8(_)
        | DataArray::I16(_)
        | DataArray::I32(_)
        | DataArray::I64(_)
        | DataArray::U8(_)
        | DataArray::U16(_)
        | DataArray::U32(_)
        | DataArray::U64(_) => panic!("unexpected point array"),
    }
}

fn ug_points_f64(ug: &UnstructuredGrid) -> Vec<[f64; 3]> {
    points_as_f64(ug.points())
}

fn poly_points_f64(pd: &PolyData) -> Vec<[f64; 3]> {
    points_as_f64(pd.points())
}

fn tet_vol(p: &[[f64; 3]], ids: &[i64]) -> f64 {
    let [a, b, c, d] = [0, 1, 2, 3].map(|k| p[usize::try_from(ids[k]).expect("i")]);
    dot(cross(sub(b, a), sub(c, a)), sub(d, a)) / 6.0
}

fn pyr_vol(p: &[[f64; 3]], ids: &[i64]) -> f64 {
    let [a, b, c, d, ap] = [0, 1, 2, 3, 4].map(|k| p[usize::try_from(ids[k]).expect("i")]);
    let v1 = dot(cross(sub(b, a), sub(c, a)), sub(ap, a)) / 6.0;
    let v2 = dot(cross(sub(c, a), sub(d, a)), sub(ap, a)) / 6.0;
    assert!(v1 > 0.0 && v2 > 0.0, "inverted pyramid sub-tets: {v1}, {v2}");
    v1 + v2
}

fn hex_vol(p: &[[f64; 3]], ids: &[i64]) -> f64 {
    let tets = [[0, 1, 2, 5], [0, 2, 3, 7], [0, 5, 7, 4], [2, 7, 5, 6], [0, 2, 7, 5]];
    tets.iter()
        .map(|t| {
            let sub_ids = t.map(|k| ids[k]);
            tet_vol(p, &sub_ids)
        })
        .sum()
}

fn ug_total_volume(ug: &UnstructuredGrid) -> f64 {
    let pts = ug_points_f64(ug);
    let mut total = 0.0;
    for (idx, &ct) in ug.types().iter().enumerate() {
        let cell = ug.cells().cell(idx).expect("c");
        let v = match ct {
            CellType::Tetra => tet_vol(&pts, cell),
            CellType::Pyramid => pyr_vol(&pts, cell),
            CellType::Hexahedron => hex_vol(&pts, cell),
            CellType::Vertex
            | CellType::PolyVertex
            | CellType::Line
            | CellType::PolyLine
            | CellType::Triangle
            | CellType::TriangleStrip
            | CellType::Polygon
            | CellType::Pixel
            | CellType::Quad
            | CellType::Voxel
            | CellType::Wedge => panic!("unexpected 3D cell type {ct:?}"),
        };
        assert!(v > TOL, "cell {idx} ({ct:?}) non-positive volume {v}");
        total += v;
    }
    total
}

fn cell_area_2d(pts: &[[f64; 3]], cell: &[i64]) -> f64 {
    let mut area = 0.0;
    let a = pts[usize::try_from(cell[0]).expect("0")];
    for i in 1..cell.len() - 1 {
        let b = pts[usize::try_from(cell[i]).expect("b")];
        let c = pts[usize::try_from(cell[i + 1]).expect("c")];
        let cr = cross(sub(b, a), sub(c, a));
        area += 0.5 * dot(cr, cr).sqrt();
    }
    area
}

fn poly_area_2d(pts: &[[f64; 3]], pd: &PolyData) -> f64 {
    pd.polys().iter().map(|cell| cell_area_2d(pts, cell)).sum()
}

fn make_image(dims: [usize; 3], origin: [f64; 3], spacing: [f64; 3]) -> ImageData {
    let [nx, ny, nz] = dims;
    let mut vals = Vec::with_capacity(nx * ny * nz);
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let p = [
                    origin[0] + f64::from(u32::try_from(i).expect("i")) * spacing[0],
                    origin[1] + f64::from(u32::try_from(j).expect("j")) * spacing[1],
                    origin[2] + f64::from(u32::try_from(k).expect("k")) * spacing[2],
                ];
                vals.push((p[0] - 2.0).powi(2) + (p[1] - 2.0).powi(2) + (p[2] - 2.0).powi(2));
            }
        }
    }
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("r2", 1, DataArray::F64(Arc::from(vals))).expect("s"));
    pd.set_active(Attribute::Scalars, si).expect("a");
    let nc: usize =
        dims.iter().map(|&d| if d == 0 { 0 } else { d.saturating_sub(1).max(1) }).product();
    let mut cd = Attributes::new();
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
        .expect("i")
        .with_point_data(pd)
        .expect("pd")
        .with_cell_data(cd)
        .expect("cd")
}

#[test]
fn image_3d_plane_complementarity_volume_and_negative_spacing() {
    let img = make_image([4, 4, 4], [0.0; 3], [1.0; 3]);
    let pl = Plane::from_origin_normal([1.3, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("p");
    let pos = Clip::plane(pl).execute(&img).expect("pos");
    let neg = Clip::plane(pl).invert(true).execute(&img).expect("neg");
    assert!(matches!(pos.points().data(), DataArray::F64(_)));
    assert!((ug_total_volume(&pos) - 15.3).abs() < TOL);
    assert!((ug_total_volume(&neg) - 11.7).abs() < TOL);
    assert!(ug_points_f64(&pos).into_iter().all(|p| p[0] >= 1.3 - TOL));
    assert!(ug_points_f64(&neg).into_iter().all(|p| p[0] <= 1.3 + TOL));

    let img2 = make_image([3, 2, 2], [0.0; 3], [1.0; 3]);
    let bnd = Plane::from_origin_normal([1.0, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("b");
    let bp = Clip::plane(bnd).execute(&img2).expect("bp");
    let bn = Clip::plane(bnd).invert(true).execute(&img2).expect("bn");
    assert_eq!((bp.n_cells(), bn.n_cells()), (1, 1));
    assert_eq!(
        (bp.types(), bn.types()),
        (&[CellType::Hexahedron][..], &[CellType::Hexahedron][..])
    );
    assert!((ug_total_volume(&bp) - 1.0).abs() < TOL && (ug_total_volume(&bn) - 1.0).abs() < TOL);

    for (sp, orig) in [
        ([-1.0, 0.5, 0.5], [-0.7, 0.4, 0.4]),
        ([-1.0, -0.5, 0.5], [-0.7, -0.4, 0.4]),
        ([1.0, -0.5, -0.5], [0.7, -0.4, -0.4]),
        ([-1.0, -0.5, -0.5], [-0.7, -0.4, -0.4]),
    ] {
        let neg_sp = make_image([3, 3, 3], [0.0; 3], sp);
        let obl = Plane::from_origin_normal(orig, [1.0, 0.5, 0.2]).expect("o");
        let np = Clip::plane(obl).execute(&neg_sp).expect("np");
        let nn = Clip::plane(obl).invert(true).execute(&neg_sp).expect("nn");
        assert!((ug_total_volume(&np) + ug_total_volume(&nn) - 2.0).abs() < TOL);
    }
}

#[test]
fn image_scalar_sphere_and_empty_dimensions() {
    let img = make_image([5, 5, 5], [0.0; 3], [1.0; 3]);
    let out = Clip::scalar(ScalarSource::Active(Association::Point), 2.3)
        .expect("c")
        .execute(&img)
        .expect("o");
    let DataArray::F64(r2) = out.point_data().get("r2").expect("r2").data() else { panic!("f64") };
    assert!(r2.iter().all(|&v| v >= 2.3 - TOL));
    let inv = Clip::scalar(ScalarSource::Named(Association::Point, "r2".to_owned()), 2.3)
        .expect("c")
        .invert(true)
        .execute(&img)
        .expect("i");
    assert!((ug_total_volume(&out) + ug_total_volume(&inv) - 64.0).abs() < TOL);

    for dims in [[0, 3, 2], [3, 0, 2], [3, 2, 0]] {
        let emp = make_image(dims, [0.0; 3], [1.0; 3]);
        let clipped = Clip::plane(Plane::from_origin_normal([0.0; 3], [1.0, 0.0, 0.0]).expect("p"))
            .execute(&emp)
            .expect("ok");
        assert_eq!((clipped.n_points(), clipped.n_cells()), (0, 0));
        assert!(clipped.point_data().active(Attribute::Scalars).is_some());
        assert!(clipped.cell_data().active(Attribute::Scalars).is_some());
        let missing = Clip::scalar(ScalarSource::Named(Association::Point, "nope".to_owned()), 0.0)
            .expect("c")
            .execute(&emp);
        assert!(matches!(missing, Err(Error::MissingArray { .. })));
    }
}

#[test]
fn image_2d_1d_0d_and_large_chunk_boundary() {
    let grid2 = make_image([20, 20, 1], [0.0; 3], [1.0; 3]);
    let pl = Plane::from_origin_normal([0.0, 14.5, 0.0], [0.0, 1.0, 0.0]).expect("p");
    let clipped2 = Clip::plane(pl).execute(&grid2).expect("c2");
    assert_eq!(clipped2.n_cells(), 5 * 19);
    let DataArray::I32(cids) = clipped2.cell_data().get("cid").expect("cid").data() else {
        panic!("i32")
    };
    assert_eq!(cids.as_ref(), &(14 * 19..19 * 19).collect::<Vec<_>>());

    for (dims, orig, norm) in [
        ([4, 1, 1], [1.5, 0.0, 0.0], [1.0, 0.0, 0.0]),
        ([1, 4, 1], [0.0, 1.5, 0.0], [0.0, 1.0, 0.0]),
        ([1, 1, 4], [0.0, 0.0, 1.5], [0.0, 0.0, 1.0]),
    ] {
        let g1 = make_image(dims, [0.0; 3], [1.0; 3]);
        let out1 = Clip::plane(Plane::from_origin_normal(orig, norm).expect("p"))
            .execute(&g1)
            .expect("1d");
        assert!(out1.types().iter().all(|&t| t == CellType::Line));
        assert_eq!(out1.n_cells(), 2);
    }

    let g0 = make_image([1, 1, 1], [0.5, 0.0, 0.0], [1.0; 3]);
    let p0 = Plane::from_origin_normal([0.5, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("p0");
    let k0 = Clip::plane(p0).execute(&g0).expect("k0");
    let d0 = Clip::plane(p0).invert(true).execute(&g0).expect("d0");
    assert_eq!((k0.types(), d0.n_cells()), (&[CellType::Vertex][..], 0));
}

#[test]
fn unstructured_lower_cells_and_polyline_split() {
    let raw: [f32; 27] = [
        0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 2.0, 0.0, 0.5, 2.0, 0.0,
        1.0, 2.0, 0.0, 2.0, 0.0, 0.0, 2.0, 1.0, 0.0,
    ];
    let conn = [5, 4, 5, 6, 0, 1, 6, 4, 6, 0, 1, 2, 0, 1, 2, 3, 0, 1, 3, 2, 0, 1, 3, 2, 7, 8];
    let off = [0, 1, 4, 6, 9, 12, 16, 20, 26];
    let types = [
        CellType::Vertex,
        CellType::PolyVertex,
        CellType::Line,
        CellType::PolyLine,
        CellType::Triangle,
        CellType::Quad,
        CellType::Pixel,
        CellType::TriangleStrip,
    ];
    let pts = Points::new(DataArray::F32(Arc::from(raw))).expect("p");
    let ca = CellArray::new(Arc::from(off), Arc::from(conn)).expect("c");
    let ug = UnstructuredGrid::new(pts, ca, Arc::from(types)).expect("ug");
    let pl = Plane::from_origin_normal([0.5, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("p");
    let out = Clip::plane(pl).execute(&ug).expect("o");
    assert!(matches!(out.points().data(), DataArray::F32(_)));
    assert_eq!(out.types().iter().filter(|&&t| t == CellType::Vertex).count(), 3);
    let out_pts = ug_points_f64(&out);
    let lines: Vec<_> = out
        .types()
        .iter()
        .enumerate()
        .filter(|&(_, &t)| t == CellType::Line)
        .map(|(i, _)| out.cells().cell(i).expect("l"))
        .collect();
    assert_eq!(lines.len(), 3);
    assert!(lines.iter().all(|l| l.len() == 2 && l[0] != l[1]));
    let a = out_pts[usize::try_from(lines[1][0]).expect("a")][0];
    let b = out_pts[usize::try_from(lines[1][1]).expect("b")][0];
    assert!((a - 1.0).abs() < FLOAT_TOL && (b - 0.5).abs() < FLOAT_TOL);
}

#[test]
fn unstructured_3d_all_types_pyramid_frustum_and_steep_hex() {
    let pts = Points::new(DataArray::F64(Arc::from([
        0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, // 0..4 base
        0.5, 0.5, 1.0, // 4 Pyramid apex
        0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 1.0, 1.0, // 5..8 extra wedge/hex
        1.0, 1.0, 1.0, // 8 hex top
    ])))
    .expect("p");
    let mut pd = Attributes::new();
    let si = pd.push(
        Array::new(
            "s",
            1,
            DataArray::F64(Arc::from([0.01, 0.01, 0.01, 0.01, -10.0, -10.0, -10.0, -10.0, -10.0])),
        )
        .expect("s"),
    );
    pd.set_active(Attribute::Scalars, si).expect("a");
    let conn = [
        0, 1, 2, 3, 4, // Pyramid (base kept, apex clipped -> frustum!)
        0, 1, 2, 3, 5, 6, 8, 7, // Hexahedron (bottom quad kept, C < 0 -> frustum!)
        0, 1, 3, 5, // Tetra
        0, 1, 3, 5, 6, 7, // Wedge
        0, 1, 3, 2, 5, 6, 7, 8, // Voxel -> Hexahedron when all kept
    ];
    let ug = UnstructuredGrid::new(
        pts,
        CellArray::new(Arc::from([0, 5, 13, 17, 23, 31]), Arc::from(conn)).expect("c"),
        Arc::from([
            CellType::Pyramid,
            CellType::Hexahedron,
            CellType::Tetra,
            CellType::Wedge,
            CellType::Voxel,
        ]),
    )
    .expect("ug")
    .with_point_data(pd)
    .expect("pd");
    let out = Clip::scalar(ScalarSource::Active(Association::Point), 0.0)
        .expect("c")
        .execute(&ug)
        .expect("o");
    assert!(out.types().contains(&CellType::Pyramid));
    assert!(out.types().contains(&CellType::Tetra));
    assert!(ug_total_volume(&out) > 0.0);

    let all_kept = Clip::scalar(ScalarSource::Active(Association::Point), -20.0)
        .expect("c")
        .execute(&ug)
        .expect("all");
    assert_eq!(all_kept.types().last(), Some(&CellType::Hexahedron));
}

fn check_quad_case(pts: &Points, s: [f64; 4], want_area: f64, want_types: &[CellType]) {
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("s", 1, DataArray::F64(Arc::from(s))).expect("s"));
    pd.set_active(Attribute::Scalars, si).expect("a");
    let ug = UnstructuredGrid::new(
        pts.clone(),
        CellArray::new(Arc::from([0, 4]), Arc::from([0, 1, 2, 3])).expect("c"),
        Arc::from([CellType::Quad]),
    )
    .expect("ug")
    .with_point_data(pd)
    .expect("pd");
    let o = Clip::scalar(ScalarSource::Active(Association::Point), 0.0)
        .expect("c")
        .execute(&ug)
        .expect("o");
    assert_eq!(o.types(), want_types);
    let p = ug_points_f64(&o);
    let DataArray::F64(vals) = o.point_data().get("s").expect("s").data() else { panic!("f64") };
    assert!(vals.iter().all(|&v| v >= -TOL));
    let area: f64 = (0..o.n_cells()).map(|i| cell_area_2d(&p, o.cells().cell(i).expect("c"))).sum();
    assert!((area - want_area).abs() < TOL);
}

#[test]
fn quad_montani_and_three_kept_variants() {
    let pts = Points::new(DataArray::F64(Arc::from([
        0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0,
    ])))
    .expect("p");
    check_quad_case(&pts, [1.0, -1.0, 1.0, -1.0], 0.25, &[CellType::Triangle, CellType::Triangle]);
    check_quad_case(&pts, [-1.0, 1.0, -1.0, 1.0], 0.25, &[CellType::Triangle, CellType::Triangle]);
    check_quad_case(&pts, [1.0, 1.0, 1.0, -1.0], 0.875, &[CellType::Quad, CellType::Triangle]);
    check_quad_case(&pts, [-1.0, 1.0, 1.0, 1.0], 0.875, &[CellType::Quad, CellType::Triangle]);
    check_quad_case(&pts, [1.0, -1.0, -1.0, -1.0], 0.125, &[CellType::Triangle]);
    check_quad_case(&pts, [1.0, 1.0, -1.0, -1.0], 0.5, &[CellType::Quad]);
}

#[test]
fn concave_polygons_all_planes_both_windings_and_invert() {
    let u2 = [
        [0.0, 0.0],
        [3.0, 0.0],
        [3.0, 1.0],
        [2.0, 1.0],
        [2.0, 0.2],
        [1.0, 0.2],
        [1.0, 1.0],
        [0.0, 1.0],
    ];
    for rev in [false, true] {
        let ordered: Vec<[f64; 2]> =
            if rev { u2.iter().rev().copied().collect() } else { u2.to_vec() };
        for perm in [0_usize, 1, 2] {
            let mut flat = Vec::new();
            for p in &ordered {
                let mut c = [0.0_f64; 3];
                c[perm] = p[0];
                c[(perm + 1) % 3] = p[1];
                flat.extend_from_slice(&c);
            }
            let pd = PolyData::new(
                Points::new(DataArray::F64(Arc::from(flat))).expect("p"),
                CellArray::empty(),
                CellArray::empty(),
                CellArray::new(Arc::from([0, 8]), Arc::from([0, 1, 2, 3, 4, 5, 6, 7])).expect("p"),
                CellArray::empty(),
            )
            .expect("pd");
            let mut orig = [0.0; 3];
            orig[(perm + 1) % 3] = 0.5;
            let mut nrm = [0.0; 3];
            nrm[(perm + 1) % 3] = 1.0;
            let pl = Plane::from_origin_normal(orig, nrm).expect("pl");
            let pos = Clip::plane(pl).execute(&pd).expect("pos");
            let neg = Clip::plane(pl).invert(true).execute(&pd).expect("neg");
            assert!((poly_area_2d(&poly_points_f64(&pos), &pos) - 1.0).abs() < TOL);
            assert!((poly_area_2d(&poly_points_f64(&neg), &neg) - 1.2).abs() < TOL);
        }
    }
}

#[test]
fn polydata_sphere_strips_on_plane_and_vtk_cell_order() {
    let img = make_image([10, 10, 10], [-2.0; 3], [4.0 / 9.0; 3]);
    let sphere = Contour::value(ScalarSource::Active(Association::Point), 1.5)
        .expect("c")
        .execute(&img)
        .expect("iso");
    let cut_pl = Plane::from_origin_normal([1.5, 1.5, 1.5], [1.0, 2.0, 3.0]).expect("pl");
    let half = Clip::plane(cut_pl).execute(&sphere).expect("h");
    assert!(half.verts().is_empty() && half.lines().is_empty() && !half.polys().is_empty());
    let mut bnd: BTreeMap<(i64, i64), usize> = BTreeMap::new();
    for tri in half.polys().iter() {
        for m in 0..3 {
            let (u, v) = (tri[m], tri[(m + 1) % 3]);
            let key = if u < v { (u, v) } else { (v, u) };
            *bnd.entry(key).or_default() += 1;
        }
    }
    assert!(bnd.values().all(|&c| c <= 2));

    let fpts = Points::new(DataArray::F32(Arc::from([
        0.5_f32, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0,
    ])))
    .expect("p");
    let mut cd = Attributes::new();
    let ci =
        cd.push(Array::new("cid", 1, DataArray::I32(Arc::from([100, 200, 300, 400]))).expect("c"));
    cd.set_active(Attribute::Scalars, ci).expect("a");
    let mixed = PolyData::new(
        fpts,
        CellArray::new(Arc::from([0, 1]), Arc::from([0])).expect("v"),
        CellArray::new(Arc::from([0, 2]), Arc::from([1, 2])).expect("l"),
        CellArray::new(Arc::from([0, 3]), Arc::from([1, 2, 3])).expect("p"),
        CellArray::new(Arc::from([0, 4]), Arc::from([1, 3, 2, 4])).expect("s"),
    )
    .expect("pd")
    .with_cell_data(cd)
    .expect("cd");
    let px = Plane::from_origin_normal([0.5, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("px");
    let out = Clip::plane(px).execute(&mixed).expect("r");
    assert!(matches!(out.points().data(), DataArray::F32(_)));
    assert!(out.strips().is_empty());
    let DataArray::I32(oc) = out.cell_data().get("cid").expect("c").data() else { panic!("i32") };
    assert_eq!(oc.as_ref(), &[100, 200, 300, 400, 400]);

    let z_pl = Plane::from_origin_normal([0.0; 3], [0.0, 0.0, 1.0]).expect("z");
    assert_eq!(Clip::plane(z_pl).invert(true).execute(&mixed).expect("inv").n_cells(), 0);
}

fn push_all_pd_types(pd: &mut Attributes, big: i64) {
    let pair_f32 = |a: f32, b: f32| DataArray::F32(Arc::from([a, b, b, b]));
    let specs: [(&str, DataArray); 10] = [
        ("a_f32", pair_f32(2.0, 5.0)),
        ("a_f64", DataArray::F64(Arc::from([2.0, 5.0, 5.0, 5.0]))),
        ("a_i8", DataArray::I8(Arc::from([2, 5, -2, 5]))),
        ("a_i16", DataArray::I16(Arc::from([2, 5, -2, 5]))),
        ("a_i32", DataArray::I32(Arc::from([-2, -5, 2, 5]))),
        ("a_i64", DataArray::I64(Arc::from([0, big, big, big]))),
        ("a_u8", DataArray::U8(Arc::from([2, 5, 5, 5]))),
        ("a_u16", DataArray::U16(Arc::from([2, 5, 5, 5]))),
        ("a_u32", DataArray::U32(Arc::from([2, 5, 5, 5]))),
        ("a_u64", DataArray::U64(Arc::from([2, 5, 5, 5]))),
    ];
    for (name, arr) in specs {
        pd.push(Array::new(name, 1, arr).expect("a"));
    }
    let vec3 = vec![0_i32, 0, 0, 10, 20, 30, 0, 0, 0, 0, 0, 0];
    let vi = pd.push(Array::new("vec3", 3, DataArray::I32(Arc::from(vec3))).expect("v"));
    let ti =
        pd.push(Array::new("ten", 9, DataArray::F32(Arc::from(vec![1.0_f32; 36]))).expect("t"));
    let si = pd
        .push(Array::new("aux", 1, DataArray::F64(Arc::from([1.0, 1.0, 1.0, 1.0]))).expect("aux"));
    pd.set_active(Attribute::Scalars, si).expect("s");
    pd.set_active(Attribute::Vectors, vi).expect("v");
    pd.set_active(Attribute::Normals, vi).expect("n");
    pd.set_active(Attribute::TCoords, vi).expect("t");
    pd.set_active(Attribute::Tensors, ti).expect("t");
}

#[test]
fn attributes_all_ten_types_roles_and_field_data() {
    let big = 9_007_199_254_740_992_i64 + 1024;
    let pts = Points::new(DataArray::F64(Arc::from([
        0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 2.0, 2.0, 0.0, 2.0, 0.0, 2.0,
    ])))
    .expect("p");
    let mut pd = Attributes::new();
    push_all_pd_types(&mut pd, big);
    let mut fd = Attributes::new();
    fd.push(Array::new("meta", 1, DataArray::I32(Arc::from([77]))).expect("m"));
    let tet = UnstructuredGrid::new(
        pts,
        CellArray::new(Arc::from([0, 4]), Arc::from([0, 1, 2, 3])).expect("c"),
        Arc::from([CellType::Tetra]),
    )
    .expect("ug")
    .with_point_data(pd)
    .expect("pd")
    .with_field_data(fd);
    let out = Clip::plane(Plane::from_origin_normal([1.0, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("p"))
        .execute(&tet)
        .expect("o");
    let DataArray::F32(f32_a) = out.point_data().get("a_f32").expect("f").data() else {
        panic!("f32")
    };
    assert!(f32_a.iter().any(|&v| (f64::from(v) - 3.5).abs() < FLOAT_TOL) && f32_a.contains(&5.0));
    let DataArray::I64(i64_a) = out.point_data().get("a_i64").expect("i").data() else {
        panic!("i64")
    };
    assert!(i64_a.contains(&(big / 2)) && i64_a.contains(&big));
    let DataArray::I8(i8_a) = out.point_data().get("a_i8").expect("i8").data() else {
        panic!("i8")
    };
    assert!(i8_a.contains(&4));
    let DataArray::U64(u64_a) = out.point_data().get("a_u64").expect("u64").data() else {
        panic!("u64")
    };
    assert!(u64_a.contains(&4) && u64_a.contains(&5));
    assert!(out.point_data().active(Attribute::Tensors).is_some());
    assert_eq!(out.field_data().len(), 1);
}

#[test]
fn non_finite_coordinates_and_scalars_are_skipped() {
    let nan_pts = Points::new(DataArray::F64(Arc::from([
        f64::NAN,
        0.0,
        0.0,
        1.0,
        0.0,
        0.0,
        1.0,
        1.0,
        0.0,
        2.0,
        0.0,
        0.0,
    ])))
    .expect("n");
    let nan_ug = UnstructuredGrid::new(
        nan_pts,
        CellArray::new(Arc::from([0, 2, 4]), Arc::from([0, 1, 2, 3])).expect("c"),
        Arc::from([CellType::Line, CellType::Line]),
    )
    .expect("ug");
    let clean =
        Clip::plane(Plane::from_origin_normal([0.5, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("p"))
            .execute(&nan_ug)
            .expect("c");
    assert_eq!(clean.n_cells(), 1);
    assert!(ug_points_f64(&clean).iter().flatten().all(|x| x.is_finite()));
}

#[test]
fn thread_count_does_not_change_clip_output() {
    let img = make_image([6, 6, 6], [0.0; 3], [1.0; 3]);
    let ug = Clip::scalar(ScalarSource::Active(Association::Point), 6.0)
        .expect("s")
        .execute(&img)
        .expect("u");
    let sphere = Contour::value(ScalarSource::Active(Association::Point), 4.0)
        .expect("c")
        .execute(&img)
        .expect("p");
    let pl = Plane::from_origin_normal([2.3, 2.5, 2.7], [1.0, 2.0, 3.0]).expect("pl");
    let cp = Clip::plane(pl);
    let cp_inv = Clip::plane(pl).invert(true);
    let cs = Clip::scalar(ScalarSource::Active(Association::Point), 3.0).expect("cs");
    let p1 = ThreadPoolBuilder::new().num_threads(1).build().expect("p1");
    let p4 = ThreadPoolBuilder::new().num_threads(4).build().expect("p4");
    let r1 = p1.install(|| {
        (
            cp.execute(&img).expect("i"),
            cp_inv.execute(&ug).expect("u"),
            cp.execute(&sphere).expect("p"),
            cs.execute(&img).expect("si"),
        )
    });
    let r4 = p4.install(|| {
        (
            cp.execute(&img).expect("i"),
            cp_inv.execute(&ug).expect("u"),
            cp.execute(&sphere).expect("p"),
            cs.execute(&img).expect("si"),
        )
    });
    assert_eq!(r1, r4);
}

#[test]
fn degenerate_collinear_polygon_and_error_variants() {
    let col_pd = PolyData::new(
        Points::new(DataArray::F64(Arc::from([
            0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 2.0, 0.0, 0.0, 3.0, 0.0, 0.0, 4.0, 0.0, 0.0,
        ])))
        .expect("p"),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::new(Arc::from([0, 5]), Arc::from([0, 1, 2, 3, 4])).expect("p"),
        CellArray::empty(),
    )
    .expect("pd");
    let out = Clip::plane(Plane::from_origin_normal([1.5, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("p"))
        .execute(&col_pd)
        .expect("ok");
    assert_eq!(out.n_cells(), 0);

    let img = make_image([2, 2, 2], [0.0; 3], [1.0; 3]);
    let mut pd3 = Attributes::new();
    let v3 = pd3.push(Array::new("v3", 3, DataArray::F64(Arc::from(vec![0.0; 24]))).expect("v"));
    pd3.set_active(Attribute::Scalars, v3).expect("s");
    let img_bad = img.clone().with_point_data(pd3).expect("pd");
    assert!(matches!(
        Clip::scalar(ScalarSource::Active(Association::Point), 0.0).expect("c").execute(&img_bad),
        Err(Error::ScalarComponents { components: 3, .. })
    ));
    let empty_img = ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3]).expect("e");
    assert!(matches!(
        Clip::scalar(ScalarSource::Active(Association::Point), 0.0).expect("c").execute(&empty_img),
        Err(Error::MissingActiveScalars(Association::Point))
    ));
}

fn oriented_tet_faces(t: &[i64]) -> [[i64; 3]; 4] {
    let rot = |mut a: i64, mut b: i64, mut c: i64| {
        if b < a && b < c {
            (a, b, c) = (b, c, a);
        } else if c < a && c < b {
            (a, b, c) = (c, a, b);
        }
        [a, b, c]
    };
    [rot(t[0], t[2], t[1]), rot(t[0], t[1], t[3]), rot(t[1], t[2], t[3]), rot(t[2], t[0], t[3])]
}

fn cell_boundary_faces(ct: CellType, c: &[i64]) -> Vec<[i64; 3]> {
    match ct {
        CellType::Tetra => oriented_tet_faces(c).to_vec(),
        CellType::Pyramid => vec![
            oriented_tet_faces(&[c[0], c[1], c[2], c[4]])[0],
            oriented_tet_faces(&[c[0], c[2], c[3], c[4]])[0],
            [c[0], c[1], c[4]],
            [c[1], c[2], c[4]],
            [c[2], c[3], c[4]],
            [c[3], c[0], c[4]],
        ],
        CellType::Vertex
        | CellType::PolyVertex
        | CellType::Line
        | CellType::PolyLine
        | CellType::Triangle
        | CellType::TriangleStrip
        | CellType::Polygon
        | CellType::Pixel
        | CellType::Quad
        | CellType::Voxel
        | CellType::Hexahedron
        | CellType::Wedge => panic!("unexpected {ct:?}"),
    }
}

fn check_closed_3d_interior(ug: &UnstructuredGrid, on_cut: impl Fn([f64; 3]) -> bool, msg: &str) {
    let mut counts: BTreeMap<[i64; 3], i32> = BTreeMap::new();
    for (idx, &ct) in ug.types().iter().enumerate() {
        for f in cell_boundary_faces(ct, ug.cells().cell(idx).expect("c")) {
            let mut key = f;
            key.sort_unstable();
            let pos = (f[0] < f[1] && f[1] < f[2])
                || (f[1] < f[2] && f[2] < f[0])
                || (f[2] < f[0] && f[0] < f[1]);
            *counts.entry(key).or_default() += if pos { 1 } else { -1 };
        }
    }
    let pts = ug_points_f64(ug);
    for (tri, net) in counts {
        let m = [0, 1, 2].map(|a| {
            (pts[usize::try_from(tri[0]).expect("0")][a]
                + pts[usize::try_from(tri[1]).expect("1")][a]
                + pts[usize::try_from(tri[2]).expect("2")][a])
                / 3.0
        });
        let inside =
            m[0] > 0.01 && m[0] < 1.99 && m[1] > 0.01 && m[1] < 0.99 && m[2] > 0.01 && m[2] < 0.99;
        if inside && !on_cut(m) {
            assert_eq!(net, 0, "{msg}: open interior face {tri:?} at {m:?}");
        }
    }
}

#[test]
fn lower_cells_invert_and_boundary_exact() {
    let pts = Points::new(DataArray::F64(Arc::from([
        -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 1.0,
        0.0, 1.0, 1.0, -1.0, 1.0, 0.0,
    ])))
    .expect("p");
    let pl = Plane::from_origin_normal([0.0; 3], [1.0, 0.0, 0.0]).expect("p");
    let pv = UnstructuredGrid::new(
        pts.clone(),
        CellArray::new(Arc::from([0, 3]), Arc::from([0, 1, 2])).expect("c"),
        Arc::from([CellType::PolyVertex]),
    )
    .expect("ug");
    let inv_pv = Clip::plane(pl).invert(true).execute(&pv).expect("inv");
    assert_eq!(inv_pv.n_cells(), 1);
    assert!((ug_points_f64(&inv_pv)[0][0] + 1.0).abs() < TOL);

    let bnd_tri_strip = PolyData::new(
        pts,
        CellArray::empty(),
        CellArray::empty(),
        CellArray::new(Arc::from([0, 3]), Arc::from([1, 2, 7])).expect("p"),
        CellArray::new(Arc::from([0, 3]), Arc::from([0, 2, 3])).expect("s"),
    )
    .expect("pd");
    let out = Clip::plane(pl).execute(&bnd_tri_strip).expect("o");
    assert_eq!(out.polys().len(), 2);
    assert!((poly_area_2d(&poly_points_f64(&out), &out) - 1.0).abs() < TOL);
}

#[test]
fn boundary_hex_is_dropped_by_default_and_kept_inverted() {
    let mut pd = Attributes::new();
    let si = pd.push(
        Array::new("s", 1, DataArray::F64(Arc::from([0.0, 0.0, 0.0, 0.0, -1.0, -1.0, -1.0, -1.0])))
            .expect("s"),
    );
    pd.set_active(Attribute::Scalars, si).expect("a");
    let hex_pts = Points::new(DataArray::F64(Arc::from([
        0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0,
        1.0, 1.0, 1.0, 0.0, 1.0, 1.0,
    ])))
    .expect("h");
    let hex_ug = UnstructuredGrid::new(
        hex_pts,
        CellArray::new(Arc::from([0, 8]), Arc::from([0, 1, 2, 3, 4, 5, 6, 7])).expect("c"),
        Arc::from([CellType::Hexahedron]),
    )
    .expect("u")
    .with_point_data(pd)
    .expect("p");
    let clip = Clip::scalar(ScalarSource::Active(Association::Point), 0.0).expect("c");
    assert_eq!(clip.execute(&hex_ug).expect("o").n_cells(), 0);
    assert!((ug_total_volume(&clip.invert(true).execute(&hex_ug).expect("o")) - 1.0).abs() < TOL);
}

#[test]
fn newell_tilted_negative_concave_polygon() {
    let u2 = [
        [-5.0, -4.0],
        [-2.0, -4.0],
        [-2.0, -3.0],
        [-3.0, -3.0],
        [-3.0, -3.8],
        [-4.0, -3.8],
        [-4.0, -3.0],
        [-5.0, -3.0],
    ];
    for rev in [false, true] {
        let ord: Vec<[f64; 2]> = if rev { u2.iter().rev().copied().collect() } else { u2.to_vec() };
        for perm in [0_usize, 1, 2] {
            let mut flat = Vec::with_capacity(24);
            for p in &ord {
                let mut c = [0.0_f64; 3];
                c[perm] = p[0];
                c[(perm + 1) % 3] = p[1];
                c[(perm + 2) % 3] = -0.4 * p[0] + 0.7 * p[1] - 1.2;
                flat.extend_from_slice(&c);
            }
            let poly = PolyData::new(
                Points::new(DataArray::F64(Arc::from(flat))).expect("p"),
                CellArray::empty(),
                CellArray::empty(),
                CellArray::new(Arc::from([0, 8]), Arc::from([0, 1, 2, 3, 4, 5, 6, 7])).expect("p"),
                CellArray::empty(),
            )
            .expect("pd");
            let mut orig = [0.0; 3];
            let mut nrm = [0.0; 3];
            orig[(perm + 1) % 3] = -3.5;
            nrm[(perm + 1) % 3] = 1.0;
            let pl = Plane::from_origin_normal(orig, nrm).expect("pl");
            let scale = (1.0 + 0.16 + 0.49_f64).sqrt();
            let pos = Clip::plane(pl).execute(&poly).expect("p");
            let neg = Clip::plane(pl).invert(true).execute(&poly).expect("n");
            assert!((poly_area_2d(&poly_points_f64(&pos), &pos) - 1.0 * scale).abs() < TOL);
            assert!((poly_area_2d(&poly_points_f64(&neg), &neg) - 1.2 * scale).abs() < TOL);
        }
    }
}

#[test]
fn exact_3d_pyramid_and_wedge_volumes() {
    let pyr_pts = Points::new(DataArray::F64(Arc::from([
        0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.5, 0.5, 1.0,
    ])))
    .expect("p");
    let mut ppd = Attributes::new();
    let psi = ppd.push(
        Array::new("s", 1, DataArray::F64(Arc::from([0.5, 0.5, 0.5, 0.5, -0.5]))).expect("s"),
    );
    ppd.set_active(Attribute::Scalars, psi).expect("a");
    let pyr = UnstructuredGrid::new(
        pyr_pts,
        CellArray::new(Arc::from([0, 5]), Arc::from([0, 1, 2, 3, 4])).expect("c"),
        Arc::from([CellType::Pyramid]),
    )
    .expect("u")
    .with_point_data(ppd)
    .expect("d");
    let pyr_clip = Clip::scalar(ScalarSource::Active(Association::Point), 0.0)
        .expect("s")
        .execute(&pyr)
        .expect("o");
    assert!((ug_total_volume(&pyr_clip) - 7.0 / 24.0).abs() < TOL);
    assert!(pyr_clip.types().contains(&CellType::Pyramid));

    let wed_pts = Points::new(DataArray::F64(Arc::from([
        0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 1.0, 1.0,
    ])))
    .expect("w");
    let wed = UnstructuredGrid::new(
        wed_pts,
        CellArray::new(Arc::from([0, 6]), Arc::from([0, 1, 2, 3, 4, 5])).expect("c"),
        Arc::from([CellType::Wedge]),
    )
    .expect("u");
    let pl = Plane::from_origin_normal([0.5, 0.0, 0.0], [-1.0, 0.0, 0.0]).expect("p");
    let w_clip = Clip::plane(pl).execute(&wed).expect("o");
    assert!((ug_total_volume(&w_clip) - 0.375).abs() < TOL);
    assert!(w_clip.types().contains(&CellType::Pyramid));
}

#[test]
fn conformal_shared_hex_faces_frustum_and_straddle() {
    let pair_pts = Points::new(DataArray::F64(Arc::from([
        0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0,
        1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 2.0, 0.0, 0.0, 2.0, 1.0, 0.0, 2.0, 0.0, 1.0, 2.0, 1.0, 1.0,
    ])))
    .expect("pts");
    let hex2 = UnstructuredGrid::new(
        pair_pts,
        CellArray::new(
            Arc::from([0, 8, 16]),
            Arc::from([0, 1, 2, 3, 4, 5, 6, 7, 1, 8, 9, 2, 5, 10, 11, 6]),
        )
        .expect("c"),
        Arc::from([CellType::Hexahedron, CellType::Hexahedron]),
    )
    .expect("u");
    let f1 = Clip::plane(Plane::from_origin_normal([0.0, 0.0, 0.3], [0.0, 0.0, -1.0]).expect("p"))
        .execute(&hex2)
        .expect("f1");
    assert!((ug_total_volume(&f1) - 0.6).abs() < TOL && f1.types().contains(&CellType::Pyramid));
    check_closed_3d_interior(&f1, |m| (m[2] - 0.3).abs() < 1e-6, "frustum interior");
}

#[test]
fn conformal_straddling_quad_matches_hex_to_tets_neighbor() {
    let pair_pts = Points::new(DataArray::F64(Arc::from([
        0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0,
        1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 2.0, 0.0, 0.0, 2.0, 1.0, 0.0, 2.0, 0.0, 1.0, 2.0, 1.0, 1.0,
    ])))
    .expect("pts");
    let s = [1.0, 1.0, 1.0, 1.0, 1.0, -1.0, 1.0, 1.0, -1.0, -1.0, -1.0, -1.0];
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("s", 1, DataArray::F64(Arc::from(s))).expect("s"));
    pd.set_active(Attribute::Scalars, si).expect("a");
    for hex0 in [[0, 1, 2, 3, 4, 5, 6, 7], [6, 5, 4, 7, 2, 1, 0, 3]] {
        let mut conn = Vec::with_capacity(16);
        conn.extend_from_slice(&hex0);
        conn.extend_from_slice(&[1, 8, 9, 2, 5, 10, 11, 6]);
        let g = UnstructuredGrid::new(
            pair_pts.clone(),
            CellArray::new(Arc::from([0, 8, 16]), Arc::from(conn)).expect("c"),
            Arc::from([CellType::Hexahedron, CellType::Hexahedron]),
        )
        .expect("u")
        .with_point_data(pd.clone())
        .expect("p");
        let out = Clip::scalar(ScalarSource::Active(Association::Point), 0.0)
            .expect("s")
            .execute(&g)
            .expect("o");
        check_closed_3d_interior(&out, |m| (m[0] - 1.0).abs() > 0.01, "straddling shared face");
    }
}

#[test]
fn skewed_concave_hexagon_area2_mul_vs_div() {
    let p = [[-0.4, 0.4], [0.0, -0.2], [0.4, 0.3], [0.2, 0.1], [-0.2, 0.7], [-0.6, 0.2]];
    let flat: Vec<f64> = p.iter().flat_map(|q| [q[0], q[1], 0.0]).collect();
    let poly = PolyData::new(
        Points::new(DataArray::F64(Arc::from(flat))).expect("p"),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::new(Arc::from([0, 6]), Arc::from([0, 1, 2, 3, 4, 5])).expect("c"),
        CellArray::empty(),
    )
    .expect("pd");
    let pos = Clip::plane(Plane::from_origin_normal([0.0, 0.2, 0.0], [0.0, 1.0, 0.0]).expect("p"))
        .execute(&poly)
        .expect("pos");
    let neg = Clip::plane(Plane::from_origin_normal([0.0, 0.2, 0.0], [0.0, 1.0, 0.0]).expect("p"))
        .invert(true)
        .execute(&poly)
        .expect("neg");
    let tot =
        poly_area_2d(&poly_points_f64(&pos), &pos) + poly_area_2d(&poly_points_f64(&neg), &neg);
    assert!((tot - 0.26).abs() < TOL);
}
