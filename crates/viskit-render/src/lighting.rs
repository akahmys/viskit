//! Scene lights, per-actor materials and CPU raycast picking (ADR-0047).

use crate::camera::{cross, dot, sub, unit};
use crate::{Camera, Error};

/// A directional light in a [`crate::Scene`] (ADR-0047).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Light {
    direction: [f64; 3],
    colour: [f64; 3],
    intensity: f64,
}

impl Light {
    /// Creates a directional light pointing from the scene toward `direction` (normalized),
    /// with RGB `colour` in `0.0..=1.0` and non-negative `intensity`.
    ///
    /// # Errors
    ///
    /// [`Error::CameraNotFinite`] if any component is non-finite, [`Error::NoDirection`] if
    /// `direction` is zero, and [`Error::ParallelScale`] if `intensity < 0.0` or colour is
    /// outside `0.0..=1.0`.
    pub fn directional(
        direction: [f64; 3],
        colour: [f64; 3],
        intensity: f64,
    ) -> Result<Self, Error> {
        if !direction.iter().all(|c| c.is_finite())
            || !colour.iter().all(|c| c.is_finite())
            || !intensity.is_finite()
        {
            return Err(Error::CameraNotFinite);
        }
        let Some(dir) = unit(direction) else {
            return Err(Error::NoDirection);
        };
        if intensity < 0.0 || !colour.iter().all(|c| (0.0..=1.0).contains(c)) {
            return Err(Error::ParallelScale(intensity));
        }
        Ok(Self { direction: dir, colour, intensity })
    }
}

/// Blinn-Phong material parameters for an [`crate::Actor`] (ADR-0047).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material {
    ambient: f64,
    diffuse: f64,
    specular: f64,
    shininess: f64,
}

impl Default for Material {
    fn default() -> Self {
        Self { ambient: 0.2, diffuse: 0.8, specular: 0.0, shininess: 32.0 }
    }
}

impl Material {
    /// Creates a Blinn-Phong material with non-negative weights and positive `shininess`.
    ///
    /// # Errors
    ///
    /// [`Error::ParallelScale`] if any parameter is non-finite, a weight is negative, or
    /// `shininess <= 0.0`.
    pub fn new(ambient: f64, diffuse: f64, specular: f64, shininess: f64) -> Result<Self, Error> {
        if !ambient.is_finite()
            || !diffuse.is_finite()
            || !specular.is_finite()
            || !shininess.is_finite()
            || ambient < 0.0
            || diffuse < 0.0
            || specular < 0.0
            || shininess <= 0.0
        {
            return Err(Error::ParallelScale(shininess));
        }
        Ok(Self { ambient, diffuse, specular, shininess })
    }
}

/// Result of CPU raycast picking via [`crate::Scene::pick`] (ADR-0047).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PickResult {
    /// Index of the hit actor in the scene.
    pub actor_index: usize,
    /// Index of the hit triangle within the actor.
    pub triangle_index: usize,
    /// World-space intersection point.
    pub world_position: [f64; 3],
    /// Distance along the camera ray from the ray origin.
    pub depth: f64,
}

/// Evaluates Blinn-Phong shaded RGB in `0.0..=255.0` for a corner under `lights`.
pub(crate) fn shade_blinn_phong(
    base_rgb: [u8; 3],
    normal: [f64; 3],
    view_dir: [f64; 3],
    material: Material,
    lights: &[Light],
) -> [f64; 3] {
    let base = base_rgb.map(f64::from);
    let mut rgb =
        [base[0] * material.ambient, base[1] * material.ambient, base[2] * material.ambient];
    let Some(n) = unit(normal) else {
        return rgb.map(|c| c.clamp(0.0, 255.0));
    };
    for light in lights {
        let ndl = dot(n, light.direction).abs();
        let diff = material.diffuse * ndl * light.intensity;
        let half_vec = [
            light.direction[0] + view_dir[0],
            light.direction[1] + view_dir[1],
            light.direction[2] + view_dir[2],
        ];
        let spec = if let Some(h) = unit(half_vec) {
            material.specular * dot(n, h).abs().powf(material.shininess) * light.intensity
        } else {
            0.0
        };
        for c in 0..3 {
            rgb[c] += (base[c] * diff + 255.0 * spec) * light.colour[c];
        }
    }
    rgb.map(|c| c.clamp(0.0, 255.0))
}

/// Computes the world-space ray `(origin, unit_direction)` for pixel `(px, py)` on a
/// `width x height` image.
pub(crate) fn pixel_ray(
    camera: &Camera,
    width: u32,
    height: u32,
    px: f64,
    py: f64,
) -> Option<([f64; 3], [f64; 3])> {
    if width == 0 || height == 0 {
        return None;
    }
    let w = f64::from(width);
    let h = f64::from(height);
    let aspect = w / h;
    let ndc_x = ((px + 0.5) / w) * 2.0 - 1.0;
    let ndc_y = 1.0 - ((py + 0.5) / h) * 2.0;
    let right = camera.right();
    let up = camera.up();
    let fwd = camera.forward();
    if let Some((tan_half_fov, _)) = camera.perspective_params() {
        let dir = [
            fwd[0] + right[0] * (ndc_x * aspect * tan_half_fov) + up[0] * (ndc_y * tan_half_fov),
            fwd[1] + right[1] * (ndc_x * aspect * tan_half_fov) + up[1] * (ndc_y * tan_half_fov),
            fwd[2] + right[2] * (ndc_x * aspect * tan_half_fov) + up[2] * (ndc_y * tan_half_fov),
        ];
        Some((camera.position(), unit(dir)?))
    } else {
        let scale = camera.parallel_scale()?;
        let pos = camera.position();
        let origin = [
            pos[0] + right[0] * (ndc_x * scale * aspect) + up[0] * (ndc_y * scale),
            pos[1] + right[1] * (ndc_x * scale * aspect) + up[1] * (ndc_y * scale),
            pos[2] + right[2] * (ndc_x * scale * aspect) + up[2] * (ndc_y * scale),
        ];
        Some((origin, fwd))
    }
}

/// Exact `f64` Möller–Trumbore ray-triangle intersection, returning distance `t` along `dir`.
pub(crate) fn ray_triangle(origin: [f64; 3], dir: [f64; 3], tri: [[f64; 3]; 3]) -> Option<f64> {
    let e1 = sub(tri[1], tri[0]);
    let e2 = sub(tri[2], tri[0]);
    let pvec = cross(dir, e2);
    let det = dot(e1, pvec);
    if det.abs() <= 1e-15 {
        return None;
    }
    let inv_det = 1.0 / det;
    let tvec = sub(origin, tri[0]);
    let u = dot(tvec, pvec) * inv_det;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let qvec = cross(tvec, e1);
    let v = dot(dir, qvec) * inv_det;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    Some(dot(e2, qvec) * inv_det)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Holds `pixel_ray` to `Scene::pick`'s contract that a zero-width or zero-height viewport
    /// yields no ray rather than a non-finite ray.
    #[test]
    fn pixel_ray_returns_none_when_either_dimension_is_zero() {
        let cam = Camera::parallel([0.0, 0.0, 0.0], [0.0, 0.0, 10.0], [0.0, 1.0, 0.0], 2.0)
            .expect("camera");
        assert!(pixel_ray(&cam, 0, 10, 0.0, 0.0).is_none());
        assert!(pixel_ray(&cam, 10, 0, 0.0, 0.0).is_none());
    }
}
