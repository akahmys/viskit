//! The colour map: values to colours, linearly in RGB between colours placed along a range.

use crate::Error;

/// Colours placed at fractions of a range of values, a value coloured linearly in red,
/// green and blue between the two around it (ADR-0025).
#[derive(Debug, Clone, PartialEq)]
pub struct ColourMap {
    points: Vec<(f64, [u8; 3])>,
    low: f64,
    span: f64,
    nan: [u8; 3],
}

impl ColourMap {
    /// A map placing each of `points`, a fraction and a colour, at that fraction of
    /// `range`, low to high, and colouring a NaN `nan`. The fractions run from 0 to 1,
    /// increasing: at least two, the first 0 and the last 1.
    ///
    /// # Errors
    ///
    /// [`Error::ColourPoints`] if the fractions are not so, and [`Error::ColourRange`] if
    /// the range's low end is not below its high one, or their difference is not finite.
    pub fn new(points: Vec<(f64, [u8; 3])>, range: [f64; 2], nan: [u8; 3]) -> Result<Self, Error> {
        let fractions: Vec<f64> = points.iter().map(|p| p.0).collect();
        let increasing = fractions.windows(2).all(|w| w[0] < w[1]);
        if fractions.len() < 2
            || fractions.first() != Some(&0.0)
            || fractions.last() != Some(&1.0)
            || !increasing
        {
            return Err(Error::ColourPoints(fractions));
        }
        let [low, high] = range;
        let span = high - low;
        if !(span > 0.0 && span.is_finite()) {
            return Err(Error::ColourRange { low, high });
        }
        Ok(Self { points, low, span, nan })
    }

    /// The `[low, high]` scalar range mapped by this colour map.
    #[must_use]
    pub fn range(&self) -> [f64; 2] {
        [self.low, self.low + self.span]
    }

    /// The perceptually uniform Viridis preset over `range`, colouring a NaN `nan`
    /// (ADR-0040).
    ///
    /// # Errors
    ///
    /// [`Error::ColourRange`] if `range` is not a finite ascending span.
    pub fn viridis(range: [f64; 2], nan: [u8; 3]) -> Result<Self, Error> {
        let points = vec![
            (0.0, [68, 1, 84]),
            (0.25, [58, 79, 126]),
            (0.5, [33, 145, 140]),
            (0.75, [94, 201, 98]),
            (1.0, [253, 231, 37]),
        ];
        Self::new(points, range, nan)
    }

    /// The perceptually uniform Plasma preset over `range`, colouring a NaN `nan`
    /// (ADR-0040).
    ///
    /// # Errors
    ///
    /// [`Error::ColourRange`] if `range` is not a finite ascending span.
    pub fn plasma(range: [f64; 2], nan: [u8; 3]) -> Result<Self, Error> {
        let points = vec![
            (0.0, [13, 8, 135]),
            (0.25, [107, 4, 167]),
            (0.5, [203, 65, 145]),
            (0.75, [250, 162, 56]),
            (1.0, [240, 249, 33]),
        ];
        Self::new(points, range, nan)
    }

    /// The diverging Cool-Warm preset (Moreland 2009) over `range`, colouring a NaN `nan`
    /// (ADR-0040).
    ///
    /// # Errors
    ///
    /// [`Error::ColourRange`] if `range` is not a finite ascending span.
    pub fn coolwarm(range: [f64; 2], nan: [u8; 3]) -> Result<Self, Error> {
        let points = vec![(0.0, [59, 76, 192]), (0.5, [221, 221, 221]), (1.0, [180, 4, 38])];
        Self::new(points, range, nan)
    }

    /// A linear black-to-white grayscale preset over `range`, colouring a NaN `nan`
    /// (ADR-0040).
    ///
    /// # Errors
    ///
    /// [`Error::ColourRange`] if `range` is not a finite ascending span.
    pub fn grayscale(range: [f64; 2], nan: [u8; 3]) -> Result<Self, Error> {
        let points = vec![(0.0, [0, 0, 0]), (1.0, [255, 255, 255])];
        Self::new(points, range, nan)
    }

    /// The colour of `value`: between the two points around its fraction of the range,
    /// computed in f64 and rounded to 8 bits; the first point's colour at or below the
    /// range, the last's at or above it, as VTK's `vtkColorTransferFunction` clamps; and
    /// the NaN colour for a NaN.
    #[must_use]
    pub fn colour(&self, value: f64) -> [u8; 3] {
        if value.is_nan() {
            return self.nan;
        }
        // Clamped, `t` is in some span: the last fraction is 1.
        let t = ((value - self.low) / self.span).clamp(0.0, 1.0);
        let span = self.points.windows(2).find(|w| t <= w[1].0);
        span.map_or(self.nan, |w| {
            let [(f0, c0), (f1, c1)] = [w[0], w[1]];
            let s = (t - f0) / (f1 - f0);
            [0, 1, 2].map(|i| channel(c0[i], c1[i], s))
        })
    }
}

/// `a` to `b` at `s`, from 0 to 1, rounded to the nearest of 0 to 255.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a value between two u8, rounded, is a u8"
)]
fn channel(a: u8, b: u8, s: f64) -> u8 {
    let (a, b) = (f64::from(a), f64::from(b));
    (a + s * (b - a)).round() as u8
}
