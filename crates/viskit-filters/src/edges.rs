//! Unique wireframe edge extraction filter (`ExtractEdges`, ADR-0045).

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{Attributes, CellArray, CellType, ImageData, PolyData, UnstructuredGrid};

use crate::gather::{gather_attributes, gather_points};
use crate::grid::{image_points_f64, poly_cells};
use crate::marching_cubes::{EDGES, PYRAMID_EDGES, TETRA_EDGES, VOXEL_TO_HEX, WEDGE_EDGES};
use crate::{Error, Filter};

/// Extracts all unique undirected topological edges of a dataset as line cells in a
/// [`PolyData`] (ADR-0045).
///
/// Deduplicates shared edges deterministically in parallel, compacts surviving points in
/// ascending point-ID order, gathers `point_data`, shares `field_data`, and clears
/// `cell_data` (since edges may belong to multiple cells).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExtractEdges;

impl ExtractEdges {
    /// Creates a new edge extraction filter.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

fn push_edge(u: usize, v: usize, out: &mut Vec<(usize, usize)>) {
    if u != v {
        out.push((u.min(v), u.max(v)));
    }
}

fn push_table_edges(pts: &[usize], table: &[[u8; 2]], out: &mut Vec<(usize, usize)>) {
    for &[a, b] in table {
        push_edge(pts[usize::from(a)], pts[usize::from(b)], out);
    }
}

fn push_cell_edges(cell_type: CellType, raw: &[i64], out: &mut Vec<(usize, usize)>) {
    let pts: Vec<usize> = raw.iter().filter_map(|&id| usize::try_from(id).ok()).collect();
    match cell_type {
        CellType::Vertex | CellType::PolyVertex => {}
        CellType::Line | CellType::PolyLine => {
            for pair in pts.windows(2) {
                push_edge(pair[0], pair[1], out);
            }
        }
        CellType::Triangle | CellType::Quad | CellType::Polygon => {
            for i in 0..pts.len() {
                push_edge(pts[i], pts[(i + 1) % pts.len()], out);
            }
        }
        CellType::Pixel => {
            push_table_edges(&pts, &[[0, 1], [1, 3], [3, 2], [2, 0]], out);
        }
        CellType::TriangleStrip => {
            for pair in pts.windows(2) {
                push_edge(pair[0], pair[1], out);
            }
            for win in pts.windows(3) {
                push_edge(win[0], win[2], out);
            }
        }
        CellType::Tetra => push_table_edges(&pts, &TETRA_EDGES, out),
        CellType::Hexahedron => push_table_edges(&pts, &EDGES, out),
        CellType::Voxel => {
            let h = VOXEL_TO_HEX.map(|i| pts[i]);
            push_table_edges(&h, &EDGES, out);
        }
        CellType::Wedge => push_table_edges(&pts, &WEDGE_EDGES, out),
        CellType::Pyramid => push_table_edges(&pts, &PYRAMID_EDGES, out),
    }
}

fn build_edge_poly(
    n_points: usize,
    mut edges: Vec<(usize, usize)>,
    make_points: impl FnOnce(&[usize]) -> Result<viskit_core::Points, Error>,
    point_data: &Attributes,
    field_data: &Attributes,
) -> Result<PolyData, Error> {
    edges.par_sort_unstable();
    edges.dedup();
    let mut used = vec![false; n_points];
    for &(u, v) in &edges {
        used[u] = true;
        used[v] = true;
    }
    let mut kept_points = Vec::new();
    let mut remap = vec![-1_i64; n_points];
    for (p, &flag) in used.iter().enumerate() {
        if flag {
            remap[p] = i64::try_from(kept_points.len()).unwrap_or(i64::MAX);
            kept_points.push(p);
        }
    }
    let mut offsets = Vec::with_capacity(edges.len() + 1);
    let mut conn = Vec::with_capacity(edges.len() * 2);
    offsets.push(0_i64);
    for &(u, v) in &edges {
        conn.push(remap[u]);
        conn.push(remap[v]);
        offsets.push(i64::try_from(conn.len()).unwrap_or(i64::MAX));
    }
    let points = make_points(&kept_points)?;
    let lines = CellArray::new(Arc::from(offsets), Arc::from(conn))?;
    let pd = gather_attributes(point_data, &kept_points)?;
    Ok(PolyData::new(points, CellArray::empty(), lines, CellArray::empty(), CellArray::empty())?
        .with_point_data(pd)?
        .with_field_data(field_data.clone()))
}

impl Filter<UnstructuredGrid> for ExtractEdges {
    type Output = PolyData;

    fn execute(&self, input: &UnstructuredGrid) -> Result<PolyData, Error> {
        let types = input.types();
        let edges: Vec<(usize, usize)> = (0..input.n_cells())
            .into_par_iter()
            .fold(Vec::new, |mut local, cid| {
                if let Some(raw) = input.cells().cell(cid) {
                    push_cell_edges(types[cid], raw, &mut local);
                }
                local
            })
            .reduce(Vec::new, |mut a, b| {
                a.extend(b);
                a
            });
        build_edge_poly(
            input.n_points(),
            edges,
            |kept| gather_points(input.points(), kept),
            input.point_data(),
            input.field_data(),
        )
    }
}

impl Filter<PolyData> for ExtractEdges {
    type Output = PolyData;

    fn execute(&self, input: &PolyData) -> Result<PolyData, Error> {
        let cells = poly_cells(input);
        let edges: Vec<(usize, usize)> = cells
            .par_iter()
            .fold(Vec::new, |mut local, cell| {
                push_cell_edges(cell.cell_type, cell.points, &mut local);
                local
            })
            .reduce(Vec::new, |mut a, b| {
                a.extend(b);
                a
            });
        build_edge_poly(
            input.n_points(),
            edges,
            |kept| gather_points(input.points(), kept),
            input.point_data(),
            input.field_data(),
        )
    }
}

impl Filter<ImageData> for ExtractEdges {
    type Output = PolyData;

    fn execute(&self, input: &ImageData) -> Result<PolyData, Error> {
        let [nx, ny, nz] = input.dimensions();
        let mut edges = Vec::new();
        let pt = |i: usize, j: usize, k: usize| i + j * nx + k * nx * ny;
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let p = pt(i, j, k);
                    if i + 1 < nx {
                        edges.push((p, pt(i + 1, j, k)));
                    }
                    if j + 1 < ny {
                        edges.push((p, pt(i, j + 1, k)));
                    }
                    if k + 1 < nz {
                        edges.push((p, pt(i, j, k + 1)));
                    }
                }
            }
        }
        build_edge_poly(
            input.n_points(),
            edges,
            |kept| image_points_f64(input, kept),
            input.point_data(),
            input.field_data(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Holds `ExtractEdges` on a 3x3x3 `ImageData` to all 54 unit-length grid edges.
    #[test]
    fn extract_edges_emits_all_54_unit_edges_of_3x3x3_image() {
        let img = ImageData::new([3, 3, 3], [0.0; 3], [1.0; 3]).expect("img");
        let out = ExtractEdges::new().execute(&img).expect("edges");
        assert_eq!(out.lines().len(), 54);
        assert_eq!(out.points().len(), 27);
        for cell in out.lines().iter() {
            assert_eq!(cell.len(), 2);
            assert_ne!(cell[0], cell[1]);
        }
    }
}
