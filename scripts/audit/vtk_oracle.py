#!/usr/bin/env python3
"""VTK as the oracle for its formats (TESTING.md T13, ADR-0010).

Run with VTK's Python, `out/vtk-venv/bin/python -I scripts/audit/vtk_oracle.py FILE`, it
reads FILE with VTK and prints what VTK read, one line each, fields separated by a space:

    kind <VTK class of the dataset>
    points <number of points>
    cells <number of cells>
    image <extent> <origin> <spacing> <direction>
    array <where> <name> <type> <components> <tuples> <values>
    active <where> <attribute> <name>
    block <place> <name> <kind>
    degenerate <cell> <type> <size>

`where` is `points` (the coordinates), `connectivity`, `offsets` (with their leading 0, as
VTK holds them) and `types` of an unstructured grid, `verts-connectivity`,
`verts-offsets` and the same of `lines`, `polys` and `strips` of polygonal data, `point`,
`cell` or `field`. An image's extent is six numbers joined by `,`, its origin, spacing
and direction the hexadecimal of their `Float64` bytes. A name is the hexadecimal of its
UTF-8 bytes, `-` for none and for the cell arrays, whose names VTK sets as it pleases;
`type` is the XML name of the element type; `values` is the hexadecimal of the values'
little-endian bytes, `-` for none, so that a test compares them by bits. Connectivity and offsets are given as `Int64`, whatever VTK holds them in.

A multiblock prints `kind vtkMultiBlockDataSet`, then each block in a walk of its tree,
each block's children in order before the next block: `block`, its place (its index
among its siblings after its parents', joined by `/`), its name as a name above, and
`multiblock` or the class of its dataset, then, for a dataset, the lines it prints alone.

A `degenerate` line names each cell of one, two or three dimensions whose length, area or
volume, as VTK's `vtkCellSizeFilter` measures it, is not positive: a cell collapsed, or a
tetrahedron, hexahedron, wedge or pyramid turned inside out, whose volume it gives
negative. A valid dataset prints none, so a test's expected lines hold none. A voxel or a
pixel is sized by its bounds, so one whose points are out of order is not caught
(ADR-0010).

Any error or warning VTK gives while reading or describing FILE fails the run, its text
on standard error: VTK hands back an empty dataset for a file it cannot parse, and drops
what it will not take with a warning alone (ADR-0010).

`--check` prints the VTK version and fails unless it is VERSION.
"""

import sys

VERSION = "9.7.2"

# numpy's names of the element types, to VTK's XML names.
XML_TYPES = {
    "float32": "Float32", "float64": "Float64",
    "int8": "Int8", "int16": "Int16", "int32": "Int32", "int64": "Int64",
    "uint8": "UInt8", "uint16": "UInt16", "uint32": "UInt32", "uint64": "UInt64",
}
ATTRIBUTES = ("Scalars", "Vectors", "Normals", "TCoords", "Tensors")


def name(text):
    return text.encode("utf-8").hex() if text is not None else "-"


def array_line(where, array, numpy_support, cast=None, named=True):
    values = numpy_support.vtk_to_numpy(array)
    if cast:
        values = values.astype(cast)
    xml = XML_TYPES[values.dtype.name]
    raw = values.astype(values.dtype.newbyteorder("<")).tobytes()
    return " ".join([
        "array", where, name(array.GetName()) if named else "-", xml, str(array.GetNumberOfComponents()),
        str(array.GetNumberOfTuples()), raw.hex() or "-",
    ])


def attribute_lines(where, data, numpy_support, active=True):
    lines = [array_line(where, data.GetAbstractArray(i), numpy_support)
             for i in range(data.GetNumberOfArrays())]
    if active:
        for attribute in ATTRIBUTES:
            array = getattr(data, "Get" + attribute)()
            if array is not None:
                lines.append(f"active {where} {attribute} {name(array.GetName())}")
    return lines


def describe(path):
    import vtk

    if path.endswith(".vtk"):
        reader = vtk.vtkGenericDataObjectReader()
        reader.ReadAllScalarsOn()
        reader.ReadAllVectorsOn()
        reader.ReadAllNormalsOn()
        reader.ReadAllTCoordsOn()
        reader.ReadAllTensorsOn()
        reader.ReadAllFieldsOn()
    else:
        reader = vtk.vtkXMLGenericDataObjectReader()
    reader.SetFileName(path)
    reader.Update()
    data = reader.GetOutput()
    if data is None:
        raise SystemExit(f"VTK read no dataset from {path}")
    if not data.IsA("vtkMultiBlockDataSet"):
        return describe_dataset(data)
    lines = ["kind vtkMultiBlockDataSet"]
    # A walk with a stack, children pushed in reverse so that it meets them in order.
    stack = list(reversed(children(data, "")))
    while stack:
        child, place, label = stack.pop()
        if child is None:
            lines.append(f"block {place} {name(label)} none")
        elif child.IsA("vtkMultiBlockDataSet"):
            lines.append(f"block {place} {name(label)} multiblock")
            stack += reversed(children(child, place))
        else:
            lines.append(f"block {place} {name(label)} {child.GetClassName()}")
            lines += describe_dataset(child)
    return lines


def children(block, at):
    """Each child of a multiblock with its place and name, in order."""
    import vtk

    out = []
    for i in range(block.GetNumberOfBlocks()):
        label = block.GetMetaData(i).Get(vtk.vtkCompositeDataSet.NAME()) if block.HasMetaData(i) else None
        out.append((block.GetBlock(i), f"{at}/{i}" if at else str(i), label))
    return out


def describe_dataset(data):
    from vtk.util import numpy_support

    lines = [f"kind {data.GetClassName()}",
             f"points {data.GetNumberOfPoints()}", f"cells {data.GetNumberOfCells()}"]
    if data.IsA("vtkPointSet") and data.GetPoints() is not None:
        lines.append(array_line("points", data.GetPoints().GetData(), numpy_support))
    if data.IsA("vtkImageData"):
        floats = lambda values: numpy_support.numpy.array(values, dtype="<f8").tobytes().hex()
        direction = [data.GetDirectionMatrix().GetElement(i, j) for i in range(3) for j in range(3)]
        lines.append("image " + " ".join([
            ",".join(str(n) for n in data.GetExtent()),
            floats(data.GetOrigin()), floats(data.GetSpacing()), floats(direction),
        ]))
    if data.IsA("vtkPolyData"):
        for kind in ("verts", "lines", "polys", "strips"):
            cells = getattr(data, "Get" + kind.capitalize())()
            lines.append(array_line(kind + "-connectivity", cells.GetConnectivityArray(), numpy_support, "int64", False))
            lines.append(array_line(kind + "-offsets", cells.GetOffsetsArray(), numpy_support, "int64", False))
    if data.IsA("vtkUnstructuredGrid"):
        cells = data.GetCells()
        # VTK names these arrays or not as it read them; their names are not data.
        lines.append(array_line("connectivity", cells.GetConnectivityArray(), numpy_support, "int64", False))
        lines.append(array_line("offsets", cells.GetOffsetsArray(), numpy_support, "int64", False))
        lines.append(array_line("types", data.GetCellTypes(), numpy_support, named=False))
    lines += attribute_lines("point", data.GetPointData(), numpy_support)
    lines += attribute_lines("cell", data.GetCellData(), numpy_support)
    lines += attribute_lines("field", data.GetFieldData(), numpy_support, active=False)
    lines += degenerate_lines(data)
    return lines


def degenerate_lines(data):
    """A line for each cell of one to three dimensions whose size is not positive."""
    import vtk

    if data.GetNumberOfCells() == 0:
        return []
    sizes = vtk.vtkCellSizeFilter()
    sizes.SetInputData(data)
    sizes.Update()
    measured = sizes.GetOutput().GetCellData()
    by_dimension = {1: "Length", 2: "Area", 3: "Volume"}
    lines = []
    for i in range(data.GetNumberOfCells()):
        dimension = data.GetCell(i).GetCellDimension()
        if dimension in by_dimension:
            size = measured.GetArray(by_dimension[dimension]).GetValue(i)
            if not size > 0:
                lines.append(f"degenerate {i} {data.GetCellType(i)} {size!r}")
    return lines


def main():
    import vtk

    running = vtk.vtkVersion.GetVTKVersion()
    if running != VERSION:
        print(f"VTK {running} runs, vtk_oracle.py names {VERSION}")
        return 1
    if sys.argv[1:] == ["--check"]:
        print(f"VTK {running}")
        return 0
    if len(sys.argv) != 2:
        print(__doc__)
        return 2
    # VTK's errors and warnings, caught rather than printed, so that one fails the run.
    caught = vtk.vtkStringOutputWindow()
    vtk.vtkOutputWindow.SetInstance(caught)
    lines = describe(sys.argv[1])
    if caught.GetOutput():
        print(caught.GetOutput(), file=sys.stderr)
        return 1
    print("\n".join(lines))
    return 0


if __name__ == "__main__":
    sys.exit(main())
