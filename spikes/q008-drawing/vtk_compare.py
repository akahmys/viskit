"""Spike for Q-008: VTK's own offscreen drawing of the spike's triangles.

Run with VTK's Python after the Rust spike, given the directory it wrote:

    out/vtk-venv/bin/python -I spikes/q008-drawing/vtk_compare.py out/spike-q008/metal

It draws each of `coverage_tris.txt`'s triangles alone, white on black, flat and unlit,
in a parallel projection that maps the pixel square [0, 256]^2 onto the window, and
counts the pixels whose coverage differs from the pixel centres the triangle encloses,
computed in f64 as the Rust spike does. It then draws the spike's 512x512 scene of
overlapping triangles and counts the pixels that differ from wgpu's `scene_512.rgba`.
Throwaway: written from VTK's Python API, not its source.
"""

import math
import sys
from pathlib import Path

import vtk
from vtk.util.numpy_support import vtk_to_numpy


def read_tris(path):
    tris = []
    for line in Path(path).read_text().splitlines():
        f = [float(x) for x in line.split()]
        tris.append([f[i * 6 : i * 6 + 6] for i in range(3)])
    return tris


def window(w, h):
    ren = vtk.vtkRenderer()
    ren.SetBackground(0, 0, 0)
    ren.SetUseFXAA(False)
    win = vtk.vtkRenderWindow()
    win.SetOffScreenRendering(1)
    win.SetMultiSamples(0)
    win.SetSize(w, h)
    win.AddRenderer(ren)
    cam = ren.GetActiveCamera()
    cam.ParallelProjectionOn()
    cam.SetFocalPoint(w / 2, h / 2, 0)
    cam.SetPosition(w / 2, h / 2, 10)
    cam.SetViewUp(0, 1, 0)
    cam.SetParallelScale(h / 2)
    cam.SetClippingRange(1, 20)
    return ren, win


def actor(tris, h, white):
    """Triangles in pixel coordinates (y down) as an unlit actor; depth as -z."""
    pts = vtk.vtkPoints()
    cells = vtk.vtkCellArray()
    cols = vtk.vtkUnsignedCharArray()
    cols.SetNumberOfComponents(3)
    for t in tris:
        ids = []
        for v in t:
            ids.append(pts.InsertNextPoint(v[0], h - v[1], -v[2]))
            c = (1.0, 1.0, 1.0) if white else v[3:6]
            cols.InsertNextTuple3(*(round(255 * x) for x in c))
        cells.InsertNextCell(3, ids)
    pd = vtk.vtkPolyData()
    pd.SetPoints(pts)
    pd.SetPolys(cells)
    pd.GetPointData().SetScalars(cols)
    m = vtk.vtkPolyDataMapper()
    m.SetInputData(pd)
    m.SetColorModeToDirectScalars()
    a = vtk.vtkActor()
    a.SetMapper(m)
    p = a.GetProperty()
    p.LightingOff()
    p.SetInterpolationToFlat()
    return a


def grab(win):
    win.Render()
    f = vtk.vtkWindowToImageFilter()
    f.SetInput(win)
    f.SetInputBufferTypeToRGB()
    f.ReadFrontBufferOff()
    f.Update()
    img = f.GetOutput()
    w, h, _ = img.GetDimensions()
    a = vtk_to_numpy(img.GetPointData().GetScalars()).reshape(h, w, 3)
    return a[::-1]  # rows top first, as wgpu's


def edge(a, b, px, py):
    return (b[0] - a[0]) * (py - a[1]) - (b[1] - a[1]) * (px - a[0])


def covered(t, px, py):
    area = edge(t[0], t[1], t[2][0], t[2][1])
    if abs(area) < 1e-12:
        return None, 0.0
    e = [edge(t[1], t[2], px, py), edge(t[2], t[0], px, py), edge(t[0], t[1], px, py)]
    w = [x / area for x in e]
    ln = lambda a, b: math.hypot(b[0] - a[0], b[1] - a[1])
    near = min(abs(e[0]) / ln(t[1], t[2]), abs(e[1]) / ln(t[2], t[0]), abs(e[2]) / ln(t[0], t[1]))
    return all(x > 0 for x in w), near


def coverage(out):
    w = h = 256
    ren, win = window(w, h)
    bins = [1 / 256, 1 / 64, 1 / 16, 0.25, math.inf]
    by = [0] * 5
    wrong = pixels = 0
    for t in read_tris(out / "coverage_tris.txt"):
        ren.RemoveAllViewProps()
        ren.AddActor(actor([t], h, True))
        img = grab(win)
        for y in range(h):
            for x in range(w):
                want, near = covered(t, x + 0.5, y + 0.5)
                if want is None:
                    continue
                pixels += 1
                if want != (img[y, x, 0] == 255):
                    wrong += 1
                    by[next(i for i, e in enumerate(bins) if near < e)] += 1
    return f"vtk coverage: {pixels} pixels, {wrong} differ; by distance <1/256 {by[0]}, <1/64 {by[1]}, <1/16 {by[2]}, <1/4 {by[3]}, beyond {by[4]}"


def scene(out):
    w = h = 512
    ren, win = window(w, h)
    tris = read_tris(out / "scene_tris.txt")
    ren.AddActor(actor(tris, h, False))
    m = ren.GetActors().GetLastActor().GetProperty()
    m.SetInterpolationToGouraud()
    img = grab(win).astype(int)
    import numpy as np

    gpu = np.frombuffer((out / "scene_512.rgba").read_bytes(), dtype=np.uint8).reshape(h, w, 4)[:, :, :3].astype(int)
    d = np.abs(img - gpu).max(axis=2)
    return (
        f"vtk scene: {w}x{h}, pixels differing from wgpu: {(d > 0).sum()}, by more than 2: {(d > 2).sum()}, "
        f"by more than 64: {(d > 64).sum()}, max {d.max()}"
    )


def main():
    out = Path(sys.argv[1])
    lines = [coverage(out), scene(out)]
    text = "\n".join(lines) + "\n"
    (out / "vtk_report.txt").write_text(text)
    sys.stdout.write(text)


main()
