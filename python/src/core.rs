//! Core dataset Python wrappers (`ImageData`, `PolyData`, `UnstructuredGrid`, `MultiBlock`, `CellType`).

use std::sync::Arc;

use numpy::{PyArray1, PyReadonlyArray1};
use pyo3::exceptions::{PyIndexError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyDict;
use viskit::core::{
    CellArray, CellType, DataObject, ImageData, MultiBlock, PolyData, UnstructuredGrid,
};

use crate::arrays::{
    add_array_to_attributes, attributes_to_dict, cell_array_to_numpy, extract_cell_array,
    extract_points, points_to_numpy,
};

/// VTK linear cell type ID constants.
#[pyclass(name = "CellType")]
pub struct PyCellType;

#[pymethods]
impl PyCellType {
    #[classattr]
    const VERTEX: u8 = CellType::Vertex as u8;
    #[classattr]
    const POLY_VERTEX: u8 = CellType::PolyVertex as u8;
    #[classattr]
    const LINE: u8 = CellType::Line as u8;
    #[classattr]
    const POLY_LINE: u8 = CellType::PolyLine as u8;
    #[classattr]
    const TRIANGLE: u8 = CellType::Triangle as u8;
    #[classattr]
    const TRIANGLE_STRIP: u8 = CellType::TriangleStrip as u8;
    #[classattr]
    const POLYGON: u8 = CellType::Polygon as u8;
    #[classattr]
    const PIXEL: u8 = CellType::Pixel as u8;
    #[classattr]
    const QUAD: u8 = CellType::Quad as u8;
    #[classattr]
    const TETRA: u8 = CellType::Tetra as u8;
    #[classattr]
    const VOXEL: u8 = CellType::Voxel as u8;
    #[classattr]
    const HEXAHEDRON: u8 = CellType::Hexahedron as u8;
    #[classattr]
    const WEDGE: u8 = CellType::Wedge as u8;
    #[classattr]
    const PYRAMID: u8 = CellType::Pyramid as u8;
}

/// A regular axis-aligned 3D grid (`viskit::core::ImageData`).
#[pyclass(name = "ImageData")]
#[derive(Clone)]
pub struct PyImageData {
    pub(crate) inner: ImageData,
}

#[pymethods]
impl PyImageData {
    #[new]
    #[pyo3(signature = (dims, origin=[0.0, 0.0, 0.0], spacing=[1.0, 1.0, 1.0]))]
    fn new(dims: [usize; 3], origin: [f64; 3], spacing: [f64; 3]) -> PyResult<Self> {
        let inner = ImageData::new(dims, origin, spacing)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(Self { inner })
    }

    #[getter]
    fn dims(&self) -> [usize; 3] {
        self.inner.dimensions()
    }

    #[getter]
    fn origin(&self) -> [f64; 3] {
        self.inner.origin()
    }

    #[getter]
    fn spacing(&self) -> [f64; 3] {
        self.inner.spacing()
    }

    #[getter]
    fn n_points(&self) -> usize {
        self.inner.n_points()
    }

    #[getter]
    fn n_cells(&self) -> usize {
        self.inner.n_cells()
    }

    fn point_data<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        attributes_to_dict(py, self.inner.point_data())
    }

    fn cell_data<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        attributes_to_dict(py, self.inner.cell_data())
    }

    fn field_data<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        attributes_to_dict(py, self.inner.field_data())
    }

    #[pyo3(signature = (name, array, *, active=None))]
    fn with_point_array(
        &self,
        name: &str,
        array: &Bound<'_, PyAny>,
        active: Option<&str>,
    ) -> PyResult<Self> {
        let attrs = add_array_to_attributes(self.inner.point_data(), name, array, active)?;
        let inner = self
            .inner
            .clone()
            .with_point_data(attrs)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(Self { inner })
    }

    #[pyo3(signature = (name, array, *, active=None))]
    fn with_cell_array(
        &self,
        name: &str,
        array: &Bound<'_, PyAny>,
        active: Option<&str>,
    ) -> PyResult<Self> {
        let attrs = add_array_to_attributes(self.inner.cell_data(), name, array, active)?;
        let inner = self
            .inner
            .clone()
            .with_cell_data(attrs)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(Self { inner })
    }

    fn with_field_array(&self, name: &str, array: &Bound<'_, PyAny>) -> PyResult<Self> {
        let attrs = add_array_to_attributes(self.inner.field_data(), name, array, None)?;
        Ok(Self { inner: self.inner.clone().with_field_data(attrs) })
    }

    fn __repr__(&self) -> String {
        format!(
            "ImageData(dims={:?}, origin={:?}, spacing={:?})",
            self.inner.dimensions(),
            self.inner.origin(),
            self.inner.spacing()
        )
    }
}

/// Polygonal mesh (`viskit::core::PolyData`).
#[pyclass(name = "PolyData")]
#[derive(Clone)]
pub struct PyPolyData {
    pub(crate) inner: PolyData,
}

type CellPair<'a> = (Bound<'a, PyAny>, Bound<'a, PyAny>);

fn optional_cells(pair: Option<CellPair<'_>>) -> PyResult<CellArray> {
    match pair {
        Some((off, conn)) => extract_cell_array(&off, &conn),
        None => Ok(CellArray::empty()),
    }
}

#[pymethods]
impl PyPolyData {
    #[new]
    #[pyo3(signature = (points, *, verts=None, lines=None, polys=None, strips=None))]
    fn new(
        points: &Bound<'_, PyAny>,
        verts: Option<CellPair<'_>>,
        lines: Option<CellPair<'_>>,
        polys: Option<CellPair<'_>>,
        strips: Option<CellPair<'_>>,
    ) -> PyResult<Self> {
        let pts = extract_points(points)?;
        let inner = PolyData::new(
            pts,
            optional_cells(verts)?,
            optional_cells(lines)?,
            optional_cells(polys)?,
            optional_cells(strips)?,
        )
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(Self { inner })
    }

    #[getter]
    fn points<'py>(&self, py: Python<'py>) -> PyResult<Py<PyAny>> {
        points_to_numpy(py, self.inner.points())
    }

    #[getter]
    fn verts<'py>(&self, py: Python<'py>) -> (Py<PyArray1<i64>>, Py<PyArray1<i64>>) {
        cell_array_to_numpy(py, self.inner.verts())
    }

    #[getter]
    fn lines<'py>(&self, py: Python<'py>) -> (Py<PyArray1<i64>>, Py<PyArray1<i64>>) {
        cell_array_to_numpy(py, self.inner.lines())
    }

    #[getter]
    fn polys<'py>(&self, py: Python<'py>) -> (Py<PyArray1<i64>>, Py<PyArray1<i64>>) {
        cell_array_to_numpy(py, self.inner.polys())
    }

    #[getter]
    fn strips<'py>(&self, py: Python<'py>) -> (Py<PyArray1<i64>>, Py<PyArray1<i64>>) {
        cell_array_to_numpy(py, self.inner.strips())
    }

    #[getter]
    fn n_points(&self) -> usize {
        self.inner.n_points()
    }

    #[getter]
    fn n_cells(&self) -> usize {
        self.inner.n_cells()
    }

    fn point_data<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        attributes_to_dict(py, self.inner.point_data())
    }

    fn cell_data<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        attributes_to_dict(py, self.inner.cell_data())
    }

    fn field_data<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        attributes_to_dict(py, self.inner.field_data())
    }

    #[pyo3(signature = (name, array, *, active=None))]
    fn with_point_array(
        &self,
        name: &str,
        array: &Bound<'_, PyAny>,
        active: Option<&str>,
    ) -> PyResult<Self> {
        let attrs = add_array_to_attributes(self.inner.point_data(), name, array, active)?;
        let inner = self
            .inner
            .clone()
            .with_point_data(attrs)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(Self { inner })
    }

    #[pyo3(signature = (name, array, *, active=None))]
    fn with_cell_array(
        &self,
        name: &str,
        array: &Bound<'_, PyAny>,
        active: Option<&str>,
    ) -> PyResult<Self> {
        let attrs = add_array_to_attributes(self.inner.cell_data(), name, array, active)?;
        let inner = self
            .inner
            .clone()
            .with_cell_data(attrs)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(Self { inner })
    }

    fn with_field_array(&self, name: &str, array: &Bound<'_, PyAny>) -> PyResult<Self> {
        let attrs = add_array_to_attributes(self.inner.field_data(), name, array, None)?;
        Ok(Self { inner: self.inner.clone().with_field_data(attrs) })
    }

    fn __repr__(&self) -> String {
        format!("PolyData(n_points={}, n_cells={})", self.inner.n_points(), self.inner.n_cells())
    }
}

/// Unstructured mesh (`viskit::core::UnstructuredGrid`).
#[pyclass(name = "UnstructuredGrid")]
#[derive(Clone)]
pub struct PyUnstructuredGrid {
    pub(crate) inner: UnstructuredGrid,
}

#[pymethods]
impl PyUnstructuredGrid {
    #[new]
    fn new(
        points: &Bound<'_, PyAny>,
        offsets: &Bound<'_, PyAny>,
        connectivity: &Bound<'_, PyAny>,
        cell_types: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let pts = extract_points(points)?;
        let cells = extract_cell_array(offsets, connectivity)?;
        let raw_types = cell_types
            .extract::<PyReadonlyArray1<'_, u8>>()
            .map_err(|_| PyValueError::new_err("cell_types must be a 1D uint8 NumPy array"))?;
        let slice = raw_types.as_slice().map_err(|e| PyValueError::new_err(e.to_string()))?;
        let mut parsed = Vec::with_capacity(slice.len());
        for &code in slice {
            let ct = CellType::try_from(code).map_err(|e| PyValueError::new_err(e.to_string()))?;
            parsed.push(ct);
        }
        let inner = UnstructuredGrid::new(pts, cells, Arc::from(parsed))
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(Self { inner })
    }

    #[getter]
    fn points<'py>(&self, py: Python<'py>) -> PyResult<Py<PyAny>> {
        points_to_numpy(py, self.inner.points())
    }

    #[getter]
    fn cells<'py>(&self, py: Python<'py>) -> (Py<PyArray1<i64>>, Py<PyArray1<i64>>) {
        cell_array_to_numpy(py, self.inner.cells())
    }

    #[getter]
    fn cell_types<'py>(&self, py: Python<'py>) -> Py<PyArray1<u8>> {
        let codes: Vec<u8> = self.inner.types().iter().map(|&t| t as u8).collect();
        PyArray1::from_vec(py, codes).unbind()
    }

    #[getter]
    fn n_points(&self) -> usize {
        self.inner.n_points()
    }

    #[getter]
    fn n_cells(&self) -> usize {
        self.inner.n_cells()
    }

    fn point_data<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        attributes_to_dict(py, self.inner.point_data())
    }

    fn cell_data<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        attributes_to_dict(py, self.inner.cell_data())
    }

    fn field_data<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        attributes_to_dict(py, self.inner.field_data())
    }

    #[pyo3(signature = (name, array, *, active=None))]
    fn with_point_array(
        &self,
        name: &str,
        array: &Bound<'_, PyAny>,
        active: Option<&str>,
    ) -> PyResult<Self> {
        let attrs = add_array_to_attributes(self.inner.point_data(), name, array, active)?;
        let inner = self
            .inner
            .clone()
            .with_point_data(attrs)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(Self { inner })
    }

    #[pyo3(signature = (name, array, *, active=None))]
    fn with_cell_array(
        &self,
        name: &str,
        array: &Bound<'_, PyAny>,
        active: Option<&str>,
    ) -> PyResult<Self> {
        let attrs = add_array_to_attributes(self.inner.cell_data(), name, array, active)?;
        let inner = self
            .inner
            .clone()
            .with_cell_data(attrs)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(Self { inner })
    }

    fn with_field_array(&self, name: &str, array: &Bound<'_, PyAny>) -> PyResult<Self> {
        let attrs = add_array_to_attributes(self.inner.field_data(), name, array, None)?;
        Ok(Self { inner: self.inner.clone().with_field_data(attrs) })
    }

    fn __repr__(&self) -> String {
        format!(
            "UnstructuredGrid(n_points={}, n_cells={})",
            self.inner.n_points(),
            self.inner.n_cells()
        )
    }
}

/// Named collection of datasets (`viskit::core::MultiBlock`).
#[pyclass(name = "MultiBlock")]
#[derive(Clone)]
pub struct PyMultiBlock {
    pub(crate) inner: MultiBlock,
}

#[pymethods]
impl PyMultiBlock {
    #[new]
    #[pyo3(signature = (blocks=None))]
    fn new(blocks: Option<Vec<(String, Bound<'_, PyAny>)>>) -> PyResult<Self> {
        let mut inner = MultiBlock::new();
        if let Some(items) = blocks {
            for (name, data) in items {
                inner.push(name, py_to_data_object(&data)?);
            }
        }
        Ok(Self { inner })
    }

    fn __len__(&self) -> usize {
        self.inner.len()
    }

    fn names(&self) -> Vec<String> {
        self.inner.blocks().iter().map(|b| b.name().to_owned()).collect()
    }

    fn get<'py>(&self, py: Python<'py>, index: usize) -> PyResult<(String, Py<PyAny>)> {
        let block =
            self.inner.blocks().get(index).ok_or_else(|| {
                PyIndexError::new_err(format!("block index {index} out of range"))
            })?;
        let data = data_object_to_py(py, block.data().clone())?;
        Ok((block.name().to_owned(), data))
    }

    fn __getitem__<'py>(&self, py: Python<'py>, index: usize) -> PyResult<Py<PyAny>> {
        Ok(self.get(py, index)?.1)
    }

    fn with_block(&self, name: String, dataset: &Bound<'_, PyAny>) -> PyResult<Self> {
        let mut inner = self.inner.clone();
        inner.push(name, py_to_data_object(dataset)?);
        Ok(Self { inner })
    }

    fn __repr__(&self) -> String {
        format!("MultiBlock(len={})", self.inner.len())
    }
}

/// Converts a `DataObject` into the corresponding Python dataset object.
pub fn data_object_to_py(py: Python<'_>, obj: DataObject) -> PyResult<Py<PyAny>> {
    match obj {
        DataObject::Image(d) => Ok(Py::new(py, PyImageData { inner: d })?.into_any()),
        DataObject::Poly(d) => Ok(Py::new(py, PyPolyData { inner: d })?.into_any()),
        DataObject::Unstructured(d) => Ok(Py::new(py, PyUnstructuredGrid { inner: d })?.into_any()),
        DataObject::Multi(d) => Ok(Py::new(py, PyMultiBlock { inner: d })?.into_any()),
        DataObject::Sparse(_) => {
            Err(PyTypeError::new_err("SparseVolume is not yet exposed in Python bindings"))
        }
    }
}

/// Extracts a `DataObject` from a Python `ImageData`, `PolyData`, `UnstructuredGrid` or `MultiBlock`.
pub fn py_to_data_object(obj: &Bound<'_, PyAny>) -> PyResult<DataObject> {
    if let Ok(d) = obj.extract::<PyRef<'_, PyImageData>>() {
        return Ok(DataObject::Image(d.inner.clone()));
    }
    if let Ok(d) = obj.extract::<PyRef<'_, PyPolyData>>() {
        return Ok(DataObject::Poly(d.inner.clone()));
    }
    if let Ok(d) = obj.extract::<PyRef<'_, PyUnstructuredGrid>>() {
        return Ok(DataObject::Unstructured(d.inner.clone()));
    }
    if let Ok(d) = obj.extract::<PyRef<'_, PyMultiBlock>>() {
        return Ok(DataObject::Multi(d.inner.clone()));
    }
    Err(PyTypeError::new_err("expected ImageData, PolyData, UnstructuredGrid, or MultiBlock"))
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyCellType>()?;
    m.add_class::<PyImageData>()?;
    m.add_class::<PyPolyData>()?;
    m.add_class::<PyUnstructuredGrid>()?;
    m.add_class::<PyMultiBlock>()?;
    Ok(())
}
