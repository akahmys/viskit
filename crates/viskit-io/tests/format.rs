//! Format tier: the same dataset gives the same bytes (docs/formats.md §2).

mod common;

use std::fs;
use std::path::Path;

use viskit_io::{Compression, WriteOptions, write_vti, write_vtm, write_vtp, write_vtu};

/// Writes twice by `write`, and checks that both give the same bytes, a whole file.
fn twice(write: impl Fn(&mut Vec<u8>)) {
    let (mut first, mut second) = (Vec::new(), Vec::new());
    write(&mut first);
    write(&mut second);
    assert_eq!(first, second);
    assert!(first.ends_with(b"\n  </AppendedData>\n</VTKFile>\n"));
}

#[test]
fn the_same_grid_gives_the_same_bytes() {
    for grid in [common::mixed(), common::every_cell_type(), common::empty()] {
        twice(|out| write_vtu(&grid.clone(), &WriteOptions::default(), out).expect("write"));
    }
}

#[test]
fn the_same_polygonal_data_or_image_gives_the_same_bytes() {
    for data in [common::poly(), common::empty_poly()] {
        twice(|out| write_vtp(&data.clone(), &WriteOptions::default(), out).expect("write"));
    }
    for image in [common::image(), common::flat_image(), common::empty_image()] {
        twice(|out| write_vti(&image.clone(), &WriteOptions::default(), out).expect("write"));
    }
}

#[test]
fn the_same_dataset_compressed_gives_the_same_bytes() {
    for compression in [Compression::Zlib, Compression::Lz4] {
        let options = WriteOptions::default().compression(compression);
        for grid in [common::mixed(), common::every_cell_type(), common::empty(), common::large()] {
            twice(|out| write_vtu(&grid, &options, out).expect("write"));
        }
        for data in [common::poly(), common::empty_poly()] {
            twice(|out| write_vtp(&data, &options, out).expect("write"));
        }
        for image in [common::image(), common::flat_image(), common::empty_image()] {
            twice(|out| write_vti(&image, &options, out).expect("write"));
        }
    }
}

/// Every file under `dir`, by its path from `dir`, with its bytes.
fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(at) = stack.pop() {
        for entry in fs::read_dir(&at).expect("read dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let name = path.strip_prefix(dir).expect("under").to_string_lossy().into_owned();
                out.push((name, fs::read(&path).expect("read")));
            }
        }
    }
    out.sort();
    out
}

#[test]
fn the_same_tree_gives_the_same_files() {
    for (compression, name) in [(Compression::None, "none"), (Compression::Zlib, "zlib")] {
        let options = WriteOptions::default().compression(compression);
        let written: Vec<_> = ["first", "second"]
            .iter()
            .map(|time| {
                let dir =
                    Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("same-{name}-{time}"));
                fs::create_dir_all(&dir).expect("directory");
                write_vtm(&common::tree(), &options, dir.join("tree.vtm")).expect("write");
                files(&dir)
            })
            .collect();
        assert_eq!(written[0].len(), 6, "the .vtm and its 5 datasets");
        assert_eq!(written[0], written[1]);
    }
}
