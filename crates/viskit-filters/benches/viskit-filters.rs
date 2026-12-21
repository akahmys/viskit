//! Benchmark tier (TESTING.md §1) for `viskit-filters`, on the shared harness
//! (`crates/viskit-core/benches/harness/mod.rs`, ADR-0051):
//! `cargo bench -p viskit-filters --bench viskit-filters --all-features`, `--record` to
//! record a baseline, `--record NAME` one item's.
//!
//! The workloads are a 64³ `ImageData` holding a sphere signed-distance field, a 24³-cell
//! hexahedral `UnstructuredGrid` holding the same field, and the contoured sphere `PolyData`.

use std::sync::Arc;

use viskit_core::{
    Array, Association, Attribute, Attributes, CellArray, CellType, DataArray, ImageData, Points,
    PolyData, UnstructuredGrid,
};
use viskit_filters::{
    Clip, Contour, ExtractSurface, Filter, Plane, PolyDataNormals, ScalarSource, Slice, Threshold,
};

#[path = "../../viskit-core/benches/harness/mod.rs"]
mod harness;
use harness::{Failure, Item, repeated};

const IMG_N: usize = 64;
const HEX_N: usize = 24;

fn main() -> Result<(), Failure> {
    harness::run(env!("CARGO_MANIFEST_DIR"), "viskit-filters", Data::new, Data::items)
}

fn make_image() -> Result<ImageData, Failure> {
    let n_pts = IMG_N * IMG_N * IMG_N;
    let mut sdf = Vec::with_capacity(n_pts);
    let half = f64::from(u32::try_from(IMG_N)?) * 0.5;
    let r = half * 0.65;
    for k in 0..IMG_N {
        let z = f64::from(u32::try_from(k)?) - half;
        for j in 0..IMG_N {
            let y = f64::from(u32::try_from(j)?) - half;
            for i in 0..IMG_N {
                let x = f64::from(u32::try_from(i)?) - half;
                sdf.push((x * x + y * y + z * z).sqrt() - r);
            }
        }
    }
    let mut pd = Attributes::new();
    pd.push(Array::new("sdf", 1, DataArray::F64(Arc::from(sdf)))?);
    pd.set_active(Attribute::Scalars, 0)?;
    let img = ImageData::new([IMG_N; 3], [0.0; 3], [1.0; 3])?.with_point_data(pd)?;
    Ok(img)
}

fn make_hex_grid() -> Result<UnstructuredGrid, Failure> {
    let p_n = HEX_N + 1;
    let half = f64::from(u32::try_from(HEX_N)?) * 0.5;
    let r = half * 0.7;
    let mut coords = Vec::with_capacity(p_n * p_n * p_n * 3);
    let mut sdf = Vec::with_capacity(p_n * p_n * p_n);
    for k in 0..p_n {
        let z = f64::from(u32::try_from(k)?);
        for j in 0..p_n {
            let y = f64::from(u32::try_from(j)?);
            for i in 0..p_n {
                let x = f64::from(u32::try_from(i)?);
                coords.extend_from_slice(&[x, y, z]);
                let (dx, dy, dz) = (x - half, y - half, z - half);
                sdf.push((dx * dx + dy * dy + dz * dz).sqrt() - r);
            }
        }
    }
    let n_cells = HEX_N * HEX_N * HEX_N;
    let mut offsets = Vec::with_capacity(n_cells + 1);
    let mut conn = Vec::with_capacity(n_cells * 8);
    offsets.push(0_i64);
    let pt = |i: usize, j: usize, k: usize| i64::try_from(i + j * p_n + k * p_n * p_n);
    for k in 0..HEX_N {
        for j in 0..HEX_N {
            for i in 0..HEX_N {
                conn.extend_from_slice(&[
                    pt(i, j, k)?,
                    pt(i + 1, j, k)?,
                    pt(i + 1, j + 1, k)?,
                    pt(i, j + 1, k)?,
                    pt(i, j, k + 1)?,
                    pt(i + 1, j, k + 1)?,
                    pt(i + 1, j + 1, k + 1)?,
                    pt(i, j + 1, k + 1)?,
                ]);
                offsets.push(i64::try_from(conn.len())?);
            }
        }
    }
    let mut pd = Attributes::new();
    pd.push(Array::new("sdf", 1, DataArray::F64(Arc::from(sdf)))?);
    pd.set_active(Attribute::Scalars, 0)?;
    let ug = UnstructuredGrid::new(
        Points::new(DataArray::F64(Arc::from(coords)))?,
        CellArray::new(Arc::from(offsets), Arc::from(conn))?,
        Arc::from(vec![CellType::Hexahedron; n_cells]),
    )?
    .with_point_data(pd)?;
    Ok(ug)
}

struct Data {
    img: ImageData,
    ug: UnstructuredGrid,
    sphere: PolyData,
    plane: Plane,
}

fn count_item<'a>(
    name: &str,
    times: u32,
    f: impl Fn() -> Result<usize, viskit_filters::Error> + 'a,
) -> Item<'a> {
    repeated(name, times, Box::new(move || Ok(f64::from(u32::try_from(f()?)?))))
}

impl Data {
    fn new() -> Result<Self, Failure> {
        let img = make_image()?;
        let ug = make_hex_grid()?;
        let sphere =
            Contour::value(ScalarSource::Active(Association::Point), 0.0)?.execute(&img)?;
        let plane = Plane::from_origin_normal([32.0, 32.0, 32.0], [1.0, 0.7, 0.4])?;
        Ok(Self { img, ug, sphere, plane })
    }

    fn items(&self) -> Vec<Item<'_>> {
        let contour =
            Contour::value(ScalarSource::Active(Association::Point), 0.0).expect("finite iso");
        let threshold =
            Threshold::below(ScalarSource::Active(Association::Point), 0.0).expect("finite bound");
        let slice = Slice::plane(self.plane);
        let clip =
            Clip::scalar(ScalarSource::Active(Association::Point), 0.0).expect("finite clip");
        let surface = ExtractSurface::new();
        let normals = PolyDataNormals::new().compute_cell_normals(true);
        vec![
            count_item("contour_image_64", 2, move || {
                Ok(contour.execute(&self.img)?.polys().len())
            }),
            count_item("threshold_image_64", 3, move || {
                Ok(threshold.execute(&self.img)?.n_cells())
            }),
            count_item("slice_image_64", 1, move || Ok(slice.execute(&self.img)?.polys().len())),
            count_item("clip_ug_24", 1, move || Ok(clip.execute(&self.ug)?.n_cells())),
            count_item("extract_surface_ug_24", 2, move || {
                Ok(surface.execute(&self.ug)?.polys().len())
            }),
            count_item("normals_poly", 20, move || Ok(normals.execute(&self.sphere)?.n_points())),
        ]
    }
}
