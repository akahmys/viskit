//! Writing an unstructured grid as VTK's XML `.vtu`, appended raw (docs/formats.md §2).

use std::io::{BufWriter, Write};

use viskit_core::{Association, Attribute, Attributes, DataArray, UnstructuredGrid};

use crate::Error;
use crate::xml::{Block, escape};

/// The attributes naming active arrays, in the order they are written.
const ACTIVE: [(Attribute, &str); 5] = [
    (Attribute::Scalars, "Scalars"),
    (Attribute::Vectors, "Vectors"),
    (Attribute::Normals, "Normals"),
    (Attribute::TCoords, "TCoords"),
    (Attribute::Tensors, "Tensors"),
];

/// Writes `grid` to `out` as VTK's XML unstructured grid (`.vtu`): appended raw data,
/// `UInt64` headers, little-endian, uncompressed, as docs/formats.md §2 states. The same
/// grid gives the same bytes.
///
/// # Errors
///
/// [`Error::NameCharacter`] if an array's name holds a character XML 1.0 does not allow,
/// [`Error::ShadowedActive`] if an active array's name is also an earlier array's of the
/// same attributes, [`Error::TooLarge`] if an array's bytes overflow a `u64`, and
/// [`Error::Io`] if writing fails.
pub fn write_vtu(grid: &UnstructuredGrid, out: impl Write) -> Result<(), Error> {
    let mut file = File::default();
    file.line(0, "<VTKFile type=\"UnstructuredGrid\" version=\"1.0\" byte_order=\"LittleEndian\" header_type=\"UInt64\">");
    file.line(1, "<UnstructuredGrid>");
    if !grid.field_data().is_empty() {
        file.line(2, "<FieldData>");
        for array in grid.field_data().arrays() {
            file.array(3, array.name(), array.data(), array.components(), Some(array.tuples()))?;
        }
        file.line(2, "</FieldData>");
    }
    let piece = format!(
        "<Piece NumberOfPoints=\"{}\" NumberOfCells=\"{}\">",
        grid.n_points(),
        grid.n_cells()
    );
    file.line(2, &piece);
    file.attributes("PointData", grid.point_data(), Association::Point)?;
    file.attributes("CellData", grid.cell_data(), Association::Cell)?;
    file.line(3, "<Points>");
    file.array(4, "Points", grid.points().data(), 3, None)?;
    file.line(3, "</Points>");
    file.line(3, "<Cells>");
    let offsets = grid.cells().offsets().get(1..).unwrap_or_default();
    file.cells("connectivity", "Int64", Block::Int64(grid.cells().connectivity()))?;
    file.cells("offsets", "Int64", Block::Int64(offsets))?;
    file.cells("types", "UInt8", Block::Types(grid.types()))?;
    file.line(3, "</Cells>");
    file.line(2, "</Piece>");
    file.line(1, "</UnstructuredGrid>");
    file.line(1, "<AppendedData encoding=\"raw\">");
    file.write(out)
}

/// The XML of a file being made, and the blocks its arrays' offsets point to.
#[derive(Default)]
struct File<'a> {
    xml: String,
    blocks: Vec<Block<'a>>,
    offset: u64,
}

impl<'a> File<'a> {
    fn line(&mut self, depth: usize, text: &str) {
        for _ in 0..depth {
            self.xml.push_str("  ");
        }
        self.xml.push_str(text);
        self.xml.push('\n');
    }

    /// A `DataArray` element whose block is `block`, `attributes` written before `format`.
    fn element(&mut self, depth: usize, attributes: &str, block: Block<'a>) -> Result<(), Error> {
        let line =
            format!("<DataArray {attributes} format=\"appended\" offset=\"{}\" />", self.offset);
        self.line(depth, &line);
        let end = block.bytes()?.checked_add(8).and_then(|b| b.checked_add(self.offset));
        self.offset = end.ok_or(Error::TooLarge(block.len()))?;
        self.blocks.push(block);
        Ok(())
    }

    fn array(
        &mut self,
        depth: usize,
        name: &str,
        data: &'a DataArray,
        components: usize,
        tuples: Option<usize>,
    ) -> Result<(), Error> {
        let mut attributes = format!(
            "type=\"{}\" Name=\"{}\" NumberOfComponents=\"{components}\"",
            data.element_type().vtk_name(),
            escape(name)?,
        );
        if let Some(tuples) = tuples {
            attributes.push_str(&format!(" NumberOfTuples=\"{tuples}\""));
        }
        self.element(depth, &attributes, Block::Data(data))
    }

    fn cells(&mut self, name: &str, xml_type: &str, block: Block<'a>) -> Result<(), Error> {
        self.element(4, &format!("type=\"{xml_type}\" Name=\"{name}\""), block)
    }

    /// A `PointData` or `CellData` element: the active arrays named, then every array.
    fn attributes(
        &mut self,
        element: &str,
        attributes: &'a Attributes,
        association: Association,
    ) -> Result<(), Error> {
        let mut open = format!("<{element}");
        for (attribute, xml) in ACTIVE {
            if let Some(active) = attributes.active(attribute) {
                if !attributes.get(active.name()).is_some_and(|first| std::ptr::eq(first, active)) {
                    let name = active.name().to_owned();
                    return Err(Error::ShadowedActive { association, attribute, name });
                }
                open.push_str(&format!(" {xml}=\"{}\"", escape(active.name())?));
            }
        }
        open.push('>');
        self.line(3, &open);
        for array in attributes.arrays() {
            self.array(4, array.name(), array.data(), array.components(), None)?;
        }
        self.line(3, &format!("</{element}>"));
        Ok(())
    }

    /// Writes the XML, then `_` and every block, then the closing elements.
    fn write(self, out: impl Write) -> Result<(), Error> {
        let mut out = BufWriter::new(out);
        out.write_all(self.xml.as_bytes())?;
        out.write_all(b"   _")?;
        for block in self.blocks {
            block.write(&mut out)?;
        }
        out.write_all(b"\n  </AppendedData>\n</VTKFile>\n")?;
        out.into_inner().map_err(|e| Error::Io(e.into_error()))?.flush()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use viskit_core::{Array, CellArray, CellType, Points};

    use super::*;

    fn triangle() -> UnstructuredGrid {
        let points = Points::new(DataArray::F32(vec![0.0; 9].into())).expect("points");
        let cells = CellArray::new(Arc::from([0, 3]), Arc::from([0, 1, 2])).expect("cells");
        UnstructuredGrid::new(points, cells, Arc::from([CellType::Triangle])).expect("grid")
    }

    fn scalar(name: &str, n: usize) -> Array {
        Array::new(name, 1, DataArray::F64(vec![0.0; n].into())).expect("array")
    }

    #[test]
    fn offsets_count_each_block_and_its_header() -> Result<(), Error> {
        let mut out = Vec::new();
        write_vtu(&triangle(), &mut out)?;
        let text = String::from_utf8_lossy(&out);
        // Points: 8 + 36 bytes; connectivity: 8 + 24; offsets: 8 + 8; types from 92.
        for offset in ["offset=\"0\"", "offset=\"44\"", "offset=\"76\"", "offset=\"92\""] {
            assert!(text.contains(offset), "{offset} in {text}");
        }
        Ok(())
    }

    #[test]
    fn an_active_array_shadowed_by_an_earlier_name_is_refused() -> Result<(), viskit_core::Error> {
        let mut point_data = Attributes::new();
        point_data.push(scalar("t", 3));
        let second = point_data.push(scalar("t", 3));
        point_data.set_active(Attribute::Scalars, second)?;
        let grid = triangle().with_point_data(point_data)?;
        let made = write_vtu(&grid, Vec::new());
        assert!(matches!(
            made,
            Err(Error::ShadowedActive { association: Association::Point, attribute: Attribute::Scalars, name })
                if name == "t"
        ));
        Ok(())
    }

    #[test]
    fn a_name_xml_does_not_allow_is_refused() -> Result<(), viskit_core::Error> {
        let mut cell_data = Attributes::new();
        cell_data.push(scalar("bad\u{1}", 1));
        let grid = triangle().with_cell_data(cell_data)?;
        assert!(matches!(write_vtu(&grid, Vec::new()), Err(Error::NameCharacter(_))));
        Ok(())
    }
}
