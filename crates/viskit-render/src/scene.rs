//! What is drawn: actors, a camera and a background.

use viskit_core::{Array, Attribute, DataArray, PolyData};

use crate::camera::{cross, dot, sub, unit};
use crate::primitives::{
    check_size, extract_lines, extract_points, project_line_segment, project_point_marker,
};
use crate::slice::value as scalar_value;
use crate::surface::Surface;
use crate::{Camera, ColourMap, Error};

/// The weight of the light that does not depend on the triangle's angle, matching
/// [`Actor::isosurface`].
const AMBIENT: f64 = 0.2;

/// What is drawn: triangles, lines, points, a slice (ADR-0025), or an isosurface of a
/// sparse volume (ADR-0026).
#[derive(Debug, Clone, PartialEq)]
pub struct Actor {
    kind: Kind,
    opacity: f64,
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Triangles {
        /// The corners of each triangle in turn, in world coordinates.
        corners: Vec<[f64; 3]>,
        /// Each corner's RGB colour, one per entry in `corners`.
        colours: Vec<[u8; 3]>,
        /// Optional per-corner vertex normals from active point `Normals` (ADR-0045).
        normals: Option<Vec<[f64; 3]>>,
        /// Whether triangles are shaded by a headlight at the camera.
        lit: bool,
    },
    Lines {
        /// Segment endpoints in pairs, in world coordinates.
        endpoints: Vec<[f64; 3]>,
        /// Each endpoint's RGB colour, one per entry in `endpoints`.
        colours: Vec<[u8; 3]>,
        /// Line width in pixels.
        width_px: f64,
    },
    Points {
        /// Marker positions in world coordinates.
        positions: Vec<[f64; 3]>,
        /// Each marker's RGB colour, one per entry in `positions`.
        colours: Vec<[u8; 3]>,
        /// Marker side length in pixels.
        size_px: f64,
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
        let (corners, point_ids) = extract_triangles(poly)?;
        let normals = extract_point_normals(poly, &point_ids);
        let colours = vec![colour; corners.len()];
        Ok(Self::triangles_with_normals(corners, colours, normals))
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
        let normals = extract_point_normals(poly, &point_ids);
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
        Ok(Self::triangles_with_normals(corners, colours, normals))
    }

    /// An actor drawing `poly`'s line segments in `colour` with screen-space width
    /// `width_px` pixels (ADR-0044).
    ///
    /// # Errors
    ///
    /// [`Error::ParallelScale`] if `width_px` is not finite and greater than zero, and
    /// [`Error::PointNotFinite`] if a line endpoint has a non-finite coordinate.
    pub fn lines(poly: &PolyData, colour: [u8; 3], width_px: f64) -> Result<Self, Error> {
        let width_px = check_size(width_px)?;
        let (endpoints, _, _) = extract_lines(poly)?;
        let colours = vec![colour; endpoints.len()];
        Ok(Self { kind: Kind::Lines { endpoints, colours, width_px }, opacity: 1.0 })
    }

    /// An actor drawing `poly`'s line segments coloured through `colour_map` by active point
    /// scalars, or if absent, by active cell scalars, with width `width_px` pixels (ADR-0044).
    ///
    /// # Errors
    ///
    /// [`Error::ParallelScale`], [`Error::PointNotFinite`], [`Error::NoScalars`] and
    /// [`Error::ScalarComponents`].
    pub fn lines_scalars(
        poly: &PolyData,
        colour_map: &ColourMap,
        width_px: f64,
    ) -> Result<Self, Error> {
        let width_px = check_size(width_px)?;
        let field = poly_scalars(poly)?;
        let (endpoints, point_ids, cell_ids) = extract_lines(poly)?;
        let colours = match field {
            PolyScalars::Point(values) => point_ids
                .into_iter()
                .map(|id| colour_map.colour(scalar_value(values, id)))
                .collect(),
            PolyScalars::Cell(values) => {
                let mut out = Vec::with_capacity(endpoints.len());
                for cid in cell_ids {
                    let colour = colour_map.colour(scalar_value(values, cid));
                    out.extend([colour; 2]);
                }
                out
            }
        };
        Ok(Self { kind: Kind::Lines { endpoints, colours, width_px }, opacity: 1.0 })
    }

    /// An actor drawing `poly`'s vertex cells as screen-space squares of side `size_px`
    /// pixels in `colour` (ADR-0044).
    ///
    /// # Errors
    ///
    /// [`Error::ParallelScale`] if `size_px` is not finite and greater than zero, and
    /// [`Error::PointNotFinite`] if a vertex has a non-finite coordinate.
    pub fn points(poly: &PolyData, colour: [u8; 3], size_px: f64) -> Result<Self, Error> {
        let size_px = check_size(size_px)?;
        let (positions, _, _) = extract_points(poly)?;
        let colours = vec![colour; positions.len()];
        Ok(Self { kind: Kind::Points { positions, colours, size_px }, opacity: 1.0 })
    }

    /// An actor drawing `poly`'s vertex cells as screen-space squares of side `size_px`
    /// pixels coloured through `colour_map` by active point or cell scalars (ADR-0044).
    ///
    /// # Errors
    ///
    /// [`Error::ParallelScale`], [`Error::PointNotFinite`], [`Error::NoScalars`] and
    /// [`Error::ScalarComponents`].
    pub fn points_scalars(
        poly: &PolyData,
        colour_map: &ColourMap,
        size_px: f64,
    ) -> Result<Self, Error> {
        let size_px = check_size(size_px)?;
        let field = poly_scalars(poly)?;
        let (positions, point_ids, cell_ids) = extract_points(poly)?;
        let colours = match field {
            PolyScalars::Point(values) => point_ids
                .into_iter()
                .map(|id| colour_map.colour(scalar_value(values, id)))
                .collect(),
            PolyScalars::Cell(values) => cell_ids
                .into_iter()
                .map(|cid| colour_map.colour(scalar_value(values, cid)))
                .collect(),
        };
        Ok(Self { kind: Kind::Points { positions, colours, size_px }, opacity: 1.0 })
    }

    /// Sets the actor's opacity in `0.0..=1.0` (default `1.0`, opaque; ADR-0044).
    ///
    /// Actors with opacity below `1.0` are drawn after opaque geometry and isosurfaces,
    /// sorted back-to-front with standard alpha blending. Has no effect on an isosurface
    /// actor.
    ///
    /// # Errors
    ///
    /// [`Error::ParallelScale`] if `opacity` is not finite or outside `0.0..=1.0`.
    pub fn opacity(mut self, opacity: f64) -> Result<Self, Error> {
        if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            return Err(Error::ParallelScale(opacity));
        }
        self.opacity = opacity;
        Ok(self)
    }

    /// Enables or disables camera-headlight shading on a triangle actor (ADR-0040).
    ///
    /// When `lit` is `true`, each triangle's colour is scaled by `0.2 + 0.8 * |n · d|`,
    /// where `n` is the unit triangle normal and `d` is the camera's direction of
    /// projection (or by `0.2` for a degenerate triangle), matching [`Actor::isosurface`].
    /// Has no effect on line, point or isosurface actors.
    #[must_use]
    pub fn lit(mut self, lit: bool) -> Self {
        match &mut self.kind {
            Kind::Triangles { lit: flag, .. } => *flag = lit,
            Kind::Lines { .. } | Kind::Points { .. } | Kind::Surface(_) => {}
        }
        self
    }

    /// An actor of the triangles of `corners`, three a triangle, with `colours` one per
    /// corner, unlit by default.
    pub(crate) fn triangles(corners: Vec<[f64; 3]>, colours: Vec<[u8; 3]>) -> Self {
        Self::triangles_with_normals(corners, colours, None)
    }

    fn triangles_with_normals(
        corners: Vec<[f64; 3]>,
        colours: Vec<[u8; 3]>,
        normals: Option<Vec<[f64; 3]>>,
    ) -> Self {
        debug_assert_eq!(corners.len(), colours.len(), "one colour per corner");
        Self { kind: Kind::Triangles { corners, colours, normals, lit: false }, opacity: 1.0 }
    }

    /// An actor drawing `surface`.
    pub(crate) fn surface(surface: Surface) -> Self {
        Self { kind: Kind::Surface(Box::new(surface)), opacity: 1.0 }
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

/// Extracts per-corner normals when `poly` has an active 3-component `F32`/`F64` point
/// `Normals` array (ADR-0045).
fn extract_point_normals(poly: &PolyData, point_ids: &[usize]) -> Option<Vec<[f64; 3]>> {
    let array = poly.point_data().active(Attribute::Normals)?;
    if array.components() != 3 {
        return None;
    }
    let data = array.data();
    if !matches!(data, DataArray::F32(_) | DataArray::F64(_)) {
        return None;
    }
    Some(point_ids.iter().map(|&id| point_at(data, id).unwrap_or([0.0; 3])).collect())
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
pub(crate) fn point_at(data: &DataArray, index: usize) -> Option<[f64; 3]> {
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

    /// What the scene draws on an image of `width` by `height` pixels: opaque vertices,
    /// back-to-front sorted translucent vertices, and each marched isosurface.
    pub(crate) fn prepare(&self, width: u32, height: u32) -> Prepared<'_> {
        let dims = [f64::from(width), f64::from(height)];
        let aspect = dims[0] / dims[1];
        let mut opaque_proj: Vec<(Projected, u8)> = Vec::new();
        let mut trans_proj: Vec<(Projected, u8)> = Vec::new();
        let mut surfaces = Vec::new();
        let forward = self.camera.forward();
        for actor in &self.actors {
            let alpha = to_u8(actor.opacity * 255.0);
            if matches!(actor.kind, Kind::Surface(_)) {
                if let Kind::Surface(surface) = &actor.kind {
                    surfaces.push(surface.as_ref());
                }
                continue;
            }
            if alpha == 0 {
                continue;
            }
            let mut local = Vec::new();
            project_actor_geometry(&self.camera, &actor.kind, forward, dims, &mut local);
            let target = if alpha == u8::MAX { &mut opaque_proj } else { &mut trans_proj };
            target.extend(local.into_iter().map(|v| (v, alpha)));
        }
        let boxes = surfaces.iter().flat_map(|s| s.corners()).map(|c| self.camera.depth(c));
        let (near, far) = opaque_proj
            .iter()
            .chain(&trans_proj)
            .map(|((p, _), _)| p[2])
            .chain(boxes)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), d| (lo.min(d), hi.max(d)));
        let depth = Depth::new(near, far);
        let opaque = to_vertices(opaque_proj, &depth);
        let translucent = sort_and_to_vertices(trans_proj, &depth);
        let frame = self.camera.frame(aspect);
        let focal = self.camera.depth(frame.focal_point);
        let (offset, scale) = (focal - depth.near, 1.0 / depth.span);
        let marched = surfaces
            .into_iter()
            .map(|surface| Marched {
                surface,
                params: surface.params(&frame, [offset, scale], [width, height]),
            })
            .collect();
        Prepared { opaque, translucent, surfaces: marched }
    }

    /// The background, as wgpu's colour.
    pub(crate) fn background(&self) -> [u8; 3] {
        self.background
    }
}

/// Output of [`Scene::prepare`] ready for GPU upload.
pub(crate) struct Prepared<'a> {
    pub(crate) opaque: Vec<Vertex>,
    pub(crate) translucent: Vec<Vertex>,
    pub(crate) surfaces: Vec<Marched<'a>>,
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
    shades: [f64; 3],
    aspect: f64,
    out: &mut Vec<Projected>,
) {
    let colours: [[f64; 3]; 3] = std::array::from_fn(|i| cs[i].map(|ch| f64::from(ch) * shades[i]));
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
pub(crate) type Projected = ([f64; 3], [f64; 3]);

fn corner_shade(normal: [f64; 3], t: [[f64; 3]; 3], forward: [f64; 3]) -> f64 {
    if normal.iter().all(|c| c.is_finite())
        && let Some(n) = unit(normal)
    {
        AMBIENT + (1.0 - AMBIENT) * dot(n, forward).abs()
    } else {
        triangle_shade(t, forward)
    }
}

fn project_actor_geometry(
    camera: &Camera,
    kind: &Kind,
    forward: [f64; 3],
    dims: [f64; 2],
    out: &mut Vec<Projected>,
) {
    let aspect = dims[0] / dims[1];
    match kind {
        Kind::Triangles { corners, colours, normals, lit } => {
            out.reserve(corners.len());
            let tri_iter = corners.as_chunks::<3>().0.iter().zip(colours.as_chunks::<3>().0);
            if let Some(norms) = normals
                && *lit
            {
                for ((t, cs), ns) in tri_iter.zip(norms.as_chunks::<3>().0) {
                    let shades = [
                        corner_shade(ns[0], *t, forward),
                        corner_shade(ns[1], *t, forward),
                        corner_shade(ns[2], *t, forward),
                    ];
                    project_triangle(camera, *t, *cs, shades, aspect, out);
                }
            } else {
                for (t, cs) in tri_iter {
                    let shade = if *lit { triangle_shade(*t, forward) } else { 1.0 };
                    project_triangle(camera, *t, *cs, [shade; 3], aspect, out);
                }
            }
        }
        Kind::Lines { endpoints, colours, width_px } => {
            for (seg, cs) in endpoints.as_chunks::<2>().0.iter().zip(colours.as_chunks::<2>().0) {
                project_line_segment(camera, *seg, *cs, *width_px, dims, out);
            }
        }
        Kind::Points { positions, colours, size_px } => {
            for (&pos, &col) in positions.iter().zip(colours) {
                project_point_marker(camera, pos, col, *size_px, dims, out);
            }
        }
        Kind::Surface(_) => {}
    }
}

fn to_vertices(projected: Vec<(Projected, u8)>, depth: &Depth) -> Vec<Vertex> {
    projected
        .into_iter()
        .map(|((p, colour), alpha)| Vertex {
            position: [to_f32(p[0]), to_f32(p[1]), to_f32(depth.of(p[2]))],
            colour: [to_u8(colour[0]), to_u8(colour[1]), to_u8(colour[2]), alpha],
        })
        .collect()
}

type SortedTri = (f64, usize, [(Projected, u8); 3]);

fn sort_and_to_vertices(projected: Vec<(Projected, u8)>, depth: &Depth) -> Vec<Vertex> {
    let mut tris: Vec<SortedTri> = projected
        .as_chunks::<3>()
        .0
        .iter()
        .enumerate()
        .map(|(idx, tri)| {
            let centroid_z = (tri[0].0.0[2] + tri[1].0.0[2] + tri[2].0.0[2]) / 3.0;
            (centroid_z, idx, *tri)
        })
        .collect();
    // Back-to-front: larger depth is farther from the camera.
    tris.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut out = Vec::with_capacity(tris.len() * 3);
    for (_, _, tri) in tris {
        for ((p, colour), alpha) in tri {
            out.push(Vertex {
                position: [to_f32(p[0]), to_f32(p[1]), to_f32(depth.of(p[2]))],
                colour: [to_u8(colour[0]), to_u8(colour[1]), to_u8(colour[2]), alpha],
            });
        }
    }
    out
}

/// Clips a projected triangle in f64 against the normalised device square `[-1, 1]²` so
/// that corners beyond `f32`'s range stay finite when rounded for the GPU.
pub(crate) fn clip_triangle(tri: [Projected; 3]) -> Vec<Projected> {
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
