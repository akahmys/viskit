//! Windowed viewer for a brodo `f32` grid: its isosurface and a moving slice (ADR-0027).
//!
//! Run as: `cargo run -p viskit-render --example view -- FILE [ISO]`

use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use brodo::view::GridView;
use viskit_core::{DataObject, LEAF_EDGE, SparseVolume};
use viskit_render::{Actor, Axis, Camera, ColourMap, Scene, Screen};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowAttributes, WindowId};

/// Radians turned per logical pixel dragged.
const ORBIT_SENSITIVITY: f64 = 0.008;
/// Maximum pitch angle from the horizontal plane, keeping view up off the view direction.
const MAX_ELEVATION: f64 = 1.55;
/// Scale multiplier per scroll line.
const ZOOM_BASE: f64 = 0.9;

fn main() -> ExitCode {
    match run(std::env::args().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            drop(writeln!(std::io::stderr(), "error: {message}"));
            ExitCode::FAILURE
        }
    }
}

fn run(args: impl IntoIterator<Item = String>) -> Result<(), String> {
    let (path, iso) = parse_args(args)?;
    let model = load_model(&path, iso)?;
    let event_loop = EventLoop::new().map_err(|e| format!("failed to open event loop: {e}"))?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = App::new(model);
    event_loop.run_app(&mut app).map_err(|e| format!("event loop failed: {e}"))?;
    if let Some(error) = app.error {
        return Err(error);
    }
    Ok(())
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<(PathBuf, f32), String> {
    let items: Vec<String> = args.into_iter().collect();
    match items.as_slice() {
        [file] => Ok((PathBuf::from(file), 0.0)),
        [file, iso_str] => {
            let iso: f32 = iso_str
                .parse()
                .map_err(|e| format!("invalid isosurface value '{iso_str}': {e}"))?;
            if !iso.is_finite() {
                return Err(format!("isosurface value '{iso_str}' must be finite"));
            }
            Ok((PathBuf::from(file), iso))
        }
        _ => Err("usage: view FILE [ISO]".into()),
    }
}

/// The loaded datasets and precomputed colour map and isosurface actor.
struct Model {
    blocks: DataObject,
    isosurface: Actor,
    colour_map: ColourMap,
    state: ViewState,
}

fn load_model(path: &std::path::Path, iso: f32) -> Result<Model, String> {
    let raw = std::fs::read(path).map_err(|e| format!("cannot read '{}': {e}", path.display()))?;
    let mut aligned = vec![0_u8; raw.len() + 31];
    let offset = aligned.as_ptr().align_offset(32);
    let slice = aligned
        .get_mut(offset..offset + raw.len())
        .ok_or_else(|| "alignment buffer too small".to_owned())?;
    slice.copy_from_slice(&raw);
    let view = GridView::<f32>::new(slice)
        .map_err(|e| format!("'{}' is not a brodo f32 grid: {e}", path.display()))?;
    let sparse =
        viskit_brodo::to_sparse(&view).map_err(|e| format!("cannot convert to sparse: {e}"))?;
    let blocks = viskit_brodo::to_multiblock(&view, "field")
        .map_err(|e| format!("cannot convert to multiblock: {e}"))?;
    let (bmin, bmax) = volume_bounds(&sparse);
    let range = value_range(&sparse);
    let colour_map = ColourMap::new(
        vec![(0.0, [40, 80, 200]), (0.5, [240, 240, 240]), (1.0, [200, 50, 40])],
        range,
        [180, 180, 0],
    )
    .map_err(|e| format!("cannot build colour map: {e}"))?;
    let isosurface = Actor::isosurface(&DataObject::Sparse(sparse), iso, [215, 225, 235])
        .map_err(|e| format!("cannot build isosurface: {e}"))?;
    Ok(Model {
        blocks: DataObject::Multi(blocks),
        isosurface,
        colour_map,
        state: ViewState::new(bmin, bmax),
    })
}

fn volume_bounds(volume: &SparseVolume) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let mut extend = |origin: [i32; 3], edge: u32| {
        for i in 0..3 {
            let a = f64::from(origin[i]);
            let b = a + f64::from(edge);
            lo[i] = lo[i].min(a);
            hi[i] = hi[i].max(b);
        }
    };
    for &origin in volume.leaves() {
        extend(origin, LEAF_EDGE);
    }
    for tile in volume.tiles() {
        extend(tile.origin(), tile.edge());
    }
    if lo[0].is_finite() { (lo, hi) } else { ([0.0; 3], [1.0; 3]) }
}

fn value_range(volume: &SparseVolume) -> [f64; 2] {
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    let mut record = |v: f32| {
        let v = f64::from(v);
        if v.is_finite() {
            low = low.min(v);
            high = high.max(v);
        }
    };
    record(volume.background());
    for tile in volume.tiles() {
        record(tile.value());
    }
    for n in 0..volume.leaves().len() {
        if let Some(leaf) = volume.leaf(n) {
            for &v in leaf {
                record(v);
            }
        }
    }
    if !low.is_finite() {
        [0.0, 1.0]
    } else if low < high {
        [low, high]
    } else {
        [low - 0.5, high + 0.5]
    }
}

/// Camera and slice state, independent of any window so it is unit-tested directly.
#[derive(Debug, Clone, PartialEq)]
struct ViewState {
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    focal: [f64; 3],
    azimuth: f64,
    elevation: f64,
    distance: f64,
    scale: f64,
    min_scale: f64,
    max_scale: f64,
    axis: Axis,
    slice_at: f64,
}

impl ViewState {
    fn new(bounds_min: [f64; 3], bounds_max: [f64; 3]) -> Self {
        let focal = [0, 1, 2].map(|i| 0.5 * (bounds_min[i] + bounds_max[i]));
        let extent = [0, 1, 2].map(|i| (bounds_max[i] - bounds_min[i]).max(1.0));
        let diagonal =
            (extent[0] * extent[0] + extent[1] * extent[1] + extent[2] * extent[2]).sqrt();
        let scale = 0.6 * diagonal;
        let axis = Axis::Z;
        let slice_at = centre_slice(bounds_min, bounds_max, axis);
        Self {
            bounds_min,
            bounds_max,
            focal,
            azimuth: 0.7,
            elevation: 0.45,
            distance: diagonal,
            scale,
            min_scale: scale * 1e-3,
            max_scale: scale * 1e3,
            axis,
            slice_at,
        }
    }

    /// Turns the camera about its focal point from a pointer drag in pixels.
    fn orbit(&mut self, dx: f64, dy: f64) {
        self.azimuth -= dx * ORBIT_SENSITIVITY;
        self.elevation =
            (self.elevation + dy * ORBIT_SENSITIVITY).clamp(-MAX_ELEVATION, MAX_ELEVATION);
    }

    /// Changes the parallel scale from a wheel scroll in lines (positive zooms in).
    fn zoom(&mut self, scroll_lines: f64) {
        self.scale =
            (self.scale * ZOOM_BASE.powf(scroll_lines)).clamp(self.min_scale, self.max_scale);
    }

    /// Chooses the slice's axis and places it at the centre of the bounds along that axis.
    fn set_axis(&mut self, axis: Axis) {
        self.axis = axis;
        self.slice_at = centre_slice(self.bounds_min, self.bounds_max, axis);
    }

    /// Moves the slice by `delta` voxels, clamped inside the volume's bounds.
    fn step_slice(&mut self, delta: f64) {
        let (lo, hi) = slice_limits(self.bounds_min, self.bounds_max, self.axis);
        self.slice_at = (self.slice_at + delta).clamp(lo, hi);
    }

    fn camera(&self) -> Result<Camera, viskit_render::Error> {
        let cos_e = self.elevation.cos();
        let offset = [
            self.distance * cos_e * self.azimuth.cos(),
            self.distance * cos_e * self.azimuth.sin(),
            self.distance * self.elevation.sin(),
        ];
        let position = [0, 1, 2].map(|i| self.focal[i] + offset[i]);
        Camera::parallel(self.focal, position, [0.0, 0.0, 1.0], self.scale)
    }
}

fn axis_index(axis: Axis) -> usize {
    match axis {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
    }
}

fn slice_limits(min: [f64; 3], max: [f64; 3], axis: Axis) -> (f64, f64) {
    let i = axis_index(axis);
    if max[i] - min[i] >= 1.0 {
        (min[i] + 0.5, max[i] - 0.5)
    } else {
        let mid = 0.5 * (min[i] + max[i]);
        (mid, mid)
    }
}

fn centre_slice(min: [f64; 3], max: [f64; 3], axis: Axis) -> f64 {
    let i = axis_index(axis);
    let (lo, hi) = slice_limits(min, max, axis);
    ((0.5 * (min[i] + max[i])).floor() + 0.5).clamp(lo, hi)
}

struct App {
    model: Model,
    window: Option<Arc<Window>>,
    screen: Option<Screen>,
    slice_actor: Option<Actor>,
    dragging: bool,
    last_cursor: Option<(f64, f64)>,
    dirty: bool,
    error: Option<String>,
}

impl App {
    fn new(model: Model) -> Self {
        Self {
            model,
            window: None,
            screen: None,
            slice_actor: None,
            dragging: false,
            last_cursor: None,
            dirty: true,
            error: None,
        }
    }

    fn rebuild_slice(&mut self) -> Result<(), String> {
        let actor = Actor::slice(
            &self.model.blocks,
            self.model.state.axis,
            self.model.state.slice_at,
            &self.model.colour_map,
        )
        .map_err(|e| format!("cannot slice volume: {e}"))?;
        self.slice_actor = Some(actor);
        Ok(())
    }

    fn request_redraw(&mut self) {
        self.dirty = true;
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn draw_frame(&mut self) -> Result<(), String> {
        if !self.dirty {
            return Ok(());
        }
        if self.slice_actor.is_none() {
            self.rebuild_slice()?;
        }
        let camera = self.model.state.camera().map_err(|e| format!("invalid camera: {e}"))?;
        let mut scene = Scene::new(camera, [24, 28, 36]);
        scene.add(self.model.isosurface.clone());
        if let Some(slice) = &self.slice_actor {
            scene.add(slice.clone());
        }
        if let Some(screen) = &self.screen {
            screen.draw(&scene).map_err(|e| format!("draw failed: {e}"))?;
        }
        self.dirty = false;
        Ok(())
    }

    fn handle_key(&mut self, event_loop: &ActiveEventLoop, key: &Key) -> Result<(), String> {
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "winit::keyboard::Key has many keys this viewer does not bind"
        )]
        match key {
            Key::Named(NamedKey::Escape) => event_loop.exit(),
            Key::Named(NamedKey::ArrowUp) => {
                self.model.state.step_slice(1.0);
                self.rebuild_slice()?;
                self.request_redraw();
            }
            Key::Named(NamedKey::ArrowDown) => {
                self.model.state.step_slice(-1.0);
                self.rebuild_slice()?;
                self.request_redraw();
            }
            Key::Character(text) => {
                let axis = match text.as_str() {
                    "x" | "X" => Some(Axis::X),
                    "y" | "Y" => Some(Axis::Y),
                    "z" | "Z" => Some(Axis::Z),
                    _ => None,
                };
                if let Some(axis) = axis {
                    self.model.state.set_axis(axis);
                    self.rebuild_slice()?;
                    self.request_redraw();
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, message: String) {
        self.error = Some(message);
        event_loop.exit();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = WindowAttributes::default()
            .with_title("viskit")
            .with_inner_size(LogicalSize::new(800.0, 600.0));
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => return self.fail(event_loop, format!("cannot create window: {e}")),
        };
        let size = window.inner_size();
        let screen = match Screen::new(Arc::clone(&window), size.width, size.height) {
            Ok(s) => s,
            Err(e) => return self.fail(event_loop, format!("cannot open screen: {e}")),
        };
        self.window = Some(window);
        self.screen = Some(screen);
        self.request_redraw();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "winit::event::WindowEvent has many events this viewer ignores"
        )]
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                match self.screen.as_mut().map_or(Ok(()), |s| s.resize(size.width, size.height)) {
                    Ok(()) => self.request_redraw(),
                    Err(err) => self.fail(event_loop, format!("cannot resize screen: {err}")),
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                self.dragging = state == ElementState::Pressed;
                if !self.dragging {
                    self.last_cursor = None;
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let current = (position.x, position.y);
                if self.dragging
                    && let Some((lx, ly)) = self.last_cursor
                {
                    self.model.state.orbit(current.0 - lx, current.1 - ly);
                    self.request_redraw();
                }
                self.last_cursor = Some(current);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y),
                    MouseScrollDelta::PixelDelta(pos) => pos.y / 40.0,
                };
                self.model.state.zoom(lines);
                self.request_redraw();
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if let Err(err) = self.handle_key(event_loop, &event.logical_key) {
                    self.fail(event_loop, err);
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(err) = self.draw_frame() {
                    self.fail(event_loop, err);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_args_accepts_file_and_optional_iso_and_refuses_bad_input() {
        assert_eq!(parse_args(["a.bin".into()]), Ok((PathBuf::from("a.bin"), 0.0)));
        assert_eq!(parse_args(["a.bin".into(), "1.5".into()]), Ok((PathBuf::from("a.bin"), 1.5)));
        assert!(parse_args(std::iter::empty()).is_err());
        assert!(parse_args(["a.bin".into(), "NaN".into()]).is_err());
        assert!(parse_args(["a.bin".into(), "0".into(), "extra".into()]).is_err());
    }

    #[test]
    fn orbit_turns_camera_and_clamps_elevation_away_from_poles() {
        let mut state = ViewState::new([0.0, 0.0, 0.0], [16.0, 16.0, 16.0]);
        let before = state.camera().expect("initial camera");
        state.orbit(50.0, 20.0);
        assert_ne!(state.camera().expect("orbited camera"), before);
        state.orbit(0.0, 100_000.0);
        assert!(state.camera().is_ok());
        state.orbit(0.0, -200_000.0);
        assert!(state.camera().is_ok());
    }

    #[test]
    fn zoom_changes_scale_and_clamps_to_positive_bounds() {
        let mut state = ViewState::new([0.0, 0.0, 0.0], [16.0, 16.0, 16.0]);
        let initial = state.scale;
        state.zoom(2.0);
        assert!(state.scale < initial);
        state.zoom(-4.0);
        assert!(state.scale > initial);
        state.zoom(100_000.0);
        assert!(state.scale > 0.0 && state.camera().is_ok());
        state.zoom(-100_000.0);
        assert!(state.scale.is_finite() && state.camera().is_ok());
    }

    #[test]
    fn slice_axis_switch_and_voxel_steps_stay_within_bounds() {
        let mut state = ViewState::new([0.0, -8.0, 10.0], [8.0, 8.0, 20.0]);
        assert_eq!(state.axis, Axis::Z);
        assert!((state.slice_at - 15.5).abs() < 1e-12);
        state.step_slice(1.0);
        assert!((state.slice_at - 16.5).abs() < 1e-12);
        state.step_slice(100.0);
        assert!((state.slice_at - 19.5).abs() < 1e-12);
        state.step_slice(-100.0);
        assert!((state.slice_at - 10.5).abs() < 1e-12);

        state.set_axis(Axis::X);
        assert_eq!(state.axis, Axis::X);
        assert!((state.slice_at - 4.5).abs() < 1e-12);
        state.set_axis(Axis::Y);
        assert_eq!(state.axis, Axis::Y);
        assert!((state.slice_at - 0.5).abs() < 1e-12);
    }

    #[test]
    fn load_model_reads_brodo_f32_grid_and_refuses_other_value_types() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../viskit-brodo/tests/data");
        let model = load_model(&dir.join("frozen_v2_f32.bin"), 0.0).expect("f32 grid loads");
        let slice =
            Actor::slice(&model.blocks, model.state.axis, model.state.slice_at, &model.colour_map);
        assert!(slice.is_ok(), "{slice:?}");
        assert!(model.state.camera().is_ok());

        let refused = load_model(&dir.join("frozen_v2_f64x3.bin"), 0.0);
        assert!(refused.is_err());
    }
}
