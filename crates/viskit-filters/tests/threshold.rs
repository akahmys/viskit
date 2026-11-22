//! Integration, reference and determinism tests for `Threshold` (ADR-0029).

use std::sync::Arc;

use rayon::ThreadPoolBuilder;
use viskit_core::{
    Array, Association, Attribute, Attributes, CellArray, CellType, DataArray, ImageData, Points,
    UnstructuredGrid,
};
use viskit_filters::{Error, Filter, PointMode, ScalarSource, Threshold};

fn make_points_f64(coords: &[[f64; 3]]) -> Points {
    let flat: Vec<f64> = coords.iter().flat_map(|c| *c).collect();
    Points::new(DataArray::F64(Arc::from(flat))).expect("points")
}

fn make_points_f32(coords: &[[f32; 3]]) -> Points {
    let flat: Vec<f32> = coords.iter().flat_map(|c| *c).collect();
    Points::new(DataArray::F32(Arc::from(flat))).expect("points")
}

fn f64_attr(name: &str, values: &[f64]) -> Array {
    Array::new(name, 1, DataArray::F64(Arc::from(values.to_vec()))).expect("array")
}

fn i32_attr(name: &str, values: &[i32]) -> Array {
    Array::new(name, 1, DataArray::I32(Arc::from(values.to_vec()))).expect("array")
}

fn mixed_unstructured_grid() -> UnstructuredGrid {
    // 13 referenced points + 1 unused trailing point (index 13).
    // Cell 0: Tetra (0,1,2,3) -> scalar 1.0
    // Cell 1: Tri   (4,5,6)   -> scalar 2.0
    // Cell 2: Quad  (7,8,9,10)-> scalar 3.0
    // Cell 3: Line  (11,12)   -> scalar NaN
    // Cell 4: 0-pt Polygon () -> scalar 2.0
    let coords = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [2.0, 0.0, 0.0],
        [3.0, 0.0, 0.0],
        [2.0, 1.0, 0.0],
        [4.0, 0.0, 0.0],
        [5.0, 0.0, 0.0],
        [5.0, 1.0, 0.0],
        [4.0, 1.0, 0.0],
        [6.0, 0.0, 0.0],
        [7.0, 0.0, 0.0],
        [99.0, 99.0, 99.0],
    ];
    let cells = CellArray::new(
        Arc::from([0, 4, 7, 11, 13, 13]),
        Arc::from([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
    )
    .expect("cells");
    let types = Arc::from([
        CellType::Tetra,
        CellType::Triangle,
        CellType::Quad,
        CellType::Line,
        CellType::Polygon,
    ]);
    let mut cell_data = Attributes::new();
    let ci = cell_data.push(f64_attr("cval", &[1.0, 2.0, 3.0, f64::NAN, 2.0]));
    cell_data.set_active(Attribute::Scalars, ci).expect("active cell scalars");
    cell_data.push(i32_attr("cid", &[10, 20, 30, 40, 50]));

    let pids: Vec<i32> = (100..114).collect();
    let mut point_data = Attributes::new();
    let pi = point_data.push(i32_attr("pid", &pids));
    point_data.set_active(Attribute::Scalars, pi).expect("active point scalars");

    let mut field_data = Attributes::new();
    field_data.push(i32_attr("meta", &[42, 99]));

    UnstructuredGrid::new(make_points_f64(&coords), cells, types)
        .expect("grid")
        .with_point_data(point_data)
        .expect("point data")
        .with_cell_data(cell_data)
        .expect("cell data")
        .with_field_data(field_data)
}

fn cell_i32(grid: &UnstructuredGrid, name: &str) -> Vec<i32> {
    let DataArray::I32(vals) = grid.cell_data().get(name).expect("cell array").data() else {
        panic!("expected i32");
    };
    vals.to_vec()
}

fn point_i32(grid: &UnstructuredGrid, name: &str) -> Vec<i32> {
    let DataArray::I32(vals) = grid.point_data().get(name).expect("point array").data() else {
        panic!("expected i32");
    };
    vals.to_vec()
}

#[test]
fn unstructured_cell_predicates_boundaries_nan_invert_and_zero_point_cells() {
    let grid = mixed_unstructured_grid();
    let active = ScalarSource::Active(Association::Cell);
    let named = ScalarSource::Named(Association::Cell, "cval".to_owned());

    let between =
        Threshold::between(active.clone(), 1.0, 2.0).expect("between").execute(&grid).expect("run");
    assert_eq!(cell_i32(&between, "cid"), [10, 20]);
    assert_eq!(between.types(), &[CellType::Tetra, CellType::Triangle]);
    assert_eq!(point_i32(&between, "pid"), [100, 101, 102, 103, 104, 105, 106]);

    let inv_between = Threshold::between(named, 1.0, 2.0)
        .expect("between")
        .invert(true)
        .execute(&grid)
        .expect("run");
    assert_eq!(cell_i32(&inv_between, "cid"), [30, 40]);
    assert_eq!(inv_between.types(), &[CellType::Quad, CellType::Line]);
    assert_eq!(point_i32(&inv_between, "pid"), [107, 108, 109, 110, 111, 112]);

    let point =
        Threshold::between(active.clone(), 2.0, 2.0).expect("point").execute(&grid).expect("run");
    assert_eq!(cell_i32(&point, "cid"), [20]);

    let below = Threshold::below(active.clone(), 2.0).expect("below").execute(&grid).expect("run");
    assert_eq!(cell_i32(&below, "cid"), [10, 20]);
    let inv_below = Threshold::below(active.clone(), 2.0)
        .expect("below")
        .invert(true)
        .execute(&grid)
        .expect("run");
    assert_eq!(cell_i32(&inv_below, "cid"), [30, 40]);

    let above = Threshold::above(active.clone(), 2.0).expect("above").execute(&grid).expect("run");
    assert_eq!(cell_i32(&above, "cid"), [20, 30]);
    let inv_above =
        Threshold::above(active, 2.0).expect("above").invert(true).execute(&grid).expect("run");
    assert_eq!(cell_i32(&inv_above, "cid"), [10, 40]);
    assert_eq!(inv_above.field_data(), grid.field_data());
}

fn point_scalar_grid() -> UnstructuredGrid {
    let coords: Vec<[f64; 3]> = (0..6).map(|i| [f64::from(i), 0.0, 0.0]).collect();
    // Cell 0: [5, 3, 1] -> scalars [10, 10, 10]
    // Cell 1: [4, 2, 0] -> scalars [NaN, 10, 1]
    // Cell 2: [0, 1, 2] -> scalars [1, 10, 10]
    // Cell 3: [0, 0, 4] -> scalars [1, 1, NaN]
    // Cell 4: 0-pt polygon () -> always dropped
    let cells = CellArray::new(
        Arc::from([0, 3, 6, 9, 12, 12]),
        Arc::from([5, 3, 1, 4, 2, 0, 0, 1, 2, 0, 0, 4]),
    )
    .expect("cells");
    let types = Arc::from([
        CellType::Triangle,
        CellType::Triangle,
        CellType::Triangle,
        CellType::Triangle,
        CellType::Polygon,
    ]);
    let mut point_data = Attributes::new();
    let si = point_data.push(f64_attr("s", &[1.0, 10.0, 10.0, 10.0, f64::NAN, 10.0]));
    point_data.set_active(Attribute::Scalars, si).expect("active");
    point_data.push(i32_attr("pid", &[0, 1, 2, 3, 4, 5]));
    let mut cell_data = Attributes::new();
    cell_data.push(i32_attr("cid", &[0, 1, 2, 3, 4]));
    UnstructuredGrid::new(make_points_f64(&coords), cells, types)
        .expect("grid")
        .with_point_data(point_data)
        .expect("pd")
        .with_cell_data(cell_data)
        .expect("cd")
}

#[test]
fn unstructured_point_modes_and_ascending_point_compaction() {
    let grid = point_scalar_grid();
    let src = ScalarSource::Active(Association::Point);

    let all = Threshold::between(src.clone(), 5.0, 15.0).expect("t").execute(&grid).expect("run");
    assert_eq!(cell_i32(&all, "cid"), [0]);
    assert_eq!(point_i32(&all, "pid"), [1, 3, 5]);
    assert_eq!(all.cells().connectivity(), &[2, 1, 0]);

    let all_inv = Threshold::between(src.clone(), 5.0, 15.0)
        .expect("t")
        .invert(true)
        .execute(&grid)
        .expect("run");
    assert_eq!(cell_i32(&all_inv, "cid"), [1, 2, 3]);

    let any = Threshold::between(src.clone(), 5.0, 15.0)
        .expect("t")
        .point_mode(PointMode::Any)
        .execute(&grid)
        .expect("run");
    assert_eq!(cell_i32(&any, "cid"), [0, 1, 2]);
    assert_eq!(point_i32(&any, "pid"), [0, 1, 2, 3, 4, 5]);
    assert_eq!(any.cells().connectivity(), &[5, 3, 1, 4, 2, 0, 0, 1, 2]);

    let any_inv = Threshold::between(src, 5.0, 15.0)
        .expect("t")
        .point_mode(PointMode::Any)
        .invert(true)
        .execute(&grid)
        .expect("run");
    assert_eq!(cell_i32(&any_inv, "cid"), [3]);
}

fn precision_fixture() -> UnstructuredGrid {
    let points = make_points_f32(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
    let cells = CellArray::new(Arc::from([0, 3]), Arc::from([0, 1, 2])).expect("cells");
    let mut point_data = Attributes::new();
    point_data.push(f64_attr("dup", &[1.0, 1.0, 1.0]));
    let s_idx = point_data.push(f64_attr("dup", &[10.0, 20.0, 30.0]));
    point_data.set_active(Attribute::Scalars, s_idx).expect("scalars");
    let mut cell_data = Attributes::new();
    for (role, comp, val) in [
        (Attribute::Scalars, 1, 1.0_f32),
        (Attribute::Vectors, 3, 2.0_f32),
        (Attribute::Normals, 3, 3.0_f32),
        (Attribute::TCoords, 2, 4.0_f32),
        (Attribute::Tensors, 9, 5.0_f32),
    ] {
        let data = DataArray::F32(Arc::from(vec![val; comp]));
        let idx = cell_data.push(Array::new(format!("c_{role:?}"), comp, data).expect("arr"));
        cell_data.set_active(role, idx).expect("active");
    }
    UnstructuredGrid::new(points, cells, Arc::from([CellType::Triangle]))
        .expect("grid")
        .with_point_data(point_data)
        .expect("pd")
        .with_cell_data(cell_data)
        .expect("cd")
}

#[test]
fn preserves_point_precision_duplicate_active_roles_and_empty_schema() {
    let grid = precision_fixture();
    let non_empty = Threshold::above(ScalarSource::Active(Association::Point), 5.0)
        .expect("t")
        .execute(&grid)
        .expect("run");
    assert_eq!(non_empty.n_cells(), 1);
    assert!(matches!(non_empty.points().data(), DataArray::F32(_)));
    let kept_active = non_empty.point_data().active(Attribute::Scalars).expect("active");
    assert!(matches!(kept_active.data(), DataArray::F64(v) if v.as_ref() == [10.0, 20.0, 30.0]));
    let roles = [
        Attribute::Scalars,
        Attribute::Vectors,
        Attribute::Normals,
        Attribute::TCoords,
        Attribute::Tensors,
    ];
    for role in roles {
        assert_eq!(non_empty.cell_data().active(role).expect("role").name(), format!("c_{role:?}"));
    }

    let empty = Threshold::above(ScalarSource::Active(Association::Point), 100.0)
        .expect("t")
        .execute(&grid)
        .expect("run");
    assert_eq!((empty.n_points(), empty.n_cells()), (0, 0));
    assert!(matches!(empty.points().data(), DataArray::F32(v) if v.is_empty()));
    assert_eq!(empty.point_data().arrays().len(), 2);
    assert!(empty.point_data().active(Attribute::Scalars).is_some());
    assert_eq!(empty.cell_data().arrays().len(), 5);
    assert!(empty.cell_data().active(Attribute::Tensors).is_some());
}

fn grid_with_scalar_array(data: DataArray) -> UnstructuredGrid {
    let points = make_points_f64(&[
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [2.0, 0.0, 0.0],
        [3.0, 0.0, 0.0],
        [2.0, 1.0, 0.0],
        [4.0, 0.0, 0.0],
        [5.0, 0.0, 0.0],
        [4.0, 1.0, 0.0],
    ]);
    let cells = CellArray::new(Arc::from([0, 3, 6, 9]), Arc::from([0, 1, 2, 3, 4, 5, 6, 7, 8]))
        .expect("cells");
    let types = Arc::from([CellType::Triangle, CellType::Triangle, CellType::Triangle]);
    let mut cell_data = Attributes::new();
    let idx = cell_data.push(Array::new("v", 1, data).expect("arr"));
    cell_data.set_active(Attribute::Scalars, idx).expect("active");
    cell_data.push(i32_attr("cid", &[0, 1, 2]));
    UnstructuredGrid::new(points, cells, types).expect("g").with_cell_data(cell_data).expect("cd")
}

fn expected_bytes(grid: &UnstructuredGrid, name: &str) -> Vec<u64> {
    match grid.cell_data().get(name).expect("cell arr").data() {
        DataArray::F32(v) => v.iter().map(|x| u64::from(x.to_bits())).collect(),
        DataArray::F64(v) => v.iter().map(|x| x.to_bits()).collect(),
        DataArray::I8(v) => v.iter().map(|&x| u64::from(x.cast_unsigned())).collect(),
        DataArray::I16(v) => v.iter().map(|&x| u64::from(x.cast_unsigned())).collect(),
        DataArray::I32(v) => v.iter().map(|&x| u64::from(x.cast_unsigned())).collect(),
        DataArray::I64(v) => v.iter().map(|&x| x.cast_unsigned()).collect(),
        DataArray::U8(v) => v.iter().map(|&x| u64::from(x)).collect(),
        DataArray::U16(v) => v.iter().map(|&x| u64::from(x)).collect(),
        DataArray::U32(v) => v.iter().map(|&x| u64::from(x)).collect(),
        DataArray::U64(v) => v.to_vec(),
    }
}

#[test]
fn supports_all_ten_element_types_including_64_bit_halves() {
    let cases = [
        (DataArray::F32(Arc::from([1.0, 5.0, 9.0])), 4.0, 6.0, vec![5.0_f32.to_bits().into()]),
        (DataArray::F64(Arc::from([1.0, 5.0, 9.0])), 4.0, 6.0, vec![5.0_f64.to_bits()]),
        (DataArray::I8(Arc::from([-5, 5, 20])), 4.0, 6.0, vec![5]),
        (DataArray::I16(Arc::from([-500, 500, 2000])), 400.0, 600.0, vec![500]),
        (
            DataArray::I32(Arc::from([-100_000, 500_000, 900_000])),
            400_000.0,
            600_000.0,
            vec![500_000],
        ),
        (
            DataArray::I64(Arc::from([-(1_i64 << 33) - 7, (2_i64 << 32) + 5, 1_i64 << 53])),
            8_589_934_597.0,
            8_589_934_597.0,
            vec![(2_u64 << 32) + 5],
        ),
        (DataArray::U8(Arc::from([1, 5, 9])), 4.0, 6.0, vec![5]),
        (DataArray::U16(Arc::from([10, 500, 900])), 400.0, 600.0, vec![500]),
        (DataArray::U32(Arc::from([10, 500_000, 900_000])), 400_000.0, 600_000.0, vec![500_000]),
        (
            DataArray::U64(Arc::from([7, (2_u64 << 32) + 5, 1_u64 << 53])),
            8_589_934_597.0,
            8_589_934_597.0,
            vec![(2_u64 << 32) + 5],
        ),
    ];
    for (arr, lo, hi, expected) in cases {
        let grid = grid_with_scalar_array(arr);
        let out = Threshold::between(ScalarSource::Active(Association::Cell), lo, hi)
            .expect("t")
            .execute(&grid)
            .expect("run");
        assert_eq!(cell_i32(&out, "cid"), [1]);
        assert_eq!(expected_bytes(&out, "v"), expected);
    }
    let neg_i64 = grid_with_scalar_array(DataArray::I64(Arc::from([
        -(1_i64 << 33) - 8,
        -(1_i64 << 33) - 7,
        0,
    ])));
    let out = Threshold::between(
        ScalarSource::Active(Association::Cell),
        -8_589_934_599.0,
        -8_589_934_599.0,
    )
    .expect("t")
    .execute(&neg_i64)
    .expect("run");
    assert_eq!(cell_i32(&out, "cid"), [1]);
}

fn push_typed_two_component_arrays(attrs: &mut Attributes, tuples: usize) {
    let n = u8::try_from(tuples * 2).expect("small");
    let typed: [(&str, DataArray); 10] = [
        ("m_f32", DataArray::F32(Arc::from((0..n).map(f32::from).collect::<Vec<_>>()))),
        ("m_f64", DataArray::F64(Arc::from((0..n).map(f64::from).collect::<Vec<_>>()))),
        (
            "m_i8",
            DataArray::I8(Arc::from(
                (0..n).map(|i| i8::try_from(i).expect("i8")).collect::<Vec<_>>(),
            )),
        ),
        ("m_i16", DataArray::I16(Arc::from((0..n).map(i16::from).collect::<Vec<_>>()))),
        ("m_i32", DataArray::I32(Arc::from((0..n).map(i32::from).collect::<Vec<_>>()))),
        ("m_i64", DataArray::I64(Arc::from((0..n).map(i64::from).collect::<Vec<_>>()))),
        ("m_u8", DataArray::U8(Arc::from((0..n).collect::<Vec<_>>()))),
        ("m_u16", DataArray::U16(Arc::from((0..n).map(u16::from).collect::<Vec<_>>()))),
        ("m_u32", DataArray::U32(Arc::from((0..n).map(u32::from).collect::<Vec<_>>()))),
        ("m_u64", DataArray::U64(Arc::from((0..n).map(u64::from).collect::<Vec<_>>()))),
    ];
    for (name, data) in typed {
        attrs.push(Array::new(name, 2, data).expect("arr"));
    }
}

#[test]
fn gathers_multicomponent_arrays_of_every_element_type() {
    let mut grid = mixed_unstructured_grid();
    let mut cell_data = grid.cell_data().clone();
    let mut point_data = grid.point_data().clone();
    push_typed_two_component_arrays(&mut cell_data, grid.n_cells());
    push_typed_two_component_arrays(&mut point_data, grid.n_points());
    grid = grid.with_cell_data(cell_data).expect("cd").with_point_data(point_data).expect("pd");
    let out = Threshold::between(ScalarSource::Active(Association::Cell), 2.0, 2.0)
        .expect("t")
        .execute(&grid)
        .expect("run");
    let names =
        ["m_f32", "m_f64", "m_i8", "m_i16", "m_i32", "m_i64", "m_u8", "m_u16", "m_u32", "m_u64"];
    for name in names {
        assert_eq!(out.cell_data().get(name).expect("c").tuples(), 1);
        assert_eq!(out.point_data().get(name).expect("p").tuples(), 3);
    }
    assert_eq!(expected_bytes(&out, "m_u64"), [2, 3]);
}

#[test]
fn image_data_three_dimensional() {
    // 3D [4, 3, 3] -> 36 pts, 12 cells across multiple rows and z-slices, negative z spacing.
    let mut cell_data = Attributes::new();
    let cs = cell_data.push(f64_attr("c", &(0..12).map(f64::from).collect::<Vec<_>>()));
    cell_data.set_active(Attribute::Scalars, cs).expect("active");
    let img3 = ImageData::new([4, 3, 3], [1.5, -2.25, 3.75], [0.5, 2.0, -3.5])
        .expect("img")
        .with_cell_data(cell_data)
        .expect("cd");
    let out3 = Threshold::between(ScalarSource::Active(Association::Cell), 4.0, 7.0)
        .expect("t")
        .execute(&img3)
        .expect("run");
    assert_eq!(out3.n_cells(), 4);

    let cell7 = Threshold::between(ScalarSource::Active(Association::Cell), 7.0, 7.0)
        .expect("t")
        .execute(&img3)
        .expect("run");
    assert_eq!(cell7.types(), &[CellType::Voxel]);
    assert_eq!(cell7.cells().connectivity(), &[0, 1, 2, 3, 4, 5, 6, 7]);
    let DataArray::F64(pts7) = cell7.points().data() else { panic!("f64") };
    assert_eq!(
        pts7.as_ref(),
        &[
            2.0, -2.25, 0.25, 2.5, -2.25, 0.25, 2.0, -0.25, 0.25, 2.5, -0.25, 0.25, 2.0, -2.25,
            -3.25, 2.5, -2.25, -3.25, 2.0, -0.25, -3.25, 2.5, -0.25, -3.25,
        ]
    );
    let cell4 = Threshold::between(ScalarSource::Active(Association::Cell), 4.0, 4.0)
        .expect("t")
        .execute(&img3)
        .expect("run");
    let DataArray::F64(pts4) = cell4.points().data() else { panic!("f64") };
    assert_eq!(pts4[0..3], [2.0, -0.25, 3.75]);
}

#[test]
fn image_data_two_to_zero_dimensions() {
    for (dims, expected_type, expected_pts) in [
        ([4, 3, 1], CellType::Pixel, 4),
        ([4, 1, 3], CellType::Pixel, 4),
        ([1, 4, 3], CellType::Pixel, 4),
        ([4, 1, 1], CellType::Line, 2),
        ([1, 4, 1], CellType::Line, 2),
        ([1, 1, 4], CellType::Line, 2),
        ([1, 1, 1], CellType::Vertex, 1),
    ] {
        let mut cd = Attributes::new();
        let n = (dims[0] - 1).max(1) * (dims[1] - 1).max(1) * (dims[2] - 1).max(1);
        let idx = cd.push(f64_attr("c", &(0..n).map(|x| x as f64).collect::<Vec<_>>()));
        cd.set_active(Attribute::Scalars, idx).expect("active");
        let img = ImageData::new(dims, [1.0, 2.0, 3.0], [0.5, 1.5, 2.5])
            .expect("img")
            .with_cell_data(cd)
            .expect("cd");
        let out = Threshold::between(ScalarSource::Active(Association::Cell), 0.0, 0.0)
            .expect("t")
            .execute(&img)
            .expect("run");
        assert_eq!(out.types(), &[expected_type]);
        assert_eq!(out.n_points(), expected_pts);
    }
}

#[test]
fn image_data_empty_dimensions_produce_empty_grid_preserving_schema() {
    for dims in [[0, 3, 2], [3, 0, 2], [3, 2, 0]] {
        let mut pd = Attributes::new();
        let idx = pd.push(f64_attr("p", &[]));
        pd.set_active(Attribute::Scalars, idx).expect("active");
        let empty =
            ImageData::new(dims, [0.0; 3], [1.0; 3]).expect("img").with_point_data(pd).expect("pd");
        let out = Threshold::above(ScalarSource::Active(Association::Point), 0.0)
            .expect("t")
            .execute(&empty)
            .expect("run");
        assert_eq!((out.n_points(), out.n_cells()), (0, 0));
        assert!(out.point_data().active(Attribute::Scalars).is_some());
    }
}

#[test]
fn errors_cover_missing_and_multicomponent_arrays_including_empty_grids() {
    let empty_img = ImageData::new([0, 2, 2], [0.0; 3], [1.0; 3]).expect("img");
    let t_active_pt = Threshold::above(ScalarSource::Active(Association::Point), 0.0).expect("t");
    assert_eq!(
        t_active_pt.execute(&empty_img),
        Err(Error::MissingActiveScalars(Association::Point))
    );

    let t_named_cell =
        Threshold::above(ScalarSource::Named(Association::Cell, "nope".to_owned()), 0.0)
            .expect("t");
    assert_eq!(
        t_named_cell.execute(&empty_img),
        Err(Error::MissingArray { association: Association::Cell, name: "nope".to_owned() })
    );

    let mut pd = Attributes::new();
    pd.push(Array::new("vec", 3, DataArray::F32(Arc::from([]))).expect("arr"));
    let empty_ug = UnstructuredGrid::new(make_points_f64(&[]), CellArray::empty(), Arc::from([]))
        .expect("ug")
        .with_point_data(pd)
        .expect("pd");
    let t_vec = Threshold::above(ScalarSource::Named(Association::Point, "vec".to_owned()), 0.0)
        .expect("t");
    assert_eq!(
        t_vec.execute(&empty_ug),
        Err(Error::ScalarComponents { name: "vec".to_owned(), components: 3 })
    );
}

#[test]
fn thread_count_does_not_change_output() {
    let n_cells = 150_usize;
    let mut coords = Vec::with_capacity(n_cells * 3);
    let mut offsets = vec![0_i64];
    let mut conn = Vec::with_capacity(n_cells * 3);
    let mut scalars = Vec::with_capacity(n_cells);
    for c in 0..n_cells {
        let x = c as f64;
        coords.extend([[x, 0.0, 0.0], [x + 0.5, 0.0, 0.0], [x, 0.5, 0.0]]);
        let base = i64::try_from(c * 3).expect("small");
        conn.extend([base, base + 1, base + 2]);
        offsets.push(base + 3);
        scalars.push(((c * 17) % 100) as f64);
    }
    let mut cd = Attributes::new();
    let idx = cd.push(f64_attr("s", &scalars));
    cd.set_active(Attribute::Scalars, idx).expect("active");
    let ug = UnstructuredGrid::new(
        make_points_f64(&coords),
        CellArray::new(Arc::from(offsets), Arc::from(conn)).expect("cells"),
        Arc::from(vec![CellType::Triangle; n_cells]),
    )
    .expect("ug")
    .with_cell_data(cd)
    .expect("cd");

    let mut img_pd = Attributes::new();
    let img_idx =
        img_pd.push(f64_attr("p", &(0..1000).map(|i| ((i * 13) % 97) as f64).collect::<Vec<_>>()));
    img_pd.set_active(Attribute::Scalars, img_idx).expect("active");
    let img = ImageData::new([10, 10, 10], [1.0, 2.0, 3.0], [0.5, 1.5, 2.5])
        .expect("img")
        .with_point_data(img_pd)
        .expect("pd");

    let ug_filter =
        Threshold::between(ScalarSource::Active(Association::Cell), 20.0, 70.0).expect("t");
    let img_filter =
        Threshold::between(ScalarSource::Active(Association::Point), 25.0, 75.0).expect("t");
    let pool1 = ThreadPoolBuilder::new().num_threads(1).build().expect("pool1");
    let pool4 = ThreadPoolBuilder::new().num_threads(4).build().expect("pool4");
    let (ug1, img1) = pool1
        .install(|| (ug_filter.execute(&ug).expect("u1"), img_filter.execute(&img).expect("i1")));
    let (ug4, img4) = pool4
        .install(|| (ug_filter.execute(&ug).expect("u4"), img_filter.execute(&img).expect("i4")));
    assert_eq!(ug1, ug4);
    assert_eq!(img1, img4);
}
