//! Image-tier reference tests for `ScalarBar` and `AxesOverlay` (ADR-0047).
//!
//! Each test renders an overlay with `Renderer::headless()` and holds every pixel whose centre
//! lies more than `1/256 px` from any quad edge to the exact `f64` screen-space geometry and
//! 5x7 bitmap font (TESTING.md §1, Image tier).

use viskit_render::{AxesOverlay, Camera, ColourMap, Image, Renderer, ScalarBar, Scene};

const EDGE_MARGIN: f64 = 1.0 / 256.0;
const CHANNEL_TOL: u8 = 1;
const BG: [u8; 3] = [13, 17, 23];

fn front_camera() -> Camera {
    Camera::parallel([0.0, 0.0, 0.0], [0.0, 0.0, 10.0], [0.0, 1.0, 0.0], 2.0).expect("cam")
}

fn close_rgb(got: [u8; 4], want: [u8; 3]) -> bool {
    got[3] == 255
        && got[0].abs_diff(want[0]) <= CHANNEL_TOL
        && got[1].abs_diff(want[1]) <= CHANNEL_TOL
        && got[2].abs_diff(want[2]) <= CHANNEL_TOL
}

fn ref_glyph(ch: char) -> [u8; 7] {
    match ch {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x0E, 0x11, 0x01, 0x06, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        _ => [0; 7],
    }
}

/// An axis-aligned rectangle `[x0, y0, x1, y1]` in pixel space with vertical linear gradient.
struct RectQuad {
    rect: [f64; 4],
    top: [u8; 3],
    bot: [u8; 3],
}

impl RectQuad {
    fn hit(&self, px: f64, py: f64) -> Option<Option<[u8; 3]>> {
        let [x0, y0, x1, y1] = self.rect;
        if px < x0 - EDGE_MARGIN
            || px > x1 + EDGE_MARGIN
            || py < y0 - EDGE_MARGIN
            || py > y1 + EDGE_MARGIN
        {
            return None;
        }
        if px <= x0 + EDGE_MARGIN
            || px >= x1 - EDGE_MARGIN
            || py <= y0 + EDGE_MARGIN
            || py >= y1 - EDGE_MARGIN
        {
            return Some(None);
        }
        let f = (py - y0) / (y1 - y0);
        let mix = |a: u8, b: u8| -> u8 {
            let v = (f64::from(a) + f * (f64::from(b) - f64::from(a))).round().clamp(0.0, 255.0);
            u8::try_from(format!("{v:.0}").parse::<u32>().expect("u8")).expect("u8")
        };
        Some(Some([
            mix(self.top[0], self.bot[0]),
            mix(self.top[1], self.bot[1]),
            mix(self.top[2], self.bot[2]),
        ]))
    }
}

fn push_ref_text(text: &str, x: f64, y: f64, col: [u8; 3], out: &mut Vec<RectQuad>) {
    let mut cx = x;
    for ch in text.chars() {
        let rows = ref_glyph(ch);
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..5_usize {
                if (bits >> (4 - rx)) & 1 != 0 {
                    let px = cx + f64::from(u32::try_from(rx).expect("rx"));
                    let py = y + f64::from(u32::try_from(ry).expect("ry"));
                    out.push(RectQuad { rect: [px, py, px + 1.0, py + 1.0], top: col, bot: col });
                }
            }
        }
        cx += 6.0;
    }
}

fn build_scalar_bar_quads(w: f64, h: f64, map: &ColourMap, text_colour: [u8; 3]) -> Vec<RectQuad> {
    let bar_w = (w * 0.04).clamp(8.0, 24.0);
    let bar_h = h * 0.6;
    let x0 = w - bar_w - 12.0;
    let y0 = (h - bar_h) * 0.5;
    let [lo, hi] = map.range();

    let mut quads = Vec::new();
    for i in 0..32_u32 {
        let t0 = f64::from(i) / 32.0;
        let t1 = f64::from(i + 1) / 32.0;
        let c0 = map.colour(lo + t0 * (hi - lo));
        let c1 = map.colour(lo + t1 * (hi - lo));
        let py0 = y0 + bar_h * (1.0 - t0);
        let py1 = y0 + bar_h * (1.0 - t1);
        quads.push(RectQuad { rect: [x0, py1, x0 + bar_w, py0], top: c1, bot: c0 });
    }
    let labels = [(hi, y0), (0.5 * (lo + hi), y0 + 0.5 * bar_h - 3.5), (lo, y0 + bar_h - 7.0)];
    for (val, ly) in labels {
        let text = format!("{val:.2}");
        let tw = f64::from(u32::try_from(text.len()).expect("len")) * 6.0;
        push_ref_text(&text, x0 - tw - 4.0, ly, text_colour, &mut quads);
    }
    quads
}

fn verify_scalar_bar(img: &Image, map: &ColourMap, text_colour: [u8; 3]) {
    let quads =
        build_scalar_bar_quads(f64::from(img.width()), f64::from(img.height()), map, text_colour);
    let mut judged_bar = 0_usize;
    let mut judged_text = 0_usize;
    for y in 0..img.height() {
        let py = f64::from(y) + 0.5;
        for x in 0..img.width() {
            let px = f64::from(x) + 0.5;
            let mut near_edge = false;
            let mut hit_col = None;
            let mut hit_idx = 0_usize;
            for (idx, q) in quads.iter().enumerate() {
                if let Some(c) = q.hit(px, py) {
                    match c {
                        None => near_edge = true,
                        Some(rgb) => {
                            hit_col = Some(rgb);
                            hit_idx = idx;
                        }
                    }
                }
            }
            if near_edge {
                continue;
            }
            let got = img.pixel(x, y).expect("pixel");
            let want = hit_col.unwrap_or(BG);
            if hit_col.is_some() {
                if hit_idx < 32 {
                    judged_bar += 1;
                } else {
                    judged_text += 1;
                }
            }
            assert!(
                close_rgb(got, want),
                "scalar bar mismatch at ({x}, {y}): got {got:?}, want {want:?}"
            );
        }
    }
    assert!(judged_bar > 0, "expected judged bar pixels");
    assert!(judged_text > 0, "expected judged text pixels");
}

#[test]
fn scalar_bar_matches_f64_reference_across_widths_ranges_and_all_digits() {
    let renderer = Renderer::headless().expect("headless");
    let stops = vec![(0.0, [20, 40, 220]), (0.5, [40, 220, 60]), (1.0, [230, 80, 30])];

    // 400x195: unclamped bar_w = 16, exact integer label rows (39, 94, 149).
    // Labels "45.67", "17.72", "-10.23" exercise '-', '.', and digits 0..=7.
    let map1 = ColourMap::new(stops.clone(), [-10.23, 45.67], [0, 0, 0]).expect("map1");
    let mut scene1 = Scene::new(front_camera(), BG);
    scene1.set_scalar_bar(ScalarBar::new(map1.clone()));
    let img1 = renderer.draw(&scene1, 400, 195).expect("draw1");
    verify_scalar_bar(&img1, &map1, [255, 255, 255]);

    // 100x195: lower-clamped bar_w = 8, custom text colour, labels "9.80", "9.35", "8.90"
    // exercising digits 8 and 9.
    let map2 = ColourMap::new(stops.clone(), [8.90, 9.80], [0, 0, 0]).expect("map2");
    let custom_col = [12, 234, 98];
    let mut scene2 = Scene::new(front_camera(), BG);
    scene2.set_scalar_bar(ScalarBar::new(map2.clone()).text_colour(custom_col));
    let img2 = renderer.draw(&scene2, 100, 195).expect("draw2");
    verify_scalar_bar(&img2, &map2, custom_col);

    // 640x195: upper-clamped bar_w = 24 (x0 = 604, x1 = 628).
    let map3 = ColourMap::new(stops, [0.0, 1.0], [0, 0, 0]).expect("map3");
    let mut scene3 = Scene::new(front_camera(), BG);
    scene3.set_scalar_bar(ScalarBar::new(map3.clone()));
    let img3 = renderer.draw(&scene3, 640, 195).expect("draw3");
    assert_eq!(img3.pixel(603, 97), Some([BG[0], BG[1], BG[2], 255]));
    assert_ne!(img3.pixel(605, 97), Some([BG[0], BG[1], BG[2], 255]));
    assert_ne!(img3.pixel(627, 97), Some([BG[0], BG[1], BG[2], 255]));
    assert_eq!(img3.pixel(629, 97), Some([BG[0], BG[1], BG[2], 255]));
}

/// A 2D oriented rectangle representing a screen-space line segment of width `width_px`.
struct LineQuad {
    a: [f64; 2],
    ux: f64,
    uy: f64,
    len: f64,
    half_w: f64,
    col: [u8; 3],
}

impl LineQuad {
    fn new(a: [f64; 2], b: [f64; 2], width_px: f64, col: [u8; 3]) -> Option<Self> {
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len = dx.hypot(dy);
        if len <= 0.0 {
            return None;
        }
        Some(Self { a, ux: dx / len, uy: dy / len, len, half_w: 0.5 * width_px, col })
    }

    fn hit(&self, px: f64, py: f64) -> Option<Option<[u8; 3]>> {
        let rx = px - self.a[0];
        let ry = py - self.a[1];
        let along = rx * self.ux + ry * self.uy;
        let across = (rx * (-self.uy) + ry * self.ux).abs();
        if along < -EDGE_MARGIN
            || along > self.len + EDGE_MARGIN
            || across > self.half_w + EDGE_MARGIN
        {
            return None;
        }
        if along <= EDGE_MARGIN
            || along >= self.len - EDGE_MARGIN
            || across >= self.half_w - EDGE_MARGIN
        {
            return Some(None);
        }
        Some(Some(self.col))
    }
}

fn camera_basis(focal: [f64; 3], pos: [f64; 3], view_up: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    };
    let norm = |v: [f64; 3]| {
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [v[0] / len, v[1] / len, v[2] / len]
    };
    let forward = norm(sub(focal, pos));
    let right = norm(cross(forward, view_up));
    let up = cross(right, forward);
    (right, up)
}

const AXES_SPEC: [(usize, [u8; 3], &str); 3] =
    [(0, [230, 50, 50], "X"), (1, [50, 220, 60], "Y"), (2, [60, 110, 240], "Z")];

fn build_axes_geometry(h: f64, right: [f64; 3], up: [f64; 3]) -> (Vec<LineQuad>, Vec<RectQuad>) {
    let cx = 36.0;
    let cy = h - 36.0;
    let len = 24.0;
    let mut lines = Vec::new();
    let mut labels = Vec::new();
    for (axis, col, label) in AXES_SPEC {
        let ex = cx + right[axis] * len;
        let ey = cy - up[axis] * len;
        if let Some(lq) = LineQuad::new([cx, cy], [ex, ey], 2.0, col) {
            lines.push(lq);
        }
        push_ref_text(label, ex + 2.0, ey - 3.5, col, &mut labels);
    }
    (lines, labels)
}

fn sample_axes_pixel(
    lines: &[LineQuad],
    labels: &[RectQuad],
    px: f64,
    py: f64,
) -> Option<([u8; 3], bool)> {
    let mut hits: Vec<([u8; 3], bool)> = Vec::new();
    for lq in lines {
        if let Some(res) = lq.hit(px, py) {
            hits.push((res?, true));
        }
    }
    for rq in labels {
        if let Some(res) = rq.hit(px, py) {
            hits.push((res?, false));
        }
    }
    match hits.as_slice() {
        [] => Some((BG, false)),
        &[one] => Some(one),
        _ => None,
    }
}

fn verify_axes_overlay(img: &Image, right: [f64; 3], up: [f64; 3], expect_labels: bool) {
    let (lines, labels) = build_axes_geometry(f64::from(img.height()), right, up);
    let mut judged_lines = [0_usize; 3];
    let mut judged_labels = [0_usize; 3];
    for y in 0..img.height() {
        let py = f64::from(y) + 0.5;
        for x in 0..img.width() {
            let Some((want, is_line)) = sample_axes_pixel(&lines, &labels, f64::from(x) + 0.5, py)
            else {
                continue;
            };
            let got = img.pixel(x, y).expect("pixel");
            if let Some(idx) = AXES_SPEC.iter().position(|(_, c, _)| *c == want) {
                if is_line {
                    judged_lines[idx] += 1;
                } else {
                    judged_labels[idx] += 1;
                }
            }
            assert!(
                close_rgb(got, want),
                "axes overlay mismatch at ({x}, {y}): got {got:?}, want {want:?}"
            );
        }
    }
    if expect_labels {
        for (i, (_, _, label)) in AXES_SPEC.iter().enumerate() {
            assert!(judged_labels[i] > 0, "expected judged pixels for label {label}");
        }
    }
    assert!(judged_lines.iter().filter(|&&n| n > 0).count() >= 2);
}

#[test]
fn axes_overlay_matches_f64_reference_for_tilted_and_front_cameras() {
    let renderer = Renderer::headless().expect("headless");

    // Tilted camera where all three world axes project with distinct non-zero dx and dy.
    let (tf, tp, tu) = ([0.0, 0.0, 0.0], [3.0, 5.0, 7.0], [1.0, 4.0, 2.0]);
    let tilted = Camera::parallel(tf, tp, tu, 2.0).expect("tilted");
    let mut scene_tilted = Scene::new(tilted, BG);
    scene_tilted.set_axes_overlay(AxesOverlay::new());
    let img_tilted = renderer.draw(&scene_tilted, 160, 160).expect("draw tilted");
    let (r_tilted, u_tilted) = camera_basis(tf, tp, tu);
    verify_axes_overlay(&img_tilted, r_tilted, u_tilted, true);

    // Front camera where +Z projects to zero length (exercises len <= 0.0 guard).
    let (ff, fp, fu) = ([0.0, 0.0, 0.0], [0.0, 0.0, 10.0], [0.0, 1.0, 0.0]);
    let front = Camera::parallel(ff, fp, fu, 2.0).expect("front");
    let mut scene_front = Scene::new(front, BG);
    scene_front.set_axes_overlay(AxesOverlay::new());
    let img_front = renderer.draw(&scene_front, 160, 160).expect("draw front");
    let (r_front, u_front) = camera_basis(ff, fp, fu);
    verify_axes_overlay(&img_front, r_front, u_front, false);
}
