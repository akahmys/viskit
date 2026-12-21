//! Benchmark tier (TESTING.md §1) for `viskit-render`, on the shared harness
//! (`crates/viskit-core/benches/harness/mod.rs`, ADR-0051):
//! `cargo bench -p viskit-render --bench viskit-render --all-features`, `--record` to record
//! a baseline, `--record NAME` one item's.
//!
//! Each item draws a `512×512` headless frame on the machine's GPU: a 8,192-triangle sphere
//! mesh, an `ImageData` slice coloured by a colour map, and a `SparseVolume` ray-marched
//! isosurface.

use std::sync::Arc;

use viskit_core::{
    Array, Attribute, Attributes, CellArray, DataArray, DataObject, ImageData, Points, PolyData,
    SparseVolume,
};
use viskit_render::{Actor, Axis, Camera, ColourMap, Renderer, Scene};

#[path = "../../viskit-core/benches/harness/mod.rs"]
mod harness;
use harness::{Failure, Item, repeated};

const WIDTH: u32 = 512;
const HEIGHT: u32 = 512;
const IMG_N: usize = 64;

fn main() -> Result<(), Failure> {
    harness::run(env!("CARGO_MANIFEST_DIR"), "viskit-render", Data::new, Data::items)
}

#[expect(clippy::cast_possible_truncation, reason = "small grid values fit in f32")]
fn f64_to_f32(v: f64) -> f32 {
    v as f32
}

fn make_sphere_poly() -> Result<PolyData, Failure> {
    let mut verts: Vec<[f64; 3]> = vec![
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
    ];
    let mut tris: Vec<[usize; 3]> = vec![
        [0, 2, 4],
        [2, 1, 4],
        [1, 3, 4],
        [3, 0, 4],
        [2, 0, 5],
        [1, 2, 5],
        [3, 1, 5],
        [0, 3, 5],
    ];
    for _ in 0..5 {
        let mut next = Vec::with_capacity(tris.len() * 4);
        let mut mid = |a: usize, b: usize| {
            let m =
                [verts[a][0] + verts[b][0], verts[a][1] + verts[b][1], verts[a][2] + verts[b][2]];
            let l = (m[0] * m[0] + m[1] * m[1] + m[2] * m[2]).sqrt();
            let id = verts.len();
            verts.push([m[0] / l, m[1] / l, m[2] / l]);
            id
        };
        for [a, b, c] in tris {
            let (ab, bc, ca) = (mid(a, b), mid(b, c), mid(c, a));
            next.extend_from_slice(&[[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]);
        }
        tris = next;
    }
    let coords: Vec<f64> = verts.iter().flat_map(|p| *p).collect();
    let mut offsets = Vec::with_capacity(tris.len() + 1);
    let mut conn = Vec::with_capacity(tris.len() * 3);
    offsets.push(0_i64);
    for [a, b, c] in tris {
        conn.extend_from_slice(&[i64::try_from(a)?, i64::try_from(b)?, i64::try_from(c)?]);
        offsets.push(i64::try_from(conn.len())?);
    }
    let poly = PolyData::new(
        Points::new(DataArray::F64(Arc::from(coords)))?,
        CellArray::empty(),
        CellArray::empty(),
        CellArray::new(Arc::from(offsets), Arc::from(conn))?,
        CellArray::empty(),
    )?;
    Ok(poly)
}

fn make_image() -> Result<ImageData, Failure> {
    let n_pts = IMG_N * IMG_N * IMG_N;
    let mut sdf = Vec::with_capacity(n_pts);
    let half = f64::from(u32::try_from(IMG_N)?) * 0.5;
    for k in 0..IMG_N {
        let z = f64::from(u32::try_from(k)?) - half;
        for j in 0..IMG_N {
            let y = f64::from(u32::try_from(j)?) - half;
            for i in 0..IMG_N {
                let x = f64::from(u32::try_from(i)?) - half;
                sdf.push(f64_to_f32((x * x + y * y + z * z).sqrt() - half * 0.6));
            }
        }
    }
    let mut pd = Attributes::new();
    pd.push(Array::new("sdf", 1, DataArray::F32(Arc::from(sdf)))?);
    pd.set_active(Attribute::Scalars, 0)?;
    let img = ImageData::new([IMG_N; 3], [0.0; 3], [1.0; 3])?.with_point_data(pd)?;
    Ok(img)
}

fn make_sparse_sphere() -> Result<SparseVolume, Failure> {
    let mut origins = Vec::new();
    let mut values = Vec::new();
    let r = 14.0_f64;
    let band = 3.0_f32;
    for bz in (-16..=8).step_by(8) {
        for by in (-16..=8).step_by(8) {
            for bx in (-16..=8).step_by(8) {
                let mut leaf = [0.0_f32; 512];
                let (mut lo, mut hi) = (f32::MAX, f32::MIN);
                for k in 0..8_i32 {
                    for j in 0..8_i32 {
                        for i in 0..8_i32 {
                            let (x, y, z) =
                                (f64::from(bx + i), f64::from(by + j), f64::from(bz + k));
                            let d =
                                f64_to_f32((x * x + y * y + z * z).sqrt() - r).clamp(-band, band);
                            lo = lo.min(d);
                            hi = hi.max(d);
                            let idx = usize::try_from(i + j * 8 + k * 64)?;
                            leaf[idx] = d;
                        }
                    }
                }
                if lo < band && hi > -band {
                    origins.push([bx, by, bz]);
                    values.extend_from_slice(&leaf);
                }
            }
        }
    }
    Ok(SparseVolume::new(band, origins, Arc::from(values), Vec::new())?)
}

struct Data {
    renderer: Renderer,
    poly_scene: Scene,
    slice_scene: Scene,
    iso_scene: Scene,
}

impl Data {
    fn new() -> Result<Self, Failure> {
        let renderer = Renderer::headless()?;

        let poly = make_sphere_poly()?;
        let mut poly_scene =
            Scene::new(Camera::parallel([0.0; 3], [0.0, 0.0, 3.0], [0.0, 1.0, 0.0], 1.2)?, [0; 3]);
        poly_scene.add(Actor::new(&poly, [180, 210, 240])?.lit(true));

        let img = DataObject::Image(make_image()?);
        let cmap = ColourMap::new(
            vec![(0.0, [20, 60, 180]), (0.5, [240, 240, 240]), (1.0, [180, 40, 30])],
            [-20.0, 20.0],
            [128, 128, 128],
        )?;
        let mut slice_scene = Scene::new(
            Camera::parallel([32.0; 3], [32.0, 32.0, 100.0], [0.0, 1.0, 0.0], 35.0)?,
            [0; 3],
        );
        slice_scene.add(Actor::slice(&img, Axis::Z, 32.0, &cmap)?);

        let sparse = DataObject::Sparse(make_sparse_sphere()?);
        let mut iso_scene = Scene::new(
            Camera::parallel([0.0; 3], [0.0, 0.0, 40.0], [0.0, 1.0, 0.0], 18.0)?,
            [0; 3],
        );
        iso_scene.add(Actor::isosurface(&sparse, 0.0, [200, 180, 120])?);

        Ok(Self { renderer, poly_scene, slice_scene, iso_scene })
    }

    fn items(&self) -> Vec<Item<'_>> {
        vec![
            repeated(
                "render_poly_512",
                2,
                Box::new(|| {
                    let img = self.renderer.draw(&self.poly_scene, WIDTH, HEIGHT)?;
                    Ok(f64::from(img.pixels()[0]))
                }),
            ),
            repeated(
                "render_slice_512",
                2,
                Box::new(|| {
                    let img = self.renderer.draw(&self.slice_scene, WIDTH, HEIGHT)?;
                    Ok(f64::from(img.pixels()[0]))
                }),
            ),
            repeated(
                "render_sparse_iso_512",
                2,
                Box::new(|| {
                    let img = self.renderer.draw(&self.iso_scene, WIDTH, HEIGHT)?;
                    Ok(f64::from(img.pixels()[0]))
                }),
            ),
        ]
    }
}
