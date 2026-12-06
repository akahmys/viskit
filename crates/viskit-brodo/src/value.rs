//! The value types a grid may hold, each with the array its values become.

use std::sync::Arc;

use brodo::field::Stored;
use viskit_core::{Attribute, DataArray};

/// A value type of brodo's frozen grids that viskit converts: `f32`, `f64`, `u8`, `u32`,
/// `[f32; 3]` and `[f64; 3]`, every type brodo freezes. A value of three components is an
/// array of three components, active as `Vectors`; a scalar one of one, active as
/// `Scalars` (ARCHITECTURE.md §10).
pub trait Value: Stored + sealed::ToArray {}

impl<T: Stored + sealed::ToArray> Value for T {}

/// Keeps how values become an array out of the API.
mod sealed {
    use super::{Arc, Attribute, DataArray};

    /// Values to an array's components and data.
    pub trait ToArray: Sized {
        /// The components of one value.
        const COMPONENTS: usize;
        /// The attribute the array is active as.
        const ATTRIBUTE: Attribute;
        /// The values, components interleaved.
        fn data(values: &[Self]) -> DataArray;
    }

    macro_rules! scalar {
        ($t:ty, $variant:ident) => {
            impl ToArray for $t {
                const COMPONENTS: usize = 1;
                const ATTRIBUTE: Attribute = Attribute::Scalars;
                fn data(values: &[Self]) -> DataArray {
                    DataArray::$variant(Arc::from(values))
                }
            }
        };
    }

    macro_rules! vector {
        ($t:ty, $variant:ident) => {
            impl ToArray for [$t; 3] {
                const COMPONENTS: usize = 3;
                const ATTRIBUTE: Attribute = Attribute::Vectors;
                fn data(values: &[Self]) -> DataArray {
                    let mut flat = Vec::with_capacity(values.len() * 3);
                    for v in values {
                        flat.extend_from_slice(v);
                    }
                    DataArray::$variant(Arc::from(flat))
                }
            }
        };
    }

    scalar!(f32, F32);
    scalar!(f64, F64);
    scalar!(u8, U8);
    scalar!(u32, U32);
    vector!(f32, F32);
    vector!(f64, F64);
}
