#![doc = include_str!("../README.md")]

mod compress;
mod error;
mod file;
mod vti;
mod vtm;
mod vtp;
mod vtu;
mod xml;

pub use compress::{Compression, WriteOptions};
pub use error::Error;
pub use vti::write_vti;
pub use vtm::write_vtm;
pub use vtp::write_vtp;
pub use vtu::write_vtu;
