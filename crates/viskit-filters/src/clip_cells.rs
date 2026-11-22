//! Clean-room hybrid conforming cell clipping (DOMP-99, ADR-0032).

use viskit_core::{CellType, Points};

use crate::marching_cubes::VOXEL_TO_HEX;
use crate::slice_mesh::mesh_point_xyz;

/// Topological key identifying an original, interpolated, centroid, or frustum vertex.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ClipKey {
    Point(usize),
    Edge(usize, usize),
    Centroid(usize),
    CentroidEdge(usize, usize),
    FrustumTop(usize, u8),
}

/// One cell emitted by clipping an input cell.
pub(crate) struct ClippedCell {
    pub(crate) cell_type: CellType,
    pub(crate) keys: Vec<ClipKey>,
}

/// Face table of inward-oriented quad faces on a canonical `Hexahedron`.
pub(crate) const HEX_IN_QUADS: [[usize; 4]; 6] =
    [[0, 1, 2, 3], [4, 7, 6, 5], [0, 4, 5, 1], [2, 6, 7, 3], [0, 3, 7, 4], [1, 5, 6, 2]];

/// Face table of inward-oriented quad faces on a canonical `Wedge`.
pub(crate) const WEDGE_IN_QUADS: [[usize; 4]; 3] = [[0, 3, 4, 1], [1, 4, 5, 2], [2, 5, 3, 0]];

const WEDGE_IN_TRIS: [[usize; 3]; 2] = [[0, 1, 2], [3, 5, 4]];

const WEDGE_SYMS: [[usize; 6]; 6] = [
    [0, 1, 2, 3, 4, 5],
    [1, 2, 0, 4, 5, 3],
    [2, 0, 1, 5, 3, 4],
    [3, 5, 4, 0, 2, 1],
    [4, 3, 5, 1, 0, 2],
    [5, 4, 3, 2, 1, 0],
];

const TET_EVEN: [[usize; 4]; 12] = [
    [0, 1, 2, 3],
    [0, 2, 3, 1],
    [0, 3, 1, 2],
    [1, 0, 3, 2],
    [1, 3, 2, 0],
    [1, 2, 0, 3],
    [2, 0, 1, 3],
    [2, 1, 3, 0],
    [2, 3, 0, 1],
    [3, 0, 2, 1],
    [3, 2, 1, 0],
    [3, 1, 0, 2],
];

const HEX_SYMS: [[usize; 8]; 24] = [
    [0, 1, 2, 3, 4, 5, 6, 7],
    [0, 3, 7, 4, 1, 2, 6, 5],
    [0, 4, 5, 1, 3, 7, 6, 2],
    [1, 0, 4, 5, 2, 3, 7, 6],
    [1, 2, 3, 0, 5, 6, 7, 4],
    [1, 5, 6, 2, 0, 4, 7, 3],
    [2, 1, 5, 6, 3, 0, 4, 7],
    [2, 3, 0, 1, 6, 7, 4, 5],
    [2, 6, 7, 3, 1, 5, 4, 0],
    [3, 0, 1, 2, 7, 4, 5, 6],
    [3, 2, 6, 7, 0, 1, 5, 4],
    [3, 7, 4, 0, 2, 6, 5, 1],
    [4, 0, 3, 7, 5, 1, 2, 6],
    [4, 5, 1, 0, 7, 6, 2, 3],
    [4, 7, 6, 5, 0, 3, 2, 1],
    [5, 1, 0, 4, 6, 2, 3, 7],
    [5, 4, 7, 6, 1, 0, 3, 2],
    [5, 6, 2, 1, 4, 7, 3, 0],
    [6, 2, 1, 5, 7, 3, 0, 4],
    [6, 5, 4, 7, 2, 1, 0, 3],
    [6, 7, 3, 2, 5, 4, 0, 1],
    [7, 3, 2, 6, 4, 0, 1, 5],
    [7, 4, 0, 3, 6, 5, 1, 2],
    [7, 6, 5, 4, 3, 2, 1, 0],
];

const HEX_TETS_0: [[usize; 4]; 5] =
    [[0, 5, 2, 7], [0, 1, 2, 5], [0, 2, 3, 7], [0, 4, 5, 7], [6, 7, 2, 5]];

const HEX_TETS_1: [[usize; 4]; 6] =
    [[0, 4, 5, 7], [0, 2, 3, 7], [0, 1, 2, 6], [0, 1, 6, 5], [0, 2, 7, 6], [0, 6, 7, 5]];

const HEX_TETS_2: [[usize; 4]; 6] =
    [[0, 2, 3, 7], [0, 1, 2, 6], [0, 1, 6, 5], [0, 5, 6, 4], [0, 4, 6, 7], [0, 2, 7, 6]];

const HEX_TETS_3: [[usize; 4]; 6] =
    [[0, 1, 2, 6], [0, 1, 6, 5], [0, 5, 6, 4], [0, 4, 6, 7], [0, 7, 6, 3], [0, 3, 6, 2]];

const EDGE_SNAP: f64 = 1.0 / 1_099_511_627_776.0;

pub(crate) struct CellClipCtx<'a> {
    pub(crate) cell_id: usize,
    pub(crate) raw_values: &'a [f64],
    pub(crate) invert: bool,
    pub(crate) centroid_s: f64,
    pub(crate) points: &'a Points,
    pub(crate) out: &'a mut Vec<(usize, ClippedCell)>,
}

impl CellClipCtx<'_> {
    fn key_s(&self, key: ClipKey) -> f64 {
        match key {
            ClipKey::Point(p) => {
                let v = self.raw_values[p];
                if self.invert { -v } else { v }
            }
            ClipKey::Centroid(_) => self.centroid_s,
            ClipKey::Edge(..) | ClipKey::CentroidEdge(..) | ClipKey::FrustumTop(..) => 0.0,
        }
    }

    pub(crate) fn cut_edge(&self, u: ClipKey, v: ClipKey) -> ClipKey {
        let (lo, hi) = (u.min(v), u.max(v));
        let s_lo = self.key_s(lo);
        let s_hi = self.key_s(hi);
        let t = -s_lo / (s_hi - s_lo);
        if t <= EDGE_SNAP {
            return lo;
        }
        if t >= 1.0 - EDGE_SNAP {
            return hi;
        }
        match (lo, hi) {
            (ClipKey::Point(a), ClipKey::Point(b)) => ClipKey::Edge(a, b),
            (ClipKey::Point(a), ClipKey::Centroid(cid)) => ClipKey::CentroidEdge(cid, a),
            _ => lo,
        }
    }

    fn emit(&mut self, cell_type: CellType, keys: Vec<ClipKey>) {
        self.out.push((self.cell_id, ClippedCell { cell_type, keys }));
    }
}

/// Clips one indexed cell, appending 0 or more output cells with `ctx.cell_id`.
pub(crate) fn clip_single_cell(ctx: &mut CellClipCtx<'_>, cell_type: CellType, pts: &[usize]) {
    if pts.is_empty() || pts.iter().any(|&p| !ctx.raw_values[p].is_finite()) {
        return;
    }
    match cell_type {
        CellType::Vertex | CellType::PolyVertex => clip_vertices(ctx, cell_type, pts),
        CellType::Line | CellType::PolyLine => clip_polyline(ctx, cell_type, pts),
        CellType::Triangle => clip_tri_or_kept(ctx, [pts[0], pts[1], pts[2]]),
        CellType::Quad => clip_quad_or_kept(ctx, [pts[0], pts[1], pts[2], pts[3]]),
        CellType::Pixel => clip_quad_or_kept(ctx, [pts[0], pts[1], pts[3], pts[2]]),
        CellType::Polygon => clip_polygon_cell(ctx, pts),
        CellType::TriangleStrip => clip_strip_cell(ctx, pts),
        CellType::Tetra => clip_tetra_cell(ctx, [pts[0], pts[1], pts[2], pts[3]]),
        CellType::Pyramid => clip_pyramid_cell(ctx, [pts[0], pts[1], pts[2], pts[3], pts[4]]),
        CellType::Wedge => clip_wedge_cell(ctx, [pts[0], pts[1], pts[2], pts[3], pts[4], pts[5]]),
        CellType::Voxel => clip_hex_cell(ctx, VOXEL_TO_HEX.map(|i| pts[i])),
        CellType::Hexahedron => {
            clip_hex_cell(ctx, [pts[0], pts[1], pts[2], pts[3], pts[4], pts[5], pts[6], pts[7]])
        }
    }
}

fn cell_status(raw_values: &[f64], invert: bool, pts: &[usize]) -> (bool, bool) {
    let all_ge = pts.iter().all(|&p| raw_values[p] >= 0.0);
    let all_le_and_lt =
        pts.iter().all(|&p| raw_values[p] <= 0.0) && pts.iter().any(|&p| raw_values[p] < 0.0);
    if invert { (all_le_and_lt, all_ge) } else { (all_ge, all_le_and_lt) }
}

fn emit_all_kept(ctx: &mut CellClipCtx<'_>, cell_type: CellType, pts: &[usize]) {
    let keys: Vec<ClipKey> = pts.iter().map(|&p| ClipKey::Point(p)).collect();
    ctx.emit(cell_type, keys);
}

fn clip_vertices(ctx: &mut CellClipCtx<'_>, cell_type: CellType, pts: &[usize]) {
    let (raw_values, invert) = (ctx.raw_values, ctx.invert);
    let keep = |p: usize| {
        let v = raw_values[p];
        if invert { v < 0.0 } else { v >= 0.0 }
    };
    if pts.iter().all(|&p| keep(p)) {
        emit_all_kept(ctx, cell_type, pts);
    } else {
        for &p in pts {
            if keep(p) {
                ctx.emit(CellType::Vertex, vec![ClipKey::Point(p)]);
            }
        }
    }
}

fn clip_polyline(ctx: &mut CellClipCtx<'_>, cell_type: CellType, pts: &[usize]) {
    let (all_kept, all_out) = cell_status(ctx.raw_values, ctx.invert, pts);
    if all_kept {
        emit_all_kept(ctx, cell_type, pts);
        return;
    }
    if all_out {
        return;
    }
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (seg_kept, seg_out) = cell_status(ctx.raw_values, ctx.invert, &[a, b]);
        if seg_out {
            continue;
        }
        let (ka, kb) = if seg_kept {
            (ClipKey::Point(a), ClipKey::Point(b))
        } else if ctx.key_s(ClipKey::Point(a)) >= 0.0 {
            (ClipKey::Point(a), ctx.cut_edge(ClipKey::Point(a), ClipKey::Point(b)))
        } else {
            (ctx.cut_edge(ClipKey::Point(a), ClipKey::Point(b)), ClipKey::Point(b))
        };
        if ka != kb {
            ctx.emit(CellType::Line, vec![ka, kb]);
        }
    }
}

fn clip_tri_or_kept(ctx: &mut CellClipCtx<'_>, tri: [usize; 3]) {
    let (all_kept, all_out) = cell_status(ctx.raw_values, ctx.invert, &tri);
    if all_kept {
        emit_all_kept(ctx, CellType::Triangle, &tri);
        return;
    }
    if all_out {
        return;
    }
    clip_triangle_keys(ctx, tri);
}

fn dedup_polygon_keys(raw: &[ClipKey]) -> Vec<ClipKey> {
    let mut out: Vec<ClipKey> = Vec::with_capacity(raw.len());
    for &k in raw {
        if out.last() != Some(&k) {
            out.push(k);
        }
    }
    if out.first() == out.last() {
        out.pop();
    }
    out
}

fn emit_clipped_face(ctx: &mut CellClipCtx<'_>, raw: &[ClipKey]) {
    let poly = dedup_polygon_keys(raw);
    match poly.len() {
        3 => ctx.emit(CellType::Triangle, poly),
        4 => ctx.emit(CellType::Quad, poly),
        _ => {}
    }
}

fn clip_triangle_keys(ctx: &mut CellClipCtx<'_>, tri: [usize; 3]) {
    let mut raw = Vec::with_capacity(4);
    for i in 0..3 {
        let a = ClipKey::Point(tri[i]);
        let b = ClipKey::Point(tri[(i + 1) % 3]);
        let a_in = ctx.key_s(a) >= 0.0;
        let b_in = ctx.key_s(b) >= 0.0;
        if a_in {
            raw.push(a);
        }
        if a_in != b_in {
            raw.push(ctx.cut_edge(a, b));
        }
    }
    emit_clipped_face(ctx, &raw);
}

fn clip_quad_or_kept(ctx: &mut CellClipCtx<'_>, quad: [usize; 4]) {
    let (all_kept, all_out) = cell_status(ctx.raw_values, ctx.invert, &quad);
    if all_kept {
        emit_all_kept(ctx, CellType::Quad, &quad);
        return;
    }
    if all_out {
        return;
    }
    let ins = quad.map(|p| ctx.key_s(ClipKey::Point(p)) >= 0.0);
    let kept_cnt = ins.into_iter().filter(|&b| b).count();
    if kept_cnt == 2 && ins[0] == ins[2] {
        let s = usize::from(ins[1]);
        let p0 = ClipKey::Point(quad[s]);
        let e01 = ctx.cut_edge(p0, ClipKey::Point(quad[(s + 1) % 4]));
        let e30 = ctx.cut_edge(ClipKey::Point(quad[(s + 3) % 4]), p0);
        let p2 = ClipKey::Point(quad[(s + 2) % 4]);
        let e23 = ctx.cut_edge(p2, ClipKey::Point(quad[(s + 3) % 4]));
        let e12 = ctx.cut_edge(ClipKey::Point(quad[(s + 1) % 4]), p2);
        emit_clipped_face(ctx, &[p0, e01, e30]);
        emit_clipped_face(ctx, &[p2, e23, e12]);
    } else if kept_cnt == 3 {
        let m = ins.iter().position(|&b| !b).unwrap_or(0);
        let [o, a, b, c] = [0, 1, 2, 3].map(|k| ClipKey::Point(quad[(m + k) % 4]));
        let ec = ctx.cut_edge(c, o);
        let ea = ctx.cut_edge(o, a);
        emit_clipped_face(ctx, &[a, b, c, ea]);
        emit_clipped_face(ctx, &[c, ec, ea]);
    } else {
        let mut raw = Vec::with_capacity(4);
        for i in 0..4 {
            let u = ClipKey::Point(quad[i]);
            let v = ClipKey::Point(quad[(i + 1) % 4]);
            if ins[i] {
                raw.push(u);
            }
            if ins[i] != ins[(i + 1) % 4] {
                raw.push(ctx.cut_edge(u, v));
            }
        }
        emit_clipped_face(ctx, &raw);
    }
}

fn clip_strip_cell(ctx: &mut CellClipCtx<'_>, pts: &[usize]) {
    for (idx, w) in pts.windows(3).enumerate() {
        let tri = if idx.is_multiple_of(2) { [w[0], w[1], w[2]] } else { [w[0], w[2], w[1]] };
        clip_tri_or_kept(ctx, tri);
    }
}

fn clip_polygon_cell(ctx: &mut CellClipCtx<'_>, pts: &[usize]) {
    if pts.len() == 3 {
        clip_tri_or_kept(ctx, [pts[0], pts[1], pts[2]]);
        return;
    }
    if pts.len() == 4 {
        clip_quad_or_kept(ctx, [pts[0], pts[1], pts[2], pts[3]]);
        return;
    }
    let (all_kept, all_out) = cell_status(ctx.raw_values, ctx.invert, pts);
    if all_kept {
        emit_all_kept(ctx, CellType::Polygon, pts);
        return;
    }
    if all_out {
        return;
    }
    for tri in ear_clip_polygon(ctx.points, pts) {
        clip_tri_or_kept(ctx, tri);
    }
}

fn newell_projection_plane(points: &Points, pts: &[usize]) -> Option<(usize, usize, bool)> {
    let mut n = [0.0_f64; 3];
    for i in 0..pts.len() {
        let a = mesh_point_xyz(points, pts[i]);
        let b = mesh_point_xyz(points, pts[(i + 1) % pts.len()]);
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    let drop =
        [0, 1, 2].into_iter().max_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs())).unwrap_or(2);
    let flip = if n[drop] > 0.0 {
        false
    } else if n[drop] < 0.0 {
        true
    } else {
        return None;
    };
    Some(((drop + 1) % 3, (drop + 2) % 3, flip))
}

fn area2(flip: bool, a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    let cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    if flip { -cross } else { cross }
}

fn is_valid_ear(rem: &[(usize, [f64; 2])], idx: usize, flip: bool) -> bool {
    let n = rem.len();
    let a = rem[(idx + n - 1) % n].1;
    let b = rem[idx].1;
    let c = rem[(idx + 1) % n].1;
    if area2(flip, a, b, c) <= 0.0 {
        return false;
    }
    for (j, &(_, q)) in rem.iter().enumerate() {
        if j != idx
            && j != (idx + n - 1) % n
            && j != (idx + 1) % n
            && area2(flip, a, b, q) >= 0.0
            && area2(flip, b, c, q) >= 0.0
            && area2(flip, c, a, q) >= 0.0
        {
            return false;
        }
    }
    true
}

fn ear_clip_polygon(points: &Points, pts: &[usize]) -> Vec<[usize; 3]> {
    let Some((u_ax, v_ax, flip)) = newell_projection_plane(points, pts) else {
        return Vec::new();
    };
    let mut rem: Vec<(usize, [f64; 2])> = pts
        .iter()
        .map(|&p| {
            let xyz = mesh_point_xyz(points, p);
            (p, [xyz[u_ax], xyz[v_ax]])
        })
        .collect();
    let mut tris = Vec::with_capacity(pts.len().saturating_sub(2));
    while rem.len() > 3 {
        let n = rem.len();
        let ear = (0..n).find(|&i| is_valid_ear(&rem, i, flip)).unwrap_or(1);
        tris.push([rem[(ear + n - 1) % n].0, rem[ear].0, rem[(ear + 1) % n].0]);
        rem.remove(ear);
    }
    tris.push([rem[0].0, rem[1].0, rem[2].0]);
    tris
}

fn wedge_to_tets(keys: [ClipKey; 6]) -> [[ClipKey; 4]; 3] {
    let m = keys.into_iter().min().unwrap_or(keys[0]);
    let p = WEDGE_SYMS.iter().find(|perm| keys[perm[0]] == m).unwrap_or(&WEDGE_SYMS[0]);
    let f1_min = keys[p[1]].min(keys[p[2]]).min(keys[p[5]]).min(keys[p[4]]);
    let raw = if f1_min == keys[p[1]] || f1_min == keys[p[5]] {
        [[0, 1, 2, 5], [0, 1, 5, 4], [0, 4, 5, 3]]
    } else {
        [[0, 1, 2, 4], [0, 4, 2, 5], [0, 4, 5, 3]]
    };
    raw.map(|t| t.map(|k| keys[p[k]]))
}

fn hex_to_tets(keys: [ClipKey; 8]) -> ([[ClipKey; 4]; 6], usize) {
    let cmin = (0..8).min_by_key(|&i| keys[i]).unwrap_or(0);
    for &p in &HEX_SYMS[cmin * 3..cmin * 3 + 3] {
        let min_rgt = keys[p[1]].min(keys[p[2]]).min(keys[p[6]]).min(keys[p[5]]);
        let d_rgt = min_rgt == keys[p[1]] || min_rgt == keys[p[6]];
        let min_top = keys[p[4]].min(keys[p[5]]).min(keys[p[6]]).min(keys[p[7]]);
        let d_top = min_top == keys[p[4]] || min_top == keys[p[6]];
        let min_bck = keys[p[3]].min(keys[p[2]]).min(keys[p[6]]).min(keys[p[7]]);
        let d_bck = min_bck == keys[p[3]] || min_bck == keys[p[6]];
        let n = usize::from(d_rgt) + usize::from(d_top) + usize::from(d_bck);
        if n == 0 {
            let mut out = [[keys[0]; 4]; 6];
            for (idx, t) in HEX_TETS_0.iter().enumerate() {
                out[idx] = t.map(|k| keys[p[k]]);
            }
            return (out, 5);
        }
        let chosen = if n == 3 {
            Some(&HEX_TETS_3)
        } else if n == 1 && d_rgt {
            Some(&HEX_TETS_1)
        } else if n == 2 && d_rgt && d_top {
            Some(&HEX_TETS_2)
        } else {
            None
        };
        if let Some(table) = chosen {
            return (table.map(|t| t.map(|k| keys[p[k]])), 6);
        }
    }
    ([HEX_TETS_3[0].map(|k| keys[k]); 6], 0)
}

fn emit_distinct_tet(ctx: &mut CellClipCtx<'_>, tet: [ClipKey; 4]) {
    if tet[0] != tet[1]
        && tet[0] != tet[2]
        && tet[0] != tet[3]
        && tet[1] != tet[2]
        && tet[1] != tet[3]
        && tet[2] != tet[3]
    {
        ctx.emit(CellType::Tetra, tet.to_vec());
    }
}

fn clip_tetra_keys(ctx: &mut CellClipCtx<'_>, tet: [ClipKey; 4]) {
    let tv = tet.map(|k| ctx.key_s(k));
    if tv.iter().all(|&v| v <= 0.0) {
        return;
    }
    let ins = tv.map(|v| v >= 0.0);
    let k = ins.into_iter().filter(|&b| b).count();
    if k == 4 {
        emit_distinct_tet(ctx, tet);
    } else if k == 1 {
        let p = TET_EVEN.iter().find(|pm| ins[pm[0]]).unwrap_or(&TET_EVEN[0]);
        let [v0, v1, v2, v3] = p.map(|i| tet[i]);
        emit_distinct_tet(
            ctx,
            [v0, ctx.cut_edge(v0, v1), ctx.cut_edge(v0, v2), ctx.cut_edge(v0, v3)],
        );
    } else if k == 2 {
        let p = TET_EVEN.iter().find(|pm| ins[pm[0]] && ins[pm[1]]).unwrap_or(&TET_EVEN[0]);
        let [v0, v1, v2, v3] = p.map(|i| tet[i]);
        let wedge = [
            v0,
            ctx.cut_edge(v0, v2),
            ctx.cut_edge(v0, v3),
            v1,
            ctx.cut_edge(v1, v2),
            ctx.cut_edge(v1, v3),
        ];
        for t in wedge_to_tets(wedge) {
            emit_distinct_tet(ctx, t);
        }
    } else if k == 3 {
        let p = TET_EVEN.iter().find(|pm| !ins[pm[3]]).unwrap_or(&TET_EVEN[0]);
        let [v0, v1, v2, v3] = p.map(|i| tet[i]);
        let wedge = [v0, v1, v2, ctx.cut_edge(v0, v3), ctx.cut_edge(v1, v3), ctx.cut_edge(v2, v3)];
        for t in wedge_to_tets(wedge) {
            emit_distinct_tet(ctx, t);
        }
    }
}

fn clip_tetra_cell(ctx: &mut CellClipCtx<'_>, pts: [usize; 4]) {
    let (all_kept, all_out) = cell_status(ctx.raw_values, ctx.invert, &pts);
    if all_kept {
        emit_all_kept(ctx, CellType::Tetra, &pts);
        return;
    }
    if all_out {
        return;
    }
    clip_tetra_keys(ctx, pts.map(ClipKey::Point));
}

fn emit_frustum_cell(ctx: &mut CellClipCtx<'_>, fi: u8, q: [ClipKey; 4], apex: ClipKey) {
    if q.iter().all(|&k| ctx.key_s(k) <= 0.0) {
        return;
    }
    let ek = q.map(|k| ctx.cut_edge(k, apex));
    let mk = ClipKey::FrustumTop(ctx.cell_id, fi);
    ctx.emit(CellType::Pyramid, vec![q[0], q[1], q[2], q[3], mk]);
    for m in 0..4 {
        let m1 = (m + 1) % 4;
        let (t1, t2) = if q[m].cmp(&q[m1]) == std::cmp::Ordering::Less {
            ([q[m1], q[m], ek[m1], mk], [ek[m1], q[m], ek[m], mk])
        } else {
            ([q[m1], q[m], ek[m], mk], [q[m1], ek[m], ek[m1], mk])
        };
        emit_distinct_tet(ctx, t1);
        emit_distinct_tet(ctx, t2);
    }
}

fn clip_straddling_quad_pyr(ctx: &mut CellClipCtx<'_>, q: [ClipKey; 4], apex: ClipKey) {
    let mq = q.into_iter().min().unwrap_or(q[0]);
    let tets = if q[0] == mq || q[2] == mq {
        [[q[0], q[1], q[2], apex], [q[0], q[2], q[3], apex]]
    } else {
        [[q[1], q[2], q[3], apex], [q[1], q[3], q[0], apex]]
    };
    for t in tets {
        clip_tetra_keys(ctx, t);
    }
}

fn clip_pyramid_cell(ctx: &mut CellClipCtx<'_>, pts: [usize; 5]) {
    let (all_kept, all_out) = cell_status(ctx.raw_values, ctx.invert, &pts);
    if all_kept {
        emit_all_kept(ctx, CellType::Pyramid, &pts);
        return;
    }
    if all_out {
        return;
    }
    let q = [pts[0], pts[1], pts[2], pts[3]].map(ClipKey::Point);
    let apex = ClipKey::Point(pts[4]);
    if q.iter().all(|&k| ctx.key_s(k) >= 0.0) {
        emit_frustum_cell(ctx, 0, q, apex);
    } else {
        clip_straddling_quad_pyr(ctx, q, apex);
    }
}

pub(crate) fn len_f64(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(1))
}

fn clip_with_centroid(
    ctx: &mut CellClipCtx<'_>,
    pts: &[usize],
    in_quads: &[[usize; 4]],
    in_tris: &[[usize; 3]],
) {
    let mut sum_s = 0.0_f64;
    for &p in pts {
        sum_s += ctx.key_s(ClipKey::Point(p));
    }
    let centroid_s = sum_s / len_f64(pts.len());
    ctx.centroid_s = centroid_s;
    let ck = ClipKey::Centroid(ctx.cell_id);
    for (fi, f) in in_quads.iter().enumerate() {
        let q = f.map(|i| ClipKey::Point(pts[i]));
        if q.iter().all(|&k| ctx.key_s(k) >= 0.0) {
            if centroid_s >= 0.0 {
                ctx.emit(CellType::Pyramid, vec![q[0], q[1], q[2], q[3], ck]);
            } else {
                let fid = u8::try_from(fi).unwrap_or(0);
                emit_frustum_cell(ctx, fid, q, ck);
            }
        } else {
            clip_straddling_quad_pyr(ctx, q, ck);
        }
    }
    for f in in_tris {
        let tri =
            [ClipKey::Point(pts[f[0]]), ClipKey::Point(pts[f[1]]), ClipKey::Point(pts[f[2]]), ck];
        clip_tetra_keys(ctx, tri);
    }
}

fn clip_wedge_cell(ctx: &mut CellClipCtx<'_>, pts: [usize; 6]) {
    let (all_kept, all_out) = cell_status(ctx.raw_values, ctx.invert, &pts);
    if all_kept {
        emit_all_kept(ctx, CellType::Wedge, &pts);
        return;
    }
    if all_out {
        return;
    }
    let has_q =
        WEDGE_IN_QUADS.iter().any(|f| f.iter().all(|&i| ctx.key_s(ClipKey::Point(pts[i])) >= 0.0));
    if has_q {
        clip_with_centroid(ctx, &pts, &WEDGE_IN_QUADS, &WEDGE_IN_TRIS);
    } else {
        for t in wedge_to_tets(pts.map(ClipKey::Point)) {
            clip_tetra_keys(ctx, t);
        }
    }
}

fn clip_hex_cell(ctx: &mut CellClipCtx<'_>, pts: [usize; 8]) {
    let (all_kept, all_out) = cell_status(ctx.raw_values, ctx.invert, &pts);
    if all_kept {
        emit_all_kept(ctx, CellType::Hexahedron, &pts);
        return;
    }
    if all_out {
        return;
    }
    let has_q =
        HEX_IN_QUADS.iter().any(|f| f.iter().all(|&i| ctx.key_s(ClipKey::Point(pts[i])) >= 0.0));
    if has_q {
        clip_with_centroid(ctx, &pts, &HEX_IN_QUADS, &[]);
    } else {
        let (tets, count) = hex_to_tets(pts.map(ClipKey::Point));
        for &t in &tets[..count] {
            clip_tetra_keys(ctx, t);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use viskit_core::DataArray;

    use super::*;

    const TOL: f64 = 1e-12;

    fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }

    fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    }

    fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    fn tet_vol6(a: [f64; 3], b: [f64; 3], c: [f64; 3], d: [f64; 3]) -> f64 {
        dot3(cross3(sub3(b, a), sub3(c, a)), sub3(d, a))
    }

    fn pyr_min_vol6(p: [[f64; 3]; 5]) -> f64 {
        tet_vol6(p[0], p[1], p[2], p[4])
            .min(tet_vol6(p[0], p[2], p[3], p[4]))
            .min(tet_vol6(p[1], p[2], p[3], p[4]))
            .min(tet_vol6(p[3], p[0], p[1], p[4]))
    }

    fn key_eval_pos(
        key: ClipKey,
        coords: &[[f64; 3]],
        raw: &[f64],
        invert: bool,
        cell_type: CellType,
    ) -> [f64; 3] {
        let s = |p: usize| if invert { -raw[p] } else { raw[p] };
        match key {
            ClipKey::Point(p) => coords[p],
            ClipKey::Edge(a, b) => {
                let t = -s(a) / (s(b) - s(a));
                [0, 1, 2].map(|c| coords[a][c] + t * (coords[b][c] - coords[a][c]))
            }
            ClipKey::Centroid(_) => {
                let n = f64::from(u32::try_from(coords.len()).expect("len"));
                [0, 1, 2].map(|c| coords.iter().map(|p| p[c]).sum::<f64>() / n)
            }
            ClipKey::CentroidEdge(_, p) => {
                let cpos = key_eval_pos(ClipKey::Centroid(0), coords, raw, invert, cell_type);
                let cs = coords.iter().enumerate().map(|(i, _)| s(i)).sum::<f64>()
                    / f64::from(u32::try_from(coords.len()).expect("len"));
                let t = -s(p) / (cs - s(p));
                [0, 1, 2].map(|c| coords[p][c] + t * (cpos[c] - coords[p][c]))
            }
            ClipKey::FrustumTop(_, fi) => frustum_eval_pos(fi, coords, raw, invert, cell_type),
        }
    }

    fn frustum_eval_pos(
        fi: u8,
        coords: &[[f64; 3]],
        raw: &[f64],
        invert: bool,
        cell_type: CellType,
    ) -> [f64; 3] {
        let s = |p: usize| if invert { -raw[p] } else { raw[p] };
        let (q_idx, apex_pos, s_ap): ([usize; 4], [f64; 3], f64) = match cell_type {
            CellType::Pyramid => ([0, 1, 2, 3], coords[4], s(4)),
            CellType::Wedge => (
                WEDGE_IN_QUADS[usize::from(fi)],
                key_eval_pos(ClipKey::Centroid(0), coords, raw, invert, cell_type),
                (0..6).map(&s).sum::<f64>() / 6.0,
            ),
            CellType::Hexahedron
            | CellType::Voxel
            | CellType::Vertex
            | CellType::PolyVertex
            | CellType::Line
            | CellType::PolyLine
            | CellType::Triangle
            | CellType::TriangleStrip
            | CellType::Polygon
            | CellType::Pixel
            | CellType::Quad
            | CellType::Tetra => (
                HEX_IN_QUADS[usize::from(fi)],
                key_eval_pos(ClipKey::Centroid(0), coords, raw, invert, cell_type),
                (0..8).map(&s).sum::<f64>() / 8.0,
            ),
        };
        let mut sum = [0.0; 3];
        for qp in q_idx {
            let alpha = if s(qp) <= 0.0 { 0.0 } else { -s(qp) / (s_ap - s(qp)) };
            for c in 0..3 {
                sum[c] += 0.25 * (coords[qp][c] + alpha * (apex_pos[c] - coords[qp][c]));
            }
        }
        sum
    }

    fn clip_key_pid(key: ClipKey) -> usize {
        match key {
            ClipKey::Point(id) => id,
            ClipKey::Edge(..)
            | ClipKey::Centroid(..)
            | ClipKey::CentroidEdge(..)
            | ClipKey::FrustumTop(..) => 0,
        }
    }

    fn next_perm(a: &mut [usize]) -> bool {
        let Some(i) = (0..a.len().saturating_sub(1)).rfind(|&k| a[k] < a[k + 1]) else {
            return false;
        };
        let j = (i + 1..a.len()).rfind(|&k| a[k] > a[i]).expect("swap");
        a.swap(i, j);
        a[i + 1..].reverse();
        true
    }

    fn assert_face_diags(tets: &[[ClipKey; 4]], faces: &[[usize; 4]], perm: &[usize]) {
        let mut edges = BTreeSet::new();
        for t in tets {
            for i in 0..4 {
                for j in (i + 1)..4 {
                    let (a, b) = if t[i] < t[j] { (t[i], t[j]) } else { (t[j], t[i]) };
                    edges.insert((a, b));
                }
            }
        }
        for q in faces {
            let kq = q.map(|i| ClipKey::Point(perm[i]));
            let mq = kq.into_iter().min().expect("min");
            let diag = if kq[0] == mq || kq[2] == mq { (kq[0], kq[2]) } else { (kq[1], kq[3]) };
            let d = if diag.0 < diag.1 { diag } else { (diag.1, diag.0) };
            assert!(edges.contains(&d));
        }
    }

    #[test]
    fn dompierre_wedge_covers_all_720_permutations() {
        let w_pts = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        let mut perm: Vec<usize> = (0..6).collect();
        loop {
            let keys: [ClipKey; 6] = std::array::from_fn(|i| ClipKey::Point(perm[i]));
            let tets = wedge_to_tets(keys);
            let mut sum = 0.0;
            for t in tets {
                let p =
                    t.map(|k| w_pts[perm.iter().position(|&v| v == clip_key_pid(k)).expect("p")]);
                let v = tet_vol6(p[0], p[1], p[2], p[3]);
                assert!(v > TOL);
                sum += v;
            }
            assert!((sum - 3.0).abs() < TOL);
            assert_face_diags(&tets, &WEDGE_IN_QUADS, &perm);
            if !next_perm(&mut perm) {
                break;
            }
        }
    }

    #[test]
    fn dompierre_hex_covers_all_40320_permutations() {
        let h_pts: [[f64; 3]; 8] = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        let mut perm: Vec<usize> = (0..8).collect();
        loop {
            let keys: [ClipKey; 8] = std::array::from_fn(|i| ClipKey::Point(perm[i]));
            let (tets, cnt) = hex_to_tets(keys);
            assert!(cnt == 5 || cnt == 6);
            let mut sum = 0.0;
            for &t in &tets[..cnt] {
                let p =
                    t.map(|k| h_pts[perm.iter().position(|&v| v == clip_key_pid(k)).expect("p")]);
                let v = tet_vol6(p[0], p[1], p[2], p[3]);
                assert!(v > TOL);
                sum += v;
            }
            assert!((sum - 6.0).abs() < TOL);
            assert_face_diags(&tets[..cnt], &HEX_IN_QUADS, &perm);
            if !next_perm(&mut perm) {
                break;
            }
        }
    }

    fn verify_ternary_cell(ctype: CellType, coords: &[[f64; 3]]) {
        let flat: Vec<f64> = coords.iter().flat_map(|p| *p).collect();
        let points = Points::new(DataArray::F64(Arc::from(flat))).expect("pts");
        let pts: Vec<usize> = (0..coords.len()).collect();
        let total = 3_usize.pow(u32::try_from(coords.len()).expect("len"));
        for code in 0..total {
            let mut rem = code;
            let raw: Vec<f64> = (0..coords.len())
                .map(|_| {
                    let d = rem % 3;
                    rem /= 3;
                    [-1.0, 0.0, 1.0][d]
                })
                .collect();
            for invert in [false, true] {
                let mut out = Vec::new();
                let mut ctx = CellClipCtx {
                    cell_id: 0,
                    raw_values: &raw,
                    invert,
                    centroid_s: 0.0,
                    points: &points,
                    out: &mut out,
                };
                clip_single_cell(&mut ctx, ctype, &pts);
                for (_, cell) in out {
                    if cell.cell_type == CellType::Tetra {
                        let p = [0, 1, 2, 3]
                            .map(|i| key_eval_pos(cell.keys[i], coords, &raw, invert, ctype));
                        assert!(tet_vol6(p[0], p[1], p[2], p[3]) > TOL);
                    } else if cell.cell_type == CellType::Pyramid {
                        let p = [0, 1, 2, 3, 4]
                            .map(|i| key_eval_pos(cell.keys[i], coords, &raw, invert, ctype));
                        assert!(pyr_min_vol6(p) > TOL);
                    }
                }
            }
        }
    }

    #[test]
    fn all_7614_ternary_3d_corner_masks_have_positive_volumes() {
        let tet: &[[f64; 3]] =
            &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let pyr: &[[f64; 3]] =
            &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0], [0.5, 0.5, 1.0]];
        let wed: &[[f64; 3]] = &[
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        let hex: &[[f64; 3]] = &[
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        for &(ctype, coords) in &[
            (CellType::Tetra, tet),
            (CellType::Pyramid, pyr),
            (CellType::Wedge, wed),
            (CellType::Hexahedron, hex),
        ] {
            verify_ternary_cell(ctype, coords);
        }
    }

    #[test]
    fn cut_edge_snaps_at_exact_edge_snap_bounds() {
        let points = Points::new(DataArray::F64(Arc::from([0.0; 6]))).expect("pts");
        for (raw, expected) in [
            ([-EDGE_SNAP, 1.0 - EDGE_SNAP], ClipKey::Point(0)),
            ([-(1.0 - EDGE_SNAP), EDGE_SNAP], ClipKey::Point(1)),
            ([-2.0 * EDGE_SNAP, 1.0 - 2.0 * EDGE_SNAP], ClipKey::Edge(0, 1)),
        ] {
            let mut out = Vec::new();
            let ctx = CellClipCtx {
                cell_id: 0,
                raw_values: &raw,
                invert: false,
                centroid_s: 0.0,
                points: &points,
                out: &mut out,
            };
            assert_eq!(ctx.cut_edge(ClipKey::Point(0), ClipKey::Point(1)), expected);
        }
    }

    #[test]
    fn centroid_s_division_preserves_sign_and_snap() {
        let points = Points::new(DataArray::F64(Arc::from([0.0; 24]))).expect("pts");
        let pts: Vec<usize> = (0..8).collect();
        let raw_frust = [1.0, 1.0, 1.0, 1.0, -3.0, -3.0, -3.0, -3.0];
        let mut out_frust = Vec::new();
        let mut ctx1 = CellClipCtx {
            cell_id: 0,
            raw_values: &raw_frust,
            invert: false,
            centroid_s: 0.0,
            points: &points,
            out: &mut out_frust,
        };
        clip_single_cell(&mut ctx1, CellType::Hexahedron, &pts);
        assert!(
            out_frust
                .iter()
                .any(|(_, c)| { c.keys.iter().any(|k| matches!(k, ClipKey::FrustumTop(..))) })
        );

        let raw_snap = [2.0, 2.0, 2.0, 2.0, 2.0, 2.0, 4.0, -2.5 * EDGE_SNAP];
        let mut out_snap = Vec::new();
        let mut ctx2 = CellClipCtx {
            cell_id: 0,
            raw_values: &raw_snap,
            invert: false,
            centroid_s: 0.0,
            points: &points,
            out: &mut out_snap,
        };
        clip_single_cell(&mut ctx2, CellType::Hexahedron, &pts);
        assert!(out_snap.iter().any(|(_, c)| c.keys.contains(&ClipKey::CentroidEdge(0, 7))));
    }
}
