//! Python bindings for `viskit` via `pyo3` and `numpy` (ADR-0042).

mod arrays;
mod core;
mod filters;
mod io;
mod pipeline;
mod render;

use pyo3::prelude::*;

/// Pure-Rust VTK-style scientific data, I/O, filters, pipeline and headless WebGPU drawing.
#[pymodule]
fn viskit(m: &Bound<'_, PyModule>) -> PyResult<()> {
    core::register(m)?;
    io::register(m)?;
    filters::register(m)?;
    pipeline::register(m)?;
    render::register(m)?;
    Ok(())
}
