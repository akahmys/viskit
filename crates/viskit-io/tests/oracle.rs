//! Oracle tier: VTK reads back what `write_vtu`, `write_vtp`, `write_vti` and `write_vtm`
//! write, compressed or not, with the same values, by bits (docs/formats.md §2 to §6,
//! TESTING.md T13, ADR-0010). The gate runs these with `--ignored`.

mod common;
mod lines;

use std::path::{Path, PathBuf};
use std::process::Command;

use lines::{grid_lines, image_lines, poly_lines, tree_lines};
use viskit_core::{ImageData, MultiBlock, PolyData, UnstructuredGrid};
use viskit_io::{Compression, Error, WriteOptions, write_vti, write_vtm, write_vtp, write_vtu};

/// The repository's root: the crate is `crates/viskit-io`.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("root").to_path_buf()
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
    compare(&path, &expected);
}

/// Has VTK read `path`, and compares what it read with `expected`.
fn compare(path: &Path, expected: &[String]) {
    let root = root();
    let read = Command::new(root.join("out/vtk-venv/bin/python"))
        .arg("-I")
        .arg(root.join("scripts/audit/vtk_oracle.py"))
        .arg(path)
        .output()
        .expect("VTK's Python, installed as TESTING.md §3 says");
    let stdout = String::from_utf8(read.stdout).expect("utf-8");
    assert!(read.status.success(), "{stdout}{}", String::from_utf8_lossy(&read.stderr));
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines, expected);
}

fn tree_by(tree: &MultiBlock, name: &str, options: &WriteOptions) {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    write_vtm(tree, options, &path).expect("write");
    compare(&path, &tree_lines(tree));
}

fn grid_by(grid: &UnstructuredGrid, name: &str, options: &WriteOptions) {
    read_back_by_vtk(name, |file| write_vtu(grid, options, file), grid_lines(grid));
}

fn poly_by(data: &PolyData, name: &str, options: &WriteOptions) {
    read_back_by_vtk(name, |file| write_vtp(data, options, file), poly_lines(data));
}

fn image_by(image: &ImageData, name: &str, options: &WriteOptions) {
    read_back_by_vtk(name, |file| write_vti(image, options, file), image_lines(image));
}

fn grid(grid: &UnstructuredGrid, name: &str) {
    grid_by(grid, name, &WriteOptions::default());
}

fn poly(data: &PolyData, name: &str) {
    poly_by(data, name, &WriteOptions::default());
}

fn image(image: &ImageData, name: &str) {
    image_by(image, name, &WriteOptions::default());
}

/// Every dataset the tests build, compressed by `compression`, each file's name prefixed by
/// `prefix`.
fn every_dataset_compressed(compression: Compression, prefix: &str) {
    let options = WriteOptions::default().compression(compression);
    let grids = [
        (common::mixed(), "mixed"),
        (common::every_cell_type(), "cells"),
        (common::empty(), "empty"),
        (common::large(), "large"),
    ];
    for (data, name) in grids {
        grid_by(&data, &format!("{prefix}-{name}.vtu"), &options);
    }
    for (data, name) in [(common::poly(), "poly"), (common::empty_poly(), "empty")] {
        poly_by(&data, &format!("{prefix}-{name}.vtp"), &options);
    }
    let images = [
        (common::image(), "image"),
        (common::flat_image(), "flat"),
        (common::empty_image(), "empty"),
    ];
    for (data, name) in images {
        image_by(&data, &format!("{prefix}-{name}.vti"), &options);
    }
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

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_a_grid_of_many_pieces() {
    grid(&common::large(), "large.vtu");
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_every_dataset_compressed_by_zlib() {
    every_dataset_compressed(Compression::Zlib, "zlib");
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_every_dataset_compressed_by_lz4() {
    every_dataset_compressed(Compression::Lz4, "lz4");
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_a_tree_of_every_kind_of_dataset() {
    tree_by(&common::tree(), "tree.vtm", &WriteOptions::default());
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_an_empty_tree() {
    tree_by(&MultiBlock::new(), "empty.vtm", &WriteOptions::default());
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_a_tree_compressed() {
    for (compression, name) in
        [(Compression::Zlib, "zlib-tree.vtm"), (Compression::Lz4, "lz4-tree.vtm")]
    {
        tree_by(&common::tree(), name, &WriteOptions::default().compression(compression));
    }
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_every_golden_file_is_still_what_vtk_reads() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let mut checked = 0;
    for entry in std::fs::read_dir(data).expect("tests/data") {
        let path = entry.expect("entry").path();
        // A tree's datasets lie in a directory beside its `.vtm`, checked through it.
        if path.is_dir() || path.extension().is_some_and(|e| e == "oracle") {
            continue;
        }
        let mut oracle = path.as_os_str().to_owned();
        oracle.push(".oracle");
        let text = std::fs::read_to_string(&oracle).expect("the file's .oracle");
        let expected: Vec<String> = text.lines().skip(1).map(str::to_owned).collect();
        compare(&path, &expected);
        checked += 1;
    }
    assert!(checked >= 74, "{checked} golden files");
}
