#![doc = include_str!("../README.md")]

mod camera;
mod error;
mod image;
mod renderer;
mod scene;

pub use camera::Camera;
pub use error::Error;
pub use image::Image;
pub use renderer::Renderer;
pub use scene::{Actor, Scene};
