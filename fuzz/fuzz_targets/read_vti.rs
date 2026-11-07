//! Fuzzes `viskit_io::read_vti` (TESTING.md T6): any bytes give a dataset or an error,
//! never a panic, an overflow or more memory than the limit allows.
#![no_main]

use libfuzzer_sys::fuzz_target;
use viskit_io::{ReadOptions, read_vti};

/// The limit each input is read under: 64 MiB, far below the fuzzer's 2048 MiB.
const LIMIT: u64 = 1 << 26;

fuzz_target!(|data: &[u8]| {
    let _read = read_vti(data, &ReadOptions::new(LIMIT));
});
