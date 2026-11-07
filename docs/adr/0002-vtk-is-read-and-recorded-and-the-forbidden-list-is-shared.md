# ADR-0002: VTK and ParaView may be read and are recorded; the list of forbidden sources is shared with brodo

- **Status**: Accepted
- **Date**: 2026-11-07

## Context

brodo writes VTK's XML files from VTK's published documentation alone and never reads
VTK's source (brodo's ARCHITECTURE.md, section 6.1). viskit's purpose is VTK's formats and VTK's
kind of algorithms, where the documentation is often silent: the bytes of a compressed
block's header, the order of a cell's points, what a filter does at a degenerate cell.
VTK and ParaView are under the BSD 3-clause licence, which is permissive.

brodo's guard reads the owner's local list of forbidden sources, kept outside the
repository at `~/.config/brodo/forbidden-sources` or `$BRODO_FORBIDDEN_SOURCES`, and the
audit fails without it.

The owner chose both on 2026-11-07, when asked.

## Decision

- VTK and ParaView may be read at a release tag, to learn a format or an algorithm. Each
  reading is recorded in PROVENANCE.md by tag, commit and file, and what was learnt is
  written in viskit's own words, a format in docs/formats.md. Their code is not copied
  nor translated, though the licence would allow a copy with its notice (AGENTS.md S1,
  S2).
- OpenFOAM stays forbidden, and OpenVDB is read as brodo reads it, from `v12.0.0`, for
  its file format (brodo ADR-0044).
- brodo, under the same owner and licence, may be read whole and its files copied,
  recorded in PROVENANCE.md (AGENTS.md S1, S2).
- The guard reads viskit's own list, `$VISKIT_FORBIDDEN_SOURCES` or
  `~/.config/viskit/forbidden-sources`, where one exists, and else brodo's, so that the
  owner keeps one list for both until viskit needs its own.

## Consequences

- A reading of VTK leaves a row in PROVENANCE.md; nothing checks that every reading does.
- An agent may follow VTK's code to learn what its documentation leaves out, and must
  then write the result in its own words, in docs/formats.md or in viskit's code.
- A name added to brodo's list binds viskit too, while viskit has no list of its own.
