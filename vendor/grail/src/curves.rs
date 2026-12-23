//! Curve and gradient editors.
//!
//! The curve editor shows keyframes on a plot (easing, timing and response
//! curves); the gradient editor a color ramp with its stops underneath. Both
//! edit the caller's array in place and report what they did. `curve_eval`
//! and `gradient_eval` are the math the editors draw with.
use crate::ctx::*;
use crate::draw::CVert;
use crate::layout::*;
use crate::theme::{alpha, mix};
use crate::*;
use std::rc::Rc;

fn cv_accent(ui: &Ctx) -> Color {
    if ui.accent == Accent::Neutral {
        ui.c(Token::Foreground)
    } else {
        ui.c(Token::Accent)
    }
}

// ===========================================================================
// Curve math
// ===========================================================================

pub const CURVE_SMOOTH: u8 = 0;
pub const CURVE_FREE: u8 = 1;
pub const CURVE_LINEAR: u8 = 2;
pub const CURVE_STEP: u8 = 3;

/// A keyframe. Handles are relative to the key (FREE keys only).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CurveKey {
    pub x: f32,
    pub y: f32,
    pub in_dx: f32,
    pub in_dy: f32,
    pub out_dx: f32,
    pub out_dy: f32,
    /// CURVE_SMOOTH, CURVE_FREE, CURVE_LINEAR or CURVE_STEP
    pub mode: u8,
}

impl CurveKey {
    pub const fn new(x: f32, y: f32) -> CurveKey {
        CurveKey {
            x,
            y,
            in_dx: 0.0,
            in_dy: 0.0,
            out_dx: 0.0,
            out_dy: 0.0,
            mode: CURVE_SMOOTH,
        }
    }
}

fn cv_bezier_mode(mode: u8) -> bool {
    mode != CURVE_LINEAR && mode != CURVE_STEP
}

/// Automatic tangent of key i: weighted Catmull-Rom, limited so the curve
/// never overshoots its keys, flat at the ends and at peaks and valleys.
fn cv_auto_slope(k: &[CurveKey], n: i32, i: i32) -> f32 {
    if i <= 0 || i >= n - 1 {
        return 0.0;
    }
    let (i, n) = (i as usize, n as usize);
    let _ = n;
    let dx0 = k[i].x - k[i - 1].x;
    let dx1 = k[i + 1].x - k[i].x;
    if !(dx0 > 0.0) || !(dx1 > 0.0) {
        return 0.0;
    }
    let d0 = (k[i].y - k[i - 1].y) / dx0;
    let d1 = (k[i + 1].y - k[i].y) / dx1;
    if !(d0 * d1 > 0.0) {
        return 0.0;
    }
    let mut s = (k[i + 1].y - k[i - 1].y) / (dx0 + dx1);
    let lim = 3.0 * fmin(d0.abs(), d1.abs());
    if s.abs() > lim {
        s = lim.copysign(s);
    }
    s
}

/// A stored handle shortened to the segment width (keeping its direction).
fn cv_fit(mut dx: f32, mut dy: f32, len: f32) -> (f32, f32) {
    if !(dx > 0.0) {
        dx = 0.0;
    }
    if dx > len {
        dy *= len / dx;
        dx = len;
    }
    (dx, dy)
}

/// The two inner control points of the bezier segment from key i to key i+1,
/// relative to their keys: (ox, oy, ix, iy).
fn cv_seg_handles(k: &[CurveKey], n: i32, i: i32) -> (f32, f32, f32, f32) {
    let a = &k[i as usize];
    let b = &k[i as usize + 1];
    let len = b.x - a.x;
    let (ox, oy);
    if a.mode == CURVE_FREE {
        (ox, oy) = cv_fit(a.out_dx, a.out_dy, len);
    } else {
        let s = cv_auto_slope(k, n, i);
        ox = len / 3.0;
        oy = s * len / 3.0;
    }
    let (ix, iy);
    if b.mode == CURVE_FREE {
        let (tx, ty) = cv_fit(-b.in_dx, b.in_dy, len);
        ix = -tx;
        iy = ty;
    } else {
        let s = cv_auto_slope(k, n, i + 1);
        ix = -len / 3.0;
        iy = -s * len / 3.0;
    }
    (ox, oy, ix, iy)
}

fn cv_bez(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let u = 1.0 - t;
    u * u * u * p0 + 3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t * p3
}

fn cv_bez_d(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let u = 1.0 - t;
    3.0 * (u * u * (p1 - p0) + 2.0 * u * t * (p2 - p1) + t * t * (p3 - p2))
}

/// Value of segment i (keys i and i+1) at x, with keys[i].x <= x < keys[i+1].x.
fn cv_seg_eval(k: &[CurveKey], n: i32, i: i32, x: f32) -> f32 {
    let a = &k[i as usize];
    let b = &k[i as usize + 1];
    let len = b.x - a.x;
    if !(len > 0.0) {
        return b.y;
    }
    let tx = x - a.x;
    if a.mode == CURVE_STEP {
        return a.y;
    }
    if a.mode == CURVE_LINEAR {
        return a.y + (b.y - a.y) * (tx / len);
    }
    let (ox, oy, ix, iy) = cv_seg_handles(k, n, i);
    let _ = ox;
    // x(t) is monotone: Newton steps inside a shrinking bracket, bisecting
    // when a step leaves it
    let x1 = ox;
    let x2 = len + ix;
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    let mut t = tx / len;
    for _ in 0..40 {
        let e = cv_bez(0.0, x1, x2, len, t) - tx;
        if e.abs() <= len * 1e-6 {
            break;
        }
        if e > 0.0 {
            hi = t;
        } else {
            lo = t;
        }
        let d = cv_bez_d(0.0, x1, x2, len, t);
        let nt = if d > 1e-12 { t - e / d } else { -1.0 };
        t = if nt > lo && nt < hi {
            nt
        } else {
            0.5 * (lo + hi)
        };
    }
    cv_bez(a.y, a.y + oy, b.y + iy, b.y, t)
}

/// The curve's value at x: exactly what the editor draws. Keys sorted by x.
pub fn curve_eval(k: &[CurveKey], n: i32, x: f32) -> f32 {
    let n = n.min(k.len() as i32);
    if n <= 0 {
        return 0.0;
    }
    if !(x > k[0].x) {
        return k[0].y; // also NaN
    }
    if x >= k[n as usize - 1].x {
        return k[n as usize - 1].y;
    }
    let mut i = 0;
    while i < n - 2 && x >= k[i as usize + 1].x {
        i += 1;
    }
    cv_seg_eval(k, n, i, x)
}

// ===========================================================================
// Curve editor
// ===========================================================================

const CV_PLOT_H: f32 = 220.0;
const CV_KEY_HIT: f32 = 22.0; // keys are grabbable well beyond their dot
const CV_HANDLE_HIT: f32 = 18.0;
const CV_HANDLE_MIN: f32 = 18.0; // a handle is never shown shorter than this
const CV_NEAR: f32 = 10.0; // a double click this close to the curve adds the key on it
const CV_NARROW: f32 = 440.0; // narrower than this, the detail row takes two lines
const CV_TINY: f32 = 320.0; // and narrower than this, three

#[derive(Clone, Copy)]
struct CvRange {
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
}

#[derive(Clone, Copy, Default)]
struct CvLayout {
    /// the range, in points
    plot: Rect,
    /// labelled grid steps
    xstep: f32,
    ystep: f32,
    /// decimals of the labels
    xdec: i32,
    ydec: i32,
    /// label size
    fs: f32,
}

fn cv_decimals(step: f32) -> i32 {
    let mut d = 0;
    let mut m = step;
    while d < 6 && (m - m.round()).abs() > 1e-3 * fmax(1.0, m.abs()) {
        m *= 10.0;
        d += 1;
    }
    d
}

/// decimals for a readout of a value in a range: about a hundredth of it
fn cv_readout_decimals(range: f32) -> i32 {
    let d = (-(range / 100.0).log10() - 1e-4).ceil();
    clampf(d, 0.0, 6.0) as i32
}

fn cv_fmt(fmt: Option<&str>, dec: i32, mut v: f32) -> String {
    if v.abs() < 0.5 * 10.0f32.powf((-dec) as f32) {
        v = 0.0; // no "-0.00"
    }
    match fmt {
        Some(f) => cfmt(f, v as f64),
        None => format!("{:.*}", dec.max(0) as usize, v as f64),
    }
}

/// the first multiple of step at or above lo, and how many fit up to hi
fn cv_ticks(lo: f32, hi: f32, step: f32) -> (i32, f32) {
    let first = (lo / step - 1e-4).ceil() * step;
    let n = ((hi - first) / step + 1e-4).floor() + 1.0;
    if !(n > 0.0) {
        return (0, first); // also NaN
    }
    (if n > 64.0 { 64 } else { n as i32 }, first)
}

fn cv_layout_of(ui: &mut Ctx, r: Rect, g: &CvRange, yfmt: Option<&str>) -> CvLayout {
    let mut l = CvLayout {
        fs: ui.theme.text_xs + 0.5,
        ..Default::default()
    };
    let fh = ui.font_line_height(FONT_BODY, l.fs);
    let (top, bottom, right) = (12.0f32, fh + 14.0, 14.0f32);
    let ph = r.h - top - bottom;
    let (_, _, ystep) = crate::charts::nice_range(g.y0, g.y1, clampf(ph / 44.0, 2.0, 8.0) as i32);
    l.ystep = ystep;
    l.ydec = cv_decimals(l.ystep);
    let (ny, first) = cv_ticks(g.y0, g.y1, l.ystep);
    let mut lw = 0.0f32;
    for k in 0..ny {
        let t = cv_fmt(yfmt, l.ydec, first + l.ystep * k as f32);
        lw = fmax(lw, ui.text_width(FONT_BODY, l.fs, t.as_bytes(), true));
    }
    let left = 12.0 + lw + 8.0;
    let pw = r.w - left - right;
    let (_, _, xstep) = crate::charts::nice_range(g.x0, g.x1, clampf(pw / 84.0, 2.0, 10.0) as i32);
    l.xstep = xstep;
    l.xdec = cv_decimals(l.xstep);
    l.plot.x = r.x + left;
    l.plot.y = r.y + top;
    l.plot.w = fmax(1.0, pw);
    l.plot.h = fmax(1.0, ph);
    l
}

fn cv_sx(l: &CvLayout, g: &CvRange, x: f32) -> f32 {
    l.plot.x + (x - g.x0) / (g.x1 - g.x0) * l.plot.w
}
fn cv_sy(l: &CvLayout, g: &CvRange, y: f32) -> f32 {
    l.plot.y + l.plot.h - (y - g.y0) / (g.y1 - g.y0) * l.plot.h
}
fn cv_ux(l: &CvLayout, g: &CvRange, sx: f32) -> f32 {
    g.x0 + (sx - l.plot.x) / l.plot.w * (g.x1 - g.x0)
}
fn cv_uy(l: &CvLayout, g: &CvRange, sy: f32) -> f32 {
    g.y0 + (l.plot.y + l.plot.h - sy) / l.plot.h * (g.y1 - g.y0)
}

/// Where a handle of key i shows (side 0 in, 1 out), in points. None when
/// that side has no editable handle.
fn cv_handle_pos(
    k: &[CurveKey],
    n: i32,
    i: i32,
    side: usize,
    l: &CvLayout,
    g: &CvRange,
) -> Option<Vec2> {
    if i < 0 || i >= n || !cv_bezier_mode(k[i as usize].mode) {
        return None;
    }
    let iu = i as usize;
    let (dx, dy);
    if side == 0 {
        if i == 0 || !cv_bezier_mode(k[iu - 1].mode) || !(k[iu].x > k[iu - 1].x) {
            return None;
        }
        let (_, _, ix, iy) = cv_seg_handles(k, n, i - 1);
        dx = ix;
        dy = iy;
    } else {
        if i >= n - 1 || !(k[iu + 1].x > k[iu].x) {
            return None;
        }
        let (ox, oy, _, _) = cv_seg_handles(k, n, i);
        dx = ox;
        dy = oy;
    }
    let kx = cv_sx(l, g, k[iu].x);
    let ky = cv_sy(l, g, k[iu].y);
    let mut hx = cv_sx(l, g, k[iu].x + dx);
    let mut hy = cv_sy(l, g, k[iu].y + dy);
    let mut vx = hx - kx;
    let mut vy = hy - ky;
    let len = (vx * vx + vy * vy).sqrt();
    if len < CV_HANDLE_MIN {
        if len > 0.01 {
            vx *= CV_HANDLE_MIN / len;
            vy *= CV_HANDLE_MIN / len;
        } else {
            vx = if side != 0 {
                CV_HANDLE_MIN
            } else {
                -CV_HANDLE_MIN
            };
            vy = 0.0;
        }
        hx = kx + vx;
        hy = ky + vy;
    }
    Some(vec2(hx, hy))
}

/// A SMOOTH (or LINEAR, STEP) key becomes FREE with the handles it showed.
fn cv_bake(k: &mut [CurveKey], n: i32, i: i32) {
    let s = cv_auto_slope(k, n, i);
    let iu = i as usize;
    let lin = if i > 0 {
        fmax(0.0, k[iu].x - k[iu - 1].x)
    } else {
        0.0
    };
    let lout = if i < n - 1 {
        fmax(0.0, k[iu + 1].x - k[iu].x)
    } else {
        0.0
    };
    k[iu].in_dx = -lin / 3.0;
    k[iu].in_dy = -s * lin / 3.0;
    k[iu].out_dx = lout / 3.0;
    k[iu].out_dy = s * lout / 3.0;
    k[iu].mode = CURVE_FREE;
}

/// Moves key i toward (x, y), x kept between its neighbours and both inside
/// the range. Returns true when it moved.
fn cv_place(k: &mut [CurveKey], n: i32, i: i32, g: &CvRange, x: f32, y: f32) -> bool {
    let iu = i as usize;
    let lo = if i > 0 { fmax(k[iu - 1].x, g.x0) } else { g.x0 };
    let hi = if i < n - 1 {
        fmin(k[iu + 1].x, g.x1)
    } else {
        g.x1
    };
    let mut nx = if lo <= hi { clampf(x, lo, hi) } else { k[iu].x };
    let mut ny = clampf(y, g.y0, g.y1);
    if !(nx == nx) {
        nx = k[iu].x;
    }
    if !(ny == ny) {
        ny = k[iu].y;
    }
    if nx == k[iu].x && ny == k[iu].y {
        return false;
    }
    k[iu].x = nx;
    k[iu].y = ny;
    true
}

fn cv_snap(v: f32, step: f32) -> f32 {
    if step > 0.0 {
        (v / step).round() * step
    } else {
        v
    }
}

#[derive(Default)]
struct CvState {
    sel: i32,
    grab_x: f32,
    grab_y: f32,
    init: bool,
}

struct CvPaint {
    keys: Vec<CurveKey>,
    g: CvRange,
    yfmt: Option<String>,
    xfmt: Option<String>,
    sel: i32,
    focus_key: i32,
    #[allow(dead_code)]
    hot_key: i32,
    #[allow(dead_code)]
    active_key: i32,
    hot_handle: i32,
    active_handle: i32,
    hover: bool,
    hx: f32,
    hy: f32,
    playhead: bool,
    px: f32,
    /// per key, 0..1
    key_hover: Vec<f32>,
    curve: Color,
}

fn cv_key_dot(ui: &mut Ctx, c: Vec2, selected: bool, hover: f32, curve: Color, surface: Color) {
    if selected {
        ui.draw_circle(c, 6.5, surface);
        ui.draw_circle(c, 5.0, curve);
    } else {
        ui.draw_circle(c, 4.75, curve);
        ui.draw_circle(c, 3.0, mix(surface, curve, 0.35 * hover));
    }
}

fn paint_curve(ui: &mut Ctx, ni: usize, p: &CvPaint) {
    let r = ui.nodes[ni].rect;
    let g = &p.g;
    let l = cv_layout_of(ui, r, g, p.yfmt.as_deref());
    let pr = l.plot;
    if pr.w < 8.0 || pr.h < 8.0 {
        return;
    }
    let s = ui.scale;
    let fh = ui.font_line_height(FONT_BODY, l.fs);
    let sub = ui.c(Token::BorderSubtle);
    let edge = ui.c(Token::Border);
    let muted = ui.c(Token::TextMuted);
    let surface = ui.c(Token::Surface);
    // grid: half steps when there is room, labelled steps, the range's edges
    for axis in 0..2 {
        let step = if axis != 0 { l.ystep } else { l.xstep };
        let (lo, hi) = if axis != 0 {
            (g.y0, g.y1)
        } else {
            (g.x0, g.x1)
        };
        let span = if axis != 0 { pr.h } else { pr.w };
        let minor = (step * 0.5) / (hi - lo) * span >= 18.0;
        let st = if minor { step * 0.5 } else { step };
        let (cnt, first) = cv_ticks(lo, hi, st);
        for k in 0..cnt {
            let v = first + st * k as f32;
            let major = !minor || (v / step - (v / step).round()).abs() < 1e-3;
            let c = if major { sub } else { alpha(sub, 0.55) };
            if axis == 0 {
                let x = (cv_sx(&l, g, v) * s).round() / s + 0.5 / s;
                ui.draw_rect(rect(x - 0.5, pr.y, 1.0, pr.h), corners(0.0), c);
            } else {
                let y = (cv_sy(&l, g, v) * s).round() / s + 0.5 / s;
                ui.draw_rect(rect(pr.x, y - 0.5, pr.w, 1.0), corners(0.0), c);
            }
        }
    }
    ui.draw_rect_border(
        rect(pr.x - 0.5, pr.y - 0.5, pr.w + 1.0, pr.h + 1.0),
        corners(0.0),
        rgba(0, 0, 0, 0),
        edge,
        1.0,
    );
    // labels: y on the left, x below; labels that would collide are left out
    let (cnt, first) = cv_ticks(g.y0, g.y1, l.ystep);
    let mut last_y = 1e9f32;
    for k in 0..cnt {
        let v = first + l.ystep * k as f32;
        let y = cv_sy(&l, g, v);
        if last_y - y < fh + 2.0 && k > 0 {
            continue;
        }
        let t = cv_fmt(p.yfmt.as_deref(), l.ydec, v);
        let tw = ui.text_width(FONT_BODY, l.fs, t.as_bytes(), true);
        ui.draw_text_line(
            FONT_BODY,
            l.fs,
            pr.x - 8.0 - tw,
            y - fh * 0.5,
            muted,
            t.as_bytes(),
            true,
        );
        last_y = y;
    }
    let (cnt, first) = cv_ticks(g.x0, g.x1, l.xstep);
    let mut last_end = -1e9f32;
    for k in 0..cnt {
        let v = first + l.xstep * k as f32;
        let t = cv_fmt(p.xfmt.as_deref(), l.xdec, v);
        let tw = ui.text_width(FONT_BODY, l.fs, t.as_bytes(), true);
        let mut x = cv_sx(&l, g, v) - tw * 0.5;
        x = clampf(x, r.x + 4.0, r.x + r.w - 4.0 - tw);
        if x < last_end + 10.0 {
            continue;
        }
        ui.draw_text_line(
            FONT_BODY,
            l.fs,
            x,
            pr.y + pr.h + 6.0,
            muted,
            t.as_bytes(),
            true,
        );
        last_end = x + tw;
    }
    // the curve may overshoot the range a little; it never runs over the labels
    ui.push_clip(rect(
        r.x + 1.0,
        r.y + 1.0,
        r.w - 2.0,
        pr.y + pr.h + 6.0 - r.y,
    ));
    let k = &p.keys[..];
    let n = k.len() as i32;
    let nu = k.len();
    let curve = p.curve;
    if n > 0 {
        // before the first and after the last key the curve holds the end values
        let ky0 = cv_sy(&l, g, k[0].y);
        let kx0 = cv_sx(&l, g, k[0].x);
        let kyn = cv_sy(&l, g, k[nu - 1].y);
        let kxn = cv_sx(&l, g, k[nu - 1].x);
        if kx0 > pr.x + 0.5 {
            ui.draw_line(vec2(pr.x, ky0), vec2(kx0, ky0), 1.5, alpha(curve, 0.4));
        }
        if kxn < pr.x + pr.w - 0.5 {
            ui.draw_line(
                vec2(kxn, kyn),
                vec2(pr.x + pr.w, kyn),
                1.5,
                alpha(curve, 0.4),
            );
        }
    }
    if n > 1 {
        // the segments, from the same math as curve_eval: beziers are
        // sampled along t, steps jump at the key
        let mut pts: Vec<Vec2> = Vec::with_capacity(nu * 66 + 2);
        pts.push(vec2(cv_sx(&l, g, k[0].x), cv_sy(&l, g, k[0].y)));
        for i in 0..nu - 1 {
            let a = &k[i];
            let b = &k[i + 1];
            let ax = cv_sx(&l, g, a.x);
            let ay = cv_sy(&l, g, a.y);
            let bx = cv_sx(&l, g, b.x);
            let by = cv_sy(&l, g, b.y);
            if !(b.x > a.x) {
                pts.push(vec2(bx, by));
                continue;
            }
            if a.mode == CURVE_STEP {
                pts.push(vec2(bx, ay));
                pts.push(vec2(bx, by));
                continue;
            }
            if a.mode == CURVE_LINEAR {
                pts.push(vec2(bx, by));
                continue;
            }
            let (ox, oy, ix, iy) = cv_seg_handles(k, n, i as i32);
            let c1x = cv_sx(&l, g, a.x + ox);
            let c1y = cv_sy(&l, g, a.y + oy);
            let c2x = cv_sx(&l, g, b.x + ix);
            let c2y = cv_sy(&l, g, b.y + iy);
            let est = ((c1x - ax) * (c1x - ax) + (c1y - ay) * (c1y - ay)).sqrt()
                + ((c2x - c1x) * (c2x - c1x) + (c2y - c1y) * (c2y - c1y)).sqrt()
                + ((bx - c2x) * (bx - c2x) + (by - c2y) * (by - c2y)).sqrt();
            let seg = clampf(est / 3.0, 8.0, 64.0) as i32;
            for j in 1..=seg {
                let t = j as f32 / seg as f32;
                pts.push(vec2(
                    cv_bez(ax, c1x, c2x, bx, t),
                    cv_bez(ay, c1y, c2y, by, t),
                ));
            }
        }
        ui.draw_polyline(&pts, 2.0, curve, false);
    }
    // the playhead and the hovered value
    if p.playhead && p.px >= g.x0 && p.px <= g.x1 {
        let x = (cv_sx(&l, g, p.px) * s).round() / s;
        ui.draw_rect(
            rect(x - 0.75, pr.y, 1.5, pr.h),
            corners(0.75),
            alpha(ui.c(Token::Foreground), 0.55),
        );
        if n > 0 {
            let c = vec2(x, cv_sy(&l, g, curve_eval(k, n, p.px)));
            ui.draw_circle(c, 5.0, surface);
            let fg = ui.c(Token::Foreground);
            ui.draw_circle(c, 3.5, fg);
        }
    }
    if p.hover && n > 0 {
        let x = (cv_sx(&l, g, p.hx) * s).round() / s + 0.5 / s;
        let bc = ui.c(Token::Border);
        ui.draw_rect(rect(x - 0.5, pr.y, 1.0, pr.h), corners(0.0), bc);
        let c = vec2(cv_sx(&l, g, p.hx), cv_sy(&l, g, p.hy));
        ui.draw_circle(c, 4.5, surface);
        ui.draw_circle(c, 3.0, curve);
    }
    // the selected key's handles
    if p.sel >= 0 && p.sel < n {
        let su = p.sel as usize;
        let kc = vec2(cv_sx(&l, g, k[su].x), cv_sy(&l, g, k[su].y));
        for side in 0..2usize {
            let Some(h) = cv_handle_pos(k, n, p.sel, side, &l, g) else {
                continue;
            };
            let on = p.active_handle == side as i32;
            let hov = p.hot_handle == side as i32;
            let tm = ui.c(Token::TextMuted);
            ui.draw_line(kc, h, 1.0, alpha(tm, 0.8));
            ui.draw_circle(h, 4.75, surface);
            let col = if on {
                curve
            } else if hov {
                ui.c(Token::Foreground)
            } else {
                ui.c(Token::TextSecondary)
            };
            ui.draw_circle(h, 3.5, col);
        }
    }
    // keys, the selected one on top
    for pass in 0..2 {
        for i in 0..nu {
            let sel = i as i32 == p.sel;
            if sel != (pass == 1) {
                continue;
            }
            let c = vec2(cv_sx(&l, g, k[i].x), cv_sy(&l, g, k[i].y));
            let hv = p.key_hover[i];
            cv_key_dot(ui, c, sel, hv, curve, surface);
            if i as i32 == p.focus_key {
                let fr = ui.c(Token::FocusRing);
                ui.draw_rect_border(
                    rect(c.x - 9.0, c.y - 9.0, 18.0, 18.0),
                    corners(9.0),
                    rgba(0, 0, 0, 0),
                    fr,
                    2.0,
                );
            }
        }
    }
    ui.pop_clip();
}

fn cv_key_id(eid: Id, i: i32) -> Id {
    hash(&i.to_le_bytes(), eid ^ 0xC0E7)
}

fn cv_remove(keys: &mut [CurveKey], n: &mut i32, i: i32) {
    if i < 0 || i >= *n {
        return;
    }
    let (iu, nu) = (i as usize, *n as usize);
    keys.copy_within(iu + 1..nu, iu);
    *n -= 1;
}

#[derive(Default)]
pub struct CurveOpts<'a> {
    /// plotted range; both 0 = 0..1. Keys stay inside it
    pub x_min: f32,
    pub x_max: f32,
    /// both 0 = 0..1; leave room above and below for overshoot
    pub y_min: f32,
    pub y_max: f32,
    /// default fill
    pub width: Size,
    /// plot height, default 220
    pub height: f32,
    /// printf formats for labels and readouts, default from the grid step
    pub x_format: Option<&'a str>,
    pub y_format: Option<&'a str>,
    /// readout names, default "X" and "Y" (e.g. "Time", "Value")
    pub x_label: Option<&'a str>,
    pub y_label: Option<&'a str>,
    /// the selected key or -1, kept by you; None keeps it in the editor
    pub selected: Option<&'a mut i32>,
    /// drags always snap to the grid (otherwise hold Shift)
    pub snap: bool,
    /// a marker at x = playhead
    pub show_playhead: bool,
    pub playhead: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct CurveResult {
    /// a key moved, a handle or mode changed, or a key was added or removed
    pub changed: bool,
    /// index of the key added this frame, or -1
    pub added: i32,
    /// index the removed key had, or -1
    pub removed: i32,
    /// the selected key, or -1
    pub selected: i32,
    /// the pointer is over the plot:
    pub hovered: bool,
    /// the x under it and the curve's value there
    pub hover_x: f32,
    pub hover_y: f32,
}

impl Ctx {
    /// Keyframe editor. `keys` holds the keys (sorted by x), `count` how many
    /// are used, `capacity` how many it may grow to (at most `keys.len()`).
    pub fn curve_editor(
        &mut self,
        id_str: &str,
        keys: &mut [CurveKey],
        count: &mut i32,
        capacity: i32,
        mut o: CurveOpts,
    ) -> CurveResult {
        const MODES: [&str; 4] = ["Smooth", "Free", "Linear", "Step"];
        let mut res = CurveResult {
            changed: false,
            added: -1,
            removed: -1,
            selected: -1,
            hovered: false,
            hover_x: 0.0,
            hover_y: 0.0,
        };
        let mut n = if *count > 0 {
            (*count).min(keys.len() as i32)
        } else {
            0
        };
        let mut capacity = capacity.min(keys.len() as i32);
        if capacity < n {
            capacity = n;
        }
        let mut g = CvRange {
            x0: o.x_min,
            x1: o.x_max,
            y0: o.y_min,
            y1: o.y_max,
        };
        if !g.x0.is_finite() || !g.x1.is_finite() {
            g.x0 = 0.0;
            g.x1 = 0.0;
        }
        if !g.y0.is_finite() || !g.y1.is_finite() {
            g.y0 = 0.0;
            g.y1 = 0.0;
        }
        if !(g.x1 > g.x0) {
            if g.x0 == 0.0 && g.x1 == 0.0 {
                g.x1 = 1.0;
            } else {
                g.x1 = g.x0 + 1.0;
            }
        }
        if !(g.y1 > g.y0) {
            if g.y0 == 0.0 && g.y1 == 0.0 {
                g.y1 = 1.0;
            } else {
                g.y1 = g.y0 + 1.0;
            }
        }
        let xlabel = o.x_label.unwrap_or("X");
        let ylabel = o.y_label.unwrap_or("Y");
        let xname = &xlabel[..display_len(xlabel)]; // for the tooltips
        let yname = &ylabel[..display_len(ylabel)];
        let xrd = cv_readout_decimals(g.x1 - g.x0);
        let yrd = cv_readout_decimals(g.y1 - g.y0);

        let id = self.make_id(id_str);
        let plot_id = id ^ 0x9107C0;
        let tip_id = id ^ 0x7199;
        let hid = [id ^ 0x4A11, id ^ 0x4A12];
        let st = self.st::<CvState>(id ^ 0x5C0E);
        if !st.init {
            st.sel = -1;
            st.init = true;
        }
        let mut selp = o.selected.take();
        let mut sel = match &selp {
            Some(p) => **p,
            None => st.sel,
        };
        if sel < -1 || sel >= n {
            sel = -1;
        }
        let shift = self.mods & MOD_SHIFT != 0;
        let snap = o.snap || shift;
        let rr = self.prev_rect(plot_id);
        let have = rr.w > 0.0 && rr.h > 0.0;
        let l = cv_layout_of(self, rr, &g, o.y_format);
        let (mx, my) = (self.mx, self.my);

        // a key or a handle being dragged
        if have && self.mdown[0] && !self.mpressed[0] {
            for i in 0..n {
                if self.active != cv_key_id(id, i) {
                    continue;
                }
                let mut nx = cv_ux(&l, &g, mx + st.grab_x);
                let mut ny = cv_uy(&l, &g, my + st.grab_y);
                if snap {
                    nx = cv_snap(nx, l.xstep * 0.5);
                    ny = cv_snap(ny, l.ystep * 0.5);
                }
                if cv_place(keys, n, i, &g, nx, ny) {
                    res.changed = true;
                }
                sel = i;
                break;
            }
            for side in 0..2usize {
                if sel < 0 {
                    break;
                }
                if self.active != hid[side] {
                    continue;
                }
                let k = &mut keys[sel as usize];
                let dx = cv_ux(&l, &g, mx + st.grab_x) - k.x;
                let dy = cv_uy(&l, &g, my + st.grab_y) - k.y;
                if side == 0 {
                    k.in_dx = fmin(dx, 0.0);
                    k.in_dy = dy;
                } else {
                    k.out_dx = fmax(dx, 0.0);
                    k.out_dy = dy;
                }
                res.changed = true;
            }
        }

        // keys: press selects and grabs, keys nudge and delete
        let mut remove = -1;
        let mut hot_key = -1;
        let mut active_key = -1;
        let mut focus_key = -1;
        for i in 0..n {
            let iu = i as usize;
            let kid = cv_key_id(id, i);
            let r = self.interact(kid, IF_FOCUSABLE | IF_DRAG);
            if r.pressed && self.mpressed[0] && have {
                sel = i;
                st.grab_x = cv_sx(&l, &g, keys[iu].x) - mx;
                st.grab_y = cv_sy(&l, &g, keys[iu].y) - my;
            }
            if r.hovered || r.active {
                hot_key = i;
                self.set_cursor(if r.active { Cursor::Move } else { Cursor::Hand });
            }
            if r.active {
                active_key = i;
            }
            if r.focus_visible {
                focus_key = i;
                sel = i;
                let fx = (g.x1 - g.x0) * if shift { 0.001 } else { 0.01 };
                let fy = (g.y1 - g.y0) * if shift { 0.001 } else { 0.01 };
                let mut nx = keys[iu].x;
                let mut ny = keys[iu].y;
                if self.key_pressed(Key::Left) {
                    nx -= fx;
                }
                if self.key_pressed(Key::Right) {
                    nx += fx;
                }
                if self.key_pressed(Key::Down) {
                    ny -= fy;
                }
                if self.key_pressed(Key::Up) {
                    ny += fy;
                }
                if (nx != keys[iu].x || ny != keys[iu].y) && cv_place(keys, n, i, &g, nx, ny) {
                    res.changed = true;
                }
            }
            if r.focused && (self.key_pressed(Key::Delete) || self.key_pressed(Key::Backspace)) {
                remove = i;
            }
            if r.hovered && !r.active && self.active == 0 {
                let t = format!(
                    "{} {}, {} {}",
                    xname,
                    cv_fmt(o.x_format, xrd, keys[iu].x),
                    yname,
                    cv_fmt(o.y_format, yrd, keys[iu].y)
                );
                self.tooltip_passive(kid, &t);
            }
        }

        // the selected key's handles; grabbing one makes a computed tangent the key's own
        let mut hot_handle = -1;
        let mut active_handle = -1;
        let mut hpos = [Vec2::default(); 2];
        let mut hshow = [false; 2];
        for side in 0..2usize {
            let hp = if have && sel >= 0 {
                cv_handle_pos(keys, n, sel, side, &l, &g)
            } else {
                None
            };
            hshow[side] = hp.is_some();
            let Some(hp) = hp else { continue };
            hpos[side] = hp;
            let r = self.interact(hid[side], IF_DRAG);
            if r.pressed && self.mpressed[0] {
                if keys[sel as usize].mode != CURVE_FREE {
                    cv_bake(keys, n, sel);
                    res.changed = true;
                }
                st.grab_x = hpos[side].x - mx;
                st.grab_y = hpos[side].y - my;
            }
            if r.hovered || r.active {
                hot_handle = side as i32;
                self.set_cursor(if r.active { Cursor::Move } else { Cursor::Hand });
            }
            if r.active {
                active_handle = side as i32;
            }
        }

        // empty space: a click clears the selection, a double click adds a key
        let br = self.interact(plot_id, 0);
        let pr = l.plot;
        let inside = have
            && mx >= pr.x - 6.0
            && mx <= pr.x + pr.w + 6.0
            && my >= pr.y - 6.0
            && my <= pr.y + pr.h + 6.0;
        if br.pressed && self.mpressed[0] {
            sel = -1;
            if br.double_clicked && inside && n < capacity {
                let mut x = clampf(cv_ux(&l, &g, mx), g.x0, g.x1);
                let mut y = cv_uy(&l, &g, my);
                let on = if n > 0 { curve_eval(keys, n, x) } else { y };
                if n > 0 && (cv_sy(&l, &g, on) - my).abs() <= CV_NEAR {
                    y = on;
                } else if snap {
                    x = cv_snap(x, l.xstep * 0.5);
                    y = cv_snap(y, l.ystep * 0.5);
                }
                x = clampf(x, g.x0, g.x1);
                y = clampf(y, g.y0, g.y1);
                let mut j = 0usize;
                while (j as i32) < n && keys[j].x <= x {
                    j += 1;
                }
                keys.copy_within(j..n as usize, j + 1);
                let mut nk = CurveKey::default();
                nk.x = x;
                nk.y = y;
                // inside a stepped or straight run the new key keeps that shape
                nk.mode = if j > 0 && !cv_bezier_mode(keys[j - 1].mode) {
                    keys[j - 1].mode
                } else {
                    CURVE_SMOOTH
                };
                keys[j] = nk;
                n += 1;
                *count = n;
                sel = j as i32;
                res.added = j as i32;
                res.changed = true;
                self.focus = cv_key_id(id, j as i32);
                self.focus_visible = false;
            }
        }
        // the value under the pointer
        if have
            && self.hot == plot_id
            && self.active == 0
            && n > 0
            && mx >= pr.x
            && mx <= pr.x + pr.w
            && my >= rr.y
            && my <= rr.y + rr.h
        {
            res.hovered = true;
            res.hover_x = cv_ux(&l, &g, mx);
            res.hover_y = curve_eval(keys, n, res.hover_x);
        }

        // ---- build ----
        let outer = self.node_new(id);
        {
            let (surf, bc, rad) = (
                self.c(Token::Surface),
                self.c(Token::Border),
                self.theme.radius_panel,
            );
            let on = self.node(outer);
            on.w = if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            };
            on.bg = surf;
            on.border = 1.0;
            on.border_color = bc;
            on.radius = corners(rad);
            on.flags |= NF_CLIP;
            on.gap = 0.0;
        }
        self.open(outer);
        self.push_id(id_str);
        let pn = self.node_new(plot_id);
        self.node(pn).w = FILL;
        self.node(pn).h = px(if o.height > 0.0 { o.height } else { CV_PLOT_H });
        self.mark_interactive(pn, 0);
        let mut key_hover = Vec::with_capacity(n as usize);
        for i in 0..n {
            let hv = self.st::<f32>(cv_key_id(id, i) ^ 0x40);
            key_hover.push(self.tween(hv, if i == hot_key { 1.0 } else { 0.0 }, T_HOVER));
        }
        let pp = CvPaint {
            keys: keys[..n as usize].to_vec(),
            g,
            yfmt: o.y_format.map(|s| s.to_string()),
            xfmt: o.x_format.map(|s| s.to_string()),
            sel,
            focus_key,
            hot_key,
            active_key,
            hot_handle,
            active_handle,
            hover: res.hovered,
            hx: res.hover_x,
            hy: res.hover_y,
            playhead: o.show_playhead,
            px: o.playhead,
            key_hover,
            curve: cv_accent(self),
        };
        self.node(pn).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            paint_curve(ui, k, &pp)
        }));
        self.open(pn);
        if have {
            // hit areas, placed with the last frame's layout like every hit
            for i in 0..n {
                let k = keys[i as usize];
                let kx = cv_sx(&l, &g, k.x);
                let ky = cv_sy(&l, &g, k.y);
                let a = self.absolute(
                    cv_key_id(id, i),
                    kx - rr.x - CV_KEY_HIT * 0.5,
                    ky - rr.y - CV_KEY_HIT * 0.5,
                    CV_KEY_HIT,
                    CV_KEY_HIT,
                );
                self.mark_interactive(a, IF_FOCUSABLE);
                self.node(a).radius = corners(CV_KEY_HIT * 0.5);
            }
            for side in 0..2usize {
                if !hshow[side] || res.added >= 0 {
                    continue;
                }
                let a = self.absolute(
                    hid[side],
                    hpos[side].x - rr.x - CV_HANDLE_HIT * 0.5,
                    hpos[side].y - rr.y - CV_HANDLE_HIT * 0.5,
                    CV_HANDLE_HIT,
                    CV_HANDLE_HIT,
                );
                self.mark_interactive(a, 0);
            }
            if res.hovered {
                let tx = cv_sx(&l, &g, res.hover_x);
                let ty = cv_sy(&l, &g, res.hover_y);
                self.absolute(tip_id, tx - rr.x - 1.0, ty - rr.y - 4.0, 2.0, 2.0);
                let t = format!(
                    "{} {}, {} {}",
                    xname,
                    cv_fmt(o.x_format, xrd, res.hover_x),
                    yname,
                    cv_fmt(o.y_format, yrd, res.hover_y)
                );
                self.tooltip_passive(tip_id, &t);
            }
        }
        self.close(); // plot

        // the selected key's mode and exact position
        let line = self.leaf(0, FILL, px(1.0));
        let bs = self.c(Token::BorderSubtle);
        self.node(line).bg = bs;
        let orr = self.prev_rect(id);
        let narrow = orr.w > 0.0 && orr.w < CV_NARROW;
        let tiny = orr.w > 0.0 && orr.w < CV_TINY; // the two fields stack rather than cut their labels
        let foot = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.curve_field, Pad::NONE, None);
            let fnode = self.node(foot);
            fnode.w = FILL;
            fnode.pad[0] = 10.0;
            fnode.pad[2] = 10.0;
            fnode.pad[1] = 12.0;
            fnode.pad[3] = 12.0;
            pt.apply(&mut fnode.pad);
            fnode.gap = 8.0;
            fnode.dir = if narrow {
                Dir::Column as u8
            } else {
                Dir::Row as u8
            };
            fnode.align = if narrow {
                Align::Stretch as u8
            } else {
                Align::Center as u8
            };
            fnode.min_h = (if tiny {
                36.0 * 3.0 + 16.0
            } else if narrow {
                36.0 * 2.0 + 8.0
            } else {
                36.0
            }) + 20.0;
            fnode.justify = if narrow {
                Justify::Center as u8
            } else {
                Justify::Start as u8
            }; // the hint sits left, centered vertically
        }
        self.open(foot);
        if sel >= 0 && sel < n {
            let su = sel as usize;
            let mut mode = if keys[su].mode <= CURVE_STEP {
                keys[su].mode as i32
            } else {
                CURVE_SMOOTH as i32
            };
            let xfmt = match o.x_format {
                Some(f) => f.to_string(),
                None => format!("%.{}f", xrd),
            };
            let yfmt = match o.y_format {
                Some(f) => f.to_string(),
                None => format!("%.{}f", yrd),
            };
            let xf = |v: f32| cfmt(&xfmt, v as f64);
            let yf = |v: f32| cfmt(&yfmt, v as f64);
            let so = SelectOpts {
                width: if narrow { grow(1.0) } else { px(128.0) },
                ..Default::default()
            };
            let xo = ScrubOpts {
                width: if narrow { grow(1.0) } else { px(132.0) },
                step: (g.x1 - g.x0) / 100.0,
                format: Some(&xf),
                ..Default::default()
            };
            let yo = ScrubOpts {
                width: if narrow { grow(1.0) } else { px(132.0) },
                step: (g.y1 - g.y0) / 100.0,
                format: Some(&yf),
                ..Default::default()
            };
            let bo = ButtonOpts {
                variant: ButtonVariant::Ghost,
                tooltip: Some("Remove key"),
                disabled: n <= 2,
                ..Default::default()
            };
            let mut vx = keys[su].x;
            let mut vy = keys[su].y;
            let mut del = false;
            if narrow {
                let row1 = self.node_new(0);
                let rn = self.node(row1);
                rn.dir = Dir::Row as u8;
                rn.gap = 8.0;
                rn.align = Align::Center as u8;
                self.open(row1);
            }
            if self.select("##mode", &MODES, &mut mode, so) {
                if mode == CURVE_FREE as i32 && keys[su].mode != CURVE_FREE {
                    cv_bake(keys, n, sel);
                }
                keys[su].mode = mode as u8;
                res.changed = true;
            }
            if narrow {
                del = self.icon_button(crate::icons::TRASH_2, bo);
                self.close();
                let row2 = self.node_new(0);
                let rn = self.node(row2);
                rn.dir = if tiny {
                    Dir::Column as u8
                } else {
                    Dir::Row as u8
                };
                rn.gap = 8.0;
                self.open(row2);
            }
            let cx = self.scrub(&format!("{}##cv-x", xlabel), &mut vx, g.x0, g.x1, xo);
            let cy = self.scrub(&format!("{}##cv-y", ylabel), &mut vy, g.y0, g.y1, yo);
            if (cx || cy) && cv_place(keys, n, sel, &g, vx, vy) {
                res.changed = true;
            }
            if narrow {
                self.close();
            } else {
                self.spacer();
                del = self.icon_button(crate::icons::TRASH_2, bo);
            }
            if del {
                remove = sel;
            }
        } else {
            let fs = self.fsz(self.theme.text_sm);
            let tm = self.c(Token::TextMuted);
            let msg: &[u8] = if n < capacity {
                b"Double-click the plot to add a key, or select one to edit it."
            } else {
                b"Select a key to edit it."
            };
            let t = self.text_node(msg, FONT_BODY, fs, tm, true);
            self.node(t).line_height = 1.4;
        }
        self.close(); // footer
        self.pop_id();
        self.close(); // outer

        if remove >= 0 && remove < n && n > 2 {
            cv_remove(keys, &mut n, remove);
            *count = n;
            res.removed = remove;
            res.changed = true;
            sel = remove.min(n - 1);
            if self.focus == cv_key_id(id, remove) || self.focus == 0 {
                self.focus = cv_key_id(id, sel);
            }
        }
        match selp.as_mut() {
            Some(p) => **p = sel,
            None => st.sel = sel,
        }
        res.selected = sel;
        self.last_id = id;
        res
    }
}

// ===========================================================================
// Gradient
// ===========================================================================

/// A color stop at `pos` (0..1).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GradientStop {
    pub pos: f32,
    pub color: Color,
}

fn gr_lerp8(a: u8, b: u8, t: f32) -> u8 {
    let v = a as f32 + (b as f32 - a as f32) * t;
    clampf(v + 0.5, 0.0, 255.0) as u8
}

/// The color at t: exactly what the ramp shows (each channel, alpha too,
/// interpolated in sRGB between the stops on either side; the end colors
/// continue past the first and last stop).
pub fn gradient_eval(s: &[GradientStop], n: i32, t: f32) -> Color {
    let n = n.min(s.len() as i32);
    if n <= 0 {
        return Color {
            r: 0,
            g: 0,
            b: 0,
            a: 0,
        };
    }
    // the stops on either side of t (works on unsorted stops too)
    let (mut lo, mut hi) = (-1i32, -1i32);
    for i in 0..n {
        let iu = i as usize;
        if s[iu].pos <= t && (lo < 0 || s[iu].pos > s[lo as usize].pos) {
            lo = i;
        }
        if s[iu].pos >= t && (hi < 0 || s[iu].pos < s[hi as usize].pos) {
            hi = i;
        }
    }
    if lo < 0 && hi < 0 {
        return s[0].color; // NaN
    }
    if lo < 0 {
        return s[hi as usize].color;
    }
    if hi < 0 {
        return s[lo as usize].color;
    }
    let (lo, hi) = (lo as usize, hi as usize);
    let span = s[hi].pos - s[lo].pos;
    if !(span > 0.0) {
        return s[lo].color;
    }
    let f = (t - s[lo].pos) / span;
    let (a, b) = (s[lo].color, s[hi].color);
    Color {
        r: gr_lerp8(a.r, b.r, f),
        g: gr_lerp8(a.g, b.g, f),
        b: gr_lerp8(a.b, b.b, f),
        a: gr_lerp8(a.a, b.a, f),
    }
}

const GR_RAMP_H: f32 = 28.0;
const GR_TRACK_H: f32 = 26.0;
const GR_HIT_W: f32 = 22.0;
const GR_PAD: f32 = 9.0; // room for a stop marker past each end of the ramp
const GR_AWAY: f32 = 32.0; // dragged this far off the ramp, a stop is removed on release
const GR_NARROW: f32 = 440.0;

#[derive(Default)]
struct GrState {
    sel: i32,
    grab: f32,
    pending: bool,
    init: bool,
}

fn gr_stop_id(eid: Id, i: i32) -> Id {
    hash(&i.to_le_bytes(), eid ^ 0x6A57)
}

/// After stop i moved, slides it to its sorted place; returns its new index.
fn gr_resort(s: &mut [GradientStop], n: i32, mut i: i32) -> i32 {
    while i > 0 && s[i as usize - 1].pos > s[i as usize].pos {
        s.swap(i as usize - 1, i as usize);
        i -= 1;
    }
    while i < n - 1 && s[i as usize + 1].pos < s[i as usize].pos {
        s.swap(i as usize + 1, i as usize);
        i += 1;
    }
    i
}

/// A checkerboard inside a rounded rectangle: cells are cut to the shape's
/// two bands, so nothing shows past the rounded corners.
fn gr_checker(ui: &mut Ctx, r: Rect, rad: f32, cell: f32, light: Color, dark: Color) {
    ui.draw_rect(r, corners(rad), light);
    let band = [
        rect(r.x + rad, r.y, r.w - 2.0 * rad, r.h),
        rect(r.x, r.y + rad, r.w, r.h - 2.0 * rad),
    ];
    let cols = (r.w / cell).ceil() as i32;
    let rows = (r.h / cell).ceil() as i32;
    for y in 0..rows {
        let mut x = y & 1;
        while x < cols {
            let c = rect(r.x + x as f32 * cell, r.y + y as f32 * cell, cell, cell);
            let c = rect_intersect(c, r);
            for b in band.iter() {
                let q = rect_intersect(c, *b);
                if q.w > 0.0 && q.h > 0.0 {
                    ui.draw_rect(q, corners(0.0), dark);
                }
            }
            x += 2;
        }
    }
}

struct GrRampPaint {
    stops: Vec<GradientStop>,
    light: Color,
    dark: Color,
    edge: Color,
    alpha: bool,
}

/// The ramp: vertical strips between the stops and along the rounded ends,
/// each strip's edges colored by gradient_eval.
fn paint_gradient_ramp(ui: &mut Ctx, ni: usize, p: &GrRampPaint) {
    let r = ui.nodes[ni].rect;
    let n = p.stops.len() as i32;
    if r.w < 4.0 || n <= 0 {
        return;
    }
    let rad = fmin(8.0, r.h * 0.5);
    if p.alpha {
        gr_checker(ui, r, rad, 7.0, p.light, p.dark);
    }
    const ARC: i32 = 8;
    let mut xs: Vec<f32> = Vec::with_capacity((2 * (ARC + 1) + n + 2) as usize);
    for k in 0..=ARC {
        let a = k as f32 / ARC as f32 * PI * 0.5;
        let e = rad * (1.0 - (a as f64).cos() as f32);
        xs.push(r.x + e);
        xs.push(r.x + r.w - e);
    }
    for st in p.stops.iter() {
        xs.push(r.x + clampf(st.pos, 0.0, 1.0) * r.w);
    }
    let m = xs.len();
    for a in 1..m {
        // insertion sort: a few dozen values
        let v = xs[a];
        let mut b = a as i32 - 1;
        while b >= 0 && xs[b as usize] > v {
            xs[b as usize + 1] = xs[b as usize];
            b -= 1;
        }
        xs[(b + 1) as usize] = v;
    }
    let mut v: Vec<CVert> = Vec::with_capacity(m * 2);
    let mut idx: Vec<u32> = Vec::with_capacity(m * 6);
    for k in 0..m {
        let x = xs[k];
        if k > 0 && x - xs[k - 1] < 1e-3 {
            continue;
        }
        let dl = r.x + rad - x;
        let dr = x - (r.x + r.w - rad);
        let mut dd = fmax(dl, dr);
        let mut h = 0.0f32;
        if dd > 0.0 {
            dd = fmin(dd, rad);
            h = rad - fmax(0.0, rad * rad - dd * dd).sqrt();
        }
        let c = gradient_eval(&p.stops, n, (x - r.x) / r.w);
        if v.len() >= 2 {
            let a = v.len() as u32 - 2;
            idx.extend_from_slice(&[a, a + 2, a + 3, a, a + 3, a + 1]);
        }
        v.push(CVert { x, y: r.y + h, c });
        v.push(CVert {
            x,
            y: r.y + r.h - h,
            c,
        });
    }
    if !idx.is_empty() {
        ui.draw_triangles(&v, &idx);
    }
    ui.draw_rect_border(r, corners(rad), rgba(0, 0, 0, 0), p.edge, 1.0);
}

struct GrTrackPaint {
    stops: Vec<GradientStop>,
    sel: i32,
    focus: i32,
    hot: i32,
    pending: i32,
    pending_dy: f32,
    light: Color,
    dark: Color,
    ring: Color,
    ring_on: Color,
    surface: Color,
    edge: Color,
}

fn paint_gradient_track(ui: &mut Ctx, ni: usize, p: &GrTrackPaint) {
    let r = ui.nodes[ni].rect;
    let n = p.stops.len();
    for pass in 0..2 {
        for i in 0..n {
            let sel = i as i32 == p.sel;
            if sel != (pass == 1) {
                continue;
            }
            let cx = (r.x + clampf(p.stops[i].pos, 0.0, 1.0) * r.w).round();
            let lift = i as i32 == p.pending;
            if lift {
                ui.push_xform(1.0, 0.0, 0.0, 0.4, 0.0, p.pending_dy);
            }
            let ring = if sel {
                p.ring_on
            } else if i as i32 == p.hot {
                ui.control_edge(1.0)
            } else {
                p.ring
            };
            let tri = [
                vec2(cx, r.y + 1.0),
                vec2(cx + 5.0, r.y + 7.0),
                vec2(cx - 5.0, r.y + 7.0),
            ];
            ui.draw_polygon(&tri, ring);
            let body = rect(cx - 8.0, r.y + 6.0, 16.0, 16.0);
            ui.draw_rect_border(
                body,
                corners(5.0),
                p.surface,
                ring,
                if sel { 2.0 } else { 1.0 },
            );
            let sw = rect_inset(body, 3.0);
            let c = p.stops[i].color;
            if c.a < 255 {
                ui.draw_rect(sw, corners(2.5), p.light);
                ui.draw_rect(
                    rect(sw.x + sw.w * 0.5, sw.y, sw.w * 0.5, sw.h * 0.5),
                    Corners {
                        tl: 0.0,
                        tr: 2.5,
                        br: 0.0,
                        bl: 0.0,
                    },
                    p.dark,
                );
                ui.draw_rect(
                    rect(sw.x, sw.y + sw.h * 0.5, sw.w * 0.5, sw.h * 0.5),
                    Corners {
                        tl: 0.0,
                        tr: 0.0,
                        br: 0.0,
                        bl: 2.5,
                    },
                    p.dark,
                );
            }
            ui.draw_rect_border(sw, corners(2.5), c, p.edge, 1.0);
            if i as i32 == p.focus {
                let fr = ui.c(Token::FocusRing);
                ui.draw_rect_border(
                    rect_inset(body, -3.0),
                    corners(8.0),
                    rgba(0, 0, 0, 0),
                    fr,
                    2.0,
                );
            }
            if lift {
                ui.pop_xform();
            }
        }
    }
}

#[derive(Default)]
pub struct GradientOpts<'a> {
    /// default fill
    pub width: Size,
    /// ramp height, default 28
    pub height: f32,
    /// the selected stop, kept by you; None keeps it in the editor
    pub selected: Option<&'a mut i32>,
}

#[derive(Clone, Copy, Debug)]
pub struct GradientResult {
    /// a stop moved, changed color, or was added or removed
    pub changed: bool,
    /// index of the stop added this frame, or -1
    pub added: i32,
    /// index the removed stop had, or -1
    pub removed: i32,
    /// the selected stop
    pub selected: i32,
}

impl Ctx {
    /// Color ramp editor over a checkerboard with the stops underneath.
    /// `stops` holds the stops (kept sorted), `count` how many are used,
    /// `capacity` how many it may grow to (at most `stops.len()`).
    pub fn gradient_editor(
        &mut self,
        id_str: &str,
        stops: &mut [GradientStop],
        count: &mut i32,
        capacity: i32,
        mut o: GradientOpts,
    ) -> GradientResult {
        let mut res = GradientResult {
            changed: false,
            added: -1,
            removed: -1,
            selected: 0,
        };
        let mut n = if *count > 0 {
            (*count).min(stops.len() as i32)
        } else {
            0
        };
        let mut capacity = capacity.min(stops.len() as i32);
        if capacity < n {
            capacity = n;
        }
        let id = self.make_id(id_str);
        let ramp_id = id ^ 0x7A3B;
        let track_id = id ^ 0x7AC4;
        let st = self.st::<GrState>(id ^ 0x6E5D);
        if !st.init {
            st.sel = 0;
            st.init = true;
        }
        let mut selp = o.selected.take();
        let mut sel = match &selp {
            Some(p) => **p,
            None => st.sel,
        };
        if sel < 0 || sel >= n {
            sel = if n > 0 { 0 } else { -1 };
        }
        let shift = self.mods & MOD_SHIFT != 0;
        let rr = self.prev_rect(ramp_id);
        let tr_rect = self.prev_rect(track_id);
        let have = rr.w > 0.0 && tr_rect.w > 0.0;
        let (mx, my) = (self.mx, self.my);
        let mut open_picker = false;
        let mut remove = -1;
        let mut pending = -1;
        let mut pending_dy = 0.0f32;

        // the stop being dragged; it may pass its neighbours (the array stays
        // sorted and the drag, focus and selection follow it)
        let mut i = 0;
        while i < n && have {
            let sid = gr_stop_id(id, i);
            if self.active != sid {
                i += 1;
                continue;
            }
            if self.mdown[0] && !self.mpressed[0] {
                let away = n > 2 && (my > tr_rect.y + tr_rect.h + GR_AWAY || my < rr.y - GR_AWAY);
                st.pending = away;
                if away {
                    pending = i;
                    pending_dy = my - (tr_rect.y + tr_rect.h * 0.5);
                } else {
                    let pos = clampf((mx - st.grab - rr.x) / rr.w, 0.0, 1.0);
                    if pos != stops[i as usize].pos {
                        stops[i as usize].pos = pos;
                        res.changed = true;
                        let j = gr_resort(stops, n, i);
                        if j != i {
                            self.active = gr_stop_id(id, j);
                            if self.focus == sid {
                                self.focus = self.active;
                            }
                        }
                        sel = j;
                    }
                }
            } else if self.mreleased[0] {
                if st.pending && n > 2 {
                    remove = i;
                }
                st.pending = false;
            }
            break;
        }

        // stops: press selects and grabs, a double click opens the picker
        let mut hot = -1;
        let mut focus = -1;
        let mut nudge = -1;
        let mut nudge_d = 0.0f32;
        for i in 0..n {
            let r = self.interact(gr_stop_id(id, i), IF_FOCUSABLE | IF_DRAG);
            if r.pressed && self.mpressed[0] && have {
                sel = i;
                st.grab = mx - (rr.x + stops[i as usize].pos * rr.w);
                st.pending = false;
                if r.double_clicked {
                    open_picker = true;
                }
            }
            if r.hovered || r.active {
                hot = i;
                self.set_cursor(if r.active { Cursor::Move } else { Cursor::Hand });
            }
            if r.focus_visible {
                focus = i;
                sel = i;
                let step = if shift { 0.001 } else { 0.01 };
                if self.key_pressed(Key::Left) {
                    nudge = i;
                    nudge_d -= step;
                }
                if self.key_pressed(Key::Right) {
                    nudge = i;
                    nudge_d += step;
                }
                if r.keyboard_activate {
                    open_picker = true;
                }
            }
            if r.focused && (self.key_pressed(Key::Delete) || self.key_pressed(Key::Backspace)) {
                remove = i;
            }
        }
        if nudge >= 0 {
            let pos = clampf(stops[nudge as usize].pos + nudge_d, 0.0, 1.0);
            if pos != stops[nudge as usize].pos {
                let was = gr_stop_id(id, nudge);
                stops[nudge as usize].pos = pos;
                res.changed = true;
                let j = gr_resort(stops, n, nudge);
                if self.focus == was {
                    self.focus = gr_stop_id(id, j);
                }
                sel = j;
                focus = j;
            }
        }
        // the ramp and the empty track: a press adds a stop there and drags it
        let rri = self.interact(ramp_id, IF_DRAG);
        let tri = self.interact(track_id, IF_DRAG);
        if (rri.hovered || tri.hovered) && n < capacity {
            self.set_cursor(Cursor::Hand);
        }
        if (rri.pressed || tri.pressed) && self.mpressed[0] && have && n < capacity && remove < 0 {
            let pos = clampf((mx - rr.x) / rr.w, 0.0, 1.0);
            let ns = GradientStop {
                pos,
                color: gradient_eval(stops, n, pos),
            };
            let mut j = 0usize;
            while (j as i32) < n && stops[j].pos <= pos {
                j += 1;
            }
            stops.copy_within(j..n as usize, j + 1);
            stops[j] = ns;
            n += 1;
            *count = n;
            sel = j as i32;
            res.added = j as i32;
            res.changed = true;
            self.active = gr_stop_id(id, j as i32);
            self.focus = self.active;
            self.focus_visible = false;
            st.grab = 0.0;
            st.pending = false;
        }

        // ---- build ----
        let any_alpha = stops[..n as usize].iter().any(|s| s.color.a < 255);
        let dark = self.mode == ThemeMode::Dark;
        let surf = self.c(Token::Surface);
        let fg = self.c(Token::Foreground);
        let light = surf;
        let darkc = mix(surf, fg, if dark { 0.16 } else { 0.1 });
        let edge = alpha(fg, if dark { 0.16 } else { 0.12 });
        let copy: Vec<GradientStop> = stops[..n as usize].to_vec();

        let outer = self.node_new(id);
        {
            let on = self.node(outer);
            on.w = if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            };
            on.gap = 0.0;
        }
        self.open(outer);
        self.push_id(id_str);
        let bars = self.node_new(0); // the ramp and the track, inset so the end markers fit
        {
            let pt = self.tune(self.theme.pads.gradient_field, Pad::NONE, None);
            let bn = self.node(bars);
            bn.w = FILL;
            bn.pad[1] = GR_PAD;
            bn.pad[3] = GR_PAD;
            pt.apply(&mut bn.pad);
            bn.gap = 0.0;
        }
        self.open(bars);
        let ramp = self.leaf(
            ramp_id,
            FILL,
            px(if o.height > 0.0 { o.height } else { GR_RAMP_H }),
        );
        self.mark_interactive(ramp, 0);
        let rp = GrRampPaint {
            stops: copy.clone(),
            light,
            dark: darkc,
            edge,
            alpha: any_alpha,
        };
        self.node(ramp).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            paint_gradient_ramp(ui, k, &rp)
        }));
        let track = self.node_new(track_id);
        self.node(track).w = FILL;
        self.node(track).h = px(GR_TRACK_H);
        self.mark_interactive(track, 0);
        let tp = GrTrackPaint {
            stops: copy,
            sel,
            focus,
            hot,
            pending,
            pending_dy,
            light,
            dark: darkc,
            edge,
            ring: self.c(Token::BorderStrong),
            ring_on: cv_accent(self),
            surface: surf,
        };
        self.node(track).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            paint_gradient_track(ui, k, &tp)
        }));
        self.open(track);
        if have {
            for i in 0..n {
                let cx = rr.x + stops[i as usize].pos * rr.w;
                let a = self.absolute(
                    gr_stop_id(id, i),
                    cx - tr_rect.x - GR_HIT_W * 0.5,
                    0.0,
                    GR_HIT_W,
                    GR_TRACK_H,
                );
                self.mark_interactive(a, IF_FOCUSABLE);
            }
        }
        self.close(); // track
        self.close(); // bars

        // the selected stop: color (the picker), location, opacity
        let orr = self.prev_rect(id);
        let narrow = orr.w > 0.0 && orr.w < GR_NARROW;
        let tiny = orr.w > 0.0 && orr.w < CV_TINY;
        let row = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.gradient_row, Pad::NONE, None);
            let rn = self.node(row);
            rn.w = FILL;
            rn.dir = if narrow {
                Dir::Column as u8
            } else {
                Dir::Row as u8
            };
            rn.align = if narrow {
                Align::Stretch as u8
            } else {
                Align::Center as u8
            };
            rn.gap = 8.0;
            rn.pad[0] = 6.0;
            pt.apply(&mut rn.pad);
        }
        self.open(row);
        if sel >= 0 && sel < n {
            let mut su = sel as usize;
            let cid = self.make_id("##color");
            if open_picker {
                self.color_picker_open(cid, stops[su].color);
            }
            if narrow {
                let line1 = self.node_new(0);
                let ln = self.node(line1);
                ln.dir = Dir::Row as u8;
                ln.gap = 8.0;
                ln.align = Align::Center as u8;
                self.open(line1);
            }
            let mut c = stops[su].color;
            let alpha_v = c.a;
            if self.color_picker("##color", &mut c) {
                c.a = alpha_v; // the picker edits the color; opacity has its own field
                if c != stops[su].color {
                    stops[su].color = c;
                    res.changed = true;
                }
            }
            let cur = self.current();
            let pk = self.nodes[cur as usize].last;
            if narrow && pk >= 0 && self.nodes[pk as usize].id == cid {
                self.nodes[pk as usize].w = grow(1.0);
            }
            let bo = ButtonOpts {
                variant: ButtonVariant::Ghost,
                tooltip: Some("Remove stop"),
                disabled: n <= 2,
                ..Default::default()
            };
            let mut del = false;
            if narrow {
                del = self.icon_button(crate::icons::TRASH_2, bo);
                self.close();
                let line2 = self.node_new(0);
                let ln = self.node(line2);
                ln.dir = if tiny {
                    Dir::Column as u8
                } else {
                    Dir::Row as u8
                };
                ln.gap = 8.0;
                self.open(line2);
            }
            let pf = |v: f32| cfmt("%.0f", v as f64);
            let lo = ScrubOpts {
                step: 1.0,
                format: Some(&pf),
                suffix: Some("%"),
                width: if narrow { grow(1.0) } else { px(140.0) },
                ..Default::default()
            };
            let ao = lo;
            let mut loc = stops[su].pos * 100.0;
            let mut op = stops[su].color.a as f32 * (100.0 / 255.0);
            if self.scrub("Location", &mut loc, 0.0, 100.0, lo) {
                stops[su].pos = clampf(loc / 100.0, 0.0, 1.0);
                res.changed = true;
                let was = sel;
                sel = gr_resort(stops, n, sel);
                if sel != was && self.focus == gr_stop_id(id, was) {
                    self.focus = gr_stop_id(id, sel);
                }
                su = sel as usize;
            }
            if self.scrub("Opacity", &mut op, 0.0, 100.0, ao) {
                stops[su].color.a = clampf(op * 2.55 + 0.5, 0.0, 255.0) as u8;
                res.changed = true;
            }
            if narrow {
                self.close();
            } else {
                self.spacer();
                del = self.icon_button(crate::icons::TRASH_2, bo);
            }
            if del {
                remove = sel;
            }
        }
        self.close(); // row
        self.pop_id();
        self.close(); // outer

        if remove >= 0 && remove < n && n > 2 {
            let (ru, nu) = (remove as usize, n as usize);
            stops.copy_within(ru + 1..nu, ru);
            n -= 1;
            *count = n;
            res.removed = remove;
            res.changed = true;
            sel = remove.min(n - 1);
            if self.focus == gr_stop_id(id, remove) {
                self.focus = gr_stop_id(id, sel);
            }
        }
        match selp.as_mut() {
            Some(p) => **p = sel,
            None => st.sel = sel,
        }
        res.selected = sel;
        self.last_id = id;
        res
    }
}
