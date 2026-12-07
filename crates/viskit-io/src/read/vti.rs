//! Reading VTK's XML `.vti` into an [`ImageData`] (docs/formats.md §7).

use std::io::Read;

use roxmltree::Node;
use viskit_core::ImageData;

use super::{Budget, File, ReadOptions, array, tree};
use crate::Error;

/// The identity, the one direction an [`ImageData`] holds.
const IDENTITY: [f64; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

/// Reads VTK's XML image data (`.vti`) from `input`, in any encoding, header width, byte
/// order and compression docs/formats.md §7 lists, making at most `options`' limit of
/// bytes from it.
///
/// # Errors
///
/// [`Error::Limit`] if the read would pass the limit; [`Error::Unsupported`] for what
/// docs/formats.md §7 does not read, an extent not starting at 0, a piece's extent not
/// the whole extent, and a direction not the identity among them; [`Error::Missing`],
/// [`Error::Invalid`] and [`Error::Values`] for a file that does not hold what it must;
/// [`Error::NotUtf8`] and [`Error::Xml`] for one that is not XML; [`Error::Dataset`] if
/// the image's constructor refuses what was read; and [`Error::Io`] if reading fails.
pub fn read_vti(input: impl Read, options: &ReadOptions) -> Result<ImageData, Error> {
    super::read(input, options, "ImageData", image)
}

/// The dataset of a `.vti` file's dataset element.
pub(crate) fn image(
    file: &File<'_>,
    element: Node<'_, '_>,
    budget: &mut Budget,
) -> Result<ImageData, Error> {
    image_with_shift(file, element, budget, false)
}

/// The dataset of a `.vti` piece file referenced by `.pvti`, allowing a non-zero starting
/// `WholeExtent` by shifting `origin` along each axis (ADR-0041).
pub(crate) fn image_piece(
    file: &File<'_>,
    element: Node<'_, '_>,
    budget: &mut Budget,
) -> Result<ImageData, Error> {
    image_with_shift(file, element, budget, true)
}

fn image_with_shift(
    file: &File<'_>,
    element: Node<'_, '_>,
    budget: &mut Budget,
    allow_shift: bool,
) -> Result<ImageData, Error> {
    tree::only_attributes(element, &["WholeExtent", "Origin", "Spacing", "Direction"])?;
    tree::only_children(element, &["FieldData", "Piece"])?;
    let extent: [i64; 6] = tree::numbers(element, "WholeExtent")?;
    let origin: [f64; 3] = tree::numbers(element, "Origin")?;
    let spacing: [f64; 3] = tree::numbers(element, "Spacing")?;
    let direction: [f64; 9] = match element.attribute("Direction") {
        Some(_) => tree::numbers(element, "Direction")?,
        None => IDENTITY,
    };
    if direction.iter().zip(IDENTITY).any(|(d, i)| d - i != 0.0) {
        let value = tree::attribute(element, "Direction")?;
        return Err(Error::Unsupported { what: "Direction", value: value.into() });
    }
    let piece = tree::one(element, "Piece")?.ok_or(Error::Missing("Piece"))?;
    tree::only_attributes(piece, &["Extent"])?;
    tree::only_children(piece, &["PointData", "CellData"])?;
    if tree::numbers::<i64, 6>(piece, "Extent")? != extent {
        let value = tree::attribute(piece, "Extent")?;
        return Err(Error::Unsupported { what: "Extent", value: value.into() });
    }
    let (dimensions, shifted_origin) = dimensions(element, extent, origin, spacing, allow_shift)?;
    let field = array::field(file, tree::one(element, "FieldData")?, budget)?;
    let image = ImageData::new(dimensions, shifted_origin, spacing)?;
    let point = array::attributes(file, tree::one(piece, "PointData")?, image.n_points(), budget)?;
    let cell = array::attributes(file, tree::one(piece, "CellData")?, image.n_cells(), budget)?;
    Ok(image.with_point_data(point)?.with_cell_data(cell)?.with_field_data(field))
}

/// The points along each axis of `extent`, plus the world origin (shifted when
/// `allow_shift` is true and `first != 0`).
fn dimensions(
    element: Node<'_, '_>,
    extent: [i64; 6],
    origin: [f64; 3],
    spacing: [f64; 3],
    allow_shift: bool,
) -> Result<([usize; 3], [f64; 3]), Error> {
    let unread = || -> Result<Error, Error> {
        let value = tree::attribute(element, "WholeExtent")?;
        Ok(Error::Unsupported { what: "WholeExtent", value: value.into() })
    };
    let mut dims = [0_usize; 3];
    let mut shifted = origin;
    for (((slot, orig), sp), &[first, last]) in
        dims.iter_mut().zip(shifted.iter_mut()).zip(spacing).zip(extent.as_chunks::<2>().0)
    {
        if !allow_shift && first != 0 {
            return Err(unread()?);
        }
        let span = last.checked_sub(first).and_then(|d| d.checked_add(1));
        let Some(points) = span.and_then(|n| usize::try_from(n).ok()) else {
            return Err(unread()?);
        };
        if first != 0 {
            let next = *orig + (first as f64) * sp;
            if !next.is_finite() {
                return Err(unread()?);
            }
            *orig = next;
        }
        *slot = points;
    }
    Ok((dims, shifted))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(file: &str) -> Result<ImageData, Error> {
        read_vti(file.as_bytes(), &ReadOptions::new(1 << 20))
    }

    fn file(whole: &str, piece: &str, direction: &str) -> String {
        format!(
            "<VTKFile type=\"ImageData\" version=\"1.0\" byte_order=\"LittleEndian\">\
             <ImageData WholeExtent=\"{whole}\" Origin=\"0 0 0\" Spacing=\"1 1 1\"{direction}>\
             <Piece Extent=\"{piece}\"/></ImageData></VTKFile>"
        )
    }

    #[test]
    fn an_extent_from_0_gives_the_dimensions_and_no_direction_is_the_identity() -> Result<(), Error>
    {
        assert_eq!(read(&file("0 3 0 1 0 -1", "0 3 0 1 0 -1", ""))?.dimensions(), [4, 2, 0]);
        let identity = " Direction=\"1 0 0 0 1 -0 0 0 1\"";
        assert_eq!(read(&file("0 0 0 0 0 0", "0 0 0 0 0 0", identity))?.dimensions(), [1, 1, 1]);
        Ok(())
    }

    #[test]
    fn a_shifted_extent_a_partial_piece_or_a_rotation_is_refused() {
        let shifted = read(&file("2 5 0 1 0 0", "2 5 0 1 0 0", ""));
        assert!(matches!(shifted, Err(Error::Unsupported { what: "WholeExtent", .. })));
        let partial = read(&file("0 5 0 1 0 0", "0 2 0 1 0 0", ""));
        assert!(matches!(partial, Err(Error::Unsupported { what: "Extent", .. })));
        let rotated =
            read(&file("0 1 0 1 0 0", "0 1 0 1 0 0", " Direction=\"0 -1 0 1 0 0 0 0 1\""));
        assert!(matches!(rotated, Err(Error::Unsupported { what: "Direction", .. })));
        let backwards = read(&file("0 -2 0 1 0 0", "0 -2 0 1 0 0", ""));
        assert!(matches!(backwards, Err(Error::Unsupported { what: "WholeExtent", .. })));
    }
}
