//! Fuzzes `viskit_io::read_vtm` (TESTING.md T6): any bytes, as a `.vtm` file beside the
//! datasets of the golden tree `tree-default`, give a tree or an error, never a panic, an
//! overflow or more memory than the limit allows.
#![no_main]

use std::path::PathBuf;
use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use viskit_io::{ReadOptions, read_vtm};

/// The limit each input is read under: 64 MiB, far below the fuzzer's 2048 MiB.
const LIMIT: u64 = 1 << 26;

/// The golden tree's datasets, by the paths its `.vtm` names them.
const DATASETS: [(&str, &[u8]); 5] = [
    ("tree-default_0.vti", include_bytes!("../../crates/viskit-io/tests/data/tree-default/tree-default_0.vti")),
    ("tree-default_1.vtp", include_bytes!("../../crates/viskit-io/tests/data/tree-default/tree-default_1.vtp")),
    ("tree-default_2.vtu", include_bytes!("../../crates/viskit-io/tests/data/tree-default/tree-default_2.vtu")),
    ("tree-default_3.vti", include_bytes!("../../crates/viskit-io/tests/data/tree-default/tree-default_3.vti")),
    ("tree-default_4.vtp", include_bytes!("../../crates/viskit-io/tests/data/tree-default/tree-default_4.vtp")),
];

/// A directory of this process's own, holding the datasets, where each input is written.
fn directory() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("viskit-fuzz-vtm-{}", std::process::id()));
        let datasets = dir.join("tree-default");
        std::fs::create_dir_all(&datasets).expect("a directory to fuzz in");
        for (name, bytes) in DATASETS {
            std::fs::write(datasets.join(name), bytes).expect("a dataset");
        }
        dir
    })
}

fuzz_target!(|data: &[u8]| {
    let path = directory().join("input.vtm");
    std::fs::write(&path, data).expect("the input");
    let _read = read_vtm(&path, &ReadOptions::new(LIMIT));
});
