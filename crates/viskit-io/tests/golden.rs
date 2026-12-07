//! Oracle tier, golden files: every file VTK 9.7.2 wrote under `tests/data/` is read by
//! viskit with the values VTK reads from it, by bits, as the `.oracle` file beside it
//! records (docs/formats.md §7, TESTING.md T13, ADR-0010). Not ignored: it needs no VTK.

mod lines;

use std::fs;
use std::path::{Path, PathBuf};

use lines::{grid_lines, image_lines, poly_lines, tree_lines};
use viskit_core::DataObject;
use viskit_io::{Error, ReadOptions, read_vti, read_vtk, read_vtm, read_vtp, read_vtu};

/// A limit far above any golden file's needs.
const LIMIT: u64 = 1 << 26;

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

/// The golden files whose names start with `prefix`, sorted.
fn golden(prefix: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(data())
        .expect("tests/data")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|e| e != "oracle"))
        .filter(|path| path.file_name().is_some_and(|n| n.to_string_lossy().starts_with(prefix)))
        .collect();
    files.sort();
    files
}

/// What VTK read from `path`, its `.oracle` file's lines after the first.
fn expected(path: &Path) -> Vec<String> {
    let mut oracle = path.as_os_str().to_owned();
    oracle.push(".oracle");
    let text = fs::read_to_string(&oracle).expect("the file's .oracle");
    let mut lines = text.lines();
    let first = lines.next().expect("a first line");
    assert!(first.starts_with("# written by scripts/audit/vtk_golden.py with VTK "), "{first}");
    lines.map(str::to_owned).collect()
}

/// Reads each golden file of `prefix` by `read`, and compares its lines with VTK's; at
/// least `count` files.
fn each(prefix: &str, count: usize, read: impl Fn(&[u8]) -> Result<Vec<String>, Error>) {
    each_path(prefix, count, |path| read(&fs::read(path).expect("read")));
}

/// Reads each golden file of `prefix` by `read`, given its path, and compares its lines
/// with VTK's; at least `count` files.
fn each_path(prefix: &str, count: usize, read: impl Fn(&Path) -> Result<Vec<String>, Error>) {
    let files = golden(prefix);
    assert!(files.len() >= count, "{prefix}: {} files", files.len());
    for path in files {
        let lines = read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(lines, expected(&path), "{}", path.display());
    }
}

#[test]
fn every_golden_grid_is_read_as_vtk_reads_it() {
    let options = ReadOptions::new(LIMIT);
    each("grid-", 23, |bytes| Ok(grid_lines(&read_vtu(bytes, &options)?)));
}

#[test]
fn every_golden_grid_of_two_pieces_is_read_as_vtk_reads_it() {
    let options = ReadOptions::new(LIMIT);
    each("pieces-", 4, |bytes| Ok(grid_lines(&read_vtu(bytes, &options)?)));
}

#[test]
fn every_golden_polygonal_data_is_read_as_vtk_reads_it() {
    let options = ReadOptions::new(LIMIT);
    each("poly-", 23, |bytes| Ok(poly_lines(&read_vtp(bytes, &options)?)));
}

#[test]
fn every_golden_image_is_read_as_vtk_reads_it() {
    let options = ReadOptions::new(LIMIT);
    each("image-", 22, |bytes| Ok(image_lines(&read_vti(bytes, &options)?)));
}

#[test]
fn every_golden_tree_is_read_as_vtk_reads_it() {
    let options = ReadOptions::new(LIMIT);
    each_path("tree-", 2, |path| Ok(tree_lines(&read_vtm(path, &options)?)));
}

#[test]
fn every_golden_legacy_vtk_is_read_as_vtk_reads_it() {
    let options = ReadOptions::new(LIMIT);
    each("legacy-", 8, |bytes| {
        Ok(match read_vtk(bytes, &options)? {
            DataObject::Unstructured(g) => grid_lines(&g),
            DataObject::Poly(p) => poly_lines(&p),
            DataObject::Image(i) => {
                let mut l = image_lines(&i);
                if let Some(first) = l.first_mut() {
                    *first = "kind vtkStructuredPoints".to_owned();
                }
                l
            }
            DataObject::Multi(_) | DataObject::Sparse(_) => Vec::new(),
        })
    });
}
