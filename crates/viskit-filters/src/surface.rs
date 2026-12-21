//! Surface extraction filter (`ExtractSurface`, ADR-0043).

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{CellArray, CellType, ImageData, PolyData, UnstructuredGrid};

use crate::gather::{gather_attributes, gather_points};
use crate::grid::image_points_f64;
use crate::marching_cubes::VOXEL_TO_HEX;
use crate::{Error, Filter};

/// Outward-oriented faces of a `Tetra`.
const TET_OUT_TRIS: [[usize; 3]; 4] = [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]];

/// Outward-oriented faces of a `Hexahedron`.
const HEX_OUT_QUADS: [[usize; 4]; 6] =
    [[0, 3, 2, 1], [4, 5, 6, 7], [0, 1, 5, 4], [2, 3, 7, 6], [0, 4, 7, 3], [1, 2, 6, 5]];

/// Outward-oriented triangular faces of a `Wedge`.
const WEDGE_OUT_TRIS: [[usize; 3]; 2] = [[0, 1, 2], [3, 5, 4]];

/// Outward-oriented quad faces of a `Wedge`.
const WEDGE_OUT_QUADS: [[usize; 4]; 3] = [[0, 3, 4, 1], [1, 4, 5, 2], [2, 5, 3, 0]];

/// Outward-oriented triangular faces of a `Pyramid`.
const PYR_OUT_TRIS: [[usize; 3]; 4] = [[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]];

/// Outward-oriented base quad of a `Pyramid`.
const PYR_OUT_QUAD: [usize; 4] = [0, 3, 2, 1];

/// Extracts the exterior boundary surface of an [`UnstructuredGrid`] or [`ImageData`] as a
/// [`PolyData`] (ADR-0043).
///
/// For 3D cells in an [`UnstructuredGrid`], interior faces shared by two cells cancel out and
/// only outward-oriented exterior boundary faces are emitted; 2D, 1D and 0D cells are passed
/// through into the corresponding `PolyData` buckets. For [`ImageData`], exterior boundary
/// quads are emitted directly (6 faces in 3D, 1 plane in 2D, empty in 1D/0D). Surviving
/// points are compacted in ascending point-ID order, all `point_data` and `cell_data` arrays
/// and active roles are preserved, and `field_data` is shared.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExtractSurface;

impl ExtractSurface {
    /// Creates a new surface extraction filter.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

/// Canonical face key (sorted point IDs, padded with `usize::MAX` for triangles) plus owning
/// cell and outward-oriented vertices.
#[derive(Clone, Copy)]
struct FaceEntry {
    key: [usize; 4],
    cell_id: usize,
    face_id: u8,
    len: u8,
    verts: [usize; 4],
}

impl FaceEntry {
    fn tri(cell_id: usize, face_id: u8, verts: [usize; 3]) -> Self {
        let mut key = [verts[0], verts[1], verts[2], usize::MAX];
        key[..3].sort_unstable();
        Self { key, cell_id, face_id, len: 3, verts: [verts[0], verts[1], verts[2], 0] }
    }

    fn quad(cell_id: usize, face_id: u8, verts: [usize; 4]) -> Self {
        let mut key = verts;
        key.sort_unstable();
        Self { key, cell_id, face_id, len: 4, verts }
    }
}

fn cell_pts_usize(raw: &[i64]) -> Vec<usize> {
    raw.iter().filter_map(|&id| usize::try_from(id).ok()).collect()
}

fn push_tris(
    cell_id: usize,
    base: usize,
    pts: &[usize],
    faces: &[[usize; 3]],
    out: &mut Vec<FaceEntry>,
) {
    for (fi, f) in faces.iter().enumerate() {
        out.push(FaceEntry::tri(
            cell_id,
            u8::try_from(base + fi).unwrap_or(u8::MAX),
            f.map(|i| pts[i]),
        ));
    }
}

fn push_quads(
    cell_id: usize,
    base: usize,
    pts: &[usize],
    faces: &[[usize; 4]],
    out: &mut Vec<FaceEntry>,
) {
    for (fi, f) in faces.iter().enumerate() {
        out.push(FaceEntry::quad(
            cell_id,
            u8::try_from(base + fi).unwrap_or(u8::MAX),
            f.map(|i| pts[i]),
        ));
    }
}

fn push_3d_faces(cell_id: usize, cell_type: CellType, pts: &[usize], out: &mut Vec<FaceEntry>) {
    match cell_type {
        CellType::Tetra => push_tris(cell_id, 0, pts, &TET_OUT_TRIS, out),
        CellType::Hexahedron => push_quads(cell_id, 0, pts, &HEX_OUT_QUADS, out),
        CellType::Voxel => {
            let h = VOXEL_TO_HEX.map(|i| pts[i]);
            push_quads(cell_id, 0, &h, &HEX_OUT_QUADS, out);
        }
        CellType::Wedge => {
            push_tris(cell_id, 0, pts, &WEDGE_OUT_TRIS, out);
            push_quads(cell_id, 2, pts, &WEDGE_OUT_QUADS, out);
        }
        CellType::Pyramid => {
            push_quads(cell_id, 0, pts, &[PYR_OUT_QUAD], out);
            push_tris(cell_id, 1, pts, &PYR_OUT_TRIS, out);
        }
        CellType::Vertex
        | CellType::PolyVertex
        | CellType::Line
        | CellType::PolyLine
        | CellType::Triangle
        | CellType::TriangleStrip
        | CellType::Polygon
        | CellType::Pixel
        | CellType::Quad => {}
    }
}

fn collect_exterior_faces(input: &UnstructuredGrid) -> Vec<FaceEntry> {
    let types = input.types();
    let mut faces: Vec<FaceEntry> = (0..input.n_cells())
        .into_par_iter()
        .fold(Vec::new, |mut local, cell_id| {
            if let Some(raw) = input.cells().cell(cell_id) {
                let pts = cell_pts_usize(raw);
                push_3d_faces(cell_id, types[cell_id], &pts, &mut local);
            }
            local
        })
        .reduce(Vec::new, |mut a, b| {
            a.extend(b);
            a
        });
    faces.par_sort_unstable_by_key(|f| (f.key, f.cell_id, f.face_id));
    let mut exterior: Vec<FaceEntry> =
        faces.chunk_by(|a, b| a.key == b.key).filter(|g| g.len() == 1).map(|g| g[0]).collect();
    exterior.par_sort_unstable_by_key(|f| (f.cell_id, f.face_id));
    exterior
}

struct SurfaceBuckets {
    verts: Vec<(usize, Vec<usize>)>,
    lines: Vec<(usize, Vec<usize>)>,
    polys: Vec<(usize, Vec<usize>)>,
    strips: Vec<(usize, Vec<usize>)>,
}

fn collect_ug_buckets(input: &UnstructuredGrid, exterior: &[FaceEntry]) -> SurfaceBuckets {
    let mut buckets = SurfaceBuckets {
        verts: Vec::new(),
        lines: Vec::new(),
        polys: Vec::new(),
        strips: Vec::new(),
    };
    let types = input.types();
    for (cell_id, &ctype) in types.iter().enumerate() {
        let Some(raw) = input.cells().cell(cell_id) else { continue };
        let pts = cell_pts_usize(raw);
        if pts.is_empty() {
            continue;
        }
        match ctype {
            CellType::Vertex | CellType::PolyVertex => buckets.verts.push((cell_id, pts)),
            CellType::Line | CellType::PolyLine => buckets.lines.push((cell_id, pts)),
            CellType::Triangle | CellType::Quad | CellType::Polygon => {
                buckets.polys.push((cell_id, pts));
            }
            CellType::Pixel => {
                buckets.polys.push((cell_id, vec![pts[0], pts[1], pts[3], pts[2]]));
            }
            CellType::TriangleStrip => buckets.strips.push((cell_id, pts)),
            CellType::Tetra
            | CellType::Voxel
            | CellType::Hexahedron
            | CellType::Wedge
            | CellType::Pyramid => {}
        }
    }
    for face in exterior {
        let n = usize::from(face.len);
        buckets.polys.push((face.cell_id, face.verts[..n].to_vec()));
    }
    buckets.polys.sort_by_key(|(cell_id, _)| *cell_id);
    buckets
}

fn build_remapped_cell_array(
    cells: &[(usize, Vec<usize>)],
    remap: &[i64],
) -> Result<CellArray, Error> {
    let mut offsets = Vec::with_capacity(cells.len() + 1);
    let mut conn = Vec::new();
    offsets.push(0_i64);
    for (_, pts) in cells {
        for &p in pts {
            conn.push(remap[p]);
        }
        offsets.push(i64::try_from(conn.len()).unwrap_or(i64::MAX));
    }
    Ok(CellArray::new(Arc::from(offsets), Arc::from(conn))?)
}

fn compact_point_map(n_points: usize, buckets: &SurfaceBuckets) -> (Vec<usize>, Vec<i64>) {
    let mut used = vec![false; n_points];
    for list in [&buckets.verts, &buckets.lines, &buckets.polys, &buckets.strips] {
        for (_, pts) in list {
            for &p in pts {
                used[p] = true;
            }
        }
    }
    let mut kept = Vec::new();
    let mut remap = vec![-1_i64; n_points];
    for (p, &flag) in used.iter().enumerate() {
        if flag {
            remap[p] = i64::try_from(kept.len()).unwrap_or(i64::MAX);
            kept.push(p);
        }
    }
    (kept, remap)
}

impl Filter<UnstructuredGrid> for ExtractSurface {
    type Output = PolyData;

    fn execute(&self, input: &UnstructuredGrid) -> Result<PolyData, Error> {
        let exterior = collect_exterior_faces(input);
        let buckets = collect_ug_buckets(input, &exterior);
        let (kept_points, remap) = compact_point_map(input.n_points(), &buckets);
        let kept_cells: Vec<usize> = buckets
            .verts
            .iter()
            .chain(&buckets.lines)
            .chain(&buckets.polys)
            .chain(&buckets.strips)
            .map(|(cid, _)| *cid)
            .collect();

        let points = gather_points(input.points(), &kept_points)?;
        let verts = build_remapped_cell_array(&buckets.verts, &remap)?;
        let lines = build_remapped_cell_array(&buckets.lines, &remap)?;
        let polys = build_remapped_cell_array(&buckets.polys, &remap)?;
        let strips = build_remapped_cell_array(&buckets.strips, &remap)?;
        let point_data = gather_attributes(input.point_data(), &kept_points)?;
        let cell_data = gather_attributes(input.cell_data(), &kept_cells)?;

        let poly = PolyData::new(points, verts, lines, polys, strips)?
            .with_point_data(point_data)?
            .with_cell_data(cell_data)?
            .with_field_data(input.field_data().clone());
        Ok(poly)
    }
}

fn push_z_faces(dims: [usize; 3], out: &mut Vec<(usize, [usize; 4])>) {
    let [nx, ny, nz] = dims;
    let (cx, cy, cz) = (nx - 1, ny - 1, nz - 1);
    let pt = |i: usize, j: usize, k: usize| i + j * nx + k * nx * ny;
    let cell = |i: usize, j: usize, k: usize| i + j * cx + k * cx * cy;
    for j in 0..cy {
        for i in 0..cx {
            out.push((
                cell(i, j, 0),
                [pt(i, j, 0), pt(i, j + 1, 0), pt(i + 1, j + 1, 0), pt(i + 1, j, 0)],
            ));
            out.push((
                cell(i, j, cz - 1),
                [
                    pt(i, j, nz - 1),
                    pt(i + 1, j, nz - 1),
                    pt(i + 1, j + 1, nz - 1),
                    pt(i, j + 1, nz - 1),
                ],
            ));
        }
    }
}

fn push_y_faces(dims: [usize; 3], out: &mut Vec<(usize, [usize; 4])>) {
    let [nx, ny, nz] = dims;
    let (cx, cy, cz) = (nx - 1, ny - 1, nz - 1);
    let pt = |i: usize, j: usize, k: usize| i + j * nx + k * nx * ny;
    let cell = |i: usize, j: usize, k: usize| i + j * cx + k * cx * cy;
    for k in 0..cz {
        for i in 0..cx {
            out.push((
                cell(i, 0, k),
                [pt(i, 0, k), pt(i + 1, 0, k), pt(i + 1, 0, k + 1), pt(i, 0, k + 1)],
            ));
            out.push((
                cell(i, cy - 1, k),
                [
                    pt(i + 1, ny - 1, k),
                    pt(i, ny - 1, k),
                    pt(i, ny - 1, k + 1),
                    pt(i + 1, ny - 1, k + 1),
                ],
            ));
        }
    }
}

fn push_x_faces(dims: [usize; 3], out: &mut Vec<(usize, [usize; 4])>) {
    let [nx, ny, nz] = dims;
    let (cx, cy, cz) = (nx - 1, ny - 1, nz - 1);
    let pt = |i: usize, j: usize, k: usize| i + j * nx + k * nx * ny;
    let cell = |i: usize, j: usize, k: usize| i + j * cx + k * cx * cy;
    for k in 0..cz {
        for j in 0..cy {
            out.push((
                cell(0, j, k),
                [pt(0, j, k), pt(0, j, k + 1), pt(0, j + 1, k + 1), pt(0, j + 1, k)],
            ));
            out.push((
                cell(cx - 1, j, k),
                [
                    pt(nx - 1, j, k),
                    pt(nx - 1, j + 1, k),
                    pt(nx - 1, j + 1, k + 1),
                    pt(nx - 1, j, k + 1),
                ],
            ));
        }
    }
}

fn image_quad_faces_3d(dims: [usize; 3]) -> Vec<(usize, [usize; 4])> {
    let [cx, cy, cz] = dims.map(|d| d.saturating_sub(1));
    let mut out = Vec::with_capacity(2 * (cx * cy + cy * cz + cz * cx));
    push_z_faces(dims, &mut out);
    push_y_faces(dims, &mut out);
    push_x_faces(dims, &mut out);
    out
}

fn image_quad_faces_2d(dims: [usize; 3]) -> Vec<(usize, [usize; 4])> {
    let [nx, ny, nz] = dims;
    let pt = |i: usize, j: usize, k: usize| i + j * nx + k * nx * ny;
    let mut out = Vec::new();
    if nz == 1 {
        let cx = nx - 1;
        for j in 0..(ny - 1) {
            for i in 0..cx {
                out.push((
                    i + j * cx,
                    [pt(i, j, 0), pt(i + 1, j, 0), pt(i + 1, j + 1, 0), pt(i, j + 1, 0)],
                ));
            }
        }
    } else if ny == 1 {
        let cx = nx - 1;
        for k in 0..(nz - 1) {
            for i in 0..cx {
                out.push((
                    i + k * cx,
                    [pt(i, 0, k), pt(i + 1, 0, k), pt(i + 1, 0, k + 1), pt(i, 0, k + 1)],
                ));
            }
        }
    } else {
        let cy = ny - 1;
        for k in 0..(nz - 1) {
            for j in 0..cy {
                out.push((
                    j + k * cy,
                    [pt(0, j, k), pt(0, j + 1, k), pt(0, j + 1, k + 1), pt(0, j, k + 1)],
                ));
            }
        }
    }
    out
}

fn image_surface_quads(dims: [usize; 3]) -> Vec<(usize, [usize; 4])> {
    let active = dims.iter().filter(|&&d| d > 1).count();
    let has_zero = dims.contains(&0);
    if has_zero || active < 2 {
        return Vec::new();
    }
    if active == 3 { image_quad_faces_3d(dims) } else { image_quad_faces_2d(dims) }
}

impl Filter<ImageData> for ExtractSurface {
    type Output = PolyData;

    fn execute(&self, input: &ImageData) -> Result<PolyData, Error> {
        let quads = image_surface_quads(input.dimensions());
        let mut used = vec![false; input.n_points()];
        for (_, corners) in &quads {
            for &p in corners {
                used[p] = true;
            }
        }
        let mut kept_points = Vec::new();
        let mut remap = vec![-1_i64; input.n_points()];
        for (p, &flag) in used.iter().enumerate() {
            if flag {
                remap[p] = i64::try_from(kept_points.len()).unwrap_or(i64::MAX);
                kept_points.push(p);
            }
        }
        let mut offsets = Vec::with_capacity(quads.len() + 1);
        let mut conn = Vec::with_capacity(quads.len() * 4);
        let mut kept_cells = Vec::with_capacity(quads.len());
        offsets.push(0_i64);
        for (cid, corners) in &quads {
            kept_cells.push(*cid);
            for &p in corners {
                conn.push(remap[p]);
            }
            offsets.push(i64::try_from(conn.len()).unwrap_or(i64::MAX));
        }

        let points = image_points_f64(input, &kept_points)?;
        let polys = CellArray::new(Arc::from(offsets), Arc::from(conn))?;
        let point_data = gather_attributes(input.point_data(), &kept_points)?;
        let cell_data = gather_attributes(input.cell_data(), &kept_cells)?;

        let poly = PolyData::new(
            points,
            CellArray::empty(),
            CellArray::empty(),
            polys,
            CellArray::empty(),
        )?
        .with_point_data(point_data)?
        .with_cell_data(cell_data)?
        .with_field_data(input.field_data().clone());
        Ok(poly)
    }
}

#[cfg(test)]
mod tests {
    use viskit_core::{Array, Attributes, DataArray, Points};

    use super::*;

    fn image_with_cell_ids(dims: [usize; 3]) -> ImageData {
        let img = ImageData::new(dims, [0.0; 3], [1.0; 3]).expect("img");
        let n_cells = img.n_cells();
        let ids: Vec<f64> = (0..n_cells).map(|c| f64::from(u32::try_from(c).expect("c"))).collect();
        let mut cd = Attributes::new();
        cd.push(Array::new("cid", 1, DataArray::F64(Arc::from(ids))).expect("arr"));
        img.with_cell_data(cd).expect("cd")
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "unit-spaced non-negative test grid coordinates"
    )]
    fn floor_index(v: f64) -> usize {
        (v - 1e-6).max(0.0).floor() as usize
    }

    fn assert_unit_quads_and_cell_ids(out: &PolyData, dims: [usize; 3], expected_quads: usize) {
        assert_eq!(out.polys().len(), expected_quads);
        let DataArray::F64(raw) = out.points().data() else { panic!("expected F64") };
        let pts = raw.as_chunks::<3>().0;
        let DataArray::F64(cids) = out.cell_data().get("cid").expect("cid").data() else {
            panic!("expected F64 cid")
        };
        let cx = dims[0].saturating_sub(1).max(1);
        let cy = dims[1].saturating_sub(1).max(1);
        for (qi, q) in out.polys().iter().enumerate() {
            assert_eq!(q.len(), 4);
            let mut center = [0.0; 3];
            for e in 0..4 {
                let a = pts[usize::try_from(q[e]).expect("a")];
                let b = pts[usize::try_from(q[(e + 1) % 4]).expect("b")];
                let d2 = (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2);
                assert!((d2 - 1.0).abs() < 1e-11, "non-unit quad edge: {a:?} -> {b:?}");
                for ax in 0..3 {
                    center[ax] += a[ax] * 0.25;
                }
            }
            let (ix, iy, iz) =
                (floor_index(center[0]), floor_index(center[1]), floor_index(center[2]));
            let want = f64::from(u32::try_from(ix + iy * cx + iz * cx * cy).expect("want"));
            assert!(
                (cids[qi] - want).abs() < 1e-9,
                "quad {qi} at {center:?}: got {}, want {want}",
                cids[qi]
            );
        }
    }

    /// Holds `ExtractSurface` to deterministic face ordering on `Wedge` and `Pyramid` and exact
    /// unit-square exterior quads and cell IDs on 3D, 2D, and degenerate `ImageData`.
    #[test]
    fn extract_surface_orders_wedge_pyramid_faces_and_emits_unit_quads_on_4x5x6_image() {
        // Wedge: 2 tris (face_id 0, 1) followed by 3 quads (face_id 2, 3, 4).
        let w_pts = Points::new(DataArray::F64(Arc::from([
            0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 1.0,
            1.0,
        ])))
        .expect("w_pts");
        let wedge = UnstructuredGrid::new(
            w_pts,
            CellArray::new(Arc::from([0, 6]), Arc::from([0, 1, 2, 3, 4, 5])).expect("wc"),
            Arc::from([CellType::Wedge]),
        )
        .expect("wedge");
        let w_out = ExtractSurface::new().execute(&wedge).expect("w_out");
        let w_lens: Vec<usize> = w_out.polys().iter().map(<[i64]>::len).collect();
        assert_eq!(w_lens, vec![3, 3, 4, 4, 4]);

        // Pyramid with apex at point 0 (tri key < quad key): quad (face_id 0) must still sort
        // before all 4 tris (face_id 1..=4).
        let p_pts = Points::new(DataArray::F64(Arc::from([
            0.5, 0.5, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0,
        ])))
        .expect("p_pts");
        let pyr = UnstructuredGrid::new(
            p_pts,
            CellArray::new(Arc::from([0, 5]), Arc::from([1, 2, 3, 4, 0])).expect("pc"),
            Arc::from([CellType::Pyramid]),
        )
        .expect("pyr");
        let p_out = ExtractSurface::new().execute(&pyr).expect("p_out");
        let p_lens: Vec<usize> = p_out.polys().iter().map(<[i64]>::len).collect();
        assert_eq!(p_lens, vec![4, 3, 3, 3, 3]);

        // 3D 4x5x6, 2D in all three planes, and degenerate 1D/empty images.
        for (dims, quads) in [([4, 5, 6], 94), ([4, 5, 1], 12), ([4, 1, 5], 12), ([1, 4, 5], 12)] {
            let out = ExtractSurface::new().execute(&image_with_cell_ids(dims)).expect("img");
            assert_unit_quads_and_cell_ids(&out, dims, quads);
        }
        assert_eq!(image_surface_quads([4, 1, 1]).len(), 0);
        assert_eq!(image_surface_quads([0, 4, 5]).len(), 0);
    }
}
