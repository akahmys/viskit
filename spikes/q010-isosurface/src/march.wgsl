// Positions are taken from `origin`, so that f32 holds them finely wherever the volume
// lies; indices add it back, exactly, when regions and blocks are looked up.
// The march in f32, as `Scene::march` in main.rs walks in f64: regions of 128 voxels,
// then blocks of 8, then cells between voxel centres, each walk started afresh at the
// distance its parent reached, its boundaries computed from indices, never accumulated.
// A region or block whose corners are all one value other than iso is passed over.

struct Params {
    focal: vec4<f32>,
    right: vec4<f32>,
    up: vec4<f32>,
    dir: vec4<f32>,
    box_lo: vec4<f32>,
    box_hi: vec4<f32>,
    base: vec4<f32>,
    values: vec4<f32>,     // iso, background, ambient, -
    fine: vec4<i32>,       // form a: the block table's dims; forms c and d: x the hash's capacity
    fine_lo: vec4<i32>,
    coarse: vec4<i32>,     // form a: the region table's dims
    coarse_lo: vec4<i32>,
    counts: vec4<u32>,     // width, height, leaves, form (0 a dense, 2 c hashed, 3 d regions)
    counts2: vec4<u32>,    // the most region steps, -
    origin: vec4<i32>,     // a multiple of 128 near the focal point, which positions are taken from
};

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage, read> index: array<u32>;   // a: blocks; c, d: the hash
@group(0) @binding(2) var<storage, read> leaves: array<f32>;
@group(0) @binding(3) var<storage, read> tiles: array<f32>;
@group(0) @binding(4) var<storage, read> extra: array<u32>;   // a: regions; d: sub-tables
@group(0) @binding(5) var<storage, read_write> out: array<vec4<f32>>;

const TILE: u32 = 0x80000000u;
const SUB: u32 = 0x40000000u;

fn local(v: vec3<i32>) -> u32 {
    return u32((v.x & 7) + 8 * (v.y & 7) + 64 * (v.z & 7));
}

// The keys' terms mixed, then MurmurHash3's finaliser, so that aligned keys spread.
fn hash(k: vec3<u32>) -> u32 {
    var h = (k.x * 73856093u) ^ (k.y * 19349663u) ^ (k.z * 83492791u);
    h ^= h >> 16u;
    h *= 0x85ebca6bu;
    h ^= h >> 13u;
    h *= 0xc2b2ae35u;
    h ^= h >> 16u;
    return h;
}

fn probe(k: vec3<u32>) -> u32 {
    let mask = u32(p.fine.x) - 1u;
    var i = hash(k) & mask;
    loop {
        let e = index[4u * i + 3u];
        if e == 0u { return 0u; }
        if index[4u * i] == k.x && index[4u * i + 1u] == k.y && index[4u * i + 2u] == k.z {
            return e;
        }
        i = (i + 1u) & mask;
    }
    return 0u;
}

fn inside(r: vec3<i32>, dims: vec3<i32>) -> bool {
    return all(r >= vec3<i32>(0)) && all(r < dims);
}

// A region of 128: 0 the background, TILE | n a tile, anything else mixed.
fn region(rel: vec3<i32>) -> u32 {
    let r = rel + (p.origin.xyz >> vec3<u32>(7u));
    let form = p.counts.w;
    if form == 0u {
        let i = r - p.coarse_lo.xyz;
        if !inside(i, p.coarse.xyz) { return 0u; }
        return extra[u32(i.x + p.coarse.x * (i.y + p.coarse.y * i.z))];
    }
    let k = bitcast<vec3<u32>>(r * 128);
    if form == 2u {
        let t = probe(k | vec3<u32>(1u, 0u, 0u));
        if t != 0u { return t; }
        if probe(k | vec3<u32>(2u, 0u, 0u)) != 0u { return 1u; }
        return 0u;
    }
    return probe(k);
}

// A block of 8: 0 the background, TILE | n a tile, 1 + n leaf n.
fn block(rel: vec3<i32>) -> u32 {
    let b = rel + (p.origin.xyz >> vec3<u32>(3u));
    let form = p.counts.w;
    if form == 0u {
        let i = b - p.fine_lo.xyz;
        if !inside(i, p.fine.xyz) { return 0u; }
        return index[u32(i.x + p.fine.x * (i.y + p.fine.y * i.z))];
    }
    if form == 2u {
        let e = probe(bitcast<vec3<u32>>(b * 8));
        if e != 0u { return e; }
        return probe(bitcast<vec3<u32>>((b * 8) & vec3<i32>(~127)) | vec3<u32>(1u, 0u, 0u));
    }
    let e = probe(bitcast<vec3<u32>>((b >> vec3<u32>(4u)) * 128));
    if (e & SUB) != 0u {
        let l = b & vec3<i32>(15);
        return extra[(e & ~SUB) * 4096u + u32(l.x + 16 * l.y + 256 * l.z)];
    }
    return e;
}

fn constant(e: u32) -> f32 {
    if e == 0u { return p.values.y; }
    return tiles[e & ~TILE];
}

fn is_constant(e: u32) -> bool {
    return e == 0u || (e & TILE) != 0u;
}

fn coefficients(c: array<f32, 8>) -> array<f32, 8> {
    return array<f32, 8>(
        c[0], c[1] - c[0], c[2] - c[0], c[4] - c[0],
        c[3] - c[2] - c[1] + c[0],
        c[6] - c[4] - c[2] + c[0],
        c[5] - c[4] - c[1] + c[0],
        c[7] - c[6] - c[5] - c[3] + c[1] + c[4] + c[2] - c[0],
    );
}

fn cubic(k: array<f32, 8>, w: vec3<f32>, d: vec3<f32>, iso: f32) -> vec4<f32> {
    let x = w.x;
    let y = w.y;
    let z = w.z;
    return vec4<f32>(
        k[7] * d.x * d.y * d.z,
        k[4] * d.x * d.y + k[5] * d.y * d.z + k[6] * d.x * d.z
            + k[7] * (x * d.y * d.z + y * d.x * d.z + z * d.x * d.y),
        k[1] * d.x + k[2] * d.y + k[3] * d.z + k[4] * (x * d.y + y * d.x)
            + k[5] * (y * d.z + z * d.y) + k[6] * (x * d.z + z * d.x)
            + k[7] * (x * y * d.z + x * z * d.y + y * z * d.x),
        k[0] + k[1] * x + k[2] * y + k[3] * z + k[4] * x * y + k[5] * y * z + k[6] * x * z
            + k[7] * x * y * z - iso,
    );
}

fn eval(c: vec4<f32>, t: f32) -> f32 {
    return ((c.x * t + c.y) * t + c.z) * t + c.w;
}

fn first_root(c: vec4<f32>, h: f32) -> f32 {
    var cuts = array<f32, 4>(0.0, h, h, h);
    var n = 1u;
    let qa = 3.0 * c.x;
    let qb = 2.0 * c.y;
    let qc = c.z;
    var r = array<f32, 2>(-1.0, -1.0);
    if abs(qa) > 0.0 {
        let disc = qb * qb - 4.0 * qa * qc;
        if disc >= 0.0 {
            // The stable form: no difference of nearly equal numbers.
            let q = -0.5 * (qb + select(-1.0, 1.0, qb >= 0.0) * sqrt(disc));
            let r1 = q / qa;
            var r2 = r1;
            if q != 0.0 { r2 = qc / q; }
            r = array<f32, 2>(min(r1, r2), max(r1, r2));
        }
    } else if abs(qb) > 0.0 {
        r = array<f32, 2>(-qc / qb, -1.0);
    }
    for (var i = 0u; i < 2u; i++) {
        if r[i] > 0.0 && r[i] < h { cuts[n] = r[i]; n++; }
    }
    cuts[n] = h;
    for (var i = 0u; i < n; i++) {
        var a = cuts[i];
        var b = cuts[i + 1u];
        let fa = eval(c, a);
        if fa == 0.0 { return a; }
        let fb = eval(c, b);
        if (fa < 0.0) != (fb < 0.0) || fb == 0.0 {
            let sa = fa < 0.0;
            for (var j = 0; j < 30; j++) {
                let m = 0.5 * (a + b);
                if (eval(c, m) < 0.0) == sa { a = m; } else { b = m; }
            }
            return 0.5 * (a + b);
        }
    }
    return -1.0;
}

var<private> q0: vec3<f32>;
var<private> d: vec3<f32>;

// The distance at which the ray leaves box `i` of edge `e` along axis `a`.
fn leave(i: vec3<i32>, e: f32, a: i32) -> f32 {
    if d[a] > 0.0 { return (e * f32(i[a] + 1) - q0[a]) / d[a]; }
    if d[a] < 0.0 { return (e * f32(i[a]) - q0[a]) / d[a]; }
    return 1e30;
}

fn leaving(i: vec3<i32>, e: f32) -> vec3<f32> {
    return vec3<f32>(leave(i, e, 0), leave(i, e, 1), leave(i, e, 2));
}

// The box of edge `e` holding the ray at `t`, kept within [lo, hi].
fn start(t: f32, e: f32, lo: vec3<i32>, hi: vec3<i32>) -> vec3<i32> {
    return clamp(vec3<i32>(floor((q0 + t * d) / e)), lo, hi);
}

// The axis the ray leaves by first, and the distance.
fn first(l: vec3<f32>) -> vec2<f32> {
    if l.x <= l.y && l.x <= l.z { return vec2<f32>(0.0, l.x); }
    if l.y <= l.z { return vec2<f32>(1.0, l.y); }
    return vec2<f32>(2.0, l.z);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let width = p.counts.x;
    let height = p.counts.y;
    if id.x >= width || id.y >= height { return; }
    let nx = 2.0 * (f32(id.x) + 0.5) / f32(width) - 1.0;
    let ny = 1.0 - 2.0 * (f32(id.y) + 0.5) / f32(height);
    let origin = p.focal.xyz + nx * p.right.xyz + ny * p.up.xyz;
    d = p.dir.xyz;
    q0 = origin - vec3<f32>(0.5);
    let iso = p.values.x;
    out[id.y * width + id.x] = vec4<f32>(0.0);

    var enter = -1e30;
    var exit = 1e30;
    for (var a = 0; a < 3; a++) {
        if d[a] != 0.0 {
            let t1 = (p.box_lo[a] - q0[a]) / d[a];
            let t2 = (p.box_hi[a] - q0[a]) / d[a];
            enter = max(enter, min(t1, t2));
            exit = min(exit, max(t1, t2));
        } else if q0[a] < p.box_lo[a] || q0[a] > p.box_hi[a] {
            exit = -1e30;
        }
    }
    if enter >= exit { return; }
    let step = vec3<i32>(sign(d));
    let rlo = vec3<i32>(floor(p.box_lo.xyz / 128.0));
    let rhi = vec3<i32>(floor(p.box_hi.xyz / 128.0));
    var t = enter;
    var ri = start(t, 128.0, rlo, rhi);
    for (var s = 0u; s < p.counts2.x && t < exit; s++) {
        let rl = first(leaving(ri, 128.0));
        let rend = min(rl.y, exit);
        // Passed over when the eight regions its cells' corners lie in are one value.
        var skip = true;
        let r0 = region(ri);
        if !is_constant(r0) || constant(r0) == iso { skip = false; }
        for (var i = 1; i < 8 && skip; i++) {
            let e = region(ri + vec3<i32>(i & 1, (i >> 1u) & 1, (i >> 2u) & 1));
            if !is_constant(e) || constant(e) != constant(r0) { skip = false; }
        }
        if !skip {
            var tf = t;
            var bi = start(tf, 8.0, ri * 16, ri * 16 + vec3<i32>(15));
            for (var sf = 0; sf < 51 && tf < rend; sf++) {
                let bl = first(leaving(bi, 8.0));
                let bend = min(bl.y, rend);
                var e: array<u32, 8>;
                var same = true;
                for (var i = 0; i < 8; i++) {
                    e[i] = block(bi + vec3<i32>(i & 1, (i >> 1u) & 1, (i >> 2u) & 1));
                    if !is_constant(e[i]) || constant(e[i]) != constant(e[0]) { same = false; }
                }
                if !same || constant(e[0]) == iso {
                    var tc = tf;
                    var ci = start(tc, 1.0, bi * 8, bi * 8 + vec3<i32>(7));
                    for (var sc = 0; sc < 27 && tc < bend; sc++) {
                        let cl = first(leaving(ci, 1.0));
                        let cend = min(cl.y, bend);
                        var c: array<f32, 8>;
                        var lo = 1e30;
                        var hi = -1e30;
                        for (var i = 0; i < 8; i++) {
                            let v = ci + vec3<i32>(i & 1, (i >> 1u) & 1, (i >> 2u) & 1);
                            let o = (v >> vec3<u32>(3u)) - bi;
                            let ent = e[o.x + 2 * o.y + 4 * o.z];
                            var x = 0.0;
                            if is_constant(ent) { x = constant(ent); } else { x = leaves[(ent - 1u) * 512u + local(v)]; }
                            c[i] = x;
                            lo = min(lo, x);
                            hi = max(hi, x);
                        }
                        if lo <= iso && iso <= hi {
                            let k = coefficients(c);
                            let w = q0 + tc * d - vec3<f32>(ci);
                            let root = first_root(cubic(k, w, d, iso), cend - tc);
                            if root >= 0.0 {
                                let h = w + root * d;
                                let g = vec3<f32>(
                                    k[1] + k[4] * h.y + k[6] * h.z + k[7] * h.y * h.z,
                                    k[2] + k[4] * h.x + k[5] * h.z + k[7] * h.x * h.z,
                                    k[3] + k[5] * h.y + k[6] * h.x + k[7] * h.x * h.y,
                                );
                                let len = length(g);
                                var shade = p.values.z;
                                if len > 0.0 { shade = p.values.z + (1.0 - p.values.z) * abs(dot(g, d)) / len; }
                                out[id.y * width + id.x] = vec4<f32>(1.0, tc + root, shade, 0.0);
                                return;
                            }
                        }
                        tc = cend;
                        let a = i32(cl.x);
                        ci[a] += step[a];
                        if ci[a] < bi[a] * 8 || ci[a] > bi[a] * 8 + 7 { break; }
                    }
                }
                tf = bend;
                let a = i32(bl.x);
                bi[a] += step[a];
                if bi[a] < ri[a] * 16 || bi[a] > ri[a] * 16 + 15 { break; }
            }
        }
        t = rend;
        let a = i32(rl.x);
        ri[a] += step[a];
    }
}
