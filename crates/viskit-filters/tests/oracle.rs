//! Oracle tier: bit-exact comparison of `Threshold` against VTK 9.7.2's `vtkThreshold`
//! via `scripts/audit/vtk_oracle.py` (TESTING.md T13, ADR-0029).

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use viskit_core::{
    Array, Association, Attribute, Attributes, CellArray, CellType, DataArray, ImageData, Points,
    UnstructuredGrid,
};
use viskit_filters::{Filter, PointMode, ScalarSource, Threshold};
use viskit_io::{WriteOptions, write_vti, write_vtu};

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
