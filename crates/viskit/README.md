# viskit

Facade crate re-exporting viskit's layers from one dependency (ADR-0040).

## Features

| Feature | Default | Module | Re-exports |
| :--- | :--- | :--- | :--- |
| *(always)* | yes | `viskit::core` | `viskit-core` |
| `io` | yes | `viskit::io` | `viskit-io` |
| `filters` | yes | `viskit::filters` | `viskit-filters` |
| `pipeline` | yes | `viskit::pipeline` | `viskit-pipeline` |
| `render` | no | `viskit::render` | `viskit-render` (`wgpu` drawing) |
| `brodo` | no | `viskit::brodo` | `viskit-brodo` (64-bit targets only) |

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
