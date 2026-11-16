// The isosurface of a sparse volume, ray marched at each pixel centre (ADR-0026 point 4).
//
// The field is the trilinear interpolation between voxel centres, voxel v at v + 1/2, so
// positions here are taken less 1/2: cell c, between the centres of voxels c and c + 1,
// spans [c, c + 1]. Positions are also taken from `origin`, a multiple of 128 near the
// focal point, so that f32 holds them finely wherever the volume lies; integer indices add
// it back exactly when regions and blocks are looked up.
//
// The march walks regions of 128 voxels, then blocks of 8, then cells, each walk started
// afresh at the distance its parent reached, its boundaries computed from indices, never
// accumulated. A region or block whose cells' corners are all one value other than iso is
// passed over. In a cell whose corners straddle iso, the field along the ray is a cubic;
// its first root is found by cutting the cell's span where the derivative is zero, by the
// stable quadratic, and bisecting.

struct Params {
    focal: vec4<f32>,     // the focal point, from origin, less 1/2
    right: vec4<f32>,     // half the image's width, along its right
    up: vec4<f32>,        // half its height, up it
    dir: vec4<f32>,       // the direction of projection
    box_lo: vec4<f32>,    // the cells a crossing may lie in, from origin, less 1/2
    box_hi: vec4<f32>,
    values: vec4<f32>,    // iso, the background, the ambient weight, -
    colour: vec4<f32>,    // the surface's colour, 0 to 1
    depth: vec4<f32>,     // a distance t along the ray is at depth (t + x) * y; -, -
    counts: vec4<u32>,    // the image's width and height, the hash's entries, the most regions
    origin: vec4<i32>,
};

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage, read> hash: array<u32>;
@group(0) @binding(2) var<storage, read> blocks: array<u32>;
@group(0) @binding(3) var<storage, read> leaves: array<f32>;
@group(0) @binding(4) var<storage, read> tiles: array<f32>;

const TILE: u32 = 0x80000000u;
const SUB: u32 = 0x40000000u;

// One triangle over the whole image.
@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

struct Out {
    @location(0) colour: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

@fragment
fn fs(@builtin(position) at: vec4<f32>) -> Out {
    let nx = 2.0 * at.x / f32(p.counts.x) - 1.0;
    let ny = 1.0 - 2.0 * at.y / f32(p.counts.y);
    let hit = march(p.focal.xyz + nx * p.right.xyz + ny * p.up.xyz);
    if hit.x == 0.0 {
        discard;
    }
    var out: Out;
    out.colour = vec4<f32>(p.colour.xyz * hit.z, 1.0);
    out.depth = clamp((hit.y + p.depth.x) * p.depth.y, 0.0, 1.0);
    return out;
}

// The keys' terms mixed, then MurmurHash3's finaliser, as surface.rs hashes them.
fn mix(k: vec3<u32>) -> u32 {
    var h = (k.x * 73856093u) ^ (k.y * 19349663u) ^ (k.z * 83492791u);
    h ^= h >> 16u;
    h *= 0x85ebca6bu;
    h ^= h >> 13u;
    h *= 0xc2b2ae35u;
    h ^= h >> 16u;
    return h;
}

// The entry of the region whose origin is `k`, or 0.
fn probe(k: vec3<u32>) -> u32 {
    let mask = p.counts.z - 1u;
    var i = mix(k) & mask;
    for (var n = 0u; n < p.counts.z; n++) {
        let e = hash[4u * i + 3u];
        if e == 0u {
            return 0u;
        }
        if hash[4u * i] == k.x && hash[4u * i + 1u] == k.y && hash[4u * i + 2u] == k.z {
            return e;
        }
        i = (i + 1u) & mask;
    }
    return 0u;
}

// Region `rel` of 128, counted from origin: 0 the background, TILE | n, or SUB | n.
fn region(rel: vec3<i32>) -> u32 {
    return probe(bitcast<vec3<u32>>((rel + (p.origin.xyz >> vec3<u32>(7u))) * 128));
}

// Block `rel` of 8, counted from origin: 0 the background, TILE | n, or 1 + n leaf n.
fn block(rel: vec3<i32>) -> u32 {
    let b = rel + (p.origin.xyz >> vec3<u32>(3u));
    let e = probe(bitcast<vec3<u32>>((b >> vec3<u32>(4u)) * 128));
    if (e & SUB) != 0u {
        let l = b & vec3<i32>(15);
        return blocks[(e & ~SUB) * 4096u + u32(l.x + 16 * l.y + 256 * l.z)];
    }
    return e;
}

fn is_constant(e: u32) -> bool {
    return e == 0u || (e & TILE) != 0u;
}

fn constant(e: u32) -> f32 {
    if e == 0u {
        return p.values.y;
    }
    return tiles[e & ~TILE];
}

// Voxel v's place in its leaf, x fastest.
fn local(v: vec3<i32>) -> u32 {
    return u32((v.x & 7) + 8 * (v.y & 7) + 64 * (v.z & 7));
}

// The trilinear field's coefficients from a cell's corners, corner i at (i & 1, i >> 1 & 1,
// i >> 2 & 1): 1, x, y, z, xy, yz, xz, xyz.
fn coefficients(c: array<f32, 8>) -> array<f32, 8> {
    return array<f32, 8>(
        c[0], c[1] - c[0], c[2] - c[0], c[4] - c[0],
        c[3] - c[2] - c[1] + c[0],
        c[6] - c[4] - c[2] + c[0],
        c[5] - c[4] - c[1] + c[0],
        c[7] - c[6] - c[5] - c[3] + c[1] + c[4] + c[2] - c[0],
    );
}

// The field less iso along w + t d, as a cubic in t: its coefficients, highest first.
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

// The cubic's first root in [0, h], or -1.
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
            if q != 0.0 {
                r2 = qc / q;
            }
            r = array<f32, 2>(min(r1, r2), max(r1, r2));
        }
    } else if abs(qb) > 0.0 {
        r = array<f32, 2>(-qc / qb, -1.0);
    }
    for (var i = 0u; i < 2u; i++) {
        if r[i] > 0.0 && r[i] < h {
            cuts[n] = r[i];
            n++;
        }
    }
    cuts[n] = h;
    for (var i = 0u; i < n; i++) {
        var a = cuts[i];
        var b = cuts[i + 1u];
        let fa = eval(c, a);
        if fa == 0.0 {
            return a;
        }
        let fb = eval(c, b);
        if (fa < 0.0) != (fb < 0.0) || fb == 0.0 {
            let sa = fa < 0.0;
            for (var j = 0; j < 30; j++) {
                let m = 0.5 * (a + b);
                if (eval(c, m) < 0.0) == sa {
                    a = m;
                } else {
                    b = m;
                }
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
    if d[a] > 0.0 {
        return (e * f32(i[a] + 1) - q0[a]) / d[a];
    }
    if d[a] < 0.0 {
        return (e * f32(i[a]) - q0[a]) / d[a];
    }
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
    if l.x <= l.y && l.x <= l.z {
        return vec2<f32>(0.0, l.x);
    }
    if l.y <= l.z {
        return vec2<f32>(1.0, l.y);
    }
    return vec2<f32>(2.0, l.z);
}

fn corner(i: i32) -> vec3<i32> {
    return vec3<i32>(i & 1, (i >> 1u) & 1, (i >> 2u) & 1);
}

// The ray through `at`: (1, distance, shade) at its first crossing, or 0.
fn march(at: vec3<f32>) -> vec3<f32> {
    d = p.dir.xyz;
    q0 = at;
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
    if enter >= exit {
        return vec3<f32>(0.0);
    }
    let rlo = vec3<i32>(floor(p.box_lo.xyz / 128.0));
    let rhi = vec3<i32>(floor(p.box_hi.xyz / 128.0));
    var t = enter;
    var ri = start(t, 128.0, rlo, rhi);
    for (var s = 0u; s < p.counts.w && t < exit; s++) {
        let rl = first(leaving(ri, 128.0));
        let rend = min(rl.y, exit);
        if !region_passed(ri) {
            let hit = march_region(ri, t, rend);
            if hit.x != 0.0 {
                return hit;
            }
        }
        t = rend;
        let a = i32(rl.x);
        ri[a] += i32(sign(d[a]));
    }
    return vec3<f32>(0.0);
}

// Whether region `ri`'s cells are passed over: the eight regions their corners lie in are
// one value, other than iso.
fn region_passed(ri: vec3<i32>) -> bool {
    let r0 = region(ri);
    if !is_constant(r0) || constant(r0) == p.values.x {
        return false;
    }
    for (var i = 1; i < 8; i++) {
        let e = region(ri + corner(i));
        if !is_constant(e) || constant(e) != constant(r0) {
            return false;
        }
    }
    return true;
}

fn march_region(ri: vec3<i32>, t0: f32, rend: f32) -> vec3<f32> {
    var tf = t0;
    var bi = start(tf, 8.0, ri * 16, ri * 16 + vec3<i32>(15));
    for (var sf = 0; sf < 51 && tf < rend; sf++) {
        let bl = first(leaving(bi, 8.0));
        let bend = min(bl.y, rend);
        var e: array<u32, 8>;
        var same = true;
        for (var i = 0; i < 8; i++) {
            e[i] = block(bi + corner(i));
            if !is_constant(e[i]) || constant(e[i]) != constant(e[0]) {
                same = false;
            }
        }
        if !same || constant(e[0]) == p.values.x {
            let hit = march_block(bi, e, tf, bend);
            if hit.x != 0.0 {
                return hit;
            }
        }
        tf = bend;
        let a = i32(bl.x);
        bi[a] += i32(sign(d[a]));
        if bi[a] < ri[a] * 16 || bi[a] > ri[a] * 16 + 15 {
            break;
        }
    }
    return vec3<f32>(0.0);
}

fn march_block(bi: vec3<i32>, e: array<u32, 8>, t0: f32, bend: f32) -> vec3<f32> {
    let iso = p.values.x;
    var tc = t0;
    var ci = start(tc, 1.0, bi * 8, bi * 8 + vec3<i32>(7));
    for (var sc = 0; sc < 27 && tc < bend; sc++) {
        let cl = first(leaving(ci, 1.0));
        let cend = min(cl.y, bend);
        var c: array<f32, 8>;
        var lo = 1e30;
        var hi = -1e30;
        for (var i = 0; i < 8; i++) {
            let v = ci + corner(i);
            let o = (v >> vec3<u32>(3u)) - bi;
            let ent = e[o.x + 2 * o.y + 4 * o.z];
            var x = 0.0;
            if is_constant(ent) {
                x = constant(ent);
            } else {
                x = leaves[(ent - 1u) * 512u + local(v)];
            }
            c[i] = x;
            lo = min(lo, x);
            hi = max(hi, x);
        }
        if lo <= iso && iso <= hi {
            let k = coefficients(c);
            let w = q0 + tc * d - vec3<f32>(ci);
            let root = first_root(cubic(k, w, d, iso), cend - tc);
            if root >= 0.0 {
                return vec3<f32>(1.0, tc + root, shade(k, w + root * d));
            }
        }
        tc = cend;
        let a = i32(cl.x);
        ci[a] += i32(sign(d[a]));
        if ci[a] < bi[a] * 8 || ci[a] > bi[a] * 8 + 7 {
            break;
        }
    }
    return vec3<f32>(0.0);
}

// The ambient weight plus the rest by the cosine between the ray and the field's gradient
// at h, within the cell.
fn shade(k: array<f32, 8>, h: vec3<f32>) -> f32 {
    let g = vec3<f32>(
        k[1] + k[4] * h.y + k[6] * h.z + k[7] * h.y * h.z,
        k[2] + k[4] * h.x + k[5] * h.z + k[7] * h.x * h.z,
        k[3] + k[5] * h.y + k[6] * h.x + k[7] * h.x * h.y,
    );
    let len = length(g);
    let ambient = p.values.z;
    if len > 0.0 {
        return ambient + (1.0 - ambient) * abs(dot(g, d)) / len;
    }
    return ambient;
}
