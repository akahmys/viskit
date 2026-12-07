//! Native `SparseVolume` CSG boolean and gradient operators without dense voxel expansion
//! (ADR-0048).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use rayon::prelude::*;
use viskit_core::{LEAF_VALUES, SparseVolume};

use crate::{Error, Filter};

/// Boolean CSG operation on two signed-distance [`SparseVolume`]s (ADR-0048).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CsgOp {
    /// Union (`min(a, b)`).
    Union,
    /// Intersection (`max(a, b)`).
    Intersection,
    /// Difference (`max(a, -b)`).
    Difference,
}

impl CsgOp {
    fn eval(self, a: f32, b: f32) -> f32 {
        match self {
            Self::Union => a.min(b),
            Self::Intersection => a.max(b),
            Self::Difference => a.max(-b),
        }
    }
}

/// Combines two [`SparseVolume`] SDFs leaf-by-leaf without expanding background voxels
/// (ADR-0048).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SparseCsg {
    op: CsgOp,
}

impl SparseCsg {
    /// Creates a sparse CSG operator.
    #[must_use]
    pub const fn new(op: CsgOp) -> Self {
        Self { op }
    }
}

/// Computes the central-difference gradient magnitude `|∇f|` directly across active leaves
/// of a [`SparseVolume`] without expanding background voxels (ADR-0048).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SparseGradient;

impl SparseGradient {
    /// Creates a sparse gradient magnitude filter.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

struct SparseLookup<'a> {
    volume: &'a SparseVolume,
    leaf_map: BTreeMap<[i32; 3], usize>,
}

impl<'a> SparseLookup<'a> {
    fn new(volume: &'a SparseVolume) -> Self {
        let mut leaf_map = BTreeMap::new();
        for (idx, &origin) in volume.leaves().iter().enumerate() {
            leaf_map.insert(origin, idx);
        }
        Self { volume, leaf_map }
    }

    fn sample(&self, p: [i32; 3]) -> f32 {
        let leaf_origin = [p[0].div_euclid(8) * 8, p[1].div_euclid(8) * 8, p[2].div_euclid(8) * 8];
        if let Some(&idx) = self.leaf_map.get(&leaf_origin)
            && let Some(vals) = self.volume.leaf(idx)
        {
            let lx = usize::try_from(p[0] - leaf_origin[0]).unwrap_or(0);
            let ly = usize::try_from(p[1] - leaf_origin[1]).unwrap_or(0);
            let lz = usize::try_from(p[2] - leaf_origin[2]).unwrap_or(0);
            return vals[lx + ly * 8 + lz * 64];
        }
        for tile in self.volume.tiles() {
            let o = tile.origin();
            let edge = i64::from(tile.edge());
            if i64::from(p[0]) >= i64::from(o[0])
                && i64::from(p[0]) < i64::from(o[0]) + edge
                && i64::from(p[1]) >= i64::from(o[1])
                && i64::from(p[1]) < i64::from(o[1]) + edge
                && i64::from(p[2]) >= i64::from(o[2])
                && i64::from(p[2]) < i64::from(o[2]) + edge
            {
                return tile.value();
            }
        }
        self.volume.background()
    }
}

impl Filter<(SparseVolume, SparseVolume)> for SparseCsg {
    type Output = SparseVolume;

    fn execute(&self, input: &(SparseVolume, SparseVolume)) -> Result<SparseVolume, Error> {
        let (a, b) = input;
        let la = SparseLookup::new(a);
        let lb = SparseLookup::new(b);
        let mut origins_set = BTreeSet::new();
        for &o in a.leaves() {
            origins_set.insert(o);
        }
        for &o in b.leaves() {
            origins_set.insert(o);
        }
        let origins: Vec<[i32; 3]> = origins_set.into_iter().collect();
        let op = self.op;
        let leaf_chunks: Vec<[f32; LEAF_VALUES]> = origins
            .par_iter()
            .map(|&o| {
                let mut out = [0.0_f32; LEAF_VALUES];
                for k in 0..8_i32 {
                    for j in 0..8_i32 {
                        for i in 0..8_i32 {
                            let p = [o[0] + i, o[1] + j, o[2] + k];
                            let idx = usize::try_from(i + j * 8 + k * 64).unwrap_or(0);
                            out[idx] = op.eval(la.sample(p), lb.sample(p));
                        }
                    }
                }
                out
            })
            .collect();
        let values: Vec<f32> = leaf_chunks.into_iter().flatten().collect();
        let bg = op.eval(a.background(), b.background());
        Ok(SparseVolume::new(bg, origins, Arc::from(values), Vec::new())?)
    }
}

impl Filter<SparseVolume> for SparseGradient {
    type Output = SparseVolume;

    fn execute(&self, input: &SparseVolume) -> Result<SparseVolume, Error> {
        let lookup = SparseLookup::new(input);
        let origins = input.leaves().to_vec();
        let leaf_chunks: Vec<[f32; LEAF_VALUES]> = origins
            .par_iter()
            .map(|&o| {
                let mut out = [0.0_f32; LEAF_VALUES];
                for k in 0..8_i32 {
                    for j in 0..8_i32 {
                        for i in 0..8_i32 {
                            let p = [o[0] + i, o[1] + j, o[2] + k];
                            let dx = 0.5
                                * (lookup.sample([p[0] + 1, p[1], p[2]])
                                    - lookup.sample([p[0] - 1, p[1], p[2]]));
                            let dy = 0.5
                                * (lookup.sample([p[0], p[1] + 1, p[2]])
                                    - lookup.sample([p[0], p[1] - 1, p[2]]));
                            let dz = 0.5
                                * (lookup.sample([p[0], p[1], p[2] + 1])
                                    - lookup.sample([p[0], p[1], p[2] - 1]));
                            let idx = usize::try_from(i + j * 8 + k * 64).unwrap_or(0);
                            out[idx] = (dx * dx + dy * dy + dz * dz).sqrt();
                        }
                    }
                }
                out
            })
            .collect();
        let values: Vec<f32> = leaf_chunks.into_iter().flatten().collect();
        Ok(SparseVolume::new(0.0, origins, Arc::from(values), Vec::new())?)
    }
}
