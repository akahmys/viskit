//! Screen-space quad expansion for line segments and point markers (ADR-0044).

use viskit_core::{DataArray, PolyData};

use crate::scene::{Projected, clip_triangle, point_at};
use crate::{Camera, Error};

/// Validates a line width or point size in pixels.
pub(crate) fn check_size(size_px: f64) -> Result<f64, Error> {
    if size_px.is_finite() && size_px > 0.0 {
        Ok(size_px)
    } else {
        Err(Error::ParallelScale(size_px))
    }
}

/// Extracted world coordinates, point IDs and owning cell IDs.
pub(crate) type ExtractedPrimitives = (Vec<[f64; 3]>, Vec<usize>, Vec<usize>);

/// Extracts all line segments `(p0, p1)` with their point IDs and owning cell indices.
pub(crate) fn extract_lines(poly: &PolyData) -> Result<ExtractedPrimitives, Error> {
    let data = poly.points().data();
    let cell_base = poly.verts().len();
    let mut endpoints = Vec::new();
    let mut point_ids = Vec::new();
    let mut cell_ids = Vec::new();
    for (local_cell, cell) in poly.lines().iter().enumerate() {
        for pair in cell.windows(2) {
            let (p0, c0) = checked_point(data, pair[0])?;
            let (p1, c1) = checked_point(data, pair[1])?;
            endpoints.push(c0);
            endpoints.push(c1);
            point_ids.push(p0);
            point_ids.push(p1);
            cell_ids.push(cell_base + local_cell);
        }
    }
    Ok((endpoints, point_ids, cell_ids))
}

/// Extracts all vertex markers with their point IDs and owning cell indices.
pub(crate) fn extract_points(poly: &PolyData) -> Result<ExtractedPrimitives, Error> {
    let data = poly.points().data();
    let mut positions = Vec::new();
    let mut point_ids = Vec::new();
    let mut cell_ids = Vec::new();
    for (local_cell, cell) in poly.verts().iter().enumerate() {
        for &id in cell {
            let (p, coord) = checked_point(data, id)?;
            positions.push(coord);
            point_ids.push(p);
            cell_ids.push(local_cell);
        }
    }
    Ok((positions, point_ids, cell_ids))
}

fn checked_point(data: &DataArray, id: i64) -> Result<(usize, [f64; 3]), Error> {
    let found = usize::try_from(id).ok().and_then(|p| Some((p, point_at(data, p)?)));
    let Some((point, coord)) = found else {
        return Err(Error::PointNotFinite(usize::try_from(id).unwrap_or(usize::MAX)));
    };
    if !coord.iter().all(|c| c.is_finite()) {
        return Err(Error::PointNotFinite(point));
    }
    Ok((point, coord))
}

/// Projects a single segment into NDC and expands it into a screen-space quad of `width_px`.
pub(crate) fn project_line_segment(
    camera: &Camera,
    seg: [[f64; 3]; 2],
    cs: [[u8; 3]; 2],
    width_px: f64,
    dims: [f64; 2],
    out: &mut Vec<Projected>,
) {
    let aspect = dims[0] / dims[1];
    let cols = cs.map(|c| c.map(f64::from));
    let Some((a, b)) = clip_and_project_segment(camera, seg, cols, aspect) else {
        return;
    };
    let dx = (b.0[0] - a.0[0]) * dims[0];
    let dy = (b.0[1] - a.0[1]) * dims[1];
    let len = dx.hypot(dy);
    if len <= 0.0 {
        return;
    }
    let ox = (-dy / len) * width_px / dims[0];
    let oy = (dx / len) * width_px / dims[1];
    let v0 = ([a.0[0] + ox, a.0[1] + oy, a.0[2]], a.1);
    let v1 = ([a.0[0] - ox, a.0[1] - oy, a.0[2]], a.1);
    let v2 = ([b.0[0] + ox, b.0[1] + oy, b.0[2]], b.1);
    let v3 = ([b.0[0] - ox, b.0[1] - oy, b.0[2]], b.1);
    out.extend(clip_triangle([v0, v1, v2]));
    out.extend(clip_triangle([v1, v3, v2]));
}

fn clip_and_project_segment(
    camera: &Camera,
    seg: [[f64; 3]; 2],
    cols: [[f64; 3]; 2],
    aspect: f64,
) -> Option<(Projected, Projected)> {
    if let Some((tan_half_fov, near_clip)) = camera.perspective_params() {
        let mut a = (camera.to_view(seg[0]), cols[0]);
        let mut b = (camera.to_view(seg[1]), cols[1]);
        let a_in = a.0[2] >= near_clip;
        let b_in = b.0[2] >= near_clip;
        if !a_in && !b_in {
            return None;
        }
        if !a_in {
            a = lerp_near(a, b, near_clip);
        } else if !b_in {
            b = lerp_near(b, a, near_clip);
        }
        let proj = |(v, col): Projected| {
            let hy = v[2] * tan_half_fov;
            ([v[0] / (hy * aspect), v[1] / hy, v[2]], col)
        };
        Some((proj(a), proj(b)))
    } else {
        camera.parallel_scale().map(|scale| {
            (
                (camera.project_parallel(seg[0], aspect, scale), cols[0]),
                (camera.project_parallel(seg[1], aspect, scale), cols[1]),
            )
        })
    }
}

fn lerp_near(outside: Projected, inside: Projected, near: f64) -> Projected {
    let t = (near - outside.0[2]) / (inside.0[2] - outside.0[2]);
    let pos = [
        outside.0[0] + t * (inside.0[0] - outside.0[0]),
        outside.0[1] + t * (inside.0[1] - outside.0[1]),
        near,
    ];
    let col = [
        outside.1[0] + t * (inside.1[0] - outside.1[0]),
        outside.1[1] + t * (inside.1[1] - outside.1[1]),
        outside.1[2] + t * (inside.1[2] - outside.1[2]),
    ];
    (pos, col)
}

/// Projects a point marker into NDC and expands it into a screen-space square of `size_px`.
pub(crate) fn project_point_marker(
    camera: &Camera,
    pos: [f64; 3],
    colour: [u8; 3],
    size_px: f64,
    dims: [f64; 2],
    out: &mut Vec<Projected>,
) {
    let aspect = dims[0] / dims[1];
    let ndc = if let Some((tan_half_fov, near_clip)) = camera.perspective_params() {
        let v = camera.to_view(pos);
        if v[2] < near_clip {
            return;
        }
        let hy = v[2] * tan_half_fov;
        [v[0] / (hy * aspect), v[1] / hy, v[2]]
    } else if let Some(scale) = camera.parallel_scale() {
        camera.project_parallel(pos, aspect, scale)
    } else {
        return;
    };
    let col = colour.map(f64::from);
    let hx = size_px / dims[0];
    let hy = size_px / dims[1];
    let v0 = ([ndc[0] - hx, ndc[1] - hy, ndc[2]], col);
    let v1 = ([ndc[0] + hx, ndc[1] - hy, ndc[2]], col);
    let v2 = ([ndc[0] + hx, ndc[1] + hy, ndc[2]], col);
    let v3 = ([ndc[0] - hx, ndc[1] + hy, ndc[2]], col);
    out.extend(clip_triangle([v0, v1, v2]));
    out.extend(clip_triangle([v0, v2, v3]));
}
