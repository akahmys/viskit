# Spike: a sparse volume on the GPU for ray marching (Q-010), and f32 against f64 (Q-011)

Asked for by the owner on 2026-11-16. Throwaway (PLANNING.md §3); the ADR built on it is
[ADR-0026](../../docs/adr/0026-an-isosurface-is-ray-marched-through-a-sparse-volume-held-as-a-dataset.md).

## What was run

- `src/main.rs` and `src/march.wgsl`, on wgpu 30.0.2 and pollster 1.0.1, a compute shader
  writing each pixel's hit, distance and shade, read back. `src/flat/` is the first march,
  kept to reproduce the drift below (`--bin flat`).
- Each volume is held as ADR-0026 point 2 has it: a background, leaves of 8³ `f32`, tiles
  of edge 8 and 128. Spheres follow brodo's narrow-band SDF convention (its
  docs/formats.md, section 5), band 3, voxel size 1.
- The field is the trilinear interpolation between voxel centres. The march walks regions
  of 128 voxels, then blocks of 8, then the cells between centres that the ray crosses. It
  passes over a region or block whose cells' corners are all one value other than `iso`,
  and takes the first root of the field's cubic along the ray in each cell. The root is
  found by cutting the cell's span where the derivative is zero and bisecting.
- The same march is run in f64 on the CPU, from a hash map of the same values. That f64
  march is the reference.
- Each pixel centre of a 256x256 image is compared with the reference:
  - **coverage**: hit or not;
  - **depth**: the hit's distance along the ray, in voxels;
  - **colour**: `round(255 · base · shade)` from each side's shade, where the shade is
    0.2 plus 0.8 times the cosine between the ray and the field's gradient.

  A difference counts as open only where the reference itself changes within 1/256 px of
  the centre, as ADR-0022 judged edges. Each pixel of forms c and d is also compared with
  form a's.

```bash
cargo run --release --manifest-path spikes/q010-isosurface/Cargo.toml --bin q010-isosurface
cargo run --release --manifest-path spikes/q010-isosurface/Cargo.toml --bin q010-isosurface -- --time-only
SPIKE_ISO_SHIFT=0.01 cargo run --release --manifest-path spikes/q010-isosurface/Cargo.toml --bin q010-isosurface
```

The runs took place on 2026-11-16:
- on Metal, on an Apple M5;
- on lavapipe, through `WGPU_BACKEND=vulkan` in Docker's `rust:1.98.1-bookworm` image
  on the same Mac (Linux arm64), with Debian 12's `mesa-vulkan-drivers` 22.3.6-1+deb12u2
  (llvmpipe, LLVM 15.0.6, 128 bits).

The default limits bound each storage binding at 128 MiB. Each run was made twice; the
outputs are kept under `out/spike-q010/`.

### The volumes

| Volume | Leaves | Tiles of 8 / of 128 | Leaf values | Form a's tables |
| :--- | ---: | ---: | ---: | ---: |
| small: a sphere of radius 40 | 653 | 262 / 0 | 1.3 MiB | 0.01 MiB |
| mixed: 16³ blocks of each kind, leaves offset at random, one tile of 128 | 1231 | 824 / 1 | 2.4 MiB | 0.03 MiB |
| large: a sphere of radius 380 | 58413 | 289224 / 32 | 114.1 MiB | 3.4 MiB |
| spread: two spheres of radius 40, 20000 voxels apart on each axis | 1280 | 560 / 0 | 2.5 MiB | 60467 MiB |

The views:
- small: three, one along z;
- mixed: three, one with the camera inside it, one along z;
- large: one;
- spread: one of each sphere.

Before a case is timed, it must hold more than 1000 hit pixels. To show that the
comparison can fail, shifting `iso` by 0.01 on the GPU alone threw off depth (beyond
1e-2 voxel) at about 30000 pixels a view and colour at about 1400 a view.

### The forms

- **a, dense**: a table of every block of 8 over the volume's bounds and one of every
  region of 128. It needs space in proportion to the bounds, not to what they hold.
- **b, sorted** (first march only): binary searches of the leaves' and tiles' sorted
  origins.
- **c, hashed**: one hash of blocks by origin, plus tiles of 128 and mixed regions under
  flagged keys.
- **d, regions**: a hash of regions of 128, each either a tile or one dense 16³ table of
  its blocks, which is the shape of brodo's lower nodes.

Both hashes use open addressing, kept at most half full. They hash a key's three
products, then apply MurmurHash3's finaliser. Without the finaliser, keys aligned to 128
crowd a fraction of the table, and form d's large draw took 27.3 ms instead of 7.4 ms.

## Results

### The first march, and why it was changed

The first march stepped a cell at a time, its boundaries found by adding a step to the
last one, and it used the textbook quadratic. On Metal it fell 3.3, 17 and 381 voxels
behind the reference at single pixels of the mixed and large volumes. On the spread
volume it hit 4325 pixels where the reference hits 30450: on rays thousands of cells long,
the added steps drifted until it walked past the near surface. Moving `iso` by up to 1e-3
did not move the reference's hit at most of those pixels, so they were the march's
errors, not surfaces f32 cannot resolve. Without passing over empty space, the spread
view also took 3.2 s with form c and 7.7 s with form b, on Metal.

Three changes made the march below:
- each walk restarts where its parent reached, with every boundary computed from its
  index;
- the derivative's roots use the stable quadratic (`q = -(b + sign(b)√disc)/2`, roots
  `q/a` and `c/q`), whose loss of precision had hidden the one remaining jump, a shallow
  touch;
- positions are given to the shader from an origin near the focal point, a multiple of
  128 computed in f64, and the integer indices add it back exactly. At 20000 voxels from
  the origin without it, depth was off by up to 0.043 voxel and colour by 2 or more at
  27 pixels.

### Q-011: the march in f32 against f64

The nine views total 589824 pixels, 351818 of them hit.

| | Metal | lavapipe |
| :--- | :--- | :--- |
| Coverage differing | 0 | 0 |
| Depth, worst | 8.0e-4 voxel | 1.8e-3 voxel |
| Depth over 1e-3 voxel | 0 | 7 |
| Depth over 1e-2 voxel | 0 | 0 |
| Colour channels 1 off | 10 pixels | 7 pixels |
| Colour channels 2 or more off | 0 | 0 |
| Forms c and d against a | the same at every pixel | the same at every pixel |

No pixel needed to be judged open: none lay within 1/256 px of a silhouette with its
coverage differing, and no first hit jumped.

### Q-010: time and space

Each figure is the fastest of 21 draws with their read-back, at 256x256, from the first
run. The second run agreed within 10% on every item but one: form c on the large sphere
on lavapipe, at 345 and 418 ms, which is set aside (TESTING.md T5).

| Volume, view | a dense | c hashed | d regions |
| :--- | ---: | ---: | ---: |
| small, 3 views, Metal | 1.93 / 0.94 / 1.39 ms | 2.27 / 1.18 / 1.54 | 2.18 / 1.11 / 1.53 |
| mixed, 3 views, Metal | 1.23 / 2.10 / 0.87 ms | 1.36 / 2.38 / 1.00 | 1.29 / 2.30 / 0.94 |
| large, Metal | 5.86 ms | 10.87 | 7.43 |
| spread, 2 views, Metal | refused: 60467 MiB | 24.5 / 18.6 | 13.4 / 9.9 |
| small, lavapipe | 73 / 46 / 53 ms | 87 / 54 / 59 | 83 / 51 / 53 |
| mixed, lavapipe | 29 / 60 / 27 ms | 33 / 69 / 30 | 31 / 65 / 29 |
| large, lavapipe | 195 ms | set aside | 259 |
| spread, lavapipe | refused | 2078 / 1850 | 1406 / 1274 |

Space on the GPU, leaf values included:

| Volume | a dense | c hashed | d regions |
| :--- | ---: | ---: | ---: |
| small | 1.28 MiB | 1.31 MiB | 1.34 MiB |
| mixed | 2.44 MiB | 2.53 MiB | 2.42 MiB |
| large | 118.6 MiB | 131.2 MiB | 117.6 MiB |
| spread | 60467 MiB | 2.56 MiB | 2.69 MiB |

The first march's form b took 4.6 to 15.5 times form a's time: 9.2 against 1.6 ms on small's
first view, and 124 against 8.0 ms on large, on Metal.

## What it shows

- **Q-011**: once the march restarts each walk from indices, uses the stable quadratic and
  takes positions from an origin near the focal point, f32 agrees with f64 on coverage at
  every pixel measured. Depth agrees within 2e-3 voxel and colour within 1 a channel, on
  Metal and on lavapipe, near the origin and 20000 voxels from it. A tolerance of 1e-2
  voxel for depth and 1 for colour holds this with room. Pixels within 1/256 px of a
  silhouette, or where the first hit jumps, are open, as for triangles; none were met.
- **Q-010**:
  - Form a is the fastest, but its tables grow with the bounds: two small spheres far
    apart need 60 GB.
  - Form b's searches are 4.6 to 15.5 times slower.
  - Form c needs space in proportion to the volume, but costs up to 1.9 times form a,
    and 1.8 times form d on the spread volume.
  - Form d needs space in proportion to the volume and draws within 1.0 to 1.33 times
    form a where a fits, on both adapters. It is the fastest on the spread volume.
- Under the default limits, a volume holds at most 65536 leaves (128 MiB of values), and
  form d at most 8192 mixed regions (128 MiB of 16 KiB tables).
- lavapipe takes 27 to 260 ms for these views, and 1.3 to 1.4 s on the spread volume, so
  the gate's scenes should be small.

Not measured:
- volumes beyond the default limits;
- an iso equal to a tile's or the background's value;
- GitHub Actions' x86_64 runner.
