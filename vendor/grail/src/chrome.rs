//! App chrome: the menu bar, toolbar, status bar and document tabs of a desktop
//! style window. Menus reuse the dropdown menu machinery of
//! overlay.rs; the tabs reuse the reorder pattern of the reorderable list, laid
//! on its side.
use crate::ctx::*;
use crate::layout::*;
use crate::theme::{alpha, mix};
use crate::widgets::ScrollState;
use crate::*;
use std::rc::Rc;

/// The menu bar and toolbar being built (they do not nest).
#[derive(Default)]
struct ChromeSlots {
    bar: Id, // 0 = none
    tb: Option<ToolbarBuild>,
}
const SLOTS_ID: u32 = 0xC4203E5;

fn r_item(ui: &Ctx) -> f32 {
    fmax(6.0, ui.theme.radius_panel - 6.0)
}
fn r_control(ui: &Ctx, h: f32) -> f32 {
    fmin(ui.theme.radius_control, h * 0.5)
}

/// A hairline along one edge of a bar.
fn bar_edge(ui: &mut Ctx, node: i32, top: bool) {
    let c = ui.c(Token::Border);
    ui.node(node).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
        let r = ui.nodes[k].rect;
        ui.draw_rect(
            rect(r.x, if top { r.y } else { r.y + r.h - 1.0 }, r.w, 1.0),
            corners(0.0),
            c,
        );
    }));
}

fn bar_row(ui: &mut Ctx, id: Id, pad_y: f32, pad_x: f32, edge: bool, top: bool) -> i32 {
    let row = ui.node_new(id);
    {
        let n = ui.node(row);
        n.dir = Dir::Row as u8;
        n.align = Align::Center as u8;
        n.gap = 2.0;
        n.pad[0] = pad_y;
        n.pad[2] = pad_y;
        n.pad[1] = pad_x;
        n.pad[3] = pad_x;
        n.w = FILL;
        n.self_align = Align::Stretch as u8;
        n.flags |= NF_CLIP;
    }
    if edge {
        bar_edge(ui, row, top);
    }
    row
}

fn key_for_char(c: u8) -> Option<Key> {
    // Key::A..Key::Z and Key::Num0..Key::Num9 are consecutive
    let k = if c.is_ascii_lowercase() {
        Key::A as u8 + (c - b'a')
    } else if c.is_ascii_uppercase() {
        Key::A as u8 + (c - b'A')
    } else if c.is_ascii_digit() {
        Key::Num0 as u8 + (c - b'0')
    } else {
        return None;
    };
    Some(unsafe { std::mem::transmute::<u8, Key>(k) })
}
fn lower(c: u8) -> u8 {
    c.to_ascii_lowercase()
}

impl Ctx {
    fn chrome_slots(&mut self) -> &'static mut ChromeSlots {
        self.st::<ChromeSlots>(SLOTS_ID)
    }

    /// True when an open popup sits above the layer being built, so the keys are its.
    fn keys_covered(&self) -> bool {
        let mut my_z = 0;
        for p in &self.popups {
            if p.id == self.current_layer {
                my_z = p.z;
            }
        }
        self.popups.iter().any(|p| p.open && p.z > my_z)
    }
}

// ===========================================================================
// Menu bar
// ===========================================================================

const BAR_MAX: usize = 16;

#[derive(Default)]
struct MenubarState {
    init: bool,
    open: i32, // open menu, -1 for none
    hl: i32,   // keyboard highlight while the bar has focus
    kbd: bool, // the bar has keyboard focus (Alt, F10, a mnemonic, Esc from a menu)
    alt_prev: bool,
    alt_armed: bool, // Alt pressed and released on its own toggles the bar
    esc: bool,       // Esc arrived this frame, before an open menu ate it
    alt_now: bool,
    count: i32, // menus built last frame
    trig: [Id; BAR_MAX],
    pid: [Id; BAR_MAX],
    mn: [u8; BAR_MAX],
    dis: [bool; BAR_MAX],
    saved_focus: Id, // restored when the bar lets go of the keyboard
    // while building
    build: i32,
    cur: i32,
    cur_was_open: bool,
}

#[derive(Default)]
struct TriggerState {
    hover: f32,
    focus: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MenuBarOpts {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub no_border: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MenuBarMenuOpts {
    /// Alt + this letter opens the menu (default: the first letter of the label)
    pub mnemonic: char,
    pub width: f32,
    pub disabled: bool,
}

fn bar_step(st: &MenubarState, from: i32, dir: i32) -> i32 {
    let n = if (st.count as usize) < BAR_MAX {
        st.count
    } else {
        BAR_MAX as i32
    };
    if n <= 0 {
        return -1;
    }
    let mut k = from;
    for _ in 0..n {
        k = ((k + dir) % n + n) % n;
        if !st.dis[k as usize] {
            return k;
        }
    }
    from
}

impl Ctx {
    fn bar_take_keys(&mut self, st: &mut MenubarState) {
        if st.kbd {
            return;
        }
        st.kbd = true;
        st.saved_focus = self.focus;
        self.focus = 0;
    }

    fn bar_release_keys(&mut self, st: &mut MenubarState) {
        if !st.kbd {
            return;
        }
        st.kbd = false;
        if self.focus == 0 {
            self.focus = st.saved_focus;
        }
        st.saved_focus = 0;
    }

    fn bar_open(&mut self, st: &mut MenubarState, k: i32, keys: bool) {
        if st.open >= 0 && st.open != k {
            self.popup_set(st.pid[st.open as usize], false);
        }
        st.open = k;
        if k < 0 {
            return;
        }
        st.hl = k;
        self.popup_set(st.pid[k as usize], true);
        if let Some(pi) = self.popup_get(st.pid[k as usize], false) {
            self.popups[pi].at_mouse = false;
        }
        if keys {
            // opened from the keyboard: the first item is ready for Enter
            let nav = self.st::<crate::overlay::MenuNav>(st.pid[k as usize] ^ 0x4E4156);
            nav.highlight = 0;
            nav.keyboard = true;
        }
    }

    /// The open menu closed itself: Esc steps back to the bar, anything else
    /// (a chosen item, a click elsewhere) gives the keyboard back.
    fn bar_menu_closed(&mut self, st: &mut MenubarState, k: i32) {
        if st.open != k {
            return;
        }
        st.open = -1;
        if st.esc {
            self.bar_take_keys(st);
            st.hl = k;
        } else {
            self.bar_release_keys(st);
        }
    }

    /// File / Edit / View along the top of a window. Each menu holds the usual
    /// menu items. Once a menu is open, hovering another one switches to it. Alt
    /// (on its own) or F10 focuses the bar; arrows move between menus and items,
    /// Enter chooses, Esc steps back. Alt + a menu's mnemonic letter opens it.
    pub fn menu_bar_begin(&mut self, id_str: &str, o: MenuBarOpts) {
        let id = self.make_id(id_str);
        let st = self.st::<MenubarState>(id);
        if !st.init {
            st.open = -1;
            st.init = true;
        }
        let n = if (st.count as usize) < BAR_MAX {
            st.count
        } else {
            BAR_MAX as i32
        };
        if st.open >= n {
            st.open = -1;
        }
        if st.hl >= n {
            st.hl = 0;
        }
        st.esc = self.key_pressed(Key::Escape);
        // the bar cleared the focus when it took the keys; anything focused since
        // (Tab, a click) means the keyboard moved on
        if st.kbd && self.focus != 0 {
            st.kbd = false;
            st.saved_focus = 0;
        }
        // closed by something we did not see (another popup, a context menu)
        if st.open >= 0 {
            let open = self
                .popup_get(st.pid[st.open as usize], false)
                .map(|i| self.popups[i].open)
                .unwrap_or(false);
            if !open {
                st.open = -1;
                self.bar_release_keys(st);
            }
        }
        let mut covered_by_other = false; // a popup that is not ours is on top
        if st.open >= 0 {
            let mine = self.popup_get(st.pid[st.open as usize], false);
            for i in 0..self.popups.len() {
                let p = self.popups[i];
                if let Some(m) = mine {
                    if i != m && p.open && p.z > self.popups[m].z {
                        covered_by_other = true;
                    }
                }
            }
        } else {
            covered_by_other = self.keys_covered();
        }

        // Alt on its own (pressed and released with nothing in between) or F10
        let mods = self.mods;
        let alt = mods & MOD_ALT != 0;
        let mut other = self.mpressed[0] || self.mpressed[1] || self.mpressed[2];
        let mut k = 1;
        while k < KEY_COUNT && !other {
            if self.kpressed[k] != 0 {
                other = true;
            }
            k += 1;
        }
        if alt && !st.alt_prev {
            st.alt_armed = true;
        }
        if other || !self.window_focused {
            st.alt_armed = false; // Alt+Tab away is not a tap
        }
        let mut toggle =
            self.key_pressed(Key::F10) && mods & (MOD_CTRL | MOD_ALT | MOD_SUPER | MOD_SHIFT) == 0;
        if !alt && st.alt_prev && st.alt_armed {
            toggle = true;
        }
        if !alt {
            st.alt_armed = false;
        }
        st.alt_prev = alt;
        st.alt_now = alt;
        if toggle && n > 0 && !covered_by_other {
            self.kpressed[Key::F10 as usize] = 0;
            if st.open >= 0 || st.kbd {
                self.bar_open(st, -1, false);
                self.bar_release_keys(st);
            } else {
                self.bar_take_keys(st);
                st.hl = if st.dis[0] { bar_step(st, 0, 1) } else { 0 };
            }
        }

        // mnemonics: Alt+letter anywhere, the bare letter while the bar has focus
        if n > 0 && !covered_by_other {
            let alt_only = alt && mods & (MOD_CTRL | MOD_SUPER) == 0;
            let bare = st.kbd && st.open < 0 && mods & (MOD_CTRL | MOD_ALT | MOD_SUPER) == 0;
            if alt_only || bare {
                for k in 0..n {
                    let Some(key) = key_for_char(st.mn[k as usize]) else {
                        continue;
                    };
                    if st.dis[k as usize] || !self.key_pressed(key) {
                        continue;
                    }
                    self.kpressed[key as usize] = 0;
                    st.alt_armed = false;
                    self.bar_take_keys(st);
                    self.bar_open(st, k, true);
                    break;
                }
            }
        }

        // keys while the bar has focus and no menu is open
        if st.kbd && st.open < 0 && n > 0 && !covered_by_other {
            if self.key_pressed(Key::Left) {
                st.hl = bar_step(st, st.hl, -1);
                self.kpressed[Key::Left as usize] = 0;
            }
            if self.key_pressed(Key::Right) {
                st.hl = bar_step(st, st.hl, 1);
                self.kpressed[Key::Right as usize] = 0;
            }
            if self.key_pressed(Key::Home) {
                st.hl = bar_step(st, n - 1, 1);
                self.kpressed[Key::Home as usize] = 0;
            }
            if self.key_pressed(Key::End) {
                st.hl = bar_step(st, 0, -1);
                self.kpressed[Key::End as usize] = 0;
            }
            if self.key_pressed(Key::Enter)
                || self.key_pressed(Key::Space)
                || self.key_pressed(Key::Down)
                || self.key_pressed(Key::Up)
            {
                self.kpressed[Key::Enter as usize] = 0;
                self.kpressed[Key::Space as usize] = 0;
                self.kpressed[Key::Down as usize] = 0;
                self.kpressed[Key::Up as usize] = 0;
                if st.hl >= 0 && !st.dis[st.hl as usize] {
                    self.bar_open(st, st.hl, true);
                }
            }
            if self.key_pressed(Key::Escape) {
                self.kpressed[Key::Escape as usize] = 0;
                self.bar_release_keys(st);
            }
            if self.key_pressed(Key::Tab) {
                self.bar_release_keys(st);
            }
        }

        // Left and Right in an open menu move to the neighbouring menu
        if st.open >= 0 && n > 1 && !covered_by_other {
            let dir = if self.key_pressed(Key::Left) {
                -1
            } else if self.key_pressed(Key::Right) {
                1
            } else {
                0
            };
            if dir != 0 {
                self.kpressed[Key::Left as usize] = 0;
                self.kpressed[Key::Right as usize] = 0;
                let to = bar_step(st, st.open, dir);
                self.bar_open(st, to, true);
            }
        }

        // the pointer: press opens or closes, hovering switches while one is open
        let mut hov = -1;
        for k in 0..n {
            if st.trig[k as usize] != 0 && self.hot == st.trig[k as usize] {
                hov = k;
            }
        }
        if self.mpressed[MouseButton::Left as usize] {
            if hov >= 0 && !st.dis[hov as usize] {
                let close = st.open == hov;
                self.bar_release_keys(st);
                self.bar_open(st, if close { -1 } else { hov }, false);
            } else if hov < 0 && st.kbd && st.open < 0 {
                self.bar_release_keys(st);
            }
        } else if st.open >= 0
            && hov >= 0
            && hov != st.open
            && !st.dis[hov as usize]
            && (self.mx != self.pmx || self.my != self.pmy)
        {
            self.bar_open(st, hov, false);
        }

        let row = bar_row(self, id, 3.0, 6.0, !o.no_border, false);
        self.tune(self.theme.pads.menu_bar, o.padding, o.density)
            .apply(&mut self.node(row).pad);
        self.open(row);
        self.push_id(id_str);
        st.build = 0;
        self.chrome_slots().bar = id;
    }

    pub fn menu_bar_end(&mut self) {
        let bar = self.chrome_slots().bar;
        if bar == 0 {
            return;
        }
        let st = self.st::<MenubarState>(bar);
        st.count = if (st.build as usize) < BAR_MAX {
            st.build
        } else {
            BAR_MAX as i32
        };
        for k in st.count as usize..BAR_MAX {
            st.trig[k] = 0;
        }
        self.pop_id();
        self.close();
        self.chrome_slots().bar = 0;
    }

    /// Scope form of `menu_bar_begin` / `menu_bar_end`.
    pub fn menu_bar(&mut self, id_str: &str, o: MenuBarOpts, f: impl FnOnce(&mut Ctx)) {
        self.menu_bar_begin(id_str, o);
        f(self);
        self.menu_bar_end();
    }

    /// One menu of the bar. Returns true while its items should be built; call
    /// `menu_bar_menu_end` only then.
    pub fn menu_bar_menu_begin(&mut self, label: &str, o: MenuBarMenuOpts) -> bool {
        let bar = self.chrome_slots().bar;
        if bar == 0 {
            return false;
        }
        let st = self.st::<MenubarState>(bar);
        let k = st.build;
        st.build += 1;
        if k as usize >= BAR_MAX {
            return false;
        }
        let tid = self.make_id(label);
        let pid = tid ^ 0x3E40B4;
        let disabled = o.disabled || self.is_disabled();
        let len = display_len(label);
        let lb = label.as_bytes();
        let mut mn = if o.mnemonic != '\0' {
            o.mnemonic as u8
        } else {
            0
        };
        if mn == 0 {
            let mut i = 0;
            while i < len && mn == 0 {
                if key_for_char(lb[i]).is_some() {
                    mn = lb[i];
                }
                i += 1;
            }
        }
        st.trig[k as usize] = tid;
        st.pid[k as usize] = pid;
        st.mn[k as usize] = mn;
        st.dis[k as usize] = disabled;

        self.push_disabled(disabled);
        let r = self.interact(tid, IF_KEEP_FOCUS);
        self.pop_disabled();
        let open = st.open == k;
        let hl = st.kbd && st.open < 0 && st.hl == k;
        let ts = self.st::<TriggerState>(tid);
        self.tween(
            &mut ts.hover,
            if (r.hovered && st.open < 0) || hl {
                1.0
            } else {
                0.0
            },
            T_HOVER,
        );
        self.tween(&mut ts.focus, if hl { 1.0 } else { 0.0 }, T_FOCUS);

        let h = self.control_height(ControlSize::Sm);
        let i = self.node_new(tid);
        let rc = r_control(self, h);
        let bg = if open {
            self.c(Token::Active)
        } else {
            alpha(self.c(Token::Hover), ts.hover)
        };
        {
            let pt = self.tune(self.theme.pads.menu_bar_item, Pad::NONE, None);
            let n = self.node(i);
            n.dir = Dir::Row as u8;
            n.align = Align::Center as u8;
            n.h = px(h);
            n.pad[1] = 10.0;
            n.pad[3] = 10.0;
            pt.apply(&mut n.pad);
            n.radius = corners(rc);
            // a trigger that anchors a menu answers with color, not scale
            n.bg = bg;
            n.opacity = if disabled { DISABLED } else { 1.0 };
            n.self_align = ALIGN_NOSTRETCH;
        }
        self.mark_interactive(i, 0);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(i);
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        let t = self.text_node(&lb[..len], FONT_BODY, fs, fg, false);
        self.node(t).line_height = 1.3;
        if mn != 0 && (st.kbd || st.alt_now) && !disabled {
            let mut at: i32 = -1;
            let mut c = 0;
            while c < len && at < 0 {
                if lower(lb[c]) == lower(mn) {
                    at = c as i32;
                }
                c += 1;
            }
            if at >= 0 {
                let at = at as usize;
                let text = lb[..len].to_vec();
                self.node(t).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                    let n = &ui.nodes[k];
                    let (nr, nf, nfs) = (n.rect, n.font, n.font_size);
                    let x0 = nr.x + ui.text_width(nf, nfs, &text[..at], false);
                    let w = ui.text_width(nf, nfs, &text[at..at + 1], false);
                    let fh = ui.font_line_height(nf, nfs);
                    let base = nr.y + (nr.h - fh) * 0.5 + ui.font_ascent(nf, nfs);
                    ui.draw_rect(rect(x0, (base + 2.0).floor(), w, 1.0), corners(0.0), fg);
                }));
                self.node(t).flags |= NF_PAINT_AFTER;
            }
        }
        self.close();
        self.focus_ring(i, ts.focus);
        self.last_id = tid;
        self.last_node = i;

        let pi = self.popup_get(pid, false);
        if let Some(p) = pi {
            if self.popups[p].open != open {
                self.popup_set(pid, open);
            }
        }
        let was_open = pi.map(|p| self.popups[p].open).unwrap_or(false);
        let shown = self.popup_begin(
            pid,
            tid,
            Placement::BottomStart as u8,
            o.width,
            6.0,
            0.0,
            true,
        );
        if was_open && !pi.map(|p| self.popups[p].open).unwrap_or(false) {
            self.bar_menu_closed(st, k); // Esc or a click elsewhere
        }
        st.cur = k;
        st.cur_was_open = pi.map(|p| self.popups[p].open).unwrap_or(false);
        self.last_id = tid;
        shown
    }

    pub fn menu_bar_menu_end(&mut self) {
        self.popup_end();
        let bar = self.chrome_slots().bar;
        if bar == 0 {
            return;
        }
        let st = self.st::<MenubarState>(bar);
        if !st.cur_was_open || st.cur < 0 || st.cur as usize >= BAR_MAX {
            return;
        }
        let open = self
            .popup_get(st.pid[st.cur as usize], false)
            .map(|i| self.popups[i].open)
            .unwrap_or(false);
        if !open {
            let cur = st.cur;
            self.bar_menu_closed(st, cur); // an item was chosen
        }
    }

    /// Scope form of a bar menu: `f` builds the items while the menu is shown.
    pub fn menu_bar_menu(&mut self, label: &str, o: MenuBarMenuOpts, f: impl FnOnce(&mut Ctx)) {
        if self.menu_bar_menu_begin(label, o) {
            f(self);
            self.menu_bar_menu_end();
        }
    }
}

// ===========================================================================
// Toolbar
// ===========================================================================

const TOOL_GAP: f32 = 2.0;
const TOOL_OVERFLOW_MAX: usize = 64;

#[derive(Default)]
struct ToolbarState {
    total: f32,
    fire: i32,
}

struct ToolEntry {
    label: Option<String>,
    icon: Option<String>,
    disabled: bool,
    checked: bool,
    sep: bool,
    index: i32,
}

struct ToolbarBuild {
    id: Id,
    st: &'static mut ToolbarState,
    x: f32,
    budget: f32,
    hiding: bool,
    any: bool,
    index: i32,
    over: Vec<ToolEntry>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ToolbarOpts {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub no_border: bool,
}

#[derive(Default)]
pub struct ToolOpts<'a> {
    /// text on the button (the icon may be absent); also its name in the overflow menu
    pub label: Option<&'a str>,
    /// the name of an icon only button
    pub tooltip: Option<&'a str>,
    /// shown in the tooltip, e.g. "Ctrl B"
    pub shortcut: Option<&'a str>,
    /// toggle button: flipped on click, shown pressed while true
    pub toggle: Option<&'a mut bool>,
    pub disabled: bool,
}

/// Room for one more item of width w? Items are measured the same way every
/// frame, visible or not, so the total (and the overflow decision) is stable.
fn tool_place(b: &mut ToolbarBuild, w: f32) -> bool {
    b.x += (if b.any { TOOL_GAP } else { 0.0 }) + w;
    b.any = true;
    if !b.hiding && b.x > b.budget {
        b.hiding = true;
    }
    !b.hiding
}

impl Ctx {
    /// A row of compact icon buttons, toggles, separators and small text buttons.
    /// Icon only buttons show their tooltip as their name. Items that do not fit
    /// collapse, from the end, into a "more" menu; an item chosen there returns
    /// true on the next frame.
    pub fn toolbar_begin(&mut self, id_str: &str, o: ToolbarOpts) {
        let id = self.make_id(id_str);
        let st = self.st::<ToolbarState>(id);
        let h = self.control_height(ControlSize::Sm);
        let pad_x = 6.0;
        let mut budget = 1e9f32;
        if self.has_prev_rect(id) {
            let avail = self.prev_rect(id).w - 2.0 * pad_x;
            if st.total > avail + 0.5 {
                budget = avail - (h + TOOL_GAP); // leave room for "more"
            }
        }
        let b = ToolbarBuild {
            id,
            st,
            x: 0.0,
            budget,
            hiding: false,
            any: false,
            index: 0,
            over: Vec::new(),
        };
        let row = bar_row(self, id, 3.0, pad_x, !o.no_border, false);
        self.tune(self.theme.pads.toolbar, o.padding, o.density)
            .apply(&mut self.node(row).pad);
        self.open(row);
        self.push_id(id_str);
        self.chrome_slots().tb = Some(b);
    }

    fn tool_overflow(
        b: &mut ToolbarBuild,
        label: Option<&str>,
        icon: Option<&str>,
        disabled: bool,
        checked: bool,
        sep: bool,
        index: i32,
    ) {
        if b.over.len() >= TOOL_OVERFLOW_MAX {
            return;
        }
        b.over.push(ToolEntry {
            label: label.map(|s| s.to_string()),
            icon: icon.map(|s| s.to_string()),
            disabled,
            checked,
            sep,
            index,
        });
    }

    /// An icon button (or a text button when `label` is set). True when clicked.
    pub fn toolbar_button<'a>(
        &mut self,
        icon: impl Into<Option<&'a str>>,
        mut o: ToolOpts<'a>,
    ) -> bool {
        let icon: Option<&str> = icon.into();
        let slots = self.chrome_slots();
        let mut tb = slots.tb.take();
        let index = match tb.as_mut() {
            Some(b) => {
                let i = b.index;
                b.index += 1;
                i
            }
            None => 0,
        };
        let fired = tb.as_ref().is_some_and(|b| b.st.fire == index + 1); // chosen from the overflow menu last frame
        if fired {
            tb.as_mut().unwrap().st.fire = 0;
        }
        let has_label = o.label.is_some_and(|l| display_len(l) > 0);
        let h = self.control_height(ControlSize::Sm);
        let mut w = h;
        if has_label {
            // the same measure as a small button: padding, icon, gap, label
            let l = o.label.unwrap();
            let fs = self.fsz(self.theme.text_sm);
            w = 22.0 + self.text_width(FONT_MEDIUM, fs, &l.as_bytes()[..display_len(l)], false);
            if icon.is_some() {
                w += 14.0 + 6.0;
            }
        }
        let on = o.toggle.as_ref().is_some_and(|t| **t);
        let disabled = o.disabled || self.is_disabled();
        let mut clicked = false;
        let place = match tb.as_mut() {
            Some(b) => tool_place(b, w),
            None => true,
        };
        if place {
            let mut bo = ButtonOpts {
                variant: ButtonVariant::Ghost,
                size: ControlSize::Sm,
                disabled: o.disabled,
                selected: on,
                tooltip: o.tooltip,
                shortcut: o.shortcut,
                ..Default::default()
            };
            if has_label {
                bo.icon = icon;
                clicked = self.button(o.label.unwrap(), bo);
            } else {
                if bo.tooltip.is_none() {
                    bo.tooltip = o.label;
                }
                clicked = self.icon_button(icon.unwrap_or(icons::CIRCLE), bo);
            }
        } else if let Some(b) = tb.as_mut() {
            let name = if has_label {
                o.label.unwrap()
            } else if let Some(t) = o.tooltip {
                t
            } else {
                ""
            };
            Self::tool_overflow(b, Some(name), icon, disabled, on, false, index);
        }
        if fired && !disabled {
            clicked = true;
        }
        if clicked {
            if let Some(t) = o.toggle.as_mut() {
                **t = !**t;
            }
        }
        self.chrome_slots().tb = tb;
        clicked
    }

    pub fn toolbar_separator(&mut self) {
        let h = self.control_height(ControlSize::Sm);
        let mut tb = self.chrome_slots().tb.take();
        if let Some(b) = tb.as_mut() {
            if !tool_place(b, 1.0 + 2.0 * 5.0) {
                Self::tool_overflow(b, None, None, false, false, true, -1);
                self.chrome_slots().tb = tb;
                return;
            }
        }
        self.chrome_slots().tb = tb;
        let bx = self.node_new(0);
        self.node(bx).pad[1] = 5.0;
        self.node(bx).pad[3] = 5.0;
        self.tune(self.theme.pads.toolbar_separator, Pad::NONE, None)
            .apply(&mut self.node(bx).pad);
        self.node(bx).self_align = Align::Center as u8;
        self.open(bx);
        let l = self.leaf(0, px(1.0), px((h * 0.55).round()));
        let bc = self.c(Token::Border);
        self.node(l).bg = bc;
        self.close();
    }

    /// Pushes the following items to the right.
    pub fn toolbar_spacer(&mut self) {
        if self.chrome_slots().tb.as_ref().is_some_and(|b| b.hiding) {
            return;
        }
        self.spacer();
    }

    pub fn toolbar_end(&mut self) {
        let Some(b) = self.chrome_slots().tb.take() else {
            return;
        };
        b.st.total = b.x;
        if !b.over.is_empty() {
            let pid = b.id ^ 0x0F10F;
            let p = self.popup_get(pid, true);
            let open = p.map(|i| self.popups[i].open).unwrap_or(false);
            let bo = ButtonOpts {
                variant: ButtonVariant::Ghost,
                size: ControlSize::Sm,
                selected: open,
                tooltip: Some("More tools"),
                ..Default::default()
            };
            let clicked = self.icon_button(icons::ELLIPSIS, bo);
            let ln = self.last_node;
            self.node(ln).scale = 1.0; // a menu trigger answers with color
            let anchor = self.last_id;
            let key_activate = self.focus == anchor
                && self.focus_visible
                && (self.key_pressed(Key::Enter) || self.key_pressed(Key::Space));
            if clicked && p.is_some() && !(open && key_activate) {
                self.popup_set(pid, !open);
            }
            let now_open = p.map(|i| self.popups[i].open).unwrap_or(false);
            if p.is_some()
                && !now_open
                && self.focus == anchor
                && self.focus_visible
                && self.key_pressed(Key::Down)
            {
                self.popup_set(pid, true);
            }
            if self.popup_begin(pid, anchor, Placement::BottomEnd as u8, 0.0, 6.0, 0.0, true) {
                let mut pending_sep = false;
                let mut any = false;
                for e in &b.over {
                    if e.sep {
                        pending_sep = any;
                        continue;
                    }
                    if pending_sep {
                        self.menu_separator();
                        pending_sep = false;
                    }
                    let mo = MenuItemOpts {
                        icon: e.icon.as_deref(),
                        disabled: e.disabled,
                        checked: e.checked,
                        ..Default::default()
                    };
                    self.push_id_int(e.index);
                    let label = match e.label.as_deref() {
                        Some(l) if !l.is_empty() => l,
                        _ => "Tool",
                    };
                    if self.menu_item_ex(label, mo) {
                        b.st.fire = e.index + 1;
                    }
                    self.pop_id();
                    any = true;
                }
                self.popup_end();
            }
        }
        self.pop_id();
        self.close();
    }

    /// Scope form of `toolbar_begin` / `toolbar_end`.
    pub fn toolbar(&mut self, id_str: &str, o: ToolbarOpts, f: impl FnOnce(&mut Ctx)) {
        self.toolbar_begin(id_str, o);
        f(self);
        self.toolbar_end();
    }
}

// ===========================================================================
// Status bar
// ===========================================================================

const STATUS_ITEM_H: f32 = 22.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct StatusBarOpts {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub no_border: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct StatusItemOpts<'a> {
    pub icon: Option<&'a str>,
    /// colors the icon
    pub tone: Tone,
    pub tooltip: Option<&'a str>,
    pub disabled: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct StatusProgressOpts<'a> {
    pub label: Option<&'a str>,
    pub indeterminate: bool,
    /// default 64
    pub width: f32,
}

#[derive(Default)]
struct StatusItemState {
    hover: f32,
    focus: f32,
}

impl Ctx {
    /// A thin bar along the bottom of a window, with a hairline on top and no
    /// fill of its own (put it in a box with the background you want).
    pub fn status_bar_begin(&mut self, id_str: &str, o: StatusBarOpts) {
        let id = self.make_id(id_str);
        let row = bar_row(self, id, 3.0, 6.0, !o.no_border, true);
        self.tune(self.theme.pads.status_bar, o.padding, o.density)
            .apply(&mut self.node(row).pad);
        self.node(row).gap = 4.0;
        self.open(row);
        self.push_id(id_str);
    }

    pub fn status_bar_end(&mut self) {
        self.pop_id();
        self.close();
    }

    /// Scope form of `status_bar_begin` / `status_bar_end`.
    pub fn status_bar(&mut self, id_str: &str, o: StatusBarOpts, f: impl FnOnce(&mut Ctx)) {
        self.status_bar_begin(id_str, o);
        f(self);
        self.status_bar_end();
    }

    /// Sends the rest to the right edge.
    pub fn status_bar_spacer(&mut self) {
        self.spacer();
    }

    fn status_row(&mut self, id: Id) -> i32 {
        let i = self.node_new(id);
        let pt = self.tune(self.theme.pads.status_item, Pad::NONE, None);
        let n = self.node(i);
        n.dir = Dir::Row as u8;
        n.align = Align::Center as u8;
        n.gap = 6.0;
        n.h = px(STATUS_ITEM_H);
        n.pad[1] = 6.0;
        n.pad[3] = 6.0;
        pt.apply(&mut n.pad);
        n.radius = corners(R_SMALL);
        n.self_align = ALIGN_NOSTRETCH;
        i
    }

    fn status_label(&mut self, text: &str, c: Color) {
        let fs = self.fsz(self.theme.text_sm);
        let t = self.text_node(
            &text.as_bytes()[..display_len(text)],
            FONT_BODY,
            fs,
            c,
            false,
        );
        self.node(t).line_height = 1.3;
        self.node(t).flags |= NF_TABULAR; // "Ln 12, Col 4" keeps its width as it counts
    }

    /// A message; `tone` colors its icon.
    pub fn status_bar_text(&mut self, text: &str, o: StatusItemOpts) {
        let i = self.status_row(0);
        self.open(i);
        if let Some(ic) = o.icon {
            let c = if o.tone != Tone::Neutral {
                self.tone_color(o.tone)
            } else {
                self.c(Token::TextSecondary)
            };
            self.icon_node(ic, 12.0, c);
        }
        let c = self.c(Token::TextSecondary);
        self.status_label(text, c);
        self.close();
    }

    /// A small clickable item ("Ln 12, Col 4", "UTF-8"). Returns true when clicked.
    pub fn status_bar_item(&mut self, label: &str, o: StatusItemOpts) -> bool {
        let key = if !label.is_empty() {
            label
        } else if let Some(t) = o.tooltip {
            t
        } else {
            "#status-item"
        };
        let id = self.make_id(key);
        let disabled = o.disabled || self.is_disabled();
        self.push_disabled(disabled);
        let r = self.interact(id, IF_FOCUSABLE);
        self.pop_disabled();
        let st = self.st::<StatusItemState>(id);
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        self.tween(
            &mut st.focus,
            if r.focus_visible { 1.0 } else { 0.0 },
            T_FOCUS,
        );
        let i = self.status_row(id);
        let bg = if r.pressed {
            self.c(Token::Active)
        } else {
            alpha(self.c(Token::Hover), st.hover)
        };
        {
            let n = self.node(i);
            n.bg = bg;
            n.opacity = if disabled { DISABLED } else { 1.0 };
        }
        self.mark_interactive(i, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(i);
        let fg = mix(
            self.c(Token::TextSecondary),
            self.c(Token::Foreground),
            st.hover,
        );
        if let Some(ic) = o.icon {
            let c = if o.tone != Tone::Neutral {
                self.tone_color(o.tone)
            } else {
                fg
            };
            self.icon_node(ic, 12.0, c);
        }
        if !label.is_empty() && display_len(label) > 0 {
            self.status_label(label, fg);
        }
        self.close();
        self.focus_ring(i, st.focus);
        self.last_id = id;
        self.last_node = i;
        if let Some(t) = o.tooltip {
            self.tooltip(t);
        }
        r.clicked && !disabled
    }

    /// A small progress bar with an optional label. `value` is 0..1.
    pub fn status_bar_progress(&mut self, value: f32, o: StatusProgressOpts) {
        let i = self.status_row(0);
        self.node(i).gap = 8.0;
        self.open(i);
        if let Some(l) = o.label {
            let c = self.c(Token::TextSecondary);
            self.status_label(l, c);
        }
        let bar = self.leaf(0, px(if o.width > 0.0 { o.width } else { 64.0 }), px(4.0));
        self.node(bar).self_align = Align::Center as u8;
        let aid = self.position_id(0x57A7);
        let v = self.animate(aid, clampf(value, 0.0, 1.0));
        let indeterminate = o.indeterminate;
        let time = self.time;
        let motion = self.theme.motion;
        let track = self.c(Token::ControlTrack);
        let fill = self.c(Token::ControlOn);
        self.node(bar).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let r = ui.nodes[k].rect;
            let rad = r.h * 0.5;
            ui.draw_rect(r, corners(rad), track);
            if indeterminate {
                let w = r.w * 0.4;
                let mut x = r.x + (r.w - w) * 0.5; // reduced motion: a still segment in the middle
                if motion > 0.0 {
                    let t = ((time * 0.75 / motion as f64) % 1.0) as f32;
                    x = r.x - w + (r.w + w) * (t * t * (3.0 - 2.0 * t));
                    ui.animating = true;
                }
                ui.push_clip(r);
                ui.draw_rect(rect(x, r.y, w, r.h), corners(rad), fill);
                ui.pop_clip();
            } else if v > 0.0 {
                ui.draw_rect(rect(r.x, r.y, fmax(r.h, r.w * v), r.h), corners(rad), fill);
            }
        }));
        self.close();
    }
}

// ===========================================================================
// Document tabs
// ===========================================================================

const DTAB_H: f32 = 32.0;
const DTAB_GAP: f32 = 2.0;

#[derive(Default)]
struct DtabsState {
    init: bool,
    from: i32, // dragged tab and where it would land, -1 when idle
    to: i32,
    grab: f32,
    press_x: f32,
    pending: bool,
    press_pos: i32,
    lift: Spring,
    last_sel: i32, // last selected + 1, to scroll a new selection into view
    seq: u32,      // bumped on a drop so every tab re-seats once
    seq_frame: u64,
    dropped: Id,
    drop_off: f32,
}

#[derive(Default)]
struct DtabState {
    hover: f32,
    slot_hover: f32,
    xshow: f32,
    focus: f32,
    x: Spring,
    seq: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DocTab<'a> {
    pub title: &'a str,
    pub icon: Option<&'a str>,
    pub tooltip: Option<&'a str>,
    pub dirty: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DocTabsOpts {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    /// answer Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+PageUp/Down and Ctrl+W from anywhere
    pub shortcuts: bool,
    pub no_close: bool,
    pub no_reorder: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct DocTabsResult {
    /// `selected` changed (click, keys or a move)
    pub changed: bool,
    /// tab to close, or -1
    pub close: i32,
    /// move the tab at move_from to move_to, or -1
    pub move_from: i32,
    pub move_to: i32,
}

impl Ctx {
    /// Editor style tabs. Clicking selects (`selected` is updated), the x or a
    /// middle click asks to close, dragging reorders, and the strip scrolls
    /// sideways when the tabs do not fit. A dirty tab shows a dot that turns into
    /// the close button under the pointer. Tabs keep their state by title, so give
    /// two tabs with the same name a key: "main.c##src". The component never
    /// removes or moves your tabs itself: it reports a close or a move in the
    /// result and you apply it (selection already follows a move).
    pub fn doc_tabs(
        &mut self,
        id_str: &str,
        tabs: &[DocTab],
        selected: &mut i32,
        o: DocTabsOpts,
    ) -> DocTabsResult {
        let mut res = DocTabsResult {
            changed: false,
            close: -1,
            move_from: -1,
            move_to: -1,
        };
        let count = tabs.len() as i32;
        let id = self.make_id(id_str);
        let st = self.st::<DtabsState>(id);
        if !st.init {
            st.from = -1;
            st.init = true;
        }
        if st.from >= count {
            st.from = -1;
            st.pending = false;
        }
        if st.press_pos >= count {
            st.pending = false;
        }
        self.push_id(id_str);

        // identities and last frame's geometry
        let nn = if count > 0 { count as usize } else { 1 };
        let mut tid = vec![0 as Id; nn];
        let mut left = vec![0.0f32; nn];
        let mut wid = vec![0.0f32; nn];
        let mut have = count > 0;
        for k in 0..count as usize {
            let t = tabs[k].title;
            tid[k] = if !t.is_empty() {
                self.make_id(t)
            } else {
                hash(&(k as i32).to_le_bytes(), id ^ 0xD7B)
            };
            if !self.has_prev_rect(tid[k]) {
                have = false;
                left[k] = 0.0;
                wid[k] = 0.0;
                continue;
            }
            let r = self.prev_rect(tid[k]);
            left[k] = r.x;
            wid[k] = r.w;
        }
        let mut sel = *selected;
        let mut valid = sel >= 0 && sel < count;

        // window wide shortcuts (opt in)
        if o.shortcuts && count > 0 {
            if self.shortcut(MOD_CTRL, Key::Tab) || self.shortcut(MOD_CTRL, Key::PageDown) {
                sel = if valid { (sel + 1) % count } else { 0 };
                self.kpressed[Key::Tab as usize] = 0;
                self.kpressed[Key::PageDown as usize] = 0;
            }
            if self.shortcut(MOD_CTRL | MOD_SHIFT, Key::Tab) || self.shortcut(MOD_CTRL, Key::PageUp)
            {
                sel = if valid {
                    (sel + count - 1) % count
                } else {
                    count - 1
                };
                self.kpressed[Key::Tab as usize] = 0;
                self.kpressed[Key::PageUp as usize] = 0;
            }
            if !o.no_close && valid && self.shortcut(MOD_PRIMARY, Key::W) {
                res.close = *selected;
                self.kpressed[Key::W as usize] = 0;
            }
            if sel != *selected && valid && self.focus == tid[*selected as usize] {
                self.focus = tid[sel as usize]; // focus follows when it was on the strip
            }
        }

        // keys on the focused tab (only the selected tab is in the Tab order)
        valid = *selected >= 0 && *selected < count;
        if valid && sel == *selected && self.focus == tid[sel as usize] && !self.keys_covered() {
            let m = self.mods & (MOD_CTRL | MOD_ALT | MOD_SUPER | MOD_SHIFT);
            let mut to = -1;
            let mut mv = false;
            if self.key_pressed(Key::Left) && sel > 0 {
                to = sel - 1;
                mv = m == MOD_SHIFT;
            }
            if self.key_pressed(Key::Right) && sel < count - 1 {
                to = sel + 1;
                mv = m == MOD_SHIFT;
            }
            if self.key_pressed(Key::Home) && m == 0 {
                to = 0;
            }
            if self.key_pressed(Key::End) && m == 0 {
                to = count - 1;
            }
            if to >= 0 && (m == 0 || mv) && to != sel {
                if mv && !o.no_reorder {
                    // selection follows below; the moved tab glides from its old slot
                    res.move_from = sel;
                    res.move_to = to;
                    if have {
                        let (s, t) = (sel as usize, to as usize);
                        let new_x = if to > sel {
                            left[t] + wid[t] - wid[s]
                        } else {
                            left[t]
                        };
                        st.dropped = tid[s];
                        st.drop_off = left[s] - new_x;
                        st.seq += 1;
                        st.seq_frame = self.frame + 1;
                    }
                } else if !mv {
                    self.focus = tid[to as usize];
                    sel = to;
                }
                self.focus_visible = true;
            }
            if self.key_pressed(Key::Delete) && !o.no_close && m == 0 {
                res.close = sel;
                self.focus_visible = true;
            }
            self.kpressed[Key::Left as usize] = 0;
            self.kpressed[Key::Right as usize] = 0;
            self.kpressed[Key::Home as usize] = 0;
            self.kpressed[Key::End as usize] = 0;
        }

        // dragging: the pattern of the reorderable list, along x
        let mut pose_from = -1;
        let mut pose_to = -1;
        let mut pose_x = 0.0f32;
        if !o.no_reorder {
            if st.pending
                && self.mdown[0]
                && (self.mx - st.press_x).abs() > 4.0
                && have
                && st.press_pos < count
            {
                st.pending = false;
                st.from = st.press_pos;
                st.to = st.press_pos;
                st.grab = st.press_x - left[st.from as usize];
            }
            if !self.mdown[0] {
                st.pending = false;
            }
            if st.from >= 0 && have {
                let from = st.from as usize;
                let lo = left[0];
                let hi = left[count as usize - 1] + wid[count as usize - 1] - wid[from];
                let x0 = clampf(self.mx - st.grab, lo, fmax(lo, hi));
                // tabs differ in width, so the leading edge decides: a tab is passed
                // once the dragged tab's edge crosses its middle
                let mut to = from as i32;
                for k in from as i32 + 1..count {
                    if x0 + wid[from] > left[k as usize] + wid[k as usize] * 0.5 {
                        to = k;
                    }
                }
                let mut k = from as i32 - 1;
                while k >= 0 {
                    if x0 < left[k as usize] + wid[k as usize] * 0.5 {
                        to = k;
                    }
                    k -= 1;
                }
                st.to = to;
                // near an edge of a strip that scrolls, keep scrolling
                let sid = id ^ 0xD0C7;
                let vr = self.prev_rect(sid);
                let ss = self.st::<ScrollState>(sid);
                if vr.w > 0.0 && ss.content_w > ss.view_w + 0.5 {
                    let edge = 28.0;
                    let speed = 520.0 * self.dt;
                    if self.mx < vr.x + edge {
                        ss.tx -= speed;
                        self.animating = true;
                    }
                    if self.mx > vr.x + vr.w - edge {
                        ss.tx += speed;
                        self.animating = true;
                    }
                }
                pose_from = from as i32;
                pose_to = to;
                pose_x = x0;
                if !self.mdown[0] {
                    let ds = self.st::<DtabState>(tid[from] ^ 0x1);
                    if to != from as i32 {
                        res.move_from = from as i32;
                        res.move_to = to;
                        let t = to as usize;
                        let new_x = if to > from as i32 {
                            left[t] + wid[t] - wid[from]
                        } else {
                            left[t]
                        };
                        st.dropped = tid[from];
                        st.drop_off = x0 - new_x;
                        st.seq += 1;
                        st.seq_frame = self.frame + 1;
                    } else {
                        ds.x.x = x0 - left[from]; // glides back to its slot
                        ds.x.v = 0.0;
                        pose_from = -1;
                        pose_to = -1;
                    }
                    st.from = -1;
                }
            }
            if st.from >= 0 && !self.mdown[0] {
                st.from = -1;
            }
            if st.from >= 0 {
                self.active = id; // keep the pointer while dragging
            }
        }
        self.spring(
            &mut st.lift,
            if st.from >= 0 { 1.0 } else { 0.0 },
            SPRING_SNAPPY,
        );

        // the strip scrolls sideways; a newly selected tab comes into view
        let vis_sel = *selected; // this frame is drawn in the order the app gave us
        let sid = id ^ 0xD0C7;
        let ss = self.st::<ScrollState>(sid);
        let shown_sel = sel;
        if shown_sel >= 0
            && shown_sel < count
            && st.last_sel != shown_sel + 1
            && ss.content_w > ss.view_w + 0.5
            && have
        {
            let vr = self.prev_rect(sid);
            if vr.w > 0.0 {
                let margin = 24.0;
                let (l, w) = (left[shown_sel as usize], wid[shown_sel as usize]);
                if l < vr.x {
                    ss.tx -= vr.x - l + margin;
                } else if l + w > vr.x + vr.w {
                    ss.tx += l + w - (vr.x + vr.w) + margin;
                }
            }
        }
        if shown_sel >= 0 {
            st.last_sel = shown_sel + 1;
        }
        // a plain wheel scrolls the strip sideways
        if self.scroll_dy != 0.0 && self.scroll_dx == 0.0 && ss.content_w > ss.view_w + 0.5 {
            let vr = self.prev_rect(sid);
            if vr.w > 0.0 && rect_contains(vr, self.mx, self.my) {
                ss.tx -= self.scroll_dy * 44.0;
                ss.last_activity = self.time;
                self.scroll_dy = 0.0;
            }
        }

        let sb = Boxed {
            width: FILL,
            ..Default::default()
        };
        let col = self.scroll_begin_ex(sid, &sb, true);
        {
            let cn = self.node(col);
            cn.flags &= !NF_SCROLL_Y;
            cn.self_align = Align::Stretch as u8;
        }
        bar_edge(self, col, false);
        ss.fade = self.backdrop(); // the strip has no fill of its own: fade into what it sits on
        let row = self.node_new(id ^ 0x5707);
        {
            let pt = self.tune(self.theme.pads.doc_tabs, o.padding, o.density);
            let rn = self.node(row);
            rn.dir = Dir::Row as u8;
            rn.align = Align::End as u8;
            rn.gap = DTAB_GAP;
            rn.pad[0] = 4.0;
            rn.pad[1] = 6.0;
            rn.pad[3] = 6.0;
            pt.apply(&mut rn.pad);
        }
        self.open(row);

        let rad = r_item(self);
        let fs = self.fsz(self.theme.text_body);
        for k in 0..count {
            let ku = k as usize;
            let tb = &tabs[ku];
            let active = k == vis_sel;
            let cid = tid[ku] ^ 0xC105E;
            let mut sr = Interact::default();
            if !o.no_close {
                sr = self.interact(cid, IF_KEEP_FOCUS);
            }
            let tr = self.interact(tid[ku], if active { IF_FOCUSABLE } else { IF_KEEP_FOCUS });
            if tr.hovered && self.mpressed[MouseButton::Left as usize] {
                if sel != k {
                    sel = k;
                    self.focus = tid[ku];
                    self.focus_visible = false;
                }
                if !o.no_reorder {
                    st.pending = true;
                    st.press_x = self.mx;
                    st.press_pos = k;
                }
            }
            if !o.no_close
                && (self.hot == tid[ku] || self.hot == cid)
                && self.mpressed[MouseButton::Middle as usize]
                && st.from < 0
            {
                res.close = k;
            }
            if sr.clicked {
                res.close = k;
            }

            let ts = self.st::<DtabState>(tid[ku] ^ 0x1);
            if ts.seq != st.seq && self.frame >= st.seq_frame {
                // after a drop: every tab is already in its new slot
                ts.x.x = if tid[ku] == st.dropped {
                    st.drop_off
                } else {
                    0.0
                };
                ts.x.v = 0.0;
                ts.seq = st.seq;
            }
            let dragged = pose_from == k;
            let mut target = 0.0f32;
            if pose_from >= 0 && !dragged {
                let shift = wid[pose_from as usize] + DTAB_GAP;
                if pose_from < pose_to && k > pose_from && k <= pose_to {
                    target = -shift;
                }
                if pose_from > pose_to && k >= pose_to && k < pose_from {
                    target = shift;
                }
            }
            if dragged {
                ts.x.x = pose_x - left[ku];
                ts.x.v = 0.0;
            } else {
                self.spring(&mut ts.x, target, SPRING_SMOOTH);
            }

            let hov = (tr.hovered || sr.hovered) && pose_from < 0;
            let want_x = !o.no_close && (hov || tr.focus_visible || (active && !tb.dirty));
            self.tween(&mut ts.hover, if hov { 1.0 } else { 0.0 }, T_HOVER);
            self.tween(
                &mut ts.slot_hover,
                if sr.hovered { 1.0 } else { 0.0 },
                T_HOVER,
            );
            self.tween(&mut ts.xshow, if want_x { 1.0 } else { 0.0 }, T_HOVER);
            self.tween(
                &mut ts.focus,
                if tr.focus_visible { 1.0 } else { 0.0 },
                T_FOCUS,
            );

            let i = self.node_new(tid[ku]);
            let folder_bg = if active {
                self.c(Token::Surface)
            } else {
                self.c(Token::SurfaceRaised)
            };
            let folder_border = self.c(Token::Border);
            let hover_bg = alpha(self.c(Token::Hover), ts.hover);
            {
                let pt = self.tune(self.theme.pads.doc_tab, Pad::NONE, None);
                let n = self.node(i);
                n.dir = Dir::Row as u8;
                n.align = Align::Center as u8;
                n.gap = 8.0;
                n.h = px(DTAB_H);
                n.pad[3] = 12.0;
                n.pad[1] = if o.no_close { 12.0 } else { 6.0 };
                pt.apply(&mut n.pad);
                n.radius.tl = rad;
                n.radius.tr = rad;
                n.self_align = Align::End as u8;
                n.tx = ts.x.x;
                if active || dragged {
                    let full = dragged;
                    n.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                        let r = ui.nodes[k].rect;
                        let c = Corners {
                            tl: rad,
                            tr: rad,
                            br: if full { rad } else { 0.0 },
                            bl: if full { rad } else { 0.0 },
                        };
                        if full {
                            ui.draw_rect_border(r, c, folder_bg, folder_border, 1.0);
                            return;
                        }
                        ui.push_clip(r);
                        ui.draw_rect_border(
                            rect(r.x, r.y, r.w, r.h + 4.0),
                            c,
                            folder_bg,
                            folder_border,
                            1.0,
                        );
                        ui.pop_clip();
                    }));
                } else {
                    n.bg = hover_bg;
                }
                if dragged {
                    n.elevation = Elevation::Floating;
                    n.elevation_alpha = st.lift.x;
                    n.radius.br = rad;
                    n.radius.bl = rad;
                    n.flags |= NF_ON_TOP;
                }
            }
            self.mark_interactive(i, if active { IF_FOCUSABLE } else { 0 });
            if tr.hovered || dragged {
                self.set_cursor(if dragged { Cursor::Move } else { Cursor::Hand });
            }
            self.open(i);
            let fg = if active {
                self.c(Token::Foreground)
            } else {
                mix(
                    self.c(Token::TextSecondary),
                    self.c(Token::Foreground),
                    ts.hover * 0.7,
                )
            };
            if let Some(ic) = tb.icon {
                let c = if active {
                    self.c(Token::Foreground)
                } else {
                    self.c(Token::TextSecondary)
                };
                self.icon_node(ic, 14.0, c);
            }
            let title = tb.title;
            let t = self.text_node(
                &title.as_bytes()[..display_len(title)],
                FONT_BODY,
                fs,
                fg,
                false,
            );
            self.node(t).line_height = 1.3;
            self.node(t).max_w = 200.0;
            if !o.no_close {
                let slot = self.node_new(cid);
                let sbg = if sr.pressed {
                    self.c(Token::Active)
                } else {
                    alpha(self.c(Token::Hover), ts.slot_hover * 1.6)
                };
                {
                    let s = self.node(slot);
                    s.dir = Dir::Stack as u8;
                    s.align = Align::Center as u8;
                    s.justify = Justify::Center as u8;
                    s.w = px(20.0);
                    s.h = px(20.0);
                    s.radius = corners(R_SMALL);
                    s.bg = sbg;
                    s.self_align = Align::Center as u8;
                }
                self.mark_interactive(slot, 0);
                if sr.hovered {
                    self.set_cursor(Cursor::Hand);
                }
                self.open(slot);
                let xc = mix(
                    self.c(Token::TextSecondary),
                    self.c(Token::Foreground),
                    ts.slot_hover,
                );
                self.icon_node(icons::X, 14.0, xc);
                let ln = self.last_node;
                self.node(ln).opacity = fmax(0.001, ts.xshow);
                let dot = self.leaf(0, px(20.0), px(20.0));
                let dc = self.c(Token::TextSecondary);
                let da = if tb.dirty { 1.0 - ts.xshow } else { 0.0 };
                self.node(dot).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                    if da <= 0.01 {
                        return;
                    }
                    let r = ui.nodes[k].rect;
                    let ctr = vec2(r.x + r.w * 0.5, r.y + r.h * 0.5);
                    ui.draw_circle(ctr, 4.0, alpha(dc, da));
                }));
                self.close();
            }
            self.close();
            self.focus_ring(i, ts.focus);
            if !o.no_close {
                self.last_id = cid;
                let tip = if o.shortcuts && active {
                    if MOD_PRIMARY == MOD_SUPER {
                        "Close  \u{b7}  Cmd W"
                    } else {
                        "Close  \u{b7}  Ctrl W"
                    }
                } else {
                    "Close"
                };
                self.tooltip(tip);
            }
            self.last_id = tid[ku];
            self.last_node = i;
            if let Some(tt) = tb.tooltip {
                if st.from < 0 {
                    self.tooltip(tt);
                }
            }
        }
        self.close();
        self.scroll_end_ex();
        self.pop_id();

        // selection follows a move, so the app only has to move its own array
        if res.move_from >= 0 {
            let f = res.move_from;
            let t = res.move_to;
            if sel == f {
                sel = t;
            } else if f < t && sel > f && sel <= t {
                sel -= 1;
            } else if f > t && sel >= t && sel < f {
                sel += 1;
            }
        }
        if sel != *selected {
            *selected = sel;
            res.changed = true;
        }
        self.last_id = id;
        res
    }
}
