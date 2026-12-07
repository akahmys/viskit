# ADR-0044: Line, point and translucent actor rendering in `viskit-render`

- **Status**: Accepted
- **Date**: 2026-12-07

## Context

Through `1.3.0`, `viskit-render` accepted only triangle `PolyData` actors (`Actor::new` and
`Actor::scalars` refused `verts`, `lines` and `strips`) and drew every triangle opaquely
with alpha fixed to `255`. Users could not render 2D `Slice` line outputs, mesh wireframes,
point clouds, or translucent boundary meshes enclosing interior isosurfaces or slices.

WebGPU (`wgpu`) restricts hardware `LineList` and `PointList` topologies to 1 pixel and
rasterises them with adapter-dependent tie-breaking. `Scene::prepare` already projects
geometry in `f64` and clips to NDC before uploading 16-byte `Vertex` structs (`vec3<f32>`
position plus `[u8; 4]` RGBA colour).

On 2026-12-07, the owner approved adding Stage 9 to `ROADMAP.md` and starting
implementation.

## Decision

1. **Line and point actors (screen-space quad expansion)**:
   - Add additive constructors `Actor::lines(poly, colour, width_px)`,
     `Actor::lines_scalars(poly, colour_map, width_px)`,
     `Actor::points(poly, colour, size_px)` and
     `Actor::points_scalars(poly, colour_map, size_px)` (refusing non-finite or `<= 0.0`
     sizes and non-finite coordinates).
   - `Actor::lines*` reads `poly.lines()` (each polyline expanded into segments);
     `Actor::points*` reads `poly.verts()` (each vertex cell's point IDs).
   - `Scene::prepare` clips segments and points against the camera plane in `f64`, expands
     each segment into a screen-space rectangle of width `width_px` and each point into a
     screen-space square of side `size_px` (two triangles each), and draws them through the
     existing triangle render pipeline for deterministic, adapter-independent output across
     Metal, Vulkan/lavapipe and WebGPU.
2. **Translucent rendering (`Actor::opacity`)**:
   - Add `Actor::opacity(mut self, opacity: f64) -> Result<Self, Error>`, refusing
     non-finite values or values outside `[0.0, 1.0]` (reusing `Error::ParallelScale` to
     preserve `1.x` semver compatibility on exhaustive `viskit_render::Error`, matching
     ADR-0040).
   - Default opacity is `1.0` (opaque). Actors with `opacity < 1.0` emit triangles into a
     separate translucent list in `Scene::prepare`, sorted back-to-front by triangle
     centroid depth with deterministic index tie-breaking, carrying `round(opacity * 255)`
     in `Vertex::colour[3]`.
   - `Gpu` adds a second `RenderPipeline` with `BlendState::ALPHA_BLENDING`,
     `depth_write_enabled: false` and `depth_compare: LessEqual`. `Gpu::pass` renders all
     opaque geometry and marched isosurfaces first, then draws translucent triangles over
     them.

## Consequences

- Existing `Actor::new` and `Actor::scalars` behaviour is unchanged, preserving `1.x`
  compatibility.
- Line width and point size work identically on native GPUs, software lavapipe and browser
  WebGPU.
- Translucent meshes can enclose opaque slices, lines, points and ray-marched isosurfaces
  with deterministic alpha compositing.
