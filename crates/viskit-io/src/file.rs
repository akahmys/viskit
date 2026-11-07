//! What VTK's XML files share as viskit writes them: the `VTKFile` element, field data,
//! attributes, points, cells and the appended blocks (docs/formats.md §2).

use std::io::{BufWriter, Write};

use viskit_core::{Association, Attribute, Attributes, CellArray, CellType, DataArray, Points};

use crate::Error;
use crate::compress::{Compression, WriteOptions, compressed};
use crate::xml::{Block, escape};

/// The attributes naming active arrays, in the order they are written.
const ACTIVE: [(Attribute, &str); 5] = [
    (Attribute::Scalars, "Scalars"),
    (Attribute::Vectors, "Vectors"),
    (Attribute::Normals, "Normals"),
    (Attribute::TCoords, "TCoords"),
    (Attribute::Tensors, "Tensors"),
];

/// One appended block: an array's values to write uncompressed, or its compressed block
/// already made, since its size must be known before the next offset.
enum Payload<'a> {
    Raw(Block<'a>),
    Compressed(Vec<u8>),
}

/// The XML of a file being made, and the blocks its arrays' offsets point to.
pub(crate) struct File<'a> {
    kind: &'static str,
    compression: Compression,
    xml: String,
    blocks: Vec<Payload<'a>>,
    offset: u64,
}

impl<'a> File<'a> {
    /// A file of `kind`, written as `options` say: the `VTKFile` element, the dataset's
    /// element opened by `open`, and the field data.
    pub(crate) fn begin(
        kind: &'static str,
        options: &WriteOptions,
        open: &str,
        field_data: &'a Attributes,
    ) -> Result<Self, Error> {
        let compression = options.compressed_by();
        let mut file =
            Self { kind, compression, xml: String::new(), blocks: Vec::new(), offset: 0 };
        let compressor = compression
            .compressor()
            .map_or_else(String::new, |name| format!(" compressor=\"{name}\""));
        file.line(
            0,
            &format!(
                "<VTKFile type=\"{kind}\" version=\"1.0\" byte_order=\"LittleEndian\" header_type=\"UInt64\"{compressor}>"
            ),
        );
        file.line(1, open);
        if !field_data.is_empty() {
            file.line(2, "<FieldData>");
            for array in field_data.arrays() {
                let tuples = Some(array.tuples());
                file.array(3, array.name(), array.data(), array.components(), tuples)?;
            }
            file.line(2, "</FieldData>");
        }
        Ok(file)
    }

    pub(crate) fn line(&mut self, depth: usize, text: &str) {
        for _ in 0..depth {
            self.xml.push_str("  ");
        }
        self.xml.push_str(text);
        self.xml.push('\n');
    }

    /// A `DataArray` element whose block is `block`, `attributes` written before `format`.
    fn element(&mut self, depth: usize, attributes: &str, block: Block<'a>) -> Result<(), Error> {
        let line =
            format!("<DataArray {attributes} format=\"appended\" offset=\"{}\" />", self.offset);
        self.line(depth, &line);
        let (payload, size) = match self.compression {
            Compression::None => (Payload::Raw(block), block.bytes()?.checked_add(8)),
            Compression::Zlib | Compression::Lz4 => {
                let made = compressed(block, self.compression)?;
                let size = u64::try_from(made.len()).ok();
                (Payload::Compressed(made), size)
            }
        };
        let end = size.and_then(|b| b.checked_add(self.offset));
        self.offset = end.ok_or(Error::TooLarge(block.len()))?;
        self.blocks.push(payload);
        Ok(())
    }

    fn array(
        &mut self,
        depth: usize,
        name: &str,
        data: &'a DataArray,
        components: usize,
        tuples: Option<usize>,
    ) -> Result<(), Error> {
        let mut attributes = format!(
            "type=\"{}\" Name=\"{}\" NumberOfComponents=\"{components}\"",
            data.element_type().vtk_name(),
            escape(name)?,
        );
        if let Some(tuples) = tuples {
            attributes.push_str(&format!(" NumberOfTuples=\"{tuples}\""));
        }
        self.element(depth, &attributes, Block::Data(data))
    }

    /// A `PointData` or `CellData` element: the active arrays named, then every array.
    pub(crate) fn attributes(
        &mut self,
        attributes: &'a Attributes,
        association: Association,
    ) -> Result<(), Error> {
        let element = match association {
            Association::Point => "PointData",
            Association::Cell => "CellData",
        };
        let mut open = format!("<{element}");
        for (attribute, xml) in ACTIVE {
            if let Some(active) = attributes.active(attribute) {
                if !attributes.get(active.name()).is_some_and(|first| std::ptr::eq(first, active)) {
                    let name = active.name().to_owned();
                    return Err(Error::ShadowedActive { association, attribute, name });
                }
                open.push_str(&format!(" {xml}=\"{}\"", escape(active.name())?));
            }
        }
        open.push('>');
        self.line(3, &open);
        for array in attributes.arrays() {
            self.array(4, array.name(), array.data(), array.components(), None)?;
        }
        self.line(3, &format!("</{element}>"));
        Ok(())
    }

    /// The `Points` element.
    pub(crate) fn points(&mut self, points: &'a Points) -> Result<(), Error> {
        self.line(3, "<Points>");
        self.array(4, "Points", points.data(), 3, None)?;
        self.line(3, "</Points>");
        Ok(())
    }

    /// The `connectivity` and `offsets` arrays of `cells`, the offsets without their
    /// leading 0.
    pub(crate) fn cells(&mut self, cells: &'a CellArray) -> Result<(), Error> {
        let offsets = cells.offsets().get(1..).unwrap_or_default();
        let int64 = "type=\"Int64\" Name=";
        self.element(4, &format!("{int64}\"connectivity\""), Block::Int64(cells.connectivity()))?;
        self.element(4, &format!("{int64}\"offsets\""), Block::Int64(offsets))
    }

    /// The `types` array: each cell's VTK number, as `UInt8`.
    pub(crate) fn types(&mut self, types: &'a [CellType]) -> Result<(), Error> {
        self.element(4, "type=\"UInt8\" Name=\"types\"", Block::Types(types))
    }

    /// Closes the piece and the dataset's element, then writes the XML, `_`, every block
    /// and the closing elements.
    pub(crate) fn end(mut self, out: impl Write) -> Result<(), Error> {
        self.line(2, "</Piece>");
        let close = format!("</{}>", self.kind);
        self.line(1, &close);
        self.line(1, "<AppendedData encoding=\"raw\">");
        let mut out = BufWriter::new(out);
        out.write_all(self.xml.as_bytes())?;
        out.write_all(b"   _")?;
        for payload in self.blocks {
            match payload {
                Payload::Raw(block) => block.write(&mut out)?,
                Payload::Compressed(bytes) => out.write_all(&bytes)?,
            }
        }
        out.write_all(b"\n  </AppendedData>\n</VTKFile>\n")?;
        out.into_inner().map_err(|e| Error::Io(e.into_error()))?.flush()?;
        Ok(())
    }
}
