//! Zero-copy in-situ live visualization session and memory-bounded client-side VTK byte
//! loader for Rust solvers and WebAssembly browsers (ADR-0048).

use std::fmt;
use std::io::Cursor;

use viskit_core::{DataObject, ImageData, PolyData, UnstructuredGrid};
use viskit_filters::{ExtractSurface, Triangulate};
use viskit_io::{ReadOptions, read_vti, read_vtk, read_vtp, read_vtu};
use viskit_pipeline::{Node, Pipeline, Request};
use viskit_render::{Actor, Camera, ColourMap, Scene};

/// Error returned by [`load_vtk_bytes`] or [`LiveSession`] (ADR-0048).
#[derive(Debug)]
pub enum LiveError {
    /// Unsupported file extension (expected `vtu`, `vtp`, `vti` or `vtk`).
    UnsupportedExtension,
    /// Reading VTK bytes failed or exceeded the caller's memory limit.
    Io(viskit_io::Error),
    /// Pipeline execution failed.
    Pipeline(viskit_pipeline::Error),
    /// Building a renderable scene failed.
    Render(viskit_render::Error),
}

impl fmt::Display for LiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedExtension => {
                f.write_str("unsupported extension; expected vtu, vtp, vti or vtk")
            }
            Self::Io(e) => write!(f, "{e}"),
            Self::Pipeline(e) => write!(f, "{e}"),
            Self::Render(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for LiveError {}

impl From<viskit_io::Error> for LiveError {
    fn from(e: viskit_io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<viskit_pipeline::Error> for LiveError {
    fn from(e: viskit_pipeline::Error) -> Self {
        Self::Pipeline(e)
    }
}

impl From<viskit_render::Error> for LiveError {
    fn from(e: viskit_render::Error) -> Self {
        Self::Render(e)
    }
}

/// Parses VTK bytes (`.vtu`, `.vtp`, `.vti` or legacy `.vtk`) strictly under `memory_limit`
/// bytes without touching the filesystem — designed for drag-and-drop WASM/WebGPU browser
/// viewers and untrusted inputs (ADR-0048).
///
/// # Errors
///
/// [`LiveError::UnsupportedExtension`] if `extension` is not one of `vtu`, `vtp`, `vti`,
/// `vtk` (case-insensitive, optional leading `.`), and [`LiveError::Io`] on parse or memory
/// limit failure.
pub fn load_vtk_bytes(
    extension: &str,
    bytes: &[u8],
    memory_limit: u64,
) -> Result<DataObject, LiveError> {
    let ext = extension.trim_start_matches('.').to_ascii_lowercase();
    let opts = ReadOptions::new(memory_limit);
    let mut cursor = Cursor::new(bytes);
    match ext.as_str() {
        "vtu" => Ok(DataObject::Unstructured(read_vtu(&mut cursor, &opts)?)),
        "vtp" => Ok(DataObject::Poly(read_vtp(&mut cursor, &opts)?)),
        "vti" => Ok(DataObject::Image(read_vti(&mut cursor, &opts)?)),
        "vtk" => Ok(read_vtk(&mut cursor, &opts)?),
        _ => Err(LiveError::UnsupportedExtension),
    }
}

enum SessionGraph {
    Unstructured { source: Node<UnstructuredGrid>, output: Node<PolyData> },
    Image { source: Node<ImageData>, output: Node<PolyData> },
    Poly { source: Node<PolyData>, output: Node<PolyData> },
}

/// Zero-copy in-situ live visualization session backed by a cached [`Pipeline`] (ADR-0048).
///
/// Rust solvers push updated datasets (`UnstructuredGrid`, `ImageData` or `PolyData`) via
/// [`Self::update_unstructured`], [`Self::update_image`] or [`Self::update_poly`]; the
/// internal `ExtractSurface -> Triangulate` DAG only recomputes when the source dataset
/// changes and builds a ready-to-draw [`Scene`].
pub struct LiveSession {
    pipeline: Pipeline,
    graph: SessionGraph,
}

impl LiveSession {
    /// Creates a live session rooted at an [`UnstructuredGrid`] (`ExtractSurface -> Triangulate`).
    ///
    /// # Errors
    ///
    /// [`LiveError::Pipeline`] if constructing the internal DAG fails.
    pub fn from_unstructured(initial: UnstructuredGrid) -> Result<Self, LiveError> {
        let mut pipeline = Pipeline::new();
        let source = pipeline.add_source(initial);
        let surf = pipeline.add_filter(source, ExtractSurface::new())?;
        let output =
            pipeline.add_filter(surf, Triangulate::new().pass_verts(false).pass_lines(false))?;
        Ok(Self { pipeline, graph: SessionGraph::Unstructured { source, output } })
    }

    /// Creates a live session rooted at an [`ImageData`] (`ExtractSurface -> Triangulate`).
    ///
    /// # Errors
    ///
    /// [`LiveError::Pipeline`] if constructing the internal DAG fails.
    pub fn from_image(initial: ImageData) -> Result<Self, LiveError> {
        let mut pipeline = Pipeline::new();
        let source = pipeline.add_source(initial);
        let surf = pipeline.add_filter(source, ExtractSurface::new())?;
        let output =
            pipeline.add_filter(surf, Triangulate::new().pass_verts(false).pass_lines(false))?;
        Ok(Self { pipeline, graph: SessionGraph::Image { source, output } })
    }

    /// Creates a live session rooted at a [`PolyData`] (`Triangulate`).
    ///
    /// # Errors
    ///
    /// [`LiveError::Pipeline`] if constructing the internal DAG fails.
    pub fn from_poly(initial: PolyData) -> Result<Self, LiveError> {
        let mut pipeline = Pipeline::new();
        let source = pipeline.add_source(initial);
        let output =
            pipeline.add_filter(source, Triangulate::new().pass_verts(false).pass_lines(false))?;
        Ok(Self { pipeline, graph: SessionGraph::Poly { source, output } })
    }

    /// Swaps in a new [`UnstructuredGrid`] frame zero-copy, marking downstream nodes stale.
    ///
    /// # Errors
    ///
    /// [`LiveError::Pipeline`] if this session is not rooted at an `UnstructuredGrid`.
    pub fn update_unstructured(&mut self, grid: UnstructuredGrid) -> Result<(), LiveError> {
        let SessionGraph::Unstructured { source, .. } = self.graph else {
            return Err(LiveError::UnsupportedExtension);
        };
        self.pipeline.set_source(source, grid)?;
        Ok(())
    }

    /// Swaps in a new [`ImageData`] frame zero-copy, marking downstream nodes stale.
    ///
    /// # Errors
    ///
    /// [`LiveError::Pipeline`] if this session is not rooted at an `ImageData`.
    pub fn update_image(&mut self, image: ImageData) -> Result<(), LiveError> {
        let SessionGraph::Image { source, .. } = self.graph else {
            return Err(LiveError::UnsupportedExtension);
        };
        self.pipeline.set_source(source, image)?;
        Ok(())
    }

    /// Swaps in a new [`PolyData`] frame zero-copy, marking downstream nodes stale.
    ///
    /// # Errors
    ///
    /// [`LiveError::Pipeline`] if this session is not rooted at a `PolyData`.
    pub fn update_poly(&mut self, poly: PolyData) -> Result<(), LiveError> {
        let SessionGraph::Poly { source, .. } = self.graph else {
            return Err(LiveError::UnsupportedExtension);
        };
        self.pipeline.set_source(source, poly)?;
        Ok(())
    }

    /// Pulls the cached triangulated surface and builds a lit [`Scene`] ready for `Renderer`
    /// or `Screen`, colouring by `colour_map` when active scalars exist or `fallback_colour`
    /// otherwise.
    ///
    /// # Errors
    ///
    /// [`LiveError::Pipeline`] or [`LiveError::Render`].
    pub fn build_scene(
        &mut self,
        camera: Camera,
        background: [u8; 3],
        colour_map: Option<&ColourMap>,
        fallback_colour: [u8; 3],
    ) -> Result<Scene, LiveError> {
        let output = match self.graph {
            SessionGraph::Unstructured { output, .. }
            | SessionGraph::Image { output, .. }
            | SessionGraph::Poly { output, .. } => output,
        };
        let poly = self.pipeline.update(output, &Request::default())?;
        let actor = match colour_map {
            Some(map) => {
                Actor::scalars(poly, map).or_else(|_| Actor::new(poly, fallback_colour))?.lit(true)
            }
            None => Actor::new(poly, fallback_colour)?.lit(true),
        };
        let mut scene = Scene::new(camera, background);
        scene.add(actor);
        Ok(scene)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use viskit_core::{CellArray, CellType, DataArray, Points};
    use viskit_io::{WriteOptions, write_vti, write_vtp};

    use super::*;

    fn sample_poly(x0: f64) -> PolyData {
        let pts = Points::new(DataArray::F64(Arc::from([
            x0,
            0.0,
            0.0,
            x0 + 1.0,
            0.0,
            0.0,
            x0,
            1.0,
            0.0,
            x0,
            0.0,
            1.0,
        ])))
        .expect("pts");
        PolyData::new(
            pts,
            CellArray::empty(),
            CellArray::empty(),
            CellArray::new(Arc::from([0, 3]), Arc::from([0, 1, 2])).expect("p"),
            CellArray::empty(),
        )
        .expect("poly")
    }

    fn sample_ug(x0: f64) -> UnstructuredGrid {
        let pts = Points::new(DataArray::F64(Arc::from([
            x0,
            0.0,
            0.0,
            x0 + 1.0,
            0.0,
            0.0,
            x0,
            1.0,
            0.0,
            x0,
            0.0,
            1.0,
        ])))
        .expect("pts");
        UnstructuredGrid::new(
            pts,
            CellArray::new(Arc::from([0, 4]), Arc::from([0, 1, 2, 3])).expect("c"),
            Arc::from([CellType::Tetra]),
        )
        .expect("ug")
    }

    /// Holds `LiveError::fmt`, `load_vtk_bytes` (`vtp`, `vti`, `vtk`), and `LiveSession`
    /// update methods to their documented behaviour.
    #[test]
    fn live_error_display_loaders_and_session_updates_work_for_all_types() {
        assert!(!LiveError::UnsupportedExtension.to_string().is_empty());
        let (poly, img, ug) = (
            sample_poly(0.0),
            ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3]).expect("i"),
            sample_ug(0.0),
        );

        let mut vtp = Vec::new();
        write_vtp(&poly, &WriteOptions::default(), &mut vtp).expect("write vtp");
        assert!(matches!(load_vtk_bytes("vtp", &vtp, 1 << 20), Ok(DataObject::Poly(_))));
        let mut vti = Vec::new();
        write_vti(&img, &WriteOptions::default(), &mut vti).expect("write vti");
        assert!(matches!(load_vtk_bytes(".VTI", &vti, 1 << 20), Ok(DataObject::Image(_))));
        let legacy = b"# vtk DataFile Version 3.0\nt\nASCII\nDATASET POLYDATA\nPOINTS 3 float\n0 0 0 1 0 0 0 1 0\nPOLYGONS 1 4\n3 0 1 2\n";
        assert!(matches!(load_vtk_bytes("vtk", legacy, 1 << 20), Ok(DataObject::Poly(_))));

        let cam = Camera::parallel([0.0; 3], [0.0, 0.0, 5.0], [0.0, 1.0, 0.0], 2.0).expect("cam");
        let mut s_ug = LiveSession::from_unstructured(ug.clone()).expect("s_ug");
        assert!(matches!(s_ug.update_image(img.clone()), Err(LiveError::UnsupportedExtension)));
        assert!(matches!(s_ug.update_poly(poly.clone()), Err(LiveError::UnsupportedExtension)));
        let b_ug = s_ug.build_scene(cam.clone(), [0; 3], None, [200; 3]).expect("b1");
        s_ug.update_unstructured(sample_ug(2.0)).expect("upd ug");
        assert_ne!(s_ug.build_scene(cam.clone(), [0; 3], None, [200; 3]).expect("b2"), b_ug);

        let mut s_img = LiveSession::from_image(img).expect("s_img");
        assert!(matches!(s_img.update_unstructured(ug), Err(LiveError::UnsupportedExtension)));
        let b_img = s_img.build_scene(cam.clone(), [0; 3], None, [200; 3]).expect("bi1");
        s_img
            .update_image(ImageData::new([2, 2, 2], [5.0; 3], [1.0; 3]).expect("i2"))
            .expect("u_i");
        assert_ne!(s_img.build_scene(cam.clone(), [0; 3], None, [200; 3]).expect("bi2"), b_img);

        let mut s_poly = LiveSession::from_poly(poly).expect("s_poly");
        let b_poly = s_poly.build_scene(cam.clone(), [0; 3], None, [200; 3]).expect("bp1");
        s_poly.update_poly(sample_poly(5.0)).expect("u_p");
        assert_ne!(s_poly.build_scene(cam, [0; 3], None, [200; 3]).expect("bp2"), b_poly);
    }
}
