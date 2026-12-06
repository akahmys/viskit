//! Writing a multiblock as VTK's XML `.vtm`, its datasets each in a file of its own
//! (docs/formats.md §6).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use viskit_core::{Block, DataObject, MultiBlock};

use crate::compress::WriteOptions;
use crate::xml::{escape, push_line};
use crate::{Error, write_vti, write_vtp, write_vtu};

/// Writes `multiblock` to `path`, `NAME.vtm`, and each of its datasets to `NAME/NAME_K.EXT`
/// beside it, compressed as `options` say, as docs/formats.md §6 states. The directory
/// `NAME` is made if it is missing; a file in it of the same name is replaced, and no other
/// is touched. The same multiblock and options give the same bytes in every file.
///
/// # Errors
///
/// [`Error::NotWritten`] if the tree holds a `SparseVolume`, which no VTK file holds, and
/// then nothing is written; [`Error::PathName`] if `path` has no file name in UTF-8 or no
/// extension (so its dataset directory would share `path`), [`Error::Io`] if making the
/// directory or writing a file fails, and the errors of [`write_vtu`], [`write_vtp`] and
/// [`write_vti`] for a dataset in the tree.
pub fn write_vtm(
    multiblock: &MultiBlock,
    options: &WriteOptions,
    path: impl AsRef<Path>,
) -> Result<(), Error> {
    sparse_refused(multiblock)?;
    let path = path.as_ref();
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or_else(|| Error::PathName(path.to_path_buf()))?;
    let directory = path.with_file_name(stem);
    if directory == path {
        return Err(Error::PathName(path.to_path_buf()));
    }
    fs::create_dir_all(&directory)?;
    let mut tree = Tree { xml: String::new(), stem, directory, options, datasets: 0 };
    tree.line(
        0,
        "<VTKFile type=\"vtkMultiBlockDataSet\" version=\"1.0\" byte_order=\"LittleEndian\">",
    );
    tree.line(1, "<vtkMultiBlockDataSet>");
    // A walk with an explicit stack (CODING.md Rule 15): each frame the children of a block
    // not yet written, numbered by their place among their siblings.
    let mut stack = vec![multiblock.blocks().iter().enumerate()];
    loop {
        let depth = stack.len() + 1;
        let Some(frame) = stack.last_mut() else {
            break;
        };
        let Some((index, block)) = frame.next() else {
            stack.pop();
            if !stack.is_empty() {
                tree.line(depth - 1, "</Block>");
            }
            continue;
        };
        if let Some(inner) = tree.block(depth, index, block)? {
            stack.push(inner.blocks().iter().enumerate());
        }
    }
    tree.line(1, "</vtkMultiBlockDataSet>");
    tree.line(0, "</VTKFile>");
    fs::File::create(path)?.write_all(tree.xml.as_bytes())?;
    Ok(())
}

/// Refuses a tree holding a `SparseVolume` anywhere, walked with an explicit stack.
fn sparse_refused(multiblock: &MultiBlock) -> Result<(), Error> {
    let mut stack = vec![multiblock];
    while let Some(tree) = stack.pop() {
        for block in tree.blocks() {
            match block.data() {
                DataObject::Multi(inner) => stack.push(inner),
                DataObject::Sparse(_) => return Err(Error::NotWritten("SparseVolume")),
                DataObject::Image(_) | DataObject::Poly(_) | DataObject::Unstructured(_) => {}
            }
        }
    }
    Ok(())
}

/// The `.vtm` file being made, and where its datasets go.
struct Tree<'a> {
    xml: String,
    stem: &'a str,
    directory: PathBuf,
    options: &'a WriteOptions,
    datasets: usize,
}

impl Tree<'_> {
    fn line(&mut self, depth: usize, text: &str) {
        push_line(&mut self.xml, depth, text);
    }

    fn write_leaf(
        &mut self,
        extension: &str,
        write: impl FnOnce(fs::File) -> Result<(), Error>,
    ) -> Result<String, Error> {
        let file_name = format!("{}_{}.{extension}", self.stem, self.datasets);
        let file = fs::File::create(self.directory.join(&file_name))?;
        write(file)?;
        self.datasets += 1;
        Ok(file_name)
    }

    /// The element of `block`, the `index`-th of its siblings: a `Block` opened, its
    /// multiblock returned for its children to be walked, or a `DataSet` whose dataset is
    /// written to a file of its own.
    fn block<'b>(
        &mut self,
        depth: usize,
        index: usize,
        block: &'b Block,
    ) -> Result<Option<&'b MultiBlock>, Error> {
        let name = escape(block.name())?;
        let file_name = match block.data() {
            DataObject::Multi(inner) => {
                self.line(depth, &format!("<Block index=\"{index}\" name=\"{name}\">"));
                return Ok(Some(inner));
            }
            DataObject::Image(image) => {
                self.write_leaf("vti", |file| write_vti(image, self.options, file))?
            }
            DataObject::Poly(data) => {
                self.write_leaf("vtp", |file| write_vtp(data, self.options, file))?
            }
            DataObject::Unstructured(grid) => {
                self.write_leaf("vtu", |file| write_vtu(grid, self.options, file))?
            }
            // Refused before the walk began, by `sparse_refused`.
            DataObject::Sparse(_) => return Err(Error::NotWritten("SparseVolume")),
        };
        let relative = escape(&format!("{}/{file_name}", self.stem))?;
        let element = format!("<DataSet index=\"{index}\" name=\"{name}\" file=\"{relative}\"/>");
        self.line(depth, &element);
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_with_no_file_name_is_refused() {
        let made = write_vtm(&MultiBlock::new(), &WriteOptions::default(), "/");
        assert!(matches!(made, Err(Error::PathName(p)) if p == Path::new("/")));
    }

    #[test]
    fn a_path_with_no_extension_is_refused_without_creating_directory() {
        let base = std::env::temp_dir().join(format!("viskit-vtm-no-ext-{}", std::process::id()));
        let target = base.join("no_extension");
        drop(fs::remove_dir_all(&base));
        let made = write_vtm(&MultiBlock::new(), &WriteOptions::default(), &target);
        assert!(matches!(made, Err(Error::PathName(p)) if p == target));
        assert!(!target.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_name_not_in_utf8_is_refused() {
        use std::os::unix::ffi::OsStrExt;
        let path = Path::new(std::ffi::OsStr::from_bytes(b"not-utf8-\xff.vtm"));
        let made = write_vtm(&MultiBlock::new(), &WriteOptions::default(), path);
        assert!(matches!(made, Err(Error::PathName(p)) if p == path));
    }
}
