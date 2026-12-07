"""Python binding tests for viskit, including VTK 9.7.2 XML round-trip oracle checks."""

from pathlib import Path
import math
import numpy as np
import pytest
import vtk
from vtk.util.numpy_support import vtk_to_numpy, numpy_to_vtk

import viskit


DATA_DIR = Path(__file__).resolve().parents[2] / "crates" / "viskit-io" / "tests" / "data"


# ---------------------------------------------------------------------------
# Core datasets & NumPy dtype interop
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    "dtype",
    [
        np.float32,
        np.float64,
        np.int8,
        np.int16,
        np.int32,
        np.int64,
        np.uint8,
        np.uint16,
        np.uint32,
        np.uint64,
    ],
)
def test_all_ten_numpy_dtypes_roundtrip(dtype):
    img = viskit.ImageData([2, 3, 2], origin=[1.0, 2.0, 3.0], spacing=[0.5, 1.0, 2.0])
    assert img.dims == [2, 3, 2]
    assert img.n_points == 12
    assert img.n_cells == 2

    vals = np.arange(12, dtype=dtype)
    img = img.with_point_array("vals", vals, active="scalars")
    out = img.point_data()["vals"]
    assert out.dtype == dtype
    assert out.shape == (12,)
    np.testing.assert_array_equal(out, vals)


def test_multicomponent_and_field_arrays():
    img = viskit.ImageData([2, 2, 2])
    vecs = np.arange(24, dtype=np.float64).reshape(8, 3)
    cell_scalars = np.array([42.5], dtype=np.float32)
    meta = np.array([10, 20, 30], dtype=np.int32)

    img = (
        img.with_point_array("vel", vecs, active="vectors")
        .with_cell_array("density", cell_scalars, active="scalars")
        .with_field_array("step", meta)
    )
    np.testing.assert_array_equal(img.point_data()["vel"], vecs)
    np.testing.assert_array_equal(img.cell_data()["density"], cell_scalars)
    np.testing.assert_array_equal(img.field_data()["step"], meta)


def test_polydata_and_unstructured_grid_and_multiblock():
    pts = np.array([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], dtype=np.float32)
    off = np.array([0, 3], dtype=np.int64)
    conn = np.array([0, 1, 2], dtype=np.int64)
    poly = viskit.PolyData(pts, polys=(off, conn))
    assert poly.n_points == 3
    assert poly.n_cells == 1
    assert poly.points.dtype == np.float32
    np.testing.assert_array_equal(poly.points, pts)
    np.testing.assert_array_equal(poly.polys[0], off)
    np.testing.assert_array_equal(poly.polys[1], conn)

    ug_pts = np.array(
        [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        dtype=np.float64,
    )
    ug_off = np.array([0, 4], dtype=np.int64)
    ug_conn = np.array([0, 1, 2, 3], dtype=np.int64)
    ug_types = np.array([viskit.CellType.TETRA], dtype=np.uint8)
    ug = viskit.UnstructuredGrid(ug_pts, ug_off, ug_conn, ug_types)
    assert ug.n_points == 4
    assert ug.n_cells == 1
    np.testing.assert_array_equal(ug.cell_types, ug_types)

    mb = viskit.MultiBlock([("tri", poly)]).with_block("tet", ug)
    assert len(mb) == 2
    assert mb.names() == ["tri", "tet"]
    assert isinstance(mb[0], viskit.PolyData)
    assert isinstance(mb[1], viskit.UnstructuredGrid)


def test_validation_errors():
    img = viskit.ImageData([2, 2, 2])
    with pytest.raises(ValueError):
        img.with_point_array("bad_dtype", np.zeros(8, dtype=np.complex128))
    with pytest.raises(ValueError):
        img.with_point_array("wrong_len", np.zeros(5, dtype=np.float64))


# ---------------------------------------------------------------------------
# VTK 9.7.2 XML / Parallel / Legacy Oracle round-trips (TESTING.md T13)
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("compression", ["none", "zlib", "lz4"])
def test_vti_roundtrip_against_vtk(tmp_path, compression):
    img = viskit.ImageData([3, 4, 2], origin=[-1.0, 0.5, 2.0], spacing=[0.25, 0.5, 1.0])
    pt_vals = np.linspace(0.0, 23.0, 24, dtype=np.float64)
    cell_vals = np.arange(6, dtype=np.int32)
    img = img.with_point_array("temp", pt_vals, active="scalars").with_cell_array(
        "mat", cell_vals, active="scalars"
    )

    path = tmp_path / f"grid_{compression}.vti"
    viskit.write_vti(path, img, compression=compression)

    # Read back with VTK 9.7.2 Python
    reader = vtk.vtkXMLImageDataReader()
    reader.SetFileName(str(path))
    reader.Update()
    vtk_img = reader.GetOutput()
    assert list(vtk_img.GetDimensions()) == [3, 4, 2]
    assert list(vtk_img.GetOrigin()) == [-1.0, 0.5, 2.0]
    assert list(vtk_img.GetSpacing()) == [0.25, 0.5, 1.0]
    np.testing.assert_array_equal(
        vtk_to_numpy(vtk_img.GetPointData().GetArray("temp")), pt_vals
    )
    np.testing.assert_array_equal(
        vtk_to_numpy(vtk_img.GetCellData().GetArray("mat")), cell_vals
    )

    # Read back with viskit
    back = viskit.read_vti(path)
    assert back.dims == [3, 4, 2]
    np.testing.assert_array_equal(back.point_data()["temp"], pt_vals)
    np.testing.assert_array_equal(back.cell_data()["mat"], cell_vals)


@pytest.mark.parametrize("compression", ["none", "zlib", "lz4"])
def test_vtp_and_vtu_and_vtm_against_vtk(tmp_path, compression):
    pts = np.array(
        [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.5, 1.0, 0.0], [0.5, 0.5, 1.0]],
        dtype=np.float64,
    )
    poly = viskit.PolyData(
        pts[:3],
        polys=(np.array([0, 3], dtype=np.int64), np.array([0, 1, 2], dtype=np.int64)),
    ).with_point_array("u", np.array([1.0, 2.0, 3.0], dtype=np.float32), active="scalars")

    vtp_path = tmp_path / f"surf_{compression}.vtp"
    viskit.write_vtp(vtp_path, poly, compression=compression)
    r_vtp = vtk.vtkXMLPolyDataReader()
    r_vtp.SetFileName(str(vtp_path))
    r_vtp.Update()
    assert r_vtp.GetOutput().GetNumberOfPoints() == 3
    assert r_vtp.GetOutput().GetNumberOfPolys() == 1
    np.testing.assert_array_equal(
        vtk_to_numpy(r_vtp.GetOutput().GetPointData().GetArray("u")),
        np.array([1.0, 2.0, 3.0], dtype=np.float32),
    )

    ug = viskit.UnstructuredGrid(
        pts,
        np.array([0, 4], dtype=np.int64),
        np.array([0, 1, 2, 3], dtype=np.int64),
        np.array([viskit.CellType.TETRA], dtype=np.uint8),
    ).with_cell_array("p", np.array([9.5], dtype=np.float64), active="scalars")

    vtu_path = tmp_path / f"mesh_{compression}.vtu"
    viskit.write_vtu(vtu_path, ug, compression=compression)
    r_vtu = vtk.vtkXMLUnstructuredGridReader()
    r_vtu.SetFileName(str(vtu_path))
    r_vtu.Update()
    assert r_vtu.GetOutput().GetNumberOfPoints() == 4
    assert r_vtu.GetOutput().GetNumberOfCells() == 1
    np.testing.assert_array_equal(
        vtk_to_numpy(r_vtu.GetOutput().GetCellData().GetArray("p")),
        np.array([9.5], dtype=np.float64),
    )

    mb = viskit.MultiBlock([("surface", poly), ("volume", ug)])
    vtm_path = tmp_path / f"blocks_{compression}.vtm"
    viskit.write_vtm(vtm_path, mb, compression=compression)
    r_vtm = vtk.vtkXMLMultiBlockDataReader()
    r_vtm.SetFileName(str(vtm_path))
    r_vtm.Update()
    assert r_vtm.GetOutput().GetNumberOfBlocks() == 2

    mb_back = viskit.read_vtm(vtm_path)
    assert mb_back.names() == ["surface", "volume"]
    assert mb_back[0].n_points == 3
    assert mb_back[1].n_cells == 1


def test_vtk_written_vti_read_by_viskit(tmp_path):
    vtk_img = vtk.vtkImageData()
    vtk_img.SetDimensions(3, 2, 2)
    vtk_img.SetOrigin(0.0, 1.0, 2.0)
    vtk_img.SetSpacing(1.0, 2.0, 3.0)
    arr = np.arange(12, dtype=np.float32) * 0.5
    vtk_arr = numpy_to_vtk(arr, deep=True)
    vtk_arr.SetName("phi")
    vtk_img.GetPointData().SetScalars(vtk_arr)

    path = tmp_path / "from_vtk.vti"
    writer = vtk.vtkXMLImageDataWriter()
    writer.SetFileName(str(path))
    writer.SetInputData(vtk_img)
    writer.Write()

    got = viskit.read_vti(path)
    assert got.dims == [3, 2, 2]
    assert got.origin == [0.0, 1.0, 2.0]
    assert got.spacing == [1.0, 2.0, 3.0]
    np.testing.assert_array_equal(got.point_data()["phi"], arr)


def test_read_parallel_and_legacy_golden_files_and_limit():
    pvtu = viskit.read_pvtu(DATA_DIR / "parallel-grid.pvtu")
    assert len(pvtu) == 2
    pvtp = viskit.read_pvtp(DATA_DIR / "parallel-poly.pvtp")
    assert len(pvtp) == 2
    pvti = viskit.read_pvti(DATA_DIR / "parallel-image.pvti")
    assert len(pvti) == 2

    legacy_ug = viskit.read_vtk(DATA_DIR / "legacy-grid-v51-binary.vtk")
    assert isinstance(legacy_ug, viskit.UnstructuredGrid)
    assert legacy_ug.n_cells > 0

    legacy_img = viskit.read_vtk(DATA_DIR / "legacy-image-v51-ascii.vtk")
    assert isinstance(legacy_img, viskit.ImageData)
    assert legacy_img.n_cells > 0

    legacy_poly = viskit.read_vtk(DATA_DIR / "legacy-poly-v42-binary.vtk")
    assert isinstance(legacy_poly, viskit.PolyData)
    assert legacy_poly.n_cells > 0

    with pytest.raises(OSError):
        viskit.read_vtk(DATA_DIR / "legacy-grid-v51-binary.vtk", limit=16)


# ---------------------------------------------------------------------------
# Filters & Pipeline
# ---------------------------------------------------------------------------


def _sphere_image(n=9):
    img = viskit.ImageData([n, n, n], origin=[-1.0, -1.0, -1.0], spacing=[2.0 / (n - 1)] * 3)
    xs = np.linspace(-1.0, 1.0, n)
    # VTK point order is x fastest, then y, then z
    zz, yy, xx = np.meshgrid(xs, xs, xs, indexing="ij")
    sdf = np.sqrt(xx**2 + yy**2 + zz**2) - 0.65
    return img.with_point_array("sdf", sdf.ravel().astype(np.float64), active="scalars")


def test_filters_and_pipeline_caching():
    img = _sphere_image(9)

    # Contour
    iso = viskit.Contour(0.0).execute(img)
    assert isinstance(iso, viskit.PolyData)
    assert iso.n_cells > 20

    # Threshold
    inside = viskit.Threshold.below(0.0, point_mode="any").execute(img)
    assert isinstance(inside, viskit.UnstructuredGrid)
    assert 0 < inside.n_cells < img.n_cells

    # Slice
    plane = viskit.Plane([0.0, 0.0, 0.0], [0.0, 0.0, 1.0])
    sl = viskit.Slice(plane).execute(img)
    assert isinstance(sl, viskit.PolyData)
    assert sl.n_cells > 0

    # Clip
    clipped = viskit.Clip.plane(plane).execute(img)
    assert isinstance(clipped, viskit.UnstructuredGrid)
    assert clipped.n_cells > 0

    # Glyph
    tri = viskit.PolyData(
        np.array([[0.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.0, 0.1, 0.0]], dtype=np.float64),
        polys=(np.array([0, 3], dtype=np.int64), np.array([0, 1, 2], dtype=np.int64)),
    )
    glyphed = viskit.Glyph(tri, scale_factor=0.5).execute(sl)
    assert glyphed.n_cells == sl.n_points

    # Pipeline caching & invalidation
    pipe = viskit.Pipeline()
    src = pipe.add_source(img)
    c_node = pipe.add_filter(src, viskit.Contour(0.0))
    s_node = pipe.add_filter(src, viskit.Slice(plane))
    mb_node = pipe.add_multiblock([("iso", c_node), ("slice", s_node)])

    out1 = pipe.update(mb_node)
    assert isinstance(out1, viskit.MultiBlock)
    assert out1.names() == ["iso", "slice"]
    assert pipe.executions(c_node) == 1
    assert pipe.executions(s_node) == 1

    # Second update is served from cache
    _ = pipe.update(mb_node)
    assert pipe.executions(c_node) == 1
    assert pipe.executions(s_node) == 1

    # Updating source invalidates downstream nodes
    pipe.set_source(src, _sphere_image(7))
    _ = pipe.update(mb_node)
    assert pipe.executions(c_node) == 2
    assert pipe.executions(s_node) == 2


# ---------------------------------------------------------------------------
# Headless WebGPU rendering -> NumPy RGBA8 array
# ---------------------------------------------------------------------------


def test_headless_render_to_numpy():
    pts = np.array(
        [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]], dtype=np.float64
    )
    poly = viskit.PolyData(
        pts,
        polys=(np.array([0, 3], dtype=np.int64), np.array([0, 1, 2], dtype=np.int64)),
    ).with_point_array("s", np.array([0.0, 0.5, 1.0], dtype=np.float64), active="scalars")

    cmap = viskit.ColourMap.viridis([0.0, 1.0])
    actor = viskit.Actor.scalars(poly, cmap).lit(True)
    cam = viskit.Camera.perspective([0.0, 0.0, 0.0], [0.0, 0.0, 3.0], [0.0, 1.0, 0.0], math.pi / 3.0)
    scene = viskit.Scene(cam, background=[10, 20, 30], actors=[actor])

    renderer = viskit.Renderer.headless()
    rgba = renderer.draw(scene, 64, 64)
    assert isinstance(rgba, np.ndarray)
    assert rgba.shape == (64, 64, 4)
    assert rgba.dtype == np.uint8

    # Top-left corner is background
    np.testing.assert_array_equal(rgba[0, 0], np.array([10, 20, 30, 255], dtype=np.uint8))
    # Center pixel hits the lit triangle (not background)
    assert not np.array_equal(rgba[32, 32], np.array([10, 20, 30, 255], dtype=np.uint8))

    # Also test Actor.slice on ImageData
    img = _sphere_image(7)
    slice_actor = viskit.Actor.slice(img, "z", 0.0, viskit.ColourMap.coolwarm([-0.7, 1.0]))
    slice_cam = viskit.Camera.parallel([0.0, 0.0, 0.0], [0.0, 0.0, 2.0], [0.0, 1.0, 0.0], 1.2)
    slice_scene = viskit.Scene(slice_cam, background=[0, 0, 0]).with_actor(slice_actor)
    slice_rgba = renderer.draw(slice_scene, 32, 32)
    assert slice_rgba.shape == (32, 32, 4)
    assert slice_rgba.dtype == np.uint8
    assert not np.array_equal(slice_rgba[16, 16, :3], np.array([0, 0, 0], dtype=np.uint8))
