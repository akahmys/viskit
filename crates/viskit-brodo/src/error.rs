//! The one error type of the conversion.

use thiserror::Error;

/// What a conversion refused, and why.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Error {
    /// brodo refused to read the view's leaves, tiles or values.
    #[error("brodo could not read the grid: {0}")]
    Grid(#[from] brodo::error::FormatError),
    /// viskit's data model refused a block made from the grid.
    #[error("a block of the grid was refused: {0}")]
    Block(#[from] viskit_core::Error),
}
