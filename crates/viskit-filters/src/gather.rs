//! Parallel tuple gathering, edge interpolation and scalar resolution across `viskit_core`
//! arrays.

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{
    Array, Association, Attribute, Attributes, CellArray, DataArray, ImageData, Points, PolyData,
};

use crate::{Error, ScalarSource};

/// Which array attributes a filter reads from.
fn attrs_for<'a>(
    point_data: &'a Attributes,
    cell_data: &'a Attributes,
    association: Association,
) -> &'a Attributes {
    match association {
        Association::Point => point_data,
        Association::Cell => cell_data,
    }
}

/// Resolves the single-component scalar array named by `source`.
pub(crate) fn resolve_scalar<'a>(
    point_data: &'a Attributes,
    cell_data: &'a Attributes,
    source: &ScalarSource,
) -> Result<(Association, &'a DataArray), Error> {
    let (association, array) = match source {
        ScalarSource::Active(assoc) => {
            let array = attrs_for(point_data, cell_data, *assoc)
                .active(Attribute::Scalars)
                .ok_or(Error::MissingActiveScalars(*assoc))?;
            (*assoc, array)
        }
        ScalarSource::Named(assoc, name) => {
            let array = attrs_for(point_data, cell_data, *assoc)
                .get(name)
                .ok_or_else(|| Error::MissingArray { association: *assoc, name: name.clone() })?;
            (*assoc, array)
        }
    };
    if array.components() != 1 {
        return Err(Error::ScalarComponents {
            name: array.name().to_owned(),
            components: array.components(),
        });
    }
    Ok((association, array.data()))
}

/// Copies all active role bindings from `src` onto `dst`, preserving indices even when array
/// names repeat.
fn copy_active_roles(src: &Attributes, dst: &mut Attributes) -> Result<(), Error> {
    for role in [
        Attribute::Scalars,
        Attribute::Vectors,
        Attribute::Normals,
        Attribute::TCoords,
        Attribute::Tensors,
    ] {
        if let Some(active) = src.active(role)
            && let Some(index) = src.arrays().iter().position(|a| std::ptr::eq(a, active))
        {
            dst.set_active(role, index)?;
        }
    }
    Ok(())
}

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
/// active attribute roles.
pub(crate) fn gather_attributes(attrs: &Attributes, kept: &[usize]) -> Result<Attributes, Error> {
    let mut out = Attributes::new();
    for array in attrs.arrays() {
        let gathered = gather_data_array(array.data(), array.components(), kept);
        out.push(Array::new(array.name(), array.components(), gathered)?);
    }
    copy_active_roles(attrs, &mut out)?;
    Ok(out)
}

/// An interpolation sample between two grid points `p0` and `p1` at fraction `t` in `[0, 1]`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct EdgeSample {
    pub(crate) p0: usize,
    pub(crate) p1: usize,
    pub(crate) t: f64,
}

trait Lerp: Copy + Default + Send + Sync {
    fn lerp(a: Self, b: Self, t: f64) -> Self;
}

impl Lerp for f64 {
    fn lerp(a: Self, b: Self, t: f64) -> Self {
        a + t * (b - a)
    }
}

impl Lerp for f32 {
    fn lerp(a: Self, b: Self, t: f64) -> Self {
        #[expect(clippy::cast_possible_truncation, reason = "interpolating Float32 point data")]
        let out = (f64::from(a) + t * (f64::from(b) - f64::from(a))) as f32;
        out
    }
}

macro_rules! impl_signed_lerp {
    ($($t:ty),+) => {
        $(impl Lerp for $t {
            fn lerp(a: Self, b: Self, t: f64) -> Self {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "convex combination of valid integers rounds inside target range"
                )]
                let out = (f64::from(a) + t * (f64::from(b) - f64::from(a))).round() as Self;
                out
            }
        })+
    };
}

macro_rules! impl_unsigned_lerp {
    ($($t:ty),+) => {
        $(impl Lerp for $t {
            fn lerp(a: Self, b: Self, t: f64) -> Self {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "convex combination of non-negative integers rounds inside target range"
                )]
                let out = (f64::from(a) + t * (f64::from(b) - f64::from(a))).round() as Self;
                out
            }
        })+
    };
}

impl_signed_lerp!(i8, i16, i32);
impl_unsigned_lerp!(u8, u16, u32);

impl Lerp for i64 {
    fn lerp(a: Self, b: Self, t: f64) -> Self {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "convex combination saturates at i64 bounds"
        )]
        let out = (from_i64(a) + t * (from_i64(b) - from_i64(a))).round() as i64;
        out
    }
}

impl Lerp for u64 {
    fn lerp(a: Self, b: Self, t: f64) -> Self {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "convex combination saturates at u64 bounds"
        )]
        let out = (from_u64(a) + t * (from_u64(b) - from_u64(a))).round() as u64;
        out
    }
}

fn interpolate_tuples<T: Lerp>(src: &[T], components: usize, samples: &[EdgeSample]) -> Vec<T> {
    let mut out = vec![T::default(); samples.len() * components];
    out.par_chunks_exact_mut(components).zip(samples.par_iter()).for_each(|(dst, sample)| {
        let s0 = sample.p0 * components;
        if sample.p0 == sample.p1 {
            dst.copy_from_slice(&src[s0..s0 + components]);
        } else {
            let s1 = sample.p1 * components;
            for (c, slot) in dst.iter_mut().enumerate() {
                *slot = T::lerp(src[s0 + c], src[s1 + c], sample.t);
            }
        }
    });
    out
}

pub(crate) fn interpolate_data_array(
    data: &DataArray,
    components: usize,
    samples: &[EdgeSample],
) -> DataArray {
    match data {
        DataArray::F32(v) => DataArray::F32(Arc::from(interpolate_tuples(v, components, samples))),
        DataArray::F64(v) => DataArray::F64(Arc::from(interpolate_tuples(v, components, samples))),
        DataArray::I8(v) => DataArray::I8(Arc::from(interpolate_tuples(v, components, samples))),
        DataArray::I16(v) => DataArray::I16(Arc::from(interpolate_tuples(v, components, samples))),
        DataArray::I32(v) => DataArray::I32(Arc::from(interpolate_tuples(v, components, samples))),
        DataArray::I64(v) => DataArray::I64(Arc::from(interpolate_tuples(v, components, samples))),
        DataArray::U8(v) => DataArray::U8(Arc::from(interpolate_tuples(v, components, samples))),
        DataArray::U16(v) => DataArray::U16(Arc::from(interpolate_tuples(v, components, samples))),
        DataArray::U32(v) => DataArray::U32(Arc::from(interpolate_tuples(v, components, samples))),
        DataArray::U64(v) => DataArray::U64(Arc::from(interpolate_tuples(v, components, samples))),
    }
}

/// Linearly interpolates every array of `attrs` across `samples`, preserving array order
/// and active attribute roles (ADR-0030).
pub(crate) fn interpolate_attributes(
    attrs: &Attributes,
    samples: &[EdgeSample],
) -> Result<Attributes, Error> {
    let mut out = Attributes::new();
    for array in attrs.arrays() {
        let interpolated = interpolate_data_array(array.data(), array.components(), samples);
        out.push(Array::new(array.name(), array.components(), interpolated)?);
    }
    copy_active_roles(attrs, &mut out)?;
    Ok(out)
}

/// The triangles cut from the cells of `image` as a `PolyData`: their points at `coords`,
/// three values each, each interpolated from `image`'s point data by its edge sample in
/// `samples`; `connectivity` three points to a triangle; each triangle's cell data that of
/// the cell of `image` it was cut from, in `source_cells`; and `image`'s field data
/// (ADR-0030, ADR-0031).
pub(crate) fn image_triangles(
    image: &ImageData,
    coords: Vec<f64>,
    connectivity: Vec<i64>,
    samples: &[EdgeSample],
    source_cells: &[usize],
) -> Result<PolyData, Error> {
    let n_tris = source_cells.len();
    let offsets: Vec<i64> =
        (0..=n_tris).map(|t| i64::try_from(t * 3).unwrap_or(i64::MAX)).collect();
    let points = Points::new(DataArray::F64(Arc::from(coords)))?;
    let polys = CellArray::new(Arc::from(offsets), Arc::from(connectivity))?;
    let point_data = interpolate_attributes(image.point_data(), samples)?;
    let cell_data = gather_attributes(image.cell_data(), source_cells)?;
    let empty = CellArray::empty;
    Ok(PolyData::new(points, empty(), empty(), polys, empty())?
        .with_point_data(point_data)?
        .with_cell_data(cell_data)?
        .with_field_data(image.field_data().clone()))
}

/// Convex combination sample of up to 8 original points (ADR-0032).
#[derive(Debug, Clone, Copy)]
pub(crate) struct WeightedSample {
    pub(crate) count: u8,
    pub(crate) terms: [(usize, f64); 8],
}

impl WeightedSample {
    /// Copies an existing point bit-for-bit without float round-tripping.
    pub(crate) fn point(p: usize) -> Self {
        let mut terms = [(0, 0.0); 8];
        terms[0] = (p, 1.0);
        Self { count: 1, terms }
    }

    /// Combines two distinct points with weight `1.0 - t` on `p0` and `t` on `p1`.
    pub(crate) fn edge(p0: usize, p1: usize, t: f64) -> Self {
        let mut terms = [(0, 0.0); 8];
        terms[0] = (p0, 1.0 - t);
        terms[1] = (p1, t);
        Self { count: 2, terms }
    }
}

trait Blend: Copy + Default + Send + Sync {
    fn to_f64(self) -> f64;
    fn from_blended(val: f64) -> Self;
}

impl Blend for f64 {
    fn to_f64(self) -> f64 {
        self
    }

    fn from_blended(val: f64) -> Self {
        val
    }
}

impl Blend for f32 {
    fn to_f64(self) -> f64 {
        f64::from(self)
    }

    fn from_blended(val: f64) -> Self {
        #[expect(clippy::cast_possible_truncation, reason = "blending Float32 point data")]
        let out = val as f32;
        out
    }
}

macro_rules! impl_signed_blend {
    ($($t:ty),+) => {
        $(impl Blend for $t {
            fn to_f64(self) -> f64 {
                f64::from(self)
            }

            fn from_blended(val: f64) -> Self {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "convex combination of valid integers rounds inside target range"
                )]
                let out = val.round() as Self;
                out
            }
        })+
    };
}

macro_rules! impl_unsigned_blend {
    ($($t:ty),+) => {
        $(impl Blend for $t {
            fn to_f64(self) -> f64 {
                f64::from(self)
            }

            fn from_blended(val: f64) -> Self {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "convex combination of non-negative integers rounds inside target range"
                )]
                let out = val.round() as Self;
                out
            }
        })+
    };
}

impl_signed_blend!(i8, i16, i32);
impl_unsigned_blend!(u8, u16, u32);

impl Blend for i64 {
    fn to_f64(self) -> f64 {
        from_i64(self)
    }

    fn from_blended(val: f64) -> Self {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "convex combination saturates at i64 bounds"
        )]
        let out = val.round() as i64;
        out
    }
}

impl Blend for u64 {
    fn to_f64(self) -> f64 {
        from_u64(self)
    }

    fn from_blended(val: f64) -> Self {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "convex combination saturates at u64 bounds"
        )]
        let out = val.round() as u64;
        out
    }
}

fn blend_tuples<T: Blend>(src: &[T], components: usize, samples: &[WeightedSample]) -> Vec<T> {
    let mut out = vec![T::default(); samples.len() * components];
    out.par_chunks_exact_mut(components).zip(samples.par_iter()).for_each(|(dst, sample)| {
        let count = usize::from(sample.count);
        if count == 1 {
            let s0 = sample.terms[0].0 * components;
            dst.copy_from_slice(&src[s0..s0 + components]);
        } else {
            for (c, slot) in dst.iter_mut().enumerate() {
                let mut acc = 0.0_f64;
                for &(idx, weight) in &sample.terms[..count] {
                    acc += weight * src[idx * components + c].to_f64();
                }
                *slot = T::from_blended(acc);
            }
        }
    });
    out
}

/// Blends `data` tuples using convex weights in `samples`, preserving the element type.
pub(crate) fn blend_data_array(
    data: &DataArray,
    components: usize,
    samples: &[WeightedSample],
) -> DataArray {
    match data {
        DataArray::F32(v) => DataArray::F32(Arc::from(blend_tuples(v, components, samples))),
        DataArray::F64(v) => DataArray::F64(Arc::from(blend_tuples(v, components, samples))),
        DataArray::I8(v) => DataArray::I8(Arc::from(blend_tuples(v, components, samples))),
        DataArray::I16(v) => DataArray::I16(Arc::from(blend_tuples(v, components, samples))),
        DataArray::I32(v) => DataArray::I32(Arc::from(blend_tuples(v, components, samples))),
        DataArray::I64(v) => DataArray::I64(Arc::from(blend_tuples(v, components, samples))),
        DataArray::U8(v) => DataArray::U8(Arc::from(blend_tuples(v, components, samples))),
        DataArray::U16(v) => DataArray::U16(Arc::from(blend_tuples(v, components, samples))),
        DataArray::U32(v) => DataArray::U32(Arc::from(blend_tuples(v, components, samples))),
        DataArray::U64(v) => DataArray::U64(Arc::from(blend_tuples(v, components, samples))),
    }
}

/// Blends every array of `attrs` across `samples`, preserving array order and active roles
/// (ADR-0032).
pub(crate) fn blend_attributes(
    attrs: &Attributes,
    samples: &[WeightedSample],
) -> Result<Attributes, Error> {
    let mut out = Attributes::new();
    for array in attrs.arrays() {
        let blended = blend_data_array(array.data(), array.components(), samples);
        out.push(Array::new(array.name(), array.components(), blended)?);
    }
    copy_active_roles(attrs, &mut out)?;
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

/// Converts a small point count `n` to `f64`, defaulting to `1.0` on overflow.
pub(crate) fn len_f64(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(1))
}
