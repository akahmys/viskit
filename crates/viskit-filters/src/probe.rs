//! Spatial probing and resampling filters (`ProbeFilter`, `PlotOverLine`, `ResampleToImage`,
//! ADR-0046).

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{Array, Attributes, CellArray, DataArray, ImageData, Points, PolyData};

use crate::gather::len_f64;
use crate::stream::trilinear_sample;
use crate::{Error, Filter};

/// Samples `point_data` of an [`ImageData`] at arbitrary world-space points into a vertex
/// [`PolyData`] with a `U8` `"vtkValidPointMask"` array (ADR-0046).
#[derive(Debug, Clone, PartialEq)]
pub struct ProbeFilter {
    sample_points: Vec<[f64; 3]>,
}

impl ProbeFilter {
    /// Creates a probe filter sampling at `sample_points`.
    #[must_use]
    pub fn new(sample_points: impl IntoIterator<Item = [f64; 3]>) -> Self {
        Self { sample_points: sample_points.into_iter().collect() }
    }
}

/// Samples `point_data` of an [`ImageData`] along a straight line segment from `p1` to `p2`
/// into a polyline [`PolyData`] with `"arc_length"` (`F64`) and `"vtkValidPointMask"` (`U8`)
/// arrays (ADR-0046).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlotOverLine {
    p1: [f64; 3],
    p2: [f64; 3],
    resolution: usize,
}

impl PlotOverLine {
    /// Creates a line-probing filter with `resolution` segments (`resolution + 1` points).
    ///
    /// # Errors
    ///
    /// [`Error::NonFiniteOrigin`] if `p1` or `p2` has a non-finite coordinate, and
    /// [`Error::NoSliceOffsets`] if `resolution == 0`.
    pub fn new(p1: [f64; 3], p2: [f64; 3], resolution: usize) -> Result<Self, Error> {
        if !p1.iter().all(|c| c.is_finite()) || !p2.iter().all(|c| c.is_finite()) {
            return Err(Error::NonFiniteOrigin);
        }
        if resolution == 0 {
            return Err(Error::NoSliceOffsets);
        }
        Ok(Self { p1, p2, resolution })
    }
}

/// Resamples `point_data` of an [`ImageData`] onto a target [`ImageData`] grid via trilinear
/// interpolation, attaching a `U8` `"vtkValidPointMask"` array (ADR-0046).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResampleToImage {
    dimensions: [usize; 3],
    origin: [f64; 3],
    spacing: [f64; 3],
}

impl ResampleToImage {
    /// Creates a resampling filter targeting `dimensions`, `origin` and `spacing`.
    ///
    /// # Errors
    ///
    /// [`Error::NonFiniteOrigin`] if `origin` or `spacing` has a non-finite component.
    pub fn new(dimensions: [usize; 3], origin: [f64; 3], spacing: [f64; 3]) -> Result<Self, Error> {
        if !origin.iter().all(|c| c.is_finite()) || !spacing.iter().all(|c| c.is_finite()) {
            return Err(Error::NonFiniteOrigin);
        }
        Ok(Self { dimensions, origin, spacing })
    }
}

fn sample_attributes_at_points(
    input: &ImageData,
    pts: &[[f64; 3]],
) -> Result<(Attributes, Vec<u8>), Error> {
    let dummy = DataArray::U8(Arc::from(vec![0_u8; input.n_points()]));
    let mask: Vec<u8> = pts
        .par_iter()
        .map(|&p| {
            let mut tmp = [0.0_f64; 1];
            u8::from(trilinear_sample(input, &dummy, 1, p, &mut tmp))
        })
        .collect();

    let mut pd = Attributes::new();
    for arr in input.point_data().arrays() {
        let comps = arr.components();
        let mut vals = vec![0.0_f64; pts.len() * comps];
        vals.par_chunks_exact_mut(comps).zip(pts.par_iter()).for_each(|(dst, &p)| {
            let _ = trilinear_sample(input, arr.data(), comps, p, dst);
        });
        pd.push(Array::new(arr.name(), comps, DataArray::F64(Arc::from(vals)))?);
    }
    pd.push(Array::new("vtkValidPointMask", 1, DataArray::U8(Arc::from(mask.clone())))?);
    Ok((pd, mask))
}

impl Filter<ImageData> for ProbeFilter {
    type Output = PolyData;

    fn execute(&self, input: &ImageData) -> Result<PolyData, Error> {
        let (pd, _) = sample_attributes_at_points(input, &self.sample_points)?;
        let flat: Vec<f64> = self.sample_points.iter().flat_map(|p| *p).collect();
        let points = Points::new(DataArray::F64(Arc::from(flat)))?;
        let n = self.sample_points.len();
        let offsets: Vec<i64> = (0..=n).map(|i| i64::try_from(i).unwrap_or(i64::MAX)).collect();
        let conn: Vec<i64> = (0..n).map(|i| i64::try_from(i).unwrap_or(i64::MAX)).collect();
        let verts = CellArray::new(Arc::from(offsets), Arc::from(conn))?;
        Ok(PolyData::new(
            points,
            verts,
            CellArray::empty(),
            CellArray::empty(),
            CellArray::empty(),
        )?
        .with_point_data(pd)?
        .with_field_data(input.field_data().clone()))
    }
}

impl Filter<ImageData> for PlotOverLine {
    type Output = PolyData;

    fn execute(&self, input: &ImageData) -> Result<PolyData, Error> {
        let n = self.resolution + 1;
        let denom = len_f64(self.resolution);
        let d = [self.p2[0] - self.p1[0], self.p2[1] - self.p1[1], self.p2[2] - self.p1[2]];
        let total_len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let mut pts = Vec::with_capacity(n);
        let mut arc = Vec::with_capacity(n);
        for i in 0..n {
            let t = len_f64(i) / denom;
            pts.push([self.p1[0] + t * d[0], self.p1[1] + t * d[1], self.p1[2] + t * d[2]]);
            arc.push(t * total_len);
        }
        let (mut pd, _) = sample_attributes_at_points(input, &pts)?;
        pd.push(Array::new("arc_length", 1, DataArray::F64(Arc::from(arc)))?);

        let flat: Vec<f64> = pts.iter().flat_map(|p| *p).collect();
        let points = Points::new(DataArray::F64(Arc::from(flat)))?;
        let conn: Vec<i64> = (0..n).map(|i| i64::try_from(i).unwrap_or(i64::MAX)).collect();
        let lines = CellArray::new(
            Arc::from([0_i64, i64::try_from(n).unwrap_or(i64::MAX)]),
            Arc::from(conn),
        )?;
        Ok(PolyData::new(
            points,
            CellArray::empty(),
            lines,
            CellArray::empty(),
            CellArray::empty(),
        )?
        .with_point_data(pd)?
        .with_field_data(input.field_data().clone()))
    }
}

impl Filter<ImageData> for ResampleToImage {
    type Output = ImageData;

    fn execute(&self, input: &ImageData) -> Result<ImageData, Error> {
        let [nx, ny, nz] = self.dimensions;
        let n_pts = nx.saturating_mul(ny).saturating_mul(nz);
        let pts: Vec<[f64; 3]> = (0..n_pts)
            .into_par_iter()
            .map(|idx| {
                let i = idx % nx;
                let j = (idx / nx) % ny;
                let k = idx / (nx * ny);
                [
                    self.origin[0] + len_f64(i) * self.spacing[0],
                    self.origin[1] + len_f64(j) * self.spacing[1],
                    self.origin[2] + len_f64(k) * self.spacing[2],
                ]
            })
            .collect();
        let (pd, _) = sample_attributes_at_points(input, &pts)?;
        Ok(ImageData::new(self.dimensions, self.origin, self.spacing())?
            .with_point_data(pd)?
            .with_field_data(input.field_data().clone()))
    }
}

impl ResampleToImage {
    fn spacing(&self) -> [f64; 3] {
        self.spacing
    }
}

#[cfg(test)]
mod tests {
    use viskit_core::Attribute;

    use super::*;

    const TOL: f64 = 1e-11;

    fn linear_image() -> ImageData {
        // Covers [-5, 19] x [-5, 19] x [-5, 19] with exact linear scalar f = 2x + 3y + 5z + 7.
        let origin = [-5.0, -5.0, -5.0];
        let spacing = [8.0, 8.0, 8.0];
        let dims = [4, 4, 4];
        let mut vals = Vec::with_capacity(64);
        for k in 0..4_u32 {
            for j in 0..4_u32 {
                for i in 0..4_u32 {
                    let x = origin[0] + f64::from(i) * spacing[0];
                    let y = origin[1] + f64::from(j) * spacing[1];
                    let z = origin[2] + f64::from(k) * spacing[2];
                    vals.push(2.0 * x + 3.0 * y + 5.0 * z + 7.0);
                }
            }
        }
        let mut pd = Attributes::new();
        let si = pd.push(Array::new("f", 1, DataArray::F64(Arc::from(vals))).expect("f"));
        pd.set_active(Attribute::Scalars, si).expect("active");
        ImageData::new(dims, origin, spacing).expect("img").with_point_data(pd).expect("pd")
    }

    /// Holds `PlotOverLine` to exact 3D segment coordinates and `arc_length` on a diagonal line.
    #[test]
    fn plot_over_line_emits_exact_3d_points_and_arc_lengths() {
        let img = linear_image();
        // d = [3, 4, 12], total_len = 13.0 exact.
        let p1 = [1.0, 2.0, 3.0];
        let p2 = [4.0, 6.0, 15.0];
        let out = PlotOverLine::new(p1, p2, 4).expect("pol").execute(&img).expect("exec");
        let DataArray::F64(pts) = out.points().data() else { panic!("expected F64 pts") };
        let DataArray::F64(arc) = out.point_data().get("arc_length").expect("arc").data() else {
            panic!("expected F64 arc")
        };
        assert_eq!(arc.len(), 5);
        for (i, &a) in arc.iter().enumerate() {
            let t = f64::from(u32::try_from(i).expect("i")) / 4.0;
            assert!((a - t * 13.0).abs() < TOL, "arc[{i}]: {a}");
            for c in 0..3 {
                let want = p1[c] + t * (p2[c] - p1[c]);
                assert!((pts[i * 3 + c] - want).abs() < TOL, "pt[{i}][{c}]");
            }
        }
    }

    /// Holds `ResampleToImage` to exact output spacing and per-point `(i, j, k)` world sampling.
    #[test]
    fn resample_to_image_preserves_spacing_and_samples_every_grid_point() {
        let img = linear_image();
        let dims = [3, 4, 5];
        let origin = [1.0, -2.0, 3.0];
        let spacing = [0.5, 1.5, 2.5];
        let out = ResampleToImage::new(dims, origin, spacing)
            .expect("resample")
            .execute(&img)
            .expect("exec");
        assert_eq!(out.spacing().map(f64::to_bits), spacing.map(f64::to_bits));
        let DataArray::F64(vals) = out.point_data().get("f").expect("f").data() else {
            panic!("expected F64")
        };
        assert_eq!(vals.len(), 60);
        for k in 0..5_usize {
            for j in 0..4_usize {
                for i in 0..3_usize {
                    let x = origin[0] + f64::from(u32::try_from(i).expect("i")) * spacing[0];
                    let y = origin[1] + f64::from(u32::try_from(j).expect("j")) * spacing[1];
                    let z = origin[2] + f64::from(u32::try_from(k).expect("k")) * spacing[2];
                    let want = 2.0 * x + 3.0 * y + 5.0 * z + 7.0;
                    let idx = i + j * 3 + k * 12;
                    assert!((vals[idx] - want).abs() < TOL, "idx {idx}: {} vs {want}", vals[idx]);
                }
            }
        }
    }
}
