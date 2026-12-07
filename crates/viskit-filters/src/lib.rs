#![doc = include_str!("../README.md")]

mod calculator;
mod cell_to_point;
mod clip;
mod clip_cells;
mod contour;
mod edges;
mod error;
mod gather;
mod glyph;
mod gradient;
mod grid;
mod implicit;
mod marching_cubes;
mod mesh_ops;
mod normals;
mod plane;
mod point_to_cell;
mod probe;
mod slice;
mod slice_mesh;
mod sparse_blocks;
mod sparse_ops;
mod stream;
mod surface;
mod threshold;
mod triangulate;
mod warp;

pub use calculator::Calculator;
pub use cell_to_point::CellDataToPointData;
pub use clip::Clip;
pub use contour::Contour;
pub use edges::ExtractEdges;
pub use error::Error;
pub use glyph::{Glyph, ScaleMode, VectorSource};
pub use gradient::GradientFilter;
pub use implicit::{Cylinder, ImplicitClip, ImplicitFunction, ImplicitSlice, Sphere};
pub use mesh_ops::{
    AppendDatasets, CleanPolyData, Connectivity, Decimate, Smooth, TransformFilter,
};
pub use normals::PolyDataNormals;
pub use plane::Plane;
pub use point_to_cell::PointDataToCellData;
pub use probe::{PlotOverLine, ProbeFilter, ResampleToImage};
pub use slice::Slice;
pub use sparse_blocks::SparseToBlocks;
pub use sparse_ops::{CsgOp, SparseCsg, SparseGradient};
pub use stream::{IntegrationDirection, StreamTracer};
pub use surface::ExtractSurface;
pub use threshold::{PointMode, ScalarSource, Threshold};
pub use triangulate::Triangulate;
pub use warp::{WarpByScalar, WarpByVector};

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
