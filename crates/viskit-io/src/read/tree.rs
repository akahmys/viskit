//! Looking things up in the XML tree, refusing what docs/formats.md §7 does not read.

use std::str::FromStr;

use roxmltree::Node;

use crate::Error;

/// Refuses an attribute of `node` not in `allowed`.
pub(crate) fn only_attributes(node: Node<'_, '_>, allowed: &[&str]) -> Result<(), Error> {
    match node.attributes().find(|a| !allowed.contains(&a.name())) {
        Some(other) => Err(Error::Unsupported { what: "attribute", value: other.name().into() }),
        None => Ok(()),
    }
}

/// Refuses a child element of `node` not named in `allowed`.
pub(crate) fn only_children(node: Node<'_, '_>, allowed: &[&str]) -> Result<(), Error> {
    let mut elements = node.children().filter(Node::is_element);
    match elements.find(|n| !allowed.contains(&n.tag_name().name())) {
        Some(other) => {
            Err(Error::Unsupported { what: "element", value: other.tag_name().name().into() })
        }
        None => Ok(()),
    }
}

/// The one child element of `node` named `name`, if any.
///
/// # Errors
///
/// [`Error::Unsupported`] if there are more than one.
pub(crate) fn one<'d, 'i>(node: Node<'d, 'i>, name: &str) -> Result<Option<Node<'d, 'i>>, Error> {
    let mut found = node.children().filter(|n| n.is_element() && n.tag_name().name() == name);
    let first = found.next();
    match found.next() {
        Some(_) => Err(Error::Unsupported { what: "second element", value: name.into() }),
        None => Ok(first),
    }
}

/// The value of `node`'s attribute `name`.
///
/// # Errors
///
/// [`Error::Missing`] if it has none.
pub(crate) fn attribute<'d>(node: Node<'d, '_>, name: &'static str) -> Result<&'d str, Error> {
    node.attribute(name).ok_or(Error::Missing(name))
}

/// What `node`'s attribute `name` stands for, among `values`.
///
/// # Errors
///
/// [`Error::Missing`] if it has none, and [`Error::Unsupported`] if its value is not one
/// of `values`.
pub(crate) fn value_of<T: Copy>(
    node: Node<'_, '_>,
    name: &'static str,
    values: &[(&str, T)],
) -> Result<T, Error> {
    let value = attribute(node, name)?;
    values
        .iter()
        .find(|(text, _)| *text == value)
        .map(|&(_, meaning)| meaning)
        .ok_or_else(|| Error::Unsupported { what: name, value: value.into() })
}

/// `node`'s attribute `name`, read as a `T`, or `default` if it has none.
///
/// # Errors
///
/// [`Error::Invalid`] if its value does not read as a `T`.
pub(crate) fn number_or<T: FromStr>(
    node: Node<'_, '_>,
    name: &'static str,
    default: Option<T>,
) -> Result<T, Error> {
    match (node.attribute(name), default) {
        (Some(text), _) => {
            text.trim().parse().map_err(|_| Error::Invalid { what: name, value: text.into() })
        }
        (None, Some(value)) => Ok(value),
        (None, None) => Err(Error::Missing(name)),
    }
}

/// `node`'s attribute `name`, read as `N` numbers separated by white space.
///
/// # Errors
///
/// [`Error::Missing`] if it has none, and [`Error::Invalid`] if its value is not `N`
/// numbers.
pub(crate) fn numbers<T: FromStr + Copy + Default, const N: usize>(
    node: Node<'_, '_>,
    name: &'static str,
) -> Result<[T; N], Error> {
    let text = attribute(node, name)?;
    let invalid = || Error::Invalid { what: name, value: text.into() };
    let mut out = [T::default(); N];
    let mut words = text.split_ascii_whitespace();
    for slot in &mut out {
        *slot = words.next().ok_or_else(invalid)?.parse().map_err(|_| invalid())?;
    }
    match words.next() {
        Some(_) => Err(invalid()),
        None => Ok(out),
    }
}
