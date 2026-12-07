//! Integration, determinism and VTK oracle tests for `ExtractSurface` (ADR-0043).

use std::process::Command;
use std::sync::Arc;

use rayon::ThreadPoolBuilder;
use viskit_core::{
    Array, Attribute, Attributes, CellArray, CellType, DataArray, ImageData, Points, PolyData,
    UnstructuredGrid,
};
use viskit_filters::{ExtractSurface, Filter};

fn make_points_f64(coords: &[[f64; 3]]) -> Points {
    let flat: Vec<f64> = coords.iter().flat_map(|c| *c).collect();
    Points::new(DataArray::F64(Arc::from(flat))).expect("points")
}

fn hex_corners(i0: i64) -> [i64; 8] {
    let idx = |i: i64, j: i64, k: i64| i + 3 * j + 6 * k;
    [
        idx(i0, 0, 0),
        idx(i0 + 1, 0, 0),
        idx(i0 + 1, 1, 0),
        idx(i0, 1, 0),
        idx(i0, 0, 1),
        idx(i0 + 1, 0, 1),
        idx(i0 + 1, 1, 1),
        idx(i0, 1, 1),
    ]
}

fn two_hex_grid() -> UnstructuredGrid {
    let mut coords = Vec::with_capacity(12);
    for k in 0..2 {
        for j in 0..2 {
            for i in 0..3 {
                coords.push([f64::from(i), f64::from(j), f64::from(k)]);
            }
        }
    }
    let mut conn = Vec::with_capacity(16);
    conn.extend_from_slice(&hex_corners(0));
    conn.extend_from_slice(&hex_corners(1));
    let cells = CellArray::new(Arc::from([0, 8, 16]), Arc::from(conn)).expect("cells");
    let types = Arc::from([CellType::Hexahedron, CellType::Hexahedron]);

    let mut cell_data = Attributes::new();
    let ci = cell_data
        .push(Array::new("cid", 1, DataArray::I32(Arc::from([10, 20]))).expect("cell array"));
    cell_data.set_active(Attribute::Scalars, ci).expect("active cell scalars");

    let mut point_data = Attributes::new();
    let pids: Vec<f64> = (0..12).map(|i| f64::from(i) * 0.5).collect();
    let pi = point_data
        .push(Array::new("pval", 1, DataArray::F64(Arc::from(pids))).expect("point array"));
    point_data.set_active(Attribute::Scalars, pi).expect("active point scalars");

    let mut field_data = Attributes::new();
    field_data.push(Array::new("meta", 1, DataArray::I32(Arc::from([7]))).expect("field"));

    UnstructuredGrid::new(make_points_f64(&coords), cells, types)
        .expect("grid")
        .with_point_data(point_data)
        .expect("point data")
        .with_cell_data(cell_data)
        .expect("cell data")
        .with_field_data(field_data)
}

fn poly_face_outward_ok(poly: &PolyData, center: [f64; 3]) -> bool {
    let DataArray::F64(pts) = poly.points().data() else {
        return false;
    };
    let pt = |id: i64| -> [f64; 3] {
        let i = usize::try_from(id).expect("id") * 3;
        [pts[i], pts[i + 1], pts[i + 2]]
    };
    for cell in poly.polys().iter() {
        let p0 = pt(cell[0]);
        let p1 = pt(cell[1]);
        let p2 = pt(cell[2]);
        let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
        let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
        let n = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        let r = [p0[0] - center[0], p0[1] - center[1], p0[2] - center[2]];
        if n[0] * r[0] + n[1] * r[1] + n[2] * r[2] <= 0.0 {
            return false;
        }
    }
    true
}

#[test]
fn two_hex_cancels_interior_face_and_preserves_attributes() {
    let grid = two_hex_grid();
    let surf = ExtractSurface::new().execute(&grid).expect("surface");
    // Two adjacent hexahedra: 6 + 6 - 2 shared = 10 exterior quads, all 12 points kept.
    assert_eq!(surf.n_points(), 12);
    assert_eq!(surf.polys().len(), 10);
    assert!(surf.verts().is_empty());
    assert!(surf.lines().is_empty());
    assert!(surf.strips().is_empty());
    assert!(poly_face_outward_ok(&surf, [1.0, 0.5, 0.5]));
    assert!(surf.point_data().active(Attribute::Scalars).is_some());
    assert!(surf.cell_data().active(Attribute::Scalars).is_some());
    assert_eq!(surf.field_data().arrays().len(), 1);
    let DataArray::I32(cids) = surf.cell_data().get("cid").expect("cid").data() else {
        panic!("expected i32");
    };
    assert_eq!(cids.iter().filter(|&&v| v == 10).count(), 5);
    assert_eq!(cids.iter().filter(|&&v| v == 20).count(), 5);
}

struct CellCase {
    ctype: CellType,
    coords: &'static [[f64; 3]],
    expected_faces: usize,
    center: [f64; 3],
}

const CELL_CASES: &[CellCase] = &[
    CellCase {
        ctype: CellType::Tetra,
        coords: &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        expected_faces: 4,
        center: [0.25, 0.25, 0.25],
    },
    CellCase {
        ctype: CellType::Voxel,
        coords: &[
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [0.0, 1.0, 1.0],
            [1.0, 1.0, 1.0],
        ],
        expected_faces: 6,
        center: [0.5, 0.5, 0.5],
    },
    CellCase {
        ctype: CellType::Wedge,
        coords: &[
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 1.0, 1.0],
            [1.0, 0.0, 1.0],
        ],
        expected_faces: 5,
        center: [0.25, 0.25, 0.5],
    },
    CellCase {
        ctype: CellType::Pyramid,
        coords: &[
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.5, 0.5, 1.0],
        ],
        expected_faces: 5,
        center: [0.5, 0.5, 0.2],
    },
];

#[test]
fn all_five_3d_cell_types_emit_outward_faces() {
    for case in CELL_CASES {
        let conn: Vec<i64> = (0..case.coords.len()).map(|i| i64::try_from(i).expect("i")).collect();
        let cells = CellArray::new(
            Arc::from([0, i64::try_from(case.coords.len()).expect("n")]),
            Arc::from(conn),
        )
        .expect("cells");
        let grid =
            UnstructuredGrid::new(make_points_f64(case.coords), cells, Arc::from([case.ctype]))
                .expect("grid");
        let surf = ExtractSurface::new().execute(&grid).expect("surface");
        assert_eq!(surf.polys().len(), case.expected_faces, "face count for {:?}", case.ctype);
        assert!(poly_face_outward_ok(&surf, case.center), "outward normals for {:?}", case.ctype);
    }
}

#[test]
fn image_data_3d_2d_and_1d_surface() {
    let img3 = ImageData::new([3, 3, 3], [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]).expect("img3");
    let s3 = ExtractSurface::new().execute(&img3).expect("s3");
    // 2x2x2 cells -> 6 * 4 = 24 exterior quads, 27 - 1 interior point = 26 points.
    assert_eq!(s3.polys().len(), 24);
    assert_eq!(s3.n_points(), 26);
    assert!(poly_face_outward_ok(&s3, [1.0, 1.0, 1.0]));

    let img2 = ImageData::new([3, 3, 1], [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]).expect("img2");
    let s2 = ExtractSurface::new().execute(&img2).expect("s2");
    assert_eq!(s2.polys().len(), 4);
    assert_eq!(s2.n_points(), 9);

    let img1 = ImageData::new([3, 1, 1], [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]).expect("img1");
    let s1 = ExtractSurface::new().execute(&img1).expect("s1");
    assert_eq!(s1.n_cells(), 0);
    assert_eq!(s1.n_points(), 0);
}

#[test]
fn unstructured_passes_2d_1d_0d_cells_and_reorders_pixel() {
    let coords =
        [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0], [2.0, 0.0, 0.0]];
    let cells =
        CellArray::new(Arc::from([0, 1, 3, 7, 11]), Arc::from([0, 0, 1, 0, 1, 2, 3, 0, 1, 2, 4]))
            .expect("cells");
    let types =
        Arc::from([CellType::Vertex, CellType::Line, CellType::Pixel, CellType::TriangleStrip]);
    let grid = UnstructuredGrid::new(make_points_f64(&coords), cells, types).expect("grid");
    let surf = ExtractSurface::new().execute(&grid).expect("surf");
    assert_eq!(surf.verts().len(), 1);
    assert_eq!(surf.lines().len(), 1);
    assert_eq!(surf.polys().len(), 1);
    assert_eq!(surf.strips().len(), 1);
    // Pixel [0, 1, 2, 3] reordered to Quad [0, 1, 3, 2].
    assert_eq!(surf.polys().cell(0), Some(&[0, 1, 3, 2][..]));
}

#[test]
fn image_data_asymmetric_3d_and_all_three_2d_planes_preserve_cell_data() {
    // 5 x 4 x 3 points => 4 x 3 x 2 = 24 cells; exterior quads = 2*(12 + 6 + 8) = 52.
    let mut cd = Attributes::new();
    cd.push(
        Array::new("cid", 1, DataArray::I32(Arc::from((1..=24).collect::<Vec<i32>>())))
            .expect("cid"),
    );
    let img = ImageData::new([5, 4, 3], [1.0, 2.0, 3.0], [0.5, 1.0, 2.0])
        .expect("img")
        .with_cell_data(cd)
        .expect("cd");
    let surf = ExtractSurface::new().execute(&img).expect("surf");
    assert_eq!(surf.polys().len(), 52);
    assert!(poly_face_outward_ok(&surf, [2.0, 3.5, 5.0]));
    let DataArray::I32(cids) = surf.cell_data().get("cid").expect("cid").data() else {
        panic!("expected i32");
    };
    assert_eq!(cids.len(), 52);
    // Every cell in 4x3x2 is on at least one boundary; corner cell 1 appears on 3 faces.
    assert_eq!(cids.iter().filter(|&&v| v == 1).count(), 3);
    assert_eq!(cids.iter().filter(|&&v| v == 24).count(), 3);

    // All three 2D orientations with distinct axis sizes (4x3x1, 4x1x3, 1x4x3 => 6 quads each).
    for dims in [[4, 3, 1], [4, 1, 3], [1, 4, 3]] {
        let mut cd2 = Attributes::new();
        cd2.push(Array::new("cid", 1, DataArray::I32(Arc::from([1, 2, 3, 4, 5, 6]))).expect("c"));
        let img2 = ImageData::new(dims, [0.0, 0.0, 0.0], [1.0, 1.0, 1.0])
            .expect("img2")
            .with_cell_data(cd2)
            .expect("cd2");
        let s2 = ExtractSurface::new().execute(&img2).expect("s2");
        assert_eq!(s2.polys().len(), 6);
        assert_eq!(s2.n_points(), 12);
        let DataArray::I32(c2) = s2.cell_data().get("cid").expect("cid").data() else {
            panic!("expected i32");
        };
        assert_eq!(c2.as_ref(), &[1, 2, 3, 4, 5, 6]);
    }

    // Empty ImageData (zero dimension) produces empty PolyData.
    let empty = ImageData::new([0, 3, 3], [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]).expect("empty");
    let se = ExtractSurface::new().execute(&empty).expect("se");
    assert_eq!(se.n_cells(), 0);
}

#[test]
fn extract_surface_is_deterministic_across_thread_counts() {
    let grid = two_hex_grid();
    let single = ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .expect("pool")
        .install(|| ExtractSurface::new().execute(&grid).expect("single"));
    let multi = ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .expect("pool")
        .install(|| ExtractSurface::new().execute(&grid).expect("multi"));
    assert_eq!(single, multi);
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_matches_vtk_dataset_surface_filter() {
    let grid = two_hex_grid();
    let surf = ExtractSurface::new().execute(&grid).expect("surface");
    let script = r"
import vtk
u = vtk.vtkUnstructuredGrid()
p = vtk.vtkPoints()
for k in range(2):
    for j in range(2):
        for i in range(3):
            p.InsertNextPoint(i, j, k)
u.SetPoints(p)
idx = lambda i, j, k: i + 3*j + 6*k
u.InsertNextCell(vtk.VTK_HEXAHEDRON, 8, [idx(0,0,0),idx(1,0,0),idx(1,1,0),idx(0,1,0),idx(0,0,1),idx(1,0,1),idx(1,1,1),idx(0,1,1)])
u.InsertNextCell(vtk.VTK_HEXAHEDRON, 8, [idx(1,0,0),idx(2,0,0),idx(2,1,0),idx(1,1,0),idx(1,0,1),idx(2,0,1),idx(2,1,1),idx(1,1,1)])
sf = vtk.vtkDataSetSurfaceFilter()
sf.SetInputData(u)
sf.Update()
o = sf.GetOutput()
print(o.GetNumberOfPoints(), o.GetNumberOfPolys())
";
    let py = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/vtk-venv/bin/python");
    let out = Command::new(py).args(["-I", "-c", script]).output().expect("run vtk python");
    assert!(out.status.success(), "vtk failed: {}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8(out.stdout).expect("utf8");
    let nums: Vec<usize> = stdout.split_whitespace().map(|s| s.parse().expect("usize")).collect();
    assert_eq!(surf.n_points(), nums[0]);
    assert_eq!(surf.polys().len(), nums[1]);
}
