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
writes back with the same values, by bits (TESTING.md T13, ADR-0010).

**The file.** One `VTKFile` element, with `type` the dataset's kind, `version="1.0"`,
`byte_order="LittleEndian"` and `header_type="UInt64"`, and no `compressor`. VTK 9.7.2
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
`</AppendedData>`, a line feed, `</VTKFile>` and a line feed. A block is the number of its
data's bytes, as a little-endian `UInt64`, then the values, little-endian. An array's
`offset` is the position of its block's first byte, counted in bytes from the byte after
`_`. An empty array's block is its header alone, of 0.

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
