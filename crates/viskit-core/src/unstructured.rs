//! An unstructured grid: points, and cells of any of the held types.

use std::sync::Arc;

use crate::Error;
use crate::attributes::{Association, Attributes, with_tuples};
use crate::cells::{CellArray, CellType, PointCount};
use crate::points::Points;

/// Points, and cells each of its own type (VTK: `vtkUnstructuredGrid`).
#[derive(Debug, Clone, PartialEq)]
pub struct UnstructuredGrid {
    points: Points,
    cells: CellArray,
    types: Arc<[CellType]>,
    point_data: Attributes,
    cell_data: Attributes,
    field_data: Attributes,
}

impl UnstructuredGrid {
    /// A grid of `points` and `cells`, cell `i` of type `types[i]`, with no arrays.
    ///
    /// # Errors
    ///
    /// [`Error::TypesCount`] if there is not one type per cell, [`Error::PointIndex`] at the
    /// first connectivity entry naming no point, and [`Error::CellSize`] at the first cell
    /// of a type with a fixed number of points that has another number.
    pub fn new(points: Points, cells: CellArray, types: Arc<[CellType]>) -> Result<Self, Error> {
        if types.len() != cells.len() {
            return Err(Error::TypesCount { types: types.len(), cells: cells.len() });
        }
        cells.check_points(points.len())?;
        for (index, (&cell_type, cell)) in types.iter().zip(cells.iter()).enumerate() {
            match cell_type.point_count() {
                PointCount::Fixed(expected) if cell.len() != expected => {
                    return Err(Error::CellSize { index, cell_type, points: cell.len(), expected });
                }
                PointCount::Fixed(_) | PointCount::Variable => {}
            }
        }
        let none = Attributes::new();
        Ok(Self {
            points,
            cells,
            types,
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
        self.point_data = with_tuples(point_data, self.points.len(), Association::Point)?;
        Ok(self)
    }

    /// The grid with `cell_data` on its cells.
    ///
    /// # Errors
    ///
    /// [`Error::TupleCount`] if an array does not hold one tuple per cell.
    pub fn with_cell_data(mut self, cell_data: Attributes) -> Result<Self, Error> {
        self.cell_data = with_tuples(cell_data, self.cells.len(), Association::Cell)?;
        Ok(self)
    }

    /// The grid with `field_data`, arrays of any length, on the whole of it.
    #[must_use]
    pub fn with_field_data(mut self, field_data: Attributes) -> Self {
        self.field_data = field_data;
        self
    }

    /// The points.
    #[must_use]
    pub fn points(&self) -> &Points {
        &self.points
    }

    /// The cells.
    #[must_use]
    pub fn cells(&self) -> &CellArray {
        &self.cells
    }

    /// The type of each cell.
    #[must_use]
    pub fn types(&self) -> &[CellType] {
        &self.types
    }

    /// The number of points.
    #[must_use]
    pub fn n_points(&self) -> usize {
        self.points.len()
    }

    /// The number of cells.
    #[must_use]
    pub fn n_cells(&self) -> usize {
        self.cells.len()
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

    fn points(n: usize) -> Result<Points, Error> {
        Points::new(DataArray::F64(vec![0.0; 3 * n].into()))
    }

    fn cells(offsets: &[i64], connectivity: &[i64]) -> Result<CellArray, Error> {
        CellArray::new(Arc::from(offsets), Arc::from(connectivity))
    }

    #[test]
    fn a_grid_holds_its_cells_and_their_types() -> Result<(), Error> {
        let types: Arc<[CellType]> = Arc::from([CellType::Tetra, CellType::Polygon]);
        let grid = UnstructuredGrid::new(
            points(5)?,
            cells(&[0, 4, 9], &[0, 1, 2, 3, 0, 1, 2, 3, 4])?,
            types,
        )?;
        assert_eq!((grid.n_points(), grid.n_cells()), (5, 2));
        assert_eq!(grid.types(), &[CellType::Tetra, CellType::Polygon]);
        let mut on_cells = Attributes::new();
        on_cells.push(Array::new("c", 1, DataArray::I64(vec![7, 8].into()))?);
        assert_eq!(grid.with_cell_data(on_cells)?.cell_data().len(), 1);
        Ok(())
    }

    #[test]
    fn a_type_count_unlike_the_cell_count_is_refused() -> Result<(), Error> {
        let made = UnstructuredGrid::new(points(3)?, cells(&[0, 3], &[0, 1, 2])?, Arc::from([]));
        assert_eq!(made, Err(Error::TypesCount { types: 0, cells: 1 }));
        Ok(())
    }

    #[test]
    fn a_cell_naming_no_point_is_refused() -> Result<(), Error> {
        let made = UnstructuredGrid::new(
            points(3)?,
            cells(&[0, 3], &[0, 1, 3])?,
            Arc::from([CellType::Triangle]),
        );
        assert_eq!(made, Err(Error::PointIndex { index: 2, value: 3, points: 3 }));
        Ok(())
    }

    #[test]
    fn a_fixed_cell_of_another_point_count_is_refused() -> Result<(), Error> {
        let made = UnstructuredGrid::new(
            points(4)?,
            cells(&[0, 3, 6], &[0, 1, 2, 0, 1, 2])?,
            Arc::from([CellType::Triangle, CellType::Quad]),
        );
        let refused =
            Error::CellSize { index: 1, cell_type: CellType::Quad, points: 3, expected: 4 };
        assert_eq!(made, Err(refused));
        Ok(())
    }

    #[test]
    fn point_data_of_another_tuple_count_is_refused() -> Result<(), Error> {
        let grid = UnstructuredGrid::new(
            points(3)?,
            cells(&[0, 3], &[0, 1, 2])?,
            Arc::from([CellType::Triangle]),
        )?;
        let mut on_points = Attributes::new();
        on_points.push(Array::new("p", 1, DataArray::F32(vec![0.0; 2].into()))?);
        assert!(matches!(
            grid.with_point_data(on_points),
            Err(Error::TupleCount { association: Association::Point, tuples: 2, expected: 3, .. })
        ));
        Ok(())
    }

    #[test]
    fn the_grid_given_is_read_back() -> Result<(), Error> {
        let given = cells(&[0, 3, 7], &[0, 1, 2, 0, 1, 2, 3])?;
        let grid = UnstructuredGrid::new(
            points(4)?,
            given.clone(),
            Arc::from([CellType::Triangle, CellType::Quad]),
        )?;
        let mut on_points = Attributes::new();
        on_points.push(Array::new("p", 1, DataArray::U16(vec![1, 2, 3, 4].into()))?);
        let mut field = Attributes::new();
        field.push(Array::new("f", 1, DataArray::I8(vec![9].into()))?);
        let grid = grid.with_point_data(on_points.clone())?.with_field_data(field.clone());
        assert_eq!(grid.cells(), &given);
        assert_eq!(grid.point_data(), &on_points);
        assert_eq!(grid.field_data(), &field);
        assert!(grid.cell_data().is_empty());
        Ok(())
    }
}
