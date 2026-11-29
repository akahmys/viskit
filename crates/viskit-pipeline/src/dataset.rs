//! Typed bridge between concrete `viskit-core` datasets and [`DataObject`].

use viskit_core::{DataObject, ImageData, MultiBlock, PolyData, SparseVolume, UnstructuredGrid};

/// A dataset type that can flow through typed [`Node`](crate::Node) handles in a
/// [`Pipeline`](crate::Pipeline) while stored as [`DataObject`] internally (ADR-0035).
pub trait Dataset: Sized + Send + Sync + 'static {
    /// Human-readable kind name used in [`Error::TypeMismatch`](crate::Error::TypeMismatch).
    const KIND: &'static str;

    /// Wraps this dataset into a [`DataObject`].
    fn into_object(self) -> DataObject;

    /// Borrows this dataset type from a [`DataObject`], or returns `None` if it holds
    /// another kind.
    fn from_object(object: &DataObject) -> Option<&Self>;
}

impl Dataset for ImageData {
    const KIND: &'static str = "ImageData";

    fn into_object(self) -> DataObject {
        DataObject::Image(self)
    }

    fn from_object(object: &DataObject) -> Option<&Self> {
        match object {
            DataObject::Image(data) => Some(data),
            DataObject::Poly(_)
            | DataObject::Unstructured(_)
            | DataObject::Sparse(_)
            | DataObject::Multi(_) => None,
        }
    }
}

impl Dataset for PolyData {
    const KIND: &'static str = "PolyData";

    fn into_object(self) -> DataObject {
        DataObject::Poly(self)
    }

    fn from_object(object: &DataObject) -> Option<&Self> {
        match object {
            DataObject::Poly(data) => Some(data),
            DataObject::Image(_)
            | DataObject::Unstructured(_)
            | DataObject::Sparse(_)
            | DataObject::Multi(_) => None,
        }
    }
}

impl Dataset for UnstructuredGrid {
    const KIND: &'static str = "UnstructuredGrid";

    fn into_object(self) -> DataObject {
        DataObject::Unstructured(self)
    }

    fn from_object(object: &DataObject) -> Option<&Self> {
        match object {
            DataObject::Unstructured(data) => Some(data),
            DataObject::Image(_)
            | DataObject::Poly(_)
            | DataObject::Sparse(_)
            | DataObject::Multi(_) => None,
        }
    }
}

impl Dataset for SparseVolume {
    const KIND: &'static str = "SparseVolume";

    fn into_object(self) -> DataObject {
        DataObject::Sparse(self)
    }

    fn from_object(object: &DataObject) -> Option<&Self> {
        match object {
            DataObject::Sparse(data) => Some(data),
            DataObject::Image(_)
            | DataObject::Poly(_)
            | DataObject::Unstructured(_)
            | DataObject::Multi(_) => None,
        }
    }
}

impl Dataset for MultiBlock {
    const KIND: &'static str = "MultiBlock";

    fn into_object(self) -> DataObject {
        DataObject::Multi(self)
    }

    fn from_object(object: &DataObject) -> Option<&Self> {
        match object {
            DataObject::Multi(data) => Some(data),
            DataObject::Image(_)
            | DataObject::Poly(_)
            | DataObject::Unstructured(_)
            | DataObject::Sparse(_) => None,
        }
    }
}

impl Dataset for DataObject {
    const KIND: &'static str = "DataObject";

    fn into_object(self) -> DataObject {
        self
    }

    fn from_object(object: &DataObject) -> Option<&Self> {
        Some(object)
    }
}

/// Returns the kind name of the concrete dataset held by `object`.
pub(crate) fn object_kind(object: &DataObject) -> &'static str {
    match object {
        DataObject::Image(_) => ImageData::KIND,
        DataObject::Poly(_) => PolyData::KIND,
        DataObject::Unstructured(_) => UnstructuredGrid::KIND,
        DataObject::Sparse(_) => SparseVolume::KIND,
        DataObject::Multi(_) => MultiBlock::KIND,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use viskit_core::{CellArray, DataArray, Points, Tile};

    use super::*;

    #[test]
    fn object_kind_matches_dataset_kind_for_every_variant() {
        let img = DataObject::Image(ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3]).expect("i"));
        let pd = DataObject::Poly(
            PolyData::new(
                Points::new(DataArray::F64(Arc::from([]))).expect("p"),
                CellArray::empty(),
                CellArray::empty(),
                CellArray::empty(),
                CellArray::empty(),
            )
            .expect("pd"),
        );
        let ug = DataObject::Unstructured(
            UnstructuredGrid::new(
                Points::new(DataArray::F64(Arc::from([]))).expect("p"),
                CellArray::empty(),
                Arc::from([]),
            )
            .expect("ug"),
        );
        let sv = DataObject::Sparse(
            SparseVolume::new(
                0.0,
                Vec::new(),
                Arc::from([]),
                vec![Tile::new([0; 3], 8, 1.0).expect("t")],
            )
            .expect("sv"),
        );
        let mb = DataObject::Multi(MultiBlock::new());

        assert_eq!(object_kind(&img), ImageData::KIND);
        assert_eq!(object_kind(&pd), PolyData::KIND);
        assert_eq!(object_kind(&ug), UnstructuredGrid::KIND);
        assert_eq!(object_kind(&sv), SparseVolume::KIND);
        assert_eq!(object_kind(&mb), MultiBlock::KIND);
    }
}
