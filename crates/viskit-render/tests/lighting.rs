//! Unit-level and Image-tier reference tests for `Light`, `Material`, Blinn-Phong shading,
//! and CPU raycast picking (ADR-0047).

use std::sync::Arc;

use viskit_core::{CellArray, DataArray, Points, PolyData};
use viskit_render::{Actor, Camera, Error, Light, Material, Renderer, Scene};

const POS_TOL: f64 = 1e-9;
const CHANNEL_TOL: u8 = 1;

fn make_tri(coords: [[f64; 3]; 3]) -> PolyData {
    let flat: Vec<f64> = coords.iter().flat_map(|c| *c).collect();
    let pts = Points::new(DataArray::F64(Arc::from(flat))).expect("points");
    let polys = CellArray::new(Arc::from([0, 3]), Arc::from([0, 1, 2])).expect("polys");
    PolyData::new(pts, CellArray::empty(), CellArray::empty(), polys, CellArray::empty())
        .expect("poly")
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let len = dot(v, v).sqrt();
    [v[0] / len, v[1] / len, v[2] / len]
}

fn camera_frame(
    focal: [f64; 3],
    pos: [f64; 3],
    view_up: [f64; 3],
) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let fwd = unit(sub(focal, pos));
    let right = unit(cross(fwd, view_up));
    let up = cross(right, fwd);
    (right, up, fwd)
}

#[test]
fn light_and_material_validate_every_argument_and_boundary() {
    // Light::directional non-finite checks.
    assert_eq!(
        Light::directional([f64::NAN, 0.0, 1.0], [0.5, 0.5, 0.5], 1.0),
        Err(Error::CameraNotFinite)
    );
    assert_eq!(
        Light::directional([0.0, 0.0, 1.0], [0.5, f64::INFINITY, 0.5], 1.0),
        Err(Error::CameraNotFinite)
    );
    assert_eq!(
        Light::directional([0.0, 0.0, 1.0], [0.5, 0.5, 0.5], f64::NEG_INFINITY),
        Err(Error::CameraNotFinite)
    );
    // Zero direction.
    assert_eq!(Light::directional([0.0, 0.0, 0.0], [1.0, 1.0, 1.0], 1.0), Err(Error::NoDirection));
    // Negative intensity and out-of-range colour.
    assert!(matches!(
        Light::directional([0.0, 0.0, 1.0], [0.5, 0.5, 0.5], -0.01),
        Err(Error::ParallelScale(_))
    ));
    assert!(matches!(
        Light::directional([0.0, 0.0, 1.0], [-0.1, 0.5, 0.5], 1.0),
        Err(Error::ParallelScale(_))
    ));
    assert!(matches!(
        Light::directional([0.0, 0.0, 1.0], [0.5, 1.1, 0.5], 1.0),
        Err(Error::ParallelScale(_))
    ));
    // Boundary valid values: intensity == 0.0 and colour at 0.0 / 1.0.
    assert!(Light::directional([1.0, 2.0, 3.0], [0.0, 1.0, 0.5], 0.0).is_ok());

    // Material::new invalid cases.
    assert!(matches!(Material::new(f64::NAN, 0.5, 0.2, 8.0), Err(Error::ParallelScale(_))));
    assert!(matches!(Material::new(0.1, f64::INFINITY, 0.2, 8.0), Err(Error::ParallelScale(_))));
    assert!(matches!(Material::new(0.1, 0.5, f64::NAN, 8.0), Err(Error::ParallelScale(_))));
    assert!(matches!(Material::new(0.1, 0.5, 0.2, f64::NAN), Err(Error::ParallelScale(_))));
    assert!(matches!(Material::new(-0.01, 0.5, 0.2, 8.0), Err(Error::ParallelScale(_))));
    assert!(matches!(Material::new(0.1, -0.01, 0.2, 8.0), Err(Error::ParallelScale(_))));
    assert!(matches!(Material::new(0.1, 0.5, -0.01, 8.0), Err(Error::ParallelScale(_))));
    assert!(matches!(Material::new(0.1, 0.5, 0.2, 0.0), Err(Error::ParallelScale(_))));
    assert!(matches!(Material::new(0.1, 0.5, 0.2, -1.0), Err(Error::ParallelScale(_))));
    // Boundary valid values.
    assert!(Material::new(0.0, 0.0, 0.0, 0.5).is_ok());
}

fn ref_blinn_phong(
    base_rgb: [u8; 3],
    normal: [f64; 3],
    view_dir: [f64; 3],
    mat: (f64, f64, f64, f64),
    lights: &[([f64; 3], [f64; 3], f64)],
) -> [u8; 3] {
    let (ambient, diffuse, specular, shininess) = mat;
    let base = base_rgb.map(f64::from);
    let mut rgb = base.map(|b| b * ambient);
    let n = unit(normal);
    for &(dir, col, intensity) in lights {
        let l = unit(dir);
        let ndl = dot(n, l).abs();
        let diff = diffuse * ndl * intensity;
        let hv = [l[0] + view_dir[0], l[1] + view_dir[1], l[2] + view_dir[2]];
        let h = unit(hv);
        let spec = specular * dot(n, h).abs().powf(shininess) * intensity;
        for c in 0..3 {
            rgb[c] += (base[c] * diff + 255.0 * spec) * col[c];
        }
    }
    rgb.map(|c| {
        let v = c.clamp(0.0, 255.0).round();
        u8::try_from(format!("{v:.0}").parse::<u32>().expect("u8")).expect("u8")
    })
}

#[test]
fn blinn_phong_shading_matches_f64_reference_for_multiple_lights_and_tilted_normal() {
    let renderer = Renderer::headless().expect("headless");
    // Tilted camera so view_dir has three distinct non-zero components.
    let (focal, pos, view_up) = ([0.0, 0.0, 0.0], [3.0, 5.0, 7.0], [0.0, 1.0, 0.0]);
    let camera = Camera::parallel(focal, pos, view_up, 2.0).expect("cam");
    let (_, _, fwd) = camera_frame(focal, pos, view_up);
    let view_dir = [-fwd[0], -fwd[1], -fwd[2]];

    // Large tilted triangle centred on the origin with distinct non-zero normal components.
    let tri = [[-4.0, -3.0, 1.0], [5.0, -2.0, -1.0], [-1.0, 6.0, 2.0]];
    let normal = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
    let base_rgb = [40, 120, 200];
    let mat_params = (0.15, 0.55, 0.35, 6.0);
    let mat = Material::new(mat_params.0, mat_params.1, mat_params.2, mat_params.3).expect("mat");
    let light_specs =
        [([1.0, 2.0, 3.0], [0.9, 0.4, 0.2], 0.8), ([-2.0, 1.0, 1.5], [0.2, 0.7, 0.95], 0.6)];

    let mut scene = Scene::new(camera, [0, 0, 0]);
    for &(dir, col, intensity) in &light_specs {
        scene.add_light(Light::directional(dir, col, intensity).expect("light"));
    }
    scene.add(Actor::new(&make_tri(tri), base_rgb).expect("actor").lit(true).material(mat));

    let img = renderer.draw(&scene, 64, 64).expect("draw");
    let got = img.pixel(32, 32).expect("centre");
    let want = ref_blinn_phong(base_rgb, normal, view_dir, mat_params, &light_specs);
    for c in 0..3 {
        assert!(got[c].abs_diff(want[c]) <= CHANNEL_TOL, "channel {c}: got {got:?}, want {want:?}");
    }
}

fn check_pick_hit(
    scene: &Scene,
    size: [u32; 2],
    pixel: [f64; 2],
    ray_origin: [f64; 3],
    ray_dir: [f64; 3],
    tri: [[f64; 3]; 3],
) {
    let hit = scene.pick(size[0], size[1], pixel[0], pixel[1]).expect("expected pick hit");
    assert_eq!(hit.actor_index, 0);
    assert_eq!(hit.triangle_index, 0);
    let n = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
    let expected_t = dot(sub(tri[0], ray_origin), n) / dot(ray_dir, n);
    let expected_pos = [
        ray_origin[0] + ray_dir[0] * expected_t,
        ray_origin[1] + ray_dir[1] * expected_t,
        ray_origin[2] + ray_dir[2] * expected_t,
    ];
    assert!((hit.depth - expected_t).abs() < POS_TOL, "depth {} vs {expected_t}", hit.depth);
    for (c, &want) in expected_pos.iter().enumerate() {
        assert!(
            (hit.world_position[c] - want).abs() < POS_TOL,
            "pos[{c}]: {} vs {want}",
            hit.world_position[c]
        );
    }
}

#[test]
fn cpu_pick_computes_exact_oblique_parallel_and_perspective_rays() {
    let (focal, pos, view_up) = ([1.0, -2.0, 0.5], [4.0, 3.0, 8.0], [1.0, 4.0, 2.0]);
    let (right, up, fwd) = camera_frame(focal, pos, view_up);
    // Large tilted triangle crossing the camera view well in front of `pos`.
    let tri = [[-12.0, -14.0, -1.0], [15.0, -10.0, 2.0], [2.0, 16.0, -2.0]];
    let actor = Actor::new(&make_tri(tri), [200, 100, 50]).expect("actor");

    // Non-square viewport (160x100, aspect = 1.6) and off-centre pixel (37, 23).
    let (w, h, px, py) = (160_u32, 100_u32, 37.0_f64, 23.0_f64);
    let aspect = f64::from(w) / f64::from(h);
    let ndc_x = ((px + 0.5) / f64::from(w)) * 2.0 - 1.0;
    let ndc_y = 1.0 - ((py + 0.5) / f64::from(h)) * 2.0;

    // Parallel camera with non-unit scale = 3.5.
    let scale = 3.5;
    let par_cam = Camera::parallel(focal, pos, view_up, scale).expect("par");
    let mut par_scene = Scene::new(par_cam, [0, 0, 0]);
    par_scene.add(actor.clone());
    assert!(par_scene.pick(0, h, px, py).is_none());
    assert!(par_scene.pick(w, 0, px, py).is_none());
    let par_origin = [
        pos[0] + right[0] * (ndc_x * scale * aspect) + up[0] * (ndc_y * scale),
        pos[1] + right[1] * (ndc_x * scale * aspect) + up[1] * (ndc_y * scale),
        pos[2] + right[2] * (ndc_x * scale * aspect) + up[2] * (ndc_y * scale),
    ];
    check_pick_hit(&par_scene, [w, h], [px, py], par_origin, fwd, tri);

    // Perspective camera with non-unit tan(fov/2) (fov = 50 deg in radians).
    let fov_y = 50.0_f64.to_radians();
    let tan_half = (0.5 * fov_y).tan();
    let persp_cam = Camera::perspective(focal, pos, view_up, fov_y).expect("persp");
    let mut persp_scene = Scene::new(persp_cam, [0, 0, 0]);
    persp_scene.add(actor);
    let persp_dir = unit([
        fwd[0] + right[0] * (ndc_x * aspect * tan_half) + up[0] * (ndc_y * tan_half),
        fwd[1] + right[1] * (ndc_x * aspect * tan_half) + up[1] * (ndc_y * tan_half),
        fwd[2] + right[2] * (ndc_x * aspect * tan_half) + up[2] * (ndc_y * tan_half),
    ]);
    check_pick_hit(&persp_scene, [w, h], [px, py], pos, persp_dir, tri);
}

#[test]
fn ray_triangle_enforces_exact_barycentric_edges_and_non_unit_determinant() {
    // Right triangle in z = 0 with edges e1 = (3, 0, 0) and e2 = (0, 5, 0), so |det| = 15 != 1.
    // Parallel camera at (0, 0, 10) with scale = 8 on 160x160 maps pixel (px, py) directly to:
    //   x = ((px + 0.5)/160 * 2 - 1) * 8 = (px + 0.5) * 0.1 - 8
    //   y = (1 - (py + 0.5)/160 * 2) * 8 = 8 - (py + 0.5) * 0.1
    let tri = [[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [0.0, 5.0, 0.0]];
    let cam =
        Camera::parallel([0.0, 0.0, 0.0], [0.0, 0.0, 10.0], [0.0, 1.0, 0.0], 8.0).expect("cam");
    let mut scene = Scene::new(cam, [0, 0, 0]);
    scene.add(Actor::new(&make_tri(tri), [255, 255, 255]).expect("actor"));

    let pick_xy = |x: f64, y: f64| {
        let px = (x + 8.0) * 10.0 - 0.5;
        let py = (8.0 - y) * 10.0 - 0.5;
        scene.pick(160, 160, px, py)
    };

    // Interior point: u = 0.2, v = 0.3 -> (0.6, 1.5, 0.0), depth = 10.0.
    let hit = pick_xy(0.6, 1.5).expect("interior hit");
    assert!((hit.depth - 10.0).abs() < POS_TOL);
    assert!((hit.world_position[0] - 0.6).abs() < POS_TOL);
    assert!((hit.world_position[1] - 1.5).abs() < POS_TOL);

    // Exact boundary v == 0.0 (u = 0.5, v = 0.0 -> (1.5, 0.0)) must hit.
    assert!(pick_xy(1.5, 0.0).is_some(), "expected hit on v == 0 edge");
    // Exact boundary u + v == 1.0 (u = 0.5, v = 0.5 -> (1.5, 2.5)) must hit.
    assert!(pick_xy(1.5, 2.5).is_some(), "expected hit on u + v == 1 edge");

    // Outside v < 0 (u = 0.5, v = -0.2 -> (1.5, -1.0)) must miss.
    assert!(pick_xy(1.5, -1.0).is_none(), "expected miss for v < 0");
    // Outside u + v > 1 with u, v in (0, 1) and u * v < 1 (u = 0.7, v = 0.7 -> (2.1, 3.5)) must miss.
    assert!(pick_xy(2.1, 3.5).is_none(), "expected miss for u + v > 1");
    // Outside u < 0 (u = -0.2, v = 0.3 -> (-0.6, 1.5)) must miss.
    assert!(pick_xy(-0.6, 1.5).is_none(), "expected miss for u < 0");
    // Outside u > 1 (u = 1.2, v = 0.1 -> (3.6, 0.5)) must miss.
    assert!(pick_xy(3.6, 0.5).is_none(), "expected miss for u > 1");
}
