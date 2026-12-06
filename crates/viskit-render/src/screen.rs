//! A screen: a surface on a window or canvas drawn by the same pass as [`crate::Renderer`]
//! (ADR-0027).

#[cfg(test)]
use std::sync::{Arc, Mutex};

use crate::renderer::{Gpu, scoped_async};
use crate::{Error, Scene};

/// A surface on a window or canvas to draw scenes onto (ADR-0027).
#[derive(Debug)]
pub struct Screen {
    backend: Backend,
    format: wgpu::TextureFormat,
    alpha_mode: wgpu::CompositeAlphaMode,
    config: Option<wgpu::SurfaceConfiguration>,
}

impl Screen {
    /// Opens a screen on `target` of `width` by `height` physical pixels asynchronously, for
    /// WebAssembly and async callers (ADR-0028).
    ///
    /// Requests an adapter compatible with the surface from wgpu's default and environment
    /// settings (`WGPU_BACKEND` among them). A side of zero leaves the surface unconfigured
    /// until [`Screen::resize`]; a side above the device's `max_texture_dimension_2d` is
    /// clamped to that limit.
    ///
    /// # Errors
    ///
    /// [`Error::Gpu`] if wgpu cannot create the surface or refuses the pipeline,
    /// [`Error::NoAdapter`] if wgpu offers no compatible adapter or device, and
    /// [`Error::NoFormat`] if the surface offers neither `Bgra8Unorm` nor `Rgba8Unorm`.
    pub async fn new_async(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> Result<Self, Error> {
        let descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
        let instance = wgpu::Instance::new(descriptor);
        let surface = instance.create_surface(target).map_err(|e| Error::Gpu(e.to_string()))?;
        let options = adapter_options(&surface);
        let adapter = instance
            .request_adapter(&options)
            .await
            .map_err(|e| Error::NoAdapter(e.to_string()))?;
        let capabilities = surface.get_capabilities(&adapter);
        let format = choose_format(&capabilities.formats)?;
        let alpha_mode = choose_alpha_mode(&capabilities.alpha_modes);
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .map_err(|e| Error::NoAdapter(e.to_string()))?;
        let gpu = Gpu::from_device_async(device, queue, format).await?;
        let mut screen =
            Self { backend: Backend::Surface { surface, gpu }, format, alpha_mode, config: None };
        screen.resize_async(width, height).await?;
        Ok(screen)
    }

    /// Opens a screen on `target` of `width` by `height` physical pixels, requesting an
    /// adapter compatible with the surface from wgpu's default and environment settings
    /// (`WGPU_BACKEND` among them).
    ///
    /// A side of zero leaves the surface unconfigured until [`Screen::resize`]; a side above
    /// the device's `max_texture_dimension_2d` is clamped to that limit.
    ///
    /// # Errors
    ///
    /// [`Error::Gpu`] if wgpu cannot create the surface or refuses the pipeline,
    /// [`Error::NoAdapter`] if wgpu offers no compatible adapter or device, and
    /// [`Error::NoFormat`] if the surface offers neither `Bgra8Unorm` nor `Rgba8Unorm`.
    pub fn new(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> Result<Self, Error> {
        pollster::block_on(Self::new_async(target, width, height))
    }

    /// Reconfigures the surface asynchronously for `width` by `height` physical pixels, for
    /// WebAssembly and async callers (ADR-0028); a side of zero leaves it unconfigured until
    /// the next non-zero resize, and a side above the device's `max_texture_dimension_2d` is
    /// clamped to that limit.
    ///
    /// # Errors
    ///
    /// [`Error::Gpu`] if wgpu reports an error while configuring the surface.
    pub async fn resize_async(&mut self, width: u32, height: u32) -> Result<(), Error> {
        let max = self.backend.max_texture_dimension_2d();
        let config = surface_config(self.format, self.alpha_mode, width, height, max);
        if let Some(config) = &config {
            self.backend.configure_surface_async(config).await?;
        }
        self.config = config;
        Ok(())
    }

    /// Reconfigures the surface for `width` by `height` physical pixels; a side of zero
    /// leaves it unconfigured until the next non-zero resize, and a side above the device's
    /// `max_texture_dimension_2d` is clamped to that limit.
    ///
    /// # Errors
    ///
    /// [`Error::Gpu`] if wgpu reports an error while configuring the surface.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), Error> {
        pollster::block_on(self.resize_async(width, height))
    }

    /// Draws `scene` to the surface and presents it asynchronously, for WebAssembly and
    /// async callers (ADR-0028).
    ///
    /// Draws nothing and returns `Ok(())` when the surface is unconfigured (zero width or
    /// height), occluded, or timed out. A surface lost or out of date is reconfigured and
    /// drawn once more.
    ///
    /// # Errors
    ///
    /// [`Error::TooManyCorners`] if one draw call cannot count the scene's corners, and
    /// [`Error::Gpu`] if wgpu reports an error or the surface still fails after one
    /// reconfigure.
    pub async fn draw_async(&self, scene: &Scene) -> Result<(), Error> {
        let Some(config) = &self.config else {
            return Ok(());
        };
        let Some(frame) = self.acquire(config).await? else {
            return Ok(());
        };
        self.backend.draw_and_present(scene, frame, config.width, config.height).await
    }

    /// Draws `scene` to the surface and presents it.
    ///
    /// Draws nothing and returns `Ok(())` when the surface is unconfigured (zero width or
    /// height), occluded, or timed out. A surface lost or out of date is reconfigured and
    /// drawn once more.
    ///
    /// # Errors
    ///
    /// [`Error::TooManyCorners`] if one draw call cannot count the scene's corners, and
    /// [`Error::Gpu`] if wgpu reports an error or the surface still fails after one
    /// reconfigure.
    pub fn draw(&self, scene: &Scene) -> Result<(), Error> {
        pollster::block_on(self.draw_async(scene))
    }

    /// Acquires the next surface texture, reconfiguring once on `Lost` or `Outdated`.
    async fn acquire(&self, config: &wgpu::SurfaceConfiguration) -> Result<Option<Frame>, Error> {
        match self.backend.next_frame() {
            AcquireOutcome::Frame(frame) => Ok(Some(frame)),
            AcquireOutcome::Skip => Ok(None),
            AcquireOutcome::Fail(msg) => Err(Error::Gpu(msg.into())),
            AcquireOutcome::Retry(_) => {
                self.backend.configure_surface_async(config).await?;
                match self.backend.next_frame() {
                    AcquireOutcome::Frame(frame) => Ok(Some(frame)),
                    AcquireOutcome::Skip => Ok(None),
                    AcquireOutcome::Retry(msg) | AcquireOutcome::Fail(msg) => {
                        Err(Error::Gpu(msg.into()))
                    }
                }
            }
        }
    }
}

#[derive(Debug)]
enum Backend {
    Surface {
        surface: wgpu::Surface<'static>,
        gpu: Gpu,
    },
    #[cfg(test)]
    Mock(Arc<Mutex<tests::MockSurface>>),
}

#[derive(Debug)]
enum Frame {
    Surface(wgpu::SurfaceTexture),
    #[cfg(test)]
    Mock,
}

impl Backend {
    fn max_texture_dimension_2d(&self) -> u32 {
        match self {
            Self::Surface { gpu, .. } => gpu.device().limits().max_texture_dimension_2d,
            #[cfg(test)]
            Self::Mock(mock) => mock.lock().map_or(0, |m| m.max_dim),
        }
    }

    async fn configure_surface_async(
        &self,
        config: &wgpu::SurfaceConfiguration,
    ) -> Result<(), Error> {
        match self {
            Self::Surface { surface, gpu } => {
                scoped_async(gpu.device(), || {
                    surface.configure(gpu.device(), config);
                    Ok(())
                })
                .await
            }
            #[cfg(test)]
            Self::Mock(mock) => {
                let mut guard = mock.lock().map_err(|_| Error::Gpu("mock locked".into()))?;
                if let Some(msg) = guard.configure_error.take() {
                    return Err(Error::Gpu(msg.into()));
                }
                guard.configured.push((config.width, config.height));
                Ok(())
            }
        }
    }

    fn next_frame(&self) -> AcquireOutcome {
        match self {
            Self::Surface { surface, .. } => acquire_outcome(surface.get_current_texture()),
            #[cfg(test)]
            Self::Mock(mock) => mock.lock().map_or(AcquireOutcome::Fail("mock locked"), |mut m| {
                m.outcomes.pop_front().unwrap_or(AcquireOutcome::Fail("mock exhausted"))
            }),
        }
    }

    async fn draw_and_present(
        &self,
        scene: &Scene,
        frame: Frame,
        width: u32,
        height: u32,
    ) -> Result<(), Error> {
        match (self, frame) {
            (Self::Surface { gpu, .. }, Frame::Surface(texture)) => {
                let view = texture.texture.create_view(&Default::default());
                gpu.draw_to_view_async(scene, &view, width, height, |_| {}).await?;
                gpu.queue().present(texture);
                Ok(())
            }
            #[cfg(test)]
            (Self::Mock(mock), Frame::Mock) => {
                if let Ok(mut m) = mock.lock() {
                    m.presented.push((width, height));
                }
                Ok(())
            }
            #[cfg(test)]
            (Self::Surface { .. }, Frame::Mock) | (Self::Mock(_), Frame::Surface(_)) => {
                Err(Error::Gpu("mismatched backend and frame".into()))
            }
        }
    }
}

/// Adapter options requiring compatibility with `surface`, keeping wgpu's other defaults.
fn adapter_options<S>(surface: S) -> wgpu::RequestAdapterOptionsBase<S> {
    wgpu::RequestAdapterOptionsBase { compatible_surface: Some(surface), ..Default::default() }
}

/// The first of `Bgra8Unorm` and `Rgba8Unorm` that `formats` offers, so that a window
/// shows the same bytes as [`crate::Image`].
fn choose_format(formats: &[wgpu::TextureFormat]) -> Result<wgpu::TextureFormat, Error> {
    formats
        .iter()
        .copied()
        .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
        .ok_or_else(|| Error::NoFormat(formats.iter().map(|f| format!("{f:?}")).collect()))
}

/// `Opaque` when the surface offers it, otherwise the first offered mode, or `Auto` if
/// `modes` is empty.
fn choose_alpha_mode(modes: &[wgpu::CompositeAlphaMode]) -> wgpu::CompositeAlphaMode {
    if modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
        wgpu::CompositeAlphaMode::Opaque
    } else {
        modes.first().copied().unwrap_or(wgpu::CompositeAlphaMode::Auto)
    }
}

/// The surface configuration for `width` by `height` pixels, or `None` when a side is zero.
fn surface_config(
    format: wgpu::TextureFormat,
    alpha_mode: wgpu::CompositeAlphaMode,
    width: u32,
    height: u32,
    max: u32,
) -> Option<wgpu::SurfaceConfiguration> {
    if width == 0 || height == 0 || max == 0 {
        return None;
    }
    Some(wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        color_space: wgpu::SurfaceColorSpace::Auto,
        width: width.min(max),
        height: height.min(max),
        present_mode: wgpu::PresentMode::Fifo,
        desired_maximum_frame_latency: 2,
        alpha_mode,
        view_formats: Vec::new(),
    })
}

/// How [`Screen::draw`] responds to `Surface::get_current_texture`.
#[derive(Debug)]
enum AcquireOutcome {
    Frame(Frame),
    Retry(&'static str),
    Skip,
    Fail(&'static str),
}

fn acquire_outcome(current: wgpu::CurrentSurfaceTexture) -> AcquireOutcome {
    match current {
        wgpu::CurrentSurfaceTexture::Success(frame)
        | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
            AcquireOutcome::Frame(Frame::Surface(frame))
        }
        wgpu::CurrentSurfaceTexture::Lost => AcquireOutcome::Retry("surface lost"),
        wgpu::CurrentSurfaceTexture::Outdated => AcquireOutcome::Retry("surface outdated"),
        wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
            AcquireOutcome::Skip
        }
        wgpu::CurrentSurfaceTexture::Validation => AcquireOutcome::Fail("surface validation error"),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Arc;

    use viskit_core::{CellArray, DataArray, DataObject, Points, PolyData, SparseVolume};

    use super::*;
    use crate::{Actor, Camera, Renderer};

    #[derive(Debug)]
    pub(super) struct MockSurface {
        pub(super) max_dim: u32,
        pub(super) outcomes: VecDeque<AcquireOutcome>,
        pub(super) configure_error: Option<&'static str>,
        pub(super) configured: Vec<(u32, u32)>,
        pub(super) presented: Vec<(u32, u32)>,
    }

    impl MockSurface {
        fn new(
            max_dim: u32,
            outcomes: impl IntoIterator<Item = AcquireOutcome>,
        ) -> Arc<Mutex<Self>> {
            Arc::new(Mutex::new(Self {
                max_dim,
                outcomes: outcomes.into_iter().collect(),
                configure_error: None,
                configured: Vec::new(),
                presented: Vec::new(),
            }))
        }

        fn counts(mock: &Arc<Mutex<Self>>) -> (usize, usize) {
            let guard = mock.lock().expect("lock");
            (guard.configured.len(), guard.presented.len())
        }
    }

    impl Screen {
        fn mock(mock: Arc<Mutex<MockSurface>>, width: u32, height: u32) -> Self {
            let mut screen = Self {
                backend: Backend::Mock(mock),
                format: wgpu::TextureFormat::Bgra8Unorm,
                alpha_mode: wgpu::CompositeAlphaMode::Opaque,
                config: None,
            };
            screen.resize(width, height).expect("mock resize");
            screen
        }
    }

    fn empty_scene() -> Scene {
        let camera = Camera::parallel([0.0, 0.0, 0.0], [0.0, 0.0, 5.0], [0.0, 1.0, 0.0], 2.0)
            .expect("valid camera");
        Scene::new(camera, [10, 20, 30])
    }

    #[test]
    fn screen_resize_configures_clamps_and_unconfigures_on_zero() -> Result<(), Error> {
        let mock = MockSurface::new(4096, [AcquireOutcome::Frame(Frame::Mock)]);
        let mut screen = Screen::mock(Arc::clone(&mock), 0, 0);
        let scene = empty_scene();
        assert!(mock.lock().expect("lock").configured.is_empty());

        screen.draw(&scene)?;
        {
            let guard = mock.lock().expect("lock");
            assert!(guard.presented.is_empty());
            assert_eq!(guard.outcomes.len(), 1);
        }

        screen.resize(800, 600)?;
        assert_eq!(mock.lock().expect("lock").configured, vec![(800, 600)]);

        screen.resize(5000, 6000)?;
        assert_eq!(mock.lock().expect("lock").configured, vec![(800, 600), (4096, 4096)]);

        mock.lock().expect("lock").configure_error = Some("configure failed");
        assert_eq!(screen.resize(1024, 768), Err(Error::Gpu("configure failed".into())));
        assert_eq!(mock.lock().expect("lock").configured, vec![(800, 600), (4096, 4096)]);

        screen.resize(0, 600)?;
        screen.draw(&scene)?;
        {
            let guard = mock.lock().expect("lock");
            assert_eq!(guard.configured, vec![(800, 600), (4096, 4096)]);
            assert!(guard.presented.is_empty());
            assert_eq!(guard.outcomes.len(), 1);
        }
        Ok(())
    }

    #[test]
    fn screen_draw_presents_retries_once_skips_and_fails_as_documented() -> Result<(), Error> {
        let scene = empty_scene();
        let mock = MockSurface::new(
            4096,
            [
                AcquireOutcome::Frame(Frame::Mock),
                AcquireOutcome::Retry("surface lost"),
                AcquireOutcome::Frame(Frame::Mock),
                AcquireOutcome::Retry("surface outdated"),
                AcquireOutcome::Skip,
                AcquireOutcome::Retry("surface lost"),
                AcquireOutcome::Retry("second retry"),
                AcquireOutcome::Retry("surface outdated"),
                AcquireOutcome::Fail("second fail"),
                AcquireOutcome::Skip,
                AcquireOutcome::Fail("surface validation error"),
            ],
        );
        let screen = Screen::mock(Arc::clone(&mock), 800, 600);

        // Normal frame presents without reconfiguring.
        screen.draw(&scene)?;
        assert_eq!(MockSurface::counts(&mock), (1, 1));
        assert_eq!(mock.lock().expect("lock").presented, vec![(800, 600)]);

        // Lost -> Frame reconfigures once and presents.
        screen.draw(&scene)?;
        assert_eq!(MockSurface::counts(&mock), (2, 2));

        // Outdated -> Skip reconfigures once and skips presenting.
        screen.draw(&scene)?;
        assert_eq!(MockSurface::counts(&mock), (3, 2));

        // Retry -> Retry and Retry -> Fail fail with the second outcome's message after one reconfigure.
        assert_eq!(screen.draw(&scene), Err(Error::Gpu("second retry".into())));
        assert_eq!(MockSurface::counts(&mock), (4, 2));
        assert_eq!(screen.draw(&scene), Err(Error::Gpu("second fail".into())));
        assert_eq!(MockSurface::counts(&mock), (5, 2));

        // Skip returns Ok without reconfiguring or presenting.
        screen.draw(&scene)?;
        assert_eq!(MockSurface::counts(&mock), (5, 2));

        // Fail returns Error::Gpu without reconfiguring or presenting.
        assert_eq!(screen.draw(&scene), Err(Error::Gpu("surface validation error".into())));
        assert_eq!(MockSurface::counts(&mock), (5, 2));
        assert!(mock.lock().expect("lock").outcomes.is_empty());
        Ok(())
    }

    #[test]
    fn screen_draw_async_presents_and_propagates_errors() -> Result<(), Error> {
        let scene = empty_scene();
        let mock = MockSurface::new(
            4096,
            [
                AcquireOutcome::Frame(Frame::Mock),
                AcquireOutcome::Retry("surface lost"),
                AcquireOutcome::Fail("surface validation error"),
            ],
        );
        let screen = Screen::mock(Arc::clone(&mock), 800, 600);
        pollster::block_on(screen.draw_async(&scene))?;
        assert_eq!(mock.lock().expect("lock").presented, vec![(800, 600)]);
        mock.lock().expect("lock").configure_error = Some("reconfigure failed");
        assert_eq!(
            pollster::block_on(screen.draw_async(&scene)),
            Err(Error::Gpu("reconfigure failed".into()))
        );
        assert_eq!(
            pollster::block_on(screen.draw_async(&scene)),
            Err(Error::Gpu("surface validation error".into()))
        );
        Ok(())
    }

    #[test]
    fn adapter_options_requires_compatibility_with_the_given_surface() {
        let options = adapter_options("surface");
        assert_eq!(options.compatible_surface, Some("surface"));
        assert_eq!(options.power_preference, wgpu::PowerPreference::None);
        assert!(!options.force_fallback_adapter);
    }

    #[test]
    fn choose_format_picks_first_8_bit_non_srgb_format_and_refuses_others() {
        use wgpu::TextureFormat::{Bgra8Unorm, Bgra8UnormSrgb, Rgb10a2Unorm, Rgba8Unorm};
        assert_eq!(choose_format(&[Bgra8UnormSrgb, Bgra8Unorm, Rgba8Unorm]), Ok(Bgra8Unorm));
        assert_eq!(choose_format(&[Rgba8Unorm, Bgra8Unorm]), Ok(Rgba8Unorm));
        assert_eq!(
            choose_format(&[Bgra8UnormSrgb, Rgb10a2Unorm]),
            Err(Error::NoFormat(vec!["Bgra8UnormSrgb".into(), "Rgb10a2Unorm".into()]))
        );
        assert_eq!(choose_format(&[]), Err(Error::NoFormat(Vec::new())));
    }

    #[test]
    fn choose_alpha_mode_prefers_opaque_then_first_then_auto() {
        use wgpu::CompositeAlphaMode::{Auto, Inherit, Opaque, PreMultiplied};
        assert_eq!(choose_alpha_mode(&[PreMultiplied, Opaque]), Opaque);
        assert_eq!(choose_alpha_mode(&[PreMultiplied, Inherit]), PreMultiplied);
        assert_eq!(choose_alpha_mode(&[]), Auto);
    }

    #[test]
    fn surface_config_leaves_zero_sides_unconfigured_and_clamps_to_max() {
        let f = wgpu::TextureFormat::Bgra8Unorm;
        let alpha = wgpu::CompositeAlphaMode::PreMultiplied;
        assert!(surface_config(f, alpha, 0, 100, 4096).is_none());
        assert!(surface_config(f, alpha, 100, 0, 4096).is_none());
        assert!(surface_config(f, alpha, 100, 100, 0).is_none());
        let config = surface_config(f, alpha, 800, 600, 4096).expect("non-zero config");
        assert_eq!(
            (
                config.format,
                config.color_space,
                config.width,
                config.height,
                config.present_mode,
                config.alpha_mode,
            ),
            (f, wgpu::SurfaceColorSpace::Auto, 800, 600, wgpu::PresentMode::Fifo, alpha,)
        );
        let clamped = surface_config(f, alpha, 5000, 6000, 4096).expect("clamped config");
        assert_eq!((clamped.width, clamped.height), (4096, 4096));
    }

    #[test]
    fn acquire_outcome_retries_lost_or_outdated_skips_occluded_or_timeout_and_fails_validation() {
        assert!(matches!(
            acquire_outcome(wgpu::CurrentSurfaceTexture::Lost),
            AcquireOutcome::Retry("surface lost")
        ));
        assert!(matches!(
            acquire_outcome(wgpu::CurrentSurfaceTexture::Outdated),
            AcquireOutcome::Retry("surface outdated")
        ));
        assert!(matches!(
            acquire_outcome(wgpu::CurrentSurfaceTexture::Timeout),
            AcquireOutcome::Skip
        ));
        assert!(matches!(
            acquire_outcome(wgpu::CurrentSurfaceTexture::Occluded),
            AcquireOutcome::Skip
        ));
        assert!(matches!(
            acquire_outcome(wgpu::CurrentSurfaceTexture::Validation),
            AcquireOutcome::Fail("surface validation error")
        ));
    }

    /// Draws a scene with both triangles and an isosurface through the screen's `Bgra8Unorm`
    /// pipeline and holds its bytes, red and blue swapped, to `Renderer::draw`'s image
    /// (ADR-0027).
    #[test]
    fn bgra8_pass_matches_renderer_image_with_red_and_blue_swapped() -> Result<(), Error> {
        let points = Points::new(DataArray::F64(Arc::from([
            -2.0, -2.0, 1.0, 2.0, -2.0, 1.0, 0.0, 2.0, 1.0,
        ])))
        .expect("points");
        let polys = CellArray::new(Arc::from([0, 3]), Arc::from([0, 1, 2])).expect("polys");
        let none = CellArray::empty;
        let poly = PolyData::new(points, none(), none(), polys, none()).expect("poly");

        let mut leaf = Vec::with_capacity(512);
        for z in 0_u8..8 {
            for y in 0_u8..8 {
                for x in 0_u8..8 {
                    let dx = f32::from(x) + 0.5 - 4.0;
                    let dy = f32::from(y) + 0.5 - 4.0;
                    let dz = f32::from(z) + 0.5 - 4.0;
                    leaf.push((dx * dx + dy * dy + dz * dz).sqrt() - 2.5);
                }
            }
        }
        let sparse =
            SparseVolume::new(5.0, vec![[0, 0, 0]], Arc::from(leaf), Vec::new()).expect("sparse");

        let camera = Camera::parallel([2.0, 2.0, 2.0], [2.0, 2.0, 20.0], [0.0, 1.0, 0.0], 6.0)?;
        let mut scene = Scene::new(camera, [12, 34, 56]);
        scene.add(Actor::new(&poly, [200, 90, 40])?);
        scene.add(Actor::isosurface(&DataObject::Sparse(sparse), 0.0, [50, 180, 220])?);

        let image = Renderer::headless()?.draw(&scene, 64, 48)?;
        let bgra = Gpu::headless(wgpu::TextureFormat::Bgra8Unorm)?.draw_bytes(&scene, 64, 48)?;
        let swapped: Vec<u8> =
            bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
        assert_eq!(swapped, image.pixels());
        Ok(())
    }
}
