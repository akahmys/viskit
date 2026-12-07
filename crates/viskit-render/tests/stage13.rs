//! Stage 13 (`1.8.0`, ADR-0048) GPU tests: `SparseVolume` oblique slice & WebGPU compute gradient.

use std::sync::Arc;

use viskit_core::{
    Array, Attribute, Attributes, DataArray, DataObject, ImageData, LEAF_VALUES, SparseVolume,
};
use viskit_render::{Actor, Camera, ColourMap, Renderer, Scene};

fn make_sparse_ball() -> SparseVolume {
    let mut vals = Vec::with_capacity(LEAF_VALUES);
    for z in 0..8_u8 {
        for y in 0..8_u8 {
            for x in 0..8_u8 {
                let dx = f32::from(x) - 3.5;
                let dy = f32::from(y) - 3.5;
                let dz = f32::from(z) - 3.5;
                vals.push((dx * dx + dy * dy + dz * dz).sqrt() - 2.5);
            }
        }
    }
    SparseVolume::new(10.0, vec![[0, 0, 0]], Arc::from(vals), Vec::new()).expect("sparse ball")
}

fn make_linear_image() -> ImageData {
    let dims = [6_usize, 6, 6];
    let mut vals = Vec::with_capacity(216);
    for _z in 0..6_u8 {
        for y in 0..6_u8 {
            for x in 0..6_u8 {
                vals.push(3.0 * f32::from(x) + 4.0 * f32::from(y));
            }
        }
    }
    let mut pd = Attributes::new();
    let idx = pd.push(Array::new("f", 1, DataArray::F32(Arc::from(vals))).expect("array"));
    pd.set_active(Attribute::Scalars, idx).expect("active");
    ImageData::new(dims, [0.0, 0.0, 0.0], [1.0, 1.0, 1.0])
        .expect("image")
        .with_point_data(pd)
        .expect("point data")
}

#[test]
fn oblique_slice_renders_sparse_volume_directly() {
    let sparse = make_sparse_ball();
    let obj = DataObject::Sparse(sparse);
    let map = ColourMap::viridis([-2.5, 4.0], [0, 0, 0]).expect("map");
    let actor = Actor::oblique_slice(&obj, [3.5, 3.5, 3.5], [0.0, 0.0, 1.0], &map)
        .expect("sparse oblique slice");
    let cam =
        Camera::parallel([3.5, 3.5, 3.5], [3.5, 3.5, 20.0], [0.0, 1.0, 0.0], 5.0).expect("cam");
    let mut scene = Scene::new(cam, [0, 0, 0]);
    scene.add(actor);
    let renderer = Renderer::headless().expect("headless renderer");
    let img = renderer.draw(&scene, 64, 64).expect("draw sparse oblique slice");
    let lit_pixels = (0..64)
        .flat_map(|y| (0..64).map(move |x| (x, y)))
        .filter(|&(x, y)| img.pixel(x, y) != Some([0, 0, 0, 255]))
        .count();
    assert!(lit_pixels > 100, "expected sparse oblique slice pixels, got {lit_pixels}");
}

#[test]
fn webgpu_compute_gradient_magnitude_matches_analytical() {
    let image = make_linear_image();
    let renderer = Renderer::headless().expect("headless renderer");
    let out = renderer.compute_gradient_magnitude(&image).expect("compute gradient");
    let arr = out.point_data().active(Attribute::Scalars).expect("active grad");
    let DataArray::F32(slice) = arr.data() else {
        panic!("expected F32 output from compute shader");
    };
    assert_eq!(slice.len(), 216);
    // At interior points (1..5, 1..5, 1..5), central difference of 3x + 4y is 5.0
    for z in 1..5 {
        for y in 1..5 {
            for x in 1..5 {
                let g = slice[x + y * 6 + z * 36];
                assert!((g - 5.0).abs() < 1e-4, "expected 5.0 at ({x},{y},{z}), got {g}");
            }
        }
    }
}
