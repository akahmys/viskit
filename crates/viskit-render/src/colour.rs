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
