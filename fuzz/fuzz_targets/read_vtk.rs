//! Fuzzes `viskit_io::read_vtk` (TESTING.md T6): any bytes give a dataset or an error,
//! never a panic, an overflow or more memory than the limit allows.
#![no_main]

use libfuzzer_sys::fuzz_target;
use viskit_io::{ReadOptions, read_vtk};

const LIMIT: u64 = 1 << 26;

fuzz_target!(|data: &[u8]| {
    let _ = read_vtk(data, &ReadOptions::new(LIMIT));
});
