//! Spatial gradient, divergence, vorticity and Q-criterion filter (`GradientFilter`, ADR-0046).

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{
    Array, Association, Attribute, Attributes, CellType, DataArray, ImageData, Points,
    UnstructuredGrid,
};

use crate::gather::{from_i64, from_u64, len_f64};
use crate::grid::mesh_point_xyz;
use crate::{Error, Filter};

/// Computes spatial gradients of a 1-component scalar (3-component output) or 3-component
/// vector (9-component Jacobian output) point array, plus optional `Divergence`, `Vorticity`
/// and `Q-criterion` for 3-component vectors (ADR-0046).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GradientFilter {
    array_name: String,
    result_name: String,
    compute_divergence: bool,
    compute_vorticity: bool,
    compute_q_criterion: bool,
}

impl GradientFilter {
    /// Creates a gradient filter targeting the named point array (default output `"Gradients"`).
    #[must_use]
    pub fn new(array_name: impl Into<String>) -> Self {
        Self {
            array_name: array_name.into(),
            result_name: "Gradients".to_owned(),
            compute_divergence: false,
            compute_vorticity: false,
            compute_q_criterion: false,
        }
    }

    /// Sets the output gradient array name (default `"Gradients"`).
    #[must_use]
    pub fn result_name(mut self, name: impl Into<String>) -> Self {
        self.result_name = name.into();
        self
    }

    /// Enables `"Divergence"` output for 3-component vector inputs (default `false`).
    #[must_use]
    pub const fn compute_divergence(mut self, enable: bool) -> Self {
        self.compute_divergence = enable;
        self
    }

    /// Enables `"Vorticity"` output for 3-component vector inputs (default `false`).
    #[must_use]
    pub const fn compute_vorticity(mut self, enable: bool) -> Self {
        self.compute_vorticity = enable;
        self
    }

    /// Enables `"Q-criterion"` output for 3-component vector inputs (default `false`).
    #[must_use]
    pub const fn compute_q_criterion(mut self, enable: bool) -> Self {
        self.compute_q_criterion = enable;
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

fn resolve_input<'a>(
    point_data: &'a Attributes,
    name: &str,
) -> Result<(&'a DataArray, usize), Error> {
    let arr = point_data.get(name).ok_or_else(|| Error::MissingArray {
        association: Association::Point,
        name: name.to_owned(),
    })?;
    let comps = arr.components();
    if comps != 1 && comps != 3 {
        return Err(Error::ScalarComponents { name: name.to_owned(), components: comps });
    }
    Ok((arr.data(), comps))
}

fn fd_axis(coord: usize, dim: usize, spacing: f64) -> (usize, usize, f64) {
    if dim <= 1 || spacing == 0.0 || !spacing.is_finite() {
        return (coord, coord, 0.0);
    }
    if coord == 0 {
        (0, 1, 1.0 / spacing)
    } else if coord + 1 == dim {
        (dim - 2, dim - 1, 1.0 / spacing)
    } else {
        (coord - 1, coord + 1, 0.5 / spacing)
    }
}

fn image_gradient(image: &ImageData, data: &DataArray, comps: usize) -> Vec<f64> {
    let [nx, ny, nz] = image.dimensions();
    let sp = image.spacing();
    let n_pts = image.n_points();
    let out_comps = comps * 3;
    let mut grad = vec![0.0_f64; n_pts * out_comps];
    if n_pts == 0 {
        return grad;
    }
    let pt = |i: usize, j: usize, k: usize| i + j * nx + k * nx * ny;
    grad.par_chunks_exact_mut(out_comps).enumerate().for_each(|(idx, dst)| {
        let i = idx % nx;
        let j = (idx / nx) % ny;
        let k = idx / (nx * ny);
        let (x0, x1, sx) = fd_axis(i, nx, sp[0]);
        let (y0, y1, sy) = fd_axis(j, ny, sp[1]);
        let (z0, z1, sz) = fd_axis(k, nz, sp[2]);
        let px0 = pt(x0, j, k) * comps;
        let px1 = pt(x1, j, k) * comps;
        let py0 = pt(i, y0, k) * comps;
        let py1 = pt(i, y1, k) * comps;
        let pz0 = pt(i, j, z0) * comps;
        let pz1 = pt(i, j, z1) * comps;
        for c in 0..comps {
            dst[c * 3] = (read_f64(data, px1 + c) - read_f64(data, px0 + c)) * sx;
            dst[c * 3 + 1] = (read_f64(data, py1 + c) - read_f64(data, py0 + c)) * sy;
            dst[c * 3 + 2] = (read_f64(data, pz1 + c) - read_f64(data, pz0 + c)) * sz;
        }
    });
    grad
}

fn invert_3x3(m: [[f64; 3]; 3]) -> Option<[[f64; 3]; 3]> {
    let c00 = m[1][1] * m[2][2] - m[1][2] * m[2][1];
    let c01 = -(m[1][0] * m[2][2] - m[1][2] * m[2][0]);
    let c02 = m[1][0] * m[2][1] - m[1][1] * m[2][0];
    let det = m[0][0] * c00 + m[0][1] * c01 + m[0][2] * c02;
    if det.abs() <= 1e-30 || !det.is_finite() {
        return None;
    }
    let inv = 1.0 / det;
    let c10 = -(m[0][1] * m[2][2] - m[0][2] * m[2][1]);
    let c11 = m[0][0] * m[2][2] - m[0][2] * m[2][0];
    let c12 = -(m[0][0] * m[2][1] - m[0][1] * m[2][0]);
    let c20 = m[0][1] * m[1][2] - m[0][2] * m[1][1];
    let c21 = -(m[0][0] * m[1][2] - m[0][2] * m[1][0]);
    let c22 = m[0][0] * m[1][1] - m[0][1] * m[1][0];
    Some([
        [c00 * inv, c10 * inv, c20 * inv],
        [c01 * inv, c11 * inv, c21 * inv],
        [c02 * inv, c12 * inv, c22 * inv],
    ])
}

fn tet_grad(points: &Points, data: &DataArray, comps: usize, p: [usize; 4]) -> Option<[f64; 9]> {
    let x0 = mesh_point_xyz(points, p[0]);
    let x1 = mesh_point_xyz(points, p[1]);
    let x2 = mesh_point_xyz(points, p[2]);
    let x3 = mesh_point_xyz(points, p[3]);
    let m = [
        [x1[0] - x0[0], x1[1] - x0[1], x1[2] - x0[2]],
        [x2[0] - x0[0], x2[1] - x0[1], x2[2] - x0[2]],
        [x3[0] - x0[0], x3[1] - x0[1], x3[2] - x0[2]],
    ];
    let inv = invert_3x3(m)?;
    let mut g = [0.0_f64; 9];
    for c in 0..comps {
        let f0 = read_f64(data, p[0] * comps + c);
        let df = [
            read_f64(data, p[1] * comps + c) - f0,
            read_f64(data, p[2] * comps + c) - f0,
            read_f64(data, p[3] * comps + c) - f0,
        ];
        for axis in 0..3 {
            g[c * 3 + axis] = inv[axis][0] * df[0] + inv[axis][1] * df[1] + inv[axis][2] * df[2];
        }
    }
    Some(g)
}

fn cell_corner_tets(ctype: CellType, pts: &[usize]) -> Vec<[usize; 4]> {
    match ctype {
        CellType::Tetra => vec![[pts[0], pts[1], pts[2], pts[3]]],
        CellType::Hexahedron => vec![
            [pts[0], pts[1], pts[3], pts[4]],
            [pts[1], pts[2], pts[0], pts[5]],
            [pts[2], pts[3], pts[1], pts[6]],
            [pts[3], pts[0], pts[2], pts[7]],
            [pts[4], pts[5], pts[7], pts[0]],
            [pts[5], pts[6], pts[4], pts[1]],
            [pts[6], pts[7], pts[5], pts[2]],
            [pts[7], pts[4], pts[6], pts[3]],
        ],
        CellType::Voxel => vec![
            [pts[0], pts[1], pts[2], pts[4]],
            [pts[1], pts[3], pts[0], pts[5]],
            [pts[3], pts[2], pts[1], pts[7]],
            [pts[2], pts[0], pts[3], pts[6]],
            [pts[4], pts[5], pts[6], pts[0]],
            [pts[5], pts[7], pts[4], pts[1]],
            [pts[7], pts[6], pts[5], pts[3]],
            [pts[6], pts[4], pts[7], pts[2]],
        ],
        CellType::Wedge => vec![
            [pts[0], pts[1], pts[2], pts[3]],
            [pts[1], pts[2], pts[0], pts[4]],
            [pts[2], pts[0], pts[1], pts[5]],
            [pts[3], pts[5], pts[4], pts[0]],
            [pts[4], pts[3], pts[5], pts[1]],
            [pts[5], pts[4], pts[3], pts[2]],
        ],
        CellType::Pyramid => vec![
            [pts[0], pts[1], pts[3], pts[4]],
            [pts[1], pts[2], pts[0], pts[4]],
            [pts[2], pts[3], pts[1], pts[4]],
            [pts[3], pts[0], pts[2], pts[4]],
        ],
        CellType::Vertex
        | CellType::PolyVertex
        | CellType::Line
        | CellType::PolyLine
        | CellType::Triangle
        | CellType::TriangleStrip
        | CellType::Polygon
        | CellType::Pixel
        | CellType::Quad => Vec::new(),
    }
}

fn ug_gradient(grid: &UnstructuredGrid, data: &DataArray, comps: usize) -> Vec<f64> {
    let n_pts = grid.n_points();
    let out_comps = comps * 3;
    let mut sum = vec![0.0_f64; n_pts * out_comps];
    let mut counts = vec![0_usize; n_pts];
    let types = grid.types();
    for (cid, &ctype) in types.iter().enumerate() {
        let Some(raw) = grid.cells().cell(cid) else { continue };
        let pts: Vec<usize> = raw.iter().filter_map(|&id| usize::try_from(id).ok()).collect();
        for tet in cell_corner_tets(ctype, &pts) {
            if let Some(g) = tet_grad(grid.points(), data, comps, tet) {
                for &p in &tet {
                    let b = p * out_comps;
                    for k in 0..out_comps {
                        sum[b + k] += g[k];
                    }
                    counts[p] += 1;
                }
            }
        }
    }
    sum.par_chunks_exact_mut(out_comps).zip(counts.par_iter()).for_each(|(dst, &c)| {
        if c > 0 {
            let inv = 1.0 / len_f64(c);
            for slot in dst.iter_mut() {
                *slot *= inv;
            }
        }
    });
    sum
}

fn append_outputs(
    existing: &Attributes,
    filter: &GradientFilter,
    grad: Vec<f64>,
    comps: usize,
) -> Result<Attributes, Error> {
    const ROLES: [Attribute; 5] = [
        Attribute::Scalars,
        Attribute::Vectors,
        Attribute::Normals,
        Attribute::TCoords,
        Attribute::Tensors,
    ];
    let mut out = Attributes::new();
    for arr in existing.arrays() {
        out.push(arr.clone());
    }
    for role in ROLES {
        if let Some(active) = existing.active(role)
            && let Some(idx) = existing.arrays().iter().position(|a| std::ptr::eq(a, active))
        {
            out.set_active(role, idx)?;
        }
    }
    if comps == 3 {
        if filter.compute_divergence {
            let div: Vec<f64> = grad.par_chunks_exact(9).map(|j| j[0] + j[4] + j[8]).collect();
            out.push(Array::new("Divergence", 1, DataArray::F64(Arc::from(div)))?);
        }
        if filter.compute_vorticity {
            let vort: Vec<f64> = grad
                .par_chunks_exact(9)
                .flat_map_iter(|j| [j[7] - j[5], j[2] - j[6], j[3] - j[1]])
                .collect();
            out.push(Array::new("Vorticity", 3, DataArray::F64(Arc::from(vort)))?);
        }
        if filter.compute_q_criterion {
            let q: Vec<f64> = grad.par_chunks_exact(9).map(q_criterion_from_jac).collect();
            out.push(Array::new("Q-criterion", 1, DataArray::F64(Arc::from(q)))?);
        }
    }
    out.push(Array::new(&filter.result_name, comps * 3, DataArray::F64(Arc::from(grad)))?);
    Ok(out)
}

fn q_criterion_from_jac(j: &[f64]) -> f64 {
    // J = [du/dx, du/dy, du/dz, dv/dx, dv/dy, dv/dz, dw/dx, dw/dy, dw/dz]
    let s00 = j[0];
    let s11 = j[4];
    let s22 = j[8];
    let s01 = 0.5 * (j[1] + j[3]);
    let s02 = 0.5 * (j[2] + j[6]);
    let s12 = 0.5 * (j[5] + j[7]);
    let o01 = 0.5 * (j[1] - j[3]);
    let o02 = 0.5 * (j[2] - j[6]);
    let o12 = 0.5 * (j[5] - j[7]);
    let norm_s2 = s00 * s00 + s11 * s11 + s22 * s22 + 2.0 * (s01 * s01 + s02 * s02 + s12 * s12);
    let norm_o2 = 2.0 * (o01 * o01 + o02 * o02 + o12 * o12);
    0.5 * (norm_o2 - norm_s2)
}

impl Filter<ImageData> for GradientFilter {
    type Output = ImageData;

    fn execute(&self, input: &ImageData) -> Result<ImageData, Error> {
        let (data, comps) = resolve_input(input.point_data(), &self.array_name)?;
        let grad = image_gradient(input, data, comps);
        let point_data = append_outputs(input.point_data(), self, grad, comps)?;
        Ok(ImageData::new(input.dimensions(), input.origin(), input.spacing())?
            .with_point_data(point_data)?
            .with_cell_data(input.cell_data().clone())?
            .with_field_data(input.field_data().clone()))
    }
}

impl Filter<UnstructuredGrid> for GradientFilter {
    type Output = UnstructuredGrid;

    fn execute(&self, input: &UnstructuredGrid) -> Result<UnstructuredGrid, Error> {
        let (data, comps) = resolve_input(input.point_data(), &self.array_name)?;
        let grad = ug_gradient(input, data, comps);
        let point_data = append_outputs(input.point_data(), self, grad, comps)?;
        Ok(UnstructuredGrid::new(
            input.points().clone(),
            input.cells().clone(),
            Arc::from(input.types()),
        )?
        .with_point_data(point_data)?
        .with_cell_data(input.cell_data().clone())?
        .with_field_data(input.field_data().clone()))
    }
}
