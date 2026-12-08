# ADR-0049: The gate checks each release's tag

- **Status**: Accepted
- **Date**: 2026-12-09

## Context

TESTING.md V4 asks that the commit setting a version carry the tag `v` + the version, and
named nothing to enforce it. On 2026-12-08 the tags `v1.5.0`, `v1.6.0` and `v1.7.0` were
found missing, three releases after the first of them was made; nothing had failed.

Read on 2026-12-09 at `650e258`, by `git cat-file -t`, `git show <tag>:Cargo.toml` and
`git merge-base --is-ancestor` for each version CHANGELOG.md names: all 17 have their tag,
each tag's `Cargo.toml` states its version, and each is merged into HEAD. Ten are
annotated; seven, `v0.2.0`, `v0.3.0`, `v0.3.1`, `v0.4.0`, `v0.5.0`, `v1.0.0` and `v1.1.0`,
are lightweight, which V4 does not forbid.

The tag is made after the version's commit passes the gate and its run on GitHub Actions
(V4), so the gate's run on that commit, here and on GitHub, cannot find it yet.
`audit.yml` checks out with `fetch-depth: 0`, which brings the tags with the history.

The owner approved the check on 2026-12-09, as the first unit of a refactoring of the
code, the rules, the tools and the documents, and chose not to require annotated tags,
which would mean making the seven lightweight ones again.

## Decision

`scripts/audit/workspace.py` fails, for each version CHANGELOG.md names, unless the tag
`v` + the version exists, its commit's `Cargo.toml` states that version, and the tag is
merged into HEAD. The newest version is spared the tag while no commit after the one
setting it exists: while the version is not yet committed, or HEAD is the commit that sets
it. Any later commit fails the gate until the tag is made, so the tag lands before work
moves on. Whether the tag is annotated is not checked.

V4's enforcement becomes `scripts/audit/workspace.py` for the tag; the GitHub release and
the publishing, **nothing**, the gate needing no GitHub or crates.io access.

## Consequences

A release whose tag is forgotten fails the gate at the next commit, here and on GitHub
Actions. A clone without tags fails it too; `audit.yml` already fetches them.
