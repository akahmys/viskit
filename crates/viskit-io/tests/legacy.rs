//! Tests for VTK's legacy `.vtk` reader (`read_vtk`) (docs/formats.md §10, ADR-0041).

use viskit_core::DataObject;
use viskit_io::{Error, ReadOptions, read_vtk};

const LIMIT: u64 = 1 << 26;

#[test]
fn legacy_vtk_reads_tcoords_tensors_and_aspect_ratio() {
    let doc = "# vtk DataFile Version 3.0\n\
        title\n\
        ASCII\n\
        DATASET STRUCTURED_POINTS\n\
        DIMENSIONS 2 1 1\n\
        ORIGIN 1.0 2.0 3.0\n\
        ASPECT_RATIO 0.5 0.5 0.5\n\
        POINT_DATA 2\n\
        TEXTURE_COORDINATES uv 2 float\n\
        0.0 0.5 1.0 0.25\n\
        TENSORS stress double\n\
        1 0 0 0 2 0 0 0 3 4 0 0 0 5 0 0 0 6\n";
    let DataObject::Image(img) = read_vtk(doc.as_bytes(), &ReadOptions::new(LIMIT)).unwrap() else {
        panic!("expected ImageData");
    };
    assert_eq!(img.dimensions(), [2, 1, 1]);
    assert!(img.point_data().active(viskit_core::Attribute::TCoords).is_some());
    assert!(img.point_data().active(viskit_core::Attribute::Tensors).is_some());
}

#[test]
fn legacy_vtk_refuses_bad_headers_versions_types_lookup_tables_and_limits() {
    let opts = ReadOptions::new(LIMIT);
    let read = |s: &str| read_vtk(s.as_bytes(), &opts);

    assert!(matches!(read(""), Err(Error::Missing("VTK header"))));
    assert!(matches!(
        read("not vtk\nt\nASCII\nDATASET POLYDATA\n"),
        Err(Error::Unsupported { what: "header", .. })
    ));
    assert!(matches!(
        read("# vtk DataFile Version 6.0\nt\nASCII\nDATASET POLYDATA\n"),
        Err(Error::Unsupported { what: "version", .. })
    ));
    assert!(matches!(
        read("# vtk DataFile Version 5.1\nt\nXML\nDATASET POLYDATA\n"),
        Err(Error::Unsupported { what: "format", .. })
    ));
    assert!(matches!(
        read("# vtk DataFile Version 5.1\nt\nASCII\nDATASET RECTILINEAR_GRID\n"),
        Err(Error::Unsupported { what: "DATASET", .. })
    ));
    assert!(matches!(
        read(
            "# vtk DataFile Version 4.2\nt\nASCII\nDATASET STRUCTURED_POINTS\n\
             DIMENSIONS 2 1 1\nPOINT_DATA 2\nSCALARS s float\nLOOKUP_TABLE custom\n0 1\n"
        ),
        Err(Error::Unsupported { what: "LOOKUP_TABLE", .. })
    ));
    assert!(matches!(
        read(
            "# vtk DataFile Version 4.2\nt\nASCII\nDATASET STRUCTURED_POINTS\n\
             DIMENSIONS 2 1 1\nPOINT_DATA 2\nSCALARS s bit\nLOOKUP_TABLE default\n0 1\n"
        ),
        Err(Error::Unsupported { what: "type", .. })
    ));
    assert!(matches!(
        read_vtk(
            "# vtk DataFile Version 4.2\nt\nASCII\nDATASET STRUCTURED_POINTS\nDIMENSIONS 2 1 1\n"
                .as_bytes(),
            &ReadOptions::new(16)
        ),
        Err(Error::Limit { .. })
    ));
}
