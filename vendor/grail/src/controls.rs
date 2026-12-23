//! Selection controls and navigation: checkbox, switch, radio, elastic slider,
//! range slider, rating, chips, segmented control, tabs, sidebar navigation,
//! breadcrumb, pagination and stepper.
use crate::ctx::*;
use crate::draw::CVert;
use crate::layout::*;
use crate::theme::{alpha, mix, oklch};
use crate::widgets::ScrollState;
use crate::*;
use std::rc::Rc;

#[derive(Clone, Copy, Default)]
pub struct SliderOpts<'a> {
    /// 0 = continuous
    pub step: f32,
    pub show_value: bool,
    /// value formatter, default `{:.0}`
    pub format: Option<&'a dyn Fn(f32) -> String>,
    pub disabled: bool,
    pub width: Size,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ChipOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub icon: Option<&'a str>,
    pub disabled: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SegmentedOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub size: ControlSize,
    pub full_width: bool,
    pub icons: Option<&'a [&'a str]>,
    /// a count per item, drawn in a small circle after its label (the slice may be shorter; an empty entry has none)
    pub badges: Option<&'a [&'a str]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TabsVariant {
    #[default]
    Underline = 0,
    Pill,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TabsOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub variant: TabsVariant,
    pub icons: Option<&'a [&'a str]>,
    pub full_width: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NavOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub icon: Option<&'a str>,
    /// Drawn in place of the icon, 16 pt, when not 0.
    pub image: Texture,
    pub badge: Option<&'a str>,
    pub selected: bool,
    pub group: Option<&'a str>,
}

#[derive(Default)]
struct ToggleState {
    hover: f32,
    focus: f32,
    on: Spring,
    press: Spring,
    init: bool,
}

#[derive(Clone, Copy)]
struct TogglePaint {
    t: f32,
    v: f32,
    hover: f32,
    press: f32,
    focus: f32,
    indeterminate: bool,
    kind: i32,
}

fn paint_toggle(ui: &mut Ctx, k: usize, p: TogglePaint) {
    let mut r = ui.nodes[k].rect;
    let on = ui.c(Token::ControlOn);
    let glyph = ui.c(Token::ControlGlyph);
    let t = clampf(p.t, 0.0, 1.0);
    if p.kind != 1 {
        let kk = (1.0 - 0.06 * p.press) * (1.0 + 0.35 * fmax(0.0, p.t - 1.0));
        let cx = r.x + r.w * 0.5;
        let cy = r.y + r.h * 0.5;
        r = rect(cx - r.w * 0.5 * kk, cy - r.h * 0.5 * kk, r.w * kk, r.h * kk);
    }
    if p.kind == 0 {
        let rad = corners(5.0);
        let border = ui.control_edge(p.hover);
        let bg = mix(ui.c(Token::Surface), on, t);
        ui.draw_rect_border(r, rad, bg, mix(border, on, t), 1.0);
        ui.draw_sheen(r, rad, 0.55 * t);
        if p.indeterminate {
            let dash = rect(r.x + 4.5, r.y + r.h * 0.5 - 0.9, r.w - 9.0, 1.8);
            ui.draw_rect(dash, corners(0.9), alpha(glyph, t));
        } else {
            ui.draw_check(r, t, 1.9, glyph);
        }
        ui.draw_focus_ring(r, rad, p.focus);
    } else if p.kind == 1 {
        let (h, w) = (r.h, r.w);
        let track = mix(
            ui.c(Token::ControlTrack),
            ui.c(Token::ControlTrackHover),
            p.hover,
        );
        ui.draw_rect(r, corners(h * 0.5), mix(track, on, t));
        ui.draw_sheen(r, corners(h * 0.5), 0.5 * t);
        let pad = 2.0;
        let d = h - pad * 2.0;
        let stretch = p.press * 4.0;
        let travel = w - pad * 2.0 - d - stretch;
        let mut x = r.x + pad + travel * t;
        let speed = p.v.abs() * travel;
        let sx = 1.0 + fmin(0.28, speed / 900.0);
        let sy = 1.0 / sx;
        let tw = (d + stretch) * sx;
        let tht = d * sy;
        let grow = tw - (d + stretch);
        x = clampf(x - grow * t, r.x + pad, r.x + w - pad - tw);
        let th = rect(x, r.y + pad + (d - tht) * 0.5, tw, tht);
        let dark = ui.mode == ThemeMode::Dark;
        ui.draw_shadow(
            th,
            corners(d * 0.5),
            2.0,
            0.0,
            vec2(0.0, 1.0),
            rgba(0, 0, 0, if dark { 90 } else { 36 }),
        );
        ui.draw_shadow(
            th,
            corners(d * 0.5),
            6.0,
            0.0,
            vec2(0.0, 2.0),
            rgba(0, 0, 0, if dark { 50 } else { 16 }),
        );
        let thumb = mix(ui.c(Token::ControlThumb), ui.c(Token::ControlThumbOn), t);
        ui.draw_rect_border(th, corners(d * 0.5), thumb, rgba(0, 0, 0, 18), 0.5);
        ui.draw_focus_ring(r, corners(h * 0.5), p.focus);
    } else {
        let rr = r.w * 0.5;
        let border = ui.control_edge(p.hover);
        let fill = mix(ui.c(Token::Surface), on, t);
        ui.draw_rect_border(r, corners(rr), fill, mix(border, on, t), 1.0);
        ui.draw_sheen(r, corners(rr), 0.55 * t);
        let dot = 7.0 * fmax(0.0, p.t);
        if dot > 0.2 {
            ui.draw_circle(vec2(r.x + rr, r.y + rr), dot * 0.5, glyph);
        }
        ui.draw_focus_ring(r, corners(rr), p.focus);
    }
}

#[derive(Default)]
struct SliderState {
    thumb: Spring,
    over: Spring,
    hover: f32,
    focus: f32,
    active: f32,
    dragging: bool,
    init: bool,
}

#[derive(Clone, Copy, Default)]
struct SliderPaint {
    t: f32,
    over: f32,
    hover: f32,
    active: f32,
    focus: f32,
    lo_t: f32,
    range: bool,
}

fn rubber(d: f32) -> f32 {
    let s = if d < 0.0 { -1.0 } else { 1.0 };
    s * 22.0 * (1.0 - (-d.abs() / 70.0).exp())
}

fn paint_slider(ui: &mut Ctx, k: usize, p: SliderPaint) {
    let r = ui.nodes[k].rect;
    let thumb = 18.0f32;
    let pad = thumb * 0.5;
    let x0 = r.x + pad;
    let x1 = r.x + r.w - pad;
    let over = p.over;
    let stretch = over.abs();
    let th = 4.0 - fmin(1.2, stretch * 0.05);
    let tx0 = x0 - pad + if over < 0.0 { over } else { 0.0 };
    let tx1 = x1 + pad + if over > 0.0 { over } else { 0.0 };
    let cy = r.y + r.h * 0.5;
    let track = rect(tx0, cy - th * 0.5, tx1 - tx0, th);
    let tc = mix(
        ui.c(Token::ControlTrack),
        ui.c(Token::ControlTrackHover),
        p.hover,
    );
    ui.draw_rect(track, corners(th * 0.5), tc);
    let mut tpos = x0 + (x1 - x0) * clampf(p.t, 0.0, 1.0);
    if p.t >= 1.0 && over > 0.0 {
        tpos += over;
    }
    if p.t <= 0.0 && over < 0.0 {
        tpos += over;
    }
    let mut fstart = tx0;
    if p.range {
        fstart = x0 + (x1 - x0) * clampf(p.lo_t, 0.0, 1.0);
        if p.lo_t <= 0.0 && over < 0.0 {
            fstart += over;
        }
    }
    let fill = rect(fstart, track.y, fmax(0.0, tpos - fstart), th);
    let on = ui.c(Token::ControlOn);
    ui.draw_rect(fill, corners(th * 0.5), on);
    let positions = [tpos, fstart];
    let thumbs = if p.range { 2 } else { 1 };
    let dark = ui.mode == ThemeMode::Dark;
    for k in 0..thumbs {
        let ts = thumb * (1.0 + 0.08 * p.hover - 0.06 * p.active);
        let tr = rect(positions[k] - ts * 0.5, cy - ts * 0.5, ts, ts);
        ui.draw_shadow(
            tr,
            corners(ts * 0.5),
            2.0,
            0.0,
            vec2(0.0, 1.0),
            rgba(0, 0, 0, if dark { 90 } else { 38 }),
        );
        ui.draw_shadow(
            tr,
            corners(ts * 0.5),
            6.0,
            0.0,
            vec2(0.0, 2.0),
            rgba(0, 0, 0, if dark { 50 } else { 16 }),
        );
        let tcol = ui.c(Token::ControlThumb);
        ui.draw_rect_border(tr, corners(ts * 0.5), tcol, rgba(0, 0, 0, 22), 0.5);
        if k == 0 {
            ui.draw_focus_ring(tr, corners(ts * 0.5), p.focus);
        }
    }
}

#[derive(Default)]
struct SegState {
    x: Spring,
    w: Spring,
    l: Spring,
    r: Spring,
    init: bool,
    hover: [f32; 32],
}

#[derive(Clone, Copy, Default)]
struct HlPaint {
    bg: Color,
    ring: Color,
    radius: f32,
    shadow: bool,
    underline: bool,
}

fn paint_highlight(ui: &mut Ctx, k: usize, p: HlPaint) {
    let nr = ui.nodes[k].rect;
    if p.underline {
        ui.draw_rect(rect(nr.x, nr.y + nr.h - 2.0, nr.w, 2.0), corners(1.0), p.bg);
        return;
    }
    let rad = corners(p.radius);
    if p.shadow {
        let a = if ui.mode == ThemeMode::Dark { 70 } else { 20 };
        ui.draw_shadow(nr, rad, 3.0, 0.0, vec2(0.0, 1.0), rgba(0, 0, 0, a));
    }
    ui.draw_rect_border(nr, rad, p.bg, p.ring, if p.ring.a != 0 { 0.5 } else { 0.0 });
}

/// How far a focus ring reaches outside its item: the 3 px offset in `draw_focus_ring` plus 1 px of anti-aliasing.
pub(crate) const FOCUS_RING_OUT: f32 = 4.0;

pub(crate) fn paint_focus_ring_node(ui: &mut Ctx, k: usize) {
    let (r, rad) = (ui.nodes[k].rect, ui.nodes[k].radius);
    ui.draw_focus_ring(r, rad, 1.0);
}

pub(crate) fn paint_focus_glow_node(ui: &mut Ctx, k: usize) {
    let (r, rad) = (ui.nodes[k].rect, ui.nodes[k].radius);
    ui.draw_focus_glow(r, rad, 1.0);
}

#[derive(Default)]
struct NavGroup {
    frame: u64,
    first_id: Id,
    first_node: i32,
    target_dy: f32,
    target_h: f32,
    has_target: bool,
    init: bool,
    y: Spring,
    h: Spring,
}

#[derive(Default)]
struct NavState {
    hover: f32,
    focus: f32,
    press: Spring,
}

#[derive(Default)]
struct ChipState {
    hover: f32,
    sel: f32,
    focus: f32,
    press: Spring,
}

#[derive(Default)]
struct RangeState {
    grabbed: i32,
    a: Spring,
    b: Spring,
    hover: f32,
    init: bool,
}

#[derive(Default)]
struct RatingState {
    _hover_index: i32,
    pop: [Spring; 16],
}

impl Ctx {
    fn toggle_row(
        &mut self,
        id: Id,
        kind: i32,
        checked: bool,
        label: &str,
        o: &CheckOpts,
    ) -> (Interact, bool) {
        let disabled = o.disabled || self.is_disabled();
        self.push_disabled(disabled);
        let r = self.interact(id, IF_FOCUSABLE);
        self.pop_disabled();
        let st = self.st::<ToggleState>(id);
        let mut target = if checked { 1.0 } else { 0.0 };
        if !st.init {
            st.on.x = target;
            st.init = true;
        }
        if r.clicked {
            target = 1.0 - target;
        }
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        self.tween(
            &mut st.focus,
            if r.focus_visible { 1.0 } else { 0.0 },
            T_FOCUS,
        );
        if kind == 1 {
            self.spring(&mut st.on, target, SPRING_SMOOTH);
        } else if r.keyboard_activate {
            self.spring(&mut st.on, target, (0.2, 0.0));
        } else {
            self.spring(
                &mut st.on,
                target,
                (0.26, if target > 0.5 { 0.22 } else { 0.0 }),
            );
        }
        self.spring(
            &mut st.press,
            if r.pressed { 1.0 } else { 0.0 },
            SPRING_SNAPPY,
        );

        let has_desc = o.description.is_some();
        let row = self.node_new(id);
        {
            let rn = self.node(row);
            rn.dir = Dir::Row as u8;
            rn.gap = if kind == 1 { 12.0 } else { 10.0 };
            rn.align = if has_desc {
                Align::Start as u8
            } else {
                Align::Center as u8
            };
            rn.self_align = ALIGN_NOSTRETCH;
            rn.opacity = if disabled { DISABLED } else { 1.0 };
        }
        self.mark_interactive(row, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(row);
        let (w, h) = if kind == 1 {
            (36.0, 20.0)
        } else {
            (18.0, 18.0)
        };
        let ctl = self.leaf(0, px(w), px(h));
        let p = TogglePaint {
            t: st.on.x,
            v: st.on.v,
            hover: st.hover,
            press: st.press.x,
            focus: st.focus,
            kind,
            indeterminate: o.indeterminate,
        };
        {
            let cn = self.node(ctl);
            if has_desc {
                cn.self_align = ALIGN_NOSTRETCH;
                cn.fy = 0.0;
            }
            cn.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                paint_toggle(ui, k, p)
            }));
        }
        if display_len(label) > 0 {
            let col = self.node_new(0);
            self.node(col).gap = 2.0;
            self.node(col).w = FIT;
            self.open(col);
            let fs = self.fsz(self.theme.text_body);
            let fg = self.c(Token::Foreground);
            let lt = self.text_node(
                &label.as_bytes()[..display_len(label)],
                FONT_BODY,
                fs,
                fg,
                true,
            );
            self.node(lt).line_height = if has_desc { 1.38 } else { 1.3 };
            if let Some(d) = o.description {
                let fs = self.fsz(self.theme.text_sm);
                let c = self.c(Token::TextSecondary);
                let dt = self.text_node(d.as_bytes(), FONT_BODY, fs, c, true);
                self.node(dt).line_height = 1.4;
            }
            self.close();
        }
        self.close();
        self.last_id = id;
        (r, disabled)
    }

    pub fn checkbox_ex(&mut self, label: &str, value: &mut bool, o: CheckOpts) -> bool {
        let id = self.make_id(label) ^ 0xC0EC0001;
        let (r, dis) = self.toggle_row(id, 0, *value, label, &o);
        if r.clicked && !dis {
            *value = !*value;
            return true;
        }
        false
    }
    pub fn checkbox(&mut self, label: &str, value: &mut bool) -> bool {
        self.checkbox_ex(label, value, CheckOpts::default())
    }

    pub fn switch_ex(&mut self, label: &str, value: &mut bool, o: CheckOpts) -> bool {
        let id = self.make_id(label) ^ 0x5D17C002;
        let (r, dis) = self.toggle_row(id, 1, *value, label, &o);
        if r.clicked && !dis {
            *value = !*value;
            return true;
        }
        false
    }
    pub fn switch(&mut self, label: &str, value: &mut bool) -> bool {
        self.switch_ex(label, value, CheckOpts::default())
    }

    pub fn radio_ex(&mut self, label: &str, value: &mut i32, option: i32, o: CheckOpts) -> bool {
        let mut id = self.make_id(label) ^ 0x4AD10003;
        id = hash(&option.to_le_bytes(), id);
        let (r, dis) = self.toggle_row(id, 2, *value == option, label, &o);
        if r.clicked && !dis && *value != option {
            *value = option;
            return true;
        }
        false
    }
    pub fn radio(&mut self, label: &str, value: &mut i32, option: i32) -> bool {
        self.radio_ex(label, value, option, CheckOpts::default())
    }

    pub fn radio_group(&mut self, id: &str, items: &[&str], index: &mut i32) -> bool {
        let mut changed = false;
        self.push_id(id);
        let col = self.node_new(0);
        self.node(col).gap = 10.0;
        self.open(col);
        for (k, it) in items.iter().enumerate() {
            if self.radio_ex(it, index, k as i32, CheckOpts::default()) {
                changed = true;
            }
        }
        self.close();
        self.pop_id();
        changed
    }

    // ---- slider ----

    fn slider_header(&mut self, label: Option<&str>, value_text: Option<&str>) {
        let row = self.node_new(0);
        self.node(row).dir = Dir::Row as u8;
        self.open(row);
        if let Some(l) = label.filter(|l| display_len(l) > 0) {
            let fs = self.fsz(self.theme.text_body);
            let fg = self.c(Token::Foreground);
            self.label_text(l, FONT_MEDIUM, fs, fg);
        }
        self.spacer();
        if let Some(v) = value_text {
            let fs = self.fsz(self.theme.text_body);
            let c = self.c(Token::TextSecondary);
            let t = self.text_node(v.as_bytes(), FONT_BODY, fs, c, false);
            self.node(t).flags |= NF_TABULAR;
            self.node(t).line_height = 1.3;
        }
        self.close();
    }

    /// Elastic slider: the track stretches like rubber when dragged past its ends.
    pub fn slider_ex(
        &mut self,
        label: Option<&str>,
        value: &mut f32,
        min: f32,
        mut max: f32,
        o: SliderOpts,
    ) -> bool {
        if max <= min {
            max = min + 1.0;
        }
        let id = self.make_id(label.unwrap_or("slider"));
        let track_id = id ^ 0x51;
        let disabled = o.disabled || self.is_disabled();
        self.push_disabled(disabled);
        let r = self.interact(track_id, IF_FOCUSABLE | IF_DRAG);
        self.pop_disabled();
        let st = self.st::<SliderState>(id);
        let old = *value;
        let mut t = (*value - min) / (max - min);
        if !st.init {
            st.thumb.x = t;
            st.init = true;
        }
        let pr = self.prev_rect(track_id);
        let pad = 9.0;
        let x0 = pr.x + pad;
        let x1 = pr.x + pr.w - pad;
        let mut jumped = false;
        if r.active && self.mdown[0] && pr.w > 0.0 {
            let mt = (self.mx - x0) / (x1 - x0);
            if self.mpressed[0] {
                st.dragging = true;
                jumped = (mt - t).abs() > 0.02;
            }
            let mut over = 0.0;
            if self.mx < x0 {
                over = rubber(self.mx - x0);
            } else if self.mx > x1 {
                over = rubber(self.mx - x1);
            }
            st.over.x = over;
            st.over.v = 0.0;
            t = clampf(mt, 0.0, 1.0);
        } else {
            st.dragging = false;
        }
        if r.focused {
            let step = if o.step > 0.0 {
                o.step / (max - min)
            } else {
                0.01
            };
            let mul = if self.mods & MOD_SHIFT != 0 {
                10.0
            } else {
                1.0
            };
            if self.key_pressed(Key::Left) || self.key_pressed(Key::Down) {
                t -= step * mul;
            }
            if self.key_pressed(Key::Right) || self.key_pressed(Key::Up) {
                t += step * mul;
            }
            if self.key_pressed(Key::Home) {
                t = 0.0;
            }
            if self.key_pressed(Key::End) {
                t = 1.0;
            }
            t = clampf(t, 0.0, 1.0);
        }
        let mut v = min + t * (max - min);
        if o.step > 0.0 {
            v = min + ((v - min) / o.step).round() * o.step;
        }
        v = clampf(v, min, max);
        *value = v;
        t = (v - min) / (max - min);
        if !st.dragging {
            self.spring(&mut st.over, 0.0, (0.5, 0.35));
        }
        if jumped || !st.dragging {
            self.spring(&mut st.thumb, t, (0.3, 0.0));
        } else {
            st.thumb.x = t;
            st.thumb.v = 0.0;
        }
        self.tween(
            &mut st.hover,
            if r.hovered || r.active { 1.0 } else { 0.0 },
            T_HOVER,
        );
        self.tween(&mut st.active, if r.active { 1.0 } else { 0.0 }, T_STATE);
        self.tween(
            &mut st.focus,
            if r.focus_visible { 1.0 } else { 0.0 },
            T_FOCUS,
        );
        if r.hovered || r.active {
            self.set_cursor(Cursor::Hand);
        }
        let col = self.node_new(id);
        {
            let cn = self.node(col);
            cn.gap = 6.0;
            cn.w = if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            };
            cn.opacity = if disabled { DISABLED } else { 1.0 };
        }
        self.open(col);
        if label.is_some_and(|l| display_len(l) > 0) || o.show_value {
            let vt = if o.show_value {
                Some(match o.format {
                    Some(f) => f(v),
                    None => format!("{:.0}", v as f64),
                })
            } else {
                None
            };
            self.slider_header(label, vt.as_deref());
        }
        let tr = self.leaf(track_id, FILL, px(22.0));
        self.node(tr).self_align = Align::Stretch as u8;
        self.mark_interactive(tr, IF_FOCUSABLE);
        let p = SliderPaint {
            t: st.thumb.x,
            over: st.over.x,
            hover: st.hover,
            active: st.active,
            focus: st.focus,
            ..Default::default()
        };
        self.node(tr).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            paint_slider(ui, k, p)
        }));
        self.close();
        self.last_id = track_id;
        *value != old
    }

    pub fn slider(&mut self, label: &str, value: &mut f32, min: f32, max: f32) -> bool {
        self.slider_ex(Some(label), value, min, max, SliderOpts::default())
    }

    pub fn range_slider(
        &mut self,
        label: Option<&str>,
        lo: &mut f32,
        hi: &mut f32,
        min: f32,
        mut max: f32,
    ) -> bool {
        if max <= min {
            max = min + 1.0;
        }
        let id = self.make_id(label.unwrap_or("range"));
        let track_id = id ^ 0x52;
        let r = self.interact(track_id, IF_FOCUSABLE | IF_DRAG);
        let st = self.st::<RangeState>(id);
        let (olo, ohi) = (*lo, *hi);
        let mut ta = (*lo - min) / (max - min);
        let mut tb = (*hi - min) / (max - min);
        if !st.init {
            st.a.x = ta;
            st.b.x = tb;
            st.init = true;
        }
        let pr = self.prev_rect(track_id);
        let x0 = pr.x + 9.0;
        let x1 = pr.x + pr.w - 9.0;
        if r.active && self.mdown[0] && pr.w > 0.0 {
            let mt = clampf((self.mx - x0) / (x1 - x0), 0.0, 1.0);
            if self.mpressed[0] {
                st.grabbed = if (mt - ta).abs() < (mt - tb).abs() {
                    0
                } else {
                    1
                };
            }
            if st.grabbed == 0 {
                ta = fmin(mt, tb);
            } else {
                tb = fmax(mt, ta);
            }
        }
        *lo = min + ta * (max - min);
        *hi = min + tb * (max - min);
        self.spring(&mut st.a, ta, (0.22, 0.0));
        self.spring(&mut st.b, tb, (0.22, 0.0));
        self.tween(
            &mut st.hover,
            if r.hovered || r.active { 1.0 } else { 0.0 },
            T_HOVER,
        );
        let col = self.node_new(id);
        self.node(col).gap = 6.0;
        self.node(col).w = FILL;
        self.open(col);
        if self.slider_no_header {
            self.slider_no_header = false;
        } else {
            let s = format!("{:.0} \u{2013} {:.0}", *lo as f64, *hi as f64);
            self.slider_header(label, Some(&s));
        }
        let tr = self.leaf(track_id, FILL, px(22.0));
        self.node(tr).self_align = Align::Stretch as u8;
        self.mark_interactive(tr, IF_FOCUSABLE);
        let p = SliderPaint {
            t: st.b.x,
            lo_t: st.a.x,
            range: true,
            hover: st.hover,
            ..Default::default()
        };
        self.node(tr).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            paint_slider(ui, k, p)
        }));
        self.close();
        self.last_id = track_id;
        *lo != olo || *hi != ohi
    }

    // ---- rating ----

    pub fn rating(&mut self, id_str: &str, value: &mut i32, max: i32) -> bool {
        let max = if max <= 0 { 5 } else { max.min(16) };
        let id = self.make_id(id_str);
        let st = self.st::<RatingState>(id);
        let row = self.node_new(id);
        {
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.gap = 2.0;
            n.self_align = ALIGN_NOSTRETCH;
        }
        self.open(row);
        let mut hover = -1;
        let mut changed = false;
        for k in 0..max {
            let sid = hash(&k.to_le_bytes(), id);
            let r = self.interact(sid, 0);
            if r.hovered {
                hover = k;
                self.set_cursor(Cursor::Hand);
            }
            if r.clicked {
                *value = if *value == k + 1 { 0 } else { k + 1 };
                changed = true;
                st.pop[k as usize].v = 6.0;
            }
        }
        for k in 0..max {
            let sid = hash(&k.to_le_bytes(), id);
            let pk = &mut st.pop[k as usize];
            if pk.x == 0.0 && pk.v == 0.0 {
                pk.x = 1.0;
            }
            self.spring(pk, 1.0, (0.35, 0.45));
            let s = self.leaf(sid, px(22.0), px(22.0));
            self.mark_interactive(s, 0);
            let fill = if k < *value { 1.0f32 } else { 0.0 };
            let hv = if hover >= 0 && k <= hover {
                1.0f32
            } else {
                0.0
            };
            let scale = pk.x;
            self.node(s).paint = Some(Rc::new(move |ui: &mut Ctx, n: usize| {
                let r = ui.nodes[n].rect;
                let cx = r.x + r.w * 0.5;
                let cy = r.y + r.h * 0.5 + 0.5;
                let big = r.w * 0.47 * scale;
                let rr = big * 0.45;
                let mut pts = [Vec2::default(); 10];
                for k in 0..10 {
                    let a = -PI / 2.0 + k as f32 * PI / 5.0;
                    let rad = if k & 1 != 0 { rr } else { big };
                    pts[k] = vec2(cx + a.cos() * rad, cy + a.sin() * rad);
                }
                let empty = ui.c(Token::ControlTrack);
                let gold = oklch(0.80, 0.16, 80.0, 1.0);
                let c = if fill > 0.5 {
                    gold
                } else {
                    mix(empty, alpha(gold, 0.7), hv)
                };
                let mut v = [CVert::default(); 11];
                v[0] = CVert { x: cx, y: cy, c };
                for k in 0..10 {
                    v[k + 1] = CVert {
                        x: pts[k].x,
                        y: pts[k].y,
                        c,
                    };
                }
                let mut idx = [0u32; 30];
                for k in 0..10 {
                    idx[k * 3] = 0;
                    idx[k * 3 + 1] = (k + 1) as u32;
                    idx[k * 3 + 2] = ((k + 1) % 10 + 1) as u32;
                }
                ui.draw_triangles(&v, &idx);
                ui.draw_polyline(&pts, 1.0, c, true);
            }));
        }
        self.close();
        changed
    }

    // ---- chips ----

    pub fn chip_ex(&mut self, label: &str, selected: Option<&mut bool>, o: ChipOpts) -> bool {
        let id = self.make_id(label) ^ 0xC41B0004;
        let disabled = o.disabled || self.is_disabled();
        self.push_disabled(disabled);
        let r = self.interact(id, IF_FOCUSABLE);
        self.pop_disabled();
        let st = self.st::<ChipState>(id);
        let mut changed = false;
        let has_sel = selected.is_some();
        let mut sel = false;
        if let Some(s) = selected {
            if r.clicked {
                *s = !*s;
                changed = true;
            }
            sel = *s;
        }
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        self.tween(&mut st.sel, if sel { 1.0 } else { 0.0 }, T_STATE);
        self.tween(
            &mut st.focus,
            if r.focus_visible { 1.0 } else { 0.0 },
            T_FOCUS,
        );
        if st.press.x == 0.0 && st.press.v == 0.0 {
            st.press.x = 1.0;
        }
        self.spring(
            &mut st.press,
            if r.pressed { PRESS } else { 1.0 },
            SPRING_SNAPPY,
        );
        let base_bg = mix(rgba(0, 0, 0, 0), self.c(Token::Hover), st.hover);
        let bg = mix(base_bg, self.c(Token::AccentSubtle), st.sel);
        let bc = mix(
            self.quiet_edge(st.hover),
            mix(self.c(Token::Accent), self.c(Token::Background), 0.45),
            st.sel,
        );
        let i = self.node_new(id);
        {
            let pt = self.tune(self.theme.pads.chip, o.padding, o.density);
            let n = self.node(i);
            n.dir = Dir::Row as u8;
            n.align = Align::Center as u8;
            n.gap = 6.0;
            n.h = px(30.0);
            n.pad[1] = 12.0;
            n.pad[3] = 12.0;
            pt.apply(&mut n.pad);
            n.radius = corners(15.0);
            n.self_align = ALIGN_NOSTRETCH;
            n.bg = bg;
            n.border = 1.0;
            n.border_color = bc;
            n.scale = st.press.x;
            n.opacity = if disabled { DISABLED } else { 1.0 };
        }
        self.mark_interactive(i, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(i);
        let fg = mix(
            self.c(Token::Foreground),
            self.c(Token::AccentStrong),
            st.sel,
        );
        if sel {
            self.icon_node(icons::CHECK, 14.0, fg);
        } else if let Some(ic) = o.icon {
            let c = self.c(Token::TextSecondary);
            self.icon_node(ic, 14.0, c);
        }
        let fs = self.fsz(self.theme.text_sm + 0.5);
        self.label_text(label, FONT_MEDIUM, fs, fg);
        self.close();
        self.last_id = id;
        changed || (r.clicked && !has_sel)
    }
    pub fn chip(&mut self, label: &str, selected: &mut bool) -> bool {
        self.chip_ex(label, Some(selected), ChipOpts::default())
    }

    // ---- segmented control and tabs ----

    #[allow(clippy::too_many_arguments)]
    fn segments(
        &mut self,
        id_str: &str,
        items: &[&str],
        icons: Option<&[&str]>,
        badges: Option<&[&str]>,
        index: &mut i32,
        kind: i32,
        size: ControlSize,
        full_width: bool,
        own: Pad,
        density: Option<Density>,
    ) -> bool {
        let count = items.len().min(32);
        if count == 0 {
            return false;
        }
        let id = self.make_id(id_str);
        let st = self.st::<SegState>(id);
        let old = *index;
        let mut item_ids = [0u32; 32];
        let mut ir = [Interact::default(); 32];
        let mut any_focus = false;
        for k in 0..count {
            item_ids[k] = hash(&(k as i32).to_le_bytes(), id);
            ir[k] = self.interact(item_ids[k], IF_FOCUSABLE);
            if ir[k].clicked {
                *index = k as i32;
            }
            if ir[k].focused || ir[k].focus_visible {
                any_focus = true;
            }
        }
        if any_focus {
            let focused = (0..count).filter(|&k| self.focus == item_ids[k]).last();
            if let Some(f) = focused {
                if self.focus_visible {
                    if self.key_pressed(Key::Right) && f < count - 1 {
                        self.focus = item_ids[f + 1];
                        *index = f as i32 + 1;
                    }
                    if self.key_pressed(Key::Left) && f > 0 {
                        self.focus = item_ids[f - 1];
                        *index = f as i32 - 1;
                    }
                }
            }
        }
        if *index < 0 {
            *index = 0;
        }
        if *index >= count as i32 {
            *index = count as i32 - 1;
        }
        let cr = self.prev_rect(id);
        let sr = self.prev_rect(item_ids[*index as usize]);
        let have = self.has_prev_rect(item_ids[*index as usize]) && self.has_prev_rect(id);
        let mut tx = sr.x - cr.x;
        let mut tw = sr.w;
        if kind == 1 {
            tx += 10.0;
            tw -= 20.0;
        }
        if have {
            if !st.init {
                st.l.x = tx;
                st.r.x = tx + tw;
                st.init = true;
            }
            let right = tx + tw > st.r.x + 0.5;
            let left = tx < st.l.x - 0.5;
            self.spring(&mut st.l, tx, if left { (0.26, 0.0) } else { (0.42, 0.14) });
            self.spring(
                &mut st.r,
                tx + tw,
                if right { (0.26, 0.0) } else { (0.42, 0.14) },
            );
            if st.r.x - st.l.x < 4.0 {
                st.r.x = st.l.x + 4.0;
            }
            st.x.x = st.l.x;
            st.w.x = st.r.x - st.l.x;
        }
        let h = self.control_height_for(size, density, None);
        let rc = self.theme.radius_control;
        let track_bg = alpha(self.c(Token::Foreground), 0.06);
        let row = self.node_new(id);
        let mut inner_h = h;
        {
            let track = self.tune(self.theme.pads.segmented, Pad::NONE, density);
            let rn = self.node(row);
            rn.dir = Dir::Row as u8;
            rn.align = Align::Center as u8;
            if full_width {
                rn.w = FILL;
                rn.self_align = Align::Stretch as u8;
            } else {
                rn.self_align = ALIGN_NOSTRETCH;
            }
            if kind == 0 {
                rn.pad = [3.0; 4];
                track.apply(&mut rn.pad);
                rn.radius = corners(fmin(rc, h * 0.5));
                rn.bg = track_bg;
                rn.gap = 0.0;
                inner_h = h - 6.0;
            } else if kind == 1 {
                rn.gap = 4.0;
            } else {
                rn.gap = 4.0;
                inner_h = h - 4.0;
            }
        }
        self.open(row);
        if have && st.init {
            let hl = self.absolute(
                0,
                st.x.x,
                if kind == 0 { 3.0 } else { 0.0 },
                st.w.x,
                if kind == 1 { h } else { inner_h },
            );
            let mut p = HlPaint::default();
            let dark = self.mode == ThemeMode::Dark;
            if kind == 0 {
                p.bg = if dark {
                    mix(
                        self.c(Token::SurfaceRaised),
                        self.c(Token::Foreground),
                        0.17,
                    )
                } else {
                    self.c(Token::SurfaceRaised)
                };
                p.ring = if dark {
                    rgba(255, 255, 255, 22)
                } else {
                    rgba(0, 0, 0, 16)
                };
                p.radius = fmin(rc - 3.0, inner_h * 0.5);
                p.shadow = true;
            } else if kind == 1 {
                p.bg = self.c(Token::Foreground);
                p.underline = true;
            } else {
                p.bg = self.c(Token::Active);
                p.radius = fmin(rc, inner_h * 0.5);
            }
            self.node(hl).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                paint_highlight(ui, k, p)
            }));
        }
        for k in 0..count {
            let sel = k as i32 == *index;
            self.tween(
                &mut st.hover[k],
                if ir[k].hovered { 1.0 } else { 0.0 },
                T_HOVER,
            );
            let hover_bg = alpha(self.c(Token::Hover), st.hover[k]);
            let it = self.node_new(item_ids[k]);
            let icon_k = icons
                .and_then(|ic| ic.get(k).copied())
                .filter(|s| !s.is_empty());
            {
                let item = self.tune(self.theme.pads.segmented_item, own, density);
                let n = self.node(it);
                n.dir = Dir::Row as u8;
                n.align = Align::Center as u8;
                n.justify = Justify::Center as u8;
                n.gap = 6.0;
                n.h = px(if kind == 1 { h } else { inner_h });
                let p = if kind == 0 { 14.0 } else { 10.0 };
                n.pad[1] = p;
                n.pad[3] = p;
                item.apply(&mut n.pad);
                let icon_only = icon_k.is_some() && display_len(items[k]) == 0;
                if icon_only {
                    n.pad[1] = 0.0;
                    n.pad[3] = 0.0;
                    n.w = px(if kind == 1 { h } else { inner_h });
                }
                if full_width {
                    n.w = FILL;
                }
                n.radius = corners(fmin(if kind == 0 { rc - 3.0 } else { rc }, inner_h * 0.5));
                if kind == 2 && !sel {
                    n.bg = hover_bg;
                }
            }
            self.mark_interactive(it, IF_FOCUSABLE);
            if ir[k].hovered {
                self.set_cursor(Cursor::Hand);
            }
            self.open(it);
            let fg = if sel {
                self.c(Token::Foreground)
            } else {
                mix(
                    self.c(Token::TextSecondary),
                    self.c(Token::Foreground),
                    st.hover[k] * 0.7,
                )
            };
            if let Some(ic) = icon_k {
                self.icon_node(ic, 16.0, fg);
            }
            if display_len(items[k]) > 0 {
                let fs = self.fsz(if size == ControlSize::Sm {
                    self.theme.text_sm
                } else {
                    self.theme.text_body
                });
                self.label_text(items[k], FONT_MEDIUM, fs, fg);
            }
            if let Some(b) = badges
                .and_then(|b| b.get(k).copied())
                .filter(|b| !b.is_empty())
            {
                // the count in a circle: a pill once it has more than one digit
                let side = if size == ControlSize::Sm { 16.0 } else { 18.0 };
                let bg = if sel {
                    alpha(self.c(Token::Foreground), 0.10)
                } else {
                    alpha(self.c(Token::Foreground), 0.07)
                };
                let pill = self.node_new(0);
                {
                    let n = self.node(pill);
                    n.dir = Dir::Row as u8;
                    n.align = Align::Center as u8;
                    n.justify = Justify::Center as u8;
                    n.h = px(side);
                    n.min_w = side;
                    n.pad[1] = 5.0;
                    n.pad[3] = 5.0;
                    n.radius = corners(side * 0.5);
                    n.bg = bg;
                }
                self.open(pill);
                let fs = self.fsz(self.theme.text_xs);
                let bt = self.text_node(b.as_bytes(), FONT_MEDIUM, fs, fg, false);
                self.node(bt).flags |= NF_TABULAR;
                self.node(bt).line_height = 1.0;
                self.close();
            }
            self.close();
            if ir[k].focus_visible {
                let n = self.node(it);
                n.flags |= NF_PAINT_AFTER;
                n.paint = Some(Rc::new(paint_focus_ring_node));
            }
        }
        self.close();
        self.last_id = id;
        *index != old
    }

    /// A row of options with a gliding highlight.
    pub fn segmented(
        &mut self,
        id: &str,
        items: &[&str],
        index: &mut i32,
        o: SegmentedOpts,
    ) -> bool {
        self.segments(
            id,
            items,
            o.icons,
            o.badges,
            index,
            0,
            o.size,
            o.full_width,
            o.padding,
            o.density,
        )
    }

    pub fn tabs(&mut self, id: &str, items: &[&str], index: &mut i32, o: TabsOpts) -> bool {
        let pill = o.variant == TabsVariant::Pill;
        if pill && o.full_width {
            return self.segments(
                id,
                items,
                o.icons,
                None,
                index,
                2,
                ControlSize::Md,
                true,
                o.padding,
                o.density,
            );
        }
        let sid = self.make_id(id) ^ 0x7AB5;
        let ss = self.st::<ScrollState>(sid);
        let last = self.st::<i32>(sid ^ 0x1);
        let count = items.len() as i32;
        if *index >= 0 && *index < count && *last != *index + 1 && ss.content_w > ss.view_w + 0.5 {
            let vr = self.prev_rect(sid);
            let tid = hash(&index.to_le_bytes(), self.make_id(id));
            let tr = self.prev_rect(tid);
            if vr.w > 0.0 && tr.w > 0.0 {
                let margin = 24.0;
                if tr.x < vr.x {
                    ss.tx -= vr.x - tr.x + margin;
                } else if tr.x + tr.w > vr.x + vr.w {
                    ss.tx += tr.x + tr.w - (vr.x + vr.w) + margin;
                }
            }
        }
        if *index >= 0 {
            *last = *index + 1;
        }
        let sb = Boxed {
            width: FILL,
            ..Default::default()
        };
        let col = self.scroll_begin_ex(sid, &sb, true);
        // Keyboard focus rings draw outside the tab (draw_focus_ring: 3 px offset + AA). Let them
        // paint past the strip's clip: always vertically, horizontally only when nothing scrolls
        // (otherwise tabs scrolled out of view would peek past the edges).
        let fits = ss.content_w <= ss.view_w + 0.5;
        {
            let n = self.node(col);
            n.clip_out = [if fits { FOCUS_RING_OUT } else { 0.0 }, FOCUS_RING_OUT];
            n.flags &= !NF_SCROLL_Y;
            n.self_align = if pill {
                ALIGN_NOSTRETCH
            } else {
                Align::Stretch as u8
            };
            if pill {
                n.w = FIT;
            }
        }
        ss.fade = self.backdrop();
        if !pill {
            let bc = self.c(Token::Border);
            self.node(col).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let r = ui.nodes[k].rect;
                ui.draw_rect(rect(r.x, r.y + r.h - 1.0, r.w, 1.0), corners(0.0), bc);
            }));
        }
        let r = self.segments(
            id,
            items,
            o.icons,
            None,
            index,
            if pill { 2 } else { 1 },
            ControlSize::Md,
            o.full_width,
            o.padding,
            o.density,
        );
        self.scroll_end_ex();
        r
    }

    // ---- sidebar navigation ----

    /// Sidebar navigation item with a gliding selection highlight shared by the group.
    pub fn nav_item(&mut self, label: &str, o: NavOpts) -> bool {
        let gid = self.make_id(o.group.unwrap_or("#nav"));
        let g = self.st::<NavGroup>(gid);
        let id = self.make_id(label) ^ 0x4A570005;
        let r = self.interact(id, IF_FOCUSABLE);
        let st = self.st::<NavState>(id);
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        self.tween(
            &mut st.focus,
            if r.focus_visible { 1.0 } else { 0.0 },
            T_FOCUS,
        );
        if st.press.x == 0.0 && st.press.v == 0.0 {
            st.press.x = 1.0;
        }
        self.spring(
            &mut st.press,
            if r.pressed { PRESS_WIDE } else { 1.0 },
            SPRING_SNAPPY,
        );
        let first = g.frame != self.frame;
        if first {
            g.frame = self.frame;
            g.first_id = id;
        }
        if o.selected && self.has_prev_rect(id) && self.has_prev_rect(g.first_id) {
            let me = self.prev_rect(id);
            let f0 = self.prev_rect(g.first_id);
            g.target_dy = me.y - f0.y;
            g.target_h = me.h;
            g.has_target = true;
        }
        let i = self.node_new(id);
        if first {
            g.first_node = i;
        }
        if first && g.has_target {
            if !g.init {
                g.y.x = g.target_dy;
                g.h.x = g.target_h;
                g.init = true;
            }
            self.spring(&mut g.y, g.target_dy, SPRING_MORPH);
            self.spring(&mut g.h, g.target_h, SPRING_MORPH);
        }
        let r_item = fmax(6.0, self.theme.radius_panel - 6.0);
        let hover_bg = alpha(self.c(Token::Hover), st.hover);
        {
            let pt = self.tune(self.theme.pads.nav_item, o.padding, o.density);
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
            n.radius = corners(r_item);
            if !o.selected {
                n.bg = hover_bg;
            }
            n.scale = st.press.x;
        }
        self.mark_interactive(i, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        if first && g.init {
            let hl = self.absolute(0, 0.0, g.y.x, 0.0, g.h.x);
            let bg = self.c(Token::Active);
            let hn = self.node(hl);
            hn.abs_anchor = i;
            hn.w = px(0.0);
            hn.flags |= NF_PAINT_AFTER;
            hn.fx = 0.0;
            hn.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let a = ui.nodes[k].abs_anchor;
                if a < 0 {
                    return;
                }
                let mut r = ui.nodes[k].rect;
                r.w = ui.nodes[a as usize].rect.w;
                ui.draw_rect(r, corners(10.0), bg);
            }));
        }
        self.open(i);
        let fg = if o.selected {
            self.c(Token::Foreground)
        } else {
            mix(
                self.c(Token::TextSecondary),
                self.c(Token::Foreground),
                st.hover * 0.6,
            )
        };
        if o.image != 0 {
            self.image(
                o.image,
                ImageOpts {
                    width: px(16.0),
                    height: px(16.0),
                    radius: 3.0,
                    ..Default::default()
                },
            );
        } else if let Some(ic) = o.icon {
            let c = if o.selected {
                self.c(Token::Foreground)
            } else {
                self.c(Token::TextSecondary)
            };
            self.icon_node(ic, 16.0, c);
        }
        let fs = self.fsz(self.theme.text_body);
        let t = self.text_node(
            &label.as_bytes()[..display_len(label)],
            if o.selected { FONT_MEDIUM } else { FONT_BODY },
            fs,
            fg,
            false,
        );
        self.node(t).line_height = 1.3;
        self.node(t).w = FILL;
        if let Some(b) = o.badge {
            let fs = self.fsz(self.theme.text_xs);
            let c = self.c(Token::TextSecondary);
            let bt = self.text_node(b.as_bytes(), FONT_MEDIUM, fs, c, false);
            self.node(bt).flags |= NF_TABULAR;
            self.node(bt).line_height = 1.2;
        }
        self.close();
        if st.focus > 0.01 {
            let n = self.node(i);
            n.paint = Some(Rc::new(paint_focus_ring_node));
            n.flags |= NF_PAINT_AFTER;
        }
        self.last_id = id;
        r.clicked
    }

    pub fn nav_section(&mut self, title: &str) {
        let b = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.nav_section, Pad::NONE, None);
            let n = self.node(b);
            n.pad[0] = 14.0;
            n.pad[2] = 4.0;
            n.pad[3] = 10.0;
            pt.apply(&mut n.pad);
        }
        self.open(b);
        let fs = self.fsz(self.theme.text_sm);
        let c = self.c(Token::TextMuted);
        let t = self.text_node(title.as_bytes(), FONT_MEDIUM, fs, c, false);
        self.node(t).line_height = 1.3;
        self.close();
    }

    // ---- breadcrumb, pagination, stepper ----

    /// The id of a clickable breadcrumb item, for `drop_target`. The last item is not clickable.
    pub fn breadcrumb_item_id(&self, label: &str) -> Id {
        self.make_id(label)
    }

    /// Returns the clicked index or -1.
    pub fn breadcrumb(&mut self, items: &[&str]) -> i32 {
        let mut clicked = -1;
        let row = self.node_new(0);
        {
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.gap = 6.0;
            n.self_align = ALIGN_NOSTRETCH;
        }
        self.open(row);
        let count = items.len();
        for k in 0..count {
            let fs = self.fsz(self.theme.text_body);
            if k == count - 1 {
                let fg = self.c(Token::Foreground);
                self.label_text(items[k], FONT_MEDIUM, fs, fg);
            } else {
                let id = self.make_id(items[k]);
                let r = self.interact(id, IF_FOCUSABLE);
                let hv = self.st::<f32>(id);
                self.tween(hv, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
                let c = mix(self.c(Token::TextSecondary), self.c(Token::Foreground), *hv);
                let t = self.text_node(
                    &items[k].as_bytes()[..display_len(items[k])],
                    FONT_BODY,
                    fs,
                    c,
                    false,
                );
                self.node(t).id = id;
                self.node(t).line_height = 1.3;
                self.mark_interactive(t, IF_FOCUSABLE);
                if r.hovered {
                    self.set_cursor(Cursor::Hand);
                }
                if r.clicked {
                    clicked = k as i32;
                }
                let m = self.c(Token::TextMuted);
                self.icon_node(icons::CHEVRON_RIGHT, 14.0, m);
            }
        }
        self.close();
        clicked
    }

    fn page_button(&mut self, id: Id, text: &str, selected: bool) -> bool {
        let r = self.interact(id, IF_FOCUSABLE);
        let hv = self.st::<f32>(id);
        self.tween(hv, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        let bg = if selected {
            self.c(Token::Active)
        } else {
            alpha(self.c(Token::Hover), *hv)
        };
        let rc = fmin(self.theme.radius_control, 32.0 * 0.5);
        let i = self.node_new(id);
        {
            let n = self.node(i);
            n.w = px(32.0);
            n.h = px(32.0);
            n.min_w = 32.0;
            n.dir = Dir::Row as u8;
            n.align = Align::Center as u8;
            n.justify = Justify::Center as u8;
            n.radius = corners(rc);
            n.bg = bg;
        }
        self.mark_interactive(i, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(i);
        let fs = self.fsz(self.theme.text_body);
        let c = if selected {
            self.c(Token::Foreground)
        } else {
            self.c(Token::TextSecondary)
        };
        let t = self.text_node(
            text.as_bytes(),
            if selected { FONT_MEDIUM } else { FONT_BODY },
            fs,
            c,
            false,
        );
        self.node(t).flags |= NF_TABULAR;
        self.node(t).line_height = 1.2;
        self.close();
        r.clicked
    }

    /// `page` is 0 based.
    pub fn pagination(&mut self, id_str: &str, page: &mut i32, page_count: i32) -> bool {
        let page_count = page_count.max(1);
        let old = *page;
        self.push_id(id_str);
        let row = self.node_new(0);
        {
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.gap = 2.0;
            n.self_align = ALIGN_NOSTRETCH;
        }
        self.open(row);
        if self.icon_button(
            icons::CHEVRON_LEFT,
            ButtonOpts {
                size: ControlSize::Md,
                tooltip: Some("Previous page"),
                disabled: *page <= 0,
                ..Default::default()
            },
        ) {
            *page -= 1;
        }
        let mut pages: Vec<i32> = Vec::new();
        if page_count <= 7 {
            pages.extend(0..page_count);
        } else {
            pages.push(0);
            let mut a = (*page - 1).max(1);
            let mut b = (page_count - 2).min(*page + 1);
            if *page <= 2 {
                a = 1;
                b = 3;
            }
            if *page >= page_count - 3 {
                a = page_count - 4;
                b = page_count - 2;
            }
            if a > 1 {
                pages.push(-1);
            }
            pages.extend(a..=b);
            if b < page_count - 2 {
                pages.push(-2);
            }
            pages.push(page_count - 1);
        }
        for &pg in &pages {
            if pg < 0 {
                let e = self.node_new(0);
                {
                    let n = self.node(e);
                    n.w = px(24.0);
                    n.dir = Dir::Row as u8;
                    n.justify = Justify::Center as u8;
                }
                self.open(e);
                let m = self.c(Token::TextMuted);
                self.icon_node(icons::ELLIPSIS, 14.0, m);
                self.close();
                continue;
            }
            let buf = format!("{}", pg + 1);
            let pid = hash(&pg.to_le_bytes(), self.make_id("#page"));
            if self.page_button(pid, &buf, pg == *page) {
                *page = pg;
            }
        }
        if self.icon_button(
            icons::CHEVRON_RIGHT,
            ButtonOpts {
                size: ControlSize::Md,
                tooltip: Some("Next page"),
                disabled: *page >= page_count - 1,
                ..Default::default()
            },
        ) {
            *page += 1;
        }
        self.close();
        self.pop_id();
        *page = (*page).clamp(0, page_count - 1);
        *page != old
    }

    pub fn stepper(&mut self, steps: &[&str], current: i32) {
        let row = self.node_new(0);
        {
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.gap = 10.0;
            n.w = FILL;
            n.self_align = Align::Stretch as u8;
        }
        self.open(row);
        let count = steps.len() as i32;
        for k in 0..count {
            let item = self.node_new(0);
            self.node(item).dir = Dir::Row as u8;
            self.node(item).gap = 8.0;
            self.open(item);
            let c = self.node_new(0);
            let state = if k < current {
                2
            } else if k == current {
                1
            } else {
                0
            };
            {
                let cn = self.node(c);
                cn.w = px(24.0);
                cn.h = px(24.0);
                cn.dir = Dir::Stack as u8;
                cn.align = Align::Center as u8;
                cn.justify = Justify::Center as u8;
                cn.paint = Some(Rc::new(move |ui: &mut Ctx, n: usize| {
                    let r = ui.nodes[n].rect;
                    let rr = r.w * 0.5;
                    if state == 2 {
                        let on = ui.c(Token::ControlOn);
                        ui.draw_rect(r, corners(rr), on);
                        let g = ui.c(Token::ControlGlyph);
                        ui.draw_check(rect_inset(r, 3.0), 1.0, 1.8, g);
                    } else if state == 1 {
                        let (s, on) = (ui.c(Token::Surface), ui.c(Token::ControlOn));
                        ui.draw_rect_border(r, corners(rr), s, on, 1.5);
                    } else {
                        let (s, b) = (ui.c(Token::Surface), ui.c(Token::BorderStrong));
                        ui.draw_rect_border(r, corners(rr), s, b, 1.0);
                    }
                }));
            }
            self.open(c);
            if k >= current {
                let buf = format!("{}", k + 1);
                let fs = self.fsz(self.theme.text_sm);
                let col = if k == current {
                    self.c(Token::Foreground)
                } else {
                    self.c(Token::TextMuted)
                };
                let t = self.text_node(buf.as_bytes(), FONT_MEDIUM, fs, col, false);
                self.node(t).line_height = 1.0;
            }
            self.close();
            let fs = self.fsz(self.theme.text_body);
            let col = if k <= current {
                self.c(Token::Foreground)
            } else {
                self.c(Token::TextSecondary)
            };
            let t = self.text_node(
                steps[k as usize].as_bytes(),
                if k == current { FONT_MEDIUM } else { FONT_BODY },
                fs,
                col,
                false,
            );
            self.node(t).line_height = 1.3;
            self.close();
            if k < count - 1 {
                let line = self.leaf(0, FILL, px(1.0));
                let c = if k < current {
                    self.c(Token::ControlOn)
                } else {
                    self.c(Token::Border)
                };
                self.node(line).bg = c;
                self.node(line).min_w = 16.0;
            }
        }
        self.close();
    }
}

// ---- scroll bar ----

#[derive(Clone, Copy, Default)]
pub struct ScrollBarOpts {
    /// Horizontal bar; the default is vertical.
    pub horizontal: bool,
    /// Length along the bar's axis; default fills the available space.
    pub length: Size,
    /// Thickness in px; 0 = 12.
    pub thickness: f32,
    pub disabled: bool,
}

#[derive(Default)]
struct ScrollBarState {
    hover: f32,
    active: f32,
    drag: bool,
    grab: f32,
}

#[derive(Clone, Copy, Default)]
struct ScrollBarPaint {
    horizontal: bool,
    /// thumb start and length in 0..1 of the track
    start: f32,
    len: f32,
    min_px: f32,
    hover: f32,
    active: f32,
    show: bool,
}

fn paint_scroll_bar(ui: &mut Ctx, k: usize, p: ScrollBarPaint) {
    let r = ui.nodes[k].rect;
    let thick = if p.horizontal { r.h } else { r.w };
    let tc = alpha(ui.c(Token::ControlTrack), 0.55 + 0.45 * p.hover);
    ui.draw_rect(r, corners(thick * 0.5), tc);
    if !p.show {
        return;
    }
    let inset = 2.0;
    let total = (if p.horizontal { r.w } else { r.h }) - inset * 2.0;
    let len = fmax(fmin(p.min_px, total), total * p.len);
    let pos = inset + (total - len) * p.start;
    let th = thick - inset * 2.0;
    let tr = if p.horizontal {
        rect(r.x + pos, r.y + inset, len, th)
    } else {
        rect(r.x + inset, r.y + pos, th, len)
    };
    let a = 0.30 + 0.12 * p.hover + 0.18 * p.active;
    ui.draw_rect(tr, corners(th * 0.5), alpha(ui.c(Token::Foreground), a));
}

impl Ctx {
    /// Standalone scroll bar. `offset` is the scroll position in 0..=content-view,
    /// `content` the full content length and `view` the visible length.
    /// Dragging the thumb sets `offset`; pressing the track outside the thumb
    /// pages by `view`. Returns true when `offset` changed.
    pub fn scroll_bar(
        &mut self,
        id: &str,
        offset: &mut f32,
        content: f32,
        view: f32,
        o: ScrollBarOpts,
    ) -> bool {
        let bid = self.make_id(id);
        let disabled = o.disabled || self.is_disabled();
        self.push_disabled(disabled);
        let r = self.interact(bid, IF_DRAG);
        self.pop_disabled();
        let st = self.st::<ScrollBarState>(bid);
        let max = fmax(0.0, content - view);
        let old = *offset;
        let mut off = clampf(*offset, 0.0, max);
        let pr = self.prev_rect(bid);
        let inset = 2.0;
        let min_px = 24.0;
        let (axis_len, axis_pos) = if o.horizontal {
            (pr.w, self.mx - pr.x)
        } else {
            (pr.h, self.my - pr.y)
        };
        let total = axis_len - inset * 2.0;
        if max > 0.0 && content > 0.0 && total > 1.0 {
            let tl = fmax(
                fmin(min_px, total),
                total * clampf(view / content, 0.0, 1.0),
            );
            let free = fmax(1.0, total - tl);
            let tpos = inset + free * (off / max);
            if r.pressed && self.mpressed[0] {
                if axis_pos >= tpos && axis_pos <= tpos + tl {
                    st.drag = true;
                    st.grab = axis_pos - tpos;
                } else {
                    off += if axis_pos < tpos { -view } else { view };
                    st.drag = false;
                }
            }
            if st.drag && self.mdown[0] {
                off = (axis_pos - inset - st.grab) / free * max;
            }
        }
        if !self.mdown[0] {
            st.drag = false;
        }
        off = clampf(off, 0.0, max);
        *offset = off;
        let dragging = st.drag;
        self.tween(
            &mut st.hover,
            if r.hovered || dragging { 1.0 } else { 0.0 },
            T_HOVER,
        );
        self.tween(&mut st.active, if dragging { 1.0 } else { 0.0 }, T_STATE);
        let (hover, active) = (st.hover, st.active);
        let thick = if o.thickness > 0.0 { o.thickness } else { 12.0 };
        let long = if o.length.kind != SizeKind::Fit {
            o.length
        } else {
            FILL
        };
        let (w, h) = if o.horizontal {
            (long, px(thick))
        } else {
            (px(thick), long)
        };
        let n = self.leaf(bid, w, h);
        self.mark_interactive(n, IF_DRAG);
        self.node(n).opacity = if disabled { DISABLED } else { 1.0 };
        let p = ScrollBarPaint {
            horizontal: o.horizontal,
            start: if max > 0.0 { off / max } else { 0.0 },
            len: if content > 0.0 {
                clampf(view / content, 0.0, 1.0)
            } else {
                1.0
            },
            min_px,
            hover,
            active,
            show: max > 0.0,
        };
        self.node(n).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            paint_scroll_bar(ui, k, p)
        }));
        self.last_id = bid;
        *offset != old
    }
}
