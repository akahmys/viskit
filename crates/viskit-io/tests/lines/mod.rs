//! The lines `scripts/audit/vtk_oracle.py` prints of a dataset, built from viskit's
//! dataset, for the oracle tests and the golden files' (ADR-0010).

use viskit_core::{
    Array, Attribute, Attributes, Block, CellArray, DataArray, DataObject, ImageData, MultiBlock,
    Points, PolyData, UnstructuredGrid,
};

fn hex(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return "-".to_owned();
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn le_bytes(data: &DataArray) -> Vec<u8> {
    match data {
        DataArray::F32(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        DataArray::F64(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        DataArray::I8(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        DataArray::I16(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        DataArray::I32(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        DataArray::I64(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        DataArray::U8(v) => v.to_vec(),
        DataArray::U16(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        DataArray::U32(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        DataArray::U64(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
    }
}

fn ints(values: &[i64]) -> String {
    hex(&values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>())
}

fn floats(values: &[f64]) -> String {
    hex(&values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>())
}

fn array_line(place: &str, array: &Array) -> String {
    let data = array.data();
    format!(
        "array {place} {} {} {} {} {}",
        hex(array.name().as_bytes()),
        data.element_type(),
        array.components(),
        array.tuples(),
        hex(&le_bytes(data)),
    )
}

fn points_line(points: &Points) -> String {
    let data = points.data();
    let (kind, n) = (data.element_type(), points.len());
    format!("array points {} {kind} 3 {n} {}", hex(b"Points"), hex(&le_bytes(data)))
}

/// The lines of `vtk_oracle.py` for a cell array held as `place`, offsets with their 0.
fn cell_lines(place: &str, cells: &CellArray) -> [String; 2] {
    let connectivity = cells.connectivity();
    [
        format!(
            "array {place}connectivity - Int64 1 {} {}",
            connectivity.len(),
            ints(connectivity)
        ),
        format!("array {place}offsets - Int64 1 {} {}", cells.len() + 1, ints(cells.offsets())),
    ]
}

/// The arrays of the point, cell and field data, and the active ones of the first two.
fn data_lines(point: &Attributes, cell: &Attributes, field: &Attributes) -> Vec<String> {
    let roles = [
        (Attribute::Scalars, "Scalars"),
        (Attribute::Vectors, "Vectors"),
        (Attribute::Normals, "Normals"),
        (Attribute::TCoords, "TCoords"),
        (Attribute::Tensors, "Tensors"),
    ];
    let mut lines = Vec::new();
    for (place, attributes) in [("point", point), ("cell", cell), ("field", field)] {
        lines.extend(attributes.arrays().iter().map(|array| array_line(place, array)));
        for (attribute, xml) in roles.iter().filter(|_| place != "field") {
            if let Some(array) = attributes.active(*attribute) {
                lines.push(format!("active {place} {xml} {}", hex(array.name().as_bytes())));
            }
        }
    }
    lines
}

pub fn grid_lines(grid: &UnstructuredGrid) -> Vec<String> {
    let types: Vec<u8> = grid.types().iter().map(|t| t.id()).collect();
    let mut lines = vec![
        "kind vtkUnstructuredGrid".to_owned(),
        format!("points {}", grid.n_points()),
        format!("cells {}", grid.n_cells()),
        points_line(grid.points()),
    ];
    lines.extend(cell_lines("", grid.cells()));
    lines.push(format!("array types - UInt8 1 {} {}", grid.n_cells(), hex(&types)));
    lines.extend(data_lines(grid.point_data(), grid.cell_data(), grid.field_data()));
    lines
}

pub fn poly_lines(data: &PolyData) -> Vec<String> {
    let mut lines = vec![
        "kind vtkPolyData".to_owned(),
        format!("points {}", data.n_points()),
        format!("cells {}", data.n_cells()),
        points_line(data.points()),
    ];
    let kinds = [
        ("verts-", data.verts()),
        ("lines-", data.lines()),
        ("polys-", data.polys()),
        ("strips-", data.strips()),
    ];
    for (place, cells) in kinds {
        lines.extend(cell_lines(place, cells));
    }
    lines.extend(data_lines(data.point_data(), data.cell_data(), data.field_data()));
    lines
}

pub fn image_lines(image: &ImageData) -> Vec<String> {
    let extent: Vec<String> = image
        .dimensions()
        .iter()
        .flat_map(|&n| ["0".to_owned(), (i64::try_from(n).expect("small") - 1).to_string()])
        .collect();
    let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let mut lines = vec![
        "kind vtkImageData".to_owned(),
        format!("points {}", image.n_points()),
        format!("cells {}", image.n_cells()),
        format!(
            "image {} {} {} {}",
            extent.join(","),
            floats(&image.origin()),
            floats(&image.spacing()),
            floats(&identity),
        ),
    ];
    lines.extend(data_lines(image.point_data(), image.cell_data(), image.field_data()));
    lines
}

/// One block of a tree to walk: its dataset, its place and its name.
type Child = (DataObject, String, String);

fn children(blocks: &[Block], at: &str) -> Vec<Child> {
    let place = |i: usize| if at.is_empty() { i.to_string() } else { format!("{at}/{i}") };
    blocks
        .iter()
        .enumerate()
        .map(|(i, b)| (b.data().clone(), place(i), b.name().to_owned()))
        .collect()
}

/// The lines of `vtk_oracle.py` for a multiblock: each block in a walk of the tree, and
/// each dataset's own lines after its block's.
pub fn tree_lines(tree: &MultiBlock) -> Vec<String> {
    let mut lines = vec!["kind vtkMultiBlockDataSet".to_owned()];
    let mut stack: Vec<Child> = children(tree.blocks(), "").into_iter().rev().collect();
    while let Some((data, place, name)) = stack.pop() {
        let (kind, own) = match &data {
            DataObject::Multi(inner) => {
                stack.extend(children(inner.blocks(), &place).into_iter().rev());
                ("multiblock", Vec::new())
            }
            DataObject::Image(image) => ("vtkImageData", image_lines(image)),
            DataObject::Poly(poly) => ("vtkPolyData", poly_lines(poly)),
            DataObject::Unstructured(grid) => ("vtkUnstructuredGrid", grid_lines(grid)),
            DataObject::Sparse(_) => panic!("write_vtm refuses a SparseVolume"),
        };
        lines.push(format!("block {place} {} {kind}", hex(name.as_bytes())));
        lines.extend(own);
    }
    lines
}
