//! Parallel tuple gathering and scalar conversion across all `viskit_core` array types.

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{Array, Attribute, Attributes, DataArray, Points};

use crate::Error;

/// Copies tuples at `kept` indices from `src` in parallel, preserving `kept` order.
fn gather_tuples<T: Copy + Default + Send + Sync>(
    src: &[T],
    components: usize,
    kept: &[usize],
) -> Vec<T> {
    let mut out = vec![T::default(); kept.len() * components];
    out.par_chunks_exact_mut(components).zip(kept.par_iter()).for_each(|(dst, &index)| {
        let start = index * components;
        dst.copy_from_slice(&src[start..start + components]);
    });
    out
}

/// Gathers `kept` tuples from `data`, preserving the element type.
pub(crate) fn gather_data_array(data: &DataArray, components: usize, kept: &[usize]) -> DataArray {
    match data {
        DataArray::F32(v) => DataArray::F32(Arc::from(gather_tuples(v, components, kept))),
        DataArray::F64(v) => DataArray::F64(Arc::from(gather_tuples(v, components, kept))),
        DataArray::I8(v) => DataArray::I8(Arc::from(gather_tuples(v, components, kept))),
        DataArray::I16(v) => DataArray::I16(Arc::from(gather_tuples(v, components, kept))),
        DataArray::I32(v) => DataArray::I32(Arc::from(gather_tuples(v, components, kept))),
        DataArray::I64(v) => DataArray::I64(Arc::from(gather_tuples(v, components, kept))),
        DataArray::U8(v) => DataArray::U8(Arc::from(gather_tuples(v, components, kept))),
        DataArray::U16(v) => DataArray::U16(Arc::from(gather_tuples(v, components, kept))),
        DataArray::U32(v) => DataArray::U32(Arc::from(gather_tuples(v, components, kept))),
        DataArray::U64(v) => DataArray::U64(Arc::from(gather_tuples(v, components, kept))),
    }
}

/// Gathers `kept` points while preserving `Float32` or `Float64` precision (ADR-0003).
pub(crate) fn gather_points(points: &Points, kept: &[usize]) -> Result<Points, Error> {
    Ok(Points::new(gather_data_array(points.data(), 3, kept))?)
}

/// Gathers `kept` tuples across every array of `attrs`, preserving array order and all
/// active attribute roles (even when arrays share a name).
pub(crate) fn gather_attributes(attrs: &Attributes, kept: &[usize]) -> Result<Attributes, Error> {
    let mut out = Attributes::new();
    for array in attrs.arrays() {
        let gathered = gather_data_array(array.data(), array.components(), kept);
        out.push(Array::new(array.name(), array.components(), gathered)?);
    }
    for role in [
        Attribute::Scalars,
        Attribute::Vectors,
        Attribute::Normals,
        Attribute::TCoords,
        Attribute::Tensors,
    ] {
        if let Some(active) = attrs.active(role)
            && let Some(index) = attrs.arrays().iter().position(|a| std::ptr::eq(a, active))
        {
            out.set_active(role, index)?;
        }
    }
    Ok(out)
}

/// Reads scalar tuple `index` as `f64` from a 1-component array.
pub(crate) fn scalar_as_f64(data: &DataArray, index: usize) -> f64 {
    let found = match data {
        DataArray::F32(v) => v.get(index).map(|&x| f64::from(x)),
        DataArray::F64(v) => v.get(index).copied(),
        DataArray::I8(v) => v.get(index).map(|&x| f64::from(x)),
        DataArray::I16(v) => v.get(index).map(|&x| f64::from(x)),
        DataArray::I32(v) => v.get(index).map(|&x| f64::from(x)),
        DataArray::I64(v) => v.get(index).map(|&x| from_i64(x)),
        DataArray::U8(v) => v.get(index).map(|&x| f64::from(x)),
        DataArray::U16(v) => v.get(index).map(|&x| f64::from(x)),
        DataArray::U32(v) => v.get(index).map(|&x| f64::from(x)),
        DataArray::U64(v) => v.get(index).map(|&x| from_u64(x)),
    };
    debug_assert!(found.is_some(), "scalar index is within dataset bounds");
    found.unwrap_or(f64::NAN)
}

/// `x` rounded to the nearest `f64`: its two halves are exact, and their sum rounds once.
pub(crate) fn from_i64(x: i64) -> f64 {
    let high = i32::try_from(x >> 32).unwrap_or_default();
    let low = u32::try_from(x & 0xFFFF_FFFF).unwrap_or_default();
    f64::from(high) * 4_294_967_296.0 + f64::from(low)
}

/// `x` rounded to the nearest `f64`, as [`from_i64`] rounds.
pub(crate) fn from_u64(x: u64) -> f64 {
    let high = u32::try_from(x >> 32).unwrap_or_default();
    let low = u32::try_from(x & 0xFFFF_FFFF).unwrap_or_default();
    f64::from(high) * 4_294_967_296.0 + f64::from(low)
}
