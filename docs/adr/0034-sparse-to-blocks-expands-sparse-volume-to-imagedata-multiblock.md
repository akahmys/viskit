# ADR-0034: `SparseToBlocks` expands a sparse volume into an `ImageData` multiblock

- **Status**: Accepted
- **Date**: 2026-11-23

## Context

Stage 4 of [ROADMAP.md](../../ROADMAP.md) §2 listed `sparse volume to ImageData blocks` as
the remaining candidate filter in `viskit-filters` after `Threshold` (ADR-0029), `Contour`
(ADR-0030), `Slice` (ADR-0031), `Clip` (ADR-0032) and `Glyph` (ADR-0033).

Although `viskit-brodo` already provided `to_multiblock` for converting a `brodo::GridView`
into a two-child `MultiBlock` of `ImageData` leaves and tiles in index space (ADR-0018),
users working directly with a [`SparseVolume`](../../crates/viskit-core/src/sparse.rs)
([ARCHITECTURE.md](../../ARCHITECTURE.md) §5.4) — produced either programmatically or by
`viskit-brodo::to_sparse` — had no filter in `viskit-filters` to expand that volume into
standard `ImageData` blocks for XML `.vtm` export (`write_vtm` refuses `DataObject::Sparse`
per ADR-0026) or downstream mesh filters (`Threshold`, `Slice`, `Clip`, `Contour`,
`viskit-render::Actor::slice`) without depending on `brodo`.

## Decision

The owner accepted this design on 2026-11-23:

1. **Filter type and configuration.**
   [`SparseToBlocks`](../../crates/viskit-filters/src/sparse_blocks.rs) implements
   `Filter<SparseVolume, Output = MultiBlock>` in `viskit-filters`:
   - `SparseToBlocks::new(name: impl Into<String>) -> Self` sets the cell-scalar array
     name placed on every emitted `ImageData` block (`Attribute::Scalars` active, single
     `DataArray::F32` component).
   - `.origin(origin: [f64; 3]) -> Result<Self, Error>` places index `[0, 0, 0]` at the
     given world coordinate (defaulting to `[0.0; 3]`), refusing any non-finite component
     with `Error::NonFiniteOrigin`.
   - `.voxel_size(size: f64) -> Result<Self, Error>` sets the uniform edge length of one
     index-space voxel (defaulting to `1.0`), refusing non-finite or `<= 0.0` sizes with
     `Error::InvalidVoxelSize(f64)`.
   - `.include_tiles(include: bool) -> Self` toggles tile block emission (defaulting to
     `true`); when `false`, the `"tiles"` child `MultiBlock` is returned empty.
2. **Output `MultiBlock` structure and default alignment.**
   - The returned `MultiBlock` holds two child `MultiBlock`s in order: `"leaves"` and
     `"tiles"`.
   - Each leaf `n` at index origin `o` (preserving `SparseVolume::leaves()` order) becomes
     an `ImageData` named `"leaf {n}"` with dimensions `[9, 9, 9]` (8³ cells), world
     origin `origin[a] + f64::from(o[a]) * voxel_size`, spacing `[voxel_size; 3]`, and
     512 `Float32` cell scalars (`x` fastest, active `Scalars`).
   - When `include_tiles` is `true`, each tile `n` at index origin `o` with `edge` and
     `value` (preserving `SparseVolume::tiles()` order) becomes an `ImageData` named
     `"tile {n}"` with dimensions `[2, 2, 2]` (1³ cell), world origin
     `origin[a] + f64::from(o[a]) * voxel_size`, spacing
     `[f64::from(edge) * voxel_size; 3]`, and 1 `Float32` cell scalar `[value]` (active
     `Scalars`).
   - Background voxels (`SparseVolume::background`) are not expanded into blocks, matching
     `viskit-brodo::to_multiblock` ([ARCHITECTURE.md](../../ARCHITECTURE.md) §10). Under
     default parameters (`origin = [0.0; 3]`, `voxel_size = 1.0`, `include_tiles = true`),
     `to_sparse` followed by `SparseToBlocks` matches `viskit-brodo::to_multiblock` by bits.
   - 9³ halo point-scalar interpolation across leaf/tile/background boundaries is excluded
     under PLANNING.md / P1 (`SparseVolume` tiles span up to `2^31` voxels per edge).
3. **Determinism and verification.** Per-leaf and per-tile `ImageData` construction runs
   in parallel via `rayon` while assembling `"leaf {n}"` and `"tile {n}"` in deterministic
   slice order. Verification covers parameter validation errors, empty volumes, extreme
   `i32::MIN` / `1 << 31` coordinates, world scaling/offsetting, tile exclusion, thread-count
   determinism, downstream `Threshold`/`Slice` chaining, VTK 9.7.2 `.vtm` oracle reads via
   `scripts/audit/vtk_oracle.py`, T8 offscreen visualization of a sphere SDF leaf+tile
   cross-section, five hand-applied T3 defects, and full T11 per-file mutation testing with
   zero exclusions in `.cargo/mutants.toml`.

## Consequences

- `viskit-filters` gains [`SparseToBlocks`](../../crates/viskit-filters/src/sparse_blocks.rs)
  with no dependency on `brodo` (AGENTS.md S4).
- Any `SparseVolume` can now be exported via `viskit-io::write_vtm` or passed directly to
  cell/surface filters and `viskit-render::Actor::slice`.
