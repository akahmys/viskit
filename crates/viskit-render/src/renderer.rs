//! The renderer: wgpu's device, and a scene drawn to an image or a texture view with it.

use std::sync::{Arc, Mutex};

use wgpu::util::DeviceExt as _;

use crate::scene::{Marched, Vertex, Volumed};
use crate::{Error, Image, Scene};

/// The vertex and fragment shaders: positions arrive in normalised device coordinates,
/// colours as the actor's.
const SHADER: &str = r"
struct Out { @builtin(position) position: vec4<f32>, @location(0) colour: vec4<f32> };
@vertex fn vs(@location(0) position: vec3<f32>, @location(1) colour: vec4<f32>) -> Out {
    var out: Out;
    out.position = vec4<f32>(position, 1.0);
    out.colour = colour;
    return out;
}
@fragment fn fs(input: Out) -> @location(0) vec4<f32> { return input.colour; }
";

const COLOUR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// A vertex's bytes: three f32 and four u8.
const STRIDE: u64 = 16;

/// The isosurface's march, a fragment shader over the whole image (ADR-0026).
const MARCH: &str = include_str!("march.wgsl");

/// Direct Volume Rendering ray marcher (ADR-0047).
const VOLUME: &str = include_str!("volume.wgsl");

/// Draws scenes with a device wgpu offers.
#[derive(Debug)]
pub struct Renderer {
    gpu: Gpu,
}

impl Renderer {
    /// A renderer drawing to images, on the adapter wgpu chooses by default and by its
    /// environment variables, `WGPU_BACKEND` among them.
    ///
    /// # Errors
    ///
    /// [`Error::NoAdapter`] if wgpu offers no adapter or the adapter no device, and
    /// [`Error::Gpu`] if wgpu refuses the pipeline.
    pub fn headless() -> Result<Self, Error> {
        Ok(Self { gpu: Gpu::headless(COLOUR)? })
    }

    /// `scene` drawn to an image of `width` by `height` pixels: the background, and over
    /// it each triangle in its actor's colour and each isosurface lit, the nearer drawn
    /// where two overlap.
    ///
    /// # Errors
    ///
    /// [`Error::Size`] if a side is zero or longer than the device draws,
    /// [`Error::TooManyCorners`] if one draw call cannot count the scene's corners, and
    /// [`Error::Gpu`] if wgpu reports an error.
    pub fn draw(&self, scene: &Scene, width: u32, height: u32) -> Result<Image, Error> {
        let pixels = self.gpu.draw_bytes(scene, width, height)?;
        Ok(Image::new(width, height, pixels))
    }

    pub(crate) fn gpu(&self) -> &Gpu {
        &self.gpu
    }
}

/// The GPU state shared by [`Renderer`] and [`crate::Screen`]: a device, its queue, and
/// both render pipelines built for one colour target format.
#[derive(Debug)]
pub(crate) struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    translucent: wgpu::RenderPipeline,
    march: wgpu::RenderPipeline,
    volume: wgpu::RenderPipeline,
    format: wgpu::TextureFormat,
}

impl Gpu {
    /// Builds pipelines for `format` on `device`, awaiting error scopes asynchronously
    /// (ADR-0028).
    pub(crate) async fn from_device_async(
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Result<Self, Error> {
        let opaque = scoped_async(&device, || Ok(pipeline(&device, format, false))).await?;
        let translucent = scoped_async(&device, || Ok(pipeline(&device, format, true))).await?;
        let march = scoped_async(&device, || Ok(march_pipeline(&device, format))).await?;
        let volume = scoped_async(&device, || Ok(volume_pipeline(&device, format))).await?;
        Ok(Self { device, queue, pipeline: opaque, translucent, march, volume, format })
    }

    /// Builds pipelines for `format` on `device`.
    pub(crate) fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Result<Self, Error> {
        pollster::block_on(Self::from_device_async(device, queue, format))
    }

    /// Requests the default headless adapter and device and builds pipelines for `format`.
    pub(crate) fn headless(format: wgpu::TextureFormat) -> Result<Self, Error> {
        let descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
        let instance = wgpu::Instance::new(descriptor);
        let options = wgpu::RequestAdapterOptions::default();
        let adapter = pollster::block_on(instance.request_adapter(&options))
            .map_err(|e| Error::NoAdapter(e.to_string()))?;
        let request = adapter.request_device(&wgpu::DeviceDescriptor::default());
        let (device, queue) =
            pollster::block_on(request).map_err(|e| Error::NoAdapter(e.to_string()))?;
        Self::new(device, queue, format)
    }

    pub(crate) fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub(crate) fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Draws `scene` into `colour` of `width` by `height` pixels, runs `after_pass` on the
    /// same command encoder, and submits the command buffer once, awaiting error scopes
    /// asynchronously (ADR-0028).
    pub(crate) async fn draw_to_view_async(
        &self,
        scene: &Scene,
        colour: &wgpu::TextureView,
        width: u32,
        height: u32,
        after_pass: impl FnOnce(&mut wgpu::CommandEncoder),
    ) -> Result<(), Error> {
        let prepared = scene.prepare(width, height);
        let opaque_count = u32::try_from(prepared.opaque.len())
            .map_err(|_| Error::TooManyCorners(prepared.opaque.len()))?;
        let trans_count = u32::try_from(prepared.translucent.len())
            .map_err(|_| Error::TooManyCorners(prepared.translucent.len()))?;
        let overlay_count = u32::try_from(prepared.overlay.len())
            .map_err(|_| Error::TooManyCorners(prepared.overlay.len()))?;
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        scoped_async(&self.device, || {
            let depth = depth_texture(&self.device, size);
            let groups: Vec<wgpu::BindGroup> =
                prepared.surfaces.iter().map(|m| self.bind(m)).collect();
            let vol_groups: Vec<wgpu::BindGroup> =
                prepared.volumes.iter().map(|v| self.bind_volume(v)).collect();
            let mut encoder = self.device.create_command_encoder(&Default::default());
            let drawn = Drawn {
                opaque: &prepared.opaque,
                opaque_count,
                translucent: &prepared.translucent,
                trans_count,
                overlay: &prepared.overlay,
                overlay_count,
                surfaces: &groups,
                volumes: &vol_groups,
            };
            let depth_view = depth.create_view(&Default::default());
            self.pass(&mut encoder, colour, &depth_view, &drawn, scene.background());
            after_pass(&mut encoder);
            self.queue.submit([encoder.finish()]);
            Ok(())
        })
        .await
    }

    /// Draws `scene` to a texture of this GPU's format and reads its bytes back, 4 per
    /// pixel, rows from the top.
    pub(crate) fn draw_bytes(
        &self,
        scene: &Scene,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, Error> {
        let max = self.device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > max || height > max {
            return Err(Error::Size { width, height, max });
        }
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        // A row copied to a buffer is a multiple of 256 bytes; the width is at most `max`.
        let row = width.saturating_mul(4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let target =
            scoped(&self.device, || Ok(Target::new(&self.device, self.format, size, row)))?;
        let colour_view = target.colour.create_view(&Default::default());
        pollster::block_on(self.draw_to_view_async(
            scene,
            &colour_view,
            width,
            height,
            |encoder| {
                target.copy(encoder, size, row);
            },
        ))?;
        scoped(&self.device, || self.read(&target.read, width, row))
    }

    /// The bind group of a surface's march: its parameters and its tables.
    fn bind(&self, marched: &Marched<'_>) -> wgpu::BindGroup {
        let surface = marched.surface;
        let words = |w: &[u32]| {
            let mut out = Vec::with_capacity(w.len() * 4);
            for &word in w {
                out.extend_from_slice(&word.to_le_bytes());
            }
            out
        };
        let floats = |f: &[f32]| {
            let mut out = Vec::with_capacity(f.len() * 4);
            for &val in f {
                out.extend_from_slice(&val.to_le_bytes());
            }
            out
        };
        let hash = words(&surface.hash);
        let blocks = words(&surface.blocks);
        let leaves = floats(&surface.leaves);
        let tiles = floats(&surface.tiles);
        let contents: [(&[u8], wgpu::BufferUsages); 5] = [
            (&marched.params, wgpu::BufferUsages::UNIFORM),
            (&hash, wgpu::BufferUsages::STORAGE),
            (&blocks, wgpu::BufferUsages::STORAGE),
            (&leaves, wgpu::BufferUsages::STORAGE),
            (&tiles, wgpu::BufferUsages::STORAGE),
        ];
        let buffers: Vec<wgpu::Buffer> = contents
            .into_iter()
            .map(|(bytes, usage)| {
                // A binding holds at least one word.
                let contents = if bytes.is_empty() { &[0_u8; 4][..] } else { bytes };
                let descriptor = wgpu::util::BufferInitDescriptor { label: None, contents, usage };
                self.device.create_buffer_init(&descriptor)
            })
            .collect();
        let entries: Vec<wgpu::BindGroupEntry<'_>> = (0..)
            .zip(&buffers)
            .map(|(binding, b)| wgpu::BindGroupEntry { binding, resource: b.as_entire_binding() })
            .collect();
        let layout = self.march.get_bind_group_layout(0);
        let descriptor =
            wgpu::BindGroupDescriptor { label: None, layout: &layout, entries: &entries };
        self.device.create_bind_group(&descriptor)
    }

    fn bind_volume(&self, volumed: &Volumed<'_>) -> wgpu::BindGroup {
        let floats = |f: &[f32]| {
            let mut out = Vec::with_capacity(f.len() * 4);
            for &val in f {
                out.extend_from_slice(&val.to_le_bytes());
            }
            out
        };
        let scalars = floats(&volumed.volume.scalars);
        let lut = floats(&volumed.volume.lut);
        let contents: [(&[u8], wgpu::BufferUsages); 3] = [
            (&volumed.params, wgpu::BufferUsages::UNIFORM),
            (&scalars, wgpu::BufferUsages::STORAGE),
            (&lut, wgpu::BufferUsages::STORAGE),
        ];
        let buffers: Vec<wgpu::Buffer> = contents
            .into_iter()
            .map(|(b, usage)| {
                let contents = if b.is_empty() { &[0_u8; 4][..] } else { b };
                self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: None,
                    contents,
                    usage,
                })
            })
            .collect();
        let entries: Vec<wgpu::BindGroupEntry<'_>> = (0..)
            .zip(&buffers)
            .map(|(binding, b)| wgpu::BindGroupEntry { binding, resource: b.as_entire_binding() })
            .collect();
        let layout = self.volume.get_bind_group_layout(0);
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &entries,
        })
    }

    /// Records the render pass: the background cleared, then the triangles drawn, then
    /// each surface marched.
    fn pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        colour: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        drawn: &Drawn<'_>,
        background: [u8; 3],
    ) {
        let [r, g, b] = background.map(|c| f64::from(c) / 255.0);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: colour,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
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
        self.draw_batch(&mut pass, &self.pipeline, drawn.opaque, drawn.opaque_count);
        for group in drawn.surfaces {
            pass.set_pipeline(&self.march);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
        for group in drawn.volumes {
            pass.set_pipeline(&self.volume);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.draw_batch(&mut pass, &self.translucent, drawn.translucent, drawn.trans_count);
        self.draw_batch(&mut pass, &self.pipeline, drawn.overlay, drawn.overlay_count);
    }

    fn draw_batch(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        pipeline: &wgpu::RenderPipeline,
        vertices: &[Vertex],
        count: u32,
    ) {
        if count == 0 {
            return;
        }
        let contents = bytes(vertices);
        let descriptor = wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &contents,
            usage: wgpu::BufferUsages::VERTEX,
        };
        let buffer = self.device.create_buffer_init(&descriptor);
        pass.set_pipeline(pipeline);
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.draw(0..count, 0..1);
    }

    /// The image's pixels from `buffer`, mapped once the GPU is done, without the rows'
    /// padding.
    fn read(&self, buffer: &wgpu::Buffer, width: u32, row: u32) -> Result<Vec<u8>, Error> {
        let mapped: Arc<Mutex<Option<Result<(), wgpu::BufferAsyncError>>>> = Arc::default();
        let slot = Arc::clone(&mapped);
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
            if let Ok(mut slot) = slot.lock() {
                *slot = Some(result);
            }
        });
        let gpu = |e: &dyn std::fmt::Display| Error::Gpu(e.to_string());
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| gpu(&e))?;
        let state = mapped.lock().map_err(|e| gpu(&e))?.take();
        match state {
            Some(Ok(())) => {}
            Some(Err(e)) => return Err(gpu(&e)),
            None => return Err(Error::Gpu("the image was not read back".into())),
        }
        let range = buffer.slice(..).get_mapped_range().map_err(|e| gpu(&e))?;
        let (row, width) = (to_usize(row), 4 * to_usize(width));
        let pixels = range.chunks_exact(row).flat_map(|r| r.iter().take(width).copied()).collect();
        drop(range);
        buffer.unmap();
        Ok(pixels)
    }
}

/// What a pass draws: opaque and translucent vertices and each surface's bind group.
struct Drawn<'a> {
    opaque: &'a [Vertex],
    opaque_count: u32,
    translucent: &'a [Vertex],
    trans_count: u32,
    overlay: &'a [Vertex],
    overlay_count: u32,
    surfaces: &'a [wgpu::BindGroup],
    volumes: &'a [wgpu::BindGroup],
}

/// The colour texture drawn to and the buffer it is read back through.
struct Target {
    colour: wgpu::Texture,
    read: wgpu::Buffer,
}

impl Target {
    fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        size: wgpu::Extent3d,
        row: u32,
    ) -> Self {
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        Self {
            colour: texture(device, size, format, usage),
            read: device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: u64::from(row) * u64::from(size.height),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
        }
    }

    /// Records the copy of the colour texture to the buffer.
    fn copy(&self, encoder: &mut wgpu::CommandEncoder, size: wgpu::Extent3d, row: u32) {
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.colour,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.read,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(size.height),
                },
            },
            size,
        );
    }
}

fn depth_texture(device: &wgpu::Device, size: wgpu::Extent3d) -> wgpu::Texture {
    texture(device, size, DEPTH, wgpu::TextureUsages::RENDER_ATTACHMENT)
}

fn texture(
    device: &wgpu::Device,
    size: wgpu::Extent3d,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

/// The pipeline: triangles of both windings, opaque or alpha-blended (ADR-0044).
fn pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    translucent: bool,
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[],
        immediate_size: 0,
    });
    let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4];
    let buffers = [Some(wgpu::VertexBufferLayout {
        array_stride: STRIDE,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &attributes,
    })];
    let blend = translucent.then_some(wgpu::BlendState::ALPHA_BLENDING);
    render_pipeline(device, SHADER, Some(&layout), &buffers, format, blend, !translucent)
}

/// The march's pipeline: one triangle over the image, each fragment's depth the surface's
/// where its ray crosses it, tested and written as the triangles' are; a fragment whose ray
/// crosses nothing is discarded.
fn march_pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    render_pipeline(device, MARCH, None, &[], format, None, true)
}

fn volume_pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    render_pipeline(
        device,
        VOLUME,
        None,
        &[],
        format,
        Some(wgpu::BlendState::ALPHA_BLENDING),
        false,
    )
}

/// A pipeline of the WGSL `shader`'s `vs` and `fs`, drawing triangles of both windings
/// from `buffers` to one target of `format` through [`depth_state`].
fn render_pipeline(
    device: &wgpu::Device,
    shader: &str,
    layout: Option<&wgpu::PipelineLayout>,
    buffers: &[Option<wgpu::VertexBufferLayout<'_>>],
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
    depth_write: bool,
) -> wgpu::RenderPipeline {
    let source = wgpu::ShaderSource::Wgsl(shader.into());
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers,
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(depth_state(depth_write)),
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// The nearer fragment kept, with configurable depth write.
fn depth_state(depth_write: bool) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: DEPTH,
        depth_write_enabled: Some(depth_write),
        depth_compare: Some(wgpu::CompareFunction::LessEqual),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    }
}

/// The vertices as the buffer holds them, little-endian.
fn bytes(vertices: &[Vertex]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(vertices.len() * 16);
    for v in vertices {
        for f in v.position {
            bytes.extend_from_slice(&f.to_le_bytes());
        }
        bytes.extend_from_slice(&v.colour);
    }
    bytes
}

fn to_usize(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// `work` run with every error wgpu reports outside a `Result` captured, and the first
/// returned as [`Error::Gpu`], awaiting each error scope asynchronously (ADR-0028).
pub(crate) async fn scoped_async<T>(
    device: &wgpu::Device,
    work: impl FnOnce() -> Result<T, Error>,
) -> Result<T, Error> {
    let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let value = work();
    let errors = [internal.pop(), validation.pop(), memory.pop()];
    for error in errors {
        if let Some(error) = error.await {
            return Err(Error::Gpu(error.to_string()));
        }
    }
    value
}

/// `work` run with every error wgpu reports outside a `Result` captured, and the first
/// returned as [`Error::Gpu`], so that wgpu's handler, which panics, never sees one.
pub(crate) fn scoped<T>(
    device: &wgpu::Device,
    work: impl FnOnce() -> Result<T, Error>,
) -> Result<T, Error> {
    pollster::block_on(scoped_async(device, work))
}
