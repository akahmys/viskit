//! `GradientFilter`'s results, value by value: the image stencil at each edge and inside,
//! the unstructured grid's corner tetrahedra and their average, and the quantities derived
//! from a vector's Jacobian (ADR-0046).

use std::sync::Arc;

use viskit_core::{
    Array, Attribute, Attributes, CellArray, CellType, DataArray, ImageData, Points,
    UnstructuredGrid,
};
use viskit_filters::{Error, Filter, GradientFilter};

fn pts_f64(coords: &[[f64; 3]]) -> Points {
    let flat: Vec<f64> = coords.iter().flat_map(|c| *c).collect();
    Points::new(DataArray::F64(Arc::from(flat))).expect("points")
}

fn cells(list: &[&[i64]]) -> CellArray {
    let mut offsets = vec![0_i64];
    let mut conn = Vec::new();
    for cell in list {
        conn.extend_from_slice(cell);
        offsets.push(i64::try_from(conn.len()).expect("offset"));
    }
    CellArray::new(Arc::from(offsets), Arc::from(conn)).expect("cells")
}

fn f64_array(name: &str, comps: usize, values: Vec<f64>) -> Array {
    Array::new(name, comps, DataArray::F64(Arc::from(values))).expect("array")
}

fn f64_values(attrs: &Attributes, name: &str) -> Vec<f64> {
    let DataArray::F64(v) = attrs.get(name).expect("array").data() else {
        panic!("{name} is not F64");
    };
    v.to_vec()
}

fn bits(v: &[f64]) -> Vec<u64> {
    v.iter().map(|x| x.to_bits()).collect()
}

fn assert_close(got: &[f64], want: &[f64], what: &str) {
    assert_eq!(got.len(), want.len(), "{what}: length");
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert!((g - w).abs() <= 1e-9 * (1.0 + w.abs()), "{what}[{i}]: {g} != {w}");
    }
}

/// The derivative the stencil takes along one axis of `n` points `h` apart: one-sided at
/// each end, central inside, and 0 along an axis of one point.
fn stencil(f: impl Fn(usize) -> f64, n: usize, h: f64, at: usize) -> f64 {
    if n <= 1 {
        0.0
    } else if at == 0 {
        (f(1) - f(0)) / h
    } else if at + 1 == n {
        (f(n - 1) - f(n - 2)) / h
    } else {
        (f(at + 1) - f(at - 1)) * 0.5 / h
    }
}

// A field no lower stencil reproduces: cubic in x, and each axis mixed with the others.
fn cubic(i: usize, j: usize, k: usize) -> f64 {
    let (x, y, z) = (i as f64, j as f64, k as f64);
    x * x * x + 3.0 * y * y * (x + 1.0) + 7.0 * z * (y + 2.0) + 11.0
}

#[test]
fn image_gradient_takes_one_sided_differences_at_each_end_and_central_ones_inside() {
    let dims = [4, 3, 2];
    let sp = [0.5, 2.0, 0.25];
    let n = dims[0] * dims[1] * dims[2];
    let mut f = Vec::with_capacity(n);
    for k in 0..dims[2] {
        for j in 0..dims[1] {
            for i in 0..dims[0] {
                f.push(cubic(i, j, k));
            }
        }
    }
    let mut pd = Attributes::new();
    pd.push(f64_array("f", 1, f));
    let image = ImageData::new(dims, [10.0, -3.0, 5.0], sp)
        .expect("image")
        .with_point_data(pd)
        .expect("pd");
    let out = GradientFilter::new("f").execute(&image).expect("gradient");

    let mut want = Vec::with_capacity(n * 3);
    for k in 0..dims[2] {
        for j in 0..dims[1] {
            for i in 0..dims[0] {
                want.push(stencil(|a| cubic(a, j, k), dims[0], sp[0], i));
                want.push(stencil(|a| cubic(i, a, k), dims[1], sp[1], j));
                want.push(stencil(|a| cubic(i, j, a), dims[2], sp[2], k));
            }
        }
    }
    assert_eq!(bits(&f64_values(out.point_data(), "Gradients")), bits(&want));
    assert_eq!(out.point_data().get("Gradients").expect("grad").components(), 3);
}

#[test]
fn image_gradient_reads_integer_values_and_is_zero_along_a_flat_or_unspaced_axis() {
    // x varies over 3 points 0.5 apart, y has one point, z has two points at no spacing.
    let dims = [3, 1, 2];
    let f = [4_i32, 9, -6, 1, 30, 2];
    let mut pd = Attributes::new();
    pd.push(Array::new("f", 1, DataArray::I32(Arc::from(f.as_slice()))).expect("f"));
    let image = ImageData::new(dims, [0.0; 3], [0.5, 1.0, 0.0])
        .expect("image")
        .with_point_data(pd)
        .expect("pd");
    let out = GradientFilter::new("f").execute(&image).expect("gradient");
    let want = [
        10.0, 0.0, 0.0, // (9 - 4) / 0.5
        -10.0, 0.0, 0.0, // (-6 - 4) / 2 / 0.5
        -30.0, 0.0, 0.0, // (-6 - 9) / 0.5
        58.0, 0.0, 0.0, // (30 - 1) / 0.5
        1.0, 0.0, 0.0, // (2 - 1) / 2 / 0.5
        -56.0, 0.0, 0.0, // (2 - 30) / 0.5
    ];
    assert_eq!(bits(&f64_values(out.point_data(), "Gradients")), bits(&want));

    for spacing in [f64::INFINITY, f64::NAN] {
        let mut pd = Attributes::new();
        pd.push(Array::new("f", 1, DataArray::I32(Arc::from(f.as_slice()))).expect("f"));
        let image = ImageData::new(dims, [0.0; 3], [spacing, 1.0, 1.0])
            .expect("image")
            .with_point_data(pd)
            .expect("pd");
        let grad = f64_values(
            GradientFilter::new("f").execute(&image).expect("gradient").point_data(),
            "Gradients",
        );
        let x: Vec<f64> = grad.iter().step_by(3).copied().collect();
        assert_eq!(bits(&x), bits(&[0.0; 6]), "spacing {spacing}");
    }
}

#[test]
fn an_image_without_points_gives_an_empty_gradient() {
    let mut pd = Attributes::new();
    pd.push(f64_array("f", 1, Vec::new()));
    let image = ImageData::new([0, 3, 2], [0.0; 3], [1.0; 3])
        .expect("image")
        .with_point_data(pd)
        .expect("pd");
    let out = GradientFilter::new("f").execute(&image).expect("gradient");
    assert!(f64_values(out.point_data(), "Gradients").is_empty());
}

// The Jacobian of the linear field below: every entry differs, and none is 0, 1 or 2, where
// a product equals a sum.
const JAC: [[f64; 3]; 3] = [[29.0, 3.0, 5.0], [7.0, 11.0, 13.0], [17.0, 19.0, 23.0]];

fn linear(p: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|r| JAC[r][0] * p[0] + JAC[r][1] * p[1] + JAC[r][2] * p[2] + 0.5)
}

fn jac_flat() -> Vec<f64> {
    JAC.iter().flatten().copied().collect()
}

#[test]
fn a_vector_s_jacobian_gives_its_divergence_vorticity_and_q_criterion() {
    let dims = [3, 4, 3];
    let (o, sp) = ([1.0, -2.0, 0.5], [0.5, 2.0, 0.25]);
    let n = dims[0] * dims[1] * dims[2];
    let mut v = Vec::with_capacity(n * 3);
    for k in 0..dims[2] {
        for j in 0..dims[1] {
            for i in 0..dims[0] {
                let p = [o[0] + i as f64 * sp[0], o[1] + j as f64 * sp[1], o[2] + k as f64 * sp[2]];
                v.extend_from_slice(&linear(p));
            }
        }
    }
    let mut pd = Attributes::new();
    pd.push(f64_array("v", 3, v));
    let image = ImageData::new(dims, o, sp).expect("image").with_point_data(pd).expect("pd");
    let out = GradientFilter::new("v")
        .result_name("J")
        .compute_divergence(true)
        .compute_vorticity(true)
        .compute_q_criterion(true)
        .execute(&image)
        .expect("gradient");
    let pd = out.point_data();

    let want_j: Vec<f64> = (0..n).flat_map(|_| jac_flat()).collect();
    assert_eq!(bits(&f64_values(pd, "J")), bits(&want_j));
    assert_eq!(pd.get("J").expect("J").components(), 9);
    assert!(pd.get("Gradients").is_none());
    // div = 29 + 11 + 23; curl = (19 - 13, 5 - 17, 7 - 3); Q = (|Ω|² - |S|²) / 2, with
    // |S|² = 29² + 11² + 23² + 2(5² + 11² + 16²) = 2295 and |Ω|² = 2(2² + 6² + 3²) = 98.
    assert_eq!(bits(&f64_values(pd, "Divergence")), bits(&vec![63.0; n]));
    let curl: Vec<f64> = (0..n).flat_map(|_| [6.0, -12.0, 4.0]).collect();
    assert_eq!(bits(&f64_values(pd, "Vorticity")), bits(&curl));
    assert_eq!(pd.get("Vorticity").expect("vort").components(), 3);
    assert_eq!(bits(&f64_values(pd, "Q-criterion")), bits(&vec![-1098.5; n]));
}

#[test]
fn each_derived_quantity_is_written_only_when_asked_and_only_for_a_vector() {
    let mut pd = Attributes::new();
    pd.push(f64_array("v", 3, vec![0.0; 6]));
    pd.push(f64_array("s", 1, vec![0.0; 2]));
    let image = ImageData::new([2, 1, 1], [0.0; 3], [1.0; 3]).expect("image");
    let image = image.with_point_data(pd).expect("pd");
    let names = |f: GradientFilter| -> Vec<String> {
        let out = f.execute(&image).expect("gradient");
        out.point_data().arrays().iter().map(|a| a.name().to_owned()).collect()
    };
    let all = |f: GradientFilter| {
        f.compute_divergence(true).compute_vorticity(true).compute_q_criterion(true)
    };
    assert_eq!(names(GradientFilter::new("v")), ["v", "s", "Gradients"]);
    assert_eq!(
        names(GradientFilter::new("v").compute_divergence(true)),
        ["v", "s", "Divergence", "Gradients"]
    );
    assert_eq!(
        names(GradientFilter::new("v").compute_vorticity(true)),
        ["v", "s", "Vorticity", "Gradients"]
    );
    assert_eq!(
        names(GradientFilter::new("v").compute_q_criterion(true)),
        ["v", "s", "Q-criterion", "Gradients"]
    );
    assert_eq!(names(all(GradientFilter::new("s"))), ["v", "s", "Gradients"]);
}

#[test]
fn the_input_s_arrays_and_active_roles_are_kept() {
    let mut pd = Attributes::new();
    pd.push(f64_array("a", 1, vec![1.0, 2.0]));
    let vi = pd.push(f64_array("v", 3, vec![0.0; 6]));
    let si = pd.push(f64_array("s", 1, vec![3.0, 4.0]));
    pd.set_active(Attribute::Vectors, vi).expect("vectors");
    pd.set_active(Attribute::Scalars, si).expect("scalars");
    let mut cd = Attributes::new();
    cd.push(f64_array("c", 1, vec![9.0]));
    let mut fd = Attributes::new();
    fd.push(f64_array("t", 1, vec![0.25]));
    let image = ImageData::new([2, 1, 1], [1.0, 2.0, 3.0], [0.5, 1.0, 1.0])
        .expect("image")
        .with_point_data(pd)
        .expect("pd")
        .with_cell_data(cd)
        .expect("cd")
        .with_field_data(fd);
    let out = GradientFilter::new("s").execute(&image).expect("gradient");
    let pd = out.point_data();
    assert_eq!(pd.active(Attribute::Vectors).expect("vectors").name(), "v");
    assert_eq!(pd.active(Attribute::Scalars).expect("scalars").name(), "s");
    assert!(pd.active(Attribute::Normals).is_none());
    assert_eq!(bits(&f64_values(pd, "a")), bits(&[1.0, 2.0]));
    assert_eq!(bits(&f64_values(pd, "Gradients")), bits(&[2.0, 0.0, 0.0, 2.0, 0.0, 0.0]));
    assert_eq!(bits(&f64_values(out.cell_data(), "c")), bits(&[9.0]));
    assert_eq!(bits(&f64_values(out.field_data(), "t")), bits(&[0.25]));
    assert_eq!(out.dimensions(), [2, 1, 1]);
    assert_eq!(out.origin().map(f64::to_bits), [1.0, 2.0, 3.0].map(f64::to_bits));
    assert_eq!(out.spacing().map(f64::to_bits), [0.5, 1.0, 1.0].map(f64::to_bits));
}

#[test]
fn a_missing_array_or_one_of_neither_one_nor_three_components_is_refused() {
    let mut pd = Attributes::new();
    pd.push(f64_array("two", 2, vec![0.0; 4]));
    pd.push(f64_array("nine", 9, vec![0.0; 18]));
    let image = ImageData::new([2, 1, 1], [0.0; 3], [1.0; 3]).expect("image");
    let image = image.with_point_data(pd).expect("pd");
    for (name, comps) in [("two", 2), ("nine", 9)] {
        match GradientFilter::new(name).execute(&image) {
            Err(Error::ScalarComponents { name: n, components }) => {
                assert_eq!((n.as_str(), components), (name, comps));
            }
            other => panic!("{name}: {other:?}"),
        }
    }
    assert!(matches!(GradientFilter::new("none").execute(&image), Err(Error::MissingArray { .. })));
}

/// A skewed copy of a reference cell, so that no edge lies along an axis.
fn skew(p: [f64; 3]) -> [f64; 3] {
    [
        1.5 + 2.0 * p[0] + 0.5 * p[1] - 0.25 * p[2],
        -2.0 + 0.25 * p[0] + 3.0 * p[1] + 0.5 * p[2],
        0.75 - 0.5 * p[0] + 0.25 * p[1] + 1.5 * p[2],
    ]
}

fn linear_grid(reference: &[[f64; 3]], ctype: CellType) -> UnstructuredGrid {
    let coords: Vec<[f64; 3]> = reference.iter().map(|&p| skew(p)).collect();
    let v: Vec<f64> = coords.iter().flat_map(|&p| linear(p)).collect();
    let s: Vec<f64> = coords.iter().map(|&p| 3.0 * p[0] - 2.0 * p[1] + 5.0 * p[2] + 1.0).collect();
    let ids: Vec<i64> = (0..i64::try_from(reference.len()).expect("n")).collect();
    let mut pd = Attributes::new();
    pd.push(f64_array("v", 3, v));
    pd.push(f64_array("s", 1, s));
    UnstructuredGrid::new(pts_f64(&coords), cells(&[&ids]), Arc::from([ctype].as_slice()))
        .expect("grid")
        .with_point_data(pd)
        .expect("pd")
}

#[test]
fn every_three_dimensional_cell_gives_a_linear_field_s_exact_gradient() {
    let hex = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
        [0.0, 1.0, 1.0],
    ];
    let voxel = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [0.0, 1.0, 1.0],
        [1.0, 1.0, 1.0],
    ];
    let tetra = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let wedge = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [0.0, 1.0, 1.0],
    ];
    let pyramid =
        [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0], [0.5, 0.5, 1.0]];
    let cases: [(&[[f64; 3]], CellType); 5] = [
        (&tetra, CellType::Tetra),
        (&hex, CellType::Hexahedron),
        (&voxel, CellType::Voxel),
        (&wedge, CellType::Wedge),
        (&pyramid, CellType::Pyramid),
    ];
    for (reference, ctype) in cases {
        let grid = linear_grid(reference, ctype);
        let n = reference.len();
        let out = GradientFilter::new("v").execute(&grid).expect("gradient");
        let want: Vec<f64> = (0..n).flat_map(|_| jac_flat()).collect();
        assert_close(&f64_values(out.point_data(), "Gradients"), &want, &format!("{ctype:?} v"));
        let out = GradientFilter::new("s").execute(&grid).expect("gradient");
        let want: Vec<f64> = (0..n).flat_map(|_| [3.0, -2.0, 5.0]).collect();
        assert_close(&f64_values(out.point_data(), "Gradients"), &want, &format!("{ctype:?} s"));
    }
}

#[test]
fn a_point_s_gradient_is_the_mean_of_its_tetrahedra_s_and_a_point_in_none_has_zero() {
    // Two unit corner tetrahedra sharing point 1, whose gradients are the differences
    // along their edges; a triangle, which has no tetrahedra; a flat tetrahedron and one
    // with a NaN corner, which give none; and point 11, in no cell.
    let coords = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [2.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [1.0, 0.0, 1.0],
        [5.0, 0.0, 0.0],
        [6.0, 0.0, 0.0],
        [7.0, 0.0, 0.0],
        [f64::NAN, 0.0, 0.0],
        [9.0, 9.0, 9.0],
    ];
    let f = [1.0, 3.0, 7.0, -2.0, 11.0, 4.0, 6.0, 5.0, 8.0, 13.0, 17.0, 19.0];
    let mut pd = Attributes::new();
    pd.push(f64_array("f", 1, f.to_vec()));
    let grid = UnstructuredGrid::new(
        pts_f64(&coords),
        cells(&[&[0, 1, 2, 3], &[1, 4, 5, 6], &[7, 8, 9], &[7, 8, 9, 0], &[10, 2, 3, 0]]),
        Arc::from(
            [
                CellType::Tetra,
                CellType::Tetra,
                CellType::Triangle,
                CellType::Tetra,
                CellType::Tetra,
            ]
            .as_slice(),
        ),
    )
    .expect("grid")
    .with_point_data(pd)
    .expect("pd");
    let out = GradientFilter::new("f").execute(&grid).expect("gradient");
    let first = [2.0, 6.0, -3.0]; // 3 - 1, 7 - 1, -2 - 1
    let second = [8.0, 1.0, 3.0]; // 11 - 3, 4 - 3, 6 - 3
    let mean = [5.0, 3.5, 0.0];
    let mut want = Vec::new();
    for g in [first, mean, first, first, second, second, second] {
        want.extend_from_slice(&g);
    }
    want.extend_from_slice(&[0.0; 15]);
    assert_eq!(bits(&f64_values(out.point_data(), "Gradients")), bits(&want));
}

#[test]
fn an_unstructured_vector_s_jacobian_is_laid_out_by_component_then_axis() {
    let tetra = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let grid = linear_grid(&tetra, CellType::Tetra);
    let out = GradientFilter::new("v")
        .compute_divergence(true)
        .compute_vorticity(true)
        .compute_q_criterion(true)
        .execute(&grid)
        .expect("gradient");
    let pd = out.point_data();
    assert_close(&f64_values(pd, "Divergence"), &[63.0; 4], "divergence");
    let curl: Vec<f64> = (0..4).flat_map(|_| [6.0, -12.0, 4.0]).collect();
    assert_close(&f64_values(pd, "Vorticity"), &curl, "vorticity");
    assert_close(&f64_values(pd, "Q-criterion"), &[-1098.5; 4], "q");
    assert_eq!(out.cells().iter().count(), 1);
    assert_eq!(out.types(), [CellType::Tetra]);
}
