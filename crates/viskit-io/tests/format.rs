//! Format tier: the same dataset gives the same bytes (docs/formats.md §2).

mod common;

use viskit_io::{write_vti, write_vtp, write_vtu};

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
        twice(|out| write_vtu(&grid.clone(), out).expect("write"));
    }
}

#[test]
fn the_same_polygonal_data_or_image_gives_the_same_bytes() {
    for data in [common::poly(), common::empty_poly()] {
        twice(|out| write_vtp(&data.clone(), out).expect("write"));
    }
    for image in [common::image(), common::flat_image(), common::empty_image()] {
        twice(|out| write_vti(&image.clone(), out).expect("write"));
    }
}
