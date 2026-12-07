# Formats

What of VTK's file formats viskit reads and writes, and how, in viskit's own words
(AGENTS.md S1). It is a promise's home for what is read and written (AGENTS.md); VTK is
the measurement each statement here is held to (TESTING.md T13).

## 1. Sources

Each section names the VTK documentation, and the readings of VTK's source recorded in
PROVENANCE.md, that it rests on, with their versions.

- VTK's documentation of its XML formats (PROVENANCE.md, VTK-FF): the elements, the
  `DataArray` attributes and the three formats of array data. It does not state the header
  before each block of appended data, `header_type`, or what a file's `version` changes.
- VTK 9.7.2's source, read at tag v9.7.2 (PROVENANCE.md): `vtkXMLWriter.cxx` for the
  `VTKFile` attributes, `vtkXMLDataParser.cxx` for `header_type` and the header of a block,
  `vtkXMLReader.cxx` and `vtkXMLReaderVersion.h` for the versions a reader accepts, and
  `vtkXMLUnstructuredDataReader.cxx` for what the version changes in an unstructured file.
- Files VTK 9.7.2's Python wrote and read on 2026-11-07, measured byte by byte: a grid of
  one tetrahedron with point, cell and field arrays, and an empty grid.

## 2. VTK's XML files, as viskit writes them

What `viskit_io::write_vtu`, `write_vtp` and `write_vti` share. VTK 9.7.2 reads what each
writes back with the same values, by bits, compressed or not (TESTING.md T13, ADR-0010).

**The file.** One `VTKFile` element, with `type` the dataset's kind, `version="1.0"`,
`byte_order="LittleEndian"` and `header_type="UInt64"`, and, when the data is compressed,
`compressor`: `vtkZLibDataCompressor` for zlib, `vtkLZ4DataCompressor` for LZ4. VTK 9.7.2
writes `version="1.0"` for these kinds, and its readers accept every major version up to
2; a major version below 2 changes only how a ghost array is named, which viskit does not
write. Inside it, the dataset's element (§3 to §5), then `AppendedData`, with
`encoding="raw"`.

**The dataset's element** holds a `FieldData` element with the field data's arrays, left
out when there are none, then one `Piece`, holding `PointData` and `CellData`, both
written even when empty, then what the kind adds.

**Each array** is a `DataArray` element with `type` (the XML name of its element type),
`Name`, `NumberOfComponents`, `format="appended"` and `offset`; an array of field data also
has `NumberOfTuples`. viskit writes no `RangeMin` or `RangeMax`: VTK 9.7.2 reads a file
without them to the same values.

- Points, where a kind has them, are a `Points` element holding one array named `Points`,
  of three components, `Float32` or `Float64` as the points are held (ADR-0003).
- Cells, where a kind lists them, are arrays named `connectivity` and `offsets`, both
  `Int64` (ADR-0004). The offsets are those of each cell's end, so the leading 0 viskit
  holds is not written.
- `PointData` and `CellData` hold their arrays in order, and name the active arrays by the
  attributes `Scalars`, `Vectors`, `Normals`, `TCoords` and `Tensors`, each giving an
  array's name.

**Names** are written with `&`, `<`, `>`, `"` and `'` as XML's entities, and tab, line
feed and carriage return as character references, so that an XML reader returns them
unchanged.

**The appended data** is a line feed, three spaces and `_`, then each array's block in the
order the elements name them, with nothing between them, then a line feed, two spaces,
`</AppendedData>`, a line feed, `</VTKFile>` and a line feed. An array's `offset` is the
position of its block's first byte, counted in bytes from the byte after `_`.

Uncompressed, a block is the number of its data's bytes, as a little-endian `UInt64`, then
the values, little-endian. An empty array's block is its header alone, of 0.

Compressed, an array's values, little-endian, are cut into pieces of 32768 bytes, the last
holding what remains, and each piece is compressed on its own. The block is a header of
little-endian `UInt64`s, then the compressed pieces in order: the number of pieces, 32768,
the size of the last piece if it is shorter than 32768 and else 0, then each compressed
piece's size in bytes. An empty array has no piece, and its header is `0 32768 0`. zlib
writes each piece as a zlib stream (RFC 1950) at level 5, the level VTK 9.7.2's writers
set; LZ4 writes each as an LZ4 block, with no frame. Which compressed bytes stand for a
piece is not promised, only that they decompress to it.

**Refused**, each by an error naming it (CODING.md Rule 21): a name holding a character XML
1.0 does not allow (a control character other than tab, line feed and carriage return, or
U+FFFE or U+FFFF); and an active array whose name an earlier array of the same attributes
also has, which a reader, finding the first of that name, would take for another.

**Same input, same bytes**: the output depends on the dataset alone.

## 3. Writing `.vtu`

`viskit_io::write_vtu` writes an `UnstructuredGrid`: `type="UnstructuredGrid"`, the element
`UnstructuredGrid`, and a `Piece` with `NumberOfPoints` and `NumberOfCells` holding, after
`PointData` and `CellData`, the points and a `Cells` element with `connectivity`, `offsets`
and `types`, `UInt8`, each cell's VTK number.

## 4. Writing `.vtp`

`viskit_io::write_vtp` writes a `PolyData`: `type="PolyData"`, the element `PolyData`, and a
`Piece` with `NumberOfPoints`, `NumberOfVerts`, `NumberOfLines`, `NumberOfStrips` and
`NumberOfPolys` holding, after `PointData` and `CellData`, the points and the elements
`Verts`, `Lines`, `Strips` and `Polys`, in that order, as VTK 9.7.2 writes them, each with
its `connectivity` and `offsets`. The cells are numbered vertices, lines, polygons, strips,
as VTK 9.7.2 numbers them, and the cell data follows that order, not the elements'.

## 5. Writing `.vti`

`viskit_io::write_vti` writes an `ImageData`: `type="ImageData"`, and the element
`ImageData` with `WholeExtent`, `Origin`, `Spacing` and `Direction`, holding a `Piece` with
`Extent`, which holds `PointData` and `CellData` alone. The extent of an image of
dimensions `nx ny nz` is `0 nx-1 0 ny-1 0 nz-1`, the same in both; an axis of no points is
`0 -1`. The direction is the identity, `1 0 0 0 1 0 0 0 1`. The origin and spacing are
decimal numbers, each the shortest that reads back as the same `f64`.

**Refused**, besides §2's: an origin or spacing that is not finite, which no decimal
number writes.

## 6. Writing `.vtm`

`viskit_io::write_vtm` writes a `MultiBlock` to a path, `NAME.vtm`, and each of its datasets
to a file of its own in the directory `NAME` beside it, which it makes if it is missing; a
file there of the same name is replaced, and no other is touched. VTK 9.7.2 reads the tree
back with its names, and every dataset with the same values (§2).

**The datasets' files** are named `NAME_K` and the extension of their kind, `.vtu`, `.vtp`
or `.vti`, K counting the datasets from 0 in the order a walk of the tree meets them, each
block's children in order before the next block, as VTK 9.7.2 names them. Each is written
as §3 to §5 state, with the same compression.

**The `.vtm` file** is one `VTKFile` element, with `type="vtkMultiBlockDataSet"`,
`version="1.0"` and `byte_order="LittleEndian"`, holding a `vtkMultiBlockDataSet` element.
In it each block is, in order, a `Block` element with `index` (its place among its
siblings, from 0) and `name`, holding its children the same way, when it is a
`MultiBlock`; or else a `DataSet` element with `index`, `name` and `file`, the path of its
dataset's file from the `.vtm` file's directory, `NAME/NAME_K.EXT`, its parts joined by
`/`. Names, and the path, are escaped as §2 says. VTK 9.7.2 reads such a file without the
XML declaration and `header_type` it writes itself.

**Refused**, besides §2's: a path with no file name, or one not in UTF-8, which no `file`
attribute writes; and a tree holding a `SparseVolume` anywhere, which no VTK file holds,
before anything is written.

`.pvd` is not written: VTK 9.7.2 neither reads nor writes it, so VTK cannot be its oracle
(TESTING.md T13; ROADMAP.md §2).

## 7. Reading `.vtu`, `.vtp` and `.vti`

`viskit_io::read_vtu`, `read_vtp` and `read_vti` read an `UnstructuredGrid`, a `PolyData`
and an `ImageData` from what VTK 9.7.2 writes, under a limit (ADR-0013). Every golden file
VTK wrote (`crates/viskit-io/tests/data/`, TESTING.md T13) is read with the values VTK
reads from it, by bits, and every file viskit writes (§2 to §5) is read back to the
dataset it was written from.

**The file.** One `VTKFile` element whose `type` is the reader's kind, `UnstructuredGrid`,
`PolyData` or `ImageData`, holding that kind's element. Its attributes:

- `version`: `0.1` or `1.0`, the versions VTK 9.7.2 writes, `0.1` with `UInt32` headers
  and `1.0` with `UInt64`, measured on 2026-11-07. They read alike for the arrays viskit
  holds (§2).
- `byte_order`: `LittleEndian` or `BigEndian`, the order of every binary value, headers
  included.
- `header_type`: `UInt32` or `UInt64`, the width of every header's numbers; `UInt32` when
  absent, as VTK 9.7.2 reads it.
- `compressor`: absent, `vtkZLibDataCompressor` or `vtkLZ4DataCompressor`.

**Elements** are those §3 to §5 write, in any order among siblings, and one `Piece`. In the
dataset's element, `FieldData` is optional; in the `Piece`, `PointData`, `CellData`,
`Points` and the cell elements are each optional, one absent read as holding nothing.

**Each array** is a `DataArray` with `type`, one of the ten XML names of the element types
(ARCHITECTURE.md §5.1); `Name`, absent read as empty; `NumberOfComponents`, absent read as
1; `format`, `ascii`, `binary` or `appended`; `offset` for an appended one; and
`NumberOfTuples`, which an array of field data must have. The number of tuples of the
points' array, of a cell array and of an array of point or cell data is the piece's points
or cells, or the cells' indices, and its `NumberOfTuples`, which VTK 9.7.2 writes, must
be that number when present. `RangeMin` and `RangeMax`, and
an `InformationKey` element named `L2_NORM_RANGE` of location `vtkDataArray`, are ranges
VTK derives from the values, and are skipped. The point data's and the cell data's
attributes `Scalars`, `Vectors`, `Normals`, `TCoords` and `Tensors` make the first array
of their name active, as VTK does.

- Points are the one array of `Points`, `Float32` or `Float64` (ADR-0003).
- `connectivity`, `offsets` and `types` have one component. `connectivity` and
  `offsets` are `Int32` or `Int64`, held as `i64` (ADR-0004); the
  leading 0 the offsets omit is added. A `.vtu`'s `types` are `UInt8`, each a cell type
  VTK numbers 1 to 14 (ADR-0006).
- A `.vti`'s `ImageData` has `WholeExtent`, `Origin` and `Spacing`, and may have
  `Direction`, read as the identity when absent; its `Piece` has `Extent`. Its dimensions
  are the extent's sizes, `i1 - i0 + 1` on each axis.

**The values**, in each format:

- `ascii`: the array's text, the direct text of its `DataArray`, holds its values
  separated by white space, integers in decimal and floating values as Rust's `str::parse`
  reads them, which rounds correctly. VTK 9.7.2 writes an infinite or a subnormal value
  in ascii that it cannot read back itself, measured on 2026-11-07.
- `binary`: the text, white space left out, is base64. Uncompressed, it encodes the
  block's header, one number, the bytes of the values, then the values, together; it
  must decode to exactly those bytes.
  Compressed, it encodes the header (§2's numbers, in the header's width) on its own,
  padded, then the compressed pieces together.
- `appended`: `AppendedData`'s `encoding` is `raw` or `base64`. Its data starts after the
  `_` that follows the element's start, and ends at the last `</AppendedData>`; an array's
  `offset` counts from the byte after `_`. Raw, a block is as §2 says, in the header's
  width and the file's byte order. Base64, a block is encoded as a `binary` array's text
  is, and its `offset` counts characters.
- Compressed, each piece is decompressed to the size the header gives it, 32768 bytes or
  the last piece's, and a piece that decompresses to another size is refused.

**Under the limit.** `ReadOptions::new(limit)` sets the most bytes a read may make from the
file: the input it reads, the XML tree, counted as 16384 bytes plus 32 for each byte of its
text, and each block decoded or decompressed and each array's values, each counted before
it is made from the size the file declares. A read that would pass it stops with
`Error::Limit`.

**Refused**, each by an error naming it (CODING.md Rule 21): a file that is not XML or
not UTF-8; a DTD; before parsing, a start tag holding `xmlns` outside its attributes'
values, a namespace declaration, elements nested more than 64 deep, the root counted, and
an element of more than 64 attributes (ADR-0013); a `type`, `version`, `byte_order`, `header_type`, `compressor`
(`vtkLZMADataCompressor` among them), `format` or `encoding` not listed above; an element
or a `DataArray` attribute not listed above, an `InformationKey` other than the skipped
one included; an array whose values are too few or too many for its tuples, or that does
not decode, an uncompressed base64 block decoding to fewer bytes than its header declares
among them; a `NumberOfTuples` other than the piece's on an array whose tuples the piece
sets; a cell array of more than one component; a header whose sizes overflow, or point past the data; a piece more than one;
an image whose extent does not start at 0 on every axis, whose piece's extent is not its
whole extent, or whose direction is not the identity, since `ImageData` holds none of
them; and what the dataset's constructor refuses (ADR-0009). VTK 9.7.2 writes an array's
name unescaped, so a name it wrote holding `&`, `<` or `"` makes a file that is not XML,
which VTK cannot read either, measured on 2026-11-07.

## 8. Reading `.vtm`

`viskit_io::read_vtm` reads a `MultiBlock` from a `.vtm` file at a path and the datasets'
files it names, under one limit for all of them (§7, ADR-0013). Every golden tree VTK wrote
is read with the tree and the values VTK reads from it, and every tree viskit writes (§6)
is read back to the tree it was written from.

**The `.vtm` file** is one `VTKFile` element, optionally after an XML declaration, whose
`type` is `vtkMultiBlockDataSet` and `version` `0.1` or `1.0`, as §7 says; `byte_order`,
`header_type` and `compressor`, which VTK 9.7.2 writes there too, are checked as §7 says
and change nothing, each dataset's file stating its own. It holds one
`vtkMultiBlockDataSet` element, holding the root's blocks in order:

- a `Block` element, a `MultiBlock` holding its own blocks the same way;
- a `DataSet` element with `file`, the dataset in that file, read by its extension,
  `.vtu`, `.vtp` or `.vti`, as §7 says.

Each has `index`, its place among its siblings counted from 0, and may have `name`, a
block's name, empty when absent, as VTK 9.7.2 writes a block it was given no name for.

**The path** in `file` is relative to the `.vtm` file's directory, its parts joined by `/`,
each a name: not empty, not `.` or `..`, holding no `\` or `:`; and the file it names,
once that path and the directory are made canonical, links resolved, must be within the
directory, so that a read stays within it, a link that stays within it followed.

**Refused**, besides §7's, each by an error naming it: an `index` other than its place; a
`DataSet` without `file`, which VTK 9.7.2 writes for a block that holds nothing, measured
on 2026-11-07, and a `MultiBlock` cannot hold; a path that is absolute or has a part §8
does not allow, or whose file, links resolved, is not within the directory; an extension other than the three; and a file that cannot be read.

## 9. Reading `.pvtu`, `.pvtp` and `.pvti`

`viskit_io::read_pvtu`, `viskit_io::read_pvtp` and `viskit_io::read_pvti` read VTK's
parallel XML piece collections into a `MultiBlock`, one block per `<Piece Source="..."/>`
in document order with `Source` as the block name, under one shared allocation limit for
the parallel file and every piece file (§7, ADR-0041).

**The parallel file** is one `VTKFile` element, optionally after an XML declaration, whose
`type` matches the reader (`PUnstructuredGrid`, `PPolyData` or `PImageData`) and whose
`version`, `byte_order`, `header_type` and `compressor` are checked as §7 says. Its one
dataset element (`PUnstructuredGrid`, `PPolyData` or `PImageData`) holds:

- for `PUnstructuredGrid` and `PPolyData`: optional `GhostLevel` attribute, optional
  `PPointData`, `PCellData`, `PPoints` and `FieldData` metadata elements, and zero or more
  `Piece` elements with `Source`;
- for `PImageData`: `WholeExtent`, `Origin`, `Spacing`, optional `GhostLevel` and
  `Direction` attributes, optional `PPointData`, `PCellData` and `FieldData` metadata
  elements, and zero or more `Piece` elements with `Source` and optional `Extent`.

**Each piece** is resolved relative to the parallel file's directory under the same path
and canonical-directory containment rules as §8 (`read_vtm`), and must carry the matching
extension (`.vtu`, `.vtp` or `.vti`). Each `.vtu` and `.vtp` piece is read as §7 says.
Each `.vti` piece is read as §7 says, except that a non-zero starting `WholeExtent`
(`i0..=i1`, `j0..=j1`, `k0..=k1` with `Piece Extent == WholeExtent`, as VTK 9.7.2's
`vtkXMLPImageDataWriter` writes, measured on 2026-12-07) shifts the resulting `ImageData`
origin to `origin[a] + first * spacing[a]` with dimensions `last - first + 1` (ADR-0041).

**Refused**, besides §7's and §8's path checks, each by an error naming it: a mismatched
`VTKFile` `type` or piece extension, a `Piece` without `Source`, a path leaving the
parallel file's directory, an unknown child element, a `.vti` piece whose shifted origin
is not finite, and any error refused by the piece reader.

## 10. Reading legacy `.vtk`

`viskit_io::read_vtk` reads VTK's legacy `.vtk` format (versions `2.0` to `5.1`, `ASCII`
and big-endian `BINARY`) into a `DataObject` (`ImageData`, `PolyData` or
`UnstructuredGrid`) under a caller-set allocation limit (`ReadOptions`, ADR-0041).

**Header**: four lines: `# vtk DataFile Version <major>.<minor>` (versions `2.0` through
`5.1`), a free-form title line, `ASCII` or `BINARY`, and `DATASET <kind>` where `<kind>`
is `STRUCTURED_POINTS`, `POLYDATA` or `UNSTRUCTURED_GRID`.

**Geometry and topology**:

- `STRUCTURED_POINTS`: `DIMENSIONS nx ny nz`, `SPACING sx sy sz` (or `ASPECT_RATIO`) and
  `ORIGIN ox oy oz`, in any order.
- `POLYDATA`: `POINTS n <type>` (`float` or `double`), and optional `VERTICES`, `LINES`,
  `POLYGONS` and `TRIANGLE_STRIPS`.
- `UNSTRUCTURED_GRID`: `POINTS n <type>` (`float` or `double`), `CELLS` and `CELL_TYPES n`
  (linear cell types 1 to 14, ADR-0006).
- **Cell layouts**: both pre-5.1 (`<KEYWORD> n_cells size` followed by `size` 32-bit
  integers `[k, p0, ..., p_{k-1}, ...]`) and 5.1 (`<KEYWORD> n_offsets n_conn` followed by
  `OFFSETS <int_type>` and `CONNECTIVITY <int_type>`) are read into `i64` offsets and
  connectivity (ADR-0004).
- `FIELD <name> n_arrays` may appear at dataset level (read into `field_data`) or inside
  `POINT_DATA` / `CELL_DATA`.

**Attributes** (`POINT_DATA n` and `CELL_DATA n`): `SCALARS name type [numComp]` (with
`LOOKUP_TABLE default`), `VECTORS name type`, `NORMALS name type`,
`TEXTURE_COORDINATES name dim type`, `TENSORS name type` and `FIELD name n_arrays`. The
first `SCALARS`, `VECTORS`, `NORMALS`, `TEXTURE_COORDINATES` or `TENSORS` in each
association becomes the active array for that role. Element types map as: `float` -> `F32`,
`double` -> `F64`, `char`/`signed_char` -> `I8`, `unsigned_char` -> `U8`, `short` -> `I16`,
`unsigned_short` -> `U16`, `int` -> `I32`, `unsigned_int` -> `U32`,
`long`/`vtktypeint64` -> `I64`, `unsigned_long`/`vtktypeuint64` -> `U64`. In `BINARY`
mode, numeric values are big-endian.

**Refused**, each by an error naming it (CODING.md Rule 21): a missing or unsupported
header or version outside `2.0` to `5.1`; an encoding other than `ASCII` or `BINARY`; a
dataset kind other than the three; an unsupported element type (`bit`, `string`, etc.); a
custom `LOOKUP_TABLE` other than `default`; truncated or non-numeric values; a read
exceeding `ReadOptions`' limit; and what the dataset's constructor refuses (ADR-0009).
