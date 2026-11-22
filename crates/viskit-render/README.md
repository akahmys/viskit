# viskit-render

Drawing viskit's datasets with wgpu. A [`Renderer`] draws a [`Scene`], [`Actor`]s seen by
a [`Camera`] on a background, to an [`Image`] of RGBA8 pixels, without a window, and a
[`Screen`] draws the same scene to a window or canvas surface ([`Screen::new_async`] and
[`Screen::draw_async`] for WebAssembly, ADR-0027, ADR-0028). An actor
is a `PolyData`'s triangles in one colour, unlit; a slice of grids coloured by a
[`ColourMap`]; or the isosurface of a `SparseVolume`, ray marched and lit by a light at the
camera. The camera projects in parallel, as VTK's names it. The renderer runs on the adapter wgpu chooses, a software one where a machine
has no GPU, and returns what wgpu reports as an error rather than panicking. viskit's
ARCHITECTURE.md §9 has the rest.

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
