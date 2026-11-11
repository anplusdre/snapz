//! Annotations on a snip: rectangle and ellipse outlines, and redaction (a solid black box).
//! Shapes live in image pixels; the viewer draws them live, `burn` writes them into the pixels.
use crate::capture::Image;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tool {
    #[default]
    Pan,
    Rect,
    Ellipse,
    Redact,
}

/// Outline colors on offer (RGB).
pub const COLORS: [[u8; 3]; 4] = [[0xE5, 0x39, 0x35], [0xFB, 0xC0, 0x2D], [0x43, 0xA0, 0x47], [0x1E, 0x88, 0xE5]];
pub const COLOR_NAMES: [&str; 4] = ["Red", "Yellow", "Green", "Blue"];

#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub tool: Tool,
    /// Corners in image pixels, in drag order (not sorted).
    pub a: (f32, f32),
    pub b: (f32, f32),
    pub color: [u8; 3],
}

impl Shape {
    /// (left, top, right, bottom)
    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        (self.a.0.min(self.b.0), self.a.1.min(self.b.1), self.a.0.max(self.b.0), self.a.1.max(self.b.1))
    }
}

/// Outline thickness in image pixels: bold on a 4K snip, still clear on a small one.
pub fn stroke(w: i32, h: i32) -> f32 {
    (w.max(h) as f32 / 220.0).clamp(5.0, 18.0)
}

/// The image with every shape painted in.
pub fn burn(base: &Image, shapes: &[Shape]) -> Image {
    let mut out = Image { w: base.w, h: base.h, rgba: base.rgba.clone() };
    let t = stroke(base.w, base.h);
    for s in shapes {
        match s.tool {
            Tool::Pan => {}
            Tool::Redact => redact(&mut out, s),
            Tool::Rect => rect_outline(&mut out, s, t),
            Tool::Ellipse => ellipse_outline(&mut out, s, t),
        }
    }
    out
}

fn blend(img: &mut Image, x: i32, y: i32, c: [u8; 3], a: f32) {
    if x < 0 || y < 0 || x >= img.w || y >= img.h || a <= 0.0 {
        return;
    }
    let i = ((y * img.w + x) * 4) as usize;
    let a = a.min(1.0);
    for k in 0..3 {
        img.rgba[i + k] = (img.rgba[i + k] as f32 * (1.0 - a) + c[k] as f32 * a).round() as u8;
    }
    img.rgba[i + 3] = 255;
}

/// Pixel range covering [lo, hi), clamped to the image.
fn span(lo: f32, hi: f32, max: i32) -> std::ops::Range<i32> {
    (lo.floor() as i32).max(0)..(hi.ceil() as i32).min(max)
}

fn redact(img: &mut Image, s: &Shape) {
    let (l, t, r, b) = s.bounds();
    for y in span(t, b, img.h) {
        for x in span(l, r, img.w) {
            blend(img, x, y, [0, 0, 0], 1.0);
        }
    }
}

/// A band of width `t` centered on the rectangle's edges (as the viewer draws it).
fn rect_outline(img: &mut Image, s: &Shape, t: f32) {
    let (l, top, r, b) = s.bounds();
    let h = t / 2.0;
    for y in span(top - h, b + h, img.h) {
        for x in span(l - h, r + h, img.w) {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let inner = px > l + h && px < r - h && py > top + h && py < b - h;
            if !inner {
                blend(img, x, y, s.color, 1.0);
            }
        }
    }
}

/// A band of width `t` centered on the ellipse, anti-aliased by distance to the curve.
fn ellipse_outline(img: &mut Image, s: &Shape, t: f32) {
    let (l, top, r, b) = s.bounds();
    let (cx, cy) = ((l + r) / 2.0, (top + b) / 2.0);
    let (ra, rb) = (((r - l) / 2.0).max(1.0), ((b - top) / 2.0).max(1.0));
    let h = t / 2.0 + 1.0;
    for y in span(top - h, b + h, img.h) {
        for x in span(l - h, r + h, img.w) {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            // first-order distance to the curve: f / |grad f|
            let f = (dx / ra).powi(2) + (dy / rb).powi(2) - 1.0;
            let g = 2.0 * ((dx / (ra * ra)).powi(2) + (dy / (rb * rb)).powi(2)).sqrt();
            if g == 0.0 {
                continue;
            }
            let d = (f / g).abs();
            blend(img, x, y, s.color, t / 2.0 + 0.5 - d);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn white(w: i32, h: i32) -> Image {
        Image { w, h, rgba: vec![255; (w * h * 4) as usize] }
    }

    fn px(img: &Image, x: i32, y: i32) -> [u8; 3] {
        let i = ((y * img.w + x) * 4) as usize;
        [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2]]
    }

    #[test]
    fn redact_is_solid_black_and_clipped() {
        let s = Shape { tool: Tool::Redact, a: (90.0, 90.0), b: (10.0, 10.0), color: COLORS[0] };
        let out = burn(&white(100, 100), &[s]);
        assert_eq!(px(&out, 50, 50), [0, 0, 0]);
        assert_eq!(px(&out, 95, 95), [255, 255, 255]);
    }

    #[test]
    fn rect_outline_leaves_the_inside_alone() {
        let red = COLORS[0];
        let s = Shape { tool: Tool::Rect, a: (20.0, 20.0), b: (80.0, 80.0), color: red };
        let out = burn(&white(100, 100), &[s]);
        assert_eq!(px(&out, 20, 50), red); // on the left edge
        assert_eq!(px(&out, 50, 50), [255, 255, 255]); // inside
        assert_eq!(px(&out, 5, 5), [255, 255, 255]); // outside
    }

    #[test]
    fn ellipse_outline_hits_the_curve_only() {
        let blue = COLORS[3];
        let s = Shape { tool: Tool::Ellipse, a: (10.0, 10.0), b: (90.0, 90.0), color: blue };
        let out = burn(&white(100, 100), &[s]);
        assert_eq!(px(&out, 50, 10), blue); // top of the circle
        assert_eq!(px(&out, 50, 50), [255, 255, 255]); // center
        assert_eq!(px(&out, 12, 12), [255, 255, 255]); // bounding-box corner, off the curve
    }
}
