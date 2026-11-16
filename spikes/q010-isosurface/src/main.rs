//! Spike for Q-010 and Q-011 (ADR-0026): a sparse volume ray marched on the GPU in f32,
//! its blocks found through dense tables (form a), a hash of blocks (form c) or a hash of
//! regions of 128 over dense tables of their blocks (form d), against the same march in
//! f64.
//!
//! The field is the trilinear interpolation between voxel centres, voxel v at v + 1/2.
//! The march walks regions of 128, blocks of 8 and the cells between centres the ray
//! crosses, each walk started afresh where its parent reached, passing over a region or
//! block whose cells' corners are all one value other than iso, and takes the first root
//! of the field's cubic along the ray in the first cell whose corners straddle `iso`.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use wgpu::util::DeviceExt as _;

type V3 = [f64; 3];

/// A sparse volume as ADR-0026 point 2 holds it: leaves of 8^3 values, tiles of edge 8
/// and 128, and a background; each list sorted by origin, x first.
struct Volume {
    background: f32,
    leaves: Vec<([i32; 3], Vec<f32>)>,
    tiles8: Vec<([i32; 3], f32)>,
    tiles128: Vec<([i32; 3], f32)>,
}

impl Volume {
    fn sort(&mut self) {
        self.leaves.sort_by_key(|l| l.0);
        self.tiles8.sort_by_key(|t| t.0);
        self.tiles128.sort_by_key(|t| t.0);
    }

    /// The voxels covered, lower inclusive and upper exclusive.
    fn bounds(&self) -> ([i32; 3], [i32; 3]) {
        let mut lo = [i32::MAX; 3];
        let mut hi = [i32::MIN; 3];
        let mut add = |o: [i32; 3], edge: i32| {
            for a in 0..3 {
                lo[a] = lo[a].min(o[a]);
                hi[a] = hi[a].max(o[a] + edge);
            }
        };
        self.leaves.iter().for_each(|l| add(l.0, 8));
        self.tiles8.iter().for_each(|t| add(t.0, 8));
        self.tiles128.iter().for_each(|t| add(t.0, 128));
        (lo, hi)
    }

    /// Tile values: those of edge 8, then those of edge 128.
    fn tile_values(&self) -> Vec<f32> {
        self.tiles8.iter().chain(&self.tiles128).map(|t| t.1).collect()
    }
}

/// The dense table of form a: one u32 a block of 8^3, 0 the background, 1 + n leaf n,
/// bit 31 and n tile n. None when it exceeds `limit` bytes.
struct Dense {
    lo: [i32; 3],
    dims: [i32; 3],
    table: Vec<u32>,
}

fn dense_bytes(v: &Volume) -> u64 {
    let (lo, hi) = v.bounds();
    (0..3).map(|a| u64::try_from((hi[a] - lo[a]) / 8).unwrap()).product::<u64>() * 4
}

fn dense(v: &Volume, limit: u64) -> Option<Dense> {
    if dense_bytes(v) > limit {
        return None;
    }
    let (lo, hi) = v.bounds();
    let lo = lo.map(|c| c >> 3);
    let dims = [0, 1, 2].map(|a| (hi[a] >> 3) - lo[a]);
    let mut table = vec![0_u32; (dims[0] * dims[1] * dims[2]) as usize];
    let at = |b: [i32; 3]| {
        let r = [0, 1, 2].map(|a| b[a] - lo[a]);
        (r[0] + dims[0] * (r[1] + dims[1] * r[2])) as usize
    };
    for (n, t) in v.tiles128.iter().enumerate() {
        let tile = 0x8000_0000 | (v.tiles8.len() + n) as u32;
        for z in 0..16 {
            for y in 0..16 {
                for x in 0..16 {
                    table[at([(t.0[0] >> 3) + x, (t.0[1] >> 3) + y, (t.0[2] >> 3) + z])] = tile;
                }
            }
        }
    }
    for (n, t) in v.tiles8.iter().enumerate() {
        table[at(t.0.map(|c| c >> 3))] = 0x8000_0000 | n as u32;
    }
    for (n, l) in v.leaves.iter().enumerate() {
        table[at(l.0.map(|c| c >> 3))] = 1 + n as u32;
    }
    Some(Dense { lo, dims, table })
}

/// Values by voxel, for the f64 march: the same values the GPU reads.
struct Lookup {
    background: f32,
    leaves: HashMap<[i32; 3], usize>,
    tiles8: HashMap<[i32; 3], f32>,
    tiles128: HashMap<[i32; 3], f32>,
    /// Regions of 128 holding a leaf or a tile of 8.
    mixed: HashSet<[i32; 3]>,
}

/// A region's or block's content: one value, or a leaf, or (a region) mixed.
#[derive(Clone, Copy, PartialEq)]
enum Entry {
    Constant(f64),
    Leaf(usize),
    Mixed,
}

fn mixed_regions(v: &Volume) -> Vec<[i32; 3]> {
    let mut set: Vec<[i32; 3]> = v
        .leaves
        .iter()
        .map(|l| l.0)
        .chain(v.tiles8.iter().map(|t| t.0))
        .map(|o| o.map(|c| c & !127))
        .collect();
    set.sort();
    set.dedup();
    set
}

impl Lookup {
    fn new(v: &Volume) -> Self {
        Self {
            background: v.background,
            leaves: v.leaves.iter().enumerate().map(|(n, l)| (l.0, n)).collect(),
            tiles8: v.tiles8.iter().copied().collect(),
            tiles128: v.tiles128.iter().copied().collect(),
            mixed: mixed_regions(v).into_iter().collect(),
        }
    }

    /// Region `r` of 128.
    fn region(&self, r: [i32; 3]) -> Entry {
        let k = r.map(|c| c * 128);
        if let Some(&t) = self.tiles128.get(&k) {
            return Entry::Constant(f64::from(t));
        }
        if self.mixed.contains(&k) {
            return Entry::Mixed;
        }
        Entry::Constant(f64::from(self.background))
    }

    /// Block `b` of 8.
    fn block(&self, b: [i32; 3]) -> Entry {
        let k = b.map(|c| c * 8);
        if let Some(&n) = self.leaves.get(&k) {
            return Entry::Leaf(n);
        }
        if let Some(&t) = self.tiles8.get(&k) {
            return Entry::Constant(f64::from(t));
        }
        if let Some(&t) = self.tiles128.get(&k.map(|c| c & !127)) {
            return Entry::Constant(f64::from(t));
        }
        Entry::Constant(f64::from(self.background))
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
        k[0] + k[1] * x + k[2] * y + k[3] * z + k[4] * x * y + k[5] * y * z + k[6] * x * z
            + k[7] * x * y * z
            - iso,
    ]
}

fn eval(c: [f64; 4], t: f64) -> f64 {
    ((c[0] * t + c[1]) * t + c[2]) * t + c[3]
}

/// The first root of the cubic in [0, h], or None: [0, h] cut where its derivative is
/// zero, each monotone piece bisected where its ends' signs differ.
fn first_root(c: [f64; 4], h: f64) -> Option<f64> {
    let (qa, qb, qc) = (3.0 * c[0], 2.0 * c[1], c[2]);
    let mut r = [-1.0, -1.0];
    if qa.abs() > 0.0 {
        let disc = qb * qb - 4.0 * qa * qc;
        if disc >= 0.0 {
            // The stable form: no difference of nearly equal numbers.
            let q = -0.5 * (qb + if qb >= 0.0 { 1.0 } else { -1.0 } * disc.sqrt());
            let r1 = q / qa;
            let r2 = if q != 0.0 { qc / q } else { r1 };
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
                if (eval(c, m) < 0.0) == sa {
                    a = m;
                } else {
                    b = m;
                }
            }
            return Some(0.5 * (a + b));
        }
    }
    None
}

/// A parallel camera, as viskit-render's: its basis, and the half extents of the image.
#[derive(Clone, Copy)]
struct Camera {
    focal: V3,
    right: V3,
    up: V3,
    dir: V3,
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

impl Camera {
    fn new(focal: V3, position: V3, up: V3, scale: f64, aspect: f64) -> Self {
        let dir = unit(sub(focal, position));
        let right = unit(cross(dir, up));
        let up = cross(right, dir);
        Self { focal, right: right.map(|c| c * scale * aspect), up: up.map(|c| c * scale), dir }
    }
}

/// What the f64 march gives at a point of the image: hit, distance along the ray from
/// the plane through the focal point, and the shade.
#[derive(Clone, Copy, Debug)]
struct Hit {
    t: f64,
    shade: f64,
}

#[derive(Clone, Copy)]
struct Scene<'a> {
    volume: &'a Volume,
    lookup: &'a Lookup,
    iso: f64,
    ambient: f64,
    box_lo: V3,
    box_hi: V3,
    steps: u32,
}

impl Scene<'_> {
    fn new<'a>(volume: &'a Volume, lookup: &'a Lookup, iso: f64) -> Scene<'a> {
        let (lo, hi) = volume.bounds();
        // Cells between centres whose corners reach the voxels beside the covered ones.
        let box_lo = lo.map(|c| f64::from(c) - 1.0);
        let box_hi = hi.map(f64::from);
        let steps = (0..3).map(|a| ((hi[a] - lo[a]) / 128 + 2) as u32).sum::<u32>() + 3;
        Scene { volume, lookup, iso, ambient: 0.2, box_lo, box_hi, steps }
    }

    /// The march at image coordinates (nx, ny) in [-1, 1], as the shader walks it.
    fn march(&self, cam: &Camera, nx: f64, ny: f64) -> Option<Hit> {
        let origin = [0, 1, 2].map(|a| cam.focal[a] + nx * cam.right[a] + ny * cam.up[a]);
        let d = cam.dir;
        let q0 = origin.map(|c| c - 0.5);
        let (mut enter, mut exit) = (-1e30_f64, 1e30_f64);
        for a in 0..3 {
            if d[a] != 0.0 {
                let t1 = (self.box_lo[a] - q0[a]) / d[a];
                let t2 = (self.box_hi[a] - q0[a]) / d[a];
                enter = enter.max(t1.min(t2));
                exit = exit.min(t1.max(t2));
            } else if q0[a] < self.box_lo[a] || q0[a] > self.box_hi[a] {
                exit = -1e30;
            }
        }
        if enter >= exit {
            return None;
        }
        let leave = |i: [i32; 3], e: f64| {
            [0, 1, 2].map(|a| {
                if d[a] > 0.0 {
                    (e * f64::from(i[a] + 1) - q0[a]) / d[a]
                } else if d[a] < 0.0 {
                    (e * f64::from(i[a]) - q0[a]) / d[a]
                } else {
                    1e30
                }
            })
        };
        let start = |t: f64, e: f64, lo: [i32; 3], hi: [i32; 3]| {
            [0, 1, 2].map(|a| (((q0[a] + t * d[a]) / e).floor() as i32).clamp(lo[a], hi[a]))
        };
        let first = |l: [f64; 3]| {
            if l[0] <= l[1] && l[0] <= l[2] {
                (0, l[0])
            } else if l[1] <= l[2] {
                (1, l[1])
            } else {
                (2, l[2])
            }
        };
        let corner = |i: usize| [i & 1, (i >> 1) & 1, (i >> 2) & 1].map(|b| b as i32);
        let add = |a: [i32; 3], b: [i32; 3]| [0, 1, 2].map(|k| a[k] + b[k]);
        let value = |e: Entry| match e {
            Entry::Constant(x) => Some(x),
            _ => None,
        };
        let step = d.map(|c| if c > 0.0 { 1 } else if c < 0.0 { -1 } else { 0 });
        let rlo = self.box_lo.map(|c| (c / 128.0).floor() as i32);
        let rhi = self.box_hi.map(|c| (c / 128.0).floor() as i32);
        let mut t = enter;
        let mut ri = start(t, 128.0, rlo, rhi);
        let mut s = 0;
        while s < self.steps && t < exit {
            let (ra, rl) = first(leave(ri, 128.0));
            let rend = rl.min(exit);
            let r0 = value(self.lookup.region(ri));
            let skip = r0.is_some_and(|r0| {
                r0 != self.iso
                    && (1..8).all(|i| value(self.lookup.region(add(ri, corner(i)))) == Some(r0))
            });
            if !skip {
                let mut tf = t;
                let mut bi = start(tf, 8.0, ri.map(|c| c * 16), ri.map(|c| c * 16 + 15));
                let mut sf = 0;
                while sf < 51 && tf < rend {
                    let (ba, bl) = first(leave(bi, 8.0));
                    let bend = bl.min(rend);
                    let e: [Entry; 8] = std::array::from_fn(|i| self.lookup.block(add(bi, corner(i))));
                    let e0 = value(e[0]);
                    let same = e0.is_some() && e.iter().all(|x| value(*x) == e0);
                    if !same || e0 == Some(self.iso) {
                        let mut tc = tf;
                        let mut ci = start(tc, 1.0, bi.map(|c| c * 8), bi.map(|c| c * 8 + 7));
                        let mut sc = 0;
                        while sc < 27 && tc < bend {
                            let (ca, cl) = first(leave(ci, 1.0));
                            let cend = cl.min(bend);
                            let c: [f64; 8] = std::array::from_fn(|i| {
                                let v = add(ci, corner(i));
                                let o = [0, 1, 2].map(|a| (v[a] >> 3) - bi[a]);
                                match e[(o[0] + 2 * o[1] + 4 * o[2]) as usize] {
                                    Entry::Constant(x) => x,
                                    Entry::Leaf(n) => {
                                        let l = (v[0] & 7) + 8 * (v[1] & 7) + 64 * (v[2] & 7);
                                        f64::from(self.volume.leaves[n].1[l as usize])
                                    }
                                    Entry::Mixed => unreachable!(),
                                }
                            });
                            let lo = c.iter().copied().fold(f64::INFINITY, f64::min);
                            let hi = c.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                            if lo <= self.iso && self.iso <= hi {
                                let k = coefficients(c);
                                let w = [0, 1, 2].map(|a| q0[a] + tc * d[a] - f64::from(ci[a]));
                                if let Some(root) = first_root(cubic(k, w, d, self.iso), cend - tc) {
                                    let h = [0, 1, 2].map(|a| w[a] + root * d[a]);
                                    let g = [
                                        k[1] + k[4] * h[1] + k[6] * h[2] + k[7] * h[1] * h[2],
                                        k[2] + k[4] * h[0] + k[5] * h[2] + k[7] * h[0] * h[2],
                                        k[3] + k[5] * h[1] + k[6] * h[0] + k[7] * h[0] * h[1],
                                    ];
                                    let len = dot(g, g).sqrt();
                                    let shade = if len > 0.0 {
                                        self.ambient + (1.0 - self.ambient) * dot(g, d).abs() / len
                                    } else {
                                        self.ambient
                                    };
                                    return Some(Hit { t: tc + root, shade });
                                }
                            }
                            tc = cend;
                            ci[ca] += step[ca];
                            if ci[ca] < bi[ca] * 8 || ci[ca] > bi[ca] * 8 + 7 {
                                break;
                            }
                            sc += 1;
                        }
                    }
                    tf = bend;
                    bi[ba] += step[ba];
                    if bi[ba] < ri[ba] * 16 || bi[ba] > ri[ba] * 16 + 15 {
                        break;
                    }
                    sf += 1;
                }
            }
            t = rend;
            ri[ra] += step[ra];
            s += 1;
        }
        None
    }
}

const BASE: [f64; 3] = [0.9, 0.78, 0.47];

fn colour(shade: f64) -> [u8; 3] {
    BASE.map(|b| (255.0 * b * shade).round() as u8)
}

/// The GPU's colour: the f32 shade times the f32 base, to 8 bits as a Unorm target
/// rounds.
fn colour32(shade: f32) -> [u8; 3] {
    BASE.map(|b| (255.0 * (b as f32 * shade)).round() as u8)
}

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    info: String,
}

impl Gpu {
    fn new() -> Self {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter =
            pollster::block_on(instance.request_adapter(&Default::default())).expect("adapter");
        let i = adapter.get_info();
        let info = format!("{:?} {} ({})", i.backend, i.name, i.driver_info);
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).expect("device");
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(include_str!("march.wgsl").into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        Self { device, queue, pipeline, info }
    }

    fn storage(&self, words: &[u32]) -> wgpu::Buffer {
        let mut bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        if bytes.is_empty() {
            bytes.extend([0; 4]);
        }
        self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &bytes,
            usage: wgpu::BufferUsages::STORAGE,
        })
    }
}

/// A volume's buffers on the GPU in one form.
struct Uploaded {
    index: wgpu::Buffer,
    leaves: wgpu::Buffer,
    tiles: wgpu::Buffer,
    extra: wgpu::Buffer,
    /// fine dims (or the hash's capacity in x), fine lo, coarse dims, coarse lo.
    params: [[i32; 3]; 4],
    bytes: u64,
}

/// The keys' terms mixed, then MurmurHash3's finaliser, so that aligned keys spread.
fn hash(k: [u32; 3]) -> u32 {
    let mut h =
        k[0].wrapping_mul(73856093) ^ k[1].wrapping_mul(19349663) ^ k[2].wrapping_mul(83492791);
    h ^= h >> 16;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    h
}

/// Open addressing with linear probing, at most half full; four u32 an entry, the key
/// and its entry. Returns the table and its capacity.
fn hash_table(entries: &[([u32; 3], u32)]) -> (Vec<u32>, u32) {
    let cap = (2 * entries.len()).next_power_of_two().max(2) as u32;
    let mut table = vec![0_u32; 4 * cap as usize];
    for &(k, e) in entries {
        let mut i = hash(k) & (cap - 1);
        while table[4 * i as usize + 3] != 0 {
            i = (i + 1) & (cap - 1);
        }
        let at = 4 * i as usize;
        table[at..at + 4].copy_from_slice(&[k[0], k[1], k[2], e]);
    }
    (table, cap)
}

const TILE: u32 = 0x8000_0000;
const SUB: u32 = 0x4000_0000;

fn key(o: [i32; 3]) -> [u32; 3] {
    o.map(|c| c as u32)
}

fn tile128(v: &Volume, n: usize) -> u32 {
    TILE | (v.tiles8.len() + n) as u32
}

/// Form a: a dense table of blocks (`dense`) and one of regions, 1 for a mixed one.
fn form_a(v: &Volume, limit: u64) -> Option<(Vec<u32>, Vec<u32>, [[i32; 3]; 4])> {
    let fine = dense(v, limit)?;
    let (lo, hi) = v.bounds();
    let clo = lo.map(|c| c >> 7);
    let cdims = [0, 1, 2].map(|a| ((hi[a] + 127) >> 7) - clo[a]);
    let mut coarse = vec![0_u32; (cdims[0] * cdims[1] * cdims[2]) as usize];
    let at = |r: [i32; 3]| {
        let i = [0, 1, 2].map(|a| (r[a] >> 7) - clo[a]);
        (i[0] + cdims[0] * (i[1] + cdims[1] * i[2])) as usize
    };
    for r in mixed_regions(v) {
        coarse[at(r)] = 1;
    }
    for (n, t) in v.tiles128.iter().enumerate() {
        coarse[at(t.0)] = tile128(v, n);
    }
    Some((fine.table, coarse, [fine.dims, fine.lo, cdims, clo]))
}

/// Form c: one hash of blocks by origin, tiles of 128 by origin with bit 0 set, and mixed
/// regions by origin with bit 1 set.
fn form_c(v: &Volume) -> (Vec<u32>, [[i32; 3]; 4]) {
    let mut entries = Vec::new();
    for (n, l) in v.leaves.iter().enumerate() {
        entries.push((key(l.0), 1 + n as u32));
    }
    for (n, t) in v.tiles8.iter().enumerate() {
        entries.push((key(t.0), TILE | n as u32));
    }
    for (n, t) in v.tiles128.iter().enumerate() {
        let mut k = key(t.0);
        k[0] |= 1;
        entries.push((k, tile128(v, n)));
    }
    for r in mixed_regions(v) {
        let mut k = key(r);
        k[0] |= 2;
        entries.push((k, 1));
    }
    let (table, cap) = hash_table(&entries);
    (table, [[cap as i32, 0, 0], [0; 3], [0; 3], [0; 3]])
}

/// Form d: a hash of regions by origin, each a tile of 128 or one of the dense tables of
/// its 16^3 blocks.
fn form_d(v: &Volume) -> (Vec<u32>, Vec<u32>, [[i32; 3]; 4]) {
    let regions = mixed_regions(v);
    let place: HashMap<[i32; 3], usize> = regions.iter().enumerate().map(|(n, r)| (*r, n)).collect();
    let mut subs = vec![0_u32; 4096 * regions.len()];
    let mut set = |o: [i32; 3], e: u32| {
        let n = place[&o.map(|c| c & !127)];
        let l = o.map(|c| (c >> 3) & 15);
        subs[4096 * n + (l[0] + 16 * l[1] + 256 * l[2]) as usize] = e;
    };
    for (n, t) in v.tiles8.iter().enumerate() {
        set(t.0, TILE | n as u32);
    }
    for (n, l) in v.leaves.iter().enumerate() {
        set(l.0, 1 + n as u32);
    }
    let mut entries: Vec<([u32; 3], u32)> =
        regions.iter().enumerate().map(|(n, r)| (key(*r), SUB | n as u32)).collect();
    for (n, t) in v.tiles128.iter().enumerate() {
        entries.push((key(t.0), tile128(v, n)));
    }
    let (table, cap) = hash_table(&entries);
    (table, subs, [[cap as i32, 0, 0], [0; 3], [0; 3], [0; 3]])
}

fn upload(gpu: &Gpu, v: &Volume, form: u32) -> Option<Uploaded> {
    let leaf_words: Vec<u32> =
        v.leaves.iter().flat_map(|l| l.1.iter().map(|x| x.to_bits())).collect();
    let tile_words: Vec<u32> = v.tile_values().iter().map(|x| x.to_bits()).collect();
    let limit = gpu.device.limits().max_storage_buffer_binding_size;
    let (index, extra, params) = match form {
        0 => form_a(v, limit)?,
        2 => {
            let (table, params) = form_c(v);
            (table, Vec::new(), params)
        }
        _ => form_d(v),
    };
    if [&leaf_words, &index, &extra].iter().any(|b| b.len() as u64 * 4 > limit) {
        return None;
    }
    let bytes = 4 * (index.len() + leaf_words.len() + tile_words.len() + extra.len()) as u64;
    Some(Uploaded {
        index: gpu.storage(&index),
        leaves: gpu.storage(&leaf_words),
        tiles: gpu.storage(&tile_words),
        extra: gpu.storage(&extra),
        params,
        bytes,
    })
}

/// What `SPIKE_ISO_SHIFT` adds to iso on the GPU alone, to show the comparison fails.
fn shift() -> f64 {
    std::env::var("SPIKE_ISO_SHIFT").map_or(0.0, |s| s.parse().unwrap())
}

/// The march on the GPU: (hit, t, shade, -) a pixel, rows from the top, and the time of
/// the dispatch with its read-back.
fn draw(
    gpu: &Gpu,
    up: &Uploaded,
    scene: &Scene,
    cam: &Camera,
    form: u32,
    size: (u32, u32),
) -> (Vec<[f32; 4]>, f64) {
    let (w, h) = size;
    let f = |v: V3| [v[0] as f32, v[1] as f32, v[2] as f32, 0.0];
    // The base: the focal point rounded to a multiple of 128, positions taken from it in f64.
    let base = cam.focal.map(|c| ((c / 128.0).round() as i32) * 128);
    let rel = |v: V3| [0, 1, 2].map(|a| v[a] - f64::from(base[a]));
    let mut words: Vec<u32> = Vec::new();
    for v in [rel(cam.focal), cam.right, cam.up, cam.dir, rel(scene.box_lo), rel(scene.box_hi), BASE] {
        words.extend(f(v).map(f32::to_bits));
    }
    words.extend(
        [(scene.iso + shift()) as f32, scene.volume.background, scene.ambient as f32, 0.0]
            .map(f32::to_bits),
    );
    for q in up.params {
        words.extend([q[0], q[1], q[2], 0].map(|c| c as u32));
    }
    words.extend([w, h, scene.volume.leaves.len() as u32, form]);
    words.extend([scene.steps, 0, 0, 0]);
    words.extend([base[0], base[1], base[2], 0].map(|c| c as u32));
    let bytes: Vec<u8> = words.iter().flat_map(|x| x.to_le_bytes()).collect();
    let device = &gpu.device;
    let params = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: &bytes,
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let size_bytes = u64::from(w) * u64::from(h) * 16;
    let out = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: size_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let read = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: size_bytes,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let layout = gpu.pipeline.get_bind_group_layout(0);
    let entries: Vec<wgpu::BindGroupEntry> = [&params, &up.index, &up.leaves, &up.tiles, &up.extra, &out]
        .iter()
        .enumerate()
        .map(|(i, b)| wgpu::BindGroupEntry { binding: i as u32, resource: b.as_entire_binding() })
        .collect();
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &layout,
        entries: &entries,
    });
    let start = Instant::now();
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&gpu.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
    }
    encoder.copy_buffer_to_buffer(&out, 0, &read, 0, size_bytes);
    gpu.queue.submit([encoder.finish()]);
    read.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("map"));
    device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
    let data = read.slice(..).get_mapped_range().expect("range");
    let pixels: Vec<[f32; 4]> = data
        .as_chunks::<16>()
        .0
        .iter()
        .map(|c| {
            let g = |i: usize| f32::from_le_bytes(c[4 * i..4 * i + 4].try_into().unwrap());
            [g(0), g(1), g(2), g(3)]
        })
        .collect();
    let ms = start.elapsed().as_secs_f64() * 1e3;
    drop(data);
    read.unmap();
    (pixels, ms)
}

/// The image coordinates of a pixel centre moved by (dx, dy) pixels.
fn ndc(x: u32, y: u32, dx: f64, dy: f64, size: (u32, u32)) -> (f64, f64) {
    let (w, h) = (f64::from(size.0), f64::from(size.1));
    (2.0 * (f64::from(x) + 0.5 + dx) / w - 1.0, 1.0 - 2.0 * (f64::from(y) + 0.5 + dy) / h)
}

#[derive(Default, Debug)]
struct Stats {
    pixels: usize,
    hits: usize,
    /// Coverage differing at a centre within 1/256 px of a silhouette: either may be drawn.
    coverage_open: usize,
    /// Coverage differing elsewhere, with the first few.
    coverage_beyond: Vec<(u32, u32, Option<f64>, f32)>,
    /// Where both hit and the first hit's distance does not jump within 1/256 px.
    depth_max: f64,
    depth_over: [usize; 4], // over 1e-4, 1e-3, 1e-2, 1e-1 voxels
    depth_open: usize,
    colour_off: [usize; 3], // 0, 1, 2 or more in the worst channel
    colour_worst: Vec<(u32, u32, [u8; 3], [u8; 3], f64)>,
}

fn compare(scene: &Scene, cam: &Camera, gpu: &[[f32; 4]], size: (u32, u32)) -> Stats {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let rows: Vec<u32> = (0..size.1).collect();
    let parts: Vec<Stats> = std::thread::scope(|s| {
        let handles: Vec<_> = rows
            .chunks(rows.len().div_ceil(threads))
            .map(|chunk| s.spawn(move || compare_rows(scene, cam, gpu, size, chunk)))
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut all = Stats::default();
    for p in parts {
        all.pixels += p.pixels;
        all.hits += p.hits;
        all.coverage_open += p.coverage_open;
        all.coverage_beyond.extend(p.coverage_beyond);
        all.depth_max = all.depth_max.max(p.depth_max);
        all.depth_open += p.depth_open;
        for i in 0..4 {
            all.depth_over[i] += p.depth_over[i];
        }
        for i in 0..3 {
            all.colour_off[i] += p.colour_off[i];
        }
        all.colour_worst.extend(p.colour_worst);
    }
    all.colour_worst.sort_by(|a, b| {
        let m = |c: &(u32, u32, [u8; 3], [u8; 3], f64)| {
            (0..3).map(|i| c.2[i].abs_diff(c.3[i])).max().unwrap()
        };
        m(b).cmp(&m(a))
    });
    all.colour_worst.truncate(5);
    all
}

fn compare_rows(
    scene: &Scene,
    cam: &Camera,
    gpu: &[[f32; 4]],
    size: (u32, u32),
    rows: &[u32],
) -> Stats {
    let mut st = Stats::default();
    let e = 1.0 / 256.0;
    let offsets = [(e, 0.0), (-e, 0.0), (0.0, e), (0.0, -e)];
    for &y in rows {
        for x in 0..size.0 {
            st.pixels += 1;
            let g = gpu[(y * size.0 + x) as usize];
            let (nx, ny) = ndc(x, y, 0.0, 0.0, size);
            let r = scene.march(cam, nx, ny);
            let around = || {
                offsets.map(|(dx, dy)| {
                    let (nx, ny) = ndc(x, y, dx, dy, size);
                    scene.march(cam, nx, ny)
                })
            };
            let ghit = g[0] > 0.5;
            if r.is_some() {
                st.hits += 1;
            }
            match (r, ghit) {
                (Some(r), true) => {
                    let dt = (f64::from(g[1]) - r.t).abs();
                    let jumps = || around().iter().any(|o| o.is_none_or(|o| (o.t - r.t).abs() > 0.05));
                    if dt > 1e-2 && jumps() {
                        st.depth_open += 1;
                        continue;
                    }
                    if dt > 1e-1 && st.colour_worst.len() < 1000 {
                        let flips: Vec<f64> = [1e-7, 1e-6, 1e-5, 1e-4, 1e-3]
                            .into_iter()
                            .filter(|&e| {
                                [-e, e].iter().any(|&s| {
                                    let moved = Scene { iso: scene.iso + s, ..*scene };
                                    moved.march(cam, nx, ny).is_none_or(|m| (m.t - r.t).abs() > 1e-2)
                                })
                            })
                            .collect();
                        println!("      jump at ({x}, {y}): f64 t {:.4}, f32 t {:.4}, iso moved by these flips f64's: {flips:?}", r.t, g[1]);
                    }
                    st.depth_max = st.depth_max.max(dt);
                    for (i, lim) in [1e-4, 1e-3, 1e-2, 1e-1].iter().enumerate() {
                        st.depth_over[i] += usize::from(dt > *lim);
                    }
                    let (want, got) = (colour(r.shade), colour32(g[2]));
                    let off = (0..3).map(|i| want[i].abs_diff(got[i])).max().unwrap();
                    st.colour_off[usize::from(off).min(2)] += 1;
                    if off >= 2 {
                        st.colour_worst.push((x, y, want, got, r.shade));
                    }
                }
                (None, false) => {}
                _ => {
                    if around().iter().any(|o| o.is_some() != r.is_some()) {
                        st.coverage_open += 1;
                    } else if st.coverage_beyond.len() < 1000 {
                        st.coverage_beyond.push((x, y, r.map(|h| h.t), g[1]));
                    }
                }
            }
        }
    }
    st
}

/// The SDF of a sphere to brodo's narrow-band convention (its docs/formats.md, section
/// 5), voxel size 1: leaves where a voxel lies within `band` of the surface, values
/// clamped to +-band; inside, tiles of -band, of edge 128 where a whole lower node's
/// region is inside, else 8; outside, the background +band.
fn sphere(centre: V3, radius: f64, band: f64) -> Volume {
    let mut v = Volume { background: band as f32, leaves: vec![], tiles8: vec![], tiles128: vec![] };
    let dist = |p: V3| dot(sub(p, centre), sub(p, centre)).sqrt() - radius;
    let reach = radius + band + 16.0;
    let lo = centre.map(|c| (((c - reach) / 128.0).floor() as i32) * 128);
    let hi = centre.map(|c| (((c + reach) / 128.0).ceil() as i32) * 128);
    let mut z = lo[2];
    while z < hi[2] {
        let mut y = lo[1];
        while y < hi[1] {
            let mut x = lo[0];
            while x < hi[0] {
                let mid = [x, y, z].map(|c| f64::from(c) + 64.0);
                if dist(mid) + 64.0 * 3_f64.sqrt() < -band {
                    v.tiles128.push(([x, y, z], -band as f32));
                } else if dist(mid) - 64.0 * 3_f64.sqrt() < band {
                    for bz in 0..16 {
                        for by in 0..16 {
                            for bx in 0..16 {
                                sphere_block(&mut v, [x + 8 * bx, y + 8 * by, z + 8 * bz], &dist, band);
                            }
                        }
                    }
                }
                x += 128;
            }
            y += 128;
        }
        z += 128;
    }
    v.sort();
    v
}

fn sphere_block(v: &mut Volume, o: [i32; 3], dist: &impl Fn(V3) -> f64, band: f64) {
    let mid = o.map(|c| f64::from(c) + 4.0);
    let dc = dist(mid);
    if dc - 7.0 > band {
        return;
    }
    if dc + 7.0 < -band {
        v.tiles8.push((o, -band as f32));
        return;
    }
    let mut values = Vec::with_capacity(512);
    let mut near = false;
    let mut inside = true;
    for z in 0..8 {
        for y in 0..8 {
            for x in 0..8 {
                let d = dist([o[0] + x, o[1] + y, o[2] + z].map(|c| f64::from(c) + 0.5));
                near |= d.abs() < band;
                inside &= d <= -band;
                values.push(d.clamp(-band, band) as f32);
            }
        }
    }
    if near {
        v.leaves.push((o, values));
    } else if inside {
        v.tiles8.push((o, -band as f32));
    }
}

/// A SplitMix64.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 11) as f64 / (1_u64 << 53) as f64
    }
}

/// Blocks of every kind side by side in 128^3: leaves of a smooth field each offset by a
/// random amount, so the field jumps between them; tiles of +-0.5; the background 0.7;
/// and one tile of edge 128 beside them.
fn blocks(seed: u64) -> Volume {
    let mut rng = Rng(seed);
    let mut v = Volume { background: 0.7, leaves: vec![], tiles8: vec![], tiles128: vec![] };
    for bz in 0..16 {
        for by in 0..16 {
            for bx in 0..16 {
                let o = [8 * bx, 8 * by, 8 * bz];
                let r = rng.next();
                if r < 0.3 {
                    let offset = 0.6 * rng.next() - 0.3;
                    let mut values = Vec::with_capacity(512);
                    for z in 0..8 {
                        for y in 0..8 {
                            for x in 0..8 {
                                let p = [o[0] + x, o[1] + y, o[2] + z].map(f64::from);
                                let f = (p[0] / 5.0).sin() * (p[1] / 7.0).sin() * (p[2] / 6.0).sin();
                                values.push((0.8 * f + offset) as f32);
                            }
                        }
                    }
                    v.leaves.push((o, values));
                } else if r < 0.5 {
                    v.tiles8.push((o, if rng.next() < 0.5 { -0.5 } else { 0.5 }));
                }
            }
        }
    }
    v.tiles128.push(([128, 0, 0], -0.4));
    v.sort();
    v
}

fn report(name: &str, v: &Volume) {
    let leaf_bytes = v.leaves.len() as u64 * 2048;
    println!(
        "volume {name}: {} leaves, {} tiles of 8, {} of 128; leaf values {:.1} MiB; dense table {:.2} MiB; sorted keys {:.2} MiB",
        v.leaves.len(),
        v.tiles8.len(),
        v.tiles128.len(),
        leaf_bytes as f64 / 1048576.0,
        dense_bytes(v) as f64 / 1048576.0,
        (12 * (v.leaves.len() + v.tiles8.len() + v.tiles128.len())) as f64 / 1048576.0,
    );
}

fn main() {
    let gpu = Gpu::new();
    println!("adapter: {}", gpu.info);
    println!("limit: {} bytes a storage binding", gpu.device.limits().max_storage_buffer_binding_size);
    let size = (256_u32, 256_u32);
    let aspect = 1.0;
    let only_time = std::env::args().any(|a| a == "--time-only");

    let small = sphere([100.3, 50.7, -20.2], 40.0, 3.0);
    let mixed = blocks(7);
    let large = sphere([0.25, 0.5, 0.75], 380.0, 3.0);
    let mut spread = sphere([0.0, 0.0, 0.0], 40.0, 3.0);
    let far = sphere([20000.0, 20000.0, 20000.0], 40.0, 3.0);
    spread.leaves.extend(far.leaves);
    spread.tiles8.extend(far.tiles8);
    spread.tiles128.extend(far.tiles128);
    spread.sort();
    for (name, v) in [("small", &small), ("mixed", &mixed), ("large", &large), ("spread", &spread)] {
        report(name, v);
    }

    type ViewSpec = (V3, V3, V3, f64);
    let cases: Vec<(&str, &Volume, f64, Vec<ViewSpec>)> = vec![
        (
            "small",
            &small,
            0.0,
            vec![
                ([100.3, 50.7, -20.2], [103.3, 52.7, -15.2], [0.0, 1.0, 0.0], 52.0),
                ([100.3, 50.7, -20.2], [100.3, 50.7, 0.0], [0.0, 1.0, 0.0], 52.0),
                ([100.3, 50.7, -20.2], [96.3, 51.7, -22.2], [0.1, 1.0, 0.2], 30.0),
            ],
        ),
        (
            "mixed",
            &mixed,
            0.0,
            vec![
                ([128.0, 64.0, 64.0], [131.0, 66.0, 69.0], [0.0, 1.0, 0.0], 140.0),
                ([64.0, 64.0, 64.0], [60.0, 61.0, 66.0], [0.0, 0.0, 1.0], 40.0),
                ([128.0, 64.0, 64.0], [128.0, 64.0, 70.0], [0.0, 1.0, 0.0], 130.0),
            ],
        ),
        (
            "large",
            &large,
            0.0,
            vec![([0.25, 0.5, 0.75], [3.0, 2.0, 5.0], [0.0, 1.0, 0.0], 480.0)],
        ),
        (
            "spread",
            &spread,
            0.0,
            vec![
                ([0.0, 0.0, 0.0], [3.0, 2.0, 5.0], [0.0, 1.0, 0.0], 52.0),
                ([20000.0; 3], [20003.0, 20002.0, 20005.0], [0.0, 1.0, 0.0], 52.0),
            ],
        ),
    ];
    for (name, v, iso, views) in &cases {
        let lookup = Lookup::new(v);
        let scene = Scene::new(v, &lookup, *iso);
        for form in [0, 2, 3] {
            let Some(up) = upload(&gpu, v, form) else {
                println!("{name} form {form}: refused, over the binding limit");
                continue;
            };
            println!("{name} form {}: {:.2} MiB on the GPU", ["a dense", "", "c hashed", "d regions"][form as usize], up.bytes as f64 / 1048576.0);
            for (i, &(focal, position, upv, scale)) in views.iter().enumerate() {
                let cam = Camera::new(focal, position, upv, scale, aspect);
                let (pixels, _) = draw(&gpu, &up, &scene, &cam, form, size);
                let hits = pixels.iter().filter(|p| p[0] > 0.5).count();
                assert!(hits > 1000, "{name} view {i}: {hits} pixels hit, too few to measure");
                let mut times: Vec<f64> = (0..21).map(|_| draw(&gpu, &up, &scene, &cam, form, size).1).collect();
                times.sort_by(f64::total_cmp);
                println!(
                    "  view {i}: {hits} hit; draw with read-back fastest {:.2} ms, median {:.2} ms",
                    times[0], times[10]
                );
                let a_refused = dense_bytes(v) > gpu.device.limits().max_storage_buffer_binding_size;
                if !only_time && (form == 0 || (form == 3 && a_refused)) {
                    let st = compare(&scene, &cam, &pixels, size);
                    println!("    {st:?}");
                }
                if form > 0 && !only_time {
                    if let Some(dup) = (!a_refused).then(|| upload(&gpu, v, 0)).flatten() {
                        let (a, _) = draw(&gpu, &dup, &scene, &cam, 0, size);
                        let same = a.iter().zip(&pixels).filter(|(x, y)| x != y).count();
                        println!("    this form against form a: {same} pixels differ");
                    }
                }
            }
        }
    }
}
