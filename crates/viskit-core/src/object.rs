//! Any dataset, as one type, and a tree of named datasets.

use crate::image::ImageData;
use crate::poly::PolyData;
use crate::sparse::SparseVolume;
use crate::unstructured::UnstructuredGrid;

/// Any dataset of the kinds built: what crosses crate boundaries and files.
#[derive(Debug, Clone, PartialEq)]
pub enum DataObject {
    /// A regular grid.
    Image(ImageData),
    /// Polygonal data.
    Poly(PolyData),
    /// An unstructured grid.
    Unstructured(UnstructuredGrid),
    /// A sparse volume of `f32` scalars, which no VTK file holds.
    Sparse(SparseVolume),
    /// Named datasets.
    Multi(MultiBlock),
}

impl From<ImageData> for DataObject {
    fn from(data: ImageData) -> Self {
        Self::Image(data)
    }
}

impl From<PolyData> for DataObject {
    fn from(data: PolyData) -> Self {
        Self::Poly(data)
    }
}

impl From<UnstructuredGrid> for DataObject {
    fn from(data: UnstructuredGrid) -> Self {
        Self::Unstructured(data)
    }
}

impl From<SparseVolume> for DataObject {
    fn from(data: SparseVolume) -> Self {
        Self::Sparse(data)
    }
}

impl From<MultiBlock> for DataObject {
    fn from(data: MultiBlock) -> Self {
        Self::Multi(data)
    }
}

/// A named dataset of a [`MultiBlock`].
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    name: String,
    data: DataObject,
}

impl Block {
    /// The block's name; names need not be unique.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The block's dataset.
    #[must_use]
    pub fn data(&self) -> &DataObject {
        &self.data
    }
}

/// Named datasets, in order, any of which may itself be a `MultiBlock` (VTK:
/// `vtkMultiBlockDataSet`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MultiBlock {
    blocks: Vec<Block>,
}

impl MultiBlock {
    /// No blocks.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `data`, named `name`, after the other blocks.
    pub fn push(&mut self, name: impl Into<String>, data: impl Into<DataObject>) {
        self.blocks.push(Block { name: name.into(), data: data.into() });
    }

    /// The blocks, in the order they were added.
    #[must_use]
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// The number of blocks.
    #[must_use]
    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    /// Whether there are no blocks.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Error;

    #[test]
    fn blocks_keep_their_names_and_order() -> Result<(), Error> {
        let image = ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3])?;
        let mut inner = MultiBlock::new();
        inner.push("leaf", image.clone());
        let mut outer = MultiBlock::new();
        outer.push("image", image.clone());
        outer.push("inner", inner.clone());
        let names: Vec<&str> = outer.blocks().iter().map(Block::name).collect();
        assert_eq!(names, ["image", "inner"]);
        assert_eq!(outer.blocks().first().map(Block::data), Some(&DataObject::Image(image)));
        assert_eq!(outer.blocks().get(1).map(Block::data), Some(&DataObject::Multi(inner)));
        assert_eq!(outer.len(), 2);
        Ok(())
    }

    #[test]
    fn datasets_can_be_sent_and_shared_between_threads() {
        fn send_sync<T: Send + Sync>() {}
        send_sync::<DataObject>();
    }

    #[test]
    fn a_multiblock_is_empty_only_with_no_block() -> Result<(), Error> {
        let mut blocks = MultiBlock::new();
        assert!(blocks.is_empty());
        blocks.push("a", ImageData::new([1, 1, 1], [0.0; 3], [1.0; 3])?);
        assert!(!blocks.is_empty());
        Ok(())
    }
}
