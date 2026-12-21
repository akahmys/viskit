//! Direct Volume Rendering (DVR) transfer function and GPU volume packing (ADR-0047).

use viskit_core::{Attribute, DataArray, DataObject, ImageData, SparseVolume};

use crate::camera::Frame;
use crate::scene::to_f32;
use crate::slice::value as scalar_value;
use crate::{Actor, ColourMap, Error};

/// Maps scalar values to RGB colour (via [`ColourMap`]) and opacity in `0.0..=1.0` for
/// Direct Volume Rendering (ADR-0047).
#[derive(Debug, Clone, PartialEq)]
pub struct TransferFunction {
    colour_map: ColourMap,
    opacity_stops: Vec<(f64, f64)>,
}

impl TransferFunction {
    /// Creates a transfer function from `colour_map` and strictly increasing `(value, opacity)`
    /// stops with opacities in `0.0..=1.0`.
    ///
    /// # Errors
    ///
    /// [`Error::ParallelScale`] if `opacity_stops` is empty, unsorted, non-finite or has an
    /// opacity outside `0.0..=1.0`.
    pub fn new(colour_map: ColourMap, opacity_stops: Vec<(f64, f64)>) -> Result<Self, Error> {
        if opacity_stops.is_empty() {
            return Err(Error::ParallelScale(0.0));
        }
        for &(val, op) in &opacity_stops {
            if !val.is_finite() || !op.is_finite() || !(0.0..=1.0).contains(&op) {
                return Err(Error::ParallelScale(op));
            }
        }
        if !opacity_stops.windows(2).all(|w| w[0].0 < w[1].0) {
            return Err(Error::ParallelScale(opacity_stops[0].0));
        }
        Ok(Self { colour_map, opacity_stops })
    }

    /// Evaluates opacity at `value`, clamping outside the stop range.
    #[must_use]
    pub fn opacity(&self, value: f64) -> f64 {
        if !value.is_finite() {
            return 0.0;
        }
        let first = self.opacity_stops[0];
        if value <= first.0 {
            return first.1;
        }
        let last = self.opacity_stops[self.opacity_stops.len() - 1];
        if value >= last.0 {
            return last.1;
        }
        for w in self.opacity_stops.windows(2) {
            if value >= w[0].0 && value <= w[1].0 {
                let t = (value - w[0].0) / (w[1].0 - w[0].0);
                return w[0].1 + t * (w[1].1 - w[0].1);
            }
        }
        last.1
    }

    /// Bakes a 256-entry `[r, g, b, a]` lookup table in `0.0..=1.0` over `colour_map.range()`.
    pub(crate) fn bake_lut(&self) -> Vec<f32> {
        let [lo, hi] = self.colour_map.range();
        let mut lut = Vec::with_capacity(256 * 4);
        for i in 0..256_u32 {
            let t = f64::from(i) / 255.0;
            let v = lo + t * (hi - lo);
            let rgb = self.colour_map.colour(v);
            let a = self.opacity(v);
            lut.push(to_f32(f64::from(rgb[0]) / 255.0));
            lut.push(to_f32(f64::from(rgb[1]) / 255.0));
            lut.push(to_f32(f64::from(rgb[2]) / 255.0));
            lut.push(to_f32(a));
        }
        lut
    }
}

/// GPU-ready dense 3D scalar volume and baked transfer function LUT.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Volume {
    pub(crate) dims: [u32; 3],
    pub(crate) origin: [f64; 3],
    pub(crate) spacing: [f64; 3],
    pub(crate) range: [f64; 2],
    pub(crate) step_size: f64,
    pub(crate) scalars: Vec<f32>,
    pub(crate) lut: Vec<f32>,
}

impl Volume {
    pub(crate) fn corners(&self) -> [[f64; 3]; 8] {
        let max = [
            self.origin[0] + f64::from(self.dims[0].saturating_sub(1)) * self.spacing[0],
            self.origin[1] + f64::from(self.dims[1].saturating_sub(1)) * self.spacing[1],
            self.origin[2] + f64::from(self.dims[2].saturating_sub(1)) * self.spacing[2],
        ];
        let mut out = [[0.0_f64; 3]; 8];
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = [
                if i & 1 == 0 { self.origin[0] } else { max[0] },
                if i & 2 == 0 { self.origin[1] } else { max[1] },
                if i & 4 == 0 { self.origin[2] } else { max[2] },
            ];
        }
        out
    }

    pub(crate) fn params(&self, frame: &Frame, size: [u32; 2]) -> Vec<u8> {
        let v4 = |a: [f64; 3], w: f64| [to_f32(a[0]), to_f32(a[1]), to_f32(a[2]), to_f32(w)];
        let f_rows = [
            v4(frame.focal_point, 1.0),
            v4(frame.right, 1.0),
            v4(frame.up, self.step_size),
            v4(frame.forward, self.range[0]),
            v4(self.origin, self.range[1] - self.range[0]),
            v4(self.spacing, 0.0),
        ];
        let u_rows = [[self.dims[0], self.dims[1], self.dims[2], size[0]], [size[1], 0, 0, 0]];
        let mut bytes = Vec::with_capacity(128);
        for row in f_rows {
            for f in row {
                bytes.extend_from_slice(&f.to_le_bytes());
            }
        }
        for row in u_rows {
            for u in row {
                bytes.extend_from_slice(&u.to_le_bytes());
            }
        }
        bytes
    }
}

impl Actor {
    /// An actor performing transfer-function Direct Volume Rendering (DVR) on an
    /// [`ImageData`] or [`SparseVolume`] via front-to-back GPU ray marching (ADR-0047).
    ///
    /// # Errors
    ///
    /// [`Error::ParallelScale`] if `step_size` is not finite and positive,
    /// [`Error::NotSliced`] for unsupported dataset kinds, [`Error::NoScalars`] /
    /// [`Error::ScalarComponents`] if active point scalars are missing or multi-component,
    /// and [`Error::GridNotFinite`] for non-finite grids.
    pub fn volume(
        dataset: &DataObject,
        tf: &TransferFunction,
        step_size: f64,
    ) -> Result<Self, Error> {
        if !step_size.is_finite() || step_size <= 0.0 {
            return Err(Error::ParallelScale(step_size));
        }
        let vol = match dataset {
            DataObject::Image(img) => pack_image_volume(img, tf, step_size)?,
            DataObject::Sparse(sparse) => pack_sparse_volume(sparse, tf, step_size)?,
            DataObject::Poly(_) => return Err(Error::NotSliced("PolyData")),
            DataObject::Unstructured(_) => return Err(Error::NotSliced("UnstructuredGrid")),
            DataObject::Multi(_) => return Err(Error::NotSliced("MultiBlock")),
        };
        Ok(Self::volume_actor(vol))
    }
}

fn pack_image_volume(
    img: &ImageData,
    tf: &TransferFunction,
    step_size: f64,
) -> Result<Volume, Error> {
    if !img.origin().iter().all(|c| c.is_finite()) || !img.spacing().iter().all(|c| c.is_finite()) {
        return Err(Error::GridNotFinite);
    }
    let arr = img.point_data().active(Attribute::Scalars).ok_or(Error::NoScalars)?;
    if arr.components() != 1 {
        return Err(Error::ScalarComponents(arr.components()));
    }
    let [nx, ny, nz] = img.dimensions();
    let dims = [
        u32::try_from(nx).map_err(|_| Error::GridNotFinite)?,
        u32::try_from(ny).map_err(|_| Error::GridNotFinite)?,
        u32::try_from(nz).map_err(|_| Error::GridNotFinite)?,
    ];
    let data = arr.data();
    let scalars: Vec<f32> = match data {
        DataArray::F32(v) => v.to_vec(),
        DataArray::F64(_)
        | DataArray::I8(_)
        | DataArray::I16(_)
        | DataArray::I32(_)
        | DataArray::I64(_)
        | DataArray::U8(_)
        | DataArray::U16(_)
        | DataArray::U32(_)
        | DataArray::U64(_) => (0..img.n_points()).map(|i| to_f32(scalar_value(data, i))).collect(),
    };
    Ok(Volume {
        dims,
        origin: img.origin(),
        spacing: img.spacing(),
        range: tf.colour_map.range(),
        step_size,
        scalars,
        lut: tf.bake_lut(),
    })
}

fn pack_sparse_volume(
    sparse: &SparseVolume,
    tf: &TransferFunction,
    step_size: f64,
) -> Result<Volume, Error> {
    let mut lo = [i32::MAX; 3];
    let mut hi = [i32::MIN; 3];
    for &o in sparse.leaves() {
        for a in 0..3 {
            lo[a] = lo[a].min(o[a]);
            hi[a] = hi[a].max(o[a].saturating_add(8));
        }
    }
    if lo[0] >= hi[0] {
        return Ok(Volume {
            dims: [1, 1, 1],
            origin: [0.0; 3],
            spacing: [1.0; 3],
            range: tf.colour_map.range(),
            step_size,
            scalars: vec![sparse.background()],
            lut: tf.bake_lut(),
        });
    }
    let dims_usize: [usize; 3] =
        std::array::from_fn(|a| usize::try_from(hi[a] - lo[a]).unwrap_or(1));
    let total = dims_usize[0].saturating_mul(dims_usize[1]).saturating_mul(dims_usize[2]);
    let mut scalars = vec![sparse.background(); total];
    for (idx, &o) in sparse.leaves().iter().enumerate() {
        let Some(vals) = sparse.leaf(idx) else { continue };
        for k in 0..8_usize {
            for j in 0..8_usize {
                for i in 0..8_usize {
                    let gx = usize::try_from(o[0] - lo[0]).unwrap_or(0) + i;
                    let gy = usize::try_from(o[1] - lo[1]).unwrap_or(0) + j;
                    let gz = usize::try_from(o[2] - lo[2]).unwrap_or(0) + k;
                    let dst = gx + gy * dims_usize[0] + gz * dims_usize[0] * dims_usize[1];
                    scalars[dst] = vals[i + j * 8 + k * 64];
                }
            }
        }
    }
    Ok(Volume {
        dims: dims_usize.map(|d| u32::try_from(d).unwrap_or(1)),
        origin: lo.map(f64::from),
        spacing: [1.0; 3],
        range: tf.colour_map.range(),
        step_size,
        scalars,
        lut: tf.bake_lut(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Camera;

    /// Holds `TransferFunction::bake_lut` to its contract of 256 normalized `[r, g, b, a]`
    /// entries sampled linearly over `colour_map.range()`.
    #[test]
    fn bake_lut_samples_colour_and_opacity_linearly_over_non_unit_range() {
        let map = ColourMap::new(
            vec![(0.0, [20, 60, 220]), (1.0, [220, 160, 20])],
            [10.0, 90.0],
            [0, 0, 0],
        )
        .expect("map");
        let tf = TransferFunction::new(map, vec![(10.0, 0.1), (90.0, 0.9)]).expect("tf");
        let lut = tf.bake_lut();
        assert_eq!(lut.len(), 256 * 4);
        // Entry 0 -> v = 10.0, rgb = [20, 60, 220], a = 0.1.
        assert!((f64::from(lut[0]) - 20.0 / 255.0).abs() < 1e-6);
        assert!((f64::from(lut[1]) - 60.0 / 255.0).abs() < 1e-6);
        assert!((f64::from(lut[2]) - 220.0 / 255.0).abs() < 1e-6);
        assert!((f64::from(lut[3]) - 0.1).abs() < 1e-6);
        // Entry 153 -> t = 153/255 = 0.6, v = 58.0, rgb = [140, 120, 100], a = 0.58.
        let base = 153 * 4;
        assert!((f64::from(lut[base]) - 140.0 / 255.0).abs() < 1e-5);
        assert!((f64::from(lut[base + 1]) - 120.0 / 255.0).abs() < 1e-5);
        assert!((f64::from(lut[base + 2]) - 100.0 / 255.0).abs() < 1e-5);
        assert!((f64::from(lut[base + 3]) - 0.58).abs() < 1e-5);
    }

    /// Holds `Volume::corners` and `Volume::params` to the volume's exact world bounding box
    /// and range span `[range[0], range[1] - range[0]]` used by the DVR shader.
    #[test]
    fn volume_corners_and_params_encode_exact_box_and_range_span() {
        let vol = Volume {
            dims: [4, 5, 6],
            origin: [2.0, -3.0, 5.0],
            spacing: [0.5, 2.0, 3.0],
            range: [10.0, 90.0],
            step_size: 0.25,
            scalars: vec![0.0; 120],
            lut: vec![0.0; 1024],
        };
        let corners = vol.corners();
        let expected = [
            [2.0, -3.0, 5.0],
            [3.5, -3.0, 5.0],
            [2.0, 5.0, 5.0],
            [3.5, 5.0, 5.0],
            [2.0, -3.0, 20.0],
            [3.5, -3.0, 20.0],
            [2.0, 5.0, 20.0],
            [3.5, 5.0, 20.0],
        ];
        assert_eq!(corners.map(|c| c.map(f64::to_bits)), expected.map(|c| c.map(f64::to_bits)));

        let cam =
            Camera::parallel([0.0, 0.0, 0.0], [0.0, 0.0, 10.0], [0.0, 1.0, 0.0], 2.0).expect("cam");
        let frame = cam.frame(1.0);
        let bytes = vol.params(&frame, [64, 64]);
        assert_eq!(bytes.len(), 128);
        // Row 4, lane 3 (bytes 76..80) holds range[1] - range[0] = 80.0.
        let span = f32::from_le_bytes(bytes[76..80].try_into().expect("4 bytes"));
        assert!((f64::from(span) - 80.0).abs() < 1e-6);
    }
}
