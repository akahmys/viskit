#![doc = include_str!("../README.md")]

mod convert;
mod error;
mod value;

pub use convert::to_multiblock;
pub use error::Error;
pub use value::Value;
