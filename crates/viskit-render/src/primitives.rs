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

#[cfg(test)]
mod tests {
    use super::*;

    const TOL: f64 = 1e-11;

    fn persp_near2() -> (Camera, f64, f64) {
        let fov_y = 50.0_f64.to_radians();
        let tan_half = (0.5 * fov_y).tan();
        // focal_distance = 2e6 => near_clip = 2.0 (non-zero, non-unit).
        let cam = Camera::perspective([0.0, 0.0, 0.0], [0.0, 0.0, 2e6], [0.0, 1.0, 0.0], fov_y)
            .expect("persp");
        (cam, tan_half, 2.0)
    }

    fn assert_proj_close(got: Projected, want: Projected) {
        for c in 0..3 {
            assert!((got.0[c] - want.0[c]).abs() < TOL, "pos[{c}]: {} vs {}", got.0[c], want.0[c]);
            assert!((got.1[c] - want.1[c]).abs() < TOL, "col[{c}]: {} vs {}", got.1[c], want.1[c]);
        }
    }

    fn assert_verts_close(mut got: Vec<Projected>, mut want: Vec<Projected>) {
        assert_eq!(got.len(), want.len());
        let key = |a: &Projected, b: &Projected| {
            a.0[0]
                .total_cmp(&b.0[0])
                .then_with(|| a.0[1].total_cmp(&b.0[1]))
                .then_with(|| a.0[2].total_cmp(&b.0[2]))
        };
        got.sort_by(key);
        want.sort_by(key);
        for (g, w) in got.into_iter().zip(want) {
            assert_proj_close(g, w);
        }
    }

    /// Holds `project_line_segment` to `Actor::lines`'s contract: diagonal expansion uses
    /// pixel-scaled `(dx, dy)` and emits all four offset corners around `(a, b)`.
    #[test]
    fn line_segment_expands_diagonal_quad_in_non_square_viewport() {
        let cam =
            Camera::parallel([0.0, 0.0, 0.0], [0.0, 0.0, 10.0], [0.0, 1.0, 0.0], 2.0).expect("cam");
        let dims = [160.0, 100.0];
        let seg = [[-0.6, -0.4, 0.0], [0.8, 0.5, 0.0]];
        let cs = [[40, 120, 200], [220, 60, 80]];
        let width_px = 6.0;
        let mut out = Vec::new();
        project_line_segment(&cam, seg, cs, width_px, dims, &mut out);
        assert_eq!(out.len(), 6);

        let a_ndc = cam.project_parallel(seg[0], dims[0] / dims[1], 2.0);
        let b_ndc = cam.project_parallel(seg[1], dims[0] / dims[1], 2.0);
        let dx = (b_ndc[0] - a_ndc[0]) * dims[0];
        let dy = (b_ndc[1] - a_ndc[1]) * dims[1];
        let len = dx.hypot(dy);
        let ox = (-dy / len) * width_px / dims[0];
        let oy = (dx / len) * width_px / dims[1];
        let ca = cs[0].map(f64::from);
        let cb = cs[1].map(f64::from);
        let v0 = ([a_ndc[0] + ox, a_ndc[1] + oy, a_ndc[2]], ca);
        let v1 = ([a_ndc[0] - ox, a_ndc[1] - oy, a_ndc[2]], ca);
        let v2 = ([b_ndc[0] + ox, b_ndc[1] + oy, b_ndc[2]], cb);
        let v3 = ([b_ndc[0] - ox, b_ndc[1] - oy, b_ndc[2]], cb);
        let want = vec![v0, v1, v2, v1, v3, v2];
        assert_verts_close(out, want);
    }

    /// Holds `clip_and_project_segment` and `lerp_near` to `Actor::lines`'s perspective near
    /// clipping contract (both behind, straddling either way, and both in front).
    #[test]
    fn perspective_segment_clips_against_near_plane_and_interpolates_position_and_colour() {
        let (cam, tan_half, near) = persp_near2();
        let aspect = 1.6;
        let c0 = [40.0, 120.0, 200.0];
        let c1 = [220.0, 60.0, 80.0];

        // Both behind near_clip (z_view = -1.0 and 1.0 < 2.0) -> None.
        assert!(
            clip_and_project_segment(
                &cam,
                [[0.2, 0.3, 2e6 + 1.0], [0.4, 0.5, 2e6 - 1.0]],
                [c0, c1],
                aspect
            )
            .is_none()
        );

        // Both in front (z_view = 5.0 and 8.0) -> exact perspective NDC.
        let p_in0 = [0.6, -0.4, 2e6 - 5.0];
        let p_in1 = [-0.5, 0.7, 2e6 - 8.0];
        let (pa, pb) = clip_and_project_segment(&cam, [p_in0, p_in1], [c0, c1], aspect)
            .expect("both in front");
        let hy0 = 5.0 * tan_half;
        let hy1 = 8.0 * tan_half;
        assert_proj_close(pa, ([0.6 / (hy0 * aspect), -0.4 / hy0, 5.0], c0));
        assert_proj_close(pb, ([-0.5 / (hy1 * aspect), 0.7 / hy1, 8.0], c1));

        // Straddling: a behind (z_view = -1.0), b in front (z_view = 11.0) => t = 3/12 = 0.25.
        let p_out = [0.4, -0.8, 2e6 + 1.0];
        let p_in = [1.2, 0.4, 2e6 - 11.0];
        let t = (near - (-1.0)) / (11.0 - (-1.0));
        let cx = 0.4 + t * (1.2 - 0.4);
        let cy = -0.8 + t * (0.4 - (-0.8));
        let c_mid = [0, 1, 2].map(|i| c0[i] + t * (c1[i] - c0[i]));
        let hy_near = near * tan_half;
        let want_clipped = ([cx / (hy_near * aspect), cy / hy_near, near], c_mid);

        let (ca, _) =
            clip_and_project_segment(&cam, [p_out, p_in], [c0, c1], aspect).expect("a clipped");
        assert_proj_close(ca, want_clipped);

        // Reversed: b behind, a in front => clips b identically.
        let (_, cb) =
            clip_and_project_segment(&cam, [p_in, p_out], [c1, c0], aspect).expect("b clipped");
        assert_proj_close(cb, want_clipped);
    }

    /// Holds `project_point_marker` to `Actor::points`'s near-clipping and pixel-size quad
    /// expansion contract on a non-square perspective viewport.
    #[test]
    fn point_marker_clips_at_near_plane_and_expands_square_in_perspective() {
        let (cam, tan_half, near) = persp_near2();
        let dims = [160.0, 100.0];
        let aspect = dims[0] / dims[1];
        let col = [20, 180, 90];

        // Strictly behind near_clip -> empty.
        let mut behind = Vec::new();
        project_point_marker(&cam, [0.0, 0.0, 2e6 - (near - 0.1)], col, 10.0, dims, &mut behind);
        assert!(behind.is_empty());

        // Exactly on near_clip -> kept (kills < -> <=).
        let mut on_near = Vec::new();
        project_point_marker(&cam, [0.0, 0.0, 2e6 - near], col, 10.0, dims, &mut on_near);
        assert_eq!(on_near.len(), 6);

        // Off-centre point in front at z_view = 5.0 -> exact quad corners.
        let mut out = Vec::new();
        let size_px = 12.0;
        project_point_marker(&cam, [0.4, -0.3, 2e6 - 5.0], col, size_px, dims, &mut out);
        assert_eq!(out.len(), 6);
        let hy_view = 5.0 * tan_half;
        let ndc = [0.4 / (hy_view * aspect), -0.3 / hy_view, 5.0];
        let hx = size_px / dims[0];
        let hy = size_px / dims[1];
        let cf = col.map(f64::from);
        let v0 = ([ndc[0] - hx, ndc[1] - hy, ndc[2]], cf);
        let v1 = ([ndc[0] + hx, ndc[1] - hy, ndc[2]], cf);
        let v2 = ([ndc[0] + hx, ndc[1] + hy, ndc[2]], cf);
        let v3 = ([ndc[0] - hx, ndc[1] + hy, ndc[2]], cf);
        assert_verts_close(out, vec![v0, v1, v2, v0, v2, v3]);
    }
}
