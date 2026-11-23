//! `Clip`: half-space and point-scalar clipping over `ImageData`, `UnstructuredGrid` and
//! `PolyData` (ADR-0032).

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{
    Association, Attributes, CellArray, CellType, DataArray, ImageData, Points, PolyData,
    UnstructuredGrid,
};

use crate::clip_cells::{
    CellClipCtx, ClipKey, ClippedCell, HEX_IN_QUADS, WEDGE_IN_QUADS, clip_single_cell,
};
use crate::gather::{
    WeightedSample, blend_attributes, blend_data_array, gather_attributes, len_f64, resolve_scalar,
    scalar_as_f64,
};
use crate::grid::{ImageTopology, IndexedCell, image_points_f64, mesh_distances};
use crate::marching_cubes::VOXEL_TO_HEX;
use crate::{Error, Filter, Plane, ScalarSource};

#[derive(Debug, Clone, PartialEq)]
enum ClipMode {
    Plane(Plane),
    Scalar { source: ScalarSource, value: f64 },
}

/// Extracts the kept half-space or scalar-threshold region of a dataset (ADR-0032).
///
/// With `invert(false)` (default), vertices satisfy `d >= 0` (for [`Clip::plane`]) or
/// `s >= value` (for [`Clip::scalar`]); with `invert(true)`, the opposite open half-space
/// (`all <= 0` with at least one `< 0`, dropping all-boundary cells) is extracted so both
/// halves partition space without overlap.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    mode: ClipMode,
    invert: bool,
}

impl Clip {
    /// Clips against an oriented [`Plane`], keeping points with `signed_distance >= 0.0` by
    /// default.
    #[must_use]
    pub fn plane(plane: Plane) -> Self {
        Self { mode: ClipMode::Plane(plane), invert: false }
    }

    /// Clips against a single-component `Point` scalar array selected by `source` at `value`,
    /// keeping points with `s >= value` by default.
    ///
    /// # Errors
    ///
    /// [`Error::UnsupportedAssociation`] if `source` selects cell data, and
    /// [`Error::NonFiniteClipValue`] if `value` is `NaN` or infinite.
    pub fn scalar(source: ScalarSource, value: f64) -> Result<Self, Error> {
        let association = match &source {
            ScalarSource::Active(assoc) | ScalarSource::Named(assoc, _) => *assoc,
        };
        if matches!(association, Association::Cell) {
            return Err(Error::UnsupportedAssociation { filter: "Clip", association });
        }
        if !value.is_finite() {
            return Err(Error::NonFiniteClipValue(value));
        }
        Ok(Self { mode: ClipMode::Scalar { source, value }, invert: false })
    }

    /// Flips which side of the clip surface is retained (default: `false`).
    #[must_use]
    pub fn invert(mut self, invert: bool) -> Self {
        self.invert = invert;
        self
    }
}

impl Filter<ImageData> for Clip {
    type Output = UnstructuredGrid;

    fn execute(&self, input: &ImageData) -> Result<UnstructuredGrid, Error> {
        clip_image_data(input, self)
    }
}

impl Filter<UnstructuredGrid> for Clip {
    type Output = UnstructuredGrid;

    fn execute(&self, input: &UnstructuredGrid) -> Result<UnstructuredGrid, Error> {
        clip_unstructured(input, self)
    }
}

impl Filter<PolyData> for Clip {
    type Output = PolyData;

    fn execute(&self, input: &PolyData) -> Result<PolyData, Error> {
        clip_polydata(input, self)
    }
}

const CHUNK_SIZE: usize = 256;
const FLIPPED_VOXEL_TO_HEX: [usize; 8] = [4, 5, 7, 6, 0, 1, 3, 2];

fn eval_clip_values(
    clip: &Clip,
    points: &Points,
    point_data: &Attributes,
) -> Result<Vec<f64>, Error> {
    match &clip.mode {
        ClipMode::Plane(plane) => Ok(mesh_distances(points, plane)),
        ClipMode::Scalar { source, value } => {
            let empty_cell = Attributes::new();
            let (_, data) = resolve_scalar(point_data, &empty_cell, source)?;
            Ok((0..points.len()).into_par_iter().map(|i| scalar_as_f64(data, i) - *value).collect())
        }
    }
}

fn empty_ug(
    point_data: &Attributes,
    cell_data: &Attributes,
    field_data: &Attributes,
) -> Result<UnstructuredGrid, Error> {
    let pts = Points::new(DataArray::F64(Arc::from([])))?;
    let pd = gather_attributes(point_data, &[])?;
    let cd = gather_attributes(cell_data, &[])?;
    Ok(UnstructuredGrid::new(pts, CellArray::empty(), Arc::from([]))?
        .with_point_data(pd)?
        .with_cell_data(cd)?
        .with_field_data(field_data.clone()))
}

fn clip_image_data(image: &ImageData, clip: &Clip) -> Result<UnstructuredGrid, Error> {
    if image.n_points() == 0 {
        let pts = Points::new(DataArray::F64(Arc::from([])))?;
        let _ = eval_clip_values(clip, &pts, image.point_data())?;
        return empty_ug(image.point_data(), image.cell_data(), image.field_data());
    }
    let pt_ids: Vec<usize> = (0..image.n_points()).collect();
    let points = image_points_f64(image, &pt_ids)?;
    let dims = image.dimensions();
    let topo = ImageTopology::from_dimensions(dims);
    let sp = image.spacing();
    let is_3d = dims[0] >= 2 && dims[1] >= 2 && dims[2] >= 2;
    let flip = sp[0].is_sign_negative() ^ sp[1].is_sign_negative() ^ sp[2].is_sign_negative();
    let perm = if flip { FLIPPED_VOXEL_TO_HEX } else { VOXEL_TO_HEX };
    let n_cells = image.n_cells();
    let stride = topo.corners(0).1;
    let mut flat = Vec::with_capacity(n_cells * stride);
    for c in 0..n_cells {
        let (corners, len) = topo.corners(c);
        if is_3d {
            for &idx in &perm {
                flat.push(i64::try_from(corners[idx]).unwrap_or(i64::MAX));
            }
        } else {
            for &pt in &corners[..len] {
                flat.push(i64::try_from(pt).unwrap_or(i64::MAX));
            }
        }
    }
    let out_type = if is_3d { CellType::Hexahedron } else { topo.cell_type() };
    let cells: Vec<IndexedCell<'_>> = flat
        .chunks_exact(stride)
        .map(|pts| IndexedCell { cell_type: out_type, points: pts })
        .collect();
    clip_to_unstructured(
        &points,
        image.point_data(),
        image.cell_data(),
        image.field_data(),
        &cells,
        clip,
    )
}

fn clip_unstructured(input: &UnstructuredGrid, clip: &Clip) -> Result<UnstructuredGrid, Error> {
    let mut cells = Vec::with_capacity(input.n_cells());
    for (idx, &cell_type) in input.types().iter().enumerate() {
        cells.push(IndexedCell { cell_type, points: input.cells().cell(idx).unwrap_or(&[]) });
    }
    clip_to_unstructured(
        input.points(),
        input.point_data(),
        input.cell_data(),
        input.field_data(),
        &cells,
        clip,
    )
}

fn clip_polydata(input: &PolyData, clip: &Clip) -> Result<PolyData, Error> {
    let mut cells = Vec::with_capacity(input.n_cells());
    for c in input.verts().iter() {
        cells.push(IndexedCell { cell_type: CellType::PolyVertex, points: c });
    }
    for c in input.lines().iter() {
        cells.push(IndexedCell { cell_type: CellType::PolyLine, points: c });
    }
    for c in input.polys().iter() {
        cells.push(IndexedCell { cell_type: CellType::Polygon, points: c });
    }
    for c in input.strips().iter() {
        cells.push(IndexedCell { cell_type: CellType::TriangleStrip, points: c });
    }
    clip_to_polydata(input, &cells, clip)
}

fn clip_cell_chunk(
    base_id: usize,
    cells: &[IndexedCell<'_>],
    raw_values: &[f64],
    invert: bool,
    points: &Points,
) -> Vec<(usize, ClippedCell)> {
    let mut out = Vec::new();
    let mut scratch = Vec::with_capacity(8);
    for (local, cell) in cells.iter().enumerate() {
        scratch.clear();
        for &raw in cell.points {
            scratch.push(usize::try_from(raw).unwrap_or(0));
        }
        let mut ctx = CellClipCtx {
            cell_id: base_id + local,
            raw_values,
            invert,
            centroid_s: 0.0,
            points,
            out: &mut out,
        };
        clip_single_cell(&mut ctx, cell.cell_type, &scratch);
    }
    out
}

fn run_clip_chunks(
    cells: &[IndexedCell<'_>],
    raw_values: &[f64],
    invert: bool,
    points: &Points,
) -> (Vec<Vec<(usize, ClippedCell)>>, Vec<ClipKey>) {
    let chunks: Vec<Vec<(usize, ClippedCell)>> = cells
        .par_chunks(CHUNK_SIZE)
        .enumerate()
        .map(|(chunk_idx, slice)| {
            clip_cell_chunk(chunk_idx * CHUNK_SIZE, slice, raw_values, invert, points)
        })
        .collect();
    let mut keys = Vec::new();
    for chunk in &chunks {
        for (_, cell) in chunk {
            keys.extend_from_slice(&cell.keys);
        }
    }
    keys.sort_unstable();
    keys.dedup();
    (chunks, keys)
}

fn add_sample_weight(sample: &mut WeightedSample, pt: usize, weight: f64) {
    let count = usize::from(sample.count);
    for i in 0..count {
        if sample.terms[i].0 == pt {
            sample.terms[i].1 += weight;
            return;
        }
    }
    if let Some(slot) = sample.terms.get_mut(count) {
        *slot = (pt, weight);
        sample.count = u8::try_from(count + 1).unwrap_or(8);
    }
}

fn centroid_sample(pts: &[i64]) -> WeightedSample {
    let mut sample = WeightedSample { count: 0, terms: [(0, 0.0); 8] };
    let w = 1.0 / len_f64(pts.len());
    for &raw in pts {
        add_sample_weight(&mut sample, usize::try_from(raw).unwrap_or(0), w);
    }
    sample
}

fn frustum_quad_and_apex(cell: &IndexedCell<'_>, fi: u8) -> ([usize; 4], Option<usize>) {
    let pt = |i: usize| usize::try_from(cell.points[i]).unwrap_or(0);
    match cell.cell_type {
        CellType::Pyramid => ([pt(0), pt(1), pt(2), pt(3)], Some(pt(4))),
        CellType::Wedge => (WEDGE_IN_QUADS[usize::from(fi)].map(pt), None),
        CellType::Voxel => {
            let mapped = VOXEL_TO_HEX.map(pt);
            (HEX_IN_QUADS[usize::from(fi)].map(|i| mapped[i]), None)
        }
        CellType::Hexahedron => (HEX_IN_QUADS[usize::from(fi)].map(pt), None),
        CellType::Vertex
        | CellType::PolyVertex
        | CellType::Line
        | CellType::PolyLine
        | CellType::Triangle
        | CellType::TriangleStrip
        | CellType::Polygon
        | CellType::Pixel
        | CellType::Quad
        | CellType::Tetra => ([0; 4], None),
    }
}

fn build_frustum_sample(
    cell: &IndexedCell<'_>,
    fi: u8,
    raw_values: &[f64],
    invert: bool,
) -> WeightedSample {
    let s = |p: usize| if invert { -raw_values[p] } else { raw_values[p] };
    let (q_pts, apex_id) = frustum_quad_and_apex(cell, fi);
    let mean_raw: f64 =
        cell.points.iter().map(|&r| s(usize::try_from(r).unwrap_or(0))).sum::<f64>()
            / len_f64(cell.points.len());
    let s_ap = apex_id.map_or(mean_raw, s);
    let mut sample = WeightedSample { count: 0, terms: [(0, 0.0); 8] };
    let mut ap_weight = 0.0_f64;
    for qp in q_pts {
        let sq = s(qp);
        let alpha = if sq <= 0.0 { 0.0 } else { (-sq / (s_ap - sq)).clamp(0.0, 1.0) };
        add_sample_weight(&mut sample, qp, 0.25 * (1.0 - alpha));
        ap_weight += 0.25 * alpha;
    }
    if let Some(aid) = apex_id {
        add_sample_weight(&mut sample, aid, ap_weight);
    } else {
        let w = ap_weight / len_f64(cell.points.len());
        for &r in cell.points {
            add_sample_weight(&mut sample, usize::try_from(r).unwrap_or(0), w);
        }
    }
    sample
}

fn build_key_sample(
    key: ClipKey,
    cells: &[IndexedCell<'_>],
    raw_values: &[f64],
    invert: bool,
) -> WeightedSample {
    match key {
        ClipKey::Point(p) => WeightedSample::point(p),
        ClipKey::Edge(p0, p1) => {
            let t = -raw_values[p0] / (raw_values[p1] - raw_values[p0]);
            WeightedSample::edge(p0, p1, t)
        }
        ClipKey::Centroid(cid) => centroid_sample(cells[cid].points),
        ClipKey::CentroidEdge(cid, p) => {
            let pts = cells[cid].points;
            let rc: f64 =
                pts.iter().map(|&r| raw_values[usize::try_from(r).unwrap_or(0)]).sum::<f64>()
                    / len_f64(pts.len());
            let t = -raw_values[p] / (rc - raw_values[p]);
            let mut sample = WeightedSample::point(p);
            sample.terms[0].1 = 1.0 - t;
            let w = t / len_f64(pts.len());
            for &r in pts {
                add_sample_weight(&mut sample, usize::try_from(r).unwrap_or(0), w);
            }
            sample
        }
        ClipKey::FrustumTop(cid, fi) => build_frustum_sample(&cells[cid], fi, raw_values, invert),
    }
}

fn build_clip_samples(
    keys: &[ClipKey],
    cells: &[IndexedCell<'_>],
    raw_values: &[f64],
    invert: bool,
) -> Vec<WeightedSample> {
    keys.par_iter().map(|&key| build_key_sample(key, cells, raw_values, invert)).collect()
}

fn clip_to_unstructured(
    points: &Points,
    point_data: &Attributes,
    cell_data: &Attributes,
    field_data: &Attributes,
    cells: &[IndexedCell<'_>],
    clip: &Clip,
) -> Result<UnstructuredGrid, Error> {
    let raw_values = eval_clip_values(clip, points, point_data)?;
    let (chunks, keys) = run_clip_chunks(cells, &raw_values, clip.invert, points);
    let samples = build_clip_samples(&keys, cells, &raw_values, clip.invert);
    let total_cells: usize = chunks.iter().map(Vec::len).sum();
    let mut offsets = vec![0_i64];
    offsets.reserve(total_cells);
    let mut conn = Vec::new();
    let mut types = Vec::with_capacity(total_cells);
    let mut source_cells = Vec::with_capacity(total_cells);
    for chunk in chunks {
        for (cell_id, cell) in chunk {
            for k in cell.keys {
                let id = keys.binary_search(&k).unwrap_or_default();
                conn.push(i64::try_from(id).unwrap_or(i64::MAX));
            }
            offsets.push(i64::try_from(conn.len()).unwrap_or(i64::MAX));
            types.push(cell.cell_type);
            source_cells.push(cell_id);
        }
    }
    let out_pts = Points::new(blend_data_array(points.data(), 3, &samples))?;
    let out_pd = blend_attributes(point_data, &samples)?;
    let out_cd = gather_attributes(cell_data, &source_cells)?;
    let ca = CellArray::new(Arc::from(offsets), Arc::from(conn))?;
    Ok(UnstructuredGrid::new(out_pts, ca, Arc::from(types))?
        .with_point_data(out_pd)?
        .with_cell_data(out_cd)?
        .with_field_data(field_data.clone()))
}

#[derive(Default)]
struct PolyClipBuckets {
    vert_off: Vec<i64>,
    vert_conn: Vec<i64>,
    vert_cells: Vec<usize>,
    line_off: Vec<i64>,
    line_conn: Vec<i64>,
    line_cells: Vec<usize>,
    poly_off: Vec<i64>,
    poly_conn: Vec<i64>,
    poly_cells: Vec<usize>,
}

fn push_poly_bucket(
    off: &mut Vec<i64>,
    conn: &mut Vec<i64>,
    src: &mut Vec<usize>,
    keys: &[ClipKey],
    cell_keys: &[ClipKey],
    cell_id: usize,
) {
    if off.is_empty() {
        off.push(0);
    }
    for k in cell_keys {
        let id = keys.binary_search(k).unwrap_or_default();
        conn.push(i64::try_from(id).unwrap_or(i64::MAX));
    }
    off.push(i64::try_from(conn.len()).unwrap_or(i64::MAX));
    src.push(cell_id);
}

fn fill_poly_buckets(chunks: Vec<Vec<(usize, ClippedCell)>>, keys: &[ClipKey]) -> PolyClipBuckets {
    let mut b = PolyClipBuckets::default();
    for chunk in chunks {
        for (cell_id, cell) in chunk {
            match cell.cell_type {
                CellType::Vertex | CellType::PolyVertex => push_poly_bucket(
                    &mut b.vert_off,
                    &mut b.vert_conn,
                    &mut b.vert_cells,
                    keys,
                    &cell.keys,
                    cell_id,
                ),
                CellType::Line | CellType::PolyLine => push_poly_bucket(
                    &mut b.line_off,
                    &mut b.line_conn,
                    &mut b.line_cells,
                    keys,
                    &cell.keys,
                    cell_id,
                ),
                CellType::Triangle | CellType::Quad | CellType::Polygon => push_poly_bucket(
                    &mut b.poly_off,
                    &mut b.poly_conn,
                    &mut b.poly_cells,
                    keys,
                    &cell.keys,
                    cell_id,
                ),
                CellType::Pixel
                | CellType::TriangleStrip
                | CellType::Tetra
                | CellType::Voxel
                | CellType::Hexahedron
                | CellType::Wedge
                | CellType::Pyramid => {}
            }
        }
    }
    b
}

fn make_bucket_ca(off: Vec<i64>, conn: Vec<i64>) -> Result<CellArray, Error> {
    if conn.is_empty() {
        Ok(CellArray::empty())
    } else {
        Ok(CellArray::new(Arc::from(off), Arc::from(conn))?)
    }
}

fn clip_to_polydata(
    input: &PolyData,
    cells: &[IndexedCell<'_>],
    clip: &Clip,
) -> Result<PolyData, Error> {
    let raw_values = eval_clip_values(clip, input.points(), input.point_data())?;
    let (chunks, keys) = run_clip_chunks(cells, &raw_values, clip.invert, input.points());
    let samples = build_clip_samples(&keys, cells, &raw_values, clip.invert);
    let mut b = fill_poly_buckets(chunks, &keys);
    let mut source_cells =
        Vec::with_capacity(b.vert_cells.len() + b.line_cells.len() + b.poly_cells.len());
    source_cells.append(&mut b.vert_cells);
    source_cells.append(&mut b.line_cells);
    source_cells.append(&mut b.poly_cells);
    let out_pts = Points::new(blend_data_array(input.points().data(), 3, &samples))?;
    let out_pd = blend_attributes(input.point_data(), &samples)?;
    let out_cd = gather_attributes(input.cell_data(), &source_cells)?;
    Ok(PolyData::new(
        out_pts,
        make_bucket_ca(b.vert_off, b.vert_conn)?,
        make_bucket_ca(b.line_off, b.line_conn)?,
        make_bucket_ca(b.poly_off, b.poly_conn)?,
        CellArray::empty(),
    )?
    .with_point_data(out_pd)?
    .with_cell_data(out_cd)?
    .with_field_data(input.field_data().clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalar_constructor_refuses_cell_association_and_non_finite_values() {
        assert_eq!(
            Clip::scalar(ScalarSource::Active(Association::Cell), 0.0),
            Err(Error::UnsupportedAssociation { filter: "Clip", association: Association::Cell })
        );
        assert_eq!(
            Clip::scalar(ScalarSource::Named(Association::Cell, "s".to_owned()), 1.0),
            Err(Error::UnsupportedAssociation { filter: "Clip", association: Association::Cell })
        );
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let res = Clip::scalar(ScalarSource::Active(Association::Point), bad);
            if bad.is_nan() {
                assert!(matches!(res, Err(Error::NonFiniteClipValue(x)) if x.is_nan()));
            } else {
                assert_eq!(res, Err(Error::NonFiniteClipValue(bad)));
            }
        }
    }
}
