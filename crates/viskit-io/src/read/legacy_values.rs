//! Byte cursor, typed array decoding and cell-array decoding for VTK's legacy `.vtk`
//! format (docs/formats.md §10, ADR-0041).
//!
//! Parses untrusted bytes, so never indexes or slices (CODING.md Rule 3).

use std::str::FromStr;
use std::sync::Arc;

use viskit_core::{CellArray, DataArray};

use super::Budget;
use crate::Error;

/// ASCII or big-endian binary encoding of a legacy `.vtk` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Format {
    Ascii,
    Binary,
}

/// Safe byte cursor over untrusted legacy `.vtk` input (no indexing or slicing).
pub(super) struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    /// Reads through the next `\n` (or EOF), stripping trailing `\r`, as UTF-8.
    pub(super) fn next_line(&mut self) -> Result<Option<&'a str>, Error> {
        let rest = self.bytes.get(self.pos..).unwrap_or_default();
        if rest.is_empty() {
            return Ok(None);
        }
        let (line, advance) = match rest.iter().position(|&b| b == b'\n') {
            Some(i) => (rest.get(..i).unwrap_or_default(), i + 1),
            None => (rest, rest.len()),
        };
        self.pos += advance;
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        std::str::from_utf8(line).map(Some).map_err(|_| Error::NotUtf8)
    }

    /// Reads the next line containing non-whitespace characters, or `None` at EOF.
    pub(super) fn next_nonempty_line(&mut self) -> Result<Option<&'a str>, Error> {
        while let Some(line) = self.next_line()? {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                return Ok(Some(trimmed));
            }
        }
        Ok(None)
    }

    /// Peeks the next whitespace-delimited UTF-8 token without advancing the cursor.
    pub(super) fn peek_token(&self) -> Option<&'a str> {
        let mut copy = Self { bytes: self.bytes, pos: self.pos };
        copy.next_token("").ok()
    }

    /// Reads the next whitespace-delimited UTF-8 token.
    pub(super) fn next_token(&mut self, array: &str) -> Result<&'a str, Error> {
        let rest = self.bytes.get(self.pos..).unwrap_or_default();
        let skip = rest.iter().take_while(|b| b.is_ascii_whitespace()).count();
        self.pos += skip;
        let rest = self.bytes.get(self.pos..).unwrap_or_default();
        if rest.is_empty() {
            return Err(Error::Values { array: array.into(), reason: "ends too soon" });
        }
        let len = rest.iter().take_while(|b| !b.is_ascii_whitespace()).count();
        let tok = rest.get(..len).unwrap_or_default();
        self.pos += len;
        std::str::from_utf8(tok).map_err(|_| Error::NotUtf8)
    }

    /// Consumes exactly `n` raw bytes for big-endian binary decoding.
    pub(super) fn take_bytes(&mut self, n: usize, array: &str) -> Result<&'a [u8], Error> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or_else(|| Error::Values { array: array.into(), reason: "ends too soon" })?;
        let slice = self
            .bytes
            .get(self.pos..end)
            .ok_or_else(|| Error::Values { array: array.into(), reason: "ends too soon" })?;
        self.pos = end;
        Ok(slice)
    }

    /// Skips a trailing `\r\n` or `\n` that VTK writes after a binary block.
    pub(super) fn skip_optional_newline(&mut self) {
        if self.bytes.get(self.pos) == Some(&b'\r') {
            self.pos += 1;
        }
        if self.bytes.get(self.pos) == Some(&b'\n') {
            self.pos += 1;
        }
    }
}

/// Parses `count` ASCII values into a `Vec<T>`.
fn parse_ascii<T: FromStr>(
    cur: &mut Cursor<'_>,
    count: usize,
    array: &str,
) -> Result<Vec<T>, Error> {
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let tok = cur.next_token(array)?;
        let val = tok.parse::<T>().map_err(|_| Error::Values {
            array: array.into(),
            reason: "holds a value that is not a number",
        })?;
        out.push(val);
    }
    Ok(out)
}

/// Decodes `count` big-endian binary values of `N` bytes each.
fn parse_binary<T, const N: usize>(
    cur: &mut Cursor<'_>,
    count: usize,
    array: &str,
    from_be: fn([u8; N]) -> T,
) -> Result<Vec<T>, Error> {
    let byte_len = count
        .checked_mul(N)
        .ok_or_else(|| Error::Values { array: array.into(), reason: "ends too soon" })?;
    let raw = cur.take_bytes(byte_len, array)?;
    cur.skip_optional_newline();
    let (chunks, _) = raw.as_chunks::<N>();
    Ok(chunks.iter().map(|&c| from_be(c)).collect())
}

macro_rules! decode_typed {
    ($cur:expr, $fmt:expr, $count:expr, $name:expr, $budget:expr, $ty:ty, $n:expr) => {{
        $budget.charge_values($count, $n)?;
        match $fmt {
            Format::Ascii => parse_ascii::<$ty>($cur, $count, $name)?,
            Format::Binary => parse_binary::<$ty, $n>($cur, $count, $name, <$ty>::from_be_bytes)?,
        }
    }};
}

/// Reads `count` scalar elements of VTK legacy type `ty` into a [`DataArray`].
pub(super) fn read_array(
    cur: &mut Cursor<'_>,
    fmt: Format,
    ty: &str,
    count: usize,
    name: &str,
    budget: &mut Budget,
) -> Result<DataArray, Error> {
    Ok(match ty {
        "float" => DataArray::F32(Arc::from(decode_typed!(cur, fmt, count, name, budget, f32, 4))),
        "double" => DataArray::F64(Arc::from(decode_typed!(cur, fmt, count, name, budget, f64, 8))),
        "char" | "signed_char" => {
            DataArray::I8(Arc::from(decode_typed!(cur, fmt, count, name, budget, i8, 1)))
        }
        "unsigned_char" => {
            DataArray::U8(Arc::from(decode_typed!(cur, fmt, count, name, budget, u8, 1)))
        }
        "short" => DataArray::I16(Arc::from(decode_typed!(cur, fmt, count, name, budget, i16, 2))),
        "unsigned_short" => {
            DataArray::U16(Arc::from(decode_typed!(cur, fmt, count, name, budget, u16, 2)))
        }
        "int" => DataArray::I32(Arc::from(decode_typed!(cur, fmt, count, name, budget, i32, 4))),
        "unsigned_int" => {
            DataArray::U32(Arc::from(decode_typed!(cur, fmt, count, name, budget, u32, 4)))
        }
        "long" | "vtktypeint64" => {
            DataArray::I64(Arc::from(decode_typed!(cur, fmt, count, name, budget, i64, 8)))
        }
        "unsigned_long" | "vtktypeuint64" => {
            DataArray::U64(Arc::from(decode_typed!(cur, fmt, count, name, budget, u64, 8)))
        }
        other => return Err(Error::Unsupported { what: "type", value: other.into() }),
    })
}

/// Reads `count` integer values (indices or cell types) widened to `i64`.
pub(super) fn read_i64_values(
    cur: &mut Cursor<'_>,
    fmt: Format,
    ty: &str,
    count: usize,
    name: &str,
    budget: &mut Budget,
) -> Result<Vec<i64>, Error> {
    let values = read_array(cur, fmt, ty, count, name, budget)?;
    budget.charge_values(count, 8)?;
    let bad = || Error::Values { array: name.into(), reason: "holds a value out of i64 range" };
    match values {
        DataArray::I32(v) => Ok(v.iter().map(|&x| i64::from(x)).collect()),
        DataArray::I64(v) => Ok(v.to_vec()),
        DataArray::U32(v) => Ok(v.iter().map(|&x| i64::from(x)).collect()),
        DataArray::U64(v) => v.iter().map(|&x| i64::try_from(x).map_err(|_| bad())).collect(),
        DataArray::I16(v) => Ok(v.iter().map(|&x| i64::from(x)).collect()),
        DataArray::U16(v) => Ok(v.iter().map(|&x| i64::from(x)).collect()),
        DataArray::I8(v) => Ok(v.iter().map(|&x| i64::from(x)).collect()),
        DataArray::U8(v) => Ok(v.iter().map(|&x| i64::from(x)).collect()),
        DataArray::F32(_) | DataArray::F64(_) => {
            Err(Error::Unsupported { what: "type", value: ty.into() })
        }
    }
}

/// Reads a legacy cell array in either 5.1 (`OFFSETS`/`CONNECTIVITY`) or pre-5.1
/// (`[k, p0, ...]`) layout.
pub(super) fn read_cell_array(
    cur: &mut Cursor<'_>,
    fmt: Format,
    a: usize,
    b: usize,
    name: &str,
    budget: &mut Budget,
) -> Result<CellArray, Error> {
    if cur.peek_token() == Some("OFFSETS") {
        let off_line = cur.next_nonempty_line()?.ok_or(Error::Missing("OFFSETS"))?;
        let mut op = off_line.split_whitespace();
        let _kw = op.next();
        let off_ty = op.next().ok_or(Error::Missing("OFFSETS"))?;
        let offsets = read_i64_values(cur, fmt, off_ty, a, "offsets", budget)?;
        let conn_line = cur.next_nonempty_line()?.ok_or(Error::Missing("CONNECTIVITY"))?;
        let mut cp = conn_line.split_whitespace();
        let conn_kw = cp.next().ok_or(Error::Missing("CONNECTIVITY"))?;
        if conn_kw != "CONNECTIVITY" {
            return Err(Error::Unsupported { what: "keyword", value: conn_kw.into() });
        }
        let conn_ty = cp.next().ok_or(Error::Missing("CONNECTIVITY"))?;
        let conn = read_i64_values(cur, fmt, conn_ty, b, "connectivity", budget)?;
        return Ok(CellArray::new(Arc::from(offsets), Arc::from(conn))?);
    }
    let raw = read_i64_values(cur, fmt, "int", b, name, budget)?;
    let mut offsets = Vec::with_capacity(a.saturating_add(1));
    let mut conn = Vec::with_capacity(b.saturating_sub(a));
    offsets.push(0_i64);
    let mut iter = raw.into_iter();
    for _ in 0..a {
        let count_i64 = iter
            .next()
            .ok_or_else(|| Error::Values { array: name.into(), reason: "ends too soon" })?;
        let count = usize::try_from(count_i64).map_err(|_| Error::Values {
            array: name.into(),
            reason: "has a negative cell point count",
        })?;
        for _ in 0..count {
            let pid = iter
                .next()
                .ok_or_else(|| Error::Values { array: name.into(), reason: "ends too soon" })?;
            conn.push(pid);
        }
        let off = i64::try_from(conn.len())
            .map_err(|_| Error::Values { array: name.into(), reason: "overflows i64 offset" })?;
        offsets.push(off);
    }
    if iter.next().is_some() {
        return Err(Error::Values { array: name.into(), reason: "has trailing cell values" });
    }
    Ok(CellArray::new(Arc::from(offsets), Arc::from(conn))?)
}
