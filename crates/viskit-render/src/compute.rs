//! WebGPU compute-shader filter execution on `Renderer`'s `wgpu::Device` (ADR-0048).

use std::sync::{Arc, Mutex};

use viskit_core::{Array, Attribute, Attributes, DataArray, ImageData};
use wgpu::util::DeviceExt as _;

use crate::renderer::scoped;
use crate::scene::to_f32;
use crate::slice::value as scalar_value;
use crate::{Error, Renderer};

const COMPUTE_GRAD: &str = include_str!("compute_grad.wgsl");

impl Renderer {
    /// Computes the 3D central-difference gradient magnitude of an [`ImageData`]'s active
    /// point scalars using a WebGPU compute shader (`compute_grad.wgsl`, ADR-0048).
    ///
    /// Returns a new [`ImageData`] with the same grid geometry and a `"GradientMagnitude"`
    /// `Float32` active point scalar array.
    ///
    /// # Errors
    ///
    /// [`Error::NoScalars`] / [`Error::ScalarComponents`] if active single-component point
    /// scalars are absent, [`Error::GridNotFinite`] for non-finite grids, and [`Error::Gpu`]
    /// if wgpu reports an error.
    pub fn compute_gradient_magnitude(&self, image: &ImageData) -> Result<ImageData, Error> {
        if !image.origin().iter().all(|c| c.is_finite())
            || !image.spacing().iter().all(|c| c.is_finite())
        {
            return Err(Error::GridNotFinite);
        }
        let arr = image.point_data().active(Attribute::Scalars).ok_or(Error::NoScalars)?;
        if arr.components() != 1 {
            return Err(Error::ScalarComponents(arr.components()));
        }
        let [nx, ny, nz] = image.dimensions();
        let n_pts = image.n_points();
        let out_vals = if n_pts == 0 {
            Vec::new()
        } else {
            let src_f32: Vec<f32> =
                (0..n_pts).map(|i| to_f32(scalar_value(arr.data(), i))).collect();
            let dims = [
                u32::try_from(nx).map_err(|_| Error::GridNotFinite)?,
                u32::try_from(ny).map_err(|_| Error::GridNotFinite)?,
                u32::try_from(nz).map_err(|_| Error::GridNotFinite)?,
            ];
            let spacing = image.spacing().map(to_f32);
            self.run_gradient_compute(dims, spacing, &src_f32)?
        };
        let mut pd = Attributes::new();
        let idx = pd.push(
            Array::new("GradientMagnitude", 1, DataArray::F32(Arc::from(out_vals)))
                .map_err(|e| Error::Gpu(e.to_string()))?,
        );
        pd.set_active(Attribute::Scalars, idx).map_err(|e| Error::Gpu(e.to_string()))?;
        ImageData::new(image.dimensions(), image.origin(), image.spacing())
            .and_then(|img| img.with_point_data(pd))
            .map(|img| img.with_field_data(image.field_data().clone()))
            .map_err(|e| Error::Gpu(e.to_string()))
    }

    fn run_gradient_compute(
        &self,
        dims: [u32; 3],
        spacing: [f32; 3],
        src: &[f32],
    ) -> Result<Vec<f32>, Error> {
        let device = self.gpu().device();
        let queue = self.gpu().queue();
        let byte_len = u64::try_from(src.len() * 4).map_err(|_| Error::GridNotFinite)?;
        let (param_bytes, src_bytes) = pack_gradient_inputs(dims, spacing, src);
        scoped(device, || {
            let (pipeline, d_buf, r_buf, bg) =
                build_compute_resources(device, &param_bytes, &src_bytes, byte_len);
            let mut enc = device.create_command_encoder(&Default::default());
            {
                let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &bg, &[]);
                pass.dispatch_workgroups(
                    dims[0].div_ceil(4),
                    dims[1].div_ceil(4),
                    dims[2].div_ceil(4),
                );
            }
            enc.copy_buffer_to_buffer(&d_buf, 0, &r_buf, 0, byte_len);
            queue.submit([enc.finish()]);
            read_f32_buffer(device, &r_buf, src.len())
        })
    }
}

fn pack_gradient_inputs(dims: [u32; 3], spacing: [f32; 3], src: &[f32]) -> (Vec<u8>, Vec<u8>) {
    let mut param_bytes = Vec::with_capacity(32);
    for u in [dims[0], dims[1], dims[2], 0] {
        param_bytes.extend_from_slice(&u.to_le_bytes());
    }
    for f in [spacing[0], spacing[1], spacing[2], 0.0] {
        param_bytes.extend_from_slice(&f.to_le_bytes());
    }
    let mut src_bytes = Vec::with_capacity(src.len() * 4);
    for &v in src {
        src_bytes.extend_from_slice(&v.to_le_bytes());
    }
    (param_bytes, src_bytes)
}

fn build_compute_resources(
    device: &wgpu::Device,
    param_bytes: &[u8],
    src_bytes: &[u8],
    byte_len: u64,
) -> (wgpu::ComputePipeline, wgpu::Buffer, wgpu::Buffer, wgpu::BindGroup) {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(COMPUTE_GRAD.into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &shader,
        entry_point: Some("cs"),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    });
    let u_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: param_bytes,
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let s_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: src_bytes,
        usage: wgpu::BufferUsages::STORAGE,
    });
    let d_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: byte_len,
        usage: wgpu::BufferUsages::STORAGE.union(wgpu::BufferUsages::COPY_SRC),
        mapped_at_creation: false,
    });
    let r_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: byte_len,
        usage: wgpu::BufferUsages::COPY_DST.union(wgpu::BufferUsages::MAP_READ),
        mapped_at_creation: false,
    });
    let layout = pipeline.get_bind_group_layout(0);
    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: u_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: s_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: d_buf.as_entire_binding() },
        ],
    });
    (pipeline, d_buf, r_buf, bg)
}

fn read_f32_buffer(
    device: &wgpu::Device,
    buffer: &wgpu::Buffer,
    count: usize,
) -> Result<Vec<f32>, Error> {
    let mapped: Arc<Mutex<Option<Result<(), wgpu::BufferAsyncError>>>> = Arc::default();
    let slot = Arc::clone(&mapped);
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |res| {
        if let Ok(mut guard) = slot.lock() {
            *guard = Some(res);
        }
    });
    let gpu = |e: &dyn std::fmt::Display| Error::Gpu(e.to_string());
    device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| gpu(&e))?;
    let state = mapped.lock().map_err(|e| gpu(&e))?.take();
    match state {
        Some(Ok(())) => {}
        Some(Err(e)) => return Err(gpu(&e)),
        None => return Err(Error::Gpu("compute buffer was not read back".into())),
    }
    let range = buffer.slice(..).get_mapped_range().map_err(|e| gpu(&e))?;
    let mut out = Vec::with_capacity(count);
    for chunk in range.as_chunks::<4>().0.iter().take(count) {
        out.push(f32::from_le_bytes(*chunk));
    }
    drop(range);
    buffer.unmap();
    Ok(out)
}
