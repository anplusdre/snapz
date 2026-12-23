//! Pickers and capture: multi-select, date range, time, wheel, time dial,
//! ruler and histogram sliders, signature pad, dropzone and avatar upload
use crate::ctx::*;
use crate::layout::*;
use crate::overlay::MenuNav;
use crate::theme::{alpha, mix};
use crate::widgets::ScrollState;
use crate::*;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default)]
pub struct MultiSelectOpts<'a> {
    pub label: Option<&'a str>,
    pub placeholder: Option<&'a str>,
    pub icons: Option<&'a [&'a str]>,
    pub searchable: bool,
    /// chips before "+N", default 3
    pub max_chips: i32,
    pub width: Size,
}

/// A zero start year means nothing is chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DateRange {
    pub start: Date,
    pub end: Date,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DateRangeOpts<'a> {
    pub label: Option<&'a str>,
    pub placeholder: Option<&'a str>,
    pub width: Size,
    pub no_presets: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TimeOpts<'a> {
    pub label: Option<&'a str>,
    pub twelve_hour: bool,
    /// default 5
    pub minute_step: i32,
    pub width: Size,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WheelOpts {
    /// visible rows (odd), default 5
    pub rows: i32,
    pub width: Size,
    pub loop_: bool,
    pub join_left: bool,
    pub join_right: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RulerOpts<'a> {
    /// default 1
    pub step: f32,
    /// a labelled tick every n steps, default 10
    pub major_every: i32,
    /// points between ticks, default 9
    pub spacing: f32,
    /// value formatter, default `{:.0}`
    pub format: Option<fn(f32) -> String>,
    pub unit: Option<&'a str>,
    pub width: Size,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct HistogramOpts {
    /// default 56
    pub height: f32,
    /// value formatter, default `{:.0}`
    pub format: Option<fn(f32) -> String>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SignatureOpts<'a> {
    pub width: Size,
    /// default 180
    pub height: f32,
    pub placeholder: Option<&'a str>,
    pub ink: Color,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DropzoneOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    /// default "Drop files here"
    pub title: Option<&'a str>,
    /// default "or click to browse"
    pub description: Option<&'a str>,
    pub icon: Option<&'a str>,
    /// extensions, e.g. "png;jpg"
    pub accept: Option<&'a str>,
    /// default 168
    pub height: f32,
    pub width: Size,
    /// one row instead of a tall area
    pub compact: bool,
}

const MON: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn fmt_default(v: f32) -> String {
    format!("{:.0}", v as f64)
}

pub fn date_to_days(d: Date) -> i32 {
    let (mut y, m, dd) = (d.year, d.month, d.day);
    y -= (m <= 2) as i32;
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = (y - era * 400) as u32;
    let doy = ((153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + dd - 1) as u32;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe as i32 - 719468
}

pub fn date_from_days(mut z: i32) -> Date {
    z += 719468;
    let era = (if z >= 0 { z } else { z - 146096 }) / 146097;
    let doe = (z - era * 146097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i32 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let dd = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    Date {
        year: y + (m <= 2) as i32,
        month: m as i32,
        day: dd as i32,
    }
}

/// 0 = Monday
fn dow(days: i32) -> i32 {
    let w = (days + 3) % 7;
    if w < 0 {
        w + 7
    } else {
        w
    }
}

fn month_days(y: i32, m: i32) -> i32 {
    const DM: [i32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if m == 2 && ((y % 4 == 0 && y % 100 != 0) || y % 400 == 0) {
        return 29;
    }
    DM[((m - 1 + 12) % 12) as usize]
}

fn contains_nocase(hay: &str, needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    let h = hay.as_bytes();
    (0..h.len()).any(|i| {
        h.len() - i >= needle.len()
            && h[i..i + needle.len()]
                .iter()
                .zip(needle)
                .all(|(a, b)| a.to_ascii_lowercase() == b.to_ascii_lowercase())
    })
}

fn fmt_range(r: DateRange) -> String {
    let m3 = |m: i32| &MON[(m - 1) as usize][..3];
    if r.start.year == 0 {
        return String::new();
    }
    if r.end.year == 0 {
        return format!("{} {}, {}", m3(r.start.month), r.start.day, r.start.year);
    }
    if r.start.year == r.end.year {
        format!(
            "{} {} \u{2013} {} {}, {}",
            m3(r.start.month),
            r.start.day,
            m3(r.end.month),
            r.end.day,
            r.end.year
        )
    } else {
        format!(
            "{} {}, {} \u{2013} {} {}, {}",
            m3(r.start.month),
            r.start.day,
            r.start.year,
            m3(r.end.month),
            r.end.day,
            r.end.year
        )
    }
}

/// True when the file name ends in one of the extensions in `accept`
/// ("png;jpg", case-insensitive). An empty accept takes anything.
pub fn path_has_extension(path: &str, accept: Option<&str>) -> bool {
    let Some(accept) = accept.filter(|a| !a.is_empty()) else {
        return true;
    };
    let p = path.as_bytes();
    let Some(dot) = p.iter().rposition(|&c| c == b'.') else {
        return false;
    };
    let slash = p.iter().rposition(|&c| c == b'/');
    let bslash = p.iter().rposition(|&c| c == b'\\');
    if slash.is_some_and(|s| dot < s) || bslash.is_some_and(|s| dot < s) {
        return false;
    }
    let ext = &p[dot + 1..];
    let a = accept.as_bytes();
    let mut i = 0;
    while i < a.len() {
        while i < a.len() && matches!(a[i], b';' | b',' | b' ' | b'.' | b'*') {
            i += 1;
        }
        let mut e = i;
        while e < a.len() && !matches!(a[e], b';' | b',' | b' ') {
            e += 1;
        }
        if e - i == ext.len()
            && ext
                .iter()
                .zip(&a[i..e])
                .all(|(x, y)| x.to_ascii_lowercase() == y.to_ascii_lowercase())
        {
            return true;
        }
        i = e;
    }
    false
}

#[derive(Default)]
struct MsState {
    hover: f32,
    query: Vec<u8>,
}

#[derive(Default)]
struct RcalState {
    view_y: i32,
    view_m: i32,
    init: bool,
    picking: bool,
    hover: i32,
}

#[derive(Default)]
struct DrpState {
    hover: f32,
    _preset: i32,
}

#[derive(Clone, Copy)]
struct RdayPaint {
    band: bool,
    band_l: bool,
    band_r: bool,
    knob: bool,
    today: bool,
    hover: f32,
    band_c: Color,
    knob_c: Color,
    hover_c: Color,
    ring_c: Color,
}

fn paint_range_day(ui: &mut Ctx, k: usize, p: RdayPaint) {
    let r = ui.nodes[k].rect;
    let s = fmin(r.w, r.h);
    let circle = rect(r.x + (r.w - s) * 0.5, r.y + (r.h - s) * 0.5, s, s);
    if p.band {
        let b = rect(r.x, r.y + 1.0, r.w, r.h - 2.0);
        let l = if p.band_l { b.h * 0.5 } else { 0.0 };
        let rr = if p.band_r { b.h * 0.5 } else { 0.0 };
        ui.draw_rect(
            b,
            Corners {
                tl: l,
                tr: rr,
                br: rr,
                bl: l,
            },
            p.band_c,
        );
    }
    if p.knob {
        ui.draw_rect(rect_inset(circle, 1.0), corners(s * 0.5 - 1.0), p.knob_c);
    } else if p.hover > 0.01 {
        ui.draw_rect(
            rect_inset(circle, 1.0),
            corners(s * 0.5 - 1.0),
            alpha(p.hover_c, p.hover),
        );
    }
    if p.today && !p.knob {
        ui.draw_rect_border(
            rect_inset(circle, 1.0),
            corners(s * 0.5 - 1.0),
            rgba(0, 0, 0, 0),
            p.ring_c,
            1.0,
        );
    }
}

#[derive(Default)]
struct TpState {
    hover: f32,
}

#[derive(Default)]
struct WheelState {
    /// position in items (float index)
    pos: Spring,
    dragging: bool,
    init: bool,
    press_y: f32,
    press_pos: f32,
    vel: f32,
    last_y: f32,
    last_t: f64,
    wheel_acc: f32,
}

#[derive(Default)]
struct Dial2State {
    mode: i32,
    ang: Spring,
    len: Spring,
    _swap: Spring,
    init: bool,
    dragging: bool,
}

#[derive(Default)]
struct RulerState {
    shown: Spring,
    dragging: bool,
    init: bool,
    press_x: f32,
    start: f32,
    vel: f32,
    last_x: f32,
    last_t: f64,
    hover: f32,
}

#[derive(Default)]
struct SigState {
    pts: Vec<Vec2>,
    widths: Vec<f32>,
    ends: Vec<i32>,
    drawing: bool,
    last_t: f64,
}

#[derive(Default)]
struct DropState {
    hover: f32,
    drag: f32,
    lift: Spring,
    done_at: f64,
    done_count: i32,
    rejected: i32,
}

#[derive(Default)]
struct AvupState {
    hover: f32,
    drag: f32,
    pop: Spring,
}

fn dash_line(
    ui: &mut Ctx,
    a: Vec2,
    b: Vec2,
    th: f32,
    c: Color,
    dash: f32,
    gap: f32,
    phase: &mut f32,
) {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len = (dx * dx + dy * dy).sqrt();
    if len <= 0.0 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let mut pos = 0.0;
    while pos < len {
        let period = dash + gap;
        let inn = *phase % period;
        if inn < dash {
            let seg = fmin(dash - inn, len - pos);
            let p0 = vec2(a.x + ux * pos, a.y + uy * pos);
            let p1 = vec2(a.x + ux * (pos + seg), a.y + uy * (pos + seg));
            ui.draw_line(p0, p1, th, c);
            pos += seg;
            *phase += seg;
        } else {
            let seg = fmin(period - inn, len - pos);
            pos += seg;
            *phase += seg;
        }
    }
}

/// Dashed rounded rectangle: straight runs as dashes, corners as dashed arcs.
pub(crate) fn draw_dashed_rrect(
    ui: &mut Ctx,
    r: Rect,
    mut rad: f32,
    c: Color,
    th: f32,
    dash: f32,
    gap: f32,
) {
    rad = fmin(rad, fmin(r.w, r.h) * 0.5);
    let x0 = r.x + th * 0.5;
    let y0 = r.y + th * 0.5;
    let x1 = r.x + r.w - th * 0.5;
    let y1 = r.y + r.h - th * 0.5;
    let mut phase = 0.0f32;
    dash_line(
        ui,
        vec2(x0 + rad, y0),
        vec2(x1 - rad, y0),
        th,
        c,
        dash,
        gap,
        &mut phase,
    );
    let cs = [
        (x1 - rad, y0 + rad, -PI * 0.5),
        (x1 - rad, y1 - rad, 0.0),
        (x0 + rad, y1 - rad, PI * 0.5),
        (x0 + rad, y0 + rad, PI),
    ];
    let runs = [
        (vec2(x1, y0 + rad), vec2(x1, y1 - rad)),
        (vec2(x1 - rad, y1), vec2(x0 + rad, y1)),
        (vec2(x0, y1 - rad), vec2(x0, y0 + rad)),
        (vec2(x0 + rad, y0), vec2(x0 + rad, y0)),
    ];
    for k in 0..4 {
        // corner arc, walked in small steps so the dash pattern continues
        let arc = rad * PI * 0.5;
        let steps = 1.max((arc / 1.5) as i32);
        for s in 0..steps {
            let period = dash + gap;
            if phase % period < dash {
                let a0 = cs[k].2 + (PI * 0.5) * s as f32 / steps as f32;
                let a1 = cs[k].2 + (PI * 0.5) * (s + 1) as f32 / steps as f32;
                ui.draw_arc(vec2(cs[k].0, cs[k].1), rad, a0, a1, th, c);
            }
            phase += arc / steps as f32;
        }
        if k < 3 {
            dash_line(ui, runs[k].0, runs[k].1, th, c, dash, gap, &mut phase);
        }
    }
}

impl Ctx {
    fn accent_or_fg_p(&self) -> Color {
        if self.accent == Accent::Neutral {
            self.c(Token::Foreground)
        } else {
            self.c(Token::Accent)
        }
    }

    fn label_wrap_begin(&mut self, label: Option<&str>, width: Size) -> i32 {
        let Some(l) = label else { return -1 };
        let col = self.node_new(0);
        self.node(col).gap = 6.0;
        self.node(col).w = if width.kind != SizeKind::Fit {
            width
        } else {
            FILL
        };
        self.open(col);
        self.field_label(Some(l));
        col
    }

    /// A field shell shared by the pickers: icon, text, trailing chevron.
    fn picker_field(
        &mut self,
        id: Id,
        r: Interact,
        hover: f32,
        open: bool,
        width: Size,
        def: f32,
        in_label: bool,
    ) -> i32 {
        let h = self.control_height(ControlSize::Md);
        let i = self.node_new(id);
        let (rc, surf) = (
            fmin(self.theme.radius_control, h * 0.5),
            self.c(Token::Surface),
        );
        let border = self.control_edge(hover);
        let bc = mix(border, self.edge_on(), if open { 1.0 } else { 0.0 });
        {
            let n = self.node(i);
            n.dir = Dir::Row as u8;
            n.align = Align::Center as u8;
            n.gap = 8.0;
            n.min_h = h;
            if in_label {
                n.w = FILL;
            }
        }
        if !in_label {
            self.soft_width(i, width, def);
        }
        {
            let pt = self.tune(self.theme.pads.picker_field, Pad::NONE, None);
            let n = self.node(i);
            n.pad[1] = FIELD_PAD_ICON;
            n.pad[3] = FIELD_PAD;
            n.pad[0] = 3.0;
            n.pad[2] = 3.0;
            pt.apply(&mut n.pad);
            n.radius = corners(rc);
            n.bg = surf;
            n.border = 1.0;
            n.border_color = bc;
        }
        self.mark_interactive(i, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        i
    }

    // ---- multi-select ----

    /// A menu row with a checkbox that toggles without closing the menu.
    fn check_item(
        &mut self,
        label: &str,
        icon: Option<&str>,
        checked: bool,
        index: i32,
        nav: Option<&mut MenuNav>,
    ) -> bool {
        let mut nav = nav;
        if let Some(n) = nav.as_deref_mut() {
            n.item_count += 1;
        }
        let id = self.make_id(label);
        let r = self.interact(id, 0);
        if let Some(n) = nav.as_deref_mut() {
            if r.hovered && (self.mx != self.pmx || self.my != self.pmy || !n.keyboard) {
                n.highlight = index;
                n.keyboard = false;
            }
        }
        let hl = nav.as_deref().is_some_and(|n| n.highlight == index);
        let st = self.st::<[f32; 2]>(id);
        self.tween(&mut st[0], if hl { 1.0 } else { 0.0 }, T_HIGHLIGHT);
        self.tween(&mut st[1], if checked { 1.0 } else { 0.0 }, T_STATE);
        let i = self.node_new(id);
        {
            let (rc, bg) = (
                fmax(6.0, self.theme.radius_panel - 6.0),
                alpha(self.c(Token::Active), st[0]),
            );
            let pt = self.tune(self.theme.pads.check_item, Pad::NONE, None);
            let n = self.node(i);
            n.dir = Dir::Row as u8;
            n.align = Align::Center as u8;
            n.gap = 10.0;
            n.h = px(32.0);
            n.pad[1] = 10.0;
            n.pad[3] = 10.0;
            pt.apply(&mut n.pad);
            n.w = FILL;
            n.self_align = Align::Stretch as u8;
            n.radius = corners(rc);
            n.bg = bg;
        }
        self.mark_interactive(i, 0);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(i);
        let cb = self.leaf(0, px(16.0), px(16.0));
        let t = st[1];
        self.node(cb).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let r = ui.nodes[k].rect;
            let on = ui.c(Token::ControlOn);
            let (surf, bs, g) = (
                ui.c(Token::Surface),
                ui.c(Token::BorderStrong),
                ui.c(Token::ControlGlyph),
            );
            ui.draw_rect_border(r, corners(5.0), mix(surf, on, t), mix(bs, on, t), 1.0);
            if t > 0.02 {
                ui.draw_check(rect_inset(r, 3.5), t, 1.6, g);
            }
        }));
        self.node(cb).self_align = Align::Center as u8;
        if let Some(ic) = icon {
            let c = self.c(Token::TextSecondary);
            self.icon_node(ic, 16.0, c);
        }
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        let tn = self.text_node(
            &label.as_bytes()[..display_len(label)],
            FONT_BODY,
            fs,
            fg,
            false,
        );
        self.node(tn).line_height = 1.3;
        self.node(tn).w = FILL;
        self.close();
        r.clicked || (hl && (self.key_pressed(Key::Enter) || self.key_pressed(Key::Space)))
    }

    /// Several choices as chips in a field, picked from a checkbox menu. Returns true when changed.
    pub fn multi_select(
        &mut self,
        id_str: &str,
        items: &[&str],
        selected: &mut [bool],
        o: MultiSelectOpts,
    ) -> bool {
        let count = items.len().min(selected.len());
        let id = self.make_id(id_str);
        let pid = id ^ 0x3517;
        let st = self.st::<MsState>(id);
        let pi = self.popup_get(pid, true);
        let r = self.interact(id, IF_FOCUSABLE);
        let mut open = pi.is_some_and(|i| self.popups[i].open);
        if let Some(i) = pi {
            if r.clicked && !(open && r.keyboard_activate) {
                self.popup_set(pid, !open);
                self.popups[i].at_mouse = false;
                st.query.clear();
            }
            if !self.popups[i].open && r.focus_visible && self.key_pressed(Key::Down) {
                self.popup_set(pid, true);
            }
            open = self.popups[i].open;
        }
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        let mut changed = false;
        let col = self.label_wrap_begin(o.label, o.width);
        let field = self.picker_field(id, r, st.hover, open, o.width, 300.0, col >= 0);
        self.open(field);
        let max_chips = if o.max_chips > 0 { o.max_chips } else { 3 };
        let n_sel = selected[..count].iter().filter(|&&s| s).count() as i32;
        let mut shown = 0;
        let chips = self.node_new(0);
        {
            let mh = self.control_height(ControlSize::Md) - 8.0;
            let n = self.node(chips);
            n.dir = Dir::Row as u8;
            n.gap = 4.0;
            n.w = FILL;
            n.align = Align::Center as u8;
            n.flags |= NF_CLIP;
            n.min_h = mh;
        }
        self.open(chips);
        self.push_id(id_str);
        for k in 0..count {
            if shown >= max_chips {
                break;
            }
            if !selected[k] {
                continue;
            }
            shown += 1;
            let chip = self.node_new(0);
            {
                let act = self.c(Token::Active);
                let pt = self.tune(self.theme.pads.multi_select_chip, Pad::NONE, None);
                let cn = self.node(chip);
                cn.dir = Dir::Row as u8;
                cn.align = Align::Center as u8;
                cn.gap = 1.0;
                cn.h = px(24.0);
                cn.pad[3] = 9.0;
                cn.pad[1] = 3.0;
                pt.apply(&mut cn.pad);
                cn.radius = corners(12.0);
                cn.bg = act;
                cn.self_align = ALIGN_NOSTRETCH;
            }
            self.open(chip);
            let fs = self.fsz(self.theme.text_sm);
            let fg = self.c(Token::Foreground);
            let t = self.text_node(
                &items[k].as_bytes()[..display_len(items[k])],
                FONT_MEDIUM,
                fs,
                fg,
                false,
            );
            self.node(t).line_height = 1.2;
            self.push_id_int(k as i32);
            if self.icon_button(
                icons::X,
                ButtonOpts {
                    size: ControlSize::Sm,
                    ..Default::default()
                },
            ) {
                selected[k] = false;
                changed = true;
            }
            self.pop_id();
            let ln = self.last_node;
            self.node(ln).w = px(18.0);
            self.node(ln).h = px(18.0);
            self.close();
        }
        self.pop_id();
        if n_sel > shown {
            self.badge(
                &format!("+{}", n_sel - shown),
                BadgeOpts {
                    size: ControlSize::Sm,
                    ..Default::default()
                },
            );
        }
        if n_sel == 0 {
            let fs = self.fsz(self.theme.text_body);
            let m = self.c(Token::TextMuted);
            let t = self.text_node(
                o.placeholder.unwrap_or("Select").as_bytes(),
                FONT_BODY,
                fs,
                m,
                false,
            );
            self.node(t).line_height = 1.3;
            self.node(chips).pad[3] = 2.0;
            self.tune(self.theme.pads.multi_select_chips, Pad::NONE, None)
                .apply(&mut self.node(chips).pad);
        }
        self.close();
        let m = self.c(Token::TextMuted);
        self.icon_node(icons::CHEVRONS_UP_DOWN, 16.0, m);
        self.close();
        self.focus_ring(field, if r.focus_visible { 1.0 } else { 0.0 });
        if col >= 0 {
            self.close();
        }
        self.last_id = id;
        if self.popup_begin(pid, id, Placement::BottomStart as u8, 0.0, 6.0, 0.0, true) {
            if o.searchable {
                let io = InputOpts {
                    placeholder: Some("Search"),
                    size: ControlSize::Sm,
                    ..Default::default()
                };
                let sid = self.make_id("#q");
                if pi.is_some_and(|i| self.popups[i].opened_frame + 1 == self.frame) {
                    self.focus = sid;
                }
                let bx = self.node_new(0);
                self.node(bx).pad[0] = 2.0;
                self.node(bx).pad[2] = 4.0;
                self.tune(self.theme.pads.multi_select_list, Pad::NONE, None)
                    .apply(&mut self.node(bx).pad);
                self.open(bx);
                self.text_field(
                    sid,
                    &mut st.query,
                    96,
                    &io,
                    false,
                    false,
                    Some(icons::SEARCH),
                );
                self.close();
            }
            // header: how many are chosen, and a way to clear them
            let head = self.node_new(0);
            {
                let pt = self.tune(self.theme.pads.multi_select_search, Pad::NONE, None);
                let n = self.node(head);
                n.dir = Dir::Row as u8;
                n.align = Align::Center as u8;
                n.pad = [2.0, 2.0, 2.0, 10.0];
                pt.apply(&mut n.pad);
            }
            self.open(head);
            let hs = if n_sel != 0 {
                format!("{n_sel} selected")
            } else {
                "None selected".to_string()
            };
            let fs = self.fsz(self.theme.text_sm);
            let m = self.c(Token::TextMuted);
            let ht = self.text_node(hs.as_bytes(), FONT_MEDIUM, fs, m, false);
            self.node(ht).line_height = 1.3;
            self.node(ht).w = FILL;
            let all = n_sel == count as i32;
            if self.button(
                if all { "Clear##ms" } else { "Select all##ms" },
                ButtonOpts {
                    size: ControlSize::Sm,
                    variant: ButtonVariant::Ghost,
                    ..Default::default()
                },
            ) {
                for s in selected[..count].iter_mut() {
                    *s = !all;
                }
                changed = true;
            }
            let ln = self.last_node;
            self.node(ln).h = px(24.0);
            self.close();
            let nav = self.st::<MenuNav>(pid ^ 0x4E4156);
            let sb = Boxed {
                max_height: 280.0,
                ..Default::default()
            };
            let lid = self.make_id("#list");
            self.scroll_begin_ex(lid, &sb, false);
            let cur = self.current();
            self.node(cur).h = FIT;
            self.node(cur).min_h = 0.0;
            let mut index = 0;
            let mut visible = 0;
            for k in 0..count {
                if o.searchable && !contains_nocase(items[k], &st.query) {
                    continue;
                }
                self.push_id_int(k as i32);
                let ic = o.icons.map(|ic| ic[k]);
                if self.check_item(items[k], ic, selected[k], index, Some(&mut *nav)) {
                    selected[k] = !selected[k];
                    changed = true;
                }
                self.pop_id();
                index += 1;
                visible += 1;
            }
            if visible == 0 {
                let e = self.node_new(0);
                self.node(e).pad[0] = 10.0;
                self.node(e).pad[2] = 10.0;
                self.node(e).pad[3] = 10.0;
                self.tune(self.theme.pads.multi_select_empty, Pad::NONE, None)
                    .apply(&mut self.node(e).pad);
                self.open(e);
                let fs = self.fsz(self.theme.text_body);
                let m = self.c(Token::TextMuted);
                self.text_node(b"No results", FONT_BODY, fs, m, false);
                self.close();
            }
            self.scroll_end_ex();
            self.popup_end();
        }
        changed
    }

    // ---- dates ----

    #[allow(clippy::too_many_arguments)]
    fn range_month(
        &mut self,
        cal_id: Id,
        st: &mut RcalState,
        y: i32,
        m: i32,
        range: &mut DateRange,
        changed: &mut bool,
        prev_btn: bool,
        next_btn: bool,
        today_days: i32,
        new_hover: &mut i32,
    ) {
        let col = self.node_new(0);
        self.node(col).gap = 8.0;
        self.node(col).w = px(7.0 * 36.0);
        self.open(col);
        let head = self.node_new(0);
        {
            let n = self.node(head);
            n.dir = Dir::Row as u8;
            n.align = Align::Center as u8;
            n.h = px(30.0);
        }
        self.open(head);
        let mut bo = ButtonOpts {
            size: ControlSize::Sm,
            ..Default::default()
        };
        if prev_btn {
            bo.tooltip = Some("Previous month");
            if self.icon_button(icons::CHEVRON_LEFT, bo) {
                st.view_m -= 1;
                if st.view_m < 1 {
                    st.view_m = 12;
                    st.view_y -= 1;
                }
            }
        } else {
            self.gap(30.0);
        }
        let hs = format!("{} {}", MON[(m - 1) as usize], y);
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        let ht = self.text_node(hs.as_bytes(), FONT_MEDIUM, fs, fg, false);
        {
            let n = self.node(ht);
            n.w = FILL;
            n.text_align = TextAlign::Center as u8;
            n.line_height = 1.3;
        }
        if next_btn {
            bo.tooltip = Some("Next month");
            if self.icon_button(icons::CHEVRON_RIGHT, bo) {
                st.view_m += 1;
                if st.view_m > 12 {
                    st.view_m = 1;
                    st.view_y += 1;
                }
            }
        } else {
            self.gap(30.0);
        }
        self.close();
        let gb = Boxed {
            dir: Dir::Grid,
            columns: 7,
            gap: 0.0,
            ..Default::default()
        };
        let grid = self.node_new(0);
        self.apply_box(grid, &gb);
        self.node(grid).w = FILL;
        self.open(grid);
        const WD: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
        for w in WD {
            let fs = self.fsz(self.theme.text_sm);
            let mc = self.c(Token::TextMuted);
            let t = self.text_node(w.as_bytes(), FONT_BODY, fs, mc, false);
            self.node(t).text_align = TextAlign::Center as u8;
            self.node(t).line_height = 2.2;
        }
        let first = date_to_days(Date {
            year: y,
            month: m,
            day: 1,
        });
        let lead = dow(first);
        let dim = month_days(y, m);
        let s = if range.start.year != 0 {
            date_to_days(range.start)
        } else {
            0
        };
        let mut e = if range.end.year != 0 {
            date_to_days(range.end)
        } else {
            0
        };
        let have_s = range.start.year != 0;
        let mut have_e = range.end.year != 0;
        // while picking the end, the hovered day previews it
        if st.picking && have_s && st.hover != 0 {
            e = st.hover;
            have_e = true;
        }
        let lo = if have_e { s.min(e) } else { s };
        let hi = if have_e { s.max(e) } else { s };
        let band = if self.accent == Accent::Neutral {
            self.c(Token::Active)
        } else {
            mix(
                self.c(Token::Surface),
                self.c(Token::Accent),
                if self.mode == ThemeMode::Dark {
                    0.22
                } else {
                    0.14
                },
            )
        };
        for cell in 0..42 {
            let day = cell - lead + 1;
            if day < 1 || day > dim {
                if cell >= 35 && day > dim {
                    break;
                }
                self.leaf(0, FILL, px(36.0));
                continue;
            }
            let days = first + day - 1;
            let did = hash(&days.to_le_bytes(), cal_id);
            let r = self.interact(did, IF_FOCUSABLE);
            if r.hovered {
                *new_hover = days;
            }
            let hv = self.st::<f32>(did);
            self.tween(hv, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
            let inn = have_s && days >= lo && days <= hi && (have_e && hi > lo);
            let is_end = have_s && (days == s || (have_e && days == e));
            let wdk = dow(days);
            let p = RdayPaint {
                band: inn,
                band_l: days == lo || wdk == 0 || day == 1,
                band_r: days == hi || wdk == 6 || day == dim,
                knob: is_end,
                today: days == today_days,
                hover: *hv * 1.4,
                band_c: band,
                knob_c: self.c(Token::ControlOn),
                hover_c: self.c(Token::Hover),
                ring_c: self.c(Token::BorderStrong),
            };
            let c = self.node_new(did);
            {
                let cn = self.node(c);
                cn.h = px(36.0);
                cn.w = FILL;
                cn.dir = Dir::Row as u8;
                cn.align = Align::Center as u8;
                cn.justify = Justify::Center as u8;
                cn.radius = corners(18.0);
                cn.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                    paint_range_day(ui, k, p)
                }));
            }
            self.mark_interactive(c, IF_FOCUSABLE);
            if r.hovered {
                self.set_cursor(Cursor::Hand);
            }
            self.open(c);
            let ds = day.to_string();
            let fs = self.fsz(self.theme.text_body);
            let tc = if is_end {
                self.c(Token::ControlGlyph)
            } else {
                self.c(Token::Foreground)
            };
            let t = self.text_node(
                ds.as_bytes(),
                if is_end { FONT_MEDIUM } else { FONT_BODY },
                fs,
                tc,
                false,
            );
            self.node(t).line_height = 1.0;
            self.node(t).flags |= NF_TABULAR;
            self.close();
            self.focus_ring(c, if r.focus_visible { 1.0 } else { 0.0 });
            if r.clicked {
                let dd = date_from_days(days);
                if !st.picking || range.start.year == 0 {
                    range.start = dd;
                    range.end = Date::default();
                    st.picking = true;
                } else {
                    let sd = date_to_days(range.start);
                    if days < sd {
                        range.end = range.start;
                        range.start = dd;
                    } else {
                        range.end = dd;
                    }
                    st.picking = false;
                }
                *changed = true;
            }
        }
        self.close();
        self.close();
    }

    /// One or two months where a click picks the start and a second click the end.
    pub fn range_calendar(&mut self, id_str: &str, range: &mut DateRange, mut months: i32) -> bool {
        months = months.clamp(1, 2);
        let id = self.make_id(id_str);
        let st = self.st::<RcalState>(id);
        let today = self.today();
        if !st.init {
            let base = if range.start.year != 0 {
                range.start
            } else {
                today
            };
            st.view_y = base.year;
            st.view_m = base.month;
            st.init = true;
        }
        let mut changed = false;
        let mut new_hover = 0;
        self.push_id(id_str);
        let row = self.node_new(id);
        {
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.gap = 24.0;
            n.align = Align::Start as u8;
            n.self_align = ALIGN_NOSTRETCH;
        }
        self.open(row);
        let td = date_to_days(today);
        for k in 0..months {
            let mut m = st.view_m + k;
            let mut y = st.view_y;
            if m > 12 {
                m -= 12;
                y += 1;
            }
            // the preview uses the day hovered last frame (st.hover)
            self.range_month(
                id,
                st,
                y,
                m,
                range,
                &mut changed,
                k == 0,
                k == months - 1,
                td,
                &mut new_hover,
            );
        }
        self.close();
        self.pop_id();
        st.hover = new_hover;
        self.last_id = id;
        changed
    }

    /// The preset ranges, as menu items in the current container.
    fn range_presets(&mut self, range: &mut DateRange) -> bool {
        const NAMES: [&str; 7] = [
            "Today",
            "Yesterday",
            "Last 7 days",
            "Last 30 days",
            "This month",
            "Last month",
            "This year",
        ];
        let mut changed = false;
        let today = self.today();
        let td = date_to_days(today);
        for (k, name) in NAMES.iter().enumerate() {
            let mut pr = DateRange {
                start: today,
                end: today,
            };
            match k {
                1 => {
                    pr.start = date_from_days(td - 1);
                    pr.end = pr.start;
                }
                2 => pr.start = date_from_days(td - 6),
                3 => pr.start = date_from_days(td - 29),
                4 => {
                    pr.start = Date {
                        year: today.year,
                        month: today.month,
                        day: 1,
                    }
                }
                5 => {
                    let pm = if today.month == 1 {
                        12
                    } else {
                        today.month - 1
                    };
                    let py = if today.month == 1 {
                        today.year - 1
                    } else {
                        today.year
                    };
                    pr.start = Date {
                        year: py,
                        month: pm,
                        day: 1,
                    };
                    pr.end = Date {
                        year: py,
                        month: pm,
                        day: month_days(py, pm),
                    };
                }
                6 => {
                    pr.start = Date {
                        year: today.year,
                        month: 1,
                        day: 1,
                    }
                }
                _ => {}
            }
            let checked = range.start.year != 0
                && date_to_days(range.start) == date_to_days(pr.start)
                && range.end.year != 0
                && date_to_days(range.end) == date_to_days(pr.end);
            self.push_id_int(k as i32);
            // menu items close every popup when chosen, which is what a preset should do
            if self.menu_item_ex(
                name,
                MenuItemOpts {
                    checked,
                    ..Default::default()
                },
            ) {
                *range = pr;
                changed = true;
            }
            self.pop_id();
        }
        changed
    }

    /// A field that opens presets and a range calendar. Returns true when the range changed.
    pub fn date_range_picker(
        &mut self,
        id_str: &str,
        range: &mut DateRange,
        o: DateRangeOpts,
    ) -> bool {
        let id = self.make_id(id_str);
        let pid = id ^ 0xDA7F;
        let st = self.st::<DrpState>(id);
        let pi = self.popup_get(pid, true);
        let r = self.interact(id, IF_FOCUSABLE);
        if let Some(i) = pi {
            if r.clicked {
                let o = self.popups[i].open;
                self.popup_set(pid, !o);
                self.popups[i].at_mouse = false;
            }
        }
        let open = pi.is_some_and(|i| self.popups[i].open);
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        let col = self.label_wrap_begin(o.label, o.width);
        let field = self.picker_field(id, r, st.hover, open, o.width, 280.0, col >= 0);
        let ch = self.control_height(ControlSize::Md);
        self.node(field).h = px(ch);
        self.open(field);
        let m = self.c(Token::TextMuted);
        self.icon_node(icons::CALENDAR, 16.0, m);
        let txt = fmt_range(*range);
        let has = !txt.is_empty();
        let fs = self.fsz(self.theme.text_body);
        let c = if has {
            self.c(Token::Foreground)
        } else {
            self.c(Token::TextMuted)
        };
        let shown = if has {
            txt.as_str()
        } else {
            o.placeholder.unwrap_or("Pick a date range")
        };
        let t = self.text_node(shown.as_bytes(), FONT_BODY, fs, c, false);
        self.node(t).line_height = 1.3;
        self.node(t).w = FILL;
        self.close();
        self.focus_ring(field, if r.focus_visible { 1.0 } else { 0.0 });
        if col >= 0 {
            self.close();
        }
        self.last_id = id;
        let mut changed = false;
        if self.popup_begin(pid, id, Placement::BottomStart as u8, 0.0, 0.0, 0.0, false) {
            // The popover adapts to the screen: presets beside two months, beside
            // one month, or above one month on a phone.
            let avail = self.vw - 16.0;
            let month = 7.0 * 36.0;
            let cal_w = month + 28.0;
            let side = 157.0;
            let presets = !o.no_presets;
            let beside = presets && avail >= side + cal_w;
            let cur = self.current();
            self.node(cur).max_h = 1e9; // presets above a month are taller than a menu; the viewport still limits it
            let months = if avail >= (if beside { side } else { 0.0 }) + cal_w + month + 24.0 {
                2
            } else {
                1
            };
            let row = self.node_new(0);
            self.node(row).dir = if beside || !presets {
                Dir::Row as u8
            } else {
                Dir::Column as u8
            };
            self.node(row).align = Align::Stretch as u8;
            self.open(row);
            if presets {
                let pc = self.node_new(0);
                {
                    let pt = self.tune(self.theme.pads.date_range_presets, Pad::NONE, None);
                    let n = self.node(pc);
                    n.gap = 2.0;
                    if beside {
                        n.w = px(156.0);
                    } else {
                        n.dir = Dir::Grid as u8;
                        n.columns = 2;
                    }
                    n.pad = [8.0; 4];
                    pt.apply(&mut n.pad);
                }
                self.open(pc);
                if self.range_presets(range) {
                    changed = true;
                }
                self.close();
                let sep = if beside {
                    self.leaf(0, px(1.0), FILL)
                } else {
                    self.leaf(0, FILL, px(1.0))
                };
                self.node(sep).bg = self.c(Token::Border);
            }
            let cal = self.node_new(0);
            self.node(cal).pad = [14.0; 4];
            self.tune(self.theme.pads.date_range_calendar, Pad::NONE, None)
                .apply(&mut self.node(cal).pad);
            self.open(cal);
            let cid = self.make_id("#rcal");
            let was_picking = self.st::<RcalState>(cid).picking;
            if self.range_calendar("#rcal", range, months) {
                changed = true;
                if was_picking && range.end.year != 0 {
                    self.popup_set(pid, false); // a full range closes the picker
                }
            }
            self.close();
            self.close();
            self.popup_end();
        }
        changed
    }

    // ---- time picker ----

    #[allow(clippy::too_many_arguments)]
    fn time_column(
        &mut self,
        sid: &str,
        count: i32,
        value: i32,
        step: i32,
        offset: i32,
        twelve: bool,
        out: &mut i32,
        scroll_now: bool,
    ) -> bool {
        let mut changed = false;
        // any item can sit in the middle, level with the other columns
        let sb = Boxed {
            width: px(58.0),
            height: px(216.0),
            gap: 2.0,
            pad: 4.0,
            pad_top: (216.0 - 32.0) * 0.5,
            pad_bottom: (216.0 - 32.0) * 0.5,
            ..Default::default()
        };
        let scid = self.make_id(sid);
        self.scroll_begin_ex(scid, &sb, false);
        let mut sel_index = -1;
        let mut k = 0;
        let mut idx = 0;
        while k < count {
            let v = k + offset;
            let sel = v == value;
            if sel {
                sel_index = idx;
            }
            let iid = hash(&k.to_le_bytes(), scid);
            let r = self.interact(iid, 0);
            let hv = self.st::<f32>(iid);
            self.tween(hv, if r.hovered { 1.0 } else { 0.0 }, T_HIGHLIGHT);
            let it = self.node_new(iid);
            {
                let ri = fmax(6.0, self.theme.radius_panel - 6.0);
                let bg = if sel {
                    self.c(Token::ControlOn)
                } else {
                    alpha(self.c(Token::Hover), *hv * 1.3)
                };
                let n = self.node(it);
                n.h = px(32.0);
                n.w = FILL;
                n.dir = Dir::Row as u8;
                n.align = Align::Center as u8;
                n.justify = Justify::Center as u8;
                n.radius = corners(ri);
                n.bg = bg;
            }
            self.mark_interactive(it, 0);
            if r.hovered {
                self.set_cursor(Cursor::Hand);
            }
            self.open(it);
            let txt = if twelve {
                format!("{}", if v == 0 { 12 } else { v })
            } else {
                format!("{v:02}")
            };
            let fs = self.fsz(self.theme.text_body);
            let c = if sel {
                self.c(Token::ControlGlyph)
            } else {
                self.c(Token::Foreground)
            };
            let t = self.text_node(
                txt.as_bytes(),
                if sel { FONT_MEDIUM } else { FONT_BODY },
                fs,
                c,
                false,
            );
            self.node(t).flags |= NF_TABULAR;
            self.node(t).line_height = 1.0;
            self.close();
            if r.clicked {
                *out = v;
                changed = true;
            }
            k += step;
            idx += 1;
        }
        self.scroll_end_ex();
        if scroll_now && sel_index >= 0 {
            let ss = self.st::<ScrollState>(scid);
            ss.y = sel_index as f32 * 34.0;
            ss.ty = ss.y;
        }
        changed
    }

    /// A field that opens hour and minute columns. Returns true when changed.
    pub fn time_picker(
        &mut self,
        id_str: &str,
        hour: &mut i32,
        minute: &mut i32,
        o: TimeOpts,
    ) -> bool {
        let step = if o.minute_step > 0 { o.minute_step } else { 5 };
        let id = self.make_id(id_str);
        let pid = id ^ 0x7177;
        let st = self.st::<TpState>(id);
        let pi = self.popup_get(pid, true);
        let r = self.interact(id, IF_FOCUSABLE);
        if let Some(i) = pi {
            if r.clicked {
                let o = self.popups[i].open;
                self.popup_set(pid, !o);
                self.popups[i].at_mouse = false;
            }
        }
        let open = pi.is_some_and(|i| self.popups[i].open);
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        let h = (*hour).clamp(0, 23);
        let m = (*minute).clamp(0, 59);
        let col = self.label_wrap_begin(o.label, o.width);
        let field = self.picker_field(id, r, st.hover, open, o.width, 150.0, col >= 0);
        let ch = self.control_height(ControlSize::Md);
        self.node(field).h = px(ch);
        self.open(field);
        let mc = self.c(Token::TextMuted);
        self.icon_node(icons::CLOCK, 16.0, mc);
        let txt = if o.twelve_hour {
            format!(
                "{}:{:02} {}",
                if h % 12 == 0 { 12 } else { h % 12 },
                m,
                if h < 12 { "AM" } else { "PM" }
            )
        } else {
            format!("{h:02}:{m:02}")
        };
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        let t = self.text_node(txt.as_bytes(), FONT_BODY, fs, fg, false);
        {
            let n = self.node(t);
            n.line_height = 1.3;
            n.flags |= NF_TABULAR;
            n.w = FILL;
        }
        self.close();
        self.focus_ring(field, if r.focus_visible { 1.0 } else { 0.0 });
        if col >= 0 {
            self.close();
        }
        self.last_id = id;
        let mut changed = false;
        if self.popup_begin(pid, id, Placement::BottomStart as u8, 0.0, 6.0, 0.0, false) {
            let scroll_now = pi
                .is_some_and(|i| self.frame.wrapping_sub(self.popups[i].opened_frame) as i64 <= 2);
            let row = self.node_new(0);
            {
                let pt = self.tune(self.theme.pads.time_list, Pad::NONE, None);
                let n = self.node(row);
                n.dir = Dir::Row as u8;
                n.gap = 4.0;
                // inset from the popover's rounded corners, so nothing pokes into them
                n.pad = [6.0, 4.0, 6.0, 4.0];
                pt.apply(&mut n.pad);
                // rows fade out at the top and bottom edges
                n.paint = Some(Rc::new(|ui: &mut Ctx, k: usize| {
                    let n = &ui.nodes[k];
                    let mut r = n.rect;
                    r.x += n.pad[3];
                    r.w -= n.pad[1] + n.pad[3];
                    r.y += n.pad[0];
                    r.h -= n.pad[0] + n.pad[2]; // the content box
                    let bg = ui.c(Token::SurfaceRaised);
                    let mut clear = bg;
                    clear.a = 0;
                    let f = 34.0;
                    ui.draw_rect_gradient(rect(r.x, r.y, r.w, f), corners(0.0), bg, clear);
                    ui.draw_rect_gradient(
                        rect(r.x, r.y + r.h - f, r.w, f),
                        corners(0.0),
                        clear,
                        bg,
                    );
                }));
                n.flags |= NF_PAINT_AFTER;
            }
            self.open(row);
            let mut nh = h;
            let mut nm = m;
            if o.twelve_hour {
                let mut h12 = h % 12;
                if self.time_column("#h", 12, h12, 1, 0, true, &mut h12, scroll_now) {
                    nh = h12 + if h >= 12 { 12 } else { 0 };
                    changed = true;
                }
            } else if self.time_column("#h", 24, h, 1, 0, false, &mut nh, scroll_now) {
                changed = true;
            }
            let sep = self.leaf(0, px(1.0), FILL);
            self.node(sep).bg = self.c(Token::Border);
            if self.time_column("#m", 60, m, step, 0, false, &mut nm, scroll_now) {
                changed = true;
            }
            if o.twelve_hour {
                let sep2 = self.leaf(0, px(1.0), FILL);
                self.node(sep2).bg = self.c(Token::Border);
                let ap = self.node_new(0);
                {
                    let n = self.node(ap);
                    n.gap = 2.0;
                    n.pad[1] = 4.0;
                    n.pad[3] = 4.0;
                    n.pad[0] = (216.0 - 32.0) * 0.5 - if h >= 12 { 34.0 } else { 0.0 }; // the chosen half sits in the middle row
                    n.h = px(216.0);
                }
                self.open(ap);
                for k in 0..2i32 {
                    let sel = (h >= 12) == (k == 1);
                    let aid = hash(&k.to_le_bytes(), id ^ 0xA9);
                    let ar = self.interact(aid, 0);
                    let it = self.node_new(aid);
                    {
                        let ri = fmax(6.0, self.theme.radius_panel - 6.0);
                        let bg = if sel {
                            self.c(Token::ControlOn)
                        } else if ar.hovered {
                            self.c(Token::Hover)
                        } else {
                            rgba(0, 0, 0, 0)
                        };
                        let n = self.node(it);
                        n.h = px(32.0);
                        n.w = px(50.0);
                        n.dir = Dir::Row as u8;
                        n.align = Align::Center as u8;
                        n.justify = Justify::Center as u8;
                        n.radius = corners(ri);
                        n.bg = bg;
                    }
                    self.mark_interactive(it, 0);
                    self.open(it);
                    let fs = self.fsz(self.theme.text_sm);
                    let c = if sel {
                        self.c(Token::ControlGlyph)
                    } else {
                        self.c(Token::Foreground)
                    };
                    let tt = self.text_node(
                        if k != 0 { b"PM" } else { b"AM" },
                        FONT_MEDIUM,
                        fs,
                        c,
                        false,
                    );
                    self.node(tt).line_height = 1.0;
                    self.close();
                    if ar.clicked && !sel {
                        nh = (h + 12) % 24;
                        changed = true;
                    }
                }
                self.close();
            }
            self.close();
            *hour = nh;
            *minute = nm;
            self.popup_end();
        }
        changed
    }

    // ---- wheel picker ----

    /// An iOS-style drum. Returns true when the index changed.
    pub fn wheel_picker(
        &mut self,
        id_str: &str,
        items: &[&str],
        index: &mut i32,
        o: WheelOpts,
    ) -> bool {
        let count = items.len() as i32;
        if count <= 0 {
            return false;
        }
        let rows = if o.rows > 0 { o.rows | 1 } else { 5 };
        let row_h = 34.0f32;
        let id = self.make_id(id_str);
        let st = self.st::<WheelState>(id);
        let old = *index;
        if *index < 0 {
            *index = 0;
        }
        if *index >= count {
            *index = count - 1;
        }
        if !st.init {
            st.pos.x = *index as f32;
            st.init = true;
        }
        let r = self.interact(id, IF_FOCUSABLE | IF_DRAG);
        let lo = if o.loop_ { -1e9 } else { 0.0 };
        let hi = if o.loop_ { 1e9 } else { (count - 1) as f32 };
        if r.hovered && self.mpressed[0] {
            st.dragging = true;
            st.press_y = self.my;
            st.press_pos = st.pos.x;
            st.vel = 0.0;
            st.last_y = self.my;
            st.last_t = self.time;
        }
        let mut target = *index as f32;
        // keep the spring near the index for looping wheels
        if o.loop_ {
            let base = st.pos.x;
            target = *index as f32 + ((base - *index as f32) / count as f32).round() * count as f32;
        }
        let wrap = |k: i32| -> i32 {
            let k = k % count;
            if k < 0 {
                k + count
            } else {
                k
            }
        };
        if st.dragging {
            if self.mdown[0] {
                let mut p = st.press_pos - (self.my - st.press_y) / row_h;
                if !o.loop_ {
                    if p < 0.0 {
                        p *= 0.3;
                    }
                    if p > (count - 1) as f32 {
                        p = (count - 1) as f32 + (p - (count - 1) as f32) * 0.3;
                    }
                }
                let dt = self.time - st.last_t;
                if dt > 0.001 {
                    st.vel = lerp(st.vel, -(self.my - st.last_y) / row_h / dt as f32, 0.4);
                    st.last_t = self.time;
                    st.last_y = self.my;
                }
                st.pos.x = p;
                st.pos.v = 0.0;
                self.active = id;
                self.animating = true;
                let mut near = (p + 0.5).floor() as i32;
                if o.loop_ {
                    near = wrap(near);
                }
                *index = near.clamp(0, count - 1);
                target = st.pos.x;
            } else {
                st.dragging = false;
                let mut land = st.pos.x + clampf(st.vel, -40.0, 40.0) * 0.12;
                land = clampf(land, lo, hi).round();
                target = land;
                let mut k = land as i32;
                if o.loop_ {
                    k = wrap(k);
                }
                *index = k.clamp(0, count - 1);
                st.vel = 0.0;
            }
        }
        if r.hovered && self.scroll_dy != 0.0 && !st.dragging {
            st.wheel_acc -= self.scroll_dy;
            let mut steps = st.wheel_acc as i32;
            if steps == 0 {
                steps = if st.wheel_acc > 0.0 { 1 } else { -1 };
            }
            st.wheel_acc = 0.0;
            let mut k = *index + steps;
            if o.loop_ {
                k = wrap(k);
                target += steps as f32;
            } else {
                k = k.clamp(0, count - 1);
                target = k as f32;
            }
            *index = k;
            self.scroll_dy = 0.0;
        }
        if self.focus == id {
            let mut dk = 0;
            if self.key_pressed(Key::Down) {
                dk = 1;
            }
            if self.key_pressed(Key::Up) {
                dk = -1;
            }
            if dk != 0 {
                let mut k = *index + dk;
                if o.loop_ {
                    k = wrap(k);
                    target += dk as f32;
                } else {
                    k = k.clamp(0, count - 1);
                    target = k as f32;
                }
                *index = k;
            }
        }
        if !st.dragging {
            self.spring(&mut st.pos, target, (0.34, 0.05));
        }
        let node = self.leaf(
            id,
            if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                px(84.0)
            },
            px(rows as f32 * row_h),
        );
        let ri = fmax(6.0, self.theme.radius_panel - 6.0);
        self.node(node).radius = corners(ri);
        self.node(node).self_align = ALIGN_NOSTRETCH;
        self.mark_interactive(node, IF_FOCUSABLE | IF_DRAG);
        if r.hovered {
            self.set_cursor(if st.dragging {
                Cursor::ResizeNs
            } else {
                Cursor::Hand
            });
        }
        // ponytail: the labels are copied each frame for the paint closure; fine for wheel-sized lists
        let labels: Vec<String> = items
            .iter()
            .map(|s| s[..display_len(s)].to_string())
            .collect();
        let (pos, loop_, join_l, join_r) = (st.pos.x, o.loop_, o.join_left, o.join_right);
        let (band, fg, dim, font_size) = (
            self.c(Token::Active),
            self.c(Token::Foreground),
            self.c(Token::TextMuted),
            self.fsz(self.theme.text_body + 2.0),
        );
        self.node(node).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let r = ui.nodes[k].rect;
            let cy = r.y + r.h * 0.5;
            let bl = if join_l { 0.0 } else { 4.0 };
            let br = if join_r { 0.0 } else { 4.0 };
            let bc = Corners {
                tl: if join_l { 0.0 } else { 9.0 },
                tr: if join_r { 0.0 } else { 9.0 },
                br: if join_r { 0.0 } else { 9.0 },
                bl: if join_l { 0.0 } else { 9.0 },
            };
            ui.draw_rect(
                rect(r.x + bl, cy - row_h * 0.5, r.w - bl - br, row_h),
                bc,
                band,
            );
            ui.push_clip(r);
            let step = 0.36f32; // radians per row on the drum
            let radius = row_h / step;
            let center = (pos + 0.5).floor() as i32;
            let reach = rows / 2 + 2;
            let lh = ui.font_line_height(FONT_BODY, font_size);
            for kk in center - reach..=center + reach {
                let mut idx = kk;
                if loop_ {
                    idx %= count;
                    if idx < 0 {
                        idx += count;
                    }
                } else if kk < 0 || kk >= count {
                    continue;
                }
                let off = kk as f32 - pos;
                let ang = off * step;
                if ang.abs() > 1.45 {
                    continue;
                }
                let y = cy + ang.sin() * radius;
                let a = ang.cos();
                let near = 1.0 - clampf(off.abs(), 0.0, 1.0);
                let mut c = mix(dim, fg, near);
                // fade out before the rows reach the edges, so nothing looks cut
                let edge = clampf((rows as f32 * 0.5 - off.abs()) / 0.9, 0.0, 1.0);
                c = alpha(c, clampf(a * a * 1.1, 0.0, 1.0) * edge);
                let s = labels[idx as usize].as_bytes();
                let w = ui.text_width(FONT_BODY, font_size, s, true);
                ui.draw_text_line(
                    FONT_BODY,
                    font_size,
                    r.x + (r.w - w) * 0.5,
                    y - lh * 0.5,
                    c,
                    s,
                    true,
                );
            }
            ui.pop_clip();
        }));
        self.focus_ring(node, if r.focus_visible { 1.0 } else { 0.0 });
        self.last_id = id;
        *index != old
    }

    // ---- time dial ----

    /// A clock face: pick the hour, then the minute. Returns true when changed.
    pub fn time_dial(
        &mut self,
        id_str: &str,
        hour: &mut i32,
        minute: &mut i32,
        mut size: f32,
    ) -> bool {
        if size <= 0.0 {
            size = 248.0;
        }
        let id = self.make_id(id_str);
        let face_id = id ^ 0xFACE;
        let st = self.st::<Dial2State>(id);
        let (oh, om) = (*hour, *minute);
        *hour = (*hour).clamp(0, 23);
        *minute = (*minute).clamp(0, 59);
        self.push_id(id_str);
        let col = self.node_new(id);
        {
            let n = self.node(col);
            n.gap = 14.0;
            n.align = Align::Center as u8;
            n.self_align = ALIGN_NOSTRETCH;
        }
        self.open(col);
        // the time, with the part being set highlighted
        let head = self.node_new(0);
        {
            let n = self.node(head);
            n.dir = Dir::Row as u8;
            n.align = Align::Center as u8;
            n.gap = 4.0;
        }
        self.open(head);
        for k in 0..2i32 {
            let pid = hash(&k.to_le_bytes(), id);
            let pr = self.interact(pid, IF_FOCUSABLE);
            if pr.clicked {
                st.mode = k;
            }
            let sel = st.mode == k;
            let b = self.node_new(pid);
            {
                let bg = if sel {
                    mix(
                        self.c(Token::Surface),
                        self.accent_or_fg_p(),
                        if self.mode == ThemeMode::Dark {
                            0.2
                        } else {
                            0.12
                        },
                    )
                } else if pr.hovered {
                    self.c(Token::Hover)
                } else {
                    rgba(0, 0, 0, 0)
                };
                let pt = self.tune(self.theme.pads.time_dial_field, Pad::NONE, None);
                let bn = self.node(b);
                bn.pad = [2.0, 10.0, 2.0, 10.0];
                pt.apply(&mut bn.pad);
                bn.radius = corners(10.0);
                bn.bg = bg;
            }
            self.mark_interactive(b, IF_FOCUSABLE);
            if pr.hovered {
                self.set_cursor(Cursor::Hand);
            }
            self.open(b);
            let s = format!("{:02}", if k != 0 { *minute } else { *hour });
            let fs = self.fsz(34.0);
            let c = if sel {
                if self.accent == Accent::Neutral {
                    self.c(Token::Foreground)
                } else {
                    self.c(Token::AccentStrong)
                }
            } else {
                self.c(Token::TextSecondary)
            };
            let t = self.text_node(s.as_bytes(), FONT_DISPLAY, fs, c, false);
            self.node(t).flags |= NF_TABULAR;
            self.node(t).line_height = 1.15;
            self.close();
            self.focus_ring(b, if pr.focus_visible { 1.0 } else { 0.0 });
            if k == 0 {
                let mc = self.c(Token::TextMuted);
                let c = self.text_node(b":", FONT_DISPLAY, fs, mc, false);
                self.node(c).line_height = 1.15;
            }
        }
        self.close();
        let r = self.interact(face_id, IF_DRAG);
        let fr = self.prev_rect(face_id);
        if r.active && self.mdown[0] && fr.w > 0.0 {
            let dx = self.mx - (fr.x + fr.w * 0.5);
            let dy = self.my - (fr.y + fr.h * 0.5);
            let mut a = dx.atan2(-dy);
            if a < 0.0 {
                a += 2.0 * PI;
            }
            let dist = (dx * dx + dy * dy).sqrt();
            let rr = fr.w * 0.5;
            if st.mode == 0 {
                let k = (a / (PI / 6.0) + 0.5).floor() as i32 % 12;
                let inner = dist < rr - 39.0;
                *hour = if inner {
                    if k == 0 {
                        0
                    } else {
                        k + 12
                    }
                } else if k == 0 {
                    12
                } else {
                    k
                };
            } else {
                *minute = (a / (PI / 30.0) + 0.5).floor() as i32 % 60;
            }
            st.dragging = true;
        } else if st.dragging && !self.mdown[0] {
            st.dragging = false;
            if st.mode == 0 {
                st.mode = 1; // hours set: on to the minutes
            }
        }
        let (mut target_ang, target_len) = if st.mode == 0 {
            let k = *hour % 12;
            (
                k as f32 * PI / 6.0,
                if *hour == 0 || *hour > 12 { 0.0 } else { 1.0 },
            )
        } else {
            (*minute as f32 * PI / 30.0, 1.0)
        };
        if !st.init {
            st.ang.x = target_ang;
            st.len.x = target_len;
            st.init = true;
        }
        // take the short way round
        while target_ang - st.ang.x > PI {
            target_ang -= 2.0 * PI;
        }
        while target_ang - st.ang.x < -PI {
            target_ang += 2.0 * PI;
        }
        self.spring(&mut st.ang, target_ang, (0.3, 0.12));
        self.spring(&mut st.len, target_len, (0.3, 0.0));
        let face = self.leaf(face_id, px(size), px(size));
        self.mark_interactive(face, IF_DRAG);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        let (mode, ph, pm, pang, plen) = (st.mode, *hour, *minute, st.ang.x, st.len.x);
        let neutral = self.accent == Accent::Neutral;
        let (facec, fg, dimc) = (
            self.c(Token::SurfaceMuted),
            self.c(Token::Foreground),
            self.c(Token::TextSecondary),
        );
        let hand = if neutral {
            self.c(Token::ControlOn)
        } else {
            self.c(Token::Accent)
        };
        let glyph = if neutral {
            self.c(Token::ControlGlyph)
        } else {
            self.c(Token::AccentForeground)
        };
        self.node(face).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let r = ui.nodes[k].rect;
            let rr = fmin(r.w, r.h) * 0.5;
            let c = vec2(r.x + r.w * 0.5, r.y + r.h * 0.5);
            ui.draw_circle(c, rr, facec);
            let outer = rr - 22.0;
            let inner = rr - 56.0;
            let fs_o = rr * 0.13;
            let fs_i = rr * 0.10;
            // hand under the labels
            let hl = lerp(inner, outer, plen);
            let tip = vec2(c.x + pang.sin() * hl, c.y - pang.cos() * hl);
            ui.draw_line(c, tip, 2.0, hand);
            ui.draw_circle(c, 3.5, hand);
            ui.draw_circle(tip, 17.0, hand);
            for kk in 0..12 {
                let a = kk as f32 * PI / 6.0;
                if mode == 0 {
                    let ho = if kk == 0 { 12 } else { kk };
                    let hi = if kk == 0 { 0 } else { kk + 12 };
                    let so = ho.to_string();
                    let si = format!("{hi:02}");
                    let po = vec2(c.x + a.sin() * outer, c.y - a.cos() * outer);
                    let pi = vec2(c.x + a.sin() * inner, c.y - a.cos() * inner);
                    let so_sel = if ph == ho % 24 && ho != 12 {
                        true
                    } else {
                        ho == 12 && ph == 12
                    };
                    let si_sel = ph == hi % 24;
                    let wo = ui.text_width(FONT_MEDIUM, fs_o, so.as_bytes(), true);
                    let lo = ui.font_line_height(FONT_MEDIUM, fs_o);
                    let wi = ui.text_width(FONT_BODY, fs_i, si.as_bytes(), true);
                    let li = ui.font_line_height(FONT_BODY, fs_i);
                    ui.draw_text_line(
                        FONT_MEDIUM,
                        fs_o,
                        po.x - wo * 0.5,
                        po.y - lo * 0.5,
                        if so_sel { glyph } else { fg },
                        so.as_bytes(),
                        true,
                    );
                    ui.draw_text_line(
                        FONT_BODY,
                        fs_i,
                        pi.x - wi * 0.5,
                        pi.y - li * 0.5,
                        if si_sel { glyph } else { dimc },
                        si.as_bytes(),
                        true,
                    );
                } else {
                    let mv = kk * 5;
                    let sm = format!("{mv:02}");
                    let p = vec2(c.x + a.sin() * outer, c.y - a.cos() * outer);
                    let wm = ui.text_width(FONT_MEDIUM, fs_o, sm.as_bytes(), true);
                    let lm = ui.font_line_height(FONT_MEDIUM, fs_o);
                    ui.draw_text_line(
                        FONT_MEDIUM,
                        fs_o,
                        p.x - wm * 0.5,
                        p.y - lm * 0.5,
                        if pm == mv { glyph } else { fg },
                        sm.as_bytes(),
                        true,
                    );
                }
            }
            if mode == 1 && pm % 5 != 0 {
                ui.draw_circle(tip, 3.0, glyph); // a minute between labels
            }
        }));
        self.close();
        self.pop_id();
        self.last_id = id;
        *hour != oh || *minute != om
    }

    // ---- ruler slider ----

    /// A tape measure you drag; the value sits under a fixed marker. Returns true when changed.
    pub fn ruler_slider(
        &mut self,
        label: &str,
        value: &mut f32,
        min: f32,
        mut max: f32,
        o: RulerOpts,
    ) -> bool {
        if max <= min {
            max = min + 1.0;
        }
        let step = if o.step > 0.0 { o.step } else { 1.0 };
        let spacing = if o.spacing > 0.0 { o.spacing } else { 9.0 };
        let major = if o.major_every > 0 { o.major_every } else { 10 };
        let fmt = o.format.unwrap_or(fmt_default);
        let id = self.make_id(label);
        let rid = id ^ 0x2017;
        let st = self.st::<RulerState>(id);
        let old = *value;
        if !st.init {
            st.shown.x = *value;
            st.init = true;
        }
        let r = self.interact(rid, IF_FOCUSABLE | IF_DRAG);
        let mut target = *value;
        if r.hovered && self.mpressed[0] {
            st.dragging = true;
            st.press_x = self.mx;
            st.start = st.shown.x;
            st.vel = 0.0;
            st.last_x = self.mx;
            st.last_t = self.time;
        }
        if st.dragging {
            if self.mdown[0] {
                let mut v = st.start - (self.mx - st.press_x) / spacing * step;
                v = clampf(v, min - step * 3.0, max + step * 3.0);
                let dt = self.time - st.last_t;
                if dt > 0.001 {
                    st.vel = lerp(
                        st.vel,
                        -(self.mx - st.last_x) / spacing * step / dt as f32,
                        0.4,
                    );
                    st.last_t = self.time;
                    st.last_x = self.mx;
                }
                st.shown.x = v;
                st.shown.v = 0.0;
                *value = clampf(((v - min) / step).round() * step + min, min, max);
                self.active = rid;
                self.animating = true;
                target = v;
            } else {
                st.dragging = false;
                let land = st.shown.x + clampf(st.vel, -60.0 * step, 60.0 * step) * 0.18;
                *value = clampf(((land - min) / step).round() * step + min, min, max);
                target = *value;
            }
        }
        if r.hovered && (self.scroll_dx != 0.0 || self.scroll_dy != 0.0) && !st.dragging {
            let dv = (if self.scroll_dx != 0.0 {
                -self.scroll_dx
            } else {
                -self.scroll_dy
            }) * step;
            *value = clampf(
                *value
                    + if dv > 0.0 {
                        fmax(dv, step)
                    } else {
                        fmin(dv, -step)
                    },
                min,
                max,
            );
            *value = ((*value - min) / step).round() * step + min;
            target = *value;
            self.scroll_dx = 0.0;
            self.scroll_dy = 0.0;
        }
        if self.focus == rid {
            let k = if self.mods & MOD_SHIFT != 0 {
                major as f32
            } else {
                1.0
            };
            if self.key_pressed(Key::Right) || self.key_pressed(Key::Up) {
                *value = clampf(*value + step * k, min, max);
            }
            if self.key_pressed(Key::Left) || self.key_pressed(Key::Down) {
                *value = clampf(*value - step * k, min, max);
            }
            if !st.dragging {
                target = *value;
            }
        }
        if !st.dragging {
            self.spring(&mut st.shown, target, (0.4, 0.0));
        }
        self.tween(
            &mut st.hover,
            if r.hovered || st.dragging { 1.0 } else { 0.0 },
            T_HOVER,
        );
        let col = self.node_new(id);
        {
            let n = self.node(col);
            n.gap = 6.0;
            n.w = if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            };
            n.align = Align::Center as u8;
        }
        self.open(col);
        if display_len(label) > 0 {
            let fs = self.fsz(self.theme.text_sm);
            let c = self.c(Token::TextSecondary);
            let lt = self.text_node(
                &label.as_bytes()[..display_len(label)],
                FONT_MEDIUM,
                fs,
                c,
                false,
            );
            self.node(lt).line_height = 1.3;
        }
        let vr = self.node_new(0);
        {
            let n = self.node(vr);
            n.dir = Dir::Row as u8;
            n.gap = 4.0;
            n.align = Align::End as u8;
        }
        self.open(vr);
        let vs = fmt(*value);
        let fs = self.fsz(30.0);
        let fg = self.c(Token::Foreground);
        let vt = self.text_node(vs.as_bytes(), FONT_DISPLAY, fs, fg, false);
        self.node(vt).flags |= NF_TABULAR;
        self.node(vt).line_height = 1.1;
        if let Some(u) = o.unit {
            let fs = self.fsz(self.theme.text_body);
            let m = self.c(Token::TextMuted);
            let ut = self.text_node(u.as_bytes(), FONT_BODY, fs, m, false);
            self.node(ut).line_height = 1.5;
        }
        self.close();
        let tape = self.leaf(rid, FILL, px(52.0));
        self.node(tape).self_align = Align::Stretch as u8;
        self.mark_interactive(tape, IF_FOCUSABLE | IF_DRAG);
        if r.hovered || st.dragging {
            self.set_cursor(Cursor::ResizeEw);
        }
        let pv = st.shown.x;
        let (tick, major_c, labelc, marker) = (
            self.control_edge(st.hover),
            self.c(Token::TextSecondary),
            self.c(Token::TextMuted),
            self.accent_or_fg_p(),
        );
        let fsx = self.fsz(self.theme.text_xs);
        self.node(tape).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let r = ui.nodes[k].rect;
            let cx = r.x + r.w * 0.5;
            ui.push_clip(r);
            let units = (r.w * 0.5) / spacing + 2.0;
            let first = ((pv - min) / step - units).floor();
            let mut kk = first;
            while kk <= first + units * 2.0 + 2.0 {
                let v = min + kk * step;
                if !(v < min - step * 0.01 || v > max + step * 0.01) {
                    let x = cx + ((v - pv) / step) * spacing;
                    let mut fade = 1.0 - clampf((x - cx).abs() / (r.w * 0.5), 0.0, 1.0);
                    fade = fade * fade * (3.0 - 2.0 * fade);
                    let ki = kk.round() as i32;
                    let is_major = major > 0 && ki % major == 0;
                    let half = if major / 2 != 0 { major / 2 } else { 1 };
                    let h = if is_major {
                        18.0
                    } else if major > 1 && ki % half == 0 {
                        12.0
                    } else {
                        8.0
                    };
                    let c = alpha(if is_major { major_c } else { tick }, fade);
                    ui.draw_rect(rect(x - 0.5, r.y + 8.0, 1.0, h), corners(0.5), c);
                    if is_major {
                        let s = fmt(v);
                        let w = ui.text_width(FONT_BODY, fsx, s.as_bytes(), true);
                        ui.draw_text_line(
                            FONT_BODY,
                            fsx,
                            x - w * 0.5,
                            r.y + 32.0,
                            alpha(labelc, fade),
                            s.as_bytes(),
                            true,
                        );
                    }
                }
                kk += 1.0;
            }
            ui.pop_clip();
            // the marker stays put
            ui.draw_rect(rect(cx - 1.0, r.y + 2.0, 2.0, 28.0), corners(1.0), marker);
            let tri = [
                vec2(cx - 5.0, r.y),
                vec2(cx + 5.0, r.y),
                vec2(cx, r.y + 6.0),
            ];
            ui.draw_polygon(&tri, marker);
        }));
        self.focus_ring(tape, if r.focus_visible { 1.0 } else { 0.0 });
        self.close();
        self.last_id = rid;
        *value != old
    }

    // ---- histogram range slider ----

    /// A range slider under a histogram of the values. Returns true when changed.
    #[allow(clippy::too_many_arguments)]
    pub fn histogram_slider(
        &mut self,
        label: &str,
        bins: &[f32],
        lo: &mut f32,
        hi: &mut f32,
        min: f32,
        mut max: f32,
        o: HistogramOpts,
    ) -> bool {
        if max <= min {
            max = min + 1.0;
        }
        let fmt = o.format.unwrap_or(fmt_default);
        let id = self.make_id(label) ^ 0x4157;
        let col = self.node_new(id);
        self.node(col).gap = 8.0;
        self.node(col).w = FILL;
        self.open(col);
        let head = self.node_new(0);
        self.node(head).dir = Dir::Row as u8;
        self.open(head);
        if display_len(label) > 0 {
            let fs = self.fsz(self.theme.text_body);
            let fg = self.c(Token::Foreground);
            let lt = self.text_node(
                &label.as_bytes()[..display_len(label)],
                FONT_MEDIUM,
                fs,
                fg,
                false,
            );
            self.node(lt).line_height = 1.35;
        }
        self.spacer();
        let vs = format!("{} \u{2013} {}", fmt(*lo), fmt(*hi));
        let fs = self.fsz(self.theme.text_body);
        let sc = self.c(Token::TextSecondary);
        let vt = self.text_node(vs.as_bytes(), FONT_BODY, fs, sc, false);
        self.node(vt).flags |= NF_TABULAR;
        self.node(vt).line_height = 1.35;
        self.close();
        let mut tmax = 0.0f32;
        for &b in bins {
            tmax = fmax(tmax, b);
        }
        let anim = self.st::<[f32; 2]>(id ^ 0x1);
        let tl = (*lo - min) / (max - min);
        let th = (*hi - min) / (max - min);
        if anim[0] == 0.0 && anim[1] == 0.0 {
            anim[0] = tl;
            anim[1] = th;
        }
        self.tween(&mut anim[0], tl, 0.1);
        self.tween(&mut anim[1], th, 0.1);
        let bars = self.leaf(0, FILL, px(if o.height > 0.0 { o.height } else { 56.0 }));
        self.node(bars).self_align = Align::Stretch as u8;
        let bins: Rc<[f32]> = Rc::from(bins);
        let (lo_t, hi_t) = (anim[0], anim[1]);
        let (on, off) = (self.accent_or_fg_p(), self.c(Token::ControlTrack));
        self.node(bars).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let n = bins.len();
            if n == 0 || tmax <= 0.0 {
                return;
            }
            let r = ui.nodes[k].rect;
            let x0 = r.x + 9.0; // line up with the slider's thumbs
            let x1 = r.x + r.w - 9.0;
            let bw = (x1 - x0) / n as f32;
            for kk in 0..n {
                let mut h = (bins[kk] / tmax) * (r.h - 2.0);
                if h < 1.5 {
                    h = 1.5;
                }
                let bx = x0 + kk as f32 * bw + 1.0;
                let mid = (kk as f32 + 0.5) / n as f32;
                let inn = mid >= lo_t && mid <= hi_t;
                ui.draw_rect(
                    rect(bx, r.y + r.h - h, fmax(1.0, bw - 2.0), h),
                    Corners {
                        tl: 2.0,
                        tr: 2.0,
                        br: 0.0,
                        bl: 0.0,
                    },
                    if inn { on } else { off },
                );
            }
        }));
        self.slider_no_header = true;
        let changed = self.range_slider(Some(label), lo, hi, min, max);
        let last = self.nodes.len() - 1;
        self.nodes[last].ty = -6.0; // tuck the track under the bars
        self.close();
        changed
    }

    // ---- signature pad ----

    fn sig_push(st: &mut SigState, p: Vec2, w: f32) {
        if st.pts.len() >= 65536 {
            return;
        }
        st.pts.push(p);
        st.widths.push(w);
    }

    /// Draw with the mouse or a pen. Returns true while the drawing changes.
    pub fn signature_pad(&mut self, id_str: &str, o: SignatureOpts) -> bool {
        let id = self.make_id(id_str);
        let cid = id ^ 0x5161;
        let st = self.st::<SigState>(id);
        let mut changed = false;
        let r = self.interact(cid, IF_DRAG);
        let pr = self.prev_rect(cid);
        if r.hovered && self.mpressed[0] && pr.w > 0.0 {
            st.drawing = true;
            if !st.pts.is_empty() {
                st.ends.push(st.pts.len() as i32);
            }
            Self::sig_push(st, vec2(self.mx - pr.x, self.my - pr.y), 2.6);
            st.last_t = self.time;
            changed = true;
        } else if st.drawing && self.mdown[0] {
            let p = vec2(self.mx - pr.x, self.my - pr.y);
            let q = *st.pts.last().unwrap();
            let dx = p.x - q.x;
            let dy = p.y - q.y;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > 1.5 {
                let dt = self.time - st.last_t;
                let speed = if dt > 0.0005 { dist / dt as f32 } else { 300.0 };
                let target = clampf(3.4 - speed * 0.0022, 1.1, 3.4); // fast strokes are thinner, like ink
                let w = lerp(*st.widths.last().unwrap(), target, 0.35);
                Self::sig_push(st, p, w);
                st.last_t = self.time;
                changed = true;
            }
            self.active = cid;
        } else if !self.mdown[0] {
            st.drawing = false;
        }
        let empty = st.pts.is_empty();
        let bx = self.node_new(id);
        {
            let (rc, surf) = (self.theme.radius_control - 2.0, self.c(Token::Surface));
            let bc = if r.hovered || st.drawing {
                self.c(Token::BorderStrong)
            } else {
                self.c(Token::Border)
            };
            let bn = self.node(bx);
            bn.dir = Dir::Stack as u8;
            bn.w = if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            };
            bn.h = px(if o.height > 0.0 { o.height } else { 180.0 });
            bn.radius = corners(rc);
            bn.bg = surf;
            bn.border = 1.0;
            bn.border_color = bc;
            bn.flags |= NF_CLIP;
        }
        self.open(bx);
        let canvas = self.leaf(cid, FILL, FILL);
        self.mark_interactive(canvas, IF_DRAG);
        if r.hovered {
            self.set_cursor(Cursor::Arrow);
        }
        // ponytail: the strokes are copied into each frame's paint; fine for a signature's few thousand points
        let pts: Rc<[Vec2]> = Rc::from(&st.pts[..]);
        let widths: Rc<[f32]> = Rc::from(&st.widths[..]);
        let ends: Rc<[i32]> = Rc::from(&st.ends[..]);
        let ink = if o.ink.is_set() {
            self.color_of(o.ink)
        } else {
            self.c(Token::Foreground)
        };
        let (line, hint) = (self.c(Token::BorderStrong), self.c(Token::TextMuted));
        let placeholder: Rc<str> = Rc::from(o.placeholder.unwrap_or("Sign here"));
        let fsb = self.fsz(self.theme.text_body);
        self.node(canvas).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let r = ui.nodes[k].rect;
            let base_y = r.y + r.h * 0.72;
            ui.draw_rect(
                rect(r.x + 24.0, base_y, r.w - 48.0, 1.0),
                corners(0.0),
                line,
            );
            ui.draw_icon(
                icons::X,
                rect(r.x + 24.0, base_y - 22.0, 16.0, 16.0),
                13.0,
                hint,
            );
            if empty {
                let w = ui.text_width(FONT_BODY, fsb, placeholder.as_bytes(), false);
                ui.draw_text_line(
                    FONT_BODY,
                    fsb,
                    r.x + (r.w - w) * 0.5,
                    base_y - 36.0,
                    hint,
                    placeholder.as_bytes(),
                    false,
                );
            }
            ui.push_clip(r);
            let mut start = 0usize;
            for s in 0..=ends.len() {
                let end = if s < ends.len() {
                    ends[s] as usize
                } else {
                    pts.len()
                };
                if end <= start {
                    start = end;
                    continue;
                }
                if end - start == 1 {
                    ui.draw_circle(
                        vec2(r.x + pts[start].x, r.y + pts[start].y),
                        widths[start] * 0.5,
                        ink,
                    );
                }
                for kk in start + 1..end {
                    let a = vec2(r.x + pts[kk - 1].x, r.y + pts[kk - 1].y);
                    let b = vec2(r.x + pts[kk].x, r.y + pts[kk].y);
                    let w = (widths[kk - 1] + widths[kk]) * 0.5;
                    ui.draw_line(a, b, w, ink);
                    ui.draw_circle(b, w * 0.5, ink);
                }
                start = end;
            }
            ui.pop_clip();
        }));
        if !empty {
            let bar = self.node_new(0);
            {
                let pt = self.tune(self.theme.pads.signature_actions, Pad::NONE, None);
                let n = self.node(bar);
                n.dir = Dir::Row as u8;
                n.justify = Justify::End as u8;
                n.w = FILL;
                n.pad[0] = 8.0;
                n.pad[1] = 8.0;
                pt.apply(&mut n.pad);
            }
            self.open(bar);
            self.push_id(id_str);
            if self.button(
                "Clear",
                ButtonOpts {
                    size: ControlSize::Sm,
                    variant: ButtonVariant::Ghost,
                    icon: Some(icons::ROTATE_CCW),
                    ..Default::default()
                },
            ) {
                st.pts.clear();
                st.widths.clear();
                st.ends.clear();
                changed = true;
            }
            self.pop_id();
            self.close();
        }
        self.close();
        self.last_id = id;
        changed
    }

    /// The signature's points (relative to the pad) and the end index of each stroke.
    pub fn signature_points(&mut self, id: &str) -> (Vec<Vec2>, Vec<i32>) {
        let sid = self.make_id(id);
        let st = self.st::<SigState>(sid);
        let mut ends = st.ends.clone();
        if !st.pts.is_empty() {
            ends.push(st.pts.len() as i32);
        }
        (st.pts.clone(), ends)
    }

    pub fn signature_clear(&mut self, id: &str) {
        let sid = self.make_id(id);
        let st = self.st::<SigState>(sid);
        st.pts.clear();
        st.widths.clear();
        st.ends.clear();
    }

    // ---- dropzone and avatar upload ----

    /// Claims this frame's drop if it landed inside r. Returns (accepted, rejected).
    fn claim_drop(&mut self, r: Rect, accept: Option<&str>) -> (i32, i32) {
        if self.drop_files.is_empty() || self.drop_claimed || r.w <= 0.0 {
            return (0, 0);
        }
        if !rect_contains(r, self.drop_x, self.drop_y) {
            return (0, 0);
        }
        self.drop_claimed = true;
        let before = self.drop_files.len() as i32;
        // keep only the accepted files visible to dropped_file
        self.drop_files.retain(|f| path_has_extension(f, accept));
        let ok = self.drop_files.len() as i32;
        (ok, before - ok)
    }

    /// A dashed area that takes dropped files. Returns the number of files dropped
    /// on it this frame (read them with `dropped_file`), -1 when clicked, else 0.
    pub fn dropzone(&mut self, id_str: &str, o: DropzoneOpts) -> i32 {
        let id = self.make_id(id_str);
        let st = self.st::<DropState>(id);
        let r = self.interact(id, IF_FOCUSABLE);
        let pr = self.prev_rect(id);
        let (got, rejected) = self.claim_drop(pr, o.accept);
        if got != 0 || rejected != 0 {
            st.done_at = self.time;
            st.done_count = got;
            st.rejected = rejected;
        }
        let over = self.drag_hover && rect_contains(pr, self.drag_x, self.drag_y);
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        self.tween(&mut st.drag, if over { 1.0 } else { 0.0 }, T_STATE);
        self.spring(&mut st.lift, if over { 1.0 } else { 0.0 }, SPRING_SNAPPY);
        let recent = st.done_at > 0.0 && self.time - st.done_at < 2.2;
        if recent {
            self.wakeup_after((2.2 - (self.time - st.done_at)) as f32 + 0.01);
        }
        let accent = self.accent_or_fg_p();
        let bx = self.node_new(id);
        {
            let rc = self.theme.radius_control;
            let bg = mix(
                alpha(self.c(Token::Hover), st.hover * 0.7),
                mix(
                    self.c(Token::Surface),
                    accent,
                    if self.mode == ThemeMode::Dark {
                        0.12
                    } else {
                        0.06
                    },
                ),
                st.drag,
            );
            let border = self.control_edge(st.hover);
            let dc = mix(border, accent, st.drag);
            let dt = st.drag;
            let pt = self.tune(self.theme.pads.dropzone, o.padding, o.density);
            let bn = self.node(bx);
            bn.dir = if o.compact {
                Dir::Row as u8
            } else {
                Dir::Column as u8
            };
            bn.align = Align::Center as u8;
            bn.justify = Justify::Center as u8;
            bn.gap = if o.compact { 12.0 } else { 10.0 };
            bn.w = if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            };
            bn.h = px(if o.compact {
                64.0
            } else if o.height > 0.0 {
                o.height
            } else {
                168.0
            });
            bn.pad = [16.0; 4];
            pt.apply(&mut bn.pad);
            bn.radius = corners(rc);
            bn.bg = bg;
            bn.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let (r, rad) = (ui.nodes[k].rect, ui.nodes[k].radius.tl);
                draw_dashed_rrect(ui, r, rad, dc, 1.25 + 0.5 * dt, 6.0, 5.0);
            }));
        }
        self.mark_interactive(bx, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(bx);
        let isz = if o.compact { 36.0 } else { 44.0 };
        let ib = self.node_new(0);
        {
            let bg = mix(self.c(Token::SurfaceMuted), alpha(accent, 0.16), st.drag);
            let border = self.c(Token::Border);
            let n = self.node(ib);
            n.w = px(isz);
            n.h = px(isz);
            n.radius = corners(isz * 0.5);
            n.bg = bg;
            n.border = 1.0;
            n.border_color = border;
            n.dir = Dir::Stack as u8;
            n.align = Align::Center as u8;
            n.justify = Justify::Center as u8;
            n.ty = -4.0 * st.lift.x;
            n.self_align = ALIGN_NOSTRETCH;
        }
        self.open(ib);
        let failed = st.rejected != 0 && st.done_count == 0;
        let icon = if recent {
            if failed {
                icons::CIRCLE_ALERT
            } else {
                icons::CHECK
            }
        } else {
            o.icon.unwrap_or(icons::UPLOAD)
        };
        let icol = if recent {
            if failed {
                self.c(Token::Danger)
            } else {
                self.c(Token::Success)
            }
        } else {
            mix(self.c(Token::TextSecondary), accent, st.drag)
        };
        self.icon_swap(id ^ 0x1C0, icon, if o.compact { 16.0 } else { 19.0 }, icol);
        self.close();
        let tc = self.node_new(0);
        self.node(tc).gap = 2.0;
        self.node(tc).align = if o.compact {
            Align::Start as u8
        } else {
            Align::Center as u8
        };
        if o.compact {
            self.node(tc).w = FILL;
        }
        self.open(tc);
        let mut title = o.title.unwrap_or("Drop files here").to_string();
        if over {
            title = "Release to add".into();
        }
        if recent {
            title = if st.done_count != 0 {
                format!(
                    "{} file{} added",
                    st.done_count,
                    if st.done_count == 1 { "" } else { "s" }
                )
            } else {
                "That file type is not supported".into()
            };
        }
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        let tt = self.text_node(title.as_bytes(), FONT_MEDIUM, fs, fg, false);
        self.node(tt).line_height = 1.35;
        let fs = self.fsz(self.theme.text_sm);
        let m = self.c(Token::TextMuted);
        let dt = self.text_node(
            o.description.unwrap_or("or click to browse").as_bytes(),
            FONT_BODY,
            fs,
            m,
            false,
        );
        self.node(dt).line_height = 1.35;
        self.close();
        self.close();
        self.focus_ring(bx, if r.focus_visible { 1.0 } else { 0.0 });
        self.last_id = id;
        if got != 0 {
            return got;
        }
        if r.clicked {
            return -1;
        }
        0
    }

    /// A round avatar that takes a dropped image, with an edit badge. Returns 1 when
    /// a new image was set, -1 when clicked (open a file dialog), else 0.
    pub fn avatar_upload(
        &mut self,
        id_str: &str,
        name: &str,
        image: &mut Texture,
        mut size: f32,
    ) -> i32 {
        if size <= 0.0 {
            size = 88.0;
        }
        let id = self.make_id(id_str);
        let st = self.st::<AvupState>(id);
        let r = self.interact(id, IF_FOCUSABLE);
        let pr = self.prev_rect(id);
        let mut result = 0;
        let (got, _rejected) = self.claim_drop(pr, Some("png;jpg;jpeg;bmp;gif;tga"));
        if got > 0 {
            let path = self.dropped_file(0).map(|s| s.to_string());
            if let Some(path) = path {
                let (t, _w, _h) = self.image_load(&path);
                if t != 0 {
                    if *image != 0 {
                        self.image_destroy(*image);
                    }
                    *image = t;
                    result = 1;
                    st.pop.x = 0.9;
                }
            }
        }
        if r.clicked {
            result = -1;
        }
        let over = self.drag_hover && rect_contains(pr, self.drag_x, self.drag_y);
        self.tween(
            &mut st.hover,
            if r.hovered || over { 1.0 } else { 0.0 },
            T_HOVER,
        );
        self.tween(&mut st.drag, if over { 1.0 } else { 0.0 }, T_STATE);
        if st.pop.x == 0.0 {
            st.pop.x = 1.0;
        }
        self.spring(&mut st.pop, 1.0, (0.4, 0.3));
        let wrap = self.node_new(id);
        let (ph, ring, ring_t) = (st.hover, self.accent_or_fg_p(), st.drag);
        {
            let wn = self.node(wrap);
            wn.dir = Dir::Stack as u8;
            wn.w = px(size);
            wn.h = px(size);
            wn.self_align = ALIGN_NOSTRETCH;
            wn.radius = corners(size * 0.5);
            wn.scale = st.pop.x;
            wn.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let r = ui.nodes[k].rect;
                let rad = r.w * 0.5;
                if ph > 0.01 {
                    ui.draw_rect(r, corners(rad), alpha(rgba(0, 0, 0, 255), 0.45 * ph));
                    ui.draw_icon(
                        icons::CAMERA,
                        r,
                        r.w * 0.26,
                        alpha(rgba(255, 255, 255, 255), ph),
                    );
                }
                if ring_t > 0.01 {
                    ui.draw_rect_border(
                        rect_inset(r, -4.0),
                        corners(rad + 4.0),
                        rgba(0, 0, 0, 0),
                        alpha(ring, ring_t),
                        2.0,
                    );
                }
            }));
            wn.flags |= NF_PAINT_AFTER;
        }
        self.mark_interactive(wrap, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(wrap);
        // absolute children paint in order, so the avatar sits in one too and the badge lands on top
        let face = self.absolute(0, 0.0, 0.0, size, size);
        self.open(face);
        self.avatar(
            name,
            AvatarOpts {
                size,
                image: *image,
                ..Default::default()
            },
        );
        self.close();
        // edit badge
        let bs = fmax(24.0, size * 0.3);
        let badge = self.absolute(0, size - bs + 2.0, size - bs + 2.0, bs, bs);
        {
            let (sr, border) = (self.c(Token::SurfaceRaised), self.c(Token::Border));
            let bd = self.node(badge);
            bd.radius = corners(bs * 0.5);
            bd.bg = sr;
            bd.border = 1.0;
            bd.border_color = border;
            bd.dir = Dir::Stack as u8;
            bd.align = Align::Center as u8;
            bd.justify = Justify::Center as u8;
            bd.elevation = Elevation::Raised;
            bd.elevation_alpha = 1.0;
        }
        self.open(badge);
        let fg = self.c(Token::Foreground);
        self.icon_node(icons::PENCIL, bs * 0.46, fg);
        self.close();
        self.close();
        self.focus_ring(wrap, if r.focus_visible { 1.0 } else { 0.0 });
        self.last_id = id;
        result
    }
}
