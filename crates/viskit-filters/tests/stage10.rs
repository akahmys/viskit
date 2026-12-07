//! Integration, determinism and VTK 9.7.2 oracle tests for Stage 10 filters (ADR-0045).

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use rayon::ThreadPoolBuilder;
use viskit_core::{
    Array, Association, Attribute, Attributes, CellArray, CellType, DataArray, ImageData, Points,
    PolyData, UnstructuredGrid,
};
use viskit_filters::{
    Contour, Error, ExtractEdges, Filter, PointDataToCellData, PolyDataNormals, ScalarSource,
    VectorSource, WarpByScalar, WarpByVector,
};

const VAL_TOL: f64 = 1e-5;

fn pts_f64(coords: &[[f64; 3]]) -> Points {
    let flat: Vec<f64> = coords.iter().flat_map(|c| *c).collect();
    Points::new(DataArray::F64(Arc::from(flat))).expect("points")
}

fn vtk_python(script: &str) -> String {
    let py = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/vtk-venv/bin/python");
    let out = Command::new(py).args(["-I", "-c", script]).output().expect("run vtk python");
    assert!(out.status.success(), "vtk failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).expect("utf8")
}

fn unit_hex_with_z_scalar() -> UnstructuredGrid {
    let coords = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
        [0.0, 1.0, 1.0],
    ];
    let cells = CellArray::new(Arc::from([0, 8]), Arc::from([0, 1, 2, 3, 4, 5, 6, 7])).expect("c");
    let mut pd = Attributes::new();
    let si = pd.push(
        Array::new("z", 1, DataArray::F64(Arc::from([0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0])))
            .expect("z"),
    );
    pd.set_active(Attribute::Scalars, si).expect("active");
    UnstructuredGrid::new(pts_f64(&coords), cells, Arc::from([CellType::Hexahedron]))
        .expect("grid")
        .with_point_data(pd)
        .expect("pd")
}

#[test]
fn contour_on_unstructured_hex_extracts_plane_at_iso_level() {
    let grid = unit_hex_with_z_scalar();
    let contour = Contour::value(ScalarSource::Active(Association::Point), 0.25).expect("contour");
    let out = contour.execute(&grid).expect("exec");
    assert_eq!(out.polys().len(), 2);
    assert_eq!(out.n_points(), 4);
    let DataArray::F64(pts) = out.points().data() else {
        panic!("expected f64");
    };
    for p in pts.as_chunks::<3>().0 {
        assert!((p[2] - 0.25).abs() < VAL_TOL);
    }
    let single = ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .expect("pool")
        .install(|| contour.execute(&grid).expect("single"));
    let multi = ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .expect("pool")
        .install(|| contour.execute(&grid).expect("multi"));
    assert_eq!(single, multi);
}

fn check_warp_errors() {
    assert!(matches!(
        WarpByVector::new(VectorSource::ActiveVectors).scale_factor(f64::NAN),
        Err(Error::NonFiniteScaleFactor(_))
    ));
    assert!(matches!(
        WarpByScalar::new(ScalarSource::Active(Association::Cell)),
        Err(Error::UnsupportedAssociation { .. })
    ));
    assert!(matches!(
        WarpByScalar::new(ScalarSource::Active(Association::Point))
            .expect("ws")
            .normal([0.0, 0.0, 0.0]),
        Err(Error::ZeroNormal)
    ));
}

#[test]
fn warp_by_vector_and_scalar_displace_poly_ug_and_image() {
    let coords = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let mut pd = Attributes::new();
    let vi = pd.push(
        Array::new(
            "v",
            3,
            DataArray::F64(Arc::from([0.0, 0.0, 1.0, 0.0, 0.0, 2.0, 0.0, 0.0, 3.0])),
        )
        .expect("v"),
    );
    pd.set_active(Attribute::Vectors, vi).expect("vec");
    let si = pd.push(Array::new("s", 1, DataArray::F64(Arc::from([1.0, 2.0, 3.0]))).expect("s"));
    pd.set_active(Attribute::Scalars, si).expect("scal");
    let polys = CellArray::new(Arc::from([0, 3]), Arc::from([0, 1, 2])).expect("polys");
    let poly = PolyData::new(
        pts_f64(&coords),
        CellArray::empty(),
        CellArray::empty(),
        polys,
        CellArray::empty(),
    )
    .expect("poly")
    .with_point_data(pd)
    .expect("pd");

    let wv = WarpByVector::new(VectorSource::ActiveVectors)
        .scale_factor(2.0)
        .expect("scale")
        .execute(&poly)
        .expect("wv");
    let DataArray::F64(wp) = wv.points().data() else { panic!("expected f64") };
    assert!((wp[2] - 2.0).abs() < VAL_TOL && (wp[5] - 4.0).abs() < VAL_TOL);
    assert!((wp[8] - 6.0).abs() < VAL_TOL);

    let ws = WarpByScalar::new(ScalarSource::Active(Association::Point))
        .expect("ws")
        .scale_factor(0.5)
        .expect("scale")
        .normal([0.0, 0.0, 2.0])
        .expect("norm")
        .execute(&poly)
        .expect("exec");
    let DataArray::F64(sp) = ws.points().data() else { panic!("expected f64") };
    assert!((sp[2] - 0.5).abs() < VAL_TOL && (sp[5] - 1.0).abs() < VAL_TOL);
    assert!((sp[8] - 1.5).abs() < VAL_TOL);
    check_warp_errors();
}

#[test]
fn warp_on_image_data_emits_warped_unstructured_grid() {
    let mut pd = Attributes::new();
    let si =
        pd.push(Array::new("h", 1, DataArray::F64(Arc::from([0.0, 1.0, 2.0, 3.0]))).expect("h"));
    pd.set_active(Attribute::Scalars, si).expect("active");
    let img = ImageData::new([2, 2, 1], [0.0, 0.0, 0.0], [1.0, 1.0, 1.0])
        .expect("img")
        .with_point_data(pd)
        .expect("pd");
    let ug = WarpByScalar::new(ScalarSource::Active(Association::Point))
        .expect("ws")
        .execute(&img)
        .expect("exec");
    assert_eq!(ug.n_cells(), 1);
    assert_eq!(ug.types()[0], CellType::Pixel);
    let DataArray::F64(pts) = ug.points().data() else {
        panic!("expected f64");
    };
    assert!((pts[11] - 3.0).abs() < VAL_TOL);
}

#[test]
fn point_data_to_cell_data_averages_image_ug_and_poly() {
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("i32s", 1, DataArray::I32(Arc::from([1, 2, 4]))).expect("i32"));
    pd.set_active(Attribute::Scalars, si).expect("active");
    pd.push(Array::new("f64s", 1, DataArray::F64(Arc::from([1.0, 2.0, 4.0]))).expect("f64"));

    let cells = CellArray::new(Arc::from([0, 3]), Arc::from([0, 1, 2])).expect("c");
    let ug = UnstructuredGrid::new(
        pts_f64(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]),
        cells,
        Arc::from([CellType::Triangle]),
    )
    .expect("ug")
    .with_point_data(pd)
    .expect("pd");

    let out = PointDataToCellData::new().execute(&ug).expect("p2c");
    assert!(out.point_data().arrays().is_empty());
    assert_eq!(out.cell_data().active(Attribute::Scalars).expect("active").name(), "i32s");
    let DataArray::F32(i32s) = out.cell_data().get("i32s").expect("i32s").data() else {
        panic!("expected f32");
    };
    assert!((f64::from(i32s[0]) - (7.0 / 3.0)).abs() < VAL_TOL);
    let DataArray::F64(f64s) = out.cell_data().get("f64s").expect("f64s").data() else {
        panic!("expected f64");
    };
    assert!((f64s[0] - (7.0 / 3.0)).abs() < VAL_TOL);

    let kept = PointDataToCellData::new().pass_point_data(true).execute(&ug).expect("kept");
    assert_eq!(kept.point_data().arrays().len(), 2);

    // ImageData 2x2x1 -> 1 cell averaging 4 corners.
    let mut ipd = Attributes::new();
    ipd.push(Array::new("s", 1, DataArray::F64(Arc::from([1.0, 2.0, 3.0, 4.0]))).expect("s"));
    let img = ImageData::new([2, 2, 1], [0.0, 0.0, 0.0], [1.0, 1.0, 1.0])
        .expect("img")
        .with_point_data(ipd)
        .expect("pd");
    let iout = PointDataToCellData::new().execute(&img).expect("iout");
    let DataArray::F64(ic) = iout.cell_data().get("s").expect("s").data() else {
        panic!("expected f64");
    };
    assert!((ic[0] - 2.5).abs() < VAL_TOL);
}

#[test]
fn polydata_normals_and_extract_edges_match_expected_geometry() {
    let coords = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 1.0]];
    let polys = CellArray::new(Arc::from([0, 3, 6]), Arc::from([0, 1, 2, 0, 3, 1])).expect("p");
    let poly = PolyData::new(
        pts_f64(&coords),
        CellArray::empty(),
        CellArray::empty(),
        polys,
        CellArray::empty(),
    )
    .expect("poly");

    let normed = PolyDataNormals::new().compute_cell_normals(true).execute(&poly).expect("norm");
    let n_arr = normed.point_data().active(Attribute::Normals).expect("active normals");
    assert_eq!(n_arr.name(), "Normals");
    let DataArray::F32(nv) = n_arr.data() else {
        panic!("expected f32 normals");
    };
    let s = std::f64::consts::FRAC_1_SQRT_2;
    assert!((f64::from(nv[1]) - s).abs() < VAL_TOL);
    assert!((f64::from(nv[2]) - s).abs() < VAL_TOL);
    assert!(normed.cell_data().active(Attribute::Normals).is_some());

    // Two triangles sharing an edge -> 5 unique edges.
    let edges = ExtractEdges::new().execute(&poly).expect("edges");
    assert_eq!(edges.n_points(), 4);
    assert_eq!(edges.lines().len(), 5);

    // Unit hex -> 12 unique edges; 2x2x2 ImageData -> 12 unique edges.
    let hex_edges = ExtractEdges::new().execute(&unit_hex_with_z_scalar()).expect("hex edges");
    assert_eq!(hex_edges.lines().len(), 12);
    let img = ImageData::new([2, 2, 2], [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]).expect("img");
    let img_edges = ExtractEdges::new().execute(&img).expect("img edges");
    assert_eq!(img_edges.lines().len(), 12);
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_matches_vtk_stage10_filters() {
    let stdout = vtk_python(
        r"
import vtk
pts = vtk.vtkPoints()
for p in [(0,0,0),(1,0,0),(0,1,0),(1,0,1)]: pts.InsertNextPoint(p)
pd = vtk.vtkPolyData(); pd.SetPoints(pts)
pl = vtk.vtkCellArray(); pl.InsertNextCell(3, [0,1,2]); pl.InsertNextCell(3, [0,3,1])
pd.SetPolys(pl)
ee = vtk.vtkExtractEdges(); ee.SetInputData(pd); ee.Update()
pn = vtk.vtkPolyDataNormals(); pn.SetInputData(pd); pn.SplittingOff(); pn.Update()
n0 = pn.GetOutput().GetPointData().GetNormals().GetTuple3(0)
print(ee.GetOutput().GetNumberOfLines(), n0[1], n0[2])
",
    );
    let parts: Vec<&str> = stdout.split_whitespace().collect();
    let vtk_edges: usize = parts[0].parse().expect("edges");
    let vtk_ny: f64 = parts[1].parse().expect("ny");
    let vtk_nz: f64 = parts[2].parse().expect("nz");

    let coords = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 1.0]];
    let polys = CellArray::new(Arc::from([0, 3, 6]), Arc::from([0, 1, 2, 0, 3, 1])).expect("p");
    let poly = PolyData::new(
        pts_f64(&coords),
        CellArray::empty(),
        CellArray::empty(),
        polys,
        CellArray::empty(),
    )
    .expect("poly");
    assert_eq!(ExtractEdges::new().execute(&poly).expect("edges").lines().len(), vtk_edges);
    let normed = PolyDataNormals::new().execute(&poly).expect("norm");
    let DataArray::F32(nv) = normed.point_data().active(Attribute::Normals).expect("n").data()
    else {
        panic!("expected f32");
    };
    assert!((f64::from(nv[1]) - vtk_ny).abs() < VAL_TOL);
    assert!((f64::from(nv[2]) - vtk_nz).abs() < VAL_TOL);
}
