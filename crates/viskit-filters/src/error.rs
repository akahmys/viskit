//! The one error type of filtering: every invalid parameter or incompatible dataset.

use thiserror::Error;
use viskit_core::Association;

/// What a filter refused, and why.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum Error {
    /// A threshold bound was NaN or infinite.
    #[error("threshold bound {0} must be finite")]
    NonFiniteBound(f64),
    /// A range threshold's lower bound exceeded its upper bound.
    #[error("threshold range [{lower}, {upper}] is inverted")]
    InvertedRange {
        /// The lower bound given.
        lower: f64,
        /// The upper bound given.
        upper: f64,
    },
    /// No active `Scalars` array was set on the requested association.
    #[error("no active Scalars array on {0:?} data")]
    MissingActiveScalars(Association),
    /// No array with the requested name existed on the requested association.
    #[error("no {association:?} array named {name:?}")]
    MissingArray {
        /// Whether point data or cell data was searched.
        association: Association,
        /// The missing array's name.
        name: String,
    },
    /// The selected scalar array did not have a single component per tuple.
    #[error("scalar array {name:?} has {components} components; only 1 is supported")]
    ScalarComponents {
        /// The array's name.
        name: String,
        /// Its number of components.
        components: usize,
    },
    /// An image grid did not have at least two points along every axis.
    #[error("contour requires a 3D ImageData with dimensions >= 2 on every axis, got {0:?}")]
    NotThreeDimensional([usize; 3]),
    /// A filter did not support the requested scalar association.
    #[error("{filter} does not support {association:?} scalars")]
    UnsupportedAssociation {
        /// The filter name.
        filter: &'static str,
        /// The unsupported association.
        association: Association,
    },
    /// No iso-values were supplied to a contour filter.
    #[error("contour requires at least one iso-value")]
    NoIsoValues,
    /// A contour iso-value was NaN or infinite.
    #[error("contour iso-value {0} must be finite")]
    NonFiniteIso(f64),
    /// A slice plane origin or normal contained a non-finite component.
    #[error("plane origin and normal components must be finite")]
    NonFinitePlane,
    /// A slice plane normal had zero length.
    #[error("plane normal must not be zero")]
    ZeroNormal,
    /// No offsets were supplied to a slice filter.
    #[error("slice requires at least one offset")]
    NoSliceOffsets,
    /// A slice offset was NaN or infinite.
    #[error("slice offset {0} must be finite")]
    NonFiniteOffset(f64),
    /// A clip scalar threshold was NaN or infinite.
    #[error("clip value {0} must be finite")]
    NonFiniteClipValue(f64),
    /// A glyph scale factor was NaN or infinite.
    #[error("glyph scale factor {0} must be finite")]
    NonFiniteScaleFactor(f64),
    /// No active `Vectors` array was set on point data for glyph orientation.
    #[error("no active Vectors array on point data")]
    MissingActiveVectors,
    /// No active `Normals` array was set on point data for glyph orientation.
    #[error("no active Normals array on point data")]
    MissingActiveNormals,
    /// A glyph orientation array did not have three components per tuple.
    #[error("vector array {name:?} has {components} components; only 3 is supported")]
    VectorComponents {
        /// The array's name.
        name: String,
        /// Its number of components.
        components: usize,
    },
    /// Scaling by vector magnitude was selected without enabling orientation vectors.
    #[error("ScaleMode::VectorMagnitude requires orient(Some(...))")]
    VectorMagnitudeWithoutOrient,
    /// A sparse-to-blocks origin contained a non-finite component.
    #[error("block origin components must be finite")]
    NonFiniteOrigin,
    /// A sparse-to-blocks voxel size was non-finite or not positive.
    #[error("voxel size {0} must be finite and positive")]
    InvalidVoxelSize(f64),
    /// A calculator expression contained an invalid symbol or malformed numeric literal.
    #[error("invalid calculator expression: {0}")]
    InvalidExpression(String),
    /// A merge tolerance was non-finite or negative.
    #[error("merge tolerance {0} must be finite and non-negative")]
    InvalidTolerance(f64),
    /// A smoothing relaxation factor was non-finite or outside `[0.0, 1.0]`.
    #[error("smoothing relaxation {0} must be finite and in [0.0, 1.0]")]
    InvalidRelaxation(f64),
    /// Constructing an output dataset failed a data-model invariant.
    #[error(transparent)]
    Core(#[from] viskit_core::Error),
}
