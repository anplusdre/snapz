//! Charts: line and area, bar (grouped or stacked), donut, sparkline and
//! gauge. Charts animate in once, show a crosshair and a tooltip on hover,
//! and use the theme's series palette.
use crate::ctx::*;
use crate::draw::CVert;
use crate::layout::*;
use crate::theme::alpha;
use crate::*;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default)]
pub struct Series<'a> {
    pub name: Option<&'a str>,
    pub values: &'a [f32],
    /// default: series palette
    pub color: Color,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ChartOpts<'a> {
    pub width: Size,
    /// default 220 (donut 180)
    pub height: f32,
    /// x axis labels (donut: unused, labels are an argument)
    pub labels: Option<&'a [&'a str]>,
    pub label_count: i32,
    /// fill under lines
    pub area: bool,
    pub no_grid: bool,
    pub no_legend: bool,
    /// bar chart
    pub stacked: bool,
    /// curved lines
    pub smooth: bool,
    /// printf style value format for axis and tooltip, e.g. "$%.0fk"
    pub format: Option<&'a str>,
    /// fixed y range when min != max
    pub min: f32,
    pub max: f32,
}

#[derive(Default)]
struct ChartState {
    intro: Spring,
    hx: Spring,
    hover_t: f32,
    hover: i32,
    init: bool,
    plot_x: f32,
    plot_w: f32,
}

pub(crate) fn nice_range(mut lo: f32, mut hi: f32, target_ticks: i32) -> (f32, f32, f32) {
    if hi <= lo {
        hi = lo + 1.0;
    }
    let range = hi - lo;
    let rough = range / target_ticks as f32;
    let mag = 10.0f32.powf(rough.log10().floor());
    let norm = rough / mag;
    let mut step = if norm < 1.5 {
        1.0
    } else if norm < 2.25 {
        2.0
    } else if norm < 3.5 {
        2.5
    } else if norm < 7.5 {
        5.0
    } else {
        10.0
    };
    step *= mag;
    lo = (lo / step).floor() * step;
    let mut out_hi = (hi / step).ceil() * step;
    if out_hi - lo < step * 0.5 {
        out_hi = lo + step;
    }
    (lo, out_hi, step)
}

pub(crate) fn fmt_value(fmt: Option<&str>, v: f32) -> String {
    if let Some(fmt) = fmt {
        let mut s = cfmt(fmt, v as f64);
        // money gets its thousands separators: "$3,220", not "$3220"
        if fmt.contains('$') || fmt.contains('\u{20ac}') || fmt.contains('\u{a3}') {
            let b = s.as_bytes();
            let d = b.iter().position(|c| c.is_ascii_digit()).unwrap_or(b.len());
            let run = b[d..].iter().take_while(|c| c.is_ascii_digit()).count();
            if run >= 4 {
                let mut o = String::with_capacity(s.len() + run / 3);
                o.push_str(&s[..d]);
                for (i, ch) in s[d..d + run].chars().enumerate() {
                    o.push(ch);
                    if (run - 1 - i) % 3 == 0 && i < run - 1 {
                        o.push(',');
                    }
                }
                o.push_str(&s[d + run..]);
                s = o;
            }
        }
        // zero needs no magnitude: "$0k" reads as "$0"
        if v == 0.0 {
            let b = s.as_bytes();
            let n = b.len();
            if n >= 2 && b[n - 2] == b'0' && matches!(b[n - 1], b'k' | b'K' | b'M' | b'B') {
                s.pop();
            }
        }
        return s;
    }
    let a = v.abs();
    if a >= 1e9 {
        return format!("{:.1}B", (v / 1e9) as f64);
    }
    if a >= 1e6 {
        return format!("{:.1}M", (v / 1e6) as f64);
    }
    if a >= 1e4 {
        return format!("{:.0}k", (v / 1e3) as f64);
    }
    if a >= 1e3 {
        return format!("{:.1}k", (v / 1e3) as f64);
    }
    if a != a.floor() && a < 10.0 {
        return format!("{:.2}", v as f64);
    }
    if a != a.floor() {
        return format!("{:.1}", v as f64);
    }
    format!("{:.0}", v as f64)
}

fn series_color(ui: &Ctx, color: Color, k: usize) -> Color {
    if color.is_set() {
        return ui.color_of(color);
    }
    ui.theme.colors[Token::Series1 as usize + (k % 6)]
}

/// The chart data a paint closure owns.
struct OwnedSeries {
    name: String,
    values: Vec<f32>,
    color: Color,
}

struct ChartPaint {
    series: Vec<OwnedSeries>,
    labels: Option<Vec<String>>,
    label_count: i32,
    format: Option<String>,
    no_grid: bool,
    stacked: bool,
    area: bool,
    smooth: bool,
    min: f32,
    max: f32,
    intro: f32,
    hover: i32,
    hover_t: f32,
    hx: f32,
    bars: bool,
    state_id: Id,
}

fn chart_tooltip(ui: &mut Ctx, p: &ChartPaint, plot: Rect, anchor_x: f32, anchor_y: f32, idx: i32) {
    if p.hover_t <= 0.01 {
        return;
    }
    let pad = ui
        .tune(ui.theme.pads.chart_tooltip, Pad::NONE, None)
        .side(10.0, 0);
    let lh = 18.0f32;
    let tsm = ui.theme.text_sm;
    let fmt = p.format.as_deref();
    let iu = idx as usize;
    let title = match &p.labels {
        Some(l) if idx < p.label_count => std::borrow::Cow::Borrowed(l[iu].as_str()),
        _ => std::borrow::Cow::Owned(format!("#{}", idx + 1)),
    };
    let mut w = ui.text_width(FONT_MEDIUM, tsm, title.as_bytes(), false);
    // the value strings and their widths are reused by the draw loop below
    let mut vals: Vec<(String, f32)> = Vec::with_capacity(p.series.len());
    for s in &p.series {
        if iu >= s.values.len() {
            continue;
        }
        let vs = fmt_value(fmt, s.values[iu]);
        let lw = ui.text_width(FONT_BODY, tsm, s.name.as_bytes(), false);
        let vw = ui.text_width(FONT_MEDIUM, tsm, vs.as_bytes(), true);
        w = fmax(w, 14.0 + lw + 18.0 + vw);
        vals.push((vs, vw));
    }
    let ww = w + pad * 2.0;
    let hh = pad * 2.0 + lh * (1 + p.series.len()) as f32 + 2.0;
    let mut x = anchor_x + 14.0;
    let mut y = anchor_y - hh * 0.5;
    if x + ww > plot.x + plot.w {
        x = anchor_x - 14.0 - ww;
    }
    if x < plot.x - 40.0 {
        x = plot.x - 40.0;
    }
    if y < plot.y - 8.0 {
        y = plot.y - 8.0;
    }
    if y + hh > plot.y + plot.h + 8.0 {
        y = plot.y + plot.h + 8.0 - hh;
    }
    let r = rect(x, y, ww, hh);
    ui.push_xform(1.0, 0.0, 0.0, p.hover_t, 0.0, 0.0);
    ui.draw_elevation(r, corners(12.0), Elevation::Raised, 1.0);
    let border = if ui.mode == ThemeMode::Dark {
        ui.c(Token::Border)
    } else {
        rgba(0, 0, 0, 18)
    };
    let sr = ui.c(Token::SurfaceRaised);
    ui.draw_rect_border(r, corners(12.0), sr, border, 1.0);
    let mut ty = y + pad;
    let fh = ui.font_line_height(FONT_MEDIUM, tsm);
    let fg = ui.c(Token::Foreground);
    let sec = ui.c(Token::TextSecondary);
    ui.draw_text_line(
        FONT_MEDIUM,
        tsm,
        x + pad,
        ty + (lh - fh) * 0.5,
        fg,
        title.as_bytes(),
        false,
    );
    ty += lh + 2.0;
    let mut vi = 0;
    for (k, s) in p.series.iter().enumerate() {
        if iu >= s.values.len() {
            continue;
        }
        let c = series_color(ui, s.color, k);
        ui.draw_rect(
            rect(x + pad, ty + lh * 0.5 - 4.0, 8.0, 8.0),
            corners(2.5),
            c,
        );
        ui.draw_text_line(
            FONT_BODY,
            tsm,
            x + pad + 14.0,
            ty + (lh - fh) * 0.5,
            sec,
            s.name.as_bytes(),
            false,
        );
        let (vs, vw) = &vals[vi];
        let vw = *vw;
        vi += 1;
        ui.draw_text_line(
            FONT_MEDIUM,
            tsm,
            x + ww - pad - vw,
            ty + (lh - fh) * 0.5,
            fg,
            vs.as_bytes(),
            true,
        );
        ty += lh;
    }
    ui.pop_xform();
}

/// Catmull-Rom x with a clamped cubic Hermite y (no overshoot), 8 segments per span.
fn smooth_points(inp: &[Vec2]) -> Vec<Vec2> {
    let n = inp.len();
    let seg = 8;
    let mut o = Vec::with_capacity((n - 1) * seg + 1);
    for i in 0..n - 1 {
        let p0 = inp[if i > 0 { i - 1 } else { i }];
        let p1 = inp[i];
        let p2 = inp[i + 1];
        let p3 = inp[if i + 2 < n { i + 2 } else { i + 1 }];
        for s in 0..seg {
            let t = s as f32 / seg as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let mut m1 = (p2.y - p0.y) * 0.5;
            let mut m2 = (p3.y - p1.y) * 0.5;
            let d = p2.y - p1.y;
            if (d > 0.0 && m1 < 0.0) || (d < 0.0 && m1 > 0.0) {
                m1 = 0.0;
            }
            if (d > 0.0 && m2 < 0.0) || (d < 0.0 && m2 > 0.0) {
                m2 = 0.0;
            }
            let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
            let h10 = t3 - 2.0 * t2 + t;
            let h01 = -2.0 * t3 + 3.0 * t2;
            let h11 = t3 - t2;
            let y = h00 * p1.y + h10 * m1 + h01 * p2.y + h11 * m2;
            o.push(vec2(p1.x + (p2.x - p1.x) * t, y));
        }
    }
    o.push(inp[n - 1]);
    o
}

fn paint_xy_chart(ui: &mut Ctx, k: usize, p: &ChartPaint) {
    let r = ui.nodes[k].rect;
    let fmt = p.format.as_deref();
    let mut npts = 0usize;
    let mut lo = 1e30f32;
    let mut hi = -1e30f32;
    for s in &p.series {
        npts = npts.max(s.values.len());
        for i in 0..s.values.len() {
            let mut v = s.values[i];
            if p.bars && p.stacked {
                let mut sum = 0.0;
                for t in &p.series {
                    if i < t.values.len() {
                        sum += t.values[i];
                    }
                }
                v = sum;
            }
            lo = fmin(lo, v);
            hi = fmax(hi, v);
        }
    }
    if npts == 0 {
        return;
    }
    if p.min != p.max {
        lo = p.min;
        hi = p.max;
    } else if p.bars || (lo >= 0.0 && lo <= hi * 0.45) {
        lo = fmin(lo, 0.0);
    }
    let step;
    if p.min != p.max {
        // a fixed range keeps its ends: pick the nice step that divides it evenly, nearest four intervals
        let range = hi - lo;
        let (mut best, mut best_d) = (0.0f32, 1e9f32);
        let mut mag = 10.0f32.powf(range.log10().floor() - 1.0);
        const M: [f32; 4] = [1.0, 2.0, 2.5, 5.0];
        for _ in 0..3 {
            for m in M {
                let st = m * mag;
                let n = range / st;
                if !(2.5..=6.5).contains(&n) || (n - n.round()).abs() > 1e-3 {
                    continue;
                }
                if (n - 4.0).abs() < best_d {
                    best_d = (n - 4.0).abs();
                    best = st;
                }
            }
            mag *= 10.0;
        }
        if best > 0.0 {
            step = best;
        } else {
            let (a, b, s) = nice_range(lo, hi, 4);
            lo = a;
            hi = b;
            step = s;
        }
    } else {
        let (a, b, s) = nice_range(lo, hi, 4);
        lo = a;
        hi = b;
        step = s;
    }
    let fs = ui.theme.text_xs + 0.5;
    let mut axis_w = 0.0f32;
    let mut ticks: Vec<(String, f32)> = Vec::with_capacity(8);
    let mut v = lo;
    while v <= hi + step * 0.5 {
        let lbl = fmt_value(fmt, v);
        let lw = ui.text_width(FONT_BODY, fs, lbl.as_bytes(), true);
        axis_w = fmax(axis_w, lw);
        ticks.push((lbl, lw));
        v += step;
    }
    let label_h = if p.labels.is_some() { 22.0 } else { 4.0 };
    let plot = rect(
        r.x + axis_w + 10.0,
        r.y + 6.0,
        r.w - axis_w - 12.0,
        r.h - label_h - 8.0,
    );
    if plot.w <= 10.0 || plot.h <= 10.0 {
        return;
    }
    {
        let st = ui.st::<ChartState>(p.state_id);
        st.plot_x = plot.x - r.x;
        st.plot_w = plot.w;
    }
    let fh = ui.font_line_height(FONT_BODY, fs);
    // grid
    let (border, subtle, muted) = (
        ui.c(Token::Border),
        ui.c(Token::BorderSubtle),
        ui.c(Token::TextMuted),
    );
    let mut v = lo;
    let mut ti = 0;
    while v <= hi + step * 0.5 {
        let mut y = plot.y + plot.h - (v - lo) / (hi - lo) * plot.h;
        y = (y * ui.scale).round() / ui.scale + 0.5 / ui.scale;
        if !p.no_grid {
            ui.draw_rect(
                rect(plot.x, y - 0.5, plot.w, 1.0),
                corners(0.0),
                if v.abs() < step * 0.01 {
                    border
                } else {
                    subtle
                },
            );
        }
        let (lbl, lw) = &ticks[ti];
        ti += 1;
        ui.draw_text_line(
            FONT_BODY,
            fs,
            plot.x - 10.0 - *lw,
            y - fh * 0.5,
            muted,
            lbl.as_bytes(),
            true,
        );
        v += step;
    }
    // x labels
    let slot = if p.bars {
        plot.w / npts as f32
    } else if npts > 1 {
        plot.w / (npts - 1) as f32
    } else {
        plot.w
    };
    if let Some(labels) = &p.labels {
        let mut last_end = -1e9f32;
        for i in 0..npts.min(p.label_count.max(0) as usize) {
            let cx = if p.bars {
                plot.x + slot * (i as f32 + 0.5)
            } else {
                plot.x + slot * i as f32
            };
            let lw = ui.text_width(FONT_BODY, fs, labels[i].as_bytes(), false);
            let mut x = cx - lw * 0.5;
            if !p.bars && i == 0 {
                x = cx - fmin(lw * 0.5, 4.0);
            }
            if !p.bars && i == npts - 1 {
                x = cx - lw + fmin(lw * 0.5, 4.0);
            }
            if x < last_end + 8.0 {
                continue;
            }
            ui.draw_text_line(
                FONT_BODY,
                fs,
                x,
                plot.y + plot.h + 8.0,
                muted,
                labels[i].as_bytes(),
                false,
            );
            last_end = x + lw;
        }
    }
    let intro = clampf(p.intro, 0.0, 1.0);
    let base_y = plot.y + plot.h - (clampf(0.0, lo, hi) - lo) / (hi - lo) * plot.h;
    if p.bars {
        let ns = p.series.len();
        let group_w = slot * 0.72;
        let mut bw = if p.stacked {
            fmin(group_w, 44.0)
        } else {
            fmin(group_w / ns as f32 - 3.0, 28.0)
        };
        if bw < 2.0 {
            bw = 2.0;
        }
        for i in 0..npts {
            let cx = plot.x + slot * (i as f32 + 0.5);
            let mut acc = 0.0f32;
            let total_w = if p.stacked {
                bw
            } else {
                bw * ns as f32 + 3.0 * (ns as f32 - 1.0)
            };
            let dim = p.hover >= 0 && p.hover != i as i32;
            for (k, s) in p.series.iter().enumerate() {
                if i >= s.values.len() {
                    continue;
                }
                let v = s.values[i] * intro;
                let mut c = series_color(ui, s.color, k);
                if dim {
                    c = alpha(c, 1.0 - 0.55 * p.hover_t);
                }
                let x = if p.stacked {
                    cx - bw * 0.5
                } else {
                    cx - total_w * 0.5 + (bw + 3.0) * k as f32
                };
                let mut y0 = plot.y + plot.h - (acc - lo) / (hi - lo) * plot.h;
                let mut y1 = plot.y + plot.h - (acc + v - lo) / (hi - lo) * plot.h;
                if !p.stacked {
                    y0 = base_y;
                    y1 = plot.y + plot.h - (v - lo) / (hi - lo) * plot.h;
                }
                let top = fmin(y0, y1);
                let h = (y1 - y0).abs();
                let is_top = !p.stacked || k == ns - 1;
                let rad = fmin(4.0, bw * 0.3);
                let mut cr = Corners {
                    tl: if is_top { rad } else { 0.0 },
                    tr: if is_top { rad } else { 0.0 },
                    br: 0.0,
                    bl: 0.0,
                };
                if v < 0.0 {
                    cr = Corners {
                        tl: 0.0,
                        tr: 0.0,
                        br: rad,
                        bl: rad,
                    };
                }
                ui.draw_rect(rect(x, top, bw, h), cr, c);
                if p.stacked {
                    acc += s.values[i] * intro;
                }
            }
        }
        if p.hover >= 0 && (p.hover as usize) < npts {
            let cx = plot.x + slot * (p.hover as f32 + 0.5);
            chart_tooltip(
                ui,
                p,
                plot,
                cx + slot * 0.25,
                plot.y + plot.h * 0.4,
                p.hover,
            );
        }
        return;
    }
    // lines
    ui.push_clip(rect(plot.x - 4.0, r.y, (plot.w + 8.0) * intro, r.h));
    let dark = ui.mode == ThemeMode::Dark;
    for (k, s) in p.series.iter().enumerate() {
        if s.values.is_empty() {
            continue;
        }
        let pts: Vec<Vec2> = s
            .values
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                vec2(
                    plot.x + slot * i as f32,
                    plot.y + plot.h - (v - lo) / (hi - lo) * plot.h,
                )
            })
            .collect();
        let line = if p.smooth && pts.len() > 2 {
            smooth_points(&pts)
        } else {
            pts
        };
        let ln = line.len();
        let c = series_color(ui, s.color, k);
        // with several series only the first is filled: overlapping fills tint each other into a third color
        if p.area && ln > 1 && k == 0 {
            let alpha_top =
                (if p.series.len() > 1 { 0.16 } else { 0.2 }) * if dark { 1.2 } else { 1.0 };
            let mut v = Vec::with_capacity(ln * 2);
            for pt in &line {
                // a flat tint: the area is a quantity, not a glow fading into the page
                v.push(CVert {
                    x: pt.x,
                    y: pt.y,
                    c: alpha(c, alpha_top * 0.6),
                });
                v.push(CVert {
                    x: pt.x,
                    y: base_y,
                    c: alpha(c, alpha_top * 0.6),
                });
            }
            let mut idx = Vec::with_capacity((ln - 1) * 6);
            for i in 0..ln - 1 {
                let a = i as u32 * 2;
                idx.extend_from_slice(&[a, a + 2, a + 3, a, a + 3, a + 1]);
            }
            ui.draw_triangles(&v, &idx);
        }
        ui.draw_polyline(&line, 2.0, c, false);
    }
    ui.pop_clip();
    if p.hover >= 0 && p.hover_t > 0.01 {
        let hx = p.hx;
        let bs = ui.c(Token::BorderStrong);
        ui.draw_rect(
            rect(hx - 0.5, plot.y, 1.0, plot.h),
            corners(0.0),
            alpha(bs, p.hover_t),
        );
        let mut ay = plot.y + plot.h;
        let hu = p.hover as usize;
        let surf = ui.c(Token::Surface);
        for (k, s) in p.series.iter().enumerate() {
            if hu >= s.values.len() {
                continue;
            }
            let y = plot.y + plot.h - (s.values[hu] - lo) / (hi - lo) * plot.h;
            ay = fmin(ay, y);
            let c = vec2(plot.x + slot * p.hover as f32, y);
            ui.draw_circle(c, 5.5, alpha(surf, p.hover_t));
            let sc = series_color(ui, s.color, k);
            ui.draw_circle(c, 3.5, alpha(sc, p.hover_t));
        }
        chart_tooltip(ui, p, plot, hx, ay + 30.0, p.hover);
    }
}

#[derive(Clone)]
struct DonutPaint {
    values: Vec<f32>,
    intro: f32,
    hover: i32,
    hover_t: f32,
    total: f32,
    format: Option<String>,
    labels: Option<Vec<String>>,
}

fn paint_donut(ui: &mut Ctx, k: usize, p: &DonutPaint) {
    let r = ui.nodes[k].rect;
    let size = fmin(r.w, r.h);
    let c = vec2(r.x + r.w * 0.5, r.y + r.h * 0.5);
    let thick = size * 0.13;
    let radius = size * 0.5 - thick * 0.5 - 4.0;
    let total = if p.total > 0.0 { p.total } else { 1.0 };
    let mut a = -PI * 0.5;
    let sweep_total = 2.0 * PI * clampf(p.intro, 0.0, 1.0);
    let gap = 2.2 / radius;
    // the track only shows where the intro has not reached yet, so the gaps between segments are the card itself
    if sweep_total < 2.0 * PI - 0.001 {
        let tc = alpha(ui.c(Token::ControlTrack), 0.5);
        ui.draw_arc(c, radius, a + sweep_total, a + 2.0 * PI, thick, tc);
    }
    for (kk, &v) in p.values.iter().enumerate() {
        let sw = v / total * sweep_total;
        if sw <= 0.0 {
            continue;
        }
        let a0 = a + gap * 0.5;
        let a1 = a + sw - gap * 0.5;
        if a1 > a0 {
            let th = thick
                + if p.hover == kk as i32 {
                    5.0 * p.hover_t
                } else {
                    0.0
                };
            let mut col = ui.theme.colors[Token::Series1 as usize + (kk % 6)];
            if p.hover >= 0 && p.hover != kk as i32 {
                col = alpha(col, 1.0 - 0.45 * p.hover_t);
            }
            ui.draw_arc(c, radius, a0, a1, th, col);
        }
        a += sw;
    }
    // percentage data shows the leading (or hovered) segment instead of a total
    let fmt = p.format.as_deref();
    let pct = fmt.is_some_and(|f| f.contains("%%"));
    let mut show = if p.hover >= 0 && p.hover_t > 0.5 {
        p.hover
    } else {
        -1
    };
    if show < 0 && pct {
        show = 0;
        for kk in 1..p.values.len() {
            if p.values[kk] > p.values[show as usize] {
                show = kk as i32;
            }
        }
    }
    let val = fmt_value(
        fmt,
        if show >= 0 {
            p.values[show as usize]
        } else {
            p.total
        },
    );
    let vs = fmax(14.0, size * 0.16);
    let vw = ui.text_width(FONT_DISPLAY, vs, val.as_bytes(), true);
    let vh = ui.font_line_height(FONT_DISPLAY, vs);
    let fg = ui.c(Token::Foreground);
    ui.draw_text_line(
        FONT_DISPLAY,
        vs,
        c.x - vw * 0.5,
        c.y - vh * 0.62,
        fg,
        val.as_bytes(),
        true,
    );
    let mut sub = "Total".to_string();
    if show >= 0 {
        let su = show as usize;
        sub = match &p.labels {
            Some(l) => l[su].clone(),
            None => format!("{:.0}%", (p.values[su] / total * 100.0) as f64),
        };
    }
    let tsm = ui.theme.text_sm;
    let sw2 = ui.text_width(FONT_BODY, tsm, sub.as_bytes(), true);
    let sc = ui.c(Token::TextSecondary);
    ui.draw_text_line(
        FONT_BODY,
        tsm,
        c.x - sw2 * 0.5,
        c.y + vh * 0.42,
        sc,
        sub.as_bytes(),
        true,
    );
}

impl Ctx {
    fn legend(&mut self, series: &[Series]) -> i32 {
        let row = self.node_new(0);
        {
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.gap = 16.0;
            n.flags |= NF_ROW_WRAP; // series names wrap rather than truncate
        }
        self.open(row);
        for (k, s) in series.iter().enumerate() {
            let item = self.node_new(0);
            self.node(item).dir = Dir::Row as u8;
            self.node(item).gap = 6.0;
            self.open(item);
            let sw = self.leaf(0, px(8.0), px(8.0));
            let c = series_color(self, s.color, k);
            self.node(sw).bg = c;
            self.node(sw).radius = corners(2.5);
            let fs = self.fsz(self.theme.text_sm);
            let sc = self.c(Token::TextSecondary);
            let t = self.text_node(s.name.unwrap_or("").as_bytes(), FONT_BODY, fs, sc, false);
            self.node(t).line_height = 1.3;
            self.close();
        }
        self.close();
        row
    }

    fn xy_chart(&mut self, id_str: &str, series: &[Series], o: &ChartOpts, bars: bool) {
        let id = self.make_id(id_str);
        let plot_id = id ^ 0x9107;
        let st = self.st::<ChartState>(id);
        let r = self.interact(plot_id, 0);
        let pr = self.prev_rect(plot_id);
        let npts = series.iter().map(|s| s.values.len()).max().unwrap_or(0) as i32;
        // hover index from the mouse position, using the same geometry as paint
        let mut hover = -1;
        if r.hovered && npts > 0 && pr.w > 0.0 {
            let px_ = pr.x + if st.plot_w > 0.0 { st.plot_x } else { 40.0 };
            let pw = if st.plot_w > 0.0 {
                st.plot_w
            } else {
                pr.w - 42.0
            };
            let rel = (self.mx - px_) / pw;
            hover = if bars {
                (rel * npts as f32).floor() as i32
            } else {
                (rel * (npts - 1) as f32 + 0.5).floor() as i32
            };
            hover = hover.clamp(0, npts - 1);
        }
        self.spring(&mut st.intro, 1.0, (0.9, 0.0));
        self.tween(
            &mut st.hover_t,
            if hover >= 0 { 1.0 } else { 0.0 },
            if hover >= 0 { 0.12 } else { 0.2 },
        );
        if hover >= 0 {
            st.hover = hover;
        }
        let col = self.node_new(id);
        self.node(col).gap = 12.0;
        self.node(col).w = if o.width.kind != SizeKind::Fit {
            o.width
        } else {
            FILL
        };
        self.open(col);
        if !o.no_legend && series.len() > 1 {
            self.legend(series);
        }
        let plot = self.leaf(
            plot_id,
            FILL,
            px(if o.height > 0.0 { o.height } else { 220.0 }),
        );
        self.node(plot).self_align = Align::Stretch as u8;
        self.mark_interactive(plot, 0);
        let label_count = if o.label_count > 0 {
            o.label_count
        } else {
            npts
        };
        let labels = o.labels.map(|l| {
            (0..label_count.max(0) as usize)
                .map(|k| l.get(k).copied().unwrap_or("").to_string())
                .collect()
        });
        let mut p = ChartPaint {
            series: series
                .iter()
                .map(|s| OwnedSeries {
                    name: s.name.unwrap_or("").to_string(),
                    values: s.values.to_vec(),
                    color: s.color,
                })
                .collect(),
            labels,
            label_count,
            format: o.format.map(|f| f.to_string()),
            no_grid: o.no_grid,
            stacked: o.stacked,
            area: o.area,
            smooth: o.smooth,
            min: o.min,
            max: o.max,
            intro: st.intro.x,
            hover: if st.hover_t > 0.01 { st.hover } else { -1 },
            hover_t: st.hover_t,
            hx: 0.0,
            bars,
            state_id: id,
        };
        if !bars && pr.w > 0.0 && npts > 1 {
            // glide the crosshair between points
            let px_ = pr.x + if st.plot_w > 0.0 { st.plot_x } else { 40.0 };
            let pw = if st.plot_w > 0.0 {
                st.plot_w
            } else {
                pr.w - 42.0
            };
            let target = px_ + pw * st.hover as f32 / (npts - 1) as f32;
            if !st.init || st.hover_t < 0.05 {
                st.hx.x = target;
                st.init = true;
            }
            self.spring(&mut st.hx, target, (0.22, 0.0));
            p.hx = st.hx.x;
        }
        self.node(plot).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            paint_xy_chart(ui, k, &p)
        }));
        self.close();
        self.last_id = plot_id;
    }

    pub fn line_chart(&mut self, id: &str, series: &[Series], o: ChartOpts) {
        self.xy_chart(id, series, &o, false);
    }

    pub fn bar_chart(&mut self, id: &str, series: &[Series], o: ChartOpts) {
        self.xy_chart(id, series, &o, true);
    }

    pub fn donut_chart(
        &mut self,
        id_str: &str,
        values: &[f32],
        labels: Option<&[&str]>,
        o: ChartOpts,
    ) {
        let count = values.len();
        let id = self.make_id(id_str);
        let did = id ^ 0xD0;
        let st = self.st::<ChartState>(id);
        let r = self.interact(did, 0);
        let pr = self.prev_rect(did);
        let mut total = 0.0f32;
        for &v in values {
            total += if v > 0.0 { v } else { 0.0 };
        }
        let mut hover = -1;
        if r.hovered && pr.w > 0.0 && total > 0.0 {
            let cx = pr.x + pr.w * 0.5;
            let cy = pr.y + pr.h * 0.5;
            let dx = self.mx - cx;
            let dy = self.my - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let size = fmin(pr.w, pr.h);
            if dist > size * 0.25 && dist < size * 0.5 {
                let mut ang = dy.atan2(dx) + PI * 0.5;
                if ang < 0.0 {
                    ang += 2.0 * PI;
                }
                let mut acc = 0.0;
                for (k, &v) in values.iter().enumerate() {
                    acc += v / total * 2.0 * PI;
                    if ang <= acc {
                        hover = k as i32;
                        break;
                    }
                }
            }
        }
        self.spring(&mut st.intro, 1.0, (1.0, 0.0));
        self.tween(&mut st.hover_t, if hover >= 0 { 1.0 } else { 0.0 }, T_HOVER);
        if hover >= 0 {
            st.hover = hover;
        }
        let mut size = if o.height > 0.0 { o.height } else { 180.0 };
        // The row takes the width it is given; the legend sits beside the donut,
        // and moves below it only when last frame's width left no room for it.
        let legend = !o.no_legend && labels.is_some();
        let prev = self.prev_rect(id);
        let mut stack = false;
        let fs = self.fsz(self.theme.text_body);
        let mut legend_w = 0.0;
        let full = size;
        let pct_of = |v: f32| {
            if total > 0.0 {
                (v / total * 100.0) as f64
            } else {
                0.0
            }
        };
        if let Some(ls) = labels.filter(|_| legend) {
            let (mut ml, mut mv) = (0.0f32, 0.0f32);
            for k in 0..count {
                ml = fmax(
                    ml,
                    self.text_width(
                        FONT_BODY,
                        fs,
                        ls.get(k).copied().unwrap_or("").as_bytes(),
                        false,
                    ),
                );
                let v = format!("{:.0}%", pct_of(values[k]));
                mv = fmax(mv, self.text_width(FONT_MEDIUM, fs, v.as_bytes(), true));
            }
            legend_w = 8.0 + 8.0 + ml + 8.0 + 16.0 + 8.0 + mv + 2.0;
        }
        if prev.w > 0.0 {
            // narrower: the donut shrinks first, then the legend moves below it
            let room = if legend {
                prev.w - 24.0 - legend_w
            } else {
                prev.w
            };
            if room >= 120.0 {
                size = fmin(size, room);
            } else if legend {
                stack = true;
                size = fmin(size, fmax(120.0, prev.w));
            } else {
                size = fmax(80.0, room);
            }
        }
        let row = self.node_new(id);
        {
            let n = self.node(row);
            n.dir = if stack {
                Dir::Column as u8
            } else {
                Dir::Row as u8
            };
            n.gap = if stack { 16.0 } else { 24.0 };
            n.align = if stack {
                Align::Start as u8
            } else {
                Align::Center as u8
            };
        }
        // it always asks for the side by side width, so a container that fits its
        // content offers that room again as soon as it has it
        self.soft_width(
            row,
            o.width,
            if legend { full + 24.0 + legend_w } else { full },
        );
        self.open(row);
        let dn = self.leaf(did, px(size), px(size));
        self.mark_interactive(dn, 0);
        let p = DonutPaint {
            values: values
                .iter()
                .map(|&v| if v > 0.0 { v } else { 0.0 })
                .collect(),
            intro: st.intro.x,
            hover: if st.hover_t > 0.01 { st.hover } else { -1 },
            hover_t: st.hover_t,
            total,
            format: o.format.map(|f| f.to_string()),
            labels: labels.map(|l| {
                (0..count)
                    .map(|k| l.get(k).copied().unwrap_or("").to_string())
                    .collect()
            }),
        };
        let (phover, phover_t) = (p.hover, p.hover_t);
        self.node(dn).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            paint_donut(ui, k, &p)
        }));
        if let Some(ls) = labels.filter(|_| legend) {
            let col = self.node_new(0);
            self.node(col).gap = 10.0;
            self.open(col);
            for k in 0..count {
                let it = self.node_new(0);
                {
                    // rows as wide as the widest one, values pushed to its right edge: the
                    // percentages line up without padding the legend to a fixed width
                    let n = self.node(it);
                    n.dir = Dir::Row as u8;
                    n.gap = 8.0;
                    n.w = FILL;
                    n.opacity = if phover >= 0 && phover != k as i32 {
                        1.0 - 0.4 * phover_t
                    } else {
                        1.0
                    };
                }
                self.open(it);
                let sw = self.leaf(0, px(8.0), px(8.0));
                let c = self.theme.colors[Token::Series1 as usize + (k % 6)];
                self.node(sw).bg = c;
                self.node(sw).radius = corners(2.5);
                let sc = self.c(Token::TextSecondary);
                let t = self.text_node(ls[k].as_bytes(), FONT_BODY, fs, sc, false);
                self.node(t).line_height = 1.3;
                self.node(t).flags |= NF_KEEP_W; // a legend never truncates its names
                let gapn = self.leaf(0, grow(1.0), px(1.0));
                self.node(gapn).min_w = 16.0;
                let vs = format!("{:.0}%", pct_of(values[k]));
                let fsb = self.fsz(self.theme.text_body);
                let fg = self.c(Token::Foreground);
                let v = self.text_node(vs.as_bytes(), FONT_MEDIUM, fsb, fg, false);
                self.node(v).line_height = 1.3;
                self.node(v).flags |= NF_TABULAR;
                self.close();
            }
            self.close();
        }
        self.close();
        self.last_id = did;
    }

    /// A small line with a dot at its end.
    pub fn sparkline(&mut self, values: &[f32], width: Size, height: f32, color: Color) {
        let i = self.leaf(
            0,
            if width.kind != SizeKind::Fit {
                width
            } else {
                px(120.0)
            },
            px(if height > 0.0 { height } else { 32.0 }),
        );
        let vals: Vec<f32> = values.to_vec();
        let col = if color.is_set() {
            self.color_of(color)
        } else {
            self.theme.colors[Token::Series1 as usize]
        };
        self.node(i).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let r = ui.nodes[k].rect;
            let n = vals.len();
            if n < 2 {
                return;
            }
            let mut lo = 1e30f32;
            let mut hi = -1e30f32;
            for &v in &vals {
                lo = fmin(lo, v);
                hi = fmax(hi, v);
            }
            if hi <= lo {
                hi = lo + 1.0;
            }
            let pts: Vec<Vec2> = vals
                .iter()
                .enumerate()
                .map(|(i, &v)| {
                    vec2(
                        r.x + 2.0 + (r.w - 4.0) * i as f32 / (n - 1) as f32,
                        r.y + 3.0 + (r.h - 6.0) * (1.0 - (v - lo) / (hi - lo)),
                    )
                })
                .collect();
            // a line and where it ends: no fill under it, the shape is the information
            ui.draw_polyline(&pts, 1.75, col, false);
            ui.draw_circle(pts[n - 1], 3.0, col);
        }));
        if width.kind == SizeKind::Grow {
            self.node(i).self_align = Align::Stretch as u8;
        }
    }

    /// A 270 degree meter that turns amber over 75% and red over 90%.
    pub fn gauge(&mut self, label: Option<&str>, value: f32, mut size: f32) {
        if size <= 0.0 {
            size = 140.0;
        }
        let id = self.make_id(label.unwrap_or("gauge"));
        let shown = self.animate(id, clampf(value, 0.0, 1.0));
        let i = self.leaf(0, px(size), px(size));
        self.node(i).self_align = ALIGN_NOSTRETCH;
        let label: Option<Rc<str>> = label.map(Rc::from);
        self.node(i).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let r = ui.nodes[k].rect;
            let size = fmin(r.w, r.h);
            let c = vec2(r.x + r.w * 0.5, r.y + r.h * 0.5);
            let thick = size * 0.09;
            let rad = size * 0.5 - thick;
            let a0 = PI * 0.75;
            let a1 = PI * 2.25;
            let track = ui.c(Token::ControlTrack);
            ui.draw_arc(c, rad, a0, a1, thick, track);
            let v = clampf(shown, 0.0, 1.0);
            let col = if v > 0.9 {
                ui.c(Token::Danger)
            } else if v > 0.75 {
                ui.c(Token::Warning)
            } else {
                ui.c(Token::ControlOn)
            };
            if v > 0.001 {
                ui.draw_arc(c, rad, a0, a0 + (a1 - a0) * v, thick, col);
            }
            // round caps
            let e0 = vec2(c.x + a0.cos() * rad, c.y + a0.sin() * rad);
            ui.draw_circle(e0, thick * 0.5, if v > 0.001 { col } else { track });
            let e1 = vec2(
                c.x + (a0 + (a1 - a0) * v).cos() * rad,
                c.y + (a0 + (a1 - a0) * v).sin() * rad,
            );
            if v > 0.001 {
                ui.draw_circle(e1, thick * 0.5, col);
            }
            let vs = format!("{:.0}%", (v * 100.0) as f64);
            let fs = size * 0.2;
            let w = ui.text_width(FONT_DISPLAY, fs, vs.as_bytes(), true);
            let h = ui.font_line_height(FONT_DISPLAY, fs);
            let fg = ui.c(Token::Foreground);
            ui.draw_text_line(
                FONT_DISPLAY,
                fs,
                c.x - w * 0.5,
                c.y - h * 0.55,
                fg,
                vs.as_bytes(),
                true,
            );
            if let Some(l) = label.as_deref() {
                let tsm = ui.theme.text_sm;
                let lw = ui.text_width(FONT_BODY, tsm, l.as_bytes(), false);
                let sc = ui.c(Token::TextSecondary);
                ui.draw_text_line(
                    FONT_BODY,
                    tsm,
                    c.x - lw * 0.5,
                    c.y + h * 0.45,
                    sc,
                    l.as_bytes(),
                    false,
                );
            }
        }));
    }
}
