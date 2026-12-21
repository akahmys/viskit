//! Reading VTK's XML `.vtu` into an [`UnstructuredGrid`] (docs/formats.md §7).

use std::io::Read;
use std::sync::Arc;

use roxmltree::Node;
use viskit_core::{CellArray, CellType, DataArray, Points, UnstructuredGrid};

use super::{Budget, File, ReadOptions, array, tree};
use crate::Error;

/// Reads VTK's XML unstructured grid (`.vtu`) from `input`, in any encoding, header width,
/// byte order and compression docs/formats.md §7 lists, making at most `options`' limit of
/// bytes from it.
///
/// # Errors
///
/// [`Error::Limit`] if the read would pass the limit; [`Error::Unsupported`] for what
/// docs/formats.md §7 does not read; [`Error::Missing`], [`Error::Invalid`] and
/// [`Error::Values`] for a file that does not hold what it must; [`Error::NotUtf8`] and
/// [`Error::Xml`] for one that is not XML; [`Error::Dataset`] if the grid's constructor
/// refuses what was read, a cell type VTK does not number 1 to 14 among it; and
/// [`Error::Io`] if reading fails.
pub fn read_vtu(input: impl Read, options: &ReadOptions) -> Result<UnstructuredGrid, Error> {
    super::read(input, options, "UnstructuredGrid", grid)
}

/// The dataset of a `.vtu` file's dataset element.
pub(crate) fn grid(
    file: &File<'_>,
    element: Node<'_, '_>,
    budget: &mut Budget,
) -> Result<UnstructuredGrid, Error> {
    tree::only_attributes(element, &[])?;
    tree::only_children(element, &["FieldData", "Piece"])?;
    let piece = tree::one(element, "Piece")?.ok_or(Error::Missing("Piece"))?;
    tree::only_attributes(piece, &["NumberOfPoints", "NumberOfCells"])?;
    tree::only_children(piece, &["PointData", "CellData", "Points", "Cells"])?;
    let n_points: usize = tree::number_or(piece, "NumberOfPoints", None)?;
    let n_cells: usize = tree::number_or(piece, "NumberOfCells", None)?;
    let points = points(file, tree::one(piece, "Points")?, n_points, budget)?;
    let cells = tree::one(piece, "Cells")?;
    let names = ["connectivity", "offsets", "types"];
    let (cells, types) = match cells {
        Some(cells) => {
            let (cells, types) = cell_arrays(file, cells, &names, n_cells, budget)?;
            (cells, types.ok_or(Error::Missing("types"))?)
        }
        None if n_cells == 0 => (CellArray::empty(), Arc::from([])),
        None => return Err(Error::Missing("Cells")),
    };
    let field = array::field(file, tree::one(element, "FieldData")?, budget)?;
    let point = array::attributes(file, tree::one(piece, "PointData")?, n_points, budget)?;
    let cell = array::attributes(file, tree::one(piece, "CellData")?, n_cells, budget)?;
    let grid = UnstructuredGrid::new(points, cells, types)?;
    Ok(grid.with_point_data(point)?.with_cell_data(cell)?.with_field_data(field))
}

/// The points of a `Points` element, `n` of them; none if it is absent and `n` is 0.
pub(crate) fn points(
    file: &File<'_>,
    element: Option<Node<'_, '_>>,
    n: usize,
    budget: &mut Budget,
) -> Result<Points, Error> {
    let Some(element) = element else {
        return match n {
            0 => Ok(Points::new(DataArray::F32(Arc::from([])))?),
            _ => Err(Error::Missing("Points")),
        };
    };
    tree::only_attributes(element, &[])?;
    tree::only_children(element, &["DataArray"])?;
    let node = tree::one(element, "DataArray")?.ok_or(Error::Missing("the points' DataArray"))?;
    let array = array::array(file, node, Some(n), budget)?;
    if array.components() != 3 {
        let value = array.components().to_string();
        return Err(Error::Invalid { what: "NumberOfComponents", value });
    }
    Ok(Points::new(array.data().clone())?)
}

/// The cells of a cell element, and their types where it has them.
pub(crate) type Cells = (CellArray, Option<Arc<[CellType]>>);

/// A cell element's `connectivity` and `offsets`, read as `n` cells, and its `types` if
/// `names` lists them: the arrays are found by their names, in any order, and the
/// connectivity holds as many values as the last offset says.
pub(crate) fn cell_arrays(
    file: &File<'_>,
    element: Node<'_, '_>,
    names: &[&str],
    n: usize,
    budget: &mut Budget,
) -> Result<Cells, Error> {
    tree::only_attributes(element, &[])?;
    tree::only_children(element, &["DataArray"])?;
    let mut found: [Option<Node<'_, '_>>; 3] = [None, None, None];
    for node in element.children().filter(Node::is_element) {
        let name = node.attribute("Name").unwrap_or_default();
        let slot = names.iter().position(|n| *n == name).and_then(|k| found.get_mut(k));
        let slot =
            slot.ok_or_else(|| Error::Unsupported { what: "cell array", value: name.into() })?;
        if slot.replace(node).is_some() {
            return Err(Error::Unsupported { what: "second cell array", value: name.into() });
        }
    }
    let [connectivity, offsets, types] = found;
    // Each holds one value a cell or an index, so of one component.
    let read = |node: Node<'_, '_>, tuples, budget: &mut Budget| -> Result<DataArray, Error> {
        let array = array::array(file, node, Some(tuples), budget)?;
        if array.components() != 1 {
            let value = array.components().to_string();
            return Err(Error::Invalid { what: "NumberOfComponents", value });
        }
        Ok(array.data().clone())
    };
    let offsets = read(offsets.ok_or(Error::Missing("offsets"))?, n, budget)?;
    let ends = indices(offsets, "offsets", budget)?;
    let last = ends.last().copied().unwrap_or(0);
    let length = usize::try_from(last)
        .map_err(|_| Error::Invalid { what: "offsets", value: last.to_string() })?;
    let connectivity = connectivity.ok_or(Error::Missing("connectivity"))?;
    let connectivity = read(connectivity, length, budget)?;
    let connectivity = indices(connectivity, "connectivity", budget)?;
    let types = types.map(|node| read(node, n, budget)).transpose()?;
    let types = types.map(|data| cell_types(data, budget)).transpose()?;
    budget.charge_values(ends.len().saturating_add(1), 8)?;
    let offsets: Arc<[i64]> = std::iter::once(0).chain(ends.iter().copied()).collect();
    Ok((CellArray::new(offsets, connectivity)?, types))
}

/// Connectivity or offsets, `Int32` or `Int64`, as `i64` (ADR-0004), `Int32` widened into
/// values counted in `budget` before they are made.
fn indices(data: DataArray, name: &'static str, budget: &mut Budget) -> Result<Arc<[i64]>, Error> {
    match data {
        DataArray::I64(values) => Ok(values),
        DataArray::I32(values) => {
            budget.charge_values(values.len(), size_of::<i64>())?;
            Ok(values.iter().map(|&v| i64::from(v)).collect())
        }
        other @ (DataArray::F32(_)
        | DataArray::F64(_)
        | DataArray::I8(_)
        | DataArray::I16(_)
        | DataArray::U8(_)
        | DataArray::U16(_)
        | DataArray::U32(_)
        | DataArray::U64(_)) => {
            Err(Error::Unsupported { what: name, value: other.element_type().to_string() })
        }
    }
}

/// Cell types, `UInt8`, each VTK's number of a linear cell (ADR-0006), counted in `budget`
/// before they are made.
fn cell_types(data: DataArray, budget: &mut Budget) -> Result<Arc<[CellType]>, Error> {
    match data {
        DataArray::U8(ids) => {
            budget.charge_values(ids.len(), size_of::<CellType>())?;
            Ok(ids.iter().map(|&id| CellType::try_from(id)).collect::<Result<_, _>>()?)
        }
        other @ (DataArray::F32(_)
        | DataArray::F64(_)
        | DataArray::I8(_)
        | DataArray::I16(_)
        | DataArray::I32(_)
        | DataArray::I64(_)
        | DataArray::U16(_)
        | DataArray::U32(_)
        | DataArray::U64(_)) => {
            Err(Error::Unsupported { what: "types", value: other.element_type().to_string() })
        }
    }
}
