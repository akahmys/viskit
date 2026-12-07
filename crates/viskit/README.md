# viskit

Scientific data in pure safe Rust, in the style of VTK: hold structured grids,
unstructured meshes, polydata and sparse volumes with named arrays, transform them with
deterministic parallel filters and cached pipelines, read and write VTK's XML formats,
and draw scenes natively or in the browser with WebGPU — with no C or C++ to build or
link.

This crate is the top-level facade re-exporting viskit's layer crates from one dependency
(ADR-0040).

## Installation

Add `viskit` to `Cargo.toml` (requires Rust 1.98 or later, Edition 2024):

```toml
[dependencies]
viskit = "1"
```

To enable WebGPU (`wgpu`) drawing or `brodo` sparse-grid conversions, opt into their
features:

```toml
[dependencies]
viskit = { version = "1", features = ["render"] }
# 64-bit targets only:
# viskit = { version = "1", features = ["render", "brodo"] }
```

## Features

| Feature | Default | Module | Re-exports | Description |
| :--- | :--- | :--- | :--- | :--- |
| *(always)* | yes | `viskit::core` | `viskit-core` | Immutable, reference-counted VTK data model |
| `io` | yes | `viskit::io` | `viskit-io` | VTK XML (`.vtu`, `.vtp`, `.vti`, `.vtm`) & parallel (`.pvtu`, `.pvtp`, `.pvti`) I/O |
| `filters` | yes | `viskit::filters` | `viskit-filters` | Deterministic parallel filters (`Threshold`, `Contour`, `Slice`, `Clip`, `Glyph`, `SparseToBlocks`) |
| `pipeline` | yes | `viskit::pipeline` | `viskit-pipeline` | Cached, pull-based filter DAG with typed node handles |
| `render` | no | `viskit::render` | `viskit-render` | WebGPU (`wgpu`) headless, windowed and WebAssembly drawing |
| `brodo` | no | `viskit::brodo` | `viskit-brodo` | Zero-thaw conversions from `brodo` sparse grids (64-bit targets only) |

With default features (and with `render`), `viskit` compiles to `wasm32-unknown-unknown`.

## Example

```rust
use std::sync::Arc;
use viskit::core::{Array, Association, Attribute, Attributes, DataArray, ImageData};
use viskit::filters::{Filter, ScalarSource, Threshold};
use viskit::io::{ReadOptions, WriteOptions, read_vtu, write_vtu};

let mut point_data = Attributes::new();
let vals: Vec<f64> = (0..8).map(f64::from).collect();
let idx = point_data.push(Array::new("t", 1, DataArray::F64(Arc::from(vals)))?);
point_data.set_active(Attribute::Scalars, idx)?;
let image = ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3])?.with_point_data(point_data)?;

let grid = Threshold::above(ScalarSource::Active(Association::Point), 0.0)?.execute(&image)?;
let mut bytes = Vec::new();
write_vtu(&grid, &WriteOptions::default(), &mut bytes)?;
let round_trip = read_vtu(bytes.as_slice(), &ReadOptions::new(1 << 20))?;
assert_eq!(round_trip, grid);
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Documentation & Licence

- API docs: <https://docs.rs/viskit>
- Repository & design docs: <https://github.com/akahmys/viskit>
- Licence: MIT OR Apache-2.0
