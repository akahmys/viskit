# viskit-filters

Deterministic parallel filters over viskit's datasets. Each filter implements [`Filter`],
holding only its parameters and taking an input dataset by shared reference without mutable
pipeline state.

Filters:

- [`Threshold`] extracts cells of an `UnstructuredGrid` or `ImageData` whose values pass a
  scalar predicate (`Threshold::between`, `Threshold::below`, `Threshold::above`),
  compacting surviving points and preserving point, cell and field attributes.
- [`Contour`] extracts triangle isosurfaces (`PolyData`) from a 3D `ImageData` or
  `UnstructuredGrid` over a point scalar array (`Contour::value`, `Contour::values`),
  merging shared vertices topologically and interpolating `point_data`.
- [`Slice`] cuts an `ImageData`, `UnstructuredGrid` or `PolyData` along one or more offsets
  of a [`Plane`] (`Slice::plane`, `Slice::offsets`), mapping 3D cells to triangles, 2D cells
  to lines and 1D/0D cells to vertices while preserving attributes.
- [`Clip`] extracts the half-space or point-scalar region of an `ImageData`,
  `UnstructuredGrid` or `PolyData` (`Clip::plane`, `Clip::scalar`, `Clip::invert`), keeping
  conforming geometry across cell boundaries and blending attributes.
- [`Glyph`] places a scaled and oriented template `PolyData` (`Glyph::new`, `ScaleMode`,
  `VectorSource`) at kept points of an `ImageData`, `UnstructuredGrid` or `PolyData`,
  replicating point and source cell attributes in parallel.
- Surface, mesh and attribute filters: [`ExtractSurface`], [`Triangulate`],
  [`CellDataToPointData`], [`PointDataToCellData`], [`WarpByVector`], [`WarpByScalar`],
  [`PolyDataNormals`], [`ExtractEdges`], [`TransformFilter`], [`AppendDatasets`],
  [`CleanPolyData`], [`Connectivity`], [`Smooth`], [`Decimate`] and [`Calculator`].
- Flow, field, sampling and implicit filters: [`StreamTracer`], [`GradientFilter`],
  [`ProbeFilter`], [`PlotOverLine`], [`ResampleToImage`], [`ImplicitSlice`] and
  [`ImplicitClip`] (over [`Sphere`] and [`Cylinder`]).
- Sparse-volume filters: [`SparseToBlocks`], [`SparseCsg`] and [`SparseGradient`].

viskit's ARCHITECTURE.md §6 has the rest.

```rust
use std::sync::Arc;
use viskit_core::{
    Array, Association, Attribute, Attributes, CellArray, CellType, DataArray, Points,
    UnstructuredGrid,
};
use viskit_filters::{Filter, ScalarSource, Threshold};

let points = Points::new(DataArray::F64(Arc::from([
    0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 2.0, 0.0, 0.0,
])))?;
let cells = CellArray::new(Arc::from([0, 3, 6]), Arc::from([0, 1, 2, 1, 3, 2]))?;
let types = Arc::from([CellType::Triangle, CellType::Triangle]);

let mut cell_data = Attributes::new();
let idx = cell_data.push(Array::new("density", 1, DataArray::F64(Arc::from([0.4, 1.8])))?);
cell_data.set_active(Attribute::Scalars, idx)?;

let grid = UnstructuredGrid::new(points, cells, types)?.with_cell_data(cell_data)?;
let filter = Threshold::above(ScalarSource::Active(Association::Cell), 1.0)?;
let out = filter.execute(&grid)?;

assert_eq!(out.n_cells(), 1);
assert_eq!(out.n_points(), 3);
# Ok::<(), Box<dyn std::error::Error>>(())
```
