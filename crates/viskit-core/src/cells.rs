//! Cells: VTK's linear cell types, and cells as offsets into a connectivity.

use std::sync::Arc;

use crate::Error;

/// A cell's type, numbered as VTK numbers it. Only VTK's linear cells, 1 to 14, are held
/// (ADR-0006).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum CellType {
    /// A point.
    Vertex = 1,
    /// A set of points.
    PolyVertex = 2,
    /// A segment.
    Line = 3,
    /// A chain of segments.
    PolyLine = 4,
    /// A triangle.
    Triangle = 5,
    /// A strip of triangles.
    TriangleStrip = 6,
    /// A polygon.
    Polygon = 7,
    /// An axis-aligned rectangle.
    Pixel = 8,
    /// A quadrilateral.
    Quad = 9,
    /// A tetrahedron.
    Tetra = 10,
    /// An axis-aligned box.
    Voxel = 11,
    /// A hexahedron.
    Hexahedron = 12,
    /// A wedge.
    Wedge = 13,
    /// A pyramid.
    Pyramid = 14,
}

/// How many points a cell of a type has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointCount {
    /// Exactly this many.
    Fixed(usize),
    /// As many as each cell lists.
    Variable,
}

impl CellType {
    /// VTK's number for the type.
    #[must_use]
    pub fn id(self) -> u8 {
        self as u8
    }

    /// How many points a cell of the type has.
    #[must_use]
    pub fn point_count(self) -> PointCount {
        match self {
            Self::Vertex => PointCount::Fixed(1),
            Self::Line => PointCount::Fixed(2),
            Self::Triangle => PointCount::Fixed(3),
            Self::Pixel | Self::Quad | Self::Tetra => PointCount::Fixed(4),
            Self::Pyramid => PointCount::Fixed(5),
            Self::Wedge => PointCount::Fixed(6),
            Self::Voxel | Self::Hexahedron => PointCount::Fixed(8),
            Self::PolyVertex | Self::PolyLine | Self::TriangleStrip | Self::Polygon => {
                PointCount::Variable
            }
        }
    }
}

impl TryFrom<u8> for CellType {
    type Error = Error;

    /// The type VTK numbers `id`.
    ///
    /// # Errors
    ///
    /// [`Error::CellType`] if `id` is not one of 1 to 14.
    fn try_from(id: u8) -> Result<Self, Error> {
        const TYPES: [CellType; 14] = [
            CellType::Vertex,
            CellType::PolyVertex,
            CellType::Line,
            CellType::PolyLine,
            CellType::Triangle,
            CellType::TriangleStrip,
            CellType::Polygon,
            CellType::Pixel,
            CellType::Quad,
            CellType::Tetra,
            CellType::Voxel,
            CellType::Hexahedron,
            CellType::Wedge,
            CellType::Pyramid,
        ];
        id.checked_sub(1)
            .and_then(|i| TYPES.get(usize::from(i)).copied())
            .ok_or(Error::CellType(id))
    }
}

/// Cells as lists of point indices: cell `i` is `connectivity[offsets[i]..offsets[i + 1]]`.
///
/// Offsets start at 0, never decrease, and end at the connectivity's length, so there is
/// one offset more than there are cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellArray {
    offsets: Arc<[i64]>,
    connectivity: Arc<[i64]>,
}

impl Default for CellArray {
    fn default() -> Self {
        Self::empty()
    }
}

impl CellArray {
    /// No cells.
    #[must_use]
    pub fn empty() -> Self {
        Self { offsets: Arc::from([0]), connectivity: Arc::from([]) }
    }

    /// Cells from their offsets and connectivity. Whether the connectivity names points
    /// that exist is checked by the dataset the cells are given to.
    ///
    /// # Errors
    ///
    /// [`Error::OffsetsEmpty`] if there are no offsets, [`Error::OffsetsStart`] if the
    /// first is not 0, [`Error::OffsetsDecrease`] at the first smaller than the one before
    /// it, and [`Error::OffsetsEnd`] if the last is not the connectivity's length.
    pub fn new(offsets: Arc<[i64]>, connectivity: Arc<[i64]>) -> Result<Self, Error> {
        let Some(&first) = offsets.first() else {
            return Err(Error::OffsetsEmpty);
        };
        if first != 0 {
            return Err(Error::OffsetsStart(first));
        }
        let mut before = first;
        for (index, &value) in offsets.iter().enumerate() {
            if value < before {
                return Err(Error::OffsetsDecrease { index, value });
            }
            before = value;
        }
        let len = connectivity.len();
        if usize::try_from(before).ok() != Some(len) {
            return Err(Error::OffsetsEnd { last: before, len });
        }
        Ok(Self { offsets, connectivity })
    }

    /// The offsets, one more than there are cells, starting at 0.
    #[must_use]
    pub fn offsets(&self) -> &[i64] {
        &self.offsets
    }

    /// The point indices of every cell in turn.
    #[must_use]
    pub fn connectivity(&self) -> &[i64] {
        &self.connectivity
    }

    /// The number of cells.
    #[must_use]
    pub fn len(&self) -> usize {
        self.offsets.len() - 1
    }

    /// Whether there are no cells.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The point indices of cell `index`, if there is such a cell.
    #[must_use]
    pub fn cell(&self, index: usize) -> Option<&[i64]> {
        let start = usize::try_from(*self.offsets.get(index)?).ok()?;
        let end = usize::try_from(*self.offsets.get(index.checked_add(1)?)?).ok()?;
        self.connectivity.get(start..end)
    }

    /// The point indices of each cell in turn.
    pub fn iter(&self) -> impl Iterator<Item = &[i64]> {
        (0..self.len()).filter_map(|index| self.cell(index))
    }

    /// Whether every connectivity entry names one of `points` points.
    ///
    /// # Errors
    ///
    /// [`Error::PointIndex`] at the first entry that does not.
    pub(crate) fn check_points(&self, points: usize) -> Result<(), Error> {
        for (index, &value) in self.connectivity.iter().enumerate() {
            if usize::try_from(value).map_or(true, |point| point >= points) {
                return Err(Error::PointIndex { index, value, points });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(offsets: &[i64], connectivity: &[i64]) -> Result<CellArray, Error> {
        CellArray::new(Arc::from(offsets), Arc::from(connectivity))
    }

    #[test]
    fn each_number_from_1_to_14_is_its_cell_type() -> Result<(), Error> {
        let numbered = [
            (1, CellType::Vertex),
            (2, CellType::PolyVertex),
            (3, CellType::Line),
            (4, CellType::PolyLine),
            (5, CellType::Triangle),
            (6, CellType::TriangleStrip),
            (7, CellType::Polygon),
            (8, CellType::Pixel),
            (9, CellType::Quad),
            (10, CellType::Tetra),
            (11, CellType::Voxel),
            (12, CellType::Hexahedron),
            (13, CellType::Wedge),
            (14, CellType::Pyramid),
        ];
        for (id, cell_type) in numbered {
            assert_eq!(CellType::try_from(id), Ok(cell_type));
            assert_eq!(cell_type.id(), id);
        }
        Ok(())
    }

    #[test]
    fn a_cell_type_outside_1_to_14_is_refused() {
        for id in [0, 15, 42, 255] {
            assert_eq!(CellType::try_from(id), Err(Error::CellType(id)));
        }
    }

    #[test]
    fn fixed_cell_types_have_their_point_counts() {
        let fixed = [
            (CellType::Vertex, 1),
            (CellType::Line, 2),
            (CellType::Triangle, 3),
            (CellType::Pixel, 4),
            (CellType::Quad, 4),
            (CellType::Tetra, 4),
            (CellType::Voxel, 8),
            (CellType::Hexahedron, 8),
            (CellType::Wedge, 6),
            (CellType::Pyramid, 5),
        ];
        for (cell_type, points) in fixed {
            assert_eq!(cell_type.point_count(), PointCount::Fixed(points));
        }
        for cell_type in
            [CellType::PolyVertex, CellType::PolyLine, CellType::TriangleStrip, CellType::Polygon]
        {
            assert_eq!(cell_type.point_count(), PointCount::Variable);
        }
    }

    #[test]
    fn cells_are_read_between_their_offsets() -> Result<(), Error> {
        let cells = cells(&[0, 3, 3, 7], &[0, 1, 2, 3, 4, 5, 6])?;
        assert_eq!(cells.len(), 3);
        assert_eq!(cells.cell(0), Some(&[0, 1, 2][..]));
        assert_eq!(cells.cell(1), Some(&[][..]));
        assert_eq!(cells.cell(2), Some(&[3, 4, 5, 6][..]));
        assert_eq!(cells.cell(3), None);
        assert_eq!(cells.iter().count(), 3);
        assert!(CellArray::empty().is_empty());
        Ok(())
    }

    #[test]
    fn empty_offsets_are_refused() {
        assert_eq!(cells(&[], &[]), Err(Error::OffsetsEmpty));
    }

    #[test]
    fn offsets_not_starting_at_0_are_refused() {
        assert_eq!(cells(&[3, 6], &[0, 1, 2, 3, 4, 5]), Err(Error::OffsetsStart(3)));
    }

    #[test]
    fn decreasing_offsets_are_refused() {
        let made = cells(&[0, 3, 2, 4], &[0, 1, 2, 3]);
        assert_eq!(made, Err(Error::OffsetsDecrease { index: 2, value: 2 }));
    }

    #[test]
    fn offsets_ending_before_the_connectivity_are_refused() {
        assert_eq!(cells(&[0, 2], &[0, 1, 2]), Err(Error::OffsetsEnd { last: 2, len: 3 }));
    }

    #[test]
    fn an_entry_naming_no_point_is_refused() -> Result<(), Error> {
        let cells = cells(&[0, 3, 6], &[0, 1, 2, 2, 3, 4])?;
        assert_eq!(cells.check_points(5), Ok(()));
        assert_eq!(cells.check_points(4), Err(Error::PointIndex { index: 5, value: 4, points: 4 }));
        let negative = super::CellArray::new(Arc::from([0, 1]), Arc::from([-1]))?;
        assert_eq!(
            negative.check_points(4),
            Err(Error::PointIndex { index: 0, value: -1, points: 4 })
        );
        Ok(())
    }

    #[test]
    fn the_cells_given_are_read_back() -> Result<(), Error> {
        let cells = cells(&[0, 2, 5], &[4, 3, 2, 1, 0])?;
        assert_eq!(cells.offsets(), &[0, 2, 5]);
        assert_eq!(cells.connectivity(), &[4, 3, 2, 1, 0]);
        assert!(!cells.is_empty());
        Ok(())
    }
}
