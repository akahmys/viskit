# Provenance

What each source file under `crates/*/src/` drew on, and for what (AGENTS.md S3), and what
was read of VTK and ParaView (S1). Only papers, public documentation, permissively
licensed code read as S1 allows, and brodo may appear here. Every file also draws on the
public API documentation of the dependencies its crate's `Cargo.toml` names, at the
versions `Cargo.lock` pins; a row names what else it draws on.

## References

| Key | Reference |
| :--- | :--- |
| VTK-FF | VTK's documentation of its file formats, the legacy and the XML pages, as https://docs.vtk.org/en/latest/vtk_file_formats/ served them on 2026-11-07 under VTK 9.7: the element types' names, and the point counts of the linear cells its examples show |
| VTK-CAM | `vtkCamera`'s documentation as VTK 9.7.2's Python module gives it (`SetParallelScale`, `SetViewUp`, `GetDirectionOfProjection`, `OrthogonalizeViewUp`), read on 2026-11-13: a parallel scale is half the viewport's height in world units, and the direction of projection runs from the position to the focal point. `vtkRenderer.WorldToView`, run on 2026-11-13, gave the projection `crates/viskit-render/src/camera.rs` computes to within 2.3e-16 at 20 points |
| VTK-CTF | `vtkColorTransferFunction` run in VTK 9.7.2's Python on 2026-11-16, its clamping on as by default: a value below the first point is given the first point's colour, and one above the last the last's |
| VTK-THR | `vtkThreshold` run in VTK 9.7.2's Python on 2026-11-22: inclusive `BETWEEN`, `LOWER` and `UPPER` bounds, `NaN` failing every predicate and kept under `Invert`, `AllScalars` defaulting to true, `Invert` negating the per-cell decision, zero-point cells always dropped, surviving cells and compacted points in ascending original index order, `Int64` compared as `f64`, all five active attributes and `FieldData` preserved, and `vtkImageData` mapped to `Voxel`, `Pixel`, `Line` or `Vertex` cells |
| MC-LC | Lorensen, W. E. and Cline, H. E. (1987), "Marching Cubes: A High Resolution 3D Surface Construction Algorithm", *ACM SIGGRAPH Computer Graphics* 21(4), 163–169: the 8-corner, 12-edge cube classification and linear edge intersection |
| MC-MON | Montani, C., Scateni, R. and Scopigno, R. (1994), "A modified look-up table for implicit disambiguation of Marching Cubes", *The Visual Computer* 10, 353–355: implicit separation of `>= iso` corners across ambiguous cube faces for crack-free meshes |
| VTK-MC | `vtkMarchingCubes`, `vtkContourFilter` and `vtkFlyingEdges3D` run in VTK 9.7.2's Python on 2026-11-22: `v >= iso` classification, `-∇f` triangle winding, exact triangle count and directed face-boundary agreement across all 256 masks, integer interpolation rounding half away from zero, and `cell_data` propagation |
| VTK-CUT | `vtkCutter`, `vtkPlaneCutter` and `vtkPlane` run in VTK 9.7.2's Python on 2026-11-22: `d >= offset` classification for single-cell emission on shared faces, `-normal` triangle winding, exact triangle count and boundary agreement across all 624 3D cell masks (`Tetra`, `Pyramid`, `Wedge`, `Hexahedron`, `Voxel`), lower-dimensional line/vertex mapping, and `F32`/`F64` precision preservation on `UnstructuredGrid` |
| DOMP-99 | Dompierre, J., Labbé, P., Vallet, M.-G. and Camarero, R. (1999), "How to Subdivide Pyramids, Prisms, and Hexahedra into Tetrahedra", *Proceedings of the 8th International Meshing Roundtable*, 195–204: minimum-vertex-index face-diagonal tetrahedralization of pyramids, wedges and hexahedra without Steiner points |
| VTK-CLIP | `vtkClipDataSet`, `vtkTableBasedClipDataSet` and `vtkClipPolyData` run in VTK 9.7.2's Python on 2026-11-23: `f >= value` versus `f < value` (`InsideOut`) boundary partitioning, unclipped `Voxel`/`Pixel` mapped to `Hexahedron`/`Quad`, `TriangleStrip` expansion into `polys`, `F32`/`F64` precision preservation, concave polygon clipped areas, and reference clipped volumes |
| VTK-GLYPH | `vtkGlyph3D` run in VTK 9.7.2's Python on 2026-11-23: `ScaleMode` (`Off`, scalar, vector magnitude), `Orient` vector/normal alignment and bisector rotation check (`+X` roll jump observed), zero-vector identity under non-vector scaling, grouped `verts`/`lines`/`polys` bucket replication, and `point_data` propagation |

## The rules and the harness, from brodo

The governance and phase documents, the tool configuration and every script under
`scripts/audit/` and `scripts/hooks/` were copied from brodo's working tree at commit
`0d15bca20ba8e050fa7cebe5e6de47feff577e4c` and changed for viskit (ADR-0001, AGENTS.md S2).

`crates/viskit-core/benches/harness/mod.rs` was copied from brodo's
`crates/brodo/benches/harness/mod.rs` at commit `7e1a392b78433ba0b9e7571acdeb047672652ccb`
and adapted for viskit (ADR-0051, AGENTS.md S2).

`scripts/audit/selftest.py` and `scripts/hooks/pre-push` were copied from brodo at commit
`7e1a392b78433ba0b9e7571acdeb047672652ccb` and adapted for viskit (ADR-0056, AGENTS.md S2).

## brodo's golden files

`crates/viskit-brodo/tests/data/frozen_v2_f32.bin` and `frozen_v2_f64x3.bin` were copied
unchanged from brodo's `crates/brodo/tests/data/` at tag v1.2.0, commit
`e27fd49391aeae715a237ecd97826f23c1b042bd` (AGENTS.md S2), as the grids VTK's reading of
the `.vtm` is held to.

## VTK and ParaView, read at a tag

What was read, and for what (AGENTS.md S1, ADR-0002). Their code is neither copied nor
translated; a format is written in docs/formats.md.

| Project | Tag | Commit | File | For |
| :--- | :--- | :--- | :--- | :--- |
| VTK | v9.7.2 | `0558d4d4e4bc86c4b4bf7af2f2488011a4de9e0f` | `Common/DataModel/vtkCellType.h` | the numbers of the linear cell types, 1 to 14, and their names |
| VTK | v9.7.2 | `0558d4d4e4bc86c4b4bf7af2f2488011a4de9e0f` | `Common/DataModel/vtkStructuredData.h` | how a structured grid's cells are counted from its points, an axis of one point counting one cell |
| VTK | v9.7.2 | `0558d4d4e4bc86c4b4bf7af2f2488011a4de9e0f` | `Common/DataModel/vtkStructuredData.cxx` | the same; it holds no count of its own |
| VTK | v9.7.2 | `0558d4d4e4bc86c4b4bf7af2f2488011a4de9e0f` | `IO/XML/vtkXMLWriter.cxx` | the attributes of `VTKFile` a writer writes: `version`, `byte_order`, `header_type`, `compressor` |
| VTK | v9.7.2 | `0558d4d4e4bc86c4b4bf7af2f2488011a4de9e0f` | `IO/XMLParser/vtkXMLDataParser.cxx` | what `header_type` may be, that its absence means `UInt32`, and the header before an uncompressed block, and the header of a compressed one |
| VTK | v9.7.2 | `0558d4d4e4bc86c4b4bf7af2f2488011a4de9e0f` | `IO/XML/vtkXMLReader.cxx` | which file versions a reader accepts |
| VTK | v9.7.2 | `0558d4d4e4bc86c4b4bf7af2f2488011a4de9e0f` | `IO/XML/vtkXMLReaderVersion.h` | the newest version a reader accepts, 2.3 |
| VTK | v9.7.2 | `0558d4d4e4bc86c4b4bf7af2f2488011a4de9e0f` | `IO/XML/vtkXMLUnstructuredDataReader.cxx` | what a version below 2 changes: the name of the ghost array |
| VTK | v9.7.2 | `0558d4d4e4bc86c4b4bf7af2f2488011a4de9e0f` | `IO/XML/vtkXMLWriterBase.cxx` | the block size, 32768, and the compression level, 5, a writer sets |
| VTK | v9.7.2 | `0558d4d4e4bc86c4b4bf7af2f2488011a4de9e0f` | `IO/Core/vtkZLibDataCompressor.cxx` | that a zlib piece is a zlib stream, and is read back to exactly its size |
| VTK | v9.7.2 | `0558d4d4e4bc86c4b4bf7af2f2488011a4de9e0f` | `IO/Core/vtkLZ4DataCompressor.cxx` | that an LZ4 piece is an LZ4 block, and how a level maps to its acceleration |
| VTK | v9.7.2 | `0558d4d4e4bc86c4b4bf7af2f2488011a4de9e0f` | `IO/Core/vtkDataCompressor.cxx` | that each piece is decompressed on its own |

## Source files

| File | Draws on |
| :--- | :--- |
| `crates/viskit-core/src/lib.rs` | nothing else |
| `crates/viskit-core/src/error.rs` | nothing else |
| `crates/viskit-core/src/array.rs` | VTK-FF, for the element types and their names |
| `crates/viskit-core/src/points.rs` | nothing else |
| `crates/viskit-core/src/attributes.rs` | VTK 9.7.2's Python, run on 2026-11-07, for the numbers of components each role takes (ADR-0009) |
| `crates/viskit-core/src/cells.rs` | VTK's `vtkCellType.h` at v9.7.2, for the cell numbers and names; VTK-FF, for the point counts of the linear cells |
| `crates/viskit-core/src/image.rs` | VTK's `vtkStructuredData.h` at v9.7.2, for how cells are counted |
| `crates/viskit-core/src/poly.rs` | nothing else |
| `crates/viskit-core/src/unstructured.rs` | nothing else |
| `crates/viskit-core/src/sparse.rs` | brodo's ARCHITECTURE.md, section 4.1, at v1.2.0, for a tree's leaves of 8³ and tiles standing for cubes of one value (ADR-0026) |
| `crates/viskit-core/src/object.rs` | nothing else |
| `crates/viskit-io/src/lib.rs` | nothing else |
| `crates/viskit-io/src/error.rs` | nothing else |
| `crates/viskit-io/src/xml.rs` | VTK-FF and VTK's `vtkXMLDataParser.cxx` at v9.7.2, for the appended block; the XML 1.0 specification, for the characters a name may hold and how they are escaped |
| `crates/viskit-io/src/file.rs` | VTK-FF, for the elements every XML file shares; VTK's `vtkXMLWriter.cxx` and the readers listed above at v9.7.2, and files VTK 9.7.2 wrote, for the file's attributes and layout (docs/formats.md §1) |
| `crates/viskit-io/src/compress.rs` | VTK's `vtkXMLDataParser.cxx`, `vtkXMLWriterBase.cxx` and the compressors listed above at v9.7.2, and files VTK 9.7.2 wrote, for the compressed block (docs/formats.md §2) |
| `crates/viskit-io/src/vtm.rs` | VTK-FF, and files VTK 9.7.2 wrote and read, for the elements of `.vtm`, how its datasets' files are named and where they go (docs/formats.md §6) |
| `crates/viskit-io/src/vtu.rs` | VTK-FF and files VTK 9.7.2 wrote, for the elements of `.vtu` |
| `crates/viskit-io/src/vtp.rs` | VTK-FF and files VTK 9.7.2 wrote, for the elements of `.vtp` and their order; VTK 9.7.2's Python, run on 2026-11-07, for the order it numbers polygonal cells in |
| `crates/viskit-io/src/vti.rs` | VTK-FF and files VTK 9.7.2 wrote, for the attributes of `.vti`'s `ImageData` and `Piece` |
| `crates/viskit-io/src/read/mod.rs` | VTK's `vtkXMLReader.cxx` and `vtkXMLDataParser.cxx` at v9.7.2, and files VTK 9.7.2 wrote, for the `VTKFile` attributes a reader accepts and where appended data starts and ends (docs/formats.md §7); `roxmltree` 0.21.2, measured on 2026-11-07 and 2026-11-11, for the memory and time its tree takes and what is refused before parsing (ADR-0013) |
| `crates/viskit-io/src/read/tree.rs` | nothing else |
| `crates/viskit-io/src/read/block.rs` | VTK's `vtkXMLDataParser.cxx` and the compressors listed above at v9.7.2, for the headers of a block; files VTK 9.7.2 wrote, for how a binary or base64 block's header and pieces are encoded apart (docs/formats.md §7) |
| `crates/viskit-io/src/read/array.rs` | VTK-FF, for the `DataArray` attributes and the three formats; files VTK 9.7.2 wrote, for the `InformationKey` elements it adds (docs/formats.md §7) |
| `crates/viskit-io/src/read/vtu.rs` | VTK-FF and files VTK 9.7.2 wrote, for the elements of `.vtu` |
| `crates/viskit-io/src/read/vtp.rs` | VTK-FF and files VTK 9.7.2 wrote, for the elements of `.vtp` |
| `crates/viskit-io/src/read/vtm.rs` | VTK-FF, and files VTK 9.7.2 wrote, for the elements of `.vtm` and what it writes for a block given no name or holding nothing (docs/formats.md §8) |
| `crates/viskit-io/src/read/vti.rs` | VTK-FF and files VTK 9.7.2 wrote, for the attributes of `.vti`'s `ImageData` and `Piece`, and what VTK writes for an extent not starting at 0 and a direction not the identity (ADR-0013, ADR-0041) |
| `crates/viskit-io/src/read/parallel.rs` | VTK-FF and files VTK 9.7.2 wrote on 2026-12-07 (`vtkXMLPUnstructuredGridWriter`, `vtkXMLPPolyDataWriter`, `vtkXMLPImageDataWriter`), for `.pvtu`, `.pvtp` and `.pvti` elements, `Piece Source` and shifted `.vti` piece extents (docs/formats.md §9, ADR-0041) |
| `crates/viskit-io/src/read/legacy.rs` | VTK-FF and files VTK 9.7.2 wrote on 2026-12-07 (`vtkUnstructuredGridWriter`, `vtkPolyDataWriter`, `vtkStructuredPointsWriter` at v4.2 and v5.1, ASCII and big-endian binary), for legacy `.vtk` headers, dataset sections and attributes (docs/formats.md §10, ADR-0041) |
| `crates/viskit-io/src/read/legacy_values.rs` | VTK-FF and files VTK 9.7.2 wrote on 2026-12-07, for pre-5.1 `CELLS` and 5.1 `OFFSETS`/`CONNECTIVITY` layouts and big-endian binary encoding (docs/formats.md §10, ADR-0041) |
| `crates/viskit-brodo/src/lib.rs` | nothing else |
| `crates/viskit-brodo/src/error.rs` | nothing else |
| `crates/viskit-brodo/src/value.rs` | brodo's `crates/brodo/src/field.rs` at v1.2.0, for the value types brodo freezes |
| `crates/viskit-render/src/lib.rs` | nothing else |
| `crates/viskit-render/src/error.rs` | nothing else |
| `crates/viskit-render/src/image.rs` | nothing else |
| `crates/viskit-render/src/camera.rs` | VTK-CAM, for what a parallel camera's four values mean |
| `crates/viskit-render/src/controller.rs` | nothing else |
| `crates/viskit-render/src/scene.rs` | nothing else |
| `crates/viskit-render/src/colour.rs` | VTK-CTF, for a colour map's values outside its range; matplotlib's CC0 Viridis and Plasma control points and Moreland (2009), "Diverging Color Maps for Scientific Visualization", for the Cool-Warm anchor colours (ADR-0040) |
| `crates/viskit-render/src/slice.rs` | nothing else |
| `crates/viskit-render/src/surface.rs` | the spike `spikes/q010-isosurface/` (ADR-0026), for a hash of regions of 128 over tables of their blocks, and MurmurHash3's finaliser |
| `crates/viskit-render/src/march.wgsl` | the spike `spikes/q010-isosurface/` (ADR-0026), for the march restarted from indices, positions taken from an origin near the focal point, and the stable quadratic; brodo's docs/formats.md, section 5, at v1.2.0, for voxel `v` sampled at `v + ½` |
| `crates/viskit-render/src/renderer.rs` | the spike `spikes/q008-drawing/` (ADR-0022, ADR-0023), for drawing headless with wgpu and reading the image back |
| `crates/viskit-render/src/primitives.rs` | nothing else |
| `crates/viskit-render/src/lighting.rs` | nothing else |
| `crates/viskit-render/src/oblique.rs` | nothing else |
| `crates/viskit-render/src/overlay.rs` | nothing else |
| `crates/viskit-render/src/texture.rs` | nothing else |
| `crates/viskit-render/src/volume.rs` | nothing else |
| `crates/viskit-render/src/volume.wgsl` | nothing else |
| `crates/viskit-render/src/compute.rs` | nothing else |
| `crates/viskit-render/src/compute_grad.wgsl` | nothing else |
| `crates/viskit-render/src/screen.rs` | nothing else |
| `crates/viskit-brodo/src/sparse.rs` | brodo's `crates/brodo/src/view.rs` and `crates/brodo/src/tree.rs` at v1.2.0 and `topology.rs` (`LeafNumber`) at v3.0.0 (ADR-0026, ADR-0054), for a view's background, leaves, tiles and their levels' edges |
| `crates/viskit-brodo/src/convert.rs` | brodo's ARCHITECTURE.md, sections 4.1, 4.6 and 4.7, `crates/brodo/src/view.rs`, `crates/brodo/src/tree.rs` and `crates/brodo/src/vtk.rs` at v1.2.0, and `topology.rs` (`LeafNumber`) at v3.0.0 (ADR-0018, ADR-0054), for a leaf's values in order, a tile's region, and how brodo's own `.vtu` places voxels in index space |
| `crates/viskit-filters/src/lib.rs` | nothing else |
| `crates/viskit-filters/src/error.rs` | nothing else |
| `crates/viskit-filters/src/gather.rs` | nothing else |
| `crates/viskit-filters/src/threshold.rs` | VTK-THR, for `Threshold`'s predicate, inversion, zero-point cell, compaction and `ImageData` cell-type behaviour (ADR-0029) |
| `crates/viskit-filters/src/marching_cubes.rs` | MC-LC and MC-MON, for 3D cell topology, Montani implicit face disambiguation and interior-diagonal ear clipping; VTK-MC and VTK-CUT, for `-∇f` / `-normal` triangle winding verified across all 256 voxel/hexahedron, 16 tetra, 32 pyramid and 64 wedge masks (ADR-0030, ADR-0031) |
| `crates/viskit-filters/src/contour.rs` | VTK-MC, for point classification, integer attribute rounding and `cell_data` propagation (ADR-0030) |
| `crates/viskit-filters/src/plane.rs` | nothing else |
| `crates/viskit-filters/src/slice.rs` | VTK-CUT, for plane classification, winding and output layout over `ImageData`, `UnstructuredGrid` and `PolyData` (ADR-0031) |
| `crates/viskit-filters/src/slice_mesh.rs` | VTK-CUT, for 0D–3D linear cell slicing, `F32`/`F64` point preservation and VTK `PolyData` cell ordering (ADR-0031) |
| `crates/viskit-filters/src/clip.rs` | VTK-CLIP, for half-space/scalar kept-side semantics, dataset output types, `F32`/`F64` point preservation and VTK `PolyData` cell ordering (ADR-0032) |
| `crates/viskit-filters/src/clip_cells.rs` | DOMP-99 and VTK-CLIP, for minimum-vertex-index 3D cell tetrahedralization, conforming centroid-pyramid/frustum transitions, 2D ear clipping and linear cell clipping rules (ADR-0032) |
| `crates/viskit-filters/src/glyph.rs` | VTK-GLYPH, for glyph scaling/orientation modes, zero-vector fallback, grouped `PolyData` cell bucket replication and attribute propagation (ADR-0033) |
| `crates/viskit-filters/src/sparse_blocks.rs` | nothing else |
| `crates/viskit-filters/src/grid.rs` | nothing else |
| `crates/viskit-filters/src/surface.rs` | VTK 9.7.2's Python (`vtkDataSetSurfaceFilter`), run on 2026-12-07, for outward 3D cell face orientations, shared-face cancellation and `ImageData` boundary surfaces (ADR-0043) |
| `crates/viskit-filters/src/triangulate.rs` | VTK 9.7.2's Python (`vtkTriangleFilter`), run on 2026-12-07, for `PassVerts`/`PassLines` defaults and polygon/strip triangulation (ADR-0043) |
| `crates/viskit-filters/src/cell_to_point.rs` | VTK 9.7.2's Python (`vtkCellDataToPointData`), run on 2026-12-07, for uniform incident-cell averaging, output float/double type mapping, name-collision replacement and active role promotion (ADR-0043) |
| `crates/viskit-filters/src/warp.rs` | VTK 9.7.2's Python (`vtkWarpVector`, `vtkWarpScalar`), run on 2026-12-08, for scaled vector and scalar-normal point displacement (ADR-0045) |
| `crates/viskit-filters/src/point_to_cell.rs` | VTK 9.7.2's Python (`vtkPointDataToCellData`), run on 2026-12-08, for uniform vertex averaging, output float/double type mapping, `PassPointData` default and active role promotion (ADR-0045) |
| `crates/viskit-filters/src/normals.rs` | VTK 9.7.2's Python (`vtkPolyDataNormals`), run on 2026-12-08, for unit vertex normal averaging and active `Float32` `"Normals"` array output (ADR-0045) |
| `crates/viskit-filters/src/edges.rs` | VTK 9.7.2's Python (`vtkExtractEdges`), run on 2026-12-08, for deduplicated topological edge extraction into line `PolyData` (ADR-0045) |
| `crates/viskit-filters/src/gradient.rs` | VTK 9.7.2's Python (`vtkGradientFilter`), run on 2026-12-08, for gradient, divergence, vorticity and Q-criterion definitions (ADR-0046) |
| `crates/viskit-filters/src/stream.rs` | nothing else |
| `crates/viskit-filters/src/probe.rs` | nothing else |
| `crates/viskit-filters/src/mesh_ops.rs` | nothing else |
| `crates/viskit-filters/src/calculator.rs` | nothing else |
| `crates/viskit-filters/src/implicit.rs` | nothing else |
| `crates/viskit-filters/src/sparse_ops.rs` | nothing else |
| `crates/viskit-pipeline/src/lib.rs` | nothing else |
| `crates/viskit-pipeline/src/error.rs` | nothing else |
| `crates/viskit-pipeline/src/dataset.rs` | nothing else |
| `crates/viskit-pipeline/src/pipeline.rs` | nothing else |
| `crates/viskit/src/lib.rs` | nothing else |
| `crates/viskit/src/live.rs` | nothing else |
