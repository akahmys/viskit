//! A dataset's points: three coordinates each, `f32` or `f64` as given (ADR-0003).

use crate::Error;
use crate::array::{DataArray, ElementType};

/// The points of a dataset, three coordinates each, interleaved, held as `Float32` or
/// `Float64` in the type they were given in (ADR-0003).
#[derive(Debug, Clone, PartialEq)]
pub struct Points(DataArray);

impl Points {
    /// Points from their coordinates, `x y z` of each point in turn.
    ///
    /// # Errors
    ///
    /// [`Error::PointType`] if the values are neither `F32` nor `F64`, and
    /// [`Error::NotWholeTuples`] if their number is not a multiple of 3.
    pub fn new(data: DataArray) -> Result<Self, Error> {
        match data.element_type() {
            ElementType::Float32 | ElementType::Float64 => {}
            other @ (ElementType::Int8
            | ElementType::Int16
            | ElementType::Int32
            | ElementType::Int64
            | ElementType::UInt8
            | ElementType::UInt16
            | ElementType::UInt32
            | ElementType::UInt64) => return Err(Error::PointType(other)),
        }
        let len = data.len();
        if !len.is_multiple_of(3) {
            return Err(Error::NotWholeTuples { len, components: 3 });
        }
        Ok(Self(data))
    }

    /// The coordinates, `x y z` of each point in turn.
    #[must_use]
    pub fn data(&self) -> &DataArray {
        &self.0
    }

    /// The number of points.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len() / 3
    }

    /// Whether there are no points.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_keep_the_type_they_are_given_in() -> Result<(), Error> {
        let single = Points::new(DataArray::F32(vec![0.0; 6].into()))?;
        let double = Points::new(DataArray::F64(vec![0.0; 3].into()))?;
        assert_eq!(single.data().element_type(), ElementType::Float32);
        assert_eq!(double.data().element_type(), ElementType::Float64);
        assert_eq!((single.len(), double.len()), (2, 1));
        Ok(())
    }

    #[test]
    fn points_of_an_integer_type_are_refused() {
        let made = Points::new(DataArray::I32(vec![0; 3].into()));
        assert_eq!(made, Err(Error::PointType(ElementType::Int32)));
    }

    #[test]
    fn points_of_part_of_a_point_are_refused() {
        let made = Points::new(DataArray::F64(vec![0.0; 4].into()));
        assert_eq!(made, Err(Error::NotWholeTuples { len: 4, components: 3 }));
    }

    #[test]
    fn points_are_empty_only_when_none_are_given() -> Result<(), Error> {
        assert!(Points::new(DataArray::F32(vec![].into()))?.is_empty());
        assert!(!Points::new(DataArray::F32(vec![0.0; 3].into()))?.is_empty());
        Ok(())
    }
}
