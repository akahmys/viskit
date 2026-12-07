//! The camera, and the projection from world coordinates to the image, in f64.

use crate::Error;

/// Projection parameters of a [`Camera`].
#[derive(Debug, Clone, Copy, PartialEq)]
enum Projection {
    Parallel { scale: f64 },
    Perspective { tan_half_fov: f64, focal_distance: f64 },
}

/// Where a scene is seen from, and how it is projected onto the image.
///
/// Supports parallel projection ([`Camera::parallel`]) and perspective projection
/// ([`Camera::perspective`], ADR-0040): the direction of projection runs from `position`
/// to `focal_point`, `view_up` (made perpendicular to it) points up the image, and the
/// image's right is the direction of projection crossed with the view up. ARCHITECTURE.md
/// §9 has the rest.
#[derive(Debug, Clone, PartialEq)]
pub struct Camera {
    focal_point: [f64; 3],
    position: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    projection: Projection,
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
        let b = basis(focal_point, position, view_up, parallel_scale)?;
        if parallel_scale <= 0.0 {
            return Err(Error::ParallelScale(parallel_scale));
        }
        Ok(Self {
            focal_point,
            position,
            forward: b.forward,
            right: b.right,
            up: b.up,
            projection: Projection::Parallel { scale: parallel_scale },
        })
    }

    /// A camera with a perspective projection whose vertical field of view is
    /// `fov_y_radians` (ADR-0040).
    ///
    /// # Errors
    ///
    /// [`Error::CameraNotFinite`] if any value is not finite, [`Error::ParallelScale`] if
    /// `fov_y_radians` is not strictly between `0` and `π`, [`Error::NoDirection`] if
    /// `position` and `focal_point` give no direction, and [`Error::ViewUp`] if `view_up`
    /// is zero or along that direction.
    pub fn perspective(
        focal_point: [f64; 3],
        position: [f64; 3],
        view_up: [f64; 3],
        fov_y_radians: f64,
    ) -> Result<Self, Error> {
        let b = basis(focal_point, position, view_up, fov_y_radians)?;
        if !(fov_y_radians > 0.0 && fov_y_radians < std::f64::consts::PI) {
            return Err(Error::ParallelScale(fov_y_radians));
        }
        let tan_half_fov = (0.5 * fov_y_radians).tan();
        Ok(Self {
            focal_point,
            position,
            forward: b.forward,
            right: b.right,
            up: b.up,
            projection: Projection::Perspective { tan_half_fov, focal_distance: b.distance },
        })
    }

    /// Whether this camera uses perspective projection, returning `(tan_half_fov, near_clip)`
    /// when it does.
    pub(crate) fn perspective_params(&self) -> Option<(f64, f64)> {
        match self.projection {
            Projection::Parallel { .. } => None,
            Projection::Perspective { tan_half_fov, focal_distance } => {
                Some((tan_half_fov, focal_distance * 1e-6))
            }
        }
    }

    /// `point` in camera space: right, up, and distance in front of `position`.
    pub(crate) fn to_view(&self, point: [f64; 3]) -> [f64; 3] {
        let d = sub(point, self.position);
        [dot(d, self.right), dot(d, self.up), dot(d, self.forward)]
    }

    /// A point in normalised device coordinates, `x` right and `y` up from -1 to 1 across
    /// an image of `aspect` (width over height), and its distance in front of the camera
    /// along the direction of projection.
    pub(crate) fn project(&self, point: [f64; 3], aspect: f64) -> [f64; 3] {
        match self.projection {
            Projection::Parallel { scale } => {
                let d = sub(point, self.focal_point);
                [
                    dot(d, self.right) / (scale * aspect),
                    dot(d, self.up) / scale,
                    dot(sub(point, self.position), self.forward),
                ]
            }
            Projection::Perspective { tan_half_fov, .. } => {
                let v = self.to_view(point);
                let hy = v[2] * tan_half_fov;
                [v[0] / (hy * aspect), v[1] / hy, v[2]]
            }
        }
    }
}

struct Basis {
    forward: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    distance: f64,
}

/// Validates camera inputs and returns the orthonormal basis and focal distance.
fn basis(
    focal_point: [f64; 3],
    position: [f64; 3],
    view_up: [f64; 3],
    param: f64,
) -> Result<Basis, Error> {
    let values = focal_point.iter().chain(&position).chain(&view_up);
    if !values.chain([&param]).all(|v| v.is_finite()) {
        return Err(Error::CameraNotFinite);
    }
    let delta = sub(focal_point, position);
    let distance = dot(delta, delta).sqrt();
    if !(distance > 0.0 && distance.is_finite()) {
        return Err(Error::NoDirection);
    }
    let forward = [delta[0] / distance, delta[1] / distance, delta[2] / distance];
    let right = unit(cross(forward, view_up)).ok_or(Error::ViewUp)?;
    Ok(Basis { forward, right, up: cross(right, forward), distance })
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
        let half_height = match self.projection {
            Projection::Parallel { scale } => scale,
            Projection::Perspective { tan_half_fov, focal_distance } => {
                focal_distance * tan_half_fov
            }
        };
        let width = half_height * aspect;
        Frame {
            focal_point: self.focal_point,
            forward: self.forward,
            right: self.right.map(|c| c * width),
            up: self.up.map(|c| c * half_height),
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
