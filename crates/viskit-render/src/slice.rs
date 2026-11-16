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
    /// where the plane meets it, in `colour_map`'s colour of the cell's value: the active
    /// scalars of the cell data, one component of any element type, read as f64.
    ///
    /// # Errors
    ///
    /// [`Error::NotSliced`] at the first dataset of another kind, and, at the first grid
    /// that has them, [`Error::PointScalars`] if its active scalars are on its points
    /// only, [`Error::NoScalars`] if it has none, [`Error::ScalarComponents`] if they have
    /// other than one component, and [`Error::GridNotFinite`] if its origin, its spacing
    /// or a corner of a rectangle is not finite.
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

/// The rectangles cut so far, as two triangles each, and a colour for each triangle.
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

/// The active scalars of `grid`'s cells, or why there are none to colour.
fn scalars(grid: &ImageData) -> Result<&Array, Error> {
    match grid.cell_data().active(Attribute::Scalars) {
        Some(array) if array.components() == 1 => Ok(array),
        Some(array) => Err(Error::ScalarComponents(array.components())),
        None if grid.point_data().active(Attribute::Scalars).is_some() => Err(Error::PointScalars),
        None => Err(Error::NoScalars),
    }
}

fn cut_grid(
    grid: &ImageData,
    a: usize,
    at: f64,
    map: &ColourMap,
    out: &mut Rectangles,
) -> Result<(), Error> {
    let values = scalars(grid)?.data();
    let (origin, spacing, dims) = (grid.origin(), grid.spacing(), grid.dimensions());
    if !origin.iter().chain(&spacing).all(|c| c.is_finite()) {
        return Err(Error::GridNotFinite);
    }
    // Cells along each axis as ImageData counts them; the upper face of a cell along an
    // axis of one point is its lower one.
    let cells = dims.map(|d| if d == 0 { 0 } else { (d - 1).max(1) });
    let span = |axis: usize, i: usize| {
        let lower = origin[axis] + to_f64(i) * spacing[axis];
        let upper = origin[axis] + to_f64((i + 1).min(dims[axis] - 1)) * spacing[axis];
        (lower.min(upper), lower.max(upper))
    };
    let (b, c) = ((a + 1) % 3, (a + 2) % 3);
    for i in 0..cells[a] {
        let (lower, upper) = span(a, i);
        if !(lower <= at && at < upper) {
            continue;
        }
        for k in 0..cells[c] {
            for j in 0..cells[b] {
                let mut index = [0; 3];
                (index[a], index[b], index[c]) = (i, j, k);
                let cell = index[0] + cells[0] * (index[1] + cells[1] * index[2]);
                let colour = map.colour(value(values, cell));
                let ((b0, b1), (c0, c1)) = (span(b, j), span(c, k));
                let corner = |u: f64, v: f64| {
                    let mut p = [0.0; 3];
                    (p[a], p[b], p[c]) = (at, u, v);
                    p
                };
                let rectangle = [corner(b0, c0), corner(b1, c0), corner(b1, c1), corner(b0, c1)];
                if !rectangle.iter().flatten().all(|x| x.is_finite()) {
                    return Err(Error::GridNotFinite);
                }
                let [p0, p1, p2, p3] = rectangle;
                out.corners.extend([p0, p1, p2, p0, p2, p3]);
                out.colours.extend([colour, colour]);
            }
        }
    }
    Ok(())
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
