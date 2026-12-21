//! Exhaustive tests for `StreamTracer`: RK4 accuracy on a coupled 3D linear velocity field,
//! Forward/Backward/Both directions, grid boundaries, 2D planes, degenerate velocities,
//! multi-seed connectivity, and validation (ADR-0046).

use std::sync::Arc;

use viskit_core::{Array, Attribute, Attributes, DataArray, ImageData, PolyData};
use viskit_filters::{Error, Filter, IntegrationDirection, StreamTracer, VectorSource};

const TOL: f64 = 1e-11;

fn linear_vel(p: [f64; 3]) -> [f64; 3] {
    [
        0.4 * p[0] - 0.7 * p[1] + 0.3 * p[2] + 1.5,
        0.6 * p[0] + 0.3 * p[1] - 0.5 * p[2] - 1.2,
        -0.5 * p[0] + 0.4 * p[1] + 0.6 * p[2] + 0.9,
    ]
}

fn rk4_ref(seed: [f64; 3], h: f64, steps: usize, sign: f64) -> Vec<[f64; 3]> {
    let f = |p: [f64; 3]| {
        let v = linear_vel(p);
        [v[0] * sign, v[1] * sign, v[2] * sign]
    };
    let mut pts = vec![seed];
    let mut p = seed;
    for _ in 0..steps {
        let k1 = f(p);
        let p2 = [p[0] + 0.5 * h * k1[0], p[1] + 0.5 * h * k1[1], p[2] + 0.5 * h * k1[2]];
        let k2 = f(p2);
        let p3 = [p[0] + 0.5 * h * k2[0], p[1] + 0.5 * h * k2[1], p[2] + 0.5 * h * k2[2]];
        let k3 = f(p3);
        let p4 = [p[0] + h * k3[0], p[1] + h * k3[1], p[2] + h * k3[2]];
        let k4 = f(p4);
        p = [
            p[0] + (h / 6.0) * (k1[0] + 2.0 * k2[0] + 2.0 * k3[0] + k4[0]),
            p[1] + (h / 6.0) * (k1[1] + 2.0 * k2[1] + 2.0 * k3[1] + k4[1]),
            p[2] + (h / 6.0) * (k1[2] + 2.0 * k2[2] + 2.0 * k3[2] + k4[2]),
        ];
        pts.push(p);
    }
    pts
}

fn make_image(
    dims: [usize; 3],
    origin: [f64; 3],
    spacing: [f64; 3],
    vel_fn: impl Fn([f64; 3]) -> [f64; 3],
) -> ImageData {
    let [nx, ny, nz] = dims;
    let mut vecs = Vec::with_capacity(nx * ny * nz * 3);
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let p = [
                    origin[0] + f64::from(u32::try_from(i).expect("i")) * spacing[0],
                    origin[1] + f64::from(u32::try_from(j).expect("j")) * spacing[1],
                    origin[2] + f64::from(u32::try_from(k).expect("k")) * spacing[2],
                ];
                vecs.extend_from_slice(&vel_fn(p));
            }
        }
    }
    let mut pd = Attributes::new();
    let vi = pd.push(Array::new("v", 3, DataArray::F64(Arc::from(vecs))).expect("v"));
    pd.set_active(Attribute::Vectors, vi).expect("active");
    ImageData::new(dims, origin, spacing).expect("img").with_point_data(pd).expect("pd")
}

fn poly_points(poly: &PolyData) -> Vec<[f64; 3]> {
    let DataArray::F64(raw) = poly.points().data() else { panic!("expected F64") };
    raw.as_chunks::<3>().0.to_vec()
}

fn assert_pts_close(got: &[[f64; 3]], want: &[[f64; 3]]) {
    assert_eq!(got.len(), want.len(), "point count mismatch");
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        for c in 0..3 {
            assert!((g[c] - w[c]).abs() < TOL, "pt {i}[{c}]: got {} vs want {}", g[c], w[c]);
        }
    }
}

#[test]
fn rk4_matches_reference_in_forward_backward_and_both_directions() {
    // Non-zero origin, non-unit spacing, distinct dims >= 4 so every grid term is exercised.
    let img = make_image([5, 6, 7], [-2.0, -3.0, -4.0], [1.5, 2.0, 2.5], linear_vel);
    let seed = [1.3, 2.7, 3.1];
    let h = 0.25;
    let steps = 3;

    let fwd = StreamTracer::new(VectorSource::ActiveVectors, [seed])
        .step_size(h)
        .expect("h")
        .max_steps(steps)
        .direction(IntegrationDirection::Forward)
        .execute(&img)
        .expect("fwd");
    assert_pts_close(&poly_points(&fwd), &rk4_ref(seed, h, steps, 1.0));

    let bwd = StreamTracer::new(VectorSource::ActiveVectors, [seed])
        .step_size(h)
        .expect("h")
        .max_steps(steps)
        .direction(IntegrationDirection::Backward)
        .execute(&img)
        .expect("bwd");
    assert_pts_close(&poly_points(&bwd), &rk4_ref(seed, h, steps, -1.0));

    let both = StreamTracer::new(VectorSource::ActiveVectors, [seed])
        .step_size(h)
        .expect("h")
        .max_steps(steps)
        .direction(IntegrationDirection::Both)
        .execute(&img)
        .expect("both");
    let mut expected_both = rk4_ref(seed, h, steps, -1.0);
    expected_both.reverse();
    expected_both.pop();
    expected_both.extend(rk4_ref(seed, h, steps, 1.0));
    assert_pts_close(&poly_points(&both), &expected_both);
}

#[test]
fn grid_boundaries_and_2d_planes_are_sampled_accurately() {
    let origin = [2.0, 3.0, 4.0];
    let spacing = [0.5, 2.0, 1.5];
    let dims = [4, 5, 6];
    let max_pt =
        [origin[0] + 3.0 * spacing[0], origin[1] + 4.0 * spacing[1], origin[2] + 5.0 * spacing[2]];
    let img_in = make_image(dims, origin, spacing, |_| [1.0, 1.0, 1.0]);
    let lo_out = StreamTracer::new(VectorSource::ActiveVectors, [origin, [1.9, 3.0, 4.0]])
        .step_size(0.25)
        .expect("h")
        .max_steps(1)
        .execute(&img_in)
        .expect("lo");
    assert_eq!(lo_out.lines().len(), 1);
    assert_eq!(lo_out.points().len(), 2);

    // Nonlinear inward velocity field (jump on the top y plane j == 4) so sampling cell
    // dim - 2 (= 3) vs dim / 2 (= 2) gives a different velocity at max_pt.
    let top_y = max_pt[1];
    let img_back = make_image(dims, origin, spacing, |p| {
        if (p[1] - top_y).abs() < 1e-9 { [-1.0, -10.0, -1.0] } else { [-1.0, -1.0, -1.0] }
    });
    let hi_out = StreamTracer::new(
        VectorSource::ActiveVectors,
        [max_pt, [max_pt[0] + 0.1, max_pt[1], max_pt[2]]],
    )
    .step_size(0.1)
    .expect("h")
    .max_steps(1)
    .execute(&img_back)
    .expect("hi");
    assert_eq!(hi_out.lines().len(), 1);
    let hi_pts = poly_points(&hi_out);
    assert_eq!(hi_pts.len(), 2);
    // With cell j0 = 3 (true), k1.y = -10 so dy < -0.5; with j0 = 2 (mutant), k1.y = -1 so dy = -0.1.
    assert!(
        hi_pts[1][1] < max_pt[1] - 0.5,
        "expected strong -y step from top plane, got {} from {}",
        hi_pts[1][1],
        max_pt[1]
    );

    let img_2d = make_image([4, 4, 1], [1.0, 2.0, 5.0], [1.0, 1.0, 1.0], |_| [1.0, 0.5, 0.0]);
    let seeds_2d = [[1.5, 2.5, 5.0], [1.5, 2.5, -5.0], [1.5, 2.5, 5.0 + 1e-6], [1.5, 2.5, 1.0]];
    let out_2d = StreamTracer::new(VectorSource::ActiveVectors, seeds_2d)
        .step_size(0.25)
        .expect("h")
        .max_steps(2)
        .execute(&img_2d)
        .expect("2d");
    assert_eq!(out_2d.lines().len(), 1);
    let pts_2d = poly_points(&out_2d);
    assert_eq!(pts_2d.len(), 3);
    assert!((pts_2d[0][2] - 5.0).abs() < TOL);
}

#[test]
fn degenerate_grids_and_non_finite_seeds_produce_no_lines() {
    let img_in = make_image([4, 5, 6], [2.0, 3.0, 4.0], [0.5, 2.0, 1.5], |_| [1.0, 1.0, 1.0]);
    let empty_img = make_image([0, 3, 3], [0.0; 3], [1.0; 3], |_| [1.0, 0.0, 0.0]);
    assert_eq!(
        StreamTracer::new(VectorSource::ActiveVectors, [[0.5, 0.5, 0.5]])
            .execute(&empty_img)
            .expect("empty")
            .lines()
            .len(),
        0
    );
    assert_eq!(
        StreamTracer::new(VectorSource::ActiveVectors, [[f64::NAN, 3.0, 4.0]])
            .execute(&img_in)
            .expect("nan seed")
            .lines()
            .len(),
        0
    );
    let zero_sp = make_image([3, 3, 3], [0.0; 3], [0.0, 1.0, 1.0], |_| [1.0, 0.0, 0.0]);
    assert_eq!(
        StreamTracer::new(VectorSource::ActiveVectors, [[0.0, 0.5, 0.5]])
            .execute(&zero_sp)
            .expect("zero sp")
            .lines()
            .len(),
        0
    );
    let nan_sp = make_image([3, 3, 3], [0.0; 3], [f64::NAN, 1.0, 1.0], |_| [1.0, 0.0, 0.0]);
    assert_eq!(
        StreamTracer::new(VectorSource::ActiveVectors, [[0.5, 0.5, 0.5]])
            .execute(&nan_sp)
            .expect("nan sp")
            .lines()
            .len(),
        0
    );
    let inf_sp = make_image([3, 3, 3], [0.0; 3], [f64::INFINITY, 1.0, 1.0], |_| [1.0, 0.0, 0.0]);
    assert_eq!(
        StreamTracer::new(VectorSource::ActiveVectors, [[0.5, 0.5, 0.5]])
            .execute(&inf_sp)
            .expect("inf sp")
            .lines()
            .len(),
        0
    );
}

#[test]
fn velocity_magnitude_guard_and_multi_seed_connectivity_and_validation() {
    // Axis-aligned negative unit velocities must trace; zero and sub-1e-12 velocities must stop.
    for vel in [[-1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]] {
        let img = make_image([4, 4, 4], [0.0; 3], [1.0; 3], |_| vel);
        let out = StreamTracer::new(VectorSource::ActiveVectors, [[1.5, 1.5, 1.5]])
            .step_size(0.25)
            .expect("h")
            .max_steps(2)
            .execute(&img)
            .expect("axis vel");
        assert_eq!(out.lines().len(), 1, "expected trace for vel {vel:?}");
    }
    for dead in [[0.0, 0.0, 0.0], [1e-13, 0.0, 0.0], [f64::NAN, 1.0, 0.0]] {
        let img = make_image([3, 3, 3], [0.0; 3], [1.0; 3], |_| dead);
        let out = StreamTracer::new(VectorSource::ActiveVectors, [[1.0, 1.0, 1.0]])
            .step_size(0.25)
            .expect("h")
            .max_steps(2)
            .execute(&img)
            .expect("dead vel");
        assert_eq!(out.lines().len(), 0, "expected stop for vel {dead:?}");
    }

    // Multi-seed connectivity (base + i vs base * i) and min-length-2 filter (max_steps 0 vs 1).
    let img = make_image([5, 5, 5], [0.0; 3], [1.0; 3], |_| [1.0, 0.0, 0.0]);
    let zero_steps = StreamTracer::new(VectorSource::ActiveVectors, [[0.5, 1.0, 1.0]])
        .max_steps(0)
        .execute(&img)
        .expect("0 steps");
    assert_eq!(zero_steps.lines().len(), 0);

    let two_seeds =
        StreamTracer::new(VectorSource::ActiveVectors, [[0.5, 1.0, 1.0], [0.5, 2.0, 2.0]])
            .step_size(0.25)
            .expect("h")
            .max_steps(2)
            .execute(&img)
            .expect("two seeds");
    assert_eq!(two_seeds.lines().offsets(), &[0, 3, 6]);
    assert_eq!(two_seeds.lines().connectivity(), &[0, 1, 2, 3, 4, 5]);

    // Step size validation.
    assert!(matches!(
        StreamTracer::new(VectorSource::ActiveVectors, []).step_size(f64::NAN),
        Err(Error::InvalidVoxelSize(_))
    ));
    assert!(matches!(
        StreamTracer::new(VectorSource::ActiveVectors, []).step_size(0.0),
        Err(Error::InvalidVoxelSize(_))
    ));
    assert!(matches!(
        StreamTracer::new(VectorSource::ActiveVectors, []).step_size(-0.1),
        Err(Error::InvalidVoxelSize(_))
    ));
}
