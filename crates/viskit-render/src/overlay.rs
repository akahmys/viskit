//! Screen-space 2D overlays: `ScalarBar` colour legend and `AxesOverlay` (ADR-0047).

use crate::scene::{Vertex, to_f32};
use crate::{Camera, ColourMap};

/// A 2D colour-bar legend with min/mid/max bitmap labels drawn in screen space (ADR-0047).
#[derive(Debug, Clone, PartialEq)]
pub struct ScalarBar {
    colour_map: ColourMap,
    text_colour: [u8; 3],
}

impl ScalarBar {
    /// Creates a vertical colour bar on the right margin with white bitmap labels.
    #[must_use]
    pub fn new(colour_map: ColourMap) -> Self {
        Self { colour_map, text_colour: [255, 255, 255] }
    }

    /// Sets the label and border RGB colour (default `[255, 255, 255]`).
    #[must_use]
    pub const fn text_colour(mut self, colour: [u8; 3]) -> Self {
        self.text_colour = colour;
        self
    }

    /// Appends screen-space overlay vertices at depth `0.0` (frontmost).
    pub(crate) fn append_vertices(&self, width: u32, height: u32, out: &mut Vec<Vertex>) {
        let w = f64::from(width);
        let h = f64::from(height);
        let bar_w = (w * 0.04).clamp(8.0, 24.0);
        let bar_h = h * 0.6;
        let x0 = w - bar_w - 12.0;
        let y0 = (h - bar_h) * 0.5;
        let [lo, hi] = self.colour_map.range();
        let steps = 32_usize;
        for i in 0..steps {
            let t0 = f64::from(u32::try_from(i).unwrap_or(0)) / 32.0;
            let t1 = f64::from(u32::try_from(i + 1).unwrap_or(1)) / 32.0;
            let c0 = self.colour_map.colour(lo + t0 * (hi - lo));
            let c1 = self.colour_map.colour(lo + t1 * (hi - lo));
            let py0 = y0 + bar_h * (1.0 - t0);
            let py1 = y0 + bar_h * (1.0 - t1);
            push_grad_quad([x0, py1, x0 + bar_w, py0], c1, c0, w, h, out);
        }
        let labels = [(hi, y0), (0.5 * (lo + hi), y0 + 0.5 * bar_h - 3.5), (lo, y0 + bar_h - 7.0)];
        for (val, ly) in labels {
            let text = format!("{val:.2}");
            let tw = f64::from(u32::try_from(text.len()).unwrap_or(0)) * 6.0;
            push_text(&text, x0 - tw - 4.0, ly, self.text_colour, w, h, out);
        }
    }
}

/// A 2D orientation axes indicator drawn in the lower-left corner (ADR-0047).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AxesOverlay;

impl AxesOverlay {
    /// Creates an orientation axes indicator overlay.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    pub(crate) fn append_vertices(
        &self,
        camera: &Camera,
        width: u32,
        height: u32,
        out: &mut Vec<Vertex>,
    ) {
        let w = f64::from(width);
        let h = f64::from(height);
        let right = camera.right();
        let up = camera.up();
        let cx = 36.0;
        let cy = h - 36.0;
        let len = 24.0;
        let axes: [([f64; 3], [u8; 3], &str); 3] = [
            ([1.0, 0.0, 0.0], [230, 50, 50], "X"),
            ([0.0, 1.0, 0.0], [50, 220, 60], "Y"),
            ([0.0, 0.0, 1.0], [60, 110, 240], "Z"),
        ];
        for (axis, col, label) in axes {
            let sx = axis[0] * right[0] + axis[1] * right[1] + axis[2] * right[2];
            let sy = axis[0] * up[0] + axis[1] * up[1] + axis[2] * up[2];
            let ex = cx + sx * len;
            let ey = cy - sy * len;
            push_screen_line([cx, cy], [ex, ey], 2.0, col, w, h, out);
            push_text(label, ex + 2.0, ey - 3.5, col, w, h, out);
        }
    }
}

fn px_to_ndc(px: f64, py: f64, w: f64, h: f64) -> [f32; 3] {
    [to_f32((px / w) * 2.0 - 1.0), to_f32(1.0 - (py / h) * 2.0), 0.0]
}

fn push_grad_quad(
    rect: [f64; 4],
    top_col: [u8; 3],
    bot_col: [u8; 3],
    w: f64,
    h: f64,
    out: &mut Vec<Vertex>,
) {
    let [x0, y0, x1, y1] = rect;
    let tc = [top_col[0], top_col[1], top_col[2], 255];
    let bc = [bot_col[0], bot_col[1], bot_col[2], 255];
    let tl = Vertex { position: px_to_ndc(x0, y0, w, h), colour: tc };
    let tr = Vertex { position: px_to_ndc(x1, y0, w, h), colour: tc };
    let br = Vertex { position: px_to_ndc(x1, y1, w, h), colour: bc };
    let bl = Vertex { position: px_to_ndc(x0, y1, w, h), colour: bc };
    out.extend_from_slice(&[tl, bl, br, tl, br, tr]);
}

fn push_screen_line(
    a: [f64; 2],
    b: [f64; 2],
    width_px: f64,
    col: [u8; 3],
    w: f64,
    h: f64,
    out: &mut Vec<Vertex>,
) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len = dx.hypot(dy);
    if len <= 0.0 {
        return;
    }
    let ox = (-dy / len) * 0.5 * width_px;
    let oy = (dx / len) * 0.5 * width_px;
    let c = [col[0], col[1], col[2], 255];
    let v0 = Vertex { position: px_to_ndc(a[0] + ox, a[1] + oy, w, h), colour: c };
    let v1 = Vertex { position: px_to_ndc(a[0] - ox, a[1] - oy, w, h), colour: c };
    let v2 = Vertex { position: px_to_ndc(b[0] + ox, b[1] + oy, w, h), colour: c };
    let v3 = Vertex { position: px_to_ndc(b[0] - ox, b[1] - oy, w, h), colour: c };
    out.extend_from_slice(&[v0, v1, v2, v1, v3, v2]);
}

fn push_text(text: &str, x: f64, y: f64, col: [u8; 3], w: f64, h: f64, out: &mut Vec<Vertex>) {
    let mut cx = x;
    for ch in text.chars() {
        let rows = glyph_5x7(ch);
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..5_usize {
                if (bits >> (4 - rx)) & 1 != 0 {
                    let px = cx + f64::from(u32::try_from(rx).unwrap_or(0));
                    let py = y + f64::from(u32::try_from(ry).unwrap_or(0));
                    push_grad_quad([px, py, px + 1.0, py + 1.0], col, col, w, h, out);
                }
            }
        }
        cx += 6.0;
    }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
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
