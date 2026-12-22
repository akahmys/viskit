//! General mesh processing filters: `TransformFilter`, `AppendDatasets`, `CleanPolyData`,
//! `Connectivity`, `Smooth` and `Decimate` (ADR-0046).

use std::collections::BTreeMap;
use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{
    Array, Attributes, CellArray, CellType, DataArray, ImageData, Points, PolyData,
    UnstructuredGrid,
};

use crate::gather::{gather_attributes, gather_points, len_f64};
use crate::grid::{ImageTopology, all_image_points_f64, mesh_point_xyz, poly_cells};
use crate::{Error, Filter};

/// Applies a 4×4 affine transformation matrix to dataset points (ADR-0046).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransformFilter {
    matrix: [[f64; 4]; 4],
}

impl TransformFilter {
    /// Creates a transform filter from a row-major 4×4 matrix.
    ///
    /// # Errors
    ///
    /// [`Error::NonFinitePlane`] if any matrix entry is not finite.
    pub fn new(matrix: [[f64; 4]; 4]) -> Result<Self, Error> {
        if !matrix.iter().flatten().all(|c| c.is_finite()) {
            return Err(Error::NonFinitePlane);
        }
        Ok(Self { matrix })
    }

    fn apply(&self, p: [f64; 3]) -> [f64; 3] {
        let m = self.matrix;
        [
            m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2] + m[0][3],
            m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2] + m[1][3],
            m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2] + m[2][3],
        ]
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "transformed F32 points preserve input Float32 precision (ADR-0003)"
)]
fn to_f32(v: f64) -> f32 {
    v as f32
}

fn transform_points(points: &Points, tf: &TransformFilter) -> Result<Points, Error> {
    let data = match points.data() {
        DataArray::F32(src) => {
            let mut out = vec![0.0_f32; src.len()];
            out.par_chunks_exact_mut(3).enumerate().for_each(|(i, dst)| {
                let b = i * 3;
                let r = tf.apply([f64::from(src[b]), f64::from(src[b + 1]), f64::from(src[b + 2])]);
                dst[0] = to_f32(r[0]);
                dst[1] = to_f32(r[1]);
                dst[2] = to_f32(r[2]);
            });
            DataArray::F32(Arc::from(out))
        }
        DataArray::F64(src) => {
            let mut out = vec![0.0_f64; src.len()];
            out.par_chunks_exact_mut(3).enumerate().for_each(|(i, dst)| {
                let b = i * 3;
                let r = tf.apply([src[b], src[b + 1], src[b + 2]]);
                dst.copy_from_slice(&r);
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

impl Filter<PolyData> for TransformFilter {
    type Output = PolyData;

    fn execute(&self, input: &PolyData) -> Result<PolyData, Error> {
        let pts = transform_points(input.points(), self)?;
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

impl Filter<UnstructuredGrid> for TransformFilter {
    type Output = UnstructuredGrid;

    fn execute(&self, input: &UnstructuredGrid) -> Result<UnstructuredGrid, Error> {
        let pts = transform_points(input.points(), self)?;
        Ok(UnstructuredGrid::new(pts, input.cells().clone(), Arc::from(input.types()))?
            .with_point_data(input.point_data().clone())?
            .with_cell_data(input.cell_data().clone())?
            .with_field_data(input.field_data().clone()))
    }
}

impl Filter<ImageData> for TransformFilter {
    type Output = UnstructuredGrid;

    fn execute(&self, input: &ImageData) -> Result<UnstructuredGrid, Error> {
        let base = all_image_points_f64(input)?;
        let pts = transform_points(&base, self)?;
        let n_cells = input.n_cells();
        let (cells, types) = if n_cells == 0 {
            (CellArray::empty(), Arc::from([]))
        } else {
            let topo = ImageTopology::from_dimensions(input.dimensions());
            let mut offsets = Vec::with_capacity(n_cells + 1);
            let mut conn = Vec::with_capacity(n_cells * topo.n_corners);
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
        Ok(UnstructuredGrid::new(pts, cells, types)?
            .with_point_data(input.point_data().clone())?
            .with_cell_data(input.cell_data().clone())?
            .with_field_data(input.field_data().clone()))
    }
}

/// Concatenates multiple [`PolyData`] or [`UnstructuredGrid`] datasets into one (ADR-0046).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AppendDatasets;

impl AppendDatasets {
    /// Creates a dataset-appending filter.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

fn append_cell_arrays(arrays: &[(&CellArray, i64)]) -> Result<CellArray, Error> {
    let mut offsets = vec![0_i64];
    let mut conn = Vec::new();
    for &(ca, pt_offset) in arrays {
        for cell in ca.iter() {
            for &id in cell {
                conn.push(id + pt_offset);
            }
            offsets.push(i64::try_from(conn.len()).unwrap_or(i64::MAX));
        }
    }
    Ok(CellArray::new(Arc::from(offsets), Arc::from(conn))?)
}

impl Filter<Vec<PolyData>> for AppendDatasets {
    type Output = PolyData;

    fn execute(&self, inputs: &Vec<PolyData>) -> Result<PolyData, Error> {
        let mut flat_pts = Vec::new();
        let mut pt_offsets = Vec::with_capacity(inputs.len());
        let mut cur = 0_i64;
        for poly in inputs {
            pt_offsets.push(cur);
            for i in 0..poly.n_points() {
                flat_pts.extend_from_slice(&mesh_point_xyz(poly.points(), i));
            }
            cur += i64::try_from(poly.n_points()).unwrap_or(i64::MAX);
        }
        let v_refs: Vec<(&CellArray, i64)> =
            inputs.iter().zip(&pt_offsets).map(|(p, &o)| (p.verts(), o)).collect();
        let l_refs: Vec<(&CellArray, i64)> =
            inputs.iter().zip(&pt_offsets).map(|(p, &o)| (p.lines(), o)).collect();
        let p_refs: Vec<(&CellArray, i64)> =
            inputs.iter().zip(&pt_offsets).map(|(p, &o)| (p.polys(), o)).collect();
        let s_refs: Vec<(&CellArray, i64)> =
            inputs.iter().zip(&pt_offsets).map(|(p, &o)| (p.strips(), o)).collect();
        let points = Points::new(DataArray::F64(Arc::from(flat_pts)))?;
        let poly = PolyData::new(
            points,
            append_cell_arrays(&v_refs)?,
            append_cell_arrays(&l_refs)?,
            append_cell_arrays(&p_refs)?,
            append_cell_arrays(&s_refs)?,
        )?;
        Ok(match inputs.first() {
            Some(first) => poly.with_field_data(first.field_data().clone()),
            None => poly,
        })
    }
}

impl Filter<Vec<UnstructuredGrid>> for AppendDatasets {
    type Output = UnstructuredGrid;

    fn execute(&self, inputs: &Vec<UnstructuredGrid>) -> Result<UnstructuredGrid, Error> {
        let mut flat_pts = Vec::new();
        let mut c_refs = Vec::with_capacity(inputs.len());
        let mut types: Vec<CellType> = Vec::new();
        let mut cur = 0_i64;
        for grid in inputs {
            c_refs.push((grid.cells(), cur));
            types.extend_from_slice(grid.types());
            for i in 0..grid.n_points() {
                flat_pts.extend_from_slice(&mesh_point_xyz(grid.points(), i));
            }
            cur += i64::try_from(grid.n_points()).unwrap_or(i64::MAX);
        }
        let points = Points::new(DataArray::F64(Arc::from(flat_pts)))?;
        let grid = UnstructuredGrid::new(points, append_cell_arrays(&c_refs)?, Arc::from(types))?;
        Ok(match inputs.first() {
            Some(first) => grid.with_field_data(first.field_data().clone()),
            None => grid,
        })
    }
}

/// Merges duplicate points within `tolerance` via deterministic quantized grid bucketing and
/// drops degenerate cells (ADR-0046).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CleanPolyData {
    tolerance: f64,
}

impl Default for CleanPolyData {
    fn default() -> Self {
        Self::new()
    }
}

impl CleanPolyData {
    /// Creates a cleaning filter with default tolerance `1e-9`.
    #[must_use]
    pub const fn new() -> Self {
        Self { tolerance: 1e-9 }
    }

    /// Sets the merge tolerance (must be finite and `>= 0.0`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidTolerance`] if `tolerance` is non-finite or negative.
    pub fn tolerance(mut self, tolerance: f64) -> Result<Self, Error> {
        if !tolerance.is_finite() || tolerance < 0.0 {
            return Err(Error::InvalidTolerance(tolerance));
        }
        self.tolerance = tolerance;
        Ok(self)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "quantized spatial bucket coordinate fits in i64 for finite points"
)]
fn quantize_point(p: [f64; 3], tol: f64) -> [i64; 3] {
    if tol == 0.0 {
        [p[0].to_bits().cast_signed(), p[1].to_bits().cast_signed(), p[2].to_bits().cast_signed()]
    } else {
        [(p[0] / tol).round() as i64, (p[1] / tol).round() as i64, (p[2] / tol).round() as i64]
    }
}

fn remap_bucket(
    ca: &CellArray,
    remap: &[i64],
    min_unique: usize,
    cell_base: usize,
    kept_cells: &mut Vec<usize>,
) -> Result<CellArray, Error> {
    let mut offsets = vec![0_i64];
    let mut conn = Vec::new();
    for (local_id, cell) in ca.iter().enumerate() {
        let mut mapped = Vec::with_capacity(cell.len());
        for &id in cell {
            if let Ok(p) = usize::try_from(id) {
                let np = remap[p];
                if mapped.last().copied() != Some(np) {
                    mapped.push(np);
                }
            }
        }
        if min_unique >= 3 && mapped.len() >= 2 && mapped.first() == mapped.last() {
            mapped.pop();
        }
        if mapped.len() >= min_unique {
            conn.extend_from_slice(&mapped);
            offsets.push(i64::try_from(conn.len()).unwrap_or(i64::MAX));
            kept_cells.push(cell_base + local_id);
        }
    }
    Ok(CellArray::new(Arc::from(offsets), Arc::from(conn))?)
}

impl Filter<PolyData> for CleanPolyData {
    type Output = PolyData;

    fn execute(&self, input: &PolyData) -> Result<PolyData, Error> {
        let mut buckets: BTreeMap<[i64; 3], i64> = BTreeMap::new();
        let mut kept_points = Vec::new();
        let mut remap = vec![0_i64; input.n_points()];
        for (i, slot) in remap.iter_mut().enumerate() {
            let key = quantize_point(mesh_point_xyz(input.points(), i), self.tolerance);
            if let Some(&id) = buckets.get(&key) {
                *slot = id;
            } else {
                let id = i64::try_from(kept_points.len()).unwrap_or(i64::MAX);
                buckets.insert(key, id);
                kept_points.push(i);
                *slot = id;
            }
        }
        let n_v = input.verts().len();
        let n_l = input.lines().len();
        let n_p = input.polys().len();
        let mut kept_cells = Vec::new();
        let verts = remap_bucket(input.verts(), &remap, 1, 0, &mut kept_cells)?;
        let lines = remap_bucket(input.lines(), &remap, 2, n_v, &mut kept_cells)?;
        let polys = remap_bucket(input.polys(), &remap, 3, n_v + n_l, &mut kept_cells)?;
        let strips = remap_bucket(input.strips(), &remap, 3, n_v + n_l + n_p, &mut kept_cells)?;
        let points = gather_points(input.points(), &kept_points)?;
        let pd = gather_attributes(input.point_data(), &kept_points)?;
        let cd = gather_attributes(input.cell_data(), &kept_cells)?;
        Ok(PolyData::new(points, verts, lines, polys, strips)?
            .with_point_data(pd)?
            .with_cell_data(cd)?
            .with_field_data(input.field_data().clone()))
    }
}

/// Labels connected components with `"RegionId"` (`I32`) on `point_data` and `cell_data`
/// using an explicit BFS stack (ADR-0046).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Connectivity;

impl Connectivity {
    /// Creates a connected-component labelling filter.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

fn label_components(n_points: usize, cells: &[&[i64]]) -> (Vec<i32>, Vec<i32>) {
    let mut pt_cells: Vec<Vec<usize>> = vec![Vec::new(); n_points];
    for (cid, cell) in cells.iter().enumerate() {
        for &id in *cell {
            if let Ok(p) = usize::try_from(id) {
                pt_cells[p].push(cid);
            }
        }
    }
    let mut cell_region = vec![-1_i32; cells.len()];
    let mut pt_region = vec![-1_i32; n_points];
    let mut next_region = 0_i32;
    let mut stack = Vec::new();
    for start in 0..cells.len() {
        if cell_region[start] >= 0 {
            continue;
        }
        cell_region[start] = next_region;
        stack.push(start);
        while let Some(cid) = stack.pop() {
            for &id in cells[cid] {
                if let Ok(p) = usize::try_from(id) {
                    // Every cell through a point lies in one region, so its label is
                    // the same whichever of them reaches it.
                    pt_region[p] = next_region;
                    for &nbr in &pt_cells[p] {
                        if cell_region[nbr] < 0 {
                            cell_region[nbr] = next_region;
                            stack.push(nbr);
                        }
                    }
                }
            }
        }
        next_region += 1;
    }
    (pt_region, cell_region)
}

fn with_region_id(existing: &Attributes, ids: Vec<i32>) -> Result<Attributes, Error> {
    let mut out = existing.clone();
    out.push(Array::new("RegionId", 1, DataArray::I32(Arc::from(ids)))?);
    Ok(out)
}

impl Filter<PolyData> for Connectivity {
    type Output = PolyData;

    fn execute(&self, input: &PolyData) -> Result<PolyData, Error> {
        let cells = poly_cells(input);
        let slices: Vec<&[i64]> = cells.iter().map(|c| c.points).collect();
        let (pt_r, cell_r) = label_components(input.n_points(), &slices);
        Ok(PolyData::new(
            input.points().clone(),
            input.verts().clone(),
            input.lines().clone(),
            input.polys().clone(),
            input.strips().clone(),
        )?
        .with_point_data(with_region_id(input.point_data(), pt_r)?)?
        .with_cell_data(with_region_id(input.cell_data(), cell_r)?)?
        .with_field_data(input.field_data().clone()))
    }
}

impl Filter<UnstructuredGrid> for Connectivity {
    type Output = UnstructuredGrid;

    fn execute(&self, input: &UnstructuredGrid) -> Result<UnstructuredGrid, Error> {
        let slices: Vec<&[i64]> = input.cells().iter().collect();
        let (pt_r, cell_r) = label_components(input.n_points(), &slices);
        Ok(UnstructuredGrid::new(
            input.points().clone(),
            input.cells().clone(),
            Arc::from(input.types()),
        )?
        .with_point_data(with_region_id(input.point_data(), pt_r)?)?
        .with_cell_data(with_region_id(input.cell_data(), cell_r)?)?
        .with_field_data(input.field_data().clone()))
    }
}

/// Iterative Laplacian vertex smoothing over [`PolyData`] (ADR-0046).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Smooth {
    iterations: usize,
    relaxation: f64,
}

impl Smooth {
    /// Creates a Laplacian smoother with `iterations` and `relaxation` in `(0, 1]`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidRelaxation`] if `relaxation` is non-finite or outside `[0.0, 1.0]`.
    pub fn new(iterations: usize, relaxation: f64) -> Result<Self, Error> {
        if !relaxation.is_finite() || !(0.0..=1.0).contains(&relaxation) {
            return Err(Error::InvalidRelaxation(relaxation));
        }
        Ok(Self { iterations, relaxation })
    }
}

fn poly_vertex_neighbors(n: usize, polys: &CellArray) -> Vec<Vec<usize>> {
    let mut neighbors: Vec<Vec<usize>> = vec![Vec::new(); n];
    for cell in polys.iter() {
        let m = cell.len();
        if m < 2 {
            continue;
        }
        for i in 0..m {
            if let (Ok(u), Ok(v)) = (usize::try_from(cell[i]), usize::try_from(cell[(i + 1) % m]))
                && u != v
            {
                neighbors[u].push(v);
                neighbors[v].push(u);
            }
        }
    }
    for nbrs in &mut neighbors {
        nbrs.sort_unstable();
        nbrs.dedup();
    }
    neighbors
}

impl Filter<PolyData> for Smooth {
    type Output = PolyData;

    fn execute(&self, input: &PolyData) -> Result<PolyData, Error> {
        let n = input.n_points();
        let neighbors = poly_vertex_neighbors(n, input.polys());
        let mut cur: Vec<[f64; 3]> = (0..n).map(|i| mesh_point_xyz(input.points(), i)).collect();
        let mut next = cur.clone();
        for _ in 0..self.iterations {
            next.par_iter_mut().enumerate().for_each(|(i, dst)| {
                let nbrs = &neighbors[i];
                if nbrs.is_empty() {
                    *dst = cur[i];
                    return;
                }
                let mut avg = [0.0_f64; 3];
                for &j in nbrs {
                    avg[0] += cur[j][0];
                    avg[1] += cur[j][1];
                    avg[2] += cur[j][2];
                }
                let inv = 1.0 / len_f64(nbrs.len());
                for a in 0..3 {
                    dst[a] = cur[i][a] + self.relaxation * (avg[a] * inv - cur[i][a]);
                }
            });
            std::mem::swap(&mut cur, &mut next);
        }
        let flat: Vec<f64> = cur.into_iter().flatten().collect();
        Ok(PolyData::new(
            Points::new(DataArray::F64(Arc::from(flat)))?,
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

/// Deterministic vertex-clustering mesh decimation over [`PolyData`] (ADR-0046).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decimate {
    divisions: [usize; 3],
}

impl Decimate {
    /// Creates a vertex-clustering decimator with `divisions` cells along each bounding-box axis.
    ///
    /// # Errors
    ///
    /// [`Error::NotThreeDimensional`] if any division count is zero.
    pub fn new(divisions: [usize; 3]) -> Result<Self, Error> {
        if divisions.contains(&0) {
            return Err(Error::NotThreeDimensional(divisions));
        }
        Ok(Self { divisions })
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped grid cell index in 0..div fits in usize"
)]
fn cluster_key(p: [f64; 3], lo: [f64; 3], span: [f64; 3], divs: [usize; 3]) -> [usize; 3] {
    std::array::from_fn(|a| {
        if span[a] <= 0.0 || divs[a] <= 1 {
            0
        } else {
            let t = ((p[a] - lo[a]) / span[a]).clamp(0.0, 1.0);
            // t is clamped to 0..=1, so the index is at most divs - 1.
            (t * len_f64(divs[a] - 1)).round() as usize
        }
    })
}

fn points_bounds(points: &Points, n: usize) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for i in 0..n {
        let p = mesh_point_xyz(points, i);
        for a in 0..3 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    (lo, [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]])
}

impl Filter<PolyData> for Decimate {
    type Output = PolyData;

    fn execute(&self, input: &PolyData) -> Result<PolyData, Error> {
        let n = input.n_points();
        let (lo, span) = points_bounds(input.points(), n);
        let mut clusters: BTreeMap<[usize; 3], (i64, [f64; 3], usize, usize)> = BTreeMap::new();
        let mut remap = vec![0_i64; n];
        for (i, slot) in remap.iter_mut().enumerate() {
            let p = mesh_point_xyz(input.points(), i);
            let key = cluster_key(p, lo, span, self.divisions);
            if let Some(entry) = clusters.get_mut(&key) {
                *slot = entry.0;
                entry.1[0] += p[0];
                entry.1[1] += p[1];
                entry.1[2] += p[2];
                entry.2 += 1;
            } else {
                let id = i64::try_from(clusters.len()).unwrap_or(i64::MAX);
                clusters.insert(key, (id, p, 1, i));
                *slot = id;
            }
        }
        let mut coords = vec![0.0_f64; clusters.len() * 3];
        let mut rep_pts = vec![0_usize; clusters.len()];
        for (id, sum, count, rep) in clusters.into_values() {
            let idx = usize::try_from(id).unwrap_or(0);
            let inv = 1.0 / len_f64(count);
            coords[idx * 3] = sum[0] * inv;
            coords[idx * 3 + 1] = sum[1] * inv;
            coords[idx * 3 + 2] = sum[2] * inv;
            rep_pts[idx] = rep;
        }
        let mut kept_cells = Vec::new();
        let poly_base = input.verts().len() + input.lines().len();
        let polys = remap_bucket(input.polys(), &remap, 3, poly_base, &mut kept_cells)?;
        let points = Points::new(DataArray::F64(Arc::from(coords)))?;
        let pd = gather_attributes(input.point_data(), &rep_pts)?;
        let cd = gather_attributes(input.cell_data(), &kept_cells)?;
        Ok(PolyData::new(
            points,
            CellArray::empty(),
            CellArray::empty(),
            polys,
            CellArray::empty(),
        )?
        .with_point_data(pd)?
        .with_cell_data(cd)?
        .with_field_data(input.field_data().clone()))
    }
}
