//! The one error type of reading and writing files.

use thiserror::Error;
use viskit_core::{Association, Attribute};

/// What a reader or a writer refused or failed at.
#[derive(Debug, Error)]
pub enum Error {
    /// Reading the input or writing the output failed.
    #[error("reading or writing failed: {0}")]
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
    /// A dataset of a kind no VTK file holds, by the kind's name: a `SparseVolume`.
    #[error("a {0} is not written: no VTK file holds one")]
    NotWritten(&'static str),
    /// A path had no file name in UTF-8 or no extension (so a `.vtm` file and its dataset
    /// directory would share the same path).
    #[error("the path {0:?} has no valid .vtm file name in UTF-8")]
    PathName(std::path::PathBuf),
    /// An array's byte count or the appended section's offset overflowed `u64`.
    #[error("an array of {0} values is too large to write")]
    TooLarge(usize),
    /// A read would have made more bytes from the file than its limit allows
    /// (docs/formats.md §7).
    #[error("reading needs {needed} bytes, more than the limit of {limit}")]
    Limit {
        /// The bytes the read would have made by then, at least.
        needed: u64,
        /// The limit.
        limit: u64,
    },
    /// The file, its appended data cut out, is not UTF-8.
    #[error("the file is not UTF-8")]
    NotUtf8,
    /// The file, its appended data cut out, is not well-formed XML, or holds a DTD, a
    /// namespace declaration, elements nested too deep or an element of too many
    /// attributes (docs/formats.md §7).
    #[error("the file is not XML a reader takes: {0}")]
    Xml(String),
    /// The file holds what docs/formats.md §7 does not read: an element, an attribute or an
    /// attribute's value, named by `what`.
    #[error("the {what} {value:?} is not read")]
    Unsupported {
        /// What it is: `element`, `attribute`, or the attribute whose value it is.
        what: &'static str,
        /// The element's or attribute's name, or the value.
        value: String,
    },
    /// An element or an attribute docs/formats.md §7 needs is missing.
    #[error("the file has no {0}")]
    Missing(&'static str),
    /// An attribute's value is not the number or numbers it must be.
    #[error("the attribute {what} has the value {value:?}, which does not read")]
    Invalid {
        /// The attribute.
        what: &'static str,
        /// Its value.
        value: String,
    },
    /// An array's values do not read as its attributes say.
    #[error("the array {array:?} {reason}")]
    Values {
        /// The array's name.
        array: String,
        /// What is wrong with them.
        reason: &'static str,
    },
    /// What was read makes no dataset: its constructor refused it (ADR-0009).
    #[error("the dataset read is refused: {0}")]
    Dataset(#[from] viskit_core::Error),
}
