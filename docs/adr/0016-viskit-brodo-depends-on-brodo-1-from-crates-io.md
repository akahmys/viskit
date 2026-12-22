# ADR-0016: `viskit-brodo` depends on brodo 1 from crates.io

- **Status**: Superseded by ADR-0054
- **Date**: 2026-11-08

## Context

ARCHITECTURE.md §10 said that viskit followed brodo's releases by tag and that, brodo not
being on crates.io, `viskit-brodo` waited for an exception to CODING.md Rule 13, which takes
dependencies from crates.io alone. Stage 2's first item was that exception.

brodo released 1.0.0 on 2026-11-08, tag `v1.0.0`, commit 64806c8, on crates.io (read in
brodo's repository and by `cargo search brodo` that day). brodo's ARCHITECTURE.md §7 says
that users depend on `brodo = "1"` and that a promise breaks only in a release raising
MAJOR. Its CHANGELOG for 1.0.0 says that version 1 of the frozen layout and of the cache and
archive profiles is no longer read.

At that commit, `GridView` lists a grid's leaves and tiles only within the crate
(`pub(crate)` in `crates/brodo/src/view.rs`): a user learns where the leaves and tiles are,
and a tile's level and value, only by thawing the grid and copying every value, which
§10's zero-copy design rules out. brodo's issue #13, "GridView: list leaves and tiles
without thawing", asks for it; it was open and unapproved on 2026-11-08.

The owner asked, on 2026-11-08, for viskit's records to be brought up to brodo 1.0.0, Stage
2 staying held and no dependency on brodo being added.

## Decision

- `viskit-brodo`, when it is built, depends on brodo from crates.io as `brodo = "1"`; the
  exact version is the one `Cargo.lock` holds. No exception to CODING.md Rule 13 is needed.
- Which of brodo's format versions viskit reads is brodo's, by its ARCHITECTURE.md §7; viskit
  restates none of them.
- Stage 2 rests on brodo's issue #13, or a release of brodo doing the same: `GridView`
  listing its leaves and tiles without thawing.

## Consequences

Stage 2 loses its exception item and gains a prerequisite outside viskit, which the owner
handles in brodo. A brodo release raising MAJOR is a change to `viskit-brodo`'s dependency,
made as any other.

## Amendment, 2026-11-10

brodo released 1.2.0 on 2026-11-10, tag `v1.2.0`, commit e27fd49, on crates.io (read in
brodo's repository and by `cargo search brodo` that day), without breaking a user and with
no format version changed. It adds `GridView::regions` and `ViewRegions`: a view's leaves'
origins, by leaf number, and its tiles' levels, origins and values, read without thawing
and without copying a leaf's values (brodo ADR-0042). brodo's issue #13 was closed on
2026-11-09. Its `rust-version` stays 1.98, viskit's (ADR-0005).

Stage 2's prerequisite is met: `viskit-brodo` depends on brodo from crates.io as
`brodo = "1.2"`, the least version giving `GridView::regions`, the exact version the one
`Cargo.lock` holds. The owner opened Stage 2 on 2026-11-10.
