//! RK4 streamline integration filter (`StreamTracer`, ADR-0046).

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{
    Array, Association, Attribute, Attributes, CellArray, DataArray, ImageData, Points, PolyData,
};

use crate::gather::{from_i64, from_u64};
use crate::{Error, Filter, VectorSource};

/// Integration direction for [`StreamTracer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntegrationDirection {
    /// Integrate forward along the velocity field (`+v`).
    Forward,
    /// Integrate backward against the velocity field (`-v`).
    Backward,
    /// Integrate both backward and forward from each seed point.
    Both,
}

/// Integrates streamlines through a 3-component point vector field on an [`ImageData`]
/// using fixed-step 4th-order Runge-Kutta (RK4) into a line [`PolyData`] (ADR-0046).
#[derive(Debug, Clone, PartialEq)]
pub struct StreamTracer {
    source: VectorSource,
    seeds: Vec<[f64; 3]>,
    step_size: f64,
    max_steps: usize,
    direction: IntegrationDirection,
}

impl StreamTracer {
    /// Creates a streamline tracer from `seeds` over `source` with defaults
    /// (`step_size = 0.1`, `max_steps = 500`, `IntegrationDirection::Forward`).
    #[must_use]
    pub fn new(source: VectorSource, seeds: impl IntoIterator<Item = [f64; 3]>) -> Self {
        Self {
            source,
            seeds: seeds.into_iter().collect(),
            step_size: 0.1,
            max_steps: 500,
            direction: IntegrationDirection::Forward,
        }
    }

    /// Sets the integration step size (must be finite and positive).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidVoxelSize`] if `step_size` is not finite or not positive.
    pub fn step_size(mut self, step_size: f64) -> Result<Self, Error> {
        if !step_size.is_finite() || step_size <= 0.0 {
            return Err(Error::InvalidVoxelSize(step_size));
        }
        self.step_size = step_size;
        Ok(self)
    }

    /// Sets the maximum number of integration steps per direction (default `500`).
    #[must_use]
    pub const fn max_steps(mut self, max_steps: usize) -> Self {
        self.max_steps = max_steps;
        self
    }

    /// Sets the integration direction (default [`IntegrationDirection::Forward`]).
    #[must_use]
    pub const fn direction(mut self, direction: IntegrationDirection) -> Self {
        self.direction = direction;
        self
    }
}

fn read_f64(data: &DataArray, idx: usize) -> f64 {
    match data {
        DataArray::F32(v) => f64::from(v[idx]),
        DataArray::F64(v) => v[idx],
        DataArray::I8(v) => f64::from(v[idx]),
        DataArray::I16(v) => f64::from(v[idx]),
        DataArray::I32(v) => f64::from(v[idx]),
        DataArray::I64(v) => from_i64(v[idx]),
        DataArray::U8(v) => f64::from(v[idx]),
        DataArray::U16(v) => f64::from(v[idx]),
        DataArray::U32(v) => f64::from(v[idx]),
        DataArray::U64(v) => from_u64(v[idx]),
    }
}

fn resolve_vectors<'a>(
    point_data: &'a Attributes,
    source: &VectorSource,
) -> Result<&'a DataArray, Error> {
    let arr = match source {
        VectorSource::ActiveVectors => {
            point_data.active(Attribute::Vectors).ok_or(Error::MissingActiveVectors)?
        }
        VectorSource::ActiveNormals => {
            point_data.active(Attribute::Normals).ok_or(Error::MissingActiveNormals)?
        }
        VectorSource::Named(name) => point_data.get(name).ok_or_else(|| Error::MissingArray {
            association: Association::Point,
            name: name.clone(),
        })?,
    };
    if arr.components() != 3 {
        return Err(Error::VectorComponents {
            name: arr.name().to_owned(),
            components: arr.components(),
        });
    }
    Ok(arr.data())
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped grid cell coordinate in 0..=dim-2 fits in usize"
)]
fn axis_cell_frac(
    world: f64,
    origin: f64,
    spacing: f64,
    dim: usize,
) -> Option<(usize, usize, f64)> {
    if dim == 0 || !world.is_finite() {
        return None;
    }
    if dim == 1 {
        return ((world - origin).abs() <= 1e-12).then_some((0, 0, 0.0));
    }
    if spacing == 0.0 || !spacing.is_finite() {
        return None;
    }
    let u = (world - origin) / spacing;
    let max_u = f64::from(u32::try_from(dim - 1).unwrap_or(u32::MAX));
    if u < 0.0 || u > max_u || !u.is_finite() {
        return None;
    }
    let i0 = (u.floor() as usize).min(dim - 2);
    let frac = u - f64::from(u32::try_from(i0).unwrap_or(u32::MAX));
    Some((i0, i0 + 1, frac))
}

/// Trilinearly interpolates `data` (with `comps` components) at world position `pos` on `image`.
pub(crate) fn trilinear_sample(
    image: &ImageData,
    data: &DataArray,
    comps: usize,
    pos: [f64; 3],
    out: &mut [f64],
) -> bool {
    let [nx, ny, nz] = image.dimensions();
    let origin = image.origin();
    let spacing = image.spacing();
    let (Some((i0, i1, tx)), Some((j0, j1, ty)), Some((k0, k1, tz))) = (
        axis_cell_frac(pos[0], origin[0], spacing[0], nx),
        axis_cell_frac(pos[1], origin[1], spacing[1], ny),
        axis_cell_frac(pos[2], origin[2], spacing[2], nz),
    ) else {
        return false;
    };
    let pt = |i: usize, j: usize, k: usize| i + j * nx + k * nx * ny;
    let corners = [
        (pt(i0, j0, k0), (1.0 - tx) * (1.0 - ty) * (1.0 - tz)),
        (pt(i1, j0, k0), tx * (1.0 - ty) * (1.0 - tz)),
        (pt(i0, j1, k0), (1.0 - tx) * ty * (1.0 - tz)),
        (pt(i1, j1, k0), tx * ty * (1.0 - tz)),
        (pt(i0, j0, k1), (1.0 - tx) * (1.0 - ty) * tz),
        (pt(i1, j0, k1), tx * (1.0 - ty) * tz),
        (pt(i0, j1, k1), (1.0 - tx) * ty * tz),
        (pt(i1, j1, k1), tx * ty * tz),
    ];
    out.fill(0.0);
    for (p, w) in corners {
        let b = p * comps;
        for (c, slot) in out.iter_mut().enumerate() {
            *slot += w * read_f64(data, b + c);
        }
    }
    true
}

fn sample_vel(image: &ImageData, vecs: &DataArray, pos: [f64; 3], sign: f64) -> Option<[f64; 3]> {
    let mut v = [0.0_f64; 3];
    if !trilinear_sample(image, vecs, 3, pos, &mut v) {
        return None;
    }
    if !v.iter().all(|c| c.is_finite()) {
        return None;
    }
    let mag2 = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if mag2 <= 1e-24 {
        return None;
    }
    Some([v[0] * sign, v[1] * sign, v[2] * sign])
}

fn trace_one_dir(
    image: &ImageData,
    vecs: &DataArray,
    seed: [f64; 3],
    h: f64,
    max_steps: usize,
    sign: f64,
) -> Vec<[f64; 3]> {
    let mut pts = Vec::new();
    let mut p = seed;
    if sample_vel(image, vecs, p, sign).is_none() {
        return pts;
    }
    pts.push(p);
    for _ in 0..max_steps {
        let Some(k1) = sample_vel(image, vecs, p, sign) else { break };
        let p2 = [p[0] + 0.5 * h * k1[0], p[1] + 0.5 * h * k1[1], p[2] + 0.5 * h * k1[2]];
        let Some(k2) = sample_vel(image, vecs, p2, sign) else { break };
        let p3 = [p[0] + 0.5 * h * k2[0], p[1] + 0.5 * h * k2[1], p[2] + 0.5 * h * k2[2]];
        let Some(k3) = sample_vel(image, vecs, p3, sign) else { break };
        let p4 = [p[0] + h * k3[0], p[1] + h * k3[1], p[2] + h * k3[2]];
        let Some(k4) = sample_vel(image, vecs, p4, sign) else { break };
        let next = [
            p[0] + (h / 6.0) * (k1[0] + 2.0 * k2[0] + 2.0 * k3[0] + k4[0]),
            p[1] + (h / 6.0) * (k1[1] + 2.0 * k2[1] + 2.0 * k3[1] + k4[1]),
            p[2] + (h / 6.0) * (k1[2] + 2.0 * k2[2] + 2.0 * k3[2] + k4[2]),
        ];
        if sample_vel(image, vecs, next, sign).is_none() {
            break;
        }
        pts.push(next);
        p = next;
    }
    pts
}

fn trace_seed(
    image: &ImageData,
    vecs: &DataArray,
    tracer: &StreamTracer,
    seed: [f64; 3],
) -> Vec<[f64; 3]> {
    match tracer.direction {
        IntegrationDirection::Forward => {
            trace_one_dir(image, vecs, seed, tracer.step_size, tracer.max_steps, 1.0)
        }
        IntegrationDirection::Backward => {
            trace_one_dir(image, vecs, seed, tracer.step_size, tracer.max_steps, -1.0)
        }
        IntegrationDirection::Both => {
            let mut back =
                trace_one_dir(image, vecs, seed, tracer.step_size, tracer.max_steps, -1.0);
            let fwd = trace_one_dir(image, vecs, seed, tracer.step_size, tracer.max_steps, 1.0);
            back.reverse();
            if !back.is_empty() && !fwd.is_empty() {
                back.pop();
            }
            back.extend(fwd);
            back
        }
    }
}

impl Filter<ImageData> for StreamTracer {
    type Output = PolyData;

    fn execute(&self, input: &ImageData) -> Result<PolyData, Error> {
        let vecs = resolve_vectors(input.point_data(), &self.source)?;
        let lines_pts: Vec<Vec<[f64; 3]>> =
            self.seeds.par_iter().map(|&seed| trace_seed(input, vecs, self, seed)).collect();

        let mut all_pts: Vec<[f64; 3]> = Vec::new();
        let mut offsets = vec![0_i64];
        let mut conn = Vec::new();
        for line in lines_pts {
            if line.len() < 2 {
                continue;
            }
            let base = all_pts.len();
            all_pts.extend_from_slice(&line);
            for i in 0..line.len() {
                conn.push(i64::try_from(base + i).unwrap_or(i64::MAX));
            }
            offsets.push(i64::try_from(conn.len()).unwrap_or(i64::MAX));
        }

        let flat: Vec<f64> = all_pts.iter().flat_map(|p| *p).collect();
        let points = Points::new(DataArray::F64(Arc::from(flat)))?;
        let lines = CellArray::new(Arc::from(offsets), Arc::from(conn))?;

        let mut pd = Attributes::new();
        for arr in input.point_data().arrays() {
            let comps = arr.components();
            let mut vals = vec![0.0_f64; all_pts.len() * comps];
            vals.par_chunks_exact_mut(comps).zip(all_pts.par_iter()).for_each(|(dst, &p)| {
                let _ = trilinear_sample(input, arr.data(), comps, p, dst);
            });
            pd.push(Array::new(arr.name(), comps, DataArray::F64(Arc::from(vals)))?);
        }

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
