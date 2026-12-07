//! VTK file readers and writers (`viskit::io`).

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::PathBuf;

use pyo3::exceptions::{PyIOError, PyValueError};
use pyo3::prelude::*;
use viskit::io::{
    Compression, ReadOptions, WriteOptions, read_pvti, read_pvtp, read_pvtu, read_vti, read_vtk,
    read_vtm, read_vtp, read_vtu, write_vti, write_vtm, write_vtp, write_vtu,
};

use crate::core::{PyImageData, PyMultiBlock, PyPolyData, PyUnstructuredGrid, data_object_to_py};

const DEFAULT_LIMIT: u64 = 256 * 1024 * 1024;

fn parse_compression(name: &str) -> PyResult<Compression> {
    match name {
        "none" => Ok(Compression::None),
        "zlib" => Ok(Compression::Zlib),
        "lz4" => Ok(Compression::Lz4),
        other => Err(PyValueError::new_err(format!(
            "unknown compression '{other}' (expected 'none', 'zlib', or 'lz4')"
        ))),
    }
}

fn map_io_err(err: viskit::io::Error) -> PyErr {
    PyIOError::new_err(err.to_string())
}

fn open_reader(path: &PathBuf) -> PyResult<BufReader<File>> {
    File::open(path).map(BufReader::new).map_err(|e| PyIOError::new_err(e.to_string()))
}

fn open_writer(path: &PathBuf) -> PyResult<BufWriter<File>> {
    File::create(path).map(BufWriter::new).map_err(|e| PyIOError::new_err(e.to_string()))
}

#[pyfunction(name = "read_vti", signature = (path, *, limit=DEFAULT_LIMIT))]
fn py_read_vti(path: PathBuf, limit: u64) -> PyResult<PyImageData> {
    let inner = read_vti(open_reader(&path)?, &ReadOptions::new(limit)).map_err(map_io_err)?;
    Ok(PyImageData { inner })
}

#[pyfunction(name = "read_vtp", signature = (path, *, limit=DEFAULT_LIMIT))]
fn py_read_vtp(path: PathBuf, limit: u64) -> PyResult<PyPolyData> {
    let inner = read_vtp(open_reader(&path)?, &ReadOptions::new(limit)).map_err(map_io_err)?;
    Ok(PyPolyData { inner })
}

#[pyfunction(name = "read_vtu", signature = (path, *, limit=DEFAULT_LIMIT))]
fn py_read_vtu(path: PathBuf, limit: u64) -> PyResult<PyUnstructuredGrid> {
    let inner = read_vtu(open_reader(&path)?, &ReadOptions::new(limit)).map_err(map_io_err)?;
    Ok(PyUnstructuredGrid { inner })
}

#[pyfunction(name = "read_vtm", signature = (path, *, limit=DEFAULT_LIMIT))]
fn py_read_vtm(path: PathBuf, limit: u64) -> PyResult<PyMultiBlock> {
    let inner = read_vtm(&path, &ReadOptions::new(limit)).map_err(map_io_err)?;
    Ok(PyMultiBlock { inner })
}

#[pyfunction(name = "read_pvti", signature = (path, *, limit=DEFAULT_LIMIT))]
fn py_read_pvti(path: PathBuf, limit: u64) -> PyResult<PyMultiBlock> {
    let inner = read_pvti(&path, &ReadOptions::new(limit)).map_err(map_io_err)?;
    Ok(PyMultiBlock { inner })
}

#[pyfunction(name = "read_pvtp", signature = (path, *, limit=DEFAULT_LIMIT))]
fn py_read_pvtp(path: PathBuf, limit: u64) -> PyResult<PyMultiBlock> {
    let inner = read_pvtp(&path, &ReadOptions::new(limit)).map_err(map_io_err)?;
    Ok(PyMultiBlock { inner })
}

#[pyfunction(name = "read_pvtu", signature = (path, *, limit=DEFAULT_LIMIT))]
fn py_read_pvtu(path: PathBuf, limit: u64) -> PyResult<PyMultiBlock> {
    let inner = read_pvtu(&path, &ReadOptions::new(limit)).map_err(map_io_err)?;
    Ok(PyMultiBlock { inner })
}

#[pyfunction(name = "read_vtk", signature = (path, *, limit=DEFAULT_LIMIT))]
fn py_read_vtk(py: Python<'_>, path: PathBuf, limit: u64) -> PyResult<Py<PyAny>> {
    let obj = read_vtk(open_reader(&path)?, &ReadOptions::new(limit)).map_err(map_io_err)?;
    data_object_to_py(py, obj)
}

#[pyfunction(name = "write_vti", signature = (path, data, *, compression="none"))]
fn py_write_vti(path: PathBuf, data: &PyImageData, compression: &str) -> PyResult<()> {
    let opts = WriteOptions::default().compression(parse_compression(compression)?);
    write_vti(&data.inner, &opts, open_writer(&path)?).map_err(map_io_err)
}

#[pyfunction(name = "write_vtp", signature = (path, data, *, compression="none"))]
fn py_write_vtp(path: PathBuf, data: &PyPolyData, compression: &str) -> PyResult<()> {
    let opts = WriteOptions::default().compression(parse_compression(compression)?);
    write_vtp(&data.inner, &opts, open_writer(&path)?).map_err(map_io_err)
}

#[pyfunction(name = "write_vtu", signature = (path, data, *, compression="none"))]
fn py_write_vtu(path: PathBuf, data: &PyUnstructuredGrid, compression: &str) -> PyResult<()> {
    let opts = WriteOptions::default().compression(parse_compression(compression)?);
    write_vtu(&data.inner, &opts, open_writer(&path)?).map_err(map_io_err)
}

#[pyfunction(name = "write_vtm", signature = (path, data, *, compression="none"))]
fn py_write_vtm(path: PathBuf, data: &PyMultiBlock, compression: &str) -> PyResult<()> {
    let opts = WriteOptions::default().compression(parse_compression(compression)?);
    write_vtm(&data.inner, &opts, &path).map_err(map_io_err)
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(py_read_vti, m)?)?;
    m.add_function(wrap_pyfunction!(py_read_vtp, m)?)?;
    m.add_function(wrap_pyfunction!(py_read_vtu, m)?)?;
    m.add_function(wrap_pyfunction!(py_read_vtm, m)?)?;
    m.add_function(wrap_pyfunction!(py_read_pvti, m)?)?;
    m.add_function(wrap_pyfunction!(py_read_pvtp, m)?)?;
    m.add_function(wrap_pyfunction!(py_read_pvtu, m)?)?;
    m.add_function(wrap_pyfunction!(py_read_vtk, m)?)?;
    m.add_function(wrap_pyfunction!(py_write_vti, m)?)?;
    m.add_function(wrap_pyfunction!(py_write_vtp, m)?)?;
    m.add_function(wrap_pyfunction!(py_write_vtu, m)?)?;
    m.add_function(wrap_pyfunction!(py_write_vtm, m)?)?;
    Ok(())
}
