//! Reading VTK's parallel XML piece collections (`.pvtu`, `.pvtp`, `.pvti`) into a
//! [`MultiBlock`] (docs/formats.md §9, ADR-0041).

use std::path::Path;

use roxmltree::Node;
use viskit_core::{DataObject, MultiBlock};

use super::vtm::resolve_in_dir;
use super::{Budget, ReadOptions, read_in, tree, vti, vtp, vtu};
use crate::Error;

/// Kind of parallel XML collection and its piece reader.
#[derive(Clone, Copy)]
enum ParallelKind {
    Unstructured,
    Poly,
    Image,
}

impl ParallelKind {
    fn xml_type(self) -> &'static str {
        match self {
            Self::Unstructured => "PUnstructuredGrid",
            Self::Poly => "PPolyData",
            Self::Image => "PImageData",
        }
    }

    fn piece_extension(self) -> &'static str {
        match self {
            Self::Unstructured => "vtu",
            Self::Poly => "vtp",
            Self::Image => "vti",
        }
    }

    fn allowed_attributes(self) -> &'static [&'static str] {
        match self {
            Self::Unstructured | Self::Poly => &["GhostLevel"],
            Self::Image => &["WholeExtent", "GhostLevel", "Origin", "Spacing", "Direction"],
        }
    }

    fn allowed_children(self) -> &'static [&'static str] {
        match self {
            Self::Unstructured | Self::Poly => {
                &["PPointData", "PCellData", "PPoints", "FieldData", "Piece"]
            }
            Self::Image => &["PPointData", "PCellData", "FieldData", "Piece"],
        }
    }

    fn piece_attributes(self) -> &'static [&'static str] {
        match self {
            Self::Unstructured | Self::Poly => &["Source"],
            Self::Image => &["Source", "Extent"],
        }
    }

    fn read_piece(self, path: &Path, budget: &mut Budget) -> Result<DataObject, Error> {
        let input = std::fs::File::open(path)?;
        Ok(match self {
            Self::Unstructured => read_in(input, budget, "UnstructuredGrid", vtu::grid)?.into(),
            Self::Poly => read_in(input, budget, "PolyData", vtp::poly)?.into(),
            Self::Image => read_in(input, budget, "ImageData", vti::image_piece)?.into(),
        })
    }
}

/// Reads VTK's parallel unstructured grid (`.pvtu`) at `path` and each `.vtu` piece it
/// names into a [`MultiBlock`], one block per piece named by its `Source` attribute,
/// under one shared allocation limit (docs/formats.md §9, ADR-0041).
///
/// # Errors
///
/// [`Error::Unsupported`] for an unsupported attribute, element, piece extension, or path
/// escaping `path`'s directory; [`Error::Missing`] for a `Piece` without `Source`;
/// [`Error::Limit`] if the combined read exceeds `options`; [`Error::Io`] if a file cannot
/// be read; and any error refused by the `.vtu` piece reader.
pub fn read_pvtu(path: impl AsRef<Path>, options: &ReadOptions) -> Result<MultiBlock, Error> {
    read_parallel(path.as_ref(), options, ParallelKind::Unstructured)
}

/// Reads VTK's parallel polydata (`.pvtp`) at `path` and each `.vtp` piece it names into a
/// [`MultiBlock`], one block per piece named by its `Source` attribute, under one shared
/// allocation limit (docs/formats.md §9, ADR-0041).
///
/// # Errors
///
/// [`Error::Unsupported`] for an unsupported attribute, element, piece extension, or path
/// escaping `path`'s directory; [`Error::Missing`] for a `Piece` without `Source`;
/// [`Error::Limit`] if the combined read exceeds `options`; [`Error::Io`] if a file cannot
/// be read; and any error refused by the `.vtp` piece reader.
pub fn read_pvtp(path: impl AsRef<Path>, options: &ReadOptions) -> Result<MultiBlock, Error> {
    read_parallel(path.as_ref(), options, ParallelKind::Poly)
}

/// Reads VTK's parallel image data (`.pvti`) at `path` and each `.vti` piece it names into
/// a [`MultiBlock`], one block per piece named by its `Source` attribute, under one shared
/// allocation limit (docs/formats.md §9, ADR-0041).
///
/// A `.vti` piece whose `WholeExtent` starts at a non-zero index shifts its `ImageData`
/// origin to `origin[a] + first * spacing[a]` so world coordinates match VTK.
///
/// # Errors
///
/// [`Error::Unsupported`] for an unsupported attribute, element, piece extension, non-finite
/// shifted origin, or path escaping `path`'s directory; [`Error::Missing`] for a `Piece`
/// without `Source`; [`Error::Limit`] if the combined read exceeds `options`; [`Error::Io`]
/// if a file cannot be read; and any error refused by the `.vti` piece reader.
pub fn read_pvti(path: impl AsRef<Path>, options: &ReadOptions) -> Result<MultiBlock, Error> {
    read_parallel(path.as_ref(), options, ParallelKind::Image)
}

fn read_parallel(
    path: &Path,
    options: &ReadOptions,
    kind: ParallelKind,
) -> Result<MultiBlock, Error> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let file = std::fs::File::open(path)?;
    let canonical_dir = dir.canonicalize()?;
    let mut budget = Budget::new(options);
    read_in(file, &mut budget, kind.xml_type(), |_, element, budget| {
        pieces(element, kind, dir, &canonical_dir, budget)
    })
}

fn pieces(
    element: Node<'_, '_>,
    kind: ParallelKind,
    dir: &Path,
    canonical_dir: &Path,
    budget: &mut Budget,
) -> Result<MultiBlock, Error> {
    tree::only_attributes(element, kind.allowed_attributes())?;
    tree::only_children(element, kind.allowed_children())?;
    let mut blocks = MultiBlock::new();
    for child in element.children().filter(Node::is_element) {
        if child.tag_name().name() != "Piece" {
            continue;
        }
        tree::only_attributes(child, kind.piece_attributes())?;
        tree::only_children(child, &[])?;
        let source = tree::attribute(child, "Source")?;
        let ext = Path::new(source).extension().and_then(|e| e.to_str()).unwrap_or_default();
        if ext != kind.piece_extension() {
            return Err(Error::Unsupported { what: "extension", value: ext.into() });
        }
        let resolved = resolve_in_dir(source, "Source", dir, canonical_dir)?;
        let dataset = kind.read_piece(&resolved, budget)?;
        blocks.push(source.to_owned(), dataset);
    }
    Ok(blocks)
}
