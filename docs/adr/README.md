# Architecture decision records

Why a rule or the design is the way it is. The design itself is in
[ARCHITECTURE.md](../../ARCHITECTURE.md); what needs a record is PLANNING.md §2.

## Writing one

- **One topic per record.** Before adding a record, check whether an existing one on the
  topic can be amended: add a dated `## Amendment` section and set its Status to
  `Amended`. A new record is for a new topic, or for reversing an old one.
- **Past tense** for the context and the amendments; a decision may be stated in the
  present. What the design is now belongs in ARCHITECTURE.md, not in a record.
- A record is not deleted. A reversed one is marked `Superseded by ADR-NNNN`; one reversed
  or narrowed in part is amended to name the record that did it.

```
# ADR-NNNN: <the decision, as a statement>

- **Status**: Proposed | Accepted | Amended | Superseded by ADR-NNNN
- **Date**: YYYY-MM-DD

## Context
## Decision
## Consequences
```

A record is `Proposed` until the human accepts it.

## Index

| # | Decision |
| :--- | :--- |
| [0001](0001-the-rules-and-the-harness-are-adopted-from-brodo.md) | The rules and the harness are adopted from brodo, with the changes viskit needs |
| [0002](0002-vtk-is-read-and-recorded-and-the-forbidden-list-is-shared.md) | VTK and ParaView may be read and are recorded; the list of forbidden sources is shared with brodo |
| [0003](0003-points-are-f32-or-f64-as-given.md) | Points are `f32` or `f64`, held in the type they are given |
| [0004](0004-cell-indices-are-i64-in-memory.md) | Cell offsets and connectivity are `i64` in memory |
| [0005](0005-the-minimum-rust-version-is-1-98.md) | The minimum Rust version is 1.98 |
| [0006](0006-cell-types-are-vtk-linear-cells-until-a-use-needs-more.md) | Cell types are VTK's linear cells until a use needs more |
| [0007](0007-the-licence-is-mit-or-apache-2-0.md) | The licence is MIT OR Apache-2.0 |
| [0008](0008-viskit-io-reads-into-viskit-types-only.md) | `viskit-io` reads into viskit's types only |
| [0009](0009-the-data-model-validates-what-it-holds.md) | The data model's types validate what they hold |
| [0010](0010-vtk-9-7-2-is-the-oracle-run-by-the-gate.md) | VTK 9.7.2 is the oracle, run by the gate on the owner's machine |
| [0011](0011-test-data-tells-apart-what-a-test-could-confuse.md) | Test data tells apart what a test could confuse |
| [0012](0012-a-question-to-the-owner-cites-what-it-rests-on.md) | A question to the owner cites what it rests on |
| [0013](0013-viskit-io-reads-vtk-xml-files-under-a-limit.md) | `viskit-io` reads VTK's XML files under a limit the caller sets |
| [0014](0014-the-secret-scan-skips-the-fuzzers-inputs.md) | The secret scan skips the fuzzer's inputs and findings |
| [0015](0015-a-units-mutants-run-before-its-commit.md) | A unit's mutants run before its commit |
| [0016](0016-viskit-brodo-depends-on-brodo-1-from-crates-io.md) | `viskit-brodo` depends on brodo 1 from crates.io |
| [0017](0017-a-brodo-grid-is-converted-not-held-until-drawing-needs-it.md) | A brodo grid is converted to VTK's kinds, not held as a dataset, until drawing needs one |
| [0018](0018-a-brodo-grid-is-converted-in-index-space.md) | A brodo grid is converted in index space, a block per leaf and per tile |
| [0019](0019-a-unit-ends-by-reading-its-push-s-run.md) | A unit ends by reading its push's run on GitHub Actions |
| [0020](0020-each-crate-s-readme-has-a-row-in-agents-md.md) | Each crate's README has a row in AGENTS.md's table of documents, checked |
| [0021](0021-a-design-resting-on-an-open-question-names-it.md) | A part of the design resting on an open question names it, and states no design for it |
| [0022](0022-drawing-is-held-to-what-is-computed-without-drawing.md) | Drawing is held to what is computed without drawing, on a software adapter where no GPU is |
| [0023](0023-viskit-render-starts-with-flat-triangles-drawn-headless.md) | `viskit-render` starts with flat triangles drawn headless |
| [0024](0024-golden-images-are-png-drawn-on-the-mac-and-looked-at.md) | Golden images are PNG files drawn on the owner's Mac and looked at before they are committed |
| [0025](0025-a-slice-is-cells-cut-by-an-axis-plane-coloured-on-the-cpu.md) | A slice is the cells an axis plane cuts, coloured by a colour map on the CPU |
| [0026](0026-an-isosurface-is-ray-marched-through-a-sparse-volume-held-as-a-dataset.md) | An isosurface is ray marched through a sparse volume held as a dataset |
| [0027](0027-the-windowed-program-is-an-example-drawing-to-a-screen.md) | The windowed program is an example of `viskit-render`, drawing to a screen it opens on a window |
| [0028](0028-drawing-in-a-browser-uses-async-screen-and-web-example.md) | Drawing in a browser uses async `Screen` constructors and draws, and an example of `viskit-render` |
| [0029](0029-viskit-filters-starts-with-threshold.md) | `viskit-filters` starts with `Threshold` over `UnstructuredGrid` and `ImageData` |
| [0030](0030-contour-extracts-isosurfaces-by-marching-cubes.md) | `Contour` extracts triangle isosurfaces from `ImageData` by Marching Cubes |
| [0031](0031-slice-cuts-datasets-by-oriented-planes.md) | `Slice` cuts `ImageData`, `UnstructuredGrid` and `PolyData` by oriented planes |
| [0032](0032-clip-extracts-half-space-and-scalar-regions.md) | `Clip` extracts half-space and scalar-threshold regions |
| [0033](0033-glyph-places-oriented-scaled-geometry-at-points.md) | `Glyph` places oriented and scaled source geometry at points |
| [0034](0034-sparse-to-blocks-expands-sparse-volume-to-imagedata-multiblock.md) | `SparseToBlocks` expands a sparse volume into an `ImageData` multiblock |
| [0035](0035-viskit-pipeline-caches-filter-dags-in-slotmap.md) | `viskit-pipeline` caches pull-based filter DAGs in a `slotmap` arena |
| [0036](0036-antigravity-pretooluse-hooks.md) | Antigravity runs the same PreToolUse guard hooks through `.agents/hooks.json` |
| [0037](0037-the-mutation-runs-downloads-are-tried-three-times.md) | The mutation run's downloads are tried three times |
| [0038](0038-deduplicate-audit-gate-and-ci-workflows.md) | Deduplicate the audit gate, CI workflows and rule documents |
| [0039](0039-release-1-0-0.md) | Release viskit 1.0.0 |
| [0040](0040-viskit-facade-and-stage-6-drawing-usability.md) | `viskit` facade crate and Stage 6 drawing usability |
| [0041](0041-parallel-xml-and-legacy-vtk-readers.md) | Parallel XML (`.pvtu`, `.pvtp`, `.pvti`) and legacy `.vtk` readers |
| [0042](0042-python-bindings-live-in-python-outside-the-workspace.md) | Python bindings live in `python/` outside the Rust crates.io workspace |
| [0043](0043-surface-extraction-triangulation-and-cell-to-point-filters.md) | `ExtractSurface`, `Triangulate` and `CellDataToPointData` filters |
| [0044](0044-lines-points-and-opacity-rendering.md) | Line, point and translucent actor rendering in `viskit-render` |
| [0045](0045-stage-10-unstructured-contour-warp-normals-and-edges.md) | Stage 10 unstructured `Contour`, warp, point-to-cell, normals and edge filters |
| [0046](0046-stage-11-flow-sampling-mesh-and-implicit-filters.md) | Stage 11 flow, field analysis, sampling, mesh processing and implicit-function filters |
| [0047](0047-stage-12-advanced-rendering.md) | Stage 12 advanced `viskit-render` drawing (overlays, oblique slices, lighting/materials/transforms, DVR, textures and picking) |
| [0048](0048-stage-13-viskit-unique-capabilities-and-python-parity.md) | Stage 13 viskit-unique capabilities and Python parity |
| [0049](0049-the-gate-checks-each-release-s-tag.md) | The gate checks each release's tag |
| [0050](0050-no-work-is-done-for-nothing.md) | No work is done for nothing |
| [0051](0051-benchmarks-use-brodo-s-harness-for-io-filters-and-render.md) | Benchmarks use brodo's harness for `viskit-io`, `viskit-filters` and `viskit-render` |
| [0052](0052-tighten-rule-documents-to-their-roles.md) | Tighten rule documents to their declared roles |
| [0053](0053-mechanize-s4-s5-and-v8-checks.md) | Mechanize S4 `brodo` isolation, S5 closing-keyword ban and V8 package metadata |
| [0054](0054-upgrade-to-brodo-3-and-viskit-2-0-0.md) | Upgrade `viskit-brodo` to `brodo` 3.0 and release viskit 2.0.0 |
| [0055](0055-bench-single-codegen-unit-and-shared-audit-root.md) | Benchmarks compile in one codegen unit and audit scripts share `ROOT` |
| [0056](0056-audit-selftest-and-pre-push-gate-hook.md) | Audit self-test and clean-tree `pre-push` gate hook |
