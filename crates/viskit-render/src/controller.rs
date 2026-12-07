//! Input-event-agnostic orbit, pan and zoom camera controller (ADR-0040).

use crate::camera::{cross, unit};
use crate::{Camera, Error};

/// Maximum pitch angle from the horizontal plane, keeping `view_up` off the view direction.
const MAX_ELEVATION: f64 = 1.55;

/// Interactive orbit, pan and zoom camera state, independent of any windowing or browser
/// event system (ADR-0040).
#[derive(Debug, Clone, PartialEq)]
pub struct OrbitController {
    focal: [f64; 3],
    azimuth: f64,
    elevation: f64,
    distance: f64,
    scale: f64,
    min_scale: f64,
    max_scale: f64,
}

impl OrbitController {
    /// A controller framed on the axis-aligned box from `bounds_min` to `bounds_max`, with
    /// `+Z` as world up.
    #[must_use]
    pub fn from_bounds(bounds_min: [f64; 3], bounds_max: [f64; 3]) -> Self {
        let focal = [0, 1, 2].map(|i| 0.5 * (bounds_min[i] + bounds_max[i]));
        let extent = [0, 1, 2].map(|i| (bounds_max[i] - bounds_min[i]).max(1.0));
        let diagonal =
            (extent[0] * extent[0] + extent[1] * extent[1] + extent[2] * extent[2]).sqrt();
        let scale = 0.6 * diagonal;
        Self {
            focal,
            azimuth: 0.7,
            elevation: 0.45,
            distance: diagonal,
            scale,
            min_scale: scale * 1e-3,
            max_scale: scale * 1e3,
        }
    }

    /// Turns the camera around its focal point by `delta_azimuth` and `delta_elevation`
    /// radians, clamping elevation away from the `+Z` / `-Z` poles.
    pub fn orbit(&mut self, delta_azimuth: f64, delta_elevation: f64) {
        self.azimuth -= delta_azimuth;
        self.elevation = (self.elevation + delta_elevation).clamp(-MAX_ELEVATION, MAX_ELEVATION);
    }

    /// Translates the focal point along the camera's right and up axes in world units.
    pub fn pan(&mut self, delta_right: f64, delta_up: f64) {
        let forward = self.offset().map(|c| -c);
        if let Some(forward) = unit(forward)
            && let Some(right) = unit(cross(forward, [0.0, 0.0, 1.0]))
        {
            let up = cross(right, forward);
            for i in 0..3 {
                self.focal[i] += right[i] * delta_right + up[i] * delta_up;
            }
        }
    }

    /// Scales the parallel half-height and camera distance by `factor` (`< 1` zooms in,
    /// `> 1` zooms out), clamped to positive bounds. Non-finite or non-positive factors
    /// are ignored.
    pub fn zoom(&mut self, factor: f64) {
        if factor > 0.0 && factor.is_finite() {
            self.scale = (self.scale * factor).clamp(self.min_scale, self.max_scale);
            self.distance = (self.distance * factor).clamp(self.min_scale, self.max_scale);
        }
    }

    /// The current focal point in world coordinates.
    #[must_use]
    pub fn focal(&self) -> [f64; 3] {
        self.focal
    }

    /// The current parallel half-height in world units.
    #[must_use]
    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// The current distance from the focal point to the camera position.
    #[must_use]
    pub fn distance(&self) -> f64 {
        self.distance
    }

    /// Builds a parallel [`Camera`] from the current state.
    ///
    /// # Errors
    ///
    /// Returns any [`Error`] reported by [`Camera::parallel`].
    pub fn parallel_camera(&self) -> Result<Camera, Error> {
        let offset = self.offset();
        let position = [0, 1, 2].map(|i| self.focal[i] + offset[i]);
        Camera::parallel(self.focal, position, [0.0, 0.0, 1.0], self.scale)
    }

    /// Builds a perspective [`Camera`] with vertical field of view `fov_y_radians` from
    /// the current state.
    ///
    /// # Errors
    ///
    /// Returns any [`Error`] reported by [`Camera::perspective`].
    pub fn perspective_camera(&self, fov_y_radians: f64) -> Result<Camera, Error> {
        let offset = self.offset();
        let position = [0, 1, 2].map(|i| self.focal[i] + offset[i]);
        Camera::perspective(self.focal, position, [0.0, 0.0, 1.0], fov_y_radians)
    }

    fn offset(&self) -> [f64; 3] {
        let cos_e = self.elevation.cos();
        [
            self.distance * cos_e * self.azimuth.cos(),
            self.distance * cos_e * self.azimuth.sin(),
            self.distance * self.elevation.sin(),
        ]
    }
}
