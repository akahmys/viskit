# ADR-0012: A question to the owner cites what it rests on

- **Status**: Accepted
- **Date**: 2026-11-07

## Context

When the owner was asked on 2026-11-07 how to set compression, the options said that
VTK's defaults were zlib's level 6 and LZ4's acceleration 1. That was recalled, not read.
VTK 9.7.2's source, read after the owner had answered, set level 5 for every compressor,
LZ4's acceleration 5. PLANNING.md §6 already said to look up anything outside the
repository; the retrospective of stage 0 found that a question to the owner had been
where it was broken, so that the owner decided on a false premise.

The owner chose, when asked on 2026-11-07, to say so in §6.

## Decision

PLANNING.md §6, item 8: a question put to the owner that rests on a fact from outside the
repository, a default, a version, a figure, names where it was read, with its version.
What cannot be cited is looked up first, or not offered. Held by review alone.

## Consequences

A question takes longer to put, the lookup coming before it, not after the answer.
