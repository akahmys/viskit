//! Each path through the `unsafe` code of `viskit-io`'s dependencies, on a dataset of a
//! few cells, for Miri (TESTING.md T7): `memchr`'s, which `roxmltree` takes while it parses
//! (ADR-0013). Run on one thread, under Stacked Borrows, as TESTING.md §3 says.

use std::sync::Arc;

use viskit_core::{CellArray, CellType, DataArray, Points, UnstructuredGrid};
use viskit_io::{Compression, ReadOptions, WriteOptions, read_vtp, read_vtu, write_vtu};

const LIMIT: u64 = 1 << 24;

#[test]
fn miri_a_file_of_each_encoding_is_parsed_and_read() {
    let options = ReadOptions::new(LIMIT);
    let points =
        Points::new(DataArray::F32(Arc::from([0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0])));
    let cells = CellArray::new(Arc::from([0, 3]), Arc::from([0, 1, 2])).expect("cells");
    let grid =
        UnstructuredGrid::new(points.expect("points"), cells, Arc::from([CellType::Triangle]))
            .expect("grid");
    for compression in [Compression::None, Compression::Zlib, Compression::Lz4] {
        let mut file = Vec::new();
        write_vtu(&grid, &WriteOptions::default().compression(compression), &mut file)
            .expect("write");
        assert_eq!(read_vtu(&file[..], &options).expect("read"), grid);
    }
    // VTK's own, ascii and base64, whose text the parser walks at length.
    let ascii = include_bytes!("data/grid-ascii.vtu");
    assert_eq!(read_vtu(&ascii[..], &options).expect("read").n_cells(), 3);
    let base64 = include_bytes!("data/poly-base64-u32-zlib.vtp");
    assert_eq!(read_vtp(&base64[..], &options).expect("read").n_cells(), 5);
}
