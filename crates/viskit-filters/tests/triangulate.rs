//! Integration, determinism and VTK oracle tests for `Triangulate` (ADR-0043).

use std::process::Command;
use std::sync::Arc;

use rayon::ThreadPoolBuilder;
use viskit_core::{Array, Attribute, Attributes, CellArray, DataArray, Points, PolyData};
use viskit_filters::{Filter, Triangulate};

const AREA_TOL: f64 = 1e-12;

fn make_points_f64(coords: &[[f64; 3]]) -> Points {
    let flat: Vec<f64> = coords.iter().flat_map(|c| *c).collect();
    Points::new(DataArray::F64(Arc::from(flat))).expect("points")
}

fn mixed_polydata() -> PolyData {
    // 0..4: unit quad; 4..9: concave L-shaped pentagon; 9..13: strip of 2 triangles
    let coords = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        // Concave pentagon (area = 3.0: 2x2 square minus 1x1 corner)
        [2.0, 0.0, 0.0],
        [4.0, 0.0, 0.0],
        [4.0, 1.0, 0.0],
        [3.0, 1.0, 0.0],
        [3.0, 2.0, 0.0],
        [2.0, 2.0, 0.0],
        // Strip: 4 points -> 2 triangles
        [5.0, 0.0, 0.0],
        [6.0, 0.0, 0.0],
        [5.0, 1.0, 0.0],
        [6.0, 1.0, 0.0],
    ];
    let verts = CellArray::new(Arc::from([0, 1]), Arc::from([0])).expect("verts");
    let lines = CellArray::new(Arc::from([0, 2]), Arc::from([0, 1])).expect("lines");
    let polys = CellArray::new(Arc::from([0, 4, 10]), Arc::from([0, 1, 2, 3, 4, 5, 6, 7, 8, 9]))
        .expect("polys");
    let strips = CellArray::new(Arc::from([0, 4]), Arc::from([10, 11, 12, 13])).expect("strips");

    let mut cell_data = Attributes::new();
    // Order: 1 vert, 1 line, 2 polys, 1 strip = 5 cells
    let ci = cell_data
        .push(Array::new("cid", 1, DataArray::I32(Arc::from([1, 2, 30, 40, 50]))).expect("cid"));
    cell_data.set_active(Attribute::Scalars, ci).expect("active");

    PolyData::new(make_points_f64(&coords), verts, lines, polys, strips)
        .expect("poly")
        .with_cell_data(cell_data)
        .expect("cell data")
}

fn total_poly_area_z(poly: &PolyData) -> f64 {
    let DataArray::F64(pts) = poly.points().data() else {
        panic!("expected f64");
    };
    let pt = |id: i64| -> [f64; 3] {
        let i = usize::try_from(id).expect("id") * 3;
        [pts[i], pts[i + 1], pts[i + 2]]
    };
    let mut area = 0.0;
    for tri in poly.polys().iter() {
        assert_eq!(tri.len(), 3);
        let p0 = pt(tri[0]);
        let p1 = pt(tri[1]);
        let p2 = pt(tri[2]);
        let cross_z = (p1[0] - p0[0]) * (p2[1] - p0[1]) - (p1[1] - p0[1]) * (p2[0] - p0[0]);
        assert!(cross_z > 0.0, "expected +Z winding, got {cross_z}");
        area += 0.5 * cross_z;
    }
    area
}

#[test]
fn triangulates_quad_concave_polygon_and_strip_preserving_area_and_cell_data() {
    let input = mixed_polydata();
    let out = Triangulate::new().execute(&input).expect("triangulate");
    // 1 vert, 1 line, 2 (quad) + 4 (hexagon) + 2 (strip) = 8 triangles, 0 strips.
    assert_eq!(out.verts().len(), 1);
    assert_eq!(out.lines().len(), 1);
    assert_eq!(out.polys().len(), 8);
    assert!(out.strips().is_empty());
    // Total area: 1.0 (quad) + 3.0 (L-shape) + 1.0 (strip) = 5.0
    assert!((total_poly_area_z(&out) - 5.0).abs() < AREA_TOL);
    let DataArray::I32(cids) = out.cell_data().get("cid").expect("cid").data() else {
        panic!("expected i32");
    };
    assert_eq!(cids.as_ref(), &[1, 2, 30, 30, 40, 40, 40, 40, 50, 50]);
}

#[test]
fn pass_verts_and_pass_lines_can_be_disabled() {
    let input = mixed_polydata();
    let out = Triangulate::new()
        .pass_verts(false)
        .pass_lines(false)
        .execute(&input)
        .expect("triangulate");
    assert!(out.verts().is_empty());
    assert!(out.lines().is_empty());
    assert_eq!(out.polys().len(), 8);
    let DataArray::I32(cids) = out.cell_data().get("cid").expect("cid").data() else {
        panic!("expected i32");
    };
    assert_eq!(cids.as_ref(), &[30, 30, 40, 40, 40, 40, 50, 50]);
}

#[test]
fn degenerate_cells_triangles_and_multiple_strips_with_distinct_bucket_counts() {
    // Distinct bucket counts (T15): 2 verts, 1 line, 3 polys (2-pt degen, 3-pt tri, 4-pt quad),
    // 3 strips (2-pt degen, 3-pt strip, 5-pt strip).
    let coords = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [2.0, 0.0, 0.0],
        [2.0, 1.0, 0.0],
        [3.0, 0.0, 0.0],
    ];
    let verts = CellArray::new(Arc::from([0, 1, 2]), Arc::from([0, 1])).expect("verts");
    let lines = CellArray::new(Arc::from([0, 2]), Arc::from([0, 1])).expect("lines");
    let polys = CellArray::new(Arc::from([0, 2, 5, 9]), Arc::from([0, 1, 0, 1, 2, 0, 1, 2, 3]))
        .expect("polys");
    let strips =
        CellArray::new(Arc::from([0, 2, 5, 10]), Arc::from([0, 1, 0, 1, 2, 0, 1, 3, 2, 4]))
            .expect("strips");
    let mut cell_data = Attributes::new();
    cell_data.push(
        Array::new("cid", 1, DataArray::I32(Arc::from([1, 2, 3, 10, 20, 30, 40, 50, 60])))
            .expect("cid"),
    );
    let poly = PolyData::new(make_points_f64(&coords), verts, lines, polys, strips)
        .expect("poly")
        .with_cell_data(cell_data)
        .expect("cell data");
    let out = Triangulate::new().execute(&poly).expect("tri");
    // Polys: 0 (degen) + 1 (tri) + 2 (quad) = 3; strips: 0 (degen) + 1 (3-pt) + 3 (5-pt) = 4.
    assert_eq!(out.polys().len(), 7);
    let DataArray::I32(cids) = out.cell_data().get("cid").expect("cid").data() else {
        panic!("expected i32");
    };
    assert_eq!(cids.as_ref(), &[1, 2, 3, 20, 30, 30, 50, 60, 60, 60]);
    // Verify 5-pt strip odd triangle (index 5 in output polys) uses [raw[2], raw[1], raw[3]] -> [3, 1, 2] or [raw[1], raw[2], raw[3]]:
    // For k=1: [raw[2], raw[1], raw[3]] = [3, 1, 2]? No: [raw[1], raw[0]? No, raw[k+1], raw[k], raw[k+2]] = [3, 1, 2].
    assert_eq!(out.polys().cell(5), Some(&[3, 1, 2][..]));
}

#[test]
fn triangulate_is_deterministic_across_thread_counts() {
    let input = mixed_polydata();
    let single = ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .expect("pool")
        .install(|| Triangulate::new().execute(&input).expect("single"));
    let multi = ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .expect("pool")
        .install(|| Triangulate::new().execute(&input).expect("multi"));
    assert_eq!(single, multi);
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_matches_vtk_triangle_filter() {
    let input = mixed_polydata();
    let out = Triangulate::new().execute(&input).expect("triangulate");
    let script = r"
import vtk
pd = vtk.vtkPolyData()
pts = vtk.vtkPoints()
for p in [(0,0,0),(1,0,0),(1,1,0),(0,1,0),(2,0,0),(4,0,0),(4,1,0),(3,1,0),(3,2,0),(2,2,0),(5,0,0),(6,0,0),(5,1,0),(6,1,0)]:
    pts.InsertNextPoint(p)
pd.SetPoints(pts)
v = vtk.vtkCellArray(); v.InsertNextCell(1, [0])
l = vtk.vtkCellArray(); l.InsertNextCell(2, [0,1])
p = vtk.vtkCellArray(); p.InsertNextCell(4, [0,1,2,3]); p.InsertNextCell(6, [4,5,6,7,8,9])
s = vtk.vtkCellArray(); s.InsertNextCell(4, [10,11,12,13])
pd.SetVerts(v); pd.SetLines(l); pd.SetPolys(p); pd.SetStrips(s)
tf = vtk.vtkTriangleFilter()
tf.SetInputData(pd)
tf.Update()
o = tf.GetOutput()
print(o.GetNumberOfVerts(), o.GetNumberOfLines(), o.GetNumberOfPolys(), o.GetNumberOfStrips())
";
    let py = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/vtk-venv/bin/python");
    let res = Command::new(py).args(["-I", "-c", script]).output().expect("run vtk python");
    assert!(res.status.success(), "vtk failed: {}", String::from_utf8_lossy(&res.stderr));
    let stdout = String::from_utf8(res.stdout).expect("utf8");
    let nums: Vec<usize> = stdout.split_whitespace().map(|s| s.parse().expect("usize")).collect();
    assert_eq!(out.verts().len(), nums[0]);
    assert_eq!(out.lines().len(), nums[1]);
    assert_eq!(out.polys().len(), nums[2]);
    assert_eq!(out.strips().len(), nums[3]);
}
