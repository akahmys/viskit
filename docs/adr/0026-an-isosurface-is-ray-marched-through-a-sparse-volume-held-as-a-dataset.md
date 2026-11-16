# ADR-0026: An isosurface is ray marched through a sparse volume held as a dataset

- **Status**: Accepted
- **Date**: 2026-11-16, amended 2026-11-16 and 2026-11-17

## Context

Stage 3's third item is an isosurface of a sparse volume by ray marching on the GPU
(ROADMAP.md §2); its exit asks for one drawn from a brodo cache file. ARCHITECTURE.md §9
has a sparse volume drawn by ray marching its tree, as brodo's held viewer `piatto` is
designed, rather than by expanding it, and §10 leaves `DataObject::Sparse` until drawing
needs one (ADR-0017). Drawing needs one now.

What was read on 2026-11-16:

- brodo's tree is a root table over regions of 4096³ voxels, nodes of 32³ and 16³ children,
  and leaves of 8³ values; a tile stands for a uniform region in a child's place, and the
  background lies outside the tree (brodo's ARCHITECTURE.md, section 4.1). A frozen buffer is
  read in place as a `GridView` (brodo's docs/formats.md, section 2). `piatto` is designed to read
  that buffer on the GPU as it is (brodo's ARCHITECTURE.md, section 6.2).
- `GridView::new` takes the caller's bytes; `regions` and `leaf` give each leaf's origin
  and 512 values and each tile's level, origin and value (brodo 1.2.0, `src/view.rs`).
- A grid of `f32` written to brodo's SDF convention samples voxel `v` at its centre,
  `v + ½`, and holds signed distances, negative inside, the background `+N·h`
  (brodo's docs/formats.md, section 5).
- wgpu 30.0.2's default limits, which WebGPU in a browser also gives, bind at most 128 MiB
  of a storage buffer, 65536 leaves of `f32`, and a 3D texture of at most 2048 a side
  (`wgpu-types` 30.0.2, `src/limits.rs`).
- AGENTS.md S4 keeps brodo's concepts in `viskit-brodo`, so `viskit-render` cannot read
  brodo's frozen layout.

## Decision

The owner accepted points 1, 2, 5, 6 and 7 on 2026-11-16, and asked for the spike on
which points 3 and 4 rest: two questions, Q-010 and Q-011, answered before any
implementation (AGENTS.md Principle 3). The spike, `spikes/q010-isosurface/` and its
[report](../../spikes/q010-isosurface/REPORT.md), ran on 2026-11-16 on Metal and on
lavapipe. Points 3 and 4 below are its answers, which the owner accepted on 2026-11-17.

1. **What is drawn.** For a volume of `f32` scalars, the surface where the field equals a
   value `iso`. The field is the trilinear interpolation between voxel centres, voxel `v`
   sampled at `v + ½` as brodo's SDF convention places it, in index space as `viskit-brodo`
   converts (ADR-0018). A tile's region and the background take part as voxels of their
   value. Each pixel shows the first crossing along its ray, behind the camera's position
   or in front of it, as triangles are (ADR-0023). Other value types and vectors are
   refused, naming them, until a use asks.
2. **How it reaches drawing.** `DataObject::Sparse(SparseVolume)` is built in
   `viskit-core`. A `SparseVolume` is a background, leaves of 8³ values each at an origin,
   and tiles each an origin, an edge and a value, all `f32`. It holds no root table, node
   or mask of brodo's. `viskit-brodo` fills it from a `GridView` by `regions` and `leaf`,
   copying the leaf values once. `viskit-render` reads only a `SparseVolume`, never brodo's
   frozen layout (S4). `piatto`'s reading of the buffer as it is stays brodo's design.
3. **Its form on the GPU: Q-010.**
   - The leaf values sit in one storage buffer.
   - Regions of 128 voxels are found through a hash keyed by origin, with open
     addressing, at most half full, and MurmurHash3's finaliser over the key's mixed
     terms.
   - Each region is a tile, or one dense table of its 16³ blocks: 0 the background, a
     tile, or a leaf.

   This needs space in proportion to the volume, not its bounds. On the spike's volumes
   it drew within 1.0 to 1.33 times a dense table over the bounds, which needed 60 GB for
   two spheres far apart. A hash of blocks was up to 1.9 times slower, and searches of
   sorted origins 4.6 to 15.5 times. A volume of more than 65536 leaves, or more than 8192
   regions holding blocks, is refused, naming its size, until a use asks for more.
4. **The march and its computed check: Q-011.**
   - **The march**:
     - It walks regions of 128, blocks of 8 and the cells between centres.
     - Each walk restarts where its parent reached, its boundaries computed from
       indices, never by adding steps.
     - It passes over a region or block whose cells' corners are all one value other
       than `iso`.
     - It takes each cell's first root by cutting the span where the derivative is
       zero, found by the stable quadratic, and bisecting.
     - Positions reach the shader from an origin near the focal point, a multiple of
       128 computed in f64, and integer indices add it back exactly.
   - **The reference** is the same walk in f64.
   - **The tolerance** at a pixel centre, against it:
     - coverage the same;
     - depth within 1e-2 voxel;
     - each colour channel within 1.
     - A centre whose coverage changes, or whose first hit jumps, within 1/256 px is
       open, as for triangles.
   - **What the spike measured**, over 589824 pixels at 0 and at 20000 voxels from the
     origin:
     - coverage the same at every pixel;
     - depth within 8.0e-4 voxel on Metal and 1.8e-3 on lavapipe;
     - colour within 1.

     The first march, adding steps, fell up to 381 voxels behind.
5. **Its colour.** One colour, lit by a light at the camera: an ambient part plus a diffuse
   part, by the cosine between the direction of projection and the field's gradient,
   which is the surface's normal. The weights are stated in the API's rustdoc. Lights are
   otherwise held (ARCHITECTURE.md §9). Without the light, a surface would show only its
   silhouette.
6. **The API and the scene.**
   - `Actor::isosurface(data, iso, colour) -> Result<Actor, Error>` takes a
     `DataObject::Sparse`.
   - It is drawn in a pass that writes depth, so that triangles, slices and the surface
     hide one another by distance.
   - The scene's depth range takes in the volume's bounds.
7. **Its tests.**
   - The Image tier's two checks: every pixel centre against the f64 reference of point 4,
     to Q-011's tolerance, and golden images, looked at (T8).
   - Scenes for the computed check:
     - an SDF of a sphere, whose silhouette is also held to the circle within one voxel;
     - crossings in leaves, in tiles and against the background;
     - a camera inside the volume;
     - triangles in front of and behind the surface.
   - A cache file of brodo's, converted by `viskit-brodo` and drawn, closes the exit's
     part.

## Consequences

Q-010 and Q-011 are answered, before `SparseVolume` or a shader is written. lavapipe took 27 to 260 ms for the spike's views,
so the gate's scenes stay small. `DataObject::Sparse` stops being held, and
ARCHITECTURE.md §5.4 and §10 describe it. A sparse volume reaches drawing by a copy of its
leaf values, not in place. Volumes of other value types, transforms, more lights and more
than the default limits each join when a use asks, each by an ADR. The windowed program,
which opens the cache file, is Stage 3's next item.

Built on 2026-11-17, two more things followed from these points. Besides the two limits
point 3 names, a volume of more than 2^25 tiles, or 2^22 regions of 128 in all, is
refused, the rest of what wgpu's default limits hold. `write_vtm` refuses a tree holding
a `SparseVolume`, which no VTK file holds, before writing anything.
