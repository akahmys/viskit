//! Writing an unstructured grid as VTK's XML `.vtu`, appended raw (docs/formats.md §2,
//! §3).

use std::io::Write;

use viskit_core::{Association, UnstructuredGrid};

use crate::Error;
use crate::compress::WriteOptions;
use crate::file::File;

/// Writes `grid` to `out` as VTK's XML unstructured grid (`.vtu`): appended raw data,
/// `UInt64` headers, little-endian, compressed as `options` say, as docs/formats.md §2 and
/// §3 state. The same grid and options give the same bytes.
///
/// # Errors
///
/// [`Error::NameCharacter`] if an array's name holds a character XML 1.0 does not allow,
/// [`Error::ShadowedActive`] if an active array's name is also an earlier array's of the
/// same attributes, [`Error::TooLarge`] if an array's bytes overflow a `u64`, and
/// [`Error::Io`] if writing fails.
pub fn write_vtu(
    grid: &UnstructuredGrid,
    options: &WriteOptions,
    out: impl Write,
) -> Result<(), Error> {
    let mut file =
        File::begin("UnstructuredGrid", options, "<UnstructuredGrid>", grid.field_data())?;
    let piece = format!(
        "<Piece NumberOfPoints=\"{}\" NumberOfCells=\"{}\">",
        grid.n_points(),
        grid.n_cells()
    );
    file.line(2, &piece);
    file.attributes(grid.point_data(), Association::Point)?;
    file.attributes(grid.cell_data(), Association::Cell)?;
    file.points(grid.points())?;
    file.line(3, "<Cells>");
    file.cells(grid.cells())?;
    file.types(grid.types())?;
    file.line(3, "</Cells>");
    file.end(out)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use viskit_core::{Array, Attribute, Attributes, CellArray, CellType, DataArray, Points};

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
        write_vtu(&triangle(), &WriteOptions::default(), &mut out)?;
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
        let made = write_vtu(&grid, &WriteOptions::default(), Vec::new());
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
        assert!(matches!(
            write_vtu(&grid, &WriteOptions::default(), Vec::new()),
            Err(Error::NameCharacter(_))
        ));
        Ok(())
    }

    #[test]
    fn field_data_is_written_only_when_there_is_some() -> Result<(), Error> {
        let mut out = Vec::new();
        write_vtu(&triangle(), &WriteOptions::default(), &mut out)?;
        assert!(!String::from_utf8_lossy(&out).contains("<FieldData>"));
        let mut field = Attributes::new();
        field.push(scalar("time", 1));
        let mut out = Vec::new();
        write_vtu(&triangle().with_field_data(field), &WriteOptions::default(), &mut out)?;
        let text = String::from_utf8_lossy(&out);
        assert!(
            text.contains("<FieldData>\n      <DataArray type=\"Float64\" Name=\"time\""),
            "{text}"
        );
        Ok(())
    }
}
