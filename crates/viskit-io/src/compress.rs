//! Compressing an appended block: the options a writer takes, and the block's layout
//! (docs/formats.md §2).

use crate::Error;
use crate::xml::Block;

/// The uncompressed bytes of each compressed piece but the last (docs/formats.md §2).
const PIECE: usize = 32768;

/// The zlib level, the one VTK 9.7.2's writers set.
const ZLIB_LEVEL: u8 = 5;

/// How the appended data is compressed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Compression {
    /// Not compressed.
    #[default]
    None,
    /// zlib, each piece a zlib stream at level 5 (VTK: `vtkZLibDataCompressor`).
    Zlib,
    /// LZ4, each piece an LZ4 block (VTK: `vtkLZ4DataCompressor`).
    Lz4,
}

impl Compression {
    /// The `compressor` attribute of a file compressed so, or none.
    pub(crate) fn compressor(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Zlib => Some("vtkZLibDataCompressor"),
            Self::Lz4 => Some("vtkLZ4DataCompressor"),
        }
    }
}

/// How a writer writes a file. The default writes uncompressed data.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WriteOptions {
    compression: Compression,
}

impl WriteOptions {
    /// The options with the appended data compressed by `compression`.
    #[must_use]
    pub fn compression(mut self, compression: Compression) -> Self {
        self.compression = compression;
        self
    }

    /// How the appended data is compressed.
    #[must_use]
    pub fn compressed_by(&self) -> Compression {
        self.compression
    }
}

/// The compressed block of `block`: its header of `UInt64`s, then its compressed pieces.
///
/// # Errors
///
/// [`Error::TooLarge`] if the values' bytes overflow a `u64`.
pub(crate) fn compressed(block: Block<'_>, compression: Compression) -> Result<Vec<u8>, Error> {
    let mut raw = Vec::with_capacity(usize::try_from(block.bytes()?).unwrap_or(0));
    block.write_values(&mut raw)?;
    let pieces: Vec<Vec<u8>> = raw
        .chunks(PIECE)
        .map(|piece| match compression {
            Compression::Zlib => miniz_oxide::deflate::compress_to_vec_zlib(piece, ZLIB_LEVEL),
            Compression::Lz4 => lz4_flex::block::compress(piece),
            Compression::None => piece.to_vec(),
        })
        .collect();
    let count = |n: usize| u64::try_from(n).map_err(|_| Error::TooLarge(block.len()));
    let payload_len: usize = pieces.iter().map(Vec::len).sum();
    let mut out = Vec::with_capacity((3 + pieces.len()) * 8 + payload_len);
    for word in [count(pieces.len())?, count(PIECE)?, count(raw.len() % PIECE)?] {
        out.extend_from_slice(&word.to_le_bytes());
    }
    for piece in &pieces {
        out.extend_from_slice(&count(piece.len())?.to_le_bytes());
    }
    for piece in pieces {
        out.extend_from_slice(&piece);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use viskit_core::DataArray;

    use super::*;

    /// The header's `UInt64`s, the pieces after it decompressed, and their total.
    fn read(block: &[u8], compression: Compression) -> (Vec<u64>, Vec<u8>) {
        let word = |i: usize| {
            let bytes: [u8; 8] = block[8 * i..8 * i + 8].try_into().expect("word");
            u64::from_le_bytes(bytes)
        };
        let n = usize::try_from(word(0)).expect("small");
        let header: Vec<u64> = (0..3 + n).map(word).collect();
        let mut at = 8 * (3 + n);
        let mut values = Vec::new();
        for (i, &size) in header[3..].iter().enumerate() {
            let size = usize::try_from(size).expect("small");
            let piece = &block[at..at + size];
            let whole = if i + 1 == n && header[2] != 0 { header[2] } else { header[1] };
            let whole = usize::try_from(whole).expect("small");
            values.extend(match compression {
                Compression::Zlib => {
                    miniz_oxide::inflate::decompress_to_vec_zlib(piece).expect("zlib")
                }
                Compression::Lz4 => lz4_flex::block::decompress(piece, whole).expect("lz4"),
                Compression::None => piece.to_vec(),
            });
            at += size;
        }
        assert_eq!(at, block.len(), "nothing after the pieces");
        (header, values)
    }

    #[test]
    fn values_are_cut_into_pieces_of_32768_bytes_each_compressed() -> Result<(), Error> {
        let values: Vec<u8> =
            (0..2 * PIECE + 8).map(|i| u8::try_from(i % 251).expect("small")).collect();
        let data = DataArray::U8(values.clone().into());
        for compression in [Compression::Zlib, Compression::Lz4] {
            let (header, read) = read(&compressed(Block::Data(&data), compression)?, compression);
            assert_eq!(header[..3], [3, 32768, 8], "{compression:?}");
            assert_eq!(read, values, "{compression:?}");
        }
        Ok(())
    }

    #[test]
    fn a_last_piece_that_is_full_is_counted_as_0() -> Result<(), Error> {
        let values: Vec<i64> = (0..8192).collect();
        for compression in [Compression::Zlib, Compression::Lz4] {
            let (header, read) =
                read(&compressed(Block::Int64(&values), compression)?, compression);
            assert_eq!(header[..3], [2, 32768, 0], "{compression:?}");
            let expected: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
            assert_eq!(read, expected, "{compression:?}");
        }
        Ok(())
    }

    #[test]
    fn an_empty_array_is_a_header_of_no_piece() -> Result<(), Error> {
        for compression in [Compression::Zlib, Compression::Lz4] {
            let block = compressed(Block::Int64(&[]), compression)?;
            let words: Vec<u8> = [0_u64, 32768, 0].iter().flat_map(|n| n.to_le_bytes()).collect();
            assert_eq!(block, words, "{compression:?}");
        }
        Ok(())
    }
}
