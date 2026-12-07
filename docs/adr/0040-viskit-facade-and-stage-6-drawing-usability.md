# ADR-0040: `viskit` facade crate and Stage 6 drawing usability

- **Status**: Accepted
- **Date**: 2026-12-07

## Context

After viskit 1.0.0 was published on 2026-12-06, downstream users had to declare each
workspace crate separately (`viskit-core`, `viskit-io`, `viskit-filters`,
`viskit-pipeline`, `viskit-render`, `viskit-brodo`), because the top-level `viskit`
facade crate planned in ARCHITECTURE.md §4 was still held.

At the same time, Stage 6 (ROADMAP.md §2) opened `Q-012` to decide how to expose the
facade crate's features and which additive `viskit-render` capabilities (`ColourMap`
presets, point-scalar slicing, scalar-coloured and lit `PolyData`, perspective projection
and shared camera controls) to add under `1.x` semantic versioning without breaking
1.0.0's public API (TESTING.md V2, V9).

On 2026-12-07, the owner decided all four points of `Q-012` in the session.

## Decision

1. **`viskit` facade crate (`crates/viskit/`)**:
   - Re-exports `viskit-core` unconditionally as `viskit::core`, and each other layer crate
     behind a matching optional feature: `io` (`viskit::io`), `brodo` (`viskit::brodo`),
     `filters` (`viskit::filters`), `render` (`viskit::render`) and `pipeline`
     (`viskit::pipeline`).
   - `default = ["io", "filters", "pipeline"]`, leaving `render` (which pulls `wgpu`) and
     `brodo` (64-bit targets only) opt-in so default builds stay lightweight and
     `wasm32-unknown-unknown`-compatible.
   - Added to `LAYERS` and `WASM_CRATES` in `scripts/audit/project.py`, and its README row
     added to `AGENTS.md` (ADR-0020).
2. **`ColourMap` presets (`viskit-render`)**:
   - Four named constructors on `ColourMap`: `ColourMap::viridis(range, nan)`,
     `ColourMap::plasma(range, nan)`, `ColourMap::coolwarm(range, nan)` and
     `ColourMap::grayscale(range, nan)`.
3. **`PolyData` scalar colouring and lighting (`viskit-render`)**:
   - Keep `Actor::new(poly, colour)` unchanged and unlit by default.
   - Add `Actor::scalars(poly, map)` to colour triangles by active point or cell scalars
     through `ColourMap`.
   - Add an additive `.lit(bool)` builder method on `Actor` shared by `Actor::new` and
     `Actor::scalars` to enable camera-headlight diffuse + ambient shading.
   - Extend `Actor::slice` to colour active point scalars on `ImageData` and `MultiBlock`
     slices in addition to cell scalars.
4. **Perspective projection and shared camera controller (`viskit-render`)**:
   - Add `Camera::perspective(focal_point, position, view_up, fov_y_radians)`.
   - Add an input-event-agnostic `OrbitController` (`orbit`, `pan`, `zoom`) to
     `viskit-render` and share it across `examples/view.rs` and `examples/web.rs`.

## Consequences

- Downstream users can depend on `viskit = "1"` with fast default builds and opt into
  `render` or `brodo` as needed.
- All Stage 6 additions to `viskit-render` are additive over `1.0.0`, preserving `1.x`
  semver compatibility (TESTING.md V9).
- `scripts/audit/project.py` (`LAYERS`, `WASM_CRATES`) and `AGENTS.md` are updated in the
  same commit that adds `crates/viskit/`.
