# viskit-core

viskit's data model: grids and meshes with named arrays on them, in the style of VTK.

- [`DataArray`] holds values of one of VTK's ten element types, shared by reference;
  [`Array`] names it and splits it into tuples.
- [`Attributes`] lists the arrays on a dataset's points, cells or whole, and which are
  active as scalars, vectors and the rest.
- [`CellArray`] holds cells as offsets into a connectivity of point indices, as `i64`;
  [`CellType`] numbers VTK's linear cells as VTK numbers them.
- [`ImageData`], [`PolyData`] and [`UnstructuredGrid`] are datasets; [`MultiBlock`] names
  datasets in a tree; [`DataObject`] is any of them.
- [`SparseVolume`] holds `f32` scalars on integer voxels: leaves of 8³ values, [`Tile`]s
  of one value over a cube, and a background everywhere else.

Every type is made by a constructor that refuses what would make it inconsistent, with an
[`Error`] naming what was wrong, so a dataset that exists can be read without checking it
again.

```rust
use std::sync::Arc;
use viskit_core::{Array, Attributes, CellArray, CellType, DataArray, Points, UnstructuredGrid};

// One tetrahedron, with a temperature at each of its four points.
let points = Points::new(DataArray::F64(Arc::from([
    0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0,
])))?;
let cells = CellArray::new(Arc::from([0, 4]), Arc::from([0, 1, 2, 3]))?;
let mut point_data = Attributes::new();
point_data.push(Array::new("temperature", 1, DataArray::F32(Arc::from([1.0, 2.0, 3.0, 4.0])))?);

let grid = UnstructuredGrid::new(points, cells, Arc::from([CellType::Tetra]))?
    .with_point_data(point_data)?;
assert_eq!((grid.n_points(), grid.n_cells()), (4, 1));

// A triangle's type with four points is refused.
let quad = CellArray::new(Arc::from([0, 4]), Arc::from([0, 1, 2, 3]))?;
let points = grid.points().clone();
assert!(UnstructuredGrid::new(points, quad, Arc::from([CellType::Triangle])).is_err());
# Ok::<(), viskit_core::Error>(())
```

The design is in viskit's ARCHITECTURE.md, §5.
