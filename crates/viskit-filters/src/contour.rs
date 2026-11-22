//! `Contour`: Marching Cubes triangle isosurface extraction from 3D `ImageData`.

use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{Association, CellArray, DataArray, ImageData, Points, PolyData};

use crate::gather::{
    EdgeSample, from_u64, gather_attributes, interpolate_attributes, resolve_scalar, scalar_as_f64,
};
use crate::marching_cubes::{EDGES, TABLE};
use crate::{Error, Filter, ScalarSource};

/// Extracts triangle isosurfaces from a 3D [`ImageData`] by Marching Cubes (ADR-0030).
///
/// Requires a single-component `Point` scalar array selected via [`ScalarSource`], skips
/// voxels containing any `NaN` corner, deduplicates shared edge and corner intersections
/// topologically, removes degenerate triangles and orphan vertices, interpolates all
/// `point_data` arrays, copies `cell_data` from source voxels, and shares `field_data`.
#[derive(Debug, Clone, PartialEq)]
pub struct Contour {
    source: ScalarSource,
    values: Vec<f64>,
}

impl Contour {
    /// Extracts a single isosurface at `value`.
    ///
    /// # Errors
    ///
    /// [`Error::UnsupportedAssociation`] if `source` selects cell data, and
    /// [`Error::NonFiniteIso`] if `value` is `NaN` or infinite.
    pub fn value(source: ScalarSource, value: f64) -> Result<Self, Error> {
        Self::values(source, [value])
    }

    /// Extracts one isosurface per value in `values`, concatenating triangles in caller order.
    ///
    /// # Errors
    ///
    /// [`Error::UnsupportedAssociation`] if `source` selects cell data,
    /// [`Error::NoIsoValues`] if `values` is empty, and [`Error::NonFiniteIso`] at the
    /// first non-finite value.
    pub fn values(
        source: ScalarSource,
        values: impl IntoIterator<Item = f64>,
    ) -> Result<Self, Error> {
        let association = match &source {
            ScalarSource::Active(assoc) | ScalarSource::Named(assoc, _) => *assoc,
        };
        if matches!(association, Association::Cell) {
            return Err(Error::UnsupportedAssociation { filter: "Contour", association });
        }
        let collected: Vec<f64> = values.into_iter().collect();
        if collected.is_empty() {
            return Err(Error::NoIsoValues);
        }
        for &iso in &collected {
            if !iso.is_finite() {
                return Err(Error::NonFiniteIso(iso));
            }
        }
        Ok(Self { source, values: collected })
    }
}

impl Filter<ImageData> for Contour {
    type Output = PolyData;

    fn execute(&self, input: &ImageData) -> Result<PolyData, Error> {
        contour_image(input, &self.source, &self.values)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum VertexKey {
    Corner(usize),
    Edge { axis: u8, p0: usize },
}

struct IsoMesh {
    coords: Vec<f64>,
    samples: Vec<EdgeSample>,
    connectivity: Vec<i64>,
    source_cells: Vec<usize>,
}

fn contour_image(
    image: &ImageData,
    source: &ScalarSource,
    values: &[f64],
) -> Result<PolyData, Error> {
    let dims = image.dimensions();
    if dims[0] < 2 || dims[1] < 2 || dims[2] < 2 {
        return Err(Error::NotThreeDimensional(dims));
    }
    let (_assoc, scalars) = resolve_scalar(image.point_data(), image.cell_data(), source)?;
    let mut coords = Vec::new();
    let mut samples = Vec::new();
    let mut connectivity = Vec::new();
    let mut source_cells = Vec::new();
    for &iso in values {
        let base_vertex = samples.len();
        let part = extract_iso(image, scalars, iso, base_vertex);
        coords.extend_from_slice(&part.coords);
        samples.extend_from_slice(&part.samples);
        connectivity.extend_from_slice(&part.connectivity);
        source_cells.extend_from_slice(&part.source_cells);
    }
    let n_tris = source_cells.len();
    let offsets: Vec<i64> =
        (0..=n_tris).map(|t| i64::try_from(t * 3).unwrap_or(i64::MAX)).collect();
    let points = Points::new(DataArray::F64(Arc::from(coords)))?;
    let polys = CellArray::new(Arc::from(offsets), Arc::from(connectivity))?;
    let point_data = interpolate_attributes(image.point_data(), &samples)?;
    let cell_data = gather_attributes(image.cell_data(), &source_cells)?;
    let empty = CellArray::empty;
    Ok(PolyData::new(points, empty(), empty(), polys, empty())?
        .with_point_data(point_data)?
        .with_cell_data(cell_data)?
        .with_field_data(image.field_data().clone()))
}

fn extract_iso(image: &ImageData, scalars: &DataArray, iso: f64, base_vertex: usize) -> IsoMesh {
    let nz = image.dimensions()[2];
    let slices: Vec<Vec<(usize, [VertexKey; 3])>> =
        (0..nz - 1).into_par_iter().map(|k| contour_slice(image, scalars, iso, k)).collect();
    let total_tris: usize = slices.iter().map(Vec::len).sum();
    let mut keys = Vec::with_capacity(total_tris * 3);
    for slice in &slices {
        for &(_, tri) in slice {
            keys.extend_from_slice(&tri);
        }
    }
    keys.sort_unstable();
    keys.dedup();
    let evaluated: Vec<([f64; 3], EdgeSample)> =
        keys.par_iter().map(|&key| eval_vertex(image, scalars, iso, key)).collect();
    let mut coords = Vec::with_capacity(evaluated.len() * 3);
    let mut samples = Vec::with_capacity(evaluated.len());
    for (pos, sample) in evaluated {
        coords.extend_from_slice(&pos);
        samples.push(sample);
    }
    let (connectivity, source_cells) = remap_connectivity(&slices, &keys, base_vertex, total_tris);
    IsoMesh { coords, samples, connectivity, source_cells }
}

fn remap_connectivity(
    slices: &[Vec<(usize, [VertexKey; 3])>],
    keys: &[VertexKey],
    base_vertex: usize,
    total_tris: usize,
) -> (Vec<i64>, Vec<usize>) {
    let mut connectivity = Vec::with_capacity(total_tris * 3);
    let mut source_cells = Vec::with_capacity(total_tris);
    for slice in slices {
        for &(cell_index, tri) in slice {
            for key in tri {
                let local = keys.binary_search(&key).unwrap_or_default();
                let id = i64::try_from(base_vertex + local).unwrap_or(i64::MAX);
                connectivity.push(id);
            }
            source_cells.push(cell_index);
        }
    }
    (connectivity, source_cells)
}

fn contour_slice(
    image: &ImageData,
    scalars: &DataArray,
    iso: f64,
    k: usize,
) -> Vec<(usize, [VertexKey; 3])> {
    let [nx, ny, _] = image.dimensions();
    let (cx, cy) = (nx - 1, ny - 1);
    let stride_xy = nx * ny;
    let mut out = Vec::new();
    for j in 0..cy {
        for i in 0..cx {
            let base_pt = i + nx * (j + ny * k);
            let Some(cv) = read_cube_scalars(scalars, base_pt, nx, stride_xy) else {
                continue;
            };
            let cell = &TABLE[usize::from(cube_mask(&cv, iso))];
            let cell_index = i + cx * (j + cy * k);
            for tri_idx in 0..usize::from(cell.count) {
                let edges = cell.tris[tri_idx];
                let va = edge_crossing(edges[0], base_pt, nx, stride_xy, &cv, iso);
                let vb = edge_crossing(edges[1], base_pt, nx, stride_xy, &cv, iso);
                let vc = edge_crossing(edges[2], base_pt, nx, stride_xy, &cv, iso);
                if va != vb && vb != vc {
                    out.push((cell_index, [va, vb, vc]));
                }
            }
        }
    }
    out
}

fn read_cube_scalars(
    scalars: &DataArray,
    base: usize,
    nx: usize,
    stride_xy: usize,
) -> Option<[f64; 8]> {
    let mut cv = [0.0_f64; 8];
    for (c, slot) in cv.iter_mut().enumerate() {
        let pt = cube_corner_point(base, nx, stride_xy, c);
        let v = scalar_as_f64(scalars, pt);
        if v.is_nan() {
            return None;
        }
        *slot = v;
    }
    Some(cv)
}

fn cube_corner_point(base: usize, nx: usize, stride_xy: usize, corner: usize) -> usize {
    base + (corner & 1) + ((corner >> 1) & 1) * nx + ((corner >> 2) & 1) * stride_xy
}

fn cube_mask(cv: &[f64; 8], iso: f64) -> u8 {
    let mut mask = 0_u8;
    for (c, &v) in cv.iter().enumerate() {
        if v >= iso {
            mask |= 1_u8 << c;
        }
    }
    mask
}

fn edge_crossing(
    edge: u8,
    base: usize,
    nx: usize,
    stride_xy: usize,
    cv: &[f64; 8],
    iso: f64,
) -> VertexKey {
    let [c0, c1] = EDGES[usize::from(edge)];
    let v0 = cv[usize::from(c0)];
    let v1 = cv[usize::from(c1)];
    let t = (iso - v0) / (v1 - v0);
    let p0 = cube_corner_point(base, nx, stride_xy, usize::from(c0));
    if t <= 0.0 {
        return VertexKey::Corner(p0);
    }
    if t >= 1.0 {
        return VertexKey::Corner(cube_corner_point(base, nx, stride_xy, usize::from(c1)));
    }
    VertexKey::Edge { axis: edge / 4, p0 }
}

fn grid_coords(point_index: usize, nx: usize, ny: usize) -> [usize; 3] {
    let stride_xy = nx * ny;
    let i = point_index % nx;
    let j = (point_index / nx) % ny;
    let k = point_index / stride_xy;
    [i, j, k]
}

fn eval_vertex(
    image: &ImageData,
    scalars: &DataArray,
    iso: f64,
    key: VertexKey,
) -> ([f64; 3], EdgeSample) {
    let [nx, ny, _] = image.dimensions();
    let origin = image.origin();
    let spacing = image.spacing();
    match key {
        VertexKey::Corner(p) => {
            let ijk = grid_coords(p, nx, ny);
            let pos = [0, 1, 2].map(|a| {
                origin[a] + from_u64(u64::try_from(ijk[a]).unwrap_or(u64::MAX)) * spacing[a]
            });
            (pos, EdgeSample { p0: p, p1: p, t: 0.0 })
        }
        VertexKey::Edge { axis, p0 } => {
            let strides = [1, nx, nx * ny];
            let a = usize::from(axis);
            let p1 = p0 + strides[a];
            let v0 = scalar_as_f64(scalars, p0);
            let v1 = scalar_as_f64(scalars, p1);
            let t = (iso - v0) / (v1 - v0);
            let ijk = grid_coords(p0, nx, ny);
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
    fn constructor_rejects_cell_association_empty_and_non_finite_values() {
        let cell_src = ScalarSource::Active(Association::Cell);
        assert_eq!(
            Contour::value(cell_src.clone(), 0.0),
            Err(Error::UnsupportedAssociation {
                filter: "Contour",
                association: Association::Cell,
            })
        );
        assert_eq!(
            Contour::values(cell_src, [0.0, 1.0]),
            Err(Error::UnsupportedAssociation {
                filter: "Contour",
                association: Association::Cell,
            })
        );

        let pt_src = ScalarSource::Active(Association::Point);
        assert_eq!(Contour::values(pt_src.clone(), []), Err(Error::NoIsoValues));
        for bad in [f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(Contour::value(pt_src.clone(), bad), Err(Error::NonFiniteIso(bad)));
            assert_eq!(Contour::values(pt_src.clone(), [0.0, bad]), Err(Error::NonFiniteIso(bad)));
        }
        assert!(
            matches!(Contour::value(pt_src.clone(), f64::NAN), Err(Error::NonFiniteIso(x)) if x.is_nan())
        );
        assert!(matches!(
            Contour::values(pt_src, [0.0, f64::NAN]),
            Err(Error::NonFiniteIso(x)) if x.is_nan()
        ));
    }

    #[test]
    fn non_three_dimensional_images_are_refused() {
        let contour = Contour::value(ScalarSource::Active(Association::Point), 0.0).expect("ok");
        for dims in [[4, 3, 1], [4, 1, 3], [1, 4, 3], [4, 1, 1], [1, 1, 1], [0, 3, 2]] {
            let img = ImageData::new(dims, [0.0; 3], [1.0; 3]).expect("img");
            assert_eq!(contour.execute(&img), Err(Error::NotThreeDimensional(dims)));
        }
    }
}
