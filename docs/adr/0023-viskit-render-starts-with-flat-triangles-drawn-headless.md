# ADR-0023: `viskit-render` starts with flat triangles drawn headless

- **Status**: Accepted
- **Date**: 2026-11-13

## Context

Stage 3's first item is `viskit-render`, headless first: `PolyData` drawn to an image,
tested against the Image tier (ROADMAP.md §2). ARCHITECTURE.md §9 names a mapper, a scene
of actors, a camera and lights, and a renderer drawing to a surface or an image, but no
API, and P1 holds that nothing is built before something calls it. ADR-0022 set how a
drawing is tested; the owner approved wgpu 30 as the crate's dependency on 2026-11-13.

What was read, on 2026-11-13, in wgpu 30.0.2's published source and by the spike
`spikes/q008-drawing/`:

- `Instance::request_adapter` and `Adapter::request_device` return futures. The spike
  waited on them with `pollster` 1.0.1 (crates.io, `Apache-2.0/MIT`, no dependency,
  `rust-version` 1.69).
- An error wgpu reports outside a returned `Result`, a validation error or running out of
  memory, goes to the device's uncaptured-error handler, whose default panics
  (`default_error_handler` in `src/backend/wgpu_core.rs`); `Device::push_error_scope`
  captures such errors so that they can be returned instead.
- A texture's row copied to a buffer must be a multiple of 256 bytes.
- The spike drew in f32 clip space from vertices it computed in f64.

viskit-core's `PolyData` holds vertices, lines, polygons and strips over `F32` or `F64`
points (ARCHITECTURE.md §5.4); a polygon may have any number of points.

## Decision

The owner accepted all six points on 2026-11-13, `pollster` 1 among the dependencies:

1. **The crate.** `viskit-render` joins `LAYERS`, depending on `viskit-core` alone, on
   `wgpu = "30"` and on `pollster = "1"`, so that its API blocks rather than being `async`.
2. **The first API**, the parts of §9 the first test calls:
   - `Renderer::headless()`: an adapter and device, as wgpu's defaults and its environment
     variables (`WGPU_BACKEND`) choose them, or an error naming why there is none.
   - `Camera::parallel(focal_point, position, view_up, parallel_scale)`, a parallel
     projection as VTK's camera names it; a perspective one when a use needs it.
   - `Actor::new(poly, colour)`: a `PolyData` drawn in one colour, unlit. Lights, colour
     maps of the active scalars (Stage 3's second item) and transforms join when a test
     calls them.
   - `Scene::new(camera, background)` with `Scene::add(actor)`.
   - `Renderer::draw(&scene, width, height) -> Result<Image, Error>`: an `Image` of RGBA8
     rows, top first, the nearer surface drawn where two overlap.
3. **What is drawn.** Polygons of three points. A `PolyData` holding a vertex, a line, a
   strip or a polygon of other than three points is refused with an error naming it
   (CODING.md Rule 21), until a use asks for it.
4. **Precision.** Points are carried from camera space to clip space in f64 on the CPU,
   and only then rounded to f32, so that `F64` points far from the origin do not lose what
   f32 cannot hold in world coordinates.
5. **Errors.** Every call into wgpu that can fail outside a `Result` runs inside an error
   scope, and what it captures is returned as `Error`; nothing in the crate leaves wgpu's
   panicking handler to act.
6. **The first unit's test** is the Image tier's computed check (ADR-0022) alone:
   coverage, colour and depth of triangles held at pixel centres to f64. The golden-image
   check comes in the next unit, with a PNG decoder approved for it then.

## Consequences

ARCHITECTURE.md §4 and §9 state the crate and the API above; the crate gets its README,
row in AGENTS.md, PROVENANCE.md rows and `test-list.txt`. Whatever the first test does
not call stays unbuilt. The first Image-tier test shows TESTING.md T3 for ADR-0022's rule,
and its run on GitHub Actions shows whether the macOS and Windows runners offer an adapter.
