//! Oracle tier: bit-exact comparison of `Threshold` against VTK 9.7.2's `vtkThreshold`
//! via `scripts/audit/vtk_oracle.py` (TESTING.md T13, ADR-0029).

use std::collections::BTreeSet;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use viskit_core::{
    Array, Association, Attribute, Attributes, CellArray, CellType, DataArray, ImageData,
    LEAF_VALUES, Points, PolyData, SparseVolume, Tile, UnstructuredGrid,
};
use viskit_filters::{
    Clip, Contour, Filter, Glyph, Plane, PointMode, ScalarSource, ScaleMode, Slice, SparseToBlocks,
    Threshold, VectorSource,
};
use viskit_io::{WriteOptions, write_vti, write_vtm, write_vtp, write_vtu};

struct VtkCase<'a> {
    tag: &'a str,
    assoc: Association,
    array: &'a str,
    mode: &'a str,
    lo: f64,
    hi: f64,
    point_mode: PointMode,
    invert: bool,
    double_precision: bool,
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("root").to_path_buf()
}

fn oracle_lines(path: &Path) -> Vec<String> {
    let root = root();
    let read = Command::new(root.join("out/vtk-venv/bin/python"))
        .arg("-I")
        .arg(root.join("scripts/audit/vtk_oracle.py"))
        .arg(path)
        .output()
        .expect("VTK's Python, installed as TESTING.md §3 says");
    let stdout = String::from_utf8(read.stdout).expect("utf-8");
    assert!(read.status.success(), "{stdout}{}", String::from_utf8_lossy(&read.stderr));
    stdout.lines().map(str::to_owned).collect()
}

fn run_vtk_thresholds(in_path: &Path, specs: &[(&Path, &VtkCase<'_>)]) {
    let script = r#"
import sys, vtk
in_p = sys.argv[1]
r = vtk.vtkXMLImageDataReader() if in_p.endswith(".vti") else vtk.vtkXMLUnstructuredGridReader()
r.SetFileName(in_p)
r.Update()
data = r.GetOutput()
modes = {"between": vtk.vtkThreshold.THRESHOLD_BETWEEN, "below": vtk.vtkThreshold.THRESHOLD_LOWER, "above": vtk.vtkThreshold.THRESHOLD_UPPER}
for spec in sys.argv[2:]:
    out_p, assoc, name, mode, lo, hi, all_s, inv, dbl = spec.split("|")
    f = vtk.vtkThreshold()
    f.SetInputData(data)
    fa = vtk.vtkDataObject.FIELD_ASSOCIATION_POINTS if assoc == "POINTS" else vtk.vtkDataObject.FIELD_ASSOCIATION_CELLS
    f.SetInputArrayToProcess(0, 0, 0, fa, name)
    f.SetThresholdFunction(modes[mode])
    f.SetLowerThreshold(float(lo))
    f.SetUpperThreshold(float(hi))
    f.SetAllScalars(all_s == "true")
    f.SetInvert(inv == "true")
    f.SetOutputPointsPrecision(vtk.vtkAlgorithm.DOUBLE_PRECISION if dbl == "true" else vtk.vtkAlgorithm.DEFAULT_PRECISION)
    f.Update()
    w = vtk.vtkXMLUnstructuredGridWriter()
    w.SetFileName(out_p)
    w.SetInputData(f.GetOutput())
    w.Write()
"#;
    let mut args = vec![
        "-I".to_owned(),
        "-c".to_owned(),
        script.to_owned(),
        in_path.to_str().expect("utf8").to_owned(),
    ];
    for (out_path, case) in specs {
        let assoc = if matches!(case.assoc, Association::Point) { "POINTS" } else { "CELLS" };
        args.push(format!(
            "{}|{assoc}|{}|{}|{:.17e}|{:.17e}|{}|{}|{}",
            out_path.to_str().expect("utf8"),
            case.array,
            case.mode,
            case.lo,
            case.hi,
            matches!(case.point_mode, PointMode::All),
            case.invert,
            case.double_precision,
        ));
    }
    let run =
        Command::new(root().join("out/vtk-venv/bin/python")).args(&args).output().expect("run vtk");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
}

const UG_COORDS: [[i16; 3]; 23] = [
    [0, 0, 0],
    [1, 0, 0],
    [0, 1, 0],
    [0, 0, 1],
    [2, 0, 0],
    [3, 0, 0],
    [3, 1, 0],
    [2, 1, 0],
    [2, 0, 1],
    [3, 0, 1],
    [3, 1, 1],
    [2, 1, 1],
    [4, 0, 0],
    [5, 0, 0],
    [4, 1, 0],
    [6, 0, 0],
    [7, 0, 0],
    [7, 1, 0],
    [6, 1, 0],
    [8, 0, 0],
    [9, 0, 0],
    [10, 0, 0],
    [99, 99, 99],
];

const UG_POINT_SCALARS: [f64; 23] = [
    1.0,
    2.0,
    3.0,
    4.0,
    5.0,
    6.0,
    7.0,
    8.0,
    9.0,
    10.0,
    11.0,
    12.0,
    1.0,
    2.0,
    3.0,
    4.0,
    5.0,
    6.0,
    7.0,
    8.0,
    9.0,
    10.0,
    f64::NAN,
];

fn oracle_unstructured_fixture(f32_points: bool) -> UnstructuredGrid {
    let points = if f32_points {
        Points::new(DataArray::F32(Arc::from(
            UG_COORDS.iter().flatten().map(|&x| f32::from(x)).collect::<Vec<_>>(),
        )))
        .expect("f32")
    } else {
        Points::new(DataArray::F64(Arc::from(
            UG_COORDS.iter().flatten().map(|&x| f64::from(x)).collect::<Vec<_>>(),
        )))
        .expect("f64")
    };
    let cells = CellArray::new(
        Arc::from([0, 4, 12, 15, 19, 21, 22]),
        Arc::from((0..22).collect::<Vec<i64>>()),
    )
    .expect("cells");
    let types = Arc::from([
        CellType::Tetra,
        CellType::Hexahedron,
        CellType::Triangle,
        CellType::Quad,
        CellType::Line,
        CellType::Vertex,
    ]);
    let pd = build_attrs(23, "p", &UG_POINT_SCALARS);
    let cd = build_attrs(6, "c", &[1.0, 2.0, 3.0, 4.0, 5.0, f64::NAN]);
    let mut fd = Attributes::new();
    fd.push(Array::new("f", 1, DataArray::I32(Arc::from([7, 8, 9]))).expect("f"));
    UnstructuredGrid::new(points, cells, types)
        .expect("ug")
        .with_point_data(pd)
        .expect("pd")
        .with_cell_data(cd)
        .expect("cd")
        .with_field_data(fd)
}

fn build_attrs(n: usize, prefix: &str, scalars: &[f64]) -> Attributes {
    let mut attrs = Attributes::new();
    let si = attrs.push(
        Array::new(format!("{prefix}_s"), 1, DataArray::F64(Arc::from(scalars.to_vec())))
            .expect("s"),
    );
    attrs.set_active(Attribute::Scalars, si).expect("s");
    for (role, suffix, comp) in [
        (Attribute::Vectors, "v", 3),
        (Attribute::Normals, "n", 3),
        (Attribute::TCoords, "t", 2),
        (Attribute::Tensors, "m", 9),
    ] {
        let vals: Vec<f32> = (0..n * comp).map(|i| (i % 97) as f32).collect();
        let idx = attrs.push(
            Array::new(format!("{prefix}_{suffix}"), comp, DataArray::F32(Arc::from(vals)))
                .expect("arr"),
        );
        attrs.set_active(role, idx).expect("role");
    }
    attrs
}

fn build_filter(case: &VtkCase<'_>) -> Threshold {
    let source = ScalarSource::Active(case.assoc);
    let filter = match case.mode {
        "between" => Threshold::between(source, case.lo, case.hi).expect("between"),
        "below" => Threshold::below(source, case.lo).expect("below"),
        "above" => Threshold::above(source, case.lo).expect("above"),
        _ => panic!("bad mode"),
    };
    filter.point_mode(case.point_mode).invert(case.invert)
}

fn check_unstructured_batch(
    dir: &Path,
    label: &str,
    grid: &UnstructuredGrid,
    in_path: &Path,
    cases: &[VtkCase<'_>],
) {
    let paths: Vec<(PathBuf, PathBuf)> = cases
        .iter()
        .map(|c| {
            (
                dir.join(format!("{label}_{}_viskit.vtu", c.tag)),
                dir.join(format!("{label}_{}_vtk.vtu", c.tag)),
            )
        })
        .collect();
    for (case, (v_path, _)) in cases.iter().zip(&paths) {
        let viskit_out = build_filter(case).execute(grid).expect("execute");
        write_vtu(&viskit_out, &WriteOptions::default(), File::create(v_path).expect("c"))
            .expect("w");
    }
    let specs: Vec<(&Path, &VtkCase<'_>)> =
        cases.iter().zip(&paths).map(|(c, (_, k))| (k.as_path(), c)).collect();
    run_vtk_thresholds(in_path, &specs);
    for (case, (v_path, k_path)) in cases.iter().zip(&paths) {
        assert_eq!(oracle_lines(v_path), oracle_lines(k_path), "mismatch for {label}_{}", case.tag);
    }
}

fn unstructured_cases(double_precision: bool) -> Vec<VtkCase<'static>> {
    let specs = [
        ("c_bet", Association::Cell, "c_s", "between", 2.0, 4.0, PointMode::All, false),
        ("c_inv", Association::Cell, "c_s", "between", 2.0, 4.0, PointMode::All, true),
        ("c_bel", Association::Cell, "c_s", "below", 3.0, 3.0, PointMode::All, false),
        ("c_abv", Association::Cell, "c_s", "above", 3.0, 3.0, PointMode::All, false),
        ("p_all", Association::Point, "p_s", "between", 2.0, 7.0, PointMode::All, false),
        ("p_any", Association::Point, "p_s", "between", 2.0, 7.0, PointMode::Any, false),
        ("p_inv", Association::Point, "p_s", "between", 2.0, 7.0, PointMode::All, true),
    ];
    specs
        .into_iter()
        .map(|(tag, assoc, array, mode, lo, hi, point_mode, invert)| VtkCase {
            tag,
            assoc,
            array,
            mode,
            lo,
            hi,
            point_mode,
            invert,
            double_precision,
        })
        .collect()
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_unstructured_threshold_matches_vtk() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("oracle_ug");
    std::fs::create_dir_all(&dir).expect("dir");
    for (label, f32_pts) in [("f64", false), ("f32", true)] {
        let grid = oracle_unstructured_fixture(f32_pts);
        let in_path = dir.join(format!("in_{label}.vtu"));
        write_vtu(&grid, &WriteOptions::default(), File::create(&in_path).expect("c")).expect("w");
        let cases = unstructured_cases(!f32_pts);
        check_unstructured_batch(&dir, label, &grid, &in_path, &cases);
    }
}

fn image_cases(img: &ImageData) -> Vec<VtkCase<'static>> {
    let c_lo = if img.n_cells() > 1 { 1.0 } else { 0.0 };
    let c_hi = (img.n_cells().saturating_sub(2)) as f64;
    let p_lo = if img.n_points() > 2 { 1.0 } else { 0.0 };
    let p_hi = (img.n_points().saturating_sub(2)) as f64;
    let mut raw = vec![
        ("c_bet", Association::Cell, "c_s", "between", c_lo, c_hi, PointMode::All, false),
        ("p_all", Association::Point, "p_s", "between", p_lo, p_hi, PointMode::All, false),
        ("p_any", Association::Point, "p_s", "above", p_lo, p_lo, PointMode::Any, false),
    ];
    if img.n_cells() > 1 {
        raw.push(("c_inv", Association::Cell, "c_s", "below", c_lo, c_lo, PointMode::All, true));
    }
    raw.into_iter()
        .map(|(tag, assoc, array, mode, lo, hi, point_mode, invert)| VtkCase {
            tag,
            assoc,
            array,
            mode,
            lo,
            hi,
            point_mode,
            invert,
            double_precision: true,
        })
        .collect()
}

fn check_image_oracle(dir: &Path, i: usize, dims: [usize; 3]) {
    let img = image_fixture(dims);
    let in_path = dir.join(format!("img_{i}.vti"));
    write_vti(&img, &WriteOptions::default(), File::create(&in_path).expect("c")).expect("w");
    let cases = image_cases(&img);
    let paths: Vec<(PathBuf, PathBuf)> = cases
        .iter()
        .map(|c| {
            (
                dir.join(format!("img_{i}_{}_viskit.vtu", c.tag)),
                dir.join(format!("img_{i}_{}_vtk.vtu", c.tag)),
            )
        })
        .collect();
    for (case, (v_path, _)) in cases.iter().zip(&paths) {
        let viskit_out = build_filter(case).execute(&img).expect("run");
        write_vtu(&viskit_out, &WriteOptions::default(), File::create(v_path).expect("c"))
            .expect("w");
    }
    let specs: Vec<(&Path, &VtkCase<'_>)> =
        cases.iter().zip(&paths).map(|(c, (_, k))| (k.as_path(), c)).collect();
    run_vtk_thresholds(&in_path, &specs);
    for (case, (v_path, k_path)) in cases.iter().zip(&paths) {
        assert_eq!(oracle_lines(v_path), oracle_lines(k_path), "dims={dims:?} {}", case.tag);
    }
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_image_threshold_matches_vtk() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("oracle_img");
    std::fs::create_dir_all(&dir).expect("dir");
    let dims_list =
        [[4, 3, 2], [4, 3, 1], [4, 1, 3], [1, 4, 3], [4, 1, 1], [1, 4, 1], [1, 1, 4], [1, 1, 1]];
    for (i, dims) in dims_list.iter().enumerate() {
        check_image_oracle(&dir, i, *dims);
    }
}

fn image_fixture(dims: [usize; 3]) -> ImageData {
    let base = ImageData::new(dims, [1.5, -2.5, 3.25], [0.5, 1.25, 2.0]).expect("img");
    let np = base.n_points();
    let nc = base.n_cells();
    let p_vals: Vec<f64> = (0..np).map(|i| i as f64).collect();
    let c_vals: Vec<f64> = (0..nc).map(|i| i as f64).collect();
    base.with_point_data(build_attrs(np, "p", &p_vals))
        .expect("pd")
        .with_cell_data(build_attrs(nc, "c", &c_vals))
        .expect("cd")
}

fn poly_boundary_pairs(poly: &PolyData) -> BTreeSet<([u8; 3], [u8; 3])> {
    let DataArray::F64(flat) = poly.points().data() else { panic!("f64") };
    let key = |id: i64| -> [u8; 3] {
        let idx = usize::try_from(id).expect("idx") * 3;
        [flat[idx], flat[idx + 1], flat[idx + 2]].map(|x| {
            if x > 0.75 {
                2
            } else if x > 0.25 {
                1
            } else {
                0
            }
        })
    };
    let mut dir = BTreeSet::new();
    for tri in poly.polys().iter() {
        let ks = [key(tri[0]), key(tri[1]), key(tri[2])];
        for (u, v) in [(ks[0], ks[1]), (ks[1], ks[2]), (ks[2], ks[0])] {
            if !dir.remove(&(v, u)) {
                dir.insert((u, v));
            }
        }
    }
    dir
}

const VTK_MASKS_SCRIPT: &str = r#"
import vtk, numpy as np
from vtk.util import numpy_support
for mask in range(256):
    img = vtk.vtkImageData(); img.SetDimensions(2, 2, 2)
    vals = np.array([1.0 if ((mask >> c) & 1) else -1.0 for c in range(8)], dtype=np.float64)
    sa = numpy_support.numpy_to_vtk(vals); sa.SetName("s"); img.GetPointData().SetScalars(sa)
    f = vtk.vtkMarchingCubes(); f.SetInputData(img); f.SetComputeNormals(False); f.SetValue(0, 0.0); f.Update()
    out = f.GetOutput()
    n = out.GetNumberOfPolys()
    edges = set()
    if n:
        pts = numpy_support.vtk_to_numpy(out.GetPoints().GetData())
        conn = numpy_support.vtk_to_numpy(out.GetPolys().GetConnectivityArray())
        key = lambda p: tuple(int(round(c * 2)) for c in p)
        for t in range(n):
            ks = [key(pts[conn[3*t + k]]) for k in range(3)]
            for u, v in ((ks[0], ks[1]), (ks[1], ks[2]), (ks[2], ks[0])):
                if (v, u) in edges: edges.remove((v, u))
                else: edges.add((u, v))
    sig = ";".join(f"{a[0]},{a[1]},{a[2]}->{b[0]},{b[1]},{b[2]}" for a, b in sorted(edges))
    print(f"{mask} {n} {sig}")
"#;

const VTK_CONTOUR_COMPARE_SCRIPT: &str = r#"
import sys, vtk, numpy as np
from vtk.util import numpy_support
in_p, vis_p, check_mass = sys.argv[1:]
r1 = vtk.vtkXMLImageDataReader(); r1.SetFileName(in_p); r1.Update()
cf = vtk.vtkContourFilter(); cf.SetInputData(r1.GetOutput())
cf.SetComputeNormals(False); cf.SetComputeGradients(False); cf.SetValue(0, 0.0); cf.Update()
vtk_out = cf.GetOutput()
r2 = vtk.vtkXMLPolyDataReader(); r2.SetFileName(vis_p); r2.Update()
vis_out = r2.GetOutput()
assert vtk_out.GetNumberOfPoints() == vis_out.GetNumberOfPoints(), (vtk_out.GetNumberOfPoints(), vis_out.GetNumberOfPoints())
assert vtk_out.GetNumberOfPolys() == vis_out.GetNumberOfPolys(), (vtk_out.GetNumberOfPolys(), vis_out.GetNumberOfPolys())
for d in (vtk_out, vis_out):
    fe = vtk.vtkFeatureEdges(); fe.SetInputData(d)
    fe.BoundaryEdgesOn(); fe.FeatureEdgesOff(); fe.ManifoldEdgesOff(); fe.NonManifoldEdgesOn(); fe.Update()
    assert fe.GetOutput().GetNumberOfCells() == 0, fe.GetOutput().GetNumberOfCells()
if check_mass == "1":
    m1 = vtk.vtkMassProperties(); m1.SetInputData(vtk_out); m1.Update()
    m2 = vtk.vtkMassProperties(); m2.SetInputData(vis_out); m2.Update()
    assert abs(m1.GetSurfaceArea() - m2.GetSurfaceArea()) < 1e-3, (m1.GetSurfaceArea(), m2.GetSurfaceArea())
    assert abs(m1.GetVolume() - m2.GetVolume()) < 1e-3, (m1.GetVolume(), m2.GetVolume())
vp = np.sort(numpy_support.vtk_to_numpy(vtk_out.GetPoints().GetData()), axis=0)
wp = np.sort(numpy_support.vtk_to_numpy(vis_out.GetPoints().GetData()), axis=0)
assert np.max(np.abs(vp - wp)) < 1e-5, np.max(np.abs(vp - wp))
assert vtk_out.GetPointData().GetNumberOfArrays() == vis_out.GetPointData().GetNumberOfArrays()
assert vtk_out.GetCellData().GetNumberOfArrays() == vis_out.GetCellData().GetNumberOfArrays()
assert vtk_out.GetFieldData().GetNumberOfArrays() == vis_out.GetFieldData().GetNumberOfArrays()
"#;

const VTK_CONTOUR_ATTR_SCRIPT: &str = r#"
import sys, vtk, numpy as np
from vtk.util import numpy_support
in_p, vis_p = sys.argv[1:]
r1 = vtk.vtkXMLImageDataReader(); r1.SetFileName(in_p); r1.Update()
cf = vtk.vtkContourFilter(); cf.SetInputData(r1.GetOutput())
cf.SetComputeNormals(False); cf.SetComputeGradients(False); cf.SetValue(0, 0.0); cf.Update()
ko = cf.GetOutput()
r2 = vtk.vtkXMLPolyDataReader(); r2.SetFileName(vis_p); r2.Update()
vo = r2.GetOutput()
kp = np.sort(numpy_support.vtk_to_numpy(ko.GetPoints().GetData()), axis=0)
vp = np.sort(numpy_support.vtk_to_numpy(vo.GetPoints().GetData()), axis=0)
assert np.max(np.abs(kp - vp)) < 1e-5
for name in ("i", "i_half"):
    assert np.array_equal(numpy_support.vtk_to_numpy(ko.GetPointData().GetArray(name)), numpy_support.vtk_to_numpy(vo.GetPointData().GetArray(name)))
assert np.max(np.abs(numpy_support.vtk_to_numpy(ko.GetPointData().GetArray("v")) - numpy_support.vtk_to_numpy(vo.GetPointData().GetArray("v")))) < 1e-5
assert np.array_equal(numpy_support.vtk_to_numpy(ko.GetCellData().GetArray("cid")), numpy_support.vtk_to_numpy(vo.GetCellData().GetArray("cid")))
"#;

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_contour_matches_vtk_all_256_masks() {
    let run = Command::new(root().join("out/vtk-venv/bin/python"))
        .args(["-I", "-c", VTK_MASKS_SCRIPT])
        .output()
        .expect("vtk");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let stdout = String::from_utf8(run.stdout).expect("utf8");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 256);
    for line in lines {
        let mut parts = line.splitn(3, ' ');
        let mask: u8 = parts.next().expect("m").parse().expect("u8");
        let vtk_tris: usize = parts.next().expect("n").parse().expect("usize");
        let vtk_sig = parts.next().unwrap_or("");
        let vals: Vec<f64> =
            (0..8).map(|c| if (mask >> c) & 1 != 0 { 1.0 } else { -1.0 }).collect();
        let mut pd = Attributes::new();
        let si = pd.push(Array::new("s", 1, DataArray::F64(Arc::from(vals))).expect("s"));
        pd.set_active(Attribute::Scalars, si).expect("s");
        let img = ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3])
            .expect("i")
            .with_point_data(pd)
            .expect("pd");
        let poly = Contour::value(ScalarSource::Active(Association::Point), 0.0)
            .expect("c")
            .execute(&img)
            .expect("r");
        assert_eq!(poly.n_cells(), vtk_tris, "mask {mask}");
        let ours_sig = poly_boundary_pairs(&poly)
            .into_iter()
            .map(|(a, b)| format!("{},{},{}->{},{},{}", a[0], a[1], a[2], b[0], b[1], b[2]))
            .collect::<Vec<_>>()
            .join(";");
        assert_eq!(ours_sig, vtk_sig, "boundary mismatch on mask {mask}");
    }
}

fn contour_sphere_fixture() -> ImageData {
    let [nx, ny, nz] = [10_usize, 9, 8];
    let (origin, spacing) = ([1.5, -2.0, 0.5], [0.5, 0.6, 0.7]);
    let c =
        [origin[0] + 4.5 * spacing[0], origin[1] + 4.0 * spacing[1], origin[2] + 3.5 * spacing[2]];
    let mut s_vals = Vec::with_capacity(nx * ny * nz);
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let p = [
                    origin[0] + (i as f64) * spacing[0],
                    origin[1] + (j as f64) * spacing[1],
                    origin[2] + (k as f64) * spacing[2],
                ];
                let d = ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2))
                    .sqrt()
                    - 1.4;
                s_vals.push(d);
            }
        }
    }
    let pd = build_attrs(nx * ny * nz, "p", &s_vals);
    let cd = build_attrs(9 * 8 * 7, "c", &(0..504).map(f64::from).collect::<Vec<_>>());
    let mut fd = Attributes::new();
    fd.push(Array::new("f", 1, DataArray::I32(Arc::from([7, 8]))).expect("f"));
    ImageData::new([nx, ny, nz], origin, spacing)
        .expect("s")
        .with_point_data(pd)
        .expect("pd")
        .with_cell_data(cd)
        .expect("cd")
        .with_field_data(fd)
}

fn contour_noise_fixture() -> ImageData {
    let mut n_vals = vec![1.0_f64; 12 * 12 * 12];
    let mut st = 0x9E37_79B9_7F4A_7C15_u64;
    for k in 1..11 {
        for j in 1..11 {
            for i in 1..11 {
                st ^= st << 13;
                st ^= st >> 7;
                st ^= st << 17;
                n_vals[i + 12 * (j + 12 * k)] = 2.0
                    * (f64::from(u32::try_from(st >> 32).expect("u")) / f64::from(u32::MAX))
                    - 1.0;
            }
        }
    }
    let npd = build_attrs(12 * 12 * 12, "p", &n_vals);
    ImageData::new([12, 12, 12], [0.0; 3], [1.0; 3]).expect("n").with_point_data(npd).expect("pd")
}

fn check_contour_attr_oracle(dir: &Path) {
    let mut pd = Attributes::new();
    let si = pd.push(
        Array::new("s", 1, DataArray::F64(Arc::from([-1.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0])))
            .expect("s"),
    );
    pd.set_active(Attribute::Scalars, si).expect("s");
    pd.push(
        Array::new("i", 1, DataArray::I32(Arc::from([10, 14, 14, 14, 14, 14, 14, 14]))).expect("i"),
    );
    pd.push(
        Array::new("i_half", 1, DataArray::I32(Arc::from([1, 3, 3, 3, 3, 3, 3, 3]))).expect("h"),
    );
    let mut v = vec![0.0_f32, 1.0, 2.0];
    for _ in 1..8 {
        v.extend_from_slice(&[4.0, 5.0, 6.0]);
    }
    let vi = pd.push(Array::new("v", 3, DataArray::F32(Arc::from(v))).expect("v"));
    pd.set_active(Attribute::Vectors, vi).expect("v");
    let mut cd = Attributes::new();
    cd.push(Array::new("cid", 1, DataArray::I32(Arc::from([42]))).expect("c"));
    let img = ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3])
        .expect("i")
        .with_point_data(pd)
        .expect("pd")
        .with_cell_data(cd)
        .expect("cd");
    let (in_p, vis_p) = (dir.join("attr.vti"), dir.join("attr_viskit.vtp"));
    write_vti(&img, &WriteOptions::default(), File::create(&in_p).expect("c")).expect("w");
    let poly = Contour::value(ScalarSource::Active(Association::Point), 0.0)
        .expect("c")
        .execute(&img)
        .expect("r");
    write_vtp(&poly, &WriteOptions::default(), File::create(&vis_p).expect("c")).expect("w");
    let run = Command::new(root().join("out/vtk-venv/bin/python"))
        .args([
            "-I",
            "-c",
            VTK_CONTOUR_ATTR_SCRIPT,
            in_p.to_str().expect("u"),
            vis_p.to_str().expect("u"),
        ])
        .output()
        .expect("vtk");
    assert!(run.status.success(), "attr: {}", String::from_utf8_lossy(&run.stderr));
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_contour_matches_vtk_sphere_and_noise() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("oracle_contour");
    std::fs::create_dir_all(&dir).expect("dir");
    for (name, img, check_mass) in
        [("sphere", contour_sphere_fixture(), "1"), ("noise", contour_noise_fixture(), "0")]
    {
        let in_p = dir.join(format!("{name}.vti"));
        let vis_p = dir.join(format!("{name}_viskit.vtp"));
        write_vti(&img, &WriteOptions::default(), File::create(&in_p).expect("c")).expect("w");
        let poly = Contour::value(ScalarSource::Active(Association::Point), 0.0)
            .expect("c")
            .execute(&img)
            .expect("r");
        write_vtp(&poly, &WriteOptions::default(), File::create(&vis_p).expect("c")).expect("w");
        let lines = oracle_lines(&vis_p);
        assert!(!lines.iter().any(|l| l.starts_with("degenerate ")), "degenerate cells in {name}");
        let run = Command::new(root().join("out/vtk-venv/bin/python"))
            .args([
                "-I",
                "-c",
                VTK_CONTOUR_COMPARE_SCRIPT,
                in_p.to_str().expect("u"),
                vis_p.to_str().expect("u"),
                check_mass,
            ])
            .output()
            .expect("vtk");
        assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
    }
    check_contour_attr_oracle(&dir);
}

/// For each `.vti` named, the sign of `vtkContourFilter`'s surface's signed volume at 0 and of
/// the mean of `vtkCutter`'s triangles' normals along the plane's normal, as `vol slice`.
const VTK_WINDING_SCRIPT: &str = r#"
import sys, vtk, numpy as np
from vtk.util import numpy_support
ox, oy, oz, nx, ny, nz = (float(v) for v in sys.argv[1:7])
def triangles(poly):
    tf = vtk.vtkTriangleFilter(); tf.SetInputData(poly); tf.Update()
    out = tf.GetOutput()
    p = numpy_support.vtk_to_numpy(out.GetPoints().GetData()).astype(float)
    c = numpy_support.vtk_to_numpy(out.GetPolys().GetConnectivityArray()).reshape(-1, 3)
    return p[c[:, 0]], p[c[:, 1]], p[c[:, 2]]
for in_p in sys.argv[7:]:
    r = vtk.vtkXMLImageDataReader(); r.SetFileName(in_p); r.Update()
    cf = vtk.vtkContourFilter(); cf.SetInputData(r.GetOutput()); cf.SetValue(0, 0.0)
    cf.ComputeNormalsOff(); cf.Update()
    a, b, c = triangles(cf.GetOutput())
    vol = np.sum(np.einsum("ij,ij->i", a, np.cross(b, c))) / 6
    pl = vtk.vtkPlane(); pl.SetOrigin(ox, oy, oz); pl.SetNormal(nx, ny, nz)
    cut = vtk.vtkCutter(); cut.SetInputData(r.GetOutput()); cut.SetCutFunction(pl); cut.Update()
    a, b, c = triangles(cut.GetOutput())
    along = np.mean(np.sign(np.cross(b - a, c - a) @ np.array([nx, ny, nz])))
    print(int(np.sign(vol)), int(np.sign(along)))
"#;

/// A sphere's signed distance on a 12³ grid of `spacing`, centred on the origin.
fn winding_sphere(spacing: [f64; 3]) -> ImageData {
    let n = 12_usize;
    let centre = 5.5;
    let mut values = Vec::with_capacity(n * n * n);
    for k in 0..n {
        for j in 0..n {
            for i in 0..n {
                let w = [
                    (i as f64 - centre) * spacing[0],
                    (j as f64 - centre) * spacing[1],
                    (k as f64 - centre) * spacing[2],
                ];
                values.push((w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt() - 4.0);
            }
        }
    }
    let origin = spacing.map(|s| -centre * s);
    ImageData::new([n; 3], origin, spacing)
        .expect("image")
        .with_point_data(build_attrs(n * n * n, "p", &values))
        .expect("pd")
}

/// The sign of a surface's signed volume, and of the mean of its triangles' normals along `normal`.
fn winding(contour: &PolyData, slice: &PolyData, normal: [f64; 3]) -> (i32, i32) {
    let sign = |v: f64| {
        if v > 0.0 {
            1
        } else if v < 0.0 {
            -1
        } else {
            0
        }
    };
    let tris = |poly: &PolyData| -> Vec<[[f64; 3]; 3]> {
        let DataArray::F64(flat) = poly.points().data() else { panic!("F64 points") };
        let p = flat.as_chunks::<3>().0;
        poly.polys()
            .iter()
            .map(|t| [0, 1, 2].map(|k| p[usize::try_from(t[k]).expect("index")]))
            .collect()
    };
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    };
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let vol: f64 = tris(contour).iter().map(|[a, b, c]| dot(*a, cross(*b, *c))).sum();
    let along: f64 = tris(slice)
        .iter()
        .map(|[a, b, c]| f64::from(sign(dot(cross(sub(*b, *a), sub(*c, *a)), normal))))
        .sum();
    (sign(vol), sign(along))
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_contour_and_slice_wind_as_vtk_on_negative_spacing() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("oracle_winding");
    std::fs::create_dir_all(&dir).expect("dir");
    let (origin, normal) = ([0.3, 0.2, 0.1], [0.3, 0.5, 0.8]);
    let plane = Plane::from_origin_normal(origin, normal).expect("plane");
    let spacings = [[1.0, 1.0, 1.0], [-1.0, 1.0, 1.0], [-1.0, -1.0, 1.0], [1.0, 1.0, -1.0]];
    let mut args: Vec<String> = vec!["-I".into(), "-c".into(), VTK_WINDING_SCRIPT.into()];
    args.extend(origin.into_iter().chain(plane.normal()).map(|v| format!("{v:.17e}")));
    let mut ours = Vec::new();
    for (k, spacing) in spacings.into_iter().enumerate() {
        let img = winding_sphere(spacing);
        let in_p = dir.join(format!("sphere_{k}.vti"));
        write_vti(&img, &WriteOptions::default(), File::create(&in_p).expect("c")).expect("w");
        args.push(in_p.to_str().expect("u").to_owned());
        let contour = Contour::value(ScalarSource::Active(Association::Point), 0.0)
            .expect("c")
            .execute(&img)
            .expect("contour");
        let slice = Slice::plane(plane).execute(&img).expect("slice");
        let (vol, along) = winding(&contour, &slice, plane.normal());
        assert!(vol != 0 && along != 0, "{spacing:?}: nothing to compare");
        ours.push(format!("{vol} {along}"));
    }
    let run =
        Command::new(root().join("out/vtk-venv/bin/python")).args(&args).output().expect("vtk");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let vtk: Vec<String> =
        String::from_utf8_lossy(&run.stdout).lines().map(str::to_owned).collect();
    assert_eq!(ours, vtk, "the winding on spacings {spacings:?}");
    // One axis reversed reverses the winding, as in VTK; two restore it.
    assert_eq!(ours, ["-1 -1", "1 1", "-1 -1", "1 1"]);
}

const VTK_SLICE_COMPARE_SCRIPT: &str = r#"
import sys, vtk, numpy as np
from vtk.util import numpy_support
for spec in sys.argv[1:]:
    kind, in_p, vis_p, ox, oy, oz, nx, ny, nz = spec.split("|")
    reader = {
        "vti": vtk.vtkXMLImageDataReader,
        "vtu": vtk.vtkXMLUnstructuredGridReader,
        "vtp": vtk.vtkXMLPolyDataReader,
    }[kind]()
    reader.SetFileName(in_p); reader.Update()
    pl = vtk.vtkPlane()
    pl.SetOrigin(float(ox), float(oy), float(oz))
    pl.SetNormal(float(nx), float(ny), float(nz))
    c = vtk.vtkCutter(); c.SetInputData(reader.GetOutput()); c.SetCutFunction(pl); c.Update()
    ko = c.GetOutput()
    r2 = vtk.vtkXMLPolyDataReader(); r2.SetFileName(vis_p); r2.Update()
    vo = r2.GetOutput()
    assert ko.GetNumberOfVerts() == vo.GetNumberOfVerts(), (spec, ko.GetNumberOfVerts(), vo.GetNumberOfVerts())
    assert ko.GetNumberOfLines() == vo.GetNumberOfLines(), (spec, ko.GetNumberOfLines(), vo.GetNumberOfLines())
    assert ko.GetNumberOfPolys() == vo.GetNumberOfPolys(), (spec, ko.GetNumberOfPolys(), vo.GetNumberOfPolys())
    assert ko.GetNumberOfPoints() == vo.GetNumberOfPoints(), (spec, ko.GetNumberOfPoints(), vo.GetNumberOfPoints())
    if ko.GetNumberOfPolys():
        m1 = vtk.vtkMassProperties(); m1.SetInputData(ko); m1.Update()
        m2 = vtk.vtkMassProperties(); m2.SetInputData(vo); m2.Update()
        assert abs(m1.GetSurfaceArea() - m2.GetSurfaceArea()) < 1e-3, (spec, m1.GetSurfaceArea(), m2.GetSurfaceArea())
    if ko.GetNumberOfPoints():
        vp = np.sort(numpy_support.vtk_to_numpy(ko.GetPoints().GetData()), axis=0)
        wp = np.sort(numpy_support.vtk_to_numpy(vo.GetPoints().GetData()), axis=0)
        assert np.max(np.abs(vp - wp)) < 1e-5, (spec, np.max(np.abs(vp - wp)))
    assert ko.GetPointData().GetNumberOfArrays() == vo.GetPointData().GetNumberOfArrays(), spec
    assert ko.GetCellData().GetNumberOfArrays() == vo.GetCellData().GetNumberOfArrays(), spec
    assert ko.GetFieldData().GetNumberOfArrays() == vo.GetFieldData().GetNumberOfArrays(), spec
    for i in range(vo.GetCellData().GetNumberOfArrays()):
        name = vo.GetCellData().GetArray(i).GetName()
        ka = numpy_support.vtk_to_numpy(ko.GetCellData().GetArray(name))
        va = numpy_support.vtk_to_numpy(vo.GetCellData().GetArray(name))
        assert np.array_equal(ka, va), (spec, name, ka, va)
"#;

fn slice_spec(kind: &str, in_p: &Path, vis_p: &Path, plane: Plane) -> String {
    let (o, n) = (plane.origin(), plane.normal());
    format!(
        "{kind}|{}|{}|{:.17e}|{:.17e}|{:.17e}|{:.17e}|{:.17e}|{:.17e}",
        in_p.to_str().expect("u"),
        vis_p.to_str().expect("u"),
        o[0],
        o[1],
        o[2],
        n[0],
        n[1],
        n[2],
    )
}

fn run_slice_vtk_batch(checks: &[(&str, &Path, &Path, Plane)]) {
    let mut args = vec!["-I".to_owned(), "-c".to_owned(), VTK_SLICE_COMPARE_SCRIPT.to_owned()];
    for &(kind, in_p, vis_p, plane) in checks {
        let lines = oracle_lines(vis_p);
        assert!(!lines.iter().any(|l| l.starts_with("degenerate ")), "degenerate cells in {kind}");
        args.push(slice_spec(kind, in_p, vis_p, plane));
    }
    let run =
        Command::new(root().join("out/vtk-venv/bin/python")).args(&args).output().expect("vtk");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
}

const MIXED_UG_PTS: [[f32; 3]; 27] = [
    [0.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
    [0.0, 4.0, 0.0],
    [1.0, 4.0, 0.0],
    [1.0, 5.0, 0.0],
    [0.0, 5.0, 0.0],
    [0.5, 4.5, 1.0],
    [0.0, 6.0, 0.0],
    [1.0, 6.0, 0.0],
    [0.0, 7.0, 0.0],
    [0.0, 6.0, 1.0],
    [1.0, 6.0, 1.0],
    [0.0, 7.0, 1.0],
    [0.0, 8.0, 0.0],
    [1.0, 8.0, 0.0],
    [1.0, 9.0, 0.0],
    [0.0, 9.0, 0.0],
    [0.0, 8.0, 1.0],
    [1.0, 8.0, 1.0],
    [1.0, 9.0, 1.0],
    [0.0, 9.0, 1.0],
    [0.0, 2.5, 0.0],
    [1.0, 2.5, 0.0],
    [0.0, 3.5, 0.0],
    [1.0, 3.5, 0.0],
];

fn oracle_mixed_ug() -> UnstructuredGrid {
    let pts = Points::new(DataArray::F32(Arc::from(
        MIXED_UG_PTS.into_iter().flatten().collect::<Vec<_>>(),
    )))
    .expect("pts");
    let conn = [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
        26, 25, 23, 24,
    ];
    let off = [0, 4, 9, 15, 23, 27, 29];
    let types = [
        CellType::Tetra,
        CellType::Pyramid,
        CellType::Wedge,
        CellType::Hexahedron,
        CellType::Quad,
        CellType::Line,
    ];
    let pd = build_attrs(27, "p", &(0..27).map(f64::from).collect::<Vec<_>>());
    let mut cd = Attributes::new();
    let ci = cd.push(
        Array::new("cid", 1, DataArray::I32(Arc::from([10, 20, 30, 40, 50, 60]))).expect("c"),
    );
    cd.set_active(Attribute::Scalars, ci).expect("c");
    UnstructuredGrid::new(
        pts,
        CellArray::new(Arc::from(off), Arc::from(conn)).expect("c"),
        Arc::from(types),
    )
    .expect("ug")
    .with_point_data(pd)
    .expect("pd")
    .with_cell_data(cd)
    .expect("cd")
}

type CellShape<'a> = (&'a str, CellType, &'a [[f64; 3]], &'a [i64]);

fn sweep_cell_shape(dir: &Path, shape: CellShape<'_>, out: &mut Vec<(PathBuf, PathBuf, Plane)>) {
    let (name, ctype, coords, conn) = shape;
    let flat: Vec<f64> = coords.iter().flat_map(|p| *p).collect();
    let off = Arc::from([0, i64::try_from(conn.len()).expect("l")]);
    let ug = UnstructuredGrid::new(
        Points::new(DataArray::F64(Arc::from(flat))).expect("p"),
        CellArray::new(off, Arc::from(conn)).expect("c"),
        Arc::from([ctype]),
    )
    .expect("ug");
    let in_p = dir.join(format!("{name}.vtu"));
    write_vtu(&ug, &WriteOptions::default(), File::create(&in_p).expect("c")).expect("w");
    let planes = [
        ([0.35, 0.35, 0.35], [1.0, 2.0, 3.0]),
        ([0.35, 0.35, 0.35], [-2.0, 1.0, -3.0]),
        ([0.25, 0.6, 0.4], [1.0, -1.0, 0.5]),
        ([0.4, 0.25, 0.7], [0.3, 1.1, -0.7]),
        ([0.55, 0.45, 0.3], [1.0, 0.0, 0.0]),
        ([0.55, 0.45, 0.3], [0.0, 1.0, 0.0]),
        ([0.55, 0.45, 0.3], [0.0, 0.0, 1.0]),
    ];
    for (pi, &(o, n)) in planes.iter().enumerate() {
        let pl = Plane::from_origin_normal(o, n).expect("pl");
        let vis_p = dir.join(format!("{name}_{pi}.vtp"));
        write_vtp(
            &Slice::plane(pl).execute(&ug).expect("sl"),
            &WriteOptions::default(),
            File::create(&vis_p).expect("c"),
        )
        .expect("w");
        out.push((in_p.clone(), vis_p, pl));
    }
}

const SWEEP_SHAPES: [CellShape<'static>; 5] = [
    (
        "tet",
        CellType::Tetra,
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        &[0, 1, 2, 3],
    ),
    (
        "pyr",
        CellType::Pyramid,
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0], [0.5, 0.5, 1.0]],
        &[0, 1, 2, 3, 4],
    ),
    (
        "wed",
        CellType::Wedge,
        &[
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [0.0, 1.0, 1.0],
        ],
        &[0, 1, 2, 3, 4, 5],
    ),
    (
        "hex",
        CellType::Hexahedron,
        &[
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ],
        &[0, 1, 2, 3, 4, 5, 6, 7],
    ),
    (
        "vox",
        CellType::Voxel,
        &[
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [0.0, 1.0, 1.0],
            [1.0, 1.0, 1.0],
        ],
        &[0, 1, 2, 3, 4, 5, 6, 7],
    ),
];

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_slice_matches_vtk_3d_cell_sweeps() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("oracle_slice_sweeps");
    std::fs::create_dir_all(&dir).expect("dir");
    let mut runs = Vec::with_capacity(35);
    for shape in SWEEP_SHAPES {
        sweep_cell_shape(&dir, shape, &mut runs);
    }
    let checks: Vec<(&str, &Path, &Path, Plane)> =
        runs.iter().map(|(i, v, p)| ("vtu", i.as_path(), v.as_path(), *p)).collect();
    run_slice_vtk_batch(&checks);
}

fn write_sliced_vtu(
    dir: &Path,
    stem: &str,
    ug: &UnstructuredGrid,
    plane: Plane,
) -> (PathBuf, PathBuf, Plane) {
    let (in_p, out_p) = (dir.join(format!("{stem}.vtu")), dir.join(format!("{stem}_cut.vtp")));
    write_vtu(ug, &WriteOptions::default(), File::create(&in_p).expect("c")).expect("w");
    write_vtp(
        &Slice::plane(plane).execute(ug).expect("s"),
        &WriteOptions::default(),
        File::create(&out_p).expect("c"),
    )
    .expect("w");
    (in_p, out_p, plane)
}

fn check_lower_ug_oracle(dir: &Path) -> [(PathBuf, PathBuf, Plane); 2] {
    let p_low = Plane::from_origin_normal([0.5, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("p");
    let mut vtx_cd = Attributes::new();
    let vci = vtx_cd.push(Array::new("cid", 1, DataArray::I32(Arc::from([1]))).expect("c"));
    vtx_cd.set_active(Attribute::Scalars, vci).expect("c");
    let vtx = UnstructuredGrid::new(
        Points::new(DataArray::F64(Arc::from([0.5, 0.0, 0.0]))).expect("p"),
        CellArray::new(Arc::from([0, 1]), Arc::from([0])).expect("c"),
        Arc::from([CellType::Vertex]),
    )
    .expect("ug")
    .with_point_data(build_attrs(1, "p", &[0.0]))
    .expect("pd")
    .with_cell_data(vtx_cd)
    .expect("cd");

    let low_pts = vec![
        0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0, 2.0, 0.0, 1.0, 2.0, 0.0, 1.0, 3.0, 0.0, 0.0, 3.0, 0.0,
    ];
    let mut low_cd = Attributes::new();
    let lci = low_cd.push(Array::new("cid", 1, DataArray::I32(Arc::from([3, 2]))).expect("c"));
    low_cd.set_active(Attribute::Scalars, lci).expect("c");
    let low = UnstructuredGrid::new(
        Points::new(DataArray::F64(Arc::from(low_pts))).expect("p"),
        CellArray::new(Arc::from([0, 4, 6]), Arc::from([2, 3, 4, 5, 0, 1])).expect("c"),
        Arc::from([CellType::Quad, CellType::Line]),
    )
    .expect("ug")
    .with_point_data(build_attrs(6, "p", &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0]))
    .expect("pd")
    .with_cell_data(low_cd)
    .expect("cd");
    [write_sliced_vtu(dir, "vtx", &vtx, p_low), write_sliced_vtu(dir, "low", &low, p_low)]
}

fn check_shared_hex_oracle(dir: &Path) {
    let hex_pts = vec![
        0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0,
        1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 2.0, 0.0, 0.0, 2.0, 1.0, 0.0, 2.0, 0.0, 1.0, 2.0, 1.0, 1.0,
    ];
    let mut hex_cd = Attributes::new();
    let hci = hex_cd.push(Array::new("cid", 1, DataArray::I32(Arc::from([10, 20]))).expect("c"));
    hex_cd.set_active(Attribute::Scalars, hci).expect("c");
    let hex2 = UnstructuredGrid::new(
        Points::new(DataArray::F64(Arc::from(hex_pts))).expect("p"),
        CellArray::new(
            Arc::from([0, 8, 16]),
            Arc::from([0, 1, 2, 3, 4, 5, 6, 7, 1, 8, 9, 2, 5, 10, 11, 6]),
        )
        .expect("c"),
        Arc::from([CellType::Hexahedron, CellType::Hexahedron]),
    )
    .expect("ug")
    .with_point_data(build_attrs(12, "p", &(0..12).map(f64::from).collect::<Vec<_>>()))
    .expect("pd")
    .with_cell_data(hex_cd)
    .expect("cd");
    let (hex_p, hex_pv, hex_nv) =
        (dir.join("hex2.vtu"), dir.join("hex2_pos.vtp"), dir.join("hex2_neg.vtp"));
    write_vtu(&hex2, &WriteOptions::default(), File::create(&hex_p).expect("c")).expect("w");
    let p_pos = Plane::from_origin_normal([1.0, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("p");
    let p_neg = Plane::from_origin_normal([1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]).expect("p");
    for &(pl, out_p) in &[(p_pos, &hex_pv), (p_neg, &hex_nv)] {
        write_vtp(
            &Slice::plane(pl).execute(&hex2).expect("s"),
            &WriteOptions::default(),
            File::create(out_p).expect("c"),
        )
        .expect("w");
    }
    let [(vtx_p, vtx_v, p_vtx), (low_p, low_v, p_low)] = check_lower_ug_oracle(dir);
    run_slice_vtk_batch(&[
        ("vtu", &vtx_p, &vtx_v, p_vtx),
        ("vtu", &low_p, &low_v, p_low),
        ("vtu", &hex_p, &hex_pv, p_pos),
        ("vtu", &hex_p, &hex_nv, p_neg),
    ]);
}

fn check_lower_and_shared_hex_oracle(dir: &Path) {
    check_shared_hex_oracle(dir);
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_slice_matches_vtk_datasets() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("oracle_slice_ds");
    std::fs::create_dir_all(&dir).expect("dir");

    let img = contour_sphere_fixture();
    let (img_p, img_v) = (dir.join("img.vti"), dir.join("img_cut.vtp"));
    write_vti(&img, &WriteOptions::default(), File::create(&img_p).expect("c")).expect("w");
    let p_img = Plane::from_origin_normal([3.1, -0.4, 2.2], [2.0, 3.0, 6.0]).expect("p");
    write_vtp(
        &Slice::plane(p_img).execute(&img).expect("s"),
        &WriteOptions::default(),
        File::create(&img_v).expect("c"),
    )
    .expect("w");

    let ug = oracle_mixed_ug();
    let (ug_p, ug_v) = (dir.join("ug.vtu"), dir.join("ug_cut.vtp"));
    write_vtu(&ug, &WriteOptions::default(), File::create(&ug_p).expect("c")).expect("w");
    let p_ug = Plane::from_origin_normal([0.5, 2.0, 0.0], [1.0, 0.01, 0.02]).expect("p");
    write_vtp(
        &Slice::plane(p_ug).execute(&ug).expect("s"),
        &WriteOptions::default(),
        File::create(&ug_v).expect("c"),
    )
    .expect("w");

    let sphere = Contour::value(ScalarSource::Active(Association::Point), 0.0)
        .expect("c")
        .execute(&img)
        .expect("r");
    let (poly_p, poly_v) = (dir.join("poly.vtp"), dir.join("poly_cut.vtp"));
    write_vtp(&sphere, &WriteOptions::default(), File::create(&poly_p).expect("c")).expect("w");
    write_vtp(
        &Slice::plane(p_img).execute(&sphere).expect("s"),
        &WriteOptions::default(),
        File::create(&poly_v).expect("c"),
    )
    .expect("w");

    run_slice_vtk_batch(&[
        ("vti", &img_p, &img_v, p_img),
        ("vtu", &ug_p, &ug_v, p_ug),
        ("vtp", &poly_p, &poly_v, p_img),
    ]);
    check_lower_and_shared_hex_oracle(&dir);
}

const VTK_CLIP_COMPARE_SCRIPT: &str = r#"
import sys, vtk
for spec in sys.argv[1:]:
    kind, in_p, vis_p, mode, inv, ox, oy, oz, nx, ny, nz, val, chk = spec.split("|")
    r_in = {"vti": vtk.vtkXMLImageDataReader, "vtu": vtk.vtkXMLUnstructuredGridReader, "vtp": vtk.vtkXMLPolyDataReader}[kind]()
    r_in.SetFileName(in_p); r_in.Update()
    if kind == "vtp":
        f = vtk.vtkClipPolyData(); r_v = vtk.vtkXMLPolyDataReader()
    else:
        f = vtk.vtkTableBasedClipDataSet(); r_v = vtk.vtkXMLUnstructuredGridReader()
    f.SetInputData(r_in.GetOutput()); f.SetInsideOut(inv == "1")
    if mode == "plane":
        pl = vtk.vtkPlane(); pl.SetOrigin(float(ox), float(oy), float(oz)); pl.SetNormal(float(nx), float(ny), float(nz))
        f.SetClipFunction(pl)
    else:
        f.SetValue(float(val))
    f.Update(); ko = f.GetOutput()
    r_v.SetFileName(vis_p); r_v.Update(); vo = r_v.GetOutput()
    assert ko.GetPointData().GetNumberOfArrays() == vo.GetPointData().GetNumberOfArrays(), spec
    assert ko.GetCellData().GetNumberOfArrays() == vo.GetCellData().GetNumberOfArrays(), spec
    assert ko.GetFieldData().GetNumberOfArrays() == vo.GetFieldData().GetNumberOfArrays(), spec
    if chk in ("vol", "vol_curved") and vo.GetNumberOfCells() > 0:
        q1 = vtk.vtkCellSizeFilter(); q1.SetInputData(ko); q1.Update()
        q2 = vtk.vtkCellSizeFilter(); q2.SetInputData(vo); q2.Update()
        v1 = sum(q1.GetOutput().GetCellData().GetArray("Volume").GetTuple1(i) for i in range(ko.GetNumberOfCells()))
        v2 = sum(q2.GetOutput().GetCellData().GetArray("Volume").GetTuple1(i) for i in range(vo.GetNumberOfCells()))
        tol = 0.03 * max(v1, 1.0) if chk == "vol_curved" else 1e-4
        assert abs(v1 - v2) < tol, (spec, v1, v2)
        val_f = vtk.vtkCellValidator(); val_f.SetInputData(vo); val_f.Update()
        st = val_f.GetOutput().GetCellData().GetArray("ValidityState")
        bad = sum(1 for i in range(st.GetNumberOfTuples()) if int(st.GetTuple1(i)) != 0)
        assert bad == 0, (spec, "invalid_cells", bad)
        sf = vtk.vtkDataSetSurfaceFilter(); sf.SetInputData(vo); sf.Update()
        fe = vtk.vtkFeatureEdges(); fe.SetInputData(sf.GetOutput())
        fe.BoundaryEdgesOn(); fe.NonManifoldEdgesOn(); fe.FeatureEdgesOff(); fe.ManifoldEdgesOff(); fe.Update()
        assert fe.GetOutput().GetNumberOfCells() == 0, (spec, "open_edges", fe.GetOutput().GetNumberOfCells())
    elif chk == "area":
        q1 = vtk.vtkCellSizeFilter(); q1.SetInputData(ko); q1.Update()
        q2 = vtk.vtkCellSizeFilter(); q2.SetInputData(vo); q2.Update()
        a1 = sum(q1.GetOutput().GetCellData().GetArray("Area").GetTuple1(i) for i in range(ko.GetNumberOfCells()))
        a2 = sum(q2.GetOutput().GetCellData().GetArray("Area").GetTuple1(i) for i in range(vo.GetNumberOfCells()))
        assert abs(a1 - a2) < 1e-3, (spec, a1, a2)
    elif chk == "exact_pd":
        assert (ko.GetNumberOfVerts(), ko.GetNumberOfLines(), ko.GetNumberOfPolys(), ko.GetNumberOfStrips()) == (vo.GetNumberOfVerts(), vo.GetNumberOfLines(), vo.GetNumberOfPolys(), vo.GetNumberOfStrips()), spec
"#;

fn clip_spec_plane(
    kind: &str,
    in_p: &Path,
    vis_p: &Path,
    pl: Plane,
    inv: bool,
    chk: &str,
) -> (PathBuf, String) {
    let (o, n) = (pl.origin(), pl.normal());
    let spec = format!(
        "{kind}|{}|{}|plane|{}|{:.17e}|{:.17e}|{:.17e}|{:.17e}|{:.17e}|{:.17e}|0|{chk}",
        in_p.to_str().expect("u"),
        vis_p.to_str().expect("u"),
        u8::from(inv),
        o[0],
        o[1],
        o[2],
        n[0],
        n[1],
        n[2],
    );
    (vis_p.to_path_buf(), spec)
}

fn clip_spec_scalar(
    kind: &str,
    in_p: &Path,
    vis_p: &Path,
    val: f64,
    inv: bool,
    chk: &str,
) -> (PathBuf, String) {
    let spec = format!(
        "{kind}|{}|{}|scalar|{}|0|0|0|0|0|1|{:.17e}|{chk}",
        in_p.to_str().expect("u"),
        vis_p.to_str().expect("u"),
        u8::from(inv),
        val,
    );
    (vis_p.to_path_buf(), spec)
}

fn run_clip_vtk_batch(checks: &[(PathBuf, String)]) {
    let mut args = vec!["-I".to_owned(), "-c".to_owned(), VTK_CLIP_COMPARE_SCRIPT.to_owned()];
    for (vis_p, spec) in checks {
        let lines = oracle_lines(vis_p);
        assert!(!lines.iter().any(|l| l.starts_with("degenerate ")), "degenerate cells in {spec}");
        args.push(spec.clone());
    }
    let run =
        Command::new(root().join("out/vtk-venv/bin/python")).args(&args).output().expect("vtk");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_clip_matches_vtk_image_and_sdf() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("oracle_clip_img");
    std::fs::create_dir_all(&dir).expect("dir");
    let img = contour_sphere_fixture();
    let in_p = dir.join("img.vti");
    write_vti(&img, &WriteOptions::default(), File::create(&in_p).expect("c")).expect("w");

    let ob = Plane::from_origin_normal([1.7, 1.9, 2.1], [1.0, 1.3, 0.7]).expect("p");
    let bd = Plane::from_origin_normal([2.0, 0.0, 0.0], [1.0, 0.0, 0.0]).expect("b");
    let mut checks = Vec::new();
    for (tag, filter, spec_fn) in [
        (
            "ob_f",
            Clip::plane(ob),
            clip_spec_plane("vti", &in_p, &dir.join("ob_f.vtu"), ob, false, "vol"),
        ),
        (
            "ob_t",
            Clip::plane(ob).invert(true),
            clip_spec_plane("vti", &in_p, &dir.join("ob_t.vtu"), ob, true, "vol"),
        ),
        (
            "bd_f",
            Clip::plane(bd),
            clip_spec_plane("vti", &in_p, &dir.join("bd_f.vtu"), bd, false, "vol"),
        ),
        (
            "bd_t",
            Clip::plane(bd).invert(true),
            clip_spec_plane("vti", &in_p, &dir.join("bd_t.vtu"), bd, true, "vol"),
        ),
        (
            "sc_f",
            Clip::scalar(ScalarSource::Active(Association::Point), 0.0).expect("s"),
            clip_spec_scalar("vti", &in_p, &dir.join("sc_f.vtu"), 0.0, false, "vol_curved"),
        ),
        (
            "sc_t",
            Clip::scalar(ScalarSource::Active(Association::Point), 0.0).expect("s").invert(true),
            clip_spec_scalar("vti", &in_p, &dir.join("sc_t.vtu"), 0.0, true, "vol_curved"),
        ),
    ] {
        let out_p = dir.join(format!("{tag}.vtu"));
        write_vtu(
            &filter.execute(&img).expect("c"),
            &WriteOptions::default(),
            File::create(&out_p).expect("c"),
        )
        .expect("w");
        checks.push(spec_fn);
    }
    run_clip_vtk_batch(&checks);
}

fn oracle_clip_mixed_ug() -> UnstructuredGrid {
    let coords = [
        0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0,
        1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 2.0, 0.5, 0.0, 2.0, 0.5, 1.0, 0.5, 2.0, 0.5,
    ];
    let s_vals: Vec<f64> = coords
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| 0.8 * p[0] + 0.5 * p[1] - 0.4 * p[2] - 0.7)
        .collect();
    let pts = Points::new(DataArray::F64(Arc::from(coords))).expect("p");
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("s", 1, DataArray::F64(Arc::from(s_vals))).expect("s"));
    pd.set_active(Attribute::Scalars, si).expect("a");
    let mut cd = Attributes::new();
    let ci = cd.push(Array::new("cid", 1, DataArray::I32(Arc::from([10, 20, 30]))).expect("c"));
    cd.set_active(Attribute::Scalars, ci).expect("a");
    UnstructuredGrid::new(
        pts,
        CellArray::new(
            Arc::from([0, 8, 14, 19]),
            Arc::from([0, 1, 2, 3, 4, 5, 6, 7, 1, 8, 2, 5, 9, 6, 2, 3, 7, 6, 10]),
        )
        .expect("c"),
        Arc::from([CellType::Hexahedron, CellType::Wedge, CellType::Pyramid]),
    )
    .expect("ug")
    .with_point_data(pd)
    .expect("pd")
    .with_cell_data(cd)
    .expect("cd")
}

fn oracle_clip_poly_checks(dir: &Path, img: &ImageData) -> Vec<(PathBuf, String)> {
    let sphere = Contour::value(ScalarSource::Active(Association::Point), 0.0)
        .expect("c")
        .execute(img)
        .expect("r");
    let sp_p = dir.join("sp.vtp");
    write_vtp(&sphere, &WriteOptions::default(), File::create(&sp_p).expect("c")).expect("w");
    let u_pts = Points::new(DataArray::F64(Arc::from([
        0.0, 0.0, 0.0, 3.0, 0.0, 0.0, 3.0, 1.0, 0.0, 2.0, 1.0, 0.0, 2.0, 0.2, 0.0, 1.0, 0.2, 0.0,
        1.0, 1.0, 0.0, 0.0, 1.0, 0.0,
    ])))
    .expect("p");
    let u_pd = PolyData::new(
        u_pts,
        CellArray::empty(),
        CellArray::empty(),
        CellArray::new(Arc::from([0, 8]), Arc::from([0, 1, 2, 3, 4, 5, 6, 7])).expect("p"),
        CellArray::empty(),
    )
    .expect("pd");
    let u_p = dir.join("u.vtp");
    write_vtp(&u_pd, &WriteOptions::default(), File::create(&u_p).expect("c")).expect("w");

    let p_sp = Plane::from_origin_normal([2.2, 2.1, 2.3], [1.0, 2.0, 3.0]).expect("p");
    let p_u = Plane::from_origin_normal([0.0, 0.5, 0.0], [0.0, 1.0, 0.0]).expect("u");
    let mut out = Vec::new();
    for (tag, src_pd, in_path, pl, inv, chk) in [
        ("sp_f", &sphere, &sp_p, p_sp, false, "area"),
        ("sp_t", &sphere, &sp_p, p_sp, true, "area"),
        ("u_f", &u_pd, &u_p, p_u, false, "area"),
        ("u_t", &u_pd, &u_p, p_u, true, "area"),
    ] {
        let vp = dir.join(format!("{tag}.vtp"));
        write_vtp(
            &Clip::plane(pl).invert(inv).execute(src_pd).expect("c"),
            &WriteOptions::default(),
            File::create(&vp).expect("c"),
        )
        .expect("w");
        out.push(clip_spec_plane("vtp", in_path, &vp, pl, inv, chk));
    }
    out
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_clip_matches_vtk_unstructured_and_polydata() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("oracle_clip_mix");
    std::fs::create_dir_all(&dir).expect("dir");
    let ug = oracle_clip_mixed_ug();
    let ug_p = dir.join("ug.vtu");
    write_vtu(&ug, &WriteOptions::default(), File::create(&ug_p).expect("c")).expect("w");
    let p_ob = Plane::from_origin_normal([0.8, 0.6, 0.4], [1.0, 0.7, -0.5]).expect("p");
    let p_py = Plane::from_origin_normal([0.5, 1.5, 0.5], [0.0, -1.0, 0.0]).expect("y");
    let mut checks = Vec::new();
    for (tag, flt, spec) in [
        (
            "ug_ob_f",
            Clip::plane(p_ob),
            clip_spec_plane("vtu", &ug_p, &dir.join("ug_ob_f.vtu"), p_ob, false, "vol"),
        ),
        (
            "ug_ob_t",
            Clip::plane(p_ob).invert(true),
            clip_spec_plane("vtu", &ug_p, &dir.join("ug_ob_t.vtu"), p_ob, true, "vol"),
        ),
        (
            "ug_py_f",
            Clip::plane(p_py),
            clip_spec_plane("vtu", &ug_p, &dir.join("ug_py_f.vtu"), p_py, false, "vol"),
        ),
        (
            "ug_sc_f",
            Clip::scalar(ScalarSource::Active(Association::Point), 0.0).expect("s"),
            clip_spec_scalar("vtu", &ug_p, &dir.join("ug_sc_f.vtu"), 0.0, false, "vol"),
        ),
    ] {
        write_vtu(
            &flt.execute(&ug).expect("c"),
            &WriteOptions::default(),
            File::create(dir.join(format!("{tag}.vtu"))).expect("c"),
        )
        .expect("w");
        checks.push(spec);
    }
    checks.extend(oracle_clip_poly_checks(&dir, &contour_sphere_fixture()));
    run_clip_vtk_batch(&checks);
}

const VTK_GLYPH_COMPARE_SCRIPT: &str = r#"
import sys, vtk, numpy as np
from vtk.util import numpy_support
for spec in sys.argv[1:]:
    kind, in_p, src_p, vis_p, mode, vsrc, sf, prec = spec.split("|")
    r_in = {"vti": vtk.vtkXMLImageDataReader, "vtu": vtk.vtkXMLUnstructuredGridReader, "vtp": vtk.vtkXMLPolyDataReader}[kind]()
    r_in.SetFileName(in_p); r_in.Update(); in_ds = r_in.GetOutput()
    r_src = vtk.vtkXMLPolyDataReader(); r_src.SetFileName(src_p); r_src.Update(); src_pd = r_src.GetOutput()
    g = vtk.vtkGlyph3D()
    g.SetInputData(in_ds); g.SetSourceData(src_pd)
    g.SetScaleFactor(float(sf))
    g.SetScaleMode({"off": vtk.VTK_DATA_SCALING_OFF, "scalar": vtk.VTK_SCALE_BY_SCALAR, "vec": vtk.VTK_SCALE_BY_VECTOR}[mode])
    g.SetVectorMode({"vec": vtk.VTK_USE_VECTOR, "norm": vtk.VTK_USE_NORMAL, "none": vtk.VTK_VECTOR_ROTATION_OFF}[vsrc])
    g.SetOrient(vsrc != "none")
    g.SetOutputPointsPrecision(vtk.vtkAlgorithm.DOUBLE_PRECISION if prec == "f64" else vtk.vtkAlgorithm.DEFAULT_PRECISION)
    g.Update(); ko = g.GetOutput()
    r_v = vtk.vtkXMLPolyDataReader(); r_v.SetFileName(vis_p); r_v.Update(); vo = r_v.GetOutput()
    assert ko.GetNumberOfPoints() == vo.GetNumberOfPoints(), (spec, ko.GetNumberOfPoints(), vo.GetNumberOfPoints())
    assert ko.GetNumberOfPolys() == vo.GetNumberOfPolys(), (spec, ko.GetNumberOfPolys(), vo.GetNumberOfPolys())
    want_dt = vtk.VTK_FLOAT if prec == "f32" else vtk.VTK_DOUBLE
    assert vo.GetPoints().GetData().GetDataType() == want_dt, spec
    kp = numpy_support.vtk_to_numpy(ko.GetPoints().GetData())
    vp = numpy_support.vtk_to_numpy(vo.GetPoints().GetData())
    n_src = src_pd.GetNumberOfPoints()
    assert np.max(np.abs(kp[0::n_src] - vp[0::n_src])) < 1e-5, (spec, "apex mismatch")
    assert np.max(np.abs(np.array(ko.GetBounds()) - np.array(vo.GetBounds()))) < 1e-4, spec
    q1 = vtk.vtkCellSizeFilter(); q1.SetInputData(ko); q1.Update()
    q2 = vtk.vtkCellSizeFilter(); q2.SetInputData(vo); q2.Update()
    a1 = sum(q1.GetOutput().GetCellData().GetArray("Area").GetTuple1(i) for i in range(ko.GetNumberOfCells()))
    a2 = sum(q2.GetOutput().GetCellData().GetArray("Area").GetTuple1(i) for i in range(vo.GetNumberOfCells()))
    assert abs(a1 - a2) < 1e-4, (spec, a1, a2)
    ipd = in_ds.GetPointData()
    for k in range(ipd.GetNumberOfArrays()):
        name = ipd.GetArrayName(k)
        va = numpy_support.vtk_to_numpy(vo.GetPointData().GetArray(name))
        in_rep = np.repeat(numpy_support.vtk_to_numpy(ipd.GetArray(name)), n_src, axis=0)
        assert np.allclose(in_rep, va, atol=1e-5), (spec, name)
        k_arr = ko.GetPointData().GetArray(name)
        if k_arr is not None:
            assert np.allclose(numpy_support.vtk_to_numpy(k_arr), va, atol=1e-5), (spec, name)
"#;

fn oracle_cone_source() -> PolyData {
    let n = 8_usize;
    let mut flat = vec![1.0, 0.0, 0.0];
    for i in 0..n {
        let th = 2.0 * std::f64::consts::PI * f64::from(u32::try_from(i).expect("i"))
            / f64::from(u32::try_from(n).expect("n"));
        flat.extend_from_slice(&[0.0, 0.3 * th.cos(), 0.3 * th.sin()]);
    }
    let mut conn = Vec::with_capacity(n * 3);
    let mut off = vec![0_i64];
    for i in 0..n {
        let a = i64::try_from(1 + i).expect("a");
        let b = i64::try_from(1 + (i + 1) % n).expect("b");
        conn.extend_from_slice(&[0, a, b]);
        off.push(i64::try_from(conn.len()).expect("o"));
    }
    PolyData::new(
        Points::new(DataArray::F64(Arc::from(flat))).expect("p"),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::new(Arc::from(off), Arc::from(conn)).expect("c"),
        CellArray::empty(),
    )
    .expect("pd")
}

fn oracle_glyph_img_ug(dir: &Path) -> (PathBuf, PathBuf, ImageData, UnstructuredGrid) {
    let mut ipd = Attributes::new();
    let si =
        ipd.push(Array::new("s", 1, DataArray::F64(Arc::from([0.8, 1.2, 1.5, 2.0]))).expect("s"));
    let iv = [1.0, 2.0, 3.0, -1.0, 0.0, 0.0, 0.0, 1.0, 0.5, 0.0, 0.0, -2.0];
    let vi = ipd.push(Array::new("v", 3, DataArray::F64(Arc::from(iv))).expect("v"));
    ipd.set_active(Attribute::Scalars, si).expect("s");
    ipd.set_active(Attribute::Vectors, vi).expect("v");
    let img = ImageData::new([2, 2, 1], [1.0, -0.5, 0.2], [0.6, 0.8, 0.7])
        .expect("i")
        .with_point_data(ipd)
        .expect("pd");
    let img_p = dir.join("g_img.vti");
    write_vti(&img, &WriteOptions::default(), File::create(&img_p).expect("c")).expect("w");

    let mut upd = Attributes::new();
    let usi = upd.push(Array::new("s", 1, DataArray::F64(Arc::from([1.1, 0.7, 1.6]))).expect("s"));
    let uv = [1.0, 2.0, 3.0, -2.0, 0.0, 0.0, 0.0, -1.0, 1.5];
    let uni = upd.push(Array::new("n", 3, DataArray::F64(Arc::from(uv))).expect("n"));
    upd.set_active(Attribute::Scalars, usi).expect("s");
    upd.set_active(Attribute::Normals, uni).expect("n");
    let ug = UnstructuredGrid::new(
        Points::new(DataArray::F64(Arc::from([0.0, 0.0, 0.0, 3.0, 1.0, 0.0, 1.0, 4.0, 2.0])))
            .expect("p"),
        CellArray::empty(),
        Arc::from([]),
    )
    .expect("u")
    .with_point_data(upd)
    .expect("pd");
    let ug_p = dir.join("g_ug.vtu");
    write_vtu(&ug, &WriteOptions::default(), File::create(&ug_p).expect("c")).expect("w");
    (img_p, ug_p, img, ug)
}

fn oracle_glyph_pd(dir: &Path) -> (PathBuf, PolyData) {
    let mut ppd = Attributes::new();
    let pv = [1.0_f32, 0.0, 0.0, 0.0, 2.0, 1.0, 0.0, 0.0, 0.0];
    let pvi = ppd.push(Array::new("v", 3, DataArray::F32(Arc::from(pv))).expect("v"));
    ppd.set_active(Attribute::Vectors, pvi).expect("v");
    let pd = PolyData::new(
        Points::new(DataArray::F32(Arc::from([0.0_f32, 0.0, 0.0, 2.0, 1.0, -1.0, 4.0, 0.0, 0.0])))
            .expect("p"),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("p")
    .with_point_data(ppd)
    .expect("pd");
    let pd_p = dir.join("g_pd.vtp");
    write_vtp(&pd, &WriteOptions::default(), File::create(&pd_p).expect("c")).expect("w");
    (pd_p, pd)
}

fn glyph_oracle_spec(
    dir: &Path,
    src_p: &Path,
    out_name: &str,
    out_ds: &PolyData,
    meta: [&str; 6],
) -> String {
    let [kind, in_p, mode, vsrc, sf, prec] = meta;
    let vis_p = dir.join(out_name);
    write_vtp(out_ds, &WriteOptions::default(), File::create(&vis_p).expect("c")).expect("w");
    let lines = oracle_lines(&vis_p);
    assert!(!lines.iter().any(|l| l.starts_with("degenerate ")), "degenerate glyph in {out_name}");
    format!(
        "{kind}|{in_p}|{}|{}|{mode}|{vsrc}|{sf}|{prec}",
        src_p.to_str().expect("u"),
        vis_p.to_str().expect("u")
    )
}

fn build_glyph_specs(dir: &Path, src_p: &Path, cone: &PolyData) -> Vec<String> {
    let (img_p, ug_p, img, ug) = oracle_glyph_img_ug(dir);
    let (pd_p, pd) = oracle_glyph_pd(dir);
    let (ip, up, pp) =
        (img_p.to_str().expect("u"), ug_p.to_str().expect("u"), pd_p.to_str().expect("u"));
    let g_sc = Glyph::new(cone.clone())
        .orient(Some(VectorSource::ActiveVectors))
        .scale_mode(ScaleMode::Scalar(ScalarSource::Active(Association::Point)))
        .scale_factor(1.5)
        .expect("s");
    let g_vm = Glyph::new(cone.clone())
        .orient(Some(VectorSource::ActiveVectors))
        .scale_mode(ScaleMode::VectorMagnitude)
        .scale_factor(0.4)
        .expect("s");
    let g_nm = Glyph::new(cone.clone())
        .orient(Some(VectorSource::ActiveNormals))
        .scale_mode(ScaleMode::Scalar(ScalarSource::Active(Association::Point)));
    let g_off = Glyph::new(cone.clone())
        .orient(Some(VectorSource::ActiveVectors))
        .scale_factor(2.0)
        .expect("s");
    let run = |name, ds: &PolyData, meta| glyph_oracle_spec(dir, src_p, name, ds, meta);
    vec![
        run(
            "img_sc.vtp",
            &g_sc.execute(&img).expect("e"),
            ["vti", ip, "scalar", "vec", "1.5", "f64"],
        ),
        run("img_vm.vtp", &g_vm.execute(&img).expect("e"), ["vti", ip, "vec", "vec", "0.4", "f64"]),
        run(
            "ug_nm.vtp",
            &g_nm.execute(&ug).expect("e"),
            ["vtu", up, "scalar", "norm", "1.0", "f64"],
        ),
        run("pd_off.vtp", &g_off.execute(&pd).expect("e"), ["vtp", pp, "off", "vec", "2.0", "f32"]),
    ]
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_glyph_matches_vtk_datasets() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("oracle_glyph");
    std::fs::create_dir_all(&dir).expect("dir");
    let cone = oracle_cone_source();
    let src_p = dir.join("cone.vtp");
    write_vtp(&cone, &WriteOptions::default(), File::create(&src_p).expect("c")).expect("w");
    let mut args = vec!["-I".to_owned(), "-c".to_owned(), VTK_GLYPH_COMPARE_SCRIPT.to_owned()];
    args.extend(build_glyph_specs(&dir, &src_p, &cone));
    let run =
        Command::new(root().join("out/vtk-venv/bin/python")).args(&args).output().expect("vtk");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
}

fn oracle_hex(bytes: impl IntoIterator<Item = u8>) -> String {
    let text: String = bytes.into_iter().map(|b| format!("{b:02x}")).collect();
    if text.is_empty() { "-".to_owned() } else { text }
}

fn oracle_f64s(values: [f64; 3]) -> String {
    oracle_hex(values.iter().flat_map(|v| v.to_le_bytes()))
}

fn sparse_oracle_block_lines(
    place: &str,
    name: &str,
    arr_name: &str,
    cells_axis: usize,
    origin: [f64; 3],
    spacing: [f64; 3],
    values: &[f32],
) -> Vec<String> {
    let pts = cells_axis + 1;
    let id = oracle_hex(
        [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0_f64].iter().flat_map(|v| v.to_le_bytes()),
    );
    let raw = oracle_hex(values.iter().flat_map(|v| v.to_le_bytes()));
    let aname = oracle_hex(arr_name.bytes());
    vec![
        format!("block {place} {} vtkImageData", oracle_hex(name.bytes())),
        "kind vtkImageData".to_owned(),
        format!("points {}", pts * pts * pts),
        format!("cells {}", cells_axis * cells_axis * cells_axis),
        format!(
            "image 0,{cells_axis},0,{cells_axis},0,{cells_axis} {} {} {id}",
            oracle_f64s(origin),
            oracle_f64s(spacing),
        ),
        format!("array cell {aname} Float32 1 {} {raw}", values.len()),
        format!("active cell Scalars {aname}"),
    ]
}

fn sparse_oracle_expected(
    sv: &SparseVolume,
    arr_name: &str,
    origin: [f64; 3],
    voxel_size: f64,
    include_tiles: bool,
) -> Vec<String> {
    let w = |o: [i32; 3]| [0, 1, 2].map(|a| origin[a] + f64::from(o[a]) * voxel_size);
    let mut lines = vec![
        "kind vtkMultiBlockDataSet".to_owned(),
        format!("block 0 {} multiblock", oracle_hex(*b"leaves")),
    ];
    for (n, &lo) in sv.leaves().iter().enumerate() {
        let leaf = sv.leaf(n).expect("leaf");
        lines.extend(sparse_oracle_block_lines(
            &format!("0/{n}"),
            &format!("leaf {n}"),
            arr_name,
            8,
            w(lo),
            [voxel_size; 3],
            leaf,
        ));
    }
    lines.push(format!("block 1 {} multiblock", oracle_hex(*b"tiles")));
    if include_tiles {
        for (n, t) in sv.tiles().iter().enumerate() {
            lines.extend(sparse_oracle_block_lines(
                &format!("1/{n}"),
                &format!("tile {n}"),
                arr_name,
                1,
                w(t.origin()),
                [f64::from(t.edge()) * voxel_size; 3],
                &[t.value()],
            ));
        }
    }
    lines
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_sparse_to_blocks_matches_vtk_vtm() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("oracle_sparse_blocks");
    std::fs::create_dir_all(&dir).expect("dir");
    let leaf_origins = vec![[8, -16, 0], [0, 8, -24], [-8, 0, 16]];
    let vals: Vec<f32> = (0..leaf_origins.len() * LEAF_VALUES)
        .map(|i| f32::from(u16::try_from(i).expect("i")) * 0.125 - 12.0)
        .collect();
    let tiles = vec![
        Tile::new([16, -8, 24], 8, -3.5).expect("t0"),
        Tile::new([32, 0, -16], 16, 7.25).expect("t1"),
        Tile::new([64, -32, 0], 32, 0.5).expect("t2"),
    ];
    let sv = SparseVolume::new(5.0, leaf_origins, Arc::from(vals), tiles).expect("sv");

    let p0 = dir.join("default.vtm");
    let mb0 = SparseToBlocks::new("density").execute(&sv).expect("ok");
    write_vtm(&mb0, &WriteOptions::default(), &p0).expect("w");
    assert_eq!(oracle_lines(&p0), sparse_oracle_expected(&sv, "density", [0.0; 3], 1.0, true));

    let p1 = dir.join("scaled_no_tiles.vtm");
    let org = [1.5, -2.5, 4.0];
    let mb1 = SparseToBlocks::new("temp")
        .origin(org)
        .expect("o")
        .voxel_size(0.25)
        .expect("v")
        .include_tiles(false)
        .execute(&sv)
        .expect("ok");
    write_vtm(&mb1, &WriteOptions::default(), &p1).expect("w");
    assert_eq!(oracle_lines(&p1), sparse_oracle_expected(&sv, "temp", org, 0.25, false));
}
