# viskit-render

Drawing viskit's datasets with wgpu. A [`Renderer`] draws a [`Scene`] — [`Actor`]s,
[`Light`]s and optional [`ScalarBar`] / [`AxesOverlay`] overlays seen by a parallel or
perspective [`Camera`] ([`OrbitController`] for interaction) — to an off-screen RGBA8
[`Image`], and a [`Screen`] draws the same scene to a native window or WebAssembly canvas
([`Screen::new_async`] and [`Screen::draw_async`]).

Actors cover solid, scalar-mapped, lit/Blinn-Phong ([`Material`]), textured ([`Texture`])
and translucent triangles, screen-space lines and points, axis-aligned and oblique slices
coloured by a [`ColourMap`], direct volume rendering ([`TransferFunction`]), and GPU
ray-marched `SparseVolume` isosurfaces; [`Scene::pick`] performs exact `f64` ray-triangle
picking and [`Renderer::compute_gradient_magnitude`] runs GPU compute gradients. The
renderer runs on the adapter wgpu chooses (including a software adapter where no GPU is
present) and returns wgpu errors rather than panicking. viskit's ARCHITECTURE.md §9 has
the rest.

```rust
use std::sync::Arc;
use viskit_core::{CellArray, DataArray, Points, PolyData};
use viskit_render::{Actor, Camera, Renderer, Scene};

// One triangle in the plane z = 0, seen from +z.
let points = Points::new(DataArray::F64(Arc::from([-1.0, -1.0, 0.0, 1.0, -1.0, 0.0, 0.0, 1.0, 0.0])))?;
let polys = CellArray::new(Arc::from([0, 3]), Arc::from([0, 1, 2]))?;
let none = CellArray::empty;
let triangle = PolyData::new(points, none(), none(), polys, none())?;

let camera = Camera::parallel([0.0, 0.0, 0.0], [0.0, 0.0, 5.0], [0.0, 1.0, 0.0], 2.0)?;
let mut scene = Scene::new(camera, [0, 0, 0]);
scene.add(Actor::new(&triangle, [255, 128, 0])?);

let image = Renderer::headless()?.draw(&scene, 64, 64)?;
assert_eq!(image.pixel(32, 32), Some([255, 128, 0, 255])); // the centre, inside
assert_eq!(image.pixel(2, 2), Some([0, 0, 0, 255])); // a corner, outside
# Ok::<(), Box<dyn std::error::Error>>(())
```
