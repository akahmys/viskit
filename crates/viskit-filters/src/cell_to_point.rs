//! Cell-to-point attribute averaging filter (`CellDataToPointData`, ADR-0043).

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{Array, Attribute, Attributes, DataArray, ImageData, PolyData, UnstructuredGrid};

use crate::gather::{from_i64, from_u64, len_f64};
use crate::grid::poly_cells;
use crate::{Error, Filter};

/// Averages `cell_data` arrays onto dataset points (`point_data`) (ADR-0043).
///
/// For each point, every array in `cell_data` is averaged uniformly over all cells incident to
/// that point (isolated points receive `0`). Matching VTK 9.7.2's `vtkCellDataToPointData`,
/// `Float64` arrays remain `Float64` and all other numeric types are emitted as `Float32`.
/// By default `cell_data` is cleared in the output (call [`Self::pass_cell_data`] to keep it),
/// converted arrays overwrite any existing `point_data` array of the same name, active
/// `cell_data` roles are promoted onto `point_data`, and geometry and `field_data` are shared.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CellDataToPointData {
    pass_cell_data: bool,
}

impl CellDataToPointData {
    /// Creates a cell-to-point filter that drops `cell_data` by default.
    #[must_use]
    pub const fn new() -> Self {
        Self { pass_cell_data: false }
    }

    /// Controls whether the input's `cell_data` is retained in the output (default `false`).
    #[must_use]
    pub const fn pass_cell_data(mut self, pass: bool) -> Self {
        self.pass_cell_data = pass;
        self
    }
}

/// Compact CSR adjacency from each point to its incident cell indices.
struct PointAdjacency {
    offsets: Vec<usize>,
    cells: Vec<usize>,
}

impl PointAdjacency {
    fn from_cells(n_points: usize, cells: &[&[i64]]) -> Self {
        let mut counts = vec![0_usize; n_points];
        for cell in cells {
            for &id in *cell {
                if let Ok(p) = usize::try_from(id) {
                    counts[p] += 1;
                }
            }
        }
        let mut offsets = Vec::with_capacity(n_points + 1);
        let mut total = 0_usize;
        offsets.push(0);
        for &c in &counts {
            total += c;
            offsets.push(total);
        }
        let mut cursor = offsets[..n_points].to_vec();
        let mut flat = vec![0_usize; total];
        for (cell_id, cell) in cells.iter().enumerate() {
            for &id in *cell {
                if let Ok(p) = usize::try_from(id) {
                    let slot = cursor[p];
                    flat[slot] = cell_id;
                    cursor[p] = slot + 1;
                }
            }
        }
        Self { offsets, cells: flat }
    }

    fn incident(&self, point: usize) -> &[usize] {
        &self.cells[self.offsets[point]..self.offsets[point + 1]]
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

#[expect(
    clippy::cast_possible_truncation,
    reason = "VTK vtkCellDataToPointData emits Float32 for non-Float64 cell arrays"
)]
fn to_f32(v: f64) -> f32 {
    v as f32
}

fn average_array_by_adj(array: &Array, n_points: usize, adj: &PointAdjacency) -> DataArray {
    let comps = array.components();
    let data = array.data();
    if matches!(data, DataArray::F64(_)) {
        let mut out = vec![0.0_f64; n_points * comps];
        out.par_chunks_exact_mut(comps).enumerate().for_each(|(p, dst)| {
            let cells = adj.incident(p);
            if cells.is_empty() {
                return;
            }
            let inv = 1.0 / len_f64(cells.len());
            for &cid in cells {
                let base = cid * comps;
                for (c, slot) in dst.iter_mut().enumerate() {
                    *slot += read_f64(data, base + c);
                }
            }
            for slot in dst.iter_mut() {
                *slot *= inv;
            }
        });
        DataArray::F64(Arc::from(out))
    } else {
        let mut out = vec![0.0_f32; n_points * comps];
        out.par_chunks_exact_mut(comps).enumerate().for_each(|(p, dst)| {
            let cells = adj.incident(p);
            if cells.is_empty() {
                return;
            }
            let inv = 1.0 / len_f64(cells.len());
            let mut acc = vec![0.0_f64; comps];
            for &cid in cells {
                let base = cid * comps;
                for (c, slot) in acc.iter_mut().enumerate() {
                    *slot += read_f64(data, base + c);
                }
            }
            for (dst_c, sum) in dst.iter_mut().zip(acc) {
                *dst_c = to_f32(sum * inv);
            }
        });
        DataArray::F32(Arc::from(out))
    }
}

fn axis_cell_range(coord: usize, dim: usize) -> (usize, usize) {
    if dim <= 1 {
        (0, 0)
    } else {
        let max_cell = dim - 2;
        (coord.saturating_sub(1), coord.min(max_cell))
    }
}

fn average_image_point(
    data: &DataArray,
    comps: usize,
    dims: [usize; 3],
    point: usize,
    acc: &mut [f64],
) {
    let [nx, ny, nz] = dims;
    let cx = (nx - 1).max(1);
    let cy = (ny - 1).max(1);
    let i = point % nx;
    let j = (point / nx) % ny;
    let k = point / (nx * ny);
    let (i0, i1) = axis_cell_range(i, nx);
    let (j0, j1) = axis_cell_range(j, ny);
    let (k0, k1) = axis_cell_range(k, nz);
    let mut count = 0_usize;
    for ck in k0..=k1 {
        for cj in j0..=j1 {
            for ci in i0..=i1 {
                let cid = ci + cj * cx + ck * cx * cy;
                let base = cid * comps;
                for (c, slot) in acc.iter_mut().enumerate() {
                    *slot += read_f64(data, base + c);
                }
                count += 1;
            }
        }
    }
    let inv = 1.0 / len_f64(count);
    for slot in acc.iter_mut() {
        *slot *= inv;
    }
}

fn average_array_on_image(array: &Array, dims: [usize; 3], n_points: usize) -> DataArray {
    let comps = array.components();
    let data = array.data();
    if matches!(data, DataArray::F64(_)) {
        let mut out = vec![0.0_f64; n_points * comps];
        out.par_chunks_exact_mut(comps).enumerate().for_each(|(p, dst)| {
            average_image_point(data, comps, dims, p, dst);
        });
        DataArray::F64(Arc::from(out))
    } else {
        let mut out = vec![0.0_f32; n_points * comps];
        out.par_chunks_exact_mut(comps).enumerate().for_each(|(p, dst)| {
            let mut acc = vec![0.0_f64; comps];
            average_image_point(data, comps, dims, p, &mut acc);
            for (dst_c, sum) in dst.iter_mut().zip(acc) {
                *dst_c = to_f32(sum);
            }
        });
        DataArray::F32(Arc::from(out))
    }
}

fn merge_point_attributes(
    existing_point: &Attributes,
    source_cell: &Attributes,
    converted: Vec<Array>,
) -> Result<Attributes, Error> {
    const ROLES: [Attribute; 5] = [
        Attribute::Scalars,
        Attribute::Vectors,
        Attribute::Normals,
        Attribute::TCoords,
        Attribute::Tensors,
    ];

    let mut out_arrays: Vec<Array> = existing_point.arrays().to_vec();
    let mut active_indices: [Option<usize>; 5] = [None; 5];
    for (r_idx, role) in ROLES.iter().enumerate() {
        if let Some(active) = existing_point.active(*role) {
            active_indices[r_idx] =
                existing_point.arrays().iter().position(|a| std::ptr::eq(a, active));
        }
    }

    let mut cell_to_out = Vec::with_capacity(converted.len());
    for arr in converted {
        if let Some(pos) = out_arrays.iter().position(|a| a.name() == arr.name()) {
            out_arrays[pos] = arr;
            cell_to_out.push(pos);
        } else {
            let pos = out_arrays.len();
            out_arrays.push(arr);
            cell_to_out.push(pos);
        }
    }

    for (r_idx, role) in ROLES.iter().enumerate() {
        if let Some(active) = source_cell.active(*role)
            && let Some(cell_idx) =
                source_cell.arrays().iter().position(|a| std::ptr::eq(a, active))
        {
            active_indices[r_idx] = Some(cell_to_out[cell_idx]);
        }
    }

    let mut out = Attributes::new();
    for arr in out_arrays {
        out.push(arr);
    }
    for (r_idx, role) in ROLES.iter().enumerate() {
        if let Some(index) = active_indices[r_idx] {
            out.set_active(*role, index)?;
        }
    }
    Ok(out)
}

impl Filter<ImageData> for CellDataToPointData {
    type Output = ImageData;

    fn execute(&self, input: &ImageData) -> Result<ImageData, Error> {
        let dims = input.dimensions();
        let n_points = input.n_points();
        let mut converted = Vec::with_capacity(input.cell_data().arrays().len());
        for array in input.cell_data().arrays() {
            let data = if n_points == 0 {
                if matches!(array.data(), DataArray::F64(_)) {
                    DataArray::F64(Arc::from([]))
                } else {
                    DataArray::F32(Arc::from([]))
                }
            } else {
                average_array_on_image(array, dims, n_points)
            };
            converted.push(Array::new(array.name(), array.components(), data)?);
        }
        let point_data = merge_point_attributes(input.point_data(), input.cell_data(), converted)?;
        let cell_data =
            if self.pass_cell_data { input.cell_data().clone() } else { Attributes::new() };
        let image = ImageData::new(dims, input.origin(), input.spacing())?
            .with_point_data(point_data)?
            .with_cell_data(cell_data)?
            .with_field_data(input.field_data().clone());
        Ok(image)
    }
}

impl Filter<UnstructuredGrid> for CellDataToPointData {
    type Output = UnstructuredGrid;

    fn execute(&self, input: &UnstructuredGrid) -> Result<UnstructuredGrid, Error> {
        let n_points = input.n_points();
        let cell_slices: Vec<&[i64]> = input.cells().iter().collect();
        let adj = PointAdjacency::from_cells(n_points, &cell_slices);
        let mut converted = Vec::with_capacity(input.cell_data().arrays().len());
        for array in input.cell_data().arrays() {
            let data = average_array_by_adj(array, n_points, &adj);
            converted.push(Array::new(array.name(), array.components(), data)?);
        }
        let point_data = merge_point_attributes(input.point_data(), input.cell_data(), converted)?;
        let cell_data =
            if self.pass_cell_data { input.cell_data().clone() } else { Attributes::new() };
        let grid = UnstructuredGrid::new(
            input.points().clone(),
            input.cells().clone(),
            Arc::from(input.types()),
        )?
        .with_point_data(point_data)?
        .with_cell_data(cell_data)?
        .with_field_data(input.field_data().clone());
        Ok(grid)
    }
}

impl Filter<PolyData> for CellDataToPointData {
    type Output = PolyData;

    fn execute(&self, input: &PolyData) -> Result<PolyData, Error> {
        let n_points = input.n_points();
        let cells = poly_cells(input);
        let cell_slices: Vec<&[i64]> = cells.iter().map(|c| c.points).collect();
        let adj = PointAdjacency::from_cells(n_points, &cell_slices);
        let mut converted = Vec::with_capacity(input.cell_data().arrays().len());
        for array in input.cell_data().arrays() {
            let data = average_array_by_adj(array, n_points, &adj);
            converted.push(Array::new(array.name(), array.components(), data)?);
        }
        let point_data = merge_point_attributes(input.point_data(), input.cell_data(), converted)?;
        let cell_data =
            if self.pass_cell_data { input.cell_data().clone() } else { Attributes::new() };
        let poly = PolyData::new(
            input.points().clone(),
            input.verts().clone(),
            input.lines().clone(),
            input.polys().clone(),
            input.strips().clone(),
        )?
        .with_point_data(point_data)?
        .with_cell_data(cell_data)?
        .with_field_data(input.field_data().clone());
        Ok(poly)
    }
}
