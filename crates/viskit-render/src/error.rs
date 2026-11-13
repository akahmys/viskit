//! The one error type of drawing.

use thiserror::Error;

/// What drawing refused, and why.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum Error {
    /// wgpu offered no adapter, or the adapter no device, with wgpu's reason.
    #[error("no GPU adapter or device to draw with: {0}")]
    NoAdapter(String),
    /// wgpu reported an error while drawing, with wgpu's description.
    #[error("wgpu failed while drawing: {0}")]
    Gpu(String),
    /// A camera's focal point, position, view up or parallel scale is not finite.
    #[error("the camera has a coordinate or scale that is not finite")]
    CameraNotFinite,
    /// A camera's position and focal point give no direction of projection.
    #[error("the camera's position and focal point give no direction of projection")]
    NoDirection,
    /// A camera's view up is zero or along its direction of projection.
    #[error("the camera's view up is zero or along its direction of projection")]
    ViewUp,
    /// A parallel scale that is not greater than zero.
    #[error("a parallel scale of {0} is not greater than zero")]
    ParallelScale(f64),
    /// A `PolyData` holding vertices, which are not drawn yet.
    #[error("vertices are not drawn yet")]
    Vertices,
    /// A `PolyData` holding lines, which are not drawn yet.
    #[error("lines are not drawn yet")]
    Lines,
    /// A `PolyData` holding triangle strips, which are not drawn yet.
    #[error("triangle strips are not drawn yet")]
    Strips,
    /// A polygon of other than three points, by its index among the polygons and its
    /// number of points.
    #[error("polygon {index} has {points} points; only triangles are drawn yet")]
    Polygon {
        /// The polygon's index among the `PolyData`'s polygons.
        index: usize,
        /// Its number of points.
        points: usize,
    },
    /// A point of a triangle with a coordinate that is not finite, by its index.
    #[error("point {0} of a triangle has a coordinate that is not finite")]
    PointNotFinite(usize),
    /// An image size of zero, or over what the device draws, with that bound.
    #[error("an image of {width} x {height} pixels is not drawn: each side is 1 to {max}")]
    Size {
        /// The width asked for.
        width: u32,
        /// The height asked for.
        height: u32,
        /// The longest side the device draws.
        max: u32,
    },
    /// More triangle corners in a scene, three a triangle, than a draw call counts.
    #[error("{0} triangle corners are more than one draw holds")]
    TooManyCorners(usize),
}
