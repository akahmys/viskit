//! Targeted tests for `Actor::transform`, `Scene::pick` tie-breaking, perspective aspect
//! projection, smooth headlight and multi-light vertex-normal shading, translucent depth
//! sorting, and `Renderer::compute_gradient_magnitude` grid validation (ADR-0047, ADR-0048).

use std::sync::Arc;

use viskit_core::{
    Array, Attribute, Attributes, CellArray, DataArray, ImageData, Points, PolyData,
};
use viskit_render::{Actor, Camera, Error, Light, Material, Renderer, Scene};

const CHANNEL_TOL: u8 = 2;

fn poly_with_normals(coords: &[[f64; 3]], tris: &[i64], normals: &[[f64; 3]]) -> PolyData {
    let flat_pts: Vec<f64> = coords.iter().flat_map(|c| *c).collect();
    let flat_n: Vec<f64> = normals.iter().flat_map(|c| *c).collect();
    let n_tris = tris.len() / 3;
    let offsets: Vec<i64> = (0..=n_tris).map(|i| i64::try_from(i * 3).expect("off")).collect();
    let mut pd = Attributes::new();
    let ni = pd.push(Array::new("Normals", 3, DataArray::F64(Arc::from(flat_n))).expect("n"));
    pd.set_active(Attribute::Normals, ni).expect("active");
    PolyData::new(
        Points::new(DataArray::F64(Arc::from(flat_pts))).expect("pts"),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::new(Arc::from(offsets), Arc::from(tris)).expect("polys"),
        CellArray::empty(),
    )
    .expect("poly")
    .with_point_data(pd)
    .expect("pd")
}

#[test]
fn actor_transform_applies_full_affine_matrix_to_positions_and_normals() {
    let m = [
        [2.0, -3.0, 5.0, 7.0],
        [-4.0, 6.0, -2.0, 11.0],
        [3.0, 4.0, -5.0, -13.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let apply = |p: [f64; 3]| {
        [
            m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2] + m[0][3],
            m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2] + m[1][3],
            m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2] + m[2][3],
        ]
    };
    let apply_dir = |n: [f64; 3]| {
        [
            m[0][0] * n[0] + m[0][1] * n[1] + m[0][2] * n[2],
            m[1][0] * n[0] + m[1][1] * n[1] + m[1][2] * n[2],
            m[2][0] * n[0] + m[2][1] * n[1] + m[2][2] * n[2],
        ]
    };
    let coords = [[1.5, -2.5, 3.5], [-4.0, 2.0, -1.5], [2.5, 5.0, 4.5]];
    let normals = [[0.3, -0.5, 0.8], [-0.6, 0.4, 0.7], [0.2, 0.9, -0.4]];
    let src = poly_with_normals(&coords, &[0, 1, 2], &normals);
    let dst = poly_with_normals(&coords.map(apply), &[0, 1, 2], &normals.map(apply_dir));

    let actor = Actor::new(&src, [120, 140, 160]).expect("src");
    let expected = Actor::new(&dst, [120, 140, 160]).expect("dst");
    assert_eq!(actor.clone().transform(m), Ok(expected));

    let mut bad = m;
    bad[1][2] = f64::NAN;
    assert_eq!(actor.transform(bad), Err(Error::CameraNotFinite));
}

fn tri_poly(coords: [[f64; 3]; 3]) -> PolyData {
    let flat: Vec<f64> = coords.iter().flat_map(|c| *c).collect();
    PolyData::new(
        Points::new(DataArray::F64(Arc::from(flat))).expect("pts"),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::new(Arc::from([0, 3]), Arc::from([0, 1, 2])).expect("polys"),
        CellArray::empty(),
    )
    .expect("poly")
}

#[test]
fn scene_pick_selects_strictly_nearest_hit_and_keeps_first_on_equal_depth() {
    let cam =
        Camera::parallel([0.0, 0.0, 0.0], [0.0, 0.0, 10.0], [0.0, 1.0, 0.0], 2.0).expect("cam");
    let far = tri_poly([[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]]);
    let near = tri_poly([[-1.0, -1.0, 3.0], [1.0, -1.0, 3.0], [0.0, 1.0, 3.0]]);

    let mut scene = Scene::new(cam.clone(), [0, 0, 0]);
    scene.add(Actor::new(&far, [200, 0, 0]).expect("far"));
    scene.add(Actor::new(&near, [0, 200, 0]).expect("near"));
    let hit = scene.pick(64, 64, 32.0, 32.0).expect("hit");
    assert_eq!(hit.actor_index, 1);
    assert!((hit.depth - 7.0).abs() < 1e-9);

    // Equal depth: actor 0 must win over actor 1 (strict `<`, not `<=`).
    let mut tied = Scene::new(cam, [0, 0, 0]);
    tied.add(Actor::new(&far, [200, 0, 0]).expect("a0"));
    tied.add(Actor::new(&far, [0, 200, 0]).expect("a1"));
    let hit_tie = tied.pick(64, 64, 32.0, 32.0).expect("tie hit");
    assert_eq!(hit_tie.actor_index, 0);
}

#[test]
fn perspective_non_square_viewport_scales_x_by_aspect() {
    let renderer = Renderer::headless().expect("headless");
    let fov_y = 50.0_f64.to_radians();
    let tan_half = (0.5 * fov_y).tan();
    let persp = Camera::perspective([0.0, 0.0, 0.0], [0.0, 0.0, 5.0], [0.0, 1.0, 0.0], fov_y)
        .expect("persp");
    let q_pts = [[0.5, -1.0, 0.0], [2.5, -1.0, 0.0], [2.5, 1.0, 0.0], [0.5, 1.0, 0.0]];
    let q_flat: Vec<f64> = q_pts.iter().flat_map(|c| *c).collect();
    let quad = PolyData::new(
        Points::new(DataArray::F64(Arc::from(q_flat))).expect("pts"),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::new(Arc::from([0, 3, 6]), Arc::from([0, 1, 2, 0, 2, 3])).expect("polys"),
        CellArray::empty(),
    )
    .expect("quad");
    let mut s1 = Scene::new(persp, [10, 20, 30]);
    s1.add(Actor::new(&quad, [220, 180, 40]).expect("quad actor"));
    let img1 = renderer.draw(&s1, 160, 100).expect("draw1");
    let hy = 5.0 * tan_half;
    let x_left_px = ((0.5 / (hy * 1.6) + 1.0) * 0.5 * 160.0).round();
    let x_right_px = ((2.5 / (hy * 1.6) + 1.0) * 0.5 * 160.0).round();
    let xl = u32::try_from(format!("{x_left_px:.0}").parse::<i32>().expect("xl")).expect("u32");
    let xr = u32::try_from(format!("{x_right_px:.0}").parse::<i32>().expect("xr")).expect("u32");
    assert_eq!(img1.pixel(xl - 3, 50), Some([10, 20, 30, 255]));
    assert_eq!(img1.pixel(xl + 3, 50), Some([220, 180, 40, 255]));
    assert_eq!(img1.pixel(xr - 3, 50), Some([220, 180, 40, 255]));
    assert_eq!(img1.pixel(xr + 3, 50), Some([10, 20, 30, 255]));
}

#[test]
fn smooth_headlight_and_multitri_normals_shade_each_corner() {
    let renderer = Renderer::headless().expect("headless");
    let cam =
        Camera::parallel([0.0, 0.0, 0.0], [0.0, 0.0, 10.0], [0.0, 1.0, 0.0], 1.0).expect("cam");
    let n_half = [0.0, 0.75_f64.sqrt(), 0.5];
    let p_head = poly_with_normals(
        &[[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]],
        &[0, 1, 2],
        &[n_half; 3],
    );
    let mut s2 = Scene::new(cam.clone(), [0, 0, 0]);
    s2.add(Actor::new(&p_head, [100, 150, 200]).expect("head").lit(true));
    let img2 = renderer.draw(&s2, 32, 32).expect("draw2");
    let px2 = img2.pixel(16, 16).expect("px2");
    for (c, want) in [60_u8, 90, 120].into_iter().enumerate() {
        assert!(px2[c].abs_diff(want) <= CHANNEL_TOL, "headlight ch {c}: got {px2:?}");
    }

    let two_coords = [
        [-1.0, -1.0, 0.0],
        [-0.2, -1.0, 0.0],
        [-0.6, 1.0, 0.0],
        [0.1, -0.8, 0.0],
        [0.9, -0.8, 0.0],
        [0.5, 0.8, 0.0],
    ];
    let two_norms = [
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.75_f64.sqrt(), 0.5],
        [1.0, 0.0, 0.0],
    ];
    let p_two = poly_with_normals(&two_coords, &[0, 1, 2, 3, 4, 5], &two_norms);
    let mat = Material::new(0.0, 1.0, 0.0, 8.0).expect("mat");
    let mut s3 = Scene::new(cam, [0, 0, 0]);
    s3.add_light(Light::directional([0.0, 0.0, 1.0], [1.0, 1.0, 1.0], 1.0).expect("light"));
    s3.add(Actor::new(&p_two, [200, 200, 200]).expect("two").lit(true).material(mat));
    let img3 = renderer.draw(&s3, 64, 64).expect("draw3");
    let c3 = img3.pixel(38, 55).expect("c3")[0];
    let c4 = img3.pixel(58, 55).expect("c4")[0];
    let c5 = img3.pixel(48, 12).expect("c5")[0];
    assert!(c3 > 160, "expected bright corner 3, got {c3}");
    assert!((70..130).contains(&c4), "expected mid corner 4, got {c4}");
    assert!(c5 < 40, "expected dark corner 5, got {c5}");
}

#[test]
fn translucent_triangles_sort_by_sum_of_all_three_corner_depths() {
    let renderer = Renderer::headless().expect("headless");
    let cam =
        Camera::parallel([0.0, 0.0, 0.0], [0.0, 0.0, 20.0], [0.0, 1.0, 0.0], 1.0).expect("cam");
    // Camera is at z = 20 looking toward -z, so depth = 20 - z.
    // Each case has red (actor 0, closer: sum_a < sum_b) and blue (actor 1, farther).
    // Blending red (0.5) over blue (0.5) over black gives R > B; reversed gives B > R.
    let cases: [([f64; 3], [f64; 3]); 4] = [
        ([6.0, 2.0, 6.0], [3.0, 9.0, 3.0]),  // kills d0 - d1 + d2
        ([2.0, 9.0, 2.0], [5.0, 5.0, 4.0]),  // kills d0 + d1 - d2
        ([2.0, 6.0, 6.0], [10.0, 2.0, 3.0]), // kills d0 + d1 * d2
        ([6.0, 6.0, 2.0], [2.0, 3.0, 10.0]), // kills d0 * d1 + d2
    ];
    for (da, db) in cases {
        let ta = tri_poly([
            [-1.0, -1.0, 20.0 - da[0]],
            [1.0, -1.0, 20.0 - da[1]],
            [0.0, 1.0, 20.0 - da[2]],
        ]);
        let tb = tri_poly([
            [-1.0, -1.0, 20.0 - db[0]],
            [1.0, -1.0, 20.0 - db[1]],
            [0.0, 1.0, 20.0 - db[2]],
        ]);
        let mut scene = Scene::new(cam.clone(), [0, 0, 0]);
        scene.add(Actor::new(&ta, [220, 20, 20]).expect("a").opacity(0.5).expect("op"));
        scene.add(Actor::new(&tb, [20, 20, 220]).expect("b").opacity(0.5).expect("op"));
        let img = renderer.draw(&scene, 16, 16).expect("draw");
        let px = img.pixel(8, 8).expect("centre");
        assert!(
            px[0] > px[2],
            "expected closer red over farther blue for {da:?} vs {db:?}, got {px:?}"
        );
    }
}

#[test]
fn compute_gradient_magnitude_refuses_non_finite_origin_or_spacing() {
    let renderer = Renderer::headless().expect("headless");
    let make_img = |origin: [f64; 3], spacing: [f64; 3]| {
        let mut pd = Attributes::new();
        let si = pd.push(Array::new("s", 1, DataArray::F32(Arc::from([1.0_f32; 8]))).expect("s"));
        pd.set_active(Attribute::Scalars, si).expect("active");
        ImageData::new([2, 2, 2], origin, spacing).expect("img").with_point_data(pd).expect("pd")
    };
    let bad_origin = make_img([f64::NAN, 0.0, 0.0], [1.0; 3]);
    assert_eq!(renderer.compute_gradient_magnitude(&bad_origin), Err(Error::GridNotFinite));
    let bad_spacing = make_img([0.0; 3], [1.0, f64::INFINITY, 1.0]);
    assert_eq!(renderer.compute_gradient_magnitude(&bad_spacing), Err(Error::GridNotFinite));
}
