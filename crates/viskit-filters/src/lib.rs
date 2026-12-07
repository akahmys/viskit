#![doc = include_str!("../README.md")]

mod cell_to_point;
mod clip;
mod clip_cells;
mod contour;
mod error;
mod gather;
mod glyph;
mod grid;
mod marching_cubes;
mod plane;
mod slice;
mod slice_mesh;
mod sparse_blocks;
mod surface;
mod threshold;
mod triangulate;

pub use cell_to_point::CellDataToPointData;
pub use clip::Clip;
pub use contour::Contour;
pub use error::Error;
pub use glyph::{Glyph, ScaleMode, VectorSource};
pub use plane::Plane;
pub use slice::Slice;
pub use sparse_blocks::SparseToBlocks;
pub use surface::ExtractSurface;
pub use threshold::{PointMode, ScalarSource, Threshold};
pub use triangulate::Triangulate;

/// A pure function transforming a dataset of type `Input` into `Output` (ARCHITECTURE.md §6).
///
/// Implementations run in parallel internally where profitable and guarantee deterministic
/// output independent of thread count.
pub trait Filter<Input>: Send + Sync + 'static {
    /// The dataset returned by the filter.
    type Output;

    /// Applies the filter to `input`.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] when `input` lacks required arrays, holds an unsupported layout, or
    /// violates a dataset invariant.
    fn execute(&self, input: &Input) -> Result<Self::Output, Error>;
}
