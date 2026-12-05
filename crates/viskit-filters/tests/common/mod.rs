//! Vector arithmetic and point reading the filters' integration tests share. Declared
//! `pub mod common` by each test, so that a test leaving a helper unused does not warn.

use viskit_core::{DataArray, Points, PolyData};

/// `a × b`.
#[must_use]
pub fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// `a · b`.
#[must_use]
pub fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `a − b`.
#[must_use]
pub fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// `|a|`.
#[must_use]
pub fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

/// The points of `points`, `F32` or `F64`, as `f64`; any other element type panics.
#[must_use]
pub fn points_as_f64(points: &Points) -> Vec<[f64; 3]> {
    match points.data() {
        DataArray::F64(flat) => flat.as_chunks::<3>().0.to_vec(),
        DataArray::F32(flat) => flat.as_chunks::<3>().0.iter().map(|&p| p.map(f64::from)).collect(),
        DataArray::I8(_)
        | DataArray::I16(_)
        | DataArray::I32(_)
        | DataArray::I64(_)
        | DataArray::U8(_)
        | DataArray::U16(_)
        | DataArray::U32(_)
        | DataArray::U64(_) => panic!("unexpected point array"),
    }
}

/// The points of `poly`, which must be `F64`.
#[must_use]
pub fn points_f64(poly: &PolyData) -> Vec<[f64; 3]> {
    let DataArray::F64(flat) = poly.points().data() else { panic!("expected F64 points") };
    flat.as_chunks::<3>().0.to_vec()
}
