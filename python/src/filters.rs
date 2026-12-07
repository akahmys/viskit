//! Pure parallel filter bindings (`viskit::filters`).

use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use viskit::core::Association;
use viskit::filters::{
    Calculator, CellDataToPointData, Clip, Contour, ExtractEdges, ExtractSurface, Filter, Glyph,
    GradientFilter, Plane, PointDataToCellData, PointMode, PolyDataNormals, ScalarSource,
    ScaleMode, Slice, Threshold, Triangulate, VectorSource,
};

use crate::core::{PyImageData, PyPolyData, PyUnstructuredGrid};

fn parse_association(name: &str) -> PyResult<Association> {
    match name {
        "point" => Ok(Association::Point),
        "cell" => Ok(Association::Cell),
        other => Err(PyValueError::new_err(format!(
            "unknown association '{other}' (expected 'point' or 'cell')"
        ))),
    }
}

fn parse_point_mode(name: &str) -> PyResult<PointMode> {
    match name {
        "all" => Ok(PointMode::All),
        "any" => Ok(PointMode::Any),
        other => Err(PyValueError::new_err(format!(
            "unknown point_mode '{other}' (expected 'all' or 'any')"
        ))),
    }
}

fn make_scalar_source(association: &str, name: Option<&str>) -> PyResult<ScalarSource> {
    let assoc = parse_association(association)?;
    Ok(match name {
        Some(n) => ScalarSource::Named(assoc, n.to_owned()),
        None => ScalarSource::Active(assoc),
    })
}

fn map_filter_err(err: viskit::filters::Error) -> PyErr {
    PyValueError::new_err(err.to_string())
}

/// Cell-extraction threshold filter (`viskit::filters::Threshold`).
#[pyclass(name = "Threshold")]
#[derive(Clone)]
pub struct PyThreshold {
    pub(crate) inner: Threshold,
}

#[pymethods]
impl PyThreshold {
    #[staticmethod]
    #[pyo3(signature = (lower, upper, *, association="point", name=None, point_mode="all", invert=false))]
    fn between(
        lower: f64,
        upper: f64,
        association: &str,
        name: Option<&str>,
        point_mode: &str,
        invert: bool,
    ) -> PyResult<Self> {
        let src = make_scalar_source(association, name)?;
        let inner = Threshold::between(src, lower, upper)
            .map_err(map_filter_err)?
            .point_mode(parse_point_mode(point_mode)?)
            .invert(invert);
        Ok(Self { inner })
    }

    #[staticmethod]
    #[pyo3(signature = (upper, *, association="point", name=None, point_mode="all", invert=false))]
    fn below(
        upper: f64,
        association: &str,
        name: Option<&str>,
        point_mode: &str,
        invert: bool,
    ) -> PyResult<Self> {
        let src = make_scalar_source(association, name)?;
        let inner = Threshold::below(src, upper)
            .map_err(map_filter_err)?
            .point_mode(parse_point_mode(point_mode)?)
            .invert(invert);
        Ok(Self { inner })
    }

    #[staticmethod]
    #[pyo3(signature = (lower, *, association="point", name=None, point_mode="all", invert=false))]
    fn above(
        lower: f64,
        association: &str,
        name: Option<&str>,
        point_mode: &str,
        invert: bool,
    ) -> PyResult<Self> {
        let src = make_scalar_source(association, name)?;
        let inner = Threshold::above(src, lower)
            .map_err(map_filter_err)?
            .point_mode(parse_point_mode(point_mode)?)
            .invert(invert);
        Ok(Self { inner })
    }

    fn execute(&self, dataset: &Bound<'_, PyAny>) -> PyResult<PyUnstructuredGrid> {
        if let Ok(img) = dataset.extract::<PyRef<'_, PyImageData>>() {
            let out = self.inner.execute(&img.inner).map_err(map_filter_err)?;
            return Ok(PyUnstructuredGrid { inner: out });
        }
        if let Ok(ug) = dataset.extract::<PyRef<'_, PyUnstructuredGrid>>() {
            let out = self.inner.execute(&ug.inner).map_err(map_filter_err)?;
            return Ok(PyUnstructuredGrid { inner: out });
        }
        Err(PyTypeError::new_err("Threshold.execute expects ImageData or UnstructuredGrid"))
    }
}

/// Marching Cubes isosurface filter (`viskit::filters::Contour`).
#[pyclass(name = "Contour")]
#[derive(Clone)]
pub struct PyContour {
    pub(crate) inner: Contour,
}

#[pymethods]
impl PyContour {
    #[new]
    #[pyo3(signature = (values, *, name=None))]
    fn new(values: &Bound<'_, PyAny>, name: Option<&str>) -> PyResult<Self> {
        let src = match name {
            Some(n) => ScalarSource::Named(Association::Point, n.to_owned()),
            None => ScalarSource::Active(Association::Point),
        };
        let inner = if let Ok(v) = values.extract::<f64>() {
            Contour::value(src, v).map_err(map_filter_err)?
        } else if let Ok(vs) = values.extract::<Vec<f64>>() {
            Contour::values(src, vs).map_err(map_filter_err)?
        } else {
            return Err(PyTypeError::new_err(
                "Contour values must be a float or sequence of floats",
            ));
        };
        Ok(Self { inner })
    }

    fn execute(&self, dataset: &PyImageData) -> PyResult<PyPolyData> {
        let out = self.inner.execute(&dataset.inner).map_err(map_filter_err)?;
        Ok(PyPolyData { inner: out })
    }
}

/// Oriented plane (`viskit::filters::Plane`).
#[pyclass(name = "Plane")]
#[derive(Clone)]
pub struct PyPlane {
    pub(crate) inner: Plane,
}

#[pymethods]
impl PyPlane {
    #[new]
    fn new(origin: [f64; 3], normal: [f64; 3]) -> PyResult<Self> {
        let inner = Plane::from_origin_normal(origin, normal).map_err(map_filter_err)?;
        Ok(Self { inner })
    }

    #[getter]
    fn origin(&self) -> [f64; 3] {
        self.inner.origin()
    }

    #[getter]
    fn normal(&self) -> [f64; 3] {
        self.inner.normal()
    }
}

/// Planar cut filter (`viskit::filters::Slice`).
#[pyclass(name = "Slice")]
#[derive(Clone)]
pub struct PySlice {
    pub(crate) inner: Slice,
}

#[pymethods]
impl PySlice {
    #[new]
    #[pyo3(signature = (plane, *, offsets=None))]
    fn new(plane: &PyPlane, offsets: Option<Vec<f64>>) -> PyResult<Self> {
        let inner = match offsets {
            Some(offs) => Slice::offsets(plane.inner, offs).map_err(map_filter_err)?,
            None => Slice::plane(plane.inner),
        };
        Ok(Self { inner })
    }

    fn execute(&self, dataset: &Bound<'_, PyAny>) -> PyResult<PyPolyData> {
        if let Ok(img) = dataset.extract::<PyRef<'_, PyImageData>>() {
            return Ok(PyPolyData {
                inner: self.inner.execute(&img.inner).map_err(map_filter_err)?,
            });
        }
        if let Ok(ug) = dataset.extract::<PyRef<'_, PyUnstructuredGrid>>() {
            return Ok(PyPolyData {
                inner: self.inner.execute(&ug.inner).map_err(map_filter_err)?,
            });
        }
        if let Ok(poly) = dataset.extract::<PyRef<'_, PyPolyData>>() {
            return Ok(PyPolyData {
                inner: self.inner.execute(&poly.inner).map_err(map_filter_err)?,
            });
        }
        Err(PyTypeError::new_err("Slice.execute expects ImageData, UnstructuredGrid, or PolyData"))
    }
}

/// Half-space or scalar-threshold clip filter (`viskit::filters::Clip`).
#[pyclass(name = "Clip")]
#[derive(Clone)]
pub struct PyClip {
    pub(crate) inner: Clip,
}

#[pymethods]
impl PyClip {
    #[staticmethod]
    #[pyo3(signature = (plane, *, invert=false))]
    fn plane(plane: &PyPlane, invert: bool) -> Self {
        Self { inner: Clip::plane(plane.inner).invert(invert) }
    }

    #[staticmethod]
    #[pyo3(signature = (value, *, name=None, invert=false))]
    fn scalar(value: f64, name: Option<&str>, invert: bool) -> PyResult<Self> {
        let src = match name {
            Some(n) => ScalarSource::Named(Association::Point, n.to_owned()),
            None => ScalarSource::Active(Association::Point),
        };
        let inner = Clip::scalar(src, value).map_err(map_filter_err)?.invert(invert);
        Ok(Self { inner })
    }

    fn execute<'py>(&self, py: Python<'py>, dataset: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        if let Ok(img) = dataset.extract::<PyRef<'_, PyImageData>>() {
            let out = self.inner.execute(&img.inner).map_err(map_filter_err)?;
            return Ok(Py::new(py, PyUnstructuredGrid { inner: out })?.into_any());
        }
        if let Ok(ug) = dataset.extract::<PyRef<'_, PyUnstructuredGrid>>() {
            let out = self.inner.execute(&ug.inner).map_err(map_filter_err)?;
            return Ok(Py::new(py, PyUnstructuredGrid { inner: out })?.into_any());
        }
        if let Ok(poly) = dataset.extract::<PyRef<'_, PyPolyData>>() {
            let out = self.inner.execute(&poly.inner).map_err(map_filter_err)?;
            return Ok(Py::new(py, PyPolyData { inner: out })?.into_any());
        }
        Err(PyTypeError::new_err("Clip.execute expects ImageData, UnstructuredGrid, or PolyData"))
    }
}

/// Glyph placement filter (`viskit::filters::Glyph`).
#[pyclass(name = "Glyph")]
#[derive(Clone)]
pub struct PyGlyph {
    pub(crate) inner: Glyph,
}

fn parse_vector_source(spec: &str) -> VectorSource {
    match spec {
        "vectors" => VectorSource::ActiveVectors,
        "normals" => VectorSource::ActiveNormals,
        name => VectorSource::Named(name.to_owned()),
    }
}

#[pymethods]
impl PyGlyph {
    #[new]
    #[pyo3(signature = (source, *, scale_mode="off", scale_array=None, scale_factor=1.0, orient=None))]
    fn new(
        source: &PyPolyData,
        scale_mode: &str,
        scale_array: Option<&str>,
        scale_factor: f64,
        orient: Option<&str>,
    ) -> PyResult<Self> {
        let mode = match scale_mode {
            "off" => ScaleMode::Off,
            "scalar" => {
                let src = match scale_array {
                    Some(n) => ScalarSource::Named(Association::Point, n.to_owned()),
                    None => ScalarSource::Active(Association::Point),
                };
                ScaleMode::Scalar(src)
            }
            "vector_magnitude" => ScaleMode::VectorMagnitude,
            other => {
                return Err(PyValueError::new_err(format!(
                    "unknown scale_mode '{other}' (expected 'off', 'scalar', or 'vector_magnitude')"
                )));
            }
        };
        let mut inner = Glyph::new(source.inner.clone())
            .scale_mode(mode)
            .scale_factor(scale_factor)
            .map_err(map_filter_err)?;
        if let Some(o) = orient {
            inner = inner.orient(Some(parse_vector_source(o)));
        }
        Ok(Self { inner })
    }

    fn execute(&self, dataset: &Bound<'_, PyAny>) -> PyResult<PyPolyData> {
        if let Ok(img) = dataset.extract::<PyRef<'_, PyImageData>>() {
            return Ok(PyPolyData {
                inner: self.inner.execute(&img.inner).map_err(map_filter_err)?,
            });
        }
        if let Ok(ug) = dataset.extract::<PyRef<'_, PyUnstructuredGrid>>() {
            return Ok(PyPolyData {
                inner: self.inner.execute(&ug.inner).map_err(map_filter_err)?,
            });
        }
        if let Ok(poly) = dataset.extract::<PyRef<'_, PyPolyData>>() {
            return Ok(PyPolyData {
                inner: self.inner.execute(&poly.inner).map_err(map_filter_err)?,
            });
        }
        Err(PyTypeError::new_err("Glyph.execute expects ImageData, UnstructuredGrid, or PolyData"))
    }
}

/// Surface extraction filter (`viskit::filters::ExtractSurface`).
#[pyclass(name = "ExtractSurface")]
#[derive(Clone)]
pub struct PyExtractSurface;

#[pymethods]
impl PyExtractSurface {
    #[new]
    fn new() -> Self {
        Self
    }

    fn execute(&self, dataset: &Bound<'_, PyAny>) -> PyResult<PyPolyData> {
        if let Ok(ug) = dataset.extract::<PyRef<'_, PyUnstructuredGrid>>() {
            return Ok(PyPolyData {
                inner: ExtractSurface::new().execute(&ug.inner).map_err(map_filter_err)?,
            });
        }
        if let Ok(img) = dataset.extract::<PyRef<'_, PyImageData>>() {
            return Ok(PyPolyData {
                inner: ExtractSurface::new().execute(&img.inner).map_err(map_filter_err)?,
            });
        }
        Err(PyTypeError::new_err("ExtractSurface.execute expects UnstructuredGrid or ImageData"))
    }
}

/// Triangulation filter (`viskit::filters::Triangulate`).
#[pyclass(name = "Triangulate")]
#[derive(Clone)]
pub struct PyTriangulate {
    inner: Triangulate,
}

#[pymethods]
impl PyTriangulate {
    #[new]
    #[pyo3(signature = (*, pass_verts=true, pass_lines=true))]
    fn new(pass_verts: bool, pass_lines: bool) -> Self {
        Self { inner: Triangulate::new().pass_verts(pass_verts).pass_lines(pass_lines) }
    }

    fn execute(&self, poly: &PyPolyData) -> PyResult<PyPolyData> {
        Ok(PyPolyData { inner: self.inner.execute(&poly.inner).map_err(map_filter_err)? })
    }
}

/// Cell-to-point averaging filter (`viskit::filters::CellDataToPointData`).
#[pyclass(name = "CellDataToPointData")]
#[derive(Clone)]
pub struct PyCellDataToPointData {
    inner: CellDataToPointData,
}

#[pymethods]
impl PyCellDataToPointData {
    #[new]
    #[pyo3(signature = (*, pass_cell_data=false))]
    fn new(pass_cell_data: bool) -> Self {
        Self { inner: CellDataToPointData::new().pass_cell_data(pass_cell_data) }
    }

    fn execute<'py>(&self, py: Python<'py>, dataset: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        if let Ok(img) = dataset.extract::<PyRef<'_, PyImageData>>() {
            let out = self.inner.execute(&img.inner).map_err(map_filter_err)?;
            return Ok(Py::new(py, PyImageData { inner: out })?.into_any());
        }
        if let Ok(ug) = dataset.extract::<PyRef<'_, PyUnstructuredGrid>>() {
            let out = self.inner.execute(&ug.inner).map_err(map_filter_err)?;
            return Ok(Py::new(py, PyUnstructuredGrid { inner: out })?.into_any());
        }
        if let Ok(poly) = dataset.extract::<PyRef<'_, PyPolyData>>() {
            let out = self.inner.execute(&poly.inner).map_err(map_filter_err)?;
            return Ok(Py::new(py, PyPolyData { inner: out })?.into_any());
        }
        Err(PyTypeError::new_err("expected ImageData, UnstructuredGrid, or PolyData"))
    }
}

/// Point-to-cell averaging filter (`viskit::filters::PointDataToCellData`).
#[pyclass(name = "PointDataToCellData")]
#[derive(Clone)]
pub struct PyPointDataToCellData {
    inner: PointDataToCellData,
}

#[pymethods]
impl PyPointDataToCellData {
    #[new]
    #[pyo3(signature = (*, pass_point_data=false))]
    fn new(pass_point_data: bool) -> Self {
        Self { inner: PointDataToCellData::new().pass_point_data(pass_point_data) }
    }

    fn execute<'py>(&self, py: Python<'py>, dataset: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        if let Ok(img) = dataset.extract::<PyRef<'_, PyImageData>>() {
            let out = self.inner.execute(&img.inner).map_err(map_filter_err)?;
            return Ok(Py::new(py, PyImageData { inner: out })?.into_any());
        }
        if let Ok(ug) = dataset.extract::<PyRef<'_, PyUnstructuredGrid>>() {
            let out = self.inner.execute(&ug.inner).map_err(map_filter_err)?;
            return Ok(Py::new(py, PyUnstructuredGrid { inner: out })?.into_any());
        }
        if let Ok(poly) = dataset.extract::<PyRef<'_, PyPolyData>>() {
            let out = self.inner.execute(&poly.inner).map_err(map_filter_err)?;
            return Ok(Py::new(py, PyPolyData { inner: out })?.into_any());
        }
        Err(PyTypeError::new_err("expected ImageData, UnstructuredGrid, or PolyData"))
    }
}

/// PolyData normal computation (`viskit::filters::PolyDataNormals`).
#[pyclass(name = "PolyDataNormals")]
#[derive(Clone)]
pub struct PyPolyDataNormals {
    inner: PolyDataNormals,
}

#[pymethods]
impl PyPolyDataNormals {
    #[new]
    #[pyo3(signature = (*, compute_cell_normals=false))]
    fn new(compute_cell_normals: bool) -> Self {
        Self { inner: PolyDataNormals::new().compute_cell_normals(compute_cell_normals) }
    }

    fn execute(&self, poly: &PyPolyData) -> PyResult<PyPolyData> {
        Ok(PyPolyData { inner: self.inner.execute(&poly.inner).map_err(map_filter_err)? })
    }
}

/// Unique edge extraction (`viskit::filters::ExtractEdges`).
#[pyclass(name = "ExtractEdges")]
#[derive(Clone)]
pub struct PyExtractEdges;

#[pymethods]
impl PyExtractEdges {
    #[new]
    fn new() -> Self {
        Self
    }

    fn execute(&self, dataset: &Bound<'_, PyAny>) -> PyResult<PyPolyData> {
        if let Ok(poly) = dataset.extract::<PyRef<'_, PyPolyData>>() {
            return Ok(PyPolyData {
                inner: ExtractEdges::new().execute(&poly.inner).map_err(map_filter_err)?,
            });
        }
        if let Ok(ug) = dataset.extract::<PyRef<'_, PyUnstructuredGrid>>() {
            return Ok(PyPolyData {
                inner: ExtractEdges::new().execute(&ug.inner).map_err(map_filter_err)?,
            });
        }
        if let Ok(img) = dataset.extract::<PyRef<'_, PyImageData>>() {
            return Ok(PyPolyData {
                inner: ExtractEdges::new().execute(&img.inner).map_err(map_filter_err)?,
            });
        }
        Err(PyTypeError::new_err("expected PolyData, UnstructuredGrid, or ImageData"))
    }
}

/// Spatial gradient filter (`viskit::filters::GradientFilter`).
#[pyclass(name = "GradientFilter")]
#[derive(Clone)]
pub struct PyGradientFilter {
    inner: GradientFilter,
}

#[pymethods]
impl PyGradientFilter {
    #[new]
    #[pyo3(signature = (array_name, *, divergence=false, vorticity=false, q_criterion=false))]
    fn new(array_name: &str, divergence: bool, vorticity: bool, q_criterion: bool) -> Self {
        Self {
            inner: GradientFilter::new(array_name)
                .compute_divergence(divergence)
                .compute_vorticity(vorticity)
                .compute_q_criterion(q_criterion),
        }
    }

    fn execute<'py>(&self, py: Python<'py>, dataset: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        if let Ok(img) = dataset.extract::<PyRef<'_, PyImageData>>() {
            let out = self.inner.execute(&img.inner).map_err(map_filter_err)?;
            return Ok(Py::new(py, PyImageData { inner: out })?.into_any());
        }
        if let Ok(ug) = dataset.extract::<PyRef<'_, PyUnstructuredGrid>>() {
            let out = self.inner.execute(&ug.inner).map_err(map_filter_err)?;
            return Ok(Py::new(py, PyUnstructuredGrid { inner: out })?.into_any());
        }
        Err(PyTypeError::new_err("GradientFilter.execute expects ImageData or UnstructuredGrid"))
    }
}

/// Arithmetic expression filter (`viskit::filters::Calculator`).
#[pyclass(name = "Calculator")]
#[derive(Clone)]
pub struct PyCalculator {
    inner: Calculator,
}

#[pymethods]
impl PyCalculator {
    #[new]
    #[pyo3(signature = (result_name, expression, *, association="point"))]
    fn new(result_name: &str, expression: &str, association: &str) -> PyResult<Self> {
        let assoc = match association {
            "point" => Association::Point,
            "cell" => Association::Cell,
            other => {
                return Err(PyValueError::new_err(format!(
                    "unknown association '{other}' (expected 'point' or 'cell')"
                )));
            }
        };
        Ok(Self { inner: Calculator::new(assoc, result_name, expression) })
    }

    fn execute<'py>(&self, py: Python<'py>, dataset: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        if let Ok(img) = dataset.extract::<PyRef<'_, PyImageData>>() {
            let out = self.inner.execute(&img.inner).map_err(map_filter_err)?;
            return Ok(Py::new(py, PyImageData { inner: out })?.into_any());
        }
        if let Ok(ug) = dataset.extract::<PyRef<'_, PyUnstructuredGrid>>() {
            let out = self.inner.execute(&ug.inner).map_err(map_filter_err)?;
            return Ok(Py::new(py, PyUnstructuredGrid { inner: out })?.into_any());
        }
        if let Ok(poly) = dataset.extract::<PyRef<'_, PyPolyData>>() {
            let out = self.inner.execute(&poly.inner).map_err(map_filter_err)?;
            return Ok(Py::new(py, PyPolyData { inner: out })?.into_any());
        }
        Err(PyTypeError::new_err("expected ImageData, UnstructuredGrid, or PolyData"))
    }
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyThreshold>()?;
    m.add_class::<PyContour>()?;
    m.add_class::<PyPlane>()?;
    m.add_class::<PySlice>()?;
    m.add_class::<PyClip>()?;
    m.add_class::<PyGlyph>()?;
    m.add_class::<PyExtractSurface>()?;
    m.add_class::<PyTriangulate>()?;
    m.add_class::<PyCellDataToPointData>()?;
    m.add_class::<PyPointDataToCellData>()?;
    m.add_class::<PyPolyDataNormals>()?;
    m.add_class::<PyExtractEdges>()?;
    m.add_class::<PyGradientFilter>()?;
    m.add_class::<PyCalculator>()?;
    Ok(())
}
