//! Oracle tier: VTK reads back the `.vtm` of brodo's golden grids with every voxel's and
//! every tile's value brodo holds, by bits (ROADMAP.md Stage 2, TESTING.md T13, ADR-0018).
//! The gate runs these with `--ignored`.
//!
//! The grids are brodo's own golden files of layout version 2, copied at v1.2.0
//! (PROVENANCE.md): leaves either side of a root's boundary and a tile at each level, one
//! of `f32` values and one of `[f64; 3]` on the same topology. What VTK should read is
//! built from brodo's `GridView::get` alone, voxel by voxel, in the order VTK numbers an
//! image's cells, so the conversion is not its own measure.

use std::path::{Path, PathBuf};
use std::process::Command;

use brodo::tree::Coord;
use brodo::view::GridView;
use viskit_brodo::Blocks;
use viskit_io::{WriteOptions, write_vtm};

const F32: &[u8] = include_bytes!("data/frozen_v2_f32.bin");
const F64X3: &[u8] = include_bytes!("data/frozen_v2_f64x3.bin");

/// The repository's root: the crate is `crates/viskit-brodo`.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("root").to_path_buf()
}

/// A 32-byte aligned copy of `bytes`, as brodo's view asks, within `buffer`.
fn aligned<'a>(bytes: &[u8], buffer: &'a mut Vec<u8>) -> &'a [u8] {
    *buffer = vec![0; bytes.len() + 31];
    let start = buffer.as_ptr().align_offset(32);
    assert!(start < 32, "no aligned start");
    let copy = &mut buffer[start..start + bytes.len()];
    copy.copy_from_slice(bytes);
    copy
}

fn hex(bytes: impl IntoIterator<Item = u8>) -> String {
    let text: String = bytes.into_iter().map(|b| format!("{b:02x}")).collect();
    if text.is_empty() { "-".to_owned() } else { text }
}

fn floats(values: [f64; 3]) -> String {
    hex(values.iter().flat_map(|v| v.to_le_bytes()))
}

/// The lines `vtk_oracle.py` prints of one block of `cells` cells per axis, from `origin`
/// in steps of `step`, whose cell at `(i, j, k)` holds the values brodo gives voxel
/// `origin + step·(i, j, k)`.
fn block_lines(
    place: &str,
    name: &str,
    origin: Coord,
    step: i32,
    cells: i32,
    scalars: &GridView<'_, f32>,
    vectors: &GridView<'_, [f64; 3]>,
) -> Vec<String> {
    // VTK numbers an image's cells x fastest, then y, then z.
    let mut voxels = Vec::new();
    for k in 0..cells {
        for j in 0..cells {
            for i in 0..cells {
                let [x, y, z] = origin;
                voxels.push([x + i * step, y + j * step, z + k * step]);
            }
        }
    }
    let n = voxels.len();
    let scalar = hex(voxels.iter().flat_map(|&v| scalars.get(v).expect("get").to_le_bytes()));
    let vector =
        hex(voxels.iter().flat_map(|&v| vectors.get(v).expect("get")).flat_map(f64::to_le_bytes));
    let points = cells + 1;
    let identity =
        hex([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0_f64].iter().flat_map(|v| v.to_le_bytes()));
    vec![
        format!("block {place} {} vtkImageData", hex(name.bytes())),
        "kind vtkImageData".to_owned(),
        format!("points {}", points * points * points),
        format!("cells {n}"),
        format!(
            "image 0,{cells},0,{cells},0,{cells} {} {} {identity}",
            floats(origin.map(f64::from)),
            floats([f64::from(step); 3]),
        ),
        format!("array cell {} Float32 1 {n} {scalar}", hex(*b"value")),
        format!("array cell {} Float64 3 {n} {vector}", hex(*b"velocity")),
        format!("active cell Scalars {}", hex(*b"value")),
        format!("active cell Vectors {}", hex(*b"velocity")),
    ]
}

#[test]
#[ignore = "needs VTK's Python"]
fn oracle_brodo_s_golden_grids_are_read_by_vtk_with_brodo_s_values() {
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let scalars = GridView::<f32>::new(aligned(F32, &mut a)).expect("brodo's f32 grid");
    let vectors = GridView::<[f64; 3]>::new(aligned(F64X3, &mut b)).expect("brodo's vectors");

    let mut blocks = Blocks::new(&scalars, "value").expect("blocks");
    blocks.add(&vectors, "velocity").expect("the same topology");
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("brodo-golden.vtm");
    write_vtm(&blocks.into_multiblock().expect("tree"), &WriteOptions::default(), &path)
        .expect("write");

    let regions = scalars.regions().expect("regions");
    assert_eq!(
        (regions.leaves().len(), regions.tiles().len()),
        (scalars.leaf_count(), scalars.tile_count())
    );
    assert!(regions.leaves().len() >= 3 && regions.tiles().len() >= 3, "a grid of every level");
    let mut expected = vec!["kind vtkMultiBlockDataSet".to_owned()];
    expected.push(format!("block 0 {} multiblock", hex(*b"leaves")));
    for (n, &origin) in regions.leaves().iter().enumerate() {
        let (place, name) = (format!("0/{n}"), format!("leaf {n}"));
        expected.extend(block_lines(&place, &name, origin, 1, 8, &scalars, &vectors));
    }
    expected.push(format!("block 1 {} multiblock", hex(*b"tiles")));
    for (n, (level, origin, _)) in regions.tiles().iter().enumerate() {
        let step = level.edge();
        let (place, name) = (format!("1/{n}"), format!("tile {n}"));
        expected.extend(block_lines(&place, &name, *origin, step, 1, &scalars, &vectors));
    }

    let root = root();
    let read = Command::new(root.join("out/vtk-venv/bin/python"))
        .arg("-I")
        .arg(root.join("scripts/audit/vtk_oracle.py"))
        .arg(&path)
        .output()
        .expect("VTK's Python, installed as TESTING.md §3 says");
    let stdout = String::from_utf8(read.stdout).expect("utf-8");
    assert!(read.status.success(), "{stdout}{}", String::from_utf8_lossy(&read.stderr));
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines, expected);
}
