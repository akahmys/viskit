#![doc = include_str!("../README.md")]

/// The immutable, reference-counted data model (`viskit-core`).
pub use viskit_core as core;

/// Pure-Rust readers and writers for VTK's XML formats (`viskit-io`).
#[cfg(feature = "io")]
pub use viskit_io as io;

/// Zero-thaw conversions from `brodo` sparse grids (`viskit-brodo`).
#[cfg(feature = "brodo")]
pub use viskit_brodo as brodo;

/// Pure, deterministic parallel filters (`viskit-filters`).
#[cfg(feature = "filters")]
pub use viskit_filters as filters;

/// WebGPU (`wgpu`) drawing for surfaces, slices and sparse-volume isosurfaces
/// (`viskit-render`).
#[cfg(feature = "render")]
pub use viskit_render as render;

/// Cached, pull-based DAG execution over `viskit-filters` (`viskit-pipeline`).
#[cfg(feature = "pipeline")]
pub use viskit_pipeline as pipeline;

/// Zero-copy in-situ live visualization session and memory-bounded client-side VTK byte
/// loader (ADR-0048).
#[cfg(all(feature = "io", feature = "filters", feature = "pipeline", feature = "render"))]
pub mod live;
