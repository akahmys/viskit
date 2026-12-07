#!/usr/bin/env python3
"""Golden files written by VTK, for viskit's readers (TESTING.md T13, ADR-0010).

Run with VTK's Python from the root, `out/vtk-venv/bin/python -I scripts/audit/vtk_golden.py`,
it writes into `crates/viskit-io/tests/data/` a grid (`.vtu`), polygonal data (`.vtp`) and
an image (`.vti`), each in every way the readers read (docs/formats.md §7):

    <kind>-ascii                          ascii
    <kind>-<mode>-<header>-<compressor>   mode binary, raw (appended raw) or base64
                                          (appended base64); header u32 or u64;
                                          compressor none, zlib or lz4
    <kind>-big-endian-<mode>-...          the same, big-endian, for a few of them
    grid-int32-cells, poly-int32-cells    connectivity and offsets as Int32
    pieces-<mode>-<header>-<compressor>   a grid whose field array spans two pieces
    tree-default, tree-ascii              a multiblock (`.vtm`) of every kind of dataset,
                                          each dataset in the directory of its name,
                                          by VTK's default settings and in ascii

Beside each it writes `<file>.oracle`: a line naming this script and the VTK version, then
what `vtk_oracle.py` prints of the file. Every file in the directory is written again, and
none other is touched. Before that it reads back what each file declares, and fails unless
its byte order, header, compressor, arrays' format, appended encoding and cells' type are
what its name says: VTK reads `Int32` cells as `Int64`, so the `.oracle` file cannot tell
them apart (ADR-0010).

`--check` fails unless the running VTK is the version `vtk_oracle.py` names.
"""

import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
ORACLE = ROOT / "scripts" / "audit" / "vtk_oracle.py"
DATA = ROOT / "crates" / "viskit-io" / "tests" / "data"
# VTK 9.7.2 writes a name as it is, unescaped, and cannot read back one holding `&`, `<`
# or `"`, measured on 2026-11-07; a space and a character outside ASCII it writes and reads.
AWKWARD_NAME = "a name é"


def oracle_version():
    for line in ORACLE.read_text().splitlines():
        if line.startswith("VERSION = "):
            return line.split('"')[1]
    raise SystemExit("vtk_oracle.py names no VERSION")


def numbered(vtk, cls, name, components, values):
    array = cls()
    array.SetName(name)
    array.SetNumberOfComponents(components)
    for v in values:
        array.InsertNextValue(v)
    return array


def every_element_type(vtk, n):
    """One array of each element type over n tuples, values distinct, some negative."""
    return [
        numbered(vtk, vtk.vtkFloatArray, "f32", 1, [k * -0.5 + 0.25 for k in range(n)]),
        numbered(vtk, vtk.vtkDoubleArray, "f64", 3, [k / 3.0 - 1.0 for k in range(3 * n)]),
        numbered(vtk, vtk.vtkSignedCharArray, "i8", 1, [-k for k in range(n)]),
        numbered(vtk, vtk.vtkShortArray, "i16", 1, [-300 * k for k in range(n)]),
        numbered(vtk, vtk.vtkIntArray, "i32", 1, [-2**31 + k for k in range(n)]),
        numbered(vtk, vtk.vtkLongLongArray, "i64", 1, [-2**63 + k for k in range(n)]),
        numbered(vtk, vtk.vtkUnsignedCharArray, "u8", 1, [250 - k for k in range(n)]),
        numbered(vtk, vtk.vtkUnsignedShortArray, "u16", 1, [60000 + k for k in range(n)]),
        numbered(vtk, vtk.vtkUnsignedIntArray, "u32", 1, [2**32 - 1 - k for k in range(n)]),
        numbered(vtk, vtk.vtkUnsignedLongLongArray, "u64", 1, [2**64 - 1 - k for k in range(n)]),
    ]


def with_point_data(vtk, data, n):
    arrays = every_element_type(vtk, n)
    for array in arrays:
        data.GetPointData().AddArray(array)
    data.GetPointData().SetActiveScalars("f32")
    data.GetPointData().SetActiveVectors("f64")


def field(vtk, data):
    data.GetFieldData().AddArray(numbered(vtk, vtk.vtkDoubleArray, "time", 2, [0.25, 0.5, 0.75, 1.0]))


def grid(vtk):
    """Seven Float64 points: a tetrahedron, a pentagon and a poly-line, as viskit's tests
    build `mixed`, with arrays of every element type on the points, three on the cells,
    one of them named with a space and a character outside ASCII, and field data. No value
    is infinite or subnormal: VTK 9.7.2 writes either in ascii and cannot read it back,
    measured on 2026-11-07."""
    import math

    points = vtk.vtkPoints()
    points.SetDataTypeToDouble()
    points.InsertNextPoint(0.0, 0.0, 0.0)
    points.InsertNextPoint(0.0, 0.0, 1.0)
    for k in range(5):
        angle = k * 2 * math.pi / 5
        points.InsertNextPoint(math.cos(angle), math.sin(angle), 0.0)
    out = vtk.vtkUnstructuredGrid()
    out.SetPoints(points)
    for cell_type, ids in ((vtk.VTK_TETRA, [0, 1, 2, 3]), (vtk.VTK_POLYGON, [2, 3, 4, 5, 6]),
                           (vtk.VTK_POLY_LINE, [6, 0, 1])):
        out.InsertNextCell(cell_type, len(ids), ids)
    with_point_data(vtk, out, 7)
    cells = out.GetCellData()
    cells.AddArray(numbered(vtk, vtk.vtkIntArray, "id", 1, [7, 8, 9]))
    cells.AddArray(numbered(vtk, vtk.vtkFloatArray, AWKWARD_NAME, 3,
                            [1.0, -1.0, 3.4028234663852886e38, 1.1754943508222875e-38, 0.0, -0.0,
                             3.0e38, -2.5, 0.5]))
    cells.AddArray(numbered(vtk, vtk.vtkFloatArray, "normals", 3, [0, 0, 1] * 3))
    cells.SetActiveNormals("normals")
    field(vtk, out)
    return out


def pieces(vtk):
    """A tetrahedron of Float32 points, with a field array of 33000 bytes, so that a
    compressed block of two pieces, the last short, is read."""
    points = vtk.vtkPoints()
    points.SetDataTypeToFloat()
    for p in ((0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 1)):
        points.InsertNextPoint(*p)
    out = vtk.vtkUnstructuredGrid()
    out.SetPoints(points)
    out.InsertNextCell(vtk.VTK_TETRA, 4, [0, 1, 2, 3])
    out.GetFieldData().AddArray(
        numbered(vtk, vtk.vtkUnsignedCharArray, "bytes", 1, [k * 7 % 251 for k in range(33000)]))
    return out


def poly(vtk):
    """Nine Float32 points of a 3 × 3 grid: a vertex, a poly-line, two quadrilaterals and a
    triangle strip, so that each kind of cell counts differently, with arrays of every
    element type on the points and a scalar on the cells."""
    points = vtk.vtkPoints()
    points.SetDataTypeToFloat()
    for k in range(9):
        points.InsertNextPoint(k % 3, k // 3, 0.0)
    out = vtk.vtkPolyData()
    out.SetPoints(points)

    def cells(*lists):
        array = vtk.vtkCellArray()
        for ids in lists:
            array.InsertNextCell(len(ids), ids)
        return array

    out.SetVerts(cells([4]))
    out.SetLines(cells([0, 1, 2]))
    out.SetPolys(cells([0, 1, 4, 3], [3, 4, 7, 6]))
    out.SetStrips(cells([1, 2, 4, 5, 7, 8]))
    with_point_data(vtk, out, 9)
    out.GetCellData().AddArray(numbered(vtk, vtk.vtkShortArray, "kind", 1, [1, 4, 7, 7, 6]))
    out.GetCellData().SetActiveScalars("kind")
    field(vtk, out)
    return out


def image(vtk):
    """A 4 × 3 × 2 image of origin and spacing hard to write back exactly, arrays of every
    element type on the points, a scalar on the cells, and field data."""
    out = vtk.vtkImageData()
    out.SetDimensions(4, 3, 2)
    out.SetOrigin(0.1, -0.0, 1e-30)
    out.SetSpacing(1.0 / 3.0, 2.5e10, 7e-9)
    with_point_data(vtk, out, 24)
    out.GetCellData().AddArray(numbered(vtk, vtk.vtkUnsignedIntArray, "cell", 1, range(6)))
    out.GetCellData().SetActiveScalars("cell")
    field(vtk, out)
    return out


def int32_cells(data):
    """`data` with its cells held in 32-bit storage."""
    arrays = [data.GetCells()] if data.IsA("vtkUnstructuredGrid") else [
        data.GetVerts(), data.GetLines(), data.GetPolys(), data.GetStrips()]
    for cells in arrays:
        if not cells.ConvertTo32BitStorage():
            raise SystemExit("VTK kept the cells in 64-bit storage")
    return data


MODES = ("binary", "raw", "base64")
HEADERS = ("u32", "u64")
COMPRESSORS = ("none", "zlib", "lz4")


def tree(vtk):
    """A multiblock: an image, a block of polygonal data, an empty block, a grid and a
    deeper block holding an image, and a block given no name; no block holds nothing,
    which VTK writes as a `DataSet` without a file."""
    def blocks(*children):
        out = vtk.vtkMultiBlockDataSet()
        out.SetNumberOfBlocks(len(children))
        for k, (label, child) in enumerate(children):
            out.SetBlock(k, child)
            if label is not None:
                out.GetMetaData(k).Set(vtk.vtkCompositeDataSet.NAME(), label)
        return out

    deeper = blocks(("image", image(vtk)))
    inner = blocks(("poly é", poly(vtk)), ("hollow", blocks()), ("grid", grid(vtk)), ("deeper", deeper))
    return blocks(("an image", image(vtk)), ("inner", inner), (None, poly(vtk)))


def configure(writer, mode, header, compressor):
    if mode is None:
        return
    if mode == "ascii":
        writer.SetDataModeToAscii()
        return
    if mode == "binary":
        writer.SetDataModeToBinary()
    else:
        writer.SetDataModeToAppended()
        writer.SetEncodeAppendedData(mode == "base64")
    getattr(writer, "SetHeaderTypeTo" + header.replace("u", "UInt"))()
    {"none": writer.SetCompressorTypeToNone, "zlib": writer.SetCompressorTypeToZLib,
     "lz4": writer.SetCompressorTypeToLZ4}[compressor]()


def legacy_clean(data):
    """Adjusts array names and extreme float32 values that VTK 9.7.2's legacy ASCII
    writer emits rounded past what its own legacy reader accepts (measured 2026-12-07)."""
    for group in (data.GetPointData(), data.GetCellData(), data.GetFieldData()):
        for i in range(group.GetNumberOfArrays()):
            arr = group.GetAbstractArray(i)
            if arr is None:
                continue
            if arr.GetName() == AWKWARD_NAME:
                arr.SetName("legacy_vec")
                for k in range(arr.GetNumberOfValues()):
                    v = arr.GetValue(k)
                    if abs(v) > 1e30 or (0.0 < abs(v) < 1e-30):
                        arr.SetValue(k, 1.25 if v > 0 else -1.25)
    return data


def files(vtk):
    """Each golden file: its name, its writer's class, its dataset and its settings."""
    kinds = (("grid", "vtu", vtk.vtkXMLUnstructuredGridWriter, grid(vtk)),
             ("poly", "vtp", vtk.vtkXMLPolyDataWriter, poly(vtk)),
             ("image", "vti", vtk.vtkXMLImageDataWriter, image(vtk)))
    for kind, ext, writer, data in kinds:
        yield f"{kind}-ascii.{ext}", writer, data, ("ascii", None, None), {}
        for mode in MODES:
            for header in HEADERS:
                for compressor in COMPRESSORS:
                    yield f"{kind}-{mode}-{header}-{compressor}.{ext}", writer, data, (mode, header, compressor), {}
        for mode, header, compressor in (("raw", "u64", "none"), ("binary", "u32", "zlib"), ("base64", "u64", "lz4")):
            yield (f"{kind}-big-endian-{mode}-{header}-{compressor}.{ext}", writer, data,
                   (mode, header, compressor), {"big_endian": True})
    # The writer's `SetIdTypeToInt32` leaves the cells' arrays `Int64`; cells held in 32-bit
    # storage are written `Int32`, measured with VTK 9.7.2 on 2026-11-07.
    yield ("grid-int32-cells.vtu", vtk.vtkXMLUnstructuredGridWriter, int32_cells(grid(vtk)), ("raw", "u64", "none"),
           {"int32": True})
    yield ("poly-int32-cells.vtp", vtk.vtkXMLPolyDataWriter, int32_cells(poly(vtk)), ("raw", "u64", "none"),
           {"int32": True})
    for mode, header, compressor in (("binary", "u32", "zlib"), ("raw", "u64", "lz4"), ("base64", "u64", "zlib"),
                                     ("binary", "u64", "lz4")):
        yield (f"pieces-{mode}-{header}-{compressor}.vtu", vtk.vtkXMLUnstructuredGridWriter, pieces(vtk),
               (mode, header, compressor), {})
    yield "tree-default.vtm", vtk.vtkXMLMultiBlockDataWriter, tree(vtk), (None, None, None), {}
    yield "tree-ascii.vtm", vtk.vtkXMLMultiBlockDataWriter, tree(vtk), ("ascii", None, None), {}
    yield "parallel-grid.pvtu", vtk.vtkXMLPUnstructuredGridWriter, grid(vtk), (None, None, None), {"pieces": 2}
    yield "parallel-poly.pvtp", vtk.vtkXMLPPolyDataWriter, poly(vtk), (None, None, None), {"pieces": 2}
    yield "parallel-image.pvti", vtk.vtkXMLPImageDataWriter, image(vtk), (None, None, None), {"pieces": 2}
    # Legacy .vtk golden files (v4.2 pre-5.1 cells and v5.1 offsets/connectivity, ASCII and binary; ADR-0041).
    legacy_grid = legacy_clean(grid(vtk))
    legacy_poly = legacy_clean(poly(vtk))
    legacy_image = legacy_clean(image(vtk))
    yield "legacy-grid-v42-ascii.vtk", vtk.vtkUnstructuredGridWriter, legacy_grid, (None, None, None), {"legacy": (42, 1)}
    yield "legacy-grid-v51-ascii.vtk", vtk.vtkUnstructuredGridWriter, legacy_grid, (None, None, None), {"legacy": (51, 1)}
    yield "legacy-grid-v42-binary.vtk", vtk.vtkUnstructuredGridWriter, legacy_grid, (None, None, None), {"legacy": (42, 2)}
    yield "legacy-grid-v51-binary.vtk", vtk.vtkUnstructuredGridWriter, legacy_grid, (None, None, None), {"legacy": (51, 2)}
    yield "legacy-poly-v51-ascii.vtk", vtk.vtkPolyDataWriter, legacy_poly, (None, None, None), {"legacy": (51, 1)}
    yield "legacy-poly-v42-binary.vtk", vtk.vtkPolyDataWriter, legacy_poly, (None, None, None), {"legacy": (42, 2)}
    yield "legacy-image-v51-ascii.vtk", vtk.vtkStructuredPointsWriter, legacy_image, (None, None, None), {"legacy": (51, 1)}
    yield "legacy-image-v51-binary.vtk", vtk.vtkStructuredPointsWriter, legacy_image, (None, None, None), {"legacy": (51, 2)}


COMPRESSOR_CLASSES = {"zlib": "vtkZLibDataCompressor", "lz4": "vtkLZ4DataCompressor"}
FORMATS = {"ascii": "ascii", "binary": "binary", "raw": "appended", "base64": "appended"}


def declared(path, mode, header, compressor, extra):
    """What is wrong with what `path` declares, against the settings its name gives: the
    XML up to the appended data's start, read as text. A `.vtm` is held to it through each
    dataset in the directory of its name; one written by VTK's default settings, to
    nothing."""
    if mode is None:
        return []
    if path.suffix == ".vtm":
        datasets = sorted((path.parent / path.stem).iterdir())
        if not datasets:
            return [f"{path.name}: no dataset in {path.stem}/"]
        return [w for d in datasets for w in declared(d, mode, header, compressor, extra)]
    data = path.read_bytes()
    start = data.find(b"<AppendedData")
    text = (data if start < 0 else data[: data.find(b">", start) + 1]).decode("latin-1")
    root = re.search(r"<VTKFile[^>]*>", text)
    if root is None:
        return [f"{path.name}: no VTKFile element"]
    def attribute(element, name):
        found = re.search(rf'\b{name}="([^"]*)"', element)
        return found and found.group(1)
    wrong = []
    def expect(what, got, want):
        if got != want:
            wrong.append(f"{path.name}: {what} {got!r}, its name says {want!r}")
    formats = sorted(set(re.findall(r'<DataArray[^>]*\bformat="([^"]*)"', text)))
    expect("arrays' formats", formats, [FORMATS[mode]])
    encoding = re.search(r"<AppendedData[^>]*>", text)
    expect("appended encoding", encoding and attribute(encoding.group(0), "encoding"),
           mode if mode in ("raw", "base64") else None)
    order = "BigEndian" if extra.get("big_endian") else "LittleEndian"
    expect("byte order", attribute(root.group(0), "byte_order"), order)
    if mode != "ascii":
        expect("header", attribute(root.group(0), "header_type"), header.replace("u", "UInt"))
        expect("compressor", attribute(root.group(0), "compressor"), COMPRESSOR_CLASSES.get(compressor))
    cells = re.findall(r'<DataArray[^>]*\btype="([^"]*)"[^>]*\bName="(?:connectivity|offsets)"', text)
    want = "Int32" if extra.get("int32") else "Int64"
    expect("cells' types", sorted(set(cells)), [want] if cells else [])
    return wrong


def main():
    import vtk

    version = oracle_version()
    running = vtk.vtkVersion.GetVTKVersion()
    if running != version:
        print(f"VTK {running} runs, vtk_oracle.py names {version}")
        return 1
    if sys.argv[1:] == ["--check"]:
        return 0
    if sys.argv[1:]:
        print(__doc__)
        return 2
    DATA.mkdir(parents=True, exist_ok=True)
    caught = vtk.vtkStringOutputWindow()
    vtk.vtkOutputWindow.SetInstance(caught)
    for name, writer_class, data, settings, extra in files(vtk):
        path = DATA / name
        writer = writer_class()
        writer.SetInputData(data)
        writer.SetFileName(str(path))
        configure(writer, *settings)
        if extra.get("big_endian"):
            writer.SetByteOrderToBigEndian()
        if n_pieces := extra.get("pieces"):
            writer.SetNumberOfPieces(n_pieces)
            writer.SetStartPiece(0)
            writer.SetEndPiece(n_pieces - 1)
        if legacy := extra.get("legacy"):
            ver, ftype = legacy
            writer.SetFileVersion(ver)
            writer.SetFileType(ftype)
        if not writer.Write() or caught.GetOutput():
            print(f"VTK failed to write {name}: {caught.GetOutput()}", file=sys.stderr)
            return 1
        wrong = declared(path, *settings, extra)
        if wrong:
            print("\n".join(["a golden file is not what its name says:", *wrong]), file=sys.stderr)
            return 1
        read = subprocess.run([sys.executable, "-I", str(ORACLE), str(path)], capture_output=True, text=True)
        if read.returncode != 0:
            print(f"vtk_oracle.py failed on {name}:\n{read.stdout}{read.stderr}", file=sys.stderr)
            return 1
        header = f"# written by scripts/audit/vtk_golden.py with VTK {running}\n"
        (DATA / (name + ".oracle")).write_text(header + read.stdout)
        if n_pieces := extra.get("pieces"):
            piece_ext = path.suffix.replace(".p", ".")
            for i in range(n_pieces):
                piece = DATA / f"{path.stem}_{i}{piece_ext}"
                pread = subprocess.run([sys.executable, "-I", str(ORACLE), str(piece)], capture_output=True, text=True)
                if pread.returncode != 0:
                    print(f"vtk_oracle.py failed on {piece.name}:\n{pread.stdout}{pread.stderr}", file=sys.stderr)
                    return 1
                (DATA / (piece.name + ".oracle")).write_text(header + pread.stdout)
    return 0


if __name__ == "__main__":
    sys.exit(main())
