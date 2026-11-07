//! Reading VTK's XML files: the input under a limit, the appended data cut out, the XML
//! parsed, and the `VTKFile` element's attributes (docs/formats.md §7, ADR-0013).
//!
//! Every module here parses untrusted bytes, so none indexes or slices (CODING.md Rule 3).

mod array;
mod block;
mod tree;
mod vti;
mod vtm;
mod vtp;
mod vtu;

use std::io::Read;

use roxmltree::{Document, Node};

use crate::Error;
use crate::compress::Compression;
use block::{Encoding, Order, Width};

pub use vti::read_vti;
pub use vtm::read_vtm;
pub use vtp::read_vtp;
pub use vtu::read_vtu;

/// The bytes the XML tree is counted as, beside 32 for each byte of its text: above every
/// peak `roxmltree` 0.21.2 was measured to reach (ADR-0013).
const TREE_BASE: u64 = 4096;

/// The bytes the XML tree is counted as for each byte of its text (ADR-0013).
const TREE_PER_BYTE: u64 = 32;

/// How a reader reads a file: the most bytes it may make from it (docs/formats.md §7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadOptions {
    limit: u64,
}

impl ReadOptions {
    /// The options of a read that makes at most `limit` bytes from the file: the input,
    /// the XML tree, and each block and array decoded, each counted before it is made from
    /// the size the file declares (docs/formats.md §7).
    #[must_use]
    pub fn new(limit: u64) -> Self {
        Self { limit }
    }

    /// The most bytes a read may make from the file.
    #[must_use]
    pub fn limit(&self) -> u64 {
        self.limit
    }
}

/// What a read has made so far, against its limit.
pub(crate) struct Budget {
    used: u64,
    limit: u64,
}

impl Budget {
    fn new(options: &ReadOptions) -> Self {
        Self { used: 0, limit: options.limit }
    }

    /// Counts `bytes` about to be made.
    ///
    /// # Errors
    ///
    /// [`Error::Limit`] if they would pass the limit.
    pub(crate) fn charge(&mut self, bytes: u64) -> Result<(), Error> {
        let needed = self.used.saturating_add(bytes);
        if needed > self.limit {
            return Err(Error::Limit { needed, limit: self.limit });
        }
        self.used = needed;
        Ok(())
    }

    /// The bytes still allowed.
    fn left(&self) -> u64 {
        self.limit.saturating_sub(self.used)
    }

    /// Counts `count` values of `width` bytes each about to be made.
    ///
    /// # Errors
    ///
    /// [`Error::Limit`] if they would pass the limit, or their bytes overflow.
    pub(crate) fn charge_values(&mut self, count: usize, width: usize) -> Result<(), Error> {
        let bytes = count.checked_mul(width).and_then(|b| u64::try_from(b).ok());
        self.charge(bytes.unwrap_or(u64::MAX))
    }
}

/// What every array of a file is read with: the `VTKFile` element's attributes and the
/// appended data.
pub(crate) struct File<'a> {
    pub(crate) order: Order,
    pub(crate) width: Width,
    pub(crate) compression: Compression,
    pub(crate) appended: Option<(Encoding, &'a [u8])>,
}

/// Reads `input` under `options` as a `VTKFile` of `kind`, and builds what it holds with
/// `build`, given the file and the dataset's element.
pub(crate) fn read<T>(
    input: impl Read,
    options: &ReadOptions,
    kind: &'static str,
    build: impl FnOnce(&File<'_>, Node<'_, '_>, &mut Budget) -> Result<T, Error>,
) -> Result<T, Error> {
    read_in(input, &mut Budget::new(options), kind, build)
}

/// Reads `input` as [`read`] does, counting what it makes in `budget`, which a read of
/// several files shares.
pub(crate) fn read_in<T>(
    mut input: impl Read,
    budget: &mut Budget,
    kind: &'static str,
    build: impl FnOnce(&File<'_>, Node<'_, '_>, &mut Budget) -> Result<T, Error>,
) -> Result<T, Error> {
    let mut bytes = Vec::new();
    input.by_ref().take(budget.left().saturating_add(1)).read_to_end(&mut bytes)?;
    budget.charge(u64::try_from(bytes.len()).unwrap_or(u64::MAX))?;
    let (xml, appended) = split(&bytes)?;
    let text = std::str::from_utf8(&xml).map_err(|_| Error::NotUtf8)?;
    let text_len = u64::try_from(text.len()).unwrap_or(u64::MAX);
    budget.charge(TREE_BASE.saturating_add(text_len.saturating_mul(TREE_PER_BYTE)))?;
    // `roxmltree` refuses a DTD by default (ADR-0013).
    let document = Document::parse(text).map_err(|e| Error::Xml(e.to_string()))?;
    let (file, element) = vtk_file(&document, appended, kind)?;
    build(&file, element, budget)
}

/// The `VTKFile` element's attributes, and the dataset's element within it.
fn vtk_file<'a, 'd, 'i>(
    document: &'d Document<'i>,
    appended: Option<&'a [u8]>,
    kind: &'static str,
) -> Result<(File<'a>, Node<'d, 'i>), Error> {
    let root = document.root_element();
    if root.tag_name().name() != "VTKFile" {
        return Err(Error::Unsupported { what: "element", value: root.tag_name().name().into() });
    }
    let allowed = ["type", "version", "byte_order", "header_type", "compressor"];
    tree::only_attributes(root, &allowed)?;
    tree::only_children(root, &[kind, "AppendedData"])?;
    tree::value_of(root, "type", &[(kind, ())])?;
    tree::value_of(root, "version", &[("0.1", ()), ("1.0", ())])?;
    let order = tree::value_of(
        root,
        "byte_order",
        &[("LittleEndian", Order::Little), ("BigEndian", Order::Big)],
    )?;
    let width = match root.attribute("header_type") {
        None => Width::U32,
        Some(_) => {
            tree::value_of(root, "header_type", &[("UInt32", Width::U32), ("UInt64", Width::U64)])?
        }
    };
    let compression = match root.attribute("compressor") {
        None => Compression::None,
        Some(_) => tree::value_of(
            root,
            "compressor",
            &[
                ("vtkZLibDataCompressor", Compression::Zlib),
                ("vtkLZ4DataCompressor", Compression::Lz4),
            ],
        )?,
    };
    let appended = appended_data(root, appended)?;
    let element = tree::one(root, kind)?.ok_or(Error::Missing("dataset element"))?;
    Ok((File { order, width, compression, appended }, element))
}

/// The appended data's encoding and bytes, if the file has an `AppendedData` element.
fn appended_data<'a>(
    root: Node<'_, '_>,
    cut: Option<&'a [u8]>,
) -> Result<Option<(Encoding, &'a [u8])>, Error> {
    let Some(element) = tree::one(root, "AppendedData")? else {
        return Ok(None);
    };
    tree::only_attributes(element, &["encoding"])?;
    tree::only_children(element, &[])?;
    let encoding = tree::value_of(
        element,
        "encoding",
        &[("raw", Encoding::Raw), ("base64", Encoding::Base64)],
    )?;
    let data = cut.ok_or(Error::Missing("appended data after `_`"))?;
    Ok(Some((encoding, data)))
}

/// The file with its appended data cut out, and the appended data: the bytes from the `_`
/// after `<AppendedData …>` to the last `</AppendedData>` (docs/formats.md §7).
fn split(bytes: &[u8]) -> Result<(Vec<u8>, Option<&[u8]>), Error> {
    const CLOSE: &[u8] = b"</AppendedData>";
    let Some(open) = find(bytes, b"<AppendedData") else {
        return Ok((bytes.to_vec(), None));
    };
    let (before, from_open) = bytes.split_at_checked(open).ok_or(Error::Missing("AppendedData"))?;
    let tag_end = from_open
        .iter()
        .position(|&b| b == b'>')
        .ok_or(Error::Xml("the AppendedData element does not close its start".into()))?;
    let (tag, after_tag) =
        from_open.split_at_checked(tag_end + 1).ok_or(Error::Missing("AppendedData"))?;
    let spaces = after_tag.iter().take_while(|b| b.is_ascii_whitespace()).count();
    let Some((b'_', data_on)) = after_tag.get(spaces..).and_then(<[u8]>::split_first) else {
        return Err(Error::Missing("appended data after `_`"));
    };
    let end = rfind(data_on, CLOSE).ok_or(Error::Missing("</AppendedData>"))?;
    let (data, rest) = data_on.split_at_checked(end).ok_or(Error::Missing("</AppendedData>"))?;
    let mut xml = Vec::with_capacity(before.len() + tag.len() + rest.len());
    xml.extend_from_slice(before);
    xml.extend_from_slice(tag);
    xml.extend_from_slice(rest);
    Ok((xml, Some(data)))
}

/// Where `needle` first starts in `hay`.
fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Where `needle` last starts in `hay`.
fn rfind(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).rposition(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_appended_data_is_cut_from_the_underscore_to_the_last_close() -> Result<(), Error> {
        let file = b"<a><AppendedData encoding=\"raw\">\n _x</AppendedData>y</AppendedData>\n</a>";
        let (xml, data) = split(file)?;
        assert_eq!(xml, b"<a><AppendedData encoding=\"raw\"></AppendedData>\n</a>");
        assert_eq!(data, Some(&b"x</AppendedData>y"[..]));
        Ok(())
    }

    #[test]
    fn a_file_without_appended_data_is_kept_whole() -> Result<(), Error> {
        assert_eq!(split(b"<a/>")?, (b"<a/>".to_vec(), None));
        Ok(())
    }

    #[test]
    fn appended_data_must_start_with_an_underscore() {
        let file = b"<a><AppendedData encoding=\"raw\"> x</AppendedData></a>";
        assert!(matches!(split(file), Err(Error::Missing("appended data after `_`"))));
    }

    #[test]
    fn the_budget_refuses_what_passes_the_limit() {
        let mut budget = Budget::new(&ReadOptions::new(10));
        assert!(budget.charge(6).is_ok());
        assert!(budget.charge(4).is_ok());
        assert!(matches!(budget.charge(1), Err(Error::Limit { needed: 11, limit: 10 })));
        assert!(matches!(budget.charge_values(usize::MAX, 2), Err(Error::Limit { .. })));
    }
}
