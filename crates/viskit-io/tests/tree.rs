//! The bound a reader counts the XML tree as, 16384 bytes plus 32 for each byte of its text
//! (ADR-0013), held to the memory `roxmltree` allocates while it parses, at its peak, as a
//! counting allocator measures it, on the version the lock file holds; and what a reader
//! refuses before parsing, since `roxmltree` would spend memory or time on it out of all
//! proportion to the text.
//!
//! The test is alone in its binary, so that no other test allocates while it measures.

use std::fs;
use std::path::Path;

use peak_alloc::PeakAlloc;
use viskit_io::{Error, ReadOptions, read_vtu};

#[global_allocator]
static ALLOCATOR: PeakAlloc = PeakAlloc;

/// The bytes a reader counts the tree as, beside those of each byte of its text
/// (`TREE_BASE` in `src/read/mod.rs`, ADR-0013).
const BASE: usize = 16384;

/// The bytes a reader counts the tree as for each byte of its text (`TREE_PER_BYTE`).
const PER_BYTE: usize = 32;

/// The most elements nested and attributes of one element a reader parses (`MAX_DEPTH`,
/// `MAX_ATTRIBUTES`).
const MOST: usize = 64;

/// The most bytes allocated at once while `text` is parsed, beyond those held before.
fn peak(text: &str) -> usize {
    ALLOCATOR.reset_peak_usage();
    let before = ALLOCATOR.current_usage();
    // A document refused allocates on its way to the error too, and is held to the bound.
    drop(roxmltree::Document::parse(text));
    ALLOCATOR.peak_usage().saturating_sub(before)
}

/// `unit` repeated to about `bytes` bytes, numbered by `{}` where it holds it, in `<r>`.
fn repeated(unit: &str, bytes: usize) -> String {
    let mut text = String::from("<r>");
    for k in 0.. {
        if text.len() >= bytes {
            break;
        }
        text.push_str(&unit.replace("{}", &k.to_string()));
    }
    text.push_str("</r>");
    text
}

/// `depth` elements, each `<a`, then `attributes`, then `>`, open in one another, closed if
/// `closed`.
fn nested(depth: usize, attributes: &str, closed: bool) -> String {
    let open = format!("<a{attributes}>").repeat(depth);
    if closed { open + &"</a>".repeat(depth) } else { open }
}

/// `count` attributes, each its own name, with empty values.
fn attributes(count: usize) -> String {
    (0..count).map(|k| format!(" a{k}=\"\"")).collect()
}

/// Documents of each kind of content `roxmltree` makes nodes, attributes or owned text of,
/// each from a few bytes to about a megabyte, and of elements nested as deep and with as
/// many attributes as a reader parses: the kinds ADR-0013 measured on.
fn made() -> Vec<String> {
    let most = attributes(MOST);
    let deepest = nested(MOST - 1, "", true);
    let units = [
        "<a/>".to_owned(),
        "<a></a>".to_owned(),
        "<a b=\"c\"/>".to_owned(),
        "<a>x</a>".to_owned(),
        "<a>&amp;&#x41;&lt;</a>".to_owned(),
        "<a b=\"&amp;&#65;\"/>".to_owned(),
        "<!--c-->".to_owned(),
        "<?p q?>".to_owned(),
        "<![CDATA[x]]>".to_owned(),
        "x".to_owned(),
        "&amp;".to_owned(),
        format!("<a{most}/>"),
        deepest.clone(),
        nested(MOST - 1, &most, true),
    ];
    let mut documents = vec![String::new(), "<r/>".to_owned(), "<".to_owned()];
    for unit in &units {
        for bytes in [1, 10, 100, 1000, 10_000, 100_000, 1_000_000] {
            documents.push(repeated(unit, bytes));
        }
    }
    for depth in [1, 2, 10, 32, 50, MOST] {
        documents.push(nested(depth, "", true));
        documents.push(nested(depth, "", false));
        documents.push(nested(depth, &most, true));
        documents.push(nested(depth, &most, false));
        documents.push(nested(depth, " b=\"\"", false));
    }
    // Deep, then cut off, the parser stopping where it is deepest.
    documents.push(format!("<r>{}{}", deepest.repeat(1000), nested(MOST - 1, "", false)));
    documents.push(format!("<r{most}>{}", "x".repeat(1000)));
    documents
}

/// Every golden file VTK wrote whose bytes are text, as a reader parses it.
fn golden() -> Vec<String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let mut paths: Vec<_> =
        fs::read_dir(dir).expect("read dir").map(|entry| entry.expect("entry").path()).collect();
    paths.sort();
    paths
        .into_iter()
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext != "oracle"))
        .filter_map(|path| String::from_utf8(fs::read(path).expect("read")).ok())
        .collect()
}

#[test]
fn the_tree_is_never_more_than_the_bytes_a_reader_counts_it_as() {
    let documents: Vec<String> = made().into_iter().chain(golden()).collect();
    assert!(documents.len() > 150, "{} documents", documents.len());
    let over: Vec<(usize, usize, String)> = documents
        .iter()
        .filter_map(|text| {
            let peak = peak(text);
            let bound = BASE + PER_BYTE * text.len();
            (peak > bound).then(|| (text.len(), peak, text.chars().take(40).collect()))
        })
        .collect();
    assert!(over.is_empty(), "length, peak and start of each document over the bound: {over:?}");
}

#[test]
fn what_roxmltree_spends_out_of_proportion_on_is_refused_before_parsing() {
    // Each would make `roxmltree` allocate or compare far more than the bound for its text:
    // namespaces declared at every depth, elements nested past the most a reader parses,
    // closed or not, and an element of more attributes than it parses.
    let declared: String = (0..MOST).map(|k| format!("<a xmlns:p{k}=\"u\">")).collect();
    let refused = [
        ("<VTKFile xmlns=\"u\"/>".to_owned(), "a namespace declaration"),
        (declared, "a namespace declaration"),
        (
            format!("<VTKFile>{}</VTKFile>", nested(MOST, "", true)),
            "elements nested more than 64 deep",
        ),
        (nested(MOST + 1, "", false), "elements nested more than 64 deep"),
        (format!("<VTKFile{}/>", attributes(MOST + 1)), "an element of more than 64 attributes"),
    ];
    for (text, what) in refused {
        match read_vtu(text.as_bytes(), &ReadOptions::new(u64::MAX)) {
            Err(Error::Xml(said)) => assert_eq!(said, what, "{}", &text[..40.min(text.len())]),
            other => panic!("{other:?}"),
        }
    }
}
