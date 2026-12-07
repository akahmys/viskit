//! Vector and scalar geometry warping filters (`WarpByVector`, `WarpByScalar`, ADR-0045).

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{
    Association, Attribute, Attributes, CellArray, DataArray, ImageData, Points, PolyData,
    UnstructuredGrid,
};

use crate::gather::{from_i64, from_u64, resolve_scalar, scalar_as_f64};
use crate::grid::{ImageTopology, all_image_points_f64};
use crate::{Error, Filter, ScalarSource, VectorSource};

/// Displaces dataset points along a 3-component point vector array (`p' = p + scale * v`,
/// ADR-0045).
///
/// Preserves `F32`/`F64` point precision on [`PolyData`] and [`UnstructuredGrid`], emits an
/// [`UnstructuredGrid`] with `F64` points for [`ImageData`], and shares topology and all
/// attributes via `Arc`.
#[derive(Debug, Clone, PartialEq)]
pub struct WarpByVector {
    source: VectorSource,
    scale_factor: f64,
}

impl WarpByVector {
    /// Creates a vector warp filter with default `scale_factor = 1.0`.
    #[must_use]
    pub const fn new(source: VectorSource) -> Self {
        Self { source, scale_factor: 1.0 }
    }

    /// Sets the displacement scale factor (default `1.0`).
    ///
    /// # Errors
    ///
    /// [`Error::NonFiniteScaleFactor`] if `scale` is `NaN` or infinite.
    pub fn scale_factor(mut self, scale: f64) -> Result<Self, Error> {
        if !scale.is_finite() {
            return Err(Error::NonFiniteScaleFactor(scale));
        }
        self.scale_factor = scale;
        Ok(self)
    }
}

/// Displaces dataset points along a normal by a single-component point scalar array
/// (`p' = p + scale * s * n`, ADR-0045).
///
/// Uses a constant unit normal (default `[0.0, 0.0, 1.0]`) or active point `Normals` when
/// [`Self::use_point_normals`] is enabled.
#[derive(Debug, Clone, PartialEq)]
pub struct WarpByScalar {
    source: ScalarSource,
    scale_factor: f64,
    normal: [f64; 3],
    use_point_normals: bool,
}

impl WarpByScalar {
    /// Creates a scalar warp filter with default `scale_factor = 1.0` and `+Z` normal.
    ///
    /// # Errors
    ///
    /// [`Error::UnsupportedAssociation`] if `source` selects cell data.
    pub fn new(source: ScalarSource) -> Result<Self, Error> {
        let association = match &source {
            ScalarSource::Active(assoc) | ScalarSource::Named(assoc, _) => *assoc,
        };
        if matches!(association, Association::Cell) {
            return Err(Error::UnsupportedAssociation { filter: "WarpByScalar", association });
        }
        Ok(Self { source, scale_factor: 1.0, normal: [0.0, 0.0, 1.0], use_point_normals: false })
    }

    /// Sets the displacement scale factor (default `1.0`).
    ///
    /// # Errors
    ///
    /// [`Error::NonFiniteScaleFactor`] if `scale` is `NaN` or infinite.
    pub fn scale_factor(mut self, scale: f64) -> Result<Self, Error> {
        if !scale.is_finite() {
            return Err(Error::NonFiniteScaleFactor(scale));
        }
        self.scale_factor = scale;
        Ok(self)
    }

    /// Sets the constant warp direction, normalized to unit length.
    ///
    /// # Errors
    ///
    /// [`Error::NonFinitePlane`] if any component is non-finite, and [`Error::ZeroNormal`] if
    /// the vector has zero length.
    pub fn normal(mut self, normal: [f64; 3]) -> Result<Self, Error> {
        if !normal.iter().all(|c| c.is_finite()) {
            return Err(Error::NonFinitePlane);
        }
        let len = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
        if len == 0.0 || !len.is_finite() {
            return Err(Error::ZeroNormal);
        }
        self.normal = [normal[0] / len, normal[1] / len, normal[2] / len];
        Ok(self)
    }

    /// When `true`, warps each point along its active point `Normals` array instead of the
    /// constant normal (default `false`).
    #[must_use]
    pub const fn use_point_normals(mut self, enable: bool) -> Self {
        self.use_point_normals = enable;
        self
    }
}

fn resolve_vector<'a>(
    point_data: &'a Attributes,
    source: &VectorSource,
) -> Result<&'a DataArray, Error> {
    let array = match source {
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
    if array.components() != 3 {
        return Err(Error::VectorComponents {
            name: array.name().to_owned(),
            components: array.components(),
        });
    }
    Ok(array.data())
}

fn read_elem_f64(data: &DataArray, idx: usize) -> f64 {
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

fn vec3_at(data: &DataArray, pt: usize) -> [f64; 3] {
    let b = pt * 3;
    [read_elem_f64(data, b), read_elem_f64(data, b + 1), read_elem_f64(data, b + 2)]
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "warped F32 points preserve input Float32 precision (ADR-0003)"
)]
fn to_f32(v: f64) -> f32 {
    v as f32
}

fn warp_points(points: &Points, disp: impl Fn(usize) -> [f64; 3] + Sync) -> Result<Points, Error> {
    let data = match points.data() {
        DataArray::F32(src) => {
            let mut out = vec![0.0_f32; src.len()];
            out.par_chunks_exact_mut(3).enumerate().for_each(|(pt, dst)| {
                let d = disp(pt);
                let b = pt * 3;
                dst[0] = to_f32(f64::from(src[b]) + d[0]);
                dst[1] = to_f32(f64::from(src[b + 1]) + d[1]);
                dst[2] = to_f32(f64::from(src[b + 2]) + d[2]);
            });
            DataArray::F32(Arc::from(out))
        }
        DataArray::F64(src) => {
            let mut out = vec![0.0_f64; src.len()];
            out.par_chunks_exact_mut(3).enumerate().for_each(|(pt, dst)| {
                let d = disp(pt);
                let b = pt * 3;
                dst[0] = src[b] + d[0];
                dst[1] = src[b + 1] + d[1];
                dst[2] = src[b + 2] + d[2];
            });
            DataArray::F64(Arc::from(out))
        }
        DataArray::I8(_)
        | DataArray::I16(_)
        | DataArray::I32(_)
        | DataArray::I64(_)
        | DataArray::U8(_)
        | DataArray::U16(_)
        | DataArray::U32(_)
        | DataArray::U64(_) => {
            debug_assert!(false, "Points always holds F32 or F64");
            points.data().clone()
        }
    };
    Ok(Points::new(data)?)
}

fn image_to_warped_ug(image: &ImageData, warped_points: Points) -> Result<UnstructuredGrid, Error> {
    let n_cells = image.n_cells();
    let (cells, types) = if n_cells == 0 {
        (CellArray::empty(), Arc::from([]))
    } else {
        let topo = ImageTopology::from_dimensions(image.dimensions());
        let nc = topo.n_corners;
        let mut offsets = Vec::with_capacity(n_cells + 1);
        let mut conn = Vec::with_capacity(n_cells * nc);
        offsets.push(0_i64);
        for cid in 0..n_cells {
            let (corners, len) = topo.corners(cid);
            for &p in &corners[..len] {
                conn.push(i64::try_from(p).unwrap_or(i64::MAX));
            }
            offsets.push(i64::try_from(conn.len()).unwrap_or(i64::MAX));
        }
        (
            CellArray::new(Arc::from(offsets), Arc::from(conn))?,
            Arc::from(vec![topo.cell_type(); n_cells]),
        )
    };
    let grid = UnstructuredGrid::new(warped_points, cells, types)?
        .with_point_data(image.point_data().clone())?
        .with_cell_data(image.cell_data().clone())?
        .with_field_data(image.field_data().clone());
    Ok(grid)
}

impl Filter<PolyData> for WarpByVector {
    type Output = PolyData;

    fn execute(&self, input: &PolyData) -> Result<PolyData, Error> {
        let vecs = resolve_vector(input.point_data(), &self.source)?;
        let scale = self.scale_factor;
        let pts = warp_points(input.points(), |pt| {
            let v = vec3_at(vecs, pt);
            [v[0] * scale, v[1] * scale, v[2] * scale]
        })?;
        Ok(PolyData::new(
            pts,
            input.verts().clone(),
            input.lines().clone(),
            input.polys().clone(),
            input.strips().clone(),
        )?
        .with_point_data(input.point_data().clone())?
        .with_cell_data(input.cell_data().clone())?
        .with_field_data(input.field_data().clone()))
    }
}

impl Filter<UnstructuredGrid> for WarpByVector {
    type Output = UnstructuredGrid;

    fn execute(&self, input: &UnstructuredGrid) -> Result<UnstructuredGrid, Error> {
        let vecs = resolve_vector(input.point_data(), &self.source)?;
        let scale = self.scale_factor;
        let pts = warp_points(input.points(), |pt| {
            let v = vec3_at(vecs, pt);
            [v[0] * scale, v[1] * scale, v[2] * scale]
        })?;
        Ok(UnstructuredGrid::new(pts, input.cells().clone(), Arc::from(input.types()))?
            .with_point_data(input.point_data().clone())?
            .with_cell_data(input.cell_data().clone())?
            .with_field_data(input.field_data().clone()))
    }
}

impl Filter<ImageData> for WarpByVector {
    type Output = UnstructuredGrid;

    fn execute(&self, input: &ImageData) -> Result<UnstructuredGrid, Error> {
        let vecs = resolve_vector(input.point_data(), &self.source)?;
        let base = all_image_points_f64(input)?;
        let scale = self.scale_factor;
        let pts = warp_points(&base, |pt| {
            let v = vec3_at(vecs, pt);
            [v[0] * scale, v[1] * scale, v[2] * scale]
        })?;
        image_to_warped_ug(input, pts)
    }
}

fn scalar_warp_points(
    points: &Points,
    point_data: &Attributes,
    warp: &WarpByScalar,
) -> Result<Points, Error> {
    let (_, scalars) = resolve_scalar(point_data, point_data, &warp.source)?;
    let normals = if warp.use_point_normals {
        Some(resolve_vector(point_data, &VectorSource::ActiveNormals)?)
    } else {
        None
    };
    let scale = warp.scale_factor;
    let fallback = warp.normal;
    warp_points(points, |pt| {
        let s = scalar_as_f64(scalars, pt) * scale;
        let n = normals.map_or(fallback, |na| vec3_at(na, pt));
        [n[0] * s, n[1] * s, n[2] * s]
    })
}

impl Filter<PolyData> for WarpByScalar {
    type Output = PolyData;

    fn execute(&self, input: &PolyData) -> Result<PolyData, Error> {
        let pts = scalar_warp_points(input.points(), input.point_data(), self)?;
        Ok(PolyData::new(
            pts,
            input.verts().clone(),
            input.lines().clone(),
            input.polys().clone(),
            input.strips().clone(),
        )?
        .with_point_data(input.point_data().clone())?
        .with_cell_data(input.cell_data().clone())?
        .with_field_data(input.field_data().clone()))
    }
}

impl Filter<UnstructuredGrid> for WarpByScalar {
    type Output = UnstructuredGrid;

    fn execute(&self, input: &UnstructuredGrid) -> Result<UnstructuredGrid, Error> {
        let pts = scalar_warp_points(input.points(), input.point_data(), self)?;
        Ok(UnstructuredGrid::new(pts, input.cells().clone(), Arc::from(input.types()))?
            .with_point_data(input.point_data().clone())?
            .with_cell_data(input.cell_data().clone())?
            .with_field_data(input.field_data().clone()))
    }
}

impl Filter<ImageData> for WarpByScalar {
    type Output = UnstructuredGrid;

    fn execute(&self, input: &ImageData) -> Result<UnstructuredGrid, Error> {
        let base = all_image_points_f64(input)?;
        let pts = scalar_warp_points(&base, input.point_data(), self)?;
        image_to_warped_ug(input, pts)
    }
}
