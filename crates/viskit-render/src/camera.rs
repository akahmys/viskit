//! The camera, and the projection from world coordinates to the image, in f64.

use crate::Error;

/// Where a scene is seen from, and how it is projected onto the image.
///
/// A parallel projection, as VTK's camera names one: the direction of projection runs
/// from `position` to `focal_point`, `view_up` (made perpendicular to it) points up the
/// image, and `parallel_scale` is half the image's height in world units. The image's
/// right is the direction of projection crossed with the view up. ARCHITECTURE.md §9 has
/// the rest.
#[derive(Debug, Clone, PartialEq)]
pub struct Camera {
    focal_point: [f64; 3],
    position: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    parallel_scale: f64,
}

impl Camera {
    /// A camera with a parallel projection.
    ///
    /// # Errors
    ///
    /// [`Error::CameraNotFinite`] if any value is not finite, [`Error::ParallelScale`] if
    /// `parallel_scale` is not greater than zero, [`Error::NoDirection`] if `position` and
    /// `focal_point` give no direction, and [`Error::ViewUp`] if `view_up` is zero or along
    /// that direction.
    pub fn parallel(
        focal_point: [f64; 3],
        position: [f64; 3],
        view_up: [f64; 3],
        parallel_scale: f64,
    ) -> Result<Self, Error> {
        let values = focal_point.iter().chain(&position).chain(&view_up);
        if !values.chain([&parallel_scale]).all(|v| v.is_finite()) {
            return Err(Error::CameraNotFinite);
        }
        if parallel_scale <= 0.0 {
            return Err(Error::ParallelScale(parallel_scale));
        }
        let forward = unit(sub(focal_point, position)).ok_or(Error::NoDirection)?;
        let right = unit(cross(forward, view_up)).ok_or(Error::ViewUp)?;
        Ok(Self {
            focal_point,
            position,
            forward,
            right,
            up: cross(right, forward),
            parallel_scale,
        })
    }

    /// A point in normalised device coordinates, `x` right and `y` up from -1 to 1 across
    /// an image of `aspect` (width over height), and its distance in front of the camera
    /// along the direction of projection.
    pub(crate) fn project(&self, point: [f64; 3], aspect: f64) -> [f64; 3] {
        let d = sub(point, self.focal_point);
        [
            dot(d, self.right) / (self.parallel_scale * aspect),
            dot(d, self.up) / self.parallel_scale,
            dot(sub(point, self.position), self.forward),
        ]
    }
}

/// The camera's frame for an image of `aspect`: the focal point, the direction of
/// projection, and the image's half width along its right and half height up it, in world
/// units.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Frame {
    pub(crate) focal_point: [f64; 3],
    pub(crate) forward: [f64; 3],
    pub(crate) right: [f64; 3],
    pub(crate) up: [f64; 3],
}

impl Camera {
    pub(crate) fn frame(&self, aspect: f64) -> Frame {
        let width = self.parallel_scale * aspect;
        Frame {
            focal_point: self.focal_point,
            forward: self.forward,
            right: self.right.map(|c| c * width),
            up: self.up.map(|c| c * self.parallel_scale),
        }
    }

    pub(crate) fn forward(&self) -> [f64; 3] {
        self.forward
    }
}

pub(crate) fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// `v` scaled to length 1, or `None` if it has no direction a finite length gives.
pub(crate) fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let length = dot(v, v).sqrt();
    (length > 0.0 && length.is_finite()).then(|| [v[0] / length, v[1] / length, v[2] / length])
}
