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
        let x0 = (fx.floor() as usize).min(w - 1);
        let y0 = (fy.floor() as usize).min(h - 1);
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
