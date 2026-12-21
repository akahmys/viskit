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

#[cfg(test)]
mod tests {
    use viskit_core::CellArray;

    use super::*;

    const TOL: f32 = 1e-4;

    /// Holds `PolyDataNormals` to exact Newell polygon normals, vertex averaging, degenerate
    /// polygon handling, in-place `"Normals"` replacement, and cell-normal offset indexing.
    #[test]
    fn polydata_normals_computes_tilted_vertex_and_cell_normals_and_replaces_existing() {
        // Points: 0..3 form tilted tri 0 (n0 = unit([-7, -1, 11])),
        // 0, 2, 3 form tilted tri 1 (distinct normal), 4 is unreferenced, 5..7 are collinear.
        let pts = Points::new(DataArray::F64(Arc::from([
            1.0, 2.0, 3.0, 4.0, 3.0, 5.0, 2.0, 6.0, 4.0, 0.0, 4.0, 7.0, 9.0, 9.0, 9.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0, 2.0, 0.0, 0.0,
        ])))
        .expect("pts");
        // 2 verts + 3 lines + 4 polys (2 valid tilted tris, 1 degenerate 2-pt poly, 1 collinear).
        let verts = CellArray::new(Arc::from([0, 1, 2]), Arc::from([4, 5])).expect("v");
        let lines =
            CellArray::new(Arc::from([0, 2, 4, 6]), Arc::from([0, 1, 1, 2, 2, 3])).expect("l");
        let polys = CellArray::new(
            Arc::from([0, 3, 6, 8, 11, 15]),
            Arc::from([0, 1, 2, 0, 2, 3, 0, 1, 5, 6, 7, 0, 1, 2, 3]),
        )
        .expect("p");
        let mut pd = Attributes::new();
        pd.push(Array::new("Other", 1, DataArray::F64(Arc::from([0.0; 8]))).expect("o"));
        pd.push(Array::new("Normals", 3, DataArray::F32(Arc::from([0.0; 24]))).expect("old n"));
        let poly = PolyData::new(pts, verts, lines, polys, CellArray::empty())
            .expect("poly")
            .with_point_data(pd)
            .expect("pd");

        let out = PolyDataNormals::new().compute_cell_normals(true).execute(&poly).expect("exec");
        assert!(out.point_data().get("Other").is_some());
        let DataArray::F32(pn) = out.point_data().active(Attribute::Normals).expect("pn").data()
        else {
            panic!("expected F32")
        };
        let DataArray::F32(cn) = out.cell_data().active(Attribute::Normals).expect("cn").data()
        else {
            panic!("expected F32")
        };

        // Tri 0 normal: e1 = (3, 1, 2), e2 = (1, 4, 1) => cross = (-7, -1, 11), len = sqrt(171).
        let l0 = 171.0_f64.sqrt();
        let n0 = [-7.0 / l0, -1.0 / l0, 11.0 / l0];
        // Tri 1 normal: e1 = (1, 4, 1), e2 = (-1, 2, 4) => cross = (14, -5, 6), len = sqrt(257).
        let l1 = 257.0_f64.sqrt();
        let n1 = [14.0 / l1, -5.0 / l1, 6.0 / l1];

        // Cell normals: poly_base = 2 + 3 = 5 => tri 0 at 5, tri 1 at 6, deg at 7,8, quad at 9.
        let qn = [cn[9 * 3], cn[9 * 3 + 1], cn[9 * 3 + 2]];
        assert!((qn[0] * qn[0] + qn[1] * qn[1] + qn[2] * qn[2] - 1.0).abs() < TOL);
        let s0 = [
            n0[0] + n1[0] + f64::from(qn[0]),
            n0[1] + n1[1] + f64::from(qn[1]),
            n0[2] + n1[2] + f64::from(qn[2]),
        ];
        let ls0 = (s0[0] * s0[0] + s0[1] * s0[1] + s0[2] * s0[2]).sqrt();
        for c in 0..3 {
            assert!((cn[5 * 3 + c] - to_f32(n0[c])).abs() < TOL);
            assert!((cn[6 * 3 + c] - to_f32(n1[c])).abs() < TOL);
            assert!((cn[7 * 3 + c]).abs() < TOL && (cn[8 * 3 + c]).abs() < TOL);
            assert!((pn[c] - to_f32(s0[c] / ls0)).abs() < TOL && (pn[4 * 3 + c]).abs() < TOL);
        }
    }
}
