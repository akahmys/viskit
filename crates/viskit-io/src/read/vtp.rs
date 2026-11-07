//! Reading VTK's XML `.vtp` into a [`PolyData`] (docs/formats.md §7).

use std::io::Read;

use roxmltree::Node;
use viskit_core::{CellArray, PolyData};

use super::vtu::{cell_arrays, points};
use super::{Budget, File, ReadOptions, array, tree};
use crate::Error;

/// The cell elements of polygonal data, with the `Piece` attribute counting each.
const KINDS: [(&str, &str); 4] = [
    ("Verts", "NumberOfVerts"),
    ("Lines", "NumberOfLines"),
    ("Polys", "NumberOfPolys"),
    ("Strips", "NumberOfStrips"),
];

/// Reads VTK's XML polygonal data (`.vtp`) from `input`, in any encoding, header width,
/// byte order and compression docs/formats.md §7 lists, making at most `options`' limit of
/// bytes from it.
///
/// # Errors
///
/// [`Error::Limit`] if the read would pass the limit; [`Error::Unsupported`] for what
/// docs/formats.md §7 does not read; [`Error::Missing`], [`Error::Invalid`] and
/// [`Error::Values`] for a file that does not hold what it must; [`Error::NotUtf8`] and
/// [`Error::Xml`] for one that is not XML; [`Error::Dataset`] if the data's constructor
/// refuses what was read; and [`Error::Io`] if reading fails.
pub fn read_vtp(input: impl Read, options: &ReadOptions) -> Result<PolyData, Error> {
    super::read(input, options, "PolyData", poly)
}

/// The dataset of a `.vtp` file's dataset element.
pub(crate) fn poly(
    file: &File<'_>,
    element: Node<'_, '_>,
    budget: &mut Budget,
) -> Result<PolyData, Error> {
    tree::only_attributes(element, &[])?;
    tree::only_children(element, &["FieldData", "Piece"])?;
    let piece = tree::one(element, "Piece")?.ok_or(Error::Missing("Piece"))?;
    let counts = KINDS.map(|(_, count)| count);
    let allowed: Vec<&str> = std::iter::once("NumberOfPoints").chain(counts).collect();
    tree::only_attributes(piece, &allowed)?;
    let mut children = vec!["PointData", "CellData", "Points"];
    children.extend(KINDS.map(|(kind, _)| kind));
    tree::only_children(piece, &children)?;
    let n_points: usize = tree::number_or(piece, "NumberOfPoints", None)?;
    let points = points(file, tree::one(piece, "Points")?, n_points, budget)?;
    let [verts, lines, polys, strips] = KINDS;
    let mut read = |(kind, count)| cells(file, piece, kind, count, budget);
    let (verts, lines, polys, strips) = (read(verts)?, read(lines)?, read(polys)?, read(strips)?);
    let data = PolyData::new(points, verts, lines, polys, strips)?;
    let field = array::field(file, tree::one(element, "FieldData")?, budget)?;
    let point = array::attributes(file, tree::one(piece, "PointData")?, n_points, budget)?;
    let cell = array::attributes(file, tree::one(piece, "CellData")?, data.n_cells(), budget)?;
    Ok(data.with_point_data(point)?.with_cell_data(cell)?.with_field_data(field))
}

/// The cells of the element `kind` of `piece`, as many as its attribute `count` says, 0
/// when absent; none if the element is absent and they are 0.
fn cells(
    file: &File<'_>,
    piece: Node<'_, '_>,
    kind: &'static str,
    count: &'static str,
    budget: &mut Budget,
) -> Result<CellArray, Error> {
    let n: usize = tree::number_or(piece, count, Some(0))?;
    match tree::one(piece, kind)? {
        Some(element) => Ok(cell_arrays(file, element, &["connectivity", "offsets"], n, budget)?.0),
        None if n == 0 => Ok(CellArray::empty()),
        None => Err(Error::Missing(kind)),
    }
}
