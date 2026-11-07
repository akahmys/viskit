//! The one error type of reading and writing files.

use thiserror::Error;
use viskit_core::{Association, Attribute};

/// What a writer refused or failed at.
#[derive(Debug, Error)]
pub enum Error {
    /// Writing to the output failed.
    #[error("writing failed: {0}")]
    Io(#[from] std::io::Error),
    /// A name held a character XML 1.0 does not allow, which no XML reader returns.
    #[error("the name {0:?} holds a character XML 1.0 does not allow")]
    NameCharacter(String),
    /// An active array shared its name with an earlier array of the same attributes, so a
    /// reader, finding the first array of that name, would make the other active.
    #[error(
        "the active {attribute:?} of the {association:?} data, {name:?}, shares its name with an earlier array"
    )]
    ShadowedActive {
        /// The attributes holding the array.
        association: Association,
        /// The role the array is active in.
        attribute: Attribute,
        /// The array's name.
        name: String,
    },
    /// An image's origin or spacing held a value that is not finite, which no decimal
    /// number in a file writes.
    #[error("the image's {what} {values:?} is not finite")]
    NotFinite {
        /// `origin` or `spacing`.
        what: &'static str,
        /// The values.
        values: [f64; 3],
    },
    /// A path had no file name, or one not in UTF-8, which no `.vtm` file can name.
    #[error("the path {0:?} has no file name in UTF-8")]
    PathName(std::path::PathBuf),
    /// An array held more bytes than a file's header counts.
    #[error("an array of {0} values is too large to write")]
    TooLarge(usize),
}
