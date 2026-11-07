//! Writing polygonal data as VTK's XML `.vtp`, appended raw (docs/formats.md §2, §4).

use std::io::Write;

use viskit_core::{Association, PolyData};

use crate::Error;
use crate::compress::WriteOptions;
use crate::file::File;

/// Writes `data` to `out` as VTK's XML polygonal data (`.vtp`): appended raw data, `UInt64`
/// headers, little-endian, compressed as `options` say, as docs/formats.md §2 and §4 state.
/// The same data and options give the same bytes.
///
/// # Errors
///
/// [`Error::NameCharacter`] if an array's name holds a character XML 1.0 does not allow,
/// [`Error::ShadowedActive`] if an active array's name is also an earlier array's of the
/// same attributes, [`Error::TooLarge`] if an array's bytes overflow a `u64`, and
/// [`Error::Io`] if writing fails.
pub fn write_vtp(data: &PolyData, options: &WriteOptions, out: impl Write) -> Result<(), Error> {
    let mut file = File::begin("PolyData", options, "<PolyData>", data.field_data())?;
    let piece = format!(
        "<Piece NumberOfPoints=\"{}\" NumberOfVerts=\"{}\" NumberOfLines=\"{}\" NumberOfStrips=\"{}\" NumberOfPolys=\"{}\">",
        data.n_points(),
        data.verts().len(),
        data.lines().len(),
        data.strips().len(),
        data.polys().len(),
    );
    file.line(2, &piece);
    file.attributes(data.point_data(), Association::Point)?;
    file.attributes(data.cell_data(), Association::Cell)?;
    file.points(data.points())?;
    // The elements in the order VTK 9.7.2 writes them; the cells are numbered vertices,
    // lines, polygons, strips all the same (docs/formats.md §4).
    let kinds = [
        ("Verts", data.verts()),
        ("Lines", data.lines()),
        ("Strips", data.strips()),
        ("Polys", data.polys()),
    ];
    for (element, cells) in kinds {
        file.line(3, &format!("<{element}>"));
        file.cells(cells)?;
        file.line(3, &format!("</{element}>"));
    }
    file.end(out)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use viskit_core::{CellArray, DataArray, Points};

    use super::*;

    #[test]
    fn strips_are_written_before_polygons() -> Result<(), Error> {
        let points = Points::new(DataArray::F32(vec![0.0; 12].into())).expect("points");
        let cells = |c: &[i64]| {
            let end = i64::try_from(c.len()).expect("small");
            CellArray::new(Arc::from([0, end]), Arc::from(c)).expect("cells")
        };
        let empty = CellArray::empty;
        let data = PolyData::new(points, empty(), empty(), cells(&[0, 1, 2]), cells(&[0, 1, 2, 3]))
            .expect("data");
        let mut out = Vec::new();
        write_vtp(&data, &WriteOptions::default(), &mut out)?;
        let text = String::from_utf8_lossy(&out);
        let at = |element: &str| text.find(element).expect(element);
        assert!(at("<Verts>") < at("<Lines>"));
        assert!(at("<Lines>") < at("<Strips>"));
        assert!(at("<Strips>") < at("<Polys>"));
        assert!(text.contains("NumberOfStrips=\"1\" NumberOfPolys=\"1\""));
        Ok(())
    }
}
