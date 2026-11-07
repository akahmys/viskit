//! Oracle tier: VTK reads back what `write_vtu`, `write_vtp` and `write_vti` write with the
//! same values, by bits (docs/formats.md §2 to §5, TESTING.md T13, ADR-0010). The gate runs
//! these with `--ignored`.

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use viskit_core::{
    Array, Attribute, Attributes, CellArray, DataArray, ImageData, Points, PolyData,
    UnstructuredGrid,
};
use viskit_io::{Error, write_vti, write_vtp, write_vtu};

/// The repository's root: the crate is `crates/viskit-io`.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("root").to_path_buf()
}

fn hex(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return "-".to_owned();
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn le_bytes(data: &DataArray) -> Vec<u8> {
    match data {
        DataArray::F32(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        DataArray::F64(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        DataArray::I8(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        DataArray::I16(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        DataArray::I32(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        DataArray::I64(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        DataArray::U8(v) => v.to_vec(),
        DataArray::U16(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        DataArray::U32(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        DataArray::U64(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
    }
}

fn ints(values: &[i64]) -> String {
    hex(&values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>())
}

fn floats(values: &[f64]) -> String {
    hex(&values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>())
}

fn array_line(place: &str, array: &Array) -> String {
    let data = array.data();
    format!(
        "array {place} {} {} {} {} {}",
        hex(array.name().as_bytes()),
        data.element_type(),
        array.components(),
        array.tuples(),
        hex(&le_bytes(data)),
    )
}

fn points_line(points: &Points) -> String {
    let data = points.data();
    let (kind, n) = (data.element_type(), points.len());
    format!("array points {} {kind} 3 {n} {}", hex(b"Points"), hex(&le_bytes(data)))
}

/// The lines of `vtk_oracle.py` for a cell array held as `place`, offsets with their 0.
fn cell_lines(place: &str, cells: &CellArray) -> [String; 2] {
    let connectivity = cells.connectivity();
    [
        format!(
            "array {place}connectivity - Int64 1 {} {}",
            connectivity.len(),
            ints(connectivity)
        ),
        format!("array {place}offsets - Int64 1 {} {}", cells.len() + 1, ints(cells.offsets())),
    ]
}

/// The arrays of the point, cell and field data, and the active ones of the first two.
fn data_lines(point: &Attributes, cell: &Attributes, field: &Attributes) -> Vec<String> {
    let roles = [
        (Attribute::Scalars, "Scalars"),
        (Attribute::Vectors, "Vectors"),
        (Attribute::Normals, "Normals"),
        (Attribute::TCoords, "TCoords"),
        (Attribute::Tensors, "Tensors"),
    ];
    let mut lines = Vec::new();
    for (place, attributes) in [("point", point), ("cell", cell), ("field", field)] {
        lines.extend(attributes.arrays().iter().map(|array| array_line(place, array)));
        for (attribute, xml) in roles.iter().filter(|_| place != "field") {
            if let Some(array) = attributes.active(*attribute) {
                lines.push(format!("active {place} {xml} {}", hex(array.name().as_bytes())));
            }
        }
    }
    lines
}

fn grid_lines(grid: &UnstructuredGrid) -> Vec<String> {
    let types: Vec<u8> = grid.types().iter().map(|t| t.id()).collect();
    let mut lines = vec![
        "kind vtkUnstructuredGrid".to_owned(),
        format!("points {}", grid.n_points()),
        format!("cells {}", grid.n_cells()),
        points_line(grid.points()),
    ];
    lines.extend(cell_lines("", grid.cells()));
    lines.push(format!("array types - UInt8 1 {} {}", grid.n_cells(), hex(&types)));
    lines.extend(data_lines(grid.point_data(), grid.cell_data(), grid.field_data()));
    lines
}

fn poly_lines(data: &PolyData) -> Vec<String> {
    let mut lines = vec![
        "kind vtkPolyData".to_owned(),
        format!("points {}", data.n_points()),
        format!("cells {}", data.n_cells()),
        points_line(data.points()),
    ];
    let kinds = [
        ("verts-", data.verts()),
        ("lines-", data.lines()),
        ("polys-", data.polys()),
        ("strips-", data.strips()),
    ];
    for (place, cells) in kinds {
        lines.extend(cell_lines(place, cells));
    }
    lines.extend(data_lines(data.point_data(), data.cell_data(), data.field_data()));
    lines
}

fn image_lines(image: &ImageData) -> Vec<String> {
    let extent: Vec<String> = image
        .dimensions()
        .iter()
        .flat_map(|&n| ["0".to_owned(), (i64::try_from(n).expect("small") - 1).to_string()])
        .collect();
    let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let mut lines = vec![
        "kind vtkImageData".to_owned(),
        format!("points {}", image.n_points()),
        format!("cells {}", image.n_cells()),
        format!(
            "image {} {} {} {}",
            extent.join(","),
            floats(&image.origin()),
            floats(&image.spacing()),
            floats(&identity),
        ),
    ];
    lines.extend(data_lines(image.point_data(), image.cell_data(), image.field_data()));
    lines
}

/// Writes a file named `name` by `write`, has VTK read it, and compares what VTK read with
/// `expected`.
fn read_back_by_vtk(
    name: &str,
    write: impl FnOnce(std::fs::File) -> Result<(), Error>,
    expected: Vec<String>,
) {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    write(std::fs::File::create(&path).expect("create")).expect("write");
    let root = root();
    let read = Command::new(root.join("out/vtk-venv/bin/python"))
        .arg("-I")
        .arg(root.join("scripts/audit/vtk_oracle.py"))
        .arg(&path)
        .output()
        .expect("VTK's Python, installed as TESTING.md §3 says");
    let stdout = String::from_utf8(read.stdout).expect("utf-8");
    assert!(read.status.success(), "{stdout}{}", String::from_utf8_lossy(&read.stderr));
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines, expected);
}

fn grid(grid: &UnstructuredGrid, name: &str) {
    read_back_by_vtk(name, |file| write_vtu(grid, file), grid_lines(grid));
}

fn poly(data: &PolyData, name: &str) {
    read_back_by_vtk(name, |file| write_vtp(data, file), poly_lines(data));
}

fn image(image: &ImageData, name: &str) {
    read_back_by_vtk(name, |file| write_vti(image, file), image_lines(image));
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_every_element_type_and_attribute() {
    grid(&common::mixed(), "mixed.vtu");
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_every_linear_cell_type() {
    grid(&common::every_cell_type(), "cells.vtu");
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_an_empty_grid() {
    grid(&common::empty(), "empty.vtu");
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_polygonal_data_of_every_kind_of_cell() {
    poly(&common::poly(), "poly.vtp");
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_empty_polygonal_data() {
    poly(&common::empty_poly(), "empty.vtp");
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_an_image_of_awkward_origin_and_spacing() {
    image(&common::image(), "image.vti");
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_a_flat_image() {
    image(&common::flat_image(), "flat.vti");
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_an_empty_image() {
    image(&common::empty_image(), "empty.vti");
}
