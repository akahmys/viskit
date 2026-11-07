#![doc = include_str!("../README.md")]

mod error;
mod vtu;
mod xml;

pub use error::Error;
pub use vtu::write_vtu;
