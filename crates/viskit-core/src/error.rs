//! The one error type of the data model: every refusal a constructor makes.

use thiserror::Error;

use crate::array::ElementType;
use crate::attributes::{Association, Attribute};
use crate::cells::CellType;

/// What a constructor of the data model refused, and why.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Error {
    /// An array was given no components per tuple.
    #[error("an array needs at least one component per tuple")]
    NoComponents,
    /// An array's length is not a whole number of tuples.
    #[error("{len} values do not divide into tuples of {components} components")]
    NotWholeTuples {
        /// The number of values.
        len: usize,
        /// The number of components per tuple.
        components: usize,
    },
    /// Points were given in an element type other than `Float32` or `Float64`.
    #[error("points must be Float32 or Float64, not {0}")]
    PointType(ElementType),
    /// A cell array's offsets were empty; they hold one more entry than there are cells.
    #[error("offsets are empty; they hold one entry more than there are cells")]
    OffsetsEmpty,
    /// A cell array's first offset was not 0.
    #[error("offsets must start at 0, not {0}")]
    OffsetsStart(i64),
    /// An offset was smaller than the one before it.
    #[error("offset {index} ({value}) is smaller than the one before it")]
    OffsetsDecrease {
        /// The position of the offset.
        index: usize,
        /// Its value.
        value: i64,
    },
    /// A cell array's last offset was not the length of its connectivity.
    #[error("the last offset is {last}, not the connectivity's length {len}")]
    OffsetsEnd {
        /// The last offset.
        last: i64,
        /// The length of the connectivity.
        len: usize,
    },
    /// A connectivity entry named no point of the dataset.
    #[error("connectivity entry {index} is {value}, which names no point among {points}")]
    PointIndex {
        /// The position of the entry in the connectivity.
        index: usize,
        /// Its value.
        value: i64,
        /// The number of points of the dataset.
        points: usize,
    },
    /// A cell type number is not one of VTK's linear cells, 1 to 14 (ADR-0006).
    #[error("VTK cell type {0} is not supported; only the linear cells 1 to 14 are")]
    CellType(u8),
    /// A grid was given a different number of cell types than of cells.
    #[error("{types} cell types were given for {cells} cells")]
    TypesCount {
        /// The number of cell types.
        types: usize,
        /// The number of cells.
        cells: usize,
    },
    /// A cell of a type with a fixed number of points had another number.
    #[error("cell {index} is a {cell_type:?} of {points} points, not {expected}")]
    CellSize {
        /// The position of the cell.
        index: usize,
        /// Its type.
        cell_type: CellType,
        /// The number of points it has.
        points: usize,
        /// The number its type requires.
        expected: usize,
    },
    /// An attribute array had a different number of tuples than the dataset has points or
    /// cells.
    #[error("{association:?} array {name:?} has {tuples} tuples, not {expected}")]
    TupleCount {
        /// Whether the array is on points or on cells.
        association: Association,
        /// The array's name.
        name: String,
        /// The number of tuples it has.
        tuples: usize,
        /// The number of points or cells.
        expected: usize,
    },
    /// An active attribute was set to an index that names no array.
    #[error("active {attribute:?} set to array {index}, but there are {arrays} arrays")]
    ActiveIndex {
        /// The attribute being set.
        attribute: Attribute,
        /// The index given.
        index: usize,
        /// The number of arrays.
        arrays: usize,
    },
    /// An array was made active in a role its number of components does not fit, as VTK
    /// refuses it: vectors and normals have 3, texture coordinates 1 to 3, tensors 6 or 9.
    #[error("an array of {components} components cannot be the active {attribute:?}")]
    ActiveComponents {
        /// The role.
        attribute: Attribute,
        /// The array's number of components.
        components: usize,
    },
    /// An image's dimensions give more points than a `usize` counts.
    #[error("image dimensions {0:?} give more points than can be counted")]
    ImageTooLarge([usize; 3]),
    /// A sparse volume's leaf whose origin is not a multiple of 8, by that origin.
    #[error("a leaf at {0:?} does not start at a multiple of 8")]
    LeafOrigin([i32; 3]),
    /// A sparse volume's values that are not 512 for each leaf.
    #[error("{values} values are not 512 for each of {leaves} leaves")]
    LeafValues {
        /// The number of leaves.
        leaves: usize,
        /// The number of values.
        values: usize,
    },
    /// A tile's edge that is not a power of two of at least 8.
    #[error("a tile's edge of {0} is not a power of two of at least 8")]
    TileEdge(u32),
    /// A tile whose origin is not a multiple of its edge.
    #[error("a tile of edge {edge} at {origin:?} does not start at a multiple of its edge")]
    TileOrigin {
        /// The origin given.
        origin: [i32; 3],
        /// The edge given.
        edge: u32,
    },
    /// A sparse volume's leaf or tile sharing a voxel with one before it, by its origin.
    #[error("the leaf or tile at {0:?} shares voxels with one before it")]
    Overlap([i32; 3]),
}
