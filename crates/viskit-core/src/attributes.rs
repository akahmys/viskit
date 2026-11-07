//! Attributes: the arrays on a dataset's points, cells or whole, and which are active.

use std::collections::BTreeMap;

use crate::Error;
use crate::array::Array;

/// A role an array can be made active in, as VTK's attributes name them. Each role takes
/// the numbers of components VTK 9.7.2 accepts for it: scalars any, vectors and normals 3,
/// texture coordinates 1 to 3, tensors 6 or 9.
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
    /// [`Error::ActiveIndex`] if `index` names no array, and [`Error::ActiveComponents`]
    /// if the array's number of components is not one the role takes ([`Attribute`]).
    pub fn set_active(&mut self, attribute: Attribute, index: usize) -> Result<(), Error> {
        let Some(array) = self.arrays.get(index) else {
            return Err(Error::ActiveIndex { attribute, index, arrays: self.arrays.len() });
        };
        let components = array.components();
        let fits = match attribute {
            Attribute::Scalars => true,
            Attribute::Vectors | Attribute::Normals => components == 3,
            Attribute::TCoords => (1..=3).contains(&components),
            Attribute::Tensors => components == 6 || components == 9,
        };
        if !fits {
            return Err(Error::ActiveComponents { attribute, components });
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
    fn each_role_takes_the_components_vtk_takes() -> Result<(), Error> {
        let takes = [
            (Attribute::Scalars, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10][..]),
            (Attribute::Vectors, &[3]),
            (Attribute::Normals, &[3]),
            (Attribute::TCoords, &[1, 2, 3]),
            (Attribute::Tensors, &[6, 9]),
        ];
        for (attribute, fitting) in takes {
            for components in 1..=10 {
                let mut attributes = Attributes::new();
                let data = DataArray::F32(vec![0.0; components].into());
                let index = attributes.push(Array::new("a", components, data)?);
                let made = attributes.set_active(attribute, index);
                if fitting.contains(&components) {
                    assert_eq!(made, Ok(()), "{attribute:?} of {components}");
                } else {
                    assert_eq!(made, Err(Error::ActiveComponents { attribute, components }));
                }
            }
        }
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

    #[test]
    fn the_arrays_given_are_read_back_in_order() -> Result<(), Error> {
        let mut attributes = Attributes::new();
        assert!(attributes.is_empty());
        let (a, b) = (scalar("a", 1)?, scalar("b", 2)?);
        attributes.push(a.clone());
        attributes.push(b.clone());
        assert_eq!(attributes.arrays(), &[a, b]);
        assert!(!attributes.is_empty());
        Ok(())
    }
}
