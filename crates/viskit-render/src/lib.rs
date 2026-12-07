#![doc = include_str!("../README.md")]

mod camera;
mod colour;
mod compute;
mod controller;
mod error;
mod image;
mod lighting;
mod oblique;
mod overlay;
mod primitives;
mod renderer;
mod scene;
mod screen;
mod slice;
mod surface;
mod texture;
mod volume;

pub use camera::Camera;
pub use colour::ColourMap;
pub use controller::OrbitController;
pub use error::Error;
pub use image::Image;
pub use lighting::{Light, Material, PickResult};
pub use overlay::{AxesOverlay, ScalarBar};
pub use renderer::Renderer;
pub use scene::{Actor, Scene};
pub use screen::Screen;
pub use slice::Axis;
pub use texture::Texture;
pub use volume::TransferFunction;
