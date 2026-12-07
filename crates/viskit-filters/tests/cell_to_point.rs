//! Integration, determinism and VTK oracle tests for `CellDataToPointData` (ADR-0043).

use std::process::Command;
use std::sync::Arc;

use rayon::ThreadPoolBuilder;
use viskit_core::{
    Array, Attribute, Attributes, CellArray, CellType, DataArray, ImageData, Points, PolyData,
    UnstructuredGrid,
};
use viskit_filters::{CellDataToPointData, Filter};

const VALUE_TOL: f64 = 1e-6;

fn make_points_f64(coords: &[[f64; 3]]) -> Points {
    let flat: Vec<f64> = coords.iter().flat_map(|c| *c).collect();
    Points::new(DataArray::F64(Arc::from(flat))).expect("points")
}

fn two_triangle_ug_with_isolated_point() -> UnstructuredGrid {
    let coords = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
        [5.0, 5.0, 5.0], // isolated point 4
    ];
    let cells = CellArray::new(Arc::from([0, 3, 6]), Arc::from([0, 1, 2, 1, 3, 2])).expect("cells");
    let types = Arc::from([CellType::Triangle, CellType::Triangle]);

    let mut cell_data = Attributes::new();
    let ci =
        cell_data.push(Array::new("int_s", 1, DataArray::I32(Arc::from([1, 2]))).expect("int_s"));
    cell_data.set_active(Attribute::Scalars, ci).expect("active");
    cell_data.push(Array::new("same", 1, DataArray::F64(Arc::from([10.0, 20.0]))).expect("same"));

    let mut point_data = Attributes::new();
    point_data.push(
        Array::new("same", 1, DataArray::F64(Arc::from([100.0, 101.0, 102.0, 103.0, 104.0])))
            .expect("same"),
    );

    UnstructuredGrid::new(make_points_f64(&coords), cells, types)
        .expect("grid")
        .with_point_data(point_data)
        .expect("point data")
        .with_cell_data(cell_data)
        .expect("cell data")
}

#[test]
fn unstructured_averages_incident_cells_overwrites_collision_and_zeroes_isolated() {
    let grid = two_triangle_ug_with_isolated_point();
    let out = CellDataToPointData::new().execute(&grid).expect("c2p");
    assert!(out.cell_data().arrays().is_empty());
    assert_eq!(out.point_data().active(Attribute::Scalars).expect("active").name(), "int_s");

    let DataArray::F32(int_s) = out.point_data().get("int_s").expect("int_s").data() else {
        panic!("expected f32 for converted i32");
    };
    assert_eq!(int_s.as_ref(), &[1.0_f32, 1.5, 1.5, 2.0, 0.0]);

    let DataArray::F64(same) = out.point_data().get("same").expect("same").data() else {
        panic!("expected f64");
    };
    assert_eq!(same.as_ref(), &[10.0, 15.0, 15.0, 20.0, 0.0]);

    let kept = CellDataToPointData::new().pass_cell_data(true).execute(&grid).expect("pass");
    assert_eq!(kept.cell_data().arrays().len(), 2);
}

#[test]
fn image_data_averages_2x2x1_cells_onto_3x3x1_points() {
    let mut cell_data = Attributes::new();
    let ci = cell_data.push(
        Array::new("val", 1, DataArray::F64(Arc::from([10.0, 20.0, 30.0, 40.0]))).expect("val"),
    );
    cell_data.set_active(Attribute::Scalars, ci).expect("active");
    let img = ImageData::new([3, 3, 1], [0.0, 0.0, 0.0], [1.0, 1.0, 1.0])
        .expect("img")
        .with_cell_data(cell_data)
        .expect("cell data");

    let out = CellDataToPointData::new().execute(&img).expect("c2p");
    let DataArray::F64(vals) = out.point_data().get("val").expect("val").data() else {
        panic!("expected f64");
    };
    // Corners: 10, 20, 30, 40; edges: 15, 20, 30, 35; center: 25
    let expected = [10.0, 15.0, 20.0, 20.0, 25.0, 30.0, 30.0, 35.0, 40.0];
    assert_eq!(vals.as_ref(), &expected);
}

#[test]
fn image_data_3d_asymmetric_multicomponent_f64_and_all_integer_types() {
    // 5 x 4 x 3 points => 4 x 3 x 2 = 24 cells (all cell dims >= 2 and distinct).
    let dims = [5, 4, 3];
    let n_cells = 24;
    let mut cell_data = Attributes::new();
    let f64_vec: Vec<f64> =
        (0..n_cells).flat_map(|c| [f64::from(c) + 1.0, (f64::from(c) + 1.0) * 10.0]).collect();
    cell_data.push(Array::new("f64v", 2, DataArray::F64(Arc::from(f64_vec))).expect("f64v"));
    cell_data.push(
        Array::new("i8v", 1, DataArray::I8(Arc::from((1..=24).collect::<Vec<i8>>()))).expect("i8v"),
    );
    cell_data.push(
        Array::new("i16v", 1, DataArray::I16(Arc::from((1..=24).collect::<Vec<i16>>())))
            .expect("i16v"),
    );
    cell_data.push(
        Array::new("i64v", 1, DataArray::I64(Arc::from((1..=24).collect::<Vec<i64>>())))
            .expect("i64v"),
    );
    cell_data.push(
        Array::new("u8v", 1, DataArray::U8(Arc::from((1..=24).collect::<Vec<u8>>()))).expect("u8v"),
    );
    cell_data.push(
        Array::new("u16v", 1, DataArray::U16(Arc::from((1..=24).collect::<Vec<u16>>())))
            .expect("u16v"),
    );
    cell_data.push(
        Array::new("u32v", 1, DataArray::U32(Arc::from((1..=24).collect::<Vec<u32>>())))
            .expect("u32v"),
    );
    cell_data.push(
        Array::new("u64v", 1, DataArray::U64(Arc::from((1..=24).collect::<Vec<u64>>())))
            .expect("u64v"),
    );

    let img = ImageData::new(dims, [0.0, 0.0, 0.0], [1.0, 1.0, 1.0])
        .expect("img")
        .with_cell_data(cell_data)
        .expect("cell data");
    let out = CellDataToPointData::new().execute(&img).expect("c2p");
    let DataArray::F64(v) = out.point_data().get("f64v").expect("f64v").data() else {
        panic!("expected f64");
    };
    // Interior point (i=2, j=1, k=1) => idx = 2 + 1*5 + 1*20 = 27.
    // Incident cells: ci in {1, 2}, cj in {0, 1}, ck in {0, 1} -> avg = 10.5.
    assert!((v[27 * 2] - 10.5).abs() < VALUE_TOL);
    assert!((v[27 * 2 + 1] - 105.0).abs() < VALUE_TOL);
    // Corner point (i=4, j=3, k=2) => idx = 59, incident only to cell 23 (val 24).
    assert!((v[59 * 2] - 24.0).abs() < VALUE_TOL);
    assert!((v[59 * 2 + 1] - 240.0).abs() < VALUE_TOL);
    for name in ["i8v", "i16v", "i64v", "u8v", "u16v", "u32v", "u64v"] {
        let DataArray::F32(arr) = out.point_data().get(name).expect(name).data() else {
            panic!("expected f32 for {name}");
        };
        assert!((f64::from(arr[27]) - 10.5).abs() < VALUE_TOL);
    }
}

#[test]
fn unstructured_three_cells_shared_point_and_multicomponent_f64() {
    // Point 0 shared by 3 triangles (kills cursor slot + 1 vs * 1 and F64 multi-component).
    let coords =
        [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]];
    let cells = CellArray::new(Arc::from([0, 3, 6, 9]), Arc::from([0, 1, 2, 0, 2, 3, 0, 3, 4]))
        .expect("cells");
    let types = Arc::from([CellType::Triangle; 3]);
    let mut cell_data = Attributes::new();
    cell_data.push(
        Array::new("v2", 2, DataArray::F64(Arc::from([3.0, 30.0, 6.0, 60.0, 9.0, 90.0])))
            .expect("v2"),
    );
    let grid = UnstructuredGrid::new(make_points_f64(&coords), cells, types)
        .expect("grid")
        .with_cell_data(cell_data)
        .expect("cell data");
    let out = CellDataToPointData::new().execute(&grid).expect("c2p");
    let DataArray::F64(v2) = out.point_data().get("v2").expect("v2").data() else {
        panic!("expected f64");
    };
    assert!((v2[0] - 6.0).abs() < VALUE_TOL);
    assert!((v2[1] - 60.0).abs() < VALUE_TOL);
    assert!((v2[4] - 4.5).abs() < VALUE_TOL);
    assert!((v2[5] - 45.0).abs() < VALUE_TOL);
}

#[test]
fn polydata_averages_vector_cell_array() {
    let coords = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]];
    let polys = CellArray::new(Arc::from([0, 3, 6]), Arc::from([0, 1, 2, 1, 3, 2])).expect("polys");
    let mut cell_data = Attributes::new();
    cell_data.push(
        Array::new("vec", 3, DataArray::F32(Arc::from([1.0, 2.0, 3.0, 3.0, 4.0, 5.0])))
            .expect("vec"),
    );
    let poly = PolyData::new(
        make_points_f64(&coords),
        CellArray::empty(),
        CellArray::empty(),
        polys,
        CellArray::empty(),
    )
    .expect("poly")
    .with_cell_data(cell_data)
    .expect("cell data");

    let out = CellDataToPointData::new().execute(&poly).expect("c2p");
    let DataArray::F32(v) = out.point_data().get("vec").expect("vec").data() else {
        panic!("expected f32");
    };
    assert_eq!(v.as_ref(), &[1.0, 2.0, 3.0, 2.0, 3.0, 4.0, 2.0, 3.0, 4.0, 3.0, 4.0, 5.0]);
}

#[test]
fn cell_to_point_is_deterministic_across_thread_counts() {
    let grid = two_triangle_ug_with_isolated_point();
    let single = ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .expect("pool")
        .install(|| CellDataToPointData::new().execute(&grid).expect("single"));
    let multi = ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .expect("pool")
        .install(|| CellDataToPointData::new().execute(&grid).expect("multi"));
    assert_eq!(single, multi);
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_matches_vtk_cell_data_to_point_data() {
    let grid = two_triangle_ug_with_isolated_point();
    let out = CellDataToPointData::new().execute(&grid).expect("c2p");
    let script = r"
import vtk
ug = vtk.vtkUnstructuredGrid()
pts = vtk.vtkPoints()
for p in [(0,0,0),(1,0,0),(0,1,0),(1,1,0),(5,5,5)]:
    pts.InsertNextPoint(p)
ug.SetPoints(pts)
ug.InsertNextCell(vtk.VTK_TRIANGLE, 3, [0,1,2])
ug.InsertNextCell(vtk.VTK_TRIANGLE, 3, [1,3,2])
a = vtk.vtkIntArray(); a.SetName('int_s'); a.InsertNextValue(1); a.InsertNextValue(2)
ug.GetCellData().AddArray(a)
c2p = vtk.vtkCellDataToPointData(); c2p.SetInputData(ug); c2p.Update()
o = c2p.GetOutput().GetPointData().GetArray('int_s')
print(' '.join(str(o.GetValue(i)) for i in range(o.GetNumberOfTuples())))
";
    let py = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/vtk-venv/bin/python");
    let res = Command::new(py).args(["-I", "-c", script]).output().expect("run vtk python");
    assert!(res.status.success(), "vtk failed: {}", String::from_utf8_lossy(&res.stderr));
    let stdout = String::from_utf8(res.stdout).expect("utf8");
    let vtk_vals: Vec<f64> = stdout.split_whitespace().map(|s| s.parse().expect("f64")).collect();
    let DataArray::F32(got) = out.point_data().get("int_s").expect("int_s").data() else {
        panic!("expected f32");
    };
    assert_eq!(got.len(), vtk_vals.len());
    for (g, v) in got.iter().zip(vtk_vals) {
        assert!((f64::from(*g) - v).abs() < VALUE_TOL);
    }
}
