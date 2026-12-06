//! Reading: every file viskit writes is read back to the dataset it was written from, a
//! read stays under its limit, and what docs/formats.md §7 refuses is refused, each by
//! the error naming it.

mod common;

use std::path::Path;

use viskit_core::{DataObject, ImageData, MultiBlock, PolyData, UnstructuredGrid};
use viskit_io::{
    Compression, Error, ReadOptions, WriteOptions, read_vti, read_vtm, read_vtp, read_vtu,
    write_vti, write_vtm, write_vtp, write_vtu,
};

/// A limit far above any test file's needs.
const LIMIT: u64 = 1 << 26;

fn options() -> ReadOptions {
    ReadOptions::new(LIMIT)
}

const COMPRESSIONS: [Compression; 3] = [Compression::None, Compression::Zlib, Compression::Lz4];

fn vtu(grid: &UnstructuredGrid, compression: Compression) -> Vec<u8> {
    let mut out = Vec::new();
    write_vtu(grid, &WriteOptions::default().compression(compression), &mut out).expect("write");
    out
}

fn vtp(data: &PolyData, compression: Compression) -> Vec<u8> {
    let mut out = Vec::new();
    write_vtp(data, &WriteOptions::default().compression(compression), &mut out).expect("write");
    out
}

fn vti(image: &ImageData, compression: Compression) -> Vec<u8> {
    let mut out = Vec::new();
    write_vti(image, &WriteOptions::default().compression(compression), &mut out).expect("write");
    out
}

#[test]
fn every_grid_written_is_read_back_the_same() -> Result<(), Error> {
    let grids = [common::mixed(), common::every_cell_type(), common::empty(), common::large()];
    for grid in &grids {
        for compression in COMPRESSIONS {
            assert_eq!(
                &read_vtu(&vtu(grid, compression)[..], &options())?,
                grid,
                "{compression:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn every_polygonal_data_written_is_read_back_the_same() -> Result<(), Error> {
    for data in &[common::poly(), common::empty_poly()] {
        for compression in COMPRESSIONS {
            assert_eq!(
                &read_vtp(&vtp(data, compression)[..], &options())?,
                data,
                "{compression:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn every_image_written_is_read_back_the_same() -> Result<(), Error> {
    for image in &[common::image(), common::flat_image(), common::empty_image()] {
        for compression in COMPRESSIONS {
            assert_eq!(
                &read_vti(&vti(image, compression)[..], &options())?,
                image,
                "{compression:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn a_name_with_characters_xml_escapes_is_read_back_unescaped() -> Result<(), Error> {
    // `mixed` names a cell array with every character docs/formats.md §2 escapes.
    let grid = common::mixed();
    let read = read_vtu(&vtu(&grid, Compression::None)[..], &options())?;
    assert_eq!(read.cell_data().arrays()[1].name(), grid.cell_data().arrays()[1].name());
    assert!(read.cell_data().arrays()[1].name().contains("a&b <c>"));
    Ok(())
}

#[test]
fn a_limit_below_the_input_is_refused_and_one_above_what_is_made_reads() {
    let file = vtu(&common::large(), Compression::None);
    let length = u64::try_from(file.len()).expect("small");
    let read = read_vtu(&file[..], &ReadOptions::new(length - 1));
    assert!(matches!(read, Err(Error::Limit { limit, .. }) if limit == length - 1), "{read:?}");
    // The input, the tree and each array at most twice over: far below 8 times the file.
    assert!(read_vtu(&file[..], &ReadOptions::new(8 * length)).is_ok());
}

/// A file of one appended raw block whose header claims `claim` bytes for a field array of
/// as many `UInt8` tuples, holding 4 bytes.
fn claiming(claim: u64, compressor: &str) -> Vec<u8> {
    let mut file = format!(
        "<VTKFile type=\"UnstructuredGrid\" version=\"1.0\" byte_order=\"LittleEndian\" \
         header_type=\"UInt64\"{compressor}><UnstructuredGrid><FieldData>\
         <DataArray type=\"UInt8\" Name=\"x\" NumberOfTuples=\"{claim}\" format=\"appended\" \
         offset=\"0\"/></FieldData><Piece NumberOfPoints=\"0\" NumberOfCells=\"0\"/>\
         </UnstructuredGrid><AppendedData encoding=\"raw\">_"
    )
    .into_bytes();
    if compressor.is_empty() {
        file.extend(claim.to_le_bytes());
    } else {
        for n in [1, claim, claim, 4] {
            file.extend(u64::to_le_bytes(n));
        }
    }
    file.extend([1, 2, 3, 4]);
    file.extend(b"</AppendedData></VTKFile>");
    file
}

#[test]
fn a_block_claiming_more_than_the_limit_is_refused_before_it_is_made() {
    // 2^40 bytes, which would take the test down were it allocated before the check.
    for compressor in
        ["", " compressor=\"vtkZLibDataCompressor\"", " compressor=\"vtkLZ4DataCompressor\""]
    {
        let read = read_vtu(&claiming(1 << 40, compressor)[..], &ReadOptions::new(1 << 20));
        assert!(
            matches!(read, Err(Error::Limit { limit: 1_048_576, .. })),
            "{compressor}: {read:?}"
        );
    }
}

#[test]
fn a_block_claiming_more_than_the_data_holds_is_refused() {
    let read = read_vtu(&claiming(8, "")[..], &options());
    assert!(
        matches!(read, Err(Error::Values { reason, .. }) if reason.contains("past the end")),
        "{read:?}"
    );
}

/// A small `.vtu` written by viskit, with `from` replaced by `to` in its XML.
fn edited(from: &str, to: &str) -> Vec<u8> {
    let file = vtu(&common::mixed(), Compression::None);
    let at = file.windows(from.len()).position(|w| w == from.as_bytes()).expect("found");
    let mut out = file[..at].to_vec();
    out.extend(to.as_bytes());
    out.extend(&file[at + from.len()..]);
    out
}

#[test]
fn a_version_byte_order_header_or_compressor_not_listed_is_refused() {
    let cases = [
        ("version=\"1.0\"", "version=\"2.0\"", "version", "2.0"),
        ("byte_order=\"LittleEndian\"", "byte_order=\"Middle\"", "byte_order", "Middle"),
        ("header_type=\"UInt64\"", "header_type=\"UInt16\"", "header_type", "UInt16"),
        (
            "header_type=\"UInt64\"",
            "header_type=\"UInt64\" compressor=\"vtkLZMADataCompressor\"",
            "compressor",
            "vtkLZMADataCompressor",
        ),
        ("type=\"UnstructuredGrid\"", "type=\"PolyData\"", "type", "PolyData"),
    ];
    for (from, to, what, value) in cases {
        let read = read_vtu(&edited(from, to)[..], &options());
        assert!(
            matches!(&read, Err(Error::Unsupported { what: w, value: v }) if *w == what && v == value),
            "{to}: {read:?}"
        );
    }
}

#[test]
fn an_element_or_attribute_not_listed_is_refused() {
    let read = read_vtu(&edited("<Points>", "<Points><Extra/>")[..], &options());
    assert!(
        matches!(&read, Err(Error::Unsupported { what: "element", value }) if value == "Extra"),
        "{read:?}"
    );
    let read = read_vtu(&edited("Name=\"i8\"", "Name=\"i8\" Units=\"m\"")[..], &options());
    assert!(
        matches!(&read, Err(Error::Unsupported { what: "attribute", value }) if value == "Units"),
        "{read:?}"
    );
    let key = "<InformationKey name=\"UNITS\" location=\"vtkDataArray\"/>";
    let read = read_vtu(
        &edited("offset=\"0\" />", &format!("offset=\"0\">{key}</DataArray>"))[..],
        &options(),
    );
    assert!(
        matches!(&read, Err(Error::Unsupported { what: "InformationKey", value }) if value == "UNITS"),
        "{read:?}"
    );
}

#[test]
fn a_second_piece_is_refused() {
    let read =
        read_vtu(&edited("</UnstructuredGrid>", "<Piece/></UnstructuredGrid>")[..], &options());
    assert!(
        matches!(&read, Err(Error::Unsupported { what: "second element", value }) if value == "Piece"),
        "{read:?}"
    );
}

#[test]
fn a_file_not_utf8_or_not_xml_or_with_a_dtd_is_refused() {
    // A name outside ASCII, in UTF-8, reads; the same character in Latin-1 does not.
    assert!(read_vtu(&edited("Name=\"i8\"", "Name=\"\u{e9}\u{ff}\"")[..], &options()).is_ok());
    let mut latin1 = edited("Name=\"i8\"", "Name=\"x\"");
    let at = latin1.windows(3).position(|w| w == b"\"x\"").expect("found");
    latin1[at + 1] = 0xe9;
    assert!(matches!(read_vtu(&latin1[..], &options()), Err(Error::NotUtf8)));
    assert!(matches!(read_vtu(&b"<VTKFile"[..], &options()), Err(Error::Xml(_))));
    let dtd = b"<!DOCTYPE VTKFile [<!ENTITY e \"x\">]><VTKFile/>";
    assert!(matches!(read_vtu(&dtd[..], &options()), Err(Error::Xml(_))));
}

fn ascii(values: &str) -> Vec<u8> {
    format!(
        "<VTKFile type=\"ImageData\" version=\"0.1\" byte_order=\"LittleEndian\">\
         <ImageData WholeExtent=\"0 2 0 0 0 0\" Origin=\"0 0 0\" Spacing=\"1 1 1\">\
         <Piece Extent=\"0 2 0 0 0 0\"><PointData><DataArray type=\"Int16\" Name=\"h\" \
         format=\"ascii\">{values}</DataArray></PointData></Piece></ImageData></VTKFile>"
    )
    .into_bytes()
}

#[test]
fn ascii_values_too_few_too_many_or_not_numbers_are_refused() {
    let values = |text| match read_vti(&ascii(text)[..], &options()) {
        Err(Error::Values { reason, .. }) => reason,
        other => panic!("{text}: {other:?}"),
    };
    assert!(values("1 2").contains("fewer"));
    assert!(values("1 2 3 4").contains("more"));
    assert!(values("1 x 3").contains("does not read"));
    assert!(values("1 2 70000").contains("does not read"));
    let image = read_vti(&ascii("\n 1\t-2  3 ")[..], &options()).expect("read");
    assert_eq!(
        image.point_data().arrays()[0].data(),
        &viskit_core::DataArray::I16(vec![1, -2, 3].into())
    );
}

#[test]
fn an_offset_past_the_appended_data_is_refused() {
    let read = read_vtu(&edited("offset=\"0\"", "offset=\"999999\"")[..], &options());
    assert!(
        matches!(read, Err(Error::Values { reason, .. }) if reason.contains("offset")),
        "{read:?}"
    );
}

/// The datasets of `tree`, in a walk of it, each block's children before the next block.
fn leaves(tree: &MultiBlock) -> Vec<DataObject> {
    let mut out = Vec::new();
    let mut stack: Vec<&DataObject> = tree.blocks().iter().rev().map(|b| b.data()).collect();
    while let Some(data) = stack.pop() {
        match data {
            DataObject::Multi(inner) => stack.extend(inner.blocks().iter().rev().map(|b| b.data())),
            other @ (DataObject::Image(_)
            | DataObject::Poly(_)
            | DataObject::Unstructured(_)
            | DataObject::Sparse(_)) => {
                out.push(other.clone());
            }
        }
    }
    out
}

#[test]
fn every_dataset_of_a_tree_written_is_read_back_from_its_file() -> Result<(), Error> {
    let tree = common::tree();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("read-tree");
    let path = dir.join("tree.vtm");
    write_vtm(&tree, &WriteOptions::default().compression(Compression::Zlib), &path)?;
    let datasets = leaves(&tree);
    assert_eq!(datasets.len(), 5);
    for (k, expected) in datasets.into_iter().enumerate() {
        let file = |ext: &str| std::fs::read(dir.join("tree").join(format!("tree_{k}.{ext}")));
        let read: DataObject = match &expected {
            DataObject::Image(_) => read_vti(&file("vti")?[..], &options())?.into(),
            DataObject::Poly(_) => read_vtp(&file("vtp")?[..], &options())?.into(),
            DataObject::Unstructured(_) | DataObject::Multi(_) | DataObject::Sparse(_) => {
                read_vtu(&file("vtu")?[..], &options())?.into()
            }
        };
        assert_eq!(read, expected, "dataset {k}");
    }
    Ok(())
}

#[test]
fn a_file_without_header_type_has_uint32_headers() -> Result<(), Error> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/image-binary-u32-none.vti");
    let file = std::fs::read(path)?;
    let attribute = b" header_type=\"UInt32\"";
    let at = file.windows(attribute.len()).position(|w| w == attribute).expect("found");
    let without = [&file[..at], &file[at + attribute.len()..]].concat();
    assert_eq!(read_vti(&without[..], &options())?, read_vti(&file[..], &options())?);
    Ok(())
}

#[test]
fn the_xml_tree_is_counted_against_the_limit() {
    // An ascii file is XML throughout, so its tree is counted as 32 bytes for each of its
    // own, far above twice its length.
    let file = ascii("1 2 3");
    let length = u64::try_from(file.len()).expect("small");
    let read = read_vti(&file[..], &ReadOptions::new(2 * length));
    assert!(matches!(read, Err(Error::Limit { .. })), "{read:?}");
    assert!(read_vti(&file[..], &ReadOptions::new(16384 + 33 * length + 64)).is_ok());
}

#[test]
fn the_input_is_counted_against_the_limit() {
    // A megabyte no array names, in the appended data: it makes nothing but the input.
    let file = vtu(&common::mixed(), Compression::None);
    let close = b"\n  </AppendedData>";
    let at = file.windows(close.len()).rposition(|w| w == close).expect("found");
    let padded = [&file[..at], &vec![0_u8; 1 << 20][..], &file[at..]].concat();
    assert!(read_vtu(&file[..], &ReadOptions::new(1 << 20)).is_ok());
    let read = read_vtu(&padded[..], &ReadOptions::new(1 << 20));
    assert!(matches!(read, Err(Error::Limit { .. })), "{read:?}");
}

#[test]
fn the_limit_is_what_the_options_were_made_with() {
    assert_eq!(ReadOptions::new(12_345).limit(), 12_345);
}

/// Polygonal data of no points whose piece says `counts` and holds no cell element.
fn without_cells(counts: &str) -> Vec<u8> {
    format!(
        "<VTKFile type=\"PolyData\" version=\"1.0\" byte_order=\"LittleEndian\"><PolyData>\
         <Piece NumberOfPoints=\"0\"{counts}/></PolyData></VTKFile>"
    )
    .into_bytes()
}

#[test]
fn a_cell_element_absent_reads_as_none_unless_its_count_says_otherwise() -> Result<(), Error> {
    assert_eq!(read_vtp(&without_cells(" NumberOfPolys=\"0\"")[..], &options())?.n_cells(), 0);
    let read = read_vtp(&without_cells(" NumberOfLines=\"1\"")[..], &options());
    assert!(matches!(read, Err(Error::Missing("Lines"))), "{read:?}");
    let grid = b"<VTKFile type=\"UnstructuredGrid\" version=\"1.0\" byte_order=\"LittleEndian\">\
        <UnstructuredGrid><Piece NumberOfPoints=\"0\" NumberOfCells=\"1\"/></UnstructuredGrid></VTKFile>";
    assert!(matches!(read_vtu(&grid[..], &options()), Err(Error::Missing("Cells"))));
    Ok(())
}

/// A directory of the test's own under the target's temporary directory, made empty.
fn fresh(name: &str) -> std::path::PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("remove");
    }
    std::fs::create_dir_all(&dir).expect("create");
    dir
}

#[test]
fn every_tree_written_is_read_back_the_same() -> Result<(), Error> {
    for (compression, name) in [(Compression::None, "none"), (Compression::Lz4, "lz4")] {
        let path = fresh(&format!("vtm-{name}")).join("tree.vtm");
        write_vtm(&common::tree(), &WriteOptions::default().compression(compression), &path)?;
        assert_eq!(read_vtm(&path, &options())?, common::tree());
        let empty = path.with_file_name("empty.vtm");
        write_vtm(&MultiBlock::new(), &WriteOptions::default(), &empty)?;
        assert_eq!(read_vtm(&empty, &options())?, MultiBlock::new());
    }
    Ok(())
}

/// Reads a `.vtm` file holding `blocks` in its `vtkMultiBlockDataSet`, beside an image
/// file `image.vti`.
fn vtm(name: &str, blocks: &str) -> Result<MultiBlock, Error> {
    let dir = fresh(name);
    write_vti(
        &common::flat_image(),
        &WriteOptions::default(),
        std::fs::File::create(dir.join("image.vti"))?,
    )?;
    let text = format!(
        "<?xml version=\"1.0\"?><VTKFile type=\"vtkMultiBlockDataSet\" version=\"1.0\" \
         byte_order=\"LittleEndian\"><vtkMultiBlockDataSet>{blocks}</vtkMultiBlockDataSet></VTKFile>"
    );
    std::fs::write(dir.join("t.vtm"), text)?;
    read_vtm(dir.join("t.vtm"), &options())
}

#[test]
fn a_block_without_a_name_has_an_empty_one() -> Result<(), Error> {
    let tree = vtm("vtm-unnamed", "<Block index=\"0\"/><DataSet index=\"1\" file=\"image.vti\"/>")?;
    assert_eq!(tree.blocks().iter().map(|b| b.name()).collect::<Vec<_>>(), ["", ""]);
    assert_eq!(tree.blocks()[1].data(), &DataObject::Image(common::flat_image()));
    Ok(())
}

#[test]
fn an_index_not_its_place_or_a_dataset_without_a_file_is_refused() {
    let skipped = vtm("vtm-index", "<DataSet index=\"1\" file=\"image.vti\"/>");
    assert!(
        matches!(&skipped, Err(Error::Unsupported { what: "index", value }) if value == "1"),
        "{skipped:?}"
    );
    let null = vtm("vtm-null", "<DataSet index=\"0\"/>");
    assert!(matches!(null, Err(Error::Missing("file"))), "{null:?}");
}

#[test]
fn a_path_leaving_the_directory_or_of_another_extension_is_refused() {
    for file in
        ["../image.vti", "/image.vti", "./image.vti", "a//image.vti", "a\\image.vti", "c:image.vti"]
    {
        let read = vtm("vtm-path", &format!("<DataSet index=\"0\" file=\"{file}\"/>"));
        assert!(
            matches!(&read, Err(Error::Unsupported { what: "file", value }) if value == file),
            "{file}: {read:?}"
        );
    }
    let read = vtm("vtm-extension", "<DataSet index=\"0\" file=\"image.vtk\"/>");
    assert!(
        matches!(&read, Err(Error::Unsupported { what: "extension", value }) if value == "vtk"),
        "{read:?}"
    );
    let read = vtm("vtm-absent", "<DataSet index=\"0\" file=\"absent.vti\"/>");
    assert!(matches!(read, Err(Error::Io(_))), "{read:?}");
}

#[test]
fn one_limit_holds_the_vtm_file_and_its_datasets_together() -> Result<(), Error> {
    let dir = fresh("vtm-limit");
    let mut file = Vec::new();
    write_vti(&common::flat_image(), &WriteOptions::default(), &mut file)?;
    std::fs::write(dir.join("image.vti"), &file)?;
    let blocks: String =
        (0..4).map(|k| format!("<DataSet index=\"{k}\" file=\"image.vti\"/>")).collect();
    let text = format!(
        "<VTKFile type=\"vtkMultiBlockDataSet\" version=\"1.0\" byte_order=\"LittleEndian\">\
         <vtkMultiBlockDataSet>{blocks}</vtkMultiBlockDataSet></VTKFile>"
    );
    std::fs::write(dir.join("t.vtm"), text)?;
    // The least power of 2 one image file reads under: under twice what it makes, so too
    // little for four, which eight times it holds with the `.vtm` file.
    let mut one = 1_u64 << 10;
    while read_vti(&file[..], &ReadOptions::new(one)).is_err() {
        one *= 2;
    }
    let read = read_vtm(dir.join("t.vtm"), &ReadOptions::new(one));
    assert!(matches!(read, Err(Error::Limit { .. })), "{read:?}");
    assert_eq!(read_vtm(dir.join("t.vtm"), &ReadOptions::new(8 * one))?.len(), 4);
    Ok(())
}

/// An image of no points whose field data holds four `Int16` values in base64, uncompressed,
/// its header declaring 8 bytes and its block holding `held` of them.
fn field_base64(held: usize) -> Vec<u8> {
    use base64::Engine as _;
    let mut block = 8_u32.to_le_bytes().to_vec();
    block.extend([1_u8, 0, 2, 0, 3, 0, 4, 0].iter().take(held));
    let text = base64::engine::general_purpose::STANDARD.encode(block);
    format!(
        "<VTKFile type=\"ImageData\" version=\"1.0\" byte_order=\"LittleEndian\">\
         <ImageData WholeExtent=\"0 -1 0 -1 0 -1\" Origin=\"0 0 0\" Spacing=\"1 1 1\">\
         <FieldData><DataArray type=\"Int16\" Name=\"f\" NumberOfTuples=\"4\" format=\"binary\">\
         {text}</DataArray></FieldData><Piece Extent=\"0 -1 0 -1 0 -1\"/></ImageData></VTKFile>"
    )
    .into_bytes()
}

#[test]
fn a_base64_block_shorter_than_its_header_declares_is_refused() {
    let image = read_vti(&field_base64(8)[..], &options()).expect("read");
    assert_eq!(
        image.field_data().arrays()[0].data(),
        &viskit_core::DataArray::I16(vec![1, 2, 3, 4].into())
    );
    // Two bytes short: its padding decodes to 6 bytes, three values.
    let read = read_vti(&field_base64(6)[..], &options());
    assert!(
        matches!(&read, Err(Error::Values { reason, .. }) if reason.contains("another size")),
        "{read:?}"
    );
}

/// Polygonal data of three points, ascii, whose piece says `polys` polygons, its points'
/// array carrying `point_attributes` and its offsets `offset_attributes` and `offsets`.
fn ascii_polys(
    polys: usize,
    point_attributes: &str,
    offset_attributes: &str,
    offsets: &str,
) -> Vec<u8> {
    format!(
        "<VTKFile type=\"PolyData\" version=\"1.0\" byte_order=\"LittleEndian\"><PolyData>\
         <Piece NumberOfPoints=\"3\" NumberOfPolys=\"{polys}\"><Points><DataArray \
         type=\"Float32\" NumberOfComponents=\"3\"{point_attributes} format=\"ascii\">\
         0 0 0 1 0 0 0 1 0</DataArray></Points><Polys>\
         <DataArray type=\"Int64\" Name=\"connectivity\" format=\"ascii\">0 1 2 0 1 2 0 1 2 0 1 2</DataArray>\
         <DataArray type=\"Int64\" Name=\"offsets\"{offset_attributes} format=\"ascii\">{offsets}</DataArray>\
         </Polys></Piece></PolyData></VTKFile>"
    )
    .into_bytes()
}

#[test]
fn a_point_or_cell_array_whose_tuples_are_not_the_pieces_is_refused() {
    let read = |file: Vec<u8>| read_vtp(&file[..], &options());
    let tuples = |file: Vec<u8>| match read(file) {
        Err(Error::Invalid { what: "NumberOfTuples", value }) => value,
        other => panic!("{other:?}"),
    };
    // Stated as the piece says, it reads.
    let polys = read(ascii_polys(4, " NumberOfTuples=\"3\"", " NumberOfTuples=\"4\"", "3 6 9 12"));
    assert_eq!(polys.expect("read").polys().len(), 4);
    // One point fewer than the array holds, and one polygon fewer than its offsets.
    let file = ascii_polys(4, " NumberOfTuples=\"3\"", "", "3 6 9 12");
    let fewer_points = String::from_utf8(file)
        .expect("utf8")
        .replace("NumberOfPoints=\"3\"", "NumberOfPoints=\"2\"");
    let fewer_points =
        fewer_points.replace(" 0 1 2 0 1 2 0 1 2 0 1 2<", " 0 1 1 0 1 1 0 1 1 0 1 1<");
    assert_eq!(tuples(fewer_points.into_bytes()), "3");
    assert_eq!(tuples(ascii_polys(3, "", " NumberOfTuples=\"4\"", "3 6 9 12")), "4");
}

#[test]
fn a_cell_array_of_more_than_one_component_is_refused() {
    let components = |read: Result<_, Error>| match read {
        Err(Error::Invalid { what: "NumberOfComponents", value }) => value,
        other => panic!("{other:?}"),
    };
    // Two polygons whose offsets, of two components, would make four.
    let file = ascii_polys(2, "", " NumberOfComponents=\"2\"", "3 6 9 12");
    assert_eq!(components(read_vtp(&file[..], &options()).map(drop)), "2");
    let grid = edited("Name=\"offsets\"", "Name=\"offsets\" NumberOfComponents=\"1\"");
    assert!(read_vtu(&grid[..], &options()).is_ok());
    // A grid's types of two components hold twice the bytes the block has, refused as such.
    let grid = edited("Name=\"types\"", "Name=\"types\" NumberOfComponents=\"2\"");
    assert!(read_vtu(&grid[..], &options()).is_err());
}

#[cfg(unix)]
#[test]
fn a_link_reaching_outside_the_directory_is_refused_and_one_within_it_followed() {
    let outside = fresh("vtm-link-outside");
    let image = common::flat_image();
    let write = |path: std::path::PathBuf| {
        write_vti(&image, &WriteOptions::default(), std::fs::File::create(path).expect("create"))
            .expect("write");
    };
    write(outside.join("image.vti"));
    let dir = fresh("vtm-link");
    std::fs::create_dir(dir.join("sub")).expect("sub");
    write(dir.join("sub/image.vti"));
    std::os::unix::fs::symlink(&outside, dir.join("out")).expect("link out");
    std::os::unix::fs::symlink("sub", dir.join("in")).expect("link in");
    let read = |file: &str| {
        let text = format!(
            "<VTKFile type=\"vtkMultiBlockDataSet\" version=\"1.0\" byte_order=\"LittleEndian\">\
             <vtkMultiBlockDataSet><DataSet index=\"0\" file=\"{file}\"/></vtkMultiBlockDataSet>\
             </VTKFile>"
        );
        std::fs::write(dir.join("t.vtm"), text).expect("vtm");
        read_vtm(dir.join("t.vtm"), &options())
    };
    let out = read("out/image.vti");
    assert!(
        matches!(&out, Err(Error::Unsupported { what: "file", value }) if value == "out/image.vti"),
        "{out:?}"
    );
    let tree = read("in/image.vti").expect("a link within the directory is followed");
    assert_eq!(tree.blocks()[0].data(), &DataObject::Image(image.clone()));
}
