//! The one error type of drawing.

use thiserror::Error;

/// What drawing refused, and why.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum Error {
    /// wgpu offered no adapter, or the adapter no device, with wgpu's reason.
    #[error("no GPU adapter or device to draw with: {0}")]
    NoAdapter(String),
    /// A surface offered neither `Bgra8Unorm` nor `Rgba8Unorm`, naming the formats it
    /// offered (ADR-0027).
    #[error("the surface offers neither Bgra8Unorm nor Rgba8Unorm: {0:?}")]
    NoFormat(Vec<String>),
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
    /// A dataset of a kind not sliced, by its name: only `ImageData` and `MultiBlock`s of
    /// them are (ADR-0025).
    #[error("a {0} is not sliced; only ImageData and MultiBlocks of them are")]
    NotSliced(&'static str),
    /// Retained for `1.x` compatibility; [`crate::Actor::slice`] colours active point
    /// scalars since ADR-0040.
    #[error("the grid's active scalars are on its points, which are not coloured yet")]
    PointScalars,
    /// A grid with no active scalars on its cells to colour.
    #[error("the grid has no active scalars on its cells to colour")]
    NoScalars,
    /// Active cell scalars of other than one component, by their number of components.
    #[error("active scalars of {0} components are not coloured; only one is")]
    ScalarComponents(usize),
    /// A grid whose origin, spacing or a corner of a cut cell is not finite.
    #[error("the grid has an origin, a spacing or a cut cell's corner that is not finite")]
    GridNotFinite,
    /// A colour map's fractions that are not at least two, increasing from 0 to 1, as
    /// given.
    #[error("a colour map's fractions {0:?} do not increase from 0 to 1")]
    ColourPoints(Vec<f64>),
    /// A dataset of a kind no isosurface is drawn of, by its name: only a `SparseVolume`'s
    /// is (ADR-0026).
    #[error("no isosurface is drawn of a {0}; only of a SparseVolume")]
    NotSparse(&'static str),
    /// An isosurface's value that is not finite.
    #[error("an isosurface's value must be finite")]
    IsoNotFinite,
    /// A sparse volume holding more of something than wgpu's default limits hold, by what
    /// it is, how many it holds, and the most.
    #[error("a volume of {count} {what} is not drawn: at most {most} are")]
    VolumeTooLarge {
        /// What there are too many of: `leaves`, `tiles`, `regions holding blocks` or
        /// `regions`.
        what: &'static str,
        /// How many the volume holds.
        count: usize,
        /// The most drawn.
        most: usize,
    },
    /// A colour map's range whose low end is not below its high one, or whose difference
    /// is not finite.
    #[error("a colour map's range from {low} to {high} is not a finite span")]
    ColourRange {
        /// The low end given.
        low: f64,
        /// The high end given.
        high: f64,
    },
}
