//! Tests for VTK parallel XML piece readers (`read_pvtu`, `read_pvtp`, `read_pvti`)
//! (docs/formats.md §9, ADR-0041).

use std::fs;
use std::path::{Path, PathBuf};

use viskit_core::DataObject;
use viskit_io::{Error, ReadOptions, read_pvti, read_pvtp, read_pvtu, read_vtp, read_vtu};

const LIMIT: u64 = 1 << 26;

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("viskit-parallel-{tag}-{}", std::process::id()));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn golden_parallel_files_are_read_into_named_piece_blocks() {
    let opts = ReadOptions::new(LIMIT);

    let pvtu = read_pvtu(data_dir().join("parallel-grid.pvtu"), &opts).unwrap();
    assert_eq!(pvtu.len(), 2);
    for i in 0..2 {
        let name = format!("parallel-grid_{i}.vtu");
        let block = &pvtu.blocks()[i];
        assert_eq!(block.name(), name);
        let single = read_vtu(fs::read(data_dir().join(&name)).unwrap().as_slice(), &opts).unwrap();
        assert_eq!(block.data(), &DataObject::Unstructured(single));
    }

    let pvtp = read_pvtp(data_dir().join("parallel-poly.pvtp"), &opts).unwrap();
    assert_eq!(pvtp.len(), 2);
    for i in 0..2 {
        let name = format!("parallel-poly_{i}.vtp");
        let block = &pvtp.blocks()[i];
        assert_eq!(block.name(), name);
        let single = read_vtp(fs::read(data_dir().join(&name)).unwrap().as_slice(), &opts).unwrap();
        assert_eq!(block.data(), &DataObject::Poly(single));
    }

    let pvti = read_pvti(data_dir().join("parallel-image.pvti"), &opts).unwrap();
    assert_eq!(pvti.len(), 2);
    assert_eq!(pvti.blocks()[0].name(), "parallel-image_0.vti");
    assert_eq!(pvti.blocks()[1].name(), "parallel-image_1.vti");
    assert!(matches!(pvti.blocks()[0].data(), DataObject::Image(_)));
    assert!(matches!(pvti.blocks()[1].data(), DataObject::Image(_)));
}

#[test]
fn pvti_shifts_origin_for_nonzero_piece_extent_and_refuses_overflow() {
    let dir = temp_dir("shift");
    let piece = "<VTKFile type=\"ImageData\" version=\"1.0\" byte_order=\"LittleEndian\">\
        <ImageData WholeExtent=\"2 4 -1 1 3 4\" Origin=\"1 2 3\" Spacing=\"0.5 -2.0 4.0\">\
        <Piece Extent=\"2 4 -1 1 3 4\"/></ImageData></VTKFile>";
    fs::write(dir.join("p0.vti"), piece).unwrap();
    let pvti = "<VTKFile type=\"PImageData\" version=\"0.1\" byte_order=\"LittleEndian\">\
        <PImageData WholeExtent=\"0 4 -1 1 0 4\" GhostLevel=\"0\" Origin=\"1 2 3\" Spacing=\"0.5 -2.0 4.0\">\
        <Piece Extent=\"2 4 -1 1 3 4\" Source=\"p0.vti\"/></PImageData></VTKFile>";
    fs::write(dir.join("shifted.pvti"), pvti).unwrap();

    let blocks = read_pvti(dir.join("shifted.pvti"), &ReadOptions::new(LIMIT)).unwrap();
    assert_eq!(blocks.len(), 1);
    let DataObject::Image(img) = blocks.blocks()[0].data() else {
        panic!("expected ImageData");
    };
    assert_eq!(img.dimensions(), [3, 3, 2]);
    for (got, want) in img.origin().into_iter().zip([2.0, 4.0, 15.0]) {
        assert!((got - want).abs() < 1e-12, "got {got} want {want}");
    }

    let overflow = "<VTKFile type=\"ImageData\" version=\"1.0\" byte_order=\"LittleEndian\">\
        <ImageData WholeExtent=\"2 3 0 1 0 1\" Origin=\"1e308 0 0\" Spacing=\"1e308 1 1\">\
        <Piece Extent=\"2 3 0 1 0 1\"/></ImageData></VTKFile>";
    fs::write(dir.join("p1.vti"), overflow).unwrap();
    let pvti_bad = "<VTKFile type=\"PImageData\" version=\"0.1\" byte_order=\"LittleEndian\">\
        <PImageData WholeExtent=\"2 3 0 1 0 1\" Origin=\"1e308 0 0\" Spacing=\"1e308 1 1\">\
        <Piece Source=\"p1.vti\"/></PImageData></VTKFile>";
    fs::write(dir.join("bad.pvti"), pvti_bad).unwrap();
    assert!(matches!(
        read_pvti(dir.join("bad.pvti"), &ReadOptions::new(LIMIT)),
        Err(Error::Unsupported { what: "WholeExtent", .. })
    ));
    drop(fs::remove_dir_all(&dir));
}

#[test]
fn parallel_readers_refuse_bad_paths_extensions_limits_and_elements() {
    let dir = temp_dir("refuse");
    let opts = ReadOptions::new(LIMIT);

    for bad_source in ["../escape.vtu", "/abs.vtu", "a//b.vtu", "a:b.vtu", "a\\b.vtu"] {
        let xml = format!(
            "<VTKFile type=\"PUnstructuredGrid\" version=\"0.1\" byte_order=\"LittleEndian\">\
             <PUnstructuredGrid><Piece Source=\"{bad_source}\"/></PUnstructuredGrid></VTKFile>"
        );
        let path = dir.join("bad_path.pvtu");
        fs::write(&path, xml).unwrap();
        assert!(matches!(read_pvtu(&path, &opts), Err(Error::Unsupported { what: "Source", .. })));
    }

    let wrong_ext = "<VTKFile type=\"PUnstructuredGrid\" version=\"0.1\" byte_order=\"LittleEndian\">\
        <PUnstructuredGrid><Piece Source=\"piece.vtp\"/></PUnstructuredGrid></VTKFile>";
    fs::write(dir.join("ext.pvtu"), wrong_ext).unwrap();
    assert!(matches!(
        read_pvtu(dir.join("ext.pvtu"), &opts),
        Err(Error::Unsupported { what: "extension", .. })
    ));

    let missing_src = "<VTKFile type=\"PPolyData\" version=\"0.1\" byte_order=\"LittleEndian\">\
        <PPolyData><Piece/></PPolyData></VTKFile>";
    fs::write(dir.join("missing.pvtp"), missing_src).unwrap();
    assert!(matches!(read_pvtp(dir.join("missing.pvtp"), &opts), Err(Error::Missing("Source"))));

    let unknown_child = "<VTKFile type=\"PPolyData\" version=\"0.1\" byte_order=\"LittleEndian\">\
        <PPolyData><Extra/></PPolyData></VTKFile>";
    fs::write(dir.join("extra.pvtp"), unknown_child).unwrap();
    assert!(matches!(
        read_pvtp(dir.join("extra.pvtp"), &opts),
        Err(Error::Unsupported { what: "element", .. })
    ));

    // Shared budget limit holds across the parallel file and its pieces.
    assert!(matches!(
        read_pvtu(data_dir().join("parallel-grid.pvtu"), &ReadOptions::new(1024)),
        Err(Error::Limit { .. })
    ));

    drop(fs::remove_dir_all(&dir));
}
