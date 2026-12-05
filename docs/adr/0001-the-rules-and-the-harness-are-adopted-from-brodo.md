# ADR-0001: The rules and the harness are adopted from brodo, with the changes viskit needs

- **Status**: Amended
- **Date**: 2026-11-07

## Context

viskit started as a repository with a design and no code (ARCHITECTURE.md, ROADMAP.md).
Its owner also owns brodo, whose rules for agents and whose gate had been built and
corrected over nine milestones and sixty records. The owner asked for viskit's rules and
harness to be built on brodo's, and chose, when asked on 2026-11-07, to bring over all of
it, mutation testing, the API check from 1.0, benchmarks, Miri and fuzzing included,
rather than only the parts the first stage would use.

The source was brodo's working tree on 2026-11-07: commit
`0d15bca20ba8e050fa7cebe5e6de47feff577e4c` (`v0.9.0-27-g0d15bca`), with its uncommitted
changes to `AUDITING.md`, `TESTING.md`, `scripts/audit/mutants.py`,
`scripts/audit/semver.py` and `scripts/audit/verify_compliance.sh`.

## Decision

viskit takes brodo's documents of governance and phase (AGENTS.md, PLANNING.md,
CODING.md, TESTING.md, AUDITING.md, SECURITY.md), its tool configuration (`clippy.toml`,
`rustfmt.toml`, `rust-toolchain.toml`, `deny.toml`, `.betterleaks.toml`, the workspace
lints in `Cargo.toml`), its Claude Code settings, its workflows, and every script under
`scripts/audit/` and `scripts/hooks/`, rule for rule and number for number.

Every `ADR-NNNN` that brodo's text cited is written `brodo ADR-NNNN`, naming brodo's
record of that number at the commit above, which keeps the reason; `ADR-NNNN` alone is
viskit's. A later change to a shared rule is viskit's own decision, recorded here or in
the record on its topic, whatever brodo does.

What brodo's rules said of brodo's own crates and formats is changed so:

1. **Settings.** `scripts/audit/project.py` lists no crate, application, parsing module or
   unsafe module yet; each is added in the commit that creates it. The call a file in
   `UNSAFE_CALLERS` may make, brodo's `CacheFile::map`, is a setting, `UNSAFE_CALL`, used
   by `source.py`.
2. **An empty workspace.** Cargo refuses to lint, format, document or test a workspace
   with no member, and a glob that matches no crate. Until the first crate the workspace
   lists no member, and each gate step that needs one prints that it is skipped;
   `workspace.py` fails a crate under `crates/` that is not a member, so that the skips
   cannot outlive the first crate.
3. **Formats.** brodo specifies its own bytes, read by a reader written from its document
   (`formats.py`). viskit writes VTK's formats, so VTK is the measurement: TESTING.md T13
   holds every writer to VTK's Python reading it back, and every reader to files VTK
   wrote, through a script to come with the first writer, `scripts/audit/vtk_oracle.py`.
   `formats.py` is not taken. TESTING.md V6 states the VTK versions written and read in
   place of brodo's format versions, and the Oracle tier joins the tiers.
4. **Publishing and versions.** The workspace's dependency on each of its own crates, not
   brodo's alone, states the workspace version (V8); stages take the place of milestones
   (V2); the API check holds every application crate's tests, not `mestolo`'s (V9).
5. **What is checked by eye** (T8) is an output opened in ParaView or an image drawn,
   in place of brodo's slices.
6. **Sources.** AGENTS.md S1 to S5 are rewritten for viskit (ADR-0002).
7. **The first commit.** `commit_msg_check.py` asked a commit adding an ADR to change
   ROADMAP.md §1, and read a ROADMAP.md with no §1 before it as no change; a §1 where
   there was none now counts as one, so that the commit that creates ROADMAP.md passes.

## Consequences

- The gate passes on a repository with no crate, saying which steps it skipped; the first
  crate turns every step on.
- Rules written for brodo's history, such as the milestone closing checks held through P4,
  are not carried over; the human chooses each stage's closing checks.
- Benchmarks reuse brodo's harness, copied with the first benchmark (AGENTS.md S2).
- brodo's records stay outside this repository, so a reason is followed by reading brodo
  at the commit above.

## Amendment (2026-12-06)

Point 2's skips could not run again: the workspace had six members, and none is removed
without another kept. The owner chose, when asked on 2026-12-06, to remove them: the
gate's `empty()` and its branches, and AUDITING.md's paragraph on them, went.
`workspace.py`'s check that every crate under `crates/` is a member was kept, for L1
alone.
