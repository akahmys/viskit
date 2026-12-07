//! Stage 13 (`1.8.0`, ADR-0048) tests for `viskit::live`: zero-copy `LiveSession` and
//! memory-bounded `load_vtk_bytes`.

#![cfg(all(feature = "io", feature = "filters", feature = "pipeline", feature = "render"))]

use std::sync::Arc;

use viskit::core::{
    Array, Attribute, Attributes, CellArray, CellType, DataArray, DataObject, Points,
    UnstructuredGrid,
};
use viskit::io::{WriteOptions, write_vtu};
use viskit::live::{LiveError, LiveSession, load_vtk_bytes};
use viskit::render::{Camera, ColourMap, Renderer};

fn make_tet(scale: f64) -> UnstructuredGrid {
    let pts = Points::new(DataArray::F64(Arc::from([
        0.0, 0.0, 0.0, scale, 0.0, 0.0, 0.0, scale, 0.0, 0.0, 0.0, scale,
    ])))
    .expect("points");
    let mut pd = Attributes::new();
    let idx = pd.push(
        Array::new("p", 1, DataArray::F64(Arc::from([0.0, scale, 2.0 * scale, 3.0 * scale])))
            .expect("arr"),
    );
    pd.set_active(Attribute::Scalars, idx).expect("active");
    let cells = CellArray::new(Arc::from([0_i64, 4]), Arc::from([0_i64, 1, 2, 3])).expect("cells");
    UnstructuredGrid::new(pts, cells, Arc::from([CellType::Tetra]))
        .expect("grid")
        .with_point_data(pd)
        .expect("pd")
}

#[test]
fn load_vtk_bytes_parses_vtu_and_enforces_memory_limit() {
    let grid = make_tet(1.0);
    let mut bytes = Vec::new();
    write_vtu(&grid, &WriteOptions::default(), &mut bytes).expect("write vtu");

    let parsed = load_vtk_bytes(".vtu", &bytes, 1024 * 1024).expect("parse vtu");
    assert!(matches!(parsed, DataObject::Unstructured(g) if g.n_cells() == 1));

    let too_small = load_vtk_bytes("vtu", &bytes, 8);
    assert!(matches!(too_small, Err(LiveError::Io(_))));

    let bad_ext = load_vtk_bytes("xyz", &bytes, 1024);
    assert!(matches!(bad_ext, Err(LiveError::UnsupportedExtension)));
}

#[test]
fn live_session_updates_in_place_and_renders() {
    let mut session = LiveSession::from_unstructured(make_tet(1.0)).expect("session");
    let cam =
        Camera::parallel([0.5, 0.5, 0.5], [4.0, 4.0, 4.0], [0.0, 0.0, 1.0], 2.0).expect("cam");
    let map = ColourMap::viridis([0.0, 6.0], [0, 0, 0]).expect("map");
    let _s1 = session
        .build_scene(cam.clone(), [0, 0, 0], Some(&map), [200, 200, 200])
        .expect("first scene");

    // Updating with a scaled tet invalidates the source node and refreshes the surface.
    session.update_unstructured(make_tet(2.0)).expect("update");
    let scene =
        session.build_scene(cam, [0, 0, 0], Some(&map), [200, 200, 200]).expect("second scene");
    let renderer = Renderer::headless().expect("renderer");
    let img = renderer.draw(&scene, 64, 64).expect("draw");
    let lit = (0..64)
        .flat_map(|y| (0..64).map(move |x| (x, y)))
        .filter(|&(x, y)| img.pixel(x, y) != Some([0, 0, 0, 255]))
        .count();
    assert!(lit > 50, "expected rendered tet pixels, got {lit}");
}
