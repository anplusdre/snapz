//! More components: radio cards, tag input, one time code input, button
//! groups, copy and hold to confirm buttons, password strength, timeline,
//! progress ring and reorderable list.
use crate::controls::paint_focus_ring_node;
use crate::ctx::*;
use crate::layout::*;
use crate::theme::{alpha, mix};
use crate::*;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default)]
pub struct Choice<'a> {
    pub title: &'a str,
    pub description: Option<&'a str>,
    pub icon: Option<&'a str>,
    pub badge: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RadioCardsOpts {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub columns: i32,
    /// the chosen card's outline width; 0 = 1.5
    pub selected_border: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TagOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub label: Option<&'a str>,
    pub placeholder: Option<&'a str>,
    pub max_tags: i32,
    pub width: Size,
    /// most bytes the tag list may hold; 0 = unlimited
    pub max_len: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct HoldOpts<'a> {
    /// seconds, default 1.2
    pub duration: f32,
    pub icon: Option<&'a str>,
    /// default danger
    pub variant: ButtonVariant,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TimelineOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub time: Option<&'a str>,
    pub description: Option<&'a str>,
    pub icon: Option<&'a str>,
    pub tone: Tone,
    pub last: bool,
}

#[derive(Default)]
struct RcState {
    t: f32,
    hover: f32,
    init: bool,
}

#[derive(Default)]
struct TagState {
    typing: Vec<u8>,
    hover: f32,
}

#[derive(Default)]
struct OtpState {
    focus: f32,
    was_complete: bool,
}

#[derive(Default)]
struct CopyState {
    copied_at: f64,
}

#[derive(Default)]
struct HoldState {
    progress: f32,
    back: Spring,
    fired: bool,
}

const REORDER_MAX: usize = 256;

#[derive(Default)]
struct ReorderState {
    /// dragged position, -1 when idle
    from: i32,
    /// drop position
    to: i32,
    /// mouse offset inside the dragged row
    grab: f32,
    press_y: f32,
    /// pressed, waiting to cross the drag threshold
    pending: bool,
    press_pos: i32,
    /// 0..1 dragged look
    lift: Spring,
    init: bool,
}

#[derive(Default)]
struct ReorderItemState {
    y: Spring,
}

pub(crate) struct ReorderBuild {
    id: Id,
    /// the order after this frame's commit
    order: Vec<i32>,
    slot_top: Vec<f32>,
    slot_h: Vec<f32>,
    have_rects: bool,
    changed: bool,
}

fn reorder_item_id(id: Id, item: i32) -> Id {
    hash(&item.to_le_bytes(), id ^ 0x5E0D)
}

fn tag_split(buf: &[u8]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let len = buf.len();
    let mut i = 0;
    while i < len && out.len() < 64 {
        while i < len && (buf[i] == b',' || buf[i] == b' ') {
            i += 1;
        }
        let s = i;
        while i < len && buf[i] != b',' {
            i += 1;
        }
        let mut e = i;
        while e > s && buf[e - 1] == b' ' {
            e -= 1;
        }
        if e > s {
            out.push((s, e - s));
        }
    }
    out
}

fn tag_rebuild(src: &[u8], tags: &[(usize, usize)], skip: usize, cap: usize) -> Vec<u8> {
    let mut tmp = Vec::new();
    for (k, &(s, l)) in tags.iter().enumerate() {
        if k == skip {
            continue;
        }
        if !tmp.is_empty() && tmp.len() + 2 < 2048 {
            tmp.extend_from_slice(b", ");
        }
        for j in 0..l {
            if tmp.len() + 1 >= 2048 {
                break;
            }
            tmp.push(src[s + j]);
        }
    }
    tmp.truncate(cap.saturating_sub(1));
    tmp
}

fn tag_add(buf: &mut Vec<u8>, cap: usize, tag: &[u8]) {
    let mut s = 0;
    while s < tag.len() && tag[s] == b' ' {
        s += 1;
    }
    let mut e = tag.len();
    while e > s && tag[e - 1] == b' ' {
        e -= 1;
    }
    let tl = e - s;
    if tl == 0 {
        return;
    }
    if buf.len() + tl + 3 >= cap {
        return;
    }
    if !buf.is_empty() {
        buf.extend_from_slice(b", ");
    }
    buf.extend_from_slice(&tag[s..e]);
}

fn paint_ring(ui: &mut Ctx, k: usize, value: f32, label: Option<&str>) {
    let r = ui.nodes[k].rect;
    let size = fmin(r.w, r.h);
    let c = vec2(r.x + r.w * 0.5, r.y + r.h * 0.5);
    let thick = fmax(4.0, size * 0.08);
    let rad = size * 0.5 - thick * 0.5 - 1.0;
    let track = ui.c(Token::ControlTrack);
    ui.draw_arc(c, rad, 0.0, 2.0 * PI, thick, track);
    let v = clampf(value, 0.0, 1.0);
    let a0 = -PI * 0.5;
    let a1 = a0 + 2.0 * PI * v;
    let col = ui.c(Token::ControlOn);
    if v > 0.001 {
        ui.draw_arc(c, rad, a0, a1, thick, col);
        let e0 = vec2(c.x + a0.cos() * rad, c.y + a0.sin() * rad);
        let e1 = vec2(c.x + a1.cos() * rad, c.y + a1.sin() * rad);
        ui.draw_circle(e0, thick * 0.5, col);
        ui.draw_circle(e1, thick * 0.5, col);
    }
    let vs = format!("{:.0}%", (v * 100.0) as f64);
    let fs = size * 0.22;
    let w = ui.text_width(FONT_DISPLAY, fs, vs.as_bytes(), true);
    let h = ui.font_line_height(FONT_DISPLAY, fs);
    let yo = if label.is_some() { -h * 0.62 } else { -h * 0.5 };
    let fg = ui.c(Token::Foreground);
    ui.draw_text_line(
        FONT_DISPLAY,
        fs,
        c.x - w * 0.5,
        c.y + yo,
        fg,
        vs.as_bytes(),
        true,
    );
    if let Some(l) = label {
        let ls = fmax(10.0, size * 0.09);
        let lw = ui.text_width(FONT_BODY, ls, l.as_bytes(), false);
        let sc = ui.c(Token::TextSecondary);
        ui.draw_text_line(
            FONT_BODY,
            ls,
            c.x - lw * 0.5,
            c.y + h * 0.38,
            sc,
            l.as_bytes(),
            false,
        );
    }
}

impl Ctx {
    fn focus_after(&mut self, node: i32, show: bool) {
        if !show {
            return;
        }
        let n = self.node(node);
        n.paint = Some(Rc::new(paint_focus_ring_node));
        n.flags |= NF_PAINT_AFTER;
    }

    // ---- radio cards ----

    /// Large selectable cards, one of which is chosen. Returns true when the choice changed.
    pub fn radio_cards(
        &mut self,
        id_str: &str,
        choices: &[Choice],
        index: &mut i32,
        o: RadioCardsOpts,
    ) -> bool {
        let old = *index;
        let count = choices.len() as i32;
        let gid = self.make_id(id_str);
        self.push_id(id_str);
        let cols = if o.columns > 0 {
            o.columns
        } else if count <= 3 {
            count
        } else {
            2
        };
        // fewer columns, down to one, in a narrow container
        let gb = Boxed {
            dir: Dir::Grid,
            columns: cols,
            gap: 12.0,
            min_column_width: 180.0,
            ..Default::default()
        };
        let grid = self.node_new(gid);
        self.apply_box(grid, &gb);
        self.open(grid);
        for (ku, ch) in choices.iter().enumerate() {
            let k = ku as i32;
            let cid = hash(&k.to_le_bytes(), gid);
            let r = self.interact(cid, IF_FOCUSABLE);
            if r.clicked {
                *index = k;
            }
            if r.focus_visible {
                if (self.key_pressed(Key::Right) || self.key_pressed(Key::Down)) && k < count - 1 {
                    *index = k + 1;
                    self.focus = hash(&(k + 1).to_le_bytes(), gid);
                }
                if (self.key_pressed(Key::Left) || self.key_pressed(Key::Up)) && k > 0 {
                    *index = k - 1;
                    self.focus = hash(&(k - 1).to_le_bytes(), gid);
                }
            }
            let sel = *index == k;
            let st = self.st::<RcState>(cid);
            if !st.init {
                st.t = if sel { 1.0 } else { 0.0 };
                st.init = true;
            }
            self.tween(&mut st.t, if sel { 1.0 } else { 0.0 }, T_STATE);
            self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
            let c = self.node_new(cid);
            {
                let rc = self.theme.radius_control;
                let sel_border = if self.accent == Accent::Neutral {
                    self.c(Token::Foreground)
                } else {
                    self.c(Token::Accent)
                };
                let surf = self.c(Token::Surface);
                let bg = mix(
                    surf,
                    mix(surf, self.c(Token::AccentSubtle), 1.0),
                    st.t * 0.6,
                );
                let bc = mix(
                    mix(self.c(Token::Border), self.c(Token::BorderStrong), st.hover),
                    sel_border,
                    st.t,
                );
                let pt = self.tune(self.theme.pads.radio_card, o.padding, o.density);
                let n = self.node(c);
                n.dir = Dir::Row as u8;
                n.gap = 12.0;
                n.align = Align::Start as u8;
                n.pad = [16.0; 4];
                pt.apply(&mut n.pad);
                n.radius = corners(rc);
                n.bg = bg;
                let chosen = if o.selected_border > 0.0 { o.selected_border } else { 1.5 };
                n.border = 1.0 + (chosen - 1.0) * st.t;
                n.border_color = bc;
            }
            self.mark_interactive(c, IF_FOCUSABLE);
            if r.hovered {
                self.set_cursor(Cursor::Hand);
            }
            self.open(c);
            if let Some(ic) = ch.icon {
                let ib = self.node_new(0);
                {
                    let n = self.node(ib);
                    n.w = px(20.0);
                    n.h = px(22.0); // a bare icon beside the title
                    n.dir = Dir::Stack as u8;
                    n.align = Align::Center as u8;
                    n.justify = Justify::Center as u8;
                }
                self.open(ib);
                let icc = if sel {
                    self.c(Token::Foreground)
                } else {
                    self.c(Token::TextSecondary)
                };
                self.icon_node(ic, 18.0, icc);
                self.close();
            }
            let col = self.node_new(0);
            self.node(col).gap = 3.0;
            self.node(col).w = FILL;
            self.open(col);
            let tr = self.node_new(0);
            {
                let n = self.node(tr);
                n.dir = Dir::Row as u8;
                n.gap = 8.0;
                n.w = FILL;
                n.align = Align::Start as u8;
            }
            self.open(tr);
            // the title wraps rather than truncates, so a badge beside it never squeezes either
            let fs = self.fsz(self.theme.text_body);
            let fg = self.c(Token::Foreground);
            let t = self.text_node(ch.title.as_bytes(), FONT_MEDIUM, fs, fg, true);
            self.node(t).line_height = 1.35;
            self.node(t).w = FILL;
            if let Some(b) = ch.badge {
                self.badge(
                    b,
                    BadgeOpts {
                        tone: Tone::Accent,
                        size: ControlSize::Sm,
                        ..Default::default()
                    },
                );
            }
            self.close();
            if let Some(d) = ch.description {
                let fs = self.fsz(self.theme.text_sm);
                let c2 = self.c(Token::TextSecondary);
                self.text_node(d.as_bytes(), FONT_BODY, fs, c2, true);
            }
            self.close();
            let dot = self.leaf(0, px(18.0), px(18.0));
            let (pt, ph) = (st.t, st.hover);
            self.node(dot).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let r = ui.nodes[k].rect;
                let rr = r.w * 0.5;
                let on = ui.c(Token::ControlOn);
                let border = ui.control_edge(ph);
                let surf = ui.c(Token::Surface);
                ui.draw_rect_border(r, corners(rr), mix(surf, on, pt), mix(border, on, pt), 1.0);
                if pt > 0.02 {
                    let g = ui.c(Token::ControlGlyph);
                    ui.draw_circle(vec2(r.x + rr, r.y + rr), 3.5 * pt, g);
                }
            }));
            self.close();
            self.focus_after(c, r.focus_visible);
        }
        self.close();
        self.pop_id();
        *index != old
    }

    // ---- tag input ----

    /// Comma separated tags as chips; type and press Enter or comma to add. Returns true when the list changed.
    pub fn tag_input(&mut self, id_str: &str, text: &mut String, o: TagOpts) -> bool {
        let cap = if o.max_len > 0 {
            o.max_len + 1
        } else {
            usize::MAX / 2
        };
        let mut buf = std::mem::take(text).into_bytes();
        let changed = self.tag_input_buf(id_str, &mut buf, cap, &o);
        *text = String::from_utf8(buf)
            .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
        changed
    }

    fn tag_input_buf(&mut self, id_str: &str, buf: &mut Vec<u8>, cap: usize, o: &TagOpts) -> bool {
        let id = self.make_id(id_str);
        let fid = id ^ 0x7A6;
        let st = self.st::<TagState>(id);
        let mut changed = false;
        let mut tags = tag_split(buf);
        let n0 = tags.len();
        let full = o.max_tags > 0 && n0 as i32 >= o.max_tags;
        if self.focus == fid
            && self.key_pressed(Key::Backspace)
            && st.typing.is_empty()
            && !tags.is_empty()
        {
            *buf = tag_rebuild(buf, &tags, tags.len() - 1, cap);
            tags = tag_split(buf);
            changed = true;
        }
        let n = tags.len();
        let r = self.interact(id, 0);
        if r.clicked {
            self.focus = fid;
        }
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        let has_w = o.width.kind != SizeKind::Fit;
        let mut outer = -1;
        if o.label.is_some() {
            outer = self.node_new(0);
            self.node(outer).gap = 6.0;
            self.node(outer).w = if has_w { o.width } else { FILL };
            self.open(outer);
            self.field_label(o.label);
        }
        let h = self.control_height(ControlSize::Md);
        let focused = self.focus == fid;
        let bx = self.node_new(id);
        {
            let rc = fmin(self.theme.radius_control, h * 0.5);
            let surf = self.c(Token::Surface);
            let border = self.control_edge(st.hover);
            let bc = if focused { self.edge_on() } else { border };
            let pt = self.tune(self.theme.pads.tag_input, o.padding, o.density);
            let bn = self.node(bx);
            bn.dir = Dir::Row as u8;
            bn.align = Align::Center as u8;
            bn.gap = 6.0;
            bn.min_h = h;
            bn.w = if outer >= 0 {
                FILL
            } else if has_w {
                o.width
            } else {
                FILL
            };
            bn.pad[3] = 6.0;
            bn.pad[1] = FIELD_PAD;
            pt.apply(&mut bn.pad);
            bn.radius = corners(rc);
            bn.bg = surf;
            bn.border = 1.0;
            bn.border_color = bc;
            bn.flags |= NF_CLIP;
        }
        self.mark_interactive(bx, 0);
        if r.hovered {
            self.set_cursor(Cursor::Text);
        }
        self.open(bx);
        if n == 0 {
            self.gap(6.0);
        }
        let mut remove: Option<usize> = None;
        self.push_id(id_str);
        for k in 0..n {
            let chip = self.node_new(0);
            {
                let act = self.c(Token::Active);
                let pt = self.tune(self.theme.pads.tag_chip, Pad::NONE, None);
                let cn = self.node(chip);
                cn.dir = Dir::Row as u8;
                cn.align = Align::Center as u8;
                cn.gap = 2.0;
                cn.h = px(24.0);
                cn.pad[3] = 9.0;
                cn.pad[1] = 3.0;
                pt.apply(&mut cn.pad);
                cn.radius = corners(12.0);
                cn.bg = act;
                cn.self_align = ALIGN_NOSTRETCH;
            }
            self.open(chip);
            let (s, l) = tags[k];
            let fs = self.fsz(self.theme.text_sm);
            let fg = self.c(Token::Foreground);
            let t = self.text_node(&buf[s..s + l], FONT_MEDIUM, fs, fg, false);
            self.node(t).line_height = 1.2;
            self.push_id_int(k as i32);
            if self.icon_button(
                icons::X,
                ButtonOpts {
                    size: ControlSize::Sm,
                    ..Default::default()
                },
            ) {
                remove = Some(k);
            }
            self.pop_id();
            let ln = self.last_node;
            self.node(ln).w = px(18.0);
            self.node(ln).h = px(18.0);
            self.close();
        }
        self.pop_id();
        let io = InputOpts {
            placeholder: if n == 0 {
                Some(o.placeholder.unwrap_or("Add a tag"))
            } else {
                None
            },
            read_only: full,
            ..Default::default()
        };
        let f = self.text_field(fid, &mut st.typing, 96, &io, false, true, None);
        let ln = self.last_node;
        self.node(ln).min_w = 60.0;
        self.close();
        if outer >= 0 {
            self.close();
        }
        if let Some(k) = remove {
            *buf = tag_rebuild(buf, &tags, k, cap);
            changed = true;
        }
        if (f & CHANGED) != 0 && st.typing.contains(&b',') {
            let typing = std::mem::take(&mut st.typing);
            let mut parts = typing.split(|&c| c == b',').collect::<Vec<_>>();
            let rest = parts.pop().unwrap_or(&[]).to_vec();
            for p in parts {
                if !full {
                    tag_add(buf, cap, p);
                }
            }
            st.typing = rest;
            changed = true;
        }
        if (f & SUBMITTED) != 0 && !st.typing.is_empty() && !full {
            let t = std::mem::take(&mut st.typing);
            tag_add(buf, cap, &t);
            changed = true;
        }
        self.last_id = id;
        changed
    }

    // ---- one time code ----

    /// Boxes for a one time code. Returns true once when the code becomes complete.
    pub fn otp_input(&mut self, id_str: &str, code: &mut String, mut length: usize) -> bool {
        if length == 0 {
            return false;
        }
        if length > 12 {
            length = 12;
        }
        let id = self.make_id(id_str);
        let st = self.st::<OtpState>(id);
        let r = self.interact(id, IF_FOCUSABLE | IF_TEXT);
        let focused = self.focus == id;
        let ok = |c: u8| c.is_ascii_alphanumeric();
        let mut cb: Vec<u8> = code.bytes().take(length).collect();
        if focused {
            self.edit = true; // tells the app a text field has focus
            for i in 0..self.text_in.len() {
                if cb.len() >= length {
                    break;
                }
                let c = self.text_in[i];
                if ok(c) {
                    cb.push(c);
                }
            }
            if self.key_pressed(Key::Backspace) && !cb.is_empty() {
                cb.pop();
            }
            if (self.mods & MOD_PRIMARY) != 0 && self.key_pressed(Key::V) {
                if let Some(p) = self.platform.as_mut() {
                    let clip = p.get_clipboard().unwrap_or_default();
                    cb.clear();
                    for &c in clip.as_bytes() {
                        if cb.len() >= length {
                            break;
                        }
                        if ok(c) {
                            cb.push(c);
                        }
                    }
                }
            }
            if self.key_pressed(Key::Escape) {
                self.focus = 0;
            }
            self.wakeup_after(0.53);
        }
        *code = String::from_utf8(cb.clone()).unwrap_or_default();
        let len = cb.len();
        self.tween(&mut st.focus, if focused { 1.0 } else { 0.0 }, T_FOCUS);
        let row = self.node_new(id);
        {
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.gap = 8.0;
            n.self_align = ALIGN_NOSTRETCH;
        }
        self.mark_interactive(row, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Text);
        }
        self.open(row);
        let accent = if self.accent == Accent::Neutral {
            self.c(Token::Foreground)
        } else {
            self.c(Token::Accent)
        };
        let phase = self.time - self.caret_time;
        for k in 0..length {
            let current = focused && k == len.min(length - 1) && (len < length || k == length - 1);
            let b = self.node_new(0);
            {
                let (rc, surf) = (self.theme.radius_control, self.c(Token::Surface));
                let bc = if current {
                    accent
                } else if k < len {
                    self.c(Token::TextMuted)
                } else {
                    self.c(Token::BorderStrong)
                };
                let bn = self.node(b);
                bn.w = px(44.0);
                bn.h = px(52.0);
                bn.radius = corners(rc);
                bn.bg = surf;
                bn.border = if current { 1.5 } else { 1.0 };
                bn.border_color = bc;
                bn.dir = Dir::Stack as u8;
                bn.align = Align::Center as u8;
                bn.justify = Justify::Center as u8;
            }
            self.open(b);
            if k < len {
                let fs = self.fsz(22.0);
                let fg = self.c(Token::Foreground);
                let t = self.text_node(&cb[k..k + 1], FONT_DISPLAY, fs, fg, false);
                self.node(t).line_height = 1.0;
            } else if current && (phase < 0.5 || phase % 1.06 < 0.6) {
                let caret = self.leaf(0, px(1.5), px(22.0));
                self.node(caret).bg = accent;
            }
            self.close();
            if length >= 6 && k + 1 == length / 2 {
                let dash = self.leaf(0, px(10.0), px(2.0));
                let bs = self.c(Token::BorderStrong);
                self.node(dash).bg = bs;
                self.node(dash).radius = corners(1.0);
            }
        }
        self.close();
        self.focus_after(row, r.focus_visible);
        let complete = len == length;
        let fire = complete && !st.was_complete;
        st.was_complete = complete;
        self.last_id = id;
        fire
    }

    // ---- button group ----

    /// Joins the buttons until `button_group_end` into one segmented shape.
    pub fn button_group_begin(&mut self) {
        let g = self.node_new(0);
        let (qe, rc) = (
            self.quiet_edge(0.0),
            fmin(self.theme.radius_control, self.theme.control_md * 0.5),
        );
        let n = self.node(g);
        n.dir = Dir::Row as u8;
        n.self_align = ALIGN_NOSTRETCH;
        n.border = 1.0;
        n.border_color = qe;
        n.radius = corners(rc);
        n.flags |= NF_CLIP | NF_PAINT_AFTER;
        n.paint = Some(Rc::new(|ui: &mut Ctx, k: usize| {
            let first = ui.nodes[k].first;
            let nr = ui.nodes[k].rect;
            let bs = ui.c(Token::BorderStrong);
            let mut c = first;
            while c >= 0 {
                let ch = &ui.nodes[c as usize];
                let next = ch.next;
                if c != first {
                    let line = rect(ch.rect.x - 0.5, nr.y + 1.0, 1.0, nr.h - 2.0);
                    ui.draw_rect(line, corners(0.0), bs);
                }
                c = next;
            }
        }));
        self.open(g);
        self.button_group_depth += 1;
    }

    pub fn button_group_end(&mut self) {
        let g = self.current();
        if self.button_group_depth > 0 {
            self.button_group_depth -= 1;
        }
        if g < 0 {
            return;
        }
        let gi = g as usize;
        let r = self.nodes[gi].radius.tl;
        let first = self.nodes[gi].first;
        let mut c = first;
        while c >= 0 {
            let ch = &mut self.nodes[c as usize];
            let is_first = c == first;
            let last = ch.next < 0;
            ch.radius.tl = if is_first { r } else { 0.0 };
            ch.radius.bl = ch.radius.tl;
            ch.radius.tr = if last { r } else { 0.0 };
            ch.radius.br = ch.radius.tr;
            ch.border = 0.0;
            ch.scale = 1.0; // no press scale inside a group, the shape is shared
            c = ch.next;
        }
        self.close();
    }

    pub fn button_group(&mut self, f: impl FnOnce(&mut Ctx)) {
        self.button_group_begin();
        f(self);
        self.button_group_end();
    }

    // ---- copy and hold buttons ----

    /// An icon button that copies `text` and shows a check for a moment.
    /// Puts text on the system clipboard.
    pub fn set_clipboard_text(&mut self, text: &str) {
        if let Some(p) = self.platform.as_mut() {
            p.set_clipboard(text);
        }
    }

    pub fn copy_button(&mut self, id_str: &str, text: &str) -> bool {
        let sid = self.make_id(id_str) ^ 0xC0B7;
        let st = self.st::<CopyState>(sid);
        let recent = st.copied_at > 0.0 && self.time - st.copied_at < 1.6;
        self.push_id(id_str);
        let clicked = self.icon_button(
            if recent { icons::CHECK } else { icons::COPY },
            ButtonOpts {
                tooltip: Some(if recent { "Copied" } else { "Copy" }),
                ..Default::default()
            },
        );
        self.pop_id();
        if recent {
            // the check is green while it confirms
            let s = self.c(Token::Success);
            let mut c = self.nodes[self.last_node as usize].first;
            while c >= 0 {
                self.nodes[c as usize].text_color = s;
                c = self.nodes[c as usize].next;
            }
            self.wakeup_after((1.6 - (self.time - st.copied_at)) as f32 + 0.01);
        }
        if clicked {
            if let Some(p) = self.platform.as_mut() {
                p.set_clipboard(text);
            }
            st.copied_at = self.time;
        }
        clicked
    }

    /// Fires only after being held down for `duration`. Returns true once.
    pub fn hold_button(&mut self, label: &str, o: HoldOpts) -> bool {
        let duration = if o.duration > 0.0 { o.duration } else { 1.2 };
        let id = self.make_id(label);
        let st = self.st::<HoldState>(id ^ 0x401D);
        let mut held = self.active == id && self.mdown[0] && self.hot == id;
        if self.focus == id
            && self.focus_visible
            && (self.key_down(Key::Space) || self.key_down(Key::Enter))
        {
            held = true;
        }
        let mut fire = false;
        if held && !st.fired {
            st.progress += self.dt / duration;
            if st.progress >= 1.0 {
                st.progress = 1.0;
                st.fired = true;
                fire = true;
            }
            self.animating = true;
            st.back.x = st.progress;
            st.back.v = 0.0;
        } else {
            if !held {
                st.fired = false;
            }
            self.spring(&mut st.back, 0.0, (0.35, 0.0));
            st.progress = st.back.x;
        }
        let bo = ButtonOpts {
            variant: if o.variant != ButtonVariant::Default {
                o.variant
            } else {
                ButtonVariant::Danger
            },
            icon: o.icon,
            tooltip: Some("Press and hold"),
            ..Default::default()
        };
        self.button(label, bo);
        let bnode = self.nodes.iter().rposition(|n| n.id == id);
        if let Some(bi) = bnode {
            let pt = st.progress;
            let pc = alpha(rgba(0, 0, 0, 255), 0.22);
            let bn = &mut self.nodes[bi];
            bn.flags |= NF_CLIP;
            bn.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let r = ui.nodes[k].rect;
                let rad = ui.nodes[k].radius;
                ui.draw_sheen(r, rad, 1.0); // the same light as every solid button
                if pt <= 0.001 {
                    return;
                }
                // the fill follows the button's own corners as it sweeps across
                ui.push_clip(rect(r.x, r.y, r.w * pt, r.h));
                ui.draw_rect(r, rad, pc);
                ui.pop_clip();
            }));
            bn.flags &= !NF_PAINT_AFTER;
        }
        fire
    }

    // ---- password strength ----

    /// A four segment meter with a label. Returns the score 0..4.
    pub fn password_strength(&mut self, pw: &str) -> i32 {
        let len = pw.len();
        let (mut lower, mut upper, mut digit, mut symbol) = (false, false, false, false);
        for &c in pw.as_bytes() {
            if c.is_ascii_lowercase() {
                lower = true;
            } else if c.is_ascii_uppercase() {
                upper = true;
            } else if c.is_ascii_digit() {
                digit = true;
            } else {
                symbol = true;
            }
        }
        let mut score = 0usize;
        if len >= 8 {
            score += 1;
        }
        if len >= 12 {
            score += 1;
        }
        if lower && upper {
            score += 1;
        }
        if digit {
            score += 1;
        }
        if symbol {
            score += 1;
        }
        if len < 8 && score > 1 {
            score = 1;
        }
        if score > 4 {
            score = 4;
        }
        if len == 0 {
            score = 0;
        }
        const NAMES: [&str; 5] = ["Too short", "Weak", "Fair", "Good", "Strong"];
        // status colors only; the bar count tells Good from Strong
        let colors = [
            self.c(Token::TextMuted),
            self.c(Token::Danger),
            self.c(Token::Warning),
            self.c(Token::Success),
            self.c(Token::Success),
        ];
        let mut id = self.make_id("#strength");
        id = hash(&(self.nodes.len() as i32).to_le_bytes(), id);
        let row = self.node_new(0);
        {
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.gap = 4.0;
            n.align = Align::Center as u8;
        }
        self.open(row);
        for k in 0..4usize {
            let target = if len > 0 && k < score { 1.0 } else { 0.0 };
            let t = self.animate(id.wrapping_add(k as Id), target);
            let seg = self.leaf(0, FILL, px(4.0));
            let bg = mix(self.c(Token::ControlTrack), colors[score], t);
            self.node(seg).radius = corners(2.0);
            self.node(seg).bg = bg;
        }
        self.gap(6.0);
        let fs = self.fsz(self.theme.text_sm);
        let t = self.text_node(
            if len > 0 {
                NAMES[score].as_bytes()
            } else {
                b""
            },
            FONT_MEDIUM,
            fs,
            colors[score],
            false,
        );
        let n = self.node(t);
        n.line_height = 1.3;
        n.min_w = 60.0;
        n.text_align = TextAlign::Right as u8;
        self.close();
        score as i32
    }

    // ---- timeline ----

    pub fn timeline_item(&mut self, title: &str, o: TimelineOpts) {
        let toned = o.tone != Tone::Neutral;
        let tone = if toned {
            self.tone_color(o.tone)
        } else {
            self.c(Token::TextSecondary)
        };
        let dark = self.mode == ThemeMode::Dark;
        let row = self.node_new(0);
        {
            let rn = self.node(row);
            rn.dir = Dir::Row as u8;
            rn.gap = 14.0;
            rn.align = Align::Stretch as u8;
        }
        self.open(row);
        let rail = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.timeline_rail, Pad::NONE, None);
            let ra = self.node(rail);
            ra.w = px(28.0);
            ra.align = Align::Center as u8;
            // the connector stops short of both dots so each event reads as its own mark
            ra.gap = 4.0;
            ra.pad[2] = if o.last { 0.0 } else { 4.0 };
            pt.apply(&mut ra.pad);
        }
        self.open(rail);
        let dot = self.node_new(0);
        {
            let bg = if toned {
                mix(self.c(Token::Surface), tone, if dark { 0.22 } else { 0.12 })
            } else {
                self.c(Token::SurfaceMuted)
            };
            let bc = if toned {
                mix(self.c(Token::Border), tone, 0.25)
            } else {
                self.c(Token::Border)
            };
            let dn = self.node(dot);
            dn.w = px(28.0);
            dn.h = px(28.0);
            dn.radius = corners(14.0);
            dn.bg = bg;
            dn.border = 1.0;
            dn.border_color = bc;
            dn.dir = Dir::Stack as u8;
            dn.align = Align::Center as u8;
            dn.justify = Justify::Center as u8;
        }
        self.open(dot);
        self.icon_node(o.icon.unwrap_or(icons::DOT), 14.0, tone);
        self.close();
        if !o.last {
            let line = self.leaf(0, px(1.0), FILL);
            let bg = if dark {
                mix(self.c(Token::Border), self.c(Token::BorderStrong), 0.45)
            } else {
                self.c(Token::Border)
            };
            let n = self.node(line);
            n.bg = bg;
            n.min_h = 12.0;
            n.self_align = Align::Center as u8;
        }
        self.close();
        let col = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.timeline_item, o.padding, o.density);
            let n = self.node(col);
            n.gap = 3.0;
            n.w = FILL;
            n.pad[0] = 4.0;
            n.pad[2] = if o.last { 0.0 } else { 18.0 };
            pt.apply(&mut n.pad);
        }
        self.open(col);
        let head = self.node_new(0);
        self.node(head).dir = Dir::Row as u8;
        self.node(head).gap = 8.0;
        self.open(head);
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        let t = self.text_node(title.as_bytes(), FONT_MEDIUM, fs, fg, true);
        self.node(t).w = FILL;
        self.node(t).line_height = 1.4;
        if let Some(tm) = o.time {
            let fs = self.fsz(self.theme.text_sm);
            let m = self.c(Token::TextMuted);
            let n = self.text_node(tm.as_bytes(), FONT_BODY, fs, m, false);
            self.node(n).line_height = 1.6;
        }
        self.close();
        if let Some(d) = o.description {
            let fs = self.fsz(self.theme.text_body);
            let c = self.c(Token::TextSecondary);
            self.text_node(d.as_bytes(), FONT_BODY, fs, c, true);
        }
        self.close();
        self.close();
    }

    // ---- progress ring ----

    /// A circular progress meter with the percentage inside. `label` "##key"
    /// keeps the id but shows no caption.
    pub fn progress_ring(&mut self, label: Option<&str>, value: f32, mut size: f32) {
        if size <= 0.0 {
            size = 96.0;
        }
        let id = self.make_id(label.unwrap_or("#ring"));
        let shown = self.animate(id, clampf(value, 0.0, 1.0));
        let i = self.leaf(0, px(size), px(size));
        let caption: Option<Rc<str>> = label
            .filter(|l| display_len(l) > 0)
            .map(|l| Rc::from(&l[..display_len(l)]));
        let n = self.node(i);
        n.self_align = ALIGN_NOSTRETCH;
        n.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            paint_ring(ui, k, shown, caption.as_deref())
        }));
    }

    // ---- reorderable list ----

    /// Rows the user drags to reorder. `order` holds item ids by position and is
    /// updated on drop. Build each row with `reorder_item_begin(pos)` .. `reorder_item_end`.
    pub fn reorder_begin(&mut self, id_str: &str, order: &mut [i32]) {
        let id = self.make_id(id_str);
        let count = order.len().min(REORDER_MAX);
        let st = self.st::<ReorderState>(id);
        if !st.init {
            st.from = -1;
            st.init = true;
        }
        if st.from >= count as i32 {
            st.from = -1;
        }
        // slot geometry from last frame
        let mut have_rects = true;
        let mut slot_top = vec![0.0f32; count];
        let mut slot_h = vec![0.0f32; count];
        for k in 0..count {
            let iid = reorder_item_id(id, order[k]);
            if !self.has_prev_rect(iid) {
                have_rects = false;
                break;
            }
            let r = self.prev_rect(iid);
            slot_top[k] = r.y;
            slot_h[k] = r.h;
        }
        let mut changed = false;
        // start a drag once the pointer moves a few points
        if st.pending && self.mdown[0] && (self.my - st.press_y).abs() > 4.0 && have_rects {
            st.pending = false;
            st.from = st.press_pos;
            st.to = st.press_pos;
            st.grab = st.press_y - slot_top[st.from as usize];
        }
        if !self.mdown[0] {
            st.pending = false;
        }
        if st.from >= 0 && have_rects {
            // drop position: moving down, the last row whose middle we passed;
            // moving up, the first row whose middle we are above
            let fu = st.from as usize;
            let mid = self.my - st.grab + slot_h[fu] * 0.5;
            let mut to = fu;
            for k in fu + 1..count {
                if mid > slot_top[k] + slot_h[k] * 0.5 {
                    to = k;
                }
            }
            for k in (0..fu).rev() {
                if mid < slot_top[k] + slot_h[k] * 0.5 {
                    to = k;
                }
            }
            st.to = to as i32;
            if !self.mdown[0] {
                // commit: move the item, then let every row glide from where it was drawn
                let from = fu;
                if to != from {
                    let item = order[from];
                    if to > from {
                        order.copy_within(from + 1..to + 1, from);
                    } else {
                        order.copy_within(to..from, to + 1);
                    }
                    order[to] = item;
                    changed = true;
                    // rows that made room are already drawn at their new slots
                    for k in 0..count {
                        let is = self.st::<ReorderItemState>(reorder_item_id(id, order[k]) ^ 0x1);
                        is.y.x = 0.0;
                        is.y.v = 0.0;
                    }
                    // the dropped row starts where the pointer left it
                    let ds = self.st::<ReorderItemState>(reorder_item_id(id, item) ^ 0x1);
                    ds.y.x = (self.my - st.grab) - slot_top[to];
                } else {
                    let ds = self.st::<ReorderItemState>(reorder_item_id(id, order[from]) ^ 0x1);
                    ds.y.x = (self.my - st.grab) - slot_top[from];
                }
                st.from = -1;
            }
        }
        if st.from >= 0 && !self.mdown[0] {
            st.from = -1; // released without layout: just end the drag
        }
        self.spring(
            &mut st.lift,
            if st.from >= 0 { 1.0 } else { 0.0 },
            SPRING_SNAPPY,
        );
        let col = self.node_new(id);
        self.node(col).gap = 6.0;
        self.node(col).w = FILL;
        self.open(col);
        if st.from >= 0 {
            self.active = id; // keep the pointer captured while dragging
        }
        self.reorders.push(ReorderBuild {
            id,
            order: order[..count].to_vec(),
            slot_top,
            slot_h,
            have_rects,
            changed,
        });
    }

    pub fn reorder_item_begin(&mut self, pos: i32) {
        let ok = self
            .reorders
            .last()
            .is_some_and(|b| pos >= 0 && (pos as usize) < b.order.len());
        if !ok {
            // outside a list or past its capacity: a plain row, kept balanced with item_end
            let n = self.node_new(0);
            self.node(n).dir = Dir::Row as u8;
            self.open(n);
            self.push_id_int(pos);
            return;
        }
        let bid = self.reorders.last().unwrap().id;
        let st = self.st::<ReorderState>(bid);
        let b = self.reorders.last().unwrap();
        let (item, have_rects, count) = (b.order[pos as usize], b.have_rects, b.order.len());
        let pu = pos as usize;
        let (slot_pos, shift) = if have_rects && st.from >= 0 {
            let fu = st.from as usize;
            (
                b.slot_top[pu],
                b.slot_h[fu]
                    + if count > 1 {
                        b.slot_top[1] - (b.slot_top[0] + b.slot_h[0])
                    } else {
                        0.0
                    },
            )
        } else {
            (if have_rects { b.slot_top[pu] } else { 0.0 }, 0.0)
        };
        let iid = reorder_item_id(bid, item);
        let r = self.interact(iid, 0);
        if r.hovered && self.mpressed[0] {
            st.pending = true;
            st.press_y = self.my;
            st.press_pos = pos;
        }
        let is = self.st::<ReorderItemState>(iid ^ 0x1);
        let dragged = st.from == pos;
        let mut target = 0.0;
        if st.from >= 0 && !dragged && have_rects {
            if st.from < st.to && pos > st.from && pos <= st.to {
                target = -shift;
            }
            if st.from > st.to && pos >= st.to && pos < st.from {
                target = shift;
            }
        }
        if dragged && have_rects {
            is.y.x = self.my - st.grab - slot_pos;
            is.y.v = 0.0;
            self.animating = true;
        } else {
            self.spring(&mut is.y, target, SPRING_SMOOTH);
        }
        let n = self.node_new(iid);
        {
            let (rc, surf, border) = (
                self.theme.radius_control - 4.0,
                self.c(Token::Surface),
                self.c(Token::Border),
            );
            let pt = self.tune(self.theme.pads.reorder_item, Pad::NONE, None);
            let nd = self.node(n);
            nd.dir = Dir::Row as u8;
            nd.align = Align::Center as u8;
            nd.gap = 10.0;
            nd.pad = [10.0, 14.0, 10.0, 8.0];
            pt.apply(&mut nd.pad);
            nd.radius = corners(rc);
            nd.bg = surf;
            nd.border = 1.0;
            nd.border_color = border;
            nd.ty = is.y.x;
            if dragged {
                nd.elevation = Elevation::Floating;
                nd.elevation_alpha = st.lift.x;
                nd.scale = 1.0 + 0.015 * st.lift.x;
                nd.flags |= NF_ON_TOP; // painted after its siblings
            }
        }
        self.mark_interactive(n, 0);
        if r.hovered || dragged {
            self.set_cursor(if dragged { Cursor::Move } else { Cursor::Hand });
        }
        self.open(n);
        let m = self.c(Token::TextMuted);
        self.icon_node(icons::GRIP_VERTICAL, 16.0, m);
        self.push_id_int(item);
    }

    pub fn reorder_item_end(&mut self) {
        self.pop_id();
        self.close();
    }

    /// Returns true when the order changed this frame.
    pub fn reorder_end(&mut self) -> bool {
        let Some(b) = self.reorders.pop() else {
            return false;
        };
        self.close();
        b.changed
    }
}
