# ADR-0005: The minimum Rust version is 1.98

- **Status**: Accepted
- **Date**: 2026-11-07

## Context

ROADMAP.md §3 held Q-003: the minimum Rust version. ADR-0001 had taken brodo's
`rust-toolchain.toml`, which pins 1.98.1, and the workspace `rust-version` 1.98; the gate
compiles on the pinned toolchain alone, so a lower `rust-version` would be a promise no
check holds. `rustc 1.98.1` ran on the owner's machine on 2026-11-07 (`rustc --version`).

The owner chose 1.98, when asked on 2026-11-07.

## Decision

The workspace's `rust-version` is 1.98, the version `rust-toolchain.toml` pins. It is
raised only as TESTING.md V7 allows.

## Consequences

No file changes: `Cargo.toml` and `rust-toolchain.toml` already state it.
