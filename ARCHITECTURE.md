# Architecture

This document is the map of viskit: the whole structure it is meant to grow into, so that
each part built fits the rest. All seven of its crates are built, in part or whole (§4).
Each section says whether its part is **built**, **next** or **held**; ROADMAP.md §2
says what moves a part from held to built, and §3 holds the questions still open.

The map is kept as prose and small sketches, never as empty crates, traits or modules: a
part is written as code only when a use needs it (§2, P1). The rules the work follows are
in AGENTS.md and the phase documents it lists.

## 1. Purpose and scope

viskit reads, transforms, writes and draws scientific data in pure Rust, in the style of
VTK: a data model of grids and meshes with named arrays on them, filters that turn one
dataset into another, VTK's file formats at the boundary, and a renderer kept apart from
the rest.

It is not a Rust ParaView. ParaView and VTK already serve general visualisation well;
viskit exists for what they serve badly:

| Use | What viskit offers that VTK and ParaView do not |
| :--- | :--- |
| a Rust program (a solver, a shape kernel) showing or writing its own data | a library with no C++ to build or link |
| a page in a browser | the same code compiled to WebAssembly, drawn with WebGPU |
| sparse volumes, such as brodo's | a sparse tree held as a dataset of its own, not expanded into cells |
| a program writing VTK files | a pure-Rust writer and reader of VTK's XML formats, binary and compressed |

**Out of scope**: a general GUI application, a plugin system, distributed parallelism
(MPI), and solvers. Each may be reconsidered if a use asks for it; none shapes the design
now.

## 2. Principles

- **P1. A map, not boxes.** The structure is decided in this document; code is written
  only for a use at hand. No crate, trait or abstraction is created before something
  calls it.
- **P2. Data is immutable and shared.** Arrays are reference-counted slices
  (`Arc<[T]>`). A filter that passes an array through shares it; one that changes it
  copies on write. Datasets are `Send + Sync`, so filters and branches can run in
  parallel without locks.
- **P3. Filters are pure functions.** A filter is its parameters plus
  `fn execute(&self, input: &In) -> Result<Out>`. It holds no input, output or pipeline
  state, and can be called directly with no pipeline.
- **P4. VTK's formats at the boundary.** What viskit writes, ParaView opens; what VTK
  writes, viskit reads. Cell types use VTK's numbers, arrays VTK's layout, so that
  conversion at the boundary is a copy at most.
- **P5. VTK as the oracle.** A writer is tested by VTK reading its output back with the
  same values; a reader by reading files VTK wrote (TESTING.md T13). Formats are written
  from VTK's documentation, and from its source where the documentation is silent, read
  and recorded as AGENTS.md S1 allows, in viskit's own words (docs/formats.md).
- **P6. Layers depend one way** (§4). Drawing never depends on filters, and the data
  model depends on nothing in viskit.
- **P7. Pure Rust, safe Rust.** No C or C++ dependency (CODING.md Rule 12), and no
  `unsafe` but in one module an ADR names (Rule 4). HDF5, which is C, waits for such an
  exception.

## 3. Repository layout

```
./
├── AGENTS.md, ARCHITECTURE.md, ROADMAP.md, README.md
├── PLANNING.md, CODING.md, TESTING.md, AUDITING.md
├── PROVENANCE.md, CHANGELOG.md, SECURITY.md, LICENSE-MIT, LICENSE-APACHE
├── Cargo.toml, Cargo.lock, rust-toolchain.toml, clippy.toml, rustfmt.toml,
│   deny.toml, .betterleaks.toml, .gitignore, .gitattributes
├── .agents/hooks.json           # Antigravity: the guard hooks
├── .cargo/mutants.toml          # cargo-mutants: the equivalent mutants (TESTING.md T11)
├── .claude/settings.json        # Claude Code: the guard hooks
├── .github/workflows/           # GitHub Actions: the gate and the mutation run
├── docs/adr/                    # decision records
├── docs/formats.md              # what of VTK's formats viskit reads and writes
├── scripts/audit/               # the audit, and project.py, its settings
├── scripts/hooks/               # git, Claude Code and Antigravity hooks
├── crates/                      # the crates of §4, each added when built
├── xtask/                       # project tooling, when there is any
├── spikes/                      # throwaway prototypes, never in the build
├── fuzz/                        # cargo-fuzz targets, outside the workspace (TESTING.md T6)
├── python/                      # pyo3 Python bindings, outside the workspace (ADR-0042)
├── target/, out/                # build and run output, git-ignored
```

## 4. Crates and layers

| Crate | Contents | Status |
| :--- | :--- | :--- |
| `viskit-core` | The data model (§5) | built in part |
| `viskit-io` | VTK's file formats (§8) | built in part |
| `viskit-brodo` | brodo's grids as VTK's kinds (§10) | built in part |
| `viskit-filters` | Filters as pure functions (§6) | built in part |
| `viskit-render` | Drawing with wgpu (§9) | built in part |
| `viskit-pipeline` | A cached graph of filters (§7) | built |
| `viskit` | A facade re-exporting the others, for users who want one dependency (ADR-0040) | built |

Dependencies point down this graph only:

```
          viskit-pipeline
           /           \
viskit-filters      viskit-render     viskit-io     viskit-brodo
           \           |              /               /
            +----------+-------------+---------------+
                          viskit-core
```

- `viskit-render` knows datasets, not filters: a filter's output is drawn the same as a
  file's.
- `viskit-io` knows nothing of drawing or filters.
- `viskit-brodo` is the only crate that depends on brodo; brodo never depends on viskit.
- Bindings are thin users of the crates above: Python (`pyo3` + `numpy`, `python/`,
  ADR-0042) is built; WebAssembly bindings beyond `viskit-render`'s `web` example are held.

## 5. Data model (`viskit-core`, built in part)

The sketches below show what each type holds. Their fields are private: each type is made
by a constructor that refuses what breaks its invariants, with a typed error its rustdoc
names, and is read through accessors (ADR-0009). No public enum is `#[non_exhaustive]`
(ADR-0009).

### 5.1 Arrays

```rust
pub enum DataArray {
    F32(Arc<[f32]>), F64(Arc<[f64]>),
    I8(Arc<[i8]>), I16(Arc<[i16]>), I32(Arc<[i32]>), I64(Arc<[i64]>),
    U8(Arc<[u8]>), U16(Arc<[u16]>), U32(Arc<[u32]>), U64(Arc<[u64]>),
}

pub struct Array {
    name: String,
    components: usize,   // 1 scalar, 3 vector, 9 tensor; tuples stored interleaved
    data: DataArray,
}
```

- The scalar type is a runtime enum, not a generic parameter, so that datasets read from
  files of any type share one type. Code generic over the element is reached by a
  dispatch macro.
- The element types are VTK's XML `type` names, one to one.

### 5.2 Attributes

```rust
pub struct Attributes {
    arrays: Vec<Array>,
    active: BTreeMap<Attribute, usize>,   // Scalars, Vectors, Normals, TCoords, Tensors
}
```

Names need not be unique, as in VTK; lookup by name returns the first. An array is made
active only in a role its components fit, as VTK accepts it: scalars any, vectors and
normals 3, texture coordinates 1 to 3, tensors 6 or 9 (ADR-0009).

### 5.3 Cells

```rust
pub struct CellArray {
    offsets: Arc<[i64]>,       // n_cells + 1, starting at 0
    connectivity: Arc<[i64]>,
}

#[repr(u8)]
pub enum CellType { Vertex = 1, PolyVertex = 2, Line = 3, PolyLine = 4, Triangle = 5,
                    TriangleStrip = 6, Polygon = 7, Pixel = 8, Quad = 9, Tetra = 10,
                    Voxel = 11, Hexahedron = 12, Wedge = 13, Pyramid = 14, /* … */ }
```

- `CellType` holds VTK's numbers, so `types` arrays are read and written as bytes.
- Offsets and connectivity are `i64` in memory, whatever a file holds (ADR-0004).
- Offsets start at 0 and have one more entry than cells; VTK's XML offsets omit the
  leading 0, which the I/O layer adds or drops.
- `CellType` holds VTK's linear cells, 1 to 14; any other number is refused with a typed
  error naming it. Higher-order cells and polyhedra join when a use needs them (ADR-0006).

### 5.4 Datasets

```rust
pub enum DataObject {
    Image(ImageData),               // regular grid: dims, origin, spacing (VTK: vtkImageData)
    Rectilinear(RectilinearGrid),   // held
    Structured(StructuredGrid),     // held
    Poly(PolyData),                 // points, verts, lines, polys, strips
    Unstructured(UnstructuredGrid), // points, cells, types
    Sparse(SparseVolume),           // f32 scalars: leaves of 8³, tiles and a background
    Multi(MultiBlock),              // named children (VTK: vtkMultiBlockDataSet)
    Table(Table),                   // held
}
```

Every dataset but `MultiBlock` and `SparseVolume` has `point_data`, `cell_data` and `field_data`
(`Attributes`), each array of the first two holding one tuple per point or per cell. A dataset's
points are a `DataArray` of `F32` or `F64`, three components per point, held in the type
they were read or given in; any other element type is refused (ADR-0003). Behaviour
common to the geometric kinds (counts, bounds, a cell's points) is to be a trait,
`DataSet`, implemented by each, written when something calls it, as are the held variants
(ADR-0009), and not `viskit-pipeline`'s `Dataset` (§7), which ties a node's output to a
`DataObject` variant; `DataObject` is what crosses crate boundaries and files.

A `SparseVolume` holds one field of `f32` scalars on integer voxels: leaves of 8³ values,
x fastest, each at an origin that is a multiple of 8; tiles, each one value over a cube
whose edge is a power of two of at least 8 and whose origin is a multiple of it; and a
background at every other voxel. No two leaves or tiles share a voxel, which its
constructor refuses, naming the origin. It holds no attributes, and no root table, node or
mask of brodo's; no VTK file holds one, so `write_vtm` refuses it (ADR-0026).

## 6. Filters (`viskit-filters`, built in part)

```rust
pub trait Filter<Input>: Send + Sync + 'static {
    type Output;
    fn execute(&self, input: &Input) -> Result<Self::Output, Error>;
}
```

- Inputs and outputs are concrete types (`ImageData`, `PolyData`, …); the pipeline (§7)
  erases them to `DataObject`.
- Parallelism is inside a filter, with rayon. A filter's output is deterministic: the same
  input and parameters give the same output, whatever the thread count.
- Built (ADR-0029): `Threshold` extracts cells of an `UnstructuredGrid` or `ImageData` into
  an `UnstructuredGrid`. A predicate (`Threshold::between`, `Threshold::below` or
  `Threshold::above`, refusing non-finite bounds or `lower > upper`) reads a
  single-component array selected by `ScalarSource::Active` or `ScalarSource::Named` on
  points or cells as `f64`, with `PointMode::All` (default) or `PointMode::Any` for point
  scalars and `.invert(bool)` negating the per-cell decision. A `NaN` fails every range
  predicate (kept when inverted), and a cell of zero points is always dropped. `ImageData`
  emits `Voxel`, `Pixel`, `Line` or `Vertex` cells with `F64` points; `UnstructuredGrid`
  keeps its point type (`F32` or `F64`). Surviving cells stay in ascending cell order,
  surviving points are compacted in ascending point order, all arrays and active roles of
  `point_data` and `cell_data` are gathered onto them, and `field_data` is shared.
- Built (ADR-0030): `Contour` extracts triangle isosurfaces as a `PolyData` with `F64`
  points from a 3D `ImageData` (`dims[a] >= 2` on every axis, refusing others) over a
  single-component `Point` array selected by `ScalarSource`. `Contour::value` and
  `Contour::values` (refusing empty or non-finite iso lists) derive all 256 cube cases
  without external tables using Lorensen–Cline cube topology, Montani implicit face
  disambiguation and interior-diagonal ear clipping (`-∇f` winding), merge vertices by
  exact corner or edge keys, skip voxels with a non-finite corner, drop degenerate triangles and
  unreferenced vertices, linearly interpolate all `point_data` arrays (rounding integers
  half away from zero), copy `cell_data` from source voxels, preserve all active roles,
  share `field_data`, and compute slices and vertices deterministically in parallel with
  `rayon`.
- Built (ADR-0031): `Plane` and `Slice` cut `ImageData`, `UnstructuredGrid` (all 14 linear
  cell types) and `PolyData` with one or more offsets along an oriented unit plane into a
  `PolyData` (3D cells -> triangle `polys`, 2D cells -> `lines`, 1D/0D cells -> `verts`).
  `Plane::from_origin_normal` refuses non-finite components and zero normals;
  `Slice::plane` and `Slice::offsets` classify points uniformly by `d >= offset` versus
  `d < offset` (emitting single-cell cuts on shared interior faces and `-normal` winding
  in 3D), derive `Tetra`, `Pyramid` and `Wedge` tables in `const fn` alongside
  `Voxel`/`Hexahedron` without external tables, sort concave polygon crossings into
  alternating segments, skip non-finite cells, weld vertices by exact corner/point/edge
  keys without epsilons, drop degenerate geometry and unreferenced vertices, keep `F64` on
  `ImageData` and input `F32`/`F64` point precision on `UnstructuredGrid` and `PolyData`,
  interpolate all `point_data` arrays, copy `cell_data` in VTK `verts`/`lines`/`polys`
  order, preserve active roles, share `field_data`, and run deterministically in parallel
  via `rayon`.
- Built (ADR-0032): `Clip` extracts the kept half-space (`Clip::plane`) or scalar threshold
  region (`Clip::scalar`, refusing `Cell` scalars and non-finite thresholds; `.invert(bool)`
  flips between `all >=` and `all <=` with at least one `<`, excluding all-`==` boundary cells)
  over `ImageData` (`UnstructuredGrid` output, correcting negative-spacing cell parity so
  volumes stay positive), `UnstructuredGrid` (all 14 linear cell types into
  `UnstructuredGrid`, mapping unclipped `Voxel`/`Pixel` to `Hexahedron`/`Quad`), and `PolyData`
  (`verts`/`lines`/`polys` with `TriangleStrip` expanded into `polys`). 3D cells keep fully
  retained cells whole and clip straddling cells via exact `Tetra` rules, Dompierre (1999)
  min-vertex-ID tetrahedralization when no quad face is fully kept, and conforming
  centroid-pyramid/frustum transitions when an unclipped quad face is kept; concave `Polygon`s
  triangulate by Newell-plane ear clipping before clipping; cells with non-finite coordinates
  or scalars are skipped; vertices weld by exact keys (`Point`, `Edge`, `Centroid`,
  `CentroidEdge`, `FrustumTop`) without epsilons; coordinates (`F64` on `ImageData`, input
  `F32`/`F64` on meshes) and `point_data` blend by convex weights; `cell_data`, active roles
  and `field_data` are preserved; and work runs deterministically in parallel via `rayon`.
- Built (ADR-0033): `Glyph` places a source `PolyData` (`verts`, `lines`, `polys`, `strips`)
  at kept points of an `ImageData` (`F64` output), `UnstructuredGrid`, or `PolyData`
  (preserving `F32`/`F64` points) into `PolyData`. `Glyph::new(source)` configures uniform or
  per-point scaling (`ScaleMode::Off`, `ScaleMode::Scalar` on `Point` scalars, or
  `ScaleMode::VectorMagnitude`, plus finite `.scale_factor(f64)`) and smooth shortest-arc
  `+X` alignment (`.orient(Option<VectorSource>)` with `ActiveVectors`, `ActiveNormals`, or
  `Named`, keeping identity for zero vectors). Non-finite inputs and points with final scale
  `<= 0.0` are skipped; replicated cells keep VTK `verts`/`lines`/`polys`/`strips` bucket
  order; input `point_data` (all ten types and five active roles) replicates per glyph
  vertex, source `cell_data` replicates per bucket, input `field_data` is shared; and work
  runs deterministically in parallel via `rayon`.
- Built (ADR-0034): `SparseToBlocks` expands a `SparseVolume` into a `MultiBlock` with two
  ordered children, `"leaves"` and `"tiles"`. `SparseToBlocks::new(name)` places each leaf
  as a `[9, 9, 9]`-point `ImageData` (`"leaf N"`) holding 512 `Float32` active cell scalars
  and each tile (unless `.include_tiles(false)` clears `"tiles"`) as a `[2, 2, 2]`-point
  `ImageData` (`"tile N"`) holding 1 `Float32` active cell scalar, scaled from index space
  by finite `.origin([f64; 3])` and finite positive `.voxel_size(f64)` while skipping
  background voxels and computing block arrays deterministically in parallel via `rayon`.
- Built (ADR-0043): `ExtractSurface` extracts outward-oriented exterior boundary faces of an
  `UnstructuredGrid` (cancelling shared interior faces of linear 3D cells and passing
  2D/1D/0D cells through) or `ImageData` (6 boundary faces in 3D, 1 plane in 2D, empty in
  1D/0D) into a `PolyData`, compacting surviving points in ascending order, gathering
  `point_data` and `cell_data`, preserving active roles and sharing `field_data`.
- Built (ADR-0043): `Triangulate` splits polygons (via Newell-plane ear clipping) and
  `TriangleStrip` cells of a `PolyData` into triangles, passing `verts` and `lines` through
  by default (`.pass_verts(bool)`, `.pass_lines(bool)`), sharing `points`, `point_data` and
  `field_data`, and replicating `cell_data` deterministically in parallel via `rayon`.
- Built (ADR-0043): `CellDataToPointData` averages `cell_data` arrays across incident cells
  onto points of an `ImageData`, `UnstructuredGrid` or `PolyData` (zero for isolated points),
  emitting `F64` for `F64` inputs and `F32` for all other numeric types, dropping `cell_data`
  by default (`.pass_cell_data(bool)`), overwriting same-named `point_data` arrays,
  promoting active `cell_data` roles and running deterministically in parallel via `rayon`.
- Built (ADR-0045): `Contour` also implements `Filter<UnstructuredGrid, Output = PolyData>`
  using the indexed-cell marching engine shared with `Slice`; `WarpByVector` and
  `WarpByScalar` displace points of `PolyData`, `UnstructuredGrid` and `ImageData` (into
  `UnstructuredGrid`); `PointDataToCellData` mirrors `CellDataToPointData` onto cells;
  `PolyDataNormals` computes unit vertex (and optional cell) `"Normals"` as `F32` active
  `Normals`; and `ExtractEdges` extracts unique undirected topological edges of `PolyData`,
  `UnstructuredGrid` and `ImageData` into line `PolyData`.
- Built (ADR-0046): `GradientFilter` (gradient, divergence, vorticity, Q-criterion),
  `StreamTracer` (RK4 streamline integration), `ProbeFilter`, `PlotOverLine`,
  `ResampleToImage`, `TransformFilter`, `AppendDatasets`, `CleanPolyData`, `Connectivity`,
  `Smooth`, `Decimate`, `Calculator` (non-recursive shunting-yard/RPN evaluator), and
  implicit-function (`Sphere`, `Cylinder`) `ImplicitSlice` and `ImplicitClip`.
- Built (ADR-0048): `SparseCsg` (`Union`, `Intersection`, `Difference`) and `SparseGradient`
  operate directly on active 8³ leaves of `SparseVolume` in parallel via `rayon` without
  expanding background voxels into dense cells.
- Other filters join by use.

## 7. Pipeline (`viskit-pipeline`, built)

Built in Stage 5 (ADR-0035):

- Nodes live in a `slotmap` arena addressed by `NodeId`: no reference cycles, no `RefCell`,
  and no `unsafe`.
- Each node holds either a source dataset (`Arc<DataObject>`), a type-erased `Filter` with
  its input `NodeId`, or a multi-branch `MultiBlock` fan-in over named input `NodeId`s,
  along with a parameter `revision`, a monotonic `output_revision`, an execution count, and
  a cached `(CacheKey, Arc<DataObject>)`.
- `update(node, &Request)`, `update_object(id, &Request)` and `update_all(ids, &Request)`
  pull: an explicit stack walks reachable ancestors, refuses missing nodes or cycles, groups
  nodes by topological level, computes each node's key from its `revision` and its inputs'
  `output_revision`s, returns the cache on a match, and executes stale independent branches
  at the same level in parallel via `rayon` while committing outputs deterministically.
- Typed handles (`Node<Out>`) and the `Dataset` trait give compile-time connection checks
  while the graph stores `DataObject`.
- Streaming (pieces, extents) is left room for by the `Request` argument to `update`, not
  built.

## 8. Files (`viskit-io`, built in part)

| Format | Read | Write | Status |
| :--- | :--- | :--- | :--- |
| XML `.vtu`, `.vtp`, `.vti` | yes | yes | written, appended raw, uncompressed or by zlib or LZ4 (docs/formats.md §2 to §5); read in every encoding, header width, byte order and compression but LZMA (docs/formats.md §7) |
| XML `.vtm` (multiblock), `.pvd` (time series) | yes | yes | `.vtm` written and read (docs/formats.md §6, §8); `.pvd` held, VTK having no reader of it to be its oracle |
| legacy `.vtk` | yes, both cell layouts (before 5.1, and 5.1's offsets and connectivity) | no | read in ASCII and big-endian binary, v2.0 to v5.1 (docs/formats.md §10, ADR-0041) |
| XML `.pvtu`, `.pvtp`, `.pvti` (parallel pieces) | yes | held | read into `MultiBlock`, one block per piece (docs/formats.md §9, ADR-0041) |
| VTKHDF `.vtkhdf` | held: HDF5 is C, and needs an exception to CODING.md Rule 12 | held | held |

- Format details — XML encodings, headers, compression, image extent/direction limits,
  and deterministic output — live in [docs/formats.md](docs/formats.md) (§2 to §8). XML is
  parsed by `roxmltree`, appended data cut out first (ADR-0013).
- Legacy binary is big-endian; the reader swaps bytes.
- The public API reads into viskit's types and writes from them; the lower layers (XML
  elements, arrays before decoding) are private (ADR-0008).
- Every reader takes a limit on what it allocates, set by the caller with no default, so
  a hostile file cannot exhaust memory (ADR-0013).
- Verified against VTK as the oracle (§2, P5; TESTING.md T13) and fuzzed (TESTING.md T6).

## 9. Drawing (`viskit-render`, built in part)

- wgpu, so that the same code draws natively and in a browser; `winit` for a window,
  only in the windowed program, never in the library.
- A **mapper** turns a dataset into GPU buffers, applying a colour map to the active
  scalars; a **scene** holds actors (a mapped dataset, a material, a transform), a camera
  and lights; a **renderer** draws a scene to a surface or an image.
- Headless drawing to an image is supported from the start, so that drawing is tested
  without a window, on any adapter wgpu offers, a software one (Mesa's lavapipe) included
  where a machine has no GPU (TESTING.md §1, Image tier).
- Built (ADR-0023): `Renderer::headless` takes the adapter wgpu chooses by default and by
  its environment (`WGPU_BACKEND`), and `Renderer::draw` draws a `Scene` to an `Image` of
  RGBA8 pixels, rows from the top, the API blocking. A `Scene` is a `Camera`, a background
  and `Actor`s; an `Actor` is a `PolyData`'s triangles in one colour (`Actor::new`) or
  coloured through a `ColourMap` by active point or cell scalars (`Actor::scalars`,
  ADR-0040), unlit by default with optional camera-headlight shading (`Actor::lit`,
  `0.2 + 0.8 * |n · d|`, matching `Actor::isosurface`), and a
  `PolyData` holding vertices, lines, strips or a polygon of other than three points is
  refused, naming it. The camera projects in parallel (`Camera::parallel`), as VTK's does, or in perspective
  (`Camera::perspective`, vertical field of view in `(0, π)`, clipping triangles behind
  the camera plane before projection; ADR-0040): from its position
  toward its focal point, its view up made perpendicular up the image, the image's right
  the direction crossed with the view up, and its parallel scale half the image's height
  in world units. The image is the background where no triangle covers a pixel's centre,
  and else the colour of the triangle nearest the camera there, every triangle drawn,
  behind the camera's position or in front of it, as a parallel projection sees both. Points reach the camera's
  frame in f64, and triangles are clipped to the image in f64 before rounding to f32, so
  that `F64` points far from the origin or reaching beyond `f32`'s range are drawn as near
  it. What wgpu reports is returned as an error, never left to its
  handler, which panics. Lights and transforms are held.
- Built (ADR-0025): `Actor::slice` cuts an `ImageData`, or a `MultiBlock` of them nested
  to any depth, by the plane perpendicular to an `Axis` at a world coordinate. A cell is
  cut when the coordinate lies from its lower face up to, not including, its upper one, so
  a plane on a face two cells or blocks share cuts one cell and a plane on a grid's upper
  face none; each cut cell is drawn as the rectangle where the plane meets it, in the
  colour of the cell's active scalar (one component read as f64), or if absent, by
  linearly interpolating active point scalars along `axis` to the four corners of the
  rectangle and across it (ADR-0040). A `ColourMap` places
  colours at fractions of a range of values, offers four named presets (`viridis`,
  `plasma`, `coolwarm`, `grayscale`; ADR-0040), colours a value linearly in RGB between the
  two around it, rounded to 8 bits, clamps a value outside the range to the nearer end's
  colour, as VTK's `vtkColorTransferFunction` does by default, and gives a NaN its own
  colour. Colours are computed on the CPU, once per cell or per corner; oblique planes are
  held.
- Built (ADR-0026): `Actor::isosurface` draws the surface where a `SparseVolume`'s field
  equals a finite value, ray marched on the GPU rather than expanded. The field is the
  trilinear interpolation between voxel centres, voxel `v` at `v + ½`, leaves, tiles and
  the background alike, marched within half a voxel of the leaves and tiles. Each pixel
  centre shows the first crossing along its ray, behind the camera's position or in front
  of it, lit by a light at the camera: the colour scaled by an ambient part and a diffuse
  part by the cosine between the direction of projection and the field's gradient, as the
  rustdoc states. The march is drawn as one triangle over the image whose fragments write
  their crossing's depth, so triangles, slices and surfaces hide one another by distance,
  and the scene's depth range takes in each surface's box. On the GPU, regions of 128
  voxels are found through a hash, open addressed and at most half full, each a tile or a
  table of its 16³ blocks; the leaves' values sit in one buffer. The march walks regions,
  blocks and cells, each walk restarted from indices, passes over what is one value other
  than the surface's, finds a cell's first root by cutting its cubic where the derivative
  is zero and bisecting, and takes positions from a multiple of 128 near the focal point.
  A volume beyond wgpu's default limits is refused, naming what it holds too many of.
- Built (ADR-0027): `Screen` opens a wgpu surface on anything convertible to
  `wgpu::SurfaceTarget<'static>` (a `winit` window in an `Arc`, or a canvas) without
  knowing `winit`, picks the first of `Bgra8Unorm` and `Rgba8Unorm` the surface offers
  (refusing others by name), prefers `Opaque` alpha mode (falling back to the first
  offered mode, or `Auto`), presents `Fifo`, configures the surface inside an error scope
  returning `Result<(), Error>`, and draws a `Scene` by the same pass as `Renderer::draw`.
  A side of zero leaves it unconfigured, where `Screen::draw` draws nothing and returns
  `Ok`; a surface lost or out of date is reconfigured and tried once more. The windowed
  viewer is `crates/viskit-render/examples/view.rs`, with `winit` as a dev-dependency of
  `viskit-render` alone.
- Built (ADR-0028): `Screen::new_async`, `Screen::resize_async` and `Screen::draw_async`
  expose the async surface constructor, reconfigure and draw pass required on
  WebGPU/WebAssembly (`Screen::new`, `Screen::resize` and `Screen::draw` block through
  `pollster::block_on`); `crates/viskit-render/examples/web.rs` and `web.html` attach
  `Screen` directly to a `<canvas>` via `SurfaceTarget::Canvas` and draw a synthetic
  sphere SDF `SparseVolume` isosurface and `ImageData` slice.
- Built (ADR-0040): `OrbitController` holds input-event-agnostic orbit, pan and zoom
  camera state outside the renderer and is shared by `examples/view.rs` and
  `examples/web.rs`.
- Built (ADR-0044, ADR-0045): `Actor::lines`, `Actor::lines_scalars`, `Actor::points` and
  `Actor::points_scalars` draw `PolyData` line segments and vertex markers by expanding them
  into screen-space quads of configurable pixel width or size in `f64` NDC before uploading
  to the triangle pipeline; `Actor::opacity` sets an actor's opacity in `0.0..=1.0`, sorting
  translucent triangles back-to-front and compositing them in a second alpha-blended pass
  after opaque geometry and isosurfaces; and lit triangle actors (`Actor::lit(true)`)
  perform smooth per-vertex headlight shading when active 3-component point `Normals` are
  present on `PolyData`.
- Built (ADR-0047): `ScalarBar` and `AxesOverlay` draw screen-space colour legends, crisp
  5×7 bitmap labels and orientation axes; `Actor::oblique_slice` cuts `ImageData`,
  `SparseVolume` (ADR-0048) and nested `MultiBlock`s by arbitrary planes; `Light`,
  `Material`, `Scene::add_light`, `Actor::material` and `Actor::transform` provide
  multi-light Blinn-Phong shading and per-actor affine transforms; `TransferFunction` and
  `Actor::volume` perform WebGPU emission-absorption Direct Volume Rendering (`volume.wgsl`)
  over `ImageData` and `SparseVolume`; `Texture` and `Actor::textured` map 2-component
  `TCoords`; and `Scene::pick` performs exact `f64` ray-triangle picking.
- Built (ADR-0048): `Renderer::compute_gradient_magnitude` runs a WebGPU compute shader
  (`compute_grad.wgsl`) on `Renderer`'s `wgpu::Device` to compute 3D central-difference
  gradient magnitudes on `ImageData`; `viskit::live` provides memory-bounded
  `load_vtk_bytes` for zero-backend browser/WASM viewers and `LiveSession` for zero-copy
  in-situ solver frame updates backed by `viskit-pipeline`.

## 10. brodo (`viskit-brodo`, built in part)

- A brodo grid's `GridView` is converted straight to VTK's kinds, its leaves and tiles
  found by `GridView::regions` and a leaf's values read by `GridView::leaf`, without
  thawing the grid; only the values of the arrays the result holds are copied (ADR-0016,
  ADR-0017).
- `to_sparse` fills a `SparseVolume` from a `GridView` of `f32`, without thawing it: its
  background, its leaves in `GridView::regions`' order, their values copied once, and its
  tiles, each its level's edge, in index space (ADR-0026). `viskit-render` reads only the
  `SparseVolume`, never brodo's layout; reading the frozen buffer on the GPU in place, as
  brodo's held viewer `piatto` is designed (brodo's ARCHITECTURE.md, section 6.2), stays
  brodo's.
- Conversions to VTK's kinds live here, not in brodo: a sparse volume to a multiblock of
  `ImageData` (a leaf of 8³ each, a tile one block of its region), or to an unstructured
  grid of voxels as brodo's own `.vtu` writer does.
- A grid is converted in index space, voxel `v` the cell from `v` to `v + 1`, its voxel
  size and affine map not applied (ADR-0018). `to_multiblock` gives a `MultiBlock` of two,
  `leaves` and `tiles`, each a `MultiBlock` in `GridView::regions`' order: a leaf an
  `ImageData` of 9³ points from its origin, spacing 1, its values cell data x fastest; a
  tile an `ImageData` of 2³ points from its origin, spacing its region's edge, its value
  one cell's. Each view is one array of each block, named by the caller; `Blocks` adds
  views of other fields whose leaves and tiles lie where the first's do, and refuses
  another. The first array of each role is active, as `Scalars`, or as `Vectors` for three
  components; the background is not written.
- brodo keeps its own ASCII `.vtu` output for checking its results; viskit's I/O is for
  everything else.
- `viskit-brodo` depends on brodo from crates.io as `brodo = "1.2"`, the least version
  giving `GridView::regions`, the exact version the one `Cargo.lock` holds (ADR-0016);
  the format versions it reads are brodo's (brodo's ARCHITECTURE.md, section 7).
