// Direct Volume Rendering (DVR) front-to-back emission-absorption ray marcher (ADR-0047).

struct Params {
    focal_hh: vec4<f32>,
    right_hw: vec4<f32>,
    up_step: vec4<f32>,
    fwd_lo: vec4<f32>,
    origin_span: vec4<f32>,
    spacing_pad: vec4<f32>,
    dims_w: vec4<u32>,
    h_pad: vec4<u32>,
}

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage, read> scalars: array<f32>;
@group(0) @binding(2) var<storage, read> lut: array<vec4<f32>>;

struct Out {
    @builtin(position) pos: vec4<f32>,
}

@vertex fn vs(@builtin(vertex_index) idx: u32) -> Out {
    var verts = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var out: Out;
    out.pos = vec4<f32>(verts[idx], 0.0, 1.0);
    return out;
}

fn sample_grid(pos: vec3<f32>) -> f32 {
    let sp = p.spacing_pad.xyz;
    let rel = (pos - p.origin_span.xyz) / sp;
    let nx = p.dims_w.x;
    let ny = p.dims_w.y;
    let nz = p.dims_w.z;
    let i0 = clamp(u32(floor(rel.x)), 0u, max(nx, 2u) - 2u);
    let j0 = clamp(u32(floor(rel.y)), 0u, max(ny, 2u) - 2u);
    let k0 = clamp(u32(floor(rel.z)), 0u, max(nz, 2u) - 2u);
    let tx = clamp(rel.x - f32(i0), 0.0, 1.0);
    let ty = clamp(rel.y - f32(j0), 0.0, 1.0);
    let tz = clamp(rel.z - f32(k0), 0.0, 1.0);
    let i1 = min(i0 + 1u, nx - 1u);
    let j1 = min(j0 + 1u, ny - 1u);
    let k1 = min(k0 + 1u, nz - 1u);
    let sxy = nx * ny;
    let c000 = scalars[i0 + j0 * nx + k0 * sxy];
    let c100 = scalars[i1 + j0 * nx + k0 * sxy];
    let c010 = scalars[i0 + j1 * nx + k0 * sxy];
    let c110 = scalars[i1 + j1 * nx + k0 * sxy];
    let c001 = scalars[i0 + j0 * nx + k1 * sxy];
    let c101 = scalars[i1 + j0 * nx + k1 * sxy];
    let c011 = scalars[i0 + j1 * nx + k1 * sxy];
    let c111 = scalars[i1 + j1 * nx + k1 * sxy];
    let c00 = mix(c000, c100, tx);
    let c10 = mix(c010, c110, tx);
    let c01 = mix(c001, c101, tx);
    let c11 = mix(c011, c111, tx);
    return mix(mix(c00, c10, ty), mix(c01, c11, ty), tz);
}

fn eval_tf(val: f32) -> vec4<f32> {
    let t = clamp((val - p.fwd_lo.w) / max(p.origin_span.w, 1e-12), 0.0, 1.0);
    let idx = u32(round(t * 255.0));
    return lut[min(idx, 255u)];
}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    let w = f32(p.dims_w.w);
    let h = f32(p.h_pad.x);
    let ndc_x = (in.pos.x / w) * 2.0 - 1.0;
    let ndc_y = 1.0 - (in.pos.y / h) * 2.0;
    let ray_o = p.focal_hh.xyz
        + p.right_hw.xyz * (ndc_x * p.right_hw.w)
        + p.up_step.xyz * (ndc_y * p.focal_hh.w);
    let ray_d = p.fwd_lo.xyz;

    let bmin = p.origin_span.xyz;
    let bmax = bmin + vec3<f32>(
        f32(max(p.dims_w.x, 1u) - 1u),
        f32(max(p.dims_w.y, 1u) - 1u),
        f32(max(p.dims_w.z, 1u) - 1u),
    ) * p.spacing_pad.xyz;

    let inv_d = 1.0 / select(ray_d, vec3<f32>(1e-12), abs(ray_d) < vec3<f32>(1e-12));
    let t0 = (bmin - ray_o) * inv_d;
    let t1 = (bmax - ray_o) * inv_d;
    let tmin = max(max(min(t0.x, t1.x), min(t0.y, t1.y)), min(t0.z, t1.z));
    let tmax = min(min(max(t0.x, t1.x), max(t0.y, t1.y)), max(t0.z, t1.z));
    if tmax <= tmin {
        discard;
    }

    let step = p.up_step.w;
    var accum_rgb = vec3<f32>(0.0);
    var accum_a = 0.0;
    var t = tmin + 0.5 * step;
    for (var s: u32 = 0u; s < 1024u; s = s + 1u) {
        if t >= tmax || accum_a >= 0.99 {
            break;
        }
        let pos = ray_o + ray_d * t;
        let sample_rgba = eval_tf(sample_grid(pos));
        let a = 1.0 - pow(1.0 - clamp(sample_rgba.a, 0.0, 0.9999), step);
        accum_rgb = accum_rgb + (1.0 - accum_a) * sample_rgba.rgb * a;
        accum_a = accum_a + (1.0 - accum_a) * a;
        t = t + step;
    }
    if accum_a <= 0.001 {
        discard;
    }
    return vec4<f32>(accum_rgb / accum_a, accum_a);
}
