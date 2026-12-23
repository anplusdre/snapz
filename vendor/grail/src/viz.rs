//! More charts: heatmaps, treemap, radar, funnel, sankey, waffle, split bar,
//! bar list, activity rings and scatter. Each one builds a single node whose
//! paint callback draws the marks; hover is resolved at build time from the
//! previous frame's rect using the same geometry the paint uses
use crate::charts::{fmt_value, nice_range};
use crate::ctx::*;
use crate::draw::CVert;
use crate::layout::*;
use crate::pickers::{date_from_days, date_to_days};
use crate::theme::{alpha, mix};
use crate::*;
use std::rc::Rc;

#[derive(Default)]
struct VizState {
    intro: Spring,
    hover_t: f32,
    hover: i32,
    shown: i32,
}

#[derive(Default)]
struct Tip {
    alpha: f32,
    x: f32,
    y: f32,
    bounds: Rect,
    title: Option<String>,
    /// (label, value, swatch)
    rows: Vec<(String, String, Color)>,
}

impl Tip {
    fn row(&mut self, label: &str, value: String, sw: Color) {
        if self.rows.len() >= 8 {
            return;
        }
        self.rows.push((label.to_string(), value, sw));
    }
}

const CLEAR: Color = rgba(0, 0, 0, 0);

fn viz_color(ui: &Ctx, c: Color, k: usize) -> Color {
    if c.is_set() {
        return ui.color_of(c);
    }
    ui.theme.colors[Token::Series1 as usize + (k % 6)]
}

fn viz_base(ui: &Ctx, c: Color) -> Color {
    if c.is_set() {
        return ui.color_of(c);
    }
    if ui.accent == Accent::Neutral {
        ui.c(Token::Series1)
    } else {
        ui.c(Token::Accent)
    }
}

fn viz_empty(ui: &Ctx) -> Color {
    if ui.mode == ThemeMode::Dark {
        mix(ui.c(Token::Surface), ui.c(Token::Foreground), 0.07)
    } else {
        mix(ui.c(Token::Surface), ui.c(Token::Foreground), 0.055)
    }
}

/// one hue, light to dark (light mode) or dim to bright (dark mode)
fn viz_seq(ui: &Ctx, base: Color, t: f32) -> Color {
    let t = clampf(t, 0.0, 1.0);
    let dark = ui.mode == ThemeMode::Dark;
    let e = viz_empty(ui);
    let lo = mix(e, base, if dark { 0.28 } else { 0.2 });
    let hi = if dark {
        mix(base, rgba(255, 255, 255, 255), 0.12)
    } else {
        mix(base, rgba(0, 0, 0, 255), 0.22)
    };
    let mid = base;
    if t < 0.6 {
        mix(lo, mid, t / 0.6)
    } else {
        mix(mid, hi, (t - 0.6) / 0.4)
    }
}

fn viz_light_text(c: Color) -> bool {
    let l = (0.2126f32 * c.r as f32 + 0.7152f32 * c.g as f32 + 0.0722f32 * c.b as f32) / 255.0;
    l < 0.52
}

fn text_on(c: Color) -> Color {
    if viz_light_text(c) {
        rgba(255, 255, 255, 255)
    } else {
        rgba(20, 20, 20, 255)
    }
}

fn tip_draw(ui: &mut Ctx, t: &Tip) {
    let title = match &t.title {
        Some(s) if t.alpha > 0.01 => s,
        _ => return,
    };
    let fs = ui.theme.text_sm;
    let pad = ui
        .tune(ui.theme.pads.chart_tooltip, Pad::NONE, None)
        .side(10.0, 0);
    let lh = 18.0f32;
    let fh = ui.font_line_height(FONT_MEDIUM, fs);
    let mut w = ui.text_width(FONT_MEDIUM, fs, title.as_bytes(), false);
    let mut vws: Vec<f32> = Vec::with_capacity(t.rows.len());
    for (label, value, sw) in &t.rows {
        let lw = ui.text_width(FONT_BODY, fs, label.as_bytes(), false);
        let vw = ui.text_width(FONT_MEDIUM, fs, value.as_bytes(), true);
        w = fmax(w, (if sw.a != 0 { 14.0 } else { 0.0 }) + lw + 18.0 + vw);
        vws.push(vw);
    }
    let n = t.rows.len();
    let ww = w + pad * 2.0;
    let hh = pad * 2.0 + lh * (1 + n) as f32 + if n != 0 { 2.0 } else { 0.0 };
    let mut x = t.x + 14.0;
    let mut y = t.y - hh - 10.0;
    if x + ww > t.bounds.x + t.bounds.w + 20.0 {
        x = t.x - 14.0 - ww;
    }
    if y < t.bounds.y - 30.0 {
        y = t.y + 18.0;
    }
    let r = rect(x, y, ww, hh);
    ui.push_xform(1.0, 0.0, 0.0, t.alpha, 0.0, 0.0);
    ui.draw_elevation(r, corners(12.0), Elevation::Raised, 1.0);
    let border = if ui.mode == ThemeMode::Dark {
        ui.c(Token::Border)
    } else {
        rgba(0, 0, 0, 18)
    };
    let sr = ui.c(Token::SurfaceRaised);
    ui.draw_rect_border(r, corners(12.0), sr, border, 1.0);
    let fg = ui.c(Token::Foreground);
    let sec = ui.c(Token::TextSecondary);
    let mut ty = y + pad;
    ui.draw_text_line(
        FONT_MEDIUM,
        fs,
        x + pad,
        ty + (lh - fh) * 0.5,
        fg,
        title.as_bytes(),
        false,
    );
    ty += lh + 2.0;
    for ((label, value, sw), &vw) in t.rows.iter().zip(&vws) {
        let mut lx = x + pad;
        if sw.a != 0 {
            ui.draw_rect(rect(lx, ty + lh * 0.5 - 4.0, 8.0, 8.0), corners(2.5), *sw);
            lx += 14.0;
        }
        ui.draw_text_line(
            FONT_BODY,
            fs,
            lx,
            ty + (lh - fh) * 0.5,
            sec,
            label.as_bytes(),
            false,
        );
        ui.draw_text_line(
            FONT_MEDIUM,
            fs,
            x + ww - pad - vw,
            ty + (lh - fh) * 0.5,
            fg,
            value.as_bytes(),
            true,
        );
        ty += lh;
    }
    ui.pop_xform();
}

fn viz_hover(ui: &mut Ctx, st: &mut VizState, hover: i32) {
    st.hover = hover;
    if hover >= 0 {
        st.shown = hover;
    }
    ui.tween(&mut st.hover_t, if hover >= 0 { 1.0 } else { 0.0 }, T_HOVER);
}

/// Starts a chart: state, intro. hover is the mark under the pointer this frame.
fn viz_state_get(ui: &mut Ctx, id: Id) -> &'static mut VizState {
    let st = ui.st::<VizState>(id);
    ui.spring(&mut st.intro, 1.0, (0.7, 0.0));
    st
}

fn viz_node(ui: &mut Ctx, id: Id, w: Size, h: Size, paint: PaintFn, hovered: bool) -> i32 {
    let n = ui.node_new(id);
    {
        let nd = ui.node(n);
        nd.w = w;
        nd.h = h;
        nd.paint = Some(paint);
        nd.flags |= NF_PAINT_AFTER;
        if hovered {
            nd.flags |= NF_ON_TOP; // the tooltip over the neighbours
        }
    }
    ui.mark_interactive(n, 0);
    ui.last_id = id;
    n
}

/// Legend: swatch and name per entry, wrapped to width. Returns its height.
fn viz_legend(
    ui: &mut Ctx,
    x: f32,
    y: f32,
    w: f32,
    names: &[String],
    colors: &[Color],
    hl: i32,
    draw: bool,
) -> f32 {
    let fs = ui.fsz(ui.theme.text_xs);
    let lh = 18.0f32;
    let (mut cx, mut cy) = (x, y);
    let fh = ui.font_line_height(FONT_BODY, fs);
    let n = names.len();
    for k in 0..n {
        let nm = &names[k];
        let iw = 14.0 + ui.text_width(FONT_BODY, fs, nm.as_bytes(), false);
        if cx > x && cx + iw > x + w {
            cx = x;
            cy += lh + 4.0;
        }
        if draw {
            let a = if hl >= 0 && hl != k as i32 { 0.45 } else { 1.0 };
            ui.draw_rect(
                rect(cx, cy + lh * 0.5 - 4.0, 8.0, 8.0),
                corners(2.5),
                alpha(colors[k], a),
            );
            let sec = ui.c(Token::TextSecondary);
            ui.draw_text_line(
                FONT_BODY,
                fs,
                cx + 13.0,
                cy + (lh - fh) * 0.5,
                alpha(sec, a),
                nm.as_bytes(),
                false,
            );
        }
        cx += iw + 16.0;
    }
    if n != 0 {
        cy - y + lh
    } else {
        0.0
    }
}

/// align: 0 left, 1 center, 2 right; y is the vertical middle
fn text_at(
    ui: &mut Ctx,
    f: Font,
    size: f32,
    x: f32,
    y: f32,
    align: i32,
    c: Color,
    s: &str,
    tab: bool,
) {
    let fh = ui.font_line_height(f, size);
    // the width is only needed to center or right-align
    let tx = if align == 1 {
        x - ui.text_width(f, size, s.as_bytes(), tab) * 0.5
    } else if align == 2 {
        x - ui.text_width(f, size, s.as_bytes(), tab)
    } else {
        x
    };
    ui.draw_text_line(f, size, tx, y - fh * 0.5, c, s.as_bytes(), tab);
}

/// An item of the treemap, funnel, waffle, split bar, bar list and rings.
#[derive(Clone, Copy, Debug, Default)]
pub struct VizItem<'a> {
    pub label: Option<&'a str>,
    pub value: f32,
    /// default: series palette
    pub color: Color,
}

#[derive(Clone, Default)]
struct Item {
    label: Option<String>,
    value: f32,
    color: Color,
}

impl Item {
    fn lb(&self) -> &str {
        self.label.as_deref().unwrap_or("")
    }
}

/// negatives and NaN count as nothing
fn copy_items(v: &[VizItem], n: usize) -> Vec<Item> {
    (0..n)
        .map(|k| {
            let s = v.get(k).copied().unwrap_or_default();
            Item {
                label: s.label.map(|l| l.to_string()),
                value: if !(s.value >= 0.0) { 0.0 } else { s.value },
                color: s.color,
            }
        })
        .collect()
}

fn pct(part: f32, total: f32) -> String {
    if total <= 0.0 {
        return "0%".to_string();
    }
    let p = part / total * 100.0;
    if p < 10.0 && p != p.floor() {
        format!("{:.1}%", p as f64)
    } else {
        format!("{:.0}%", p as f64)
    }
}

fn opt_labels(l: Option<&[Option<&str>]>, n: usize) -> Option<Vec<Option<String>>> {
    l.map(|l| {
        (0..n)
            .map(|i| l.get(i).copied().flatten().map(|s| s.to_string()))
            .collect()
    })
}

// ---------------------------------------------------------------------------
// Heatmap
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
pub struct HeatmapOpts<'a> {
    pub row_labels: Option<&'a [Option<&'a str>]>,
    pub col_labels: Option<&'a [Option<&'a str>]>,
    /// cell size, default fits the width
    pub cell: f32,
    /// value range, default the data's
    pub min: f32,
    pub max: f32,
    /// hue of the scale, default the accent
    pub color: Color,
    pub format: Option<&'a str>,
    pub width: Size,
}

#[derive(Clone, Copy, Default)]
struct HmGeo {
    lw: f32,
    cell: f32,
    gap: f32,
    gx: f32,
    gy: f32,
    grid_h: f32,
}

fn hm_layout(
    ui: &mut Ctx,
    r: Rect,
    rows: i32,
    cols: i32,
    row_labels: Option<&[Option<String>]>,
    ocell: f32,
) -> HmGeo {
    let mut g = HmGeo::default();
    let fs = ui.fsz(ui.theme.text_xs);
    g.lw = 0.0;
    if let Some(rl) = row_labels {
        for i in 0..rows as usize {
            let s = rl.get(i).and_then(|s| s.as_deref()).unwrap_or("");
            g.lw = fmax(
                g.lw,
                ui.text_width(FONT_BODY, fs, s.as_bytes(), false) + 12.0,
            );
        }
    }
    g.gap = 3.0;
    let avail = (if r.w > 0.0 { r.w } else { 480.0 }) - g.lw;
    g.cell = if ocell > 0.0 {
        ocell
    } else {
        clampf(
            (avail - g.gap * (cols - 1) as f32) / cols.max(1) as f32,
            12.0,
            56.0,
        )
    };
    if ocell <= 0.0 && r.w > 0.0 && g.lw + cols as f32 * (g.cell + g.gap) - g.gap > r.w + 0.5 {
        // a narrow container: tighter gaps and smaller cells rather than spilling out
        g.gap = 2.0;
        g.cell = clampf(
            (avail - g.gap * (cols - 1) as f32) / cols.max(1) as f32,
            6.0,
            12.0,
        );
    }
    g.gx = r.x + g.lw;
    g.gy = r.y;
    g.grid_h = rows as f32 * (g.cell + g.gap) - g.gap;
    g
}

struct HmPaint {
    v: Vec<f32>,
    rows: i32,
    cols: i32,
    lo: f32,
    hi: f32,
    row_labels: Option<Vec<Option<String>>>,
    col_labels: Option<Vec<Option<String>>>,
    cell: f32,
    format: Option<String>,
    base: Color,
    intro: f32,
    hover: i32,
    tip: Tip,
}

fn paint_heatmap(ui: &mut Ctx, n: usize, p: &HmPaint) {
    let r = ui.nodes[n].rect;
    let g = hm_layout(ui, r, p.rows, p.cols, p.row_labels.as_deref(), p.cell);
    let fs = ui.fsz(ui.theme.text_xs);
    let rad = if g.cell >= 18.0 { 4.0 } else { 2.5 };
    for i in 0..p.rows {
        if let Some(Some(s)) = p.row_labels.as_ref().map(|l| l[i as usize].as_ref()) {
            let c = ui.c(Token::TextSecondary);
            text_at(
                ui,
                FONT_BODY,
                fs,
                g.gx - 10.0,
                g.gy + i as f32 * (g.cell + g.gap) + g.cell * 0.5,
                2,
                c,
                s,
                false,
            );
        }
        for j in 0..p.cols {
            let t = (p.v[(i * p.cols + j) as usize] - p.lo) / (p.hi - p.lo);
            let a = clampf(p.intro * 1.8 - j as f32 / p.cols as f32 * 0.8, 0.0, 1.0);
            let c = rect(
                g.gx + j as f32 * (g.cell + g.gap),
                g.gy + i as f32 * (g.cell + g.gap),
                g.cell,
                g.cell,
            );
            let col = mix(viz_empty(ui), viz_seq(ui, p.base, t), a);
            ui.draw_rect(c, corners(rad), col);
        }
    }
    if p.hover >= 0 && p.tip.alpha > 0.01 {
        let i = p.hover / p.cols;
        let j = p.hover % p.cols;
        let c = rect(
            g.gx + j as f32 * (g.cell + g.gap) - 1.5,
            g.gy + i as f32 * (g.cell + g.gap) - 1.5,
            g.cell + 3.0,
            g.cell + 3.0,
        );
        let fg = ui.c(Token::Foreground);
        ui.draw_rect_border(c, corners(rad + 1.5), CLEAR, alpha(fg, p.tip.alpha), 1.5);
    }
    let mut by = g.gy + g.grid_h;
    if let Some(cl) = &p.col_labels {
        let mut last = -1e9f32;
        let muted = ui.c(Token::TextMuted);
        for j in 0..p.cols {
            let s = match &cl[j as usize] {
                Some(s) => s,
                None => continue,
            };
            let cx = g.gx + j as f32 * (g.cell + g.gap) + g.cell * 0.5;
            let w = ui.text_width(FONT_BODY, fs, s.as_bytes(), false);
            if cx - w * 0.5 < last + 6.0 {
                continue;
            }
            text_at(ui, FONT_BODY, fs, cx, by + 13.0, 1, muted, s, false);
            last = cx + w * 0.5;
        }
        by += 22.0;
    }
    // scale
    let fmt = p.format.as_deref();
    let lo = fmt_value(fmt, p.lo);
    let hi = fmt_value(fmt, p.hi);
    let hiw = ui.text_width(FONT_BODY, fs, hi.as_bytes(), true);
    let sw = 120.0f32;
    let sx = g.gx + p.cols as f32 * (g.cell + g.gap) - g.gap - hiw - 8.0 - sw;
    let sy = by + 12.0;
    for k in 0..24 {
        let c = rect(sx + sw * k as f32 / 24.0, sy, sw / 24.0 + 0.5, 8.0);
        let mut cr = corners(0.0);
        if k == 0 {
            cr = Corners {
                tl: 4.0,
                tr: 0.0,
                br: 0.0,
                bl: 4.0,
            };
        }
        if k == 23 {
            cr = Corners {
                tl: 0.0,
                tr: 4.0,
                br: 4.0,
                bl: 0.0,
            };
        }
        let col = viz_seq(ui, p.base, (k as f32 + 0.5) / 24.0);
        ui.draw_rect(c, cr, col);
    }
    let muted = ui.c(Token::TextMuted);
    text_at(ui, FONT_BODY, fs, sx - 8.0, sy + 4.0, 2, muted, &lo, true);
    text_at(
        ui,
        FONT_BODY,
        fs,
        sx + sw + 8.0,
        sy + 4.0,
        0,
        muted,
        &hi,
        true,
    );
    tip_draw(ui, &p.tip);
}

impl Ctx {
    pub fn heatmap(
        &mut self,
        id_str: &str,
        values: &[f32],
        rows: i32,
        cols: i32,
        o: HeatmapOpts,
    ) -> i32 {
        let rows = rows.max(0);
        let cols = cols.max(0);
        let id = self.make_id(id_str);
        let st = viz_state_get(self, id);
        let r = self.interact(id, 0);
        let pr = self.prev_rect(id);
        let row_labels = opt_labels(o.row_labels, rows as usize);
        let col_labels = opt_labels(o.col_labels, cols as usize);
        let g = hm_layout(self, pr, rows, cols, row_labels.as_deref(), o.cell);
        let (mut lo, mut hi) = (o.min, o.max);
        let nv = (rows * cols) as usize;
        let val = |k: usize| values.get(k).copied().unwrap_or(0.0);
        if !(o.max > o.min) {
            lo = 1e30;
            hi = -1e30;
            for k in 0..nv {
                lo = fmin(lo, val(k));
                hi = fmax(hi, val(k));
            }
            if rows * cols == 0 {
                lo = 0.0;
                hi = 1.0;
            }
            if hi <= lo {
                hi = lo + 1.0;
            }
        }
        let mut hover = -1;
        if r.hovered && rows != 0 && cols != 0 {
            let j = ((self.mx - g.gx) / (g.cell + g.gap)).floor() as i32;
            let i = ((self.my - g.gy) / (g.cell + g.gap)).floor() as i32;
            if i >= 0 && i < rows && j >= 0 && j < cols {
                hover = i * cols + j;
            }
        }
        viz_hover(self, st, hover);
        let mut p = HmPaint {
            v: (0..nv).map(val).collect(),
            rows,
            cols,
            lo,
            hi,
            row_labels: row_labels.clone(),
            col_labels: col_labels.clone(),
            cell: o.cell,
            format: o.format.map(|s| s.to_string()),
            base: viz_base(self, o.color),
            intro: st.intro.x,
            hover: if st.hover_t > 0.01 { st.shown } else { -1 },
            tip: Tip::default(),
        };
        if p.hover >= (rows * cols) {
            p.hover = -1;
        }
        if p.hover >= 0 {
            let i = (p.hover / cols) as usize;
            let j = (p.hover % cols) as usize;
            p.tip.alpha = st.hover_t;
            p.tip.x = self.mx;
            p.tip.y = self.my;
            p.tip.bounds = pr;
            let rl = match row_labels.as_ref().and_then(|l| l[i].clone()) {
                Some(s) => s,
                None => format!("Row {}", i + 1),
            };
            let cl = match col_labels.as_ref().and_then(|l| l[j].clone()) {
                Some(s) => s,
                None => format!("{}", j + 1),
            };
            p.tip.title = Some(format!("{} \u{b7} {}", rl, cl));
            let v = val(p.hover as usize);
            let sw = viz_seq(self, p.base, (v - lo) / (hi - lo));
            p.tip.row("Value", fmt_value(o.format, v), sw);
        }
        let h = g.grid_h + (if o.col_labels.is_some() { 22.0 } else { 0.0 }) + 30.0;
        let w = if o.width.kind != SizeKind::Fit {
            o.width
        } else if o.cell > 0.0 {
            px(g.lw + cols as f32 * (g.cell + g.gap) - g.gap)
        } else {
            FILL
        };
        let hov = hover >= 0;
        viz_node(
            self,
            id,
            w,
            px(h),
            Rc::new(move |ui: &mut Ctx, k: usize| paint_heatmap(ui, k, &p)),
            hov,
        );
        if hover >= 0 {
            self.set_cursor(Cursor::Hand);
        }
        if r.clicked {
            hover
        } else {
            -1
        }
    }
}

// ---------------------------------------------------------------------------
// Calendar heatmap
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
pub struct CalendarHeatmapOpts<'a> {
    pub cell: f32,
    pub color: Color,
    pub format: Option<&'a str>,
    pub unit: Option<&'a str>,
}

struct CalPaint {
    v: Vec<f32>,
    days: i32,
    wd0: i32,
    weeks: i32,
    base_day: i32,
    maxv: f32,
    total: f32,
    cell: f32,
    gap: f32,
    base: Color,
    format: Option<String>,
    unit: Option<String>,
    intro: f32,
    hover: i32,
    tip: Tip,
}

const MON3: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const WD3: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

fn cal_level(v: f32, maxv: f32) -> i32 {
    if v <= 0.0 || maxv <= 0.0 {
        return 0;
    }
    let l = 1 + (v / maxv * 4.0 - 0.0001).floor() as i32;
    l.clamp(1, 4)
}

fn cal_color(ui: &Ctx, base: Color, level: i32) -> Color {
    if level == 0 {
        return viz_empty(ui);
    }
    const T: [f32; 5] = [0.0, 0.08, 0.38, 0.68, 1.0];
    viz_seq(ui, base, T[level as usize])
}

const CAL_LW: f32 = 32.0;
const CAL_TOP: f32 = 20.0;

fn paint_calendar(ui: &mut Ctx, n: usize, p: &CalPaint) {
    let r = ui.nodes[n].rect;
    let fs = ui.fsz(ui.theme.text_xs);
    let step = p.cell + p.gap;
    let gx = r.x + CAL_LW;
    let gy = r.y + CAL_TOP;
    let rad = if p.cell >= 12.0 { 3.0 } else { 2.0 };
    let muted = ui.c(Token::TextMuted);
    let mut k = 0;
    while k < 5 {
        text_at(
            ui,
            FONT_BODY,
            fs,
            r.x,
            gy + k as f32 * step + p.cell * 0.5,
            0,
            muted,
            WD3[k],
            false,
        );
        k += 2;
    }
    let mut last_end = -1e9f32;
    for w in 0..p.weeks {
        let first = w * 7 - p.wd0; // day index of this column's Monday
        let dd = date_from_days(p.base_day + first.max(0));
        let starts = if first <= 0 { w == 0 } else { dd.day <= 7 };
        let x = gx + w as f32 * step;
        if starts && x > last_end + 4.0 && w < p.weeks - 1 {
            text_at(
                ui,
                FONT_BODY,
                fs,
                x,
                r.y + 8.0,
                0,
                muted,
                MON3[(dd.month - 1) as usize],
                false,
            );
            last_end = x + ui.text_width(
                FONT_BODY,
                fs,
                MON3[(dd.month - 1) as usize].as_bytes(),
                false,
            );
        }
        for k in 0..7 {
            let di = first + k;
            if di < 0 || di >= p.days {
                continue;
            }
            let lv = cal_level(p.v[di as usize], p.maxv);
            let a = clampf(p.intro * 1.8 - w as f32 / p.weeks as f32 * 0.8, 0.0, 1.0);
            let c = rect(x, gy + k as f32 * step, p.cell, p.cell);
            let col = mix(viz_empty(ui), cal_color(ui, p.base, lv), a);
            ui.draw_rect(c, corners(rad), col);
            if di == p.hover && p.tip.alpha > 0.01 {
                let fg = ui.c(Token::Foreground);
                ui.draw_rect_border(
                    rect(c.x - 1.5, c.y - 1.5, c.w + 3.0, c.h + 3.0),
                    corners(rad + 1.5),
                    CLEAR,
                    alpha(fg, p.tip.alpha),
                    1.5,
                );
            }
        }
    }
    // legend
    let ly = gy + 7.0 * step + 12.0;
    let lx = gx + p.weeks as f32 * step - p.gap;
    let sz = fmin(p.cell, 12.0);
    let more_w = ui.text_width(FONT_BODY, fs, b"More", false);
    let mut x = lx - more_w;
    text_at(ui, FONT_BODY, fs, x, ly + sz * 0.5, 0, muted, "More", false);
    x -= 6.0;
    for lv in (0..=4).rev() {
        x -= sz;
        let c = cal_color(ui, p.base, lv);
        ui.draw_rect(rect(x, ly, sz, sz), corners(rad), c);
        x -= 3.0;
    }
    text_at(
        ui,
        FONT_BODY,
        fs,
        x - 3.0,
        ly + sz * 0.5,
        2,
        muted,
        "Less",
        false,
    );
    if let Some(u) = &p.unit {
        let s = format!("{} {}", fmt_value(p.format.as_deref(), p.total), u);
        let sec = ui.c(Token::TextSecondary);
        text_at(ui, FONT_BODY, fs, gx, ly + sz * 0.5, 0, sec, &s, true);
    }
    tip_draw(ui, &p.tip);
}

impl Ctx {
    pub fn calendar_heatmap(
        &mut self,
        id_str: &str,
        start: Date,
        values: &[f32],
        days: i32,
        o: CalendarHeatmapOpts,
    ) -> i32 {
        let mut days = days.max(0);
        let mut values = values;
        let id = self.make_id(id_str);
        let st = viz_state_get(self, id);
        let r = self.interact(id, 0);
        let pr = self.prev_rect(id);
        let mut base = date_to_days(start);
        let mut wd0 = ((base + 3) % 7 + 7) % 7; // 0 = Monday
        let mut weeks = (wd0 + days + 6) / 7;
        let cell = if o.cell > 0.0 { o.cell } else { 11.0 };
        let gap = if cell >= 10.0 { 3.0 } else { 2.0 };
        let step = cell + gap;
        let full_w = CAL_LW + weeks as f32 * step - gap;
        if pr.w > 0.0 && pr.w + 0.5 < full_w {
            // narrower than the whole range: show the most recent weeks that fit
            let fit = (((pr.w - CAL_LW + gap) / step).floor() as i32).max(1);
            if fit < weeks {
                let skip = (weeks - fit) * 7 - wd0;
                values = &values[(skip as usize).min(values.len())..];
                days -= skip;
                base += skip;
                wd0 = 0;
                weeks = fit;
            }
        }
        let val = |k: i32| values.get(k as usize).copied().unwrap_or(0.0);
        let (mut maxv, mut total) = (0.0f32, 0.0f32);
        for k in 0..days {
            maxv = fmax(maxv, val(k));
            total += if val(k) > 0.0 { val(k) } else { 0.0 };
        }
        let mut hover = -1;
        if r.hovered {
            let w = ((self.mx - pr.x - CAL_LW) / step).floor() as i32;
            let k = ((self.my - pr.y - CAL_TOP) / step).floor() as i32;
            if w >= 0 && w < weeks && k >= 0 && k < 7 {
                let di = w * 7 - wd0 + k;
                if di >= 0 && di < days {
                    hover = di;
                }
            }
        }
        viz_hover(self, st, hover);
        let mut p = CalPaint {
            v: (0..days).map(val).collect(),
            days,
            wd0,
            weeks,
            base_day: base,
            maxv,
            total,
            cell,
            gap,
            base: viz_base(self, o.color),
            format: o.format.map(|s| s.to_string()),
            unit: o.unit.map(|s| s.to_string()),
            intro: st.intro.x,
            hover: if st.hover_t > 0.01 && st.shown < days {
                st.shown
            } else {
                -1
            },
            tip: Tip::default(),
        };
        if p.hover >= 0 {
            let dd = date_from_days(base + p.hover);
            let wd = ((base + p.hover + 3) % 7 + 7) % 7;
            p.tip.alpha = st.hover_t;
            p.tip.x = self.mx;
            p.tip.y = self.my;
            p.tip.bounds = pr;
            p.tip.title = Some(format!(
                "{}, {} {}, {}",
                WD3[wd as usize],
                MON3[(dd.month - 1) as usize],
                dd.day,
                dd.year
            ));
            let v = val(p.hover);
            let col = cal_color(self, p.base, cal_level(v, maxv));
            p.tip
                .row(o.unit.unwrap_or("Value"), fmt_value(o.format, v), col);
        }
        let h = CAL_TOP + 7.0 * step - gap + 12.0 + fmin(cell, 12.0) + 2.0;
        let hov = hover >= 0;
        let node = viz_node(
            self,
            id,
            FIT,
            px(h),
            Rc::new(move |ui: &mut Ctx, k: usize| paint_calendar(ui, k, &p)),
            hov,
        );
        self.soft_width(node, FIT, full_w);
        if r.clicked {
            hover
        } else {
            -1
        }
    }
}

// ---------------------------------------------------------------------------
// Treemap
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
pub struct TreemapOpts<'a> {
    pub width: Size,
    pub height: f32,
    pub format: Option<&'a str>,
}

fn sq_worst(v: &[f32], sum: f32, side: f32) -> f32 {
    let (mut mx, mut mn) = (0.0f32, 1e30f32);
    for &x in v {
        mx = fmax(mx, x);
        mn = fmin(mn, x);
    }
    let s2 = side * side;
    let sum2 = sum * sum;
    if mn <= 0.0 || sum2 <= 0.0 {
        return 1e30;
    }
    fmax(s2 * mx / sum2, sum2 / (s2 * mn))
}

/// squarified layout of areas (sorted, largest first) into r
fn squarify(v: &[f32], n: usize, mut r: Rect, out: &mut [Rect]) {
    let mut i = 0;
    while i < n {
        let side = fmin(r.w, r.h);
        if side <= 0.0 {
            while i < n {
                out[i] = rect(r.x, r.y, 0.0, 0.0);
                i += 1;
            }
            return;
        }
        let mut j = i;
        let mut sum = 0.0f32;
        let mut worst = 1e30f32;
        while j < n {
            let s2 = sum + v[j];
            let w = sq_worst(&v[i..=j], s2, side);
            if j > i && w > worst {
                break;
            }
            worst = w;
            sum = s2;
            j += 1;
        }
        let thick = sum / side;
        if r.w >= r.h {
            let mut y = r.y;
            for k in i..j {
                let h = if thick > 0.0 { v[k] / thick } else { 0.0 };
                out[k] = rect(r.x, y, thick, h);
                y += h;
            }
            r.x += thick;
            r.w -= thick;
        } else {
            let mut x = r.x;
            for k in i..j {
                let w = if thick > 0.0 { v[k] / thick } else { 0.0 };
                out[k] = rect(x, r.y, w, thick);
                x += w;
            }
            r.y += thick;
            r.h -= thick;
        }
        i = j;
    }
}

struct TmPaint {
    items: Vec<Item>,
    order: Vec<usize>,
    total: f32,
    format: Option<String>,
    intro: f32,
    hover: i32,
    tip: Tip,
}

/// explicit colors stay; the rest are shades of one hue, darker for more
fn tm_color(ui: &Ctx, items: &[Item], order: &[usize], idx: usize) -> Color {
    if items[idx].color.is_set() {
        return ui.color_of(items[idx].color);
    }
    let top = items[order[0]].value;
    let t = if top > 0.0 {
        items[idx].value / top
    } else {
        0.0
    };
    viz_seq(ui, viz_base(ui, Color::default()), 0.12 + 0.88 * t)
}

/// indexed by rank
fn tm_layout(r: Rect, items: &[Item], order: &[usize], n: usize, total: f32) -> Vec<Rect> {
    let mut a = vec![0.0f32; n.max(1)];
    let mut out = vec![Rect::default(); n.max(1)];
    let area = r.w * r.h;
    let mut m = 0;
    for k in 0..n {
        a[k] = if total > 0.0 {
            items[order[k]].value / total * area
        } else {
            0.0
        };
        if a[k] > 0.0 {
            m = k + 1;
        }
    }
    squarify(&a, m, r, &mut out);
    for k in m..n {
        out[k] = rect(r.x, r.y, 0.0, 0.0);
    }
    out
}

fn paint_treemap(ui: &mut Ctx, nd: usize, p: &TmPaint) {
    let r = ui.nodes[nd].rect;
    let count = p.items.len();
    let rc = tm_layout(r, &p.items, &p.order, count, p.total);
    let fs = ui.fsz(ui.theme.text_sm);
    let fx = ui.fsz(ui.theme.text_xs);
    for k in 0..count {
        let idx = p.order[k];
        let c = rect(rc[k].x + 1.0, rc[k].y + 1.0, rc[k].w - 2.0, rc[k].h - 2.0);
        if c.w <= 0.5 || c.h <= 0.5 {
            continue;
        }
        let a = clampf(p.intro * 1.6 - k as f32 / count as f32 * 0.6, 0.0, 1.0);
        let s = 0.92 + 0.08 * a;
        let sc = rect(
            c.x + c.w * (1.0 - s) * 0.5,
            c.y + c.h * (1.0 - s) * 0.5,
            c.w * s,
            c.h * s,
        );
        let mut col = tm_color(ui, &p.items, &p.order, idx);
        let hov = idx as i32 == p.hover;
        if p.hover >= 0 && p.tip.alpha > 0.01 && !hov {
            col = mix(col, ui.c(Token::Surface), 0.35 * p.tip.alpha);
        }
        let rad = fmin(8.0, fmin(c.w, c.h) * 0.25);
        ui.draw_rect(sc, corners(rad), alpha(col, a));
        if c.w > 56.0 && c.h > 30.0 && p.items[idx].label.is_some() {
            let tc = text_on(col);
            ui.push_clip(c);
            let lh = ui.font_line_height(FONT_MEDIUM, fs);
            ui.draw_text_line(
                FONT_MEDIUM,
                fs,
                c.x + 10.0,
                c.y + 8.0,
                alpha(tc, a),
                p.items[idx].lb().as_bytes(),
                false,
            );
            if c.h > 48.0 {
                let v = fmt_value(p.format.as_deref(), p.items[idx].value);
                ui.draw_text_line(
                    FONT_BODY,
                    fx,
                    c.x + 10.0,
                    c.y + 8.0 + lh,
                    alpha(tc, a * 0.75),
                    v.as_bytes(),
                    true,
                );
            }
            ui.pop_clip();
        }
    }
    tip_draw(ui, &p.tip);
}

impl Ctx {
    pub fn treemap(&mut self, id_str: &str, items_in: &[VizItem], o: TreemapOpts) -> i32 {
        let count = items_in.len();
        let id = self.make_id(id_str);
        let st = viz_state_get(self, id);
        let r = self.interact(id, 0);
        let pr = self.prev_rect(id);
        let items = copy_items(items_in, count);
        let mut order: Vec<usize> = (0..count).collect();
        let mut total = 0.0f32;
        for k in 0..count {
            total += items[k].value;
        }
        for a in 1..count {
            // largest first, stable
            let v = order[a];
            let mut b = a as i32 - 1;
            while b >= 0 && items[order[b as usize]].value < items[v].value {
                order[(b + 1) as usize] = order[b as usize];
                b -= 1;
            }
            order[(b + 1) as usize] = v;
        }
        let mut hover = -1;
        if r.hovered && pr.w > 0.0 {
            let rc = tm_layout(pr, &items, &order, count, total);
            for k in 0..count {
                if self.mx >= rc[k].x
                    && self.mx < rc[k].x + rc[k].w
                    && self.my >= rc[k].y
                    && self.my < rc[k].y + rc[k].h
                {
                    hover = order[k] as i32;
                }
            }
        }
        viz_hover(self, st, hover);
        let mut p = TmPaint {
            items,
            order,
            total,
            format: o.format.map(|s| s.to_string()),
            intro: st.intro.x,
            hover: if st.hover_t > 0.01 && (st.shown as usize) < count {
                st.shown
            } else {
                -1
            },
            tip: Tip::default(),
        };
        if p.hover >= 0 {
            p.tip.alpha = st.hover_t;
            p.tip.x = self.mx;
            p.tip.y = self.my;
            p.tip.bounds = pr;
            let h = p.hover as usize;
            p.tip.title = Some(p.items[h].lb().to_string());
            let col = tm_color(self, &p.items, &p.order, h);
            p.tip
                .row("Value", fmt_value(o.format, p.items[h].value), col);
            p.tip.row("Share", pct(p.items[h].value, total), CLEAR);
        }
        let hov = hover >= 0;
        viz_node(
            self,
            id,
            if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            },
            px(if o.height > 0.0 { o.height } else { 300.0 }),
            Rc::new(move |ui: &mut Ctx, k: usize| paint_treemap(ui, k, &p)),
            hov,
        );
        if hover >= 0 {
            self.set_cursor(Cursor::Hand);
        }
        if r.clicked {
            hover
        } else {
            -1
        }
    }
}

// ---------------------------------------------------------------------------
// Radar
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
pub struct RadarOpts<'a> {
    pub size: f32,
    pub max: f32,
    pub format: Option<&'a str>,
    pub no_legend: bool,
}

struct RSeries {
    name: Option<String>,
    values: Vec<f32>,
    color: Color,
}

struct RadarPaint {
    series: Vec<RSeries>,
    axes: Vec<String>,
    maxv: f32,
    step: f32,
    format: Option<String>,
    no_legend: bool,
    size: f32,
    intro: f32,
    hover: i32,
    tip: Tip,
}

fn paint_radar(ui: &mut Ctx, nd: usize, p: &RadarPaint) {
    let r = ui.nodes[nd].rect;
    let rr_ = p.size * 0.5;
    let c = vec2(r.x + r.w * 0.5, r.y + 26.0 + rr_);
    let fs = ui.fsz(ui.theme.text_xs);
    let na = p.axes.len();
    if na < 3 {
        return;
    }
    let count = p.series.len();
    let mut dir = vec![Vec2::default(); na];
    for i in 0..na {
        let a = -PI * 0.5 + 2.0 * PI * i as f32 / na as f32;
        dir[i].x = a.cos();
        dir[i].y = a.sin();
    }
    // grid
    let rings = ((p.maxv / p.step).round() as i32).clamp(1, 8);
    let mut pts = vec![Vec2::default(); na];
    let mut grid_labels = [Rect::default(); 8];
    // ring values go on the spoke where no series point sits near a ring, so numbers and data never collide
    let mut lab_spoke = 0usize;
    let mut best = 1e9f32;
    for i in 0..na {
        let mut cost = 0.0f32;
        for k in 0..count {
            let v = if i < p.series[k].values.len() {
                p.series[k].values[i] / p.maxv
            } else {
                0.0
            };
            for g in 1..rings {
                cost += fmax(0.0, 1.0 - (v - g as f32 / rings as f32).abs() / 0.2);
            }
        }
        cost += dir[i].x.abs() * 0.6; // numbers read best stacked on a vertical spoke
        if cost < best - 1e-4 {
            best = cost;
            lab_spoke = i;
        }
    }
    let border = ui.c(Token::Border);
    let subtle = ui.c(Token::BorderSubtle);
    for g in 1..=rings {
        let rr = rr_ * g as f32 / rings as f32;
        for i in 0..na {
            pts[i].x = c.x + dir[i].x * rr;
            pts[i].y = c.y + dir[i].y * rr;
        }
        ui.draw_polyline(&pts, 1.0, if g == rings { border } else { subtle }, true);
        let gl = fmt_value(p.format.as_deref(), p.step * g as f32);
        let gw = ui.text_width(FONT_BODY, fs * 0.92, gl.as_bytes(), true);
        let at = vec2(
            c.x + dir[lab_spoke].x * rr - gw * 0.5,
            c.y + dir[lab_spoke].y * rr,
        );
        grid_labels[(g - 1) as usize] = rect(at.x, at.y, gw, 0.0);
    }
    let strong = ui.c(Token::BorderStrong);
    let fg = ui.c(Token::Foreground);
    let sec = ui.c(Token::TextSecondary);
    for i in 0..na {
        let h = i as i32 == p.hover && p.tip.alpha > 0.01;
        ui.draw_line(
            c,
            vec2(c.x + dir[i].x * rr_, c.y + dir[i].y * rr_),
            if h { 1.5 } else { 1.0 },
            if h {
                mix(subtle, strong, p.tip.alpha)
            } else {
                subtle
            },
        );
        let lx = c.x + dir[i].x * (rr_ + 14.0);
        let mut ly = c.y + dir[i].y * (rr_ + 12.0);
        let al = if dir[i].x > 0.3 {
            0
        } else if dir[i].x < -0.3 {
            2
        } else {
            1
        };
        if al == 1 {
            ly += dir[i].y * 4.0;
        }
        text_at(
            ui,
            if h { FONT_MEDIUM } else { FONT_BODY },
            fs,
            lx,
            ly,
            al,
            if h { fg } else { sec },
            &p.axes[i],
            false,
        );
    }
    // ring values sit on the grid, under the data: the inner rings only, the outer one meets the axis names
    let surface = ui.c(Token::Surface);
    let muted = ui.c(Token::TextMuted);
    let mut g = 1;
    while g < rings || (rings == 1 && g == 1) {
        let q = grid_labels[(g - 1) as usize];
        ui.draw_rect(
            rect(q.x - 3.0, q.y - 7.0, q.w + 6.0, 14.0),
            corners(7.0),
            surface,
        );
        let s = fmt_value(p.format.as_deref(), p.step * g as f32);
        text_at(ui, FONT_BODY, fs * 0.92, q.x, q.y, 0, muted, &s, true);
        g += 1;
    }
    // series
    let dark = ui.mode == ThemeMode::Dark;
    for k in 0..count {
        let s = &p.series[k];
        let col = viz_color(ui, s.color, k);
        for i in 0..na {
            let v = if i < s.values.len() {
                clampf(s.values[i] / p.maxv, 0.0, 1.15)
            } else {
                0.0
            };
            let e = clampf(p.intro, 0.0, 1.0);
            pts[i].x = c.x + dir[i].x * rr_ * v * e;
            pts[i].y = c.y + dir[i].y * rr_ * v * e;
        }
        // only the last series is filled: stacked translucent fills mix into a muddy third color
        let fa = (if k == count - 1 {
            if count > 1 {
                0.14
            } else {
                0.18
            }
        } else {
            0.0
        }) * (if dark { 1.3 } else { 1.0 });
        let fill = alpha(col, fa);
        let mut vv = Vec::with_capacity(na + 1);
        vv.push(CVert {
            x: c.x,
            y: c.y,
            c: fill,
        });
        for i in 0..na {
            vv.push(CVert {
                x: pts[i].x,
                y: pts[i].y,
                c: fill,
            });
        }
        let mut idx = Vec::with_capacity(na * 3);
        for i in 0..na {
            idx.push(0u32);
            idx.push((i + 1) as u32);
            idx.push(((i + 1) % na + 1) as u32);
        }
        ui.draw_triangles(&vv, &idx);
        ui.draw_polyline(&pts, 2.0, col, true);
        for i in 0..na {
            let h = i as i32 == p.hover && p.tip.alpha > 0.01;
            let rr = if h { 4.5 } else { 3.0 };
            ui.draw_circle(pts[i], rr + 1.5, surface);
            ui.draw_circle(pts[i], rr, col);
        }
    }
    if count >= 2 && !p.no_legend {
        let names: Vec<String> = p
            .series
            .iter()
            .map(|s| s.name.clone().unwrap_or_default())
            .collect();
        let cols: Vec<Color> = (0..count)
            .map(|k| viz_color(ui, p.series[k].color, k))
            .collect();
        let mut lw = 0.0f32;
        for k in 0..count {
            lw += 14.0 + ui.text_width(FONT_BODY, fs, names[k].as_bytes(), false) + 16.0;
        }
        lw = fmin(lw - 16.0, r.w);
        viz_legend(
            ui,
            r.x + (r.w - lw) * 0.5,
            c.y + rr_ + 34.0,
            lw + 1.0,
            &names,
            &cols,
            -1,
            true,
        );
    }
    tip_draw(ui, &p.tip);
}

impl Ctx {
    pub fn radar_chart(
        &mut self,
        id_str: &str,
        series: &[Series],
        axes: &[&str],
        o: RadarOpts,
    ) -> i32 {
        let count = series.len();
        let na = axes.len();
        let id = self.make_id(id_str);
        let st = viz_state_get(self, id);
        let r = self.interact(id, 0);
        let pr = self.prev_rect(id);
        let size = if o.size > 0.0 { o.size } else { 260.0 };
        let mut maxv = 0.0f32;
        for k in 0..count {
            for i in 0..series[k].values.len().min(na) {
                maxv = fmax(maxv, series[k].values[i]);
            }
        }
        let (hi, step);
        if o.max > 0.0 {
            hi = o.max;
            step = o.max / 4.0;
        } else {
            let (_, h, s) = nice_range(0.0, if maxv > 0.0 { maxv } else { 1.0 }, 4);
            hi = h;
            step = s;
        }
        let mut hover = -1;
        if r.hovered && na >= 3 {
            let rr = size * 0.5;
            let cx = pr.x + pr.w * 0.5;
            let cy = pr.y + 26.0 + rr;
            let dx = self.mx - cx;
            let dy = self.my - cy;
            if dx * dx + dy * dy < (rr + 36.0) * (rr + 36.0) {
                let mut a = dy.atan2(dx) + PI * 0.5;
                if a < 0.0 {
                    a += 2.0 * PI;
                }
                hover = (a / (2.0 * PI) * na as f32).round() as i32 % na as i32;
            }
        }
        viz_hover(self, st, hover);
        let mut p = RadarPaint {
            series: series
                .iter()
                .map(|s| RSeries {
                    name: s.name.map(|n| n.to_string()),
                    values: s.values.to_vec(),
                    color: s.color,
                })
                .collect(),
            axes: axes.iter().map(|s| s.to_string()).collect(),
            maxv: hi,
            step,
            format: o.format.map(|s| s.to_string()),
            no_legend: o.no_legend,
            size,
            intro: st.intro.x,
            hover: if st.hover_t > 0.01 && (st.shown as usize) < na {
                st.shown
            } else {
                -1
            },
            tip: Tip::default(),
        };
        if p.hover >= 0 {
            p.tip.alpha = st.hover_t;
            p.tip.x = self.mx;
            p.tip.y = self.my;
            p.tip.bounds = pr;
            let h = p.hover as usize;
            p.tip.title = Some(axes[h].to_string());
            for k in 0..count {
                let v = if h < series[k].values.len() {
                    fmt_value(o.format, series[k].values[h])
                } else {
                    "-".to_string()
                };
                let col = viz_color(self, series[k].color, k);
                p.tip.row(series[k].name.unwrap_or(""), v, col);
            }
        }
        let h = size
            + 52.0
            + if count >= 2 && !o.no_legend {
                30.0
            } else {
                0.0
            };
        let hov = hover >= 0;
        viz_node(
            self,
            id,
            px(size + 180.0),
            px(h),
            Rc::new(move |ui: &mut Ctx, k: usize| paint_radar(ui, k, &p)),
            hov,
        );
        if r.clicked {
            hover
        } else {
            -1
        }
    }
}

// ---------------------------------------------------------------------------
// Funnel
// ---------------------------------------------------------------------------

const FN_ROW: f32 = 40.0;
const FN_LINK: f32 = 14.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct FunnelOpts<'a> {
    pub width: Size,
    pub height: f32,
    pub format: Option<&'a str>,
    pub color: Color,
}

struct FnPaint {
    items: Vec<Item>,
    maxv: f32,
    format: Option<String>,
    base: Color,
    intro: f32,
    hover: i32,
    tip: Tip,
    lw: f32,
}

fn paint_funnel(ui: &mut Ctx, nd: usize, p: &FnPaint) {
    let r = ui.nodes[nd].rect;
    let count = p.items.len();
    let fs = ui.fsz(ui.theme.text_sm);
    let fx = ui.fsz(ui.theme.text_xs);
    let rw = 64.0f32;
    let bx = r.x + p.lw;
    let bw = r.w - p.lw - rw;
    let cx = bx + bw * 0.5;
    let (mut prev_x0, mut prev_x1, mut prev_y) = (0.0f32, 0.0f32, 0.0f32);
    let surface = ui.c(Token::Surface);
    let fg = ui.c(Token::Foreground);
    let muted = ui.c(Token::TextMuted);
    for k in 0..count {
        let y = r.y + k as f32 * (FN_ROW + FN_LINK);
        let e = clampf(p.intro * 1.6 - k as f32 / count as f32 * 0.6, 0.0, 1.0);
        let frac = if p.maxv > 0.0 {
            p.items[k].value / p.maxv
        } else {
            0.0
        };
        let w = fmax(6.0, bw * frac * e);
        let x0 = cx - w * 0.5;
        let x1 = cx + w * 0.5;
        let mut col = if p.items[k].color.is_set() {
            ui.color_of(p.items[k].color)
        } else {
            mix(p.base, surface, 0.13 * k as f32)
        };
        let hov = k as i32 == p.hover && p.tip.alpha > 0.01;
        if p.hover >= 0 && !hov {
            col = mix(col, surface, 0.3 * p.tip.alpha);
        }
        if k > 0 {
            let q = [
                vec2(prev_x0, prev_y),
                vec2(prev_x1, prev_y),
                vec2(x1, y),
                vec2(x0, y),
            ];
            ui.draw_polygon(&q, alpha(col, 0.16));
        }
        ui.draw_rect(rect(x0, y, w, FN_ROW), corners(8.0), col);
        let vs = fmt_value(p.format.as_deref(), p.items[k].value);
        let vw = ui.text_width(FONT_MEDIUM, fs, vs.as_bytes(), true);
        if vw + 20.0 < w {
            text_at(
                ui,
                FONT_MEDIUM,
                fs,
                cx,
                y + FN_ROW * 0.5,
                1,
                text_on(col),
                &vs,
                true,
            );
        } else {
            text_at(
                ui,
                FONT_MEDIUM,
                fs,
                x1 + 8.0,
                y + FN_ROW * 0.5,
                0,
                fg,
                &vs,
                true,
            );
        }
        text_at(
            ui,
            if hov { FONT_MEDIUM } else { FONT_BODY },
            fs,
            r.x,
            y + FN_ROW * 0.5,
            0,
            fg,
            p.items[k].lb(),
            false,
        );
        let pc = pct(p.items[k].value, p.items[0].value);
        // the second stage's step and overall rates are the same number: say it once
        text_at(
            ui,
            FONT_MEDIUM,
            fs,
            r.x + r.w,
            y + FN_ROW * 0.5 - if k > 1 { 7.0 } else { 0.0 },
            2,
            fg,
            &pc,
            true,
        );
        if k > 1 {
            let s = format!(
                "{} of previous",
                pct(p.items[k].value, p.items[k - 1].value)
            );
            text_at(
                ui,
                FONT_BODY,
                fx,
                r.x + r.w,
                y + FN_ROW * 0.5 + 9.0,
                2,
                muted,
                &s,
                true,
            ); // step conversion, said plainly
        }
        prev_x0 = x0;
        prev_x1 = x1;
        prev_y = y + FN_ROW;
    }
    tip_draw(ui, &p.tip);
}

impl Ctx {
    pub fn funnel(&mut self, id_str: &str, stages: &[VizItem], o: FunnelOpts) -> i32 {
        let count = stages.len();
        let id = self.make_id(id_str);
        let st = viz_state_get(self, id);
        let r = self.interact(id, 0);
        let pr = self.prev_rect(id);
        let items = copy_items(stages, count);
        let mut maxv = 0.0f32;
        let mut lw = 0.0f32;
        let fs = self.fsz(self.theme.text_sm);
        for k in 0..count {
            maxv = fmax(maxv, items[k].value);
            lw = fmax(
                lw,
                self.text_width(FONT_MEDIUM, fs, items[k].lb().as_bytes(), false),
            );
        }
        lw += 20.0;
        let mut hover = -1;
        if r.hovered {
            let k = ((self.my - pr.y + FN_LINK * 0.5) / (FN_ROW + FN_LINK)).floor() as i32;
            if k >= 0 && (k as usize) < count {
                hover = k;
            }
        }
        viz_hover(self, st, hover);
        let mut p = FnPaint {
            items,
            maxv,
            format: o.format.map(|s| s.to_string()),
            base: viz_base(self, o.color),
            intro: st.intro.x,
            hover: if st.hover_t > 0.01 && (st.shown as usize) < count {
                st.shown
            } else {
                -1
            },
            tip: Tip::default(),
            lw,
        };
        if p.hover >= 0 {
            let k = p.hover as usize;
            p.tip.alpha = st.hover_t;
            p.tip.x = self.mx;
            p.tip.y = self.my;
            p.tip.bounds = pr;
            p.tip.title = Some(p.items[k].lb().to_string());
            p.tip
                .row("Count", fmt_value(o.format, p.items[k].value), CLEAR);
            p.tip.row(
                "Of the first stage",
                pct(p.items[k].value, p.items[0].value),
                CLEAR,
            );
            if k > 0 {
                p.tip.row(
                    "From the stage before",
                    pct(p.items[k].value, p.items[k - 1].value),
                    CLEAR,
                );
            }
        }
        let h = count as f32 * FN_ROW + (count as i32 - 1).max(0) as f32 * FN_LINK;
        let hov = hover >= 0;
        viz_node(
            self,
            id,
            if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            },
            px(h),
            Rc::new(move |ui: &mut Ctx, k: usize| paint_funnel(ui, k, &p)),
            hov,
        );
        if r.clicked {
            hover
        } else {
            -1
        }
    }
}

// ---------------------------------------------------------------------------
// Sankey
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
pub struct SankeyLink {
    pub from: i32,
    pub to: i32,
    pub value: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SankeyOpts<'a> {
    pub width: Size,
    pub height: f32,
    pub format: Option<&'a str>,
    pub node_width: f32,
}

#[derive(Default)]
struct SkGeo {
    nn: usize,
    links: Vec<SankeyLink>,
    node: Vec<Rect>,
    /// each link's band top at the source and the target
    sy: Vec<f32>,
    ty: Vec<f32>,
    /// points per unit
    k: f32,
    in_: Vec<f32>,
    out: Vec<f32>,
    col: Vec<i32>,
    maxcol: i32,
    /// palette slot: sources in order, the rest inherit their main inflow
    color: Vec<i32>,
}

fn sk_layout(
    ui: &mut Ctx,
    r: Rect,
    names: &[String],
    links_in: &[SankeyLink],
    nw: f32,
    fmt: Option<&str>,
) -> SkGeo {
    let nn = names.len();
    let mut g = SkGeo::default();
    g.nn = nn;
    for l in links_in {
        if l.from >= 0
            && (l.from as usize) < nn
            && l.to >= 0
            && (l.to as usize) < nn
            && l.from != l.to
            && l.value > 0.0
        {
            g.links.push(*l);
        }
    }
    let nl = g.links.len();
    g.node = vec![Rect::default(); nn.max(1)];
    g.sy = vec![0.0; nl.max(1)];
    g.ty = vec![0.0; nl.max(1)];
    g.in_ = vec![0.0; nn.max(1)];
    g.out = vec![0.0; nn.max(1)];
    g.col = vec![0; nn.max(1)];
    for l in 0..nl {
        g.out[g.links[l].from as usize] += g.links[l].value;
        g.in_[g.links[l].to as usize] += g.links[l].value;
    }
    // depth: longest path from a source (bounded, so cycles cannot hang)
    for _ in 0..nn {
        let mut ch = false;
        for l in 0..nl {
            let a = g.links[l].from as usize;
            let b = g.links[l].to as usize;
            if g.col[b] < g.col[a] + 1 && g.col[a] + 1 < nn as i32 {
                g.col[b] = g.col[a] + 1;
                ch = true;
            }
        }
        if !ch {
            break;
        }
    }
    g.maxcol = 0;
    for i in 0..nn {
        g.maxcol = g.maxcol.max(g.col[i]);
    }
    // room on the right for the last column's labels
    let fs = ui.fsz(ui.theme.text_xs);
    let mut right_w = 0.0f32;
    if g.maxcol > 0 {
        for i in 0..nn {
            if g.col[i] == g.maxcol && (g.in_[i] > 0.0 || g.out[i] > 0.0) {
                let a = ui.text_width(FONT_MEDIUM, fs, names[i].as_bytes(), false);
                let v = fmt_value(fmt, fmax(g.in_[i], g.out[i]));
                let b = ui.text_width(FONT_BODY, fs, v.as_bytes(), true);
                right_w = fmax(right_w, a + 6.0 + b + 10.0);
            }
        }
    }
    let span = r.w - right_w - nw;
    // color goes to the outcomes, the largest first; sources and steps stay neutral, so the eye follows where things end up
    g.color = vec![-1; nn.max(1)];
    let mut slot = 0;
    loop {
        let mut best: i32 = -1;
        for i in 0..nn {
            if g.color[i] < 0
                && g.out[i] <= 0.0
                && g.in_[i] > 0.0
                && (best < 0 || g.in_[i] > g.in_[best as usize])
            {
                best = i as i32;
            }
        }
        if best < 0 {
            break;
        }
        g.color[best as usize] = slot;
        slot += 1;
    }
    let pad = 14.0f32;
    g.k = 1e30;
    for c in 0..=g.maxcol {
        let mut sum = 0.0f32;
        let mut cnt = 0;
        for i in 0..nn {
            if g.col[i] == c {
                sum += fmax(g.in_[i], g.out[i]);
                cnt += 1;
            }
        }
        if cnt != 0 && sum > 0.0 {
            g.k = fmin(g.k, (r.h - pad * (cnt - 1) as f32) / sum);
        }
    }
    if g.k > 1e29 || g.k < 0.0 {
        g.k = 0.0;
    }
    for c in 0..=g.maxcol {
        let mut sum = 0.0f32;
        let mut cnt = 0;
        for i in 0..nn {
            if g.col[i] == c {
                sum += fmax(g.in_[i], g.out[i]) * g.k;
                cnt += 1;
            }
        }
        let mut y = r.y + (r.h - sum - pad * (cnt - 1).max(0) as f32) * 0.5;
        let x = if g.maxcol > 0 {
            r.x + span * c as f32 / g.maxcol as f32
        } else {
            r.x
        };
        for i in 0..nn {
            if g.col[i] != c {
                continue;
            }
            let h = fmax(g.in_[i], g.out[i]) * g.k;
            g.node[i] = rect(x, y, nw, fmax(2.0, h));
            y += h + pad;
        }
    }
    // link bands, ordered by the other end's position so ribbons do not cross needlessly
    let mut ord: Vec<usize> = (0..nl).collect();
    for a in 1..nl {
        let v = ord[a];
        let mut b = a as i32 - 1;
        while b >= 0
            && g.node[g.links[ord[b as usize]].to as usize].y > g.node[g.links[v].to as usize].y
        {
            ord[(b + 1) as usize] = ord[b as usize];
            b -= 1;
        }
        ord[(b + 1) as usize] = v;
    }
    let mut off = vec![0.0f32; nn.max(1)];
    for q in 0..nl {
        let l = ord[q];
        let a = g.links[l].from as usize;
        g.sy[l] = g.node[a].y + off[a];
        off[a] += g.links[l].value * g.k;
    }
    for a in 1..nl {
        let v = ord[a];
        let mut b = a as i32 - 1;
        while b >= 0
            && g.node[g.links[ord[b as usize]].from as usize].y > g.node[g.links[v].from as usize].y
        {
            ord[(b + 1) as usize] = ord[b as usize];
            b -= 1;
        }
        ord[(b + 1) as usize] = v;
    }
    for o in off.iter_mut() {
        *o = 0.0;
    }
    for q in 0..nl {
        let l = ord[q];
        let b = g.links[l].to as usize;
        g.ty[l] = g.node[b].y + off[b];
        off[b] += g.links[l].value * g.k;
    }
    g
}

/// ease between two ends with flat tangents
fn bits_eq4(a: Rect, b: Rect) -> bool {
    a.x.to_bits() == b.x.to_bits()
        && a.y.to_bits() == b.y.to_bits()
        && a.w.to_bits() == b.w.to_bits()
        && a.h.to_bits() == b.h.to_bits()
}

fn bez(a: f32, b: f32, t: f32) -> f32 {
    let s = t * t * (3.0 - 2.0 * t);
    a + (b - a) * s
}

struct SkPaint {
    names: Vec<String>,
    links: Vec<SankeyLink>,
    format: Option<String>,
    nw: f32,
    intro: f32,
    hover_node: i32,
    hover_link: i32,
    t: f32,
    tip: Tip,
    /// the layout computed while building, valid when the painted rect is the same
    geo: Option<(Rect, SkGeo)>,
}

fn paint_sankey(ui: &mut Ctx, nd: usize, p: &SkPaint) {
    let r = ui.nodes[nd].rect;
    let fs = ui.fsz(ui.theme.text_xs);
    let plot = rect(r.x, r.y, r.w - 0.0, r.h);
    let own;
    let g = match &p.geo {
        Some((gr, g)) if bits_eq4(*gr, plot) => g,
        _ => {
            own = sk_layout(ui, plot, &p.names, &p.links, p.nw, p.format.as_deref());
            &own
        }
    };
    let any = (p.hover_node >= 0 || p.hover_link >= 0) && p.t > 0.01;
    const SEG: usize = 28;
    let dark = ui.mode == ThemeMode::Dark;
    let muted = ui.c(Token::TextMuted);
    // the same ribbon topology for every link
    let mut idx = Vec::with_capacity(SEG * 6);
    for i in 0..SEG {
        let q = i as u32 * 2;
        idx.extend_from_slice(&[q, q + 2, q + 3, q, q + 3, q + 1]);
    }
    let mut v: Vec<CVert> = Vec::with_capacity((SEG + 1) * 2);
    for l in 0..g.links.len() {
        let a = g.links[l].from as usize;
        let b = g.links[l].to as usize;
        let th = g.links[l].value * g.k;
        let x0 = g.node[a].x + g.node[a].w;
        let x1 = g.node[b].x;
        let reach = clampf(p.intro, 0.0, 1.0);
        let hl = l as i32 == p.hover_link || a as i32 == p.hover_node || b as i32 == p.hover_node;
        let neutral = g.color[b] < 0;
        let col = if neutral {
            muted
        } else {
            viz_color(ui, Color::default(), g.color[b] as usize)
        };
        let mut al = if neutral {
            if dark {
                0.26
            } else {
                0.2
            }
        } else if dark {
            0.38
        } else {
            0.3
        };
        if any {
            al = if hl {
                lerp(al, 0.6, p.t)
            } else {
                lerp(al, 0.1, p.t)
            };
        }
        let c = alpha(col, al);
        v.clear();
        for i in 0..=SEG {
            let t = i as f32 / SEG as f32 * reach;
            let x = x0 + (x1 - x0) * t;
            let yt = bez(g.sy[l], g.ty[l], t);
            v.push(CVert { x, y: yt, c });
            v.push(CVert { x, y: yt + th, c });
        }
        ui.draw_triangles(&v, &idx);
    }
    let strong = ui.c(Token::BorderStrong);
    let surface = ui.c(Token::Surface);
    let fg = ui.c(Token::Foreground);
    for i in 0..g.nn {
        if g.in_[i] <= 0.0 && g.out[i] <= 0.0 {
            continue;
        }
        let mut col = if g.color[i] < 0 {
            strong
        } else {
            viz_color(ui, Color::default(), g.color[i] as usize)
        };
        if any && p.hover_node >= 0 && i as i32 != p.hover_node {
            col = mix(col, surface, 0.3 * p.t);
        }
        ui.draw_rect(g.node[i], corners(3.0), col);
        let lx = g.node[i].x + g.node[i].w + 8.0;
        let ly = g.node[i].y + g.node[i].h * 0.5;
        let nm = &p.names[i];
        let val = fmt_value(p.format.as_deref(), fmax(g.in_[i], g.out[i]));
        let nmw = ui.text_width(FONT_MEDIUM, fs, nm.as_bytes(), false);
        let vw = ui.text_width(FONT_BODY, fs, val.as_bytes(), true);
        if g.col[i] < g.maxcol {
            ui.draw_rect(
                rect(lx - 4.0, ly - 9.0, nmw + vw + 14.0, 18.0),
                corners(6.0),
                alpha(surface, if dark { 0.5 } else { 0.7 }),
            );
        }
        text_at(ui, FONT_MEDIUM, fs, lx, ly, 0, fg, nm, false);
        text_at(ui, FONT_BODY, fs, lx + nmw + 6.0, ly, 0, muted, &val, true);
    }
    tip_draw(ui, &p.tip);
}

impl Ctx {
    pub fn sankey(
        &mut self,
        id_str: &str,
        nodes: &[&str],
        links: &[SankeyLink],
        o: SankeyOpts,
    ) -> i32 {
        let nn = nodes.len();
        let id = self.make_id(id_str);
        let st = viz_state_get(self, id);
        let r = self.interact(id, 0);
        let pr = self.prev_rect(id);
        let nw = if o.node_width > 0.0 {
            o.node_width
        } else {
            12.0
        };
        let h = if o.height > 0.0 { o.height } else { 300.0 };
        let (mut hn, mut hl) = (-1i32, -1i32);
        let names: Vec<String> = nodes.iter().map(|s| s.to_string()).collect();
        let grect = if pr.w > 0.0 {
            pr
        } else {
            rect(0.0, 0.0, 600.0, h)
        };
        let g = sk_layout(self, grect, &names, links, nw, o.format);
        if r.hovered && pr.w > 0.0 {
            for i in 0..g.nn {
                let q = g.node[i];
                if self.mx >= q.x - 4.0
                    && self.mx < q.x + q.w + 4.0
                    && self.my >= q.y - 2.0
                    && self.my < q.y + q.h + 2.0
                {
                    hn = i as i32;
                }
            }
            if hn < 0 {
                for l in 0..g.links.len() {
                    let a = g.links[l].from as usize;
                    let b = g.links[l].to as usize;
                    let x0 = g.node[a].x + g.node[a].w;
                    let x1 = g.node[b].x;
                    if x1 <= x0 || self.mx < x0 || self.mx > x1 {
                        continue;
                    }
                    let t = (self.mx - x0) / (x1 - x0);
                    let yt = bez(g.sy[l], g.ty[l], t);
                    let th = g.links[l].value * g.k;
                    if self.my >= yt && self.my <= yt + fmax(th, 3.0) {
                        hl = l as i32;
                    }
                }
            }
        }
        let hover = if hn >= 0 {
            hn
        } else if hl >= 0 {
            nn as i32 + hl
        } else {
            -1
        };
        viz_hover(self, st, hover);
        let mut p = SkPaint {
            names,
            links: g.links.clone(),
            format: o.format.map(|s| s.to_string()),
            nw,
            intro: st.intro.x,
            hover_node: -1,
            hover_link: -1,
            t: st.hover_t,
            tip: Tip::default(),
            geo: None,
        };
        if st.hover_t > 0.01 {
            if st.shown < nn as i32 {
                p.hover_node = st.shown;
            } else if st.shown - (nn as i32) < g.links.len() as i32 {
                p.hover_link = st.shown - nn as i32;
            }
        }
        p.tip.alpha = st.hover_t;
        p.tip.x = self.mx;
        p.tip.y = self.my;
        p.tip.bounds = pr;
        if p.hover_node >= 0 {
            let i = p.hover_node as usize;
            p.tip.title = Some(nodes[i].to_string());
            if g.in_[i] > 0.0 {
                p.tip.row("In", fmt_value(o.format, g.in_[i]), CLEAR);
            }
            if g.out[i] > 0.0 {
                p.tip.row("Out", fmt_value(o.format, g.out[i]), CLEAR);
            }
        } else if p.hover_link >= 0 {
            let lk = g.links[p.hover_link as usize];
            p.tip.title = Some(format!(
                "{} \u{2192} {}",
                nodes[lk.from as usize], nodes[lk.to as usize]
            ));
            let col = if g.color[lk.to as usize] < 0 {
                self.c(Token::TextMuted)
            } else {
                viz_color(self, Color::default(), g.color[lk.to as usize] as usize)
            };
            p.tip.row("Flow", fmt_value(o.format, lk.value), col);
            if g.out[lk.from as usize] > 0.0 {
                p.tip.row(
                    "Of the source",
                    pct(lk.value, g.out[lk.from as usize]),
                    CLEAR,
                );
            }
        } else {
            p.tip.title = None;
        }
        p.geo = Some((grect, g));
        let hov = hover >= 0;
        viz_node(
            self,
            id,
            if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            },
            px(h),
            Rc::new(move |ui: &mut Ctx, k: usize| paint_sankey(ui, k, &p)),
            hov,
        );
        if hover >= 0 {
            self.set_cursor(Cursor::Hand);
        }
        if r.clicked {
            hn
        } else {
            -1
        }
    }
}

// ---------------------------------------------------------------------------
// Waffle
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
pub struct WaffleOpts<'a> {
    pub cell: f32,
    pub columns: i32,
    pub rows: i32,
    pub format: Option<&'a str>,
}

struct WfPaint {
    items: Vec<Item>,
    owner: Vec<i32>,
    cols: i32,
    rows: i32,
    cell: f32,
    gap: f32,
    total: f32,
    intro: f32,
    hover: i32,
    tip: Tip,
}

fn paint_waffle(ui: &mut Ctx, nd: usize, p: &WfPaint) {
    let r = ui.nodes[nd].rect;
    let step = p.cell + p.gap;
    let cells = p.cols * p.rows;
    let surface = ui.c(Token::Surface);
    for c in 0..cells {
        let col = c / p.rows;
        let row = c % p.rows; // fill column by column, bottom up
        let q = rect(
            r.x + col as f32 * step,
            r.y + (p.rows - 1 - row) as f32 * step,
            p.cell,
            p.cell,
        );
        let o = p.owner[c as usize];
        let a = clampf(p.intro * 2.0 - c as f32 / cells as f32, 0.0, 1.0);
        let mut fill = if o >= 0 {
            viz_color(ui, p.items[o as usize].color, o as usize)
        } else {
            viz_empty(ui)
        };
        if p.hover >= 0 && p.tip.alpha > 0.01 && o != p.hover {
            fill = mix(fill, surface, 0.55 * p.tip.alpha);
        }
        let m = mix(viz_empty(ui), fill, a);
        ui.draw_rect(q, corners(p.cell * 0.22), m);
    }
    // legend on the right
    let fs = ui.fsz(ui.theme.text_sm);
    let lx = r.x + p.cols as f32 * step + 18.0;
    let ly = r.y + 4.0;
    let sec = ui.c(Token::TextSecondary);
    let fg = ui.c(Token::Foreground);
    for k in 0..p.items.len() {
        let a = if p.hover >= 0 && p.tip.alpha > 0.01 && k as i32 != p.hover {
            0.5
        } else {
            1.0
        };
        let cy = ly + k as f32 * 26.0 + 9.0;
        let c = viz_color(ui, p.items[k].color, k);
        ui.draw_rect(rect(lx, cy - 5.0, 10.0, 10.0), corners(3.0), alpha(c, a));
        text_at(
            ui,
            FONT_BODY,
            fs,
            lx + 18.0,
            cy,
            0,
            alpha(sec, a),
            p.items[k].lb(),
            false,
        );
        text_at(
            ui,
            FONT_MEDIUM,
            fs,
            r.x + r.w,
            cy,
            2,
            alpha(fg, a),
            &pct(p.items[k].value, p.total),
            true,
        );
    }
    tip_draw(ui, &p.tip);
}

impl Ctx {
    pub fn waffle(&mut self, id_str: &str, items_in: &[VizItem], o: WaffleOpts) -> i32 {
        let count = items_in.len();
        let id = self.make_id(id_str);
        let st = viz_state_get(self, id);
        let r = self.interact(id, 0);
        let pr = self.prev_rect(id);
        let mut cols = if o.columns > 0 { o.columns } else { 10 };
        let mut rows = if o.rows > 0 { o.rows } else { 10 };
        cols = cols.min(60);
        rows = rows.min(60);
        let cells = cols * rows;
        let cell = if o.cell > 0.0 { o.cell } else { 18.0 };
        let gap = if cell >= 12.0 { 3.0 } else { 2.0 };
        let step = cell + gap;
        let items = copy_items(items_in, count);
        let mut total = 0.0f32;
        for k in 0..count {
            total += items[k].value;
        }
        // cells per item by largest remainder
        let mut owner = vec![0i32; cells as usize];
        let mut nc = vec![0i32; count.max(1)];
        let mut rem = vec![0.0f32; count.max(1)];
        let mut used = 0;
        for k in 0..count {
            let exact = if total > 0.0 {
                items[k].value / total * cells as f32
            } else {
                0.0
            };
            nc[k] = exact.floor() as i32;
            rem[k] = exact - nc[k] as f32;
            used += nc[k];
        }
        while total > 0.0 && used < cells {
            let mut best = 0usize;
            for k in 1..count {
                if rem[k] > rem[best] {
                    best = k;
                }
            }
            nc[best] += 1;
            rem[best] = -1.0;
            used += 1;
        }
        let mut c = 0i32;
        for k in 0..count {
            let mut j = 0;
            while j < nc[k] && c < cells {
                owner[c as usize] = k as i32;
                c += 1;
                j += 1;
            }
        }
        while c < cells {
            owner[c as usize] = -1;
            c += 1;
        }
        let fs = self.fsz(self.theme.text_sm);
        let mut lw = 0.0f32;
        for k in 0..count {
            lw = fmax(
                lw,
                self.text_width(FONT_BODY, fs, items[k].lb().as_bytes(), false),
            );
        }
        let gw = cols as f32 * step - gap;
        let legend_w = 18.0 + 18.0 + lw + 16.0 + 44.0;
        let mut hover = -1;
        if r.hovered {
            let cx = ((self.mx - pr.x) / step).floor() as i32;
            let cy = ((self.my - pr.y) / step).floor() as i32;
            if cx >= 0 && cx < cols && cy >= 0 && cy < rows {
                hover = owner[(cx * rows + (rows - 1 - cy)) as usize];
            } else if self.mx > pr.x + gw + 10.0 {
                let k = ((self.my - pr.y - 4.0 + 4.0) / 26.0).floor() as i32;
                if k >= 0 && (k as usize) < count {
                    hover = k;
                }
            }
        }
        viz_hover(self, st, hover);
        let mut p = WfPaint {
            items,
            owner,
            cols,
            rows,
            cell,
            gap,
            total,
            intro: st.intro.x,
            hover: if st.hover_t > 0.01 && (st.shown as usize) < count {
                st.shown
            } else {
                -1
            },
            tip: Tip::default(),
        };
        if p.hover >= 0 {
            let h = p.hover as usize;
            p.tip.alpha = st.hover_t;
            p.tip.x = self.mx;
            p.tip.y = self.my;
            p.tip.bounds = pr;
            p.tip.title = Some(p.items[h].lb().to_string());
            let col = viz_color(self, p.items[h].color, h);
            p.tip
                .row("Value", fmt_value(o.format, p.items[h].value), col);
            p.tip.row("Share", pct(p.items[h].value, total), CLEAR);
        }
        let h = fmax(rows as f32 * step - gap, count as f32 * 26.0);
        let hov = hover >= 0;
        viz_node(
            self,
            id,
            px(gw + legend_w),
            px(h),
            Rc::new(move |ui: &mut Ctx, k: usize| paint_waffle(ui, k, &p)),
            hov,
        );
        if r.clicked {
            hover
        } else {
            -1
        }
    }
}

// ---------------------------------------------------------------------------
// Split bar
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
pub struct SplitBarOpts<'a> {
    pub width: Size,
    pub height: f32,
    pub format: Option<&'a str>,
    pub no_legend: bool,
}

struct SbPaint {
    items: Vec<Item>,
    total: f32,
    format: Option<String>,
    no_legend: bool,
    bh: f32,
    intro: f32,
    hover: i32,
    tip: Tip,
}

fn sb_segments(r: Rect, items: &[Item], total: f32, bh: f32, e: f32) -> Vec<Rect> {
    let count = items.len();
    let mut out = vec![Rect::default(); count.max(1)];
    let mut nz = 0;
    for k in 0..count {
        if items[k].value > 0.0 {
            nz += 1;
        }
    }
    let gap = 2.0f32;
    let avail = r.w - gap * (nz - 1).max(0) as f32;
    let mut x = r.x;
    for k in 0..count {
        let w = if total > 0.0 {
            items[k].value / total * avail * e
        } else {
            0.0
        };
        out[k] = rect(x, r.y, w, bh);
        if items[k].value > 0.0 {
            x += w + gap * e;
        }
    }
    out
}

fn paint_split_bar(ui: &mut Ctx, nd: usize, p: &SbPaint) {
    let r = ui.nodes[nd].rect;
    let count = p.items.len();
    let e = clampf(p.intro, 0.0, 1.0);
    let empty = viz_empty(ui);
    ui.draw_rect(rect(r.x, r.y, r.w, p.bh), corners(p.bh * 0.5), empty);
    let seg = sb_segments(r, &p.items, p.total, p.bh, e);
    let (mut first, mut last) = (-1i32, -1i32);
    for k in 0..count {
        if p.items[k].value > 0.0 {
            if first < 0 {
                first = k as i32;
            }
            last = k as i32;
        }
    }
    let surface = ui.c(Token::Surface);
    for k in 0..count {
        if p.items[k].value <= 0.0 {
            continue;
        }
        let rr = fmin(p.bh * 0.5, 3.0);
        let re = p.bh * 0.5;
        let kk = k as i32;
        let c = Corners {
            tl: if kk == first { re } else { rr },
            tr: if kk == last && e > 0.99 { re } else { rr },
            br: if kk == last && e > 0.99 { re } else { rr },
            bl: if kk == first { re } else { rr },
        };
        let mut col = viz_color(ui, p.items[k].color, k);
        if p.hover >= 0 && p.tip.alpha > 0.01 && kk != p.hover {
            col = mix(col, surface, 0.5 * p.tip.alpha);
        }
        ui.draw_rect(seg[k], c, col);
    }
    if !p.no_legend {
        let fs = ui.fsz(ui.theme.text_sm);
        let lh = 20.0f32;
        let fh = ui.font_line_height(FONT_BODY, fs);
        let mut x = r.x;
        let mut y = r.y + p.bh + 14.0;
        let fg = ui.c(Token::Foreground);
        let muted = ui.c(Token::TextMuted);
        for k in 0..count {
            let lb = p.items[k].lb();
            let vs = format!(
                "{}  {}",
                fmt_value(p.format.as_deref(), p.items[k].value),
                pct(p.items[k].value, p.total)
            );
            let w = 14.0
                + ui.text_width(FONT_MEDIUM, fs, lb.as_bytes(), false)
                + 8.0
                + ui.text_width(FONT_BODY, fs, vs.as_bytes(), true);
            if x > r.x && x + w > r.x + r.w {
                x = r.x;
                y += lh + 6.0;
            }
            let a = if p.hover >= 0 && p.tip.alpha > 0.01 && k as i32 != p.hover {
                0.5
            } else {
                1.0
            };
            let c = viz_color(ui, p.items[k].color, k);
            ui.draw_rect(
                rect(x, y + lh * 0.5 - 4.0, 8.0, 8.0),
                corners(2.5),
                alpha(c, a),
            );
            let lw = ui.text_width(FONT_MEDIUM, fs, lb.as_bytes(), false);
            ui.draw_text_line(
                FONT_MEDIUM,
                fs,
                x + 14.0,
                y + (lh - fh) * 0.5,
                alpha(fg, a),
                lb.as_bytes(),
                false,
            );
            ui.draw_text_line(
                FONT_BODY,
                fs,
                x + 14.0 + lw + 8.0,
                y + (lh - fh) * 0.5,
                alpha(muted, a),
                vs.as_bytes(),
                true,
            );
            x += w + 22.0;
        }
    }
    tip_draw(ui, &p.tip);
}

fn sb_legend_h(ui: &mut Ctx, items: &[Item], total: f32, fmt: Option<&str>, width: f32) -> f32 {
    let fs = ui.fsz(ui.theme.text_sm);
    let lh = 20.0f32;
    let (mut x, mut y) = (0.0f32, 0.0f32);
    for it in items {
        let lb = it.lb();
        let vs = format!("{}  {}", fmt_value(fmt, it.value), pct(it.value, total));
        let w = 14.0
            + ui.text_width(FONT_MEDIUM, fs, lb.as_bytes(), false)
            + 8.0
            + ui.text_width(FONT_BODY, fs, vs.as_bytes(), true);
        if x > 0.0 && x + w > width {
            x = 0.0;
            y += lh + 6.0;
        }
        x += w + 22.0;
    }
    if !items.is_empty() {
        y + lh
    } else {
        0.0
    }
}

impl Ctx {
    pub fn split_bar(&mut self, id_str: &str, items_in: &[VizItem], o: SplitBarOpts) -> i32 {
        let count = items_in.len();
        let id = self.make_id(id_str);
        let st = viz_state_get(self, id);
        let r = self.interact(id, 0);
        let pr = self.prev_rect(id);
        let items = copy_items(items_in, count);
        let mut total = 0.0f32;
        for k in 0..count {
            total += items[k].value;
        }
        let bh = if o.height > 0.0 { o.height } else { 10.0 };
        let mut hover = -1;
        if r.hovered && pr.w > 0.0 {
            if self.my < pr.y + bh + 6.0 {
                let seg = sb_segments(pr, &items, total, bh, 1.0);
                for k in 0..count {
                    if items[k].value > 0.0
                        && self.mx >= seg[k].x - 1.0
                        && self.mx < seg[k].x + seg[k].w + 1.0
                    {
                        hover = k as i32;
                    }
                }
            } else if !o.no_legend {
                let fs = self.fsz(self.theme.text_sm);
                let lh = 20.0f32;
                let (mut x, mut y) = (pr.x, pr.y + bh + 14.0);
                for k in 0..count {
                    let lb = items[k].lb();
                    let vs = format!(
                        "{}  {}",
                        fmt_value(o.format, items[k].value),
                        pct(items[k].value, total)
                    );
                    let w = 14.0
                        + self.text_width(FONT_MEDIUM, fs, lb.as_bytes(), false)
                        + 8.0
                        + self.text_width(FONT_BODY, fs, vs.as_bytes(), true);
                    if x > pr.x && x + w > pr.x + pr.w {
                        x = pr.x;
                        y += lh + 6.0;
                    }
                    if self.mx >= x && self.mx < x + w && self.my >= y && self.my < y + lh {
                        hover = k as i32;
                    }
                    x += w + 22.0;
                }
            }
        }
        viz_hover(self, st, hover);
        let mut p = SbPaint {
            items,
            total,
            format: o.format.map(|s| s.to_string()),
            no_legend: o.no_legend,
            bh,
            intro: st.intro.x,
            hover: if st.hover_t > 0.01 && (st.shown as usize) < count {
                st.shown
            } else {
                -1
            },
            tip: Tip::default(),
        };
        if p.hover >= 0 {
            let h = p.hover as usize;
            p.tip.alpha = st.hover_t;
            p.tip.x = self.mx;
            p.tip.y = self.my;
            p.tip.bounds = pr;
            p.tip.title = Some(p.items[h].lb().to_string());
            let col = viz_color(self, p.items[h].color, h);
            p.tip
                .row("Value", fmt_value(o.format, p.items[h].value), col);
            p.tip.row("Share", pct(p.items[h].value, total), CLEAR);
        }
        let width = if pr.w > 0.0 { pr.w } else { 400.0 };
        let h = bh
            + if o.no_legend {
                0.0
            } else {
                14.0 + sb_legend_h(self, &p.items, total, o.format, width)
            };
        let hov = hover >= 0;
        viz_node(
            self,
            id,
            if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            },
            px(h),
            Rc::new(move |ui: &mut Ctx, k: usize| paint_split_bar(ui, k, &p)),
            hov,
        );
        if r.clicked {
            hover
        } else {
            -1
        }
    }
}

// ---------------------------------------------------------------------------
// Bar list
// ---------------------------------------------------------------------------

const BL_ROW: f32 = 34.0;
const BL_GAP: f32 = 6.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct BarListOpts<'a> {
    pub width: Size,
    pub format: Option<&'a str>,
    pub max_rows: i32,
    pub keep_order: bool,
    pub color: Color,
}

#[derive(Default)]
struct BlItemState {
    y: Spring,
    w: Spring,
    hover: f32,
    init: bool,
}

struct BlRow {
    label: String,
    value: String,
    y: f32,
    w: f32,
    hover: f32,
    c: Color,
}

struct BlPaint {
    rows: Vec<BlRow>,
    vw: f32,
}

fn paint_bar_list(ui: &mut Ctx, nd: usize, p: &BlPaint) {
    let r = ui.nodes[nd].rect;
    let fs = ui.fsz(ui.theme.text_sm);
    let bw = r.w - p.vw - 16.0;
    ui.push_clip(r);
    let dark = ui.mode == ThemeMode::Dark;
    let hover_c = ui.c(Token::Hover);
    let fg = ui.c(Token::Foreground);
    let sec = ui.c(Token::TextSecondary);
    for row in &p.rows {
        let y = r.y + row.y;
        let bar = rect(r.x, y, fmax(row.w * bw, 4.0), BL_ROW);
        let fill = alpha(row.c, (if dark { 0.26 } else { 0.16 }) + 0.1 * row.hover);
        if row.hover > 0.01 {
            ui.draw_rect(
                rect(r.x - 6.0, y - 2.0, r.w + 12.0, BL_ROW + 4.0),
                corners(10.0),
                alpha(hover_c, row.hover),
            );
        }
        ui.draw_rect(bar, corners(8.0), fill);
        ui.push_clip(rect(r.x, y, bw, BL_ROW));
        text_at(
            ui,
            FONT_MEDIUM,
            fs,
            r.x + 12.0,
            y + BL_ROW * 0.5,
            0,
            fg,
            &row.label,
            false,
        );
        ui.pop_clip();
        text_at(
            ui,
            FONT_MEDIUM,
            fs,
            r.x + r.w,
            y + BL_ROW * 0.5,
            2,
            sec,
            &row.value,
            true,
        );
    }
    ui.pop_clip();
}

impl Ctx {
    pub fn bar_list(&mut self, id_str: &str, items_in: &[VizItem], o: BarListOpts) -> i32 {
        let count = items_in.len();
        let id = self.make_id(id_str);
        let r = self.interact(id, 0);
        let pr = self.prev_rect(id);
        let items = copy_items(items_in, count);
        let mut order: Vec<usize> = (0..count).collect();
        let mut maxv = 0.0f32;
        for k in 0..count {
            maxv = fmax(maxv, items[k].value);
        }
        if !o.keep_order {
            for a in 1..count {
                let v = order[a];
                let mut b = a as i32 - 1;
                while b >= 0 && items[order[b as usize]].value < items[v].value {
                    order[(b + 1) as usize] = order[b as usize];
                    b -= 1;
                }
                order[(b + 1) as usize] = v;
            }
        }
        let shown = if o.max_rows > 0 {
            (o.max_rows as usize).min(count)
        } else {
            count
        } as i32;
        let mut hover_rank = -1;
        if r.hovered {
            let k = ((self.my - pr.y + BL_GAP * 0.5) / (BL_ROW + BL_GAP)).floor() as i32;
            if k >= 0 && k < shown {
                hover_rank = k;
            }
        }
        let mut p = BlPaint {
            rows: Vec::with_capacity(count),
            vw: 0.0,
        };
        let fs = self.fsz(self.theme.text_sm);
        for rank in 0..count {
            let k = order[rank];
            let lb = items[k].lb();
            let iid = hash_str(lb, id ^ 0xB1);
            let is = self.st::<BlItemState>(iid);
            let mut ty = rank as f32 * (BL_ROW + BL_GAP);
            let tw = if maxv > 0.0 {
                items[k].value / maxv
            } else {
                0.0
            };
            if rank as i32 >= shown {
                ty = shown as f32 * (BL_ROW + BL_GAP); // slides out below
            }
            if !is.init {
                is.y.x = ty;
                is.w.x = 0.0;
                is.init = true;
            }
            self.spring(&mut is.y, ty, SPRING_SMOOTH);
            self.spring(&mut is.w, tw, (0.6, 0.0));
            self.tween(
                &mut is.hover,
                if rank as i32 == hover_rank { 1.0 } else { 0.0 },
                T_HOVER,
            );
            if rank as i32 >= shown && (is.y.x - ty).abs() < 0.5 {
                continue; // gone
            }
            let value = fmt_value(o.format, items[k].value);
            let c = if o.color.is_set() {
                self.color_of(o.color)
            } else if items[k].color.is_set() {
                self.color_of(items[k].color)
            } else {
                viz_base(self, Color::default())
            };
            p.vw = fmax(
                p.vw,
                self.text_width(FONT_MEDIUM, fs, value.as_bytes(), true),
            );
            p.rows.push(BlRow {
                label: lb.to_string(),
                value,
                y: is.y.x,
                w: clampf(is.w.x, 0.0, 1.05),
                hover: is.hover,
                c,
            });
        }
        let h = shown as f32 * (BL_ROW + BL_GAP) - if shown != 0 { BL_GAP } else { 0.0 };
        let n = viz_node(
            self,
            id,
            if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            },
            px(h),
            Rc::new(move |ui: &mut Ctx, k: usize| paint_bar_list(ui, k, &p)),
            false,
        );
        self.node(n).flags &= !NF_PAINT_AFTER;
        if hover_rank >= 0 {
            self.set_cursor(Cursor::Hand);
        }
        if r.clicked && hover_rank >= 0 {
            order[hover_rank as usize] as i32
        } else {
            -1
        }
    }
}

// ---------------------------------------------------------------------------
// Activity rings
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
pub struct RingsOpts<'a> {
    pub size: f32,
    pub thickness: f32,
    pub center: Option<&'a str>,
    pub caption: Option<&'a str>,
    /// names and shares beside the rings
    pub legend: bool,
}

#[derive(Default)]
struct RingState {
    v: VizState,
    sp: [Spring; 8],
}

struct RingPaint {
    items: Vec<Item>,
    center: Option<String>,
    caption: Option<String>,
    legend: bool,
    size: f32,
    th: f32,
    prog: Vec<f32>,
    hover: i32,
    tip: Tip,
    label_w: f32,
}

const RING_LEGEND_GAP: f32 = 28.0;
const RING_ROW: f32 = 26.0;

fn paint_rings(ui: &mut Ctx, nd: usize, p: &RingPaint) {
    let r = ui.nodes[nd].rect;
    let count = p.items.len();
    let c = vec2(
        r.x + if p.legend { p.size * 0.5 } else { r.w * 0.5 },
        r.y + p.size * 0.5,
    );
    let a0 = -PI * 0.5;
    let dark = ui.mode == ThemeMode::Dark;
    let surface = ui.c(Token::Surface);
    for k in 0..count {
        let rad = p.size * 0.5 - p.th * 0.5 - k as f32 * (p.th + 3.0);
        if rad <= p.th * 0.5 {
            break;
        }
        let mut col = viz_color(ui, p.items[k].color, k);
        let dim = p.hover >= 0 && p.tip.alpha > 0.01 && k as i32 != p.hover;
        if dim {
            col = mix(col, surface, 0.4 * p.tip.alpha);
        }
        ui.draw_arc(
            c,
            rad,
            0.0,
            2.0 * PI,
            p.th,
            alpha(col, if dark { 0.22 } else { 0.16 }),
        );
        let v = fmax(0.0, p.prog[k]);
        if v <= 0.001 {
            continue;
        }
        let a1 = a0 + v * 2.0 * PI;
        if v < 1.0 {
            ui.draw_arc(c, rad, a0, a1, p.th, col);
            ui.draw_circle(
                vec2(c.x + a0.cos() * rad, c.y + a0.sin() * rad),
                p.th * 0.5,
                col,
            );
        } else {
            ui.draw_arc(c, rad, 0.0, 2.0 * PI, p.th, col);
            // the tip overlaps the start: a soft shadow cast ahead of the cap tells them apart
            let sa = a1 + p.th * 0.25 / rad;
            let sr = p.th * 0.5;
            let sc = vec2(c.x + sa.cos() * rad, c.y + sa.sin() * rad);
            ui.push_clip(rect(
                c.x - rad - p.th,
                c.y - rad - p.th,
                (rad + p.th) * 2.0,
                (rad + p.th) * 2.0,
            ));
            ui.draw_shadow(
                rect(sc.x - sr, sc.y - sr, sr * 2.0, sr * 2.0),
                corners(sr),
                p.th * 0.3,
                0.0,
                vec2(0.0, 0.0),
                rgba(0, 0, 0, if dark { 150 } else { 70 }),
            );
            ui.pop_clip();
            // the last stretch of the arc sits on top of the shadow
            ui.draw_arc(c, rad, a1 - 0.6, a1, p.th, col);
        }
        let tip = vec2(c.x + a1.cos() * rad, c.y + a1.sin() * rad);
        ui.draw_circle(tip, p.th * 0.5, col);
    }
    if let Some(center) = &p.center {
        let fd = ui.fsz(p.size * 0.16);
        let fg = ui.c(Token::Foreground);
        text_at(
            ui,
            FONT_DISPLAY,
            fd,
            c.x,
            c.y - if p.caption.is_some() { 7.0 } else { 0.0 },
            1,
            fg,
            center,
            true,
        );
        if let Some(cap) = &p.caption {
            let muted = ui.c(Token::TextMuted);
            let xs = ui.fsz(ui.theme.text_xs);
            text_at(
                ui,
                FONT_BODY,
                xs,
                c.x,
                c.y + fd * 0.55,
                1,
                muted,
                cap,
                false,
            );
        }
    }
    if p.legend {
        // outer ring first, as the rings read from the outside in
        let fs = ui.fsz(ui.theme.text_sm);
        let lx = r.x + p.size + RING_LEGEND_GAP;
        let ly = c.y - count as f32 * RING_ROW * 0.5 + RING_ROW * 0.5;
        let sec = ui.c(Token::TextSecondary);
        let fg = ui.c(Token::Foreground);
        for k in 0..count {
            let dim = p.hover >= 0 && p.tip.alpha > 0.01 && k as i32 != p.hover;
            let col = viz_color(ui, p.items[k].color, k);
            let y = ly + k as f32 * RING_ROW;
            ui.draw_rect(
                rect(lx, y - 4.0, 8.0, 8.0),
                corners(2.5),
                if dim {
                    mix(col, surface, 0.4 * p.tip.alpha)
                } else {
                    col
                },
            );
            text_at(
                ui,
                FONT_BODY,
                fs,
                lx + 16.0,
                y,
                0,
                sec,
                p.items[k].lb(),
                false,
            );
            text_at(
                ui,
                FONT_MEDIUM,
                fs,
                lx + 16.0 + p.label_w + 14.0,
                y,
                0,
                fg,
                &pct(p.items[k].value, 1.0),
                true,
            );
        }
    }
    tip_draw(ui, &p.tip);
}

impl Ctx {
    pub fn activity_rings(&mut self, id_str: &str, rings: &[VizItem], o: RingsOpts) -> i32 {
        let count = rings.len().min(8);
        let id = self.make_id(id_str);
        let r = self.interact(id, 0);
        let pr = self.prev_rect(id);
        let rs = self.st::<RingState>(id);
        let st = &mut rs.v;
        let size = if o.size > 0.0 { o.size } else { 150.0 };
        let th = if o.thickness > 0.0 {
            o.thickness
        } else {
            fmax(8.0, size * 0.1)
        };
        let mut prog = vec![0.0f32; count.max(1)];
        for k in 0..count {
            let v = if rings[k].value >= 0.0 {
                fmin(rings[k].value, 4.0)
            } else {
                0.0
            };
            self.spring(&mut rs.sp[k], v, (0.9 + 0.1 * k as f32, 0.0));
            prog[k] = rs.sp[k].x;
        }
        let mut hover = -1;
        if r.hovered {
            let dx = self.mx - (pr.x + pr.w * 0.5);
            let dy = self.my - (pr.y + size * 0.5);
            let dist = (dx * dx + dy * dy).sqrt();
            for k in 0..count {
                let rad = size * 0.5 - th * 0.5 - k as f32 * (th + 3.0);
                if (dist - rad).abs() <= th * 0.5 + 1.5 {
                    hover = k as i32;
                }
            }
        }
        if o.legend && r.hovered && hover < 0 {
            // a legend row picks out its ring
            let lx = pr.x + size + RING_LEGEND_GAP;
            let ly = pr.y + size * 0.5 - count as f32 * RING_ROW * 0.5;
            if self.mx >= lx && self.my >= ly && self.my < ly + count as f32 * RING_ROW {
                hover = (((self.my - ly) / RING_ROW) as i32).clamp(0, count as i32 - 1);
            }
        }
        viz_hover(self, st, hover);
        let mut p = RingPaint {
            items: copy_items(rings, count),
            center: o.center.map(|s| s.to_string()),
            caption: o.caption.map(|s| s.to_string()),
            legend: o.legend,
            size,
            th,
            prog,
            hover: if st.hover_t > 0.01 && (st.shown as usize) < count {
                st.shown
            } else {
                -1
            },
            tip: Tip::default(),
            label_w: 0.0,
        };
        if p.hover >= 0 {
            let h = p.hover as usize;
            p.tip.alpha = st.hover_t;
            p.tip.x = self.mx;
            p.tip.y = self.my;
            p.tip.bounds = pr;
            p.tip.title = Some(rings[h].label.unwrap_or("").to_string());
            let col = viz_color(self, rings[h].color, h);
            p.tip.row("Progress", pct(rings[h].value, 1.0), col);
        }
        let mut w = size;
        if o.legend {
            let fs = self.fsz(self.theme.text_sm);
            let mut vw = 0.0f32;
            for k in 0..count {
                p.label_w = fmax(
                    p.label_w,
                    self.text_width(
                        FONT_BODY,
                        fs,
                        rings[k].label.unwrap_or("").as_bytes(),
                        false,
                    ),
                );
                vw = fmax(
                    vw,
                    self.text_width(FONT_MEDIUM, fs, pct(rings[k].value, 1.0).as_bytes(), true),
                );
            }
            w += RING_LEGEND_GAP + 16.0 + p.label_w + 14.0 + vw;
        }
        let hov = hover >= 0;
        viz_node(
            self,
            id,
            px(w),
            px(size),
            Rc::new(move |ui: &mut Ctx, k: usize| paint_rings(ui, k, &p)),
            hov,
        );
        if r.clicked {
            hover
        } else {
            -1
        }
    }
}

// ---------------------------------------------------------------------------
// Scatter
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
pub struct ScatterSeries<'a> {
    pub name: Option<&'a str>,
    pub points: &'a [Vec2],
    /// bubble sizes, one per point (empty for a plain scatter)
    pub sizes: &'a [f32],
    /// default: series palette
    pub color: Color,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ScatterOpts<'a> {
    pub width: Size,
    pub height: f32,
    pub x_label: Option<&'a str>,
    pub y_label: Option<&'a str>,
    pub x_format: Option<&'a str>,
    pub y_format: Option<&'a str>,
    pub no_legend: bool,
}

#[derive(Clone, Default)]
struct ScSeries {
    name: Option<String>,
    points: Vec<Vec2>,
    sizes: Option<Vec<f32>>,
    color: Color,
}

#[derive(Clone)]
struct ScOpts {
    x_label: Option<String>,
    y_label: Option<String>,
    x_format: Option<String>,
    y_format: Option<String>,
}

#[derive(Default, Clone, Copy)]
struct ScGeo {
    x0: f32,
    x1: f32,
    xs: f32,
    y0: f32,
    y1: f32,
    ys: f32,
    smax: f32,
    plot: Rect,
}

fn sc_layout(ui: &mut Ctx, r: Rect, s: &[ScSeries], o: &ScOpts, legend_h: f32) -> ScGeo {
    let mut g = ScGeo::default();
    let (mut xl, mut xh, mut yl, mut yh) = (1e30f32, -1e30f32, 1e30f32, -1e30f32);
    g.smax = 0.0;
    for sk in s {
        for i in 0..sk.points.len() {
            xl = fmin(xl, sk.points[i].x);
            xh = fmax(xh, sk.points[i].x);
            yl = fmin(yl, sk.points[i].y);
            yh = fmax(yh, sk.points[i].y);
            if let Some(sz) = &sk.sizes {
                g.smax = fmax(g.smax, sz[i]);
            }
        }
    }
    if xl > xh {
        xl = 0.0;
        xh = 1.0;
    }
    if yl > yh {
        yl = 0.0;
        yh = 1.0;
    }
    // the axes end on the first nice value past the data; padding is added only when a point would sit on the frame
    let px_ = (xh - xl) * 0.015;
    let py_ = (yh - yl) * 0.03;
    (g.x0, g.x1, g.xs) = nice_range(xl, xh, 5);
    if g.x1 - xh < px_ || (xl - g.x0 < px_ && g.x0 != 0.0) {
        let lo = xl
            - if xl - g.x0 < px_ && g.x0 != 0.0 {
                px_
            } else {
                0.0
            };
        let hi = xh + if g.x1 - xh < px_ { px_ } else { 0.0 };
        (g.x0, g.x1, g.xs) = nice_range(lo, hi, 5);
    }
    (g.y0, g.y1, g.ys) = nice_range(yl, yh, 4);
    if g.y1 - yh < py_ || (yl - g.y0 < py_ && g.y0 != 0.0) {
        let lo = yl
            - if yl - g.y0 < py_ && g.y0 != 0.0 {
                py_
            } else {
                0.0
            };
        let hi = yh + if g.y1 - yh < py_ { py_ } else { 0.0 };
        (g.y0, g.y1, g.ys) = nice_range(lo, hi, 4);
    }
    let fs = ui.fsz(ui.theme.text_xs);
    let mut aw = 0.0f32;
    let mut v = g.y0;
    while v <= g.y1 + g.ys * 0.5 {
        aw = fmax(
            aw,
            ui.text_width(
                FONT_BODY,
                fs,
                fmt_value(o.y_format.as_deref(), v).as_bytes(),
                true,
            ),
        );
        v += g.ys;
    }
    let top = legend_h + if o.y_label.is_some() { 22.0 } else { 6.0 };
    g.plot = rect(
        r.x + aw + 10.0,
        r.y + top,
        r.w - aw - 14.0,
        r.h - top - if o.x_label.is_some() { 46.0 } else { 26.0 },
    );
    g
}

fn sc_pt(g: &ScGeo, v: Vec2) -> Vec2 {
    vec2(
        g.plot.x + (v.x - g.x0) / (g.x1 - g.x0) * g.plot.w,
        g.plot.y + g.plot.h - (v.y - g.y0) / (g.y1 - g.y0) * g.plot.h,
    )
}

fn sc_radius(g: &ScGeo, s: &ScSeries, i: usize) -> f32 {
    match &s.sizes {
        Some(sz) if g.smax > 0.0 => 3.5 + (fmax(0.0, sz[i]) / g.smax).sqrt() * 11.0,
        _ => 4.5,
    }
}

struct ScPaint {
    s: Vec<ScSeries>,
    o: ScOpts,
    no_legend: bool,
    legend_h: f32,
    intro: f32,
    hs: i32,
    hi: i32,
    tip: Tip,
}

fn paint_scatter(ui: &mut Ctx, nd: usize, p: &ScPaint) {
    let r = ui.nodes[nd].rect;
    let count = p.s.len();
    let g = sc_layout(ui, r, &p.s, &p.o, p.legend_h);
    let fs = ui.fsz(ui.theme.text_xs);
    let pl = g.plot;
    let border = ui.c(Token::Border);
    let subtle = ui.c(Token::BorderSubtle);
    let muted = ui.c(Token::TextMuted);
    let mut v = g.y0;
    while v <= g.y1 + g.ys * 0.5 {
        let y = pl.y + pl.h - (v - g.y0) / (g.y1 - g.y0) * pl.h;
        ui.draw_rect(
            rect(pl.x, y - 0.5, pl.w, 1.0),
            corners(0.0),
            if (v - g.y0).abs() < g.ys * 0.01 {
                border
            } else {
                subtle
            },
        );
        text_at(
            ui,
            FONT_BODY,
            fs,
            pl.x - 8.0,
            y,
            2,
            muted,
            &fmt_value(p.o.y_format.as_deref(), v),
            true,
        );
        v += g.ys;
    }
    let mut v = g.x0;
    while v <= g.x1 + g.xs * 0.5 {
        let x = pl.x + (v - g.x0) / (g.x1 - g.x0) * pl.w;
        text_at(
            ui,
            FONT_BODY,
            fs,
            x,
            pl.y + pl.h + 14.0,
            1,
            muted,
            &fmt_value(p.o.x_format.as_deref(), v),
            true,
        );
        v += g.xs;
    }
    let sec = ui.c(Token::TextSecondary);
    if let Some(xl) = &p.o.x_label {
        text_at(
            ui,
            FONT_MEDIUM,
            fs,
            pl.x + pl.w * 0.5,
            pl.y + pl.h + 36.0,
            1,
            sec,
            xl,
            false,
        );
    }
    if let Some(yl) = &p.o.y_label {
        text_at(ui, FONT_MEDIUM, fs, r.x, pl.y - 14.0, 0, sec, yl, false);
    }
    if p.hs >= 0 && p.tip.alpha > 0.01 {
        let q = sc_pt(&g, p.s[p.hs as usize].points[p.hi as usize]);
        let gl = alpha(ui.c(Token::BorderStrong), p.tip.alpha);
        ui.draw_rect(
            rect(q.x - 0.5, q.y, 1.0, pl.y + pl.h - q.y),
            corners(0.0),
            gl,
        );
        ui.draw_rect(rect(pl.x, q.y - 0.5, q.x - pl.x, 1.0), corners(0.0), gl);
    }
    let surface = ui.c(Token::Surface);
    ui.push_clip(rect(pl.x - 30.0, pl.y - 30.0, pl.w + 60.0, pl.h + 30.0));
    for k in 0..count {
        let s = &p.s[k];
        let col = viz_color(ui, s.color, k);
        let dim = p.hs >= 0 && p.tip.alpha > 0.01 && p.hs != k as i32;
        for i in 0..s.points.len() {
            let q = sc_pt(&g, s.points[i]);
            let mut rr = sc_radius(&g, s, i);
            let e = clampf(
                p.intro * 1.6 - (q.x - pl.x) / fmax(1.0, pl.w) * 0.6,
                0.0,
                1.0,
            );
            rr *= e;
            if rr <= 0.2 {
                continue;
            }
            let h = k as i32 == p.hs && i as i32 == p.hi && p.tip.alpha > 0.01;
            if h {
                rr += 1.5;
            }
            let mut fill = if s.sizes.is_some() {
                alpha(col, 0.42)
            } else {
                col
            };
            if dim {
                fill = alpha(fill, 0.45);
            }
            ui.draw_circle(q, rr + 1.5, surface);
            ui.draw_circle(q, rr, fill);
            if s.sizes.is_some() {
                ui.draw_arc(
                    q,
                    rr - 0.5,
                    0.0,
                    2.0 * PI,
                    1.0,
                    alpha(col, if dim { 0.5 } else { 1.0 }),
                );
            }
        }
    }
    ui.pop_clip();
    if count >= 2 && !p.no_legend {
        let names: Vec<String> =
            p.s.iter()
                .map(|s| s.name.clone().unwrap_or_default())
                .collect();
        let cols: Vec<Color> = (0..count).map(|k| viz_color(ui, p.s[k].color, k)).collect();
        viz_legend(
            ui,
            r.x,
            r.y,
            r.w,
            &names,
            &cols,
            if p.tip.alpha > 0.01 { p.hs } else { -1 },
            true,
        );
    }
    tip_draw(ui, &p.tip);
}

impl Ctx {
    pub fn scatter_chart(&mut self, id_str: &str, series: &[ScatterSeries], o: ScatterOpts) -> i32 {
        let count = series.len();
        let id = self.make_id(id_str);
        let st = viz_state_get(self, id);
        let r = self.interact(id, 0);
        let pr = self.prev_rect(id);
        let h = if o.height > 0.0 { o.height } else { 280.0 };
        let owned: Vec<ScSeries> = series
            .iter()
            .map(|s| ScSeries {
                name: s.name.map(|n| n.to_string()),
                points: s.points.to_vec(),
                sizes: if s.sizes.is_empty() {
                    None
                } else {
                    Some(s.sizes.to_vec())
                },
                color: s.color,
            })
            .collect();
        let sopts = ScOpts {
            x_label: o.x_label.map(|s| s.to_string()),
            y_label: o.y_label.map(|s| s.to_string()),
            x_format: o.x_format.map(|s| s.to_string()),
            y_format: o.y_format.map(|s| s.to_string()),
        };
        let mut legend_h = 0.0f32;
        if count >= 2 && !o.no_legend {
            let names: Vec<String> = series
                .iter()
                .map(|s| s.name.unwrap_or("").to_string())
                .collect();
            let cols: Vec<Color> = (0..count)
                .map(|k| viz_color(self, series[k].color, k))
                .collect();
            legend_h = viz_legend(
                self,
                0.0,
                0.0,
                if pr.w > 0.0 { pr.w } else { 500.0 },
                &names,
                &cols,
                -1,
                false,
            ) + 12.0;
        }
        let (mut hs, mut hi) = (-1i32, -1i32);
        if r.hovered && pr.w > 0.0 {
            let g = sc_layout(self, pr, &owned, &sopts, legend_h);
            let mut best = 24.0f32 * 24.0;
            for k in 0..count {
                for i in 0..owned[k].points.len() {
                    let q = sc_pt(&g, owned[k].points[i]);
                    let rr = sc_radius(&g, &owned[k], i);
                    let dx = self.mx - q.x;
                    let dy = self.my - q.y;
                    let d2 = dx * dx + dy * dy - rr * rr * 0.6;
                    if d2 < best {
                        best = d2;
                        hs = k as i32;
                        hi = i as i32;
                    }
                }
            }
        }
        let mut flat = -1;
        if hs >= 0 {
            flat = hi;
            for k in 0..hs as usize {
                flat += owned[k].points.len() as i32;
            }
        }
        viz_hover(self, st, flat);
        let mut p = ScPaint {
            s: owned,
            o: sopts,
            no_legend: o.no_legend,
            legend_h,
            intro: st.intro.x,
            hs: -1,
            hi: -1,
            tip: Tip::default(),
        };
        if st.hover_t > 0.01 && st.shown >= 0 {
            let mut f = st.shown;
            for k in 0..count {
                let n = p.s[k].points.len() as i32;
                if f < n {
                    p.hs = k as i32;
                    p.hi = f;
                    break;
                }
                f -= n;
            }
        }
        if p.hs >= 0 {
            let s = &series[p.hs as usize];
            let hi_ = p.hi as usize;
            p.tip.alpha = st.hover_t;
            p.tip.x = self.mx;
            p.tip.y = self.my;
            p.tip.bounds = pr;
            p.tip.title = Some(s.name.unwrap_or("").to_string());
            let col = viz_color(self, s.color, p.hs as usize);
            p.tip.row(
                o.x_label.unwrap_or("x"),
                fmt_value(o.x_format, s.points[hi_].x),
                col,
            );
            p.tip.row(
                o.y_label.unwrap_or("y"),
                fmt_value(o.y_format, s.points[hi_].y),
                CLEAR,
            );
            if !s.sizes.is_empty() {
                p.tip.row("Size", fmt_value(None, s.sizes[hi_]), CLEAR);
            }
        }
        let hov = flat >= 0;
        viz_node(
            self,
            id,
            if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            },
            px(h),
            Rc::new(move |ui: &mut Ctx, k: usize| paint_scatter(ui, k, &p)),
            hov,
        );
        if flat >= 0 {
            self.set_cursor(Cursor::Hand);
        }
        if r.clicked {
            flat
        } else {
            -1
        }
    }
}
