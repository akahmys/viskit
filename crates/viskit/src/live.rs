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
