# viskit-pipeline

Cached, pull-based DAG execution over `viskit-filters` (ARCHITECTURE.md §7, ADR-0035).

Nodes live in a `slotmap` arena addressed by [`NodeId`] with compile-time typed handles
([`Node`]). [`Pipeline::update`] and [`Pipeline::update_all`] recompute only stale nodes
whose parameter revision or upstream output revisions changed, running independent branches
in parallel via `rayon` with deterministic outputs.

```rust
use std::sync::Arc;
use viskit_core::{
    Array, Association, Attribute, Attributes, DataArray, ImageData,
};
use viskit_filters::{Contour, Plane, ScalarSource, Slice};
use viskit_pipeline::{Pipeline, Request};

let mut pd = Attributes::new();
let vals: Vec<f64> = (0..8).map(|i| f64::from(i % 2)).collect();
let idx = pd.push(Array::new("f", 1, DataArray::F64(Arc::from(vals)))?);
pd.set_active(Attribute::Scalars, idx)?;
let grid = ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3])?.with_point_data(pd)?;

let mut pipe = Pipeline::new();
let src = pipe.add_source(grid);
let iso = pipe.add_filter(src, Contour::value(ScalarSource::Active(Association::Point), 0.5)?)?;
let cut = pipe.add_filter(src, Slice::plane(Plane::from_origin_normal([0.5; 3], [1.0, 0.0, 0.0])?))?;
let combined = pipe.add_multiblock(&[("iso", iso.id()), ("cut", cut.id())])?;

let out = pipe.update(combined, &Request::new())?;
assert_eq!(out.len(), 2);
assert_eq!(pipe.executions(iso.id())?, 1);
let _cached = pipe.update(combined, &Request::new())?;
assert_eq!(pipe.executions(iso.id())?, 1);
# Ok::<(), Box<dyn std::error::Error>>(())
```
