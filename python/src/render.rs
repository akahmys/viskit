//! Headless WebGPU rendering bindings (`viskit::render`).

use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use viskit::render::{Actor, AxesOverlay, Axis, Camera, ColourMap, Renderer, ScalarBar, Scene};

use crate::arrays::rgba_image_to_numpy;
use crate::core::{PyPolyData, py_to_data_object};

fn map_render_err(err: viskit::render::Error) -> PyErr {
    PyValueError::new_err(err.to_string())
}

fn parse_axis(axis: &str) -> PyResult<Axis> {
    match axis {
        "x" | "X" => Ok(Axis::X),
        "y" | "Y" => Ok(Axis::Y),
        "z" | "Z" => Ok(Axis::Z),
        other => Err(PyValueError::new_err(format!(
            "unknown axis '{other}' (expected 'x', 'y', or 'z')"
        ))),
    }
}

/// Colour map (`viskit::render::ColourMap`).
#[pyclass(name = "ColourMap")]
#[derive(Clone)]
pub struct PyColourMap {
    inner: ColourMap,
}

#[pymethods]
impl PyColourMap {
    #[new]
    #[pyo3(signature = (points, range, nan=[128, 128, 128]))]
    fn new(points: Vec<(f64, [u8; 3])>, range: [f64; 2], nan: [u8; 3]) -> PyResult<Self> {
        let inner = ColourMap::new(points, range, nan).map_err(map_render_err)?;
        Ok(Self { inner })
    }

    #[staticmethod]
    #[pyo3(signature = (range, nan=[128, 128, 128]))]
    fn viridis(range: [f64; 2], nan: [u8; 3]) -> PyResult<Self> {
        Ok(Self { inner: ColourMap::viridis(range, nan).map_err(map_render_err)? })
    }

    #[staticmethod]
    #[pyo3(signature = (range, nan=[128, 128, 128]))]
    fn plasma(range: [f64; 2], nan: [u8; 3]) -> PyResult<Self> {
        Ok(Self { inner: ColourMap::plasma(range, nan).map_err(map_render_err)? })
    }

    #[staticmethod]
    #[pyo3(signature = (range, nan=[128, 128, 128]))]
    fn coolwarm(range: [f64; 2], nan: [u8; 3]) -> PyResult<Self> {
        Ok(Self { inner: ColourMap::coolwarm(range, nan).map_err(map_render_err)? })
    }

    #[staticmethod]
    #[pyo3(signature = (range, nan=[128, 128, 128]))]
    fn grayscale(range: [f64; 2], nan: [u8; 3]) -> PyResult<Self> {
        Ok(Self { inner: ColourMap::grayscale(range, nan).map_err(map_render_err)? })
    }

    fn colour(&self, value: f64) -> [u8; 3] {
        self.inner.colour(value)
    }
}

/// Camera (`viskit::render::Camera`).
#[pyclass(name = "Camera")]
#[derive(Clone)]
pub struct PyCamera {
    inner: Camera,
}

#[pymethods]
impl PyCamera {
    #[staticmethod]
    fn parallel(
        focal_point: [f64; 3],
        position: [f64; 3],
        view_up: [f64; 3],
        parallel_scale: f64,
    ) -> PyResult<Self> {
        let inner = Camera::parallel(focal_point, position, view_up, parallel_scale)
            .map_err(map_render_err)?;
        Ok(Self { inner })
    }

    #[staticmethod]
    fn perspective(
        focal_point: [f64; 3],
        position: [f64; 3],
        view_up: [f64; 3],
        fov_y_radians: f64,
    ) -> PyResult<Self> {
        let inner = Camera::perspective(focal_point, position, view_up, fov_y_radians)
            .map_err(map_render_err)?;
        Ok(Self { inner })
    }
}

/// Drawable actor (`viskit::render::Actor`).
#[pyclass(name = "Actor", from_py_object)]
#[derive(Clone)]
pub struct PyActor {
    inner: Actor,
}

#[pymethods]
impl PyActor {
    #[staticmethod]
    fn poly(poly: &PyPolyData, colour: [u8; 3]) -> PyResult<Self> {
        let inner = Actor::new(&poly.inner, colour).map_err(map_render_err)?;
        Ok(Self { inner })
    }

    #[staticmethod]
    fn scalars(poly: &PyPolyData, colour_map: &PyColourMap) -> PyResult<Self> {
        let inner = Actor::scalars(&poly.inner, &colour_map.inner).map_err(map_render_err)?;
        Ok(Self { inner })
    }

    #[staticmethod]
    fn slice(
        dataset: &Bound<'_, PyAny>,
        axis: &str,
        at: f64,
        colour_map: &PyColourMap,
    ) -> PyResult<Self> {
        let obj = py_to_data_object(dataset)?;
        let inner =
            Actor::slice(&obj, parse_axis(axis)?, at, &colour_map.inner).map_err(map_render_err)?;
        Ok(Self { inner })
    }

    #[pyo3(signature = (enabled=true))]
    fn lit(&self, enabled: bool) -> Self {
        Self { inner: self.inner.clone().lit(enabled) }
    }

    #[staticmethod]
    #[pyo3(signature = (poly, colour=[255, 255, 255], width_px=2.0))]
    fn lines(poly: &PyPolyData, colour: [u8; 3], width_px: f64) -> PyResult<Self> {
        let inner = Actor::lines(&poly.inner, colour, width_px)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(Self { inner })
    }

    #[staticmethod]
    #[pyo3(signature = (poly, colour=[255, 255, 255], size_px=4.0))]
    fn points(poly: &PyPolyData, colour: [u8; 3], size_px: f64) -> PyResult<Self> {
        let inner = Actor::points(&poly.inner, colour, size_px)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(Self { inner })
    }

    fn opacity(&self, opacity: f64) -> PyResult<Self> {
        let inner = self
            .inner
            .clone()
            .opacity(opacity)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(Self { inner })
    }
}

/// Scene (`viskit::render::Scene`).
#[pyclass(name = "Scene")]
#[derive(Clone)]
pub struct PyScene {
    inner: Scene,
}

#[pymethods]
impl PyScene {
    #[new]
    #[pyo3(signature = (camera, *, background=[0, 0, 0], actors=None))]
    fn new(camera: &PyCamera, background: [u8; 3], actors: Option<Vec<PyActor>>) -> Self {
        let mut scene = Scene::new(camera.inner.clone(), background);
        if let Some(list) = actors {
            for actor in list {
                scene.add(actor.inner);
            }
        }
        Self { inner: scene }
    }

    fn with_actor(&self, actor: &PyActor) -> Self {
        let mut inner = self.inner.clone();
        inner.add(actor.inner.clone());
        Self { inner }
    }

    fn with_scalar_bar(&self, colour_map: &PyColourMap) -> Self {
        let mut inner = self.inner.clone();
        inner.set_scalar_bar(ScalarBar::new(colour_map.inner.clone()));
        Self { inner }
    }

    fn with_axes_overlay(&self) -> Self {
        let mut inner = self.inner.clone();
        inner.set_axes_overlay(AxesOverlay::new());
        Self { inner }
    }

    fn pick(
        &self,
        width: u32,
        height: u32,
        px: f64,
        py: f64,
    ) -> Option<(usize, usize, [f64; 3], f64)> {
        self.inner
            .pick(width, height, px, py)
            .map(|r| (r.actor_index, r.triangle_index, r.world_position, r.depth))
    }
}

/// Headless WebGPU renderer (`viskit::render::Renderer`).
#[pyclass(name = "Renderer")]
pub struct PyRenderer {
    inner: Renderer,
}

#[pymethods]
impl PyRenderer {
    #[staticmethod]
    fn headless() -> PyResult<Self> {
        let inner = Renderer::headless().map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
        Ok(Self { inner })
    }

    fn draw<'py>(
        &self,
        py: Python<'py>,
        scene: &PyScene,
        width: u32,
        height: u32,
    ) -> PyResult<Py<PyAny>> {
        let image = self
            .inner
            .draw(&scene.inner, width, height)
            .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
        rgba_image_to_numpy(py, image.pixels(), width as usize, height as usize)
    }
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyColourMap>()?;
    m.add_class::<PyCamera>()?;
    m.add_class::<PyActor>()?;
    m.add_class::<PyScene>()?;
    m.add_class::<PyRenderer>()?;
    Ok(())
}
