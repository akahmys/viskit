//! Arrays: the typed values of an array, and a named array of tuples over them.

use std::fmt;
use std::sync::Arc;

use crate::Error;

/// The values of an array, one variant per element type of VTK's XML formats.
///
/// The values are shared: cloning a `DataArray` clones a reference, not the values.
#[derive(Debug, Clone, PartialEq)]
pub enum DataArray {
    /// `Float32` values.
    F32(Arc<[f32]>),
    /// `Float64` values.
    F64(Arc<[f64]>),
    /// `Int8` values.
    I8(Arc<[i8]>),
    /// `Int16` values.
    I16(Arc<[i16]>),
    /// `Int32` values.
    I32(Arc<[i32]>),
    /// `Int64` values.
    I64(Arc<[i64]>),
    /// `UInt8` values.
    U8(Arc<[u8]>),
    /// `UInt16` values.
    U16(Arc<[u16]>),
    /// `UInt32` values.
    U32(Arc<[u32]>),
    /// `UInt64` values.
    U64(Arc<[u64]>),
}

/// The element type of a [`DataArray`], one to one with VTK's XML `type` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ElementType {
    /// `Float32`.
    Float32,
    /// `Float64`.
    Float64,
    /// `Int8`.
    Int8,
    /// `Int16`.
    Int16,
    /// `Int32`.
    Int32,
    /// `Int64`.
    Int64,
    /// `UInt8`.
    UInt8,
    /// `UInt16`.
    UInt16,
    /// `UInt32`.
    UInt32,
    /// `UInt64`.
    UInt64,
}

impl ElementType {
    /// The name VTK's XML formats give the type in a `DataArray`'s `type` attribute.
    #[must_use]
    pub fn vtk_name(self) -> &'static str {
        match self {
            Self::Float32 => "Float32",
            Self::Float64 => "Float64",
            Self::Int8 => "Int8",
            Self::Int16 => "Int16",
            Self::Int32 => "Int32",
            Self::Int64 => "Int64",
            Self::UInt8 => "UInt8",
            Self::UInt16 => "UInt16",
            Self::UInt32 => "UInt32",
            Self::UInt64 => "UInt64",
        }
    }
}

impl fmt::Display for ElementType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.vtk_name())
    }
}

impl DataArray {
    /// The element type of the values.
    #[must_use]
    pub fn element_type(&self) -> ElementType {
        match self {
            Self::F32(_) => ElementType::Float32,
            Self::F64(_) => ElementType::Float64,
            Self::I8(_) => ElementType::Int8,
            Self::I16(_) => ElementType::Int16,
            Self::I32(_) => ElementType::Int32,
            Self::I64(_) => ElementType::Int64,
            Self::U8(_) => ElementType::UInt8,
            Self::U16(_) => ElementType::UInt16,
            Self::U32(_) => ElementType::UInt32,
            Self::U64(_) => ElementType::UInt64,
        }
    }

    /// The number of values, every component of every tuple counted.
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::F32(v) => v.len(),
            Self::F64(v) => v.len(),
            Self::I8(v) => v.len(),
            Self::I16(v) => v.len(),
            Self::I32(v) => v.len(),
            Self::I64(v) => v.len(),
            Self::U8(v) => v.len(),
            Self::U16(v) => v.len(),
            Self::U32(v) => v.len(),
            Self::U64(v) => v.len(),
        }
    }

    /// Whether there are no values.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A named array of tuples, each of the same number of components, stored interleaved.
///
/// Names need not be unique among a dataset's arrays.
#[derive(Debug, Clone, PartialEq)]
pub struct Array {
    name: String,
    components: usize,
    data: DataArray,
}

impl Array {
    /// An array named `name` whose tuples have `components` components each.
    ///
    /// # Errors
    ///
    /// [`Error::NoComponents`] if `components` is 0, and [`Error::NotWholeTuples`] if the
    /// number of values is not a multiple of `components`.
    pub fn new(name: impl Into<String>, components: usize, data: DataArray) -> Result<Self, Error> {
        if components == 0 {
            return Err(Error::NoComponents);
        }
        let len = data.len();
        if !len.is_multiple_of(components) {
            return Err(Error::NotWholeTuples { len, components });
        }
        Ok(Self { name: name.into(), components, data })
    }

    /// The array's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The number of components of each tuple: 1 for a scalar, 3 for a vector.
    #[must_use]
    pub fn components(&self) -> usize {
        self.components
    }

    /// The values, tuples interleaved.
    #[must_use]
    pub fn data(&self) -> &DataArray {
        &self.data
    }

    /// The number of tuples.
    #[must_use]
    pub fn tuples(&self) -> usize {
        self.data.len() / self.components
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_array_counts_its_tuples() -> Result<(), Error> {
        let array = Array::new("v", 3, DataArray::F64(vec![0.0; 6].into()))?;
        assert_eq!(array.tuples(), 2);
        assert_eq!(array.name(), "v");
        assert_eq!(array.components(), 3);
        Ok(())
    }

    #[test]
    fn an_array_of_no_components_is_refused() {
        let made = Array::new("v", 0, DataArray::U8(vec![].into()));
        assert_eq!(made, Err(Error::NoComponents));
    }

    #[test]
    fn an_array_of_part_of_a_tuple_is_refused() {
        let made = Array::new("v", 3, DataArray::I32(vec![1, 2, 3, 4].into()));
        assert_eq!(made, Err(Error::NotWholeTuples { len: 4, components: 3 }));
    }

    #[test]
    fn each_variant_names_its_vtk_type() {
        let arrays = [
            (DataArray::F32(vec![0.0].into()), "Float32"),
            (DataArray::F64(vec![0.0].into()), "Float64"),
            (DataArray::I8(vec![0].into()), "Int8"),
            (DataArray::I16(vec![0].into()), "Int16"),
            (DataArray::I32(vec![0].into()), "Int32"),
            (DataArray::I64(vec![0].into()), "Int64"),
            (DataArray::U8(vec![0].into()), "UInt8"),
            (DataArray::U16(vec![0].into()), "UInt16"),
            (DataArray::U32(vec![0].into()), "UInt32"),
            (DataArray::U64(vec![0].into()), "UInt64"),
        ];
        for (array, name) in arrays {
            assert_eq!(array.element_type().to_string(), name);
            assert_eq!(array.len(), 1);
            assert!(!array.is_empty());
        }
    }

    #[test]
    fn an_array_of_no_values_is_empty() {
        assert!(DataArray::F64(vec![].into()).is_empty());
        assert_eq!(DataArray::F64(vec![].into()).len(), 0);
    }
}
