//! 2D RGBA8 textures and `TCoords` texture mapping for `PolyData` (ADR-0047).

use std::sync::Arc;

use viskit_core::{Attribute, DataArray, PolyData};

use crate::Error;

/// A 2D RGBA8 texture image for [`crate::Actor::textured`] (ADR-0047).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Texture {
    width: u32,
    height: u32,
    rgba: Arc<[u8]>,
}

impl Texture {
    /// Creates a 2D RGBA8 texture of `width` by `height` pixels (`4 * width * height` bytes).
    ///
    /// # Errors
    ///
    /// [`Error::Size`] if `width == 0`, `height == 0`, or `rgba.len() != 4 * width * height`.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Result<Self, Error> {
        let expected = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .and_then(|n| n.checked_mul(4));
        if width == 0 || height == 0 || expected != Some(rgba.len()) {
            return Err(Error::Size { width, height, max: u32::MAX });
        }
        Ok(Self { width, height, rgba: Arc::from(rgba) })
    }

    /// Texture width in pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Texture height in pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Bilinearly samples RGB at normalized `(u, v)` coordinates clamped to `[0, 1]`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped texture pixel indices and RGB channels fit in usize/u8"
    )]
    #[must_use]
    pub fn sample_rgb(&self, u: f64, v: f64) -> [u8; 3] {
        let u = if u.is_finite() { u.clamp(0.0, 1.0) } else { 0.0 };
        let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        let w = usize::try_from(self.width).unwrap_or(1);
        let h = usize::try_from(self.height).unwrap_or(1);
        let fx = u * f64::from(self.width - 1);
        let fy = v * f64::from(self.height - 1);
        let x0 = fx.floor() as usize;
        let y0 = fy.floor() as usize;
        let x1 = (x0 + 1).min(w - 1);
        let y1 = (y0 + 1).min(h - 1);
        let tx = fx - f64::from(u32::try_from(x0).unwrap_or(0));
        let ty = fy - f64::from(u32::try_from(y0).unwrap_or(0));
        let at = |x: usize, y: usize, c: usize| f64::from(self.rgba[(y * w + x) * 4 + c]);
        let mut out = [0_u8; 3];
        for (c, slot) in out.iter_mut().enumerate() {
            let top = at(x0, y0, c) * (1.0 - tx) + at(x1, y0, c) * tx;
            let bot = at(x0, y1, c) * (1.0 - tx) + at(x1, y1, c) * tx;
            *slot = (top * (1.0 - ty) + bot * ty).round().clamp(0.0, 255.0) as u8;
        }
        out
    }
}

/// Extracts active 2-component `TCoords` from `poly.point_data()` at `point_ids`.
pub(crate) fn extract_tcoords(
    poly: &PolyData,
    point_ids: &[usize],
) -> Result<Vec<[f64; 2]>, Error> {
    let arr = poly.point_data().active(Attribute::TCoords).ok_or(Error::NoScalars)?;
    if arr.components() != 2 {
        return Err(Error::ScalarComponents(arr.components()));
    }
    let data = arr.data();
    let mut out = Vec::with_capacity(point_ids.len());
    for &id in point_ids {
        let uv = match data {
            DataArray::F32(v) => [f64::from(v[id * 2]), f64::from(v[id * 2 + 1])],
            DataArray::F64(v) => [v[id * 2], v[id * 2 + 1]],
            DataArray::I8(_)
            | DataArray::I16(_)
            | DataArray::I32(_)
            | DataArray::I64(_)
            | DataArray::U8(_)
            | DataArray::U16(_)
            | DataArray::U32(_)
            | DataArray::U64(_) => return Err(Error::ScalarComponents(arr.components())),
        };
        out.push(uv);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use viskit_core::{Array, Attributes, CellArray, Points};

    use super::*;

    fn sample_texture() -> Texture {
        // 3x4 texture where every pixel (x, y) has distinct RGB channels.
        let mut rgba = Vec::with_capacity(3 * 4 * 4);
        for y in 0_u8..4 {
            for x in 0_u8..3 {
                rgba.extend_from_slice(&[
                    20 + x * 70 + y * 15,
                    30 + y * 55 + x * 10,
                    240 - x * 60 - y * 25,
                    255,
                ]);
            }
        }
        Texture::new(3, 4, rgba).expect("3x4 texture")
    }

    /// Holds `Texture::new`, `width`, `height`, and `sample_rgb` to their bilinear sampling and
    /// clamping contracts.
    #[test]
    fn texture_validates_dimensions_and_bilinearly_samples_non_square_grid() {
        assert!(matches!(Texture::new(0, 2, vec![]), Err(Error::Size { .. })));
        assert!(matches!(Texture::new(2, 0, vec![]), Err(Error::Size { .. })));
        assert!(matches!(Texture::new(2, 2, vec![0; 12]), Err(Error::Size { .. })));

        let tex = sample_texture();
        assert_eq!(tex.width(), 3);
        assert_eq!(tex.height(), 4);

        // Corners and clamping / non-finite fallback.
        assert_eq!(tex.sample_rgb(0.0, 0.0), [20, 30, 240]);
        assert_eq!(tex.sample_rgb(f64::NAN, -0.5), [20, 30, 240]);
        assert_eq!(tex.sample_rgb(1.0, 1.0), [205, 215, 45]);
        assert_eq!(tex.sample_rgb(1.5, 2.0), [205, 215, 45]);

        // Interior point: u = 0.625 -> fx = 1.25 (x0=1, x1=2, tx=0.25),
        // v = 0.5 -> fy = 1.5 (y0=1, y1=2, ty=0.5).
        // (1,1)=[105,95,155], (2,1)=[175,105,95], (1,2)=[120,150,130], (2,2)=[190,160,70]
        // top = 0.75*[105,95,155] + 0.25*[175,105,95] = [122.5, 97.5, 140.0]
        // bot = 0.75*[120,150,130] + 0.25*[190,160,70] = [137.5, 152.5, 115.0]
        // mid = 0.5*(top + bot) = [130, 125, 127.5 -> 128]
        assert_eq!(tex.sample_rgb(0.625, 0.5), [130, 125, 128]);
    }

    /// Holds `extract_tcoords` to `Actor::textured`'s contract for `F32` and `F64` 2-component
    /// `TCoords` across point indices >= 2 and refusal of missing/wrong-type/wrong-component arrays.
    #[test]
    fn extract_tcoords_reads_f32_and_f64_pairs_and_refuses_invalid_arrays() {
        let pts = Points::new(DataArray::F64(Arc::from([0.0_f64; 12]))).expect("pts");
        let base = PolyData::new(
            pts,
            CellArray::empty(),
            CellArray::empty(),
            CellArray::empty(),
            CellArray::empty(),
        )
        .expect("poly");

        assert_eq!(extract_tcoords(&base, &[0]), Err(Error::NoScalars));

        let with_tcoords = |comps: usize, data: DataArray| {
            let mut pd = Attributes::new();
            let ti = pd.push(Array::new("uv", comps, data).expect("uv"));
            pd.set_active(Attribute::TCoords, ti).expect("active");
            base.clone().with_point_data(pd).expect("pd")
        };

        let bad_comps = with_tcoords(3, DataArray::F32(Arc::from([0.0_f32; 12])));
        assert_eq!(extract_tcoords(&bad_comps, &[0]), Err(Error::ScalarComponents(3)));

        let bad_type = with_tcoords(2, DataArray::I32(Arc::from([0_i32; 8])));
        assert_eq!(extract_tcoords(&bad_type, &[0]), Err(Error::ScalarComponents(2)));

        let f32_poly = with_tcoords(
            2,
            DataArray::F32(Arc::from([0.1_f32, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8])),
        );
        let uv32 = extract_tcoords(&f32_poly, &[0, 2, 3]).expect("f32");
        assert_eq!(uv32.len(), 3);
        assert!((uv32[1][0] - 0.5).abs() < 1e-6 && (uv32[1][1] - 0.6).abs() < 1e-6);
        assert!((uv32[2][0] - 0.7).abs() < 1e-6 && (uv32[2][1] - 0.8).abs() < 1e-6);

        let f64_poly = with_tcoords(
            2,
            DataArray::F64(Arc::from([0.1_f64, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8])),
        );
        let uv64 = extract_tcoords(&f64_poly, &[0, 2, 3]).expect("f64");
        assert_eq!(uv64, vec![[0.1, 0.2], [0.5, 0.6], [0.7, 0.8]]);
    }
}
