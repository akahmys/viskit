//! Format tier: the same grid gives the same bytes (docs/formats.md §2).

mod common;

use viskit_io::write_vtu;

#[test]
fn the_same_grid_gives_the_same_bytes() {
    for grid in [common::mixed(), common::every_cell_type(), common::empty()] {
        let mut first = Vec::new();
        write_vtu(&grid, &mut first).expect("write");
        let mut second = Vec::new();
        write_vtu(&grid.clone(), &mut second).expect("write");
        assert_eq!(first, second);
        assert!(first.ends_with(b"\n  </AppendedData>\n</VTKFile>\n"));
    }
}
