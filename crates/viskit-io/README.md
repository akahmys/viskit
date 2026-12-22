# viskit-io

VTK's file formats for viskit's datasets. What is read and written, byte by byte, is in
viskit's docs/formats.md; VTK reads back what this crate writes with the same values.

- [`write_vtu`] writes an `UnstructuredGrid` as VTK's XML `.vtu`, [`write_vtp`] a
  `PolyData` as `.vtp`, and [`write_vti`] an `ImageData` as `.vti`: appended raw data,
  `UInt64` headers, little-endian, compressed by zlib or LZ4 or not, as [`WriteOptions`]
  say. [`write_vtm`] writes a `MultiBlock` as `.vtm`, each dataset in a file of its own
  beside it. The same dataset and options give the same bytes.
- [`read_vtu`], [`read_vtp`] and [`read_vti`] read them back from what VTK writes, in every
  encoding, header width, byte order and compression docs/formats.md §7 lists, making no
  more bytes from a file than the limit [`ReadOptions`] sets; [`read_vtm`] reads a
  `MultiBlock` and each dataset's file beside it, under one limit for them all.
- [`read_pvtu`], [`read_pvtp`] and [`read_pvti`] read VTK parallel XML piece collections
  into `MultiBlock` (docs/formats.md §9), and [`read_vtk`] reads legacy `.vtk` files
  (ASCII and big-endian binary, v2.0 to v5.1, docs/formats.md §10), all under the same
  allocation limit.

```rust
use std::sync::Arc;
use viskit_core::{CellArray, CellType, DataArray, Points, UnstructuredGrid};
use viskit_io::{Compression, WriteOptions};

let points = Points::new(DataArray::F64(Arc::from([0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0])))?;
let cells = CellArray::new(Arc::from([0, 3]), Arc::from([0, 1, 2]))?;
let grid = UnstructuredGrid::new(points, cells, Arc::from([CellType::Triangle]))?;

let mut file = Vec::new();
let options = WriteOptions::default().compression(Compression::Zlib);
viskit_io::write_vtu(&grid, &options, &mut file)?;
assert!(file.starts_with(b"<VTKFile type=\"UnstructuredGrid\""));
assert!(file.windows(9).any(|w| w == b"vtkZLibDa"));

let read = viskit_io::read_vtu(&file[..], &viskit_io::ReadOptions::new(1 << 20))?;
assert_eq!(read, grid);
# Ok::<(), Box<dyn std::error::Error>>(())
```
