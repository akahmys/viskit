// WebGPU compute shader computing 3D ImageData gradient magnitude (ADR-0048).

struct ComputeParams {
    dims: vec4<u32>,
    spacing: vec4<f32>,
}

@group(0) @binding(0) var<uniform> params: ComputeParams;
@group(0) @binding(1) var<storage, read> src: array<f32>;
@group(0) @binding(2) var<storage, read_write> dst: array<f32>;

fn idx3(i: u32, j: u32, k: u32) -> u32 {
    return i + j * params.dims.x + k * params.dims.x * params.dims.y;
}

@compute @workgroup_size(4, 4, 4)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>) {
    let nx = params.dims.x;
    let ny = params.dims.y;
    let nz = params.dims.z;
    if gid.x >= nx || gid.y >= ny || gid.z >= nz {
        return;
    }
    let i = gid.x;
    let j = gid.y;
    let k = gid.z;

    var dx = 0.0;
    if nx > 1u {
        let i0 = select(i - 1u, 0u, i == 0u);
        let i1 = select(i + 1u, nx - 1u, i + 1u == nx);
        let span = f32(i1 - i0) * params.spacing.x;
        dx = (src[idx3(i1, j, k)] - src[idx3(i0, j, k)]) / span;
    }
    var dy = 0.0;
    if ny > 1u {
        let j0 = select(j - 1u, 0u, j == 0u);
        let j1 = select(j + 1u, ny - 1u, j + 1u == ny);
        let span = f32(j1 - j0) * params.spacing.y;
        dy = (src[idx3(i, j1, k)] - src[idx3(i, j0, k)]) / span;
    }
    var dz = 0.0;
    if nz > 1u {
        let k0 = select(k - 1u, 0u, k == 0u);
        let k1 = select(k + 1u, nz - 1u, k + 1u == nz);
        let span = f32(k1 - k0) * params.spacing.z;
        dz = (src[idx3(i, j, k1)] - src[idx3(i, j, k0)]) / span;
    }
    dst[idx3(i, j, k)] = sqrt(dx * dx + dy * dy + dz * dz);
}
