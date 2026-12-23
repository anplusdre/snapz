//! Flame graph / profiler timeline. Time runs left to right
//! and call depth top to bottom; the caller owns the spans, the view and the
//! selection.
//!
//! Spans are sorted by depth, then start, and spans of one depth do not
//! overlap, so within a row both starts and ends ascend. Every lookup is a
//! binary search on that order. Spans thinner than a pixel are merged into
//! neutral runs.
use crate::ctx::*;
use crate::layout::*;
use crate::theme::{alpha, legible, mix};
use crate::widgets::ScrollState;
use crate::*;
use std::rc::Rc;

const FL_RULER: f32 = 24.0; // time ruler along the top
const FL_ROW: f32 = 20.0; // default row height (bars are a point shorter)
const FL_PADX: f32 = 8.0; // time axis inset from the panel edge
const FL_PADY: f32 = 4.0; // rows below the ruler, and below the last row
const FL_DRAG: f32 = 3.0; // travel before a press becomes a pan
const FL_LABEL: f32 = 40.0; // narrowest bar that gets a label
const FL_RAD: f32 = 3.0;

const FL_IDLE: i32 = 0;
const FL_PRESS: i32 = 1;
const FL_PAN: i32 = 2;
const FL_SPAN: u8 = 0;
const FL_HOVER: u8 = 1;
const FL_RUN: u8 = 2;

/// One recorded span. Sort the array with `flame_sort` before use.
#[derive(Clone, Copy, Debug, Default)]
pub struct FlameSpan<'a> {
    pub name: &'a str,
    /// seconds, end >= start
    pub start: f64,
    pub end: f64,
    /// row, 0 = top
    pub depth: i32,
    /// 0: hashed from name
    pub color_key: u32,
}

/// Visible time range (end <= start fits every span) and vertical scroll.
#[derive(Clone, Copy, Debug, Default)]
pub struct FlameView {
    pub start: f64,
    pub end: f64,
    pub scroll: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FlameOpts {
    /// default fill
    pub width: Size,
    /// default: fits the rows (up to 360)
    pub height: f32,
    /// default 20
    pub row_height: f32,
    /// deepest zoom in seconds, default 1e-8
    pub min_range: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct FlameResult {
    pub selection_changed: bool,
    pub view_changed: bool,
    pub hovered: i32,
    pub zoomed: i32,
}

#[derive(Default)]
struct FlState {
    mode: i32,
    press_x: f32,
    press_y: f32,
    last_x: f32,
    last_y: f32,
    press_hit: i32,
    press_double: bool,
    anim: Spring,
    anim_on: bool,
    a0: f64,
    a1: f64,
    b0: f64,
    b1: f64,
    focus: f32,
    own_view: FlameView,
    own_sel: i32,
    init: bool,
    // geometry of the latest paint, for flame_span_rect
    valid: bool,
    plot_x: f32,
    plot_w: f32,
    body_y: f32,
    row_h: f32,
    scroll: f32,
    body: Rect,
    t0: f64,
    t1: f64,
}

#[derive(Clone, Default)]
struct FlItem {
    s: f64,
    e: f64,
    row: i32,
    kind: u8,
    fill: Color,
    fg: Color,
    label: String,
}

struct FlPaint {
    st: *mut FlState,
    sid: Id,
    items: Vec<FlItem>,
    sel: Option<FlItem>,
    t0: f64,
    t1: f64,
    origin: f64,
    row_h: f32,
    scroll: f32,
    content_h: f32,
    focus: f32,
    empty: bool,
}

#[inline]
fn mn(a: f32, b: f32) -> f32 {
    if a < b {
        a
    } else {
        b
    }
}
#[inline]
fn mx(a: f32, b: f32) -> f32 {
    if a > b {
        a
    } else {
        b
    }
}
#[inline]
fn mnd(a: f64, b: f64) -> f64 {
    if a < b {
        a
    } else {
        b
    }
}
#[inline]
fn mxd(a: f64, b: f64) -> f64 {
    if a > b {
        a
    } else {
        b
    }
}

// ---- searches over the sorted spans ----

fn fl_depth_lb(s: &[FlameSpan], d: i32) -> usize {
    // first index with depth >= d
    let (mut lo, mut hi) = (0usize, s.len());
    while lo < hi {
        let m = lo + (hi - lo) / 2;
        if s[m].depth < d {
            lo = m + 1;
        } else {
            hi = m;
        }
    }
    lo
}
fn fl_end_gt(s: &[FlameSpan], mut lo: usize, mut hi: usize, t: f64) -> usize {
    // first in [lo, hi) with end > t
    while lo < hi {
        let m = lo + (hi - lo) / 2;
        if s[m].end <= t {
            lo = m + 1;
        } else {
            hi = m;
        }
    }
    lo
}
fn fl_start_le(s: &[FlameSpan], lo: usize, hi: usize, t: f64) -> i32 {
    // last in [lo, hi) with start <= t, or lo - 1
    let (mut a, mut b) = (lo, hi);
    while a < b {
        let m = a + (b - a) / 2;
        if s[m].start <= t {
            a = m + 1;
        } else {
            b = m;
        }
    }
    a as i32 - 1
}
fn fl_row(s: &[FlameSpan], d: i32) -> (usize, usize) {
    (fl_depth_lb(s, d), fl_depth_lb(s, d + 1))
}

fn fl_parent(s: &[FlameSpan], i: i32) -> i32 {
    let n = s.len() as i32;
    if i < 0 || i >= n || s[i as usize].depth <= 0 {
        return -1;
    }
    let sp = &s[i as usize];
    let (lo, hi) = fl_row(s, sp.depth - 1);
    let k = fl_start_le(s, lo, hi, sp.start);
    if k >= lo as i32 && s[k as usize].end >= sp.end {
        k
    } else {
        -1
    }
}
fn fl_first_child(s: &[FlameSpan], i: i32) -> i32 {
    let n = s.len() as i32;
    if i < 0 || i >= n {
        return -1;
    }
    let sp = &s[i as usize];
    let (lo, hi) = fl_row(s, sp.depth + 1);
    let k = fl_end_gt(s, lo, hi, sp.start);
    if k < hi && s[k].start >= sp.start && s[k].start < sp.end {
        k as i32
    } else {
        -1
    }
}

// ---- colors: the series palette, hashed so a name keeps its color ----

fn fl_key(sp: &FlameSpan) -> u32 {
    if sp.color_key != 0 {
        return sp.color_key;
    }
    hash_str(sp.name, 0xF1A3)
}
fn fl_fill(ui: &Ctx, key: u32, hover: bool) -> Color {
    const LIGHT: [f32; 3] = [0.30, 0.38, 0.46];
    const DARK: [f32; 3] = [0.34, 0.42, 0.50];
    let tone = ui.theme.colors[Token::Series1 as usize + (key % 6) as usize];
    let k = (if ui.mode == ThemeMode::Dark {
        DARK
    } else {
        LIGHT
    })[((key / 6) % 3) as usize]
        + (if hover { 0.12 } else { 0.0 });
    mix(ui.c(Token::Surface), tone, k)
}
fn fl_fg(ui: &Ctx, key: u32, fill: Color) -> Color {
    let tone = ui.theme.colors[Token::Series1 as usize + (key % 6) as usize];
    legible(mix(ui.c(Token::Foreground), tone, 0.3), fill, 4.5)
}

// ---- number formatting ----

fn fl_dur(s: f64) -> String {
    let mut u = "s";
    let mut v = s;
    if s < 1e-6 {
        v = s * 1e9;
        u = "ns";
    } else if s < 1e-3 {
        v = s * 1e6;
        u = "\u{b5}s";
    } else if s < 1.0 {
        v = s * 1e3;
        u = "ms";
    }
    let dec = if v >= 100.0 {
        0
    } else if v >= 10.0 {
        1
    } else {
        2
    };
    format!("{:.*} {}", dec, v, u)
}

/// ruler step: 1, 2 or 5 times a power of ten, at least min_px apart
fn fl_nice(raw: f64) -> f64 {
    if !(raw > 0.0) {
        return 1.0;
    }
    let p = 10f64.powf(raw.log10().floor());
    let m = raw / p;
    (if m <= 1.0 {
        1.0
    } else if m <= 2.0 {
        2.0
    } else if m <= 5.0 {
        5.0
    } else {
        10.0
    }) * p
}
fn fl_unit(step: f64) -> (f64, &'static str, i32) {
    let (unit, name) = if step >= 0.1 {
        (1.0, "s")
    } else if step >= 1e-5 {
        (1e-3, "ms")
    } else if step >= 1e-8 {
        (1e-6, "\u{b5}s")
    } else {
        (1e-9, "ns")
    };
    let r = step / unit;
    let d = (-r.log10() - 1e-9).ceil() as i32;
    (unit, name, d.clamp(0, 3))
}

// ---- painting ----

fn fl_bar(
    ui: &mut Ctx,
    p: &FlPaint,
    it: &FlItem,
    px0: f32,
    k: f32,
    body_y: f32,
    body: Rect,
    selected: bool,
) {
    let mut x0 = px0 + ((it.s - p.t0) * k as f64) as f32;
    let mut x1 = px0 + ((it.e - p.t0) * k as f64) as f32;
    let y = body_y + it.row as f32 * p.row_h - p.scroll;
    let h = p.row_h - 1.0;
    if selected && x1 - x0 < 3.0 {
        let c = (x0 + x1) * 0.5;
        x0 = c - 1.5;
        x1 = c + 1.5;
    }
    // keep the bar within a few points of the view, so huge zooms stay in float range
    let lim0 = body.x - 4.0;
    let lim1 = body.x + body.w + 4.0;
    if x0 < lim0 {
        x0 = lim0;
    }
    if x1 > lim1 {
        x1 = lim1;
    }
    let mut w = x1 - x0;
    if w >= 2.0 {
        w -= 1.0; // a point between neighbours
    }
    if w <= 0.0 {
        return;
    }
    let br = rect(x0, y, w, h);
    let rad = mn(FL_RAD, mn(w, h) * 0.5);
    if selected {
        let a = ui.c(Token::Accent);
        ui.draw_rect_border(br, corners(rad), it.fill, a, 1.5);
    } else {
        ui.draw_rect(br, corners(rad), it.fill);
    }
    if !it.label.is_empty() && it.kind != FL_RUN {
        // the label stays in the visible part of the bar
        let vx0 = mx(x0, body.x + 1.0);
        let vx1 = mn(x0 + w, body.x + body.w - 1.0);
        let avail = vx1 - vx0 - 12.0;
        if avail >= FL_LABEL - 12.0 {
            let fs = ui.fsz(ui.theme.text_xs);
            let fh = ui.font_line_height(FONT_BODY, fs);
            ui.draw_text_ellipsis(
                FONT_BODY,
                fs,
                vx0 + 6.0,
                y + (h - fh) * 0.5,
                avail,
                it.fg,
                it.label.as_bytes(),
                false,
            );
        }
    }
}

fn paint_flame(ui: &mut Ctx, nk: usize, p: &FlPaint) {
    // SAFETY: state entries live until state_gc at frame end
    let st = unsafe { &mut *p.st };
    let r = ui.nodes[nk].rect;
    // the wheel goes to the graph while the pointer is over its visible part
    {
        let clip = *ui.dl.clip_stack.last().unwrap();
        let s = ui.scale;
        let cp = rect(clip.x / s, clip.y / s, clip.w / s, clip.h / s);
        let ss = ui.st::<ScrollState>(p.sid);
        ss.view_w = r.w;
        ss.view_h = r.h;
        ss.content_w = r.w + 1e6;
        ss.content_h = r.h + 1e6;
        ui.paint_add_hit(p.sid, rect_intersect(r, cp), NF_SCROLL_X | NF_SCROLL_Y);
    }
    let rad = ui.theme.radius_panel;
    let px0 = r.x + FL_PADX;
    let pw = mx(1.0, r.w - 2.0 * FL_PADX);
    let range = p.t1 - p.t0;
    let k: f32 = if range > 0.0 {
        (pw as f64 / range) as f32
    } else {
        0.0
    };
    let body_y = r.y + FL_RULER + 1.0 + FL_PADY;
    let body = rect(
        r.x + 1.0,
        r.y + FL_RULER + 1.0,
        mx(0.0, r.w - 2.0),
        mx(0.0, r.h - FL_RULER - 2.0),
    );
    let view_h = r.h - FL_RULER - 1.0 - 2.0 * FL_PADY; // rows area, as the build sees it
    st.valid = !p.empty && k > 0.0;
    st.plot_x = px0;
    st.plot_w = pw;
    st.body_y = body_y;
    st.row_h = p.row_h;
    st.scroll = p.scroll;
    st.body = body;
    st.t0 = p.t0;
    st.t1 = p.t1;

    ui.push_clip(rect_inset(r, 1.0));
    // ruler
    let rc = Corners {
        tl: rad - 1.0,
        tr: rad - 1.0,
        br: 0.0,
        bl: 0.0,
    };
    let c = ui.c(Token::SurfaceMuted);
    ui.draw_rect(rect(r.x, r.y, r.w, FL_RULER), rc, c);
    let c = ui.c(Token::Border);
    ui.draw_rect(rect(r.x, r.y + FL_RULER, r.w, 1.0), corners(0.0), c);
    let fs = ui.fsz(ui.theme.text_xs);
    if k > 0.0 {
        let min_px: f32 = 72.0;
        let mut step = fl_nice(range * min_px as f64 / pw as f64);
        let (mut unit, mut uname, mut dec) = fl_unit(step);
        // wide labels ("12.42 ms") need more room: thin the ticks until they fit
        for _ in 0..4 {
            let wl = format!("{:.*} {}", dec as usize, (p.t1 - p.origin) / unit, uname);
            let lw = ui.text_width(FONT_BODY, fs, wl.as_bytes(), true);
            if (step * k as f64) as f32 >= lw + 16.0 {
                break;
            }
            step = fl_nice(step * 1.01 * 2.0);
            let u = fl_unit(step);
            unit = u.0;
            uname = u.1;
            dec = u.2;
        }
        let first = ((p.t0 - p.origin) / step - 1e-9).ceil();
        let last = ((p.t1 - p.origin) / step + 1e-9).floor();
        let fh = ui.font_line_height(FONT_BODY, fs);
        let grid = alpha(
            ui.c(Token::BorderSubtle),
            if ui.mode == ThemeMode::Dark { 0.8 } else { 1.0 },
        );
        let mut q = first;
        while q <= last && q - first < 400.0 {
            let t = p.origin + q * step;
            let mut x = px0 + ((t - p.t0) * k as f64) as f32;
            x = x.floor();
            ui.draw_rect(
                rect(x, r.y + FL_RULER + 1.0, 1.0, r.h - FL_RULER - 2.0),
                corners(0.0),
                grid,
            );
            let c = ui.c(Token::BorderStrong);
            ui.draw_rect(rect(x, r.y + FL_RULER - 5.0, 1.0, 5.0), corners(0.0), c);
            let mut v = q * step / unit;
            if v.abs() < 1e-9 {
                v = 0.0;
            }
            let lbl = format!("{:.*} {}", dec as usize, v, uname);
            let lw = ui.text_width(FONT_BODY, fs, lbl.as_bytes(), true);
            if x + 4.0 + lw <= r.x + r.w - 6.0 {
                let c = ui.c(Token::TextMuted);
                ui.draw_text_line(
                    FONT_BODY,
                    fs,
                    x + 4.0,
                    r.y + (FL_RULER - 4.0 - fh) * 0.5,
                    c,
                    lbl.as_bytes(),
                    true,
                );
            }
            q += 1.0;
        }
    }
    // rows
    ui.push_clip(body);
    for it in &p.items {
        fl_bar(ui, p, it, px0, k, body_y, body, false);
    }
    if let Some(sel) = &p.sel {
        fl_bar(ui, p, sel, px0, k, body_y, body, true);
    }
    if p.empty {
        let msg = "No spans";
        let sm = ui.fsz(ui.theme.text_sm);
        let lw = ui.text_width(FONT_BODY, sm, msg.as_bytes(), false);
        let lh = ui.font_line_height(FONT_BODY, sm);
        let c = ui.c(Token::TextMuted);
        ui.draw_text_line(
            FONT_BODY,
            sm,
            body.x + (body.w - lw) * 0.5,
            body.y + (body.h - lh) * 0.5,
            c,
            msg.as_bytes(),
            false,
        );
    }
    // a quiet scroll indicator when rows are hidden above or below
    if p.content_h > view_h + 0.5 && view_h > 8.0 {
        let th = mx(16.0, view_h * view_h / p.content_h);
        let ty = body.y + FL_PADY + (view_h - th) * (p.scroll / (p.content_h - view_h));
        let c = alpha(ui.c(Token::TextMuted), 0.4);
        ui.draw_rect(rect(body.x + body.w - 5.0, ty, 3.0, th), corners(1.5), c);
    }
    ui.pop_clip();
    if p.focus > 0.01 {
        let c = alpha(ui.c(Token::FocusRing), p.focus);
        ui.draw_rect_border(
            rect_inset(r, 1.0),
            corners(rad - 1.0),
            rgba(0, 0, 0, 0),
            c,
            2.0,
        );
    }
    ui.pop_clip();
}

// ---- the component ----

struct FlCtx<'a, 'b> {
    s: &'a [FlameSpan<'b>],
    dmin: f64,
    dmax: f64,
    rows: i32, // deepest depth + 1
    plot_x: f32,
    plot_w: f32,
    body_y: f32,
    row_h: f32,
    body_h: f32,
}

fn fl_hit(c: &FlCtx, v: &FlameView, mxp: f32, myp: f32) -> i32 {
    if c.s.is_empty() || c.plot_w <= 0.0 {
        return -1;
    }
    let yy = myp - c.body_y + v.scroll;
    if yy < 0.0 || mxp < c.plot_x - 1.0 || mxp > c.plot_x + c.plot_w + 1.0 {
        return -1;
    }
    let d = (yy / c.row_h).floor() as i32;
    if d >= c.rows || yy - d as f32 * c.row_h > c.row_h - 1.0 {
        return -1; // the gap between rows
    }
    let (lo, hi) = fl_row(c.s, d);
    if lo >= hi {
        return -1;
    }
    let range = v.end - v.start;
    let t = v.start + (mxp - c.plot_x) as f64 / c.plot_w as f64 * range;
    let tol = range / c.plot_w as f64; // a point either side, so a thin span can be found
    let k = fl_start_le(c.s, lo, hi, t);
    if k >= lo as i32 && c.s[k as usize].end >= t {
        return k;
    }
    let mut best = -1;
    let mut bd = tol;
    if k >= lo as i32 && t - c.s[k as usize].end <= bd {
        bd = t - c.s[k as usize].end;
        best = k;
    }
    if ((k + 1) as usize) < hi && c.s[(k + 1) as usize].start - t <= bd {
        best = k + 1;
    }
    best
}

fn fl_clamp(c: &FlCtx, v: &mut FlameView, min_range: f64) {
    let ext = c.dmax - c.dmin;
    let mut range = v.end - v.start;
    if !(range > 0.0) {
        range = ext;
    }
    range = mxd(range, min_range);
    if range > ext {
        range = ext;
    }
    let mut s = v.start;
    if s < c.dmin {
        s = c.dmin;
    }
    if s + range > c.dmax {
        s = c.dmax - range;
    }
    v.start = s;
    v.end = s + range;
}

fn fl_clamp_scroll(c: &FlCtx, v: &mut FlameView) {
    let max_s = mx(0.0, c.rows as f32 * c.row_h - c.body_h);
    if !(v.scroll >= 0.0) {
        v.scroll = 0.0; // also NaN
    }
    if v.scroll > max_s {
        v.scroll = max_s;
    }
}

fn fl_animate_to(st: &mut FlState, v: &FlameView, s: f64, e: f64) {
    st.a0 = v.start;
    st.a1 = v.end;
    st.b0 = s;
    st.b1 = e;
    st.anim.x = 0.0;
    st.anim.v = 0.0;
    st.anim_on = true;
}

/// Interpolates between two views around the point that stays put on screen,
/// with the range changing geometrically, so a zoom reads as one motion.
fn fl_lerp(st: &FlState, p: f64) -> (f64, f64) {
    let r0 = st.a1 - st.a0;
    let r1 = st.b1 - st.b0;
    if !(r0 > 0.0) || !(r1 > 0.0) || (r1 - r0).abs() < 1e-6 * r0 {
        return (st.a0 + (st.b0 - st.a0) * p, st.a1 + (st.b1 - st.a1) * p);
    }
    let fx = (st.a0 * r1 - st.b0 * r0) / (r1 - r0); // same screen fraction in both views
    let u = (fx - st.a0) / r0;
    let r = (r0.ln() + (r1.ln() - r0.ln()) * p).exp();
    let s = fx - u * r;
    (s, s + r)
}

fn fl_zoom_span(c: &FlCtx, st: &mut FlState, v: &FlameView, i: usize, min_range: f64) {
    let sp = &c.s[i];
    let d = mxd(sp.end - sp.start, min_range);
    let mut t = FlameView {
        start: sp.start - d * 0.05,
        end: sp.start + d * 1.05,
        scroll: v.scroll,
    };
    fl_clamp(c, &mut t, min_range);
    fl_animate_to(st, v, t.start, t.end);
}

fn fl_reveal(c: &FlCtx, v: &mut FlameView, i: usize, min_range: f64) {
    let sp = &c.s[i];
    let range = v.end - v.start;
    if sp.end < v.start || sp.start > v.end {
        let mid = (sp.start + sp.end) * 0.5;
        v.start = mid - range * 0.5;
        v.end = mid + range * 0.5;
        fl_clamp(c, v, min_range);
    }
    let top = sp.depth as f32 * c.row_h;
    if top < v.scroll {
        v.scroll = top;
    }
    if top + c.row_h > v.scroll + c.body_h {
        v.scroll = top + c.row_h - c.body_h;
    }
    fl_clamp_scroll(c, v);
}

fn fl_make_item(ui: &Ctx, sp: &FlameSpan, row: i32, hover: bool, labeled: bool) -> FlItem {
    let key = fl_key(sp);
    let fill = fl_fill(ui, key, hover);
    let mut it = FlItem {
        s: sp.start,
        e: sp.end,
        row,
        kind: if hover { FL_HOVER } else { FL_SPAN },
        fill,
        ..Default::default()
    };
    if labeled && !sp.name.is_empty() {
        it.fg = fl_fg(ui, key, fill);
        it.label = sp.name.to_string();
    }
    it
}

impl Ctx {
    /// Flame graph. `view` and `selected` default to internal state when `None`.
    /// Click selects a span, double-click zooms to it; wheel zooms, Shift or
    /// sideways scroll pans, drag pans. Keys (focused): arrows move/pan, +/-
    /// zoom, Enter/Space zoom to selection, Home/F fit, Esc fits or clears.
    pub fn flame_graph(
        &mut self,
        id_str: &str,
        spans: &[FlameSpan],
        view: Option<&mut FlameView>,
        selected: Option<&mut i32>,
        o: FlameOpts,
    ) -> FlameResult {
        let count = spans.len() as i32;
        let mut res = FlameResult {
            selection_changed: false,
            view_changed: false,
            hovered: -1,
            zoomed: -1,
        };
        let id = self.make_id(if id_str.is_empty() { "flame" } else { id_str });
        let sid = id ^ 0xF1A5C011;
        let st = self.st::<FlState>(id ^ 0xF1A3);
        if !st.init {
            st.own_sel = -1;
            st.init = true;
        }
        let v: &mut FlameView = match view {
            Some(v) => v,
            None => unsafe { &mut *(&mut st.own_view as *mut FlameView) },
        };
        let sel: &mut i32 = match selected {
            Some(s) => s,
            None => unsafe { &mut *(&mut st.own_sel as *mut i32) },
        };
        let sel_before = *sel;
        if *sel < -1 || *sel >= count {
            *sel = -1;
        }
        let min_range = if o.min_range > 0.0 { o.min_range } else { 1e-8 };

        // extent of the data, a row at a time
        let mut c = FlCtx {
            s: spans,
            dmin: 0.0,
            dmax: 0.0,
            rows: 0,
            plot_x: 0.0,
            plot_w: 0.0,
            body_y: 0.0,
            row_h: 0.0,
            body_h: 0.0,
        };
        c.row_h = if o.row_height > 0.0 {
            o.row_height
        } else {
            FL_ROW
        };
        let mut any = false;
        let mut lo = fl_depth_lb(spans, 0);
        while lo < spans.len() {
            let dd = spans[lo].depth;
            let hi = fl_depth_lb(spans, dd + 1);
            if hi <= lo {
                break; // unsorted input: stop rather than loop
            }
            let a = spans[lo].start;
            let b = spans[hi - 1].end;
            if !any || a < c.dmin {
                c.dmin = a;
            }
            if !any || b > c.dmax {
                c.dmax = b;
            }
            any = true;
            c.rows = dd + 1;
            lo = hi;
        }
        if c.rows > 100000 {
            c.rows = 100000;
        }
        let has_data = any && c.dmax >= c.dmin && c.dmin.is_finite() && c.dmax.is_finite();
        if has_data && c.dmax - c.dmin < min_range {
            let m = (c.dmin + c.dmax) * 0.5;
            c.dmin = m - min_range * 0.5;
            c.dmax = m + min_range * 0.5;
        }

        let has_rect = self.has_prev_rect(id);
        let rr = self.prev_rect(id);
        c.plot_x = rr.x + FL_PADX;
        c.plot_w = if has_rect {
            mx(1.0, rr.w - 2.0 * FL_PADX)
        } else {
            600.0
        };
        c.body_y = rr.y + FL_RULER + 1.0 + FL_PADY;
        c.body_h = if has_rect {
            mx(1.0, rr.h - FL_RULER - 1.0 - 2.0 * FL_PADY)
        } else {
            200.0
        };

        let b0 = v.start;
        let b1 = v.end;
        let bs = v.scroll;
        if has_data && (!(v.end > v.start) || !v.start.is_finite() || !v.end.is_finite()) {
            v.start = c.dmin;
            v.end = c.dmax;
            st.anim_on = false;
        }

        let bi = self.interact(id, IF_FOCUSABLE | IF_DRAG);
        let mxp = self.mx;
        let myp = self.my;
        let mut user_moved = false; // input that should stop an animation

        if has_data && has_rect {
            let range = v.end - v.start;
            // wheel: zoom around the pointer; Shift or a sideways scroll pans
            if self.scroll_target == sid
                && self.hot_layer == self.current_layer
                && (self.scroll_dx != 0.0 || self.scroll_dy != 0.0)
            {
                let pan = self.scroll_dx != 0.0 || (self.mods & MOD_SHIFT) != 0;
                if pan {
                    let dl = if self.scroll_dx != 0.0 {
                        self.scroll_dx
                    } else {
                        self.scroll_dy
                    };
                    let dt = dl as f64 * 40.0 / c.plot_w as f64 * range;
                    v.start -= dt;
                    v.end -= dt;
                } else {
                    let f = 1.12f64.powf(self.scroll_dy as f64);
                    let mut nr = mxd(range / f, min_range);
                    nr = mnd(nr, c.dmax - c.dmin);
                    let u = (mxp - c.plot_x) as f64 / c.plot_w as f64;
                    let tm = v.start + u * range;
                    v.start = tm - u * nr;
                    v.end = v.start + nr;
                }
                self.scroll_dx = 0.0;
                self.scroll_dy = 0.0;
                user_moved = true;
            }
            // pointer
            if bi.hovered && self.mpressed[0] && st.mode == FL_IDLE {
                st.mode = FL_PRESS;
                st.press_x = mxp;
                st.last_x = mxp;
                st.press_y = myp;
                st.last_y = myp;
                st.press_hit = fl_hit(&c, v, mxp, myp);
                st.press_double = bi.double_clicked;
            }
            if st.mode == FL_PRESS && self.mdown[0] {
                let dx = mxp - st.press_x;
                let dy = myp - st.press_y;
                if dx * dx + dy * dy > FL_DRAG * FL_DRAG {
                    st.mode = FL_PAN;
                }
            }
            if st.mode == FL_PAN {
                let dt = (mxp - st.last_x) as f64 / c.plot_w as f64 * (v.end - v.start);
                v.start -= dt;
                v.end -= dt;
                v.scroll -= myp - st.last_y;
                st.last_x = mxp;
                st.last_y = myp;
                self.set_cursor(Cursor::Move);
                user_moved = true;
                if !self.mdown[0] {
                    st.mode = FL_IDLE;
                }
            } else if st.mode == FL_PRESS && !self.mdown[0] {
                st.mode = FL_IDLE;
                let h = st.press_hit;
                let in_rows = st.press_y >= c.body_y - FL_PADY; // a click on the ruler keeps the selection
                if in_rows && h != *sel {
                    *sel = h;
                }
                if st.press_double {
                    if h >= 0 {
                        fl_zoom_span(&c, st, v, h as usize, min_range);
                        res.zoomed = h;
                    } else {
                        fl_animate_to(st, v, c.dmin, c.dmax);
                    }
                }
            }
            if st.mode != FL_IDLE && !self.mdown[0] {
                st.mode = FL_IDLE;
            }
            // keyboard
            if bi.focused && !self.edit_prev {
                let shift = (self.mods & MOD_SHIFT) != 0;
                let s = *sel;
                let mut ns = s;
                let (kl, kr, ku, kd) = (
                    self.key_pressed(Key::Left),
                    self.key_pressed(Key::Right),
                    self.key_pressed(Key::Up),
                    self.key_pressed(Key::Down),
                );
                if shift && (kl || kr) {
                    let dt = (if kl { -0.1 } else { 0.1 }) * range;
                    v.start += dt;
                    v.end += dt;
                    user_moved = true;
                } else if kl || kr || ku || kd {
                    if s < 0 {
                        // nothing selected: start from the first span in view on the top row
                        let (lo, hi) = fl_row(spans, spans[fl_depth_lb(spans, 0)].depth);
                        let k = fl_end_gt(spans, lo, hi, v.start);
                        ns = if k < hi {
                            k as i32
                        } else if lo < hi {
                            lo as i32
                        } else {
                            -1
                        };
                    } else if kl {
                        if s > 0 && spans[(s - 1) as usize].depth == spans[s as usize].depth {
                            ns = s - 1;
                        }
                    } else if kr {
                        if s + 1 < count && spans[(s + 1) as usize].depth == spans[s as usize].depth
                        {
                            ns = s + 1;
                        }
                    } else if ku {
                        let pk = fl_parent(spans, s);
                        if pk >= 0 {
                            ns = pk;
                        }
                    } else {
                        let ck = fl_first_child(spans, s);
                        if ck >= 0 {
                            ns = ck;
                        }
                    }
                    if ns >= 0 && ns != s {
                        *sel = ns;
                        fl_reveal(&c, v, ns as usize, min_range);
                        user_moved = true;
                    }
                }
                for k in [Key::Left, Key::Right, Key::Up, Key::Down] {
                    self.kpressed[k as usize] = 0;
                }
                let cx = (v.start + v.end) * 0.5;
                if self.key_pressed(Key::Equal) || self.key_pressed(Key::Minus) {
                    let f = if self.key_pressed(Key::Equal) {
                        1.0 / 1.25
                    } else {
                        1.25
                    };
                    let nr = mnd(mxd((v.end - v.start) * f, min_range), c.dmax - c.dmin);
                    v.start = cx - nr * 0.5;
                    v.end = cx + nr * 0.5;
                    user_moved = true;
                    self.kpressed[Key::Equal as usize] = 0;
                    self.kpressed[Key::Minus as usize] = 0;
                }
                if (self.key_pressed(Key::Enter) || self.key_pressed(Key::Space)) && *sel >= 0 {
                    fl_zoom_span(&c, st, v, *sel as usize, min_range);
                    res.zoomed = *sel;
                    self.kpressed[Key::Enter as usize] = 0;
                    self.kpressed[Key::Space as usize] = 0;
                }
                let fitted = (v.start - c.dmin).abs() <= 1e-9 * (c.dmax - c.dmin) + 1e-15
                    && (v.end - c.dmax).abs() <= 1e-9 * (c.dmax - c.dmin) + 1e-15;
                if self.key_pressed(Key::Home)
                    || (self.key_pressed(Key::F) && (self.mods & MOD_PRIMARY) == 0)
                {
                    fl_animate_to(st, v, c.dmin, c.dmax);
                    self.kpressed[Key::Home as usize] = 0;
                    self.kpressed[Key::F as usize] = 0;
                }
                if self.key_pressed(Key::Escape) {
                    if fitted && !st.anim_on {
                        *sel = -1;
                    } else {
                        fl_animate_to(st, v, c.dmin, c.dmax);
                    }
                    self.kpressed[Key::Escape as usize] = 0;
                }
            }
            if user_moved {
                st.anim_on = false;
            }
            if st.anim_on {
                let pr = self.spring(&mut st.anim, 1.0, SPRING_EXPAND);
                let (s0, s1) = fl_lerp(st, if pr >= 1.0 { 1.0 } else { pr as f64 });
                v.start = s0;
                v.end = s1;
                if pr >= 1.0 && st.anim.v == 0.0 {
                    v.start = st.b0;
                    v.end = st.b1;
                    st.anim_on = false;
                }
            } else {
                fl_clamp(&c, v, min_range);
            }
            fl_clamp_scroll(&c, v);
        } else if !has_data {
            st.mode = FL_IDLE;
            st.anim_on = false;
            if *sel != -1 {
                *sel = -1;
            }
        }

        // hover
        let mut hov = -1;
        if has_data && has_rect && bi.hovered && st.mode != FL_PAN && rect_contains(rr, mxp, myp) {
            hov = fl_hit(&c, v, mxp, myp);
        }
        res.hovered = hov;
        res.selection_changed = *sel != sel_before;
        res.view_changed = v.start != b0 || v.end != b1 || v.scroll != bs;

        // the panel
        let en = self.node_new(id);
        let def_h =
            FL_RULER + 1.0 + 2.0 * FL_PADY + (if c.rows > 3 { c.rows } else { 3 }) as f32 * c.row_h;
        let bg = self.c(Token::Surface);
        let bc = self.c(Token::Border);
        let rp = self.theme.radius_panel;
        {
            let n = self.node(en);
            n.w = if o.width.kind == SizeKind::Fit && o.width.value == 0.0 {
                FILL
            } else {
                o.width
            };
            n.h = px(if o.height > 0.0 {
                o.height
            } else {
                mn(360.0, def_h)
            });
            n.bg = bg;
            n.border = 1.0;
            n.border_color = bc;
            n.radius = corners(rp);
            n.flags |= NF_CLIP;
        }
        self.mark_interactive(en, IF_FOCUSABLE);
        let mut p = FlPaint {
            st: st as *mut FlState,
            sid,
            items: Vec::new(),
            sel: None,
            t0: v.start,
            t1: v.end,
            origin: c.dmin,
            row_h: c.row_h,
            scroll: v.scroll,
            content_h: c.rows as f32 * c.row_h,
            focus: 0.0,
            empty: !has_data,
        };
        self.tween(
            &mut st.focus,
            if bi.focus_visible { 1.0 } else { 0.0 },
            T_FOCUS,
        );
        p.focus = st.focus;

        if has_data && v.end > v.start {
            // the spans in view, each row from its first visible span
            let t0 = v.start;
            let t1 = v.end;
            let k = c.plot_w as f64 / (t1 - t0);
            let mut d0 = (v.scroll / c.row_h).floor() as i32;
            let mut d1 = ((v.scroll + c.body_h) / c.row_h).floor() as i32;
            d0 = d0.max(0);
            d1 = d1.min(c.rows - 1);
            let run_fill = mix(
                self.c(Token::Surface),
                self.c(Token::TextMuted),
                if self.mode == ThemeMode::Dark {
                    0.32
                } else {
                    0.26
                },
            );
            for row in d0..=d1 {
                let (lo, hi) = fl_row(spans, row);
                let mut i = fl_end_gt(spans, lo, hi, t0);
                while i < hi && spans[i].start < t1 {
                    let sp = &spans[i];
                    let xs = (sp.start - t0) * k;
                    let xe = (sp.end - t0) * k;
                    if xe - xs >= 1.0 {
                        let it = fl_make_item(
                            self,
                            sp,
                            row,
                            i as i32 == hov,
                            xe - xs >= FL_LABEL as f64,
                        );
                        p.items.push(it);
                        i += 1;
                        continue;
                    }
                    // thinner than a point: merge with the neighbours within a point
                    let rx0 = xs;
                    let mut rx1 = xe;
                    i += 1;
                    loop {
                        let j = fl_end_gt(spans, i, hi, t0 + (rx1 + 1.0) / k);
                        if j > i {
                            let e2 = (spans[j - 1].end - t0) * k;
                            if e2 > rx1 {
                                rx1 = e2;
                            }
                            i = j;
                        }
                        if i < hi {
                            let ns = (spans[i].start - t0) * k;
                            let ne = (spans[i].end - t0) * k;
                            if ne - ns < 1.0 && ns <= rx1 + 1.0 {
                                rx1 = ne;
                                i += 1;
                                continue;
                            }
                        }
                        break;
                    }
                    if rx1 - rx0 >= 1.0 {
                        p.items.push(FlItem {
                            row,
                            s: t0 + rx0 / k,
                            e: t0 + rx1 / k,
                            kind: FL_RUN,
                            fill: run_fill,
                            ..Default::default()
                        });
                    }
                }
            }
            // the selection, on top and at least a few points wide
            let s = *sel;
            if s >= 0
                && spans[s as usize].depth >= d0
                && spans[s as usize].depth <= d1
                && spans[s as usize].end >= t0
                && spans[s as usize].start <= t1
            {
                let sp = &spans[s as usize];
                let it = fl_make_item(
                    self,
                    sp,
                    sp.depth,
                    s == hov,
                    (sp.end - sp.start) * k >= FL_LABEL as f64,
                );
                p.sel = Some(it);
            }
        }
        let p = Rc::new(p);
        self.node(en).paint = Some(Rc::new(move |ui: &mut Ctx, nk: usize| {
            paint_flame(ui, nk, &p)
        }));

        // the tooltip anchors on a small box at the pointer, on the hovered row
        self.open(en);
        if hov >= 0 && self.active == 0 && !self.mdown[0] {
            let sp = &spans[hov as usize];
            let tid = hash(&hov.to_le_bytes(), id ^ 0x7111);
            let ry = c.body_y + sp.depth as f32 * c.row_h - v.scroll;
            self.absolute(tid, mxp - rr.x - 1.0, ry - rr.y, 2.0, c.row_h - 1.0);
            let dur = sp.end - sp.start;
            let pk = fl_parent(spans, hov);
            let base = if pk >= 0 {
                spans[pk as usize].end - spans[pk as usize].start
            } else {
                v.end - v.start
            };
            let pct = if base > 0.0 { dur / base * 100.0 } else { 0.0 };
            let of = if pk >= 0 {
                if !spans[pk as usize].name.is_empty() {
                    spans[pk as usize].name
                } else {
                    "parent"
                }
            } else {
                "view"
            };
            let tip = format!(
                "{}\n{} \u{b7} {:.*}% of {}",
                if !sp.name.is_empty() {
                    sp.name
                } else {
                    "Unnamed span"
                },
                fl_dur(dur),
                if pct >= 10.0 { 0 } else { 1 },
                pct,
                of
            );
            self.tooltip_passive(tid, &tip);
        }
        self.close();
        self.last_id = id;
        res
    }

    /// Where a span was drawn in the latest frame, in points (zero size when
    /// out of view). `flame` is the graph's id: `last_id()` right after the call.
    pub fn flame_span_rect(&mut self, flame: Id, span: &FlameSpan) -> Rect {
        let none = rect(0.0, 0.0, 0.0, 0.0);
        if !self.has_prev_rect(flame) {
            return none;
        }
        let st = self.st::<FlState>(flame ^ 0xF1A3);
        if !st.valid || !(st.t1 > st.t0) {
            return none;
        }
        let k = st.plot_w as f64 / (st.t1 - st.t0);
        let x0 = st.plot_x as f64 + (span.start - st.t0) * k;
        let x1 = st.plot_x as f64 + (span.end - st.t0) * k;
        let y = st.body_y + span.depth as f32 * st.row_h - st.scroll;
        let b = st.body;
        if x1 < b.x as f64
            || x0 > (b.x + b.w) as f64
            || y + st.row_h - 1.0 < b.y
            || y > b.y + b.h
            || span.depth < 0
        {
            return none;
        }
        rect(x0 as f32, y, (x1 - x0) as f32, st.row_h - 1.0)
    }
}

/// Sorts spans into the order the graph needs: by depth, then start (longer
/// first on ties).
pub fn flame_sort(spans: &mut [FlameSpan]) {
    use std::cmp::Ordering::*;
    if spans.len() > 1 {
        spans.sort_by(|x, y| {
            if x.depth != y.depth {
                return if x.depth < y.depth { Less } else { Greater };
            }
            if x.start != y.start {
                return if x.start < y.start { Less } else { Greater };
            }
            if x.end != y.end {
                return if x.end > y.end { Less } else { Greater };
            }
            Equal
        });
    }
}
