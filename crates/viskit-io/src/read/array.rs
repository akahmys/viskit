//! A `DataArray` element read into an [`Array`], and the arrays of point, cell and field
//! data (docs/formats.md §7).

use std::str::FromStr;
use std::sync::Arc;

use roxmltree::Node;
use viskit_core::{Array, Attribute, Attributes, DataArray, ElementType};

use super::block::{Encoding, Order, Reading};
use super::{Budget, File, tree};
use crate::Error;

/// The element types by their XML names.
const TYPES: [(&str, ElementType); 10] = [
    ("Float32", ElementType::Float32),
    ("Float64", ElementType::Float64),
    ("Int8", ElementType::Int8),
    ("Int16", ElementType::Int16),
    ("Int32", ElementType::Int32),
    ("Int64", ElementType::Int64),
    ("UInt8", ElementType::UInt8),
    ("UInt16", ElementType::UInt16),
    ("UInt32", ElementType::UInt32),
    ("UInt64", ElementType::UInt64),
];

/// The attributes of point and cell data naming their active arrays.
const ROLES: [(&str, Attribute); 5] = [
    ("Scalars", Attribute::Scalars),
    ("Vectors", Attribute::Vectors),
    ("Normals", Attribute::Normals),
    ("TCoords", Attribute::TCoords),
    ("Tensors", Attribute::Tensors),
];

/// The bytes of one value of `element`.
fn width(element: ElementType) -> usize {
    match element {
        ElementType::Int8 | ElementType::UInt8 => 1,
        ElementType::Int16 | ElementType::UInt16 => 2,
        ElementType::Float32 | ElementType::Int32 | ElementType::UInt32 => 4,
        ElementType::Float64 | ElementType::Int64 | ElementType::UInt64 => 8,
    }
}

/// The arrays of a `PointData` or `CellData` element, `tuples` each, and the active ones;
/// none if `element` is absent.
pub(crate) fn attributes(
    file: &File<'_>,
    element: Option<Node<'_, '_>>,
    tuples: usize,
    budget: &mut Budget,
) -> Result<Attributes, Error> {
    let mut out = Attributes::new();
    let Some(element) = element else {
        return Ok(out);
    };
    tree::only_attributes(element, &ROLES.map(|(name, _)| name))?;
    tree::only_children(element, &["DataArray"])?;
    for node in element.children().filter(Node::is_element) {
        out.push(array(file, node, Some(tuples), budget)?);
    }
    for (xml, role) in ROLES {
        if let Some(name) = element.attribute(xml) {
            let index = out.arrays().iter().position(|a| a.name() == name);
            let index =
                index.ok_or_else(|| Error::Invalid { what: "active array", value: name.into() })?;
            out.set_active(role, index)?;
        }
    }
    Ok(out)
}

/// The arrays of a `FieldData` element, each of the tuples it states; none if `element`
/// is absent.
pub(crate) fn field(
    file: &File<'_>,
    element: Option<Node<'_, '_>>,
    budget: &mut Budget,
) -> Result<Attributes, Error> {
    let mut out = Attributes::new();
    if let Some(element) = element {
        tree::only_attributes(element, &[])?;
        tree::only_children(element, &["DataArray"])?;
        for node in element.children().filter(Node::is_element) {
            out.push(array(file, node, None, budget)?);
        }
    }
    Ok(out)
}

/// The array a `DataArray` element holds, of `tuples` tuples, or of those its
/// `NumberOfTuples` states when `tuples` is none.
pub(crate) fn array(
    file: &File<'_>,
    node: Node<'_, '_>,
    tuples: Option<usize>,
    budget: &mut Budget,
) -> Result<Array, Error> {
    let allowed = [
        "type",
        "Name",
        "NumberOfComponents",
        "NumberOfTuples",
        "format",
        "offset",
        "RangeMin",
        "RangeMax",
    ];
    tree::only_attributes(node, &allowed)?;
    tree::only_children(node, &["InformationKey"])?;
    for key in node.children().filter(Node::is_element) {
        let derived = key.attribute("name") == Some("L2_NORM_RANGE")
            && key.attribute("location") == Some("vtkDataArray");
        if !derived {
            let name = key.attribute("name").unwrap_or_default();
            return Err(Error::Unsupported { what: "InformationKey", value: name.into() });
        }
    }
    let element = tree::value_of(node, "type", &TYPES)?;
    let name = node.attribute("Name").unwrap_or_default();
    let components: usize = tree::number_or(node, "NumberOfComponents", Some(1))?;
    let stated: Option<usize> = node
        .attribute("NumberOfTuples")
        .map(|_| tree::number_or(node, "NumberOfTuples", None))
        .transpose()?;
    // The piece sets the tuples of a point or cell array, which may state them only alike.
    let tuples = match (tuples, stated) {
        (Some(set), Some(stated)) if stated != set => {
            return Err(Error::Invalid { what: "NumberOfTuples", value: stated.to_string() });
        }
        (Some(set), _) => set,
        (None, stated) => stated.ok_or(Error::Missing("NumberOfTuples"))?,
    };
    let count = tuples
        .checked_mul(components)
        .ok_or_else(|| Error::Values { array: name.into(), reason: "has too many values" })?;
    let format = tree::value_of(node, "format", &[("ascii", 0), ("binary", 1), ("appended", 2)])?;
    let mut reading = Reading { file, budget, name };
    let data = match format {
        0 => ascii(node, element, count, &mut reading)?,
        1 => binary(node, element, count, &mut reading)?,
        _ => appended(node, element, count, &mut reading)?,
    };
    Ok(Array::new(name, components, data)?)
}

/// The values of an ascii array: its direct text, values separated by white space.
fn ascii(
    node: Node<'_, '_>,
    element: ElementType,
    count: usize,
    reading: &mut Reading<'_, '_, '_>,
) -> Result<DataArray, Error> {
    reading.budget.charge_values(count, width(element))?;
    let words = node
        .children()
        .filter(Node::is_text)
        .flat_map(|text| text.text().unwrap_or_default().split_ascii_whitespace());
    let name = reading.name;
    let parse = |words| -> Result<DataArray, Error> {
        Ok(match element {
            ElementType::Float32 => DataArray::F32(parsed(words, count, name)?),
            ElementType::Float64 => DataArray::F64(parsed(words, count, name)?),
            ElementType::Int8 => DataArray::I8(parsed(words, count, name)?),
            ElementType::Int16 => DataArray::I16(parsed(words, count, name)?),
            ElementType::Int32 => DataArray::I32(parsed(words, count, name)?),
            ElementType::Int64 => DataArray::I64(parsed(words, count, name)?),
            ElementType::UInt8 => DataArray::U8(parsed(words, count, name)?),
            ElementType::UInt16 => DataArray::U16(parsed(words, count, name)?),
            ElementType::UInt32 => DataArray::U32(parsed(words, count, name)?),
            ElementType::UInt64 => DataArray::U64(parsed(words, count, name)?),
        })
    };
    parse(words)
}

/// Exactly `count` values read from `words`.
fn parsed<'w, T: FromStr>(
    words: impl Iterator<Item = &'w str>,
    count: usize,
    name: &str,
) -> Result<Arc<[T]>, Error> {
    let error = |reason| Error::Values { array: name.into(), reason };
    let mut out = Vec::with_capacity(count);
    for word in words {
        if out.len() == count {
            return Err(error("has more values than its tuples hold"));
        }
        out.push(word.parse().map_err(|_| error("has a value that does not read"))?);
    }
    if out.len() < count {
        return Err(error("has fewer values than its tuples hold"));
    }
    Ok(out.into())
}

/// The values of a binary array: its text, white space left out, a base64 block.
fn binary(
    node: Node<'_, '_>,
    element: ElementType,
    count: usize,
    reading: &mut Reading<'_, '_, '_>,
) -> Result<DataArray, Error> {
    let texts = node.children().filter(Node::is_text).map(|t| t.text().unwrap_or_default());
    let length: usize = texts.clone().map(str::len).sum();
    reading.budget.charge_values(length, 1)?;
    let chars: Vec<u8> = texts.flat_map(str::bytes).filter(|b| !b.is_ascii_whitespace()).collect();
    reading.budget.charge_values(count, width(element))?;
    let bytes = count.saturating_mul(width(element));
    let values = reading.block(&chars, Encoding::Base64, bytes)?;
    Ok(typed(&values, element, reading.file.order))
}

/// The values of an appended array: the block at its `offset` in the appended data.
fn appended(
    node: Node<'_, '_>,
    element: ElementType,
    count: usize,
    reading: &mut Reading<'_, '_, '_>,
) -> Result<DataArray, Error> {
    let (encoding, data) = reading.file.appended.ok_or(Error::Missing("AppendedData"))?;
    let offset: usize = tree::number_or(node, "offset", None)?;
    let src = data.get(offset..).ok_or_else(|| Error::Values {
        array: reading.name.into(),
        reason: "has an offset past the end of the data",
    })?;
    reading.budget.charge_values(count, width(element))?;
    let bytes = count.saturating_mul(width(element));
    let values = reading.block(src, encoding, bytes)?;
    Ok(typed(&values, element, reading.file.order))
}

/// `bytes` as values of `element`, in the file's byte order; the caller counted them.
fn typed(bytes: &[u8], element: ElementType, order: Order) -> DataArray {
    match element {
        ElementType::Float32 => {
            DataArray::F32(values(bytes, order, f32::from_le_bytes, f32::from_be_bytes))
        }
        ElementType::Float64 => {
            DataArray::F64(values(bytes, order, f64::from_le_bytes, f64::from_be_bytes))
        }
        ElementType::Int8 => {
            DataArray::I8(values(bytes, order, i8::from_le_bytes, i8::from_be_bytes))
        }
        ElementType::Int16 => {
            DataArray::I16(values(bytes, order, i16::from_le_bytes, i16::from_be_bytes))
        }
        ElementType::Int32 => {
            DataArray::I32(values(bytes, order, i32::from_le_bytes, i32::from_be_bytes))
        }
        ElementType::Int64 => {
            DataArray::I64(values(bytes, order, i64::from_le_bytes, i64::from_be_bytes))
        }
        ElementType::UInt8 => DataArray::U8(Arc::from(bytes)),
        ElementType::UInt16 => {
            DataArray::U16(values(bytes, order, u16::from_le_bytes, u16::from_be_bytes))
        }
        ElementType::UInt32 => {
            DataArray::U32(values(bytes, order, u32::from_le_bytes, u32::from_be_bytes))
        }
        ElementType::UInt64 => {
            DataArray::U64(values(bytes, order, u64::from_le_bytes, u64::from_be_bytes))
        }
    }
}

/// Each `N` bytes of `bytes` as a value, little- or big-endian as `order` says; the
/// caller gives whole values.
fn values<T, const N: usize>(
    bytes: &[u8],
    order: Order,
    le: fn([u8; N]) -> T,
    be: fn([u8; N]) -> T,
) -> Arc<[T]> {
    let from = match order {
        Order::Little => le,
        Order::Big => be,
    };
    bytes.as_chunks::<N>().0.iter().map(|&chunk| from(chunk)).collect()
}
