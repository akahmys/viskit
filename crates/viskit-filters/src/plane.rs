//! Oriented cutting plane in 3D world space (ADR-0031).

use crate::Error;

/// An oriented plane through `origin` with a unit `normal` (ADR-0031).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plane {
    origin: [f64; 3],
    normal: [f64; 3],
}

impl Plane {
    /// Builds a plane from a point `origin` on the plane and a non-zero `normal`, normalized to
    /// unit length without overflow or underflow.
    ///
    /// # Errors
    ///
    /// [`Error::NonFinitePlane`] if any component of `origin` or `normal` is `NaN` or
    /// infinite, and [`Error::ZeroNormal`] if `normal` has zero length.
    pub fn from_origin_normal(origin: [f64; 3], normal: [f64; 3]) -> Result<Self, Error> {
        if origin.iter().any(|x| !x.is_finite()) || normal.iter().any(|x| !x.is_finite()) {
            return Err(Error::NonFinitePlane);
        }
        let scale = normal[0].abs().max(normal[1].abs()).max(normal[2].abs());
        if scale == 0.0 {
            return Err(Error::ZeroNormal);
        }
        let scaled = [normal[0] / scale, normal[1] / scale, normal[2] / scale];
        let inv =
            1.0 / (scaled[0] * scaled[0] + scaled[1] * scaled[1] + scaled[2] * scaled[2]).sqrt();
        Ok(Self { origin, normal: [scaled[0] * inv, scaled[1] * inv, scaled[2] * inv] })
    }

    /// A point lying on the plane.
    #[must_use]
    pub fn origin(&self) -> [f64; 3] {
        self.origin
    }

    /// The unit normal vector of the plane.
    #[must_use]
    pub fn normal(&self) -> [f64; 3] {
        self.normal
    }

    /// Signed Euclidean distance from the plane along [`Self::normal`].
    #[must_use]
    pub fn signed_distance(&self, point: [f64; 3]) -> f64 {
        (point[0] - self.origin[0]) * self.normal[0]
            + (point[1] - self.origin[1]) * self.normal[1]
            + (point[2] - self.origin[2]) * self.normal[2]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOL: f64 = 1e-12;

    #[test]
    fn rejects_non_finite_components_and_zero_normal() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            for i in 0..3 {
                let mut o = [1.0, 2.0, 3.0];
                o[i] = bad;
                assert_eq!(
                    Plane::from_origin_normal(o, [0.0, 0.0, 1.0]),
                    Err(Error::NonFinitePlane)
                );
                let mut n = [0.0, 0.0, 1.0];
                n[i] = bad;
                assert_eq!(
                    Plane::from_origin_normal([1.0, 2.0, 3.0], n),
                    Err(Error::NonFinitePlane)
                );
            }
        }
        assert_eq!(Plane::from_origin_normal([0.0; 3], [0.0; 3]), Err(Error::ZeroNormal));
    }

    #[test]
    fn normalizes_and_computes_signed_distance() {
        let p = Plane::from_origin_normal([1.0, -2.0, 3.0], [2.0, 3.0, 6.0]).expect("plane");
        assert_eq!(p.origin().map(f64::to_bits), [1.0_f64, -2.0, 3.0].map(f64::to_bits));
        assert!((p.normal()[0] - 2.0 / 7.0).abs() < TOL);
        assert!((p.normal()[1] - 3.0 / 7.0).abs() < TOL);
        assert!((p.normal()[2] - 6.0 / 7.0).abs() < TOL);
        assert!((p.signed_distance([4.0, -5.0, 11.0]) - 45.0 / 7.0).abs() < TOL);

        let huge = Plane::from_origin_normal([0.0; 3], [1e308, 1e308, 0.0]).expect("huge");
        assert!((huge.normal()[0] - std::f64::consts::FRAC_1_SQRT_2).abs() < TOL);
        let tiny = Plane::from_origin_normal([0.0; 3], [1e-200, 0.0, 0.0]).expect("tiny");
        assert!((tiny.normal()[0] - 1.0).abs() < TOL);
    }
}
