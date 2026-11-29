#![doc = include_str!("../README.md")]

mod dataset;
mod error;
mod pipeline;

pub use dataset::Dataset;
pub use error::Error;
pub use pipeline::{Node, NodeId, Pipeline, Request};
