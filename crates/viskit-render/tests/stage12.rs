//! Stage 12 GPU and CPU tests: overlays, oblique slice, lighting/materials/transforms, DVR,
//! textures and picking (ADR-0047).

use std::sync::Arc;

use viskit_core::{
    Array, Attribute, Attributes, CellArray, DataArray, DataObject, ImageData, Points, PolyData,
};
use viskit_render::{
    Actor, AxesOverlay, Camera, ColourMap, Light, Material, Renderer, ScalarBar, Scene, Texture,
    TransferFunction,
};

const POS_TOL: f64 = 1e-6;

fn make_points(coords: &[[f64; 3]]) -> Points {
    let flat: Vec<f64> = coords.iter().flat_map(|c| *c).collect();
    Points::new(DataArray::F64(Arc::from(flat))).expect("points")
}

fn front_camera() -> Camera {
    Camera::parallel([0.0, 0.0, 0.0], [0.0, 0.0, 10.0], [0.0, 1.0, 0.0], 2.0).expect("cam")
}

fn unit_quad() -> PolyData {
    let coords = [[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0], [0.5, 0.5, 0.0], [-0.5, 0.5, 0.0]];
    let polys = CellArray::new(Arc::from([0, 3, 6]), Arc::from([0, 1, 2, 0, 2, 3])).expect("p");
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
fn scalar_bar_and_axes_overlay_draw_onto_image() {
    let renderer = Renderer::headless().expect("headless");
    let map = ColourMap::viridis([0.0, 10.0], [0, 0, 0]).expect("map");
    let mut scene = Scene::new(front_camera(), [0, 0, 0]);
    scene.set_scalar_bar(ScalarBar::new(map));
    scene.set_axes_overlay(AxesOverlay::new());
    let img = renderer.draw(&scene, 128, 128).expect("draw");
    // Right margin colour bar is non-black; bottom-left axes indicator has red X axis pixels.
    let bar_non_black = (100..124).any(|x| img.pixel(x, 64) != Some([0, 0, 0, 255]));
    assert!(bar_non_black, "expected scalar bar pixels on right margin");
    let axes_red = (36..62).any(|x| img.pixel(x, 128 - 36).is_some_and(|p| p[0] > 180));
    assert!(axes_red, "expected red X-axis pixels in lower-left corner");
}

#[test]
fn oblique_slice_cuts_3d_image_and_renders_non_background() {
    let renderer = Renderer::headless().expect("headless");
    let vals: Vec<f64> = (0..27).map(|i| f64::from(i) / 26.0).collect();
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("s", 1, DataArray::F64(Arc::from(vals))).expect("s"));
    pd.set_active(Attribute::Scalars, si).expect("active");
    let img = ImageData::new([3, 3, 3], [-1.0, -1.0, -1.0], [1.0, 1.0, 1.0])
        .expect("img")
        .with_point_data(pd)
        .expect("pd");
    let map = ColourMap::plasma([0.0, 1.0], [0, 0, 0]).expect("map");
    let actor = Actor::oblique_slice(&DataObject::Image(img), [0.0; 3], [1.0, 1.0, 1.0], &map)
        .expect("oblique");
    let mut scene = Scene::new(front_camera(), [0, 0, 0]);
    scene.add(actor);
    let out = renderer.draw(&scene, 64, 64).expect("draw");
    assert_ne!(out.pixel(32, 32), Some([0, 0, 0, 255]));
}

#[test]
fn lights_material_transform_and_cpu_picking() {
    let renderer = Renderer::headless().expect("headless");
    let shift =
        [[1.0, 0.0, 0.0, 0.5], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    let mat = Material::new(0.1, 0.7, 0.2, 16.0).expect("mat");
    let actor = Actor::new(&unit_quad(), [200, 100, 50])
        .expect("actor")
        .lit(true)
        .material(mat)
        .transform(shift)
        .expect("tf");
    let mut scene = Scene::new(front_camera(), [0, 0, 0]);
    scene.add_light(Light::directional([0.0, 0.0, 1.0], [1.0, 1.0, 1.0], 1.0).expect("light"));
    scene.add(actor);

    let img = renderer.draw(&scene, 64, 64).expect("draw");
    // Shifted quad center is at x = +0.5 -> pixel x ≈ 40.
    let px = img.pixel(40, 32).expect("px");
    assert!(px[0] > 150, "expected lit pixel, got {px:?}");

    // CPU raycast pick hits actor 0 at world z = 0.0.
    let hit = scene.pick(64, 64, 40.0, 32.0).expect("pick hit");
    assert_eq!(hit.actor_index, 0);
    assert!(hit.world_position[2].abs() < POS_TOL);
    assert!(scene.pick(64, 64, 2.0, 2.0).is_none());
}

#[test]
fn textured_actor_samples_tcoords_and_dvr_volume_renders() {
    let renderer = Renderer::headless().expect("headless");
    // 2x2 texture: top-left red, top-right green, bottom-left blue, bottom-right white.
    let tex = Texture::new(
        2,
        2,
        vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255],
    )
    .expect("tex");
    let mut pd = Attributes::new();
    let ti = pd.push(
        Array::new("uv", 2, DataArray::F32(Arc::from([0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0])))
            .expect("uv"),
    );
    pd.set_active(Attribute::TCoords, ti).expect("tcoords");
    let poly = unit_quad().with_point_data(pd).expect("pd");
    let mut s_tex = Scene::new(front_camera(), [0, 0, 0]);
    s_tex.add(Actor::textured(&poly, &tex).expect("textured"));
    let img_tex = renderer.draw(&s_tex, 64, 64).expect("draw tex");
    assert_ne!(img_tex.pixel(32, 32), Some([0, 0, 0, 255]));

    // Direct Volume Rendering on a 3x3x3 ImageData with constant scalar 1.0.
    let mut vpd = Attributes::new();
    let si = vpd.push(Array::new("s", 1, DataArray::F32(Arc::from([1.0_f32; 27]))).expect("s"));
    vpd.set_active(Attribute::Scalars, si).expect("scal");
    let vol_img = ImageData::new([3, 3, 3], [-1.0, -1.0, -1.0], [1.0, 1.0, 1.0])
        .expect("vimg")
        .with_point_data(vpd)
        .expect("pd");
    let map = ColourMap::coolwarm([0.0, 1.0], [0, 0, 0]).expect("map");
    let tf = TransferFunction::new(map, vec![(0.0, 0.0), (1.0, 0.8)]).expect("tf");
    let mut s_vol = Scene::new(front_camera(), [0, 0, 0]);
    s_vol.add(Actor::volume(&DataObject::Image(vol_img), &tf, 0.2).expect("vol"));
    let img_vol = renderer.draw(&s_vol, 64, 64).expect("draw vol");
    assert_ne!(img_vol.pixel(32, 32), Some([0, 0, 0, 255]));
    assert_eq!(img_vol.pixel(2, 2), Some([0, 0, 0, 255]));
}
