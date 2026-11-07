//! Attributes: the arrays on a dataset's points, cells or whole, and which are active.

use std::collections::BTreeMap;

use crate::Error;
use crate::array::Array;

/// A role an array can be made active in, as VTK's attributes name them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Attribute {
    /// The scalars, coloured by default.
    Scalars,
    /// The vectors.
    Vectors,
    /// The normals.
    Normals,
    /// The texture coordinates.
    TCoords,
    /// The tensors.
    Tensors,
}

/// What an attribute array lies on, which fixes the number of tuples it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Association {
    /// One tuple per point.
    Point,
    /// One tuple per cell.
    Cell,
}

/// A list of arrays, and the arrays active in each [`Attribute`] role.
///
/// Names need not be unique; [`Attributes::get`] returns the first array of a name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Attributes {
    arrays: Vec<Array>,
    active: BTreeMap<Attribute, usize>,
}

impl Attributes {
    /// No arrays.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an array after the others, and returns its index.
    pub fn push(&mut self, array: Array) -> usize {
        self.arrays.push(array);
        self.arrays.len() - 1
    }

    /// Makes the array at `index` the active one in the role `attribute`, replacing the
    /// one active before.
    ///
    /// # Errors
    ///
    /// [`Error::ActiveIndex`] if `index` names no array.
    pub fn set_active(&mut self, attribute: Attribute, index: usize) -> Result<(), Error> {
        if index >= self.arrays.len() {
            return Err(Error::ActiveIndex { attribute, index, arrays: self.arrays.len() });
        }
        self.active.insert(attribute, index);
        Ok(())
    }

    /// The array active in the role `attribute`, if one was made active.
    #[must_use]
    pub fn active(&self, attribute: Attribute) -> Option<&Array> {
        self.active.get(&attribute).and_then(|&index| self.arrays.get(index))
    }

    /// The first array named `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Array> {
        self.arrays.iter().find(|array| array.name() == name)
    }

    /// Every array, in the order they were added.
    #[must_use]
    pub fn arrays(&self) -> &[Array] {
        &self.arrays
    }

    /// The number of arrays.
    #[must_use]
    pub fn len(&self) -> usize {
        self.arrays.len()
    }

    /// Whether there are no arrays.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.arrays.is_empty()
    }
}

/// `attributes`, if each of its arrays holds `expected` tuples.
///
/// # Errors
///
/// [`Error::TupleCount`] naming the first array that does not.
pub(crate) fn with_tuples(
    attributes: Attributes,
    expected: usize,
    association: Association,
) -> Result<Attributes, Error> {
    if let Some(array) = attributes.arrays.iter().find(|array| array.tuples() != expected) {
        return Err(Error::TupleCount {
            association,
            name: array.name().to_owned(),
            tuples: array.tuples(),
            expected,
        });
    }
    Ok(attributes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::array::DataArray;

    fn scalar(name: &str, values: usize) -> Result<Array, Error> {
        Array::new(name, 1, DataArray::F64(vec![0.0; values].into()))
    }

    #[test]
    fn a_name_finds_the_first_array_of_that_name() -> Result<(), Error> {
        let mut attributes = Attributes::new();
        attributes.push(scalar("a", 1)?);
        attributes.push(scalar("b", 2)?);
        attributes.push(scalar("b", 3)?);
        assert_eq!(attributes.get("b").map(Array::tuples), Some(2));
        assert_eq!(attributes.get("c"), None);
        assert_eq!(attributes.len(), 3);
        Ok(())
    }

    #[test]
    fn an_active_array_is_found_by_its_role() -> Result<(), Error> {
        let mut attributes = Attributes::new();
        attributes.push(scalar("a", 1)?);
        let b = attributes.push(scalar("b", 2)?);
        assert_eq!(attributes.active(Attribute::Scalars), None);
        attributes.set_active(Attribute::Scalars, b)?;
        assert_eq!(attributes.active(Attribute::Scalars).map(Array::name), Some("b"));
        assert_eq!(attributes.active(Attribute::Vectors), None);
        Ok(())
    }

    #[test]
    fn an_active_index_past_the_arrays_is_refused() -> Result<(), Error> {
        let mut attributes = Attributes::new();
        attributes.push(scalar("a", 1)?);
        let made = attributes.set_active(Attribute::Normals, 1);
        let refused = Error::ActiveIndex { attribute: Attribute::Normals, index: 1, arrays: 1 };
        assert_eq!(made, Err(refused));
        Ok(())
    }

    #[test]
    fn an_array_of_another_tuple_count_is_refused() -> Result<(), Error> {
        let mut attributes = Attributes::new();
        attributes.push(scalar("a", 4)?);
        attributes.push(scalar("b", 3)?);
        let made = with_tuples(attributes, 4, Association::Cell);
        let refused = Error::TupleCount {
            association: Association::Cell,
            name: "b".to_owned(),
            tuples: 3,
            expected: 4,
        };
        assert_eq!(made, Err(refused));
        Ok(())
    }
}
