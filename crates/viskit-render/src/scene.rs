//! What is drawn: actors, a camera and a background.

use viskit_core::{Array, Attribute, DataArray, PolyData};

use crate::camera::{cross, dot, sub, unit};
use crate::slice::value as scalar_value;
use crate::surface::Surface;
use crate::{Camera, ColourMap, Error};

/// The weight of the light that does not depend on the triangle's angle, matching
/// [`Actor::isosurface`].
const AMBIENT: f64 = 0.2;

/// What is drawn: triangles unlit, each in one colour, a `PolyData`'s in one colour or a
/// slice's (ADR-0025); or an isosurface of a sparse volume, lit (ADR-0026).
#[derive(Debug, Clone, PartialEq)]
pub struct Actor {
    kind: Kind,
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Triangles {
        /// The corners of each triangle in turn, in world coordinates.
        corners: Vec<[f64; 3]>,
        /// Each corner's RGB colour, one per entry in `corners`.
        colours: Vec<[u8; 3]>,
        /// Whether triangles are shaded by a headlight at the camera.
        lit: bool,
    },
    Surface(Box<Surface>),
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
        let (corners, _) = extract_triangles(poly)?;
        let colours = vec![colour; corners.len()];
        Ok(Self::triangles(corners, colours))
    }

    /// An actor drawing `poly`'s triangles coloured through `colour_map` by active point
    /// scalars, or if absent, by active cell scalars (ADR-0040).
    ///
    /// Unlit by default; call [`Actor::lit`] to enable camera-headlight shading.
    ///
    /// # Errors
    ///
    /// [`Error::Vertices`], [`Error::Lines`] or [`Error::Strips`] if `poly` holds any,
    /// [`Error::Polygon`] at the first polygon of other than three points,
    /// [`Error::PointNotFinite`] at the first point of a triangle with a coordinate that is
    /// not finite, [`Error::NoScalars`] if `poly` has neither active point nor cell scalars,
    /// and [`Error::ScalarComponents`] if the active scalars do not have one component.
    pub fn scalars(poly: &PolyData, colour_map: &ColourMap) -> Result<Self, Error> {
        let field = poly_scalars(poly)?;
        let (corners, point_ids) = extract_triangles(poly)?;
        let colours = match field {
            PolyScalars::Point(values) => point_ids
                .into_iter()
                .map(|id| colour_map.colour(scalar_value(values, id)))
                .collect(),
            PolyScalars::Cell(values) => {
                let mut out = Vec::with_capacity(corners.len());
                for cell in 0..corners.len() / 3 {
                    let colour = colour_map.colour(scalar_value(values, cell));
                    out.extend([colour; 3]);
                }
                out
            }
        };
        Ok(Self::triangles(corners, colours))
    }

    /// Enables or disables camera-headlight shading on a triangle actor (ADR-0040).
    ///
    /// When `lit` is `true`, each triangle's colour is scaled by `0.2 + 0.8 * |n · d|`,
    /// where `n` is the unit triangle normal and `d` is the camera's direction of
    /// projection (or by `0.2` for a degenerate triangle), matching [`Actor::isosurface`].
    /// Has no effect on an isosurface actor, which is always lit.
    #[must_use]
    pub fn lit(mut self, lit: bool) -> Self {
        match &mut self.kind {
            Kind::Triangles { lit: flag, .. } => *flag = lit,
            Kind::Surface(_) => {}
        }
        self
    }

    /// An actor of the triangles of `corners`, three a triangle, with `colours` one per
    /// corner, unlit by default.
    pub(crate) fn triangles(corners: Vec<[f64; 3]>, colours: Vec<[u8; 3]>) -> Self {
        debug_assert_eq!(corners.len(), colours.len(), "one colour per corner");
        Self { kind: Kind::Triangles { corners, colours, lit: false } }
    }

    /// An actor drawing `surface`.
    pub(crate) fn surface(surface: Surface) -> Self {
        Self { kind: Kind::Surface(Box::new(surface)) }
    }
}

/// Active single-component scalars on a `PolyData`'s points or cells.
enum PolyScalars<'a> {
    Point(&'a DataArray),
    Cell(&'a DataArray),
}

fn poly_scalars(poly: &PolyData) -> Result<PolyScalars<'_>, Error> {
    if let Some(array) = poly.point_data().active(Attribute::Scalars) {
        return check_scalars(array).map(PolyScalars::Point);
    }
    if let Some(array) = poly.cell_data().active(Attribute::Scalars) {
        return check_scalars(array).map(PolyScalars::Cell);
    }
    Err(Error::NoScalars)
}

fn check_scalars(array: &Array) -> Result<&DataArray, Error> {
    if array.components() == 1 {
        Ok(array.data())
    } else {
        Err(Error::ScalarComponents(array.components()))
    }
}

/// Validates that `poly` holds only finite triangles and returns their corners and point IDs.
fn extract_triangles(poly: &PolyData) -> Result<(Vec<[f64; 3]>, Vec<usize>), Error> {
    if !poly.verts().is_empty() {
        return Err(Error::Vertices);
    }
    if !poly.lines().is_empty() {
        return Err(Error::Lines);
    }
    if !poly.strips().is_empty() {
        return Err(Error::Strips);
    }
    let data = poly.points().data();
    let mut corners = Vec::with_capacity(3 * poly.polys().len());
    let mut ids = Vec::with_capacity(3 * poly.polys().len());
    for (index, cell) in poly.polys().iter().enumerate() {
        if cell.len() != 3 {
            return Err(Error::Polygon { index, points: cell.len() });
        }
        for &id in cell {
            let found = usize::try_from(id).ok().and_then(|p| Some((p, point_at(data, p)?)));
            let Some((point, corner)) = found else {
                debug_assert!(found.is_some(), "PolyData::new holds every id to a point");
                continue;
            };
            if !corner.iter().all(|c| c.is_finite()) {
                return Err(Error::PointNotFinite(point));
            }
            corners.push(corner);
            ids.push(point);
        }
    }
    Ok((corners, ids))
}

/// The `index`-th point as f64, which F32 converts to without loss.
fn point_at(data: &DataArray, index: usize) -> Option<[f64; 3]> {
    match data {
        DataArray::F32(values) => values.as_chunks::<3>().0.get(index).map(|p| p.map(f64::from)),
        DataArray::F64(values) => values.as_chunks::<3>().0.get(index).copied(),
        // Points::new holds points to F32 or F64.
        DataArray::I8(_)
        | DataArray::I16(_)
        | DataArray::I32(_)
        | DataArray::I64(_)
        | DataArray::U8(_)
        | DataArray::U16(_)
        | DataArray::U32(_)
        | DataArray::U64(_) => None,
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

    /// What the scene draws on an image of `width` by `height` pixels: the vertices of
    /// every triangle, normalised device coordinates rounded to f32, a depth from 0
    /// (nearest) to 1, and the triangle's colour; and each surface with the values its
    /// march is given. The depths span the triangles' corners and the surfaces' boxes.
    pub(crate) fn prepare(&self, width: u32, height: u32) -> (Vec<Vertex>, Vec<Marched<'_>>) {
        let aspect = f64::from(width) / f64::from(height);
        let mut projected = Vec::new();
        let mut surfaces = Vec::new();
        let forward = self.camera.forward();
        for actor in &self.actors {
            match &actor.kind {
                Kind::Triangles { corners, colours, lit } => {
                    projected.reserve(corners.len());
                    for (t, cs) in corners.as_chunks::<3>().0.iter().zip(colours.as_chunks::<3>().0)
                    {
                        let shade = if *lit { triangle_shade(*t, forward) } else { 1.0 };
                        project_triangle(&self.camera, *t, *cs, shade, aspect, &mut projected);
                    }
                }
                Kind::Surface(surface) => surfaces.push(surface.as_ref()),
            }
        }
        let boxes = surfaces.iter().flat_map(|s| s.corners()).map(|c| self.camera.depth(c));
        let (near, far) = projected
            .iter()
            .map(|(p, _)| p[2])
            .chain(boxes)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), d| (lo.min(d), hi.max(d)));
        let depth = Depth::new(near, far);
        let vertices = projected
            .into_iter()
            .map(|(p, colour)| Vertex {
                position: [to_f32(p[0]), to_f32(p[1]), to_f32(depth.of(p[2]))],
                colour: [to_u8(colour[0]), to_u8(colour[1]), to_u8(colour[2]), u8::MAX],
            })
            .collect();
        let frame = self.camera.frame(aspect);
        // A distance t along a ray from the plane through the focal point is at depth
        // (t + offset) · scale; a surface's box has depth, so the span is not zero.
        let focal = self.camera.depth(frame.focal_point);
        let (offset, scale) = (focal - depth.near, 1.0 / depth.span);
        let marched = surfaces
            .into_iter()
            .map(|surface| Marched {
                surface,
                params: surface.params(&frame, [offset, scale], [width, height]),
            })
            .collect();
        (vertices, marched)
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

/// A surface to draw, and the bytes of its march's parameters.
#[derive(Debug)]
pub(crate) struct Marched<'a> {
    pub(crate) surface: &'a Surface,
    pub(crate) params: Vec<u8>,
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

/// Projects one triangle into NDC and clips it to the view frustum.
fn project_triangle(
    camera: &Camera,
    t: [[f64; 3]; 3],
    cs: [[u8; 3]; 3],
    shade: f64,
    aspect: f64,
    out: &mut Vec<Projected>,
) {
    let colours = cs.map(|c| c.map(|ch| f64::from(ch) * shade));
    if let Some((tan_half_fov, near_clip)) = camera.perspective_params() {
        let view: [Projected; 3] = std::array::from_fn(|i| (camera.to_view(t[i]), colours[i]));
        let clipped = clip_plane(&view, 2, near_clip, true);
        if clipped.len() < 3 {
            return;
        }
        let ndc: Vec<Projected> = clipped
            .into_iter()
            .map(|(v, col)| {
                let hy = v[2] * tan_half_fov;
                ([v[0] / (hy * aspect), v[1] / hy, v[2]], col)
            })
            .collect();
        for pair in ndc[1..].windows(2) {
            out.extend(clip_triangle([ndc[0], pair[0], pair[1]]));
        }
    } else if let Some(scale) = camera.parallel_scale() {
        let tri =
            std::array::from_fn(|i| (camera.project_parallel(t[i], aspect, scale), colours[i]));
        out.extend(clip_triangle(tri));
    }
}

/// Headlight shading factor for a triangle: `0.2 + 0.8 * |n · forward|`, or `0.2` if
/// degenerate.
fn triangle_shade(t: [[f64; 3]; 3], forward: [f64; 3]) -> f64 {
    let normal = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    unit(normal).map_or(AMBIENT, |n| AMBIENT + (1.0 - AMBIENT) * dot(n, forward).abs())
}

/// A projected vertex in NDC (`pos`) paired with its RGB channels in `0.0..=255.0`.
type Projected = ([f64; 3], [f64; 3]);

/// Clips a projected triangle in f64 against the normalised device square `[-1, 1]²` so
/// that corners beyond `f32`'s range stay finite when rounded for the GPU.
fn clip_triangle(tri: [Projected; 3]) -> Vec<Projected> {
    let mut poly = tri.to_vec();
    for (axis, bound, keep_ge) in
        [(0, -1.0, true), (0, 1.0, false), (1, -1.0, true), (1, 1.0, false)]
    {
        poly = clip_plane(&poly, axis, bound, keep_ge);
        if poly.len() < 3 {
            return Vec::new();
        }
    }
    let mut out = Vec::with_capacity((poly.len() - 2) * 3);
    for pair in poly[1..].windows(2) {
        out.push(poly[0]);
        out.push(pair[0]);
        out.push(pair[1]);
    }
    out
}

/// One Sutherland-Hodgman pass against `p[axis] >= bound` (`keep_ge`) or `<= bound`.
fn clip_plane(poly: &[Projected], axis: usize, bound: f64, keep_ge: bool) -> Vec<Projected> {
    let inside = |v: Projected| if keep_ge { v.0[axis] >= bound } else { v.0[axis] <= bound };
    let mut out = Vec::with_capacity(poly.len() + 1);
    for (&a, &b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
        match (inside(a), inside(b)) {
            (true, true) => out.push(b),
            (true, false) => out.push(intersect(a, b, axis, bound)),
            (false, true) => {
                out.push(intersect(a, b, axis, bound));
                out.push(b);
            }
            (false, false) => {}
        }
    }
    out
}

/// Where the segment from `a` to `b` crosses `pos[axis] = bound`.
fn intersect(a: Projected, b: Projected, axis: usize, bound: f64) -> Projected {
    let t = (bound - a.0[axis]) / (b.0[axis] - a.0[axis]);
    let mut pos = [
        a.0[0] + t * (b.0[0] - a.0[0]),
        a.0[1] + t * (b.0[1] - a.0[1]),
        a.0[2] + t * (b.0[2] - a.0[2]),
    ];
    pos[axis] = bound;
    let col = [
        a.1[0] + t * (b.1[0] - a.1[0]),
        a.1[1] + t * (b.1[1] - a.1[1]),
        a.1[2] + t * (b.1[2] - a.1[2]),
    ];
    (pos, col)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "an interpolated RGB channel in 0..=255, rounded, fits in u8"
)]
fn to_u8(value: f64) -> u8 {
    value.round() as u8
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "rounding f64 to f32 is the intent: the GPU draws in f32"
)]
pub(crate) fn to_f32(value: f64) -> f32 {
    value as f32
}
