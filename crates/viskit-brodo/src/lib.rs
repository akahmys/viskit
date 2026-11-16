#![doc = include_str!("../README.md")]

mod convert;
mod error;
mod sparse;
mod value;

pub use convert::{Blocks, to_multiblock};
pub use error::Error;
pub use sparse::to_sparse;
pub use value::Value;
