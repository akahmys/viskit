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

`where` is `points` (the coordinates), `connectivity`, `offsets` (with their leading 0, as
VTK holds them) and `types` of an unstructured grid, `verts-connectivity`,
`verts-offsets` and the same of `lines`, `polys` and `strips` of polygonal data, `point`,
`cell` or `field`. An image's extent is six numbers joined by `,`, its origin, spacing
and direction the hexadecimal of their `Float64` bytes. A name is the hexadecimal of its
UTF-8 bytes, `-` for none and for the cell arrays, whose names VTK sets as it pleases;
`type` is the XML name of the element type; `values` is the hexadecimal of the values'
little-endian bytes, `-` for none, so that a test compares them by bits. Connectivity and offsets are given as `Int64`, whatever VTK holds them in.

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
    from vtk.util import numpy_support

    reader = vtk.vtkXMLGenericDataObjectReader()
    reader.SetFileName(path)
    reader.Update()
    data = reader.GetOutput()
    if data is None:
        raise SystemExit(f"VTK read no dataset from {path}")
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
    print("\n".join(describe(sys.argv[1])))
    return 0


if __name__ == "__main__":
    sys.exit(main())
