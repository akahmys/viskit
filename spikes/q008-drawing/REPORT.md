# Spike: what shows a drawing right (Q-008), and where it runs without a GPU (Q-009)

Asked for by the owner on 2026-11-13. Throwaway (PLANNING.md §3); the ADR built on it is
[ADR-0022](../../docs/adr/0022-drawing-is-held-to-what-is-computed-without-drawing.md).

## What was run

- `src/main.rs`, on wgpu 30.0.2 (crates.io, its public API read in its published source),
  pollster 1.0.1. It draws headless into an `Rgba8Unorm` texture with a `Depth32Float`
  depth buffer, no multisampling, and reads the pixels back. Vertices are given in pixel
  coordinates and turned to clip space in the vertex shader. The scenes come from a
  seeded SplitMix64, so every run draws the same triangles.
- `vtk_compare.py`, on VTK 9.7.2's Python (`out/vtk-venv`, as `scripts/audit/vtk_oracle.py`
  names): the same triangles drawn offscreen, unlit, without multisampling or FXAA, in a
  parallel projection mapping the same pixel square. Only VTK's Python API was used; no
  VTK source was read.

```bash
cargo run --release --manifest-path spikes/q008-drawing/Cargo.toml -- out/spike-q008/metal
out/vtk-venv/bin/python -I spikes/q008-drawing/vtk_compare.py out/spike-q008/metal
```

On Linux, run with `WGPU_BACKEND=vulkan`, twice, in two processes: on arm64 in Docker's
`rust:1.98.1-bookworm` image with Debian 12's `mesa-vulkan-drivers` 22.3.6; on x86_64 on
GitHub Actions' `ubuntu-24.04` runner with Ubuntu's `mesa-vulkan-drivers`
25.2.8-0ubuntu0.24.04.4, by a workflow started by hand, run 43311564093, then removed.

What each measurement holds a drawing to is computed in f64, without drawing:

1. **Coverage**: 200 random triangles, each drawn alone white on black at 256x256; a pixel
   is covered when its centre lies strictly inside the triangle's three edges.
2. **Colour**: one triangle, red, green and blue at its corners; each channel of a pixel
   at least 1/4 px inside is held to `round(255 * w)`, `w` the centre's barycentric weight.
3. **Depth**: two crossing triangles; where both cover a pixel by 1/4 px, the one whose
   interpolated depth at the centre is smaller is drawn.
4. **Repeatability**: 2000 overlapping triangles with vertex colours at 512x512 drawn 51
   times; each image's bytes against the first.
5. **Time**: the mean of those 50 later draws, each with its read-back.

Before a case is counted, it holds what it is said to: the 512x512 scene lights 253541
pixels, and VTK's drawing of it with each depth reversed (`1 - z`) differs from wgpu's in
248314 of them, so the comparison with VTK can fail.

## Results, 2026-11-13

| | Metal, Apple M5 (macOS) | lavapipe, Mesa 22.3.6, LLVM 15.0.6 (Linux arm64) | lavapipe, Mesa 25.2.8, LLVM 20.1.2 (GitHub Actions, x86_64) | VTK 9.7.2 offscreen, same Mac |
| :--- | :--- | :--- | :--- | :--- |
| Pixels judged for coverage | 13107200 | 13107200 | 13107200 | 13107200 |
| Coverage differing from f64 | 66, all within 1/256 px of an edge | 66, all within 1/256 px of an edge | 65, all within 1/256 px of an edge | 67, all within 1/256 px of an edge |
| Colour channels off `round(255 w)` by 1 / by 2 or more | 63 / 0 of 81825 | 2 / 0 of 81825 | 2 / 0 of 81825 | not measured |
| Depth drawn by the farther | 0 of 10746 | 0 of 10746 | 0 of 10746 | not measured |
| Scene redrawn, bytes differing | 0 of 50 | 0 of 50, and the same bytes in a second process | 0 of 50, and the same bytes in a second process | — |
| 512x512 scene against Metal's | — | the same bytes | the same bytes (SHA-256) | the same bytes |
| One draw with read-back | 1.38 ms | 9.3 ms | 68 ms and 65 ms | — |
| Adapter set up | 137 ms | 12 ms | 4127 ms first, 43 ms second | — |

Under Docker's QEMU emulation of `linux/amd64` on the Mac, `rustc -vV` died of SIGSEGV
before the spike was built, so x86_64 was measured on GitHub Actions instead.

## What it shows

- Every pixel any of the three drawers placed differently from the f64 computation lies
  within 1/256 px of an edge: what the GPU rounds a vertex to (its sub-pixel grid) decides
  those, as the f64 computation cannot. Beyond 1/256 px, coverage was exact on all three.
  Vulkan requires only 4 bits of sub-pixel precision (1/16 px); both adapters measured
  behaved as 8 bits would.
- Interpolated colour lands within 1 of `round(255 w)` on both adapters; depth was exact.
- VTK on the same GPU drew the scene with the same bytes as wgpu: on this machine it adds
  no information that the f64 computation does not already give, and it needs a GPU and
  VTK where it runs.
- lavapipe drew every image byte for byte as Metal did, on arm64 and on x86_64, with Mesa
  22.3.6 and 25.2.8, the same on every run and in every process. A draw of this scene took
  about 9 ms on the Mac's arm64 container and about 65 ms on the GitHub Actions runner; the
  runner's first adapter took 4.1 s to set up, the second 43 ms.
