//! Conversions between `viskit::core` arrays/attributes and NumPy `ndarray`s.

use std::sync::Arc;

use numpy::{
    PyArray1, PyArrayMethods, PyReadonlyArray1, PyReadonlyArrayDyn, PyUntypedArrayMethods,
};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyDict;
use viskit::core::{Array, Attribute, Attributes, CellArray, DataArray, Points};

/// Converts a 1D `(N,)` or 2D `(N, C)` NumPy array into `(DataArray, n_tuples, components)`.
pub fn numpy_to_data_array(arr: &Bound<'_, PyAny>) -> PyResult<(DataArray, usize, usize)> {
    macro_rules! try_dtype {
        ($ty:ty, $variant:ident) => {
            if let Ok(ro) = arr.extract::<PyReadonlyArrayDyn<'_, $ty>>() {
                let shape = ro.shape();
                let (n_tuples, components) = match shape {
                    [n] => (*n, 1usize),
                    [n, c] if *c >= 1 => (*n, *c),
                    _ => {
                        return Err(PyValueError::new_err(format!(
                            "expected 1D (N,) or 2D (N, C>=1) array, got shape {shape:?}"
                        )));
                    }
                };
                let owned = ro.as_array().as_standard_layout().to_owned();
                let (vec, offset) = owned.into_raw_vec_and_offset();
                let slice: Vec<$ty> = match offset {
                    Some(off) if off > 0 => vec[off..].to_vec(),
                    _ => vec,
                };
                return Ok((DataArray::$variant(Arc::from(slice)), n_tuples, components));
            }
        };
    }

    try_dtype!(f64, F64);
    try_dtype!(f32, F32);
    try_dtype!(i64, I64);
    try_dtype!(i32, I32);
    try_dtype!(i16, I16);
    try_dtype!(i8, I8);
    try_dtype!(u64, U64);
    try_dtype!(u32, U32);
    try_dtype!(u16, U16);
    try_dtype!(u8, U8);

    Err(PyValueError::new_err(
        "unsupported NumPy dtype (expected float32, float64, int8..int64, or uint8..uint64)",
    ))
}

/// Converts a `DataArray` with `components` per tuple into a 1D `(N,)` or 2D `(N, C)` NumPy array.
pub fn data_array_to_numpy<'py>(
    py: Python<'py>,
    data: &DataArray,
    components: usize,
) -> PyResult<Py<PyAny>> {
    macro_rules! to_py {
        ($slice:expr) => {{
            let flat = $slice;
            if components == 1 {
                Ok(PyArray1::from_slice(py, flat).into_any().unbind())
            } else {
                let n = flat.len() / components;
                let arr1 = PyArray1::from_slice(py, flat);
                let arr2 = arr1
                    .reshape([n, components])
                    .map_err(|e| PyValueError::new_err(e.to_string()))?;
                Ok(arr2.into_any().unbind())
            }
        }};
    }

    match data {
        DataArray::F32(s) => to_py!(s.as_ref()),
        DataArray::F64(s) => to_py!(s.as_ref()),
        DataArray::I8(s) => to_py!(s.as_ref()),
        DataArray::I16(s) => to_py!(s.as_ref()),
        DataArray::I32(s) => to_py!(s.as_ref()),
        DataArray::I64(s) => to_py!(s.as_ref()),
        DataArray::U8(s) => to_py!(s.as_ref()),
        DataArray::U16(s) => to_py!(s.as_ref()),
        DataArray::U32(s) => to_py!(s.as_ref()),
        DataArray::U64(s) => to_py!(s.as_ref()),
    }
}

/// Converts a `viskit::core::Array` to a NumPy array.
pub fn array_to_numpy<'py>(py: Python<'py>, array: &Array) -> PyResult<Py<PyAny>> {
    data_array_to_numpy(py, array.data(), array.components())
}

/// Converts `Attributes` into a Python `dict[str, np.ndarray]`.
pub fn attributes_to_dict<'py>(
    py: Python<'py>,
    attrs: &Attributes,
) -> PyResult<Bound<'py, PyDict>> {
    let dict = PyDict::new(py);
    for array in attrs.arrays() {
        dict.set_item(array.name(), array_to_numpy(py, array)?)?;
    }
    Ok(dict)
}

/// Parses an active attribute role name.
pub fn parse_attribute(role: &str) -> PyResult<Attribute> {
    match role {
        "scalars" => Ok(Attribute::Scalars),
        "vectors" => Ok(Attribute::Vectors),
        "normals" => Ok(Attribute::Normals),
        "tcoords" => Ok(Attribute::TCoords),
        "tensors" => Ok(Attribute::Tensors),
        other => Err(PyValueError::new_err(format!(
            "unknown active attribute role '{other}' (expected scalars, vectors, normals, tcoords, or tensors)"
        ))),
    }
}

/// Adds a NumPy array to a cloned `Attributes`, optionally activating a role.
pub fn add_array_to_attributes(
    attrs: &Attributes,
    name: &str,
    arr: &Bound<'_, PyAny>,
    active: Option<&str>,
) -> PyResult<Attributes> {
    let (data, _n_tuples, components) = numpy_to_data_array(arr)?;
    let array =
        Array::new(name, components, data).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let mut updated = attrs.clone();
    let idx = updated.len();
    updated.push(array);
    if let Some(role) = active {
        let attr = parse_attribute(role)?;
        updated.set_active(attr, idx).map_err(|e| PyValueError::new_err(e.to_string()))?;
    }
    Ok(updated)
}

/// Extracts `(N, 3)` `float32` or `float64` points from a NumPy array.
pub fn extract_points(arr: &Bound<'_, PyAny>) -> PyResult<Points> {
    let (data, _n_tuples, components) = numpy_to_data_array(arr)?;
    if components != 3 {
        return Err(PyValueError::new_err(format!(
            "points must have shape (N, 3), got {components} components"
        )));
    }
    Points::new(data).map_err(|e| PyValueError::new_err(e.to_string()))
}

/// Converts `Points` to an `(N, 3)` `float32` or `float64` NumPy array.
pub fn points_to_numpy<'py>(py: Python<'py>, points: &Points) -> PyResult<Py<PyAny>> {
    data_array_to_numpy(py, points.data(), 3)
}

/// Extracts a `CellArray` from `(offsets, connectivity)` 1D `int64` NumPy arrays.
pub fn extract_cell_array(
    offsets: &Bound<'_, PyAny>,
    connectivity: &Bound<'_, PyAny>,
) -> PyResult<CellArray> {
    let off = offsets
        .extract::<PyReadonlyArray1<'_, i64>>()
        .map_err(|_| PyValueError::new_err("cell offsets must be a 1D int64 NumPy array"))?;
    let conn = connectivity
        .extract::<PyReadonlyArray1<'_, i64>>()
        .map_err(|_| PyValueError::new_err("cell connectivity must be a 1D int64 NumPy array"))?;
    let off_arc: Arc<[i64]> =
        Arc::from(off.as_slice().map_err(|e| PyValueError::new_err(e.to_string()))?);
    let conn_arc: Arc<[i64]> =
        Arc::from(conn.as_slice().map_err(|e| PyValueError::new_err(e.to_string()))?);
    CellArray::new(off_arc, conn_arc).map_err(|e| PyValueError::new_err(e.to_string()))
}

/// Converts a `CellArray` into a `(offsets, connectivity)` pair of 1D `int64` NumPy arrays.
pub fn cell_array_to_numpy<'py>(
    py: Python<'py>,
    cells: &CellArray,
) -> (Py<PyArray1<i64>>, Py<PyArray1<i64>>) {
    (
        PyArray1::from_slice(py, cells.offsets()).unbind(),
        PyArray1::from_slice(py, cells.connectivity()).unbind(),
    )
}

/// Extracts a 2D `(N, M)` `u8` array helper — unused directly; kept for RGBA image conversion.
pub fn rgba_image_to_numpy<'py>(
    py: Python<'py>,
    pixels: &[u8],
    width: usize,
    height: usize,
) -> PyResult<Py<PyAny>> {
    let arr1 = PyArray1::from_slice(py, pixels);
    let arr3 =
        arr1.reshape([height, width, 4]).map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok(arr3.into_any().unbind())
}
