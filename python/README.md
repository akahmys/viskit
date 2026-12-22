# viskit (Python bindings)

`pyo3` + `numpy` Python bindings for [`viskit`](../README.md), exposing:

- **Core datasets**: `ImageData`, `PolyData`, `UnstructuredGrid`, `MultiBlock`, `CellType`
  with NumPy array exchange across all ten VTK numeric dtypes.
- **VTK I/O**: `read_vti`, `read_vtp`, `read_vtu`, `read_vtm`, `read_pvti`, `read_pvtp`,
  `read_pvtu`, `read_vtk`, `write_vti`, `write_vtp`, `write_vtu`, `write_vtm`.
- **Filters**: `Threshold`, `Contour`, `Plane`, `Slice`, `Clip`, `Glyph`,
  `ExtractSurface`, `Triangulate`, `CellDataToPointData`, `PointDataToCellData`,
  `PolyDataNormals`, `ExtractEdges`, `GradientFilter`, `Calculator`.
- **Pipeline**: cached pull-based `Pipeline` DAG.
- **Headless WebGPU rendering**: `ColourMap`, `Camera`, `Actor`, `Scene`, `Renderer`
  returning RGBA8 `(height, width, 4)` `uint8` NumPy arrays.

## Building from source

```bash
maturin build --release -m python/pyproject.toml -o target/wheels
```

Or install into a virtual environment for development and testing:

```bash
out/vtk-venv/bin/maturin develop --release -m python/Cargo.toml
PYTHONDONTWRITEBYTECODE=1 out/vtk-venv/bin/pytest python/tests
```
