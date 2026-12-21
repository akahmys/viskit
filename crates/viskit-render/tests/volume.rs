//! Tests for `TransferFunction` and `Actor::volume` packing and validation (ADR-0047).

use std::sync::Arc;

use viskit_core::{
    Array, Attribute, Attributes, CellArray, DataArray, DataObject, ImageData, LEAF_VALUES,
    MultiBlock, Points, PolyData, SparseVolume, UnstructuredGrid,
};
use viskit_render::{Actor, ColourMap, Error, TransferFunction};

const OPACITY_TOL: f64 = 1e-12;

fn sample_map() -> ColourMap {
    ColourMap::new(vec![(0.0, [20, 60, 220]), (1.0, [220, 160, 20])], [10.0, 90.0], [0, 0, 0])
        .expect("map")
}

#[test]
fn transfer_function_validates_stops_and_interpolates_opacity_with_clamping() {
    let map = sample_map();
    assert!(matches!(TransferFunction::new(map.clone(), vec![]), Err(Error::ParallelScale(_))));
    assert!(matches!(
        TransferFunction::new(map.clone(), vec![(f64::NAN, 0.5)]),
        Err(Error::ParallelScale(_))
    ));
    assert!(matches!(
        TransferFunction::new(map.clone(), vec![(0.0, f64::INFINITY)]),
        Err(Error::ParallelScale(_))
    ));
    assert!(matches!(
        TransferFunction::new(map.clone(), vec![(0.0, -0.01)]),
        Err(Error::ParallelScale(_))
    ));
    assert!(matches!(
        TransferFunction::new(map.clone(), vec![(0.0, 1.01)]),
        Err(Error::ParallelScale(_))
    ));
    assert!(matches!(
        TransferFunction::new(map.clone(), vec![(10.0, 0.1), (10.0, 0.5)]),
        Err(Error::ParallelScale(_))
    ));
    assert!(matches!(
        TransferFunction::new(map.clone(), vec![(20.0, 0.1), (10.0, 0.5)]),
        Err(Error::ParallelScale(_))
    ));

    // Three stops with non-zero, non-unit spans (20 and 50) and non-monotonic opacity.
    let tf = TransferFunction::new(map, vec![(10.0, 0.1), (30.0, 0.7), (80.0, 0.2)]).expect("tf");
    assert!((tf.opacity(f64::NAN) - 0.0).abs() < OPACITY_TOL);
    assert!((tf.opacity(f64::INFINITY) - 0.0).abs() < OPACITY_TOL);
    assert!((tf.opacity(5.0) - 0.1).abs() < OPACITY_TOL);
    assert!((tf.opacity(10.0) - 0.1).abs() < OPACITY_TOL);
    assert!((tf.opacity(15.0) - 0.25).abs() < OPACITY_TOL);
    assert!((tf.opacity(30.0) - 0.7).abs() < OPACITY_TOL);
    assert!((tf.opacity(50.0) - 0.5).abs() < OPACITY_TOL);
    assert!((tf.opacity(80.0) - 0.2).abs() < OPACITY_TOL);
    assert!((tf.opacity(100.0) - 0.2).abs() < OPACITY_TOL);
}

fn image_with_scalars(
    dims: [usize; 3],
    origin: [f64; 3],
    spacing: [f64; 3],
    data: DataArray,
    components: usize,
) -> ImageData {
    let mut pd = Attributes::new();
    let si = pd.push(Array::new("s", components, data).expect("arr"));
    pd.set_active(Attribute::Scalars, si).expect("active");
    ImageData::new(dims, origin, spacing).expect("img").with_point_data(pd).expect("pd")
}

#[test]
fn actor_volume_refuses_bad_step_and_unsupported_datasets() {
    let tf = TransferFunction::new(sample_map(), vec![(10.0, 0.0), (90.0, 1.0)]).expect("tf");
    let ok_img = image_with_scalars(
        [2, 2, 2],
        [0.0; 3],
        [1.0; 3],
        DataArray::F64(Arc::from([20.0_f64; 8])),
        1,
    );
    let ok_obj = DataObject::Image(ok_img);

    assert!(matches!(Actor::volume(&ok_obj, &tf, f64::NAN), Err(Error::ParallelScale(_))));
    assert!(matches!(Actor::volume(&ok_obj, &tf, 0.0), Err(Error::ParallelScale(_))));
    assert!(matches!(Actor::volume(&ok_obj, &tf, -0.5), Err(Error::ParallelScale(_))));
    assert!(Actor::volume(&ok_obj, &tf, 0.5).is_ok());

    let empty_pts = Points::new(DataArray::F64(Arc::from(Vec::<f64>::new()))).expect("pts");
    let poly = PolyData::new(
        empty_pts.clone(),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
        CellArray::empty(),
    )
    .expect("poly");
    assert_eq!(Actor::volume(&DataObject::Poly(poly), &tf, 0.5), Err(Error::NotSliced("PolyData")));
    let ug = UnstructuredGrid::new(empty_pts, CellArray::empty(), Arc::from([])).expect("ug");
    assert_eq!(
        Actor::volume(&DataObject::Unstructured(ug), &tf, 0.5),
        Err(Error::NotSliced("UnstructuredGrid"))
    );
    assert_eq!(
        Actor::volume(&DataObject::Multi(MultiBlock::new()), &tf, 0.5),
        Err(Error::NotSliced("MultiBlock"))
    );
}

#[test]
fn actor_volume_refuses_non_finite_grid_and_bad_scalars() {
    let tf = TransferFunction::new(sample_map(), vec![(10.0, 0.0), (90.0, 1.0)]).expect("tf");
    let bad_origin = image_with_scalars(
        [2, 2, 2],
        [f64::NAN, 0.0, 0.0],
        [1.0; 3],
        DataArray::F32(Arc::from([1.0_f32; 8])),
        1,
    );
    assert_eq!(Actor::volume(&DataObject::Image(bad_origin), &tf, 0.5), Err(Error::GridNotFinite));
    let bad_spacing = image_with_scalars(
        [2, 2, 2],
        [0.0; 3],
        [1.0, f64::INFINITY, 1.0],
        DataArray::F32(Arc::from([1.0_f32; 8])),
        1,
    );
    assert_eq!(Actor::volume(&DataObject::Image(bad_spacing), &tf, 0.5), Err(Error::GridNotFinite));

    let no_scal = ImageData::new([2, 2, 2], [0.0; 3], [1.0; 3]).expect("img");
    assert_eq!(Actor::volume(&DataObject::Image(no_scal), &tf, 0.5), Err(Error::NoScalars));

    let vec_scal = image_with_scalars(
        [2, 2, 2],
        [0.0; 3],
        [1.0; 3],
        DataArray::F32(Arc::from([1.0_f32; 24])),
        3,
    );
    assert_eq!(
        Actor::volume(&DataObject::Image(vec_scal), &tf, 0.5),
        Err(Error::ScalarComponents(3))
    );
}

#[test]
fn actor_volume_packs_empty_and_multi_leaf_sparse_volumes_voxel_for_voxel() {
    let tf = TransferFunction::new(sample_map(), vec![(10.0, 0.0), (90.0, 1.0)]).expect("tf");

    // Empty sparse volume packs to a single background voxel at [0, 0, 0].
    let empty_sparse = SparseVolume::new(42.5, vec![], Arc::from([]), vec![]).expect("empty");
    let empty_dense =
        image_with_scalars([1, 1, 1], [0.0; 3], [1.0; 3], DataArray::F32(Arc::from([42.5_f32])), 1);
    assert_eq!(
        Actor::volume(&DataObject::Sparse(empty_sparse), &tf, 0.5),
        Actor::volume(&DataObject::Image(empty_dense), &tf, 0.5)
    );

    // Two leaves at [-8, 8, 16] and [16, 16, 32] -> bounding dims [32, 16, 24] (all distinct,
    // all lo[a] != 0 so o[a] - lo[a] != o[a] + lo[a]).
    let origins = [[-8_i32, 8, 16], [16, 16, 32]];
    let lo = [-8_i32, 8, 16];
    let dims = [32_usize, 16, 24];
    let bg = -7.25_f32;
    let mut dense = vec![bg; dims[0] * dims[1] * dims[2]];
    let mut leaf_vals = Vec::with_capacity(2 * LEAF_VALUES);
    for (li, &o) in origins.iter().enumerate() {
        for k in 0..8_usize {
            for j in 0..8_usize {
                for i in 0..8_usize {
                    let v = f32::from(u16::try_from(li * 1000 + i + j * 10 + k * 100).expect("v"));
                    leaf_vals.push(v);
                    let gx = usize::try_from(o[0] - lo[0]).expect("gx") + i;
                    let gy = usize::try_from(o[1] - lo[1]).expect("gy") + j;
                    let gz = usize::try_from(o[2] - lo[2]).expect("gz") + k;
                    dense[gx + gy * dims[0] + gz * dims[0] * dims[1]] = v;
                }
            }
        }
    }
    let sparse = SparseVolume::new(bg, origins.to_vec(), Arc::from(leaf_vals), vec![])
        .expect("two-leaf sparse");
    let expected_img =
        image_with_scalars(dims, lo.map(f64::from), [1.0; 3], DataArray::F32(Arc::from(dense)), 1);
    assert_eq!(
        Actor::volume(&DataObject::Sparse(sparse), &tf, 0.5),
        Actor::volume(&DataObject::Image(expected_img), &tf, 0.5)
    );
}
