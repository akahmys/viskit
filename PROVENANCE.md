# Provenance

What each source file under `crates/*/src/` drew on, and for what (AGENTS.md S3), and what
was read of VTK and ParaView (S1). Only papers, public documentation, permissively
licensed code read as S1 allows, and brodo may appear here. Every file also draws on the
public API documentation of the dependencies its crate's `Cargo.toml` names, at the
versions `Cargo.lock` pins; a row names what else it draws on.

## References

| Key | Reference |
| :--- | :--- |

## The rules and the harness, from brodo

The governance and phase documents, the tool configuration and every script under
`scripts/audit/` and `scripts/hooks/` were copied from brodo's working tree at commit
`0d15bca20ba8e050fa7cebe5e6de47feff577e4c` and changed for viskit (ADR-0001, AGENTS.md S2).

## VTK and ParaView, read at a tag

What was read, and for what (AGENTS.md S1, ADR-0002). Their code is neither copied nor
translated; a format is written in docs/formats.md.

| Project | Tag | Commit | File | For |
| :--- | :--- | :--- | :--- | :--- |

## Source files

| File | Draws on |
| :--- | :--- |
