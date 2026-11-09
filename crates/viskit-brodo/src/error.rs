//! The one error type of the conversion.

use thiserror::Error;

/// What a conversion refused, and why.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Error {
    /// brodo refused to read the view's leaves, tiles or values.
    #[error("brodo could not read the grid: {0}")]
    Grid(#[from] brodo::error::FormatError),
    /// A view added to `Blocks` holds its leaves or tiles elsewhere than the first view,
    /// named by its array's name.
    #[error("the field {0} does not lie on the first field's leaves and tiles")]
    Topology(String),
    /// viskit's data model refused a block made from the grid.
    #[error("a block of the grid was refused: {0}")]
    Block(#[from] viskit_core::Error),
}
