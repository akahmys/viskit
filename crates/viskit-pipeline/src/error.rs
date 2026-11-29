//! The one error type of pipeline construction and execution.

use thiserror::Error;

use crate::NodeId;

/// What a [`Pipeline`](crate::Pipeline) operation refused, or a filter error during update.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum Error {
    /// A referenced node does not exist in the pipeline (for example, after removal).
    #[error("pipeline node {0:?} does not exist")]
    MissingNode(NodeId),
    /// A source-only operation was called on a non-source node.
    #[error("pipeline node {0:?} is not a source")]
    NotSource(NodeId),
    /// A filter-only operation was called on a non-filter node.
    #[error("pipeline node {0:?} is not a filter")]
    NotFilter(NodeId),
    /// A node's dataset type did not match the expected type.
    #[error("pipeline node {node:?} expected {expected}, found {found}")]
    TypeMismatch {
        /// The node whose dataset type mismatched.
        node: NodeId,
        /// The expected dataset kind.
        expected: &'static str,
        /// The dataset kind that was supplied or stored.
        found: &'static str,
    },
    /// Rewiring a node's input would introduce a cycle in the DAG.
    #[error("connecting pipeline node {0:?} introduces a cycle")]
    CycleDetected(NodeId),
    /// Executing a filter failed.
    #[error(transparent)]
    Filter(#[from] viskit_filters::Error),
}
