//! The golden images' PNG files, written and read by the test alone (ADR-0024): RGBA8, not
//! interlaced, every row filter 0, one `IDAT` holding one zlib stream. The reader refuses
//! any other kind, and a chunk whose CRC is wrong. The layout is the PNG specification's
//! (W3C, third edition, 24 June 2025, §5 and §11.2).

use std::path::Path;

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
/// Bit depth 8, colour type 6 (truecolour with alpha), compression 0, filter 0, interlace 0.
const KIND: [u8; 5] = [8, 6, 0, 0, 0];

/// The CRC-32 of `bytes`: the reflected polynomial `0xEDB88320`, from all ones, inverted.
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// `pixels`, RGBA8 rows from the top, as a PNG file's bytes.
pub fn encode(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let row = 4 * usize::try_from(width).unwrap();
    assert_eq!(pixels.len(), row * usize::try_from(height).unwrap());
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&KIND);
    let mut raw = Vec::with_capacity(pixels.len() + pixels.len() / row.max(1));
    for line in pixels.chunks(row.max(1)) {
        raw.push(0); // filter type 0, None
        raw.extend_from_slice(line);
    }
    let mut out = SIGNATURE.to_vec();
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6));
    chunk(&mut out, b"IEND", &[]);
    out
}

/// A PNG file's width, height and pixels, RGBA8 rows from the top, or why it is not the
/// one kind `encode` writes.
pub fn decode(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut rest = bytes.strip_prefix(&SIGNATURE).ok_or("no PNG signature")?;
    let mut chunks = Vec::new();
    while !rest.is_empty() {
        let length = u32::from_be_bytes(rest.get(..4).ok_or("a cut length")?.try_into().unwrap());
        let end = 8 + usize::try_from(length).unwrap();
        let body = rest.get(4..end).ok_or("a cut chunk")?;
        let crc =
            u32::from_be_bytes(rest.get(end..end + 4).ok_or("a cut CRC")?.try_into().unwrap());
        if crc32(body) != crc {
            return Err(format!("the CRC of {:?} is wrong", String::from_utf8_lossy(&body[..4])));
        }
        chunks.push((&body[..4], &body[4..]));
        rest = &rest[end + 4..];
    }
    let [(b"IHDR", header), (b"IDAT", data), (b"IEND", [])] = chunks.as_slice() else {
        return Err("not IHDR, one IDAT and IEND".to_owned());
    };
    let (width, height) = match header {
        [w @ .., k0, k1, k2, k3, k4] if w.len() == 8 && [*k0, *k1, *k2, *k3, *k4] == KIND => (
            u32::from_be_bytes(w[..4].try_into().unwrap()),
            u32::from_be_bytes(w[4..].try_into().unwrap()),
        ),
        _ => {
            return Err(
                "not 8-bit RGBA, uncompressed by other means, filter 0, not interlaced".to_owned()
            );
        }
    };
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib(data).map_err(|e| format!("{e:?}"))?;
    let row = 1 + 4 * usize::try_from(width).unwrap();
    if raw.len() != row * usize::try_from(height).unwrap() {
        return Err(format!("{} bytes of rows for {width}x{height}", raw.len()));
    }
    let mut pixels = Vec::with_capacity(raw.len());
    for line in raw.chunks(row) {
        match line.split_first() {
            Some((0, line)) => pixels.extend_from_slice(line),
            _ => return Err("a row of a filter other than 0".to_owned()),
        }
    }
    Ok((width, height, pixels))
}

pub fn write(path: &Path, width: u32, height: u32, pixels: &[u8]) {
    std::fs::write(path, encode(width, height, pixels)).unwrap();
}

pub fn read(path: &Path) -> (u32, u32, Vec<u8>) {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    decode(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}
