//! Writing `.vtm`: the tree's elements, and each dataset's file (docs/formats.md §6).

use std::fs;
use std::path::Path;
use std::sync::Arc;

use viskit_core::{ImageData, MultiBlock, SparseVolume};
use viskit_io::{Compression, Error, WriteOptions, write_vtm};

fn image() -> ImageData {
    ImageData::new([2, 1, 1], [0.0; 3], [1.0; 3]).expect("image")
}

#[test]
fn datasets_are_numbered_in_a_walk_of_the_tree() {
    let mut inner = MultiBlock::new();
    inner.push("b", image());
    inner.push("hollow", MultiBlock::new());
    let mut root = MultiBlock::new();
    root.push("a", image());
    root.push("inner", inner);
    root.push("c", image());
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("walk");
    fs::create_dir_all(&dir).expect("directory");
    write_vtm(&root, &WriteOptions::default(), dir.join("t.vtm")).expect("write");
    let text = fs::read_to_string(dir.join("t.vtm")).expect("read");
    let expected = "\
<VTKFile type=\"vtkMultiBlockDataSet\" version=\"1.0\" byte_order=\"LittleEndian\">
  <vtkMultiBlockDataSet>
    <DataSet index=\"0\" name=\"a\" file=\"t/t_0.vti\"/>
    <Block index=\"1\" name=\"inner\">
      <DataSet index=\"0\" name=\"b\" file=\"t/t_1.vti\"/>
      <Block index=\"1\" name=\"hollow\">
      </Block>
    </Block>
    <DataSet index=\"2\" name=\"c\" file=\"t/t_2.vti\"/>
  </vtkMultiBlockDataSet>
</VTKFile>
";
    assert_eq!(text, expected);
    for k in 0..3 {
        assert!(dir.join(format!("t/t_{k}.vti")).is_file(), "t_{k}.vti");
    }
}

#[test]
fn each_dataset_is_compressed_as_the_options_say() {
    let mut root = MultiBlock::new();
    root.push("a", image());
    let mut inner = MultiBlock::new();
    inner.push("b", image());
    root.push("inner", inner);
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("compressed-tree");
    fs::create_dir_all(&dir).expect("directory");
    let options = WriteOptions::default().compression(Compression::Lz4);
    write_vtm(&root, &options, dir.join("c.vtm")).expect("write");
    for k in 0..2 {
        let text = fs::read(dir.join(format!("c/c_{k}.vti"))).expect("read");
        let text = String::from_utf8_lossy(&text);
        assert!(text.contains("compressor=\"vtkLZ4DataCompressor\""), "c_{k}.vti");
    }
}

/// A `SparseVolume`, which no VTK file holds, is refused wherever it lies in the tree, and
/// nothing is written.
#[test]
fn a_sparse_volume_in_the_tree_is_refused_before_anything_is_written() {
    let sparse = SparseVolume::new(1.0, Vec::new(), Arc::from([]), Vec::new()).expect("volume");
    let mut deep = MultiBlock::new();
    deep.push("volume", sparse);
    let mut inner = MultiBlock::new();
    inner.push("b", image());
    inner.push("deep", deep);
    let mut root = MultiBlock::new();
    root.push("a", image());
    root.push("inner", inner);
    root.push("c", image());
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("sparse-tree");
    fs::create_dir_all(&dir).expect("directory");
    let refused = write_vtm(&root, &WriteOptions::default(), dir.join("s.vtm"));
    assert!(matches!(refused, Err(Error::NotWritten("SparseVolume"))), "{refused:?}");
    assert!(!dir.join("s.vtm").exists() && !dir.join("s").exists());
}
