# ADR-0024: Golden images are PNG files drawn on the owner's Mac and looked at before they are committed

- **Status**: Accepted
- **Date**: 2026-11-13

## Context

ROADMAP.md §2's Stage 3 item "`viskit-render`, headless first" closes with golden images
(TESTING.md §1, Image tier): images compared, as decoded pixels, with committed ones, each
looked at by eye (T8) before it is committed, to a tolerance stated per test (T4).
ADR-0023 left them, and the PNG decoder they need, to this unit.

What was measured on 2026-11-13:

- ADR-0022's spike drew one 512x512 scene of 2000 triangles with the same bytes on Metal,
  on lavapipe on two machines and in VTK 9.7.2.
- `png` 0.18.1 (crates.io, `MIT OR Apache-2.0`, image-rs) decodes and encodes; its tree, by
  `cargo tree`, is `bitflags`, `crc32fast`, `fdeflate`, `flate2` and `miniz_oxide` 0.8.9
  beside the workspace's 0.9.1, and pulls no `cc`.
- viskit already depends on `miniz_oxide` 0.9.1, in `viskit-io`, for zlib.

## Decision

The owner chose A on 2026-11-13 and accepted points 2 to 4:

1. **The PNG codec** is `png` 0.18, a dev-dependency of `viskit-render`, the owner
   approving it (CODING.md Rule 20). Writing a reader of the one kind the test makes, on
   `miniz_oxide` already in the workspace, was proposed and not taken.
2. **Where they come from.** A golden image is drawn by the test itself on the owner's
   Mac (Metal), written only when `VISKIT_BLESS_IMAGES=1` is set, which the gate never
   sets, looked at by the one who made it, and committed under
   `crates/viskit-render/tests/data/`. A test whose file is missing fails.
3. **What they hold.** The computed check's scenes: the three seeded scenes, the one 1e8
   from the origin, and the empty one, each 256x256.
4. **The tolerance**, stated in the test: each channel within 1, and at most 0.5% of the
   pixels beyond that, the pixels a coverage difference at an edge can move; a failure
   names the pixels and writes the image drawn under `target/` for a look.

## Consequences

The Image tier is whole for triangles, and ROADMAP.md §2's item closes. A golden image
shows only that drawing has not changed; that it is right rests on the computed check
(ADR-0022). Every later drawing, a colour map or a slice, adds its golden images the same
way.
