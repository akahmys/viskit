//! Deterministic parallel slicing across `UnstructuredGrid`, `PolyData`, and 0D–2D `ImageData`
//! cells (ADR-0031).

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{Attributes, CellArray, CellType, DataArray, Points, PolyData};

use crate::gather::{
    EdgeSample, gather_attributes, interpolate_attributes, interpolate_data_array,
};
use crate::marching_cubes::{
    CellTris, EDGES, PYRAMID_EDGES, PYRAMID_TABLE, TABLE, TETRA_EDGES, TETRA_TABLE, VOXEL_TO_HEX,
    WEDGE_EDGES, WEDGE_TABLE,
};
use crate::{Error, Plane};

/// Exact topological key for an intersected point or edge on an indexed mesh.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CutKey {
    Point(usize),
    Edge(usize, usize),
}

/// Borrowed cell slice passed into the indexed-mesh slicer.
pub(crate) struct IndexedCell<'a> {
    pub(crate) cell_type: CellType,
    pub(crate) points: &'a [i64],
}

/// Inputs required to construct a sliced [`PolyData`] from indexed cells.
pub(crate) struct SliceMeshInput<'a> {
    pub(crate) points: &'a Points,
    pub(crate) point_data: &'a Attributes,
    pub(crate) cell_data: &'a Attributes,
    pub(crate) field_data: &'a Attributes,
    pub(crate) cells: &'a [IndexedCell<'a>],
    pub(crate) plane: &'a Plane,
    pub(crate) offsets: &'a [f64],
}

struct ChunkCuts {
    verts: Vec<(usize, CutKey)>,
    lines: Vec<(usize, [CutKey; 2])>,
    tris: Vec<(usize, [CutKey; 3])>,
}

impl ChunkCuts {
    fn new() -> Self {
        Self { verts: Vec::new(), lines: Vec::new(), tris: Vec::new() }
    }
}

struct SliceEval<'a> {
    points: &'a Points,
    distances: &'a [f64],
    offset: f64,
}

#[derive(Default)]
struct OutputBuckets {
    vert_conn: Vec<i64>,
    vert_cells: Vec<usize>,
    line_conn: Vec<i64>,
    line_cells: Vec<usize>,
    poly_conn: Vec<i64>,
    poly_cells: Vec<usize>,
}

const CHUNK_SIZE: usize = 256;

/// Slices indexed cells along each signed distance offset of `plane` (ADR-0031).
pub(crate) fn slice_indexed_cells(input: &SliceMeshInput<'_>) -> Result<PolyData, Error> {
    let distances = mesh_distances(input.points, input.plane);
    let mut samples = Vec::new();
    let mut buckets = OutputBuckets::default();

    for &offset in input.offsets {
        let ctx = SliceEval { points: input.points, distances: &distances, offset };
        let chunks: Vec<ChunkCuts> = input
            .cells
            .par_chunks(CHUNK_SIZE)
            .enumerate()
            .map(|(chunk_idx, slice)| slice_cell_chunk(chunk_idx * CHUNK_SIZE, slice, &ctx))
            .collect();
        let keys = collect_cut_keys(&chunks);
        let base_vertex = samples.len();
        append_cut_samples(&keys, &distances, offset, &mut samples);
        remap_cut_buckets(&chunks, &keys, base_vertex, &mut buckets);
    }

    build_sliced_poly(input, &samples, buckets)
}

fn build_sliced_poly(
    input: &SliceMeshInput<'_>,
    samples: &[EdgeSample],
    mut buckets: OutputBuckets,
) -> Result<PolyData, Error> {
    let points = Points::new(interpolate_data_array(input.points.data(), 3, samples))?;
    let verts = uniform_cell_array(buckets.vert_cells.len(), 1, buckets.vert_conn)?;
    let lines = uniform_cell_array(buckets.line_cells.len(), 2, buckets.line_conn)?;
    let polys = uniform_cell_array(buckets.poly_cells.len(), 3, buckets.poly_conn)?;
    let point_data = interpolate_attributes(input.point_data, samples)?;
    let mut source_cells = Vec::with_capacity(
        buckets.vert_cells.len() + buckets.line_cells.len() + buckets.poly_cells.len(),
    );
    source_cells.append(&mut buckets.vert_cells);
    source_cells.append(&mut buckets.line_cells);
    source_cells.append(&mut buckets.poly_cells);
    let cell_data = gather_attributes(input.cell_data, &source_cells)?;
    Ok(PolyData::new(points, verts, lines, polys, CellArray::empty())?
        .with_point_data(point_data)?
        .with_cell_data(cell_data)?
        .with_field_data(input.field_data.clone()))
}

fn uniform_cell_array(
    count: usize,
    stride: usize,
    connectivity: Vec<i64>,
) -> Result<CellArray, Error> {
    let offsets: Vec<i64> =
        (0..=count).map(|i| i64::try_from(i * stride).unwrap_or(i64::MAX)).collect();
    Ok(CellArray::new(Arc::from(offsets), Arc::from(connectivity))?)
}

fn collect_cut_keys(chunks: &[ChunkCuts]) -> Vec<CutKey> {
    let mut keys = Vec::new();
    for chunk in chunks {
        for &(_, k) in &chunk.verts {
            keys.push(k);
        }
        for &(_, edge) in &chunk.lines {
            keys.extend_from_slice(&edge);
        }
        for &(_, tri) in &chunk.tris {
            keys.extend_from_slice(&tri);
        }
    }
    keys.sort_unstable();
    keys.dedup();
    keys
}

fn append_cut_samples(
    keys: &[CutKey],
    distances: &[f64],
    offset: f64,
    samples: &mut Vec<EdgeSample>,
) {
    let batch: Vec<EdgeSample> = keys
        .par_iter()
        .map(|&key| match key {
            CutKey::Point(p) => EdgeSample { p0: p, p1: p, t: 0.0 },
            CutKey::Edge(p0, p1) => EdgeSample { p0, p1, t: cut_edge_t(distances, offset, p0, p1) },
        })
        .collect();
    samples.extend_from_slice(&batch);
}

fn remap_cut_buckets(
    chunks: &[ChunkCuts],
    keys: &[CutKey],
    base_vertex: usize,
    buckets: &mut OutputBuckets,
) {
    let vid = |key: CutKey| -> i64 {
        let local = keys.binary_search(&key).unwrap_or_default();
        i64::try_from(base_vertex + local).unwrap_or(i64::MAX)
    };
    for chunk in chunks {
        for &(cell_id, k) in &chunk.verts {
            buckets.vert_conn.push(vid(k));
            buckets.vert_cells.push(cell_id);
        }
        for &(cell_id, line) in &chunk.lines {
            buckets.line_conn.extend_from_slice(&line.map(vid));
            buckets.line_cells.push(cell_id);
        }
        for &(cell_id, tri) in &chunk.tris {
            buckets.poly_conn.extend_from_slice(&tri.map(vid));
            buckets.poly_cells.push(cell_id);
        }
    }
}

fn slice_cell_chunk(base_id: usize, cells: &[IndexedCell<'_>], ctx: &SliceEval<'_>) -> ChunkCuts {
    let mut out = ChunkCuts::new();
    let mut scratch = Vec::with_capacity(8);
    for (local, cell) in cells.iter().enumerate() {
        scratch.clear();
        let mut all_finite = true;
        for &raw in cell.points {
            let idx = usize::try_from(raw).unwrap_or(0);
            if !ctx.distances[idx].is_finite() {
                all_finite = false;
                break;
            }
            scratch.push(idx);
        }
        if all_finite {
            slice_single_cell(base_id + local, cell.cell_type, &scratch, ctx, &mut out);
        }
    }
    out
}

fn slice_single_cell(
    cell_id: usize,
    cell_type: CellType,
    pts: &[usize],
    ctx: &SliceEval<'_>,
    out: &mut ChunkCuts,
) {
    match cell_type {
        CellType::Vertex | CellType::PolyVertex => {
            for &p in pts {
                if (ctx.distances[p] - ctx.offset) == 0.0 {
                    out.verts.push((cell_id, CutKey::Point(p)));
                }
            }
        }
        CellType::Line | CellType::PolyLine => slice_polyline_cell(cell_id, pts, ctx, out),
        CellType::Triangle | CellType::Quad | CellType::Polygon => {
            slice_polygon_loop(cell_id, pts, ctx, out);
        }
        CellType::Pixel => {
            slice_polygon_loop(cell_id, &[pts[0], pts[1], pts[3], pts[2]], ctx, out);
        }
        CellType::TriangleStrip => {
            for w in pts.windows(3) {
                slice_polygon_loop(cell_id, w, ctx, out);
            }
        }
        CellType::Tetra => emit_volume_cell(cell_id, pts, &TETRA_EDGES, &TETRA_TABLE, ctx, out),
        CellType::Pyramid => {
            emit_volume_cell(cell_id, pts, &PYRAMID_EDGES, &PYRAMID_TABLE, ctx, out)
        }
        CellType::Wedge => emit_volume_cell(cell_id, pts, &WEDGE_EDGES, &WEDGE_TABLE, ctx, out),
        CellType::Voxel => emit_volume_cell(cell_id, pts, &EDGES, &TABLE, ctx, out),
        CellType::Hexahedron => {
            let mapped = VOXEL_TO_HEX.map(|i| pts[i]);
            emit_volume_cell(cell_id, &mapped, &EDGES, &TABLE, ctx, out);
        }
    }
}

fn slice_polyline_cell(cell_id: usize, pts: &[usize], ctx: &SliceEval<'_>, out: &mut ChunkCuts) {
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if (ctx.distances[a] >= ctx.offset) != (ctx.distances[b] >= ctx.offset) {
            out.verts.push((cell_id, cut_edge_key(a, b, ctx.distances, ctx.offset)));
        }
    }
}

fn slice_polygon_loop(cell_id: usize, pts: &[usize], ctx: &SliceEval<'_>, out: &mut ChunkCuts) {
    let n = pts.len();
    let mut crossings = Vec::new();
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        if (ctx.distances[a] >= ctx.offset) != (ctx.distances[b] >= ctx.offset) {
            crossings.push(cut_edge_key(a, b, ctx.distances, ctx.offset));
        }
    }
    match crossings.as_slice() {
        [] | [_] => {}
        &[a, b] => {
            if a != b {
                out.lines.push((cell_id, [a, b]));
            }
        }
        many => emit_multi_crossing(cell_id, many, ctx, out),
    }
}

fn emit_multi_crossing(
    cell_id: usize,
    crossings: &[CutKey],
    ctx: &SliceEval<'_>,
    out: &mut ChunkCuts,
) {
    let positions: Vec<[f64; 3]> =
        crossings.iter().map(|&k| cut_key_pos(ctx.points, ctx.distances, ctx.offset, k)).collect();
    let (mut lo, mut hi) = (positions[0], positions[0]);
    for &p in &positions[1..] {
        for a in 0..3 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    let axis = (0..3).max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b]))).unwrap_or(0);
    let mut tagged: Vec<(f64, CutKey)> =
        crossings.iter().zip(&positions).map(|(&key, &p)| (p[axis], key)).collect();
    tagged.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    for &[(_, a), (_, b)] in tagged.as_chunks::<2>().0 {
        if a != b {
            out.lines.push((cell_id, [a, b]));
        }
    }
}

fn emit_volume_cell(
    cell_id: usize,
    pts: &[usize],
    edges: &[[u8; 2]],
    table: &[CellTris],
    ctx: &SliceEval<'_>,
    out: &mut ChunkCuts,
) {
    let mut mask = 0_usize;
    for (c, &pt) in pts.iter().enumerate() {
        if ctx.distances[pt] >= ctx.offset {
            mask |= 1_usize << c;
        }
    }
    let cell = &table[mask];
    for tri_idx in 0..usize::from(cell.count) {
        let e = cell.tris[tri_idx];
        let mut keys = [CutKey::Point(0); 3];
        for k in 0..3 {
            let [c0, c1] = edges[usize::from(e[k])];
            keys[k] =
                cut_edge_key(pts[usize::from(c0)], pts[usize::from(c1)], ctx.distances, ctx.offset);
        }
        if keys[0] != keys[1] && keys[1] != keys[2] && keys[2] != keys[0] {
            out.tris.push((cell_id, keys));
        }
    }
}

fn cut_edge_key(p0: usize, p1: usize, distances: &[f64], offset: f64) -> CutKey {
    let (lo, hi) = (p0.min(p1), p0.max(p1));
    let t = cut_edge_t(distances, offset, lo, hi);
    if t <= 0.0 {
        return CutKey::Point(lo);
    }
    if t >= 1.0 {
        return CutKey::Point(hi);
    }
    CutKey::Edge(lo, hi)
}

fn cut_edge_t(distances: &[f64], offset: f64, p0: usize, p1: usize) -> f64 {
    (offset - distances[p0]) / (distances[p1] - distances[p0])
}

fn cut_key_pos(points: &Points, distances: &[f64], offset: f64, key: CutKey) -> [f64; 3] {
    match key {
        CutKey::Point(p) => mesh_point_xyz(points, p),
        CutKey::Edge(p0, p1) => {
            let t = cut_edge_t(distances, offset, p0, p1);
            let a = mesh_point_xyz(points, p0);
            let b = mesh_point_xyz(points, p1);
            [0, 1, 2].map(|c| a[c] + t * (b[c] - a[c]))
        }
    }
}

pub(crate) fn mesh_point_xyz(points: &Points, index: usize) -> [f64; 3] {
    let b = index * 3;
    match points.data() {
        DataArray::F32(v) => [f64::from(v[b]), f64::from(v[b + 1]), f64::from(v[b + 2])],
        DataArray::F64(v) => [v[b], v[b + 1], v[b + 2]],
        DataArray::I8(_)
        | DataArray::I16(_)
        | DataArray::I32(_)
        | DataArray::I64(_)
        | DataArray::U8(_)
        | DataArray::U16(_)
        | DataArray::U32(_)
        | DataArray::U64(_) => {
            debug_assert!(false, "Points always holds F32 or F64");
            [0.0; 3]
        }
    }
}

pub(crate) fn mesh_distances(points: &Points, plane: &Plane) -> Vec<f64> {
    match points.data() {
        DataArray::F32(v) => v
            .par_chunks_exact(3)
            .map(|p| plane.signed_distance([f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]))
            .collect(),
        DataArray::F64(v) => {
            v.par_chunks_exact(3).map(|p| plane.signed_distance([p[0], p[1], p[2]])).collect()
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
            Vec::new()
        }
    }
}
