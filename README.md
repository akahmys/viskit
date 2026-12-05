# viskit

Scientific data in pure Rust, in the style of VTK: grids and meshes with named arrays,
filters as pure functions, VTK's file formats at the boundary, and drawing with WebGPU.

`viskit-core`, `viskit-io`, `viskit-brodo`, `viskit-filters` and `viskit-render` are
built in part, and `viskit-pipeline` is built: the data model, VTK XML reading and writing,
brodo grid conversions, parallel filters, WebGPU drawing and cached filter pipelines.
[ARCHITECTURE.md](ARCHITECTURE.md) is the map of the whole structure;
[ROADMAP.md](ROADMAP.md) says which part is built next and what use starts each of the
rest.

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
