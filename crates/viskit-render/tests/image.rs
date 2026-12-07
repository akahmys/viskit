//! The Image tier's computed check (TESTING.md §1, ADR-0022): what is drawn at each pixel
//! centre, against the triangles' coverage, colour and nearer depth there computed in f64.

pub mod common;

mod png;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use common::{cross, dot, sub, unit};
use viskit_core::{
    Array, Attribute, Attributes, CellArray, DataArray, DataObject, ImageData, MultiBlock, Points,
    PolyData,
};
use viskit_render::{
    Actor, Axis, Camera, ColourMap, Error, Image, OrbitController, Renderer, Scene,
};

type Triangle = [[f64; 3]; 3];

/// One actor's triangles and colour, and whether its points are F32.
struct Part {
    triangles: Vec<Triangle>,
    colour: [u8; 3],
    f32: bool,
}

/// A camera as given to `Camera::parallel`.
#[derive(Clone, Copy)]
struct View {
    focal: [f64; 3],
    position: [f64; 3],
    up: [f64; 3],
    scale: f64,
}

/// A small deterministic generator (SplitMix64), so every run draws the same scenes.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// A point within `half` of `centre` on each axis.
    fn point(&mut self, centre: [f64; 3], half: f64) -> [f64; 3] {
        centre.map(|c| c + (2.0 * self.next() - 1.0) * half)
    }

    /// A triangle about a point within `half` of `centre`, of a size up to `size`.
    fn triangle(&mut self, centre: [f64; 3], half: f64, size: f64) -> Triangle {
        let at = self.point(centre, half);
        let s = size * (0.1 + 0.9 * self.next());
        [self.point(at, s), self.point(at, s), self.point(at, s)]
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "an F32 actor's points are its f64 corners rounded"
)]
fn poly(part: &Part) -> PolyData {
    let corners = part.triangles.iter().flatten().flatten().copied();
    let data = if part.f32 {
        DataArray::F32(corners.map(|c| c as f32).collect())
    } else {
        DataArray::F64(corners.collect())
    };
    let n = i64::try_from(part.triangles.len()).unwrap();
    let offsets: Arc<[i64]> = (0..=n).map(|i| 3 * i).collect();
    let polys = CellArray::new(offsets, (0..3 * n).collect()).unwrap();
    let none = CellArray::empty;
    PolyData::new(Points::new(data).unwrap(), none(), none(), polys, none()).unwrap()
}

fn actors(parts: &[Part]) -> Vec<Actor> {
    parts.iter().map(|part| Actor::new(&poly(part), part.colour).unwrap()).collect()
}

fn draw(view: View, background: [u8; 3], parts: &[Part], width: u32, height: u32) -> Image {
    draw_actors(view, background, actors(parts), width, height)
}

fn draw_actors(
    view: View,
    background: [u8; 3],
    actors: Vec<Actor>,
    width: u32,
    height: u32,
) -> Image {
    let camera = Camera::parallel(view.focal, view.position, view.up, view.scale).unwrap();
    let mut scene = Scene::new(camera, background);
    for actor in actors {
        scene.add(actor);
    }
    Renderer::headless().unwrap().draw(&scene, width, height).unwrap()
}

/// A corner in pixels, `x` from the left and `y` from the top, and its distance along the
/// direction of projection.
fn to_pixels(view: View, p: [f64; 3], width: f64, height: f64) -> [f64; 3] {
    let forward = unit(sub(view.focal, view.position));
    let right = unit(cross(forward, view.up));
    let up = cross(right, forward);
    let d = sub(p, view.focal);
    let x = dot(d, right) / (view.scale * width / height);
    let y = dot(d, up) / view.scale;
    [(x + 1.0) / 2.0 * width, (1.0 - y) / 2.0 * height, dot(sub(p, view.position), forward)]
}

/// What a pixel centre shows, computed in f64.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Expected {
    /// The colour of the nearest triangle covering the centre, or the background.
    Colour([u8; 3]),
    /// A centre within 1/256 px of a covering triangle's edge, or where the nearest two
    /// are as near as rounding to f32 can tell: either colour may be drawn.
    Open,
}

/// The expected value of every pixel centre, in rows from the top.
fn expected(
    view: View,
    background: [u8; 3],
    parts: &[Part],
    width: u32,
    height: u32,
) -> Vec<Expected> {
    let (w, h) = (f64::from(width), f64::from(height));
    let screen: Vec<([[f64; 3]; 3], [u8; 3])> = parts
        .iter()
        .flat_map(|part| {
            part.triangles.iter().map(|t| (t.map(|p| to_pixels(view, p, w, h)), part.colour))
        })
        .collect();
    let depths = screen.iter().flat_map(|(t, _)| t.iter().map(|p| p[2]));
    let span =
        depths.clone().fold(f64::NEG_INFINITY, f64::max) - depths.fold(f64::INFINITY, f64::min);
    let mut out = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let centre = [f64::from(x) + 0.5, f64::from(y) + 0.5];
            out.push(at(centre, &screen, background, span));
        }
    }
    out
}

fn at(
    centre: [f64; 2],
    screen: &[([[f64; 3]; 3], [u8; 3])],
    background: [u8; 3],
    span: f64,
) -> Expected {
    let mut hits: Vec<(f64, [u8; 3])> = Vec::new();
    for (t, colour) in screen {
        let edge = |a: [f64; 3], b: [f64; 3]| {
            let value = (b[0] - a[0]) * (centre[1] - a[1]) - (b[1] - a[1]) * (centre[0] - a[0]);
            (value, value / (b[0] - a[0]).hypot(b[1] - a[1]))
        };
        let edges = [edge(t[1], t[2]), edge(t[2], t[0]), edge(t[0], t[1])];
        let area: f64 = edges.iter().map(|e| e.0).sum();
        if area.abs() < 1e-9 {
            continue; // a triangle seen edge on covers no centre
        }
        let inside = edges.iter().all(|e| e.0 * area.signum() >= 0.0);
        let near_edge = edges.iter().any(|e| e.1.abs() < 1.0 / 256.0);
        if near_edge && edges.iter().all(|e| e.0 * area.signum() >= 0.0 || e.1.abs() < 1.0 / 256.0)
        {
            return Expected::Open;
        }
        if inside {
            let depth = (0..3).map(|i| edges[i].0 / area * t[i][2]).sum();
            hits.push((depth, *colour));
        }
    }
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    match hits.as_slice() {
        [] => Expected::Colour(background),
        [only] => Expected::Colour(only.1),
        [first, second, ..] if second.0 - first.0 < 1e-5 * span && first.1 != second.1 => {
            Expected::Open
        }
        [first, ..] => Expected::Colour(first.1),
    }
}

/// Holds `image` to `expected`: every decided centre within one in each channel, opaque.
/// Returns how many centres were decided and how many of those a triangle covers.
fn check(image: &Image, expected: &[Expected], background: [u8; 3]) -> (usize, usize) {
    let (mut decided, mut covered, mut wrong) = (0, 0, Vec::new());
    for (i, e) in expected.iter().enumerate() {
        let Expected::Colour(colour) = *e else { continue };
        decided += 1;
        covered += usize::from(colour != background);
        let got = &image.pixels()[4 * i..4 * i + 4];
        let close = (0..3).all(|c| got[c].abs_diff(colour[c]) <= 1) && got[3] == 255;
        if !close {
            wrong.push((
                i % image.width() as usize,
                i / image.width() as usize,
                got.to_vec(),
                colour,
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} pixels differ, the first: {:?}",
        wrong.len(),
        &wrong[..wrong.len().min(5)]
    );
    (decided, covered)
}

/// Three actors of random triangles about `centre`, one with F32 points.
fn parts(seed: u64, centre: [f64; 3], half: f64) -> Vec<Part> {
    let mut rng = Rng(seed);
    [[230, 40, 40], [40, 200, 60], [50, 80, 240]]
        .into_iter()
        .enumerate()
        .map(|(i, colour)| Part {
            triangles: (0..25).map(|_| rng.triangle(centre, half, half)).collect(),
            colour,
            f32: i == 0,
        })
        .collect()
}

#[test]
fn random_triangles_are_drawn_as_computed_at_pixel_centres() {
    let background = [10, 20, 30];
    // The third camera stands among the triangles: those behind it are drawn too.
    let positions = [[6.0, 4.0, 9.0], [-7.0, 3.0, -8.0], [1.0, 0.5, 1.5]];
    for (seed, position) in [1, 2, 3].into_iter().zip(positions) {
        let parts = parts(seed, [0.0; 3], 4.0);
        let view = View { focal: [0.5, -0.25, 0.0], position, up: [0.1, 1.0, 0.2], scale: 5.0 };
        // A width whose rows are not a multiple of 256 bytes, so the padding is removed.
        let (width, height) = (150, 110);
        let image = draw(view, background, &parts, width, height);
        assert_eq!(
            (image.width(), image.height(), image.pixels().len()),
            (width, height, 4 * 150 * 110)
        );
        let expected = expected(view, background, &parts, width, height);
        let (decided, covered) = check(&image, &expected, background);
        for (y, row) in image.pixels().as_chunks::<{ 4 * 150 }>().0.iter().enumerate().rev() {
            for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
                let at = (u32::try_from(x).unwrap(), u32::try_from(y).unwrap());
                assert_eq!(image.pixel(at.0, at.1), Some(*pixel), "{at:?}");
            }
        }
        assert!(
            decided > expected.len() * 9 / 10,
            "{decided} of {} centres decided",
            expected.len()
        );
        assert!(
            covered > decided / 4 && covered < decided * 9 / 10,
            "{covered} of {decided} covered"
        );
    }
}

#[test]
fn points_far_from_the_origin_are_drawn_as_computed() {
    // At 1e8, f32 holds only every 8th unit: a scene of 8 units survives only if it is
    // carried to the camera in f64.
    let far = [1.0e8, -3.0e8, 2.0e8];
    let parts: Vec<Part> =
        parts(7, far, 4.0).into_iter().map(|p| Part { f32: false, ..p }).collect();
    let position = [far[0] + 6.0, far[1] + 4.0, far[2] + 9.0];
    let view = View { focal: far, position, up: [0.0, 1.0, 0.0], scale: 5.0 };
    let image = draw(view, [0, 0, 0], &parts, 128, 128);
    let expected = expected(view, [0, 0, 0], &parts, 128, 128);
    let (decided, covered) = check(&image, &expected, [0, 0, 0]);
    assert!(covered > decided / 4, "{covered} of {decided} covered");
}

#[test]
fn triangles_reaching_beyond_f32_range_are_drawn_as_computed() {
    // Vertices at 1e39 overflow f32 to infinity unless triangles are clipped to the image
    // in f64 before rounding. Each edge of the image is crossed, and two sloping triangles
    // cross in depth inside the image so depth interpolation along clipped edges is held.
    let view =
        View { focal: [0.0; 3], position: [0.0, 0.0, 10.0], up: [0.0, 1.0, 0.0], scale: 2.0 };
    let huge = 1.0e39;
    let parts = [
        Part {
            triangles: vec![
                [[-1.0, -0.8, 0.0], [huge, 0.0, 0.0], [-1.0, 0.8, 0.0]],
                [[1.0, -0.6, 1.0], [-huge, 0.2, 1.0], [1.0, 0.6, 1.0]],
            ],
            colour: [220, 60, 50],
            f32: false,
        },
        Part {
            triangles: vec![
                [[-0.7, -1.0, 0.5], [0.7, -1.0, 0.5], [0.0, huge, 0.5]],
                [[-0.5, 1.0, -0.5], [0.5, 1.0, -0.5], [0.2, -huge, 2.5]],
                // Wholly outside the image: must be dropped cleanly.
                [[huge, 0.0, 0.0], [2.0 * huge, 1.0, 0.0], [2.0 * huge, -1.0, 0.0]],
            ],
            colour: [40, 180, 90],
            f32: false,
        },
    ];
    let image = draw(view, [10, 20, 30], &parts, 64, 64);
    let expected = expected(view, [10, 20, 30], &parts, 64, 64);
    let (decided, covered) = check(&image, &expected, [10, 20, 30]);
    assert!(covered > decided / 3, "{covered} of {decided} covered");
}

#[test]
fn a_scene_drawn_again_gives_the_same_bytes() {
    let view =
        View { focal: [0.0; 3], position: [1.0, 2.0, 10.0], up: [0.0, 1.0, 0.0], scale: 5.0 };
    let parts = parts(11, [0.0; 3], 4.0);
    let first = draw(view, [0, 0, 0], &parts, 96, 64);
    for _ in 0..3 {
        assert_eq!(draw(view, [0, 0, 0], &parts, 96, 64), first);
    }
}

#[test]
fn a_scene_of_no_actors_is_its_background() {
    let camera = Camera::parallel([0.0; 3], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], 1.0).unwrap();
    let image = Renderer::headless().unwrap().draw(&Scene::new(camera, [1, 2, 3]), 3, 2).unwrap();
    assert_eq!(image.pixels(), [1, 2, 3, 255].repeat(6));
    assert_eq!(
        (image.pixel(2, 1), image.pixel(3, 0), image.pixel(0, 2)),
        (Some([1, 2, 3, 255]), None, None)
    );
}

fn cells(counts: &[i64]) -> CellArray {
    let offsets: Arc<[i64]> = std::iter::once(0)
        .chain(counts.iter().scan(0, |s, c| {
            *s += c;
            Some(*s)
        }))
        .collect();
    let total = *offsets.last().unwrap();
    CellArray::new(offsets, (0..total).map(|i| i % 4).collect()).unwrap()
}

#[test]
fn kinds_other_than_triangles_are_refused_by_name() {
    let points = || Points::new(DataArray::F64(Arc::from([0.0; 12]))).unwrap();
    let none = CellArray::empty;
    let refused = |verts, lines, polys, strips| {
        Actor::new(&PolyData::new(points(), verts, lines, polys, strips).unwrap(), [0; 3])
            .unwrap_err()
    };
    assert_eq!(refused(cells(&[1]), none(), cells(&[3]), none()), Error::Vertices);
    assert_eq!(refused(none(), cells(&[2]), cells(&[3]), none()), Error::Lines);
    assert_eq!(refused(none(), none(), cells(&[3]), cells(&[4])), Error::Strips);
    assert_eq!(
        refused(none(), none(), cells(&[3, 3, 4]), none()),
        Error::Polygon { index: 2, points: 4 }
    );
    assert_eq!(
        refused(none(), none(), cells(&[3, 2]), none()),
        Error::Polygon { index: 1, points: 2 }
    );
}

#[test]
fn a_triangle_s_point_not_finite_is_refused() {
    let mut values = [0.0; 12];
    values[10] = f64::NAN; // point 3, which the second triangle names
    let points = Points::new(DataArray::F64(Arc::from(values))).unwrap();
    let none = CellArray::empty;
    let polys = CellArray::new(Arc::from([0, 3, 6]), Arc::from([0, 1, 2, 1, 2, 3])).unwrap();
    let poly = PolyData::new(points, none(), none(), polys, none()).unwrap();
    assert_eq!(Actor::new(&poly, [0; 3]), Err(Error::PointNotFinite(3)));
}

#[test]
fn a_camera_without_a_projection_is_refused() {
    let (o, z, y) = ([0.0; 3], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]);
    assert_eq!(Camera::parallel(o, z, y, 0.0), Err(Error::ParallelScale(0.0)));
    assert_eq!(Camera::parallel(o, z, y, -1.0), Err(Error::ParallelScale(-1.0)));
    assert_eq!(Camera::parallel(o, z, y, f64::INFINITY), Err(Error::CameraNotFinite));
    assert_eq!(Camera::parallel([f64::NAN, 0.0, 0.0], z, y, 1.0), Err(Error::CameraNotFinite));
    assert_eq!(Camera::parallel(o, [0.0, 0.0, f64::NAN], y, 1.0), Err(Error::CameraNotFinite));
    assert_eq!(Camera::parallel(o, z, [0.0, f64::NAN, 0.0], 1.0), Err(Error::CameraNotFinite));
    assert_eq!(Camera::parallel(z, z, y, 1.0), Err(Error::NoDirection));
    assert_eq!(Camera::parallel(o, [0.0, 0.0, 1e150], y, 1.0).map(|_| ()), Ok(()));
    assert_eq!(Camera::parallel([-1e300; 3], [1e300; 3], y, 1.0), Err(Error::NoDirection));
    assert_eq!(Camera::parallel(o, z, [0.0, 0.0, -2.0], 1.0), Err(Error::ViewUp));
    assert_eq!(Camera::parallel(o, z, o, 1.0), Err(Error::ViewUp));
}

#[test]
fn a_size_of_zero_or_over_the_device_s_is_refused() {
    let camera = Camera::parallel([0.0; 3], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], 1.0).unwrap();
    let scene = Scene::new(camera, [0; 3]);
    let renderer = Renderer::headless().unwrap();
    let max = match renderer.draw(&scene, 0, 1) {
        Err(Error::Size { width: 0, height: 1, max }) => max,
        other => panic!("{other:?}"),
    };
    assert!(max >= 2048, "{max}");
    assert!(matches!(renderer.draw(&scene, 1, 0), Err(Error::Size { width: 1, height: 0, .. })));
    assert!(matches!(renderer.draw(&scene, max + 1, 1), Err(Error::Size { .. })));
    assert!(matches!(renderer.draw(&scene, 1, max + 1), Err(Error::Size { .. })));
    assert_eq!(renderer.draw(&scene, max, 1).map(|i| i.width()), Ok(max));
    assert_eq!(renderer.draw(&scene, 1, max).map(|i| i.height()), Ok(max));
}

/// A regular grid as the test holds it: its cells' values, x fastest, in f64.
struct Grid {
    dims: [usize; 3],
    origin: [f64; 3],
    spacing: [f64; 3],
    values: Vec<f64>,
}

impl Grid {
    /// A grid of values from -0.3 to 1.3, beyond the test map's range at both ends.
    fn new(dims: [usize; 3], origin: [f64; 3], spacing: [f64; 3], seed: u64) -> Self {
        let mut rng = Rng(seed);
        let cells = dims.iter().map(|d| d - 1).product();
        let values = (0..cells).map(|_| 1.6 * rng.next() - 0.3).collect();
        Self { dims, origin, spacing, values }
    }

    fn image(&self, data: DataArray) -> ImageData {
        let mut cell = Attributes::new();
        let index = cell.push(Array::new("v", 1, data).unwrap());
        cell.set_active(Attribute::Scalars, index).unwrap();
        ImageData::new(self.dims, self.origin, self.spacing).unwrap().with_cell_data(cell).unwrap()
    }

    fn data(&self) -> DataObject {
        self.image(DataArray::F64(self.values.iter().copied().collect())).into()
    }
}

/// Blue through white to red over 0 to 1, magenta for a NaN.
fn test_map() -> ColourMap {
    let points = vec![(0.0, [30, 60, 200]), (0.5, [240, 240, 240]), (1.0, [200, 40, 30])];
    ColourMap::new(points, [0.0, 1.0], [255, 0, 255]).unwrap()
}

/// The cells of `grids` the plane cuts, computed cell by cell: each a part of two
/// triangles, split along the other diagonal from the actor's, in its value's colour.
fn slice_parts(grids: &[&Grid], axis: usize, at: f64, map: &ColourMap) -> Vec<Part> {
    let (b, c) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut parts = Vec::new();
    for grid in grids {
        let mut n = 0;
        let [nx, ny, nz] = grid.dims.map(|d| d - 1);
        for z in 0..nz {
            for y in 0..ny {
                for x in 0..nx {
                    let cell = [x, y, z];
                    let bounds: [[f64; 2]; 3] = std::array::from_fn(|i| {
                        let face = |k: usize| grid.origin[i] + k as f64 * grid.spacing[i];
                        let (p, q) = (face(cell[i]), face(cell[i] + 1));
                        [p.min(q), p.max(q)]
                    });
                    if bounds[axis][0] <= at && at < bounds[axis][1] {
                        let point = |u: f64, v: f64| {
                            let mut p = [0.0; 3];
                            (p[axis], p[b], p[c]) = (at, u, v);
                            p
                        };
                        let ([b0, b1], [c0, c1]) = (bounds[b], bounds[c]);
                        let q = [point(b0, c0), point(b1, c0), point(b1, c1), point(b0, c1)];
                        parts.push(Part {
                            triangles: vec![[q[1], q[2], q[3]], [q[1], q[3], q[0]]],
                            colour: map.colour(grid.values[n]),
                            f32: false,
                        });
                    }
                    n += 1;
                }
            }
        }
    }
    parts
}

const AXES: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];

/// A view of `focal` along `axis`, and one oblique to it.
fn views(focal: [f64; 3], axis: usize, scale: f64) -> [View; 2] {
    let mut along = focal;
    along[axis] += 6.0;
    let up = if axis == 2 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let oblique = [focal[0] + 4.0, focal[1] - 3.0, focal[2] + 5.0];
    [
        View { focal, position: along, up, scale },
        View { focal, position: oblique, up: [0.0, 0.0, 1.0], scale },
    ]
}

/// Holds the slice of `data` by each plane, seen along its axis and obliquely, to the
/// cells of `grids` it cuts, computed, at least 500 centres covered in each view.
fn check_slices(data: &DataObject, grids: &[&Grid], planes: &[(usize, f64)], focal: [f64; 3]) {
    let (map, background) = (test_map(), [0, 0, 0]);
    for &(axis, at) in planes {
        let parts = slice_parts(grids, axis, at, &map);
        assert!(!parts.is_empty(), "{axis} at {at} cuts nothing");
        for view in views(focal, axis, 3.0) {
            let actor = Actor::slice(data, AXES[axis], at, &map).unwrap();
            let image = draw_actors(view, background, vec![actor], 160, 120);
            let expected = expected(view, background, &parts, 160, 120);
            let (decided, covered) = check(&image, &expected, background);
            assert!(covered > 500, "{axis} at {at}: {covered} of {decided} covered");
        }
    }
}

fn grid_a() -> Grid {
    let mut grid = Grid::new([6, 5, 4], [-1.0, -0.5, 0.25], [0.5, 0.75, 1.0], 21);
    grid.values[17] = f64::NAN;
    grid
}

#[test]
fn a_grid_s_slices_are_drawn_as_computed_at_pixel_centres() {
    let grid = grid_a();
    // x = 0 is a face between two cells; z = 0.25 is the grid's lower face.
    let planes = [(0, 0.0), (0, 1.3), (1, 1.1), (2, 0.25), (2, 2.0)];
    check_slices(&grid.data(), &[&grid], &planes, [0.25, 1.0, 1.75]);
}

/// Three grids sharing faces: one of unit cells, one of half cells beside it in x, one of
/// negative spacing beside it in y, nested as `viskit-brodo` nests a sparse volume's.
fn blocks() -> (DataObject, [Grid; 3]) {
    let unit = Grid::new([3, 3, 3], [0.0; 3], [1.0; 3], 31);
    let half = Grid::new([5, 5, 3], [2.0, 0.0, 0.0], [0.5, 0.5, 1.0], 32);
    let negative = Grid::new([3, 3, 3], [2.0, 4.0, 2.0], [-1.0; 3], 33);
    let (mut leaves, mut tiles, mut root) =
        (MultiBlock::new(), MultiBlock::new(), MultiBlock::new());
    leaves.push("0", unit.data());
    leaves.push("1", negative.data());
    tiles.push("0", half.data());
    root.push("leaves", leaves);
    root.push("tiles", tiles);
    (root.into(), [unit, half, negative])
}

#[test]
fn blocks_of_different_spacing_are_sliced_as_computed() {
    let (data, [unit, half, negative]) = blocks();
    // x = 2 and y = 2 are faces two grids share; z = 1 is a face within each.
    let planes = [(0, 2.0), (0, 0.6), (1, 2.0), (1, 0.75), (2, 1.0)];
    check_slices(&data, &[&unit, &half, &negative], &planes, [2.0, 2.0, 1.0]);
}

#[test]
fn a_plane_on_a_grid_s_upper_face_or_beyond_it_cuts_nothing() {
    let grid = grid_a();
    let map = test_map();
    for (axis, at) in [(0, 2.0), (1, 3.25), (2, 3.25), (2, 0.0), (0, f64::NAN), (1, f64::INFINITY)]
    {
        assert!(slice_parts(&[&grid], axis, at, &map).is_empty());
        let actor = Actor::slice(&grid.data(), AXES[axis], at, &map).unwrap();
        let view = views([0.25, 1.0, 1.75], axis, 3.0)[1];
        let image = draw_actors(view, [9, 9, 9], vec![actor], 16, 16);
        assert_eq!(image.pixels(), [9, 9, 9, 255].repeat(256), "{axis} at {at}");
    }
}

#[test]
fn a_flat_grid_s_slice_draws_nothing() {
    // Along an axis of one point, a cell's lower face is its upper one: it is never cut,
    // and a plane across the others meets it in a line.
    let mut cell = Attributes::new();
    let index = cell.push(Array::new("v", 1, DataArray::F64(Arc::from([0.5; 9]))).unwrap());
    cell.set_active(Attribute::Scalars, index).unwrap();
    let image = ImageData::new([4, 4, 1], [0.0; 3], [1.0; 3]).unwrap();
    let data: DataObject = image.with_cell_data(cell).unwrap().into();
    for (axis, at) in [(0, 1.5), (1, 0.5), (2, 0.0)] {
        let actor = Actor::slice(&data, AXES[axis], at, &test_map()).unwrap();
        let view = views([1.5, 1.5, 0.0], axis, 3.0)[1];
        let image = draw_actors(view, [9, 9, 9], vec![actor], 16, 16);
        assert_eq!(image.pixels(), [9, 9, 9, 255].repeat(256), "{axis} at {at}");
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the values are small whole numbers each type holds"
)]
#[test]
fn every_element_type_is_read_as_f64() {
    let (mut blocks, mut grids) = (MultiBlock::new(), Vec::new());
    for i in 0..10_u32 {
        let x = 3.5 * f64::from(i);
        // 64-bit values beyond 32 bits, of both signs, read exactly as f64 holds them.
        let values = match i {
            5 => vec![-4_294_967_293.0, 4_294_967_301.0, 7.0],
            9 => vec![4_294_967_301.0, 7.0, 12.0],
            _ => vec![f64::from(i), f64::from(19 - i), 10.0],
        };
        let v = values.clone();
        let data = match i {
            0 => DataArray::F32(v.iter().map(|&x| x as f32).collect()),
            1 => DataArray::F64(v.iter().copied().collect()),
            2 => DataArray::I8(v.iter().map(|&x| x as i8).collect()),
            3 => DataArray::I16(v.iter().map(|&x| x as i16).collect()),
            4 => DataArray::I32(v.iter().map(|&x| x as i32).collect()),
            5 => DataArray::I64(v.iter().map(|&x| x as i64).collect()),
            6 => DataArray::U8(v.iter().map(|&x| x as u8).collect()),
            7 => DataArray::U16(v.iter().map(|&x| x as u16).collect()),
            8 => DataArray::U32(v.iter().map(|&x| x as u32).collect()),
            _ => DataArray::U64(v.iter().map(|&x| x as u64).collect()),
        };
        let grid =
            Grid { dims: [4, 2, 2], origin: [x, 0.0, 0.0], spacing: [1.0, 8.0, 1.0], values };
        blocks.push(format!("{i}"), grid.image(data));
        grids.push(grid);
    }
    let points = vec![(0.0, [0, 0, 0]), (1.0, [250, 190, 95])];
    let map = ColourMap::new(points, [0.0, 19.0], [255, 0, 255]).unwrap();
    let data = DataObject::from(blocks);
    let view = View {
        focal: [17.25, 4.0, 0.0],
        position: [17.25, 4.0, 6.0],
        up: [0.0, 1.0, 0.0],
        scale: 9.5,
    };
    let image = draw_actors(
        view,
        [255, 255, 255],
        vec![Actor::slice(&data, Axis::Z, 0.5, &map).unwrap()],
        200,
        100,
    );
    let grids: Vec<&Grid> = grids.iter().collect();
    let expected = expected(view, [255, 255, 255], &slice_parts(&grids, 2, 0.5, &map), 200, 100);
    // Value 0 is coloured black; the background is white.
    let (decided, covered) = check(&image, &expected, [255, 255, 255]);
    assert!(covered > decided / 4, "{covered} of {decided} covered");
}

#[test]
fn a_slice_refuses_what_it_does_not_colour_by_name() {
    let map = test_map();
    let slice = |data: &DataObject| Actor::slice(data, Axis::X, 0.5, &map).map(|_| ());
    let poly = poly(&Part { triangles: Vec::new(), colour: [0; 3], f32: false });
    assert_eq!(slice(&poly.clone().into()), Err(Error::NotSliced("PolyData")));
    let mut inner = MultiBlock::new();
    inner.push("grid", grid_a().data());
    inner.push("poly", poly);
    let mut outer = MultiBlock::new();
    outer.push("inner", inner);
    assert_eq!(slice(&outer.into()), Err(Error::NotSliced("PolyData")));
    assert_eq!(slice(&MultiBlock::new().into()), Ok(()));

    let bare = || ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3]).unwrap();
    assert_eq!(slice(&bare().into()), Err(Error::NoScalars));
    let one = |components: usize| {
        let mut attributes = Attributes::new();
        let values: Arc<[f64]> = vec![0.5; 8 * components].into();
        let index = attributes.push(Array::new("v", components, DataArray::F64(values)).unwrap());
        attributes.set_active(Attribute::Scalars, index).unwrap();
        attributes
    };
    let points = bare().with_point_data(one(1)).unwrap();
    assert_eq!(slice(&points.into()), Ok(()));
    let bad_points = bare().with_point_data(one(3)).unwrap();
    assert_eq!(slice(&bad_points.into()), Err(Error::ScalarComponents(3)));
    // Cell data of one cell, eight values for a point's, so the counts hold.
    let three = ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3]).unwrap();
    let mut attributes = Attributes::new();
    let index = attributes.push(Array::new("v", 3, DataArray::F64(Arc::from([0.5; 3]))).unwrap());
    attributes.set_active(Attribute::Scalars, index).unwrap();
    assert_eq!(
        slice(&three.with_cell_data(attributes).unwrap().into()),
        Err(Error::ScalarComponents(3))
    );

    let grid = |origin: [f64; 3], spacing: [f64; 3]| {
        Grid { dims: [3, 3, 3], origin, spacing, values: vec![0.5; 8] }.data()
    };
    let at = |data: &DataObject, at: f64| Actor::slice(data, Axis::X, at, &map).map(|_| ());
    assert_eq!(at(&grid([f64::NAN, 0.0, 0.0], [1.0; 3]), 99.0), Err(Error::GridNotFinite));
    assert_eq!(at(&grid([0.0; 3], [1.0, f64::INFINITY, 1.0]), 99.0), Err(Error::GridNotFinite));
    // Finite origin and spacing whose cut cell's corner overflows.
    assert_eq!(at(&grid([0.0; 3], [1.0, 1e308, 1.0]), 0.5), Err(Error::GridNotFinite));
    assert_eq!(at(&grid([0.0; 3], [1.0, 1e308, 1.0]), 99.0), Ok(()));
}

fn unit_square(z: f64, colour: [u8; 3]) -> Actor {
    let p = poly(&Part {
        triangles: vec![
            [[-1.0, -1.0, z], [1.0, -1.0, z], [1.0, 1.0, z]],
            [[-1.0, -1.0, z], [1.0, 1.0, z], [-1.0, 1.0, z]],
        ],
        colour,
        f32: false,
    });
    Actor::new(&p, colour).unwrap()
}

#[test]
fn perspective_camera_projects_foreshortened_triangles_and_clips_behind_camera() {
    let pi = std::f64::consts::PI;
    for (focal, pos, up, fov, want) in [
        ([f64::NAN, 0.0, 0.0], [0.0, 0.0, 4.0], [0.0, 1.0, 0.0], 1.0, Error::CameraNotFinite),
        ([0.0; 3], [0.0, 0.0, 4.0], [0.0, 1.0, 0.0], 0.0, Error::ParallelScale(0.0)),
        ([0.0; 3], [0.0, 0.0, 4.0], [0.0, 1.0, 0.0], pi, Error::ParallelScale(pi)),
        ([0.0; 3], [0.0; 3], [0.0, 1.0, 0.0], 1.0, Error::NoDirection),
        ([0.0; 3], [0.0, 0.0, 4.0], [0.0, 0.0, 1.0], 1.0, Error::ViewUp),
    ] {
        assert_eq!(Camera::perspective(focal, pos, up, fov), Err(want));
    }
    let cam = Camera::perspective([0.0; 3], [0.0, 0.0, 4.0], [0.0, 1.0, 0.0], pi * 0.5).unwrap();
    let mut scene = Scene::new(cam.clone(), [0, 0, 0]);
    scene.add(unit_square(0.0, [40, 200, 60]));
    scene.add(unit_square(2.0, [220, 50, 50]));
    let behind = poly(&Part {
        triangles: vec![[[-10.0, -10.0, 6.0], [10.0, -10.0, 6.0], [0.0, 10.0, 6.0]]],
        colour: [255, 255, 0],
        f32: false,
    });
    scene.add(Actor::new(&behind, [255, 255, 0]).unwrap());
    let img = Renderer::headless().unwrap().draw(&scene, 64, 32).unwrap();
    assert_eq!(img.pixel(32, 16), Some([220, 50, 50, 255]));
    assert_eq!(img.pixel(26, 16), Some([220, 50, 50, 255]));
    assert_eq!(img.pixel(20, 16), Some([0, 0, 0, 255]));
    assert_eq!(img.pixel(32, 10), Some([220, 50, 50, 255]));
    assert_eq!(img.pixel(32, 4), Some([0, 0, 0, 255]));
    let straddle = poly(&Part {
        triangles: vec![[[-1.0, -1.0, 1.0], [1.0, -1.0, 1.0], [0.0, 1.5, 6.0]]],
        colour: [80, 120, 240],
        f32: false,
    });
    let mut s2 = Scene::new(cam, [0, 0, 0]);
    s2.add(Actor::new(&straddle, [80, 120, 240]).unwrap());
    assert_eq!(
        Renderer::headless().unwrap().draw(&s2, 32, 32).unwrap().pixel(16, 16),
        Some([80, 120, 240, 255])
    );
}

#[test]
fn orbit_controller_orbits_pans_zooms_and_builds_cameras() {
    let mut ctrl = OrbitController::from_bounds([0.0, 2.0, 4.0], [4.0, 8.0, 12.0]);
    let diag = (4.0_f64 * 4.0 + 6.0 * 6.0 + 8.0 * 8.0).sqrt();
    let (init_scale, init_dist) = (0.6 * diag, diag);
    assert!((ctrl.scale() - init_scale).abs() < 1e-12);
    assert!((ctrl.distance() - init_dist).abs() < 1e-12);
    let pos_at = |focal: [f64; 3], az: f64, el: f64, d: f64| {
        [
            focal[0] + d * el.cos() * az.cos(),
            focal[1] + d * el.cos() * az.sin(),
            focal[2] + d * el.sin(),
        ]
    };
    let focal = [2.0, 5.0, 8.0];
    let p0 = pos_at(focal, 0.7, 0.45, diag);
    assert_eq!(ctrl.parallel_camera(), Camera::parallel(focal, p0, [0.0, 0.0, 1.0], init_scale));
    let fov = std::f64::consts::FRAC_PI_3;
    assert_eq!(ctrl.perspective_camera(fov), Camera::perspective(focal, p0, [0.0, 0.0, 1.0], fov));
    assert!(ctrl.perspective_camera(0.0).is_err());

    ctrl.orbit(0.4, 0.2);
    let p1 = pos_at(focal, 0.7 - 0.4, 0.45 + 0.2, diag);
    assert_eq!(ctrl.parallel_camera(), Camera::parallel(focal, p1, [0.0, 0.0, 1.0], init_scale));
    ctrl.orbit(0.0, -100.0);
    let p_lo = pos_at(focal, 0.7 - 0.4, -1.55, diag);
    assert_eq!(ctrl.parallel_camera(), Camera::parallel(focal, p_lo, [0.0, 0.0, 1.0], init_scale));

    let forward = unit(sub(focal, p_lo));
    let right = unit(cross(forward, [0.0, 0.0, 1.0]));
    let up = cross(right, forward);
    ctrl.pan(3.0, -2.0);
    for (i, got) in ctrl.focal().into_iter().enumerate() {
        let want = focal[i] + 3.0 * right[i] - 2.0 * up[i];
        assert!((got - want).abs() < 1e-12, "axis {i}: got {got} want {want}");
    }

    ctrl.zoom(0.5);
    assert!((ctrl.scale() - 0.5 * init_scale).abs() < 1e-12);
    assert!((ctrl.distance() - 0.5 * init_dist).abs() < 1e-12);
    let kept = (ctrl.scale(), ctrl.distance());
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        ctrl.zoom(bad);
        assert_eq!((ctrl.scale(), ctrl.distance()), kept);
    }
    ctrl.zoom(1e-6);
    assert!((ctrl.scale() - init_scale * 1e-3).abs() < 1e-12);
    ctrl.zoom(1e9);
    assert!((ctrl.scale() - init_scale * 1e3).abs() < 1e-9);
}

#[test]
fn polydata_scalars_colour_points_and_cells_and_refuse_missing_or_vector() {
    let map = ColourMap::new(vec![(0.0, [20, 40, 220]), (1.0, [220, 200, 20])], [0.0, 1.0], [0; 3])
        .unwrap();
    let base = poly(&Part {
        triangles: vec![
            [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0]],
            [[-1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0]],
        ],
        colour: [0; 3],
        f32: false,
    });
    assert_eq!(Actor::scalars(&base, &map), Err(Error::NoScalars));

    // Point scalars: linear ramp along X from 0 (x=-1) to 1 (x=1).
    let mut pd = Attributes::new();
    let idx = pd.push(
        Array::new("x", 1, DataArray::F64(Arc::from([0.0, 1.0, 1.0, 0.0, 1.0, 0.0]))).unwrap(),
    );
    pd.set_active(Attribute::Scalars, idx).unwrap();
    let p_poly = base.clone().with_point_data(pd).unwrap();
    let view = View { focal: [0.0; 3], position: [0.0, 0.0, 5.0], up: [0.0, 1.0, 0.0], scale: 1.0 };
    let img = draw_actors(view, [0, 0, 0], vec![Actor::scalars(&p_poly, &map).unwrap()], 32, 32);
    let left = img.pixel(1, 16).unwrap();
    let right = img.pixel(30, 16).unwrap();
    assert!(left[2] > 180 && left[0] < 60, "left {left:?}");
    assert!(right[0] > 180 && right[2] < 60, "right {right:?}");

    // Cell scalars: lower-right triangle = 0.0, upper-left triangle = 1.0.
    let mut cd = Attributes::new();
    let idx = cd.push(Array::new("c", 1, DataArray::F64(Arc::from([0.0, 1.0]))).unwrap());
    cd.set_active(Attribute::Scalars, idx).unwrap();
    let c_poly = base.clone().with_cell_data(cd).unwrap();
    let img = draw_actors(view, [0, 0, 0], vec![Actor::scalars(&c_poly, &map).unwrap()], 32, 32);
    assert_eq!(img.pixel(24, 24), Some([20, 40, 220, 255]));
    assert_eq!(img.pixel(8, 8), Some([220, 200, 20, 255]));

    // 3-component point/cell scalars refused.
    let mut vec_pd = Attributes::new();
    let idx = vec_pd.push(Array::new("v", 3, DataArray::F64(Arc::from([0.0; 18]))).unwrap());
    vec_pd.set_active(Attribute::Scalars, idx).unwrap();
    assert_eq!(
        Actor::scalars(&base.with_point_data(vec_pd).unwrap(), &map),
        Err(Error::ScalarComponents(3))
    );
}

#[test]
fn lit_triangles_shade_by_camera_headlight() {
    // One triangle faces the camera (normal = +Z, |n·forward| = 1.0 -> shade = 1.0) and one
    // tilts 60 degrees around Y (normal = (sqrt(3)/2, 0, 0.5), |n·forward| = 0.5 -> shade = 0.6).
    let tilted = 3.0_f64.sqrt();
    let mesh = poly(&Part {
        triangles: vec![
            [[-1.0, -1.0, 0.0], [0.0, -1.0, 0.0], [-0.5, 1.0, 0.0]],
            [[0.0, -1.0, 0.0], [1.0, -1.0, -tilted], [0.5, 1.0, -0.5 * tilted]],
        ],
        colour: [200, 150, 100],
        f32: false,
    });
    let view = View { focal: [0.0; 3], position: [0.0, 0.0, 5.0], up: [0.0, 1.0, 0.0], scale: 1.0 };
    let lit = Actor::new(&mesh, [200, 150, 100]).unwrap().lit(true);
    let img = draw_actors(view, [0, 0, 0], vec![lit], 32, 32);
    assert_eq!(img.pixel(8, 16), Some([200, 150, 100, 255]));
    let shaded = img.pixel(24, 16).unwrap();
    for (c, want) in [120_u8, 90, 60].into_iter().enumerate() {
        assert!(shaded[c].abs_diff(want) <= 1, "ch {c}: got {} want {want}", shaded[c]);
    }
    // Toggling `.lit(false)` restores flat colour.
    let unlit = Actor::new(&mesh, [200, 150, 100]).unwrap().lit(true).lit(false);
    let flat = draw_actors(view, [0, 0, 0], vec![unlit], 32, 32);
    assert_eq!(flat.pixel(24, 16), Some([200, 150, 100, 255]));
}

#[test]
fn preset_colour_maps_match_their_control_points_and_refuse_bad_ranges() {
    let nan = [7, 8, 9];
    let v = ColourMap::viridis([0.0, 4.0], nan).unwrap();
    assert_eq!(v.colour(0.0), [68, 1, 84]);
    assert_eq!(v.colour(1.0), [58, 79, 126]);
    assert_eq!(v.colour(2.0), [33, 145, 140]);
    assert_eq!(v.colour(3.0), [94, 201, 98]);
    assert_eq!(v.colour(4.0), [253, 231, 37]);
    assert_eq!(v.colour(f64::NAN), nan);

    let p = ColourMap::plasma([0.0, 4.0], nan).unwrap();
    assert_eq!(p.colour(0.0), [13, 8, 135]);
    assert_eq!(p.colour(1.0), [107, 4, 167]);
    assert_eq!(p.colour(2.0), [203, 65, 145]);
    assert_eq!(p.colour(3.0), [250, 162, 56]);
    assert_eq!(p.colour(4.0), [240, 249, 33]);
    assert_eq!(p.colour(f64::NAN), nan);

    let c = ColourMap::coolwarm([-1.0, 1.0], nan).unwrap();
    assert_eq!(c.colour(-1.0), [59, 76, 192]);
    assert_eq!(c.colour(0.0), [221, 221, 221]);
    assert_eq!(c.colour(1.0), [180, 4, 38]);
    assert_eq!(c.colour(f64::NAN), nan);

    let g = ColourMap::grayscale([10.0, 20.0], nan).unwrap();
    assert_eq!(g.colour(10.0), [0, 0, 0]);
    assert_eq!(g.colour(15.0), [128, 128, 128]);
    assert_eq!(g.colour(20.0), [255, 255, 255]);
    assert_eq!(g.colour(f64::NAN), nan);

    for bad in [
        ColourMap::viridis([1.0, 1.0], nan),
        ColourMap::plasma([2.0, 1.0], nan),
        ColourMap::coolwarm([f64::NAN, 1.0], nan),
        ColourMap::grayscale([0.0, f64::INFINITY], nan),
    ] {
        assert!(matches!(bad, Err(Error::ColourRange { .. })));
    }
}

fn linear_point_grid() -> DataObject {
    let (dims, origin, spacing) = ([3, 3, 3], [0.0, 0.0, 1.0], [1.0, -1.0, 2.0]);
    let mut vals = Vec::with_capacity(27);
    for k in 0..3 {
        for j in 0..3 {
            for i in 0..3 {
                let x = origin[0] + f64::from(i) * spacing[0];
                let y = origin[1] + f64::from(j) * spacing[1];
                let z = origin[2] + f64::from(k) * spacing[2];
                vals.push(0.25 * x + 0.35 * (y + 2.0) + 0.3 * (z - 1.0));
            }
        }
    }
    let mut pd = Attributes::new();
    let idx = pd.push(Array::new("f", 1, DataArray::F64(Arc::from(vals))).unwrap());
    pd.set_active(Attribute::Scalars, idx).unwrap();
    ImageData::new(dims, origin, spacing).unwrap().with_point_data(pd).unwrap().into()
}

#[test]
fn a_point_scalar_slice_interpolates_along_the_axis_and_across_cells() {
    // Non-zero origin, non-unit spacing along Z and distinct RGB slopes (T15); GPU Gouraud
    // interpolation matches the linear field on each channel independently.
    let grid = linear_point_grid();
    let map =
        ColourMap::new(vec![(0.0, [0, 200, 50]), (1.0, [240, 20, 250])], [0.0, 2.0], [1, 2, 3])
            .unwrap();

    // Slice along Z at z = 2.5 (a0 = 1.0, a1 = 3.0, t = 0.75) zoomed into the interior so
    // the quad crosses the image edges and exercises clipped colour interpolation.
    let actor = Actor::slice(&grid, Axis::Z, 2.5, &map).unwrap();
    let view = View {
        focal: [1.0, -1.0, 2.5],
        position: [1.0, -1.0, 8.0],
        up: [0.0, 1.0, 0.0],
        scale: 0.8,
    };
    let image = draw_actors(view, [10, 20, 30], vec![actor], 32, 32);
    for py in 0..32_u32 {
        for px in 0..32_u32 {
            let x = 1.0 + ((f64::from(px) + 0.5) / 32.0 * 2.0 - 1.0) * 0.8;
            let y = -1.0 + (1.0 - (f64::from(py) + 0.5) / 32.0 * 2.0) * 0.8;
            let expected = map.colour(0.25 * x + 0.35 * (y + 2.0) + 0.3 * (2.5 - 1.0));
            let got = image.pixel(px, py).unwrap();
            for c in 0..3 {
                assert!(
                    got[c].abs_diff(expected[c]) <= 2,
                    "({px},{py}) ch {c}: got {} expected {}",
                    got[c],
                    expected[c]
                );
            }
        }
    }

    let ax = Actor::slice(&grid, Axis::X, 0.5, &map).unwrap();
    let ay = Actor::slice(&grid, Axis::Y, -0.5, &map).unwrap();
    let vx = View {
        focal: [0.5, -1.0, 3.0],
        position: [5.0, -1.0, 3.0],
        up: [0.0, 0.0, 1.0],
        scale: 2.0,
    };
    let vy = View {
        focal: [1.0, -0.5, 3.0],
        position: [1.0, 5.0, 3.0],
        up: [0.0, 0.0, 1.0],
        scale: 2.0,
    };
    let ix = draw_actors(vx, [0, 0, 0], vec![ax], 16, 16);
    let iy = draw_actors(vy, [0, 0, 0], vec![ay], 16, 16);
    assert!(ix.pixels().as_chunks::<4>().0.iter().any(|p| p[0] > 0));
    assert!(iy.pixels().as_chunks::<4>().0.iter().any(|p| p[0] > 0));
}

#[test]
fn a_colour_map_colours_linearly_between_its_points_and_clamps() {
    let points = vec![(0.0, [0, 0, 0]), (0.25, [100, 200, 40]), (1.0, [255, 0, 255])];
    let map = ColourMap::new(points, [10.0, 30.0], [1, 2, 3]).unwrap();
    assert_eq!(map.colour(10.0), [0, 0, 0]);
    assert_eq!(map.colour(12.0), [40, 80, 16]); // 0.4 of the first span
    assert_eq!(map.colour(15.0), [100, 200, 40]);
    // A third of the second span: 151.67, 133.33, 111.67.
    assert_eq!(map.colour(20.0), [152, 133, 112]);
    assert_eq!(map.colour(30.0), [255, 0, 255]);
    // Outside the range, the nearer end, as vtkColorTransferFunction clamps (ADR-0025).
    assert_eq!(map.colour(9.0), [0, 0, 0]);
    assert_eq!(map.colour(f64::NEG_INFINITY), [0, 0, 0]);
    assert_eq!(map.colour(1e300), [255, 0, 255]);
    assert_eq!(map.colour(f64::NAN), [1, 2, 3]);
    // Half of 0 to 1 is rounded up, and of 2 to 1 too.
    let half = ColourMap::new(vec![(0.0, [0, 2, 9]), (1.0, [1, 1, 9])], [0.0, 1.0], [0; 3]);
    assert_eq!(half.unwrap().colour(0.5), [1, 2, 9]);
}

#[test]
fn a_colour_map_refuses_fractions_and_ranges_by_value() {
    let c = [0; 3];
    let map = |fractions: &[f64], range: [f64; 2]| {
        ColourMap::new(fractions.iter().map(|&f| (f, c)).collect(), range, c).map(|_| ())
    };
    for fractions in
        [&[0.0][..], &[], &[0.1, 1.0], &[0.0, 0.9], &[0.0, 0.5, 0.5, 1.0], &[0.0, 0.6, 0.4, 1.0]]
    {
        assert_eq!(map(fractions, [0.0, 1.0]), Err(Error::ColourPoints(fractions.to_vec())));
    }
    assert!(matches!(map(&[0.0, f64::NAN, 1.0], [0.0, 1.0]), Err(Error::ColourPoints(_))));
    for [low, high] in
        [[1.0, 1.0], [2.0, 1.0], [f64::NAN, 1.0], [-1e308, 1e308], [0.0, f64::INFINITY]]
    {
        let refused = map(&[0.0, 1.0], [low, high]).unwrap_err();
        assert!(matches!(refused, Error::ColourRange { .. }), "{low} {high}: {refused:?}");
    }
    assert_eq!(map(&[0.0, 1.0], [-1e307, 1e307]), Ok(()));
}

/// The scenes held to golden images (ADR-0024, ADR-0025): the computed check's, by name,
/// and two of slices, a grid's and the blocks', cut on each axis and seen obliquely.
fn golden_scenes() -> Vec<(&'static str, View, [u8; 3], Vec<Actor>)> {
    let mut scenes: Vec<_> = triangle_scenes()
        .into_iter()
        .map(|(name, view, background, parts)| (name, view, background, actors(&parts)))
        .collect();
    let map = test_map();
    let slices = |data: &DataObject, planes: [f64; 3]| -> Vec<Actor> {
        AXES.iter()
            .zip(planes)
            .map(|(&axis, at)| Actor::slice(data, axis, at, &map).unwrap())
            .collect()
    };
    let view = |focal: [f64; 3]| View {
        focal,
        position: [focal[0] + 5.0, focal[1] - 4.0, focal[2] + 3.0],
        up: [0.0, 0.0, 1.0],
        scale: 3.0,
    };
    let grid = grid_a();
    scenes.push((
        "slice-grid",
        view([0.25, 1.0, 1.75]),
        [10, 20, 30],
        slices(&grid.data(), [0.0, 1.1, 2.0]),
    ));
    let (blocks, _) = blocks();
    scenes.push((
        "slice-blocks",
        view([2.0, 2.0, 1.0]),
        [10, 20, 30],
        slices(&blocks, [2.0, 2.0, 1.0]),
    ));
    scenes
}

/// The computed check's scenes of triangles.
fn triangle_scenes() -> Vec<(&'static str, View, [u8; 3], Vec<Part>)> {
    let positions = [[6.0, 4.0, 9.0], [-7.0, 3.0, -8.0], [1.0, 0.5, 1.5]];
    let mut scenes: Vec<_> = ["seeded-1", "seeded-2", "seeded-3"]
        .into_iter()
        .zip(positions)
        .zip(1..)
        .map(|((name, position), seed)| {
            let view = View { focal: [0.5, -0.25, 0.0], position, up: [0.1, 1.0, 0.2], scale: 5.0 };
            (name, view, [10, 20, 30], parts(seed, [0.0; 3], 4.0))
        })
        .collect();
    let far = [1.0e8, -3.0e8, 2.0e8];
    let position = [far[0] + 6.0, far[1] + 4.0, far[2] + 9.0];
    let view = View { focal: far, position, up: [0.0, 1.0, 0.0], scale: 5.0 };
    let parts = parts(7, far, 4.0).into_iter().map(|p| Part { f32: false, ..p }).collect();
    scenes.push(("far", view, [0, 0, 0], parts));
    scenes.push(("empty", view, [200, 100, 50], Vec::new()));
    scenes
}

/// Each scene is drawn as its golden image, as decoded pixels: every channel within 1, and
/// at most 0.5% of the pixels beyond that, those an edge's coverage can move (ADR-0024).
/// `VISKIT_BLESS_IMAGES=1` writes the golden images instead, to be looked at (T8).
#[test]
fn scenes_are_drawn_as_their_golden_images() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let bless = std::env::var("VISKIT_BLESS_IMAGES").is_ok_and(|v| v == "1");
    let mut failures = Vec::new();
    for (name, view, background, actors) in golden_scenes() {
        let image = draw_actors(view, background, actors, 256, 256);
        let path = data.join(format!("{name}.png"));
        if bless {
            std::fs::create_dir_all(&data).unwrap();
            png::write(&path, image.width(), image.height(), image.pixels());
        }
        let (width, height, golden) = png::read(&path);
        assert_eq!((width, height), (image.width(), image.height()), "{name}");
        let pixels = image.pixels().as_chunks::<4>().0.iter().zip(golden.as_chunks::<4>().0);
        let off: Vec<usize> = pixels
            .enumerate()
            .filter(|(_, (a, b))| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 1))
            .map(|(i, _)| i)
            .collect();
        if off.len() * 200 > golden.len() / 4 {
            let drawn = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.png"));
            png::write(&drawn, image.width(), image.height(), image.pixels());
            let first: Vec<_> = off.iter().take(5).map(|i| (i % 256, i / 256)).collect();
            failures.push(format!(
                "{name}: {} pixels off, first {first:?}, drawn {}",
                off.len(),
                drawn.display()
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Every golden image, this file's and `isosurface.rs`'s, by name.
fn golden_paths() -> Vec<PathBuf> {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let entries = std::fs::read_dir(&data).unwrap().map(|e| e.unwrap().path());
    let mut paths: Vec<PathBuf> =
        entries.filter(|p| p.extension().is_some_and(|e| e == "png")).collect();
    paths.sort();
    let names = golden_scenes().len();
    assert!(paths.len() > names, "{} images for {names} scenes and the isosurfaces'", paths.len());
    paths
}

#[test]
fn the_png_crc_is_the_specification_s() {
    // Python's zlib.crc32, the same CRC, gives these (run on 2026-11-13).
    assert_eq!(png::crc32(b"IEND"), 0xAE42_6082);
    assert_eq!(png::crc32(b"123456789"), 0xCBF4_3926);
}

#[test]
fn a_png_is_read_back_as_written_and_a_wrong_crc_refused() {
    let pixels: Vec<u8> = (0..5 * 3 * 4).map(|i| u8::try_from(i * 7 % 256).unwrap()).collect();
    let mut bytes = png::encode(5, 3, &pixels);
    assert_eq!(png::decode(&bytes), Ok((5, 3, pixels)));
    let last = bytes.len() - 13; // the IDAT's last byte, before its CRC and IEND
    bytes[last] ^= 1;
    assert_eq!(png::decode(&bytes), Err("the CRC of \"IDAT\" is wrong".to_owned()));
}

/// VTK's PNG reader reads each golden image to the pixels the test's reader gives
/// (ADR-0024, TESTING.md T13). The gate runs this with `--ignored`.
#[test]
#[ignore = "needs VTK's Python"]
fn oracle_golden_images_are_read_by_vtk_as_written() {
    const READ: &str = r#"
import sys, vtk
failed = []
def note(caller, event): failed.append(event)
for path in sys.argv[1:]:
    reader = vtk.vtkPNGReader()
    reader.AddObserver("ErrorEvent", note)
    reader.AddObserver("WarningEvent", note)
    reader.GetExecutive().AddObserver("ErrorEvent", note)
    reader.SetFileName(path)
    reader.Update()
    image = reader.GetOutput()
    scalars = image.GetPointData().GetScalars()
    if failed or scalars is None:
        sys.exit(f"{path}: {failed}")
    width, height, _ = image.GetDimensions()
    data = bytes(scalars.GetValue(i) for i in range(scalars.GetNumberOfValues()))
    rows = [data[r * 4 * width:(r + 1) * 4 * width] for r in range(height)]
    print(width, height, scalars.GetNumberOfComponents(), b"".join(reversed(rows)).hex())
"#;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap().to_path_buf();
    let paths = golden_paths();
    let read = Command::new(root.join("out/vtk-venv/bin/python"))
        .args(["-I", "-c", READ])
        .args(&paths)
        .output()
        .expect("VTK's Python, installed as TESTING.md §3 says");
    let stdout = String::from_utf8(read.stdout).unwrap();
    assert!(read.status.success(), "{stdout}{}", String::from_utf8_lossy(&read.stderr));
    let expected: Vec<String> = paths
        .iter()
        .map(|path| {
            let (width, height, pixels) = png::read(path);
            let hex: String = pixels.iter().map(|b| format!("{b:02x}")).collect();
            format!("{width} {height} 4 {hex}")
        })
        .collect();
    assert_eq!(stdout.lines().collect::<Vec<_>>(), expected);
}
