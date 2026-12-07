//! Vertex and cell normal computation for `PolyData` (`PolyDataNormals`, ADR-0045).

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{Array, Attribute, Attributes, DataArray, Points, PolyData};

use crate::grid::mesh_point_xyz;
use crate::{Error, Filter};

/// Computes unit vertex normals (and optional cell normals) on a [`PolyData`] (ADR-0045).
///
/// Each polygon's unit normal is computed via Newell's method (exact cross product for
/// triangles), averaged across all polygons incident to each vertex, and normalized to unit
/// length (zero for unreferenced or degenerate vertices). The result is stored as a
/// 3-component `Float32` active `Normals` array named `"Normals"` on `point_data`, matching
/// VTK 9.7.2's `vtkPolyDataNormals`. Geometry and `field_data` are shared via `Arc`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PolyDataNormals {
    compute_cell_normals: bool,
}

impl PolyDataNormals {
    /// Creates a normal filter computing point normals only by default.
    #[must_use]
    pub const fn new() -> Self {
        Self { compute_cell_normals: false }
    }

    /// Controls whether unit polygon normals are also written to `cell_data` (default `false`).
    #[must_use]
    pub const fn compute_cell_normals(mut self, enable: bool) -> Self {
        self.compute_cell_normals = enable;
        self
    }
}

#[expect(clippy::cast_possible_truncation, reason = "VTK vtkPolyDataNormals emits Float32 normals")]
fn to_f32(v: f64) -> f32 {
    v as f32
}

fn polygon_unit_normal(points: &Points, raw: &[i64]) -> [f64; 3] {
    if raw.len() < 3 {
        return [0.0; 3];
    }
    let mut n = [0.0_f64; 3];
    for i in 0..raw.len() {
        let Ok(ia) = usize::try_from(raw[i]) else { continue };
        let Ok(ib) = usize::try_from(raw[(i + 1) % raw.len()]) else { continue };
        let a = mesh_point_xyz(points, ia);
        let b = mesh_point_xyz(points, ib);
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if len > 0.0 && len.is_finite() { [n[0] / len, n[1] / len, n[2] / len] } else { [0.0; 3] }
}

fn insert_active_normals(existing: &Attributes, normals: Array) -> Result<Attributes, Error> {
    const ROLES: [Attribute; 5] = [
        Attribute::Scalars,
        Attribute::Vectors,
        Attribute::Normals,
        Attribute::TCoords,
        Attribute::Tensors,
    ];
    let mut arrays: Vec<Array> = existing.arrays().to_vec();
    let mut active_indices: [Option<usize>; 5] = [None; 5];
    for (r_idx, role) in ROLES.iter().enumerate() {
        if let Some(active) = existing.active(*role) {
            active_indices[r_idx] = existing.arrays().iter().position(|a| std::ptr::eq(a, active));
        }
    }
    let norm_pos = if let Some(pos) = arrays.iter().position(|a| a.name() == "Normals") {
        arrays[pos] = normals;
        pos
    } else {
        let pos = arrays.len();
        arrays.push(normals);
        pos
    };
    active_indices[2] = Some(norm_pos);

    let mut out = Attributes::new();
    for arr in arrays {
        out.push(arr);
    }
    for (r_idx, role) in ROLES.iter().enumerate() {
        if let Some(idx) = active_indices[r_idx] {
            out.set_active(*role, idx)?;
        }
    }
    Ok(out)
}

fn accumulate_vertex_normals(
    n_points: usize,
    polys: &viskit_core::CellArray,
    poly_normals: &[[f64; 3]],
) -> Vec<f32> {
    let mut sum = vec![[0.0_f64; 3]; n_points];
    for (cell, &n) in polys.iter().zip(poly_normals) {
        for &id in cell {
            if let Ok(p) = usize::try_from(id) {
                sum[p][0] += n[0];
                sum[p][1] += n[1];
                sum[p][2] += n[2];
            }
        }
    }
    let mut out = vec![0.0_f32; n_points * 3];
    out.par_chunks_exact_mut(3).zip(sum.par_iter()).for_each(|(dst, s)| {
        let len = (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt();
        if len > 0.0 && len.is_finite() {
            dst[0] = to_f32(s[0] / len);
            dst[1] = to_f32(s[1] / len);
            dst[2] = to_f32(s[2] / len);
        }
    });
    out
}

impl Filter<PolyData> for PolyDataNormals {
    type Output = PolyData;

    fn execute(&self, input: &PolyData) -> Result<PolyData, Error> {
        let n_polys = input.polys().len();
        let poly_normals: Vec<[f64; 3]> = (0..n_polys)
            .into_par_iter()
            .map(|i| {
                input
                    .polys()
                    .cell(i)
                    .map_or([0.0; 3], |raw| polygon_unit_normal(input.points(), raw))
            })
            .collect();

        let pt_norms = accumulate_vertex_normals(input.n_points(), input.polys(), &poly_normals);
        let pt_arr = Array::new("Normals", 3, DataArray::F32(Arc::from(pt_norms)))?;
        let point_data = insert_active_normals(input.point_data(), pt_arr)?;

        let cell_data = if self.compute_cell_normals {
            let mut cn = vec![0.0_f32; input.n_cells() * 3];
            let poly_base = input.verts().len() + input.lines().len();
            for (i, n) in poly_normals.iter().enumerate() {
                let b = (poly_base + i) * 3;
                cn[b] = to_f32(n[0]);
                cn[b + 1] = to_f32(n[1]);
                cn[b + 2] = to_f32(n[2]);
            }
            let cell_arr = Array::new("Normals", 3, DataArray::F32(Arc::from(cn)))?;
            insert_active_normals(input.cell_data(), cell_arr)?
        } else {
            input.cell_data().clone()
        };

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
