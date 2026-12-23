//! More actions and inputs: split button, toggle group, confirm and status
//! buttons, reactions, speed dial, theme switcher, user menu, swipe actions,
//! inline edit, scrub field, money field and shortcut recorder
use crate::ctx::*;
use crate::layout::*;
use crate::theme::{alpha, legible, mix, shade};
use crate::widgets::BtnColors;
use crate::*;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default)]
pub struct SplitButtonOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    /// default primary
    pub variant: ButtonVariant,
    pub size: ControlSize,
    pub icon: Option<&'a str>,
    pub item_icons: Option<&'a [&'a str]>,
    pub disabled: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ToggleGroupOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub icons: Option<&'a [&'a str]>,
    pub exclusive: bool,
    pub icon_only: bool,
    pub size: ControlSize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ConfirmOpts<'a> {
    /// default "Click to confirm"
    pub confirm_label: Option<&'a str>,
    pub icon: Option<&'a str>,
    /// resting look, default secondary
    pub variant: ButtonVariant,
    pub size: ControlSize,
    /// seconds before it disarms, default 3
    pub timeout: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Idle = 0,
    Busy,
    Success,
    Error,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct StatusButtonOpts<'a> {
    /// default label + "…"
    pub busy_label: Option<&'a str>,
    /// default "Done"
    pub success_label: Option<&'a str>,
    /// default "Failed"
    pub error_label: Option<&'a str>,
    pub icon: Option<&'a str>,
    /// default primary
    pub variant: ButtonVariant,
    pub size: ControlSize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Reaction<'a> {
    pub icon: &'a str,
    pub count: i32,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SpeedAction<'a> {
    pub icon: &'a str,
    pub label: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SpeedDialOpts<'a> {
    pub icon: Option<&'a str>,
    pub placement: Placement,
    pub tooltip: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct UserMenuOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub detail: Option<&'a str>,
    pub status: Option<&'a str>,
    pub avatar: Texture,
    pub compact: bool,
    pub placement: Placement,
    pub width: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SwipeAction<'a> {
    pub icon: Option<&'a str>,
    pub label: Option<&'a str>,
    pub tone: Tone,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct InlineEditOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    /// default medium
    pub font: Font,
    pub size: f32,
    pub placeholder: Option<&'a str>,
    pub width: Size,
    /// most bytes the text may hold; 0 = unlimited
    pub max_len: usize,
}

#[derive(Clone, Copy, Default)]
pub struct ScrubOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    /// default (max - min) / 100
    pub step: f32,
    /// value formatter, default `{:.0}`
    pub format: Option<&'a dyn Fn(f32) -> String>,
    /// e.g. "px" or "%"
    pub suffix: Option<&'a str>,
    /// shown instead of the label
    pub icon: Option<&'a str>,
    pub width: Size,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MoneyOpts<'a> {
    pub label: Option<&'a str>,
    /// default "$"
    pub symbol: Option<&'a str>,
    pub code: Option<&'a str>,
    /// default 2; negative for none
    pub decimals: i32,
    pub width: Size,
    pub hint: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyCombo {
    pub mods: i32,
    pub key: Key,
}
impl Default for KeyCombo {
    fn default() -> Self {
        KeyCombo {
            mods: 0,
            key: Key::None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ShortcutRecorderOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub placeholder: Option<&'a str>,
    pub width: Size,
}

fn btn_font(ui: &Ctx, s: ControlSize) -> f32 {
    ui.fsz(match s {
        ControlSize::Sm => ui.theme.text_sm,
        ControlSize::Lg => ui.theme.text_lg - 1.0,
        _ => ui.theme.text_body,
    })
}
fn btn_pad(s: ControlSize) -> f32 {
    match s {
        ControlSize::Sm => 12.0,
        ControlSize::Lg => 20.0,
        _ => 15.0,
    }
}
fn btn_icon(s: ControlSize) -> f32 {
    match s {
        ControlSize::Sm => 14.0,
        ControlSize::Lg => 18.0,
        _ => 16.0,
    }
}

#[derive(Default)]
struct TgState {
    t: [f32; 32],
    hover: [f32; 32],
    init: bool,
}

#[derive(Default)]
struct MorphState {
    w: Spring,
    press: Spring,
    hover: f32,
    focus: f32,
    _t: f32,
    init: bool,
    _prev_kind: i32,
}

#[derive(Clone, Copy)]
struct MorphFace<'a> {
    /// None for none; "spin" for a spinner
    icon: Option<&'a str>,
    label: Option<&'a str>,
    col: BtnColors,
}

#[derive(Default)]
struct ConfirmState {
    m: MorphState,
    armed: bool,
    armed_at: f64,
    arm: Spring,
}

#[derive(Default)]
struct StatusState {
    m: MorphState,
    shown: Status,
    prev: Status,
    t: f32,
}

#[derive(Default)]
struct ReactState {
    shown: i32,
    prev: i32,
    t: f32,
    dir: i32,
    on: f32,
    pop: Spring,
    init: bool,
}

#[derive(Default)]
struct DialState {
    open: bool,
    t: Spring,
    press: Spring,
    hover: f32,
    z: i32,
}

#[derive(Default)]
struct DialItems {
    hover: [f32; 16],
}

#[derive(Default)]
struct UmState {
    hover: f32,
}

#[derive(Default)]
struct SwipeState {
    x: Spring,
    /// resting offset: 0, the left reveal or minus the right reveal
    goal: f32,
    dragging: bool,
    pending: bool,
    press_x: f32,
    press_y: f32,
    start_x: f32,
    last_wheel: f64,
}

const SWIPE_W: f32 = 76.0;

#[derive(Default)]
struct InlineState {
    editing: bool,
    backup: String,
    hover: f32,
}

#[derive(Default)]
struct ScrubState {
    editing: bool,
    moved: bool,
    text: Vec<u8>,
    hover: f32,
    press_x: f32,
    start: f32,
    fill: f32,
    init: bool,
}

#[derive(Default)]
struct MoneyState {
    text: Vec<u8>,
    had_focus: bool,
    last: f64,
    init: bool,
}

#[derive(Default)]
struct RecState {
    recording: bool,
    hover: f32,
    rec: f32,
}

/// C strtod on the longest numeric prefix (after leading spaces); None when there is none.
fn strtod(s: &[u8]) -> Option<f64> {
    let mut i = 0;
    while i < s.len() && (s[i] == b' ' || s[i] == b'\t' || s[i] == b'\n') {
        i += 1;
    }
    let start = i;
    if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
        i += 1;
    }
    let ds = i;
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
    }
    let mut digits = i - ds;
    if i < s.len() && s[i] == b'.' {
        i += 1;
        let fs = i;
        while i < s.len() && s[i].is_ascii_digit() {
            i += 1;
        }
        digits += i - fs;
    }
    if digits == 0 {
        return None;
    }
    let mut end = i;
    if i < s.len() && (s[i] == b'e' || s[i] == b'E') {
        let mut j = i + 1;
        if j < s.len() && (s[j] == b'+' || s[j] == b'-') {
            j += 1;
        }
        let es = j;
        while j < s.len() && s[j].is_ascii_digit() {
            j += 1;
        }
        if j > es {
            end = j;
        }
    }
    std::str::from_utf8(&s[start..end]).ok()?.parse().ok()
}

fn format_money(v: f64, decimals: usize) -> Vec<u8> {
    let neg = v < 0.0;
    let raw = format!("{:.*}", decimals, if neg { -v } else { v });
    let raw = raw.as_bytes();
    let dot = raw.iter().position(|&c| c == b'.');
    let int_len = dot.unwrap_or(raw.len());
    let mut out = Vec::new();
    if neg {
        out.push(b'-');
    }
    for i in 0..int_len {
        out.push(raw[i]);
        let left = int_len - i - 1;
        if left > 0 && left % 3 == 0 {
            out.push(b',');
        }
    }
    if let Some(d) = dot {
        out.extend_from_slice(&raw[d..]);
    }
    out.truncate(63);
    out
}

/// "Ctrl", "A", "F5"... for a key.
pub fn key_name(k: Key) -> &'static str {
    const NAMES: [&str; KEY_COUNT] = [
        "",
        "Tab",
        "Enter",
        "Esc",
        "Backspace",
        "Delete",
        "Space",
        "Left",
        "Right",
        "Up",
        "Down",
        "Home",
        "End",
        "PgUp",
        "PgDn",
        "A",
        "B",
        "C",
        "D",
        "E",
        "F",
        "G",
        "H",
        "I",
        "J",
        "K",
        "L",
        "M",
        "N",
        "O",
        "P",
        "Q",
        "R",
        "S",
        "T",
        "U",
        "V",
        "W",
        "X",
        "Y",
        "Z",
        "0",
        "1",
        "2",
        "3",
        "4",
        "5",
        "6",
        "7",
        "8",
        "9",
        "-",
        "=",
        ",",
        ".",
        "/",
        "F1",
        "F2",
        "F3",
        "F4",
        "F5",
        "F6",
        "F7",
        "F8",
        "F9",
        "F10",
        "F11",
        "F12",
    ];
    let k = k as usize;
    if k == 0 || k >= KEY_COUNT {
        return "";
    }
    NAMES[k]
}

/// Formats a combination ("Ctrl Shift K").
pub fn shortcut_label(c: KeyCombo) -> String {
    if c.key == Key::None {
        return String::new();
    }
    let m = c.mods;
    if cfg!(target_os = "macos") {
        format!(
            "{}{}{}{}{}",
            if m & MOD_CTRL != 0 { "Ctrl " } else { "" },
            if m & MOD_ALT != 0 { "Opt " } else { "" },
            if m & MOD_SHIFT != 0 { "Shift " } else { "" },
            if m & MOD_SUPER != 0 { "Cmd " } else { "" },
            key_name(c.key)
        )
    } else {
        format!(
            "{}{}{}{}{}",
            if m & MOD_CTRL != 0 { "Ctrl " } else { "" },
            if m & MOD_SUPER != 0 { "Win " } else { "" },
            if m & MOD_ALT != 0 { "Alt " } else { "" },
            if m & MOD_SHIFT != 0 { "Shift " } else { "" },
            key_name(c.key)
        )
    }
}

impl Ctx {
    fn find_node(&self, id: Id) -> i32 {
        for k in (0..self.nodes.len()).rev() {
            if self.nodes[k].id == id {
                return k as i32;
            }
        }
        -1
    }

    // ---- split button ----

    /// Returns 0 for the main action, 1 + k for menu item k, or -1.
    pub fn split_button(&mut self, label: &str, items: &[&str], o: SplitButtonOpts) -> i32 {
        let v = if o.variant != ButtonVariant::Default {
            o.variant
        } else {
            ButtonVariant::Primary
        };
        let gid = self.make_id(label) ^ 0x5B17;
        let pid = gid ^ 0x3E40;
        let pi = self.popup_get(pid, true);
        let open = pi.is_some_and(|i| self.popups[i].open);
        let h = self.control_height(o.size);
        let rad = fmin(self.theme.radius_control, h * 0.5);
        let col = self.button_colors(v, false);
        let filled = v == ButtonVariant::Primary || v == ButtonVariant::Danger;
        let dc = if filled {
            alpha(col.fg, 0.28)
        } else {
            self.quiet_edge(0.0)
        };
        let qe = self.quiet_edge(0.0);
        let g = self.node_new(gid);
        {
            let gn = self.node(g);
            gn.dir = Dir::Row as u8;
            gn.self_align = ALIGN_NOSTRETCH;
            gn.radius = corners(rad);
            gn.flags |= NF_CLIP | NF_PAINT_AFTER;
            if v == ButtonVariant::Outline {
                gn.border = 1.0;
                gn.border_color = qe;
            }
            gn.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let first = ui.nodes[k].first;
                let second = if first >= 0 {
                    ui.nodes[first as usize].next
                } else {
                    -1
                };
                if second < 0 {
                    return;
                }
                let r = ui.nodes[second as usize].rect;
                let nr = ui.nodes[k].rect;
                ui.draw_rect(
                    rect(r.x - 0.5, nr.y + nr.h * 0.22, 1.0, nr.h * 0.56),
                    corners(0.0),
                    dc,
                );
            }));
        }
        self.open(g);
        self.push_id(label);
        let bo = ButtonOpts {
            variant: v,
            size: o.size,
            icon: o.icon,
            disabled: o.disabled,
            ..Default::default()
        };
        let main = self.button(label, bo);
        {
            let ln = self.last_node;
            let pt = self.tune(self.theme.pads.split_button_menu, o.padding, o.density);
            let mn = self.node(ln);
            mn.radius.tr = 0.0;
            mn.radius.br = 0.0;
            mn.scale = 1.0;
            mn.border = 0.0;
            mn.pad[1] = btn_pad(o.size) - 2.0;
            pt.apply(&mut mn.pad);
        }
        let co = ButtonOpts {
            icon: None,
            tooltip: Some("More options"),
            selected: open,
            ..bo
        };
        let chev = self.icon_button(icons::CHEVRON_DOWN, co);
        {
            let ln = self.last_node;
            let cn = self.node(ln);
            cn.radius.tl = 0.0;
            cn.radius.bl = 0.0;
            cn.scale = 1.0;
            cn.border = 0.0;
            cn.w = px(h - 4.0);
            if open && v != ButtonVariant::Outline && v != ButtonVariant::Ghost {
                cn.bg = col.bg_press;
            }
        }
        let chev_id = self.last_id;
        self.pop_id();
        self.close();
        if let Some(i) = pi {
            if chev {
                let o = self.popups[i].open;
                self.popup_set(pid, !o);
            }
            if !self.popups[i].open
                && self.focus == chev_id
                && self.focus_visible
                && self.key_pressed(Key::Down)
            {
                self.popup_set(pid, true);
            }
        }
        let mut result = if main { 0 } else { -1 };
        if self.popup_begin(pid, gid, Placement::BottomEnd as u8, 0.0, 6.0, 0.0, true) {
            for (k, it) in items.iter().enumerate() {
                let mo = MenuItemOpts {
                    icon: o.item_icons.map(|ic| ic[k]),
                    ..Default::default()
                };
                self.push_id_int(k as i32);
                if self.menu_item_ex(it, mo) {
                    result = 1 + k as i32;
                }
                self.pop_id();
            }
            self.popup_end();
        }
        self.last_id = gid;
        self.last_node = g;
        result
    }

    // ---- toggle group ----

    /// A row of toggles (bold, italic...). Returns true when a value changed.
    pub fn toggle_group(
        &mut self,
        id_str: &str,
        labels: &[&str],
        values: &mut [bool],
        o: ToggleGroupOpts,
    ) -> bool {
        let count = labels.len().min(values.len()).min(32);
        if count == 0 {
            return false;
        }
        let gid = self.make_id(id_str);
        let st = self.st::<TgState>(gid);
        let mut changed = false;
        let h = self.control_height(o.size);
        let inner = h - 6.0;
        let row = self.node_new(gid);
        {
            let (rc, border, surf) = (
                fmin(self.theme.radius_control, h * 0.5),
                self.c(Token::Border),
                self.c(Token::Surface),
            );
            let pt = self.tune(self.theme.pads.toggle_group, o.padding, o.density);
            let rn = self.node(row);
            rn.dir = Dir::Row as u8;
            rn.align = Align::Center as u8;
            rn.gap = 2.0;
            rn.pad = [3.0; 4];
            pt.apply(&mut rn.pad);
            rn.radius = corners(rc);
            rn.border = 1.0;
            rn.border_color = border;
            rn.bg = surf;
            rn.self_align = ALIGN_NOSTRETCH;
        }
        self.open(row);
        for k in 0..count {
            let ki = k as i32;
            let iid = hash(&ki.to_le_bytes(), gid);
            let r = self.interact(iid, IF_FOCUSABLE);
            if r.clicked {
                if o.exclusive {
                    for j in 0..count {
                        values[j] = j == k;
                    }
                } else {
                    values[k] = !values[k];
                }
                changed = true;
            }
            if r.focus_visible {
                let mut to = -1i32;
                if self.key_pressed(Key::Right) && k < count - 1 {
                    to = ki + 1;
                }
                if self.key_pressed(Key::Left) && k > 0 {
                    to = ki - 1;
                }
                if to >= 0 {
                    self.focus = hash(&to.to_le_bytes(), gid);
                }
            }
            if !st.init {
                st.t[k] = if values[k] { 1.0 } else { 0.0 };
            }
            self.tween(&mut st.t[k], if values[k] { 1.0 } else { 0.0 }, T_STATE);
            self.tween(&mut st.hover[k], if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
            let icon = o
                .icons
                .and_then(|ic| ic.get(k).copied())
                .filter(|s| !s.is_empty());
            let icon_only = o.icon_only && icon.is_some();
            let it = self.node_new(iid);
            {
                let rc = fmin(self.theme.radius_control - 3.0, inner * 0.5);
                let on_bg = self.c(Token::Active);
                let bg = mix(alpha(self.c(Token::Hover), st.hover[k]), on_bg, st.t[k]);
                let pt = self.tune(self.theme.pads.toggle_group_item, Pad::NONE, None);
                let n = self.node(it);
                n.dir = Dir::Row as u8;
                n.align = Align::Center as u8;
                n.justify = Justify::Center as u8;
                n.gap = 6.0;
                n.h = px(inner);
                if icon_only {
                    n.w = px(inner);
                } else {
                    n.pad[1] = 11.0;
                    n.pad[3] = 11.0;
                    pt.apply(&mut n.pad);
                }
                n.radius = corners(rc);
                n.bg = bg;
            }
            self.mark_interactive(it, IF_FOCUSABLE);
            if r.hovered {
                self.set_cursor(Cursor::Hand);
            }
            self.open(it);
            let fg = mix(
                mix(
                    self.c(Token::TextSecondary),
                    self.c(Token::Foreground),
                    st.hover[k] * 0.6,
                ),
                self.c(Token::Foreground),
                st.t[k],
            );
            if let Some(ic) = icon {
                self.icon_node(
                    ic,
                    if o.size == ControlSize::Sm {
                        14.0
                    } else {
                        16.0
                    },
                    fg,
                );
            }
            if !icon_only {
                let fs = btn_font(self, o.size);
                self.label_text(labels[k], FONT_MEDIUM, fs, fg);
            }
            self.close();
            self.focus_ring(it, if r.focus_visible { 1.0 } else { 0.0 });
            if icon_only {
                self.last_id = iid;
                self.tooltip(&labels[k][..display_len(labels[k])]);
            }
        }
        st.init = true;
        self.close();
        self.last_id = gid;
        self.last_node = row;
        changed
    }

    // ---- confirm and status buttons: shared morphing shell ----

    fn face_width(&mut self, f: &MorphFace, size: ControlSize) -> f32 {
        let mut w = btn_pad(size) * 2.0;
        let len = f.label.map(display_len).unwrap_or(0);
        if len > 0 {
            let fs = btn_font(self, size);
            w += self.text_width(FONT_MEDIUM, fs, &f.label.unwrap().as_bytes()[..len], false);
        }
        if f.icon.is_some() {
            w += btn_icon(size) + if len > 0 { 6.0 } else { 0.0 };
        }
        w
    }

    fn face_content(&mut self, f: &MorphFace, size: ControlSize, fg: Color, alpha_: f32, ty: f32) {
        let row = self.node_new(0);
        {
            let r = self.node(row);
            r.dir = Dir::Row as u8;
            r.align = Align::Center as u8;
            r.justify = Justify::Center as u8;
            r.gap = 6.0;
            r.w = FILL;
            r.h = FILL;
            r.opacity = fmax(0.001, alpha_);
            r.ty = ty;
        }
        self.open(row);
        let is = btn_icon(size);
        if f.icon == Some("spin") {
            let sp = self.leaf(0, px(is - 2.0), px(is - 2.0));
            self.node(sp).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let nr = ui.nodes[k].rect;
                let r = fmin(nr.w, nr.h) * 0.5;
                ui.draw_spinner(
                    vec2(nr.x + nr.w * 0.5, nr.y + nr.h * 0.5),
                    r - 1.0,
                    fmax(1.5, r * 0.22),
                    fg,
                );
            }));
            self.animating = true;
        } else if let Some(ic) = f.icon {
            self.icon_node(ic, is, fg);
        }
        if let Some(l) = f.label.filter(|l| display_len(l) > 0) {
            let fs = btn_font(self, size);
            let t = self.text_node(&l.as_bytes()[..display_len(l)], FONT_MEDIUM, fs, fg, false);
            self.node(t).line_height = 1.2;
        }
        self.close();
    }

    /// Draws a button whose content cross-fades between two faces and whose width
    /// follows the active face. `t` is 0 for face a and 1 for face b.
    fn morph_button(
        &mut self,
        id: Id,
        st: &mut MorphState,
        r: Interact,
        a: &MorphFace,
        b: &MorphFace,
        t: f32,
        width_b: bool,
        size: ControlSize,
        remain: f32,
    ) {
        let h = self.control_height(size);
        let wa = self.face_width(a, size);
        let wb = self.face_width(b, size);
        let target = if width_b { wb } else { wa };
        if !st.init {
            st.w.x = target;
            st.press.x = 1.0;
            st.init = true;
        }
        self.spring(&mut st.w, target, SPRING_MORPH);
        self.spring(
            &mut st.press,
            if r.pressed { PRESS } else { 1.0 },
            SPRING_SNAPPY,
        );
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        self.tween(
            &mut st.focus,
            if r.focus_visible { 1.0 } else { 0.0 },
            T_FOCUS,
        );
        let bga = mix(a.col.bg, a.col.bg_hover, st.hover);
        let bgb = mix(b.col.bg, b.col.bg_hover, st.hover);
        let i = self.node_new(id);
        {
            let rc = fmin(self.theme.radius_control, h * 0.5);
            let n = self.node(i);
            n.dir = Dir::Stack as u8;
            n.w = px(fmax(h, st.w.x));
            n.h = px(h);
            n.radius = corners(rc);
            n.bg = if r.pressed {
                mix(a.col.bg_press, b.col.bg_press, t)
            } else {
                mix(bga, bgb, t)
            };
            let border = mix(a.col.border, b.col.border, t);
            if border.a != 0 {
                n.border = 1.0;
                n.border_color = border;
            }
            n.scale = st.press.x;
            n.self_align = ALIGN_NOSTRETCH;
            n.flags |= NF_CLIP;
        }
        self.mark_interactive(i, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(i);
        if t < 0.999 {
            self.face_content(a, size, a.col.fg, 1.0 - t, -t * 10.0);
        }
        if t > 0.001 {
            self.face_content(b, size, b.col.fg, t, (1.0 - t) * 10.0);
        }
        self.close();
        let bar = alpha(b.col.fg, 0.45);
        let n = self.node(i);
        n.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            if remain <= 0.0 {
                return;
            }
            let r = ui.nodes[k].rect;
            ui.draw_rect(
                rect(r.x, r.y + r.h - 2.0, r.w * remain, 2.0),
                corners(1.0),
                bar,
            );
        }));
        n.flags |= NF_PAINT_AFTER;
        if st.focus > 0.01 {
            // focus ring replaces the countdown paint only while keyboard focused
            self.focus_ring(i, st.focus);
        }
        self.last_id = id;
        self.last_node = i;
    }

    /// The first click arms it (with a countdown), the second confirms. Returns true once.
    pub fn confirm_button(&mut self, label: &str, o: ConfirmOpts) -> bool {
        let timeout = if o.timeout > 0.0 { o.timeout } else { 3.0 };
        let id = self.make_id(label);
        let st = self.st::<ConfirmState>(id ^ 0xC0F1);
        let disabled = self.is_disabled();
        let r = self.interact(id, IF_FOCUSABLE);
        let mut fire = false;
        if st.armed {
            let expired = self.time - st.armed_at > timeout as f64;
            let away = (self.mpressed[0] || self.mpressed[1]) && self.hot != id;
            let esc = self.key_pressed(Key::Escape) && (self.focus == id || r.hovered);
            if expired || away || esc {
                st.armed = false;
            } else {
                self.wakeup_after(0.05);
            }
            if esc {
                self.kpressed[Key::Escape as usize] = 0;
            }
        }
        if r.clicked && !disabled {
            if st.armed {
                fire = true;
                st.armed = false;
            } else {
                st.armed = true;
                st.armed_at = self.time;
            }
        }
        if !st.m.init {
            st.arm.x = if st.armed { 1.0 } else { 0.0 };
        }
        self.spring(&mut st.arm, if st.armed { 1.0 } else { 0.0 }, (0.3, 0.0));
        let a = MorphFace {
            icon: o.icon,
            label: Some(label),
            col: self.button_colors(
                if o.variant != ButtonVariant::Default {
                    o.variant
                } else {
                    ButtonVariant::Secondary
                },
                false,
            ),
        };
        let b = MorphFace {
            icon: Some(icons::TRIANGLE_ALERT),
            label: Some(o.confirm_label.unwrap_or("Click to confirm")),
            col: self.button_colors(ButtonVariant::Danger, false),
        };
        let remain = if st.armed {
            1.0 - ((self.time - st.armed_at) / timeout as f64) as f32
        } else {
            -1.0
        };
        let t = clampf(st.arm.x, 0.0, 1.0);
        // the width aims at the armed face right away; the faces cross-fade on the spring
        self.morph_button(id, &mut st.m, r, &a, &b, t, st.armed, o.size, remain);
        if disabled {
            let ln = self.last_node;
            self.node(ln).opacity = DISABLED;
        }
        fire
    }

    /// Shows the result of the work it started. Returns true when clicked while idle.
    pub fn status_button(&mut self, label: &str, status: Status, o: StatusButtonOpts) -> bool {
        let id = self.make_id(label);
        let st = self.st::<StatusState>(id ^ 0x57A7);
        if !st.m.init {
            st.shown = status;
            st.prev = status;
            st.t = 1.0;
        }
        if status != st.shown {
            st.prev = st.shown;
            st.shown = status;
            st.t = 0.0;
        }
        self.tween(&mut st.t, 1.0, 0.22);
        let r = self.interact(id, IF_FOCUSABLE);
        let v = if o.variant != ButtonVariant::Default {
            o.variant
        } else {
            ButtonVariant::Primary
        };
        let busy = match o.busy_label {
            Some(b) => b.to_string(),
            None => format!("{}\u{2026}", &label[..display_len(label)]),
        };
        let base = self.button_colors(v, false);
        let mut ok = base;
        if v == ButtonVariant::Primary {
            let s = self.c(Token::Success);
            ok.bg = s;
            ok.bg_hover = s;
            ok.bg_press = s;
            ok.fg = if self.mode == ThemeMode::Dark {
                rgba(8, 26, 16, 255)
            } else {
                rgba(255, 255, 255, 255)
            };
        } else {
            ok.fg = self.c(Token::Success);
        }
        let mut bad = self.button_colors(ButtonVariant::Danger, false);
        if v != ButtonVariant::Primary && v != ButtonVariant::Danger {
            bad = self.button_colors(v, false);
            bad.fg = self.c(Token::Danger);
        }
        let faces = [
            MorphFace {
                icon: o.icon,
                label: Some(label),
                col: base,
            },
            MorphFace {
                icon: Some("spin"),
                label: Some(busy.as_str()),
                col: base,
            },
            MorphFace {
                icon: Some(icons::CHECK),
                label: Some(o.success_label.unwrap_or("Done")),
                col: ok,
            },
            MorphFace {
                icon: Some(icons::CIRCLE_ALERT),
                label: Some(o.error_label.unwrap_or("Failed")),
                col: bad,
            },
        ];
        let from = if st.t >= 1.0 { st.shown } else { st.prev };
        let tt = if st.t >= 1.0 { 1.0 } else { st.t };
        self.morph_button(
            id,
            &mut st.m,
            r,
            &faces[from as usize],
            &faces[st.shown as usize],
            tt,
            true,
            o.size,
            -1.0,
        );
        if status == Status::Busy {
            let ln = self.last_node;
            self.node(ln).opacity = 0.92;
        }
        r.clicked && status == Status::Idle && !self.is_disabled()
    }

    // ---- reactions ----

    /// Emoji-style reaction pills with rolling counts. Returns the toggled index or -1.
    pub fn reactions(&mut self, id_str: &str, items: &mut [Reaction]) -> i32 {
        let gid = self.make_id(id_str);
        let mut changed = -1;
        let row = self.node_new(gid);
        {
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.gap = 6.0;
            n.self_align = ALIGN_NOSTRETCH;
        }
        self.open(row);
        for (k, it) in items.iter_mut().enumerate() {
            let ki = k as i32;
            let iid = hash(&ki.to_le_bytes(), gid);
            let st = self.st::<ReactState>(iid);
            if !st.init {
                st.shown = it.count;
                st.prev = it.count;
                st.t = 1.0;
                st.on = if it.active { 1.0 } else { 0.0 };
                st.pop.x = 1.0;
                st.init = true;
            }
            let r = self.interact(iid, IF_FOCUSABLE);
            if r.clicked {
                it.active = !it.active;
                it.count += if it.active { 1 } else { -1 };
                if it.count < 0 {
                    it.count = 0;
                }
                changed = ki;
                if it.active {
                    st.pop.x = 1.18;
                }
            }
            if it.count != st.shown {
                st.dir = if it.count > st.shown { 1 } else { -1 };
                st.prev = st.shown;
                st.shown = it.count;
                st.t = 0.0;
            }
            self.tween(&mut st.t, 1.0, 0.2);
            self.tween(&mut st.on, if it.active { 1.0 } else { 0.0 }, T_STATE);
            self.spring(&mut st.pop, 1.0, (0.35, 0.35));
            let accent = if self.accent == Accent::Neutral {
                self.c(Token::Foreground)
            } else {
                self.c(Token::Accent)
            };
            let pill = self.node_new(iid);
            {
                let surf = self.c(Token::Surface);
                let base = if r.hovered {
                    mix(surf, self.c(Token::Foreground), 0.06)
                } else {
                    surf
                };
                let bg = mix(
                    base,
                    mix(
                        surf,
                        accent,
                        if self.mode == ThemeMode::Dark {
                            0.18
                        } else {
                            0.10
                        },
                    ),
                    st.on,
                );
                let bc = mix(self.c(Token::Border), alpha(accent, 0.55), st.on);
                let pt = self.tune(self.theme.pads.reactions, Pad::NONE, None);
                let pn = self.node(pill);
                pn.dir = Dir::Row as u8;
                pn.align = Align::Center as u8;
                pn.gap = 6.0;
                pn.h = px(30.0);
                pn.pad[1] = 11.0;
                pn.pad[3] = 10.0;
                pt.apply(&mut pn.pad);
                pn.radius = corners(15.0);
                pn.bg = bg;
                pn.border = 1.0;
                pn.border_color = bc;
            }
            self.mark_interactive(pill, IF_FOCUSABLE);
            if r.hovered {
                self.set_cursor(Cursor::Hand);
            }
            self.open(pill);
            let ic = mix(self.c(Token::TextSecondary), accent, st.on);
            self.icon_node(it.icon, 14.0, ic);
            let last = self.nodes.len() - 1;
            self.nodes[last].scale = st.pop.x;
            // rolling count
            let fs = self.fsz(self.theme.text_sm);
            let a = st.shown.to_string();
            let b = st.prev.to_string();
            let wa = self.text_width(FONT_MEDIUM, fs, a.as_bytes(), true);
            let wb = self.text_width(FONT_MEDIUM, fs, b.as_bytes(), true);
            let bx = self.leaf(0, px(if st.t < 1.0 { fmax(wa, wb) } else { wa }), px(18.0));
            {
                let bn = self.node(bx);
                bn.dir = Dir::Stack as u8;
                bn.flags |= NF_CLIP;
                bn.align = Align::Center as u8;
                bn.justify = Justify::Center as u8;
            }
            self.open(bx);
            let fg = mix(
                self.c(Token::TextSecondary),
                self.c(Token::Foreground),
                st.on,
            );
            if st.t < 1.0 {
                let o1 = self.text_node(b.as_bytes(), FONT_MEDIUM, fs, fg, false);
                let n = self.node(o1);
                n.ty = -st.dir as f32 * 14.0 * st.t;
                n.opacity = fmax(0.001, 1.0 - st.t);
                n.flags |= NF_TABULAR;
                n.line_height = 1.2;
            }
            let o2 = self.text_node(a.as_bytes(), FONT_MEDIUM, fs, fg, false);
            let n = self.node(o2);
            n.ty = st.dir as f32 * 14.0 * (1.0 - st.t);
            n.opacity = fmax(0.001, st.t);
            n.flags |= NF_TABULAR;
            n.line_height = 1.2;
            self.close();
            self.close();
            self.focus_ring(pill, if r.focus_visible { 1.0 } else { 0.0 });
        }
        self.close();
        self.last_id = gid;
        changed
    }

    // ---- speed dial ----

    /// A round action button that fans out more actions. Returns the chosen index or -1.
    pub fn speed_dial(&mut self, id_str: &str, actions: &[SpeedAction], o: SpeedDialOpts) -> i32 {
        let count = actions.len().min(16);
        let id = self.make_id(id_str);
        let fid = id ^ 0xF10A7;
        let st = self.st::<DialState>(id);
        let its = self.st::<DialItems>(id ^ 0x17E5);
        let r = self.interact(id, IF_FOCUSABLE);
        let mut result = -1;
        if r.clicked {
            st.open = !st.open;
            if st.open {
                self.layer_seq += 1;
                st.z = 1000 + self.layer_seq;
            }
        }
        if st.open {
            if self.key_pressed(Key::Escape) {
                st.open = false;
                self.kpressed[Key::Escape as usize] = 0;
            }
            if (self.mpressed[0] || self.mpressed[1]) && self.hot != id && self.hot_layer != fid {
                st.open = false;
            }
        }
        if st.press.x == 0.0 {
            st.press.x = 1.0;
        }
        self.spring(
            &mut st.t,
            if st.open { 1.0 } else { 0.0 },
            (
                if st.open { 0.42 } else { 0.24 },
                if st.open { 0.18 } else { 0.0 },
            ),
        );
        self.spring(
            &mut st.press,
            if r.pressed { PRESS } else { 1.0 },
            SPRING_SNAPPY,
        );
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        let size = 52.0f32;
        let col = self.button_colors(ButtonVariant::Primary, false);
        let b = self.node_new(id);
        {
            let bn = self.node(b);
            bn.w = px(size);
            bn.h = px(size);
            bn.radius = corners(size * 0.5);
            bn.bg = mix(col.bg, col.bg_hover, st.hover);
            bn.dir = Dir::Stack as u8;
            bn.align = Align::Center as u8;
            bn.justify = Justify::Center as u8;
            bn.elevation = Elevation::Raised;
            bn.elevation_alpha = 1.0;
            bn.scale = st.press.x;
            bn.self_align = ALIGN_NOSTRETCH;
        }
        self.mark_interactive(b, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(b);
        self.icon_swap(
            id ^ 0x1C0,
            if st.open {
                icons::X
            } else {
                o.icon.unwrap_or(icons::PLUS)
            },
            22.0,
            col.fg,
        );
        self.close();
        self.focus_ring(b, if r.focus_visible { 1.0 } else { 0.0 });
        if let Some(tip) = o.tooltip {
            if !st.open {
                self.last_id = id;
                self.tooltip(tip);
            }
        }
        let t = st.t.x;
        if t > 0.01 && count > 0 {
            let place = if o.placement as u8 != 0 {
                o.placement as u8
            } else {
                Placement::TopEnd as u8
            };
            let below = place <= Placement::BottomEnd as u8;
            let root = self.float_begin(fid, if st.z != 0 { st.z } else { 1100 }, id, place, 12.0);
            {
                let rn = self.node(root);
                rn.gap = 10.0;
                rn.align = Align::End as u8;
                rn.pad[1] = (size - 42.0) * 0.5;
            }
            if !st.open {
                self.push_disabled(true);
            }
            for j in 0..count {
                let k = if below { j } else { count - 1 - j }; // k counts outward from the button
                let dist = if below { j } else { count - 1 - j };
                let delay = 0.07 * dist as f32;
                let tk = clampf((t - delay) / fmax(0.2, 1.0 - delay), 0.0, 1.2);
                let aid = hash(&(k as i32).to_le_bytes(), id ^ 0xA0);
                let ar = self.interact(aid, IF_FOCUSABLE);
                self.tween(
                    &mut its.hover[k],
                    if ar.hovered { 1.0 } else { 0.0 },
                    T_HOVER,
                );
                if ar.clicked {
                    result = k as i32;
                    st.open = false;
                }
                let row = self.node_new(aid);
                {
                    let an = self.node(row);
                    an.dir = Dir::Row as u8;
                    an.align = Align::Center as u8;
                    an.gap = 10.0;
                    an.opacity = fmax(0.001, clampf(tk, 0.0, 1.0));
                    an.ty = (1.0 - tk) * if below { -18.0 } else { 18.0 };
                    an.scale = 0.85 + 0.15 * clampf(tk, 0.0, 1.0);
                }
                self.mark_interactive(row, IF_FOCUSABLE);
                if ar.hovered {
                    self.set_cursor(Cursor::Hand);
                }
                self.open(row);
                if let Some(l) = actions[k].label {
                    let lp = self.node_new(0);
                    {
                        let (sr, border) = (self.c(Token::SurfaceRaised), self.c(Token::Border));
                        let pt = self.tune(self.theme.pads.speed_dial_label, Pad::NONE, None);
                        let ln = self.node(lp);
                        ln.pad = [5.0, 10.0, 5.0, 10.0];
                        pt.apply(&mut ln.pad);
                        ln.radius = corners(8.0);
                        ln.bg = sr;
                        ln.border = 1.0;
                        ln.border_color = border;
                        ln.elevation = Elevation::Raised;
                        ln.elevation_alpha = 0.8;
                    }
                    self.open(lp);
                    let fs = self.fsz(self.theme.text_sm);
                    let fg = self.c(Token::Foreground);
                    let tt = self.text_node(l.as_bytes(), FONT_MEDIUM, fs, fg, false);
                    self.node(tt).line_height = 1.3;
                    self.close();
                }
                let rb = self.node_new(0);
                {
                    let bg = mix(
                        self.c(Token::SurfaceRaised),
                        self.c(Token::Foreground),
                        0.07 * its.hover[k],
                    );
                    let border = self.c(Token::Border);
                    let rbn = self.node(rb);
                    rbn.w = px(42.0);
                    rbn.h = px(42.0);
                    rbn.radius = corners(21.0);
                    rbn.bg = bg;
                    rbn.border = 1.0;
                    rbn.border_color = border;
                    rbn.elevation = Elevation::Raised;
                    rbn.elevation_alpha = 1.0;
                    rbn.dir = Dir::Stack as u8;
                    rbn.align = Align::Center as u8;
                    rbn.justify = Justify::Center as u8;
                }
                self.open(rb);
                let fg = self.c(Token::Foreground);
                self.icon_node(actions[k].icon, 18.0, fg);
                self.close();
                self.close();
                self.focus_ring(rb, if ar.focus_visible { 1.0 } else { 0.0 });
            }
            if !st.open {
                self.pop_disabled();
            }
            self.float_end();
        }
        self.last_id = id;
        self.last_node = b;
        result
    }

    // ---- theme switcher ----

    /// Light / dark (/ system) segmented control. `mode` is 0 light, 1 dark, 2 system;
    /// light and dark are applied for you. Returns true when mode changed.
    pub fn theme_switcher(&mut self, mode: &mut i32, with_system: bool) -> bool {
        let items = ["##theme-light", "##theme-dark", "##theme-system"];
        let ic = [icons::SUN, icons::MOON, icons::MONITOR];
        let mut m = *mode;
        if m < 0 || m > if with_system { 2 } else { 1 } {
            m = if self.theme_mode() == ThemeMode::Dark {
                1
            } else {
                0
            };
        }
        let n = if with_system { 3 } else { 2 };
        let changed = self.segmented(
            "##theme-switcher",
            &items[..n],
            &mut m,
            SegmentedOpts {
                icons: Some(&ic),
                size: ControlSize::Sm,
                ..Default::default()
            },
        );
        *mode = m;
        if changed {
            if m == 0 {
                self.set_theme(ThemeMode::Light);
            }
            if m == 1 {
                self.set_theme(ThemeMode::Dark);
            }
        }
        changed
    }

    /// A sun/moon icon button that flips the theme.
    pub fn theme_toggle(&mut self) -> bool {
        let dark = self.theme_mode() == ThemeMode::Dark;
        self.push_id("##theme-toggle");
        let c = self.icon_button(
            if dark { icons::SUN } else { icons::MOON },
            ButtonOpts {
                tooltip: Some(if dark {
                    "Switch to light"
                } else {
                    "Switch to dark"
                }),
                ..Default::default()
            },
        );
        self.pop_id();
        if c {
            self.set_theme(if dark {
                ThemeMode::Light
            } else {
                ThemeMode::Dark
            });
        }
        c
    }

    // ---- user menu ----

    /// An avatar row that opens an account menu; add menu items, then `user_menu_end`.
    pub fn user_menu_begin(&mut self, name: &str, o: UserMenuOpts) -> bool {
        let id = self.make_id(name) ^ 0x05E4;
        let pid = id ^ 0x3E40;
        let pi = self.popup_get(pid, true);
        let open = pi.is_some_and(|i| self.popups[i].open);
        let st = self.st::<UmState>(id);
        let r = self.interact(id, IF_FOCUSABLE);
        let key = self.focus == id
            && self.focus_visible
            && (self.key_pressed(Key::Enter) || self.key_pressed(Key::Space));
        if r.clicked && !(open && key) {
            if let Some(i) = pi {
                let o = self.popups[i].open;
                self.popup_set(pid, !o);
                self.popups[i].at_mouse = false;
            }
        }
        self.tween(
            &mut st.hover,
            if r.hovered || open { 1.0 } else { 0.0 },
            T_HOVER,
        );
        let row = self.node_new(id);
        {
            let rc = fmax(6.0, self.theme.radius_control - 6.0);
            let bg = alpha(self.c(Token::Active), st.hover);
            let pt = self.tune(self.theme.pads.user_menu, o.padding, o.density);
            let rn = self.node(row);
            rn.dir = Dir::Row as u8;
            rn.align = Align::Center as u8;
            rn.gap = 10.0;
            rn.pad = [6.0, 8.0, 6.0, 6.0];
            pt.apply(&mut rn.pad);
            rn.radius = corners(rc);
            rn.bg = bg;
            if !o.compact {
                rn.w = FILL;
                rn.self_align = Align::Stretch as u8;
            } else {
                rn.self_align = ALIGN_NOSTRETCH;
            }
        }
        self.mark_interactive(row, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(row);
        let mut ao = AvatarOpts {
            size: if o.compact { 28.0 } else { 32.0 },
            status: o.status,
            image: o.avatar,
            ..Default::default()
        };
        self.avatar(name, ao);
        if !o.compact {
            let col = self.node_new(0);
            self.node(col).w = FILL;
            self.node(col).gap = 0.0;
            self.open(col);
            let fs = self.fsz(self.theme.text_sm);
            let fg = self.c(Token::Foreground);
            let t1 = self.text_node(name.as_bytes(), FONT_MEDIUM, fs, fg, false);
            self.node(t1).line_height = 1.35;
            if let Some(d) = o.detail {
                let fs = self.fsz(self.theme.text_xs);
                let c = self.c(Token::TextMuted);
                let t2 = self.text_node(d.as_bytes(), FONT_BODY, fs, c, false);
                self.node(t2).line_height = 1.35;
            }
            self.close();
            let m = self.c(Token::TextMuted);
            self.icon_node(icons::CHEVRONS_UP_DOWN, 14.0, m);
        }
        self.close();
        self.focus_ring(row, if r.focus_visible { 1.0 } else { 0.0 });
        let place = if o.placement as u8 != 0 {
            o.placement as u8
        } else if o.compact {
            Placement::BottomEnd as u8
        } else {
            Placement::TopStart as u8
        };
        if !self.popup_begin(
            pid,
            id,
            place,
            if o.width > 0.0 { o.width } else { 248.0 },
            6.0,
            0.0,
            true,
        ) {
            return false;
        }
        // header: who is signed in
        let head = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.user_menu_header, Pad::NONE, None);
            let hn = self.node(head);
            hn.dir = Dir::Row as u8;
            hn.align = Align::Center as u8;
            hn.gap = 10.0;
            hn.pad = [6.0, 8.0, 8.0, 8.0];
            pt.apply(&mut hn.pad);
        }
        self.open(head);
        ao.size = 36.0;
        ao.status = None;
        self.avatar(name, ao);
        let col = self.node_new(0);
        self.node(col).w = FILL;
        self.open(col);
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        let t1 = self.text_node(name.as_bytes(), FONT_MEDIUM, fs, fg, false);
        self.node(t1).line_height = 1.35;
        if let Some(d) = o.detail {
            let fs = self.fsz(self.theme.text_sm);
            let c = self.c(Token::TextSecondary);
            let t2 = self.text_node(d.as_bytes(), FONT_BODY, fs, c, false);
            self.node(t2).line_height = 1.35;
        }
        self.close();
        self.close();
        self.menu_separator();
        true
    }

    pub fn user_menu_end(&mut self) {
        self.popup_end();
    }

    pub fn user_menu(&mut self, name: &str, o: UserMenuOpts, f: impl FnOnce(&mut Ctx)) {
        if self.user_menu_begin(name, o) {
            f(self);
            self.user_menu_end();
        }
    }

    // ---- swipe actions ----

    fn swipe_actions(
        &mut self,
        id: Id,
        acts: &[SwipeAction],
        left: bool,
        reveal: f32,
        result: &mut i32,
    ) {
        let n = acts.len();
        let side = self.node_new(0);
        {
            let sn = self.node(side);
            sn.dir = Dir::Row as u8;
            sn.h = FILL;
            sn.w = px(fmax(0.0, reveal));
            sn.flags |= NF_CLIP;
            sn.justify = if left {
                Justify::Start as u8
            } else {
                Justify::End as u8
            };
        }
        self.open(side);
        for (k, a) in acts.iter().enumerate() {
            let key = if left { k as i32 } else { 100 + k as i32 };
            let aid = hash(&key.to_le_bytes(), id);
            let r = self.interact(aid, 0);
            if r.clicked {
                *result = key;
            }
            let tone = if a.tone != Tone::Neutral {
                self.tone_color(a.tone)
            } else {
                self.c(Token::TextMuted)
            };
            let rr = fmax(6.0, self.theme.radius_panel - 6.0);
            let bg = if r.hovered {
                mix(tone, rgba(0, 0, 0, 255), 0.1)
            } else {
                tone
            };
            let b = self.node_new(aid);
            {
                let bn = self.node(b);
                bn.w = px(SWIPE_W);
                bn.h = FILL;
                bn.bg = bg;
                if left && k == 0 {
                    bn.radius = Corners {
                        tl: rr,
                        tr: 0.0,
                        br: 0.0,
                        bl: rr,
                    };
                }
                if !left && k == n - 1 {
                    bn.radius = Corners {
                        tl: 0.0,
                        tr: rr,
                        br: rr,
                        bl: 0.0,
                    };
                }
                bn.align = Align::Center as u8;
                bn.justify = Justify::Center as u8;
                bn.gap = 3.0;
            }
            self.mark_interactive(b, 0);
            if r.hovered {
                self.set_cursor(Cursor::Hand);
            }
            self.open(b);
            // label and icon at 4.5:1 on the tone: white in light mode, a deep shade of the same hue on dark mode's lighter tones
            let fg = if self.mode == ThemeMode::Dark {
                legible(shade(tone, 0.24, 0.5), bg, 4.5)
            } else {
                legible(rgba(255, 255, 255, 255), bg, 4.5)
            };
            if let Some(ic) = a.icon {
                self.icon_node(ic, 18.0, fg);
            }
            if let Some(l) = a.label {
                let fs = self.fsz(self.theme.text_xs);
                let t = self.text_node(l.as_bytes(), FONT_MEDIUM, fs, fg, false);
                self.node(t).line_height = 1.2;
            }
            self.close();
        }
        self.close();
    }

    /// A row that slides sideways to reveal actions. Build the row content,
    /// then `swipe_item_end` returns the chosen action: 0..left-1, 100 + right index, or -1.
    pub fn swipe_item_begin(&mut self, id_str: &str, left: &[SwipeAction], right: &[SwipeAction]) {
        self.swipe_results.push(-1);
        let id = self.make_id(id_str);
        let fid = id ^ 0x5F1F;
        let st = self.st::<SwipeState>(id);
        let bx = self.prev_rect(id);
        let (lc, rc) = (left.len(), right.len());
        let lw = SWIPE_W * lc as f32;
        let rw = SWIPE_W * rc as f32;
        let full = if bx.w > 0.0 { bx.w } else { 400.0 };
        let r = self.interact(fid, IF_DRAG);
        let mut settle = false;
        if r.hovered && self.mpressed[0] {
            st.pending = true;
            st.press_x = self.mx;
            st.press_y = self.my;
            st.start_x = st.x.x;
        }
        if st.pending && self.mdown[0] && !st.dragging {
            let dx = self.mx - st.press_x;
            let dy = self.my - st.press_y;
            if dx.abs() > 6.0 && dx.abs() > dy.abs() {
                st.dragging = true;
            } else if dy.abs() > 8.0 {
                st.pending = false;
            }
        }
        if !self.mdown[0] {
            st.pending = false;
        }
        if st.dragging {
            if self.mdown[0] {
                let mut x = st.start_x + (self.mx - st.press_x);
                if lc == 0 && x > 0.0 {
                    x *= 0.25; // rubber band where nothing waits
                }
                if rc == 0 && x < 0.0 {
                    x *= 0.25;
                }
                st.x.x = x;
                st.x.v = 0.0;
                self.active = fid;
                self.animating = true;
            } else {
                st.dragging = false;
                settle = true;
            }
        } else if r.clicked && st.goal != 0.0 {
            st.goal = 0.0; // clicking an open row closes it
        }
        // trackpad: horizontal wheel moves the row and it settles when the swipe ends
        if r.hovered && self.scroll_dx != 0.0 && (lc != 0 || rc != 0) {
            let mut x = st.x.x + self.scroll_dx * 30.0;
            if lc == 0 && x > 0.0 {
                x = 0.0;
            }
            if rc == 0 && x < 0.0 {
                x = 0.0;
            }
            st.x.x = x;
            st.x.v = 0.0;
            st.last_wheel = self.time;
            self.scroll_dx = 0.0;
            self.wakeup_after(0.16);
        } else if st.last_wheel > 0.0 && self.time - st.last_wheel > 0.14 {
            st.last_wheel = 0.0;
            settle = true;
        }
        let res_slot = self.swipe_results.len() - 1;
        if settle {
            let x = st.x.x;
            if x > 0.0 && lc != 0 && x > full * 0.6 {
                self.swipe_results[res_slot] = 0;
                st.goal = 0.0;
            } else if x < 0.0 && rc != 0 && -x > full * 0.6 {
                self.swipe_results[res_slot] = 100;
                st.goal = 0.0;
            } else if lc != 0 && x > lw * 0.5 {
                st.goal = lw;
            } else if rc != 0 && -x > rw * 0.5 {
                st.goal = -rw;
            } else {
                st.goal = 0.0;
            }
        }
        // a press anywhere else closes an open row
        if st.goal != 0.0
            && (self.mpressed[0] || self.mpressed[1])
            && !rect_contains(bx, self.mx, self.my)
        {
            st.goal = 0.0;
        }
        if !st.dragging && st.last_wheel == 0.0 {
            self.spring(&mut st.x, st.goal, SPRING_SNAPPY);
        }
        let x = st.x.x;
        let rr = fmax(6.0, self.theme.radius_panel - 6.0);
        let outer = self.node_new(id);
        {
            let on = self.node(outer);
            on.dir = Dir::Stack as u8;
            on.w = FILL;
            on.self_align = Align::Stretch as u8;
            on.flags |= NF_CLIP;
            on.radius = corners(rr);
        }
        self.open(outer);
        let under = self.node_new(0);
        {
            let un = self.node(under);
            un.dir = Dir::Row as u8;
            un.w = FILL;
            un.h = FILL;
            un.justify = Justify::Between as u8;
        }
        self.open(under);
        let mut res = -1;
        self.swipe_actions(id, left, true, if x > 0.0 { x } else { 0.0 }, &mut res);
        self.swipe_actions(id, right, false, if x < 0.0 { -x } else { 0.0 }, &mut res);
        self.close();
        if res >= 0 {
            self.swipe_results[res_slot] = res;
            st.goal = 0.0;
        }
        let fg = self.node_new(fid);
        {
            let surf = self.c(Token::Surface);
            let pt = self.tune(self.theme.pads.swipe_action, Pad::NONE, None);
            let fnn = self.node(fg);
            fnn.dir = Dir::Row as u8;
            fnn.align = Align::Center as u8;
            fnn.gap = 12.0;
            fnn.w = FILL;
            fnn.pad = [10.0, 12.0, 10.0, 12.0];
            pt.apply(&mut fnn.pad);
            fnn.bg = surf;
            fnn.radius = corners(rr);
            fnn.tx = x;
        }
        self.mark_interactive(fg, IF_DRAG);
        if st.dragging {
            self.set_cursor(Cursor::Move);
        }
        self.open(fg);
        self.push_id(id_str);
    }

    pub fn swipe_item_end(&mut self) -> i32 {
        let Some(result) = self.swipe_results.pop() else {
            return -1;
        };
        self.pop_id();
        self.close(); // foreground row
        self.close(); // stack
        result
    }

    // ---- inline edit ----

    /// Text that turns into a field when clicked. Returns CHANGED when an edit was committed.
    pub fn inline_edit(&mut self, id_str: &str, text: &mut String, o: InlineEditOpts) -> i32 {
        let id = self.make_id(id_str);
        let fid = id ^ 0x1D17;
        let st = self.st::<InlineState>(id);
        let font = if o.font != 0 { o.font } else { FONT_MEDIUM };
        let size = if o.size > 0.0 {
            self.fsz(o.size)
        } else {
            self.fsz(self.theme.text_body)
        };
        let lh = size * if size > 18.0 { 1.3 } else { 1.5 };
        let mut result = 0;
        let has_w = o.width.kind != SizeKind::Fit;
        let outer = self.node_new(id);
        {
            let rc = fmax(6.0, self.theme.radius_panel - 6.0);
            let pt = self.tune(self.theme.pads.inline_edit, o.padding, o.density);
            let on = self.node(outer);
            on.dir = Dir::Row as u8;
            on.align = Align::Center as u8;
            on.gap = 8.0;
            on.pad = [2.0, 6.0, 2.0, 6.0];
            pt.apply(&mut on.pad);
            on.radius = corners(rc);
            on.tx = -7.0; // hang the padding and border outside, so the text lines up with the text around it
            if has_w {
                on.w = o.width;
            } else {
                on.self_align = ALIGN_NOSTRETCH;
            }
        }
        if !st.editing {
            let r = self.interact(id, IF_FOCUSABLE);
            self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
            let start = r.clicked
                || (self.focus == id && self.focus_visible && self.key_pressed(Key::Enter));
            {
                let bg = alpha(self.c(Token::Hover), st.hover);
                let on = self.node(outer);
                on.bg = bg;
                on.border = 1.0;
                on.border_color = rgba(0, 0, 0, 0);
            }
            self.mark_interactive(outer, IF_FOCUSABLE);
            if r.hovered {
                self.set_cursor(Cursor::Text);
            }
            self.open(outer);
            let empty = text.is_empty();
            let c = if empty {
                self.c(Token::TextMuted)
            } else {
                self.c(Token::Foreground)
            };
            let shown: &str = if empty {
                o.placeholder.unwrap_or("Untitled")
            } else {
                text.as_str()
            };
            let t = self.text_node(shown.as_bytes(), font, size, c, false);
            self.node(t).line_height = lh / size;
            if has_w {
                self.node(t).w = FILL;
            }
            let m = self.c(Token::TextMuted);
            self.icon_node(icons::PENCIL, fmax(12.0, size * 0.62), m);
            let last = self.nodes.len() - 1;
            self.nodes[last].opacity = fmax(0.001, st.hover);
            self.close();
            self.focus_ring(outer, if r.focus_visible { 1.0 } else { 0.0 });
            if start {
                st.editing = true;
                st.backup = text.clone();
                self.focus = fid;
                self.focus_visible = false;
                self.tf_select_all = fid;
            }
            self.last_id = id;
            return 0;
        }
        // editing: the same type, now a field
        let cancel = self.focus == fid && self.key_pressed(Key::Escape);
        if cancel {
            *text = st.backup.clone();
            st.editing = false;
            self.kpressed[Key::Escape as usize] = 0;
            self.focus = id;
        }
        {
            let (eo, surf) = (self.edge_on(), self.c(Token::Surface));
            let on = self.node(outer);
            on.border = 1.0;
            on.border_color = eo;
            on.bg = surf;
        }
        self.open(outer);
        let io = InputOpts {
            placeholder: o.placeholder,
            ..Default::default()
        };
        self.tf_override = true;
        self.tf_font = font;
        self.tf_size = size;
        let cap = if o.max_len > 0 {
            o.max_len + 1
        } else {
            usize::MAX / 2
        };
        let mut buf = std::mem::take(text).into_bytes();
        let f = self.text_field(fid, &mut buf, cap, &io, false, true, None);
        *text = String::from_utf8(buf)
            .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
        let fnode = self.find_node(fid);
        if fnode >= 0 {
            let tw = self.text_width(font, size, text.as_bytes(), false);
            let n = self.node(fnode);
            n.h = px(lh);
            if !has_w {
                n.w = px(fmax(80.0, tw + 24.0));
                n.min_w = 0.0;
            }
        }
        self.close();
        if !cancel && ((f & SUBMITTED) != 0 || (self.focus != fid && st.editing)) {
            st.editing = false;
            if *text != st.backup {
                result = CHANGED;
            }
            if f & SUBMITTED != 0 {
                self.focus = id;
            }
        }
        self.last_id = id;
        result
    }

    // ---- scrub field ----

    /// A number you drag sideways (Shift for fine steps), or click to type. Returns true when changed.
    pub fn scrub(
        &mut self,
        label: &str,
        value: &mut f32,
        min: f32,
        max: f32,
        o: ScrubOpts,
    ) -> bool {
        let id = self.make_id(label);
        let fid = id ^ 0x5C2B;
        let st = self.st::<ScrubState>(id);
        let mut step = if o.step > 0.0 {
            o.step
        } else {
            (max - min) / 100.0
        };
        if step <= 0.0 {
            step = 1.0;
        }
        let fmt = |v: f32| -> String {
            match o.format {
                Some(f) => f(v),
                None => format!("{:.0}", v as f64),
            }
        };
        let old = *value;
        let h = self.control_height(ControlSize::Md);
        if !st.editing {
            let r = self.interact(id, IF_FOCUSABLE | IF_DRAG);
            if r.hovered && self.mpressed[0] {
                st.press_x = self.mx;
                st.start = *value;
                st.moved = false;
            }
            if self.active == id && self.mdown[0] {
                let dx = self.mx - st.press_x;
                if dx.abs() > 3.0 {
                    st.moved = true;
                }
                if st.moved {
                    let per_px = step
                        / if self.mods & MOD_SHIFT != 0 {
                            10.0
                        } else {
                            1.0
                        };
                    let mut v = st.start + dx * per_px;
                    v = (v / per_px).round() * per_px;
                    *value = clampf(v, min, max);
                }
            }
            if r.clicked && !st.moved {
                st.editing = true;
                st.text = fmt(*value).into_bytes();
                st.text.truncate(47);
                self.focus = fid;
                self.focus_visible = false;
                self.tf_select_all = fid;
            }
            if self.focus == id {
                let k = if self.mods & MOD_SHIFT != 0 {
                    10.0
                } else {
                    1.0
                };
                if self.key_pressed(Key::Right) || self.key_pressed(Key::Up) {
                    *value = clampf(*value + step * k, min, max);
                }
                if self.key_pressed(Key::Left) || self.key_pressed(Key::Down) {
                    *value = clampf(*value - step * k, min, max);
                }
                if self.key_pressed(Key::Enter) && self.focus_visible {
                    st.editing = true;
                    st.text = fmt(*value).into_bytes();
                    st.text.truncate(47);
                    self.focus = fid;
                    self.tf_select_all = fid;
                }
            }
            self.tween(
                &mut st.hover,
                if r.hovered || self.active == id {
                    1.0
                } else {
                    0.0
                },
                T_HOVER,
            );
            let frac = if max > min {
                (*value - min) / (max - min)
            } else {
                0.0
            };
            if !st.init {
                st.fill = frac;
                st.init = true;
            }
            self.tween(&mut st.fill, frac, 0.08);
            let bx = self.node_new(id);
            {
                let (rc, surf, edge) = (
                    fmin(self.theme.radius_control, h * 0.5),
                    self.c(Token::Surface),
                    self.control_edge(st.hover),
                );
                let pt = self.tune(self.theme.pads.scrub, o.padding, o.density);
                let bn = self.node(bx);
                bn.dir = Dir::Row as u8;
                bn.align = Align::Center as u8;
                bn.gap = 8.0;
                bn.h = px(h);
                bn.pad[1] = 12.0;
                bn.pad[3] = 12.0;
                pt.apply(&mut bn.pad);
                bn.radius = corners(rc);
                bn.bg = surf;
                bn.border = 1.0;
                bn.border_color = edge;
            }
            self.soft_width(bx, o.width, 160.0);
            let (pfrac, phover, pc, ptrack) = (
                clampf(st.fill, 0.0, 1.0),
                st.hover,
                self.edge_on(),
                self.c(Token::Border),
            );
            self.node(bx).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                // where the value sits in its range: a hairline along the bottom edge
                let r = ui.nodes[k].rect;
                let inset = fmin(ui.nodes[k].radius.bl, r.h * 0.5) * 0.9 + 2.0;
                let w = r.w - inset * 2.0;
                if w <= 0.0 {
                    return;
                }
                let mut line = rect(r.x + inset, r.y + r.h - 3.5, w, 1.5);
                ui.draw_rect(line, corners(0.75), alpha(ptrack, 0.5 + 0.5 * phover));
                if pfrac > 0.0 {
                    line.w = w * pfrac;
                    ui.draw_rect(line, corners(0.75), alpha(pc, 0.55 + 0.45 * phover));
                }
            }));
            self.mark_interactive(bx, IF_FOCUSABLE | IF_DRAG);
            if r.hovered || self.active == id {
                self.set_cursor(Cursor::ResizeEw);
            }
            self.open(bx);
            if let Some(ic) = o.icon {
                let m = self.c(Token::TextMuted);
                self.icon_node(ic, 16.0, m);
            } else {
                let fs = self.fsz(self.theme.text_sm);
                let m = self.c(Token::TextMuted);
                let lt = self.text_node(
                    &label.as_bytes()[..display_len(label)],
                    FONT_BODY,
                    fs,
                    m,
                    false,
                );
                self.node(lt).line_height = 1.3;
            }
            self.spacer();
            let vs = fmt(*value);
            let fs = self.fsz(self.theme.text_body);
            let fg = self.c(Token::Foreground);
            let vt = self.text_node(vs.as_bytes(), FONT_MEDIUM, fs, fg, false);
            self.node(vt).flags |= NF_TABULAR;
            self.node(vt).line_height = 1.3;
            if let Some(su) = o.suffix {
                let fs = self.fsz(self.theme.text_sm);
                let m = self.c(Token::TextMuted);
                let s = self.text_node(su.as_bytes(), FONT_BODY, fs, m, false);
                self.node(s).line_height = 1.3;
                self.node(bx).gap = 4.0;
            }
            self.close();
            self.focus_ring(bx, if r.focus_visible { 1.0 } else { 0.0 });
            self.last_id = id;
            return *value != old;
        }
        // typing a value
        let cancel = self.focus == fid && self.key_pressed(Key::Escape);
        if cancel {
            st.editing = false;
            self.kpressed[Key::Escape as usize] = 0;
            self.focus = id;
        }
        let prefix = if o.icon.is_some() {
            None
        } else {
            Some(&label[..display_len(label)])
        };
        let io = InputOpts {
            width: if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                px(160.0)
            },
            suffix: o.suffix,
            prefix,
            ..Default::default()
        };
        let f = self.text_field(fid, &mut st.text, 48, &io, false, false, None);
        if !cancel && ((f & SUBMITTED) != 0 || self.focus != fid) {
            if let Some(v) = strtod(&st.text) {
                *value = clampf(v as f32, min, max);
            }
            st.editing = false;
            if f & SUBMITTED != 0 {
                self.focus = id;
            }
        }
        self.last_id = id;
        *value != old
    }

    // ---- money field ----

    /// Shows the amount with thousands separators, edits as plain digits. Returns true when changed.
    pub fn money_input(&mut self, id_str: &str, value: &mut f64, o: MoneyOpts) -> bool {
        let dec = if o.decimals > 0 {
            o.decimals
        } else if o.decimals < 0 {
            0
        } else {
            2
        } as usize;
        let id = self.make_id(id_str);
        let st = self.st::<MoneyState>(id ^ 0x3077);
        let old = *value;
        let focused = self.focus == id;
        if focused && !st.had_focus {
            // plain digits while editing
            st.text = format!("{:.*}", dec, *value).into_bytes();
            st.text.truncate(63);
            if *value == 0.0 {
                st.text.clear();
            }
        }
        if !focused && (!st.init || st.had_focus || st.last != *value) {
            if st.had_focus {
                if let Some(v) = strtod(&st.text) {
                    let m = 10f64.powi(dec as i32);
                    *value = (v * m).round() / m;
                } else if st.text.is_empty() {
                    *value = 0.0;
                }
            }
            st.text = format_money(*value, dec);
            st.init = true;
        }
        let io = InputOpts {
            label: o.label,
            hint: o.hint,
            width: o.width,
            prefix: Some(o.symbol.unwrap_or("$")),
            suffix: o.code,
            placeholder: Some(if dec > 0 { "0.00" } else { "0" }),
            ..Default::default()
        };
        let f = self.text_field(id, &mut st.text, 64, &io, false, false, None);
        if (f & CHANGED) != 0 && self.focus == id {
            // keep digits and one decimal point
            let mut clean = Vec::new();
            let mut dot = false;
            let mut after = 0;
            for &c in st.text.iter() {
                if clean.len() + 1 >= 64 {
                    break;
                }
                if c.is_ascii_digit() {
                    if dot && after >= dec {
                        continue;
                    }
                    clean.push(c);
                    if dot {
                        after += 1;
                    }
                } else if (c == b'.' || c == b',') && !dot && dec > 0 {
                    dot = true;
                    clean.push(b'.');
                }
            }
            if clean != st.text {
                st.text = clean;
            }
            *value = strtod(&st.text).unwrap_or(0.0);
        }
        st.had_focus = self.focus == id;
        st.last = *value;
        *value != old
    }

    // ---- shortcut recorder ----

    /// Click, then press a combination. Backspace clears, Esc cancels. Returns true when it changed.
    pub fn shortcut_recorder(
        &mut self,
        id_str: &str,
        combo: &mut KeyCombo,
        o: ShortcutRecorderOpts,
    ) -> bool {
        let id = self.make_id(id_str);
        let st = self.st::<RecState>(id);
        let r = self.interact(id, IF_FOCUSABLE | IF_TEXT);
        let mut changed = false;
        if r.clicked && !st.recording {
            st.recording = true;
            self.focus = id;
        } else if !st.recording
            && self.focus == id
            && self.focus_visible
            && (self.key_pressed(Key::Enter) || self.key_pressed(Key::Space))
        {
            st.recording = true;
            self.kpressed[Key::Enter as usize] = 0;
            self.kpressed[Key::Space as usize] = 0;
        }
        if st.recording {
            if self.focus != id || ((self.mpressed[0] || self.mpressed[1]) && self.hot != id) {
                st.recording = false;
            } else {
                self.edit = true; // keep app shortcuts quiet while recording
                for k in 1..KEY_COUNT {
                    if self.kpressed[k] == 0 {
                        continue;
                    }
                    self.kpressed[k] = 0;
                    // SAFETY: k < KEY_COUNT, the number of contiguous Key variants
                    let key = unsafe { std::mem::transmute::<u8, Key>(k as u8) };
                    if key == Key::Escape && self.mods == 0 {
                        st.recording = false;
                        break;
                    }
                    if (key == Key::Backspace || key == Key::Delete) && self.mods == 0 {
                        changed = combo.key != Key::None;
                        *combo = KeyCombo::default();
                        st.recording = false;
                        break;
                    }
                    if key == Key::Tab && self.mods == 0 {
                        st.recording = false;
                        break;
                    }
                    changed = combo.key != key || combo.mods != self.mods;
                    combo.key = key;
                    combo.mods = self.mods;
                    st.recording = false;
                    break;
                }
                self.text_in.clear();
                self.wakeup_after(0.05);
                self.animating = true;
            }
        }
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        self.tween(&mut st.rec, if st.recording { 1.0 } else { 0.0 }, T_STATE);
        let h = self.control_height(ControlSize::Md);
        let accent = if self.accent == Accent::Neutral {
            self.c(Token::Foreground)
        } else {
            self.c(Token::Accent)
        };
        let bx = self.node_new(id);
        {
            let (rc, surf, bc) = (
                fmin(self.theme.radius_control, h * 0.5),
                self.c(Token::Surface),
                mix(self.control_edge(st.hover), accent, st.rec),
            );
            let pt = self.tune(self.theme.pads.shortcut_recorder, o.padding, o.density);
            let bn = self.node(bx);
            bn.dir = Dir::Row as u8;
            bn.align = Align::Center as u8;
            bn.gap = 8.0;
            bn.h = px(h);
            bn.pad[1] = 8.0;
            bn.pad[3] = 12.0;
            pt.apply(&mut bn.pad);
            bn.radius = corners(rc);
            bn.bg = surf;
            bn.border = 1.0;
            bn.border_color = bc;
        }
        self.soft_width(bx, o.width, 220.0);
        self.mark_interactive(bx, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(bx);
        if st.recording {
            let dot = self.leaf(0, px(14.0), px(14.0));
            let (pt, phase, pc) = (st.rec, self.time, self.c(Token::Danger));
            self.node(dot).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let nr = ui.nodes[k].rect;
                let c = vec2(nr.x + nr.w * 0.5, nr.y + nr.h * 0.5);
                let pulse = 0.5 + 0.5 * (phase as f32 * 5.0).sin();
                ui.draw_circle(c, 3.5 + 3.0 * pulse, alpha(pc, 0.22 * pt));
                ui.draw_circle(c, 3.5, alpha(pc, pt));
            }));
            let mods = self.mods;
            let first = if mods != 0 {
                format!(
                    "{}\u{2026}",
                    shortcut_label(KeyCombo {
                        mods,
                        key: Key::None
                    })
                )
            } else {
                "Press a shortcut".to_string()
            };
            let fs = self.fsz(self.theme.text_sm);
            let c = self.c(Token::TextSecondary);
            let lt = self.text_node(first.as_bytes(), FONT_BODY, fs, c, false);
            if mods != 0 {
                let m = format!(
                    "{}{}{}{}",
                    if mods & MOD_CTRL != 0 { "Ctrl " } else { "" },
                    if mods & MOD_SUPER != 0 { "Super " } else { "" },
                    if mods & MOD_ALT != 0 { "Alt " } else { "" },
                    if mods & MOD_SHIFT != 0 { "Shift " } else { "" }
                );
                let t = self.arena_str(m.as_bytes());
                self.node(lt).text = t;
            }
            self.node(lt).line_height = 1.3;
            self.node(lt).w = FILL;
        } else if combo.key != Key::None {
            self.kbd(&shortcut_label(*combo));
            self.spacer();
            self.push_id(id_str);
            if self.icon_button(
                icons::X,
                ButtonOpts {
                    size: ControlSize::Sm,
                    tooltip: Some("Clear"),
                    ..Default::default()
                },
            ) {
                *combo = KeyCombo::default();
                changed = true;
            }
            self.pop_id();
            let ln = self.last_node;
            self.node(ln).w = px(24.0);
            self.node(ln).h = px(24.0);
        } else {
            let fs = self.fsz(self.theme.text_sm);
            let m = self.c(Token::TextMuted);
            let lt = self.text_node(
                o.placeholder.unwrap_or("Click to record").as_bytes(),
                FONT_BODY,
                fs,
                m,
                false,
            );
            self.node(lt).line_height = 1.3;
            self.node(lt).w = FILL;
            self.icon_node(icons::KEYBOARD, 16.0, m);
        }
        self.close();
        self.focus_ring(
            bx,
            if r.focus_visible && !st.recording {
                1.0
            } else {
                0.0
            },
        );
        self.last_id = id;
        changed
    }
}
