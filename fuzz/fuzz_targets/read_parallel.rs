//! Fuzzes `viskit_io::read_pvtu`, `read_pvtp` and `read_pvti` (TESTING.md T6): any bytes
//! beside the golden piece files give a `MultiBlock` or an error, never a panic, an
//! overflow or more memory than the limit allows.
#![no_main]

use std::path::PathBuf;
use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use viskit_io::{ReadOptions, read_pvti, read_pvtp, read_pvtu};

const LIMIT: u64 = 1 << 26;

const PIECES: [(&str, &[u8]); 6] = [
    ("parallel-grid_0.vtu", include_bytes!("../../crates/viskit-io/tests/data/parallel-grid_0.vtu")),
    ("parallel-grid_1.vtu", include_bytes!("../../crates/viskit-io/tests/data/parallel-grid_1.vtu")),
    ("parallel-poly_0.vtp", include_bytes!("../../crates/viskit-io/tests/data/parallel-poly_0.vtp")),
    ("parallel-poly_1.vtp", include_bytes!("../../crates/viskit-io/tests/data/parallel-poly_1.vtp")),
    ("parallel-image_0.vti", include_bytes!("../../crates/viskit-io/tests/data/parallel-image_0.vti")),
    ("parallel-image_1.vti", include_bytes!("../../crates/viskit-io/tests/data/parallel-image_1.vti")),
];

fn directory() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("viskit-fuzz-parallel-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a directory to fuzz in");
        for (name, bytes) in PIECES {
            std::fs::write(dir.join(name), bytes).expect("a piece");
        }
        dir
    })
}

fuzz_target!(|data: &[u8]| {
    let dir = directory();
    let opts = ReadOptions::new(LIMIT);
    let pvtu = dir.join("input.pvtu");
    std::fs::write(&pvtu, data).expect("input");
    let _ = read_pvtu(&pvtu, &opts);
    let _ = read_pvtp(&pvtu, &opts);
    let _ = read_pvti(&pvtu, &opts);
});
