//! The Image tier's computed check of an isosurface (ADR-0026 points 4 and 7): what is drawn
//! at each pixel centre, against the same march in f64, and triangles' coverage and depth
//! there computed in f64.
//!
//! The march in f64 walks as the shader does: regions of 128 voxels, blocks of 8, then the
//! cells between voxel centres, each walk restarted from indices, a region or block whose
//! cells' corners are one value other than iso passed over, and the first root of each
//! cell's cubic found by cutting where its derivative is zero and bisecting. It finds
//! values by searches of the volume's leaves and tiles, not by the shader's tables.

mod png;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use brodo::view::GridView;
use viskit_core::{
    CellArray, DataArray, DataObject, ImageData, LEAF_VALUES, MultiBlock, Points, PolyData,
    SparseVolume, Tile, UnstructuredGrid,
};
use viskit_render::{Actor, Axis, Camera, ColourMap, Error, Image, Renderer, Scene};

type V3 = [f64; 3];
type Triangle = [V3; 3];

/// A camera as given to `Camera::parallel`.
#[derive(Clone, Copy, Debug)]
struct View {
    focal: V3,
    position: V3,
    up: V3,
    scale: f64,
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(v: V3) -> V3 {
    let l = dot(v, v).sqrt();
    v.map(|c| c / l)
}

/// The camera's frame in f64: the direction of projection, and the image's right and up,
/// each of unit length.
fn frame(view: View) -> (V3, V3, V3) {
    let forward = unit(sub(view.focal, view.position));
    let right = unit(cross(forward, view.up));
    (forward, right, cross(right, forward))
}

/// A value of a region or block: one value, a leaf, or (a region) blocks of both.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Entry {
    Constant(f64),
    Leaf(usize),
    Mixed,
}

/// The volume's values, found by searches of its leaves and tiles.
struct Lookup<'a> {
    volume: &'a SparseVolume,
    leaves: BTreeMap<[i64; 3], usize>,
    tiles: BTreeMap<(u32, [i64; 3]), f64>,
    edges: BTreeSet<u32>,
    /// The regions of 128 holding a leaf or a tile smaller than a region.
    mixed: BTreeSet<[i64; 3]>,
}

fn align(v: [i64; 3], edge: u32) -> [i64; 3] {
    v.map(|c| c.div_euclid(i64::from(edge)) * i64::from(edge))
}

impl<'a> Lookup<'a> {
    fn new(volume: &'a SparseVolume) -> Self {
        let origin = |o: [i32; 3]| o.map(i64::from);
        let small = volume.tiles().iter().filter(|t| t.edge() < 128).map(Tile::origin);
        Self {
            volume,
            leaves: volume.leaves().iter().enumerate().map(|(n, &o)| (origin(o), n)).collect(),
            tiles: volume
                .tiles()
                .iter()
                .map(|t| ((t.edge(), origin(t.origin())), f64::from(t.value())))
                .collect(),
            edges: volume.tiles().iter().map(Tile::edge).collect(),
            mixed: volume
                .leaves()
                .iter()
                .copied()
                .chain(small)
                .map(|o| align(origin(o), 128))
                .collect(),
        }
    }

    /// The value of a tile of edge `least` or more holding voxel `v`.
    fn tile(&self, v: [i64; 3], least: u32) -> Option<f64> {
        self.edges.range(least..).find_map(|&e| self.tiles.get(&(e, align(v, e))).copied())
    }

    /// Region `r` of 128.
    fn region(&self, r: [i64; 3]) -> Entry {
        let k = r.map(|c| c * 128);
        if let Some(value) = self.tile(k, 128) {
            return Entry::Constant(value);
        }
        if self.mixed.contains(&k) {
            return Entry::Mixed;
        }
        Entry::Constant(f64::from(self.volume.background()))
    }

    /// Block `b` of 8.
    fn block(&self, b: [i64; 3]) -> Entry {
        let k = b.map(|c| c * 8);
        if let Some(&n) = self.leaves.get(&k) {
            return Entry::Leaf(n);
        }
        Entry::Constant(self.tile(k, 8).unwrap_or(f64::from(self.volume.background())))
    }

    /// Voxel `v`'s value, in block entry `e`.
    fn value(&self, e: Entry, v: [i64; 3]) -> f64 {
        match e {
            Entry::Constant(x) => x,
            Entry::Leaf(n) => {
                let l = (v[0] & 7) + 8 * (v[1] & 7) + 64 * (v[2] & 7);
                f64::from(self.volume.leaf(n).unwrap()[usize::try_from(l).unwrap()])
            }
            Entry::Mixed => panic!("a block is never mixed"),
        }
    }
}

fn coefficients(c: [f64; 8]) -> [f64; 8] {
    [
        c[0],
        c[1] - c[0],
        c[2] - c[0],
        c[4] - c[0],
        c[3] - c[2] - c[1] + c[0],
        c[6] - c[4] - c[2] + c[0],
        c[5] - c[4] - c[1] + c[0],
        c[7] - c[6] - c[5] - c[3] + c[1] + c[4] + c[2] - c[0],
    ]
}

fn cubic(k: [f64; 8], w: V3, d: V3, iso: f64) -> [f64; 4] {
    let [x, y, z] = w;
    [
        k[7] * d[0] * d[1] * d[2],
        k[4] * d[0] * d[1]
            + k[5] * d[1] * d[2]
            + k[6] * d[0] * d[2]
            + k[7] * (x * d[1] * d[2] + y * d[0] * d[2] + z * d[0] * d[1]),
        k[1] * d[0]
            + k[2] * d[1]
            + k[3] * d[2]
            + k[4] * (x * d[1] + y * d[0])
            + k[5] * (y * d[2] + z * d[1])
            + k[6] * (x * d[2] + z * d[0])
            + k[7] * (x * y * d[2] + x * z * d[1] + y * z * d[0]),
        k[0] + k[1] * x
            + k[2] * y
            + k[3] * z
            + k[4] * x * y
            + k[5] * y * z
            + k[6] * x * z
            + k[7] * x * y * z
            - iso,
    ]
}

fn eval(c: [f64; 4], t: f64) -> f64 {
    ((c[0] * t + c[1]) * t + c[2]) * t + c[3]
}

/// The cubic's first root in [0, h]: [0, h] cut where its derivative is zero, by the
/// stable quadratic, each piece bisected where its ends' signs differ.
fn first_root(c: [f64; 4], h: f64) -> Option<f64> {
    let (qa, qb, qc) = (3.0 * c[0], 2.0 * c[1], c[2]);
    let mut r = [-1.0, -1.0];
    if qa.abs() > 0.0 {
        let disc = qb * qb - 4.0 * qa * qc;
        if disc >= 0.0 {
            // The stable form: no difference of nearly equal numbers.
            let q = -0.5 * (qb + if qb >= 0.0 { 1.0 } else { -1.0 } * disc.sqrt());
            let r1 = q / qa;
            let r2 = if q == 0.0 { r1 } else { qc / q };
            r = [r1.min(r2), r1.max(r2)];
        }
    } else if qb.abs() > 0.0 {
        r = [-qc / qb, -1.0];
    }
    let mut cuts = vec![0.0];
    cuts.extend(r.iter().copied().filter(|&x| x > 0.0 && x < h));
    cuts.push(h);
    for w in cuts.windows(2) {
        let (mut a, mut b) = (w[0], w[1]);
        let fa = eval(c, a);
        if fa == 0.0 {
            return Some(a);
        }
        let fb = eval(c, b);
        if (fa < 0.0) != (fb < 0.0) || fb == 0.0 {
            let sa = fa < 0.0;
            for _ in 0..60 {
                let m = 0.5 * (a + b);
                if (eval(c, m) < 0.0) == sa { a = m } else { b = m }
            }
            return Some(0.5 * (a + b));
        }
    }
    None
}

/// A crossing: its distance along the ray from the plane through the focal point, and the
/// shade there.
#[derive(Clone, Copy, Debug)]
struct Hit {
    t: f64,
    shade: f64,
}

/// The surface of a volume at `iso`, marched in f64.
struct Reference<'a> {
    lookup: Lookup<'a>,
    iso: f64,
    /// The cells a crossing may lie in, positions less ½.
    box_lo: V3,
    box_hi: V3,
}

/// A walk's state: the ray's start less ½ and its direction.
#[derive(Clone, Copy)]
struct Ray {
    q0: V3,
    d: V3,
}

impl Ray {
    /// The distance at which the ray leaves box `i` of edge `e`, along each axis.
    fn leave(self, i: [i64; 3], e: f64) -> V3 {
        [0, 1, 2].map(|a| {
            if self.d[a] > 0.0 {
                (e * float(i[a] + 1) - self.q0[a]) / self.d[a]
            } else if self.d[a] < 0.0 {
                (e * float(i[a]) - self.q0[a]) / self.d[a]
            } else {
                1e30
            }
        })
    }

    /// The box of edge `e` holding the ray at `t`, kept within [lo, hi].
    fn start(self, t: f64, e: f64, lo: [i64; 3], hi: [i64; 3]) -> [i64; 3] {
        [0, 1, 2].map(|a| floor((self.q0[a] + t * self.d[a]) / e).clamp(lo[a], hi[a]))
    }

    fn step(self, a: usize) -> i64 {
        if self.d[a] > 0.0 {
            1
        } else if self.d[a] < 0.0 {
            -1
        } else {
            0
        }
    }
}

/// The axis the ray leaves by first, and the distance.
fn first(l: V3) -> (usize, f64) {
    if l[0] <= l[1] && l[0] <= l[2] {
        (0, l[0])
    } else if l[1] <= l[2] {
        (1, l[1])
    } else {
        (2, l[2])
    }
}

/// A voxel coordinate as f64; the scenes' are within an `i32`.
fn float(c: i64) -> f64 {
    f64::from(i32::try_from(c).unwrap())
}

#[expect(clippy::cast_possible_truncation, reason = "the scenes' positions are within i64")]
fn floor(x: f64) -> i64 {
    x.floor() as i64
}

fn corner(i: usize) -> [i64; 3] {
    [i & 1, (i >> 1) & 1, (i >> 2) & 1].map(|b| i64::try_from(b).unwrap())
}

fn add(a: [i64; 3], b: [i64; 3]) -> [i64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

impl<'a> Reference<'a> {
    fn new(volume: &'a SparseVolume, iso: f32) -> Self {
        let cubes = volume
            .leaves()
            .iter()
            .map(|&o| (o, 8))
            .chain(volume.tiles().iter().map(|t| (t.origin(), t.edge())));
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for (o, e) in cubes {
            lo = [0, 1, 2].map(|a| lo[a].min(f64::from(o[a])));
            hi = [0, 1, 2].map(|a| hi[a].max(f64::from(o[a]) + f64::from(e)));
        }
        let box_lo = lo.map(|c| c - 1.0);
        Self { lookup: Lookup::new(volume), iso: f64::from(iso), box_lo, box_hi: hi }
    }

    /// The march from `origin` along `d`.
    fn march(&self, origin: V3, d: V3) -> Option<Hit> {
        let ray = Ray { q0: origin.map(|c| c - 0.5), d };
        let (mut enter, mut exit) = (-1e30_f64, 1e30_f64);
        for (a, &da) in d.iter().enumerate() {
            let (lo, hi, q) = (self.box_lo[a], self.box_hi[a], ray.q0[a]);
            if da != 0.0 {
                let (t1, t2) = ((lo - q) / da, (hi - q) / da);
                enter = enter.max(t1.min(t2));
                exit = exit.min(t1.max(t2));
            } else if q < lo || q > hi {
                return None;
            }
        }
        if enter >= exit {
            return None;
        }
        let rlo = self.box_lo.map(|c| floor(c / 128.0));
        let rhi = self.box_hi.map(|c| floor(c / 128.0));
        let mut t = enter;
        let mut ri = ray.start(t, 128.0, rlo, rhi);
        while t < exit {
            let (ra, rl) = first(ray.leave(ri, 128.0));
            let rend = rl.min(exit);
            let r0 = self.lookup.region(ri);
            let passed = matches!(r0, Entry::Constant(x) if x.total_cmp(&self.iso).is_ne())
                && (1..8).all(|i| self.lookup.region(add(ri, corner(i))) == r0);
            if !passed && let Some(hit) = self.region(ray, ri, t, rend) {
                return Some(hit);
            }
            t = rend;
            ri[ra] += ray.step(ra);
        }
        None
    }

    fn region(&self, ray: Ray, ri: [i64; 3], t0: f64, rend: f64) -> Option<Hit> {
        let mut tf = t0;
        let mut bi = ray.start(tf, 8.0, ri.map(|c| c * 16), ri.map(|c| c * 16 + 15));
        while tf < rend {
            let (ba, bl) = first(ray.leave(bi, 8.0));
            let bend = bl.min(rend);
            let e: [Entry; 8] = std::array::from_fn(|i| self.lookup.block(add(bi, corner(i))));
            let same = matches!(e[0], Entry::Constant(_)) && e.iter().all(|x| *x == e[0]);
            if (!same || e[0] == Entry::Constant(self.iso))
                && let Some(hit) = self.block(ray, bi, &e, tf, bend)
            {
                return Some(hit);
            }
            tf = bend;
            bi[ba] += ray.step(ba);
            if bi[ba] < ri[ba] * 16 || bi[ba] > ri[ba] * 16 + 15 {
                break;
            }
        }
        None
    }

    fn block(&self, ray: Ray, bi: [i64; 3], e: &[Entry; 8], t0: f64, bend: f64) -> Option<Hit> {
        let mut tc = t0;
        let mut ci = ray.start(tc, 1.0, bi.map(|c| c * 8), bi.map(|c| c * 8 + 7));
        while tc < bend {
            let (ca, cl) = first(ray.leave(ci, 1.0));
            let cend = cl.min(bend);
            let c: [f64; 8] = std::array::from_fn(|i| {
                let v = add(ci, corner(i));
                let o = [0, 1, 2].map(|a| (v[a] >> 3) - bi[a]);
                self.lookup.value(e[usize::try_from(o[0] + 2 * o[1] + 4 * o[2]).unwrap()], v)
            });
            let lo = c.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = c.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            if lo <= self.iso && self.iso <= hi {
                let k = coefficients(c);
                let w = [0, 1, 2].map(|a| ray.q0[a] + tc * ray.d[a] - float(ci[a]));
                if let Some(root) = first_root(cubic(k, w, ray.d, self.iso), cend - tc) {
                    return Some(Hit { t: tc + root, shade: shade(k, w, root, ray.d) });
                }
            }
            tc = cend;
            ci[ca] += ray.step(ca);
            if ci[ca] < bi[ca] * 8 || ci[ca] > bi[ca] * 8 + 7 {
                break;
            }
        }
        None
    }
}

/// 0.2 plus 0.8 times the cosine between the ray and the field's gradient at `w + root d`.
fn shade(k: [f64; 8], w: V3, root: f64, d: V3) -> f64 {
    let h = [0, 1, 2].map(|a| w[a] + root * d[a]);
    let g = [
        k[1] + k[4] * h[1] + k[6] * h[2] + k[7] * h[1] * h[2],
        k[2] + k[4] * h[0] + k[5] * h[2] + k[7] * h[0] * h[2],
        k[3] + k[5] * h[1] + k[6] * h[0] + k[7] * h[0] * h[1],
    ];
    let len = dot(g, g).sqrt();
    if len > 0.0 { 0.2 + 0.8 * dot(g, d).abs() / len } else { 0.2 }
}

#[expect(clippy::cast_possible_truncation, reason = "values are rounded to f32 as stored")]
/// The SDF of a sphere to brodo's narrow-band convention (its docs/formats.md, section 5),
/// voxel size 1: leaves where a voxel's centre lies within `band` of the surface, values
/// clamped to ±band; inside, tiles of −band, of edge 128 where a whole region is inside,
/// else of 8; outside, the background +band.
fn sphere(centre: V3, radius: f64, band: f64) -> SparseVolume {
    let dist = |p: V3| dot(sub(p, centre), sub(p, centre)).sqrt() - radius;
    let reach = radius + band + 16.0;
    let region = |c: f64| floor(c / 128.0);
    let (lo, hi) = (centre.map(|c| region(c - reach)), centre.map(|c| region(c + reach)));
    let (mut leaves, mut values, mut tiles) = (Vec::new(), Vec::new(), Vec::new());
    for z in lo[2]..=hi[2] {
        for y in lo[1]..=hi[1] {
            for x in lo[0]..=hi[0] {
                let o = [x, y, z].map(|c| i32::try_from(128 * c).unwrap());
                let mid = dist(o.map(|c| f64::from(c) + 64.0));
                if mid + 64.0 * 3_f64.sqrt() < -band {
                    tiles.push(Tile::new(o, 128, -band as f32).unwrap());
                } else if mid - 64.0 * 3_f64.sqrt() < band {
                    for k in 0..4096 {
                        let b =
                            [o[0] + 8 * (k % 16), o[1] + 8 * (k / 16 % 16), o[2] + 8 * (k / 256)];
                        sphere_block(b, &dist, band, (&mut leaves, &mut values, &mut tiles));
                    }
                }
            }
        }
    }
    SparseVolume::new(band as f32, leaves, Arc::from(values), tiles).unwrap()
}

type Parts<'a> = (&'a mut Vec<[i32; 3]>, &'a mut Vec<f32>, &'a mut Vec<Tile>);

#[expect(clippy::cast_possible_truncation, reason = "values are rounded to f32 as stored")]
fn sphere_block(o: [i32; 3], dist: &impl Fn(V3) -> f64, band: f64, (leaves, values, tiles): Parts) {
    let centre = dist(o.map(|c| f64::from(c) + 4.0));
    if centre - 7.0 > band {
        return;
    }
    if centre + 7.0 < -band {
        tiles.push(Tile::new(o, 8, -band as f32).unwrap());
        return;
    }
    let block: Vec<f64> = (0..512)
        .map(|i| dist([o[0] + i % 8, o[1] + i / 8 % 8, o[2] + i / 64].map(|c| f64::from(c) + 0.5)))
        .collect();
    if block.iter().any(|d| d.abs() < band) {
        leaves.push(o);
        values.extend(block.iter().map(|d| d.clamp(-band, band) as f32));
    } else if block.iter().all(|&d| d <= -band) {
        tiles.push(Tile::new(o, 8, -band as f32).unwrap());
    }
}

/// A SplitMix64, so every run builds the same volume.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        f64::from(u32::try_from(z >> 32).unwrap()) / 4_294_967_296.0
    }
}

/// Blocks of every kind side by side in a region of 128: leaves of a smooth field, each
/// offset at random so that the field jumps between them; tiles of ±0.5; the background
/// 0.7; and one tile of edge 128 beside them. At iso 0.1 the surface crosses leaves, tiles
/// and the background.
#[expect(clippy::cast_possible_truncation, reason = "values are rounded to f32 as stored")]
fn blocks(seed: u64) -> SparseVolume {
    let mut rng = Rng(seed);
    let (mut leaves, mut values, mut tiles) = (Vec::new(), Vec::new(), Vec::new());
    for k in 0..4096 {
        let o = [8 * (k % 16), 8 * (k / 16 % 16), 8 * (k / 256)];
        let r = rng.next();
        if r < 0.3 {
            let offset = 0.6 * rng.next() - 0.3;
            leaves.push(o);
            values.extend((0..512).map(|i| {
                let p = [o[0] + i % 8, o[1] + i / 8 % 8, o[2] + i / 64].map(f64::from);
                let f = (p[0] / 5.0).sin() * (p[1] / 7.0).sin() * (p[2] / 6.0).sin();
                (0.8 * f + offset) as f32
            }));
        } else if r < 0.5 {
            tiles.push(Tile::new(o, 8, if rng.next() < 0.5 { -0.5 } else { 0.5 }).unwrap());
        }
    }
    tiles.push(Tile::new([128, 0, 0], 128, -0.4).unwrap());
    SparseVolume::new(0.7, leaves, Arc::from(values), tiles).unwrap()
}

/// brodo's golden grid of `f32` (PROVENANCE.md), converted by `viskit-brodo`: leaves either
/// side of a root's boundary, holding 0.5 to 1535.5, a tile at each level, of 1537.25 and
/// 1538.25, and the background −1.
fn brodo_grid() -> SparseVolume {
    let bytes: &[u8] = include_bytes!("../../viskit-brodo/tests/data/frozen_v2_f32.bin");
    let mut buffer = vec![0_u8; bytes.len() + 31];
    let start = buffer.as_ptr().align_offset(32);
    let copy = &mut buffer[start..start + bytes.len()];
    copy.copy_from_slice(bytes);
    viskit_brodo::to_sparse(&GridView::<f32>::new(copy).unwrap()).unwrap()
}

/// A scene: a volume's surface and triangles, each in a colour, seen by `view`.
struct Case<'a> {
    volume: &'a SparseVolume,
    iso: f32,
    colour: [u8; 3],
    triangles: Vec<(Triangle, [u8; 3])>,
    view: View,
}

const BACKGROUND: [u8; 3] = [0, 0, 0];

fn triangle_actor(t: &Triangle, colour: [u8; 3]) -> Actor {
    let points = Points::new(DataArray::F64(t.iter().flatten().copied().collect())).unwrap();
    let polys = CellArray::new(Arc::from([0, 3]), Arc::from([0, 1, 2])).unwrap();
    let none = CellArray::empty;
    Actor::new(&PolyData::new(points, none(), none(), polys, none()).unwrap(), colour).unwrap()
}

fn draw(case: &Case, width: u32, height: u32) -> Image {
    let v = case.view;
    let camera = Camera::parallel(v.focal, v.position, v.up, v.scale).unwrap();
    let mut scene = Scene::new(camera, BACKGROUND);
    for (t, colour) in &case.triangles {
        scene.add(triangle_actor(t, *colour));
    }
    let data = DataObject::Sparse(case.volume.clone());
    scene.add(Actor::isosurface(&data, case.iso, case.colour).unwrap());
    Renderer::headless().unwrap().draw(&scene, width, height).unwrap()
}

/// What a triangle shows at a pixel centre.
enum Covered {
    None,
    /// The nearest triangle's distance along the direction of projection, and its colour.
    By(f64, [u8; 3]),
    /// A centre within 1/256 px of a triangle's edge: either side may be drawn.
    Open,
}

/// The triangles at pixel centre `centre`, each corner in pixels and distance.
fn covered(centre: [f64; 2], screen: &[([V3; 3], [u8; 3])]) -> Covered {
    let mut nearest: Option<(f64, [u8; 3])> = None;
    for (t, colour) in screen {
        let edge = |a: V3, b: V3| {
            let value = (b[0] - a[0]) * (centre[1] - a[1]) - (b[1] - a[1]) * (centre[0] - a[0]);
            (value, value / (b[0] - a[0]).hypot(b[1] - a[1]))
        };
        let edges = [edge(t[1], t[2]), edge(t[2], t[0]), edge(t[0], t[1])];
        let area: f64 = edges.iter().map(|e| e.0).sum();
        if area.abs() < 1e-9 {
            continue;
        }
        if edges.iter().any(|e| e.1.abs() < 1.0 / 256.0)
            && edges.iter().all(|e| e.0 * area.signum() >= 0.0 || e.1.abs() < 1.0 / 256.0)
        {
            return Covered::Open;
        }
        if edges.iter().all(|e| e.0 * area.signum() >= 0.0) {
            let depth = (0..3).map(|i| edges[i].0 / area * t[i][2]).sum();
            if nearest.is_none_or(|(d, _)| depth < d) {
                nearest = Some((depth, *colour));
            }
        }
    }
    nearest.map_or(Covered::None, |(d, c)| Covered::By(d, c))
}

/// The surface's colour at `shade`, as an 8-bit target rounds it.
fn lit(colour: [u8; 3], shade: f64) -> [u8; 3] {
    colour.map(|c| u8::try_from(floor(f64::from(c) * shade + 0.5)).unwrap())
}

/// How many centres were decided, how many of those showed the surface, and how many were
/// open.
#[derive(Debug, Default)]
struct Counts {
    decided: usize,
    surface: usize,
    open: usize,
}

/// The camera's rays through an image and its pixels, in f64.
struct Projection {
    view: View,
    forward: V3,
    right: V3,
    up: V3,
    /// The image's half width and half height in world units, and its size in pixels.
    half: [f64; 2],
    size: [f64; 2],
}

impl Projection {
    fn new(view: View, width: u32, height: u32) -> Self {
        let (forward, right, up) = frame(view);
        let size = [f64::from(width), f64::from(height)];
        Self { view, forward, right, up, half: [view.scale * size[0] / size[1], view.scale], size }
    }

    /// Where the ray through the image at (`px`, `py`) pixels crosses the plane through the
    /// focal point.
    fn at(&self, px: f64, py: f64) -> V3 {
        let nx = 2.0 * px / self.size[0] - 1.0;
        let ny = 1.0 - 2.0 * py / self.size[1];
        let (focal, h) = (self.view.focal, self.half);
        [0, 1, 2].map(|a| focal[a] + nx * h[0] * self.right[a] + ny * h[1] * self.up[a])
    }

    /// A point in pixels, and its distance along the direction of projection.
    fn to_pixels(&self, p: V3) -> V3 {
        let d = sub(p, self.view.focal);
        let (x, y) = (dot(d, self.right) / self.half[0], dot(d, self.up) / self.half[1]);
        let distance = dot(sub(p, self.view.position), self.forward);
        [(x + 1.0) / 2.0 * self.size[0], (1.0 - y) / 2.0 * self.size[1], distance]
    }
}

/// What a centre shows, and whether it is the surface, or `None` where either of a triangle
/// and the surface may be drawn: at a triangle's edge, or where their depths lie within
/// 1e-2 voxel. `focal` is the distance of the plane through the focal point.
fn expected(
    colour: [u8; 3],
    surface: Option<Hit>,
    triangle: Covered,
    focal: f64,
) -> Option<([u8; 3], bool)> {
    match (surface, triangle) {
        (_, Covered::Open) => None,
        (Some(s), Covered::By(d, _)) if (focal + s.t - d).abs() <= 1e-2 => None,
        (Some(s), Covered::By(d, c)) => {
            Some(if focal + s.t < d { (lit(colour, s.shade), true) } else { (c, false) })
        }
        (Some(s), Covered::None) => Some((lit(colour, s.shade), true)),
        (None, Covered::By(_, c)) => Some((c, false)),
        (None, Covered::None) => Some((BACKGROUND, false)),
    }
}

/// Holds the drawn `case` to the march in f64 and the triangles at every pixel centre, to
/// ADR-0026 point 4's tolerance: coverage the same, the nearer of a triangle and the
/// surface the same unless their depths lie within 1e-2 voxel, and each channel within 1.
/// A centre where the surface's coverage changes within 1/256 px, or its first hit jumps
/// there, the hits either side of it off the line through it by more than 0.05 voxel, is
/// open.
fn check(case: &Case, width: u32, height: u32) -> Counts {
    let image = draw(case, width, height);
    let reference = Reference::new(case.volume, case.iso);
    let rays = Projection::new(case.view, width, height);
    let screen: Vec<_> =
        case.triangles.iter().map(|(t, c)| (t.map(|p| rays.to_pixels(p)), *c)).collect();
    let focal = rays.to_pixels(case.view.focal)[2];
    let (mut counts, mut wrong) = (Counts::default(), Vec::new());
    for (x, y) in (0..height).flat_map(|y| (0..width).map(move |x| (x, y))) {
        let (px, py) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
        let surface = reference.march(rays.at(px, py), rays.forward);
        let expected = expected(case.colour, surface, covered([px, py], &screen), focal);
        let Some((colour, on_surface)) = expected else {
            counts.open += 1;
            continue;
        };
        let got = image.pixel(x, y).unwrap();
        if (0..3).all(|c| got[c].abs_diff(colour[c]) <= 1) && got[3] == 255 {
            counts.decided += 1;
            counts.surface += usize::from(on_surface);
            continue;
        }
        let e = 1.0 / 256.0;
        let around = [(e, 0.0), (-e, 0.0), (0.0, e), (0.0, -e)]
            .map(|(dx, dy)| reference.march(rays.at(px + dx, py + dy), rays.forward));
        // A jump, not a slope: the hits either side of the centre off the line through it.
        let jumps = match (around, surface) {
            ([Some(a), Some(b), Some(c), Some(d)], Some(s)) => {
                (a.t + b.t - 2.0 * s.t).abs() > 0.05 || (c.t + d.t - 2.0 * s.t).abs() > 0.05
            }
            ([None, None, None, None], None) => false,
            _ => true,
        };
        if jumps {
            counts.open += 1;
        } else {
            wrong.push((x, y, got, colour, surface));
        }
    }
    let first = &wrong[..wrong.len().min(5)];
    assert!(wrong.is_empty(), "{} pixels differ, the first: {first:?}", wrong.len());
    counts
}

fn sphere_views(centre: V3) -> [View; 3] {
    let view = |offset: V3, up: V3| View {
        focal: centre,
        position: [0, 1, 2].map(|a| centre[a] + offset[a]),
        up,
        scale: 24.0,
    };
    [
        view([0.0, 0.0, 50.0], [0.0, 1.0, 0.0]),
        view([30.0, -25.0, 20.0], [0.0, 0.0, 1.0]),
        view([-20.0, 35.0, -30.0], [0.2, 1.0, 0.1]),
    ]
}

const CENTRE: V3 = [3.3, -2.1, 5.7];
const ORANGE: [u8; 3] = [230, 200, 120];

/// A sphere's surface is drawn as the march in f64 computes it, and its silhouette lies
/// within one voxel of the circle, near the origin and 20000 voxels from it.
#[test]
fn a_sphere_is_drawn_as_marched_in_f64_and_within_a_voxel_of_its_circle() {
    let far = [20000.3, -20000.6, 15000.2];
    for centre in [CENTRE, far] {
        let volume = sphere(centre, 20.0, 3.0);
        for view in sphere_views(centre) {
            let case =
                Case { volume: &volume, iso: 0.0, colour: ORANGE, triangles: Vec::new(), view };
            let counts = check(&case, 128, 128);
            assert!(
                counts.surface > 4000 && counts.decided > 16000,
                "{centre:?} {view:?}: {counts:?}"
            );
            let image = draw(&case, 128, 128);
            let (forward, right, up) = frame(view);
            for (x, y) in (0..128).flat_map(|y| (0..128).map(move |x| (x, y))) {
                let (nx, ny) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                let (nx, ny): (f64, f64) = (nx / 64.0 - 1.0, 1.0 - ny / 64.0);
                let p = [0, 1, 2].map(|a| centre[a] + 24.0 * (nx * right[a] + ny * up[a]));
                let off = sub(p, centre);
                let rho = (dot(off, off) - dot(off, forward).powi(2)).sqrt();
                let drawn = image.pixel(x, y).unwrap()[..3] != BACKGROUND;
                assert!(rho > 19.0 || drawn, "({x}, {y}) at {rho} from the centre is not drawn");
                assert!(rho < 21.0 || !drawn, "({x}, {y}) at {rho} from the centre is drawn");
            }
        }
    }
}

/// Crossings in leaves, in tiles and against the background, seen from outside, along an
/// axis, and from a camera inside the volume.
#[test]
fn crossings_in_leaves_tiles_and_the_background_are_drawn_as_marched() {
    let volume = blocks(1);
    let views = [
        View {
            focal: [96.0, 64.0, 64.0],
            position: [296.0, -86.0, 184.0],
            up: [0.0, 0.0, 1.0],
            scale: 110.0,
        },
        View {
            focal: [64.0, 64.0, 64.0],
            position: [64.0, 64.0, 300.0],
            up: [0.0, 1.0, 0.0],
            scale: 70.0,
        },
        View {
            focal: [61.0, 62.0, 63.0],
            position: [60.0, 60.0, 60.0],
            up: [0.0, 0.0, 1.0],
            scale: 30.0,
        },
    ];
    for view in views {
        let case = Case { volume: &volume, iso: 0.1, colour: ORANGE, triangles: Vec::new(), view };
        let counts = check(&case, 128, 128);
        assert!(counts.surface > 8000, "{view:?}: {counts:?}");
    }
}

/// Tiles of every edge from 8 to 256 side by side, of −0.5 against the background 0.7,
/// with a sphere's leaves among them.
fn tiles() -> SparseVolume {
    let ball = sphere([40.5, 40.5, 100.5], 12.0, 3.0);
    let mut tiles: Vec<Tile> = [
        ([0, 0, 0], 64),
        ([64, 0, 0], 32),
        ([96, 0, 0], 16),
        ([64, 32, 0], 16),
        ([112, 0, 0], 8),
        ([-256, 0, 0], 256),
        ([0, 0, -128], 128),
    ]
    .into_iter()
    .map(|(o, e)| Tile::new(o, e, -0.5).unwrap())
    .collect();
    tiles.extend(ball.tiles().iter().map(|t| Tile::new(t.origin(), t.edge(), -0.5).unwrap()));
    let values: Vec<f32> = (0..ball.leaves().len())
        .flat_map(|n| ball.leaf(n).unwrap().map(|v| v / 6.0 + 0.1))
        .collect();
    SparseVolume::new(0.7, ball.leaves().to_vec(), values.into(), tiles).unwrap()
}

/// Tiles of every edge, each one or many blocks or regions, drawn on an image wider than it
/// is high.
#[test]
fn tiles_of_every_edge_are_drawn_as_marched_on_a_wide_image() {
    let volume = tiles();
    let views = [
        View {
            focal: [-40.0, 40.0, 20.0],
            position: [260.0, -260.0, 320.0],
            up: [0.0, 0.0, 1.0],
            scale: 190.0,
        },
        View {
            focal: [60.0, 40.0, 40.0],
            position: [-200.0, 300.0, 250.0],
            up: [0.0, 0.0, 1.0],
            scale: 90.0,
        },
    ];
    for view in views {
        let case = Case { volume: &volume, iso: 0.1, colour: ORANGE, triangles: Vec::new(), view };
        let counts = check(&case, 160, 96);
        assert!(counts.surface > 3000, "{view:?}: {counts:?}");
    }
}

/// The square of side `side` about `centre` perpendicular to `normal`, as two triangles.
fn square(centre: V3, normal: V3, side: f64) -> [Triangle; 2] {
    let u = unit(cross(normal, [0.3, 1.0, 0.2]));
    let v = unit(cross(normal, u));
    let p = |a: f64, b: f64| [0, 1, 2].map(|i| centre[i] + side / 2.0 * (a * u[i] + b * v[i]));
    [[p(-1.0, -1.0), p(1.0, -1.0), p(1.0, 1.0)], [p(-1.0, -1.0), p(1.0, 1.0), p(-1.0, 1.0)]]
}

fn sphere_and_triangles(volume: &SparseVolume) -> Case<'_> {
    let view = sphere_views(CENTRE)[1];
    let towards = unit(sub(view.position, view.focal));
    let shifted = |by: f64| [0, 1, 2].map(|a| CENTRE[a] + by * towards[a]);
    let [a, b] = square(CENTRE, [1.0, 0.5, 2.0], 60.0);
    let [front, _] = square(shifted(30.0), towards, 16.0);
    let [behind, _] = square(shifted(-30.0), towards, 70.0);
    let triangles = vec![
        (a, [60, 120, 230]),
        (b, [60, 200, 90]),
        (front, [240, 60, 60]),
        (behind, [200, 200, 200]),
    ];
    Case { volume, iso: 0.0, colour: ORANGE, triangles, view }
}

/// Triangles in front of the surface, behind it, and through it, hide it and are hidden by
/// it as their depths and the march's compare.
#[test]
fn triangles_and_the_surface_hide_one_another_by_distance() {
    let volume = sphere(CENTRE, 20.0, 3.0);
    let case = sphere_and_triangles(&volume);
    let counts = check(&case, 128, 128);
    assert!(counts.surface > 2000 && counts.decided > 16000, "{counts:?}");
    // One triangle in front, all its corners at one depth: the scene's depths span the
    // surface's box too, or the two would tie.
    let in_front = Case { triangles: case.triangles[2..3].to_vec(), ..case };
    let counts = check(&in_front, 128, 128);
    assert!(counts.surface > 6000, "{counts:?}");
}

/// brodo's golden grid, converted by `viskit-brodo`, is drawn as marched: crossings in its
/// leaves, against its tiles of edge 128 and 4096, and against the background.
#[test]
fn a_brodo_grid_is_drawn_as_marched() {
    let volume = brodo_grid();
    let views = [
        View {
            focal: [4096.0, 4.0, 12.0],
            position: [4136.0, -30.0, 50.0],
            up: [0.0, 0.0, 1.0],
            scale: 14.0,
        },
        View {
            focal: [2048.0, 6144.0, 2048.0],
            position: [9000.0, -900.0, 6000.0],
            up: [0.0, 0.0, 1.0],
            scale: 7000.0,
        },
    ];
    for view in views {
        let case =
            Case { volume: &volume, iso: 1000.0, colour: ORANGE, triangles: Vec::new(), view };
        let counts = check(&case, 128, 128);
        assert!(counts.surface > 300, "{view:?}: {counts:?}");
    }
}

/// An isosurface is drawn of a `SparseVolume` only, at a finite value, and of a volume
/// within wgpu's default limits; each refusal names what it refuses.
#[test]
fn an_isosurface_refuses_what_it_does_not_draw_by_name() {
    let none = CellArray::empty;
    let points = || Points::new(DataArray::F64(Arc::from([]))).unwrap();
    let kinds: [(DataObject, &str); 4] = [
        (ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3]).unwrap().into(), "ImageData"),
        (PolyData::new(points(), none(), none(), none(), none()).unwrap().into(), "PolyData"),
        (
            UnstructuredGrid::new(points(), none(), Arc::from([])).unwrap().into(),
            "UnstructuredGrid",
        ),
        (MultiBlock::new().into(), "MultiBlock"),
    ];
    for (data, name) in kinds {
        assert_eq!(Actor::isosurface(&data, 0.0, ORANGE), Err(Error::NotSparse(name)));
    }
    let volume: DataObject = sphere(CENTRE, 6.0, 3.0).into();
    for iso in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(Actor::isosurface(&volume, iso, ORANGE), Err(Error::IsoNotFinite));
    }
    let slice = Actor::slice(
        &volume,
        Axis::X,
        0.0,
        &ColourMap::new(vec![(0.0, [0; 3]), (1.0, [255; 3])], [0.0, 1.0], [0; 3]).unwrap(),
    );
    assert_eq!(slice, Err(Error::NotSliced("SparseVolume")));
    // A leaf in each of 8193 regions; a tile of 256³ regions.
    let leaves: Vec<[i32; 3]> = (0..8193).map(|k| [128 * k, 0, 0]).collect();
    let values: Arc<[f32]> = vec![0.0; 8193 * LEAF_VALUES].into();
    let spread = SparseVolume::new(1.0, leaves, values, Vec::new()).unwrap();
    let refused = Actor::isosurface(&spread.into(), 0.5, ORANGE);
    let what = "regions holding blocks";
    assert_eq!(refused, Err(Error::VolumeTooLarge { what, count: 8193, most: 8192 }));
    // Two tiles of 128³ regions each, 2^22 in all, and one leaf's region more.
    let halves = [[0, 0, 0], [1 << 14, 0, 0]].map(|o| Tile::new(o, 1 << 14, 0.0).unwrap());
    let over =
        SparseVolume::new(1.0, vec![[-8, 0, 0]], vec![0.0; 512].into(), halves.to_vec()).unwrap();
    let refused = Actor::isosurface(&over.into(), 0.5, ORANGE);
    assert_eq!(
        refused,
        Err(Error::VolumeTooLarge { what: "regions", count: (1 << 22) + 1, most: 1 << 22 })
    );
    let tile = Tile::new([0; 3], 1 << 15, 0.0).unwrap();
    let wide = SparseVolume::new(1.0, Vec::new(), Arc::from([]), vec![tile]).unwrap();
    let refused = Actor::isosurface(&wide.into(), 0.5, ORANGE);
    assert_eq!(
        refused,
        Err(Error::VolumeTooLarge { what: "regions", count: 1 << 24, most: 1 << 22 })
    );
}

/// A volume of no leaf or tile draws nothing, whatever its background.
#[test]
fn an_empty_volume_draws_nothing() {
    let empty = SparseVolume::new(0.0, Vec::new(), Arc::from([]), Vec::new()).unwrap();
    let view = sphere_views(CENTRE)[0];
    let image = draw(
        &Case { volume: &empty, iso: 0.0, colour: ORANGE, triangles: Vec::new(), view },
        16,
        16,
    );
    assert!(image.pixels().as_chunks::<4>().0.iter().all(|p| p == &[0, 0, 0, 255]));
}

/// A golden image's name, its volume, and its scene of the volume.
type Golden = (&'static str, SparseVolume, Box<dyn Fn(&SparseVolume) -> Case<'_>>);

/// The scenes held to golden images (ADR-0024): the sphere with triangles, the blocks, and
/// brodo's grid.
fn golden_scenes() -> Vec<Golden> {
    let view = View {
        focal: [96.0, 64.0, 64.0],
        position: [296.0, -86.0, 184.0],
        up: [0.0, 0.0, 1.0],
        scale: 110.0,
    };
    let brodo = View {
        focal: [4096.0, 4.0, 12.0],
        position: [4136.0, -30.0, 50.0],
        up: [0.0, 0.0, 1.0],
        scale: 14.0,
    };
    let plain = move |view: View, iso: f32| -> Box<dyn Fn(&SparseVolume) -> Case<'_>> {
        Box::new(move |volume| Case { volume, iso, colour: ORANGE, triangles: Vec::new(), view })
    };
    vec![
        ("isosurface-sphere", sphere(CENTRE, 20.0, 3.0), Box::new(sphere_and_triangles)),
        ("isosurface-blocks", blocks(1), plain(view, 0.1)),
        ("isosurface-brodo", brodo_grid(), plain(brodo, 1000.0)),
    ]
}

/// Each scene is drawn as its golden image: every channel within 1, and at most 0.5% of the
/// pixels beyond that (ADR-0024). `VISKIT_BLESS_IMAGES=1` writes the golden images instead,
/// to be looked at (T8).
#[test]
fn isosurfaces_are_drawn_as_their_golden_images() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let bless = std::env::var("VISKIT_BLESS_IMAGES").is_ok_and(|v| v == "1");
    let mut failures = Vec::new();
    for (name, volume, case) in golden_scenes() {
        let image = draw(&case(&volume), 256, 256);
        let path = data.join(format!("{name}.png"));
        if bless {
            png::write(&path, image.width(), image.height(), image.pixels());
        }
        let (width, height, golden) = png::read(&path);
        assert_eq!((width, height), (image.width(), image.height()), "{name}");
        let pixels = image.pixels().as_chunks::<4>().0.iter().zip(golden.as_chunks::<4>().0);
        let off = pixels.filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 1)).count();
        if off * 200 > golden.len() / 4 {
            let drawn = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.png"));
            png::write(&drawn, image.width(), image.height(), image.pixels());
            failures.push(format!("{name}: {off} pixels off, drawn {}", drawn.display()));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
