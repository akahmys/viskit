//! `Threshold`: extracting cells whose point or cell scalar values pass a predicate.

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{
    Association, Attribute, Attributes, CellArray, CellType, DataArray, ImageData, Points,
    UnstructuredGrid,
};

use crate::gather::{from_u64, gather_attributes, gather_points, scalar_as_f64};
use crate::{Error, Filter};

/// Which scalar array [`Threshold`] tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScalarSource {
    /// The active `Scalars` array on `point_data` or `cell_data`.
    Active(Association),
    /// The first array with this name on `point_data` or `cell_data`.
    Named(Association, String),
}

/// How [`Threshold`] evaluates a cell when testing point scalars.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PointMode {
    /// Keep a cell only when every vertex passes the predicate (VTK's `AllScalars = true`).
    #[default]
    All,
    /// Keep a cell when at least one vertex passes the predicate (VTK's `AllScalars = false`).
    Any,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Predicate {
    Between { lower: f64, upper: f64 },
    Below(f64),
    Above(f64),
}

impl Predicate {
    fn matches(self, value: f64) -> bool {
        match self {
            Self::Between { lower, upper } => lower <= value && value <= upper,
            Self::Below(upper) => value <= upper,
            Self::Above(lower) => value >= lower,
        }
    }
}

/// Extracts cells of an [`UnstructuredGrid`] or [`ImageData`] whose scalar values satisfy a
/// predicate (ADR-0029).
///
/// Range endpoints are inclusive, `NaN` fails every range predicate (and is kept when
/// [`Threshold::invert`] is enabled), and cells with zero points are always dropped.
/// Surviving cells keep their input order and surviving points are compacted in ascending
/// original index order.
#[derive(Debug, Clone, PartialEq)]
pub struct Threshold {
    source: ScalarSource,
    predicate: Predicate,
    point_mode: PointMode,
    invert: bool,
}

impl Threshold {
    /// Keeps cells whose values lie in `[lower, upper]` (inclusive).
    ///
    /// # Errors
    ///
    /// [`Error::NonFiniteBound`] if either bound is `NaN` or infinite, and
    /// [`Error::InvertedRange`] if `lower > upper`.
    pub fn between(source: ScalarSource, lower: f64, upper: f64) -> Result<Self, Error> {
        check_finite(lower)?;
        check_finite(upper)?;
        if lower > upper {
            return Err(Error::InvertedRange { lower, upper });
        }
        Ok(Self {
            source,
            predicate: Predicate::Between { lower, upper },
            point_mode: PointMode::All,
            invert: false,
        })
    }

    /// Keeps cells whose values are at most `upper` (`value <= upper`).
    ///
    /// # Errors
    ///
    /// [`Error::NonFiniteBound`] if `upper` is `NaN` or infinite.
    pub fn below(source: ScalarSource, upper: f64) -> Result<Self, Error> {
        check_finite(upper)?;
        Ok(Self {
            source,
            predicate: Predicate::Below(upper),
            point_mode: PointMode::All,
            invert: false,
        })
    }

    /// Keeps cells whose values are at least `lower` (`value >= lower`).
    ///
    /// # Errors
    ///
    /// [`Error::NonFiniteBound`] if `lower` is `NaN` or infinite.
    pub fn above(source: ScalarSource, lower: f64) -> Result<Self, Error> {
        check_finite(lower)?;
        Ok(Self {
            source,
            predicate: Predicate::Above(lower),
            point_mode: PointMode::All,
            invert: false,
        })
    }

    /// Sets how point scalars decide whether a cell passes (default: [`PointMode::All`]).
    #[must_use]
    pub fn point_mode(mut self, mode: PointMode) -> Self {
        self.point_mode = mode;
        self
    }

    /// When `invert` is true, keeps cells that fail the predicate instead (default: `false`).
    #[must_use]
    pub fn invert(mut self, invert: bool) -> Self {
        self.invert = invert;
        self
    }

    fn cell_kept(
        &self,
        association: Association,
        scalars: &DataArray,
        cell_index: usize,
        mut points: impl ExactSizeIterator<Item = usize>,
    ) -> bool {
        if points.len() == 0 {
            return false;
        }
        let passes = match association {
            Association::Cell => self.predicate.matches(scalar_as_f64(scalars, cell_index)),
            Association::Point => match self.point_mode {
                PointMode::All => points.all(|p| self.predicate.matches(scalar_as_f64(scalars, p))),
                PointMode::Any => points.any(|p| self.predicate.matches(scalar_as_f64(scalars, p))),
            },
        };
        passes ^ self.invert
    }

    fn threshold_unstructured(&self, input: &UnstructuredGrid) -> Result<UnstructuredGrid, Error> {
        let (association, scalars) =
            resolve_scalar(input.point_data(), input.cell_data(), &self.source)?;
        let kept_cells: Vec<usize> = (0..input.n_cells())
            .into_par_iter()
            .filter(|&cell_index| {
                let slice = input.cells().cell(cell_index).unwrap_or(&[]);
                let pts = slice.iter().map(|&p| usize::try_from(p).unwrap_or(0));
                self.cell_kept(association, scalars, cell_index, pts)
            })
            .collect();

        let used = mark_unstructured_points(input, &kept_cells);
        let (kept_points, old_to_new) = compact_points(&used);
        let (cells, types) = gather_unstructured_cells(input, &kept_cells, &old_to_new)?;
        let points = gather_points(input.points(), &kept_points)?;
        let point_data = gather_attributes(input.point_data(), &kept_points)?;
        let cell_data = gather_attributes(input.cell_data(), &kept_cells)?;
        let out = UnstructuredGrid::new(points, cells, types)?
            .with_point_data(point_data)?
            .with_cell_data(cell_data)?
            .with_field_data(input.field_data().clone());
        Ok(out)
    }

    fn threshold_image(&self, input: &ImageData) -> Result<UnstructuredGrid, Error> {
        let (association, scalars) =
            resolve_scalar(input.point_data(), input.cell_data(), &self.source)?;
        if input.n_cells() == 0 {
            return empty_image_output(input);
        }
        let topo = ImageTopology::from_dimensions(input.dimensions());
        let kept_cells: Vec<usize> = (0..input.n_cells())
            .into_par_iter()
            .filter(|&cell_index| {
                let (corners, len) = topo.corners(cell_index);
                self.cell_kept(association, scalars, cell_index, corners[..len].iter().copied())
            })
            .collect();

        let used = mark_image_points(&topo, input.n_points(), &kept_cells);
        let (kept_points, old_to_new) = compact_points(&used);
        let (cells, types) = gather_image_cells(&topo, &kept_cells, &old_to_new)?;
        let points = image_points_f64(input, &kept_points)?;
        let point_data = gather_attributes(input.point_data(), &kept_points)?;
        let cell_data = gather_attributes(input.cell_data(), &kept_cells)?;
        let out = UnstructuredGrid::new(points, cells, types)?
            .with_point_data(point_data)?
            .with_cell_data(cell_data)?
            .with_field_data(input.field_data().clone());
        Ok(out)
    }
}

impl Filter<UnstructuredGrid> for Threshold {
    type Output = UnstructuredGrid;

    fn execute(&self, input: &UnstructuredGrid) -> Result<UnstructuredGrid, Error> {
        self.threshold_unstructured(input)
    }
}

impl Filter<ImageData> for Threshold {
    type Output = UnstructuredGrid;

    fn execute(&self, input: &ImageData) -> Result<UnstructuredGrid, Error> {
        self.threshold_image(input)
    }
}

fn check_finite(bound: f64) -> Result<(), Error> {
    if !bound.is_finite() {
        return Err(Error::NonFiniteBound(bound));
    }
    Ok(())
}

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

fn resolve_scalar<'a>(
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

fn compact_points(used: &[bool]) -> (Vec<usize>, Vec<i64>) {
    let mut kept_points = Vec::new();
    let mut old_to_new = vec![0_i64; used.len()];
    for (old, (&is_used, slot)) in used.iter().zip(old_to_new.iter_mut()).enumerate() {
        if is_used {
            *slot = i64::try_from(kept_points.len()).unwrap_or(i64::MAX);
            kept_points.push(old);
        }
    }
    (kept_points, old_to_new)
}

fn mark_unstructured_points(input: &UnstructuredGrid, kept_cells: &[usize]) -> Vec<bool> {
    let mut used = vec![false; input.n_points()];
    for &cell_index in kept_cells {
        for &p in input.cells().cell(cell_index).unwrap_or(&[]) {
            if let Ok(idx) = usize::try_from(p)
                && let Some(slot) = used.get_mut(idx)
            {
                *slot = true;
            }
        }
    }
    used
}

fn gather_unstructured_cells(
    input: &UnstructuredGrid,
    kept_cells: &[usize],
    old_to_new: &[i64],
) -> Result<(CellArray, Arc<[CellType]>), Error> {
    let mut offsets = vec![0_i64];
    let mut connectivity = Vec::new();
    let mut types = Vec::with_capacity(kept_cells.len());
    for &cell_index in kept_cells {
        let slice = input.cells().cell(cell_index).unwrap_or(&[]);
        for &p in slice {
            let old = usize::try_from(p).unwrap_or(0);
            connectivity.push(old_to_new.get(old).copied().unwrap_or_default());
        }
        offsets.push(i64::try_from(connectivity.len()).unwrap_or(i64::MAX));
        if let Some(&cell_type) = input.types().get(cell_index) {
            types.push(cell_type);
        }
    }
    let cells = CellArray::new(Arc::from(offsets), Arc::from(connectivity))?;
    Ok((cells, Arc::from(types)))
}

struct ImageTopology {
    nx: usize,
    stride_xy: usize,
    cx: usize,
    cy: usize,
    active_strides: [usize; 3],
    n_corners: usize,
    cell_type: CellType,
}

impl ImageTopology {
    fn from_dimensions(dims: [usize; 3]) -> Self {
        let [nx, ny, nz] = dims;
        let stride_xy = nx * ny;
        let cx = (nx - 1).max(1);
        let cy = (ny - 1).max(1);
        let mut active_strides = [0_usize; 3];
        let mut active = 0_usize;
        for (dim, stride) in [(nx, 1), (ny, nx), (nz, stride_xy)] {
            if dim > 1 {
                active_strides[active] = stride;
                active += 1;
            }
        }
        let (cell_type, n_corners) = match active {
            0 => (CellType::Vertex, 1),
            1 => (CellType::Line, 2),
            2 => (CellType::Pixel, 4),
            _ => (CellType::Voxel, 8),
        };
        Self { nx, stride_xy, cx, cy, active_strides, n_corners, cell_type }
    }

    fn corners(&self, cell_index: usize) -> ([usize; 8], usize) {
        let i = cell_index % self.cx;
        let j = (cell_index / self.cx) % self.cy;
        let k = cell_index / (self.cx * self.cy);
        let base = i + j * self.nx + k * self.stride_xy;
        let mut out = [0_usize; 8];
        for (corner, slot) in out[..self.n_corners].iter_mut().enumerate() {
            let mut offset = base;
            for (bit, &stride) in self.active_strides.iter().enumerate() {
                if (corner >> bit) & 1 != 0 {
                    offset += stride;
                }
            }
            *slot = offset;
        }
        (out, self.n_corners)
    }
}

fn mark_image_points(topo: &ImageTopology, n_points: usize, kept_cells: &[usize]) -> Vec<bool> {
    let mut used = vec![false; n_points];
    for &cell_index in kept_cells {
        let (corners, len) = topo.corners(cell_index);
        for &pt in &corners[..len] {
            if let Some(slot) = used.get_mut(pt) {
                *slot = true;
            }
        }
    }
    used
}

fn gather_image_cells(
    topo: &ImageTopology,
    kept_cells: &[usize],
    old_to_new: &[i64],
) -> Result<(CellArray, Arc<[CellType]>), Error> {
    let mut offsets = vec![0_i64];
    let mut connectivity = Vec::with_capacity(kept_cells.len() * topo.n_corners);
    for &cell_index in kept_cells {
        let (corners, len) = topo.corners(cell_index);
        for &pt in &corners[..len] {
            connectivity.push(old_to_new.get(pt).copied().unwrap_or_default());
        }
        offsets.push(i64::try_from(connectivity.len()).unwrap_or(i64::MAX));
    }
    let cells = CellArray::new(Arc::from(offsets), Arc::from(connectivity))?;
    let types = Arc::from(vec![topo.cell_type; kept_cells.len()]);
    Ok((cells, types))
}

fn image_points_f64(image: &ImageData, kept_points: &[usize]) -> Result<Points, Error> {
    let [nx, ny, _] = image.dimensions();
    let origin = image.origin();
    let spacing = image.spacing();
    let stride_xy = nx * ny;
    let mut coords = vec![0.0_f64; kept_points.len() * 3];
    coords.par_chunks_exact_mut(3).zip(kept_points.par_iter()).for_each(|(dst, &pt)| {
        let i = pt % nx;
        let j = (pt / nx) % ny;
        let k = pt / stride_xy;
        let ijk = [i, j, k];
        for axis in 0..3 {
            let c = u64::try_from(ijk[axis]).unwrap_or(u64::MAX);
            dst[axis] = origin[axis] + from_u64(c) * spacing[axis];
        }
    });
    Ok(Points::new(DataArray::F64(Arc::from(coords)))?)
}

fn empty_image_output(input: &ImageData) -> Result<UnstructuredGrid, Error> {
    let points = Points::new(DataArray::F64(Arc::from([])))?;
    let point_data = gather_attributes(input.point_data(), &[])?;
    let cell_data = gather_attributes(input.cell_data(), &[])?;
    let out = UnstructuredGrid::new(points, CellArray::empty(), Arc::from([]))?
        .with_point_data(point_data)?
        .with_cell_data(cell_data)?
        .with_field_data(input.field_data().clone());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_finite_and_inverted_bounds_are_refused() {
        let src = ScalarSource::Active(Association::Cell);
        for bad in [f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(Threshold::between(src.clone(), bad, 1.0), Err(Error::NonFiniteBound(bad)));
            assert_eq!(Threshold::between(src.clone(), 0.0, bad), Err(Error::NonFiniteBound(bad)));
            assert_eq!(Threshold::below(src.clone(), bad), Err(Error::NonFiniteBound(bad)));
            assert_eq!(Threshold::above(src.clone(), bad), Err(Error::NonFiniteBound(bad)));
        }
        for res in [
            Threshold::between(src.clone(), f64::NAN, 1.0),
            Threshold::between(src.clone(), 0.0, f64::NAN),
            Threshold::below(src.clone(), f64::NAN),
            Threshold::above(src.clone(), f64::NAN),
        ] {
            assert!(matches!(res, Err(Error::NonFiniteBound(x)) if x.is_nan()));
        }
        assert_eq!(
            Threshold::between(src, 2.0, 1.0),
            Err(Error::InvertedRange { lower: 2.0, upper: 1.0 })
        );
    }

    #[test]
    fn predicate_boundaries_and_nan_match_vtk() {
        let between = Predicate::Between { lower: 1.0, upper: 3.0 };
        assert!(!between.matches(0.5));
        assert!(between.matches(1.0));
        assert!(between.matches(2.0));
        assert!(between.matches(3.0));
        assert!(!between.matches(3.5));
        assert!(!between.matches(f64::NAN));

        let below = Predicate::Below(2.0);
        assert!(below.matches(1.0));
        assert!(below.matches(2.0));
        assert!(!below.matches(2.5));
        assert!(!below.matches(f64::NAN));

        let above = Predicate::Above(2.0);
        assert!(!above.matches(1.5));
        assert!(above.matches(2.0));
        assert!(above.matches(3.0));
        assert!(!above.matches(f64::NAN));
    }

    #[test]
    fn image_topology_covers_zero_to_three_dimensions() {
        let t0 = ImageTopology::from_dimensions([1, 1, 1]);
        assert_eq!(t0.cell_type, CellType::Vertex);
        assert_eq!(t0.corners(0), ([0, 0, 0, 0, 0, 0, 0, 0], 1));

        let t1 = ImageTopology::from_dimensions([1, 4, 1]);
        assert_eq!(t1.cell_type, CellType::Line);
        assert_eq!(t1.corners(1), ([1, 2, 0, 0, 0, 0, 0, 0], 2));

        let t2 = ImageTopology::from_dimensions([2, 1, 3]);
        assert_eq!(t2.cell_type, CellType::Pixel);
        assert_eq!(t2.corners(1), ([2, 3, 4, 5, 0, 0, 0, 0], 4));

        let t3 = ImageTopology::from_dimensions([4, 3, 3]);
        assert_eq!(t3.cell_type, CellType::Voxel);
        assert_eq!(t3.corners(4), ([5, 6, 9, 10, 17, 18, 21, 22], 8));
        assert_eq!(t3.corners(7), ([13, 14, 17, 18, 25, 26, 29, 30], 8));
    }
}
