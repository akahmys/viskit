//! Arena-backed cached DAG pipeline with deterministic level-parallel execution (ADR-0035).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::sync::Arc;

use rayon::prelude::*;
use slotmap::{DefaultKey, SlotMap};
use viskit_core::{DataObject, MultiBlock};
use viskit_filters::Filter;

use crate::dataset::object_kind;
use crate::{Dataset, Error};

/// Opaque identifier of a node stored in a [`Pipeline`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(DefaultKey);

/// Compile-time typed handle to a node in a [`Pipeline`] whose output has type `T`.
pub struct Node<T> {
    id: NodeId,
    _marker: PhantomData<fn() -> T>,
}

impl<T> Node<T> {
    fn new(id: NodeId) -> Self {
        Self { id, _marker: PhantomData }
    }

    /// Returns the untyped [`NodeId`] of this node.
    #[must_use]
    pub fn id(self) -> NodeId {
        self.id
    }
}

impl<T> fmt::Debug for Node<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Node").field(&self.id).finish()
    }
}

impl<T> Clone for Node<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Node<T> {}

impl<T> PartialEq for Node<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<T> Eq for Node<T> {}

impl<T> PartialOrd for Node<T> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl<T> Ord for Node<T> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.id.cmp(&other.id)
    }
}

impl<T> Hash for Node<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

/// Request metadata passed to [`Pipeline::update`], reserved for future streaming
/// (pieces, extents) without changing method signatures (ARCHITECTURE.md §7).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Request {
    _reserved: (),
}

impl Request {
    /// Creates a default full-dataset update request.
    #[must_use]
    pub const fn new() -> Self {
        Self { _reserved: () }
    }
}

trait ErasedOp: Send + Sync + 'static {
    fn run(&self, node: NodeId, input: &DataObject) -> Result<DataObject, Error>;
}

struct TypedOp<In, Out, F> {
    filter: F,
    _marker: PhantomData<fn(&In) -> Out>,
}

impl<In, Out, F> ErasedOp for TypedOp<In, Out, F>
where
    In: Dataset,
    Out: Dataset,
    F: Filter<In, Output = Out>,
{
    fn run(&self, node: NodeId, input: &DataObject) -> Result<DataObject, Error> {
        let typed = In::from_object(input).ok_or_else(|| Error::TypeMismatch {
            node,
            expected: In::KIND,
            found: object_kind(input),
        })?;
        Ok(self.filter.execute(typed)?.into_object())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CacheKey {
    revision: u64,
    input_revs: Vec<u64>,
}

struct CachedOutput {
    key: CacheKey,
    output: Arc<DataObject>,
}

enum NodeKind {
    Source(Arc<DataObject>),
    Filter { expected_input: &'static str, op: Arc<dyn ErasedOp> },
    MultiBlock { names: Vec<String> },
}

struct NodeEntry {
    kind: NodeKind,
    output_kind: &'static str,
    inputs: Vec<NodeId>,
    revision: u64,
    output_revision: u64,
    cache: Option<CachedOutput>,
    executions: u64,
}

enum ExecTask {
    Source(Arc<DataObject>),
    Filter { op: Arc<dyn ErasedOp>, input: Arc<DataObject> },
    MultiBlock(Vec<(String, Arc<DataObject>)>),
}

struct PendingTask {
    id: NodeId,
    key: CacheKey,
    exec: ExecTask,
}

/// A cached, pull-based DAG of [`Filter`] nodes stored in a `slotmap` arena
/// (ARCHITECTURE.md §7, ADR-0035).
#[derive(Default)]
pub struct Pipeline {
    nodes: SlotMap<DefaultKey, NodeEntry>,
}

impl fmt::Debug for Pipeline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pipeline").field("node_count", &self.nodes.len()).finish()
    }
}

impl Pipeline {
    /// Creates an empty pipeline with no nodes.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts a source node holding `data` and returns its typed handle.
    #[must_use]
    pub fn add_source<T: Dataset>(&mut self, data: T) -> Node<T> {
        let arc = Arc::new(data.into_object());
        let key = CacheKey { revision: 1, input_revs: Vec::new() };
        let entry = NodeEntry {
            kind: NodeKind::Source(Arc::clone(&arc)),
            output_kind: T::KIND,
            inputs: Vec::new(),
            revision: 1,
            output_revision: 0,
            cache: Some(CachedOutput { key, output: arc }),
            executions: 0,
        };
        Node::new(NodeId(self.nodes.insert(entry)))
    }

    /// Replaces the dataset held by source `node`, raising its revision so downstream
    /// nodes recompute on their next update.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MissingNode`] if `node` does not exist, [`Error::NotSource`] if
    /// `node` is not a source, or [`Error::TypeMismatch`] if `T` does not match the source's
    /// dataset kind.
    pub fn set_source<T: Dataset>(&mut self, node: Node<T>, data: T) -> Result<(), Error> {
        let entry = self.nodes.get_mut(node.id.0).ok_or(Error::MissingNode(node.id))?;
        let NodeKind::Source(slot) = &mut entry.kind else {
            return Err(Error::NotSource(node.id));
        };
        if entry.output_kind != T::KIND {
            return Err(Error::TypeMismatch {
                node: node.id,
                expected: entry.output_kind,
                found: T::KIND,
            });
        }
        let arc = Arc::new(data.into_object());
        *slot = Arc::clone(&arc);
        entry.revision += 1;
        entry.output_revision += 1;
        let key = CacheKey { revision: entry.revision, input_revs: Vec::new() };
        entry.cache = Some(CachedOutput { key, output: arc });
        Ok(())
    }

    /// Inserts a unary filter node reading from `input` and returns its typed handle.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MissingNode`] if `input` does not exist in the pipeline.
    pub fn add_filter<In, Out, F>(&mut self, input: Node<In>, filter: F) -> Result<Node<Out>, Error>
    where
        In: Dataset,
        Out: Dataset,
        F: Filter<In, Output = Out>,
    {
        if !self.nodes.contains_key(input.id.0) {
            return Err(Error::MissingNode(input.id));
        }
        let op: Arc<dyn ErasedOp> = Arc::new(TypedOp { filter, _marker: PhantomData });
        let entry = NodeEntry {
            kind: NodeKind::Filter { expected_input: In::KIND, op },
            output_kind: Out::KIND,
            inputs: vec![input.id],
            revision: 1,
            output_revision: 0,
            cache: None,
            executions: 0,
        };
        Ok(Node::new(NodeId(self.nodes.insert(entry))))
    }

    /// Replaces the filter parameters of `node`, raising its revision and clearing its cache.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MissingNode`] if `node` does not exist, [`Error::NotFilter`] if
    /// `node` is not a filter node, or [`Error::TypeMismatch`] if `In` or `Out` differs from
    /// `node`'s input/output dataset kind.
    pub fn set_filter<In, Out, F>(&mut self, node: Node<Out>, filter: F) -> Result<(), Error>
    where
        In: Dataset,
        Out: Dataset,
        F: Filter<In, Output = Out>,
    {
        let entry = self.nodes.get_mut(node.id.0).ok_or(Error::MissingNode(node.id))?;
        let NodeKind::Filter { expected_input, op } = &mut entry.kind else {
            return Err(Error::NotFilter(node.id));
        };
        if *expected_input != In::KIND {
            return Err(Error::TypeMismatch {
                node: node.id,
                expected: expected_input,
                found: In::KIND,
            });
        }
        if entry.output_kind != Out::KIND {
            return Err(Error::TypeMismatch {
                node: node.id,
                expected: entry.output_kind,
                found: Out::KIND,
            });
        }
        *op = Arc::new(TypedOp { filter, _marker: PhantomData });
        entry.revision += 1;
        entry.cache = None;
        Ok(())
    }

    /// Rewires the input of unary filter `node` to `input`, checking for cycles.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MissingNode`] if either node does not exist, [`Error::NotFilter`] if
    /// `node` is not a filter, [`Error::TypeMismatch`] if `In` or `Out` differs from `node`'s
    /// input/output dataset kind, or [`Error::CycleDetected`] if the connection would create a cycle.
    pub fn set_input<In: Dataset, Out: Dataset>(
        &mut self,
        node: Node<Out>,
        input: Node<In>,
    ) -> Result<(), Error> {
        let Some(target) = self.nodes.get(node.id.0) else {
            return Err(Error::MissingNode(node.id));
        };
        let NodeKind::Filter { expected_input, .. } = &target.kind else {
            return Err(Error::NotFilter(node.id));
        };
        if *expected_input != In::KIND {
            return Err(Error::TypeMismatch {
                node: node.id,
                expected: expected_input,
                found: In::KIND,
            });
        }
        if target.output_kind != Out::KIND {
            return Err(Error::TypeMismatch {
                node: node.id,
                expected: target.output_kind,
                found: Out::KIND,
            });
        }
        if !self.nodes.contains_key(input.id.0) {
            return Err(Error::MissingNode(input.id));
        }
        if would_cycle(&self.nodes, node.id, input.id) {
            return Err(Error::CycleDetected(node.id));
        }
        let entry = self.nodes.get_mut(node.id.0).ok_or(Error::MissingNode(node.id))?;
        entry.inputs = vec![input.id];
        entry.revision += 1;
        entry.cache = None;
        Ok(())
    }

    /// Inserts a multi-input node combining named upstream outputs into a [`MultiBlock`].
    ///
    /// Independent upstream branches execute in parallel when this node is updated.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MissingNode`] at the first input id not present in the pipeline.
    pub fn add_multiblock(&mut self, inputs: &[(&str, NodeId)]) -> Result<Node<MultiBlock>, Error> {
        let mut names = Vec::with_capacity(inputs.len());
        let mut ids = Vec::with_capacity(inputs.len());
        for &(name, id) in inputs {
            if !self.nodes.contains_key(id.0) {
                return Err(Error::MissingNode(id));
            }
            names.push(name.to_owned());
            ids.push(id);
        }
        let entry = NodeEntry {
            kind: NodeKind::MultiBlock { names },
            output_kind: MultiBlock::KIND,
            inputs: ids,
            revision: 1,
            output_revision: 0,
            cache: None,
            executions: 0,
        };
        Ok(Node::new(NodeId(self.nodes.insert(entry))))
    }

    /// Removes `id` from the pipeline.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MissingNode`] if `id` does not exist.
    pub fn remove(&mut self, id: NodeId) -> Result<(), Error> {
        self.nodes.remove(id.0).ok_or(Error::MissingNode(id)).map(|_| ())
    }

    /// Clears the cached output of `id` and raises its revision so it recomputes on the next
    /// update.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MissingNode`] if `id` does not exist.
    pub fn invalidate(&mut self, id: NodeId) -> Result<(), Error> {
        let entry = self.nodes.get_mut(id.0).ok_or(Error::MissingNode(id))?;
        entry.revision += 1;
        entry.cache = None;
        Ok(())
    }

    /// Returns the current parameter revision of `id`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MissingNode`] if `id` does not exist.
    pub fn revision(&self, id: NodeId) -> Result<u64, Error> {
        self.nodes.get(id.0).map(|e| e.revision).ok_or(Error::MissingNode(id))
    }

    /// Returns the number of times `id` has executed (not served from cache).
    ///
    /// # Errors
    ///
    /// Returns [`Error::MissingNode`] if `id` does not exist.
    pub fn executions(&self, id: NodeId) -> Result<u64, Error> {
        self.nodes.get(id.0).map(|e| e.executions).ok_or(Error::MissingNode(id))
    }

    /// Pulls `node` up to date under `request` and borrows its cached typed dataset.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MissingNode`] if `node` or any required upstream node was removed,
    /// [`Error::TypeMismatch`] if the cached object does not match `T`, or [`Error::Filter`]
    /// if a filter fails.
    pub fn update<T: Dataset>(&mut self, node: Node<T>, request: &Request) -> Result<&T, Error> {
        let _ = self.update_all(&[node.id], request)?;
        let entry = self.nodes.get(node.id.0).ok_or(Error::MissingNode(node.id))?;
        let cached = entry.cache.as_ref().ok_or(Error::MissingNode(node.id))?;
        T::from_object(&cached.output).ok_or_else(|| Error::TypeMismatch {
            node: node.id,
            expected: T::KIND,
            found: object_kind(&cached.output),
        })
    }

    /// Pulls `id` up to date under `request` and returns its shared [`DataObject`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::MissingNode`] if `id` or any upstream node is missing, or
    /// [`Error::Filter`] if a filter fails.
    pub fn update_object(
        &mut self,
        id: NodeId,
        request: &Request,
    ) -> Result<Arc<DataObject>, Error> {
        let mut results = self.update_all(&[id], request)?;
        results.pop().ok_or(Error::MissingNode(id))
    }

    /// Pulls all requested `ids` up to date under `request`, executing stale independent
    /// branches at each topological level in parallel via `rayon`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MissingNode`] if any requested or upstream node does not exist, or
    /// the first [`Error::Filter`] in deterministic node order if a filter fails.
    pub fn update_all(
        &mut self,
        ids: &[NodeId],
        _request: &Request,
    ) -> Result<Vec<Arc<DataObject>>, Error> {
        let levels = collect_levels(&self.nodes, ids)?;
        for level_nodes in levels {
            let tasks = build_level_tasks(&self.nodes, &level_nodes)?;
            if tasks.is_empty() {
                continue;
            }
            let computed: Vec<(NodeId, CacheKey, Result<Arc<DataObject>, Error>)> = tasks
                .into_par_iter()
                .map(|task| (task.id, task.key, run_task(task.id, task.exec)))
                .collect();
            self.commit_level_results(computed)?;
        }
        let mut outputs = Vec::with_capacity(ids.len());
        for &id in ids {
            let entry = self.nodes.get(id.0).ok_or(Error::MissingNode(id))?;
            let cached = entry.cache.as_ref().ok_or(Error::MissingNode(id))?;
            outputs.push(Arc::clone(&cached.output));
        }
        Ok(outputs)
    }

    fn commit_level_results(
        &mut self,
        computed: Vec<(NodeId, CacheKey, Result<Arc<DataObject>, Error>)>,
    ) -> Result<(), Error> {
        let ready: Vec<(NodeId, CacheKey, Arc<DataObject>)> = computed
            .into_iter()
            .map(|(id, key, result)| Ok((id, key, result?)))
            .collect::<Result<_, Error>>()?;
        for (id, key, output) in ready {
            let entry = self.nodes.get_mut(id.0).ok_or(Error::MissingNode(id))?;
            entry.output_revision += 1;
            entry.cache = Some(CachedOutput { key, output });
            if !matches!(entry.kind, NodeKind::Source(_)) {
                entry.executions += 1;
            }
        }
        Ok(())
    }
}

fn would_cycle(nodes: &SlotMap<DefaultKey, NodeEntry>, target: NodeId, start: NodeId) -> bool {
    let mut visited = BTreeSet::new();
    let mut stack = vec![start];
    while let Some(curr) = stack.pop() {
        if curr == target {
            return true;
        }
        if !visited.insert(curr) {
            continue;
        }
        if let Some(entry) = nodes.get(curr.0) {
            stack.extend(entry.inputs.iter().copied());
        }
    }
    false
}

fn collect_levels(
    nodes: &SlotMap<DefaultKey, NodeEntry>,
    targets: &[NodeId],
) -> Result<Vec<Vec<NodeId>>, Error> {
    let mut level_map: BTreeMap<NodeId, usize> = BTreeMap::new();
    let mut stack: Vec<(NodeId, bool)> = targets.iter().rev().map(|&id| (id, false)).collect();
    while let Some((id, post)) = stack.pop() {
        if level_map.contains_key(&id) {
            continue;
        }
        let entry = nodes.get(id.0).ok_or(Error::MissingNode(id))?;
        if post {
            let depth = entry
                .inputs
                .iter()
                .map(|inp| level_map.get(inp).copied().unwrap_or(0) + 1)
                .max()
                .unwrap_or(0);
            level_map.insert(id, depth);
        } else {
            stack.push((id, true));
            for &inp in entry.inputs.iter().rev() {
                if !level_map.contains_key(&inp) {
                    stack.push((inp, false));
                }
            }
        }
    }
    let max_depth = level_map.values().copied().max().unwrap_or(0);
    let mut levels =
        if level_map.is_empty() { Vec::new() } else { vec![Vec::new(); max_depth + 1] };
    for (id, depth) in level_map {
        if let Some(bucket) = levels.get_mut(depth) {
            bucket.push(id);
        }
    }
    Ok(levels)
}

fn build_level_tasks(
    nodes: &SlotMap<DefaultKey, NodeEntry>,
    level_nodes: &[NodeId],
) -> Result<Vec<PendingTask>, Error> {
    let mut tasks = Vec::new();
    for &id in level_nodes {
        let entry = nodes.get(id.0).ok_or(Error::MissingNode(id))?;
        let mut input_revs = Vec::with_capacity(entry.inputs.len());
        for &inp in &entry.inputs {
            let inp_entry = nodes.get(inp.0).ok_or(Error::MissingNode(inp))?;
            input_revs.push(inp_entry.output_revision);
        }
        let key = CacheKey { revision: entry.revision, input_revs };
        if entry.cache.as_ref().is_some_and(|c| c.key == key) {
            continue;
        }
        let exec = match &entry.kind {
            NodeKind::Source(data) => ExecTask::Source(Arc::clone(data)),
            NodeKind::Filter { op, .. } => {
                let inp_id = entry.inputs.first().copied().ok_or(Error::MissingNode(id))?;
                let inp_entry = nodes.get(inp_id.0).ok_or(Error::MissingNode(inp_id))?;
                let cached = inp_entry.cache.as_ref().ok_or(Error::MissingNode(inp_id))?;
                ExecTask::Filter { op: Arc::clone(op), input: Arc::clone(&cached.output) }
            }
            NodeKind::MultiBlock { names } => {
                let mut pairs = Vec::with_capacity(names.len());
                for (name, &inp_id) in names.iter().zip(&entry.inputs) {
                    let inp_entry = nodes.get(inp_id.0).ok_or(Error::MissingNode(inp_id))?;
                    let cached = inp_entry.cache.as_ref().ok_or(Error::MissingNode(inp_id))?;
                    pairs.push((name.clone(), Arc::clone(&cached.output)));
                }
                ExecTask::MultiBlock(pairs)
            }
        };
        tasks.push(PendingTask { id, key, exec });
    }
    Ok(tasks)
}

fn run_task(id: NodeId, exec: ExecTask) -> Result<Arc<DataObject>, Error> {
    match exec {
        ExecTask::Source(data) => Ok(data),
        ExecTask::Filter { op, input } => op.run(id, &input).map(Arc::new),
        ExecTask::MultiBlock(pairs) => {
            let mut mb = MultiBlock::new();
            for (name, obj) in pairs {
                mb.push(name, (*obj).clone());
            }
            Ok(Arc::new(DataObject::Multi(mb)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use viskit_core::{Array, Association, Attribute, Attributes, DataArray, ImageData, PolyData};
    use viskit_filters::{Clip, Contour, Plane, ScalarSource, Slice};

    fn unit_image(val: f64) -> ImageData {
        let mut pd = Attributes::new();
        let vals = [0.0, val, 0.0, val, 0.0, val, 0.0, val];
        let idx = pd.push(Array::new("f", 1, DataArray::F64(Arc::from(vals))).expect("a"));
        pd.set_active(Attribute::Scalars, idx).expect("s");
        ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3]).expect("i").with_point_data(pd).expect("pd")
    }

    #[test]
    fn handles_compare_hash_and_format_consistently() {
        use std::collections::hash_map::DefaultHasher;

        let hash_of = |node: Node<ImageData>| {
            let mut h = DefaultHasher::new();
            node.hash(&mut h);
            h.finish()
        };
        let mut pipe = Pipeline::new();
        let a = pipe.add_source(unit_image(1.0));
        let b = pipe.add_source(unit_image(2.0));
        assert_eq!(a, a.clone());
        assert_ne!(a, b);
        assert_eq!(a.cmp(&b), a.id().cmp(&b.id()));
        assert_eq!(a.partial_cmp(&b), Some(a.cmp(&b)));
        assert_eq!(hash_of(a), hash_of(a));
        assert_ne!(hash_of(a), hash_of(b));
        assert!(format!("{a:?}").contains("Node"));
        assert!(format!("{pipe:?}").contains("node_count: 2"));
        assert_eq!(Request::new(), Request::default());
    }

    #[test]
    fn a_handle_of_another_output_kind_is_refused() {
        // Two pipelines built alike give their second nodes the same id: a `Node<PolyData>` of
        // one names the other's node, whose output is an `UnstructuredGrid`.
        let plane = Plane::from_origin_normal([0.5; 3], [1.0, 0.0, 0.0]).expect("p");
        let mut sliced = Pipeline::new();
        let src = sliced.add_source(unit_image(1.0));
        let cut = sliced.add_filter(src, Slice::plane(plane)).expect("cut");
        let mut clipped = Pipeline::new();
        let other_src = clipped.add_source(unit_image(1.0));
        let clip = clipped.add_filter(other_src, Clip::plane(plane)).expect("clip");
        assert_eq!(cut.id(), clip.id());
        let mismatch = Err(Error::TypeMismatch {
            node: clip.id(),
            expected: "UnstructuredGrid",
            found: "PolyData",
        });
        assert_eq!(clipped.set_filter::<ImageData, _, _>(cut, Slice::plane(plane)), mismatch);
        assert_eq!(clipped.set_input(cut, other_src), mismatch);
        assert_eq!(clipped.set_filter::<ImageData, _, _>(clip, Clip::plane(plane)), Ok(()));
        assert_eq!(clipped.set_input(clip, other_src), Ok(()));
    }

    #[test]
    fn errors_refuse_missing_nodes_wrong_kinds_and_cycles() {
        let mut pipe = Pipeline::new();
        let src = pipe.add_source(unit_image(1.0));
        let plane = Plane::from_origin_normal([0.5; 3], [1.0, 0.0, 0.0]).expect("p");
        let cut = pipe.add_filter(src, Slice::plane(plane)).expect("cut");
        let cut2 = pipe.add_filter(cut, Slice::plane(plane)).expect("cut2");
        let empty_pd = PolyData::new(
            viskit_core::Points::new(DataArray::F64(Arc::from([]))).expect("p"),
            viskit_core::CellArray::empty(),
            viskit_core::CellArray::empty(),
            viskit_core::CellArray::empty(),
            viskit_core::CellArray::empty(),
        )
        .expect("pd");
        let pd_src = pipe.add_source(empty_pd.clone());
        assert_eq!(pipe.set_source(cut, empty_pd), Err(Error::NotSource(cut.id())));
        assert_eq!(
            pipe.set_filter::<ImageData, _, _>(
                pd_src,
                Contour::value(ScalarSource::Active(Association::Point), 0.5).expect("c")
            ),
            Err(Error::NotFilter(pd_src.id()))
        );
        assert_eq!(pipe.set_input(src, src), Err(Error::NotFilter(src.id())));
        assert_eq!(pipe.set_input(cut2, cut2), Err(Error::CycleDetected(cut2.id())));
        assert_eq!(pipe.set_filter::<ImageData, _, _>(cut, Slice::plane(plane)), Ok(()));
        assert_eq!(
            pipe.set_filter::<PolyData, _, _>(cut, Slice::plane(plane)),
            Err(Error::TypeMismatch { node: cut.id(), expected: "ImageData", found: "PolyData" })
        );
        pipe.remove(src.id()).expect("rm");
        assert_eq!(pipe.remove(src.id()), Err(Error::MissingNode(src.id())));
        assert_eq!(pipe.update(cut, &Request::new()), Err(Error::MissingNode(src.id())));
    }
}
