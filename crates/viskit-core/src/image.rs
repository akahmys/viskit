//! A regular grid of points, given by its dimensions, origin and spacing.

use crate::Error;
use crate::attributes::{Association, Attributes, with_tuples};

/// A regular grid: `dimensions` points along x, y and z, the first at `origin`, the next
/// `spacing` apart along each axis (VTK: `vtkImageData`).
///
/// The cells number, along each axis, 0 where there are no points and else the points
/// less one, but at least one; the cell count is their product, as VTK counts the cells of
/// a structured grid. So a grid of 1 × 1 × 1 points has one cell, and one of 2 × 2 × 1 one.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageData {
    dimensions: [usize; 3],
    origin: [f64; 3],
    spacing: [f64; 3],
    points: usize,
    cells: usize,
    point_data: Attributes,
    cell_data: Attributes,
    field_data: Attributes,
}

impl ImageData {
    /// A grid of `dimensions` points, with no arrays.
    ///
    /// # Errors
    ///
    /// [`Error::ImageTooLarge`] if the number of points overflows a `usize`.
    pub fn new(dimensions: [usize; 3], origin: [f64; 3], spacing: [f64; 3]) -> Result<Self, Error> {
        // A zero dimension gives no point, whatever the others, before any product overflows.
        let points = if dimensions.contains(&0) {
            0
        } else {
            dimensions
                .iter()
                .try_fold(1_usize, |product, &n| product.checked_mul(n))
                .ok_or(Error::ImageTooLarge(dimensions))?
        };
        let cells = dimensions
            .iter()
            .map(|&n| if n == 0 { 0 } else { n.saturating_sub(1).max(1) })
            .product();
        let none = Attributes::new();
        Ok(Self {
            dimensions,
            origin,
            spacing,
            points,
            cells,
            point_data: none.clone(),
            cell_data: none.clone(),
            field_data: none,
        })
    }

    /// The grid with `point_data` on its points.
    ///
    /// # Errors
    ///
    /// [`Error::TupleCount`] if an array does not hold one tuple per point.
    pub fn with_point_data(mut self, point_data: Attributes) -> Result<Self, Error> {
        self.point_data = with_tuples(point_data, self.points, Association::Point)?;
        Ok(self)
    }

    /// The grid with `cell_data` on its cells.
    ///
    /// # Errors
    ///
    /// [`Error::TupleCount`] if an array does not hold one tuple per cell.
    pub fn with_cell_data(mut self, cell_data: Attributes) -> Result<Self, Error> {
        self.cell_data = with_tuples(cell_data, self.cells, Association::Cell)?;
        Ok(self)
    }

    /// The grid with `field_data`, arrays of any length, on the whole of it.
    #[must_use]
    pub fn with_field_data(mut self, field_data: Attributes) -> Self {
        self.field_data = field_data;
        self
    }

    /// The number of points along x, y and z.
    #[must_use]
    pub fn dimensions(&self) -> [usize; 3] {
        self.dimensions
    }

    /// The position of the first point.
    #[must_use]
    pub fn origin(&self) -> [f64; 3] {
        self.origin
    }

    /// The distance between neighbouring points along each axis.
    #[must_use]
    pub fn spacing(&self) -> [f64; 3] {
        self.spacing
    }

    /// The number of points.
    #[must_use]
    pub fn n_points(&self) -> usize {
        self.points
    }

    /// The number of cells, counted as the type's documentation says.
    #[must_use]
    pub fn n_cells(&self) -> usize {
        self.cells
    }

    /// The arrays on the points.
    #[must_use]
    pub fn point_data(&self) -> &Attributes {
        &self.point_data
    }

    /// The arrays on the cells.
    #[must_use]
    pub fn cell_data(&self) -> &Attributes {
        &self.cell_data
    }

    /// The arrays on the whole grid.
    #[must_use]
    pub fn field_data(&self) -> &Attributes {
        &self.field_data
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::array::{Array, DataArray};

    fn image(dimensions: [usize; 3]) -> Result<ImageData, Error> {
        ImageData::new(dimensions, [0.0; 3], [1.0; 3])
    }

    #[test]
    fn cells_are_counted_as_vtk_counts_them() -> Result<(), Error> {
        let counts = [
            ([3, 4, 5], 60, 24),
            ([2, 2, 1], 4, 1),
            ([1, 1, 1], 1, 1),
            ([5, 1, 1], 5, 4),
            ([0, 4, 4], 0, 0),
        ];
        for (dimensions, points, cells) in counts {
            let image = image(dimensions)?;
            assert_eq!((image.n_points(), image.n_cells()), (points, cells), "{dimensions:?}");
        }
        Ok(())
    }

    #[test]
    fn dimensions_whose_points_overflow_are_refused() {
        let dimensions = [usize::MAX, 2, 1];
        assert_eq!(image(dimensions), Err(Error::ImageTooLarge(dimensions)));
    }

    #[test]
    fn a_zero_dimension_gives_no_point_whatever_the_order() -> Result<(), Error> {
        for dimensions in [[0, usize::MAX, 2], [usize::MAX, 2, 0], [2, 0, usize::MAX]] {
            let image = image(dimensions)?;
            assert_eq!((image.n_points(), image.n_cells()), (0, 0), "{dimensions:?}");
        }
        Ok(())
    }

    #[test]
    fn arrays_hold_one_tuple_per_point_or_cell() -> Result<(), Error> {
        let mut on_points = Attributes::new();
        on_points.push(Array::new("p", 1, DataArray::F32(vec![0.0; 8].into()))?);
        let mut on_cells = Attributes::new();
        on_cells.push(Array::new("c", 3, DataArray::F32(vec![0.0; 3].into()))?);
        let grid = image([2, 2, 2])?.with_point_data(on_points.clone())?;
        let grid = grid.with_cell_data(on_cells.clone())?;
        assert_eq!(grid.point_data().len() + grid.cell_data().len(), 2);
        assert!(matches!(
            image([2, 2, 2])?.with_cell_data(on_points),
            Err(Error::TupleCount { association: Association::Cell, tuples: 8, expected: 1, .. })
        ));
        assert!(matches!(
            image([2, 2, 2])?.with_point_data(on_cells),
            Err(Error::TupleCount { association: Association::Point, tuples: 1, expected: 8, .. })
        ));
        Ok(())
    }

    #[test]
    fn the_image_given_is_read_back() -> Result<(), Error> {
        // Each axis a different value, so that axes swapped are seen (TESTING.md T15).
        let mut field = Attributes::new();
        field.push(Array::new("f", 1, DataArray::U8(vec![7, 8].into()))?);
        let image = ImageData::new([4, 3, 2], [0.5, -1.5, 2.5], [0.25, 3.0, -7.0])?
            .with_field_data(field.clone());
        assert_eq!(image.dimensions(), [4, 3, 2]);
        assert_eq!(image.origin().map(f64::to_bits), [0.5, -1.5, 2.5].map(f64::to_bits));
        assert_eq!(image.spacing().map(f64::to_bits), [0.25, 3.0, -7.0].map(f64::to_bits));
        assert_eq!(image.field_data(), &field);
        Ok(())
    }
}
