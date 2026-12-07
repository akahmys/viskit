//! Reading VTK's XML `.vtm` into a [`MultiBlock`], and each dataset from the file it names
//! (docs/formats.md §8).

use std::path::{Path, PathBuf};

use roxmltree::{Children, Node};
use viskit_core::{DataObject, MultiBlock};

use super::{Budget, ReadOptions, read_in, tree, vti, vtp, vtu};
use crate::Error;

/// Reads VTK's XML multiblock (`.vtm`) at `path`, and each dataset from the file it names,
/// relative to `path`'s directory, as `read_vtu`, `read_vtp` or `read_vti` reads it; the
/// `.vtm` file and the datasets' files together make at most `options`' limit of bytes
/// (docs/formats.md §8).
///
/// # Errors
///
/// [`Error::Unsupported`] for what docs/formats.md §8 does not read, a block's `index`
/// other than its place, a path leaving the `.vtm` file's directory and an extension other
/// than `.vtu`, `.vtp` and `.vti` among them; [`Error::Missing`] for a `DataSet` without a
/// file; [`Error::Io`] if a file cannot be read; and what the readers of the `.vtm` file
/// and of each dataset refuse.
pub fn read_vtm(path: impl AsRef<Path>, options: &ReadOptions) -> Result<MultiBlock, Error> {
    let path = path.as_ref();
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let file = std::fs::File::open(path)?;
    let canonical_dir = dir.canonicalize()?;
    let mut budget = Budget::new(options);
    read_in(file, &mut budget, "vtkMultiBlockDataSet", |_, element, budget| {
        blocks(element, dir, &canonical_dir, budget)
    })
}

/// A block being read: its children still to read, the place of the next, what it holds
/// so far, and its name.
struct Frame<'d, 'i> {
    children: Children<'d, 'i>,
    place: usize,
    blocks: MultiBlock,
    name: String,
}

impl<'d, 'i> Frame<'d, 'i> {
    fn new(node: Node<'d, 'i>, name: String) -> Result<Self, Error> {
        tree::only_children(node, &["Block", "DataSet"])?;
        Ok(Self { children: node.children(), place: 0, blocks: MultiBlock::new(), name })
    }
}

/// The tree of the `vtkMultiBlockDataSet` element, walked with a stack of frames, each
/// block's children before the next block.
fn blocks(
    element: Node<'_, '_>,
    dir: &Path,
    canonical_dir: &Path,
    budget: &mut Budget,
) -> Result<MultiBlock, Error> {
    tree::only_attributes(element, &[])?;
    let mut stack = vec![Frame::new(element, String::new())?];
    let mut root = None;
    while let Some(top) = stack.last_mut() {
        let Some(node) = top.children.find(Node::is_element) else {
            let done = stack.pop().ok_or(Error::Missing("vtkMultiBlockDataSet"))?;
            match stack.last_mut() {
                Some(parent) => parent.blocks.push(done.name, done.blocks),
                None => root = Some(done.blocks),
            }
            continue;
        };
        let place: usize = tree::number_or(node, "index", None)?;
        if place != top.place {
            let value = tree::attribute(node, "index")?;
            return Err(Error::Unsupported { what: "index", value: value.into() });
        }
        top.place = place.saturating_add(1);
        let name = node.attribute("name").unwrap_or_default().to_owned();
        if node.tag_name().name() == "Block" {
            tree::only_attributes(node, &["index", "name"])?;
            stack.push(Frame::new(node, name)?);
        } else {
            tree::only_attributes(node, &["index", "name", "file"])?;
            tree::only_children(node, &[])?;
            let data = dataset(tree::attribute(node, "file")?, dir, canonical_dir, budget)?;
            top.blocks.push(name, data);
        }
    }
    root.ok_or(Error::Missing("vtkMultiBlockDataSet"))
}

/// Resolves a relative `/`-separated path inside `dir`, refusing empty segments, `.`,
/// `..`, `\`, `:`, and any target whose canonical path escapes `canonical_dir`.
pub(super) fn resolve_in_dir(
    file: &str,
    what: &'static str,
    dir: &Path,
    canonical_dir: &Path,
) -> Result<PathBuf, Error> {
    let refused = || Error::Unsupported { what, value: file.into() };
    let mut path = PathBuf::from(dir);
    for part in file.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains(['\\', ':']) {
            return Err(refused());
        }
        path.push(part);
    }
    let path = path.canonicalize()?;
    if !path.starts_with(canonical_dir) {
        return Err(refused());
    }
    Ok(path)
}

/// The dataset in the file `file` names, relative to `dir`, read by its extension; a file
/// that is not within `canonical_dir` once links are resolved is refused.
fn dataset(
    file: &str,
    dir: &Path,
    canonical_dir: &Path,
    budget: &mut Budget,
) -> Result<DataObject, Error> {
    enum Kind {
        Vtu,
        Vtp,
        Vti,
    }
    let ext_path = Path::new(file);
    let extension = ext_path.extension().and_then(|e| e.to_str()).unwrap_or_default();
    let kind = match extension {
        "vtu" => Kind::Vtu,
        "vtp" => Kind::Vtp,
        "vti" => Kind::Vti,
        other => return Err(Error::Unsupported { what: "extension", value: other.into() }),
    };
    let path = resolve_in_dir(file, "file", dir, canonical_dir)?;
    let input = std::fs::File::open(&path)?;
    Ok(match kind {
        Kind::Vtu => read_in(input, budget, "UnstructuredGrid", vtu::grid)?.into(),
        Kind::Vtp => read_in(input, budget, "PolyData", vtp::poly)?.into(),
        Kind::Vti => read_in(input, budget, "ImageData", vti::image)?.into(),
    })
}
