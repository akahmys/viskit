# viskit-brodo

brodo's sparse grids as viskit's datasets. [`to_multiblock`] reads a frozen grid, a
`brodo::view::GridView`, without thawing it, and gives a `MultiBlock` of two: `leaves`, an
`ImageData` of 8³ cells for each leaf, and `tiles`, an `ImageData` of one cell for each
tile, sized as its region. The grid is in index space, voxel `v` the cell from `v` to
`v + 1`; its values are one array of cell data, named by the caller. [`Blocks`] gathers
the views of several fields on one topology into the same blocks, an array each, and
refuses a view whose leaves and tiles lie elsewhere. [`to_sparse`] reads a grid of `f32`
into a `SparseVolume`, its leaves' values copied once, for drawing. viskit's
ARCHITECTURE.md §10 has the rest.

```rust
use brodo::field::Field;
use brodo::frozen::freeze;
use brodo::topology::Topology;

// One leaf, holding 1.5 at every voxel.
let empty = Topology::new();
let mut edit = empty.edit();
edit.activate([8, 0, -8])?;
let (topology, _remap) = edit.commit()?;
let mut field = Field::new(&topology, 0.0_f32);
for n in topology.leaf_numbers() {
    field.leaf_mut(&topology, n)?.fill(1.5);
}
let frozen = freeze(&topology, &field)?;

let grid = viskit_brodo::to_multiblock(&frozen.view::<f32>()?, "density")?;
let [leaves, tiles] = grid.blocks() else { unreachable!() };
assert_eq!((leaves.name(), tiles.name()), ("leaves", "tiles"));
let viskit_core::DataObject::Multi(leaves) = leaves.data() else { unreachable!() };
let viskit_core::DataObject::Image(leaf) = leaves.blocks()[0].data() else { unreachable!() };
assert_eq!(leaf.origin(), [8.0, 0.0, -8.0]);
assert_eq!(leaf.n_cells(), 512);
assert!(leaf.cell_data().get("density").is_some());
# Ok::<(), Box<dyn std::error::Error>>(())
```
