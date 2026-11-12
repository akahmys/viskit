# ADR-0022: Drawing is held to what is computed without drawing, on a software adapter where no GPU is

- **Status**: Proposed
- **Date**: 2026-11-13

## Context

The owner opened Stage 3, drawing, on 2026-11-13, and asked for a spike on its two open
questions (ROADMAP.md §3). Q-008: what shows a drawing right, since a golden image drawn by
viskit shows only that the drawing has not changed (TESTING.md §1, Image tier). Q-009:
where the Image tier runs without a GPU, as GitHub Actions' runners have none.

The spike, `spikes/q008-drawing/` and its
[report](../../spikes/q008-drawing/REPORT.md), drew triangles headless with wgpu 30.0.2
on 2026-11-13: on Metal (Apple M5), on lavapipe (Mesa 22.3.6, Linux arm64, through
wgpu's Vulkan backend), and with VTK 9.7.2 offscreen on the same Mac. Against coverage,
colour and depth computed in f64 at pixel centres:

- coverage differed in 66, 66 and 67 of 13107200 pixels, every one within 1/256 px of an
  edge, and nowhere beyond;
- interpolated colour was within 1 of `round(255 w)` on both wgpu adapters; depth was
  exact;
- a 512x512 scene of 2000 triangles was drawn with the same bytes on every run, in two
  processes, and by Metal, lavapipe and VTK alike.

lavapipe drew it in 9.3 ms, Metal in 1.38 ms. lavapipe on x86_64, GitHub Actions' Linux
runners' architecture, was not measured: emulated on the Mac, `rustc` died before building.

## Decision

Proposed, each point to be answered by the owner:

1. **Q-008.** A drawing is held, in a test, to what is computed in f64 without drawing:
   which pixel centres a primitive covers, the colour its barycentric weights give at the
   centre, the nearer depth. A pixel whose centre lies within 1/256 px of an edge is not
   judged, as the adapter's sub-pixel grid decides it; a colour channel may be 1 off.
   Golden images, looked at once by eye (TESTING.md T8) and then held, catch what changes
   beyond that. VTK's offscreen drawing is not an oracle for drawing: on the GPU measured it
   gave the same bytes as wgpu, adding nothing the f64 computation does not.
2. **Q-009.** The Image tier runs on lavapipe through wgpu's Vulkan backend where no GPU is,
   GitHub Actions' Linux runner among them, on the Mesa its system installs; it is not
   skipped. Before this is accepted, the spike is run once on that runner, x86_64, as only
   arm64 was measured.

## Consequences

Accepted, TESTING.md's Image tier is amended to name both the computed values and the
golden images, with the band and the tolerance above (a change to a rule, AGENTS.md); the
gate's workflow installs Mesa's Vulkan drivers; `viskit-render` depends on wgpu, approved
with it (CODING.md Rule 20). Point 2 is measured on GitHub Actions by
`.github/workflows/spike-q009.yml`, started by hand only, which the owner approved on
2026-11-13; it is removed once its run is read and recorded here.
