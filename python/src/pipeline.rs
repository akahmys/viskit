//! Cached pull-based DAG pipeline bindings (`viskit::pipeline`).

use pyo3::exceptions::{PyIndexError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use viskit::core::{ImageData, MultiBlock, PolyData, UnstructuredGrid};
use viskit::pipeline::{Node, NodeId, Pipeline, Request};

use crate::core::{PyImageData, PyMultiBlock, PyPolyData, PyUnstructuredGrid, data_object_to_py};
use crate::filters::{PyClip, PyContour, PyGlyph, PySlice, PyThreshold};

#[derive(Clone, Copy)]
enum TypedNode {
    Image(Node<ImageData>),
    Poly(Node<PolyData>),
    Unstructured(Node<UnstructuredGrid>),
    Multi(Node<MultiBlock>),
}

impl TypedNode {
    fn id(self) -> NodeId {
        match self {
            Self::Image(n) => n.id(),
            Self::Poly(n) => n.id(),
            Self::Unstructured(n) => n.id(),
            Self::Multi(n) => n.id(),
        }
    }
}

/// Cached, pull-based DAG pipeline (`viskit::pipeline::Pipeline`).
#[pyclass(name = "Pipeline")]
pub struct PyPipeline {
    inner: Pipeline,
    nodes: Vec<TypedNode>,
}

impl PyPipeline {
    fn get_node(&self, index: usize) -> PyResult<TypedNode> {
        self.nodes
            .get(index)
            .copied()
            .ok_or_else(|| PyIndexError::new_err(format!("unknown pipeline node id {index}")))
    }

    fn push_node(&mut self, node: TypedNode) -> usize {
        let idx = self.nodes.len();
        self.nodes.push(node);
        idx
    }
}

#[pymethods]
impl PyPipeline {
    #[new]
    fn new() -> Self {
        Self { inner: Pipeline::new(), nodes: Vec::new() }
    }

    fn add_source(&mut self, dataset: &Bound<'_, PyAny>) -> PyResult<usize> {
        if let Ok(d) = dataset.extract::<PyRef<'_, PyImageData>>() {
            let n = self.inner.add_source(d.inner.clone());
            return Ok(self.push_node(TypedNode::Image(n)));
        }
        if let Ok(d) = dataset.extract::<PyRef<'_, PyPolyData>>() {
            let n = self.inner.add_source(d.inner.clone());
            return Ok(self.push_node(TypedNode::Poly(n)));
        }
        if let Ok(d) = dataset.extract::<PyRef<'_, PyUnstructuredGrid>>() {
            let n = self.inner.add_source(d.inner.clone());
            return Ok(self.push_node(TypedNode::Unstructured(n)));
        }
        if let Ok(d) = dataset.extract::<PyRef<'_, PyMultiBlock>>() {
            let n = self.inner.add_source(d.inner.clone());
            return Ok(self.push_node(TypedNode::Multi(n)));
        }
        Err(PyTypeError::new_err(
            "Pipeline.add_source expects ImageData, PolyData, UnstructuredGrid, or MultiBlock",
        ))
    }

    fn set_source(&mut self, node_id: usize, dataset: &Bound<'_, PyAny>) -> PyResult<()> {
        let node = self.get_node(node_id)?;
        let res = match node {
            TypedNode::Image(n) => {
                let d = dataset.extract::<PyRef<'_, PyImageData>>()?;
                self.inner.set_source(n, d.inner.clone())
            }
            TypedNode::Poly(n) => {
                let d = dataset.extract::<PyRef<'_, PyPolyData>>()?;
                self.inner.set_source(n, d.inner.clone())
            }
            TypedNode::Unstructured(n) => {
                let d = dataset.extract::<PyRef<'_, PyUnstructuredGrid>>()?;
                self.inner.set_source(n, d.inner.clone())
            }
            TypedNode::Multi(n) => {
                let d = dataset.extract::<PyRef<'_, PyMultiBlock>>()?;
                self.inner.set_source(n, d.inner.clone())
            }
        };
        res.map_err(|e| PyValueError::new_err(e.to_string()))
    }

    fn add_filter(&mut self, input_id: usize, filter: &Bound<'_, PyAny>) -> PyResult<usize> {
        let input = self.get_node(input_id)?;
        let typed = if let Ok(f) = filter.extract::<PyRef<'_, PyThreshold>>() {
            match input {
                TypedNode::Image(n) => TypedNode::Unstructured(
                    self.inner
                        .add_filter(n, f.inner.clone())
                        .map_err(|e| PyValueError::new_err(e.to_string()))?,
                ),
                TypedNode::Unstructured(n) => TypedNode::Unstructured(
                    self.inner
                        .add_filter(n, f.inner.clone())
                        .map_err(|e| PyValueError::new_err(e.to_string()))?,
                ),
                TypedNode::Poly(_) | TypedNode::Multi(_) => {
                    return Err(PyTypeError::new_err(
                        "Threshold requires ImageData or UnstructuredGrid input",
                    ));
                }
            }
        } else if let Ok(f) = filter.extract::<PyRef<'_, PyContour>>() {
            match input {
                TypedNode::Image(n) => TypedNode::Poly(
                    self.inner
                        .add_filter(n, f.inner.clone())
                        .map_err(|e| PyValueError::new_err(e.to_string()))?,
                ),
                TypedNode::Poly(_) | TypedNode::Unstructured(_) | TypedNode::Multi(_) => {
                    return Err(PyTypeError::new_err("Contour requires ImageData input"));
                }
            }
        } else if let Ok(f) = filter.extract::<PyRef<'_, PySlice>>() {
            match input {
                TypedNode::Image(n) => TypedNode::Poly(
                    self.inner
                        .add_filter(n, f.inner.clone())
                        .map_err(|e| PyValueError::new_err(e.to_string()))?,
                ),
                TypedNode::Unstructured(n) => TypedNode::Poly(
                    self.inner
                        .add_filter(n, f.inner.clone())
                        .map_err(|e| PyValueError::new_err(e.to_string()))?,
                ),
                TypedNode::Poly(n) => TypedNode::Poly(
                    self.inner
                        .add_filter(n, f.inner.clone())
                        .map_err(|e| PyValueError::new_err(e.to_string()))?,
                ),
                TypedNode::Multi(_) => {
                    return Err(PyTypeError::new_err(
                        "Slice requires ImageData, UnstructuredGrid, or PolyData input",
                    ));
                }
            }
        } else if let Ok(f) = filter.extract::<PyRef<'_, PyClip>>() {
            match input {
                TypedNode::Image(n) => TypedNode::Unstructured(
                    self.inner
                        .add_filter(n, f.inner.clone())
                        .map_err(|e| PyValueError::new_err(e.to_string()))?,
                ),
                TypedNode::Unstructured(n) => TypedNode::Unstructured(
                    self.inner
                        .add_filter(n, f.inner.clone())
                        .map_err(|e| PyValueError::new_err(e.to_string()))?,
                ),
                TypedNode::Poly(n) => TypedNode::Poly(
                    self.inner
                        .add_filter(n, f.inner.clone())
                        .map_err(|e| PyValueError::new_err(e.to_string()))?,
                ),
                TypedNode::Multi(_) => {
                    return Err(PyTypeError::new_err(
                        "Clip requires ImageData, UnstructuredGrid, or PolyData input",
                    ));
                }
            }
        } else if let Ok(f) = filter.extract::<PyRef<'_, PyGlyph>>() {
            match input {
                TypedNode::Image(n) => TypedNode::Poly(
                    self.inner
                        .add_filter(n, f.inner.clone())
                        .map_err(|e| PyValueError::new_err(e.to_string()))?,
                ),
                TypedNode::Unstructured(n) => TypedNode::Poly(
                    self.inner
                        .add_filter(n, f.inner.clone())
                        .map_err(|e| PyValueError::new_err(e.to_string()))?,
                ),
                TypedNode::Poly(n) => TypedNode::Poly(
                    self.inner
                        .add_filter(n, f.inner.clone())
                        .map_err(|e| PyValueError::new_err(e.to_string()))?,
                ),
                TypedNode::Multi(_) => {
                    return Err(PyTypeError::new_err(
                        "Glyph requires ImageData, UnstructuredGrid, or PolyData input",
                    ));
                }
            }
        } else {
            return Err(PyTypeError::new_err(
                "Pipeline.add_filter expects Threshold, Contour, Slice, Clip, or Glyph",
            ));
        };
        Ok(self.push_node(typed))
    }

    fn add_multiblock(&mut self, inputs: Vec<(String, usize)>) -> PyResult<usize> {
        let mut resolved = Vec::with_capacity(inputs.len());
        for (name, id) in inputs {
            resolved.push((name, self.get_node(id)?.id()));
        }
        let refs: Vec<(&str, NodeId)> =
            resolved.iter().map(|(name, id)| (name.as_str(), *id)).collect();
        let n =
            self.inner.add_multiblock(&refs).map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(self.push_node(TypedNode::Multi(n)))
    }

    fn update<'py>(&mut self, py: Python<'py>, node_id: usize) -> PyResult<Py<PyAny>> {
        let id = self.get_node(node_id)?.id();
        let obj = self
            .inner
            .update_object(id, &Request::new())
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        data_object_to_py(py, (*obj).clone())
    }

    fn executions(&self, node_id: usize) -> PyResult<u64> {
        let id = self.get_node(node_id)?.id();
        self.inner.executions(id).map_err(|e| PyValueError::new_err(e.to_string()))
    }
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyPipeline>()?;
    Ok(())
}
