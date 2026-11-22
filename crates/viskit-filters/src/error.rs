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
    /// Constructing an output dataset failed a data-model invariant.
    #[error(transparent)]
    Core(#[from] viskit_core::Error),
}
