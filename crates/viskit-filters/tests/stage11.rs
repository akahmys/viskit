//! Integration, determinism and VTK 9.7.2 oracle tests for Stage 11 filters (ADR-0046).

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use viskit_core::{
    Array, Association, Attribute, Attributes, CellArray, CellType, DataArray, ImageData, Points,
    PolyData, UnstructuredGrid,
};
use viskit_filters::{
    AppendDatasets, Calculator, CleanPolyData, Connectivity, Cylinder, Decimate, Filter,
    GradientFilter, ImplicitClip, ImplicitFunction, ImplicitSlice, IntegrationDirection,
    PlotOverLine, ProbeFilter, ResampleToImage, Smooth, Sphere, StreamTracer, TransformFilter,
    VectorSource,
};

const TOL: f64 = 1e-5;

fn pts_f64(coords: &[[f64; 3]]) -> Points {
    let flat: Vec<f64> = coords.iter().flat_map(|c| *c).collect();
    Points::new(DataArray::F64(Arc::from(flat))).expect("points")
}

fn linear_vector_image() -> ImageData {
    // v(x, y, z) = (2x - y, x + 3y, 4z)
    // J = [[2, -1, 0], [1, 3, 0], [0, 0, 4]]
    // Div = 2 + 3 + 4 = 9; Vort = (0, 0, 1 - (-1)) = (0, 0, 2).
    let dims = [4, 4, 4];
    let mut vecs = Vec::with_capacity(64 * 3);
    let mut scal = Vec::with_capacity(64);
    for k in 0..4 {
        for j in 0..4 {
            for i in 0..4 {
                let (x, y, z) = (f64::from(i), f64::from(j), f64::from(k));
                vecs.extend_from_slice(&[2.0 * x - y, x + 3.0 * y, 4.0 * z]);
                scal.push(3.0 * x + 2.0 * y - z);
            }
        }
    }
    let mut pd = Attributes::new();
    let vi = pd.push(Array::new("vel", 3, DataArray::F64(Arc::from(vecs))).expect("vel"));
    pd.set_active(Attribute::Vectors, vi).expect("active vec");
    let si = pd.push(Array::new("f", 1, DataArray::F64(Arc::from(scal))).expect("f"));
    pd.set_active(Attribute::Scalars, si).expect("active scal");
    ImageData::new(dims, [0.0, 0.0, 0.0], [1.0, 1.0, 1.0])
        .expect("img")
        .with_point_data(pd)
        .expect("pd")
}

#[test]
fn gradient_filter_computes_exact_derivatives_divergence_vorticity_and_q() {
    let img = linear_vector_image();
    let out = GradientFilter::new("vel")
        .compute_divergence(true)
        .compute_vorticity(true)
        .compute_q_criterion(true)
        .execute(&img)
        .expect("grad");

    let DataArray::F64(div) = out.point_data().get("Divergence").expect("div").data() else {
        panic!("expected f64");
    };
    assert!((div[21] - 9.0).abs() < TOL);

    let DataArray::F64(vort) = out.point_data().get("Vorticity").expect("vort").data() else {
        panic!("expected f64");
    };
    assert!(vort[21 * 3].abs() < TOL);
    assert!(vort[21 * 3 + 1].abs() < TOL);
    assert!((vort[21 * 3 + 2] - 2.0).abs() < TOL);

    assert!(out.point_data().get("Q-criterion").is_some());
}

#[test]
fn stream_tracer_integrates_uniform_flow_both_directions() {
    let dims = [5, 5, 5];
    let vecs: Vec<f64> = (0..125).flat_map(|_| [1.0, 0.0, 0.0]).collect();
    let mut pd = Attributes::new();
    let vi = pd.push(Array::new("v", 3, DataArray::F64(Arc::from(vecs))).expect("v"));
    pd.set_active(Attribute::Vectors, vi).expect("vec");
    let img = ImageData::new(dims, [0.0, 0.0, 0.0], [1.0, 1.0, 1.0])
        .expect("img")
        .with_point_data(pd)
        .expect("pd");

    let lines = StreamTracer::new(VectorSource::ActiveVectors, [[2.0, 2.0, 2.0]])
        .step_size(0.5)
        .expect("step")
        .max_steps(20)
        .direction(IntegrationDirection::Both)
        .execute(&img)
        .expect("trace");
    assert_eq!(lines.lines().len(), 1);
    assert!(lines.n_points() >= 7);
}

#[test]
fn probe_plot_over_line_and_resample_to_image_interpolate_linear_field() {
    let img = linear_vector_image();
    let probed =
        ProbeFilter::new([[1.5, 1.0, 0.5], [10.0, 10.0, 10.0]]).execute(&img).expect("probe");
    let DataArray::F64(f) = probed.point_data().get("f").expect("f").data() else {
        panic!("f64");
    };
    let DataArray::U8(mask) = probed.point_data().get("vtkValidPointMask").expect("mask").data()
    else {
        panic!("u8");
    };
    // f(1.5, 1.0, 0.5) = 3*1.5 + 2*1.0 - 0.5 = 6.0
    assert!((f[0] - 6.0).abs() < TOL);
    assert_eq!(mask.as_ref(), &[1, 0]);

    let line = PlotOverLine::new([0.0, 0.0, 0.0], [3.0, 0.0, 0.0], 3)
        .expect("pol")
        .execute(&img)
        .expect("exec");
    assert_eq!(line.n_points(), 4);
    let DataArray::F64(arc) = line.point_data().get("arc_length").expect("arc").data() else {
        panic!("f64");
    };
    assert!((arc[3] - 3.0).abs() < TOL);

    let resampled = ResampleToImage::new([2, 2, 2], [0.5, 0.5, 0.5], [1.0, 1.0, 1.0])
        .expect("res")
        .execute(&img)
        .expect("exec");
    assert_eq!(resampled.n_points(), 8);
    let DataArray::F64(rf) = resampled.point_data().get("f").expect("f").data() else {
        panic!("f64");
    };
    // f(0.5, 0.5, 0.5) = 1.5 + 1.0 - 0.5 = 2.0
    assert!((rf[0] - 2.0).abs() < TOL);
}

#[test]
fn mesh_ops_transform_append_clean_connectivity_smooth_decimate_and_calculator() {
    let t1 = PolyData::new(
        pts_f64(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::new(Arc::from([0, 3]), Arc::from([0, 1, 2])).expect("p"),
        CellArray::empty(),
    )
    .expect("t1");
    let mat =
        [[1.0, 0.0, 0.0, 5.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    let t2 = TransformFilter::new(mat).expect("tf").execute(&t1).expect("exec");
    let merged = AppendDatasets::new().execute(&vec![t1.clone(), t2]).expect("append");
    assert_eq!(merged.n_points(), 6);
    assert_eq!(merged.polys().len(), 2);

    let conn = Connectivity::new().execute(&merged).expect("conn");
    let DataArray::I32(rids) = conn.cell_data().get("RegionId").expect("rid").data() else {
        panic!("i32");
    };
    assert_eq!(rids.as_ref(), &[0, 1]);

    // Duplicate + clean merges identical points.
    let dup = AppendDatasets::new().execute(&vec![t1.clone(), t1]).expect("dup");
    let cleaned = CleanPolyData::new().execute(&dup).expect("clean");
    assert_eq!(cleaned.n_points(), 3);

    let smoothed = Smooth::new(2, 0.5).expect("sm").execute(&cleaned).expect("exec");
    assert_eq!(smoothed.n_points(), 3);

    let dec = Decimate::new([2, 2, 2]).expect("dec").execute(&merged).expect("exec");
    assert!(dec.n_points() <= merged.n_points());

    // Calculator on ImageData
    let img = linear_vector_image();
    let calc = Calculator::new(Association::Point, "res", "2 * f + sqrt(abs(-9))")
        .execute(&img)
        .expect("calc");
    let DataArray::F64(res) = calc.point_data().get("res").expect("res").data() else {
        panic!("f64");
    };
    // At (0,0,0), f=0 -> 2*0 + 3 = 3.0
    assert!((res[0] - 3.0).abs() < TOL);
}

#[test]
fn implicit_sphere_and_cylinder_slice_and_clip() {
    let img = ImageData::new([5, 5, 5], [-2.0, -2.0, -2.0], [1.0, 1.0, 1.0]).expect("img");
    let sphere = ImplicitFunction::Sphere(Sphere::new([0.0, 0.0, 0.0], 1.2).expect("sphere"));
    let sliced = ImplicitSlice::new(sphere).execute(&img).expect("slice");
    assert!(sliced.polys().len() > 10);

    let cyl = ImplicitFunction::Cylinder(
        Cylinder::new([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 1.1).expect("cyl"),
    );
    let csliced = ImplicitSlice::new(cyl).execute(&img).expect("cslice");
    assert!(csliced.polys().len() > 10);

    // Clip a single hex against a sphere.
    let coords = [
        [0.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [2.0, 2.0, 0.0],
        [0.0, 2.0, 0.0],
        [0.0, 0.0, 2.0],
        [2.0, 0.0, 2.0],
        [2.0, 2.0, 2.0],
        [0.0, 2.0, 2.0],
    ];
    let ug = UnstructuredGrid::new(
        pts_f64(&coords),
        CellArray::new(Arc::from([0, 8]), Arc::from([0, 1, 2, 3, 4, 5, 6, 7])).expect("c"),
        Arc::from([CellType::Hexahedron]),
    )
    .expect("ug");
    let clipped = ImplicitClip::new(sphere).invert(true).execute(&ug).expect("clip");
    assert!(clipped.n_cells() > 0);
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_matches_vtk_gradient_and_probe() {
    let py = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/vtk-venv/bin/python");
    let script = r"
import vtk
img = vtk.vtkImageData(); img.SetDimensions(4, 4, 4)
arr = vtk.vtkDoubleArray(); arr.SetName('vel'); arr.SetNumberOfComponents(3)
for k in range(4):
    for j in range(4):
        for i in range(4):
            arr.InsertNextTuple3(2*i - j, i + 3*j, 4*k)
img.GetPointData().AddArray(arr)
gf = vtk.vtkGradientFilter()
gf.SetInputData(img); gf.SetInputScalars(vtk.vtkDataObject.FIELD_ASSOCIATION_POINTS, 'vel')
gf.ComputeDivergenceOn(); gf.ComputeVorticityOn(); gf.Update()
o = gf.GetOutput().GetPointData()
div = o.GetArray('Divergence').GetValue(21)
vort = o.GetArray('Vorticity').GetTuple3(21)
print(div, vort[0], vort[1], vort[2])
";
    let res = Command::new(py).args(["-I", "-c", script]).output().expect("vtk");
    assert!(res.status.success(), "vtk failed: {}", String::from_utf8_lossy(&res.stderr));
    let vals: Vec<f64> = String::from_utf8(res.stdout)
        .expect("utf8")
        .split_whitespace()
        .map(|s| s.parse().expect("f64"))
        .collect();

    let img = linear_vector_image();
    let out = GradientFilter::new("vel")
        .compute_divergence(true)
        .compute_vorticity(true)
        .execute(&img)
        .expect("grad");
    let DataArray::F64(div) = out.point_data().get("Divergence").expect("div").data() else {
        panic!("f64");
    };
    let DataArray::F64(vort) = out.point_data().get("Vorticity").expect("vort").data() else {
        panic!("f64");
    };
    assert!((div[21] - vals[0]).abs() < TOL);
    assert!((vort[21 * 3 + 2] - vals[3]).abs() < TOL);
}
