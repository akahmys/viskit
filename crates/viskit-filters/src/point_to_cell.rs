//! Point-to-cell attribute averaging filter (`PointDataToCellData`, ADR-0045).

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{Array, Attribute, Attributes, DataArray, ImageData, PolyData, UnstructuredGrid};

use crate::gather::{from_i64, from_u64, len_f64};
use crate::grid::{ImageTopology, poly_cells};
use crate::{Error, Filter};

/// Averages `point_data` arrays onto dataset cells (`cell_data`) (ADR-0045).
///
/// For each cell, every array in `point_data` is averaged uniformly over the cell's vertices
/// (empty cells receive `0`). Matching VTK 9.7.2's `vtkPointDataToCellData`, `Float64` arrays
/// remain `Float64` and all other numeric types are emitted as `Float32`. By default
/// `point_data` is cleared in the output (call [`Self::pass_point_data`] to retain it),
/// converted arrays overwrite any existing `cell_data` array of the same name, active
/// `point_data` roles are promoted onto `cell_data`, and geometry and `field_data` are shared.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PointDataToCellData {
    pass_point_data: bool,
}

impl PointDataToCellData {
    /// Creates a point-to-cell filter that drops `point_data` by default.
    #[must_use]
    pub const fn new() -> Self {
        Self { pass_point_data: false }
    }

    /// Controls whether the input's `point_data` is retained in the output (default `false`).
    #[must_use]
    pub const fn pass_point_data(mut self, pass: bool) -> Self {
        self.pass_point_data = pass;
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

#[expect(
    clippy::cast_possible_truncation,
    reason = "VTK vtkPointDataToCellData emits Float32 for non-Float64 point arrays"
)]
fn to_f32(v: f64) -> f32 {
    v as f32
}

fn average_cell_slice(data: &DataArray, comps: usize, pts: &[i64], acc: &mut [f64]) {
    if pts.is_empty() {
        return;
    }
    let inv = 1.0 / len_f64(pts.len());
    for &id in pts {
        if let Ok(p) = usize::try_from(id) {
            let base = p * comps;
            for (c, slot) in acc.iter_mut().enumerate() {
                *slot += read_f64(data, base + c);
            }
        }
    }
    for slot in acc.iter_mut() {
        *slot *= inv;
    }
}

fn average_array_cells(array: &Array, cells: &[&[i64]]) -> DataArray {
    let comps = array.components();
    let data = array.data();
    let n_cells = cells.len();
    if matches!(data, DataArray::F64(_)) {
        let mut out = vec![0.0_f64; n_cells * comps];
        out.par_chunks_exact_mut(comps).zip(cells.par_iter()).for_each(|(dst, pts)| {
            average_cell_slice(data, comps, pts, dst);
        });
        DataArray::F64(Arc::from(out))
    } else {
        let mut out = vec![0.0_f32; n_cells * comps];
        out.par_chunks_exact_mut(comps).zip(cells.par_iter()).for_each(|(dst, pts)| {
            let mut acc = vec![0.0_f64; comps];
            average_cell_slice(data, comps, pts, &mut acc);
            for (slot, val) in dst.iter_mut().zip(acc) {
                *slot = to_f32(val);
            }
        });
        DataArray::F32(Arc::from(out))
    }
}

fn average_array_image(array: &Array, topo: &ImageTopology, n_cells: usize) -> DataArray {
    let comps = array.components();
    let data = array.data();
    let inv = 1.0 / len_f64(topo.n_corners);
    if matches!(data, DataArray::F64(_)) {
        let mut out = vec![0.0_f64; n_cells * comps];
        out.par_chunks_exact_mut(comps).enumerate().for_each(|(cid, dst)| {
            let (corners, len) = topo.corners(cid);
            for &p in &corners[..len] {
                let base = p * comps;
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
        let mut out = vec![0.0_f32; n_cells * comps];
        out.par_chunks_exact_mut(comps).enumerate().for_each(|(cid, dst)| {
            let (corners, len) = topo.corners(cid);
            let mut acc = vec![0.0_f64; comps];
            for &p in &corners[..len] {
                let base = p * comps;
                for (c, slot) in acc.iter_mut().enumerate() {
                    *slot += read_f64(data, base + c);
                }
            }
            for (slot, val) in dst.iter_mut().zip(acc) {
                *slot = to_f32(val * inv);
            }
        });
        DataArray::F32(Arc::from(out))
    }
}

fn merge_cell_attributes(
    existing_cell: &Attributes,
    source_point: &Attributes,
    converted: Vec<Array>,
) -> Result<Attributes, Error> {
    const ROLES: [Attribute; 5] = [
        Attribute::Scalars,
        Attribute::Vectors,
        Attribute::Normals,
        Attribute::TCoords,
        Attribute::Tensors,
    ];

    let mut out_arrays: Vec<Array> = existing_cell.arrays().to_vec();
    let mut active_indices: [Option<usize>; 5] = [None; 5];
    for (r_idx, role) in ROLES.iter().enumerate() {
        if let Some(active) = existing_cell.active(*role) {
            active_indices[r_idx] =
                existing_cell.arrays().iter().position(|a| std::ptr::eq(a, active));
        }
    }

    let mut pt_to_out = Vec::with_capacity(converted.len());
    for arr in converted {
        if let Some(pos) = out_arrays.iter().position(|a| a.name() == arr.name()) {
            out_arrays[pos] = arr;
            pt_to_out.push(pos);
        } else {
            let pos = out_arrays.len();
            out_arrays.push(arr);
            pt_to_out.push(pos);
        }
    }

    for (r_idx, role) in ROLES.iter().enumerate() {
        if let Some(active) = source_point.active(*role)
            && let Some(pt_idx) = source_point.arrays().iter().position(|a| std::ptr::eq(a, active))
        {
            active_indices[r_idx] = Some(pt_to_out[pt_idx]);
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

impl Filter<ImageData> for PointDataToCellData {
    type Output = ImageData;

    fn execute(&self, input: &ImageData) -> Result<ImageData, Error> {
        let dims = input.dimensions();
        let n_cells = input.n_cells();
        let mut converted = Vec::with_capacity(input.point_data().arrays().len());
        if n_cells == 0 {
            for array in input.point_data().arrays() {
                let data = if matches!(array.data(), DataArray::F64(_)) {
                    DataArray::F64(Arc::from([]))
                } else {
                    DataArray::F32(Arc::from([]))
                };
                converted.push(Array::new(array.name(), array.components(), data)?);
            }
        } else {
            let topo = ImageTopology::from_dimensions(dims);
            for array in input.point_data().arrays() {
                let data = average_array_image(array, &topo, n_cells);
                converted.push(Array::new(array.name(), array.components(), data)?);
            }
        }
        let cell_data = merge_cell_attributes(input.cell_data(), input.point_data(), converted)?;
        let point_data =
            if self.pass_point_data { input.point_data().clone() } else { Attributes::new() };
        Ok(ImageData::new(dims, input.origin(), input.spacing())?
            .with_point_data(point_data)?
            .with_cell_data(cell_data)?
            .with_field_data(input.field_data().clone()))
    }
}

impl Filter<UnstructuredGrid> for PointDataToCellData {
    type Output = UnstructuredGrid;

    fn execute(&self, input: &UnstructuredGrid) -> Result<UnstructuredGrid, Error> {
        let cells: Vec<&[i64]> = input.cells().iter().collect();
        let mut converted = Vec::with_capacity(input.point_data().arrays().len());
        for array in input.point_data().arrays() {
            let data = average_array_cells(array, &cells);
            converted.push(Array::new(array.name(), array.components(), data)?);
        }
        let cell_data = merge_cell_attributes(input.cell_data(), input.point_data(), converted)?;
        let point_data =
            if self.pass_point_data { input.point_data().clone() } else { Attributes::new() };
        Ok(UnstructuredGrid::new(
            input.points().clone(),
            input.cells().clone(),
            Arc::from(input.types()),
        )?
        .with_point_data(point_data)?
        .with_cell_data(cell_data)?
        .with_field_data(input.field_data().clone()))
    }
}

impl Filter<PolyData> for PointDataToCellData {
    type Output = PolyData;

    fn execute(&self, input: &PolyData) -> Result<PolyData, Error> {
        let cells = poly_cells(input);
        let slices: Vec<&[i64]> = cells.iter().map(|c| c.points).collect();
        let mut converted = Vec::with_capacity(input.point_data().arrays().len());
        for array in input.point_data().arrays() {
            let data = average_array_cells(array, &slices);
            converted.push(Array::new(array.name(), array.components(), data)?);
        }
        let cell_data = merge_cell_attributes(input.cell_data(), input.point_data(), converted)?;
        let point_data =
            if self.pass_point_data { input.point_data().clone() } else { Attributes::new() };
        Ok(PolyData::new(
            input.points().clone(),
            input.verts().clone(),
            input.lines().clone(),
            input.polys().clone(),
            input.strips().clone(),
        )?
        .with_point_data(point_data)?
        .with_cell_data(cell_data)?
        .with_field_data(input.field_data().clone()))
    }
}

#[cfg(test)]
mod tests {
    use viskit_core::{CellArray, Points};

    use super::*;

    const TOL: f64 = 1e-11;

    /// Holds `PointDataToCellData` to exact multi-component averaging on `ImageData` (F64 and
    /// F32) and `PolyData` (F64) across cells with point IDs >= 2.
    #[test]
    fn point_to_cell_averages_multicomponent_f64_and_f32_arrays_on_image_and_poly() {
        let mut f64_vals = Vec::with_capacity(36);
        let mut f32_vals = Vec::with_capacity(36);
        for p in 1..=12_u16 {
            let (v64, v32) = (f64::from(p), f32::from(p));
            f64_vals.extend_from_slice(&[v64, 10.0 * v64, 100.0 * v64]);
            f32_vals.extend_from_slice(&[v32, 10.0 * v32, 100.0 * v32]);
        }
        let mut pd = Attributes::new();
        pd.push(Array::new("v64", 3, DataArray::F64(Arc::from(f64_vals))).expect("v64"));
        pd.push(Array::new("v32", 3, DataArray::F32(Arc::from(f32_vals))).expect("v32"));
        let img = ImageData::new([3, 2, 2], [0.0; 3], [1.0; 3])
            .expect("img")
            .with_point_data(pd)
            .expect("pd");
        let out = PointDataToCellData::new().execute(&img).expect("exec");
        let DataArray::F64(c64) = out.cell_data().get("v64").expect("c64").data() else {
            panic!("F64")
        };
        let DataArray::F32(c32) = out.cell_data().get("v32").expect("c32").data() else {
            panic!("F32")
        };
        for (i, want) in [6.0_f64, 60.0, 600.0, 7.0, 70.0, 700.0].into_iter().enumerate() {
            assert!((c64[i] - want).abs() < TOL);
            assert!((f64::from(c32[i]) - want).abs() < 1e-4);
        }

        let mut ppd = Attributes::new();
        let pv = [1.0, 10.0, 100.0, 2.0, 20.0, 200.0, 3.0, 30.0, 300.0, 6.0, 60.0, 600.0];
        ppd.push(Array::new("v", 3, DataArray::F64(Arc::from(pv))).expect("v"));
        let poly = PolyData::new(
            Points::new(DataArray::F64(Arc::from([0.0; 12]))).expect("pts"),
            CellArray::empty(),
            CellArray::empty(),
            CellArray::new(Arc::from([0, 3, 6]), Arc::from([0, 1, 2, 1, 2, 3])).expect("p"),
            CellArray::empty(),
        )
        .expect("poly")
        .with_point_data(ppd)
        .expect("pd");
        let pout = PointDataToCellData::new().execute(&poly).expect("pexec");
        let DataArray::F64(pc) = pout.cell_data().get("v").expect("pc").data() else {
            panic!("F64")
        };
        for (i, want) in
            [2.0_f64, 20.0, 200.0, 11.0 / 3.0, 110.0 / 3.0, 1100.0 / 3.0].into_iter().enumerate()
        {
            assert!((pc[i] - want).abs() < TOL);
        }
    }
}
