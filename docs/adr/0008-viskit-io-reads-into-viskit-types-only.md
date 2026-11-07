# ADR-0008: `viskit-io` reads into viskit's types only

- **Status**: Accepted
- **Date**: 2026-11-07

## Context

ROADMAP.md §3 held Q-006: whether `viskit-io` reads into viskit's types only, or also
offers a lower layer of raw XML pieces (elements, attributes, arrays before decoding). A
public lower layer would be a promise (TESTING.md T12, and V9 from 1.0) holding the
reader's internals to their present shape; making it public later adds to the API without
breaking it.

The owner chose viskit's types only, when asked on 2026-11-07.

## Decision

`viskit-io`'s public API reads files into viskit's types and writes them from viskit's
types. Its lower layers stay private. A user asking for them is recorded in ROADMAP.md §4,
and making one public is a new record.

## Consequences

The reader's internals may change shape between versions without breaking a user.
