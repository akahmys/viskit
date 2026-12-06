# ADR-0027: The windowed program is an example of `viskit-render`, drawing to a screen it opens on a window

- **Status**: Amended
- **Date**: 2026-11-19 (accepted 2026-11-22)

## Context

Stage 3's fourth item is a windowed program, a thin user of the library; the stage's exit
asks for a brodo cache file opened in it, its isosurface and a moving slice drawn
(ROADMAP.md §2). ARCHITECTURE.md §9 has `winit` for a window only in the windowed program,
never in the library, and holds windows; §4 has `viskit-brodo` the only crate depending
on brodo, and AGENTS.md S4 keeps brodo's concepts out of library code, which examples and
tests may use. `Renderer` draws only to an image (ADR-0023).

What was read and measured on 2026-11-19:

- winit's latest stable release is 0.30.13, of 2026-03-02; 0.31 is in beta, at
  0.31.0-beta.4 (crates.io's API). Its licence is Apache-2.0.
- wgpu 30.0.2 makes a surface by `Instance::create_surface` from anything convertible to a
  `SurfaceTarget<'window>`, a window giving `raw-window-handle` 0.6's handles, as winit
  0.30's does; a frame is taken by `Surface::get_current_texture` and shown by
  `Queue::present`. `PresentMode::Fifo` is supported on all platforms, and the first of a
  surface's formats is its preferred one (`wgpu` and `wgpu-types` 30.0.2,
  `src/api/surface.rs`, `src/surface.rs`).
- A probe with winit 0.30.13 and wgpu 30.0.2, in the scratchpad, opened a window on the
  owner's Mac (Apple M5, Metal) and presented 60 frames. The surface offered
  `Bgra8UnormSrgb`, `Bgra8Unorm`, `Rgba16Float` and `Rgb10a2Unorm`, first the sRGB one;
  the modes `Fifo` and `Immediate`; and a window of 800 by 600 points as 1600 by 1200
  pixels.
- The probe passes `cargo deny check licenses bans sources` under viskit's `deny.toml`,
  and builds for `x86_64-unknown-linux-gnu` and `wasm32-unknown-unknown` on Rust 1.98.1.
  winit adds about 110 crates, over every target, to what `viskit-render` depends on.
- `cargo test` builds a package's examples: an example holding a `compile_error!` failed
  it. The gate's `cargo clippy --workspace --all-targets` lints them.
- `Renderer::draw` renders to an `Rgba8Unorm` texture, whose bytes are the colours the
  scene gives, as are a `Bgra8Unorm` target's in their own order; an sRGB target would
  encode them as linear and show them brighter.

## Decision

1. **Where the program is.** `crates/viskit-render/examples/view.rs`, run as
   `cargo run -p viskit-render --example view -- FILE [ISO]`. winit 0.30.13 is a
   dev-dependency of `viskit-render`, beside brodo and `viskit-brodo`, which already are
   (ADR-0026). An example, not a crate: no crate but `viskit-brodo` depends on brodo (§4),
   none is made before something calls it (P1), and the published package holds no
   example, so a user of the library builds no winit. The gate builds and lints it on
   every runner.
2. **Drawing to a window, in the library.** `viskit-render` gains a `Screen`:
   - `Screen::new(target, width, height) -> Result<Screen, Error>` takes anything
     convertible to a `wgpu::SurfaceTarget<'static>`, a winit window held in an `Arc`
     among them, and a size in physical pixels. It requests an adapter compatible with
     the surface, as `Renderer::headless` requests one from the environment.
   - Its format is the first of `Bgra8Unorm` and `Rgba8Unorm` the surface offers, so that
     a window shows the bytes an image holds; a surface offering neither is refused with
     `Error::NoFormat`, naming the formats it offers. Frames are presented `Fifo`, opaque.
   - `Screen::resize(width, height)` reconfigures it; a side of zero, as a minimised
     window has, leaves it unconfigured until the next resize.
   - `Screen::draw(&scene) -> Result<(), Error>` draws a frame by the same pass as
     `Renderer::draw`, its pipelines built for the screen's format, and presents it. When
     the screen is unconfigured, it draws nothing and returns `Ok`. A surface lost or out
     of date is reconfigured and drawn once more; one occluded or timed out draws nothing
     and returns `Ok`.
   - wgpu becomes part of `viskit-render`'s public API through `SurfaceTarget`, so a new
     major version of wgpu is a breaking change of `viskit-render`.
3. **What the program does.**
   - It reads `FILE` whole and views it as a brodo grid of `f32`; another value type is
     refused, naming it. `viskit-brodo` converts it twice: `to_sparse` for an isosurface
     at `ISO`, 0 when not given, which is an SDF's surface (ADR-0026); `to_multiblock`
     for a slice, coloured by a colour map from the least to the greatest of the grid's
     values, background, tiles and leaves.
   - The camera is parallel, looking at the centre of the volume's bounds and scaled to
     show them whole.
   - A drag with the left button turns the camera about its focal point; the wheel
     changes its parallel scale; `X`, `Y` and `Z` choose the slice's axis, and the up and
     down arrows move it by one voxel, within the bounds; `Escape` or closing the window
     ends the program.
   - A frame is drawn when the scene, the camera or the window's size changes, not
     continuously.
   - A failure is printed to standard error and ends the program with a non-zero status.
4. **Its tests.**
   - `Screen`'s drawing: a unit test draws a scene by the screen's pass to a `Bgra8Unorm`
     texture, without a surface, and holds its bytes to `Renderer::draw`'s image of the
     same scene, its channels swapped. Choosing the format, from lists given, is a
     function held to its cases.
   - The program's handling of input, the camera's turn and scale and the slice's axis and
     step, are functions of no window, tested as the example's own unit tests
     (`[[example]] test = true`).
   - A window is opened by no automatic test: whether GitHub's runners give one was not
     measured. The exit is closed on the owner's Mac by running the program on brodo's
     golden grid, `crates/viskit-brodo/tests/data/frozen_v2_f32.bin`, turning the camera
     and moving the slice, looked at by the owner.

## Consequences

The library opens a screen without knowing winit, so the browser's item, Stage 3's next,
can hand it a canvas through the same `SurfaceTarget`; `Screen::new` blocks on
`pollster::block_on`, and the browser's item will add an `async` constructor for
WebAssembly. Other formats, an sRGB surface
among them, wait for a use; so does a perspective camera. The isosurface's tables and the
slice's triangles are uploaded on every frame, and the slice is built again on each step,
until a use measures that slow. Which formats Vulkan and Direct3D 12 surfaces offer was
not measured; a surface offering neither 8-bit format the screen takes is refused, naming
what it offers, rather than drawn otherwise.

## Amendment (2026-12-06)

The review of 2026-12-05 found, as finding 12, two points of `Screen` that the code of
0.6.0 shows (`crates/viskit-render/src/screen.rs`):

- `Screen::resize`, and the reconfigure `Screen::draw` makes on a surface lost or out of
  date, call wgpu's `Surface::configure` outside the error scopes the drawing pass pushes
  (`renderer.rs`, `push_error_scope` for out-of-memory, validation and internal errors),
  so an error configuring is not returned by `Screen`; `resize` returns nothing.
- The surface is configured `CompositeAlphaMode::Opaque` whatever modes it offers, as
  Decision 2 chose ("opaque"); which modes Vulkan, Direct3D 12 and WebGPU surfaces offer
  was not measured.

The owner decided on 2026-12-05 that both wait for 0.7, the alpha mode's choice from the
surface's modes with them: returning the error makes `Screen::resize` return a `Result`, a
change of its public API and not only a fix, which a PATCH release does not make
(TESTING.md V2), and the two are changed together. Until then the behaviour of Decision 2
stands. The item is listed in ROADMAP.md §1.
