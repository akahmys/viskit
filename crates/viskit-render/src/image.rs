//! A drawn image.

/// An image of RGBA8 pixels, in rows from the top, each row from the left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Image {
    /// An image of `pixels`, four bytes each, `width` times `height` of them.
    pub(crate) fn new(width: u32, height: u32, pixels: Vec<u8>) -> Self {
        Self { width, height, pixels }
    }

    /// The width in pixels.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// The height in pixels.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The pixels' bytes: red, green, blue and alpha of each pixel, in rows from the top.
    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// The pixel in column `x` from the left and row `y` from the top, or `None` outside
    /// the image.
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let at = 4
            * (usize::try_from(y).ok()? * usize::try_from(self.width).ok()?
                + usize::try_from(x).ok()?);
        let bytes = self.pixels.get(at..at + 4)?;
        Some([bytes[0], bytes[1], bytes[2], bytes[3]])
    }
}
