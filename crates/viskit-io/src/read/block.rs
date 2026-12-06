//! An array's block: its header, in the file's width and byte order, its values, raw or
//! base64, compressed or not (docs/formats.md §2, §7).

use std::borrow::Cow;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use super::{Budget, File};
use crate::Error;
use crate::compress::Compression;

/// The byte order of a file's binary values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Order {
    /// `LittleEndian`.
    Little,
    /// `BigEndian`.
    Big,
}

/// The width of a header's numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Width {
    /// `UInt32`.
    U32,
    /// `UInt64`.
    U64,
}

impl Width {
    fn bytes(self) -> usize {
        match self {
            Self::U32 => 4,
            Self::U64 => 8,
        }
    }
}

/// How a block's bytes are held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Encoding {
    /// As they are.
    Raw,
    /// In base64.
    Base64,
}

/// What reading one block needs beside its bytes.
pub(crate) struct Reading<'f, 'a, 'b> {
    pub(crate) file: &'f File<'a>,
    pub(crate) budget: &'b mut Budget,
    /// The array's name, for an error.
    pub(crate) name: &'f str,
}

impl Reading<'_, '_, '_> {
    fn values(&self, reason: &'static str) -> Error {
        Error::Values { array: self.name.into(), reason }
    }

    /// The `index`th number of a header held in `header`.
    fn number(&self, header: &[u8], index: usize) -> Result<usize, Error> {
        let width = self.file.width.bytes();
        let start = index.checked_mul(width).ok_or_else(|| self.values("has a header too long"))?;
        let bytes = header
            .get(start..start.saturating_add(width))
            .ok_or_else(|| self.values("has a header past the end of the data"))?;
        let mut eight = [0_u8; 8];
        let value = match (self.file.order, self.file.width) {
            (Order::Little, _) => {
                eight.iter_mut().zip(bytes).for_each(|(e, b)| *e = *b);
                u64::from_le_bytes(eight)
            }
            (Order::Big, width) => {
                let pad = 8 - width.bytes();
                eight.iter_mut().skip(pad).zip(bytes).for_each(|(e, b)| *e = *b);
                u64::from_be_bytes(eight)
            }
        };
        usize::try_from(value).map_err(|_| self.values("has a size too large"))
    }

    /// The bytes of the values of the block that starts `src`, which must hold `expected`
    /// bytes of values.
    pub(crate) fn block<'s>(
        &mut self,
        src: &'s [u8],
        encoding: Encoding,
        expected: usize,
    ) -> Result<Cow<'s, [u8]>, Error> {
        match (encoding, self.file.compression) {
            (Encoding::Raw, Compression::None) => self.raw(src, expected).map(Cow::Borrowed),
            (Encoding::Base64, Compression::None) => self.base64(src, expected).map(Cow::Owned),
            (Encoding::Raw, compression) => {
                let count = self.number(src, 0)?;
                let header_len = self.header_len(count)?;
                let (header, data) = src
                    .split_at_checked(header_len)
                    .ok_or_else(|| self.values("has a header past the end of the data"))?;
                self.decompress(header, data, compression, expected).map(Cow::Owned)
            }
            (Encoding::Base64, compression) => {
                let first = self.decode(src, chars_for(self.file.width.bytes()))?;
                let header_len = self.header_len(self.number(&first, 0)?)?;
                let header_chars = chars_for(header_len);
                let header = self.decode(src, header_chars)?;
                let total = self.compressed_len(&header)?;
                let rest = src.get(header_chars..).unwrap_or_default();
                let data = self.decode(rest, chars_for(total))?;
                self.decompress(&header, &data, compression, expected).map(Cow::Owned)
            }
        }
    }

    /// An uncompressed raw block: its byte count, then its values.
    fn raw<'s>(&self, src: &'s [u8], expected: usize) -> Result<&'s [u8], Error> {
        let width = self.file.width.bytes();
        let count = self.number(src, 0)?;
        if count != expected {
            return Err(self.values("has a block of another size than its tuples need"));
        }
        src.get(width..width.saturating_add(count))
            .ok_or_else(|| self.values("has values past the end of the data"))
    }

    /// An uncompressed base64 block: its byte count and its values, encoded together.
    fn base64(&mut self, src: &[u8], expected: usize) -> Result<Vec<u8>, Error> {
        let width = self.file.width.bytes();
        let first = self.decode(src, chars_for(width))?;
        if self.number(&first, 0)? != expected {
            return Err(self.values("has a block of another size than its tuples need"));
        }
        let mut all = self.decode(src, chars_for(width.saturating_add(expected)))?;
        // Padding may decode to fewer bytes than the characters could hold.
        if all.len() != width.saturating_add(expected) {
            return Err(self.values("has a block of another size than its tuples need"));
        }
        // The header dropped in place, the values not copied.
        all.drain(..width);
        Ok(all)
    }

    /// The bytes of a compressed block's header of `count` pieces.
    fn header_len(&self, count: usize) -> Result<usize, Error> {
        count
            .checked_add(3)
            .and_then(|n| n.checked_mul(self.file.width.bytes()))
            .ok_or_else(|| self.values("has a header too long"))
    }

    /// The bytes of the compressed pieces a header counts.
    fn compressed_len(&self, header: &[u8]) -> Result<usize, Error> {
        let count = self.number(header, 0)?;
        (0..count).try_fold(0_usize, |sum, k| {
            sum.checked_add(self.number(header, k.saturating_add(3))?)
                .ok_or_else(|| self.values("has pieces too large"))
        })
    }

    /// The first `chars` characters of `src`, decoded from base64.
    fn decode(&mut self, src: &[u8], chars: usize) -> Result<Vec<u8>, Error> {
        let text =
            src.get(..chars).ok_or_else(|| self.values("has values past the end of the data"))?;
        self.budget.charge_values(chars / 4, 3)?;
        STANDARD.decode(text).map_err(|_| self.values("is not base64"))
    }

    /// The values of a compressed block: each piece decompressed to the size its header
    /// gives it, which together must be `expected` bytes.
    fn decompress(
        &mut self,
        header: &[u8],
        data: &[u8],
        compression: Compression,
        expected: usize,
    ) -> Result<Vec<u8>, Error> {
        let count = self.number(header, 0)?;
        let piece = self.number(header, 1)?;
        let last = self.number(header, 2)?;
        let full = if last == 0 { piece } else { last };
        let total = count
            .checked_sub(1)
            .map_or(Some(0), |before| before.checked_mul(piece).and_then(|b| b.checked_add(full)));
        if total != Some(expected) || (count > 0 && piece == 0) || last > piece {
            return Err(self.values("has pieces of another size than its tuples need"));
        }
        self.budget.charge_values(expected, 1)?;
        let mut out = vec![0_u8; expected];
        let mut at = 0_usize;
        for (k, chunk) in out.chunks_mut(piece.max(1)).enumerate() {
            let size = self.number(header, k.saturating_add(3))?;
            let end = at.checked_add(size).ok_or_else(|| self.values("has pieces too large"))?;
            let input = data
                .get(at..end)
                .ok_or_else(|| self.values("has pieces past the end of the data"))?;
            if inflate(input, chunk, compression) != Some(chunk.len()) {
                return Err(self.values("has a piece that does not decompress to its size"));
            }
            at = end;
        }
        Ok(out)
    }
}

/// Decompresses `input` into `out`, giving the bytes written, or none if it fails.
fn inflate(input: &[u8], out: &mut [u8], compression: Compression) -> Option<usize> {
    match compression {
        Compression::Zlib => miniz_oxide::inflate::decompress_slice_iter_to_slice(
            out,
            std::iter::once(input),
            true,
            false,
        )
        .ok(),
        Compression::Lz4 => lz4_flex::block::decompress_into(input, out).ok(),
        Compression::None => None,
    }
}

/// The base64 characters that encode `bytes` bytes, padded.
fn chars_for(bytes: usize) -> usize {
    bytes.div_ceil(3).saturating_mul(4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::ReadOptions;

    fn file(order: Order, width: Width, compression: Compression) -> File<'static> {
        File { order, width, compression, appended: None }
    }

    fn read(
        file: &File<'_>,
        src: &[u8],
        encoding: Encoding,
        expected: usize,
    ) -> Result<Vec<u8>, Error> {
        let mut budget = Budget::new(&ReadOptions::new(1 << 20));
        let mut reading = Reading { file, budget: &mut budget, name: "a" };
        reading.block(src, encoding, expected).map(Cow::into_owned)
    }

    #[test]
    fn a_raw_header_is_read_in_the_files_width_and_order() -> Result<(), Error> {
        let big = file(Order::Big, Width::U32, Compression::None);
        assert_eq!(read(&big, &[0, 0, 0, 2, 7, 9, 5], Encoding::Raw, 2)?, [7, 9]);
        let little = file(Order::Little, Width::U64, Compression::None);
        assert_eq!(read(&little, &[1, 0, 0, 0, 0, 0, 0, 0, 3], Encoding::Raw, 1)?, [3]);
        Ok(())
    }

    #[test]
    fn a_block_of_another_size_than_expected_is_refused() {
        let little = file(Order::Little, Width::U32, Compression::None);
        let read = read(&little, &[3, 0, 0, 0, 1, 2, 3], Encoding::Raw, 2);
        assert!(
            matches!(read, Err(Error::Values { reason, .. }) if reason.contains("another size"))
        );
    }

    #[test]
    fn base64_headers_are_padded_apart_from_the_pieces() -> Result<(), Error> {
        // One piece of 3 bytes, an LZ4 block of them, header and piece encoded apart.
        let piece = lz4_flex::block::compress(&[5, 6, 7]);
        let header: Vec<u8> = [1_u32, 32768, 3, u32::try_from(piece.len()).expect("small")]
            .iter()
            .flat_map(|n| n.to_le_bytes())
            .collect();
        let text = format!("{}{}", STANDARD.encode(header), STANDARD.encode(piece));
        let lz4 = file(Order::Little, Width::U32, Compression::Lz4);
        assert_eq!(read(&lz4, text.as_bytes(), Encoding::Base64, 3)?, [5, 6, 7]);
        Ok(())
    }

    #[test]
    fn a_piece_that_decompresses_to_another_size_is_refused() {
        let piece = lz4_flex::block::compress(&[5, 6]);
        let mut src: Vec<u8> = [1_u32, 32768, 3, u32::try_from(piece.len()).expect("small")]
            .iter()
            .flat_map(|n| n.to_le_bytes())
            .collect();
        src.extend(piece);
        let lz4 = file(Order::Little, Width::U32, Compression::Lz4);
        let read = read(&lz4, &src, Encoding::Raw, 3);
        assert!(matches!(read, Err(Error::Values { reason, .. }) if reason.contains("decompress")));
    }

    /// A header of `count` pieces of `piece` bytes, the last of `last`, then each of `pieces`
    /// as an LZ4 block.
    fn lz4_block(count: u32, piece: u32, last: u32, pieces: &[&[u8]]) -> Vec<u8> {
        let compressed: Vec<Vec<u8>> =
            pieces.iter().map(|p| lz4_flex::block::compress(p)).collect();
        let sizes = compressed.iter().map(|c| u32::try_from(c.len()).expect("small"));
        let header: Vec<u32> = [count, piece, last].into_iter().chain(sizes).collect();
        let mut out: Vec<u8> = header.iter().flat_map(|n| n.to_le_bytes()).collect();
        out.extend(compressed.concat());
        out
    }

    #[test]
    fn a_last_piece_longer_than_the_others_is_refused_and_one_as_long_reads() -> Result<(), Error> {
        let lz4 = file(Order::Little, Width::U32, Compression::Lz4);
        let longer = read(&lz4, &lz4_block(1, 2, 3, &[&[1, 2, 3]]), Encoding::Raw, 3);
        assert!(
            matches!(longer, Err(Error::Values { reason, .. }) if reason.contains("another size"))
        );
        assert_eq!(read(&lz4, &lz4_block(1, 3, 3, &[&[1, 2, 3]]), Encoding::Raw, 3)?, [1, 2, 3]);
        Ok(())
    }

    #[test]
    fn pieces_of_no_bytes_are_refused_even_for_no_values() {
        let lz4 = file(Order::Little, Width::U32, Compression::Lz4);
        let empty = read(&lz4, &lz4_block(1, 0, 0, &[&[]]), Encoding::Raw, 0);
        assert!(
            matches!(empty, Err(Error::Values { reason, .. }) if reason.contains("another size"))
        );
        assert_eq!(read(&lz4, &lz4_block(0, 32768, 0, &[]), Encoding::Raw, 0).ok(), Some(vec![]));
        // No pieces at all, of whatever size, is an empty block.
        assert_eq!(read(&lz4, &lz4_block(0, 0, 0, &[]), Encoding::Raw, 0).ok(), Some(vec![]));
    }

    /// Holds the limit's promise that a block decoded from base64 is counted before it is
    /// made (docs/formats.md §7): 3 bytes for each 4 characters.
    #[test]
    fn base64_decoded_is_counted_as_3_bytes_for_each_4_characters() -> Result<(), Error> {
        let none = file(Order::Little, Width::U32, Compression::None);
        let mut budget = Budget::new(&ReadOptions::new(6));
        let mut reading = Reading { file: &none, budget: &mut budget, name: "a" };
        assert_eq!(reading.decode(b"AAECAwQF", 8)?, [0, 1, 2, 3, 4, 5]);
        assert_eq!(budget.used, 6);
        Ok(())
    }
}
