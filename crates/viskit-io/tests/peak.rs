//! The limit a read is given holds what it allocates (docs/formats.md §7): read with the
//! least limit it succeeds under, a file is never read with more bytes allocated at once
//! than that limit, as a counting allocator measures them.
//!
//! The test is alone in its binary, so that no other test allocates while it measures.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use peak_alloc::PeakAlloc;
use viskit_io::{Error, ReadOptions, read_vti, read_vtp, read_vtu};

#[global_allocator]
static ALLOCATOR: PeakAlloc = PeakAlloc;

/// Reads `bytes` as the kind its name ends with, under `limit`, dropping what it made.
fn read(name: &str, bytes: &[u8], limit: u64) -> Result<(), Error> {
    let options = ReadOptions::new(limit);
    if name.ends_with(".vtu") {
        read_vtu(bytes, &options).map(drop)
    } else if name.ends_with(".vtp") {
        read_vtp(bytes, &options).map(drop)
    } else {
        read_vti(bytes, &options).map(drop)
    }
}

/// The least limit `bytes` is read under.
fn least_limit(name: &str, bytes: &[u8]) -> u64 {
    let (mut fails, mut reads) = (0_u64, 1_u64 << 40);
    assert!(read(name, bytes, reads).is_ok(), "{name} does not read");
    while reads - fails > 1 {
        let mid = fails + (reads - fails) / 2;
        if read(name, bytes, mid).is_ok() { reads = mid } else { fails = mid }
    }
    reads
}

/// The most bytes allocated at once while `bytes` is read under `limit`, beyond those held
/// before.
fn peak(name: &str, bytes: &[u8], limit: u64) -> u64 {
    ALLOCATOR.reset_peak_usage();
    let before = ALLOCATOR.current_usage();
    assert!(read(name, bytes, limit).is_ok(), "{name}");
    u64::try_from(ALLOCATOR.peak_usage().saturating_sub(before)).expect("u64")
}

/// A `.vtu` of `n` triangles in a strip of points, its arrays appended raw under a `UInt64`
/// header: points `Float32`, connectivity and offsets `Int32`, types `UInt8`, the kind of
/// file whose read allocated 1.12 times its least limit before 0.6.1.
fn int32_cells(n: usize) -> Vec<u8> {
    let n_points = n + 2;
    let points: Vec<u8> = (0..n_points)
        .flat_map(|k| {
            let k = f32::from(u16::try_from(k % 60000).expect("small"));
            [k, k % 2.0, 0.0]
        })
        .flat_map(f32::to_le_bytes)
        .collect();
    let index = |k: usize| i32::try_from(k).expect("i32");
    let connectivity: Vec<u8> =
        (0..n).flat_map(|c| [c, c + 1, c + 2]).flat_map(|k| index(k).to_le_bytes()).collect();
    let offsets: Vec<u8> = (1..=n).flat_map(|c| index(3 * c).to_le_bytes()).collect();
    let types = vec![5_u8; n];
    let mut appended = Vec::new();
    let mut at = Vec::new();
    for block in [&points, &connectivity, &offsets, &types] {
        at.push(appended.len());
        appended.extend(u64::try_from(block.len()).expect("u64").to_le_bytes());
        appended.extend(block.iter());
    }
    let mut xml = String::new();
    write!(
        xml,
        "<VTKFile type=\"UnstructuredGrid\" version=\"1.0\" byte_order=\"LittleEndian\" \
         header_type=\"UInt64\"><UnstructuredGrid><Piece NumberOfPoints=\"{n_points}\" \
         NumberOfCells=\"{n}\"><Points><DataArray type=\"Float32\" NumberOfComponents=\"3\" \
         format=\"appended\" offset=\"{}\"/></Points><Cells>\
         <DataArray type=\"Int32\" Name=\"connectivity\" format=\"appended\" offset=\"{}\"/>\
         <DataArray type=\"Int32\" Name=\"offsets\" format=\"appended\" offset=\"{}\"/>\
         <DataArray type=\"UInt8\" Name=\"types\" format=\"appended\" offset=\"{}\"/>\
         </Cells></Piece></UnstructuredGrid><AppendedData encoding=\"raw\">_",
        at[0], at[1], at[2], at[3]
    )
    .expect("write");
    let mut file = xml.into_bytes();
    file.extend(appended);
    file.extend(b"</AppendedData></VTKFile>");
    file
}

/// A `.vti` of `n` points of `Float64` point data, inline in base64 and uncompressed, the
/// kind of file whose decoded block was copied uncounted before 0.6.1.
fn base64_values(n: usize) -> Vec<u8> {
    use base64::Engine as _;
    let values: Vec<u8> =
        (0..n).flat_map(|k| f64::from(u32::try_from(k).expect("u32")).to_le_bytes()).collect();
    let mut block = u32::try_from(values.len()).expect("u32").to_le_bytes().to_vec();
    block.extend(values);
    let text = base64::engine::general_purpose::STANDARD.encode(block);
    format!(
        "<VTKFile type=\"ImageData\" version=\"1.0\" byte_order=\"LittleEndian\">\
         <ImageData WholeExtent=\"0 {} 0 0 0 0\" Origin=\"0 0 0\" Spacing=\"1 1 1\">\
         <Piece Extent=\"0 {} 0 0 0 0\"><PointData><DataArray type=\"Float64\" Name=\"v\" \
         format=\"binary\">{text}</DataArray></PointData></Piece></ImageData></VTKFile>",
        n - 1,
        n - 1
    )
    .into_bytes()
}

#[test]
fn a_read_allocates_no_more_than_its_least_limit() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let mut files: Vec<(String, Vec<u8>)> = fs::read_dir(&data)
        .expect("tests/data")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.extension().is_some_and(|e| e == "vtu" || e == "vtp" || e == "vti"))
        .map(|path| (path.display().to_string(), fs::read(&path).expect("read")))
        .collect();
    files.sort();
    files.push(("int32-cells.vtu".into(), int32_cells(100_000)));
    files.push(("base64-values.vti".into(), base64_values(100_000)));
    let mut over = Vec::new();
    for (name, bytes) in &files {
        let limit = least_limit(name, bytes);
        let peak = peak(name, bytes, limit);
        if peak > limit {
            over.push(format!("{name}: {peak} B allocated under a limit of {limit} B"));
        }
    }
    assert!(over.is_empty(), "{}", over.join("\n"));
}
