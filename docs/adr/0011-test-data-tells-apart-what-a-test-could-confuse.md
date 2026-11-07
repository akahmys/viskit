# ADR-0011: Test data tells apart what a test could confuse

- **Status**: Accepted
- **Date**: 2026-11-07

## Context

The retrospective of stage 0 (PLANNING.md §7) found two tests that could not fail on the
defect they were meant to hold. The polygonal data the `.vtp` oracle test wrote held one
polygon and one strip, so a writer swapping `NumberOfPolys` and `NumberOfStrips` passed
it; the data was changed to two polygons, and the swap then failed it (TESTING.md T3). A
`.vtm` writer giving its datasets the default options in place of the caller's passed
every oracle test, VTK reading an uncompressed file as well as a compressed one; a test
of the files' `compressor` attribute was added.

The owner chose, when asked on 2026-11-07, to make the first of these a rule.

## Decision

TESTING.md T15: a test's data gives different values to the quantities the test could
confuse, the counts of different kinds, the members of an order, the components of a
tuple, so that swapping two changes what the test sees. Held by review alone.

## Consequences

- A new test's data is read for equal counts and symmetric values before T3's break is
  chosen.
- What a test must show, beyond what its data reaches, is still T3's: the break.
