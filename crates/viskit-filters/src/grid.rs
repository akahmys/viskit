//! Shared grid topology, coordinate expansion, and point geometry helpers.

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{CellType, DataArray, ImageData, Points, PolyData};

use crate::gather::from_u64;
use crate::{Error, Plane};

/// Borrowed cell slice for indexed mesh operations.
pub(crate) struct IndexedCell<'a> {
    pub(crate) cell_type: CellType,
    pub(crate) points: &'a [i64],
}

/// The cells of `input` in VTK's order, its vertices, lines, polygons and strips, each as
/// the cell type that holds any number of points of its kind.
pub(crate) fn poly_cells(input: &PolyData) -> Vec<IndexedCell<'_>> {
    let mut cells = Vec::with_capacity(input.n_cells());
    let buckets = [
        (input.verts(), CellType::PolyVertex),
        (input.lines(), CellType::PolyLine),
        (input.polys(), CellType::Polygon),
        (input.strips(), CellType::TriangleStrip),
    ];
    for (bucket, cell_type) in buckets {
        cells.extend(bucket.iter().map(|points| IndexedCell { cell_type, points }));
    }
    cells
}

/// Dimension-aware cell corner topology across 0D–3D `ImageData` grids.
pub(crate) struct ImageTopology {
    nx: usize,
    stride_xy: usize,
    cx: usize,
    cy: usize,
    active_strides: [usize; 3],
    pub(crate) n_corners: usize,
    cell_type: CellType,
}

impl ImageTopology {
    pub(crate) fn from_dimensions(dims: [usize; 3]) -> Self {
        let [nx, ny, nz] = dims;
        let stride_xy = nx * ny;
        let cx = (nx - 1).max(1);
        let cy = (ny - 1).max(1);
        let mut active_strides = [0_usize; 3];
        let mut active = 0_usize;
        for (dim, stride) in [(nx, 1), (ny, nx), (nz, stride_xy)] {
            if dim > 1 {
                active_strides[active] = stride;
                active += 1;
            }
        }
        let (cell_type, n_corners) = match active {
            0 => (CellType::Vertex, 1),
            1 => (CellType::Line, 2),
            2 => (CellType::Pixel, 4),
            _ => (CellType::Voxel, 8),
        };
        Self { nx, stride_xy, cx, cy, active_strides, n_corners, cell_type }
    }

    pub(crate) fn cell_type(&self) -> CellType {
        self.cell_type
    }

    pub(crate) fn corners(&self, cell_index: usize) -> ([usize; 8], usize) {
        let i = cell_index % self.cx;
        let j = (cell_index / self.cx) % self.cy;
        let k = cell_index / (self.cx * self.cy);
        let base = i + j * self.nx + k * self.stride_xy;
        let mut out = [0_usize; 8];
        for (corner, slot) in out[..self.n_corners].iter_mut().enumerate() {
            let mut offset = base;
            for (bit, &stride) in self.active_strides.iter().enumerate() {
                if (corner >> bit) & 1 != 0 {
                    offset += stride;
                }
            }
            *slot = offset;
        }
        (out, self.n_corners)
    }
}

/// Expands all `ImageData` points in index order into explicit `Float64` coordinates.
pub(crate) fn all_image_points_f64(image: &ImageData) -> Result<Points, Error> {
    let [nx, ny, _] = image.dimensions();
    let origin = image.origin();
    let spacing = image.spacing();
    let stride_xy = nx * ny;
    let mut coords = vec![0.0_f64; image.n_points() * 3];
    coords.par_chunks_exact_mut(3).enumerate().for_each(|(pt, dst)| {
        let ijk = [pt % nx, (pt / nx) % ny, pt / stride_xy];
        for axis in 0..3 {
            let c = u64::try_from(ijk[axis]).unwrap_or(u64::MAX);
            dst[axis] = origin[axis] + from_u64(c) * spacing[axis];
        }
    });
    Ok(Points::new(DataArray::F64(Arc::from(coords)))?)
}

/// Expands selected `ImageData` point indices into explicit `Float64` coordinates.
pub(crate) fn image_points_f64(image: &ImageData, kept_points: &[usize]) -> Result<Points, Error> {
    let [nx, ny, _] = image.dimensions();
    let origin = image.origin();
    let spacing = image.spacing();
    let stride_xy = nx * ny;
    let mut coords = vec![0.0_f64; kept_points.len() * 3];
    coords.par_chunks_exact_mut(3).zip(kept_points.par_iter()).for_each(|(dst, &pt)| {
        let i = pt % nx;
        let j = (pt / nx) % ny;
        let k = pt / stride_xy;
        let ijk = [i, j, k];
        for axis in 0..3 {
            let c = u64::try_from(ijk[axis]).unwrap_or(u64::MAX);
            dst[axis] = origin[axis] + from_u64(c) * spacing[axis];
        }
    });
    Ok(Points::new(DataArray::F64(Arc::from(coords)))?)
}

/// Reads point `index` as `[f64; 3]` from `F32` or `F64` point storage.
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

/// Computes signed distances from `plane` for all vertices in `points` in parallel.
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
