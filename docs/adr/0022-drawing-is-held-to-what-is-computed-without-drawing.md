# ADR-0022: Drawing is held to what is computed without drawing, on a software adapter where no GPU is

- **Status**: Amended
- **Date**: 2026-11-13

## Context

The owner opened Stage 3, drawing, on 2026-11-13, and asked for a spike on its two open
questions (ROADMAP.md §3). Q-008: what shows a drawing right, since a golden image drawn by
viskit shows only that the drawing has not changed (TESTING.md §1, Image tier). Q-009:
where the Image tier runs without a GPU, as GitHub Actions' runners have none.

The spike, `spikes/q008-drawing/` and its
[report](../../spikes/q008-drawing/REPORT.md), drew triangles headless with wgpu 30.0.2
on 2026-11-13: on Metal (Apple M5); on lavapipe through wgpu's Vulkan backend, Mesa 22.3.6
on Linux arm64 and Mesa 25.2.8 on GitHub Actions' x86_64 `ubuntu-24.04` runner; and with
VTK 9.7.2 offscreen on the same Mac. Against coverage,
colour and depth computed in f64 at pixel centres:

- coverage differed in 66, 66, 65 and 67 of 13107200 pixels, every one within 1/256 px of an
  edge, and nowhere beyond;
- interpolated colour was within 1 of `round(255 w)` on both wgpu adapters; depth was
  exact;
- a 512x512 scene of 2000 triangles was drawn with the same bytes on every run, in two
  processes, and by Metal, both lavapipes and VTK alike.

Metal drew it in 1.38 ms, lavapipe in 9.3 ms on the Mac's arm64 container and about 65 ms
on the runner.

## Decision

The owner accepted both points on 2026-11-13.

1. **Q-008.** A drawing is held, in a test, to what is computed in f64 without drawing:
   which pixel centres a primitive covers, the colour its barycentric weights give at the
   centre, the nearer depth. A pixel whose centre lies within 1/256 px of an edge is not
   judged, as the adapter's sub-pixel grid decides it; a colour channel may be 1 off.
   Golden images, looked at once by eye (TESTING.md T8) and then held, catch what changes
   beyond that. VTK's offscreen drawing is not an oracle for drawing: on the GPU measured it
   gave the same bytes as wgpu, adding nothing the f64 computation does not.
2. **Q-009.** The Image tier runs on lavapipe through wgpu's Vulkan backend where no GPU is,
   GitHub Actions' Linux runner among them, on the Mesa its system installs; it is not
   skipped.

## Consequences

TESTING.md's Image tier names both the computed values and the golden images, with the band
and the tolerance above (a change to a rule, AGENTS.md); `audit.yml` installs Mesa's Vulkan
drivers on the gate's runner. The owner approved wgpu, at 30, as `viskit-render`'s
dependency on 2026-11-13 (CODING.md Rule 20); it is added with the crate. No Image-tier
test exists yet, so the rule is shown to fire with the first one (TESTING.md T3). Whether
the macOS and Windows runners, which run the gate's tests too, offer wgpu an adapter is not
measured. Point 2 was measured on GitHub Actions by a workflow
started by hand, `.github/workflows/spike-q009.yml`, approved by the owner on 2026-11-13,
whose run 43311564093 passed and was recorded in the report; the workflow was then removed.

## Amendment (2026-11-22)

With the owner's approval, `.github/workflows/mutants.yml` was updated to install
`mesa-vulkan-drivers` and `libvulkan1` in its `shard` and `patient` jobs, matching
`.github/workflows/audit.yml`. Without Mesa's lavapipe driver, `viskit-render`'s
Image-tier tests fail on `ubuntu-24.04` runners in the unmutated baseline because
those runners have no GPU. `AUDITING.md` §2 notes both workflows.
