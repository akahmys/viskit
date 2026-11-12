//! Spike for Q-008 and Q-009 (ROADMAP.md §3). Throwaway: never imported by `crates/`.
//!
//! Draws triangles headless with wgpu and reads the pixels back, then measures:
//!
//! 1. coverage: each pixel a lone triangle covers, against the pixel centres its three
//!    edges enclose, computed in f64;
//! 2. colour: a triangle's interpolated vertex colours, against barycentric weights at
//!    the pixel centre;
//! 3. depth: which of two crossing triangles is drawn, against their depths at the centre;
//! 4. repeatability: one scene drawn again and again, byte for byte;
//! 5. time: one scene drawn and read back.
//!
//! The scene's triangles and the images are written to the directory given as the first
//! argument, for the VTK comparison (`vtk_compare.py`) and the cross-adapter one.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

const SHADER: &str = r"
struct Out { @builtin(position) pos: vec4<f32>, @location(0) col: vec3<f32> };
@group(0) @binding(0) var<uniform> size: vec4<f32>;
@vertex fn vs(@location(0) p: vec3<f32>, @location(1) c: vec3<f32>) -> Out {
    var o: Out;
    o.pos = vec4<f32>(2.0 * p.x / size.x - 1.0, 1.0 - 2.0 * p.y / size.y, p.z, 1.0);
    o.col = c;
    return o;
}
@fragment fn fs(i: Out) -> @location(0) vec4<f32> { return vec4<f32>(i.col, 1.0); }
";

/// A vertex in pixel coordinates (y down), a depth in [0, 1], and a colour.
#[derive(Clone, Copy, Debug)]
struct V {
    x: f64,
    y: f64,
    z: f64,
    c: [f64; 3],
}

type Tri = [V; 3];

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    info: wgpu::AdapterInfo,
}

impl Gpu {
    fn new() -> Gpu {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("an adapter");
        let info = adapter.get_info();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("a device");
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 24,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attrs,
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Gpu { device, queue, pipeline, layout, info }
    }

    /// Draws `tris` on black, cleared depth 1, and returns RGBA8 rows, top first.
    fn draw(&self, w: u32, h: u32, tris: &[Tri]) -> Vec<u8> {
        use wgpu::util::DeviceExt as _;
        let d = &self.device;
        let mut bytes = Vec::new();
        for t in tris {
            for v in t {
                for f in [v.x, v.y, v.z, v.c[0], v.c[1], v.c[2]] {
                    bytes.extend_from_slice(&(f as f32).to_le_bytes());
                }
            }
        }
        let vb = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        let mut ub = Vec::new();
        for f in [w as f32, h as f32, 0.0, 0.0] {
            ub.extend_from_slice(&f.to_le_bytes());
        }
        let ub = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &ub,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bg = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: ub.as_entire_binding() }],
        });
        let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
        let tex = |format, usage| {
            d.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let color = tex(
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let depth = tex(wgpu::TextureFormat::Depth32Float, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let cv = color.create_view(&Default::default());
        let dv = depth.create_view(&Default::default());
        let row = w * 4;
        assert!(row % 256 == 0, "rows a multiple of 256 bytes");
        let out = d.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = d.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &cv,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &dv,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bg, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.draw(0..(tris.len() as u32 * 3), 0..1);
        }
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &color,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &out,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) },
            },
            size,
        );
        self.queue.submit([enc.finish()]);
        out.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("mapped"));
        d.poll(wgpu::PollType::wait_indefinitely()).expect("polled");
        let v = out.slice(..).get_mapped_range().expect("mapped range").to_vec();
        out.unmap();
        v
    }
}

/// A small deterministic generator (SplitMix64), so every run draws the same scenes.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 11) as f64 / (1u64 << 53) as f64
    }
    fn tri(&mut self, w: f64, h: f64) -> Tri {
        let c = [self.next(), self.next(), self.next()];
        let z = self.next() * 0.9;
        let mut v = || V { x: self.next() * w, y: self.next() * h, z, c };
        [v(), v(), v()]
    }
}

/// Twice the signed area of (a, b, p).
fn edge(a: &V, b: &V, px: f64, py: f64) -> f64 {
    (b.x - a.x) * (py - a.y) - (b.y - a.y) * (px - a.x)
}

/// Barycentric weights of the pixel centre, and its distance in pixels to the nearest edge.
fn bary(t: &Tri, px: f64, py: f64) -> Option<([f64; 3], f64)> {
    let area = edge(&t[0], &t[1], t[2].x, t[2].y);
    if area.abs() < 1e-12 {
        return None;
    }
    let e = [edge(&t[1], &t[2], px, py), edge(&t[2], &t[0], px, py), edge(&t[0], &t[1], px, py)];
    let w = [e[0] / area, e[1] / area, e[2] / area];
    let len = |a: &V, b: &V| ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
    let dist = [e[0].abs() / len(&t[1], &t[2]), e[1].abs() / len(&t[2], &t[0]), e[2].abs() / len(&t[0], &t[1])];
    let near = dist.iter().copied().fold(f64::INFINITY, f64::min);
    Some((w, near))
}

fn inside(w: &[f64; 3]) -> bool {
    w.iter().all(|&x| x > 0.0)
}

fn px(img: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [img[i], img[i + 1], img[i + 2], img[i + 3]]
}

/// 1. Coverage of lone triangles, white on black.
fn coverage(gpu: &Gpu, n: usize, out: &Path, log: &mut String) {
    let (w, h) = (256u32, 256u32);
    let mut rng = Rng(1);
    let mut tris = Vec::new();
    let (mut pixels, mut covered, mut wrong) = (0u64, 0u64, 0u64);
    // Wrong pixels by their centre's distance to the nearest edge, in pixels.
    let bins = [1.0 / 256.0, 1.0 / 64.0, 1.0 / 16.0, 0.25, f64::INFINITY];
    let mut by = [0u64; 5];
    for _ in 0..n {
        let mut t = rng.tri(f64::from(w), f64::from(h));
        for v in &mut t {
            v.c = [1.0; 3];
        }
        let img = gpu.draw(w, h, &[t]);
        tris.push(t);
        for y in 0..h {
            for x in 0..w {
                let (cx, cy) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                let Some((b, near)) = bary(&t, cx, cy) else { continue };
                let want = inside(&b) || inside(&[-b[0], -b[1], -b[2]]);
                let got = px(&img, w, x, y)[0] == 255;
                pixels += 1;
                covered += u64::from(want);
                if want != got {
                    wrong += 1;
                    let k = bins.iter().position(|&e| near < e).unwrap_or(4);
                    by[k] += 1;
                }
            }
        }
    }
    write_tris(&out.join("coverage_tris.txt"), &tris);
    log.push_str(&format!(
        "coverage: {n} triangles, {pixels} pixels, {covered} covered by f64, {wrong} differ\n  \
         differing by centre-to-edge distance: <1/256 px {}, <1/64 {}, <1/16 {}, <1/4 {}, beyond {}\n",
        by[0], by[1], by[2], by[3], by[4]
    ));
}

/// 2. Interpolated colour of one large triangle, red, green and blue at its corners.
fn colour(gpu: &Gpu, log: &mut String) {
    let (w, h) = (256u32, 256u32);
    let t = [
        V { x: 10.3, y: 12.7, z: 0.5, c: [1.0, 0.0, 0.0] },
        V { x: 245.1, y: 30.2, z: 0.5, c: [0.0, 1.0, 0.0] },
        V { x: 60.9, y: 250.4, z: 0.5, c: [0.0, 0.0, 1.0] },
    ];
    let img = gpu.draw(w, h, &[t]);
    let mut hist = [0u64; 4];
    let mut n = 0u64;
    let mut max = 0i32;
    for y in 0..h {
        for x in 0..w {
            let Some((b, near)) = bary(&t, f64::from(x) + 0.5, f64::from(y) + 0.5) else { continue };
            if !inside(&b) || near < 0.25 {
                continue;
            }
            let p = px(&img, w, x, y);
            for k in 0..3 {
                let want = (b[k] * 255.0).round() as i32;
                let d = (i32::from(p[k]) - want).abs();
                max = max.max(d);
                hist[d.min(3) as usize] += 1;
            }
            n += 1;
        }
    }
    log.push_str(&format!(
        "colour: {n} pixels inside by 1/4 px, channel error vs round(255 w): 0 {}, 1 {}, 2 {}, >=3 {}, max {max}\n",
        hist[0], hist[1], hist[2], hist[3]
    ));
}

/// 3. Two crossing triangles: the nearer at the centre is drawn.
fn depth(gpu: &Gpu, log: &mut String) {
    let (w, h) = (256u32, 256u32);
    let a = [
        V { x: 20.2, y: 20.6, z: 0.1, c: [1.0, 0.0, 0.0] },
        V { x: 235.3, y: 40.1, z: 0.9, c: [1.0, 0.0, 0.0] },
        V { x: 50.7, y: 230.9, z: 0.1, c: [1.0, 0.0, 0.0] },
    ];
    let b = [
        V { x: 230.4, y: 25.2, z: 0.2, c: [0.0, 0.0, 1.0] },
        V { x: 220.8, y: 240.5, z: 0.2, c: [0.0, 0.0, 1.0] },
        V { x: 15.5, y: 120.3, z: 0.8, c: [0.0, 0.0, 1.0] },
    ];
    let img = gpu.draw(w, h, &[a, b]);
    let (mut both, mut wrong, mut close) = (0u64, 0u64, 0u64);
    let zat = |t: &Tri, bw: &[f64; 3]| bw[0] * t[0].z + bw[1] * t[1].z + bw[2] * t[2].z;
    for y in 0..h {
        for x in 0..w {
            let (cx, cy) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
            let (Some((ba, na)), Some((bb, nb))) = (bary(&a, cx, cy), bary(&b, cx, cy)) else { continue };
            if !inside(&ba) || !inside(&bb) || na < 0.25 || nb < 0.25 {
                continue;
            }
            both += 1;
            let (za, zb) = (zat(&a, &ba), zat(&b, &bb));
            let want_red = za < zb;
            let got_red = px(&img, w, x, y)[0] == 255;
            if want_red != got_red {
                if (za - zb).abs() < 1e-5 {
                    close += 1;
                } else {
                    wrong += 1;
                }
            }
        }
    }
    log.push_str(&format!(
        "depth: {both} pixels in both by 1/4 px, {wrong} drawn by the farther, {close} more within 1e-5 of a tie\n"
    ));
}

/// 4 and 5. One scene of overlapping triangles drawn `n` times: equal bytes, and time.
fn repeat(gpu: &Gpu, n: usize, out: &Path, log: &mut String) {
    let (w, h) = (512u32, 512u32);
    let mut rng = Rng(7);
    let tris: Vec<Tri> = (0..2000).map(|_| rng.tri(f64::from(w), f64::from(h))).collect();
    let first = gpu.draw(w, h, &tris);
    let start = Instant::now();
    let mut differ = 0;
    for _ in 0..n {
        if gpu.draw(w, h, &tris) != first {
            differ += 1;
        }
    }
    let ms = start.elapsed().as_secs_f64() * 1000.0 / n as f64;
    fs::write(out.join("scene_512.rgba"), &first).expect("written");
    write_tris(&out.join("scene_tris.txt"), &tris);
    let lit = first.chunks(4).filter(|p| p[..3] != [0, 0, 0]).count();
    log.push_str(&format!(
        "repeat: 2000 triangles at 512x512, {lit} pixels drawn, {n} more draws, {differ} differ from the first; \
         {ms:.2} ms a draw with read-back\n"
    ));
}

fn write_tris(path: &Path, tris: &[Tri]) {
    let mut f = fs::File::create(path).expect("created");
    for t in tris {
        for v in t {
            write!(f, "{} {} {} {} {} {} ", v.x, v.y, v.z, v.c[0], v.c[1], v.c[2]).expect("written");
        }
        writeln!(f).expect("written");
    }
}

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).expect("an output directory"));
    fs::create_dir_all(&out).expect("created");
    let t0 = Instant::now();
    let gpu = Gpu::new();
    let mut log = format!(
        "adapter: {} ({:?}, {:?}, driver {} {}), set up in {:.0} ms\n",
        gpu.info.name,
        gpu.info.backend,
        gpu.info.device_type,
        gpu.info.driver,
        gpu.info.driver_info,
        t0.elapsed().as_secs_f64() * 1000.0
    );
    coverage(&gpu, 200, &out, &mut log);
    colour(&gpu, &mut log);
    depth(&gpu, &mut log);
    repeat(&gpu, 50, &out, &mut log);
    fs::write(out.join("report.txt"), &log).expect("written");
    print!("{log}");
}
