#![doc = include_str!("../README.md")]

mod camera;
mod colour;
mod error;
mod image;
mod renderer;
mod scene;
mod slice;
mod surface;

pub use camera::Camera;
pub use colour::ColourMap;
pub use error::Error;
pub use image::Image;
pub use renderer::Renderer;
pub use scene::{Actor, Scene};
pub use slice::Axis;
