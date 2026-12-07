//! Stage 13 (`1.8.0`, ADR-0048) integration tests: native `SparseVolume` CSG and gradient.

use std::sync::Arc;

use viskit_core::{LEAF_VALUES, SparseVolume};
use viskit_filters::{CsgOp, Filter as _, SparseCsg, SparseGradient};

fn make_linear_sparse(coeffs: [f32; 3], offset: f32) -> SparseVolume {
    let mut vals = Vec::with_capacity(LEAF_VALUES);
    for z in 0..8_u8 {
        for y in 0..8_u8 {
            for x in 0..8_u8 {
                let v = coeffs[0] * f32::from(x)
                    + coeffs[1] * f32::from(y)
                    + coeffs[2] * f32::from(z)
                    + offset;
                vals.push(v);
            }
        }
    }
    SparseVolume::new(100.0, vec![[0, 0, 0]], Arc::from(vals), Vec::new())
        .expect("valid sparse volume")
}

#[test]
fn sparse_csg_union_intersection_difference() {
    let pair =
        (make_linear_sparse([1.0, 0.0, 0.0], -3.0), make_linear_sparse([0.0, 1.0, 0.0], -3.0));

    let u = SparseCsg::new(CsgOp::Union).execute(&pair).expect("union");
    let i = SparseCsg::new(CsgOp::Intersection).execute(&pair).expect("intersection");
    let d = SparseCsg::new(CsgOp::Difference).execute(&pair).expect("difference");

    assert_eq!(u.leaves().len(), 1);
    let u_leaf = u.leaf(0).expect("u leaf");
    let i_leaf = i.leaf(0).expect("i leaf");
    let d_leaf = d.leaf(0).expect("d leaf");
    // At (x=1, y=5, z=0): a = -2.0, b = 2.0
    let idx = 1 + 5 * 8;
    assert!((u_leaf[idx] - (-2.0)).abs() < 1e-6);
    assert!((i_leaf[idx] - 2.0).abs() < 1e-6);
    assert!((d_leaf[idx] - (-2.0)).abs() < 1e-6);
    // At (x=5, y=1, z=0): a = 2.0, b = -2.0 -> difference max(2, 2) = 2.0
    let idx2 = 5 + 8;
    assert!((u_leaf[idx2] - (-2.0)).abs() < 1e-6);
    assert!((i_leaf[idx2] - 2.0).abs() < 1e-6);
    assert!((d_leaf[idx2] - 2.0).abs() < 1e-6);
}

#[test]
fn sparse_gradient_matches_analytical_interior() {
    // f(x, y, z) = 3x + 4y + 0z -> |grad f| = 5.0 in the interior of the leaf
    let vol = make_linear_sparse([3.0, 4.0, 0.0], 0.0);
    let grad = SparseGradient::new().execute(&vol).expect("sparse gradient");
    assert_eq!(grad.leaves().len(), 1);
    let leaf = grad.leaf(0).expect("grad leaf");
    for z in 1..7 {
        for y in 1..7 {
            for x in 1..7 {
                let g = leaf[x + y * 8 + z * 64];
                assert!((g - 5.0).abs() < 1e-4, "expected 5.0 at ({x},{y},{z}), got {g}");
            }
        }
    }
}

#[test]
fn sparse_ops_are_deterministic_across_thread_counts() {
    let pair =
        (make_linear_sparse([1.0, -2.0, 0.5], -1.0), make_linear_sparse([-0.5, 1.0, 2.0], 0.5));
    let run = |threads: usize| {
        let pool =
            rayon::ThreadPoolBuilder::new().num_threads(threads).build().expect("thread pool");
        pool.install(|| {
            let u = SparseCsg::new(CsgOp::Union).execute(&pair).expect("union");
            let g = SparseGradient::new().execute(&u).expect("grad");
            (u.leaf(0).expect("u").to_vec(), g.leaf(0).expect("g").to_vec())
        })
    };
    let (u1, g1) = run(1);
    let (u4, g4) = run(4);
    assert_eq!(u1, u4);
    assert_eq!(g1, g4);
}
