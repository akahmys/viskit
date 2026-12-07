//! Reading VTK's legacy `.vtk` format (versions 2.0 to 5.1, ASCII and big-endian BINARY)
//! into a [`DataObject`] (docs/formats.md §10, ADR-0041).
//!
//! Parses untrusted bytes, so never indexes or slices (CODING.md Rule 3).

use std::io::Read;
use std::str::FromStr;
use std::sync::Arc;

use viskit_core::{
    Array, Attribute, Attributes, CellArray, CellType, DataObject, ImageData, Points, PolyData,
    UnstructuredGrid,
};

use super::legacy_values::{Cursor, Format, read_array, read_cell_array, read_i64_values};
use super::{Budget, ReadOptions};
use crate::Error;

/// Reads VTK's legacy `.vtk` format (versions 2.0 to 5.1, `ASCII` and big-endian
/// `BINARY`) into a [`DataObject`] (`ImageData`, `PolyData` or `UnstructuredGrid`),
/// making at most `options`' limit of bytes from it (docs/formats.md §10, ADR-0041).
///
/// # Errors
///
/// [`Error::Limit`] if the read would pass `options`' limit; [`Error::NotUtf8`] for
/// non-UTF-8 text headers; [`Error::Unsupported`] for an unsupported version, encoding,
/// dataset kind, element type, keyword or custom `LOOKUP_TABLE`; [`Error::Missing`],
/// [`Error::Invalid`] and [`Error::Values`] for truncated or malformed syntax/values;
/// [`Error::Dataset`] if the dataset constructor refuses what was read; and [`Error::Io`]
/// if reading fails.
pub fn read_vtk(input: impl Read, options: &ReadOptions) -> Result<DataObject, Error> {
    let mut budget = Budget::new(options);
    let raw = read_bytes(input, &mut budget)?;
    let mut cur = Cursor::new(&raw);
    let (fmt, kind) = read_header(&mut cur)?;
    let mut field_data = Attributes::new();
    while cur.peek_token() == Some("FIELD") {
        let line = cur.next_nonempty_line()?.ok_or(Error::Missing("FIELD"))?;
        read_field(&mut cur, fmt, line, None, &mut field_data, &mut budget)?;
    }
    match kind {
        DatasetKind::StructuredPoints => {
            read_structured_points(&mut cur, fmt, field_data, &mut budget)
        }
        DatasetKind::PolyData => read_polydata(&mut cur, fmt, field_data, &mut budget),
        DatasetKind::UnstructuredGrid => {
            read_unstructured_grid(&mut cur, fmt, field_data, &mut budget)
        }
    }
}

#[derive(Clone, Copy)]
enum DatasetKind {
    StructuredPoints,
    PolyData,
    UnstructuredGrid,
}

fn read_bytes(input: impl Read, budget: &mut Budget) -> Result<Vec<u8>, Error> {
    let left = budget.left();
    let mut bytes = Vec::new();
    input.take(left.saturating_add(1)).read_to_end(&mut bytes)?;
    let len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    budget.charge(len)?;
    Ok(bytes)
}

fn read_header(cur: &mut Cursor<'_>) -> Result<(Format, DatasetKind), Error> {
    let first = cur.next_line()?.ok_or(Error::Missing("VTK header"))?;
    let ver = first
        .trim()
        .strip_prefix("# vtk DataFile Version ")
        .ok_or_else(|| Error::Unsupported { what: "header", value: first.trim().into() })?;
    check_version(ver.trim())?;
    let _title = cur.next_line()?.ok_or(Error::Missing("title"))?;
    let fmt_line = cur.next_nonempty_line()?.ok_or(Error::Missing("format"))?;
    let fmt = match fmt_line {
        "ASCII" => Format::Ascii,
        "BINARY" => Format::Binary,
        other => return Err(Error::Unsupported { what: "format", value: other.into() }),
    };
    let ds_line = cur.next_nonempty_line()?.ok_or(Error::Missing("DATASET"))?;
    let mut parts = ds_line.split_whitespace();
    if parts.next() != Some("DATASET") {
        return Err(Error::Missing("DATASET"));
    }
    let kind = match parts.next() {
        Some("STRUCTURED_POINTS") => DatasetKind::StructuredPoints,
        Some("POLYDATA") => DatasetKind::PolyData,
        Some("UNSTRUCTURED_GRID") => DatasetKind::UnstructuredGrid,
        Some(other) => return Err(Error::Unsupported { what: "DATASET", value: other.into() }),
        None => return Err(Error::Missing("DATASET")),
    };
    Ok((fmt, kind))
}

fn check_version(ver: &str) -> Result<(), Error> {
    let bad = || Error::Unsupported { what: "version", value: ver.into() };
    let (maj, min) = ver.split_once('.').ok_or_else(bad)?;
    let major: u32 = maj.parse().map_err(|_| bad())?;
    let minor: u32 = min.parse().map_err(|_| bad())?;
    if (2..=4).contains(&major) || (major == 5 && minor <= 1) { Ok(()) } else { Err(bad()) }
}

fn parse_num<T: FromStr>(tok: Option<&str>, what: &'static str) -> Result<T, Error> {
    let s = tok.ok_or(Error::Missing(what))?;
    s.parse::<T>().map_err(|_| Error::Invalid { what, value: s.into() })
}

fn parse_triple<T: FromStr>(
    parts: &mut std::str::SplitWhitespace<'_>,
    what: &'static str,
) -> Result<[T; 3], Error> {
    Ok([
        parse_num(parts.next(), what)?,
        parse_num(parts.next(), what)?,
        parse_num(parts.next(), what)?,
    ])
}

fn read_structured_points(
    cur: &mut Cursor<'_>,
    fmt: Format,
    mut field_data: Attributes,
    budget: &mut Budget,
) -> Result<DataObject, Error> {
    let (mut dims, mut origin, mut spacing) = (None, [0.0; 3], [1.0; 3]);
    while let Some(tok) = cur.peek_token() {
        if matches!(tok, "POINT_DATA" | "CELL_DATA") {
            break;
        }
        let line = cur.next_nonempty_line()?.ok_or(Error::Missing("DIMENSIONS"))?;
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("DIMENSIONS") => dims = Some(parse_triple(&mut parts, "DIMENSIONS")?),
            Some("ORIGIN") => origin = parse_triple(&mut parts, "ORIGIN")?,
            Some("SPACING" | "ASPECT_RATIO") => spacing = parse_triple(&mut parts, "SPACING")?,
            Some("FIELD") => read_field(cur, fmt, line, None, &mut field_data, budget)?,
            Some(other) => return Err(Error::Unsupported { what: "keyword", value: other.into() }),
            None => {}
        }
    }
    let img = ImageData::new(dims.ok_or(Error::Missing("DIMENSIONS"))?, origin, spacing)?;
    let (pt, cell, fd) =
        read_attributes(cur, fmt, img.n_points(), img.n_cells(), field_data, budget)?;
    Ok(img.with_point_data(pt)?.with_cell_data(cell)?.with_field_data(fd).into())
}

fn read_points_section(
    cur: &mut Cursor<'_>,
    fmt: Format,
    line: &str,
    budget: &mut Budget,
) -> Result<Points, Error> {
    let mut parts = line.split_whitespace();
    let _kw = parts.next();
    let n: usize = parse_num(parts.next(), "POINTS")?;
    let ty = parts.next().ok_or(Error::Missing("POINTS"))?;
    let count = n
        .checked_mul(3)
        .ok_or_else(|| Error::Values { array: "POINTS".into(), reason: "overflows point count" })?;
    let data = read_array(cur, fmt, ty, count, "POINTS", budget)?;
    Ok(Points::new(data)?)
}

fn read_polydata(
    cur: &mut Cursor<'_>,
    fmt: Format,
    mut field_data: Attributes,
    budget: &mut Budget,
) -> Result<DataObject, Error> {
    let mut points = None;
    let (mut verts, mut lines, mut polys, mut strips) = (None, None, None, None);
    while let Some(tok) = cur.peek_token() {
        if matches!(tok, "POINT_DATA" | "CELL_DATA") {
            break;
        }
        let line = cur.next_nonempty_line()?.ok_or(Error::Missing("POINTS"))?;
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("POINTS") => points = Some(read_points_section(cur, fmt, line, budget)?),
            Some("VERTICES") => {
                verts = Some(read_cells_line(cur, fmt, &mut parts, "VERTICES", budget)?)
            }
            Some("LINES") => lines = Some(read_cells_line(cur, fmt, &mut parts, "LINES", budget)?),
            Some("POLYGONS") => {
                polys = Some(read_cells_line(cur, fmt, &mut parts, "POLYGONS", budget)?)
            }
            Some("TRIANGLE_STRIPS") => {
                strips = Some(read_cells_line(cur, fmt, &mut parts, "TRIANGLE_STRIPS", budget)?)
            }
            Some("FIELD") => read_field(cur, fmt, line, None, &mut field_data, budget)?,
            Some(other) => return Err(Error::Unsupported { what: "keyword", value: other.into() }),
            None => {}
        }
    }
    let pd = PolyData::new(
        points.ok_or(Error::Missing("POINTS"))?,
        verts.unwrap_or_else(CellArray::empty),
        lines.unwrap_or_else(CellArray::empty),
        polys.unwrap_or_else(CellArray::empty),
        strips.unwrap_or_else(CellArray::empty),
    )?;
    let (pt, cell, fd) =
        read_attributes(cur, fmt, pd.n_points(), pd.n_cells(), field_data, budget)?;
    Ok(pd.with_point_data(pt)?.with_cell_data(cell)?.with_field_data(fd).into())
}

fn read_unstructured_grid(
    cur: &mut Cursor<'_>,
    fmt: Format,
    mut field_data: Attributes,
    budget: &mut Budget,
) -> Result<DataObject, Error> {
    let (mut points, mut cells, mut types) = (None, None, None);
    while let Some(tok) = cur.peek_token() {
        if matches!(tok, "POINT_DATA" | "CELL_DATA") {
            break;
        }
        let line = cur.next_nonempty_line()?.ok_or(Error::Missing("POINTS"))?;
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("POINTS") => points = Some(read_points_section(cur, fmt, line, budget)?),
            Some("CELLS") => cells = Some(read_cells_line(cur, fmt, &mut parts, "CELLS", budget)?),
            Some("CELL_TYPES") => {
                let n: usize = parse_num(parts.next(), "CELL_TYPES")?;
                let raw = read_i64_values(cur, fmt, "int", n, "CELL_TYPES", budget)?;
                let converted: Result<Vec<CellType>, Error> = raw
                    .into_iter()
                    .map(|v| {
                        let byte = u8::try_from(v).map_err(|_| Error::Values {
                            array: "CELL_TYPES".into(),
                            reason: "holds a cell type outside u8",
                        })?;
                        Ok(CellType::try_from(byte)?)
                    })
                    .collect();
                types = Some(Arc::from(converted?));
            }
            Some("FIELD") => read_field(cur, fmt, line, None, &mut field_data, budget)?,
            Some(other) => return Err(Error::Unsupported { what: "keyword", value: other.into() }),
            None => {}
        }
    }
    let ug = UnstructuredGrid::new(
        points.ok_or(Error::Missing("POINTS"))?,
        cells.unwrap_or_else(CellArray::empty),
        types.unwrap_or_else(|| Arc::from([])),
    )?;
    let (pt, cell, fd) =
        read_attributes(cur, fmt, ug.n_points(), ug.n_cells(), field_data, budget)?;
    Ok(ug.with_point_data(pt)?.with_cell_data(cell)?.with_field_data(fd).into())
}

fn read_cells_line(
    cur: &mut Cursor<'_>,
    fmt: Format,
    parts: &mut std::str::SplitWhitespace<'_>,
    what: &'static str,
    budget: &mut Budget,
) -> Result<CellArray, Error> {
    let a: usize = parse_num(parts.next(), what)?;
    let b: usize = parse_num(parts.next(), what)?;
    read_cell_array(cur, fmt, a, b, what, budget)
}

fn read_attributes(
    cur: &mut Cursor<'_>,
    fmt: Format,
    n_points: usize,
    n_cells: usize,
    mut field_data: Attributes,
    budget: &mut Budget,
) -> Result<(Attributes, Attributes, Attributes), Error> {
    let (mut point_data, mut cell_data) = (Attributes::new(), Attributes::new());
    while let Some(line) = cur.next_nonempty_line()? {
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("POINT_DATA") => {
                let n: usize = parse_num(parts.next(), "POINT_DATA")?;
                if n != n_points {
                    return Err(Error::Invalid { what: "POINT_DATA", value: n.to_string() });
                }
                read_attribute_group(cur, fmt, n, &mut point_data, budget)?;
            }
            Some("CELL_DATA") => {
                let n: usize = parse_num(parts.next(), "CELL_DATA")?;
                if n != n_cells {
                    return Err(Error::Invalid { what: "CELL_DATA", value: n.to_string() });
                }
                read_attribute_group(cur, fmt, n, &mut cell_data, budget)?;
            }
            Some("FIELD") => read_field(cur, fmt, line, None, &mut field_data, budget)?,
            Some(other) => return Err(Error::Unsupported { what: "keyword", value: other.into() }),
            None => {}
        }
    }
    Ok((point_data, cell_data, field_data))
}

fn read_attribute_group(
    cur: &mut Cursor<'_>,
    fmt: Format,
    tuples: usize,
    attrs: &mut Attributes,
    budget: &mut Budget,
) -> Result<(), Error> {
    while let Some(tok) = cur.peek_token() {
        if matches!(tok, "POINT_DATA" | "CELL_DATA") {
            break;
        }
        let line = cur.next_nonempty_line()?.ok_or(Error::Missing("attribute"))?;
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("SCALARS") => read_scalars(cur, fmt, &mut parts, tuples, attrs, budget)?,
            Some("VECTORS") => {
                read_role(cur, fmt, &mut parts, 3, Attribute::Vectors, tuples, attrs, budget)?
            }
            Some("NORMALS") => {
                read_role(cur, fmt, &mut parts, 3, Attribute::Normals, tuples, attrs, budget)?
            }
            Some("TENSORS") => {
                read_role(cur, fmt, &mut parts, 9, Attribute::Tensors, tuples, attrs, budget)?
            }
            Some("TEXTURE_COORDINATES") => {
                let name = parts.next().ok_or(Error::Missing("TEXTURE_COORDINATES"))?;
                let dim: usize = parse_num(parts.next(), "TEXTURE_COORDINATES")?;
                let ty = parts.next().ok_or(Error::Missing("TEXTURE_COORDINATES"))?;
                push_role(cur, fmt, name, dim, ty, Attribute::TCoords, tuples, attrs, budget)?;
            }
            Some("FIELD") => read_field(cur, fmt, line, Some(tuples), attrs, budget)?,
            Some(other) => return Err(Error::Unsupported { what: "keyword", value: other.into() }),
            None => {}
        }
    }
    Ok(())
}

fn read_scalars(
    cur: &mut Cursor<'_>,
    fmt: Format,
    parts: &mut std::str::SplitWhitespace<'_>,
    tuples: usize,
    attrs: &mut Attributes,
    budget: &mut Budget,
) -> Result<(), Error> {
    let name = parts.next().ok_or(Error::Missing("SCALARS"))?;
    let ty = parts.next().ok_or(Error::Missing("SCALARS"))?;
    let comp: usize = match parts.next() {
        Some(s) => s.parse().map_err(|_| Error::Invalid { what: "SCALARS", value: s.into() })?,
        None => 1,
    };
    if cur.peek_token() == Some("LOOKUP_TABLE") {
        let lut = cur.next_nonempty_line()?.ok_or(Error::Missing("LOOKUP_TABLE"))?;
        let mut lp = lut.split_whitespace();
        let _kw = lp.next();
        match lp.next() {
            Some("default") => {}
            Some(other) => {
                return Err(Error::Unsupported { what: "LOOKUP_TABLE", value: other.into() });
            }
            None => return Err(Error::Missing("LOOKUP_TABLE")),
        }
    }
    push_role(cur, fmt, name, comp, ty, Attribute::Scalars, tuples, attrs, budget)
}

#[expect(
    clippy::too_many_arguments,
    reason = "cursor, format, header parts, component count, role, expected tuples, target attributes and budget"
)]
fn read_role(
    cur: &mut Cursor<'_>,
    fmt: Format,
    parts: &mut std::str::SplitWhitespace<'_>,
    comp: usize,
    role: Attribute,
    tuples: usize,
    attrs: &mut Attributes,
    budget: &mut Budget,
) -> Result<(), Error> {
    let name = parts.next().ok_or(Error::Missing("attribute"))?;
    let ty = parts.next().ok_or(Error::Missing("attribute"))?;
    push_role(cur, fmt, name, comp, ty, role, tuples, attrs, budget)
}

#[expect(
    clippy::too_many_arguments,
    reason = "cursor, format, array metadata, role, expected tuple count, target attributes and budget"
)]
fn push_role(
    cur: &mut Cursor<'_>,
    fmt: Format,
    name: &str,
    comp: usize,
    ty: &str,
    role: Attribute,
    tuples: usize,
    attrs: &mut Attributes,
    budget: &mut Budget,
) -> Result<(), Error> {
    let count = tuples
        .checked_mul(comp)
        .ok_or_else(|| Error::Values { array: name.into(), reason: "overflows array count" })?;
    let data = read_array(cur, fmt, ty, count, name, budget)?;
    let idx = attrs.push(Array::new(name, comp, data)?);
    if attrs.active(role).is_none() {
        attrs.set_active(role, idx)?;
    }
    Ok(())
}

fn read_field(
    cur: &mut Cursor<'_>,
    fmt: Format,
    line: &str,
    expected_tuples: Option<usize>,
    attrs: &mut Attributes,
    budget: &mut Budget,
) -> Result<(), Error> {
    let mut parts = line.split_whitespace();
    let _kw = parts.next();
    let _name = parts.next().ok_or(Error::Missing("FIELD"))?;
    let n_arrays: usize = parse_num(parts.next(), "FIELD")?;
    for _ in 0..n_arrays {
        let header = cur.next_nonempty_line()?.ok_or(Error::Missing("FIELD array"))?;
        let mut hp = header.split_whitespace();
        let name = hp.next().ok_or(Error::Missing("FIELD array"))?;
        let comp: usize = parse_num(hp.next(), "FIELD array")?;
        let tuples: usize = parse_num(hp.next(), "FIELD array")?;
        let ty = hp.next().ok_or(Error::Missing("FIELD array"))?;
        if let Some(want) = expected_tuples
            && tuples != want
        {
            return Err(Error::Invalid { what: "FIELD", value: tuples.to_string() });
        }
        let count = tuples
            .checked_mul(comp)
            .ok_or_else(|| Error::Values { array: name.into(), reason: "overflows array count" })?;
        let data = read_array(cur, fmt, ty, count, name, budget)?;
        attrs.push(Array::new(name, comp, data)?);
    }
    Ok(())
}
