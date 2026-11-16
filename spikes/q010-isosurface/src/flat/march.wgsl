// The march in f32: the same walk and root finding as `reference` in main.rs.

struct Params {
    focal: vec4<f32>,
    right: vec4<f32>,   // scaled by the half width in world units
    up: vec4<f32>,      // scaled by the half height
    dir: vec4<f32>,
    box_lo: vec4<f32>,  // the walk's bounds, in the coordinates of cells between centres
    box_hi: vec4<f32>,
    base: vec4<f32>,
    values: vec4<f32>,  // iso, background, ambient, -
    dims: vec4<i32>,    // the dense table's blocks along x, y, z
    block_lo: vec4<i32>,
    counts: vec4<u32>,  // width, height, leaves, form (0 dense, 1 sorted, 2 hashed)
    counts2: vec4<u32>, // tiles of edge 8, of edge 128, steps, -
};

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage, read> index: array<u32>;   // table, leaf keys, or hash
@group(0) @binding(2) var<storage, read> leaves: array<f32>;
@group(0) @binding(3) var<storage, read> tiles: array<f32>;
@group(0) @binding(4) var<storage, read> tile_keys: array<u32>;
@group(0) @binding(5) var<storage, read_write> out: array<vec4<f32>>;

fn local(v: vec3<i32>) -> u32 {
    return u32((v.x & 7) + 8 * (v.y & 7) + 64 * (v.z & 7));
}

fn less(a: vec3<i32>, b: vec3<i32>) -> bool {
    if a.x != b.x { return a.x < b.x; }
    if a.y != b.y { return a.y < b.y; }
    return a.z < b.z;
}

fn leaf_key(i: u32) -> vec3<i32> {
    return vec3<i32>(bitcast<i32>(index[3u * i]), bitcast<i32>(index[3u * i + 1u]), bitcast<i32>(index[3u * i + 2u]));
}

fn tile_key(i: u32) -> vec3<i32> {
    return vec3<i32>(bitcast<i32>(tile_keys[3u * i]), bitcast<i32>(tile_keys[3u * i + 1u]), bitcast<i32>(tile_keys[3u * i + 2u]));
}

// The place of `key` among leaf keys, or n.
fn find_leaf(key: vec3<i32>, n: u32) -> u32 {
    var lo = 0u;
    var hi = n;
    while lo < hi {
        let mid = (lo + hi) / 2u;
        if less(leaf_key(mid), key) { lo = mid + 1u; } else { hi = mid; }
    }
    if lo < n && all(leaf_key(lo) == key) { return lo; }
    return n;
}

fn find_tile(key: vec3<i32>, first: u32, n: u32) -> u32 {
    var lo = first;
    var hi = first + n;
    while lo < hi {
        let mid = (lo + hi) / 2u;
        if less(tile_key(mid), key) { lo = mid + 1u; } else { hi = mid; }
    }
    if lo < first + n && all(tile_key(lo) == key) { return lo; }
    return 0xffffffffu;
}

// The hash of a key, as main.rs's `hash`.
fn hash(k: vec3<u32>) -> u32 {
    return (k.x * 73856093u) ^ (k.y * 19349663u) ^ (k.z * 83492791u);
}

// The entry for `k` in the hash table of capacity dims.x, a power of two, or 0.
fn probe(k: vec3<u32>) -> u32 {
    let mask = u32(p.dims.x) - 1u;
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

fn entry(e: u32, v: vec3<i32>) -> f32 {
    if (e & 0x80000000u) != 0u { return tiles[e & 0x7fffffffu]; }
    return leaves[(e - 1u) * 512u + local(v)];
}

fn value(v: vec3<i32>) -> f32 {
    if p.counts.w == 2u {
        let e8 = probe(bitcast<vec3<u32>>(v & vec3<i32>(~7)));
        if e8 != 0u { return entry(e8, v); }
        // A tile of edge 128 is keyed with bit 0 of x set, which no key of 8 has.
        let k = bitcast<vec3<u32>>(v & vec3<i32>(~127)) | vec3<u32>(1u, 0u, 0u);
        let e128 = probe(k);
        if e128 != 0u { return entry(e128, v); }
        return p.values.y;
    }
    if p.counts.w == 0u {
        let b = (v >> vec3<u32>(3u)) - p.block_lo.xyz;
        if any(b < vec3<i32>(0)) || any(b >= p.dims.xyz) { return p.values.y; }
        let e = index[u32(b.x + p.dims.x * (b.y + p.dims.y * b.z))];
        if e == 0u { return p.values.y; }
        if (e & 0x80000000u) != 0u { return tiles[e & 0x7fffffffu]; }
        return leaves[(e - 1u) * 512u + local(v)];
    }
    let n = p.counts.z;
    let l = find_leaf(v & vec3<i32>(~7), n);
    if l < n { return leaves[l * 512u + local(v)]; }
    let t8 = find_tile(v & vec3<i32>(~7), 0u, p.counts2.x);
    if t8 != 0xffffffffu { return tiles[t8]; }
    let t128 = find_tile(v & vec3<i32>(~127), p.counts2.x, p.counts2.y);
    if t128 != 0xffffffffu { return tiles[t128]; }
    return p.values.y;
}

// The trilinear coefficients of a cell from its corners c[x + 2y + 4z].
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

// The first root of the cubic in [0, h], or -1.
fn first_root(c: vec4<f32>, h: f32) -> f32 {
    var cuts = array<f32, 4>(0.0, h, h, h);
    var n = 1u;
    // Where the derivative 3a t^2 + 2b t + c is zero, inside (0, h), in order.
    let qa = 3.0 * c.x;
    let qb = 2.0 * c.y;
    let qc = c.z;
    var r = array<f32, 2>(-1.0, -1.0);
    if abs(qa) > 0.0 {
        let disc = qb * qb - 4.0 * qa * qc;
        if disc >= 0.0 {
            let s = sqrt(disc);
            let r1 = (-qb - s) / (2.0 * qa);
            let r2 = (-qb + s) / (2.0 * qa);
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
            var sa = fa < 0.0;
            for (var j = 0; j < 30; j++) {
                let m = 0.5 * (a + b);
                if (eval(c, m) < 0.0) == sa { a = m; } else { b = m; }
            }
            return 0.5 * (a + b);
        }
    }
    return -1.0;
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let width = p.counts.x;
    let height = p.counts.y;
    if id.x >= width || id.y >= height { return; }
    let nx = 2.0 * (f32(id.x) + 0.5) / f32(width) - 1.0;
    let ny = 1.0 - 2.0 * (f32(id.y) + 0.5) / f32(height);
    let origin = p.focal.xyz + nx * p.right.xyz + ny * p.up.xyz;
    let d = p.dir.xyz;
    let q0 = origin - vec3<f32>(0.5);
    let iso = p.values.x;
    var result = vec4<f32>(0.0);
    // The ray's span inside the box.
    var enter = -1e30;
    var exit = 1e30;
    var delta = vec3<f32>(1e30);
    for (var a = 0; a < 3; a++) {
        if d[a] != 0.0 {
            let t1 = (p.box_lo[a] - q0[a]) / d[a];
            let t2 = (p.box_hi[a] - q0[a]) / d[a];
            enter = max(enter, min(t1, t2));
            exit = min(exit, max(t1, t2));
            delta[a] = abs(1.0 / d[a]);
        } else if q0[a] < p.box_lo[a] || q0[a] > p.box_hi[a] {
            exit = -1e30;
        }
    }
    if enter < exit {
        var cell = vec3<i32>(floor(q0 + enter * d));
        let step = vec3<i32>(sign(d));
        var next = vec3<f32>(0.0);
        for (var a = 0; a < 3; a++) {
            let boundary = f32(cell[a]) + select(0.0, 1.0, d[a] > 0.0);
            next[a] = select(1e30, (boundary - q0[a]) / d[a], d[a] != 0.0);
        }
        var t = enter;
        for (var s = 0u; s < p.counts2.z && t < exit; s++) {
            let end = min(min(min(next.x, next.y), next.z), exit);
            var c: array<f32, 8>;
            var lo = 1e30;
            var hi = -1e30;
            for (var i = 0; i < 8; i++) {
                let v = value(cell + vec3<i32>(i & 1, (i >> 1u) & 1, (i >> 2u) & 1));
                c[i] = v;
                lo = min(lo, v);
                hi = max(hi, v);
            }
            if lo <= iso && iso <= hi {
                let k = coefficients(c);
                let w = q0 + t * d - vec3<f32>(cell);
                let cu = cubic(k, w, d, iso);
                let root = first_root(cu, end - t);
                if root >= 0.0 {
                    let hit = w + root * d;
                    let g = vec3<f32>(
                        k[1] + k[4] * hit.y + k[6] * hit.z + k[7] * hit.y * hit.z,
                        k[2] + k[4] * hit.x + k[5] * hit.z + k[7] * hit.x * hit.z,
                        k[3] + k[5] * hit.y + k[6] * hit.x + k[7] * hit.x * hit.y,
                    );
                    let len = length(g);
                    var shade = p.values.z;
                    if len > 0.0 { shade = p.values.z + (1.0 - p.values.z) * abs(dot(g, d)) / len; }
                    result = vec4<f32>(1.0, t + root, shade, 0.0);
                    break;
                }
            }
            t = end;
            if next.x <= next.y && next.x <= next.z {
                cell.x += step.x; next.x += delta.x;
            } else if next.y <= next.z {
                cell.y += step.y; next.y += delta.y;
            } else {
                cell.z += step.z; next.z += delta.z;
            }
        }
    }
    out[id.y * width + id.x] = result;
}
