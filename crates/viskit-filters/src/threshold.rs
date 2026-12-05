//! `Threshold`: extracting cells whose point or cell scalar values pass a predicate.

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{
    Association, Attributes, CellArray, CellType, DataArray, ImageData, Points, UnstructuredGrid,
};

use crate::gather::{gather_attributes, gather_points, resolve_scalar, scalar_as_f64};
use crate::grid::{ImageTopology, image_points_f64};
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
        let attributes = [input.point_data(), input.cell_data(), input.field_data()];
        output_grid((points, cells, types), attributes, &kept_points, &kept_cells)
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
        let attributes = [input.point_data(), input.cell_data(), input.field_data()];
        output_grid((points, cells, types), attributes, &kept_points, &kept_cells)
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

/// The grid of `points`, `cells` and `types` that kept `kept_points` and `kept_cells` of
/// an input whose point, cell and field data are `attributes`: the point and cell data
/// gathered at what was kept, the field data whole.
fn output_grid(
    (points, cells, types): (Points, CellArray, Arc<[CellType]>),
    [point_data, cell_data, field_data]: [&Attributes; 3],
    kept_points: &[usize],
    kept_cells: &[usize],
) -> Result<UnstructuredGrid, Error> {
    Ok(UnstructuredGrid::new(points, cells, types)?
        .with_point_data(gather_attributes(point_data, kept_points)?)?
        .with_cell_data(gather_attributes(cell_data, kept_cells)?)?
        .with_field_data(field_data.clone()))
}

fn check_finite(bound: f64) -> Result<(), Error> {
    if !bound.is_finite() {
        return Err(Error::NonFiniteBound(bound));
    }
    Ok(())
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
    let types = Arc::from(vec![topo.cell_type(); kept_cells.len()]);
    Ok((cells, types))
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
        assert_eq!(t0.cell_type(), CellType::Vertex);
        assert_eq!(t0.corners(0), ([0, 0, 0, 0, 0, 0, 0, 0], 1));

        let t1 = ImageTopology::from_dimensions([1, 4, 1]);
        assert_eq!(t1.cell_type(), CellType::Line);
        assert_eq!(t1.corners(1), ([1, 2, 0, 0, 0, 0, 0, 0], 2));

        let t2 = ImageTopology::from_dimensions([2, 1, 3]);
        assert_eq!(t2.cell_type(), CellType::Pixel);
        assert_eq!(t2.corners(1), ([2, 3, 4, 5, 0, 0, 0, 0], 4));

        let t3 = ImageTopology::from_dimensions([4, 3, 3]);
        assert_eq!(t3.cell_type(), CellType::Voxel);
        assert_eq!(t3.corners(4), ([5, 6, 9, 10, 17, 18, 21, 22], 8));
        assert_eq!(t3.corners(7), ([13, 14, 17, 18, 25, 26, 29, 30], 8));
    }
}
