//! Core components: text, buttons, badges, avatars, cards, feedback and
//! scroll areas.
use crate::ctx::*;
use crate::draw::CVert;
use crate::layout::*;
use crate::theme::{alpha, legible, mix, shade};
use crate::*;
use std::rc::Rc;

#[derive(Clone, Copy, Default)]
pub(crate) struct ScrollState {
    pub x: f32,
    pub y: f32,
    pub tx: f32,
    pub ty: f32,
    pub content_w: f32,
    pub content_h: f32,
    pub view_w: f32,
    pub view_h: f32,
    pub bar_t: f32,
    pub last_activity: f64,
    pub drag_y: bool,
    pub drag_grab: f32,
    pub hover_bar: bool,
    pub fade: Color,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct BtnColors {
    pub bg: Color,
    pub bg_hover: Color,
    pub bg_press: Color,
    pub fg: Color,
    pub border: Color,
    pub border_hover: Color,
}

#[derive(Default)]
pub(crate) struct BtnState {
    pub hover: f32,
    pub press: Spring,
    pub focus: f32,
}

#[derive(Default)]
struct SwapState {
    cur: String,
    prev: String,
    t: f32,
}

const BAR_ZONE: f32 = 12.0;

impl Ctx {
    pub(crate) fn control_height(&self, s: ControlSize) -> f32 {
        self.control_height_for(s, None, None)
    }

    pub(crate) fn label_text(&mut self, label: &str, font: Font, size: f32, color: Color) {
        let len = display_len(label);
        let i = self.text_node(&label.as_bytes()[..len], font, size, color, false);
        self.node(i).line_height = 1.3;
    }

    pub(crate) fn icon_node(&mut self, icon: &str, size: f32, color: Color) {
        let i = self.text_node(icon.as_bytes(), FONT_ICONS, size, color, false);
        let n = self.node(i);
        n.line_height = 1.0;
        n.self_align = Align::Center as u8;
    }

    pub(crate) fn field_label(&mut self, label: Option<&str>) {
        let Some(label) = label.filter(|l| !l.is_empty()) else {
            return;
        };
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        let i = self.text_node(
            &label.as_bytes()[..display_len(label)],
            FONT_MEDIUM,
            fs,
            fg,
            false,
        );
        self.node(i).line_height = 1.35;
    }

    pub(crate) fn field_message(&mut self, hint: Option<&str>, error: Option<&str>) {
        let err = error.filter(|e| !e.is_empty());
        let Some(msg) = err.or(hint).filter(|m| !m.is_empty()) else {
            return;
        };
        let c = if err.is_some() {
            self.c(Token::Danger)
        } else {
            self.c(Token::TextSecondary)
        };
        let fs = self.fsz(self.theme.text_sm);
        let i = self.text_node(msg.as_bytes(), FONT_BODY, fs, c, true);
        self.node(i).line_height = 1.4;
    }

    /// Attaches a keyboard focus ring to node i (alpha animated by caller).
    pub(crate) fn focus_ring(&mut self, i: i32, a: f32) {
        if a <= 0.01 {
            return;
        }
        let n = self.node(i);
        n.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let (r, rad) = (ui.nodes[k].rect, ui.nodes[k].radius);
            ui.draw_focus_ring(r, rad, a);
        }));
        n.flags |= NF_PAINT_AFTER;
    }

    // ---- text ----

    pub fn text_ex(&mut self, text: &str, o: &TextOpts) {
        let size = if o.size > 0.0 {
            o.size
        } else {
            self.theme.text_body
        };
        let c = if o.color.is_set() {
            self.color_of(o.color)
        } else {
            self.c(Token::Foreground)
        };
        let fs = self.fsz(size);
        let i = self.text_node(text.as_bytes(), o.font, fs, c, !o.nowrap);
        let node_count = self.nodes.len() as u32;
        {
            let n = self.node(i);
            n.text_align = o.align as u8;
            if o.tabular {
                n.flags |= NF_TABULAR;
            }
            if o.line_height > 0.0 {
                n.line_height = o.line_height;
            }
            if o.width.kind != SizeKind::Fit {
                n.w = o.width;
            }
            if o.align != TextAlign::Left && o.width.kind == SizeKind::Fit {
                n.self_align = Align::Stretch as u8;
            }
        }
        if o.nowrap && !text.is_empty() {
            let tid = self.make_id(text) ^ node_count.wrapping_mul(2654435761);
            self.node(i).id = tid;
            let pr = self.prev_rect(tid);
            if pr.w > 0.0 && !self.mdown[0] && rect_contains(pr, self.mx, self.my) {
                let (f, s) = (
                    self.nodes[i as usize].font,
                    self.nodes[i as usize].font_size,
                );
                let tw = self.text_width(f, s, text.as_bytes(), o.tabular);
                if tw > pr.w + 0.5 {
                    self.tooltip_passive(tid, text);
                }
            }
        }
    }

    pub fn text(&mut self, text: &str) {
        self.text_ex(text, &TextOpts::default());
    }

    /// Heading level 1..4.
    pub fn heading(&mut self, text: &str, level: i32) {
        let level = level.clamp(1, 4);
        let size = self.theme.heading[level as usize - 1];
        let f = if size >= 26.0 {
            FONT_DISPLAY
        } else {
            FONT_MEDIUM
        };
        let fs = self.fsz(size);
        let fg = self.c(Token::Foreground);
        let i = self.text_node(text.as_bytes(), f, fs, fg, true);
        self.node(i).line_height = if size >= 26.0 { 1.15 } else { 1.3 };
    }

    /// Medium weight.
    pub fn label(&mut self, text: &str) {
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        let i = self.text_node(
            &text.as_bytes()[..display_len(text)],
            FONT_MEDIUM,
            fs,
            fg,
            true,
        );
        self.node(i).line_height = 1.35;
    }

    pub fn secondary(&mut self, text: &str) {
        let fs = self.fsz(self.theme.text_body);
        let c = self.c(Token::TextSecondary);
        self.text_node(text.as_bytes(), FONT_BODY, fs, c, true);
    }

    /// Small, muted.
    pub fn muted(&mut self, text: &str) {
        let fs = self.fsz(self.theme.text_sm);
        let c = self.c(Token::TextMuted);
        self.text_node(text.as_bytes(), FONT_BODY, fs, c, true);
    }

    /// Inline code.
    pub fn code(&mut self, text: &str) {
        let pt = self.tune(self.theme.pads.inline_code, Pad::NONE, None);
        let b = Boxed {
            pad_x: pt.side(6.0, 1),
            pad_y: pt.side(2.0, 0),
            radius: 6.0,
            bg: self.c(Token::Active),
            ..Default::default()
        };
        let i = self.node_new(0);
        self.apply_box(i, &b);
        self.node(i).self_align = ALIGN_NOSTRETCH;
        self.open(i);
        let fs = self.fsz(self.theme.text_sm);
        let fg = self.c(Token::Foreground);
        let t = self.text_node(text.as_bytes(), FONT_MONO, fs, fg, false);
        self.node(t).line_height = 1.4;
        self.close();
    }

    /// Keyboard keycaps, e.g. "Ctrl K".
    pub fn kbd(&mut self, keys: &str) {
        let row = self.node_new(0);
        {
            let r = self.node(row);
            r.dir = Dir::Row as u8;
            r.gap = 3.0;
            r.self_align = ALIGN_NOSTRETCH;
        }
        self.open(row);
        for k in keys.split(' ').filter(|k| !k.is_empty()) {
            let cap = self.node_new(0);
            let (surf, edge) = (self.c(Token::Surface), self.quiet_edge(0.35));
            {
                let pt = self.tune(self.theme.pads.kbd, Pad::NONE, None);
                let c = self.node(cap);
                c.min_w = 20.0;
                c.pad[1] = 5.0;
                c.pad[3] = 5.0;
                pt.apply(&mut c.pad);
                c.h = px(20.0);
                c.radius = corners(5.0);
                c.bg = surf;
                c.border = 1.0;
                c.border_color = edge;
                c.align = Align::Center as u8;
                c.justify = Justify::Center as u8;
                c.dir = Dir::Row as u8;
            }
            self.open(cap);
            let fs = self.fsz(self.theme.text_xs);
            let col = self.c(Token::TextSecondary);
            let t = self.text_node(k.as_bytes(), FONT_MEDIUM, fs, col, false);
            self.node(t).line_height = 1.2;
            self.close();
        }
        self.close();
    }

    fn underline_paint(i: i32, ui: &mut Ctx, hover: f32, color: Color) {
        if hover <= 0.01 {
            return;
        }
        let _ = i;
        let _ = ui;
        let _ = color;
    }

    pub fn link(&mut self, text: &str) -> bool {
        let id = self.make_id(text) ^ 0x11AC0009;
        let r = self.interact(id, IF_FOCUSABLE);
        let st = self.st::<BtnState>(id);
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        self.tween(
            &mut st.focus,
            if r.focus_visible { 1.0 } else { 0.0 },
            T_FOCUS,
        );
        let fs = self.fsz(self.theme.text_body);
        let col = mix(
            self.c(Token::AccentStrong),
            self.c(Token::Foreground),
            if self.accent == Accent::Neutral {
                1.0
            } else {
                0.0
            },
        );
        let i = self.text_node(
            &text.as_bytes()[..display_len(text)],
            FONT_MEDIUM,
            fs,
            col,
            false,
        );
        {
            let n = self.node(i);
            n.id = id;
            n.self_align = ALIGN_NOSTRETCH;
            n.radius = corners(4.0);
        }
        self.mark_interactive(i, IF_FOCUSABLE);
        let hover = st.hover;
        let color = self.nodes[i as usize].text_color;
        self.set_underline(i, hover, color);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.last_id = id;
        r.clicked
    }

    fn set_underline(&mut self, i: i32, hover: f32, color: Color) {
        let n = self.node(i);
        n.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            if hover <= 0.01 {
                return;
            }
            let n = &ui.nodes[k];
            let r = Rect {
                x: n.rect.x + n.pad[3],
                y: n.rect.y + n.rect.h * 0.5 + n.rect.h * 0.32,
                w: (n.rect.w - n.pad[1] - n.pad[3]) * hover,
                h: 1.0,
            };
            ui.draw_rect(r, corners(0.0), color);
        }));
        n.flags |= NF_PAINT_AFTER;
        let _ = Self::underline_paint;
    }

    pub fn icon(&mut self, icon: &str, size: f32, color: Color) {
        let c = if color.is_set() {
            self.color_of(color)
        } else {
            self.c(Token::Foreground)
        };
        self.icon_node(icon, if size > 0.0 { size } else { 16.0 }, c);
    }

    // ---- buttons ----

    pub(crate) fn quiet_edge(&self, hover: f32) -> Color {
        mix(
            self.c(Token::Border),
            self.c(Token::BorderStrong),
            0.35 + 0.65 * clampf(hover, 0.0, 1.0),
        )
    }
    pub(crate) fn control_edge(&self, hover: f32) -> Color {
        // halfway between the hairline border and the strong one, so fields are present but quiet
        let base = mix(self.c(Token::BorderStrong), self.c(Token::Border), 0.5);
        mix(
            base,
            self.c(Token::BorderStrong),
            0.7 * clampf(hover, 0.0, 1.0),
        )
    }
    pub(crate) fn edge_on(&self) -> Color {
        if self.accent == Accent::Neutral {
            mix(
                self.c(Token::TextSecondary),
                self.c(Token::BorderStrong),
                0.4,
            )
        } else {
            self.c(Token::Accent)
        }
    }

    pub(crate) fn button_colors(&self, v: ButtonVariant, selected: bool) -> BtnColors {
        let clear = rgba(0, 0, 0, 0);
        let fg = self.c(Token::Foreground);
        let mut c = BtnColors {
            border: clear,
            border_hover: clear,
            ..Default::default()
        };
        match v {
            ButtonVariant::Primary => {
                let mut a = self.c(Token::Accent);
                if self.accent == Accent::Neutral {
                    a = self.c(Token::ControlOn);
                }
                c.bg = a;
                c.bg_hover = mix(a, self.c(Token::Background), 0.14);
                c.bg_press = mix(a, self.c(Token::Background), 0.06);
                c.fg = if self.accent == Accent::Neutral {
                    self.c(Token::ControlGlyph)
                } else {
                    self.c(Token::AccentForeground)
                };
            }
            ButtonVariant::Danger => {
                let d = self.c(Token::Danger);
                c.bg = d;
                c.bg_hover = mix(d, self.c(Token::Background), 0.12);
                c.bg_press = mix(d, self.c(Token::Background), 0.05);
                c.fg = if self.mode == ThemeMode::Dark {
                    rgba(26, 10, 12, 255)
                } else {
                    rgba(255, 255, 255, 255)
                };
            }
            ButtonVariant::Outline => {
                c.bg = clear;
                c.bg_hover = self.c(Token::Hover);
                c.bg_press = self.c(Token::Active);
                c.fg = fg;
                c.border = self.quiet_edge(0.0);
                c.border_hover = self.quiet_edge(1.0);
            }
            ButtonVariant::Ghost => {
                c.bg = if selected {
                    self.c(Token::Active)
                } else {
                    clear
                };
                c.bg_hover = if selected {
                    self.c(Token::Active)
                } else {
                    self.c(Token::Hover)
                };
                c.bg_press = self.c(Token::Active);
                c.fg = fg;
            }
            ButtonVariant::Link => {
                c.bg = clear;
                c.bg_hover = clear;
                c.bg_press = clear;
                c.fg = if self.accent == Accent::Neutral {
                    fg
                } else {
                    self.c(Token::AccentStrong)
                };
            }
            _ => {
                let base = self.c(Token::Active);
                c.bg = if selected {
                    mix(base, fg, 0.10)
                } else {
                    alpha(fg, 0.065)
                };
                c.bg_hover = alpha(fg, 0.10);
                c.bg_press = alpha(fg, 0.13);
                c.fg = fg;
            }
        }
        c
    }

    pub(crate) fn set_sheen(&mut self, i: i32, k: Option<f32>) {
        self.node(i).paint = Some(Rc::new(move |ui: &mut Ctx, j: usize| {
            let (r, rad) = (ui.nodes[j].rect, ui.nodes[j].radius);
            ui.draw_sheen(r, rad, k.unwrap_or(1.0));
        }));
    }

    pub(crate) fn spinner_node(&mut self, size: f32, c: Color) {
        let i = self.leaf(0, px(size), px(size));
        let n = self.node(i);
        n.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let nr = ui.nodes[k].rect;
            let r = fmin(nr.w, nr.h) * 0.5;
            let ctr = vec2(nr.x + nr.w * 0.5, nr.y + nr.h * 0.5);
            ui.draw_spinner(ctr, r - 1.0, fmax(1.5, r * 0.22), c);
        }));
        n.self_align = Align::Center as u8;
    }

    /// Icons that change animate: the old one shrinks and fades while the new one scales in.
    pub(crate) fn icon_swap(&mut self, sid: Id, icon: &str, size: f32, c: Color) {
        let st = self.st::<SwapState>(sid);
        let cur7 = truncate_bytes(icon, 7);
        if st.cur != cur7 {
            if !st.cur.is_empty() {
                st.prev = st.cur.clone();
                st.t = 0.0;
            } else {
                st.t = 1.0;
            }
            st.cur = cur7;
        }
        self.tween(&mut st.t, 1.0, 0.2);
        if st.t >= 1.0 || st.prev.is_empty() {
            self.icon_node(icon, size, c);
            return;
        }
        let bx = self.leaf(0, px(size), px(size));
        {
            let b = self.node(bx);
            b.dir = Dir::Stack as u8;
            b.align = Align::Center as u8;
            b.justify = Justify::Center as u8;
            b.self_align = Align::Center as u8;
        }
        let t = st.t;
        self.open(bx);
        let prev = st.prev.clone();
        self.icon_node(&prev, size, c);
        let last = self.nodes.len() - 1;
        self.nodes[last].opacity = fmax(0.001, 1.0 - t * 1.6);
        self.nodes[last].scale = 1.0 - 0.45 * t;
        self.icon_node(icon, size, c);
        let last = self.nodes.len() - 1;
        self.nodes[last].opacity = fmax(0.001, t);
        self.nodes[last].scale = 0.55 + 0.45 * t;
        self.close();
    }

    /// Stable id from the parent and child index.
    pub(crate) fn position_id(&self, salt: u32) -> Id {
        let par = self.current();
        let key = if par >= 0 {
            [
                self.nodes[par as usize].id,
                self.nodes[par as usize].child_count as u32,
            ]
        } else {
            [0, 0]
        };
        hash_u32s(&key, salt)
    }

    fn button_impl(
        &mut self,
        label: Option<&str>,
        icon_only: Option<&str>,
        o: &ButtonOpts,
    ) -> bool {
        let mut id = self.make_id(if let Some(ic) = icon_only {
            o.tooltip.unwrap_or(ic)
        } else {
            label.unwrap_or("")
        });
        if let (Some(ic), Some(_)) = (icon_only, o.tooltip) {
            id = hash_str(ic, id);
        }
        let disabled = o.disabled || self.is_disabled();
        self.push_disabled(disabled);
        let r = self.interact(id, IF_FOCUSABLE);
        self.pop_disabled();
        let st = self.st::<BtnState>(id);
        if st.press.x == 0.0 {
            st.press.x = 1.0;
        }
        let mut v = o.variant;
        if v == ButtonVariant::Default {
            v = if icon_only.is_some() || self.button_group_depth > 0 {
                ButtonVariant::Ghost
            } else {
                ButtonVariant::Secondary
            };
        }
        let mut col = self.button_colors(v, o.selected);
        if (o.color.r | o.color.g | o.color.b | o.color.a) != 0 {
            col.fg = self.color_of(o.color);
        }
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        self.tween(
            &mut st.focus,
            if r.focus_visible { 1.0 } else { 0.0 },
            T_FOCUS,
        );
        self.spring(
            &mut st.press,
            if r.pressed { PRESS } else { 1.0 },
            SPRING_SNAPPY,
        );

        let h = self.control_height_for(o.size, o.density, o.control_height);
        let fs = match o.size {
            ControlSize::Sm => self.theme.text_sm,
            ControlSize::Lg => self.theme.text_lg - 1.0,
            ControlSize::Md => self.theme.text_body,
        };
        let icon_size = match o.size {
            ControlSize::Sm => 14.0,
            ControlSize::Lg => 18.0,
            ControlSize::Md => 16.0,
        };
        let mut pad = match o.size {
            ControlSize::Sm => 11.0,
            ControlSize::Lg => 18.0,
            ControlSize::Md => 14.0,
        };
        if v == ButtonVariant::Link {
            pad = 2.0;
        }
        let swap_id = id ^ 0x1C05A9;
        let i = self.node_new(id);
        let rad = fmin(self.theme.radius_control, h * 0.5);
        let mut bg = mix(col.bg, col.bg_hover, st.hover);
        if r.pressed {
            bg = col.bg_press;
        }
        let bcol = mix(col.border, col.border_hover, st.hover);
        let border_override = if o.border_color.is_set() {
            Some(self.color_of(o.border_color))
        } else {
            None
        };
        let icon_c = if o.icon_color.is_set() {
            self.color_of(o.icon_color)
        } else {
            col.fg
        };
        {
            let pt = self.tune(self.theme.pads.button, o.padding, o.density);
            let n = self.node(i);
            n.dir = Dir::Row as u8;
            n.align = Align::Center as u8;
            n.justify = Justify::Center as u8;
            n.gap = 6.0;
            n.h = px(h);
            if icon_only.is_some() {
                n.w = px(h);
            } else {
                n.pad[1] = pad;
                n.pad[3] = pad;
                pt.apply(&mut n.pad);
            }
            if o.full_width {
                n.w = FILL;
                n.self_align = Align::Stretch as u8;
            } else if o.width.kind != SizeKind::Fit {
                n.w = o.width;
            } else {
                n.self_align = ALIGN_NOSTRETCH;
            }
            n.radius = corners(rad);
            n.bg = bg;
            if col.border.a != 0 {
                n.border = 1.0;
                n.border_color = bcol;
            }
            if let Some(bc) = border_override {
                n.border = 1.0;
                n.border_color = bc;
            }
            n.scale = st.press.x;
            n.opacity = if disabled { DISABLED } else { 1.0 };
        }
        if !disabled && (v == ButtonVariant::Primary || v == ButtonVariant::Danger) {
            self.set_sheen(i, Some(if r.pressed { 0.2 } else { 0.55 }));
        }
        self.mark_interactive(i, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        if disabled && self.hot == id {
            self.set_cursor(Cursor::NotAllowed);
        }
        self.open(i);
        let icon = icon_only.or(o.icon);
        if o.loading {
            self.spinner_node(icon_size - 2.0, col.fg);
        } else if let Some(ic) = icon {
            self.icon_swap(swap_id, ic, icon_size, icon_c);
        }
        if icon_only.is_none() {
            if let Some(l) = label.filter(|l| display_len(l) > 0) {
                let f = self.fsz(fs);
                self.label_text(l, FONT_MEDIUM, f, col.fg);
            }
            if let Some(ir) = o.icon_right {
                let irc = if o.icon_right_color.is_set() {
                    self.color_of(o.icon_right_color)
                } else {
                    icon_c
                };
                self.icon_node(ir, icon_size, irc);
            }
        }
        self.close();
        if v == ButtonVariant::Link {
            self.set_underline(i, st.hover, col.fg);
        } else {
            self.focus_ring(i, st.focus);
        }
        self.last_id = id;
        self.last_node = i;
        if let Some(tip) = o.tooltip {
            match o.shortcut {
                Some(sc) => {
                    let s = format!("{}  \u{b7}  {}", tip, sc);
                    self.tooltip(&s);
                }
                None => self.tooltip(tip),
            }
        }
        r.clicked && !o.loading && !disabled
    }

    pub fn button(&mut self, label: &str, o: ButtonOpts) -> bool {
        self.button_impl(Some(label), None, &o)
    }

    /// Square button with only an icon. Give it a tooltip so it has a name.
    pub fn icon_button(&mut self, icon: &str, o: ButtonOpts) -> bool {
        self.button_impl(None, Some(icon), &o)
    }

    // ---- badges and avatars ----

    pub fn badge(&mut self, text: &str, o: BadgeOpts) {
        let tone = self.tone_color(o.tone);
        let neutral = o.tone == Tone::Neutral;
        let h = match o.size {
            ControlSize::Sm => 20.0,
            ControlSize::Lg => 26.0,
            ControlSize::Md => 22.0,
        };
        let dark = self.mode == ThemeMode::Dark;
        let (bg, fg);
        if o.solid {
            bg = if neutral {
                self.c(Token::Foreground)
            } else {
                tone
            };
            fg = if neutral {
                self.c(Token::Background)
            } else if dark {
                rgba(20, 20, 22, 255)
            } else {
                rgba(255, 255, 255, 255)
            };
        } else {
            let surf = self.c(Token::Surface);
            bg = if neutral {
                self.c(Token::Active)
            } else {
                mix(surf, tone, if dark { 0.18 } else { 0.12 })
            };
            fg = if neutral {
                self.c(Token::TextSecondary)
            } else {
                legible(
                    mix(
                        self.c(Token::Foreground),
                        tone,
                        if dark { 0.80 } else { 0.88 },
                    ),
                    bg,
                    4.5,
                )
            };
        }
        let i = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.badge, o.padding, o.density);
            let n = self.node(i);
            n.dir = Dir::Row as u8;
            n.align = Align::Center as u8;
            n.gap = 5.0;
            n.h = px(h);
            let p = if o.size == ControlSize::Sm { 7.0 } else { 8.0 };
            n.pad[1] = p;
            n.pad[3] = p;
            pt.apply(&mut n.pad);
            n.radius = corners(if o.size == ControlSize::Sm { 5.0 } else { 6.0 });
            n.self_align = ALIGN_NOSTRETCH;
            n.bg = bg;
        }
        self.open(i);
        if o.dot {
            let d = self.leaf(0, px(6.0), px(6.0));
            let dc = if o.solid {
                fg
            } else if neutral {
                self.c(Token::TextMuted)
            } else {
                tone
            };
            self.node(d).bg = dc;
            self.node(d).radius = corners(3.0);
        }
        if let Some(ic) = o.icon {
            self.icon_node(ic, 12.0, fg);
        }
        let fs = self.fsz(self.theme.text_sm);
        let t = self.text_node(text.as_bytes(), FONT_MEDIUM, fs, fg, false);
        self.node(t).line_height = 1.2;
        self.close();
    }

    fn name_tone(&self, name: &str) -> Color {
        let t = &self.theme;
        let fourth = if self.mode == ThemeMode::Dark {
            mix(t.tone_sky, t.tone_violet, 0.5)
        } else {
            t.tone_amber
        };
        let tones = [
            t.tone_sky,
            t.tone_violet,
            t.tone_teal,
            fourth,
            t.tone_rose,
            t.tone_green,
            t.tone_orchid,
        ];
        tones[(hash_str(name, 7) % 7) as usize]
    }

    pub fn avatar(&mut self, name: &str, o: AvatarOpts) {
        let size = if o.size > 0.0 { o.size } else { 32.0 };
        let tone = self.name_tone(name);
        let dark = self.mode == ThemeMode::Dark;
        let surf = self.c(Token::Surface);
        let i = self.node_new(0);
        {
            let n = self.node(i);
            n.w = px(size);
            n.h = px(size);
            n.dir = Dir::Stack as u8;
            n.align = Align::Center as u8;
            n.justify = Justify::Center as u8;
            n.radius = corners(if o.square { size * 0.28 } else { size * 0.5 });
            n.self_align = Align::Center as u8;
        }
        if o.image != 0 {
            let tex = o.image;
            self.node(i).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let (r, rad) = (ui.nodes[k].rect, ui.nodes[k].radius);
                ui.draw_image(
                    tex,
                    r,
                    rect(0.0, 0.0, 1.0, 1.0),
                    rad,
                    rgba(255, 255, 255, 255),
                );
            }));
        } else {
            let bg = if dark {
                shade(tone, 0.35, 0.6)
            } else {
                mix(surf, tone, 0.16)
            };
            let bc = if dark {
                shade(tone, 0.45, 0.6)
            } else {
                alpha(tone, 0.28)
            };
            let n = self.node(i);
            n.bg = bg;
            n.border = 1.0;
            n.border_color = bc;
        }
        self.open(i);
        if o.image == 0 {
            let ini = initials(name);
            let c = if dark {
                shade(tone, 0.88, 0.7)
            } else {
                mix(self.c(Token::Foreground), tone, 0.78)
            };
            let t = self.text_node(&ini, FONT_MEDIUM, size * 0.38, c, false);
            self.node(t).line_height = 1.0;
        }
        if let Some(status) = o.status {
            let sc = match status {
                "online" => self.c(Token::Success),
                "busy" => self.c(Token::Danger),
                "away" => self.c(Token::Warning),
                _ => self.c(Token::TextMuted),
            };
            let ds = fmax(8.0, size * 0.28);
            let dot = self.absolute(0, size - ds + 1.0, size - ds + 1.0, ds, ds);
            let n = self.node(dot);
            n.bg = sc;
            n.radius = corners(ds * 0.5);
            n.border = 2.0;
            n.border_color = surf;
        }
        self.close();
    }

    pub fn avatar_group(&mut self, names: &[&str], max_visible: i32, size: f32) {
        let size = if size <= 0.0 { 32.0 } else { size };
        let max_visible = if max_visible <= 0 { 4 } else { max_visible };
        let count = names.len() as i32;
        let shown = count.min(max_visible);
        let extra = count - shown;
        let overlap = size * 0.16;
        let slots = shown + if extra > 0 { 1 } else { 0 };
        let total_w = slots as f32 * size - (slots - 1) as f32 * overlap;
        let row = self.node_new(0);
        {
            let r = self.node(row);
            r.w = px(total_w);
            r.h = px(size);
            r.self_align = ALIGN_NOSTRETCH;
        }
        self.open(row);
        for k in 0..slots {
            let x = k as f32 * (size - overlap);
            let ring = self.absolute(0, x - 2.0, -2.0, size + 4.0, size + 4.0);
            let surf = self.c(Token::Surface);
            {
                let rn = self.node(ring);
                rn.bg = surf;
                rn.radius = corners(size * 0.5 + 2.0);
                rn.dir = Dir::Stack as u8;
                rn.align = Align::Center as u8;
                rn.justify = Justify::Center as u8;
            }
            self.open(ring);
            if k < shown {
                self.avatar(
                    names[k as usize],
                    AvatarOpts {
                        size,
                        ..Default::default()
                    },
                );
            } else {
                let b = self.node_new(0);
                let sm = self.c(Token::SurfaceMuted);
                {
                    let bn = self.node(b);
                    bn.w = px(size);
                    bn.h = px(size);
                    bn.radius = corners(size * 0.5);
                    bn.bg = sm;
                    bn.dir = Dir::Stack as u8;
                    bn.align = Align::Center as u8;
                    bn.justify = Justify::Center as u8;
                }
                self.open(b);
                let s = format!("+{}", extra);
                let c = self.c(Token::TextSecondary);
                let t = self.text_node(s.as_bytes(), FONT_MEDIUM, size * 0.36, c, false);
                self.node(t).line_height = 1.0;
                self.close();
            }
            self.close();
        }
        self.close();
    }

    // ---- cards ----

    pub fn card_begin(&mut self, o: &CardOpts) -> bool {
        #[derive(Default)]
        struct CardState {
            hover: f32,
            _sel: f32,
            lift: Spring,
        }
        let mut id = o.id.map(|s| self.make_id(s)).unwrap_or(0);
        let mut clicked = false;
        let mut hover = 0.0;
        let mut lift = 0.0;
        let mut r = Interact::default();
        if o.hoverable {
            if id == 0 {
                id = hash_str("card", (self.nodes.len() as u32).wrapping_mul(2654435761));
            }
            r = self.interact(id, IF_FOCUSABLE);
            let st = self.st::<CardState>(id);
            self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
            self.spring(
                &mut st.lift,
                if r.hovered && !o.flat_hover {
                    -2.0
                } else {
                    0.0
                },
                SPRING_SMOOTH,
            );
            hover = st.hover;
            lift = st.lift.x;
            clicked = r.clicked;
        }
        let i = self.node_new(id);
        let rs = self.theme.radius_surface;
        let (sm, surf, acc, bc) = (
            self.c(Token::SurfaceMuted),
            self.c(Token::Surface),
            self.c(Token::Accent),
            mix(self.c(Token::Border), self.c(Token::BorderStrong), hover),
        );
        {
            let pt = self.tune(self.theme.pads.card, o.padding, o.density);
            let n = self.node(i);
            let pad = if o.pad > 0.0 { o.pad } else { 24.0 };
            let pxv = if o.pad_x > 0.0 { o.pad_x } else { pad };
            let pyv = if o.pad_y > 0.0 { o.pad_y } else { pad };
            n.pad = [pyv, pxv, pyv, pxv];
            pt.apply(&mut n.pad);
            n.gap = if o.gap > 0.0 { o.gap } else { 12.0 };
            n.dir = o.dir as u8;
            n.align = o.align as u8;
            n.w = o.width;
            n.h = o.height;
            if o.min_width > 0.0 {
                n.min_w = o.min_width;
            }
            if o.max_width > 0.0 {
                n.max_w = o.max_width;
            }
            if o.wrap && o.dir == Dir::Row {
                n.flags |= NF_ROW_WRAP;
            }
            n.radius = corners(rs);
            if o.muted {
                n.bg = sm;
            } else {
                n.bg = surf;
                n.border = 1.0;
                n.border_color = if o.selected { acc } else { bc };
            }
            if o.hoverable && !o.flat_hover {
                n.elevation = Elevation::Raised;
                n.elevation_alpha = hover;
                n.ty = lift;
            }
            if o.hoverable && o.flat_hover && hover > 0.01 {
                // an outline instead of a shadow: 3 px, accent at 12%
                n.paint = Some(std::rc::Rc::new(move |ui: &mut Ctx, k: usize| {
                    let (r, rad) = (ui.nodes[k].rect, ui.nodes[k].radius);
                    ui.draw_halo(r, rad, 0.12 * hover);
                }));
                n.flags |= NF_PAINT_AFTER;
            }
        }
        if o.hoverable {
            self.mark_interactive(i, IF_FOCUSABLE);
            if r.hovered {
                self.set_cursor(Cursor::Hand);
            }
        }
        self.open(i);
        if id != 0 {
            self.last_id = id;
        }
        clicked
    }

    pub fn card_end(&mut self) {
        self.close();
    }

    /// A bordered surface with generous padding. Returns true when clicked (hoverable).
    pub fn card(&mut self, o: CardOpts, f: impl FnOnce(&mut Ctx)) -> bool {
        let c = self.card_begin(&o);
        f(self);
        self.card_end();
        c
    }

    // ---- feedback ----

    pub fn spinner(&mut self, size: f32) {
        let c = self.c(Token::TextSecondary);
        self.spinner_node(if size > 0.0 { size } else { 20.0 }, c);
    }

    pub fn progress(&mut self, value: f32, o: ProgressOpts) {
        let mut id = self.make_id(o.label.unwrap_or("progress"));
        id = hash(&(self.nodes.len() as i32).to_le_bytes(), id);
        let shown = self.animate(id, clampf(value, 0.0, 1.0));
        let col = o.label.is_some() || o.show_value;
        if col {
            let c = self.node_new(0);
            self.node(c).gap = 8.0;
            self.node(c).w = o.width;
            self.open(c);
            let row = self.node_new(0);
            self.node(row).dir = Dir::Row as u8;
            self.open(row);
            if let Some(l) = o.label {
                let fs = self.fsz(self.theme.text_body);
                let fg = self.c(Token::Foreground);
                self.label_text(l, FONT_MEDIUM, fs, fg);
            }
            self.spacer();
            if o.show_value && !o.indeterminate {
                let s = format!("{}%", (value * 100.0 + 0.5) as i32);
                let fs = self.fsz(self.theme.text_body);
                let c2 = self.c(Token::TextSecondary);
                let t = self.text_node(s.as_bytes(), FONT_BODY, fs, c2, false);
                self.node(t).flags |= NF_TABULAR;
                self.node(t).line_height = 1.3;
            }
            self.close();
        }
        let h = if o.height > 0.0 { o.height } else { 6.0 };
        let w = if col {
            FILL
        } else if o.width.kind != SizeKind::Fit {
            o.width
        } else {
            FILL
        };
        let i = self.leaf(0, w, px(h));
        self.node(i).self_align = if !col && o.width.kind != SizeKind::Fit {
            ALIGN_NOSTRETCH
        } else {
            Align::Stretch as u8
        };
        let indeterminate = o.indeterminate;
        let time = self.time;
        let track = self.c(Token::ControlTrack);
        let fill = if o.tone != Tone::Neutral {
            self.tone_color(o.tone)
        } else {
            self.c(Token::ControlOn)
        };
        self.node(i).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let r = ui.nodes[k].rect;
            let rad = r.h * 0.5;
            ui.draw_rect(r, corners(rad), track);
            if indeterminate {
                let t = ((time * 0.75) % 1.0) as f32;
                let w = r.w * 0.35;
                let x = r.x - w + (r.w + w) * (t * t * (3.0 - 2.0 * t));
                ui.push_clip(r);
                ui.draw_rect(rect(x, r.y, w, r.h), corners(rad), fill);
                ui.pop_clip();
                ui.animating = true;
            } else if shown > 0.0 {
                let f = rect(r.x, r.y, fmax(r.h, r.w * clampf(shown, 0.0, 1.0)), r.h);
                ui.draw_rect(f, corners(rad), fill);
            }
        }));
        if col {
            self.close();
        }
    }

    pub fn skeleton(&mut self, width: Size, height: f32) {
        let hh = if height > 0.0 { height } else { 14.0 };
        let i = self.leaf(
            0,
            if width.kind == SizeKind::Fit {
                FILL
            } else {
                width
            },
            px(hh),
        );
        self.node(i).radius = corners(fmin(8.0, hh * 0.5));
        if width.kind != SizeKind::Fit && width.kind != SizeKind::Grow {
            self.node(i).self_align = ALIGN_NOSTRETCH;
        }
        let time = self.time;
        let base = self.c(Token::Active);
        let shine = alpha(
            self.c(Token::Foreground),
            if self.mode == ThemeMode::Dark {
                0.06
            } else {
                0.05
            },
        );
        self.node(i).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let (r, rad) = (ui.nodes[k].rect, ui.nodes[k].radius);
            ui.draw_rect(r, rad, base);
            if ui.theme.motion > 0.0 {
                let t = ((time / 1.6) % 1.0) as f32;
                let w = fmax(80.0, r.w * 0.4);
                let x = r.x - w + (r.w + 2.0 * w) * t;
                ui.push_clip(r);
                let mut clear = shine;
                clear.a = 0;
                let xs = [x, x + w * 0.5, x + w];
                let cs = [clear, shine, clear];
                let mut v = [CVert::default(); 6];
                for k in 0..3 {
                    v[k * 2] = CVert {
                        x: xs[k],
                        y: r.y,
                        c: cs[k],
                    };
                    v[k * 2 + 1] = CVert {
                        x: xs[k],
                        y: r.y + r.h,
                        c: cs[k],
                    };
                }
                ui.draw_triangles(&v, &[0, 2, 3, 0, 3, 1, 2, 4, 5, 2, 5, 3]);
                ui.pop_clip();
                ui.animating = true;
            }
        }));
    }

    /// Returns false once dismissed.
    pub fn alert(&mut self, title: &str, o: AlertOpts) -> bool {
        #[derive(Default)]
        struct AlertState {
            dismissed: bool,
        }
        let id = self.make_id(title) ^ 0xA1E70010;
        let st = self.st::<AlertState>(id);
        if st.dismissed {
            return false;
        }
        let tone = if o.tone == Tone::Neutral {
            self.c(Token::TextSecondary)
        } else {
            self.tone_color(o.tone)
        };
        let icon = o.icon.unwrap_or(match o.tone {
            Tone::Success => icons::CIRCLE_CHECK,
            Tone::Warning => icons::TRIANGLE_ALERT,
            Tone::Danger => icons::CIRCLE_ALERT,
            _ => icons::INFO,
        });
        let dark = self.mode == ThemeMode::Dark;
        let neutral = o.tone == Tone::Neutral;
        let bg = if neutral {
            self.c(Token::SurfaceMuted)
        } else {
            mix(self.c(Token::Surface), tone, if dark { 0.12 } else { 0.07 })
        };
        let bc = if neutral {
            self.c(Token::Border)
        } else {
            mix(self.c(Token::Border), tone, if dark { 0.2 } else { 0.12 })
        };
        let i = self.node_new(id);
        let rc = self.theme.radius_control;
        {
            let pt = self.tune(self.theme.pads.alert, o.padding, o.density);
            let n = self.node(i);
            n.dir = Dir::Row as u8;
            n.align = Align::Start as u8;
            n.gap = 12.0;
            n.pad = [14.0, 14.0, 14.0, 16.0];
            pt.apply(&mut n.pad);
            n.radius = corners(rc);
            n.bg = bg;
            n.border = 1.0;
            n.border_color = bc;
        }
        self.open(i);
        let ib = self.node_new(0);
        self.node(ib).pad[0] = 1.0;
        self.open(ib);
        self.icon_node(icon, 16.0, tone);
        self.close();
        let col = self.node_new(0);
        self.node(col).gap = 3.0;
        self.node(col).w = FILL;
        self.open(col);
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        let t = self.text_node(
            &title.as_bytes()[..display_len(title)],
            FONT_MEDIUM,
            fs,
            fg,
            true,
        );
        self.node(t).line_height = 1.4;
        if let Some(d) = o.description {
            let body = if neutral {
                self.c(Token::TextSecondary)
            } else {
                mix(
                    self.c(Token::TextSecondary),
                    tone,
                    if dark { 0.18 } else { 0.22 },
                )
            };
            self.text_node(d.as_bytes(), FONT_BODY, fs, body, true);
        }
        self.close();
        let mut keep = true;
        if o.dismissible {
            self.push_id(title);
            if self.icon_button(
                icons::X,
                ButtonOpts {
                    size: ControlSize::Sm,
                    tooltip: Some("Dismiss"),
                    ..Default::default()
                },
            ) {
                st.dismissed = true;
                keep = false;
            }
            self.pop_id();
            let ln = self.last_node;
            self.node(ln).h = px(24.0);
            self.node(ln).w = px(24.0);
        }
        self.close();
        keep
    }

    pub fn empty_state(&mut self, title: &str, o: EmptyOpts) -> bool {
        let i = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.empty_state, o.padding, o.density);
            let n = self.node(i);
            n.align = Align::Center as u8;
            n.gap = 6.0;
            n.pad = [40.0, 24.0, 40.0, 24.0];
            pt.apply(&mut n.pad);
            n.w = FILL;
        }
        self.open(i);
        if let Some(ic) = o.icon {
            let icn = self.node_new(0);
            {
                let n = self.node(icn);
                n.w = px(32.0);
                n.h = px(32.0);
                n.dir = Dir::Stack as u8;
                n.align = Align::Center as u8;
                n.justify = Justify::Center as u8;
            }
            self.open(icn);
            let m = self.c(Token::TextMuted);
            self.icon_node(ic, 28.0, m);
            self.close();
            self.gap(8.0);
        }
        let fs = self.fsz(self.theme.text_lg);
        let fg = self.c(Token::Foreground);
        let t = self.text_node(title.as_bytes(), FONT_MEDIUM, fs, fg, true);
        self.node(t).text_align = TextAlign::Center as u8;
        self.node(t).self_align = Align::Center as u8;
        if let Some(d) = o.description {
            let fs = self.fsz(self.theme.text_body);
            let c = self.c(Token::TextSecondary);
            let ds = self.text_node(d.as_bytes(), FONT_BODY, fs, c, true);
            let n = self.node(ds);
            n.text_align = TextAlign::Center as u8;
            n.max_w = 360.0;
            n.self_align = Align::Center as u8;
        }
        let mut clicked = false;
        if let Some(a) = o.action {
            self.gap(10.0);
            clicked = self.button(
                a,
                ButtonOpts {
                    variant: ButtonVariant::Primary,
                    icon: Some(icons::PLUS),
                    ..Default::default()
                },
            );
            let ln = self.last_node;
            self.node(ln).self_align = Align::Center as u8;
        }
        self.close();
        clicked
    }

    // ---- scroll areas ----

    pub(crate) fn scroll_begin_ex(&mut self, id: Id, b: &Boxed, horizontal: bool) -> i32 {
        let st = self.st::<ScrollState>(id);
        let pr = self.prev_rect(id);
        let max_y = fmax(0.0, st.content_h - st.view_h);
        let max_x = fmax(0.0, st.content_w - st.view_w);
        if self.scroll_target == id && (self.scroll_dy != 0.0 || self.scroll_dx != 0.0) {
            let line = 44.0;
            let (mut dy, mut dx) = (self.scroll_dy, self.scroll_dx);
            if (self.mods & MOD_SHIFT) != 0 && horizontal && dx == 0.0 {
                dx = dy;
                dy = 0.0;
            }
            if max_y > 0.0 {
                st.ty -= dy * line;
            }
            if horizontal && max_x > 0.0 {
                st.tx -= dx * line;
            }
            st.last_activity = self.time;
            self.scroll_dy = 0.0;
            self.scroll_dx = 0.0;
        }
        let bar_id = id ^ 0x5C5C5C5C;
        let br = self.interact(bar_id, IF_DRAG | IF_KEEP_FOCUS);
        st.hover_bar = br.hovered;
        if max_y > 0.0 && pr.h > 0.0 {
            let thumb_h = fmax(28.0, pr.h * pr.h / st.content_h);
            let track = pr.h - thumb_h - 6.0;
            let thumb_y = pr.y
                + 3.0
                + if max_y > 0.0 {
                    st.y / max_y * track
                } else {
                    0.0
                };
            if br.pressed && self.mpressed[0] {
                st.drag_y = true;
                st.drag_grab = if self.my >= thumb_y && self.my <= thumb_y + thumb_h {
                    self.my - thumb_y
                } else {
                    thumb_h * 0.5
                };
            }
            if st.drag_y && self.mdown[0] {
                let ny = (self.my - pr.y - 3.0 - st.drag_grab)
                    / (if track > 1.0 { track } else { 1.0 })
                    * max_y;
                st.y = clampf(ny, 0.0, max_y);
                st.ty = st.y;
                st.last_activity = self.time;
            }
        }
        if !self.mdown[0] {
            st.drag_y = false;
        }
        st.ty = clampf(st.ty, 0.0, max_y);
        st.tx = clampf(st.tx, 0.0, max_x);
        self.tween(&mut st.y, st.ty, 0.14);
        self.tween(&mut st.x, st.tx, 0.14);
        if (st.y - st.ty).abs() < 0.25 {
            st.y = st.ty;
        }
        if (st.x - st.tx).abs() < 0.25 {
            st.x = st.tx;
        }
        let recent = st.last_activity > 0.0 && self.time - st.last_activity < 0.9;
        let show = recent || st.hover_bar || st.drag_y;
        if recent {
            let w = (0.9 - (self.time - st.last_activity)) as f32 + 0.01;
            self.wakeup_after(w);
        }
        self.tween(
            &mut st.bar_t,
            if show { 1.0 } else { 0.0 },
            if show { 0.12 } else { 0.3 },
        );
        let i = self.node_new(id);
        self.apply_box(i, b);
        let s = self.scale;
        let n = self.node(i);
        n.flags |= NF_SCROLL_Y | if horizontal { NF_SCROLL_X } else { 0 };
        n.scroll_y = (st.y * s).round() / s;
        n.scroll_x = (st.x * s).round() / s;
        self.open(i);
        i
    }

    pub(crate) fn scroll_end_ex(&mut self) {
        self.close();
    }

    pub(crate) fn paint_scrollbars(&mut self, i: usize, clip: Rect) {
        let id = self.nodes[i].id;
        let st = *self.st::<ScrollState>(id);
        let r = self.nodes[i].rect;
        let max_y = st.content_h - r.h;
        if st.fade.a > 0 && max_y > 0.5 {
            let fh = fmin(36.0, r.h * 0.2);
            let top = clampf(st.y / fh, 0.0, 1.0);
            let bot = clampf((max_y - st.y) / fh, 0.0, 1.0);
            let mut clear = st.fade;
            clear.a = 0;
            let rc = self.nodes[i].radius;
            if top > 0.0 {
                self.draw_rect_gradient(
                    rect(r.x, r.y, r.w, fh),
                    Corners {
                        tl: rc.tl,
                        tr: rc.tr,
                        br: 0.0,
                        bl: 0.0,
                    },
                    alpha(st.fade, top),
                    clear,
                );
            }
            if bot > 0.0 {
                self.draw_rect_gradient(
                    rect(r.x, r.y + r.h - fh, r.w, fh),
                    Corners {
                        tl: 0.0,
                        tr: 0.0,
                        br: rc.br,
                        bl: rc.bl,
                    },
                    clear,
                    alpha(st.fade, bot),
                );
            }
        }
        let max_x = st.content_w - r.w;
        let flags = self.nodes[i].flags;
        if st.fade.a > 0 && max_x > 0.5 && flags & NF_SCROLL_X != 0 {
            let (mut in_top, mut in_bot) = (0.0f32, 0.0f32);
            let mut a = self.nodes[i].parent;
            while a >= 0 {
                let an = &self.nodes[a as usize];
                if an.flags & NF_CLIP == 0
                    || an.radius.bl + an.radius.br + an.radius.tl + an.radius.tr <= 0.0
                {
                    a = an.parent;
                    continue;
                }
                if (an.rect.y + an.rect.h - (r.y + r.h)).abs() < 2.0 {
                    in_bot = fmax(an.radius.bl, an.radius.br);
                }
                if (an.rect.y - r.y).abs() < 2.0 {
                    in_top = fmax(an.radius.tl, an.radius.tr);
                }
                break;
            }
            let (mut fy0, mut fy1) = (r.y + in_top, r.y + r.h - in_bot);
            if fy1 <= fy0 {
                fy0 = r.y;
                fy1 = r.y + r.h;
            }
            let fw = fmin(36.0, r.w * 0.15);
            let lt = clampf(st.x / fw, 0.0, 1.0);
            let rt = clampf((max_x - st.x) / fw, 0.0, 1.0);
            let mut clear = st.fade;
            clear.a = 0;
            for side in 0..2 {
                let k = if side == 1 { rt } else { lt };
                if k <= 0.0 {
                    continue;
                }
                const S: usize = 6;
                let mut v = [CVert::default(); (S + 1) * 2];
                let mut idx = [0u32; S * 6];
                for q in 0..=S {
                    let u = q as f32 / S as f32;
                    let av = 1.0 - u * u * (3.0 - 2.0 * u);
                    let mut x = if side == 1 {
                        r.x + r.w - u * fw
                    } else {
                        r.x + u * fw
                    };
                    if q == 0 {
                        x += if side == 1 { 1.0 } else { -1.0 };
                    }
                    let mut c = alpha(st.fade, av * k);
                    if c.a == 0 {
                        c = clear;
                    }
                    v[q * 2] = CVert { x, y: fy0, c };
                    v[q * 2 + 1] = CVert { x, y: fy1, c };
                }
                for q in 0..S {
                    let b = (q * 2) as u32;
                    idx[q * 6..q * 6 + 6].copy_from_slice(&[b, b + 1, b + 2, b + 1, b + 3, b + 2]);
                }
                self.draw_triangles(&v, &idx);
            }
        }
        if max_y > 0.5 {
            let zone = rect(r.x + r.w - BAR_ZONE, r.y, BAR_ZONE, r.h);
            self.paint_add_hit(id ^ 0x5C5C5C5C, rect_intersect(zone, clip), NF_INTERACTIVE);
            if st.bar_t > 0.01 {
                let thumb_h = fmax(28.0, r.h * r.h / st.content_h);
                let track = r.h - thumb_h - 6.0;
                let y = r.y + 3.0 + clampf(st.y / max_y, 0.0, 1.0) * track;
                let big = st.hover_bar || st.drag_y;
                let w = if big { 8.0 } else { 6.0 };
                let th = rect(r.x + r.w - w - 3.0, y, w, thumb_h);
                let c = alpha(
                    self.c(Token::Foreground),
                    (if big { 0.38 } else { 0.26 }) * st.bar_t,
                );
                self.draw_rect(th, corners(w * 0.5), c);
            }
        }
        if flags & NF_SCROLL_X != 0 && max_x > 0.5 && st.bar_t > 0.01 {
            let thumb_w = fmax(28.0, r.w * r.w / st.content_w);
            let track = r.w - thumb_w - 6.0;
            let x = r.x + 3.0 + clampf(st.x / max_x, 0.0, 1.0) * track;
            let c = alpha(self.c(Token::Foreground), 0.26 * st.bar_t);
            self.draw_rect(rect(x, r.y + r.h - 9.0, thumb_w, 6.0), corners(3.0), c);
        }
    }

    pub fn scroll_begin(&mut self, o: &ScrollOpts) {
        let id = match o.id {
            Some(s) => self.make_id(s),
            None => {
                let s = format!("#scroll{}", self.nodes.len());
                self.make_id(&s)
            }
        };
        let b = Boxed {
            width: o.width,
            height: if o.height.kind == SizeKind::Fit {
                FILL
            } else {
                o.height
            },
            pad: o.pad,
            padding: o.padding,
            gap: o.gap,
            ..Default::default()
        };
        let fade = if o.fade_edges {
            if o.fade_color.is_set() {
                self.color_of(o.fade_color)
            } else {
                self.backdrop()
            }
        } else {
            rgba(0, 0, 0, 0)
        };
        self.st::<ScrollState>(id).fade = fade;
        self.scroll_begin_ex(id, &b, o.horizontal);
    }

    pub fn scroll_end(&mut self) {
        self.scroll_end_ex();
    }

    /// Scroll area with smooth scrolling and overlay scrollbars.
    pub fn scroll(&mut self, o: ScrollOpts, f: impl FnOnce(&mut Ctx)) {
        self.scroll_begin(&o);
        f(self);
        self.scroll_end();
    }

    /// The color behind whatever is built next: the nearest opaque ancestor.
    pub(crate) fn backdrop(&self) -> Color {
        let mut i = self.current();
        while i >= 0 {
            if self.nodes[i as usize].bg.a == 255 {
                return self.nodes[i as usize].bg;
            }
            i = self.nodes[i as usize].parent;
        }
        self.c(Token::Background)
    }

    pub fn scroll_to(&mut self, scroll_id: &str, y: f32) {
        let id = self.make_id(scroll_id);
        self.st::<ScrollState>(id).ty = if y < 0.0 { 0.0 } else { y };
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ImageOpts {
    pub width: Size,
    pub height: Size,
    pub radius: f32,
    pub tint: Color,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CanvasResult {
    pub rect: Rect,
    pub hovered: bool,
    pub pressed: bool,
    pub clicked: bool,
    pub double_clicked: bool,
    pub mouse: Vec2,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SplitOpts {
    pub vertical: bool,
    pub min_first: f32,
    pub min_second: f32,
    pub width: Size,
    pub height: Size,
}

/// The edge of the area a `panel_split` panel is docked to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PanelEdge {
    #[default]
    Bottom,
    Top,
    Left,
    Right,
}

/// How a `panel_split` panel is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PanelFold {
    /// At its size.
    #[default]
    Open,
    /// Folded to its header (`PanelSplitOpts::header`).
    Collapsed,
    /// Filling the whole area; the main pane gets no space.
    Maximized,
}

/// A `panel_split` panel's size and fold, owned by the caller (save it to keep the layout).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelState {
    /// The open size in px along the docked axis; kept while collapsed or maximized.
    pub size: f32,
    pub fold: PanelFold,
}

impl Default for PanelState {
    fn default() -> Self {
        PanelState {
            size: 240.0,
            fold: PanelFold::Open,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PanelSplitOpts {
    pub edge: PanelEdge,
    /// Smallest open size (0 = 120).
    pub min: f32,
    /// Largest open size (0 = no limit besides `min_main`).
    pub max: f32,
    /// Size kept when collapsed, such as a tab row or an icon strip (0 = the panel hides).
    pub header: f32,
    /// Space always left to the main pane while open (0 = 120).
    pub min_main: f32,
    pub width: Size,
    pub height: Size,
}

#[derive(Clone, Copy)]
pub(crate) struct SplitBuild {
    id: Id,
    ratio: f32,
    vertical: bool,
    min2: f32,
    hover: f32,
}

#[derive(Default)]
struct SplitState {
    hover: f32,
}

#[derive(Default)]
struct PanelDrag {
    hover: f32,
    /// the panel's size when the drag began
    start: f32,
    /// the press's offset from the divider line
    grab: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MetricOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub delta: f32,
    pub delta_label: Option<&'a str>,
    pub spark: Option<&'a [f32]>,
    pub icon: Option<&'a str>,
    pub width: Size,
    /// build times, errors, latency: a fall is good news, shown in green
    pub lower_is_better: bool,
}

impl Ctx {
    /// A KPI card: label, big value, change and an optional sparkline.
    pub fn metric(&mut self, label: &str, value: &str, o: MetricOpts) {
        let co = CardOpts {
            pad: 20.0,
            padding: o.padding,
            density: o.density,
            gap: 10.0,
            width: if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            },
            ..Default::default()
        };
        self.card_begin(&co);
        let row = self.node_new(0);
        self.node(row).dir = Dir::Row as u8;
        self.node(row).gap = 8.0;
        self.open(row);
        let sec = self.c(Token::TextSecondary);
        if let Some(ic) = o.icon {
            self.icon_node(ic, 16.0, sec);
        }
        let fs = self.fsz(self.theme.text_body);
        let lt = self.text_node(label.as_bytes(), FONT_BODY, fs, sec, false);
        self.node(lt).line_height = 1.3;
        self.close();
        let vr = self.node_new(0);
        {
            let n = self.node(vr);
            n.dir = Dir::Row as u8;
            n.align = Align::End as u8;
            n.gap = 10.0;
        }
        self.open(vr);
        let fs = self.fsz(28.0);
        let fg = self.c(Token::Foreground);
        let vt = self.text_node(value.as_bytes(), FONT_DISPLAY, fs, fg, false);
        self.node(vt).line_height = 1.1;
        self.node(vt).flags |= NF_TABULAR;
        if o.delta != 0.0 || o.delta_label.is_some() {
            let up = o.delta >= 0.0;
            // the arrow shows direction, the color shows meaning
            let good = if o.lower_is_better {
                o.delta <= 0.0
            } else {
                o.delta >= 0.0
            };
            let tc = if good {
                self.c(Token::Success)
            } else {
                self.c(Token::Danger)
            };
            let dr = self.node_new(0);
            {
                let pt = self.tune(self.theme.pads.metric_header, Pad::NONE, None);
                let n = self.node(dr);
                n.dir = Dir::Row as u8;
                n.gap = 3.0;
                n.pad[2] = 4.0;
                pt.apply(&mut n.pad);
            }
            self.open(dr);
            self.icon_node(
                if up {
                    icons::TRENDING_UP
                } else {
                    icons::TRENDING_DOWN
                },
                14.0,
                tc,
            );
            let txt = match o.delta_label {
                Some(l) => l.to_string(),
                None => cfmt("%+.1f%%", o.delta as f64),
            };
            let fs = self.fsz(self.theme.text_sm);
            let dt = self.text_node(txt.as_bytes(), FONT_MEDIUM, fs, tc, false);
            self.node(dt).line_height = 1.2;
            self.node(dt).flags |= NF_TABULAR;
            self.close();
        }
        self.close();
        if let Some(sp) = o.spark.filter(|s| s.len() > 1) {
            self.gap(2.0);
            let bad = if o.lower_is_better {
                o.delta > 0.0
            } else {
                o.delta < 0.0
            };
            self.sparkline(
                sp,
                FILL,
                36.0,
                if bad { Color::DANGER } else { Color::series(0) },
            );
        }
        self.card_end();
    }

    pub fn meter(&mut self, label: &str, used: f32, total: f32, unit: Option<&str>) {
        let frac = if total > 0.0 { used / total } else { 0.0 };
        let c = self.node_new(0);
        self.node(c).gap = 8.0;
        self.open(c);
        let row = self.node_new(0);
        self.node(row).dir = Dir::Row as u8;
        self.node(row).gap = 6.0;
        self.open(row);
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        self.label_text(label, FONT_MEDIUM, fs, fg);
        self.spacer();
        let s = format!(
            "{} / {} {}",
            fmt_g(used as f64),
            fmt_g(total as f64),
            unit.unwrap_or("")
        );
        let sc = self.c(Token::TextSecondary);
        let t = self.text_node(s.as_bytes(), FONT_BODY, fs, sc, false);
        self.node(t).flags |= NF_TABULAR;
        self.node(t).line_height = 1.3;
        self.close();
        let tone = if frac > 0.9 {
            Tone::Danger
        } else if frac > 0.75 {
            Tone::Warning
        } else {
            Tone::Neutral
        };
        self.push_id(label);
        self.progress(
            frac,
            ProgressOpts {
                tone,
                ..Default::default()
            },
        );
        self.pop_id();
        self.close();
    }

    // ---- images and canvas ----

    /// Uploads an RGBA image; returns 0 without a renderer.
    pub fn image_create(&mut self, w: i32, h: i32, rgba: &[u8]) -> Texture {
        match self.renderer.as_mut() {
            Some(r) => r.texture_create(w, h, TextureFormat::Rgba8, Some(rgba)),
            None => 0,
        }
    }

    pub fn image_destroy(&mut self, tex: Texture) {
        if tex != 0 {
            if let Some(r) = self.renderer.as_mut() {
                r.texture_destroy(tex);
            }
        }
    }

    pub fn image(&mut self, tex: Texture, o: ImageOpts) {
        let w = if o.width.kind != SizeKind::Fit {
            o.width
        } else {
            px(64.0)
        };
        let h = if o.height.kind != SizeKind::Fit {
            o.height
        } else {
            px(64.0)
        };
        let i = self.leaf(0, w, h);
        let tint = if o.tint.is_set() {
            self.color_of(o.tint)
        } else {
            rgba(255, 255, 255, 255)
        };
        let n = self.node(i);
        n.radius = corners(o.radius);
        n.self_align = ALIGN_NOSTRETCH;
        n.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let (r, rad) = (ui.nodes[k].rect, ui.nodes[k].radius);
            ui.draw_image(tex, r, rect(0.0, 0.0, 1.0, 1.0), rad, tint);
        }));
    }

    /// A box you paint yourself; `paint` runs after layout with the final rectangle.
    pub fn canvas(
        &mut self,
        id_str: Option<&str>,
        w: Size,
        h: Size,
        paint: Option<Rc<dyn Fn(&mut Ctx, Rect)>>,
    ) -> CanvasResult {
        let id = self.make_id(id_str.unwrap_or("canvas"));
        let r = self.interact(id, IF_DRAG);
        let rr = self.prev_rect(id);
        let res = CanvasResult {
            rect: rr,
            hovered: r.hovered,
            pressed: r.pressed,
            clicked: r.clicked,
            double_clicked: r.double_clicked,
            mouse: vec2(self.mx - rr.x, self.my - rr.y),
        };
        let i = self.leaf(id, w, h);
        self.mark_interactive(i, 0);
        if let Some(p) = paint {
            self.node(i).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let r = ui.nodes[k].rect;
                ui.push_clip(r);
                p(ui, r);
                ui.pop_clip();
            }));
        }
        self.last_id = id;
        res
    }

    // ---- split view ----

    /// Two panes with a draggable divider; `ratio` is the first pane's share (0..1).
    pub fn split_begin(&mut self, id_str: &str, ratio: &mut f32, o: SplitOpts) {
        let id = self.make_id(id_str);
        let min1 = if o.min_first > 0.0 {
            o.min_first
        } else {
            120.0
        };
        let min2 = if o.min_second > 0.0 {
            o.min_second
        } else {
            120.0
        };
        let pr = self.prev_rect(id);
        let hid = id ^ 0x77;
        let r = self.interact(hid, IF_DRAG);
        let st = self.st::<SplitState>(hid);
        let total = if o.vertical { pr.h } else { pr.w };
        if r.active && self.mdown[0] && total > 0.0 {
            let mut pos = if o.vertical {
                self.my - pr.y
            } else {
                self.mx - pr.x
            };
            pos = clampf(pos, min1, total - min2);
            *ratio = pos / total;
        }
        if r.hovered || r.active {
            self.set_cursor(if o.vertical {
                Cursor::ResizeNs
            } else {
                Cursor::ResizeEw
            });
        }
        self.tween(
            &mut st.hover,
            if r.hovered || r.active { 1.0 } else { 0.0 },
            T_HOVER,
        );
        self.split_stack.push(SplitBuild {
            id,
            ratio: *ratio,
            vertical: o.vertical,
            min2,
            hover: st.hover,
        });
        let i = self.node_new(id);
        {
            let n = self.node(i);
            n.dir = if o.vertical {
                Dir::Column as u8
            } else {
                Dir::Row as u8
            };
            n.w = if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            };
            n.h = if o.height.kind != SizeKind::Fit {
                o.height
            } else {
                FILL
            };
            n.self_align = Align::Stretch as u8;
        }
        self.open(i);
        let rr = clampf(*ratio, 0.02, 0.98);
        let p1 = self.node_new(0);
        {
            let pn = self.node(p1);
            pn.flags |= NF_CLIP | NF_SHRINK;
            if o.vertical {
                pn.h = grow(rr * 1000.0);
                pn.w = FILL;
            } else {
                pn.w = grow(rr * 1000.0);
                pn.h = FILL;
            }
            pn.min_w = if o.vertical { 0.0 } else { min1 };
            pn.min_h = if o.vertical { min1 } else { 0.0 };
        }
        self.open(p1);
    }

    pub fn split_next(&mut self) {
        let Some(b) = self.split_stack.last().copied() else {
            return;
        };
        self.close();
        let lid = b.id ^ 0x78;
        let line = self.leaf(
            lid,
            if b.vertical { FILL } else { px(1.0) },
            if b.vertical { px(1.0) } else { FILL },
        );
        let bc = self.c(Token::Border);
        self.node(line).bg = bc;
        let rr = clampf(b.ratio, 0.02, 0.98);
        let p2 = self.node_new(0);
        let pn = self.node(p2);
        pn.flags |= NF_CLIP | NF_SHRINK;
        if b.vertical {
            pn.h = grow((1.0 - rr) * 1000.0);
            pn.w = FILL;
            pn.min_h = b.min2;
        } else {
            pn.w = grow((1.0 - rr) * 1000.0);
            pn.h = FILL;
            pn.min_w = b.min2;
        }
        self.open(p2);
    }

    pub fn split_end(&mut self) {
        let Some(b) = self.split_stack.pop() else {
            return;
        };
        self.close();
        self.grab_handle(b.id, b.hover, b.vertical);
        self.close();
    }

    pub fn split(
        &mut self,
        id: &str,
        ratio: &mut f32,
        o: SplitOpts,
        first: impl FnOnce(&mut Ctx),
        second: impl FnOnce(&mut Ctx),
    ) {
        self.split_begin(id, ratio, o);
        first(self);
        self.split_next();
        second(self);
        self.split_end();
    }

    /// The 9 px grab zone over the divider line `id ^ 0x78` of the open split container `id`,
    /// with the accent line and grip shown while hovered or dragged. It hangs off an empty
    /// last child painted on top, so the panes' own content never takes the drag.
    fn grab_handle(&mut self, id: Id, hover: f32, stacked: bool) {
        let aid = id ^ 0x79;
        let anchor = self.leaf(
            aid,
            if stacked { FILL } else { px(0.0) },
            if stacked { px(0.0) } else { FILL },
        );
        self.node(anchor).flags |= NF_ON_TOP;
        let lr = self.prev_rect(id ^ 0x78);
        let ar = self.prev_rect(aid);
        if lr.w <= 0.0 || lr.h <= 0.0 {
            return;
        }
        self.open(anchor);
        let h = if stacked {
            self.absolute(id ^ 0x77, lr.x - ar.x, lr.y - ar.y - 4.0, lr.w, 9.0)
        } else {
            self.absolute(id ^ 0x77, lr.x - ar.x - 4.0, lr.y - ar.y, 9.0, lr.h)
        };
        self.mark_interactive(h, 0);
        let n = self.node(h);
        n.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let r = ui.nodes[k].rect;
            if hover > 0.01 {
                let line = if stacked {
                    rect(r.x, r.y + r.h * 0.5 - 0.5, r.w, 1.0)
                } else {
                    rect(r.x + r.w * 0.5 - 0.5, r.y, 1.0, r.h)
                };
                let c = alpha(ui.c(Token::Accent), hover);
                ui.draw_rect(line, corners(0.0), c);
                let g = if stacked {
                    rect(r.x + r.w * 0.5 - 16.0, r.y + r.h * 0.5 - 2.0, 32.0, 4.0)
                } else {
                    rect(r.x + r.w * 0.5 - 2.0, r.y + r.h * 0.5 - 16.0, 4.0, 32.0)
                };
                ui.draw_rect(g, corners(2.0), c);
            }
        }));
        self.close();
    }

    /// A main pane and a panel docked to one of its edges. The panel keeps its size in px
    /// when the area resizes, drags between `min` and `max`, collapses to its header
    /// (dragging it under half of `min` does too; dragging out opens it again) and can
    /// fill the area. Returns true on the frame a drag ends, to save `state`.
    pub fn panel_split(
        &mut self,
        id_str: &str,
        state: &mut PanelState,
        o: PanelSplitOpts,
        main: impl FnOnce(&mut Ctx),
        panel: impl FnOnce(&mut Ctx),
    ) -> bool {
        let id = self.make_id(id_str);
        let stacked = matches!(o.edge, PanelEdge::Top | PanelEdge::Bottom);
        let panel_first = matches!(o.edge, PanelEdge::Top | PanelEdge::Left);
        let min = if o.min > 0.0 { o.min } else { 120.0 };
        let min_main = if o.min_main > 0.0 { o.min_main } else { 120.0 };
        let cr = self.prev_rect(id);
        let total = if stacked { cr.h } else { cr.w };

        let hid = id ^ 0x77;
        let r = self.interact(hid, IF_DRAG);
        // distance of a point from the docked edge, along the panel's axis
        let dist = |x: f32, y: f32| match o.edge {
            PanelEdge::Bottom => cr.y + cr.h - y,
            PanelEdge::Top => y - cr.y,
            PanelEdge::Left => x - cr.x,
            PanelEdge::Right => cr.x + cr.w - x,
        };
        if r.active && self.mpressed[0] {
            // where in the 9 px grab zone the press landed, so a press alone doesn't move the panel
            let lr = self.prev_rect(id ^ 0x78);
            let line = match o.edge {
                PanelEdge::Bottom | PanelEdge::Right => dist(lr.x, lr.y) - 1.0,
                PanelEdge::Top | PanelEdge::Left => dist(lr.x + lr.w, lr.y + lr.h) - 1.0,
            };
            let d = self.st::<PanelDrag>(hid);
            d.start = state.size;
            d.grab = dist(self.mx, self.my) - line;
        }
        if state.fold != PanelFold::Maximized && r.active && self.mdown[0] && total > 0.0 {
            let from_edge = dist(self.mx, self.my) - self.st::<PanelDrag>(hid).grab;
            if o.header > 0.0 && from_edge < min * 0.5 {
                // a drag that folds the panel passed through `min` on its way: keep the size it had
                state.fold = PanelFold::Collapsed;
                state.size = self.st::<PanelDrag>(hid).start;
            } else {
                state.fold = PanelFold::Open;
                state.size = panel_size(from_edge, min, o.max, total - min_main - 1.0);
            }
        }
        if r.hovered || r.active {
            self.set_cursor(if stacked {
                Cursor::ResizeNs
            } else {
                Cursor::ResizeEw
            });
        }
        let mut hover = self.st::<PanelDrag>(hid).hover;
        self.tween(
            &mut hover,
            if r.hovered || r.active { 1.0 } else { 0.0 },
            T_HOVER,
        );
        self.st::<PanelDrag>(hid).hover = hover;

        let shown = match state.fold {
            PanelFold::Open => {
                let s = if total > 0.0 {
                    panel_size(state.size, min, o.max, total - min_main - 1.0)
                } else {
                    panel_size(state.size, min, o.max, f32::INFINITY)
                };
                if total > 0.0 {
                    fmin(s, total - 1.0)
                } else {
                    s
                }
            }
            PanelFold::Collapsed => o.header,
            PanelFold::Maximized => -1.0,
        };
        let divider = state.fold != PanelFold::Maximized && shown > 0.0;

        let i = self.node_new(id);
        {
            let n = self.node(i);
            n.dir = if stacked {
                Dir::Column as u8
            } else {
                Dir::Row as u8
            };
            n.w = if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            };
            n.h = if o.height.kind != SizeKind::Fit {
                o.height
            } else {
                FILL
            };
            n.self_align = Align::Stretch as u8;
        }
        self.open(i);
        let main_size = if state.fold == PanelFold::Maximized {
            px(0.0)
        } else {
            grow(1.0)
        };
        let panel_main_axis = if shown < 0.0 { grow(1.0) } else { px(shown) };
        let pane = |ui: &mut Ctx, along: Size, body: &mut dyn FnMut(&mut Ctx)| {
            let p = ui.node_new(0);
            let n = ui.node(p);
            n.flags |= NF_CLIP | NF_SHRINK;
            if stacked {
                n.h = along;
                n.w = FILL;
            } else {
                n.w = along;
                n.h = FILL;
            }
            ui.open(p);
            body(ui);
            ui.close();
        };
        let mut main = Some(main);
        let mut panel = Some(panel);
        let mut run_main = |ui: &mut Ctx| (main.take().unwrap())(ui);
        let mut run_panel = |ui: &mut Ctx| (panel.take().unwrap())(ui);
        if panel_first {
            pane(self, panel_main_axis, &mut run_panel);
        } else {
            pane(self, main_size, &mut run_main);
        }
        if divider {
            let lid = id ^ 0x78;
            let line = self.leaf(
                lid,
                if stacked { FILL } else { px(1.0) },
                if stacked { px(1.0) } else { FILL },
            );
            let bc = self.c(Token::Border);
            self.node(line).bg = bc;
        }
        if panel_first {
            pane(self, main_size, &mut run_main);
        } else {
            pane(self, panel_main_axis, &mut run_panel);
        }
        if divider {
            self.grab_handle(id, hover, stacked);
        }
        self.close();
        r.released
    }
}

/// An open panel size: `want` within `min` and `max` (0 = none), and never past `room`
/// unless `min` needs it.
fn panel_size(want: f32, min: f32, max: f32, room: f32) -> f32 {
    let hi = if max > 0.0 { fmin(max, room) } else { room };
    clampf(want, min, fmax(hi, min))
}

fn truncate_bytes(s: &str, cap: usize) -> String {
    crate::overlay::truncate(s, cap)
}

fn initials(name: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut word_start = true;
    let b = name.as_bytes();
    let mut p = 0;
    while p < b.len() && out.len() < 8 {
        let c = b[p];
        if c == b' ' || c == b'-' || c == b'.' {
            word_start = true;
            p += 1;
            continue;
        }
        if word_start {
            let (k, mut cp) = utf8_decode(&b[p..]);
            if (b'a' as u32..=b'z' as u32).contains(&cp) {
                cp -= 32;
            }
            utf8_encode(cp, &mut out);
            p += k;
            word_start = false;
            if out.len() >= 2 && cp < 128 {
                break;
            }
            continue;
        }
        p += 1;
    }
    out
}
