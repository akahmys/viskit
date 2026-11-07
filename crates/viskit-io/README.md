# viskit-io

VTK's file formats for viskit's datasets. What is read and written, byte by byte, is in
viskit's docs/formats.md; VTK reads back what this crate writes with the same values.

- [`write_vtu`] writes an `UnstructuredGrid` as VTK's XML `.vtu`, [`write_vtp`] a
  `PolyData` as `.vtp`, and [`write_vti`] an `ImageData` as `.vti`: appended raw data,
  `UInt64` headers, little-endian, uncompressed. The same dataset gives the same bytes.

```rust
use std::sync::Arc;
use viskit_core::{CellArray, CellType, DataArray, Points, UnstructuredGrid};

let points = Points::new(DataArray::F64(Arc::from([0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0])))?;
let cells = CellArray::new(Arc::from([0, 3]), Arc::from([0, 1, 2]))?;
let grid = UnstructuredGrid::new(points, cells, Arc::from([CellType::Triangle]))?;

let mut file = Vec::new();
viskit_io::write_vtu(&grid, &mut file)?;
assert!(file.starts_with(b"<VTKFile type=\"UnstructuredGrid\""));
# Ok::<(), Box<dyn std::error::Error>>(())
```
