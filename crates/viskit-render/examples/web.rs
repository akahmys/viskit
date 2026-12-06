//! Browser viewer for a 16³ sphere SDF dataset: its isosurface and a moving slice via WebGPU
//! (ADR-0028).
//!
//! Build for WebAssembly and bundle with `wasm-bindgen` into `out/web/`.

fn main() {}

#[cfg(any(target_arch = "wasm32", test))]
mod viewer {
    use std::sync::Arc;

    use viskit_core::{
        Array, Attribute, Attributes, DataArray, DataObject, ImageData, LEAF_VALUES, SparseVolume,
    };
    use viskit_render::{Actor, Axis, Camera, ColourMap, Scene};

    /// Radians turned per logical pixel dragged.
    const ORBIT_SENSITIVITY: f64 = 0.008;
    /// Maximum pitch angle from the horizontal plane, keeping view up off the view direction.
    const MAX_ELEVATION: f64 = 1.55;
    /// Scale multiplier per scroll line.
    const ZOOM_BASE: f64 = 0.9;
    /// Voxels along each edge of the synthetic sphere volume.
    const GRID_EDGE: usize = 16;
    /// Sphere centre in voxel coordinates.
    const SPHERE_CENTRE: f64 = 8.0;
    /// Sphere radius in voxels.
    const SPHERE_RADIUS: f64 = 5.5;

    /// Synthetic sphere SDF dataset, prebuilt isosurface actor, colour map and view state.
    pub(super) struct Model {
        pub(super) grid: DataObject,
        pub(super) isosurface: Actor,
        pub(super) colour_map: ColourMap,
        pub(super) state: ViewState,
    }

    impl Model {
        pub(super) fn slice_actor(&self) -> Result<Actor, String> {
            Actor::slice(&self.grid, self.state.axis, self.state.slice_at, &self.colour_map)
                .map_err(|e| e.to_string())
        }

        pub(super) fn scene(&self, slice: &Actor) -> Result<Scene, String> {
            let camera = self.state.camera().map_err(|e| e.to_string())?;
            let mut scene = Scene::new(camera, [24, 28, 36]);
            scene.add(self.isosurface.clone());
            scene.add(slice.clone());
            Ok(scene)
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "synthetic f32 SDF values fit cleanly in single precision"
    )]
    fn sdf_value(x: usize, y: usize, z: usize) -> f32 {
        let dx = (x as f64) + 0.5 - SPHERE_CENTRE;
        let dy = (y as f64) + 0.5 - SPHERE_CENTRE;
        let dz = (z as f64) + 0.5 - SPHERE_CENTRE;
        ((dx * dx + dy * dy + dz * dz).sqrt() - SPHERE_RADIUS) as f32
    }

    fn build_sparse_sphere() -> Result<SparseVolume, String> {
        let mut leaves = Vec::with_capacity(8);
        let mut values = Vec::with_capacity(8 * LEAF_VALUES);
        for lz in [0_usize, 8] {
            for ly in [0_usize, 8] {
                for lx in [0_usize, 8] {
                    let ox = i32::try_from(lx).map_err(|e| e.to_string())?;
                    let oy = i32::try_from(ly).map_err(|e| e.to_string())?;
                    let oz = i32::try_from(lz).map_err(|e| e.to_string())?;
                    leaves.push([ox, oy, oz]);
                    for k in 0..8 {
                        for j in 0..8 {
                            for i in 0..8 {
                                values.push(sdf_value(lx + i, ly + j, lz + k));
                            }
                        }
                    }
                }
            }
        }
        SparseVolume::new(6.0, leaves, Arc::from(values), Vec::new()).map_err(|e| e.to_string())
    }

    fn build_image_sphere() -> Result<ImageData, String> {
        let mut scalars = Vec::with_capacity(GRID_EDGE * GRID_EDGE * GRID_EDGE);
        for z in 0..GRID_EDGE {
            for y in 0..GRID_EDGE {
                for x in 0..GRID_EDGE {
                    scalars.push(sdf_value(x, y, z));
                }
            }
        }
        let array =
            Array::new("sdf", 1, DataArray::F32(Arc::from(scalars))).map_err(|e| e.to_string())?;
        let mut cell_data = Attributes::new();
        let idx = cell_data.push(array);
        cell_data.set_active(Attribute::Scalars, idx).map_err(|e| e.to_string())?;
        let dims = [GRID_EDGE + 1; 3];
        let image = ImageData::new(dims, [0.0; 3], [1.0; 3]).map_err(|e| e.to_string())?;
        image.with_cell_data(cell_data).map_err(|e| e.to_string())
    }

    pub(super) fn build_model() -> Result<Model, String> {
        let sparse = build_sparse_sphere()?;
        let image = build_image_sphere()?;
        let colour_map = ColourMap::new(
            vec![(0.0, [40, 80, 200]), (0.4, [240, 240, 240]), (1.0, [200, 50, 40])],
            [-5.5, 8.5],
            [180, 180, 0],
        )
        .map_err(|e| e.to_string())?;
        let isosurface = Actor::isosurface(&DataObject::Sparse(sparse), 0.0, [215, 225, 235])
            .map_err(|e| e.to_string())?;
        let edge = 16.0;
        Ok(Model {
            grid: DataObject::Image(image),
            isosurface,
            colour_map,
            state: ViewState::new([0.0; 3], [edge; 3]),
        })
    }

    /// Camera and slice state, shared between native tests and the browser viewer.
    #[derive(Debug, Clone, PartialEq)]
    pub(super) struct ViewState {
        bounds_min: [f64; 3],
        bounds_max: [f64; 3],
        focal: [f64; 3],
        azimuth: f64,
        elevation: f64,
        distance: f64,
        pub(super) scale: f64,
        min_scale: f64,
        max_scale: f64,
        pub(super) axis: Axis,
        pub(super) slice_at: f64,
    }

    impl ViewState {
        pub(super) fn new(bounds_min: [f64; 3], bounds_max: [f64; 3]) -> Self {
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

        pub(super) fn orbit(&mut self, dx: f64, dy: f64) {
            self.azimuth -= dx * ORBIT_SENSITIVITY;
            self.elevation =
                (self.elevation + dy * ORBIT_SENSITIVITY).clamp(-MAX_ELEVATION, MAX_ELEVATION);
        }

        pub(super) fn zoom(&mut self, scroll_lines: f64) {
            self.scale =
                (self.scale * ZOOM_BASE.powf(scroll_lines)).clamp(self.min_scale, self.max_scale);
        }

        pub(super) fn set_axis(&mut self, axis: Axis) {
            self.axis = axis;
            self.slice_at = centre_slice(self.bounds_min, self.bounds_max, axis);
        }

        pub(super) fn step_slice(&mut self, delta: f64) {
            let (lo, hi) = slice_limits(self.bounds_min, self.bounds_max, self.axis);
            self.slice_at = (self.slice_at + delta).clamp(lo, hi);
        }

        pub(super) fn camera(&self) -> Result<Camera, viskit_render::Error> {
            let cos_e = self.elevation.cos();
            let offset = [
                self.distance * cos_e * self.azimuth.cos(),
                self.distance * cos_e * self.azimuth.sin(),
                self.distance * self.elevation.sin(),
            ];
            let position = [0, 1, 2].map(|i| self.focal[i] + offset[i]);
            Camera::parallel(self.focal, position, [0.0, 0.0, 1.0], self.scale)
        }

        pub(super) fn status_text(&self) -> String {
            let axis = match self.axis {
                Axis::X => 'X',
                Axis::Y => 'Y',
                Axis::Z => 'Z',
            };
            format!(
                "Axis: {axis} | Slice: {:.1} | Left-drag: orbit, Wheel: zoom, X/Y/Z: axis, Up/Down: step",
                self.slice_at
            )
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
}

#[cfg(target_arch = "wasm32")]
mod browser {
    use std::cell::RefCell;
    use std::rc::Rc;

    use viskit_render::{Actor, Axis, Scene, Screen};
    use wasm_bindgen::JsCast as _;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::prelude::wasm_bindgen;
    use web_sys::{
        Element, EventTarget, HtmlCanvasElement, KeyboardEvent, PointerEvent, WheelEvent, Window,
    };

    use super::viewer::{Model, build_model};

    struct WebApp {
        screen: Option<Screen>,
        status: Element,
        model: Model,
        slice_actor: Option<Actor>,
        dirty: bool,
        slice_dirty: bool,
        drawing: bool,
        pending_resize: Option<(u32, u32)>,
        dragging: bool,
        last_cursor: Option<(f64, f64)>,
        failed: bool,
    }

    #[wasm_bindgen(start)]
    pub fn start() {
        wasm_bindgen_futures::spawn_local(async {
            if let Err(message) = boot().await {
                report_dom_error(&message);
            }
        });
    }

    fn report_dom_error(message: &str) {
        if let Some(status) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("viskit-status"))
        {
            status.set_text_content(Some(&format!("error: {message}")));
        }
    }

    async fn boot() -> Result<(), String> {
        let window = web_sys::window().ok_or_else(|| "no browser window".to_owned())?;
        let document = window.document().ok_or_else(|| "no document".to_owned())?;
        let canvas = document
            .get_element_by_id("viskit-canvas")
            .ok_or_else(|| "missing #viskit-canvas".to_owned())?
            .dyn_into::<HtmlCanvasElement>()
            .map_err(|_| "#viskit-canvas is not a canvas element".to_owned())?;
        let status = document
            .get_element_by_id("viskit-status")
            .ok_or_else(|| "missing #viskit-status".to_owned())?;

        let model = build_model()?;
        status.set_text_content(Some(&model.state.status_text()));
        let (width, height) = physical_size(&window, &canvas);
        let screen = Screen::new_async(wgpu::SurfaceTarget::Canvas(canvas.clone()), width, height)
            .await
            .map_err(|e| format!("cannot open WebGPU screen: {e}"))?;

        let app = Rc::new(RefCell::new(WebApp {
            screen: Some(screen),
            status,
            model,
            slice_actor: None,
            dirty: true,
            slice_dirty: true,
            drawing: false,
            pending_resize: None,
            dragging: false,
            last_cursor: None,
            failed: false,
        }));
        attach_listeners(&app, &window, &canvas)?;
        schedule_draw(&app);
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "physical canvas size is clamped to non-negative finite integers fitting u32"
    )]
    fn to_u32(value: f64) -> u32 {
        if value.is_finite() && value > 0.0 {
            value.round().min(f64::from(u32::MAX)) as u32
        } else {
            0
        }
    }

    fn physical_size(window: &Window, canvas: &HtmlCanvasElement) -> (u32, u32) {
        let dpr = window.device_pixel_ratio();
        let w = f64::from(canvas.client_width().max(0)) * dpr;
        let h = f64::from(canvas.client_height().max(0)) * dpr;
        (to_u32(w), to_u32(h))
    }

    fn add_listener<E>(
        target: &EventTarget,
        name: &str,
        app: &Rc<RefCell<WebApp>>,
        mut handler: impl FnMut(&Rc<RefCell<WebApp>>, E) + 'static,
    ) -> Result<(), String>
    where
        E: wasm_bindgen::convert::FromWasmAbi + 'static,
    {
        let app_ref = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |event: E| {
            handler(&app_ref, event);
        }) as Box<dyn FnMut(E)>);
        target
            .add_event_listener_with_callback(name, closure.as_ref().unchecked_ref())
            .map_err(|e| format!("cannot register {name} listener: {e:?}"))?;
        closure.forget();
        Ok(())
    }

    fn attach_listeners(
        app: &Rc<RefCell<WebApp>>,
        window: &Window,
        canvas: &HtmlCanvasElement,
    ) -> Result<(), String> {
        attach_pointer_listeners(app, canvas)?;
        attach_wheel_listener(app, canvas)?;
        let win_target: &EventTarget = window.as_ref();
        let canvas_copy = canvas.clone();
        let win_copy = window.clone();
        add_listener(win_target, "resize", app, move |app, _: web_sys::Event| {
            let size = physical_size(&win_copy, &canvas_copy);
            let mut state = app.borrow_mut();
            state.pending_resize = Some(size);
            state.dirty = true;
            drop(state);
            schedule_draw(app);
        })?;
        add_listener(win_target, "keydown", app, handle_key_event)
    }

    fn attach_pointer_listeners(
        app: &Rc<RefCell<WebApp>>,
        canvas: &HtmlCanvasElement,
    ) -> Result<(), String> {
        let target: &EventTarget = canvas.as_ref();
        let cap_canvas = canvas.clone();
        add_listener(target, "pointerdown", app, move |app, event: PointerEvent| {
            if event.button() == 0 {
                drop(cap_canvas.set_pointer_capture(event.pointer_id()));
                let mut state = app.borrow_mut();
                state.dragging = true;
                state.last_cursor =
                    Some((f64::from(event.client_x()), f64::from(event.client_y())));
            }
        })?;
        for kind in ["pointerup", "pointercancel"] {
            add_listener(target, kind, app, |app, _: PointerEvent| {
                let mut state = app.borrow_mut();
                state.dragging = false;
                state.last_cursor = None;
            })?;
        }
        add_listener(target, "pointermove", app, |app, event: PointerEvent| {
            let cur = (f64::from(event.client_x()), f64::from(event.client_y()));
            let mut state = app.borrow_mut();
            if state.dragging
                && let Some((lx, ly)) = state.last_cursor
            {
                state.model.state.orbit(cur.0 - lx, cur.1 - ly);
                state.last_cursor = Some(cur);
                state.dirty = true;
                drop(state);
                schedule_draw(app);
            } else {
                state.last_cursor = Some(cur);
            }
        })
    }

    fn attach_wheel_listener(
        app: &Rc<RefCell<WebApp>>,
        canvas: &HtmlCanvasElement,
    ) -> Result<(), String> {
        let target: &EventTarget = canvas.as_ref();
        add_listener(target, "wheel", app, |app, event: WheelEvent| {
            event.prevent_default();
            let lines = if event.delta_mode() == WheelEvent::DOM_DELTA_PIXEL {
                -event.delta_y() / 40.0
            } else {
                -event.delta_y()
            };
            let mut state = app.borrow_mut();
            state.model.state.zoom(lines);
            state.dirty = true;
            drop(state);
            schedule_draw(app);
        })
    }

    fn handle_key_event(app: &Rc<RefCell<WebApp>>, event: KeyboardEvent) {
        let mut state = app.borrow_mut();
        let changed = match event.key().as_str() {
            "x" | "X" => {
                state.model.state.set_axis(Axis::X);
                true
            }
            "y" | "Y" => {
                state.model.state.set_axis(Axis::Y);
                true
            }
            "z" | "Z" => {
                state.model.state.set_axis(Axis::Z);
                true
            }
            "ArrowUp" => {
                event.prevent_default();
                state.model.state.step_slice(1.0);
                true
            }
            "ArrowDown" => {
                event.prevent_default();
                state.model.state.step_slice(-1.0);
                true
            }
            _ => false,
        };
        if changed {
            state.slice_dirty = true;
            state.dirty = true;
            let text = state.model.state.status_text();
            state.status.set_text_content(Some(&text));
            drop(state);
            schedule_draw(app);
        }
    }

    fn schedule_draw(app: &Rc<RefCell<WebApp>>) {
        {
            let mut state = app.borrow_mut();
            if state.drawing || state.failed || state.screen.is_none() {
                return;
            }
            state.drawing = true;
        }
        let app_ref = Rc::clone(app);
        wasm_bindgen_futures::spawn_local(async move {
            while let Some((mut screen, scene, resize)) = take_draw_work(&app_ref) {
                let result = match resize {
                    Some((w, h)) => match screen.resize_async(w, h).await {
                        Ok(()) => screen.draw_async(&scene).await,
                        Err(err) => Err(err),
                    },
                    None => screen.draw_async(&scene).await,
                };
                finish_draw_step(&app_ref, screen, result);
            }
        });
    }

    type DrawWork = (Screen, Scene, Option<(u32, u32)>);

    fn take_draw_work(app: &Rc<RefCell<WebApp>>) -> Option<DrawWork> {
        let mut state = app.borrow_mut();
        if state.failed || !state.dirty {
            state.drawing = false;
            return None;
        }
        let screen = state.screen.take()?;
        let resize = state.pending_resize.take();
        if state.slice_dirty || state.slice_actor.is_none() {
            match state.model.slice_actor() {
                Ok(actor) => {
                    state.slice_actor = Some(actor);
                    state.slice_dirty = false;
                }
                Err(err) => return fail_draw(&mut state, screen, &err),
            }
        }
        let slice = state.slice_actor.as_ref()?;
        match state.model.scene(slice) {
            Ok(scene) => {
                state.dirty = false;
                Some((screen, scene, resize))
            }
            Err(err) => fail_draw(&mut state, screen, &err),
        }
    }

    fn fail_draw(state: &mut WebApp, screen: Screen, message: &str) -> Option<DrawWork> {
        state.failed = true;
        state.drawing = false;
        state.status.set_text_content(Some(&format!("draw error: {message}")));
        state.screen = Some(screen);
        None
    }

    fn finish_draw_step(
        app: &Rc<RefCell<WebApp>>,
        screen: Screen,
        result: Result<(), viskit_render::Error>,
    ) {
        let mut state = app.borrow_mut();
        state.screen = Some(screen);
        if let Err(err) = result {
            state.failed = true;
            state.drawing = false;
            state.status.set_text_content(Some(&format!("draw error: {err}")));
        } else if !state.dirty {
            state.drawing = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use viskit_render::Axis;

    use super::viewer::{ViewState, build_model};

    #[test]
    fn sphere_model_builds_isosurface_and_slice_on_all_axes() -> Result<(), String> {
        let mut model = build_model()?;
        for axis in [Axis::X, Axis::Y, Axis::Z] {
            model.state.set_axis(axis);
            let slice = model.slice_actor()?;
            let _scene = model.scene(&slice)?;
        }
        assert!(model.state.status_text().contains("Slice:"));
        Ok(())
    }

    #[test]
    fn orbit_turns_camera_and_clamps_elevation_away_from_poles() {
        let mut state = ViewState::new([0.0; 3], [16.0; 3]);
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
        let mut state = ViewState::new([0.0; 3], [16.0; 3]);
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
        let mut state = ViewState::new([0.0; 3], [16.0; 3]);
        assert_eq!(state.axis, Axis::Z);
        assert!((state.slice_at - 8.5).abs() < 1e-12);
        state.step_slice(1.0);
        assert!((state.slice_at - 9.5).abs() < 1e-12);
        state.step_slice(100.0);
        assert!((state.slice_at - 15.5).abs() < 1e-12);
        state.step_slice(-100.0);
        assert!((state.slice_at - 0.5).abs() < 1e-12);

        state.set_axis(Axis::X);
        assert_eq!(state.axis, Axis::X);
        assert!((state.slice_at - 8.5).abs() < 1e-12);
        state.set_axis(Axis::Y);
        assert_eq!(state.axis, Axis::Y);
        assert!((state.slice_at - 8.5).abs() < 1e-12);
    }
}
