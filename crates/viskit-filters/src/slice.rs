//! `Slice`: plane cutting across `ImageData`, `UnstructuredGrid`, and `PolyData` (ADR-0031).

use std::sync::Arc;

use viskit_core::{CellArray, DataArray, ImageData, Points, PolyData, UnstructuredGrid};

use crate::gather::gather_attributes;
use crate::grid::{ImageTopology, IndexedCell, all_image_points_f64, poly_cells};
use crate::marching_cubes::{extract_image_surfaces, grid_coords, ijk_world_pos};
use crate::slice_mesh::{SliceMeshInput, slice_indexed_cells};
use crate::{Error, Filter, Plane};

/// Slices `ImageData`, `UnstructuredGrid`, or `PolyData` along one or more signed distance
/// offsets from a [`Plane`] (ADR-0031).
///
/// Corners are classified by `d >= offset` versus `d < offset`, emitting triangles wound along
/// `-plane.normal()` for 3D cells, lines for 2D cells, and vertices for 1D/0D cells. Cells
/// containing any non-finite coordinate are skipped, shared intersections are welded
/// topologically, degenerate cells and unreferenced points are dropped, all `point_data`
/// arrays are linearly interpolated, `cell_data` is copied from cut source cells, active roles
/// are preserved, and `field_data` is shared.
#[derive(Debug, Clone, PartialEq)]
pub struct Slice {
    plane: Plane,
    offsets: Vec<f64>,
}

impl Slice {
    /// Slices along `plane` at zero signed distance (`offset = 0.0`).
    #[must_use]
    pub fn plane(plane: Plane) -> Self {
        Self { plane, offsets: vec![0.0] }
    }

    /// Slices along `plane` at every signed distance in `offsets`, concatenating results per
    /// offset in caller order.
    ///
    /// # Errors
    ///
    /// [`Error::NoSliceOffsets`] if `offsets` is empty, and [`Error::NonFiniteOffset`] at the
    /// first non-finite offset.
    pub fn offsets(plane: Plane, offsets: impl IntoIterator<Item = f64>) -> Result<Self, Error> {
        let collected: Vec<f64> = offsets.into_iter().collect();
        if collected.is_empty() {
            return Err(Error::NoSliceOffsets);
        }
        for &off in &collected {
            if !off.is_finite() {
                return Err(Error::NonFiniteOffset(off));
            }
        }
        Ok(Self { plane, offsets: collected })
    }
}

impl Filter<ImageData> for Slice {
    type Output = PolyData;

    fn execute(&self, input: &ImageData) -> Result<PolyData, Error> {
        slice_image_data(input, &self.plane, &self.offsets)
    }
}

impl Filter<UnstructuredGrid> for Slice {
    type Output = PolyData;

    fn execute(&self, input: &UnstructuredGrid) -> Result<PolyData, Error> {
        slice_unstructured(input, &self.plane, &self.offsets)
    }
}

impl Filter<PolyData> for Slice {
    type Output = PolyData;

    fn execute(&self, input: &PolyData) -> Result<PolyData, Error> {
        slice_polydata(input, &self.plane, &self.offsets)
    }
}

fn slice_unstructured(
    input: &UnstructuredGrid,
    plane: &Plane,
    offsets: &[f64],
) -> Result<PolyData, Error> {
    let mut cells = Vec::with_capacity(input.n_cells());
    for (idx, &cell_type) in input.types().iter().enumerate() {
        cells.push(IndexedCell { cell_type, points: input.cells().cell(idx).unwrap_or(&[]) });
    }
    slice_indexed_cells(&SliceMeshInput {
        points: input.points(),
        point_data: input.point_data(),
        cell_data: input.cell_data(),
        field_data: input.field_data(),
        cells: &cells,
        plane,
        offsets,
    })
}

fn slice_polydata(input: &PolyData, plane: &Plane, offsets: &[f64]) -> Result<PolyData, Error> {
    let cells = poly_cells(input);
    slice_indexed_cells(&SliceMeshInput {
        points: input.points(),
        point_data: input.point_data(),
        cell_data: input.cell_data(),
        field_data: input.field_data(),
        cells: &cells,
        plane,
        offsets,
    })
}

fn slice_image_data(image: &ImageData, plane: &Plane, offsets: &[f64]) -> Result<PolyData, Error> {
    if image.n_points() == 0 {
        return empty_image_slice(image);
    }
    let dims = image.dimensions();
    if dims[0] >= 2 && dims[1] >= 2 && dims[2] >= 2 {
        return slice_image_3d(image, plane, offsets);
    }
    slice_lower_image(image, plane, offsets)
}

fn empty_image_slice(image: &ImageData) -> Result<PolyData, Error> {
    let points = Points::new(DataArray::F64(Arc::from([])))?;
    let point_data = gather_attributes(image.point_data(), &[])?;
    let cell_data = gather_attributes(image.cell_data(), &[])?;
    let empty = CellArray::empty;
    Ok(PolyData::new(points, empty(), empty(), empty(), empty())?
        .with_point_data(point_data)?
        .with_cell_data(cell_data)?
        .with_field_data(image.field_data().clone()))
}

fn slice_lower_image(image: &ImageData, plane: &Plane, offsets: &[f64]) -> Result<PolyData, Error> {
    let points = all_image_points_f64(image)?;
    let topo = ImageTopology::from_dimensions(image.dimensions());
    let n_cells = image.n_cells();
    let stride = topo.n_corners;
    let mut flat = Vec::with_capacity(n_cells * stride);
    for c in 0..n_cells {
        let (corners, len) = topo.corners(c);
        for &pt in &corners[..len] {
            flat.push(i64::try_from(pt).unwrap_or(i64::MAX));
        }
    }
    let cells: Vec<IndexedCell<'_>> = flat
        .chunks_exact(stride)
        .map(|pts| IndexedCell { cell_type: topo.cell_type(), points: pts })
        .collect();
    slice_indexed_cells(&SliceMeshInput {
        points: &points,
        point_data: image.point_data(),
        cell_data: image.cell_data(),
        field_data: image.field_data(),
        cells: &cells,
        plane,
        offsets,
    })
}

fn slice_image_3d(image: &ImageData, plane: &Plane, offsets: &[f64]) -> Result<PolyData, Error> {
    let [nx, ny, _] = image.dimensions();
    let (origin, spacing) = (image.origin(), image.spacing());
    extract_image_surfaces(image, offsets, |pt| {
        plane.signed_distance(ijk_world_pos(origin, spacing, grid_coords(pt, nx, ny)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_constructor_rejects_empty_and_non_finite_values() {
        let p = Plane::from_origin_normal([0.0; 3], [0.0, 0.0, 1.0]).expect("plane");
        assert_eq!(Slice::offsets(p, []), Err(Error::NoSliceOffsets));
        for bad in [f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(Slice::offsets(p, [0.0, bad]), Err(Error::NonFiniteOffset(bad)));
        }
        assert!(matches!(
            Slice::offsets(p, [0.0, f64::NAN]),
            Err(Error::NonFiniteOffset(x)) if x.is_nan()
        ));
    }
}
