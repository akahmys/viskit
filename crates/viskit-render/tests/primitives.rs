//! Integration and Image-tier tests for lines, points and translucent rendering (ADR-0044).

use std::sync::Arc;

use viskit_core::{Array, Attribute, Attributes, CellArray, DataArray, Points, PolyData};
use viskit_render::{Actor, Camera, ColourMap, Error, Renderer, Scene};

const CHANNEL_TOL: u8 = 2;

fn make_points(coords: &[[f64; 3]]) -> Points {
    let flat: Vec<f64> = coords.iter().flat_map(|c| *c).collect();
    Points::new(DataArray::F64(Arc::from(flat))).expect("points")
}

fn front_camera() -> Camera {
    Camera::parallel([0.0, 0.0, 0.0], [0.0, 0.0, 10.0], [0.0, 1.0, 0.0], 1.0).expect("camera")
}

fn quad_poly(z: f64) -> PolyData {
    let coords = [[-0.5, -0.5, z], [0.5, -0.5, z], [0.5, 0.5, z], [-0.5, 0.5, z]];
    let polys = CellArray::new(Arc::from([0, 3, 6]), Arc::from([0, 1, 2, 0, 2, 3])).expect("polys");
    PolyData::new(
        make_points(&coords),
        CellArray::empty(),
        CellArray::empty(),
        polys,
        CellArray::empty(),
    )
    .expect("poly")
}

#[test]
fn rejects_invalid_primitive_size_and_opacity() {
    let line_poly = PolyData::new(
        make_points(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]),
        CellArray::new(Arc::from([0, 1]), Arc::from([0])).expect("verts"),
        CellArray::new(Arc::from([0, 2]), Arc::from([0, 1])).expect("lines"),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("poly");

    assert!(matches!(Actor::lines(&line_poly, [255, 0, 0], 0.0), Err(Error::ParallelScale(_))));
    assert!(matches!(
        Actor::points(&line_poly, [255, 0, 0], f64::NAN),
        Err(Error::ParallelScale(_))
    ));
    let actor = Actor::lines(&line_poly, [255, 0, 0], 2.0).expect("lines");
    assert!(matches!(actor.clone().opacity(-0.1), Err(Error::ParallelScale(_))));
    assert!(matches!(actor.clone().opacity(1.5), Err(Error::ParallelScale(_))));
    assert!(matches!(actor.opacity(f64::NAN), Err(Error::ParallelScale(_))));
}

#[test]
fn renders_line_segment_and_point_marker_at_expected_pixels() {
    let renderer = Renderer::headless().expect("headless");
    let poly = PolyData::new(
        make_points(&[[-0.8, 0.0, 0.0], [0.8, 0.0, 0.0], [0.0, 0.5, 0.0]]),
        CellArray::new(Arc::from([0, 1]), Arc::from([2])).expect("verts"),
        CellArray::new(Arc::from([0, 2]), Arc::from([0, 1])).expect("lines"),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("poly");

    let mut scene = Scene::new(front_camera(), [10, 20, 30]);
    scene.add(Actor::lines(&poly, [240, 40, 20], 6.0).expect("lines"));
    scene.add(Actor::points(&poly, [20, 220, 60], 8.0).expect("points"));

    let image = renderer.draw(&scene, 64, 64).expect("draw");
    // Centre (32, 32) lies on y = 0 line segment.
    assert_eq!(image.pixel(32, 32), Some([240, 40, 20, 255]));
    // Point at y = +0.5 maps to row 16 (since y = +1 is row 0, y = 0 is row 32).
    assert_eq!(image.pixel(32, 16), Some([20, 220, 60, 255]));
    // Corner (2, 2) is background.
    assert_eq!(image.pixel(2, 2), Some([10, 20, 30, 255]));
}

#[test]
fn renders_scalar_coloured_lines_and_points() {
    let renderer = Renderer::headless().expect("headless");
    let mut point_data = Attributes::new();
    let idx =
        point_data.push(Array::new("s", 1, DataArray::F64(Arc::from([0.0, 1.0, 1.0]))).expect("s"));
    point_data.set_active(Attribute::Scalars, idx).expect("active");

    let poly = PolyData::new(
        make_points(&[[-0.8, 0.0, 0.0], [0.8, 0.0, 0.0], [0.0, 0.5, 0.0]]),
        CellArray::new(Arc::from([0, 1]), Arc::from([2])).expect("verts"),
        CellArray::new(Arc::from([0, 2]), Arc::from([0, 1])).expect("lines"),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("poly")
    .with_point_data(point_data)
    .expect("point data");

    let map = ColourMap::grayscale([0.0, 1.0], [255, 0, 255]).expect("map");
    let mut scene = Scene::new(front_camera(), [10, 20, 30]);
    scene.add(Actor::lines_scalars(&poly, &map, 6.0).expect("lines"));
    scene.add(Actor::points_scalars(&poly, &map, 8.0).expect("points"));

    let image = renderer.draw(&scene, 64, 64).expect("draw");
    // Midpoint of line has scalar 0.5 -> grayscale ~128.
    let mid = image.pixel(32, 32).expect("mid");
    assert!(mid[0].abs_diff(128) <= CHANNEL_TOL);
    // Point has scalar 1.0 -> grayscale 255.
    assert_eq!(image.pixel(32, 16), Some([255, 255, 255, 255]));
}

#[test]
fn renders_translucent_quad_blended_over_opaque_quad() {
    let renderer = Renderer::headless().expect("headless");
    let back = quad_poly(0.0);
    let front = quad_poly(1.0);

    let mut scene = Scene::new(front_camera(), [0, 0, 0]);
    scene.add(Actor::new(&back, [0, 0, 200]).expect("back"));
    scene.add(Actor::new(&front, [200, 0, 0]).expect("front").opacity(0.5).expect("opacity"));

    let image = renderer.draw(&scene, 64, 64).expect("draw");
    let center = image.pixel(32, 32).expect("center");
    // Alpha = 128/255 (~0.502): R ≈ 100, G = 0, B ≈ 100.
    assert!(center[0].abs_diff(100) <= CHANNEL_TOL, "got {center:?}");
    assert_eq!(center[1], 0);
    assert!(center[2].abs_diff(100) <= CHANNEL_TOL, "got {center:?}");
}

#[test]
fn translucent_quads_sort_back_to_front_regardless_of_insertion_order() {
    let renderer = Renderer::headless().expect("headless");
    let back = quad_poly(0.0);
    let front = quad_poly(1.0);

    let mut s1 = Scene::new(front_camera(), [0, 0, 0]);
    s1.add(Actor::new(&back, [0, 0, 200]).expect("back").opacity(0.5).expect("op"));
    s1.add(Actor::new(&front, [200, 0, 0]).expect("front").opacity(0.5).expect("op"));

    let mut s2 = Scene::new(front_camera(), [0, 0, 0]);
    s2.add(Actor::new(&front, [200, 0, 0]).expect("front").opacity(0.5).expect("op"));
    s2.add(Actor::new(&back, [0, 0, 200]).expect("back").opacity(0.5).expect("op"));

    let img1 = renderer.draw(&s1, 32, 32).expect("draw1");
    let img2 = renderer.draw(&s2, 32, 32).expect("draw2");
    assert_eq!(img1.pixel(16, 16), img2.pixel(16, 16));
    // Back (blue 200 * 0.5 = 100) then front (red 200 * 0.5 + 100 * 0.5): R ≈ 100, B ≈ 50.
    let px = img1.pixel(16, 16).expect("px");
    assert!(px[0].abs_diff(100) <= CHANNEL_TOL, "got {px:?}");
    assert!(px[2].abs_diff(50) <= CHANNEL_TOL, "got {px:?}");
}

fn check_two_cell_scalar_lines(renderer: &Renderer, map: &ColourMap) {
    let mut cd2 = Attributes::new();
    let ci2 =
        cd2.push(Array::new("cs", 1, DataArray::F64(Arc::from([0.0, 0.25, 1.0]))).expect("cs"));
    cd2.set_active(Attribute::Scalars, ci2).expect("active");
    let poly2 = PolyData::new(
        make_points(&[[-0.8, -0.4, 0.0], [0.8, -0.4, 0.0], [-0.8, 0.4, 0.0], [0.8, 0.4, 0.0]]),
        CellArray::new(Arc::from([0, 1]), Arc::from([0])).expect("v"),
        CellArray::new(Arc::from([0, 2, 4]), Arc::from([0, 1, 2, 3])).expect("l"),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("poly2")
    .with_cell_data(cd2)
    .expect("cd2");
    let mut s2 = Scene::new(front_camera(), [10, 20, 30]);
    s2.add(Actor::lines_scalars(&poly2, map, 4.0).expect("lines2"));
    let img2 = renderer.draw(&s2, 64, 64).expect("draw2");
    assert_eq!(img2.pixel(32, 19), Some([255, 255, 255, 255]));
    let bot = img2.pixel(32, 45).expect("bot");
    assert!(bot[0].abs_diff(64) <= CHANNEL_TOL, "got {bot:?}");
}

#[test]
fn cell_scalars_opacity_zero_non_finite_and_perspective_lines_points() {
    let renderer = Renderer::headless().expect("headless");
    let bad = PolyData::new(
        make_points(&[[0.0, 0.0, f64::NAN], [1.0, 0.0, 0.0]]),
        CellArray::new(Arc::from([0, 1]), Arc::from([0])).expect("v"),
        CellArray::new(Arc::from([0, 2]), Arc::from([0, 1])).expect("l"),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("bad");
    assert!(matches!(Actor::lines(&bad, [255, 0, 0], 2.0), Err(Error::PointNotFinite(0))));
    assert!(matches!(Actor::points(&bad, [255, 0, 0], 2.0), Err(Error::PointNotFinite(0))));

    let mut cell_data = Attributes::new();
    let ci =
        cell_data.push(Array::new("cs", 1, DataArray::F64(Arc::from([0.0, 1.0]))).expect("cs"));
    cell_data.set_active(Attribute::Scalars, ci).expect("active");
    let poly = PolyData::new(
        make_points(&[[-0.6, -0.3, 0.0], [0.6, 0.3, 0.0], [0.0, 0.5, 0.0]]),
        CellArray::new(Arc::from([0, 1]), Arc::from([2])).expect("v"),
        CellArray::new(Arc::from([0, 2]), Arc::from([0, 1])).expect("l"),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("poly")
    .with_cell_data(cell_data)
    .expect("cell data");

    let map = ColourMap::grayscale([0.0, 1.0], [255, 0, 255]).expect("map");
    let persp = Camera::perspective(
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 3.0],
        [0.0, 1.0, 0.0],
        std::f64::consts::FRAC_PI_3,
    )
    .expect("persp");
    let mut scene = Scene::new(persp, [10, 20, 30]);
    scene.add(Actor::lines_scalars(&poly, &map, 6.0).expect("lines"));
    scene.add(Actor::points_scalars(&poly, &map, 8.0).expect("points"));
    scene.add(Actor::new(&quad_poly(0.5), [255, 0, 0]).expect("q").opacity(0.0).expect("op"));
    let img = renderer.draw(&scene, 80, 40).expect("draw");
    assert_eq!(img.pixel(40, 20), Some([255, 255, 255, 255]));
    assert_eq!(img.pixel(40, 5), Some([10, 20, 30, 255]));
    assert_eq!(img.pixel(40, 35), Some([10, 20, 30, 255]));
    check_two_cell_scalar_lines(&renderer, &map);
}

#[test]
fn diagonal_line_width_and_point_size_match_f64_reference_pixels() {
    let renderer = Renderer::headless().expect("headless");
    // Diagonal segment from (-0.5, -0.5) to (0.5, 0.5) in an asymmetric 80x40 image, width 6px.
    let poly = PolyData::new(
        make_points(&[[-0.5, -0.5, 0.0], [0.5, 0.5, 0.0]]),
        CellArray::empty(),
        CellArray::new(Arc::from([0, 2]), Arc::from([0, 1])).expect("l"),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("poly");
    let mut scene = Scene::new(front_camera(), [0, 0, 0]);
    scene.add(Actor::lines(&poly, [200, 100, 50], 6.0).expect("lines"));
    let img = renderer.draw(&scene, 80, 40).expect("draw");
    // Endpoints in pixel coords (origin top-left):
    // aspect = 2.0, parallel_scale = 1.0 => ndc_x = x / 2.0, ndc_y = y.
    // a = (-0.25, -0.5) -> px = (30, 30); b = (0.25, 0.5) -> px = (50, 10).
    // Segment direction = (20, -20), length = 20*sqrt(2).
    // Check pixels at exact perpendicular offset 1px (inside 3px half-width) and 5px (outside).
    assert_eq!(img.pixel(40, 20), Some([200, 100, 50, 255]));
    assert_eq!(img.pixel(39, 19), Some([200, 100, 50, 255]));
    assert_eq!(img.pixel(41, 21), Some([200, 100, 50, 255]));
    assert_eq!(img.pixel(35, 15), Some([0, 0, 0, 255]));
    assert_eq!(img.pixel(45, 25), Some([0, 0, 0, 255]));
}

#[test]
fn smooth_vertex_normals_shade_lit_triangles_per_corner() {
    let renderer = Renderer::headless().expect("headless");
    // Flat XY quad whose left corners have normal (1, 0, 0) (dot with +Z = 0 -> ambient 0.2)
    // and right corners have normal (0, 0, 1) (dot with +Z = 1 -> full 1.0).
    let mut pd = Attributes::new();
    let ni = pd.push(
        Array::new(
            "Normals",
            3,
            DataArray::F32(Arc::from([
                1.0, 0.0, 0.0, // left-bottom
                0.0, 0.0, 1.0, // right-bottom
                0.0, 0.0, 1.0, // right-top
                1.0, 0.0, 0.0, // left-top
            ])),
        )
        .expect("normals"),
    );
    pd.set_active(Attribute::Normals, ni).expect("active normals");
    let poly = quad_poly(0.0).with_point_data(pd).expect("pd");

    let mut scene = Scene::new(front_camera(), [0, 0, 0]);
    scene.add(Actor::new(&poly, [200, 200, 200]).expect("actor").lit(true));
    let img = renderer.draw(&scene, 64, 64).expect("draw");
    // Left side inside quad (x=18, y=32) is much darker than right side (x=46, y=32).
    let left = img.pixel(18, 32).expect("left")[0];
    let right = img.pixel(46, 32).expect("right")[0];
    assert!(left < 90, "expected dark left from grazing normal, got {left}");
    assert!(right > 150, "expected bright right from facing normal, got {right}");
}
