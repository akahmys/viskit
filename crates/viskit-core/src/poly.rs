//! Polygonal data: points, and vertices, lines, polygons and triangle strips over them.

use crate::Error;
use crate::attributes::{Association, Attributes, with_tuples};
use crate::cells::CellArray;
use crate::points::Points;

/// Points, and vertices, lines, polygons and triangle strips over them (VTK:
/// `vtkPolyData`).
///
/// Its cells are numbered vertices first, then lines, polygons and strips, as VTK numbers
/// them; cell data follows that order.
#[derive(Debug, Clone, PartialEq)]
pub struct PolyData {
    points: Points,
    verts: CellArray,
    lines: CellArray,
    polys: CellArray,
    strips: CellArray,
    point_data: Attributes,
    cell_data: Attributes,
    field_data: Attributes,
}

impl PolyData {
    /// Polygonal data of `points`, with vertices (and poly-vertices), lines (and
    /// poly-lines), polygons and triangle strips over them, and no arrays.
    ///
    /// # Errors
    ///
    /// [`Error::PointIndex`] at the first connectivity entry, of the vertices, lines,
    /// polygons and strips in that order, that names no point.
    pub fn new(
        points: Points,
        verts: CellArray,
        lines: CellArray,
        polys: CellArray,
        strips: CellArray,
    ) -> Result<Self, Error> {
        for kind in [&verts, &lines, &polys, &strips] {
            kind.check_points(points.len())?;
        }
        let none = Attributes::new();
        Ok(Self {
            points,
            verts,
            lines,
            polys,
            strips,
            point_data: none.clone(),
            cell_data: none.clone(),
            field_data: none,
        })
    }

    /// The data with `point_data` on its points.
    ///
    /// # Errors
    ///
    /// [`Error::TupleCount`] if an array does not hold one tuple per point.
    pub fn with_point_data(mut self, point_data: Attributes) -> Result<Self, Error> {
        self.point_data = with_tuples(point_data, self.points.len(), Association::Point)?;
        Ok(self)
    }

    /// The data with `cell_data` on its cells, of every kind.
    ///
    /// # Errors
    ///
    /// [`Error::TupleCount`] if an array does not hold one tuple per cell.
    pub fn with_cell_data(mut self, cell_data: Attributes) -> Result<Self, Error> {
        self.cell_data = with_tuples(cell_data, self.n_cells(), Association::Cell)?;
        Ok(self)
    }

    /// The data with `field_data`, arrays of any length, on the whole of it.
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

    /// The vertices and poly-vertices.
    #[must_use]
    pub fn verts(&self) -> &CellArray {
        &self.verts
    }

    /// The lines and poly-lines.
    #[must_use]
    pub fn lines(&self) -> &CellArray {
        &self.lines
    }

    /// The polygons.
    #[must_use]
    pub fn polys(&self) -> &CellArray {
        &self.polys
    }

    /// The triangle strips.
    #[must_use]
    pub fn strips(&self) -> &CellArray {
        &self.strips
    }

    /// The number of points.
    #[must_use]
    pub fn n_points(&self) -> usize {
        self.points.len()
    }

    /// The number of cells, of every kind.
    #[must_use]
    pub fn n_cells(&self) -> usize {
        self.verts.len() + self.lines.len() + self.polys.len() + self.strips.len()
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

    /// The arrays on the whole of the data.
    #[must_use]
    pub fn field_data(&self) -> &Attributes {
        &self.field_data
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::array::{Array, DataArray};

    fn cells(offsets: &[i64], connectivity: &[i64]) -> Result<CellArray, Error> {
        CellArray::new(Arc::from(offsets), Arc::from(connectivity))
    }

    /// A different number of cells of each kind, 1, 2, 3 and 4, so that a count taken
    /// from the wrong kind, or subtracted, is seen (TESTING.md T15).
    fn square() -> Result<PolyData, Error> {
        let points = Points::new(DataArray::F32(vec![0.0; 12].into()))?;
        let verts = cells(&[0, 1], &[0])?;
        let lines = cells(&[0, 2, 4], &[0, 1, 1, 2])?;
        let polys = cells(&[0, 3, 6, 9], &[0, 1, 2, 1, 2, 3, 2, 3, 0])?;
        let strips = cells(&[0, 3, 6, 9, 12], &[0, 1, 2, 1, 2, 3, 2, 3, 0, 3, 0, 1])?;
        PolyData::new(points, verts, lines, polys, strips)
    }

    #[test]
    fn cells_of_every_kind_are_counted() -> Result<(), Error> {
        let square = square()?;
        assert_eq!((square.n_points(), square.n_cells()), (4, 10));
        let kinds = [square.verts(), square.lines(), square.polys(), square.strips()];
        assert_eq!(kinds.map(CellArray::len), [1, 2, 3, 4]);
        let mut on_cells = Attributes::new();
        on_cells.push(Array::new("c", 1, DataArray::U8(vec![0; 10].into()))?);
        assert_eq!(square.with_cell_data(on_cells)?.cell_data().len(), 1);
        Ok(())
    }

    #[test]
    fn a_cell_naming_no_point_is_refused() -> Result<(), Error> {
        let points = Points::new(DataArray::F64(vec![0.0; 9].into()))?;
        let strips = cells(&[0, 4], &[0, 1, 2, 3])?;
        let empty = CellArray::empty;
        let made = PolyData::new(points, empty(), empty(), empty(), strips);
        assert_eq!(made, Err(Error::PointIndex { index: 3, value: 3, points: 3 }));
        Ok(())
    }

    #[test]
    fn cell_data_of_another_tuple_count_is_refused() -> Result<(), Error> {
        let mut on_cells = Attributes::new();
        on_cells.push(Array::new("c", 1, DataArray::U8(vec![0; 9].into()))?);
        assert!(matches!(
            square()?.with_cell_data(on_cells),
            Err(Error::TupleCount { association: Association::Cell, tuples: 9, expected: 10, .. })
        ));
        Ok(())
    }

    #[test]
    fn the_data_given_is_read_back() -> Result<(), Error> {
        let mut on_points = Attributes::new();
        on_points.push(Array::new("p", 1, DataArray::I8(vec![1, 2, 3, 4].into()))?);
        let mut field = Attributes::new();
        field.push(Array::new("f", 2, DataArray::F64(vec![0.5; 6].into()))?);
        let data = square()?.with_point_data(on_points.clone())?.with_field_data(field.clone());
        assert_eq!(data.points().len(), 4);
        assert_eq!(data.point_data(), &on_points);
        assert_eq!(data.field_data(), &field);
        assert!(data.cell_data().is_empty());
        Ok(())
    }
}
