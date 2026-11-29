# ADR-0035: `viskit-pipeline` caches pull-based filter DAGs in a `slotmap` arena

- **Status**: Accepted
- **Date**: 2026-11-29

## Context

Stage 5 of [ROADMAP.md](../../ROADMAP.md) §2 held `viskit-pipeline` until connecting
filters by hand and recomputing only what changed became a need. After closing Stage 4
(`viskit-filters`, `0.5.0`), the owner opened Stage 5 on 2026-11-29 to build
`viskit-pipeline` as [ARCHITECTURE.md](../../ARCHITECTURE.md) §7 designs it.

Adding `viskit-pipeline` also introduces one external dependency (`slotmap`, Zlib license,
pure Rust, on `deny.toml`'s allow-list) and adds `viskit-pipeline` to the workspace layer
and WebAssembly verification lists in `scripts/audit/project.py`.

## Decision

The owner accepted this design, the `slotmap = "1"` dependency (CODING.md Rule 20), and
the `scripts/audit/project.py` layer/Wasm update on 2026-11-29:

1. **Crate placement and dependencies.** `crates/viskit-pipeline` sits above `viskit-core`
   and `viskit-filters` in `scripts/audit/project.py`'s `LAYERS` (after `viskit-render`,
   matching ARCHITECTURE.md §4) and is included in `WASM_CRATES`. It depends on
   `viskit-core`, `viskit-filters`, `rayon`, `thiserror`, and `slotmap = "1"` (Zlib, pure
   Rust).
2. **Typed handles and `Dataset` boundary.** `NodeId` wraps `slotmap::DefaultKey`, and
   `Node<T>` carries a compile-time output type marker while the graph stores
   `Arc<DataObject>`. The `Dataset` trait maps `ImageData`, `PolyData`, `UnstructuredGrid`,
   `SparseVolume`, `MultiBlock`, and `DataObject` to and from `DataObject` without `unsafe`
   or `Any`. A `Request` marker argument is accepted by `update` methods to leave room for
   future streaming requests without breaking signatures.
3. **Pull-based caching and mutation API.** `Pipeline` supports `add_source`, `set_source`,
   `add_filter` (wrapping any `viskit_filters::Filter<In, Output = Out>`), `set_filter`,
   `set_input` (with cycle detection via explicit stack), `add_multiblock` (fan-in of named
   branches into `MultiBlock`), `remove`, `invalidate`, `revision`, `executions`, `update`,
   `update_object`, and `update_all`.
4. **Deterministic level-parallel execution.** Each node caches `(CacheKey, Arc<DataObject>)`
   keyed by its parameter revision and its inputs' monotonic `output_revision`s. `update`
   and `update_all` walk reachable ancestors with an explicit stack (CODING.md Rule 15),
   group nodes by topological level, run stale nodes at each level in parallel via `rayon`,
   and commit cached outputs and monotonic `output_revision`s in deterministic node order.
5. **Verification.** Unit and integration tests cover all six `viskit-filters` filters,
   cache hits and selective downstream recomputation, rewiring and cycle/missing/type
   errors, multi-branch fan-in and 1-vs-4-thread determinism, WebAssembly build, five
   hand-applied T3 defects, and full T11 per-file mutation testing with zero exclusions in
   `.cargo/mutants.toml`.

## Consequences

- `viskit-pipeline` becomes a workspace crate in `LAYERS` and `WASM_CRATES`, with its
  README registered in [AGENTS.md](../../AGENTS.md).
- Users can compose typed filter DAGs with automatic caching and parallel branch execution
  without `RefCell`, reference cycles, or `unsafe`.
