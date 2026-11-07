//! Grids the format and oracle tests write, built to reach every kind of array and cell
//! docs/formats.md §2 names.

use std::sync::Arc;

use viskit_core::{
    Array, Attribute, Attributes, CellArray, CellType, DataArray, ImageData, MultiBlock, Points,
    PolyData, UnstructuredGrid,
};

/// A name with every character docs/formats.md §2 escapes.
const AWKWARD_NAME: &str = "a&b <c> \"d\" 'e'\tf\ng\rh é";

fn array(name: &str, components: usize, data: DataArray) -> Array {
    Array::new(name, components, data).expect("array")
}

/// Ten point arrays, one of each element type, over `n` points, values distinct and some
/// negative, `Float64` with three components.
fn every_element_type(n: usize) -> Attributes {
    let k = |i: usize| i64::try_from(i).expect("small");
    let mut data = Attributes::new();
    let f: Vec<f32> = (0..n).map(|i| (k(i) as f32) * -0.5 + 0.25).collect();
    data.push(array("f32", 1, DataArray::F32(f.into())));
    let f: Vec<f64> = (0..3 * n).map(|i| (k(i) as f64) / 3.0 - 1.0).collect();
    let vectors = data.push(array("f64", 3, DataArray::F64(f.into())));
    data.push(array(
        "i8",
        1,
        DataArray::I8((0..n).map(|i| -(i8::try_from(i).expect("small"))).collect()),
    ));
    data.push(array(
        "i16",
        1,
        DataArray::I16((0..n).map(|i| -300 * i16::try_from(i).expect("small")).collect()),
    ));
    data.push(array(
        "i32",
        1,
        DataArray::I32((0..n).map(|i| i32::MIN + i32::try_from(i).expect("small")).collect()),
    ));
    data.push(array("i64", 1, DataArray::I64((0..n).map(|i| i64::MIN + k(i)).collect())));
    data.push(array(
        "u8",
        1,
        DataArray::U8((0..n).map(|i| 250 - u8::try_from(i).expect("small")).collect()),
    ));
    data.push(array(
        "u16",
        1,
        DataArray::U16((0..n).map(|i| 60_000 + u16::try_from(i).expect("small")).collect()),
    ));
    data.push(array(
        "u32",
        1,
        DataArray::U32((0..n).map(|i| u32::MAX - u32::try_from(i).expect("small")).collect()),
    ));
    data.push(array(
        "u64",
        1,
        DataArray::U64((0..n).map(|i| u64::MAX - u64::try_from(i).expect("small")).collect()),
    ));
    data.set_active(Attribute::Scalars, 0).expect("active");
    data.set_active(Attribute::Vectors, vectors).expect("active");
    data
}

/// Over seven `Float64` points, a regular pentagon in z = 0 (points 2 to 6), a tetrahedron
/// standing on its centre (points 0, 1, 2, 3, positively oriented as VTK orders a
/// tetrahedron), and a poly-line from a corner up to the apex; with arrays of every element
/// type on the points, three on the cells, one named [`AWKWARD_NAME`] holding extreme
/// values and one of unit normals active as such, and field data of two components.
pub fn mixed() -> UnstructuredGrid {
    let mut coordinates = vec![0.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    for k in 0..5 {
        let angle = f64::from(k) * std::f64::consts::TAU / 5.0;
        coordinates.extend([angle.cos(), angle.sin(), 0.0]);
    }
    let points = Points::new(DataArray::F64(coordinates.into())).expect("points");
    let cells =
        CellArray::new(Arc::from([0, 4, 9, 12]), Arc::from([0, 1, 2, 3, 2, 3, 4, 5, 6, 6, 0, 1]))
            .expect("cells");
    let types = Arc::from([CellType::Tetra, CellType::Polygon, CellType::PolyLine]);
    let mut cell_data = Attributes::new();
    cell_data.push(array("id", 1, DataArray::I32(vec![7, 8, 9].into())));
    cell_data.push(array(
        AWKWARD_NAME,
        3,
        DataArray::F32(
            vec![1.0, -1.0, f32::MAX, f32::MIN_POSITIVE, 0.0, -0.0, f32::INFINITY, -2.5, 1e-40]
                .into(),
        ),
    ));
    // Unit normals, active as such: an array of other values made active would be drawn
    // with broken lighting (TESTING.md T8).
    let normals = cell_data.push(array(
        "normals",
        3,
        DataArray::F32(vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0].into()),
    ));
    cell_data.set_active(Attribute::Normals, normals).expect("active");
    let mut field_data = Attributes::new();
    field_data.push(array("time", 2, DataArray::F64(vec![0.25, 0.5, 0.75, 1.0].into())));
    UnstructuredGrid::new(points, cells, types)
        .expect("grid")
        .with_point_data(every_element_type(7))
        .expect("point data")
        .with_cell_data(cell_data)
        .expect("cell data")
        .with_field_data(field_data)
}

/// Each cell type's points, in the order VTK 9.7.2 gives its parametric coordinates
/// (`GetParametricCoords`), for the fixed types; a shape of their own for the rest.
const SHAPES: [(CellType, &[[f32; 3]]); 14] = [
    (CellType::Vertex, &[[0.0, 0.0, 0.0]]),
    (CellType::PolyVertex, &[[0.0, 0.0, 0.0], [0.5, 0.5, 0.0], [1.0, 1.0, 0.0]]),
    (CellType::Line, &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]),
    (CellType::PolyLine, &[[0.0, 0.0, 0.0], [0.5, 1.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 1.0]]),
    (CellType::Triangle, &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]),
    (
        CellType::TriangleStrip,
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.5, 0.0], [1.0, 0.5, 0.0], [0.0, 1.0, 0.0]],
    ),
    (
        CellType::Polygon,
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.6, 0.0], [0.5, 1.0, 0.0], [0.0, 0.6, 0.0]],
    ),
    (CellType::Pixel, &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]]),
    (CellType::Quad, &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]]),
    (CellType::Tetra, &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]),
    (
        CellType::Voxel,
        &[
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [0.0, 1.0, 1.0],
            [1.0, 1.0, 1.0],
        ],
    ),
    (
        CellType::Hexahedron,
        &[
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ],
    ),
    (
        CellType::Wedge,
        &[
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [0.0, 1.0, 1.0],
        ],
    ),
    (
        CellType::Pyramid,
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0], [0.5, 0.5, 1.0]],
    ),
];

/// One cell of each of VTK's linear types, 1 to 14, side by side along x, each a unit cell
/// of its own `Float32` points, with each cell's type number as cell data to colour by.
pub fn every_cell_type() -> UnstructuredGrid {
    let mut coordinates = Vec::new();
    let mut offsets = vec![0];
    let mut connectivity = Vec::new();
    for (slot, (_, shape)) in (0_u8..).zip(SHAPES) {
        for &[x, y, z] in shape {
            connectivity.push(i64::try_from(coordinates.len() / 3).expect("small"));
            coordinates.extend([x + 2.0 * f32::from(slot), y, z]);
        }
        offsets.push(i64::try_from(connectivity.len()).expect("small"));
    }
    let types: Vec<CellType> = SHAPES.iter().map(|&(cell_type, _)| cell_type).collect();
    let ids: Vec<u8> = types.iter().map(|t| t.id()).collect();
    let mut cell_data = Attributes::new();
    let type_ids = cell_data.push(array("cell type", 1, DataArray::U8(ids.into())));
    cell_data.set_active(Attribute::Scalars, type_ids).expect("active");
    let points = Points::new(DataArray::F32(coordinates.into())).expect("points");
    let cells = CellArray::new(offsets.into(), connectivity.into()).expect("cells");
    UnstructuredGrid::new(points, cells, types.into())
        .expect("grid")
        .with_cell_data(cell_data)
        .expect("cell data")
}

/// No points and no cells.
pub fn empty() -> UnstructuredGrid {
    let points = Points::new(DataArray::F32(Arc::from([]))).expect("points");
    UnstructuredGrid::new(points, CellArray::empty(), Arc::from([])).expect("grid")
}

/// Polygonal data over nine `Float32` points of a
/// 3 × 3 grid in z = 0: a vertex, a poly-line, two quadrilaterals (the left column, so that
/// polygons and strips differ in number) and a triangle strip (the right column), numbered
/// in VTK's order, with a scalar on the points and the cells.
pub fn poly() -> PolyData {
    let coordinates: Vec<f32> =
        (0..9).flat_map(|k: u8| [f32::from(k % 3), f32::from(k / 3), 0.0]).collect();
    let points = Points::new(DataArray::F32(coordinates.into())).expect("points");
    let cells = |offsets: &[i64], connectivity: &[i64]| {
        CellArray::new(Arc::from(offsets), Arc::from(connectivity)).expect("cells")
    };
    let verts = cells(&[0, 1], &[4]);
    let lines = cells(&[0, 3], &[0, 1, 2]);
    let polys = cells(&[0, 4, 8], &[0, 1, 4, 3, 3, 4, 7, 6]);
    let strips = cells(&[0, 6], &[1, 2, 4, 5, 7, 8]);
    let mut point_data = Attributes::new();
    let height: Vec<f64> = (0..9).map(|k| f64::from(k) / 8.0).collect();
    let s = point_data.push(array("height", 1, DataArray::F64(height.into())));
    point_data.set_active(Attribute::Scalars, s).expect("active");
    let mut cell_data = Attributes::new();
    cell_data.push(array("kind", 1, DataArray::I16(vec![1, 4, 7, 7, 6].into())));
    PolyData::new(points, verts, lines, polys, strips)
        .expect("data")
        .with_point_data(point_data)
        .expect("point data")
        .with_cell_data(cell_data)
        .expect("cell data")
}

/// Polygonal data of no points and no cells.
pub fn empty_poly() -> PolyData {
    let points = Points::new(DataArray::F64(Arc::from([]))).expect("points");
    let empty = CellArray::empty;
    PolyData::new(points, empty(), empty(), empty(), empty()).expect("data")
}

/// A 4 × 3 × 2 image whose origin and spacing are decimals hard to write back exactly,
/// with a vector on the points, a scalar on the cells, and field data.
pub fn image() -> ImageData {
    let origin = [0.1, -0.0, 1e-30];
    let spacing = [1.0 / 3.0, 2.5e10, 7e-9];
    let mut point_data = Attributes::new();
    let flow: Vec<f32> = (0..72).map(|k: u8| f32::from(k) * 0.25 - 4.0).collect();
    let v = point_data.push(array("flow", 3, DataArray::F32(flow.into())));
    point_data.set_active(Attribute::Vectors, v).expect("active");
    let mut cell_data = Attributes::new();
    let s = cell_data.push(array("cell", 1, DataArray::U32((0..6).collect())));
    cell_data.set_active(Attribute::Scalars, s).expect("active");
    let mut field_data = Attributes::new();
    field_data.push(array("step", 1, DataArray::I64(vec![42].into())));
    ImageData::new([4, 3, 2], origin, spacing)
        .expect("image")
        .with_point_data(point_data)
        .expect("point data")
        .with_cell_data(cell_data)
        .expect("cell data")
        .with_field_data(field_data)
}

/// A flat 5 × 4 × 1 image, its cells counted as VTK counts a plane's, with a scalar on the
/// points to colour by.
pub fn flat_image() -> ImageData {
    let mut point_data = Attributes::new();
    let wave: Vec<f64> = (0..20).map(|k| (f64::from(k) * 0.7).sin()).collect();
    let s = point_data.push(array("wave", 1, DataArray::F64(wave.into())));
    point_data.set_active(Attribute::Scalars, s).expect("active");
    ImageData::new([5, 4, 1], [-1.0, -1.0, 0.0], [0.5, 0.5, 1.0])
        .expect("image")
        .with_point_data(point_data)
        .expect("point data")
}

/// An image of no points.
pub fn empty_image() -> ImageData {
    ImageData::new([0, 0, 0], [0.0; 3], [1.0; 3]).expect("image")
}

/// 8192 `Float64` points, 6 pieces of 32768 bytes exactly, in one poly-vertex whose
/// connectivity is 2 pieces exactly, with point arrays of 1 piece exactly (`Float32`), half
/// a piece (`Int16`) and 3 pieces exactly (`UInt8` of 12 components), so that compressed
/// blocks of one piece, many, and a short last piece are read back.
pub fn large() -> UnstructuredGrid {
    let n: u16 = 8192;
    let coordinates: Vec<f64> = (0..3 * u32::from(n)).map(|k| f64::from(k).sqrt()).collect();
    let points = Points::new(DataArray::F64(coordinates.into())).expect("points");
    let connectivity: Vec<i64> = (0..i64::from(n)).collect();
    let cells = CellArray::new(Arc::from([0, i64::from(n)]), connectivity.into()).expect("cells");
    let mut point_data = Attributes::new();
    let f: Vec<f32> = (0..n).map(|k| f32::from(k).sin()).collect();
    point_data.push(array("full piece", 1, DataArray::F32(f.into())));
    let h: Vec<i16> = (0..n).map(|k| i16::try_from(k).expect("small") - 4096).collect();
    point_data.push(array("half piece", 1, DataArray::I16(h.into())));
    let b: Vec<u8> =
        (0..u32::from(n) * 12).map(|k| u8::try_from(k * 7 % 256).expect("byte")).collect();
    point_data.push(array("bytes", 12, DataArray::U8(b.into())));
    UnstructuredGrid::new(points, cells, Arc::from([CellType::PolyVertex]))
        .expect("grid")
        .with_point_data(point_data)
        .expect("point data")
}

/// A tree of every kind of dataset: an image named with characters to escape, a block of
/// the mixed grid, polygonal data, an empty block and a deeper block of every cell type,
/// and a flat image.
pub fn tree() -> MultiBlock {
    let mut deeper = MultiBlock::new();
    deeper.push("cells", every_cell_type());
    let mut inner = MultiBlock::new();
    inner.push("grid", mixed());
    inner.push("poly", poly());
    inner.push("hollow", MultiBlock::new());
    inner.push("deeper", deeper);
    let mut root = MultiBlock::new();
    root.push(AWKWARD_NAME, image());
    root.push("inner", inner);
    root.push("flat", flat_image());
    root
}
