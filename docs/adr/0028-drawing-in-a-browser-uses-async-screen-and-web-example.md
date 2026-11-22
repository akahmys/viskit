# ADR-0028: Drawing in a browser uses async `Screen` constructors and draws, and an example of `viskit-render`

- **Status**: Accepted
- **Date**: 2026-11-22

## Context

Stage 3's fifth item is the same drawing in a browser through WebAssembly (ROADMAP.md §2).
`Screen` (ADR-0027) already accepts `wgpu::SurfaceTarget<'static>`, which includes
`SurfaceTarget::Canvas(web_sys::HtmlCanvasElement)` when `wgpu` compiles for the web,
while `Screen::new` and `Screen::draw` block through `pollster::block_on`.

What was read and measured on 2026-11-22:

- `viskit-core`, `viskit-io` and `viskit-render` (`--lib`) compiled for
  `wasm32-unknown-unknown` with `cargo clippy -- -D warnings`, and
  `cargo tree --target wasm32-unknown-unknown --all-features --edges normal,build` showed
  no `cc` crate in any of the three.
- `brodo` 1.2.0 failed on `wasm32-unknown-unknown` with
  `compile_error!("brodo builds for 64-bit targets alone")` (`src/lib.rs:8`), so
  `viskit-brodo` and `viskit-render`'s native examples depending on `brodo` or
  `viskit-brodo` do not compile on 32-bit WebAssembly.
- `wgpu` 30.0.2 enables its `webgpu` feature by default (`Cargo.toml:60`), already locking
  `wasm-bindgen` 0.2.130, `wasm-bindgen-futures` 0.4.80, `web-sys` 0.3.107 and `js-sys`
  0.3.107 in `Cargo.lock`.
- `WebSurface::get_capabilities` (`wgpu-30.0.2/src/backend/webgpu.rs:4116-4183`) reports
  `Rgba8Unorm` and `Bgra8Unorm`, `PresentMode::Fifo`, and `CompositeAlphaMode::Opaque`,
  matching `Screen`'s selection and configuration.
- `wgpu-types` 30.0.2 sets WebGPU's default `max_storage_buffers_per_shader_stage` to 8
  (`src/limits.rs:434`), which fits `march.wgsl`'s 4 storage buffers, whereas WebGL2's
  downlevel default is 0 (`src/limits.rs:562`).
- `pollster` 1.0.1 calls `std::thread::park()` when a future returns `Poll::Pending`
  (`src/lib.rs:81`), which panics on `wasm32`. In `wgpu` 30.0.2's WebGPU backend,
  `Device::pop_error_scope` as well as `request_adapter` and `request_device` returns a
  `JsFuture` (`src/backend/webgpu.rs:2683-2687`), so both opening a `Screen` and drawing
  a frame with error scopes require `async` paths.

## Decision

1. **Async `Screen` API on all targets.** `viskit-render` adds `pub async fn Screen::new_async`
   and `pub async fn Screen::draw_async` on every target, backed by async helpers in
   `renderer.rs` (`scoped_async`, `Gpu::from_device_async`, `Gpu::draw_to_view_async`).
   The existing blocking `Screen::new` and `Screen::draw` delegate to them through
   `pollster::block_on`. `viskit-render`'s normal dependencies do not change.
2. **Where the browser program lives and its dependencies.** `crates/viskit-render/examples/web.rs`
   and `crates/viskit-render/examples/web.html` form the browser viewer, outside the
   published crate (TESTING.md V8) and without `winit`. In `crates/viskit-render/Cargo.toml`,
   `brodo`, `viskit-brodo` and `winit` move to
   `[target.'cfg(not(target_arch = "wasm32"))'.dev-dependencies]`, while
   `[target.'cfg(target_arch = "wasm32")'.dev-dependencies]` adds `wasm-bindgen`
   (`0.2.130`), `wasm-bindgen-futures` (`0.4.80`) and `web-sys` (`0.3.107`, with the DOM,
   canvas and input event features) via `[workspace.dependencies]`. The example attaches to
   a canvas directly through `wgpu::SurfaceTarget::Canvas`.
3. **Scene and interaction.** Because `brodo` is 64-bit only, `examples/web.rs` constructs a
   16³ sphere signed-distance-field dataset using `viskit-core` alone: both a
   `SparseVolume` (`Actor::isosurface` at 0) and an `ImageData` (`Actor::slice` coloured by
   a `ColourMap`). Interaction matches `examples/view.rs`: left drag orbits the camera,
   the wheel zooms, `X`, `Y` and `Z` switch the slice axis, and `ArrowUp` / `ArrowDown`
   step the slice by one voxel, while the page shows the current axis and slice position.
4. **Verification, gate and CI.**
   - Unit tests cover `Screen::draw_async` via `Screen`'s mock backend natively, and test
     `examples/web.rs`'s scene builder and view-state logic natively (`[[example]] test = true`).
     Mutation testing (TESTING.md T11) covers `renderer.rs` and `screen.rs`.
   - `scripts/audit/project.py` defines `WASM_CRATES = ["viskit-core", "viskit-io", "viskit-render"]`;
     `scripts/audit/verify_compliance.sh` adds a `[Wasm]` step checking `cargo clippy`
     (`-D warnings`) and `cargo tree` (`^cc v`) on `wasm32-unknown-unknown` for those crates
     and `--example web`; `.github/workflows/audit.yml` installs `wasm32-unknown-unknown`
     on the `gate` job; AUDITING.md §1 documents the step.
   - Browser visual verification (TESTING.md T8) bundles the example into `out/web/` with
     `wasm-bindgen-cli@0.2.130` and serves it over HTTP for inspection in a WebGPU-capable
     browser.

## Consequences

`viskit-render` remains free of web-only normal dependencies while exposing `Screen::new_async`
and `Screen::draw_async` on both native and `wasm32` targets. `Renderer::headless` and
`Renderer::draw` remain blocking. `brodo` stays outside WebAssembly builds. Local browser
packaging relies on `wasm-bindgen-cli` at version `0.2.130`, matching `Cargo.lock`.
