# ADR-0025: A slice is the cells an axis plane cuts, coloured by a colour map on the CPU

- **Status**: Accepted
- **Date**: 2026-11-16

## Context

Stage 3's second item is a slice of an `ImageData` or a sparse volume, coloured by a colour
map (ROADMAP.md §2); its exit asks for a moving slice of a brodo cache file. ARCHITECTURE.md
§9 names a mapper applying a colour map to the active scalars, and holds the rest.

What viskit holds, read in its code on 2026-11-16:

- An `ImageData` is dimensions, an origin and a spacing, its axes the world's: it has no
  direction (ARCHITECTURE.md §5.4).
- A sparse volume reaches drawing as `viskit-brodo` gives it, a `MultiBlock` of two
  `MultiBlock`s, `leaves` and `tiles`, of `ImageData` blocks, each holding the grid's
  values as one array of cell data, active as scalars (ARCHITECTURE.md §10).
  `DataObject::Sparse` is held until drawing needs it (ADR-0017); this item does not.
- `viskit-render` draws triangles with a colour at each corner, unlit (ADR-0023).

## Decision

The owner accepted all seven points on 2026-11-16:

1. **What a slice is.** A plane perpendicular to the x, y or z axis at a world coordinate
   `at`. It cuts the cells whose span on that axis holds `at`, taken half-open, from a
   cell's lower face up to but not including its upper one, so that a plane on a face
   two blocks share cuts one cell, never two; a plane on the volume's upper face cuts
   nothing. Each cut cell is drawn as the rectangle where the plane meets it, in the
   cell's one colour. A plane of any other direction is held until a use asks.
2. **What it is cut from.** An `ImageData`, or a `MultiBlock` whose blocks, nested to any
   depth, are each an `ImageData`; anything else is refused, naming it (CODING.md
   Rule 21). The slice of a `MultiBlock` is the slices of its blocks.
3. **What is coloured.** The active scalars of the cell data, one component of any element
   type, read as f64. Point data, more components and no active scalars are refused,
   naming it, until a use asks; brodo's grids are cell data.
4. **The colour map.** `ColourMap::new(points, range, nan)`: colours at fractions from 0 to
   1, at least two, the first at 0 and the last at 1, increasing; a value in `range` is
   placed at its fraction of it and coloured linearly in RGB between the two points around
   it, in f64, then rounded to 8 bits; a value outside `range` takes the nearer end's
   colour, as VTK 9.7.2's `vtkColorTransferFunction` gives with its default clamping (run
   on 2026-11-16: below the first point the first colour, above the last the last); a
   NaN takes `nan`. No preset map is built yet;
   the caller gives the points.
5. **Where the colour is computed.** On the CPU, once per cell, as each slice is built, and
   drawn by the triangles of ADR-0023 with that colour at every corner, so that no shader
   and no texture is added and the Image tier's computed check holds the colour exactly.
   A moving slice is a new actor for each position.
6. **The API.** `Actor::slice(data, axis, at, colour_map) -> Result<Actor, Error>`, with
   `Axis::{X, Y, Z}` and `ColourMap`, beside `Actor::new` (ADR-0023).
7. **Its tests.** The Image tier's two checks (ADR-0022, ADR-0024): every pixel centre
   held to the cut cells and their colours computed in f64, seen along the axis and
   obliquely, for an `ImageData` and for a `MultiBlock` of blocks of different spacing
   sharing faces, a plane on a shared face among them; and golden images of both, looked
   at (T8).

## Consequences

A brodo grid converted by `viskit-brodo` is sliced and coloured without a new dataset
kind; the windowed program of Stage 3 moves a slice by building it again. A slice of
point data, an oblique plane and preset colour maps join when a use asks, each by an ADR.
The isosurface by ray marching, Stage 3's next item, is a separate design.
