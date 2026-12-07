# ADR-0047: Stage 12 advanced `viskit-render` drawing (overlays, oblique slices, lighting/materials/transforms, DVR, textures and picking)

- **Status**: Accepted
- **Date**: 2026-12-08

## Context

Stage 12 in `ROADMAP.md` §2 specifies six advanced drawing capabilities for `viskit-render`:
2D overlays (`ScalarBar` and axes indicator), oblique-plane slicing, multiple scene lights
with per-actor materials and transforms, transfer-function Direct Volume Rendering (DVR) for
`ImageData` and `SparseVolume`, 2D texture mapping (`TCoords`), and CPU raycast picking.

As with ADR-0040 and ADR-0044, `viskit_render::Error` is exhaustive, so Stage 12 reuses
existing `Error` variants (`Error::ParallelScale`, `Error::CameraNotFinite`,
`Error::NoDirection`, `Error::NotSliced`, `Error::NoScalars`, `Error::ScalarComponents`) to
preserve `1.x` semver compatibility (`TESTING.md` V9).

On 2026-12-08, the owner approved proceeding into Stage 12.

## Decision

1. **2D overlays (`ScalarBar`, `AxesOverlay`)**:
   - `ScalarBar` and `AxesOverlay` emit screen-space NDC triangles (colour gradient bar,
     border, crisp 5×7 pixel bitmap labels for min/mid/max values and X/Y/Z axes) at depth
     `0.0` in `Scene::prepare`, so they render identically on headless `Renderer`, native
     `Screen` and WebAssembly `<canvas>` with zero external font dependencies.
2. **Oblique-plane slicing (`Actor::oblique_slice`)**:
   - Cuts `ImageData` (and nested `MultiBlock` of `ImageData`) by an arbitrary oriented
     plane `(origin, normal)` on the CPU, extracting the 3–6 voxel edge intersections per
     straddling cell, sorting them cyclically in the plane basis, fanning into triangles,
     and colouring via `ColourMap` using active cell scalars or interpolated point scalars.
3. **Multiple scene lights, per-actor materials and transforms**:
   - Add `Light` (directional light: unit direction, RGB colour, intensity), `Material`
     (ambient, diffuse, specular, shininess), `Scene::add_light(Light)`,
     `Actor::material(Material)` and `Actor::transform([[f64; 4]; 4])`.
   - When `Scene` holds custom lights, lit triangle actors evaluate Blinn-Phong shading
     across all lights; when no custom lights are added, existing headlight shading
     (`0.2 + 0.8 * |n · forward|`) is preserved bit-for-bit.
4. **Direct Volume Rendering (DVR: `TransferFunction`, `Actor::volume`)**:
   - `TransferFunction` pairs a `ColourMap` with sorted `(value, opacity)` stops, baked into
     a 256-entry RGBA lookup table.
   - `Actor::volume` supports `ImageData` (dense 3D grid) and `SparseVolume` (GPU region
     hash) via front-to-back emission-absorption ray marching in `volume.wgsl` composited
     with `BlendState::ALPHA_BLENDING` against the opaque depth buffer.
5. **Texture mapping (`Texture`, `Actor::textured`)**:
   - `Texture::new(width, height, rgba)` holds an RGBA8 image; `Actor::textured(poly, tex)`
     reads active 2-component `TCoords` from `poly.point_data()` and uploads a `wgpu::Texture`
     and linear `Sampler` drawn by `textured.wgsl`.
6. **CPU raycast picking (`Scene::pick`, `PickResult`)**:
   - Performs exact `f64` Möller–Trumbore ray-triangle intersection from pixel `(x, y)`
     against all mesh actors in the scene, returning the nearest `PickResult` (`actor_index`,
     `triangle_index`, `world_position`, `depth`).

## Consequences

- `viskit-render` covers publication-grade overlays, oblique slicing, multi-light shaded
  materials, GPU direct volume rendering, textured meshes and interactive picking across
  native GPUs, software lavapipe and WebGPU browsers.
- All additions are additive over `1.6.0`, keeping `cargo-semver-checks` green.
