# viskit

Scientific data in pure Rust, in the style of VTK: grids and meshes with named arrays,
filters as pure functions, VTK's file formats at the boundary, and drawing with WebGPU.

Six workspace crates cover the core stack: `viskit-core` (data model), `viskit-io` (VTK
XML reading and writing), `viskit-brodo` (brodo sparse grid conversions), `viskit-filters`
(deterministic parallel filters), `viskit-render` (WebGPU drawing) and `viskit-pipeline`
(cached filter pipelines). [ARCHITECTURE.md](ARCHITECTURE.md) is the map of the whole
structure; [ROADMAP.md](ROADMAP.md) tracks what is built and what may follow.

## How it is written

viskit is written by a human, its owner, together with AI coding agents. The owner sets
the direction, decides every rule and design question, and approves each release; the
agents write code, tests and documents under the rules in [AGENTS.md](AGENTS.md), which
are brodo's, adopted (ADR-0001). A change lands only through the gate:

```bash
git config core.hooksPath scripts/hooks   # once per clone
./scripts/audit/verify_compliance.sh      # must end "=== AUDIT PASSED ==="
```

## Licence

MIT OR Apache-2.0, at your option: [LICENSE-MIT](LICENSE-MIT),
[LICENSE-APACHE](LICENSE-APACHE).
