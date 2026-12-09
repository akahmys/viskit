//! Reading VTK's XML files: the input under a limit, the appended data cut out, the XML
//! parsed, and the `VTKFile` element's attributes (docs/formats.md §7, ADR-0013).
//!
//! Every module here parses untrusted bytes, so none indexes or slices (CODING.md Rule 3).

mod array;
mod block;
mod legacy;
mod legacy_values;
mod parallel;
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

pub use legacy::read_vtk;
pub use parallel::{read_pvti, read_pvtp, read_pvtu};
pub use vti::read_vti;
pub use vtm::read_vtm;
pub use vtp::read_vtp;
pub use vtu::read_vtu;

/// The bytes the XML tree is counted as, beside 32 for each byte of its text: above every
/// peak `roxmltree` 0.21.2 was measured to reach on a text [`markup`] lets through
/// (ADR-0013).
const TREE_BASE: u64 = 16384;

/// The bytes the XML tree is counted as for each byte of its text (ADR-0013).
const TREE_PER_BYTE: u64 = 32;

/// The most elements a reader parses nested in one another, the root counted (ADR-0013).
const MAX_DEPTH: usize = 64;

/// The most attributes of one element a reader parses (ADR-0013).
const MAX_ATTRIBUTES: usize = 64;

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
    markup(text)?;
    budget.charge(TREE_BASE.saturating_add(text_len.saturating_mul(TREE_PER_BYTE)))?;
    // `roxmltree` refuses a DTD by default (ADR-0013).
    let document = Document::parse(text).map_err(|e| Error::Xml(e.to_string()))?;
    let (file, element) = vtk_file(&document, appended, kind)?;
    build(&file, element, budget)
}

/// Refuses, before `roxmltree` parses `text`, what would make it spend memory or time out of
/// all proportion to the text (ADR-0013): a namespace declaration, whose in-scope sets it
/// copies at every depth, an element nested deeper than [`MAX_DEPTH`], and an element of
/// more than [`MAX_ATTRIBUTES`] attributes, which it compares with one another. Comments,
/// CDATA sections, processing instructions and declarations are skipped; at one left open
/// the walk stops, the parser refusing it.
///
/// # Errors
///
/// [`Error::Xml`] naming what was refused.
fn markup(text: &str) -> Result<(), Error> {
    let mut rest = text;
    let mut depth = 0_usize;
    while let Some(at) = rest.find('<') {
        rest = rest.get(at..).unwrap_or_default();
        let next = if rest.starts_with("<!--") {
            after(rest, "<!--", "-->")
        } else if rest.starts_with("<![CDATA[") {
            after(rest, "<![CDATA[", "]]>")
        } else if rest.starts_with("<?") {
            after(rest, "<?", "?>")
        } else if rest.starts_with("<!") {
            after(rest, "<!", ">")
        } else if rest.starts_with("</") {
            depth = depth.saturating_sub(1);
            after(rest, "</", ">")
        } else {
            start_tag(rest, &mut depth)?
        };
        let Some(next) = next else { break };
        rest = next;
    }
    Ok(())
}

/// What follows the markup `rest` starts with, from its `open` to its `close`, the close
/// on, if it is closed. The close holds no `<`, so the walk passes over it.
fn after<'t>(rest: &'t str, open: &str, close: &str) -> Option<&'t str> {
    let body = rest.get(open.len()..)?;
    body.get(body.find(close)?..)
}

/// What follows the start tag `tag` starts with, its `>` on, if it is closed, after
/// counting its attributes and, unless it is empty, one more element open in `depth`.
///
/// # Errors
///
/// [`Error::Xml`] for `xmlns` outside its attributes' values, more than
/// [`MAX_ATTRIBUTES`] attributes, or an element nested deeper than [`MAX_DEPTH`].
fn start_tag<'t>(tag: &'t str, depth: &mut usize) -> Result<Option<&'t str>, Error> {
    let mut quote = None;
    let mut attributes = 0_usize;
    for (at, byte) in tag.bytes().enumerate() {
        match (quote, byte) {
            (Some(open), _) if byte == open => quote = None,
            (None, b'"' | b'\'') => quote = Some(byte),
            (None, b'=') => {
                attributes += 1;
                if attributes > MAX_ATTRIBUTES {
                    let what = format!("an element of more than {MAX_ATTRIBUTES} attributes");
                    return Err(Error::Xml(what));
                }
            }
            (None, b'x') if tag.get(at..).is_some_and(|x| x.starts_with("xmlns")) => {
                return Err(Error::Xml("a namespace declaration".into()));
            }
            (None, b'>') => {
                let (open, close) = tag.split_at(at);
                if !open.ends_with('/') {
                    *depth += 1;
                    if *depth > MAX_DEPTH {
                        let what = format!("elements nested more than {MAX_DEPTH} deep");
                        return Err(Error::Xml(what));
                    }
                }
                return Ok(Some(close));
            }
            _ => {}
        }
    }
    Ok(None)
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
        .ok_or_else(|| Error::Xml("the AppendedData element does not close its start".into()))?;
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

    /// What [`markup`] refuses `text` for, or `None`.
    fn refused(text: &str) -> Option<String> {
        match markup(text) {
            Ok(()) => None,
            Err(Error::Xml(what)) => Some(what),
            Err(e) => panic!("{e}"),
        }
    }

    /// `depth` elements open, `inner` within the last, then each closed.
    fn nested(depth: usize, inner: &str) -> String {
        format!("{}{inner}{}", "<a>".repeat(depth), "</a>".repeat(depth))
    }

    /// An element of `count` attributes, each value `value`.
    fn attributes(count: usize, value: &str) -> String {
        let list: String = (0..count).map(|k| format!(" a{k}=\"{value}\"")).collect();
        format!("<r{list}/>")
    }

    #[test]
    fn elements_nested_64_deep_are_parsed_and_65_refused() {
        assert_eq!(refused(&nested(64, "")), None);
        assert_eq!(refused(&nested(65, "")), Some("elements nested more than 64 deep".into()));
        assert!(refused(&"<a>".repeat(65)).is_some());
        // An empty element opens nothing, a closed one no longer counts, and a close
        // before any open does not wrap.
        assert_eq!(refused(&nested(64, "<b/><b />")), None);
        assert_eq!(refused(&format!("</a><r>{}</r>", "<a></a>".repeat(100))), None);
    }

    #[test]
    fn an_element_of_64_attributes_is_parsed_and_of_65_refused() {
        assert_eq!(refused(&attributes(64, "")), None);
        assert_eq!(
            refused(&attributes(65, "")),
            Some("an element of more than 64 attributes".into())
        );
        // Each element counts its own, and an `=` in a value is not an attribute.
        assert_eq!(refused(&attributes(64, "").repeat(3)), None);
        assert_eq!(refused(&attributes(64, "x=y")), None);
        assert_eq!(refused(&attributes(64, "'='")), None);
    }

    #[test]
    fn a_namespace_declaration_is_refused_and_xmlns_in_a_value_parsed() {
        let refusal = Some("a namespace declaration".to_owned());
        assert_eq!(refused("<a xmlns=\"u\"/>"), refusal);
        assert_eq!(refused("<r><p:a xmlns:p=\"u\"></p:a></r>"), refusal);
        assert_eq!(refused("<a b='1'xmlns:p='u'/>"), refusal);
        assert_eq!(refused("<a b=\"xmlns\" c='xmlns' d=\"'xmlns'\" e='\"xmlns\"'/>"), None);
        assert_eq!(refused("<r>xmlns</r>"), None);
    }

    #[test]
    fn a_quoted_close_does_not_end_a_tag() {
        // Read as the tag's end, the `>` would leave `<b` open, one too deep.
        assert_eq!(refused(&nested(64, "<b c=\">\"/>")), None);
        assert_eq!(refused(&nested(64, "<b c='>'/>")), None);
        assert_eq!(refused(&nested(64, "<b c='\">' d=\"'>\"/>")), None);
    }

    #[test]
    fn comments_cdata_instructions_and_declarations_are_skipped_to_their_close() {
        for (open, close) in [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?p", "?>"), ("<!d", ">")] {
            let inside = format!("{open} <a xmlns='u'> {close}");
            assert_eq!(refused(&format!("<r>{inside}</r>")), None, "{inside}");
            // What follows the close is walked again.
            let after = format!("<r>{inside}<a xmlns='u'/></r>");
            assert_eq!(refused(&after), Some("a namespace declaration".into()), "{after}");
            // Left open, the walk stops, the parser refusing it.
            assert_eq!(refused(&format!("<r>{open} <a xmlns='u'>")), None, "{open}");
        }
        assert!(refused(&format!("<!---->{}", "<a>".repeat(65))).is_some());
        // A `<` in a body, even just before its close, opens nothing.
        for inside in ["<!--a<b-->", "<![CDATA[a<b]]>", "<?p a<b?>", "<!d a<b>"] {
            assert_eq!(refused(&nested(64, inside)), None, "{inside}");
        }
        assert_eq!(refused("<a"), None);
    }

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
