//! A slice: the cells of regular grids an axis plane cuts, each drawn as the rectangle where
//! the plane meets it, in its value's colour (ADR-0025).

use viskit_core::{Array, Attribute, DataArray, DataObject, ImageData};

use crate::{Actor, ColourMap, Error};

/// An axis of the world, which a slice's plane is perpendicular to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Axis {
    /// The x axis.
    X,
    /// The y axis.
    Y,
    /// The z axis.
    Z,
}

impl Axis {
    fn index(self) -> usize {
        match self {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
        }
    }
}

impl Actor {
    /// An actor drawing the slice of `data` by the plane perpendicular to `axis` at the
    /// world coordinate `at` (ADR-0025).
    ///
    /// `data` is an `ImageData`, or a `MultiBlock` whose blocks, nested to any depth, are
    /// each one. A cell is cut when `at` lies from its lower face on `axis` up to, but not
    /// including, its upper one, so a plane on a face two cells share cuts one of them, and
    /// a plane on a grid's upper face cuts none. Each cut cell is drawn as the rectangle
    /// where the plane meets it, in `colour_map`'s colour of its active scalars (one
    /// component of any element type, read as f64): active cell scalars colour each
    /// rectangle uniformly, and if absent, active point scalars are linearly interpolated
    /// along `axis` to each corner of the rectangle and interpolated across it (ADR-0040).
    ///
    /// # Errors
    ///
    /// [`Error::NotSliced`] at the first dataset of another kind, and, at the first grid
    /// that has them, [`Error::NoScalars`] if it has neither active cell nor point scalars,
    /// [`Error::ScalarComponents`] if they have other than one component, and
    /// [`Error::GridNotFinite`] if its origin, its spacing or a corner of a rectangle is
    /// not finite.
    pub fn slice(
        data: &DataObject,
        axis: Axis,
        at: f64,
        colour_map: &ColourMap,
    ) -> Result<Self, Error> {
        let mut out = Rectangles::default();
        cut(data, axis.index(), at, colour_map, &mut out)?;
        Ok(Self::triangles(out.corners, out.colours))
    }
}

/// The rectangles cut so far, as two triangles each, with one colour per corner.
#[derive(Default)]
struct Rectangles {
    corners: Vec<[f64; 3]>,
    colours: Vec<[u8; 3]>,
}

/// Cuts each grid of `data`, walking nested `MultiBlock`s with a stack, in block order.
fn cut(
    data: &DataObject,
    axis: usize,
    at: f64,
    map: &ColourMap,
    out: &mut Rectangles,
) -> Result<(), Error> {
    let mut stack = vec![data];
    while let Some(data) = stack.pop() {
        match data {
            DataObject::Image(image) => cut_grid(image, axis, at, map, out)?,
            DataObject::Multi(blocks) => {
                stack.extend(blocks.blocks().iter().rev().map(|b| b.data()))
            }
            DataObject::Poly(_) => return Err(Error::NotSliced("PolyData")),
            DataObject::Unstructured(_) => return Err(Error::NotSliced("UnstructuredGrid")),
            DataObject::Sparse(_) => return Err(Error::NotSliced("SparseVolume")),
        }
    }
    Ok(())
}

/// Active single-component scalars on a grid's cells or points.
enum Scalars<'a> {
    Cell(&'a DataArray),
    Point(&'a DataArray),
}

/// The active scalars of `grid`'s cells or points, or why there are none to colour.
fn scalars(grid: &ImageData) -> Result<Scalars<'_>, Error> {
    if let Some(array) = grid.cell_data().active(Attribute::Scalars) {
        return check_components(array).map(Scalars::Cell);
    }
    if let Some(array) = grid.point_data().active(Attribute::Scalars) {
        return check_components(array).map(Scalars::Point);
    }
    Err(Error::NoScalars)
}

fn check_components(array: &Array) -> Result<&DataArray, Error> {
    if array.components() == 1 {
        Ok(array.data())
    } else {
        Err(Error::ScalarComponents(array.components()))
    }
}

fn cut_grid(
    grid: &ImageData,
    a: usize,
    at: f64,
    map: &ColourMap,
    out: &mut Rectangles,
) -> Result<(), Error> {
    let field = scalars(grid)?;
    let (origin, spacing, dims) = (grid.origin(), grid.spacing(), grid.dimensions());
    if !origin.iter().chain(&spacing).all(|c| c.is_finite()) {
        return Err(Error::GridNotFinite);
    }
    // Cells along each axis as ImageData counts them; the upper face of a cell along an
    // axis of one point is its lower one.
    let cells = dims.map(|d| if d == 0 { 0 } else { (d - 1).max(1) });
    let coord = |axis: usize, idx: usize| origin[axis] + to_f64(idx) * spacing[axis];
    let (b, c) = ((a + 1) % 3, (a + 2) % 3);
    for i in 0..cells[a] {
        let i1 = (i + 1).min(dims[a] - 1);
        let (a0, a1) = (coord(a, i), coord(a, i1));
        if !(a0.min(a1) <= at && at < a0.max(a1)) {
            continue;
        }
        let t = (at - a0) / (a1 - a0);
        for k in 0..cells[c] {
            let k1 = (k + 1).min(dims[c] - 1);
            let (c0, c1) = (coord(c, k), coord(c, k1));
            for j in 0..cells[b] {
                let j1 = (j + 1).min(dims[b] - 1);
                let (b0, b1) = (coord(b, j), coord(b, j1));
                let corner = |u: f64, v: f64| {
                    let mut p = [0.0; 3];
                    (p[a], p[b], p[c]) = (at, u, v);
                    p
                };
                let rectangle = [corner(b0, c0), corner(b1, c0), corner(b1, c1), corner(b0, c1)];
                if !rectangle.iter().flatten().all(|x| x.is_finite()) {
                    return Err(Error::GridNotFinite);
                }
                let colours =
                    quad_colours(&field, dims, cells, [a, b, c], [i, i1, j, j1, k, k1], t, map);
                let [p0, p1, p2, p3] = rectangle;
                let [q0, q1, q2, q3] = colours;
                out.corners.extend([p0, p1, p2, p0, p2, p3]);
                out.colours.extend([q0, q1, q2, q0, q2, q3]);
            }
        }
    }
    Ok(())
}

/// The four corner colours of a cut cell's rectangle in `(b0,c0), (b1,c0), (b1,c1), (b0,c1)`
/// order.
fn quad_colours(
    field: &Scalars<'_>,
    dims: [usize; 3],
    cells: [usize; 3],
    axes: [usize; 3],
    idx: [usize; 6],
    t: f64,
    map: &ColourMap,
) -> [[u8; 3]; 4] {
    let [a, b, c] = axes;
    let [i, i1, j, j1, k, k1] = idx;
    match *field {
        Scalars::Cell(values) => {
            let mut p = [0; 3];
            (p[a], p[b], p[c]) = (i, j, k);
            let cell = p[0] + cells[0] * (p[1] + cells[1] * p[2]);
            [map.colour(value(values, cell)); 4]
        }
        Scalars::Point(values) => {
            let sample = |jb: usize, kc: usize| {
                let mut p0 = [0; 3];
                (p0[a], p0[b], p0[c]) = (i, jb, kc);
                let mut p1 = p0;
                p1[a] = i1;
                let v0 = value(values, p0[0] + dims[0] * (p0[1] + dims[1] * p0[2]));
                let v1 = value(values, p1[0] + dims[0] * (p1[1] + dims[1] * p1[2]));
                map.colour(v0 + t * (v1 - v0))
            };
            [sample(j, k), sample(j1, k), sample(j1, k1), sample(j, k1)]
        }
    }
}

/// The value at `index`, as f64; `ImageData` holds one per cell.
fn value(data: &DataArray, index: usize) -> f64 {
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
    debug_assert!(found.is_some(), "ImageData::with_cell_data holds a value to each cell");
    found.unwrap_or(f64::NAN)
}

/// `x` rounded to the nearest f64: its two halves are exact, and their sum is rounded once.
fn from_i64(x: i64) -> f64 {
    let high = i32::try_from(x >> 32).unwrap_or_default();
    let low = u32::try_from(x & 0xFFFF_FFFF).unwrap_or_default();
    f64::from(high) * 4_294_967_296.0 + f64::from(low)
}

/// `x` rounded to the nearest f64, as [`from_i64`] rounds.
fn from_u64(x: u64) -> f64 {
    let high = u32::try_from(x >> 32).unwrap_or_default();
    let low = u32::try_from(x & 0xFFFF_FFFF).unwrap_or_default();
    f64::from(high) * 4_294_967_296.0 + f64::from(low)
}

fn to_f64(index: usize) -> f64 {
    from_u64(u64::try_from(index).unwrap_or(u64::MAX))
}
