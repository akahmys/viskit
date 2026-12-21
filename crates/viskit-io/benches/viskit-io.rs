//! Benchmark tier (TESTING.md §1) for `viskit-io`, on the shared harness
//! (`crates/viskit-core/benches/harness/mod.rs`, ADR-0051):
//! `cargo bench -p viskit-io --bench viskit-io --all-features`, `--record` to record a
//! baseline, `--record NAME` one item's.
//!
//! All items read and write in memory (`Vec<u8>` / `Cursor`), avoiding operating-system page
//! cache jitter. The workloads are a 48³ `ImageData` with scalar and vector point arrays, a
//! 32³-cell hexahedral `UnstructuredGrid`, and a 32,768-triangle `PolyData`.

use std::io::Cursor;
use std::sync::Arc;

use viskit_core::{
    Array, Attribute, Attributes, CellArray, CellType, DataArray, ImageData, Points, PolyData,
    UnstructuredGrid,
};
use viskit_io::{
    Compression, ReadOptions, WriteOptions, read_vti, read_vtp, read_vtu, write_vti, write_vtp,
    write_vtu,
};

#[path = "../../viskit-core/benches/harness/mod.rs"]
mod harness;
use harness::{Failure, Item, repeated};

const IMG_N: usize = 48;
const HEX_N: usize = 32;
const POLY_GRID: usize = 128;

fn main() -> Result<(), Failure> {
    harness::run(env!("CARGO_MANIFEST_DIR"), "viskit-io", Data::new, Data::items)
}

#[expect(clippy::cast_possible_truncation, reason = "small grid coordinates fit in f32")]
fn f64_to_f32(v: f64) -> f32 {
    v as f32
}

fn make_image() -> Result<ImageData, Failure> {
    let n_pts = IMG_N * IMG_N * IMG_N;
    let mut scalars = Vec::with_capacity(n_pts);
    let mut vectors = Vec::with_capacity(n_pts * 3);
    let half = f64::from(u32::try_from(IMG_N)?) * 0.5;
    for k in 0..IMG_N {
        let z = f64::from(u32::try_from(k)?) - half;
        for j in 0..IMG_N {
            let y = f64::from(u32::try_from(j)?) - half;
            for i in 0..IMG_N {
                let x = f64::from(u32::try_from(i)?) - half;
                scalars.push(f64_to_f32((x * x + y * y + z * z).sqrt() - half * 0.6));
                vectors.extend_from_slice(&[f64_to_f32(-y), f64_to_f32(x), f64_to_f32(z * 0.25)]);
            }
        }
    }
    let mut pd = Attributes::new();
    pd.push(Array::new("sdf", 1, DataArray::F32(Arc::from(scalars)))?);
    pd.push(Array::new("vel", 3, DataArray::F32(Arc::from(vectors)))?);
    pd.set_active(Attribute::Scalars, 0)?;
    pd.set_active(Attribute::Vectors, 1)?;
    let img = ImageData::new([IMG_N; 3], [0.0; 3], [1.0; 3])?.with_point_data(pd)?;
    Ok(img)
}

fn make_hex_grid() -> Result<UnstructuredGrid, Failure> {
    let p_n = HEX_N + 1;
    let mut coords = Vec::with_capacity(p_n * p_n * p_n * 3);
    let mut scalars = Vec::with_capacity(p_n * p_n * p_n);
    for k in 0..p_n {
        for j in 0..p_n {
            for i in 0..p_n {
                let (x, y, z) = (
                    f64::from(u32::try_from(i)?),
                    f64::from(u32::try_from(j)?),
                    f64::from(u32::try_from(k)?),
                );
                coords.extend_from_slice(&[x, y, z]);
                scalars.push(x * 0.1 + y * 0.2 + z * 0.3);
            }
        }
    }
    let n_cells = HEX_N * HEX_N * HEX_N;
    let mut offsets = Vec::with_capacity(n_cells + 1);
    let mut conn = Vec::with_capacity(n_cells * 8);
    offsets.push(0_i64);
    let pt = |i: usize, j: usize, k: usize| i64::try_from(i + j * p_n + k * p_n * p_n);
    for k in 0..HEX_N {
        for j in 0..HEX_N {
            for i in 0..HEX_N {
                conn.extend_from_slice(&[
                    pt(i, j, k)?,
                    pt(i + 1, j, k)?,
                    pt(i + 1, j + 1, k)?,
                    pt(i, j + 1, k)?,
                    pt(i, j, k + 1)?,
                    pt(i + 1, j, k + 1)?,
                    pt(i + 1, j + 1, k + 1)?,
                    pt(i, j + 1, k + 1)?,
                ]);
                offsets.push(i64::try_from(conn.len())?);
            }
        }
    }
    let mut pd = Attributes::new();
    pd.push(Array::new("s", 1, DataArray::F64(Arc::from(scalars)))?);
    let ug = UnstructuredGrid::new(
        Points::new(DataArray::F64(Arc::from(coords)))?,
        CellArray::new(Arc::from(offsets), Arc::from(conn))?,
        Arc::from(vec![CellType::Hexahedron; n_cells]),
    )?
    .with_point_data(pd)?;
    Ok(ug)
}

fn make_poly() -> Result<PolyData, Failure> {
    let p_n = POLY_GRID + 1;
    let mut coords = Vec::with_capacity(p_n * p_n * 3);
    for j in 0..p_n {
        for i in 0..p_n {
            let (x, y) = (f64::from(u32::try_from(i)?), f64::from(u32::try_from(j)?));
            coords.extend_from_slice(&[x, y, (x * 0.1).sin() * (y * 0.1).cos()]);
        }
    }
    let n_tris = POLY_GRID * POLY_GRID * 2;
    let mut offsets = Vec::with_capacity(n_tris + 1);
    let mut conn = Vec::with_capacity(n_tris * 3);
    offsets.push(0_i64);
    for j in 0..POLY_GRID {
        for i in 0..POLY_GRID {
            let a = i64::try_from(i + j * p_n)?;
            let b = a + 1;
            let c = a + i64::try_from(p_n)?;
            let d = c + 1;
            conn.extend_from_slice(&[a, b, d, a, d, c]);
            offsets.push(i64::try_from(conn.len() - 3)?);
            offsets.push(i64::try_from(conn.len())?);
        }
    }
    let poly = PolyData::new(
        Points::new(DataArray::F64(Arc::from(coords)))?,
        CellArray::empty(),
        CellArray::empty(),
        CellArray::new(Arc::from(offsets), Arc::from(conn))?,
        CellArray::empty(),
    )?;
    Ok(poly)
}

struct Data {
    img: ImageData,
    ug: UnstructuredGrid,
    poly: PolyData,
    vti_raw: Vec<u8>,
    vti_lz4: Vec<u8>,
    vti_zlib: Vec<u8>,
    vtu_raw: Vec<u8>,
    vtu_lz4: Vec<u8>,
    vtp_raw: Vec<u8>,
    raw: WriteOptions,
    lz4: WriteOptions,
    zlib: WriteOptions,
    ro: ReadOptions,
}

fn write_item<'a>(
    name: &str,
    times: u32,
    cap: usize,
    f: impl Fn(&mut Vec<u8>) -> Result<(), viskit_io::Error> + 'a,
) -> Item<'a> {
    repeated(
        name,
        times,
        Box::new(move || {
            let mut buf = Vec::with_capacity(cap);
            f(&mut buf)?;
            Ok(f64::from(u32::try_from(buf.len())?))
        }),
    )
}

fn read_item<'a>(
    name: &str,
    times: u32,
    f: impl Fn() -> Result<usize, viskit_io::Error> + 'a,
) -> Item<'a> {
    repeated(name, times, Box::new(move || Ok(f64::from(u32::try_from(f()?)?))))
}

impl Data {
    fn new() -> Result<Self, Failure> {
        let img = make_image()?;
        let ug = make_hex_grid()?;
        let poly = make_poly()?;
        let raw = WriteOptions::default();
        let lz4 = WriteOptions::default().compression(Compression::Lz4);
        let zlib = WriteOptions::default().compression(Compression::Zlib);
        let ro = ReadOptions::new(64 << 20);
        let (mut vti_raw, mut vti_lz4, mut vti_zlib) = (Vec::new(), Vec::new(), Vec::new());
        let (mut vtu_raw, mut vtu_lz4, mut vtp_raw) = (Vec::new(), Vec::new(), Vec::new());
        write_vti(&img, &raw, &mut vti_raw)?;
        write_vti(&img, &lz4, &mut vti_lz4)?;
        write_vti(&img, &zlib, &mut vti_zlib)?;
        write_vtu(&ug, &raw, &mut vtu_raw)?;
        write_vtu(&ug, &lz4, &mut vtu_lz4)?;
        write_vtp(&poly, &raw, &mut vtp_raw)?;
        Ok(Self {
            img,
            ug,
            poly,
            vti_raw,
            vti_lz4,
            vti_zlib,
            vtu_raw,
            vtu_lz4,
            vtp_raw,
            raw,
            lz4,
            zlib,
            ro,
        })
    }

    fn items(&self) -> Vec<Item<'_>> {
        vec![
            write_item("vti_write_raw", 12, self.vti_raw.len(), |b| {
                write_vti(&self.img, &self.raw, b)
            }),
            write_item("vti_write_lz4", 2, self.vti_lz4.len(), |b| {
                write_vti(&self.img, &self.lz4, b)
            }),
            write_item("vti_write_zlib", 1, self.vti_zlib.len(), |b| {
                write_vti(&self.img, &self.zlib, b)
            }),
            read_item("vti_read_raw", 16, || {
                Ok(read_vti(Cursor::new(&self.vti_raw), &self.ro)?.n_points())
            }),
            read_item("vti_read_lz4", 6, || {
                Ok(read_vti(Cursor::new(&self.vti_lz4), &self.ro)?.n_points())
            }),
            read_item("vti_read_zlib", 2, || {
                Ok(read_vti(Cursor::new(&self.vti_zlib), &self.ro)?.n_points())
            }),
            write_item("vtu_write_raw", 10, self.vtu_raw.len(), |b| {
                write_vtu(&self.ug, &self.raw, b)
            }),
            write_item("vtu_write_lz4", 2, self.vtu_lz4.len(), |b| {
                write_vtu(&self.ug, &self.lz4, b)
            }),
            read_item("vtu_read_raw", 8, || {
                Ok(read_vtu(Cursor::new(&self.vtu_raw), &self.ro)?.n_cells())
            }),
            read_item("vtu_read_lz4", 4, || {
                Ok(read_vtu(Cursor::new(&self.vtu_lz4), &self.ro)?.n_cells())
            }),
            write_item("vtp_write_raw", 24, self.vtp_raw.len(), |b| {
                write_vtp(&self.poly, &self.raw, b)
            }),
            read_item("vtp_read_raw", 24, || {
                Ok(read_vtp(Cursor::new(&self.vtp_raw), &self.ro)?.polys().len())
            }),
        ]
    }
}
