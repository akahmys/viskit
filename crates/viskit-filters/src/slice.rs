//! `Slice`: plane cutting across `ImageData`, `UnstructuredGrid`, and `PolyData` (ADR-0031).

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{CellArray, CellType, DataArray, ImageData, Points, PolyData, UnstructuredGrid};

use crate::gather::{EdgeSample, from_u64, gather_attributes, interpolate_attributes};
use crate::marching_cubes::{EDGES, TABLE};
use crate::slice_mesh::{IndexedCell, SliceMeshInput, slice_indexed_cells};
use crate::threshold::{ImageTopology, image_points_f64};
use crate::{Error, Filter, Plane};

/// Slices `ImageData`, `UnstructuredGrid`, or `PolyData` along one or more signed distance
/// offsets from a [`Plane`] (ADR-0031).
///
/// Corners are classified by `d >= offset` versus `d < offset`, emitting triangles wound along
/// `-plane.normal()` for 3D cells, lines for 2D cells, and vertices for 1D/0D cells. Cells
/// containing any non-finite coordinate are skipped, shared intersections are welded
/// topologically, degenerate cells and unreferenced points are dropped, all `point_data`
/// arrays are linearly interpolated, `cell_data` is copied from cut source cells, active roles
/// are preserved, and `field_data` is shared.
#[derive(Debug, Clone, PartialEq)]
pub struct Slice {
    plane: Plane,
    offsets: Vec<f64>,
}

impl Slice {
    /// Slices along `plane` at zero signed distance (`offset = 0.0`).
    #[must_use]
    pub fn plane(plane: Plane) -> Self {
        Self { plane, offsets: vec![0.0] }
    }

    /// Slices along `plane` at every signed distance in `offsets`, concatenating results per
    /// offset in caller order.
    ///
    /// # Errors
    ///
    /// [`Error::NoSliceOffsets`] if `offsets` is empty, and [`Error::NonFiniteOffset`] at the
    /// first non-finite offset.
    pub fn offsets(plane: Plane, offsets: impl IntoIterator<Item = f64>) -> Result<Self, Error> {
        let collected: Vec<f64> = offsets.into_iter().collect();
        if collected.is_empty() {
            return Err(Error::NoSliceOffsets);
        }
        for &off in &collected {
            if !off.is_finite() {
                return Err(Error::NonFiniteOffset(off));
            }
        }
        Ok(Self { plane, offsets: collected })
    }
}

impl Filter<ImageData> for Slice {
    type Output = PolyData;

    fn execute(&self, input: &ImageData) -> Result<PolyData, Error> {
        slice_image_data(input, &self.plane, &self.offsets)
    }
}

impl Filter<UnstructuredGrid> for Slice {
    type Output = PolyData;

    fn execute(&self, input: &UnstructuredGrid) -> Result<PolyData, Error> {
        slice_unstructured(input, &self.plane, &self.offsets)
    }
}

impl Filter<PolyData> for Slice {
    type Output = PolyData;

    fn execute(&self, input: &PolyData) -> Result<PolyData, Error> {
        slice_polydata(input, &self.plane, &self.offsets)
    }
}

fn slice_unstructured(
    input: &UnstructuredGrid,
    plane: &Plane,
    offsets: &[f64],
) -> Result<PolyData, Error> {
    let mut cells = Vec::with_capacity(input.n_cells());
    for (idx, &cell_type) in input.types().iter().enumerate() {
        cells.push(IndexedCell { cell_type, points: input.cells().cell(idx).unwrap_or(&[]) });
    }
    slice_indexed_cells(&SliceMeshInput {
        points: input.points(),
        point_data: input.point_data(),
        cell_data: input.cell_data(),
        field_data: input.field_data(),
        cells: &cells,
        plane,
        offsets,
    })
}

fn slice_polydata(input: &PolyData, plane: &Plane, offsets: &[f64]) -> Result<PolyData, Error> {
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
    slice_indexed_cells(&SliceMeshInput {
        points: input.points(),
        point_data: input.point_data(),
        cell_data: input.cell_data(),
        field_data: input.field_data(),
        cells: &cells,
        plane,
        offsets,
    })
}

fn slice_image_data(image: &ImageData, plane: &Plane, offsets: &[f64]) -> Result<PolyData, Error> {
    if image.n_points() == 0 {
        return empty_image_slice(image);
    }
    let dims = image.dimensions();
    if dims[0] >= 2 && dims[1] >= 2 && dims[2] >= 2 {
        return slice_image_3d(image, plane, offsets);
    }
    slice_lower_image(image, plane, offsets)
}

fn empty_image_slice(image: &ImageData) -> Result<PolyData, Error> {
    let points = Points::new(DataArray::F64(Arc::from([])))?;
    let point_data = gather_attributes(image.point_data(), &[])?;
    let cell_data = gather_attributes(image.cell_data(), &[])?;
    let empty = CellArray::empty;
    Ok(PolyData::new(points, empty(), empty(), empty(), empty())?
        .with_point_data(point_data)?
        .with_cell_data(cell_data)?
        .with_field_data(image.field_data().clone()))
}

fn slice_lower_image(image: &ImageData, plane: &Plane, offsets: &[f64]) -> Result<PolyData, Error> {
    let pt_ids: Vec<usize> = (0..image.n_points()).collect();
    let points = image_points_f64(image, &pt_ids)?;
    let topo = ImageTopology::from_dimensions(image.dimensions());
    let n_cells = image.n_cells();
    let mut flat = Vec::with_capacity(n_cells * 4);
    for c in 0..n_cells {
        let (corners, len) = topo.corners(c);
        for &pt in &corners[..len] {
            flat.push(i64::try_from(pt).unwrap_or(i64::MAX));
        }
    }
    let stride = topo.corners(0).1;
    let cells: Vec<IndexedCell<'_>> = flat
        .chunks_exact(stride)
        .map(|pts| IndexedCell { cell_type: topo.cell_type(), points: pts })
        .collect();
    slice_indexed_cells(&SliceMeshInput {
        points: &points,
        point_data: image.point_data(),
        cell_data: image.cell_data(),
        field_data: image.field_data(),
        cells: &cells,
        plane,
        offsets,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum SliceVKey {
    Corner(usize),
    Edge { axis: u8, p0: usize },
}

fn slice_image_3d(image: &ImageData, plane: &Plane, offsets: &[f64]) -> Result<PolyData, Error> {
    let mut coords = Vec::new();
    let mut samples = Vec::new();
    let mut connectivity = Vec::new();
    let mut source_cells = Vec::new();
    for &offset in offsets {
        extract_image_slice(
            image,
            plane,
            offset,
            &mut coords,
            &mut samples,
            &mut connectivity,
            &mut source_cells,
        );
    }
    let n_tris = source_cells.len();
    let off: Vec<i64> = (0..=n_tris).map(|t| i64::try_from(t * 3).unwrap_or(i64::MAX)).collect();
    let points = Points::new(DataArray::F64(Arc::from(coords)))?;
    let polys = CellArray::new(Arc::from(off), Arc::from(connectivity))?;
    let point_data = interpolate_attributes(image.point_data(), &samples)?;
    let cell_data = gather_attributes(image.cell_data(), &source_cells)?;
    let empty = CellArray::empty;
    Ok(PolyData::new(points, empty(), empty(), polys, empty())?
        .with_point_data(point_data)?
        .with_cell_data(cell_data)?
        .with_field_data(image.field_data().clone()))
}

fn extract_image_slice(
    image: &ImageData,
    plane: &Plane,
    offset: f64,
    coords: &mut Vec<f64>,
    samples: &mut Vec<EdgeSample>,
    connectivity: &mut Vec<i64>,
    source_cells: &mut Vec<usize>,
) {
    let nz = image.dimensions()[2];
    let slabs: Vec<Vec<(usize, [SliceVKey; 3])>> =
        (0..nz - 1).into_par_iter().map(|k| slice_voxel_slab(image, plane, offset, k)).collect();
    let total_tris: usize = slabs.iter().map(Vec::len).sum();
    let mut keys = Vec::with_capacity(total_tris * 3);
    for slab in &slabs {
        for &(_, tri) in slab {
            keys.extend_from_slice(&tri);
        }
    }
    keys.sort_unstable();
    keys.dedup();
    let eval: Vec<([f64; 3], EdgeSample)> =
        keys.par_iter().map(|&key| eval_slice_vkey(image, plane, offset, key)).collect();
    let base_vertex = samples.len();
    for (pos, sample) in eval {
        coords.extend_from_slice(&pos);
        samples.push(sample);
    }
    remap_slice_conn(&slabs, &keys, base_vertex, connectivity, source_cells);
}

fn remap_slice_conn(
    slabs: &[Vec<(usize, [SliceVKey; 3])>],
    keys: &[SliceVKey],
    base_vertex: usize,
    connectivity: &mut Vec<i64>,
    source_cells: &mut Vec<usize>,
) {
    for slab in slabs {
        for &(cell_index, tri) in slab {
            for key in tri {
                let local = keys.binary_search(&key).unwrap_or_default();
                connectivity.push(i64::try_from(base_vertex + local).unwrap_or(i64::MAX));
            }
            source_cells.push(cell_index);
        }
    }
}

fn slice_voxel_slab(
    image: &ImageData,
    plane: &Plane,
    offset: f64,
    k: usize,
) -> Vec<(usize, [SliceVKey; 3])> {
    let [nx, ny, _] = image.dimensions();
    let (cx, cy) = (nx - 1, ny - 1);
    let stride_xy = nx * ny;
    let mut out = Vec::new();
    for j in 0..cy {
        for i in 0..cx {
            let base_pt = i + nx * (j + ny * k);
            let Some(cd) = read_voxel_distances(image, plane, [i, j, k]) else {
                continue;
            };
            let cell = &TABLE[usize::from(voxel_mask(&cd, offset))];
            let cell_index = i + cx * (j + cy * k);
            for tri_idx in 0..usize::from(cell.count) {
                let e = cell.tris[tri_idx];
                let va = slice_voxel_edge(e[0], base_pt, nx, stride_xy, &cd, offset);
                let vb = slice_voxel_edge(e[1], base_pt, nx, stride_xy, &cd, offset);
                let vc = slice_voxel_edge(e[2], base_pt, nx, stride_xy, &cd, offset);
                if va != vb && vb != vc {
                    out.push((cell_index, [va, vb, vc]));
                }
            }
        }
    }
    out
}

fn read_voxel_distances(
    image: &ImageData,
    plane: &Plane,
    base_ijk: [usize; 3],
) -> Option<[f64; 8]> {
    let origin = image.origin();
    let spacing = image.spacing();
    let mut cd = [0.0_f64; 8];
    for (c, slot) in cd.iter_mut().enumerate() {
        let ijk =
            [base_ijk[0] + (c & 1), base_ijk[1] + ((c >> 1) & 1), base_ijk[2] + ((c >> 2) & 1)];
        let d = plane.signed_distance(ijk_world_pos(origin, spacing, ijk));
        if !d.is_finite() {
            return None;
        }
        *slot = d;
    }
    Some(cd)
}

fn voxel_corner_pt(base: usize, nx: usize, stride_xy: usize, corner: usize) -> usize {
    base + (corner & 1) + ((corner >> 1) & 1) * nx + ((corner >> 2) & 1) * stride_xy
}

fn voxel_mask(cd: &[f64; 8], offset: f64) -> u8 {
    let mut mask = 0_u8;
    for (c, &d) in cd.iter().enumerate() {
        if d >= offset {
            mask |= 1_u8 << c;
        }
    }
    mask
}

fn slice_voxel_edge(
    edge: u8,
    base: usize,
    nx: usize,
    stride_xy: usize,
    cd: &[f64; 8],
    offset: f64,
) -> SliceVKey {
    let [c0, c1] = EDGES[usize::from(edge)];
    let t = (offset - cd[usize::from(c0)]) / (cd[usize::from(c1)] - cd[usize::from(c0)]);
    let p0 = voxel_corner_pt(base, nx, stride_xy, usize::from(c0));
    if t <= 0.0 {
        return SliceVKey::Corner(p0);
    }
    if t >= 1.0 {
        return SliceVKey::Corner(voxel_corner_pt(base, nx, stride_xy, usize::from(c1)));
    }
    SliceVKey::Edge { axis: edge / 4, p0 }
}

fn ijk_world_pos(origin: [f64; 3], spacing: [f64; 3], ijk: [usize; 3]) -> [f64; 3] {
    [0, 1, 2].map(|a| origin[a] + from_u64(u64::try_from(ijk[a]).unwrap_or(u64::MAX)) * spacing[a])
}

fn voxel_ijk(point_index: usize, nx: usize, ny: usize) -> [usize; 3] {
    [point_index % nx, (point_index / nx) % ny, point_index / (nx * ny)]
}

fn eval_slice_vkey(
    image: &ImageData,
    plane: &Plane,
    offset: f64,
    key: SliceVKey,
) -> ([f64; 3], EdgeSample) {
    let [nx, ny, _] = image.dimensions();
    let (origin, spacing) = (image.origin(), image.spacing());
    match key {
        SliceVKey::Corner(p) => (
            ijk_world_pos(origin, spacing, voxel_ijk(p, nx, ny)),
            EdgeSample { p0: p, p1: p, t: 0.0 },
        ),
        SliceVKey::Edge { axis, p0 } => {
            let strides = [1, nx, nx * ny];
            let a = usize::from(axis);
            let p1 = p0 + strides[a];
            let d0 = plane.signed_distance(ijk_world_pos(origin, spacing, voxel_ijk(p0, nx, ny)));
            let d1 = plane.signed_distance(ijk_world_pos(origin, spacing, voxel_ijk(p1, nx, ny)));
            let t = (offset - d0) / (d1 - d0);
            let ijk = voxel_ijk(p0, nx, ny);
            let pos = [0, 1, 2].map(|d| {
                let c = from_u64(u64::try_from(ijk[d]).unwrap_or(u64::MAX))
                    + if d == a { t } else { 0.0 };
                origin[d] + c * spacing[d]
            });
            (pos, EdgeSample { p0, p1, t })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_constructor_rejects_empty_and_non_finite_values() {
        let p = Plane::from_origin_normal([0.0; 3], [0.0, 0.0, 1.0]).expect("plane");
        assert_eq!(Slice::offsets(p, []), Err(Error::NoSliceOffsets));
        for bad in [f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(Slice::offsets(p, [0.0, bad]), Err(Error::NonFiniteOffset(bad)));
        }
        assert!(matches!(
            Slice::offsets(p, [0.0, f64::NAN]),
            Err(Error::NonFiniteOffset(x)) if x.is_nan()
        ));
    }
}
