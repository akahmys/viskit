//! Writing an image as VTK's XML `.vti`, appended raw (docs/formats.md §2, §5).

use std::io::Write;

use viskit_core::{Association, ImageData};

use crate::Error;
use crate::compress::WriteOptions;
use crate::file::File;

/// Writes `image` to `out` as VTK's XML image data (`.vti`): appended raw data, `UInt64`
/// headers, little-endian, compressed as `options` say, its extent starting at 0 and its
/// direction the identity, as docs/formats.md §2 and §5 state. The same image and options
/// give the same bytes.
///
/// # Errors
///
/// [`Error::NotFinite`] if the origin or the spacing is not finite,
/// [`Error::NameCharacter`] if an array's name holds a character XML 1.0 does not allow,
/// [`Error::ShadowedActive`] if an active array's name is also an earlier array's of the
/// same attributes, [`Error::TooLarge`] if an array's bytes overflow a `u64`, and
/// [`Error::Io`] if writing fails.
pub fn write_vti(image: &ImageData, options: &WriteOptions, out: impl Write) -> Result<(), Error> {
    let origin = numbers("origin", image.origin())?;
    let spacing = numbers("spacing", image.spacing())?;
    let extent = image
        .dimensions()
        .map(|n| if n == 0 { "0 -1".to_owned() } else { format!("0 {}", n - 1) })
        .join(" ");
    let open = format!(
        "<ImageData WholeExtent=\"{extent}\" Origin=\"{origin}\" Spacing=\"{spacing}\" Direction=\"1 0 0 0 1 0 0 0 1\">"
    );
    let mut file = File::begin("ImageData", options, &open, image.field_data())?;
    file.line(2, &format!("<Piece Extent=\"{extent}\">"));
    file.attributes(image.point_data(), Association::Point)?;
    file.attributes(image.cell_data(), Association::Cell)?;
    file.end(out)
}

/// Three numbers, each the shortest decimal that reads back as the same `f64`.
///
/// # Errors
///
/// [`Error::NotFinite`] if one is not finite.
fn numbers(what: &'static str, values: [f64; 3]) -> Result<String, Error> {
    if !values.iter().all(|v| v.is_finite()) {
        return Err(Error::NotFinite { what, values });
    }
    Ok(values.map(|v| v.to_string()).join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_origin_or_spacing_not_finite_is_refused() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let image = ImageData::new([2, 2, 2], [0.0, bad, 0.0], [1.0; 3]).expect("image");
            let made = write_vti(&image, &WriteOptions::default(), Vec::new());
            assert!(matches!(made, Err(Error::NotFinite { what: "origin", .. })), "{bad}");
            let image = ImageData::new([2, 2, 2], [0.0; 3], [1.0, 1.0, bad]).expect("image");
            let made = write_vti(&image, &WriteOptions::default(), Vec::new());
            assert!(matches!(made, Err(Error::NotFinite { what: "spacing", .. })), "{bad}");
        }
    }

    #[test]
    fn the_extent_starts_at_0_and_an_empty_axis_is_0_to_minus_1() -> Result<(), Error> {
        let image = ImageData::new([3, 1, 0], [0.0; 3], [1.0; 3]).expect("image");
        let mut out = Vec::new();
        write_vti(&image, &WriteOptions::default(), &mut out)?;
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("WholeExtent=\"0 2 0 0 0 -1\""), "{text}");
        assert!(text.contains("<Piece Extent=\"0 2 0 0 0 -1\">"), "{text}");
        Ok(())
    }
}
