//! Polygon and strip triangulation filter (`Triangulate`, ADR-0043).

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{CellArray, Points, PolyData};

use crate::gather::gather_attributes;
use crate::grid::ear_clip_polygon;
use crate::{Error, Filter};

/// Converts polygons and triangle strips of a [`PolyData`] into triangles (ADR-0043).
///
/// By default, `verts` and `lines` are passed through unchanged (matching VTK's
/// `vtkTriangleFilter`), `Triangle` cells are kept, quads and higher polygons are
/// triangulated via Newell-plane ear clipping, and `TriangleStrip` cells are expanded into
/// triangles with alternating winding. `points`, `point_data` and `field_data` are shared,
/// and `cell_data` is replicated in VTK `verts`/`lines`/`polys` bucket order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Triangulate {
    pass_verts: bool,
    pass_lines: bool,
}

impl Default for Triangulate {
    fn default() -> Self {
        Self::new()
    }
}

impl Triangulate {
    /// Creates a triangulation filter that passes `verts` and `lines` through by default.
    #[must_use]
    pub const fn new() -> Self {
        Self { pass_verts: true, pass_lines: true }
    }

    /// Controls whether `verts` cells are passed through to the output (default `true`).
    #[must_use]
    pub const fn pass_verts(mut self, pass: bool) -> Self {
        self.pass_verts = pass;
        self
    }

    /// Controls whether `lines` cells are passed through to the output (default `true`).
    #[must_use]
    pub const fn pass_lines(mut self, pass: bool) -> Self {
        self.pass_lines = pass;
        self
    }
}

fn triangulate_poly_cell(points: &Points, raw: &[i64]) -> Vec<[i64; 3]> {
    if raw.len() < 3 {
        return Vec::new();
    }
    if raw.len() == 3 {
        return vec![[raw[0], raw[1], raw[2]]];
    }
    let pts: Vec<usize> = raw.iter().filter_map(|&id| usize::try_from(id).ok()).collect();
    if pts.len() != raw.len() {
        return Vec::new();
    }
    ear_clip_polygon(points, &pts)
        .into_iter()
        .map(|tri| tri.map(|p| i64::try_from(p).unwrap_or(i64::MAX)))
        .collect()
}

fn triangulate_strip_cell(raw: &[i64]) -> Vec<[i64; 3]> {
    if raw.len() < 3 {
        return Vec::new();
    }
    let mut tris = Vec::with_capacity(raw.len() - 2);
    for k in 0..(raw.len() - 2) {
        let tri = if k % 2 == 0 {
            [raw[k], raw[k + 1], raw[k + 2]]
        } else {
            [raw[k + 1], raw[k], raw[k + 2]]
        };
        tris.push(tri);
    }
    tris
}

fn collect_triangulated_polys(
    input: &PolyData,
    poly_base: usize,
    strip_base: usize,
) -> (Vec<[i64; 3]>, Vec<usize>) {
    let poly_results: Vec<(usize, Vec<[i64; 3]>)> = (0..input.polys().len())
        .into_par_iter()
        .map(|i| {
            let tris = input
                .polys()
                .cell(i)
                .map_or_else(Vec::new, |raw| triangulate_poly_cell(input.points(), raw));
            (poly_base + i, tris)
        })
        .collect();

    let strip_results: Vec<(usize, Vec<[i64; 3]>)> = (0..input.strips().len())
        .into_par_iter()
        .map(|i| {
            let tris = input.strips().cell(i).map_or_else(Vec::new, triangulate_strip_cell);
            (strip_base + i, tris)
        })
        .collect();

    let total: usize = poly_results.iter().chain(&strip_results).map(|(_, tris)| tris.len()).sum();
    let mut tris = Vec::with_capacity(total);
    let mut sources = Vec::with_capacity(total);
    for (src, list) in poly_results.into_iter().chain(strip_results) {
        for tri in list {
            tris.push(tri);
            sources.push(src);
        }
    }
    (tris, sources)
}

fn build_triangle_array(tris: &[[i64; 3]]) -> Result<CellArray, Error> {
    let mut offsets = Vec::with_capacity(tris.len() + 1);
    let mut conn = Vec::with_capacity(tris.len() * 3);
    offsets.push(0_i64);
    for tri in tris {
        conn.extend_from_slice(tri);
        offsets.push(i64::try_from(conn.len()).unwrap_or(i64::MAX));
    }
    Ok(CellArray::new(Arc::from(offsets), Arc::from(conn))?)
}

impl Filter<PolyData> for Triangulate {
    type Output = PolyData;

    fn execute(&self, input: &PolyData) -> Result<PolyData, Error> {
        let n_verts = input.verts().len();
        let n_lines = input.lines().len();
        let poly_base = n_verts + n_lines;
        let strip_base = poly_base + input.polys().len();

        let (tris, poly_sources) = collect_triangulated_polys(input, poly_base, strip_base);
        let verts = if self.pass_verts { input.verts().clone() } else { CellArray::empty() };
        let lines = if self.pass_lines { input.lines().clone() } else { CellArray::empty() };
        let polys = build_triangle_array(&tris)?;

        let mut kept_cells = Vec::with_capacity(verts.len() + lines.len() + poly_sources.len());
        if self.pass_verts {
            kept_cells.extend(0..n_verts);
        }
        if self.pass_lines {
            kept_cells.extend(n_verts..(n_verts + n_lines));
        }
        kept_cells.extend(poly_sources);

        let cell_data = gather_attributes(input.cell_data(), &kept_cells)?;

        let poly = PolyData::new(input.points().clone(), verts, lines, polys, CellArray::empty())?
            .with_point_data(input.point_data().clone())?
            .with_cell_data(cell_data)?
            .with_field_data(input.field_data().clone());
        Ok(poly)
    }
}
