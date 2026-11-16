#![doc = include_str!("../README.md")]

mod array;
mod attributes;
mod cells;
mod error;
mod image;
mod object;
mod points;
mod poly;
mod sparse;
mod unstructured;

pub use array::{Array, DataArray, ElementType};
pub use attributes::{Association, Attribute, Attributes};
pub use cells::{CellArray, CellType, PointCount};
pub use error::Error;
pub use image::ImageData;
pub use object::{Block, DataObject, MultiBlock};
pub use points::Points;
pub use poly::PolyData;
pub use sparse::{LEAF_EDGE, LEAF_VALUES, SparseVolume, Tile};
pub use unstructured::UnstructuredGrid;
