//! Writing XML: names as attribute values, and the appended blocks of arrays.

use std::io::{self, Write};

use viskit_core::{CellType, DataArray};

use crate::Error;

/// `name` as an XML attribute value, with `&`, `<`, `>`, `"` and `'` as entities and tab,
/// line feed and carriage return as character references (docs/formats.md §2).
///
/// # Errors
///
/// [`Error::NameCharacter`] if `name` holds a character XML 1.0 does not allow.
pub(crate) fn escape(name: &str) -> Result<String, Error> {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' => out.push_str("&#9;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\u{0}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {
                return Err(Error::NameCharacter(name.to_owned()));
            }
            other => out.push(other),
        }
    }
    Ok(out)
}

/// Appends `text` to `xml` as a line, indented two spaces for each level of `depth`.
pub(crate) fn push_line(xml: &mut String, depth: usize, text: &str) {
    for _ in 0..depth {
        xml.push_str("  ");
    }
    xml.push_str(text);
    xml.push('\n');
}

/// The values of one appended block.
#[derive(Clone, Copy)]
pub(crate) enum Block<'a> {
    /// An array's values.
    Data(&'a DataArray),
    /// Integers written as `Int64`.
    Int64(&'a [i64]),
    /// Cell types written as `UInt8`, each its VTK number.
    Types(&'a [CellType]),
}

impl Block<'_> {
    /// The number of values.
    pub(crate) fn len(self) -> usize {
        match self {
            Self::Data(data) => data.len(),
            Self::Int64(values) => values.len(),
            Self::Types(types) => types.len(),
        }
    }

    /// The number of bytes of the values, as the block's header counts them.
    ///
    /// # Errors
    ///
    /// [`Error::TooLarge`] if it overflows a `u64`.
    pub(crate) fn bytes(self) -> Result<u64, Error> {
        let width: usize = match self {
            Self::Data(data) => width(data),
            Self::Int64(_) => 8,
            Self::Types(_) => 1,
        };
        let bytes = self.len().checked_mul(width).ok_or(Error::TooLarge(self.len()))?;
        u64::try_from(bytes).map_err(|_| Error::TooLarge(self.len()))
    }

    /// Writes the block uncompressed: its byte count as a little-endian `UInt64`, then its
    /// values, little-endian.
    pub(crate) fn write(self, out: &mut impl Write) -> Result<(), Error> {
        out.write_all(&self.bytes()?.to_le_bytes())?;
        self.write_values(out)
    }

    /// Writes the values alone, little-endian.
    pub(crate) fn write_values(self, out: &mut impl Write) -> Result<(), Error> {
        match self {
            Self::Data(data) => write_data(data, out)?,
            Self::Int64(values) => write_le(values, out, i64::to_le_bytes)?,
            Self::Types(types) => {
                for cell_type in types {
                    out.write_all(&[cell_type.id()])?;
                }
            }
        }
        Ok(())
    }
}

/// The bytes of one value of `data`.
fn width(data: &DataArray) -> usize {
    match data {
        DataArray::I8(_) | DataArray::U8(_) => 1,
        DataArray::I16(_) | DataArray::U16(_) => 2,
        DataArray::F32(_) | DataArray::I32(_) | DataArray::U32(_) => 4,
        DataArray::F64(_) | DataArray::I64(_) | DataArray::U64(_) => 8,
    }
}

fn write_data(data: &DataArray, out: &mut impl Write) -> io::Result<()> {
    match data {
        DataArray::F32(v) => write_le(v, out, f32::to_le_bytes),
        DataArray::F64(v) => write_le(v, out, f64::to_le_bytes),
        DataArray::I8(v) => write_le(v, out, i8::to_le_bytes),
        DataArray::I16(v) => write_le(v, out, i16::to_le_bytes),
        DataArray::I32(v) => write_le(v, out, i32::to_le_bytes),
        DataArray::I64(v) => write_le(v, out, i64::to_le_bytes),
        DataArray::U8(v) => out.write_all(v),
        DataArray::U16(v) => write_le(v, out, u16::to_le_bytes),
        DataArray::U32(v) => write_le(v, out, u32::to_le_bytes),
        DataArray::U64(v) => write_le(v, out, u64::to_le_bytes),
    }
}

fn write_le<T: Copy, const N: usize>(
    values: &[T],
    out: &mut impl Write,
    to_le: fn(T) -> [u8; N],
) -> io::Result<()> {
    for &value in values {
        out.write_all(&to_le(value))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_escaped_for_an_attribute() -> Result<(), Error> {
        assert_eq!(escape("a&b<c>\"d'")?, "a&amp;b&lt;c&gt;&quot;d&apos;");
        assert_eq!(escape("x\ty\nz\r")?, "x&#9;y&#10;z&#13;");
        assert_eq!(escape("température")?, "température");
        Ok(())
    }

    #[test]
    fn a_name_xml_does_not_allow_is_refused() {
        for name in ["bell\u{7}", "nul\u{0}", "\u{fffe}"] {
            assert!(matches!(escape(name), Err(Error::NameCharacter(n)) if n == name));
        }
    }

    #[test]
    fn a_block_is_its_byte_count_then_its_values() -> Result<(), Error> {
        let mut out = Vec::new();
        Block::Data(&DataArray::I16(vec![1, -2].into())).write(&mut out)?;
        assert_eq!(out, [4, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0xfe, 0xff]);
        let mut out = Vec::new();
        Block::Types(&[CellType::Tetra, CellType::Pyramid]).write(&mut out)?;
        assert_eq!(out, [2, 0, 0, 0, 0, 0, 0, 0, 10, 14]);
        let mut out = Vec::new();
        Block::Int64(&[]).write(&mut out)?;
        assert_eq!(out, [0; 8]);
        Ok(())
    }
}
