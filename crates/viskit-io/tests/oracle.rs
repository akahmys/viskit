//! Oracle tier: VTK reads back what `write_vtu` writes with the same values, by bits
//! (docs/formats.md §2, TESTING.md T13, ADR-0010). The gate runs these with `--ignored`.

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use viskit_core::{Array, Attribute, Attributes, DataArray, UnstructuredGrid};
use viskit_io::write_vtu;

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

fn attribute_lines(place: &str, attributes: &Attributes, lines: &mut Vec<String>) {
    lines.extend(attributes.arrays().iter().map(|array| array_line(place, array)));
    if place == "field" {
        return;
    }
    let roles = [
        (Attribute::Scalars, "Scalars"),
        (Attribute::Vectors, "Vectors"),
        (Attribute::Normals, "Normals"),
        (Attribute::TCoords, "TCoords"),
        (Attribute::Tensors, "Tensors"),
    ];
    for (attribute, xml) in roles {
        if let Some(array) = attributes.active(attribute) {
            lines.push(format!("active {place} {xml} {}", hex(array.name().as_bytes())));
        }
    }
}

/// What `vtk_oracle.py` prints for `grid` read back as written, worked out from the grid.
fn expected(grid: &UnstructuredGrid) -> Vec<String> {
    let ints =
        |values: &[i64]| hex(&values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
    let points = grid.points().data();
    let types: Vec<u8> = grid.types().iter().map(|t| t.id()).collect();
    let mut lines = vec![
        "kind vtkUnstructuredGrid".to_owned(),
        format!("points {}", grid.n_points()),
        format!("cells {}", grid.n_cells()),
        format!(
            "array points {} {} 3 {} {}",
            hex(b"Points"),
            points.element_type(),
            grid.n_points(),
            hex(&le_bytes(points))
        ),
        format!(
            "array connectivity - Int64 1 {} {}",
            grid.cells().connectivity().len(),
            ints(grid.cells().connectivity())
        ),
        format!("array offsets - Int64 1 {} {}", grid.n_cells() + 1, ints(grid.cells().offsets())),
        format!("array types - UInt8 1 {} {}", grid.n_cells(), hex(&types)),
    ];
    attribute_lines("point", grid.point_data(), &mut lines);
    attribute_lines("cell", grid.cell_data(), &mut lines);
    attribute_lines("field", grid.field_data(), &mut lines);
    lines
}

/// Writes `grid` as `name`, has VTK read it, and compares what VTK read with the grid.
fn read_back_by_vtk(grid: &UnstructuredGrid, name: &str) {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let file = std::fs::File::create(&path).expect("create");
    write_vtu(grid, file).expect("write");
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
    assert_eq!(lines, expected(grid));
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_every_element_type_and_attribute() {
    read_back_by_vtk(&common::mixed(), "mixed.vtu");
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_every_linear_cell_type() {
    read_back_by_vtk(&common::every_cell_type(), "cells.vtu");
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_an_empty_grid() {
    read_back_by_vtk(&common::empty(), "empty.vtu");
}
