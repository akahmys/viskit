//! What is drawn: actors, a camera and a background.

use viskit_core::{DataArray, PolyData};

use crate::{Camera, Error};

/// Triangles drawn unlit, each in one colour: a `PolyData`'s in one colour, or a slice's
/// (ADR-0025).
#[derive(Debug, Clone, PartialEq)]
pub struct Actor {
    /// The corners of each triangle in turn, in world coordinates.
    corners: Vec<[f64; 3]>,
    /// Each triangle's colour.
    colours: Vec<[u8; 3]>,
}

impl Actor {
    /// An actor drawing `poly`'s triangles in `colour`, red, green and blue.
    ///
    /// # Errors
    ///
    /// [`Error::Vertices`], [`Error::Lines`] or [`Error::Strips`] if `poly` holds any,
    /// [`Error::Polygon`] at the first polygon of other than three points, and
    /// [`Error::PointNotFinite`] at the first point of a triangle with a coordinate that is
    /// not finite.
    pub fn new(poly: &PolyData, colour: [u8; 3]) -> Result<Self, Error> {
        if !poly.verts().is_empty() {
            return Err(Error::Vertices);
        }
        if !poly.lines().is_empty() {
            return Err(Error::Lines);
        }
        if !poly.strips().is_empty() {
            return Err(Error::Strips);
        }
        let points = points(poly.points().data());
        let mut corners = Vec::with_capacity(3 * poly.polys().len());
        for (index, cell) in poly.polys().iter().enumerate() {
            if cell.len() != 3 {
                return Err(Error::Polygon { index, points: cell.len() });
            }
            for &id in cell {
                let found = usize::try_from(id).ok().and_then(|p| Some((p, *points.get(p)?)));
                let Some((point, corner)) = found else {
                    debug_assert!(found.is_some(), "PolyData::new holds every id to a point");
                    continue;
                };
                if !corner.iter().all(|c| c.is_finite()) {
                    return Err(Error::PointNotFinite(point));
                }
                corners.push(corner);
            }
        }
        let colours = vec![colour; corners.len() / 3];
        Ok(Self { corners, colours })
    }

    /// An actor of the triangles of `corners`, three each, in `colours`, one each.
    pub(crate) fn triangles(corners: Vec<[f64; 3]>, colours: Vec<[u8; 3]>) -> Self {
        debug_assert_eq!(corners.len(), 3 * colours.len(), "three corners a colour");
        Self { corners, colours }
    }
}

/// The points as f64, which F32's convert to without loss.
fn points(data: &DataArray) -> Vec<[f64; 3]> {
    match data {
        DataArray::F32(values) => {
            values.as_chunks::<3>().0.iter().map(|p| p.map(f64::from)).collect()
        }
        DataArray::F64(values) => values.as_chunks::<3>().0.to_vec(),
        // Points::new holds points to F32 or F64.
        DataArray::I8(_)
        | DataArray::I16(_)
        | DataArray::I32(_)
        | DataArray::I64(_)
        | DataArray::U8(_)
        | DataArray::U16(_)
        | DataArray::U32(_)
        | DataArray::U64(_) => Vec::new(),
    }
}

/// A camera, a background colour, and the actors drawn in front of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    camera: Camera,
    background: [u8; 3],
    actors: Vec<Actor>,
}

impl Scene {
    /// A scene of no actors, seen by `camera`, on `background`, red, green and blue.
    #[must_use]
    pub fn new(camera: Camera, background: [u8; 3]) -> Self {
        Self { camera, background, actors: Vec::new() }
    }

    /// Adds `actor` to the scene.
    pub fn add(&mut self, actor: Actor) {
        self.actors.push(actor);
    }

    /// The vertices of every triangle of the scene for an image of `aspect`, width over
    /// height: normalised device coordinates rounded to f32, a depth from 0 (nearest) to 1,
    /// and the triangle's colour.
    pub(crate) fn vertices(&self, aspect: f64) -> Vec<Vertex> {
        let projected: Vec<([f64; 3], [u8; 3])> = self
            .actors
            .iter()
            .flat_map(|a| a.corners.as_chunks::<3>().0.iter().zip(&a.colours))
            .flat_map(|(t, &colour)| t.map(|c| (self.camera.project(c, aspect), colour)))
            .collect();
        let near = projected.iter().map(|(p, _)| p[2]).fold(f64::INFINITY, f64::min);
        let far = projected.iter().map(|(p, _)| p[2]).fold(f64::NEG_INFINITY, f64::max);
        let depth = Depth::new(near, far);
        projected
            .into_iter()
            .map(|(p, colour)| Vertex {
                position: [to_f32(p[0]), to_f32(p[1]), to_f32(depth.of(p[2]))],
                colour: [colour[0], colour[1], colour[2], u8::MAX],
            })
            .collect()
    }

    /// The background, as wgpu's colour.
    pub(crate) fn background(&self) -> [u8; 3] {
        self.background
    }
}

/// A triangle corner as the GPU reads it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Vertex {
    pub(crate) position: [f32; 3],
    pub(crate) colour: [u8; 4],
}

/// The depth range of the scene, mapped onto 0 to 1 so that nothing is clipped.
struct Depth {
    near: f64,
    span: f64,
}

impl Depth {
    fn new(near: f64, far: f64) -> Self {
        let span = far - near;
        if span > 0.0 && span.is_finite() { Self { near, span } } else { Self { near, span: 0.0 } }
    }

    fn of(&self, distance: f64) -> f64 {
        if self.span > 0.0 { (distance - self.near) / self.span } else { 0.5 }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "rounding f64 to f32 is the intent: the GPU draws in f32"
)]
fn to_f32(value: f64) -> f32 {
    value as f32
}
