//! Floating layers: popovers, menus, tooltips, toasts.
use crate::ctx::*;
use crate::draw::CVert;
use crate::layout::*;
use crate::theme::{alpha, mix, oklch};
use crate::*;

#[derive(Clone, Copy, Default)]
pub(crate) struct Popup {
    pub id: Id,
    pub anchor: Id,
    pub open: bool,
    pub at_mouse: bool,
    pub mouse: Vec2,
    pub opened_frame: u64,
    pub z: i32,
    pub last_frame: u64,
    pub s: Spring,
}

#[derive(Clone, Default)]
pub(crate) struct ToastItem {
    pub handle: i32,
    pub title: String,
    pub desc: String,
    pub action: String,
    pub tone: Tone,
    pub duration: f32,
    pub age: f32,
    pub dismissed: bool,
    pub action_clicked: bool,
    pub show_timer: bool,
    pub enter: Spring,
    pub y: Spring,
    pub sx: Spring,
    pub grab_x: f32,
    pub vel: f32,
    pub swiping: bool,
    pub height: f32,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct PopupBuild {
    pub id: Id,
    pub disabled_pushed: bool,
    pub item_index: i32,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct MenuNav {
    pub highlight: i32,
    pub item_count: i32,
    pub prev_item_count: i32,
    pub keyboard: bool,
}

#[derive(Default)]
struct TooltipState {
    text: String,
    anchor: Id,
    shown: Id,
    t: Spring,
    ox: Spring,
    oy: Spring,
    last_shown: f64,
    visible: bool,
    passive: bool,
}

impl Ctx {
    pub(crate) fn popup_get(&mut self, id: Id, create: bool) -> Option<usize> {
        if let Some(i) = self.popups.iter().position(|p| p.id == id) {
            return Some(i);
        }
        if !create {
            return None;
        }
        let frame = self.frame;
        if let Some(i) = self
            .popups
            .iter()
            .position(|p| !p.open && p.s.x <= 0.001 && frame - p.last_frame > 2)
        {
            self.popups[i] = Popup {
                id,
                ..Default::default()
            };
            return Some(i);
        }
        if self.popups.len() >= 32 {
            return None;
        }
        self.popups.push(Popup {
            id,
            ..Default::default()
        });
        Some(self.popups.len() - 1)
    }

    pub(crate) fn popup_set(&mut self, id: Id, open: bool) {
        let Some(i) = self.popup_get(id, true) else {
            return;
        };
        if open && !self.popups[i].open {
            self.popups[i].opened_frame = self.frame;
            self.layer_seq += 1;
            self.popups[i].z = 1000 + self.layer_seq;
            let nav = self.st::<MenuNav>(id ^ 0x4E4156);
            nav.highlight = -1;
            nav.keyboard = false;
        }
        self.popups[i].open = open;
    }

    pub(crate) fn close_all_popups(&mut self) {
        for p in self.popups.iter_mut() {
            p.open = false;
        }
    }

    fn popup_is_topmost(&self, me: usize) -> bool {
        let of = self.popups[me].opened_frame;
        !self
            .popups
            .iter()
            .enumerate()
            .any(|(i, p)| i != me && p.open && p.opened_frame > of)
    }

    fn layer_is_open_popup_after(&self, layer: Id, me: usize) -> bool {
        let of = self.popups[me].opened_frame;
        self.popups
            .iter()
            .any(|p| p.id == layer && p.open && p.opened_frame >= of)
    }

    /// Whether any popup (popover, menu, select list, dialog) is open. A host that shares the window with grail
    /// treats grail as modal then: the pointer and keys go to it.
    pub fn any_popup_open(&self) -> bool {
        self.popups
            .iter()
            .any(|p| p.open && p.last_frame + 2 >= self.frame) // still built: a popup no longer emitted does not count
    }

    pub fn popover_open(&mut self, id: &str) {
        let pid = self.make_id(id);
        self.popup_set(pid, true);
    }
    pub fn popover_close(&mut self, id: &str) {
        let pid = self.make_id(id);
        self.popup_set(pid, false);
    }
    pub fn popover_toggle(&mut self, id: &str) {
        let pid = self.make_id(id);
        if let Some(i) = self.popup_get(pid, true) {
            let o = self.popups[i].open;
            self.popup_set(pid, !o);
        }
    }
    pub fn popover_is_open(&mut self, id: &str) -> bool {
        let pid = self.make_id(id);
        self.popup_get(pid, false)
            .map(|i| self.popups[i].open)
            .unwrap_or(false)
    }

    /// A floating layer's border: the theme's `float_border` when set, else Border in dark mode and a black
    /// hairline of `light` opacity in light mode.
    pub(crate) fn float_border(&self, light: f32) -> Color {
        match self.theme.float_border {
            Some(c) => c,
            None if self.mode == ThemeMode::Dark => self.c(Token::Border),
            None => alpha(crate::ctx::rgba(0, 0, 0, 255), light),
        }
    }

    pub(crate) fn panel_style(&mut self, i: i32, pad: f32) {
        let bg = self.c(Token::SurfaceRaised);
        let bc = self.float_border(0.07);
        let rp = self.theme.radius_panel;
        let n = self.node(i);
        n.bg = bg;
        n.border = 1.0;
        n.border_color = bc;
        n.radius = corners(rp);
        n.elevation = Elevation::Floating;
        n.elevation_alpha = 1.0;
        n.pad = [pad; 4];
    }

    pub(crate) fn popup_begin(
        &mut self,
        id: Id,
        anchor: Id,
        placement: u8,
        width: f32,
        pad: f32,
        gap: f32,
        menu: bool,
    ) -> bool {
        self.popup_begin_tuned(
            id,
            anchor,
            placement,
            width,
            pad,
            gap,
            menu,
            Pad::NONE,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn popup_begin_tuned(
        &mut self,
        id: Id,
        anchor: Id,
        placement: u8,
        width: f32,
        pad: f32,
        gap: f32,
        menu: bool,
        own: Pad,
        density: Option<Density>,
    ) -> bool {
        let Some(pi) = self.popup_get(id, false) else {
            return false;
        };
        self.popups[pi].last_frame = self.frame;
        if self.popups[pi].open {
            let top = self.popup_is_topmost(pi);
            if top && self.key_pressed(Key::Escape) {
                self.popups[pi].open = false;
                self.kpressed[Key::Escape as usize] = 0;
            }
            if self.mpressed[0] || self.mpressed[1] {
                let inside =
                    self.hot_layer == id || self.layer_is_open_popup_after(self.hot_layer, pi);
                let on_anchor = anchor != 0 && self.hot == anchor;
                if !inside && !on_anchor && self.frame > self.popups[pi].opened_frame {
                    self.popups[pi].open = false;
                }
            }
        }
        let open = self.popups[pi].open;
        let mut s = self.popups[pi].s;
        self.spring(
            &mut s,
            if open { 1.0 } else { 0.0 },
            if open { SPRING_ENTER } else { SPRING_EXIT },
        );
        self.popups[pi].s = s;
        if !open && s.x <= 0.01 {
            self.popups[pi].s = Spring::default();
            return false;
        }
        let t = clampf(s.x, 0.0, 1.0);
        self.popups[pi].anchor = anchor;
        let z = if self.popups[pi].z != 0 {
            self.popups[pi].z
        } else {
            self.layer_seq += 1;
            1000 + self.layer_seq
        };
        self.popups[pi].z = z;
        let root = if self.popups[pi].at_mouse {
            let r = self.float_begin(id, z, 0, PLACE_POINT, 0.0);
            let m = self.popups[pi].mouse;
            self.node(r).fx = m.x;
            self.node(r).fy = m.y;
            r
        } else {
            self.float_begin(id, z, anchor, placement, 6.0)
        };
        self.panel_style(root, pad);
        self.tune(
            if menu {
                self.theme.pads.menu_panel
            } else {
                self.theme.pads.popup_panel
            },
            own,
            density,
        )
        .apply(&mut self.node(root).pad);
        let has_prev = anchor != 0 && self.has_prev_rect(anchor);
        let prev_w = self.prev_rect(anchor).w;
        let n = self.node(root);
        n.gap = gap;
        n.flags |= NF_HIT_OPAQUE;
        if width > 0.0 {
            n.w = px(width);
        } else if has_prev {
            n.min_w = prev_w;
        }
        n.min_w = fmax(n.min_w, if menu { 180.0 } else { 0.0 });
        n.max_h = 420.0;
        n.opacity = t;
        n.scale = ENTER_SCALE + (1.0 - ENTER_SCALE) * t;
        let up = (Placement::TopStart as u8..=Placement::TopEnd as u8).contains(&placement);
        n.ty = (1.0 - t) * if up { 6.0 } else { -6.0 };
        let b = PopupBuild {
            id,
            item_index: 0,
            disabled_pushed: !open,
        };
        if self.pb_stack.len() < 16 {
            self.pb_stack.push(b);
        } else {
            *self.pb_stack.last_mut().unwrap() = b;
        }
        if !open {
            self.push_disabled(true);
        }
        self.push_id_int(id as i32);
        if menu {
            let topmost = open && self.popup_is_topmost(pi);
            let down = self.key_pressed(Key::Down);
            let upk = self.key_pressed(Key::Up);
            let nav = self.st::<MenuNav>(id ^ 0x4E4156);
            nav.prev_item_count = nav.item_count;
            nav.item_count = 0;
            if topmost && nav.prev_item_count > 0 {
                if down {
                    nav.highlight = (nav.highlight + 1) % nav.prev_item_count;
                    nav.keyboard = true;
                }
                if upk {
                    nav.highlight = if nav.highlight <= 0 {
                        nav.prev_item_count - 1
                    } else {
                        nav.highlight - 1
                    };
                    nav.keyboard = true;
                }
            }
        }
        true
    }

    pub(crate) fn popup_end(&mut self) {
        let Some(b) = self.pb_stack.pop() else { return };
        self.pop_id();
        if b.disabled_pushed {
            self.pop_disabled();
        }
        self.float_end();
    }

    /// Popover anchored to the previous component. Returns true while it shows;
    /// call `popover_end` then.
    pub fn popover_begin(&mut self, id: &str, o: &PopoverOpts) -> bool {
        let pid = self.make_id(id);
        let Some(pi) = self.popup_get(pid, false) else {
            return false;
        };
        let last = self.last_id;
        let p = &mut self.popups[pi];
        if p.anchor == 0 || p.opened_frame + 1 >= self.frame {
            p.anchor = last;
        }
        let anchor = p.anchor;
        let (pad, gap) = if o.menu { (6.0, 0.0) } else { (16.0, 10.0) }; // a menu: as `menu_begin` lays it out
        self.popup_begin_tuned(
            pid,
            anchor,
            o.placement as u8,
            o.width,
            if o.pad > 0.0 { o.pad } else { pad },
            if o.gap > 0.0 { o.gap } else { gap },
            o.menu,
            o.padding,
            o.density,
        )
    }
    pub fn popover_end(&mut self) {
        self.popup_end();
    }
    pub fn popover(&mut self, id: &str, o: PopoverOpts, f: impl FnOnce(&mut Ctx)) {
        if self.popover_begin(id, &o) {
            f(self);
            self.popover_end();
        }
    }

    // ---- tooltip ----

    fn tip(&mut self) -> &'static mut TooltipState {
        self.st::<TooltipState>(0x7001717)
    }

    /// Tooltip for the previous component.
    pub fn tooltip(&mut self, text: &str) {
        let anchor = self.last_id;
        if anchor == 0 || self.popups.iter().any(|p| p.open && p.anchor == anchor) {
            return; // its own menu or popover is open below it: the tooltip would cover it
        }
        let tt = self.tip();
        let hovered = self.hot == anchor && self.active == 0 && !self.mdown[0];
        if hovered {
            if self.tooltip_id != anchor {
                self.tooltip_id = anchor;
                self.hover_start = self.time;
            }
            let warm = self.time - tt.last_shown < 0.4;
            let delay = if warm { 0.0f32 } else { 0.55 };
            if self.time - self.hover_start >= delay as f64 {
                tt.text = truncate(text, 255);
                tt.anchor = anchor;
                tt.visible = true;
                tt.passive = false;
            } else {
                let w = (delay as f64 - (self.time - self.hover_start)) as f32 + 0.01;
                self.wakeup_after(w);
            }
        } else if self.tooltip_id == anchor {
            self.tooltip_id = 0;
        }
    }

    pub(crate) fn tooltip_passive(&mut self, anchor: Id, text: &str) {
        let tt = self.tip();
        if tt.visible && !tt.passive {
            return;
        }
        if self.active != 0 || self.hot_layer != self.current_layer {
            return;
        }
        if self.tooltip_id != anchor {
            self.tooltip_id = anchor;
            self.hover_start = self.time;
        }
        let warm = self.time - tt.last_shown < 0.4;
        let delay = if warm { 0.0f32 } else { 0.7 };
        if self.time - self.hover_start >= delay as f64 {
            tt.text = truncate(text, 255);
            tt.anchor = anchor;
            tt.visible = true;
            tt.passive = true;
        } else {
            let w = (delay as f64 - (self.time - self.hover_start)) as f32 + 0.01;
            self.wakeup_after(w);
        }
    }

    fn tooltip_render(&mut self) {
        let tt = self.tip();
        let show = tt.visible && (tt.passive || self.hot == tt.anchor);
        self.spring(
            &mut tt.t,
            if show { 1.0 } else { 0.0 },
            (if show { 0.2 } else { 0.12 }, 0.0),
        );
        if show {
            tt.last_shown = self.time;
        }
        tt.visible = false;
        if !show {
            tt.passive = false;
        }
        if tt.t.x <= 0.01 || tt.anchor == 0 {
            tt.shown = 0;
            tt.ox.x = 0.0;
            tt.oy.x = 0.0;
            return;
        }
        if tt.anchor != tt.shown {
            if tt.shown != 0
                && tt.t.x > 0.3
                && self.has_prev_rect(tt.shown)
                && self.has_prev_rect(tt.anchor)
            {
                let a = self.prev_rect(tt.shown);
                let b = self.prev_rect(tt.anchor);
                tt.ox.x += (a.x + a.w * 0.5) - (b.x + b.w * 0.5);
                tt.oy.x += a.y - b.y;
            }
            tt.shown = tt.anchor;
        }
        self.spring(&mut tt.ox, 0.0, (0.32, 0.08));
        self.spring(&mut tt.oy, 0.0, (0.32, 0.08));
        let t = clampf(tt.t.x, 0.0, 1.0);
        let root = self.float_begin(0x7001718, 0x7FFFFFF0, tt.anchor, Placement::Top as u8, 6.0);
        let dark = self.mode == ThemeMode::Dark;
        let r_item = fmax(6.0, self.theme.radius_panel - 6.0);
        {
            let pt = self.tune(self.theme.pads.tooltip, Pad::NONE, None);
            let n = self.node(root);
            n.bg = if dark {
                oklch(0.93, 0.0, 0.0, 1.0)
            } else {
                oklch(0.20, 0.0, 0.0, 1.0)
            };
            n.radius = corners(r_item);
            n.pad = [5.0, 9.0, 5.0, 9.0];
            pt.apply(&mut n.pad);
            n.opacity = t;
            n.scale = ENTER_SCALE + (1.0 - ENTER_SCALE) * t;
            n.tx = tt.ox.x;
            n.ty = (1.0 - t) * 3.0 + tt.oy.x;
            n.max_w = 280.0;
            n.elevation = Elevation::Raised;
        }
        let fg = if dark {
            oklch(0.18, 0.0, 0.0, 1.0)
        } else {
            oklch(0.98, 0.0, 0.0, 1.0)
        };
        let fs_sm = self.fsz(self.theme.text_sm);
        let fs_xs = self.fsz(self.theme.text_xs);
        let text = tt.text.clone();
        if let Some(sep) = text.find("  \u{b7}  ") {
            {
                let pt = self.tune(self.theme.pads.tooltip_shortcut, Pad::NONE, None);
                let n = self.node(root);
                n.dir = Dir::Row as u8;
                n.align = Align::Center as u8;
                n.gap = 8.0;
                n.pad[1] = 5.0;
                n.pad[3] = 8.0;
                pt.apply(&mut n.pad);
            }
            let tx = self.text_node(&text.as_bytes()[..sep], FONT_MEDIUM, fs_sm, fg, false);
            self.node(tx).line_height = 1.35;
            let keys = &text[sep + 6..];
            let row = self.node_new(0);
            self.node(row).dir = Dir::Row as u8;
            self.node(row).gap = 3.0;
            self.open(row);
            for k in keys.split(' ') {
                if !k.is_empty() {
                    let kn = self.node_new(0);
                    {
                        let pt = self.tune(self.theme.pads.tooltip_key, Pad::NONE, None);
                        let n = self.node(kn);
                        n.pad = [1.0, 5.0, 1.0, 5.0];
                        pt.apply(&mut n.pad);
                        n.radius = corners(4.0);
                        n.bg = alpha(fg, 0.14);
                        n.min_w = 18.0;
                        n.dir = Dir::Row as u8;
                        n.justify = Justify::Center as u8;
                    }
                    self.open(kn);
                    let kt =
                        self.text_node(k.as_bytes(), FONT_MEDIUM, fs_xs, alpha(fg, 0.75), false);
                    self.node(kt).line_height = 1.4;
                    self.close();
                }
            }
            self.close();
        } else {
            let tx = self.text_node(text.as_bytes(), FONT_MEDIUM, fs_sm, fg, true);
            self.node(tx).line_height = 1.35;
        }
        self.float_end();
    }

    fn toasts_render(&mut self) {
        if self.toasts.is_empty() {
            return;
        }
        self.toasts_render_impl();
    }

    pub(crate) fn widgets_begin_frame(&mut self) {
        self.pb_stack.clear();
        self.mb_stack.clear();
        self.vl_depth = 0;
        self.acc_depth = 0;
        self.tree_depth = 0;
        self.button_group_depth = 0;
        self.dialog_depth = 0;
        self.split_stack.clear();
        self.tables.clear();
        self.swipe_results.clear();
        self.reorders.clear();
        self.grid = None;
    }

    pub(crate) fn widgets_end_frame(&mut self) {
        while !self.pb_stack.is_empty() {
            self.popup_end();
        }
        self.toasts_render();
        self.tooltip_render();
        self.item_drag_end_frame();
        self.pmx = self.mx;
        self.pmy = self.my;
    }

    #[inline]
    pub(crate) fn fsz(&self, size: f32) -> f32 {
        size * self.theme.font_scale
    }
}

/// Truncates to at most `cap` bytes, cut on a char boundary.
pub(crate) fn truncate(s: &str, cap: usize) -> String {
    if s.len() <= cap {
        return s.to_string();
    }
    let mut e = cap;
    while !s.is_char_boundary(e) {
        e -= 1;
    }
    s[..e].to_string()
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MenuOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub icon: Option<&'a str>,
    pub icon_only: bool,
    pub variant: ButtonVariant,
    /// Size of the trigger button.
    pub size: ControlSize,
    pub placement: Placement,
    pub width: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MenuItemOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub icon: Option<&'a str>,
    pub shortcut: Option<&'a str>,
    pub checked: bool,
    pub disabled: bool,
    pub danger: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SelectOpts<'a> {
    /// exact control height; None uses the size and density
    pub control_height: Option<f32>,
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub label: Option<&'a str>,
    pub placeholder: Option<&'a str>,
    pub icons: Option<&'a [&'a str]>,
    /// combobox: filter options by typing
    pub searchable: bool,
    pub disabled: bool,
    pub width: Size,
}

#[derive(Default)]
struct SelectState {
    hover: f32,
    focus: f32,
    query: Vec<u8>,
}

fn contains_ci(hay: &str, needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    let h = hay.as_bytes();
    let nl = needle.len();
    for s in 0..h.len() {
        let mut k = 0;
        while k < nl && s + k < h.len() {
            let (a, b) = (
                h[s + k].to_ascii_lowercase_az(),
                needle[k].to_ascii_lowercase_az(),
            );
            if a != b {
                break;
            }
            k += 1;
        }
        if k == nl {
            return true;
        }
    }
    false
}

trait LowerAz {
    fn to_ascii_lowercase_az(self) -> u8;
}
impl LowerAz for u8 {
    fn to_ascii_lowercase_az(self) -> u8 {
        if self.is_ascii_uppercase() {
            self + 32
        } else {
            self
        }
    }
}

impl Ctx {
    /// Dropdown menu behind a button. Returns true while open; call `menu_end` then.
    pub fn menu_begin(&mut self, label: &str, o: &MenuOpts) -> bool {
        let pid = self.make_id(label) ^ 0x3E40;
        let pi = self.popup_get(pid, true);
        let open = pi.is_some_and(|i| self.popups[i].open);
        let mut bo = ButtonOpts {
            variant: o.variant,
            icon: o.icon,
            selected: open,
            size: o.size,
            ..Default::default()
        };
        let clicked = if o.icon_only {
            bo.tooltip = Some(label);
            self.icon_button(o.icon.unwrap_or(icons::ELLIPSIS), bo)
        } else {
            bo.icon_right = Some(icons::CHEVRON_DOWN);
            self.button(label, bo)
        };
        let ln = self.last_node;
        self.node(ln).scale = 1.0;
        let anchor = self.last_id;
        let key_activate = self.focus == anchor
            && self.focus_visible
            && (self.key_pressed(Key::Enter) || self.key_pressed(Key::Space));
        if let Some(i) = pi {
            if clicked && !(self.popups[i].open && key_activate) {
                let o2 = self.popups[i].open;
                self.popup_set(pid, !o2);
                self.popups[i].at_mouse = false;
            }
            if !self.popups[i].open
                && self.focus == anchor
                && self.focus_visible
                && self.key_pressed(Key::Down)
            {
                self.popup_set(pid, true);
            }
        }
        self.popup_begin_tuned(
            pid,
            anchor,
            o.placement as u8,
            o.width,
            6.0,
            0.0,
            true,
            o.padding,
            o.density,
        )
    }
    pub fn menu_end(&mut self) {
        self.popup_end();
    }
    pub fn menu(&mut self, label: &str, o: MenuOpts, f: impl FnOnce(&mut Ctx)) {
        if self.menu_begin(label, &o) {
            f(self);
            self.menu_end();
        }
    }

    /// Context menu on right click of the previous component.
    pub fn context_menu_begin(&mut self, id: &str) -> bool {
        let pid = self.make_id(id) ^ 0xC7C;
        let anchor = self.last_id;
        if anchor != 0 && self.hot == anchor && self.mpressed[1] {
            self.close_all_popups();
            self.popup_set(pid, true);
            if let Some(i) = self.popup_get(pid, false) {
                self.popups[i].at_mouse = true;
                self.popups[i].mouse = vec2(self.mx, self.my);
            }
        }
        if self.popup_get(pid, false).is_none() {
            return false;
        }
        self.popup_begin(
            pid,
            anchor,
            Placement::BottomStart as u8,
            0.0,
            6.0,
            0.0,
            true,
        )
    }
    pub fn context_menu_end(&mut self) {
        self.popup_end();
    }

    pub fn menu_item_ex(&mut self, label: &str, o: MenuItemOpts) -> bool {
        #[derive(Default)]
        struct ItemState {
            hover: f32,
        }
        let b = self.pb_stack.last_mut().map(|b| {
            let i = b.item_index;
            b.item_index += 1;
            (b.id, i)
        });
        let index = b.map(|x| x.1).unwrap_or(0);
        let nav = b.map(|(bid, _)| self.st::<MenuNav>(bid ^ 0x4E4156));
        let nav = nav.map(|n| {
            n.item_count += 1;
            n
        });
        let id = self.make_id(label);
        let disabled = o.disabled || self.is_disabled();
        self.push_disabled(o.disabled);
        let r = self.interact(id, 0);
        self.pop_disabled();
        let moved = self.mx != self.pmx || self.my != self.pmy;
        let mut hl = false;
        if let Some(nav) = nav {
            if r.hovered && (moved || !nav.keyboard) {
                nav.highlight = index;
                nav.keyboard = false;
            }
            hl = nav.highlight == index && !disabled;
        }
        let st = self.st::<ItemState>(id);
        self.tween(&mut st.hover, if hl { 1.0 } else { 0.0 }, T_HIGHLIGHT);
        let hover_bg = if o.danger {
            alpha(self.c(Token::Danger), 0.1)
        } else {
            self.c(Token::Active)
        };
        let r_item = fmax(6.0, self.theme.radius_panel - 6.0);
        let i = self.node_new(id);
        {
            let pt = self.tune(self.theme.pads.menu_item, o.padding, o.density);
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
            n.bg = alpha(hover_bg, st.hover);
            n.opacity = if disabled { DISABLED } else { 1.0 };
        }
        self.mark_interactive(i, 0);
        if r.hovered && !disabled {
            self.set_cursor(Cursor::Hand);
        }
        self.open(i);
        let fg = if o.danger {
            self.c(Token::Danger)
        } else {
            self.c(Token::Foreground)
        };
        if let Some(ic) = o.icon {
            let c = if o.danger {
                fg
            } else {
                self.c(Token::TextSecondary)
            };
            self.icon_node(ic, 16.0, c);
        }
        let fs = self.fsz(self.theme.text_body);
        let t = self.text_node(
            &label.as_bytes()[..display_len(label)],
            FONT_BODY,
            fs,
            fg,
            false,
        );
        self.node(t).line_height = 1.3;
        self.node(t).w = FILL;
        if let Some(sc) = o.shortcut {
            let fs = self.fsz(self.theme.text_sm);
            let m = self.c(Token::TextMuted);
            let s = self.text_node(sc.as_bytes(), FONT_BODY, fs, m, false);
            self.node(s).line_height = 1.3;
        }
        if o.checked {
            let c = self.c(Token::Foreground);
            self.icon_node(icons::CHECK, 16.0, c);
        }
        self.close();
        let chosen = !disabled && (r.clicked || (hl && self.key_pressed(Key::Enter)));
        if chosen {
            self.close_all_popups();
            self.kpressed[Key::Enter as usize] = 0;
        }
        chosen
    }
    pub fn menu_item(&mut self, label: &str) -> bool {
        self.menu_item_ex(label, MenuItemOpts::default())
    }

    pub fn menu_separator(&mut self) {
        let b = self.node_new(0);
        self.node(b).pad = [4.0; 4];
        self.tune(self.theme.pads.menu_separator, Pad::NONE, None)
            .apply(&mut self.node(b).pad);
        self.open(b);
        let l = self.leaf(0, FILL, px(1.0));
        let c = self.c(Token::Border);
        self.node(l).bg = c;
        self.close();
    }

    pub fn menu_label(&mut self, text: &str) {
        let b = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.menu_label, Pad::NONE, None);
            let n = self.node(b);
            n.pad[0] = 8.0;
            n.pad[2] = 4.0;
            n.pad[3] = 10.0;
            pt.apply(&mut n.pad);
        }
        self.open(b);
        let fs = self.fsz(self.theme.text_sm);
        let m = self.c(Token::TextMuted);
        let t = self.text_node(text.as_bytes(), FONT_MEDIUM, fs, m, false);
        self.node(t).line_height = 1.3;
        self.close();
    }

    // ---- select / combobox ----

    pub fn select(&mut self, id_str: &str, items: &[&str], index: &mut i32, o: SelectOpts) -> bool {
        let count = items.len() as i32;
        let id = self.make_id(id_str);
        let pid = id ^ 0x5E1E;
        let st = self.st::<SelectState>(id);
        let pi = self.popup_get(pid, true);
        let disabled = o.disabled || self.is_disabled();
        self.push_disabled(disabled);
        let r = self.interact(id, IF_FOCUSABLE);
        self.pop_disabled();
        let mut open = pi.is_some_and(|i| self.popups[i].open);
        if let Some(i) = pi {
            if r.clicked && !(open && r.keyboard_activate) {
                self.popup_set(pid, !open);
                self.popups[i].at_mouse = false;
                st.query.clear();
                if !open {
                    self.st::<MenuNav>(pid ^ 0x4E4156).highlight = *index;
                }
            }
            if !self.popups[i].open
                && r.focus_visible
                && (self.key_pressed(Key::Down) || self.key_pressed(Key::Up))
            {
                self.popup_set(pid, true);
                self.st::<MenuNav>(pid ^ 0x4E4156).highlight = *index;
                self.kpressed[Key::Down as usize] = 0;
                self.kpressed[Key::Up as usize] = 0;
            }
            open = self.popups[i].open;
        }
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        self.tween(
            &mut st.focus,
            if r.focus_visible || open { 1.0 } else { 0.0 },
            T_FOCUS,
        );
        let old = *index;
        let mut col = -1;
        if o.label.is_some() {
            col = self.node_new(0);
            self.node(col).gap = 6.0;
            self.node(col).w = if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            };
            self.open(col);
            self.field_label(o.label);
        }
        let h = self.control_height_for(ControlSize::Md, o.density, o.control_height);
        let border = mix(
            self.control_edge(st.hover),
            self.edge_on(),
            if open || r.focused { 1.0 } else { 0.0 },
        );
        let surf = self.c(Token::Surface);
        let rc = fmin(self.theme.radius_control, h * 0.5);
        let i = self.node_new(id);
        {
            let n = self.node(i);
            n.dir = Dir::Row as u8;
            n.align = Align::Center as u8;
            n.gap = 8.0;
            n.h = px(h);
        }
        if col >= 0 {
            self.node(i).w = FILL;
        } else {
            self.soft_width(i, o.width, 220.0);
        }
        {
            let pt = self.tune(self.theme.pads.select, o.padding, o.density);
            let n = self.node(i);
            n.pad[1] = FIELD_PAD_ICON;
            n.pad[3] = FIELD_PAD;
            pt.apply(&mut n.pad);
            n.radius = corners(rc);
            n.bg = surf;
            n.border = 1.0;
            n.border_color = border;
            n.opacity = if disabled { DISABLED } else { 1.0 };
        }
        self.mark_interactive(i, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(i);
        let has = *index >= 0 && *index < count;
        if has {
            if let Some(ic) = o
                .icons
                .and_then(|ic| ic.get(*index as usize).copied())
                .filter(|s| !s.is_empty())
            {
                let c = self.c(Token::TextSecondary);
                self.icon_node(ic, 16.0, c);
            }
        }
        let shown = if has {
            items[*index as usize]
        } else {
            o.placeholder.unwrap_or("Select")
        };
        let fs = self.fsz(self.theme.text_body);
        let c = if has {
            self.c(Token::Foreground)
        } else {
            self.c(Token::TextMuted)
        };
        let t = self.text_node(shown.as_bytes(), FONT_BODY, fs, c, false);
        self.node(t).line_height = 1.3;
        self.node(t).w = FILL;
        let m = self.c(Token::TextMuted);
        self.icon_node(icons::CHEVRONS_UP_DOWN, 16.0, m);
        self.close();
        if r.focused || open {
            let n = self.node(i);
            n.paint = Some(std::rc::Rc::new(crate::controls::paint_focus_glow_node));
            n.flags |= NF_PAINT_AFTER;
        }
        if col >= 0 {
            self.close();
        }
        self.last_id = id;

        if self.popup_begin(pid, id, Placement::BottomStart as u8, 0.0, 6.0, 0.0, true) {
            if o.searchable {
                let io = crate::InputOpts {
                    placeholder: Some("Search"),
                    autofocus: true,
                    size: ControlSize::Sm,
                    ..Default::default()
                };
                let sid = self.make_id("#q");
                if let Some(pi) = pi {
                    if self.popups[pi].opened_frame == self.frame - 1 {
                        self.focus = sid;
                    }
                }
                let b = self.node_new(0);
                self.node(b).pad[0] = 2.0;
                self.node(b).pad[2] = 4.0;
                self.tune(self.theme.pads.select_list, Pad::NONE, None)
                    .apply(&mut self.node(b).pad);
                self.open(b);
                let mut q = std::mem::take(&mut st.query);
                self.text_field(sid, &mut q, 96, &io, false, false, Some(icons::SEARCH));
                st.query = q;
                self.close();
            }
            let sb = Boxed {
                height: FIT,
                max_height: 300.0,
                ..Default::default()
            };
            let scid = self.make_id("#list");
            self.scroll_begin_ex(scid, &sb, false);
            let cur = self.current();
            self.node(cur).h = FIT;
            self.node(cur).min_h = 0.0;
            let mut shown_count = 0;
            for k in 0..count {
                if o.searchable && !contains_ci(items[k as usize], &st.query) {
                    continue;
                }
                let icon = o
                    .icons
                    .and_then(|ic| ic.get(k as usize).copied())
                    .filter(|s| !s.is_empty());
                self.push_id_int(k);
                if self.menu_item_ex(
                    items[k as usize],
                    MenuItemOpts {
                        checked: k == *index,
                        icon,
                        ..Default::default()
                    },
                ) {
                    *index = k;
                }
                self.pop_id();
                shown_count += 1;
            }
            if shown_count == 0 {
                let e = self.node_new(0);
                {
                    let pt = self.tune(self.theme.pads.select_empty, Pad::NONE, None);
                    let n = self.node(e);
                    n.pad[0] = 10.0;
                    n.pad[2] = 10.0;
                    n.pad[3] = 10.0;
                    pt.apply(&mut n.pad);
                }
                self.open(e);
                let fs = self.fsz(self.theme.text_body);
                let m = self.c(Token::TextMuted);
                self.text_node(b"No results", FONT_BODY, fs, m, false);
                self.close();
            }
            self.scroll_end_ex();
            self.popup_end();
        }
        *index != old
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DialogOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub description: Option<&'a str>,
    /// default 440
    pub width: f32,
    pub no_close_button: bool,
    /// clicking outside or Esc does not close
    pub persistent: bool,
    /// gaussian blur (logical px) of the app behind the overlay; 0 = none
    pub backdrop_blur: f32,
    /// overlay opacity 0..1; 0 = theme default
    pub scrim_alpha: f32,
    /// logical px at the top of the window the overlay leaves uncovered (for example a title bar)
    pub inset_top: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Right = 0,
    Left,
    Bottom,
    Top,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SheetOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub side: Side,
    pub size: f32,
    pub description: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ToastOpts<'a> {
    pub description: Option<&'a str>,
    pub tone: Tone,
    /// seconds, default 4; negative = until dismissed
    pub duration: f32,
    /// optional action button label
    pub action: Option<&'a str>,
    /// a draining line shows how long the action stays (undo)
    pub show_timer: bool,
}

#[derive(Default)]
struct ModalState {
    t: Spring,
    opened: u64,
    was_open: bool,
    z: i32,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct ModalBuild {
    pub disabled_pushed: bool,
}

#[derive(Default)]
struct ToastsState {
    hover: f32,
}

impl Ctx {
    #[allow(clippy::too_many_arguments)]
    fn modal_begin(
        &mut self,
        id: Id,
        title: &str,
        open: &mut bool,
        description: Option<&str>,
        width: f32,
        persistent: bool,
        close_button: bool,
        kind: i32,
        side: Side,
        own: Pad,
        density: Option<Density>,
    ) -> bool {
        let st = self.st::<ModalState>(id);
        let is_open = *open;
        if is_open && !st.was_open {
            st.opened = self.frame;
            self.layer_seq += 1;
            st.z = 1000 + self.layer_seq;
        }
        st.was_open = is_open;
        let target = if is_open { 1.0 } else { 0.0 };
        if is_open {
            if kind == 0 {
                self.spring(&mut st.t, target, SPRING_DIALOG);
            } else {
                self.spring(&mut st.t, target, (0.42, 0.0));
            }
        } else {
            self.spring(&mut st.t, target, SPRING_EXIT);
        }
        if !is_open && st.t.x <= 0.01 {
            st.t = Spring::default();
            return false;
        }
        let t = clampf(st.t.x, 0.0, 1.0);
        let scrim_id = id ^ 0x5C819;
        let z = if st.z != 0 {
            st.z
        } else {
            self.layer_seq += 1;
            1000 + self.layer_seq
        };
        st.z = z;
        let mut topmost = self.prev_modal_layer == 0 || self.prev_modal_layer == id;
        if self.popups.iter().any(|p| p.open) {
            topmost = false;
        }
        if is_open && !persistent && topmost {
            if self.key_pressed(Key::Escape) && !self.edit_prev {
                *open = false;
                self.kpressed[Key::Escape as usize] = 0;
            }
            if self.mreleased[0] && self.hot == scrim_id && self.active == scrim_id {
                *open = false;
            }
        }
        if is_open && (self.modal_layer == 0 || z > self.modal_z) {
            self.modal_layer = id;
            self.modal_z = z;
            if st.opened == self.frame && self.focus_visible {
                self.focus = 0;
            }
        }
        self.interact(scrim_id, 0);
        let root = self.float_begin(id, z, 0, PLACE_FULL, 0.0);
        self.current_layer = id;
        let (fx_blur, fx_alpha, fx_inset) = std::mem::take(&mut self.modal_fx);
        let mut scrim_c = self.c(Token::Scrim);
        if fx_alpha > 0.0 {
            scrim_c.a = (fx_alpha.min(1.0) * 255.0 + 0.5) as u8;
        }
        let scrim = alpha(scrim_c, t);
        {
            let sheet = self.tune(self.theme.pads.sheet, Pad::NONE, density);
            let rn = self.node(root);
            rn.id = scrim_id;
            rn.bg = scrim;
            rn.backdrop_blur = fx_blur * t;
            rn.inset_top = fx_inset;
            rn.flags |= NF_BLOCKER | NF_INTERACTIVE;
            rn.dir = Dir::Stack as u8;
            if kind == 0 {
                rn.align = Align::Center as u8;
                rn.justify = Justify::Center as u8;
            } else {
                rn.pad = [8.0; 4];
                sheet.apply(&mut rn.pad);
                rn.align = if side == Side::Left {
                    Align::Start as u8
                } else {
                    Align::End as u8
                };
                rn.justify = match side {
                    Side::Top => Justify::Start as u8,
                    Side::Bottom => Justify::End as u8,
                    _ => Justify::Start as u8,
                };
                if side == Side::Top || side == Side::Bottom {
                    rn.align = Align::Start as u8;
                }
            }
        }
        let panel = self.node_new(id ^ 0x9A4E);
        let (bg, bc, rs) = (
            self.c(Token::SurfaceRaised),
            self.float_border(0.06),
            self.theme.radius_surface,
        );
        let (vw, vh) = (self.vw, self.vh);
        {
            let pt = self.tune(self.theme.pads.dialog, own, density);
            let pn = self.node(panel);
            pn.bg = bg;
            pn.border = 1.0;
            pn.border_color = bc;
            pn.radius = corners(rs);
            pn.elevation = Elevation::Floating;
            pn.elevation_alpha = 1.0;
            pn.pad = [24.0; 4];
            pt.apply(&mut pn.pad);
            pn.gap = 16.0;
            pn.flags |= NF_HIT_OPAQUE;
            if kind == 0 {
                pn.w = px(fmin(width, vw - 32.0));
                pn.max_h = vh - 48.0;
                pn.opacity = t;
                pn.scale = ENTER_SCALE + (1.0 - ENTER_SCALE) * t;
                pn.ty = (1.0 - t) * 10.0;
            } else {
                let horiz = side == Side::Left || side == Side::Right;
                if horiz {
                    pn.w = px(fmin(width, vw - 16.0));
                    pn.h = px(vh - 16.0);
                } else {
                    pn.w = px(vw - 16.0);
                    pn.h = px(fmin(width, vh - 16.0));
                }
                let dist = width + 24.0;
                let off = (1.0 - t) * dist;
                match side {
                    Side::Right => pn.tx = off,
                    Side::Left => pn.tx = -off,
                    Side::Bottom => pn.ty = off,
                    Side::Top => pn.ty = -off,
                }
            }
        }
        self.open(panel);
        let b = ModalBuild {
            disabled_pushed: !is_open,
        };
        if self.mb_stack.len() < 8 {
            self.mb_stack.push(b);
        } else {
            *self.mb_stack.last_mut().unwrap() = b;
        }
        if !is_open {
            self.push_disabled(true);
        }
        if self.dialog_depth < 8 {
            self.dialog_depth += 1;
        }
        self.push_id_int(id as i32);
        let head = self.node_new(0);
        {
            let n = self.node(head);
            n.dir = Dir::Row as u8;
            n.align = Align::Start as u8;
            n.gap = 12.0;
        }
        self.open(head);
        let hc = self.node_new(0);
        self.node(hc).gap = 6.0;
        self.node(hc).w = FILL;
        self.open(hc);
        let fs = self.fsz(self.theme.heading[3]);
        let fg = self.c(Token::Foreground);
        let tt = self.text_node(
            &title.as_bytes()[..display_len(title)],
            FONT_MEDIUM,
            fs,
            fg,
            true,
        );
        self.node(tt).line_height = 1.3;
        if let Some(d) = description {
            let fs = self.fsz(self.theme.text_body);
            let c = self.c(Token::TextSecondary);
            let dt = self.text_node(d.as_bytes(), FONT_BODY, fs, c, true);
            self.node(dt).line_height = 1.5;
        }
        self.close();
        if close_button {
            if self.icon_button(
                icons::X,
                ButtonOpts {
                    size: ControlSize::Sm,
                    tooltip: Some("Close"),
                    ..Default::default()
                },
            ) {
                *open = false;
            }
            let ln = self.last_node;
            self.node(ln).ty = -4.0;
            self.node(ln).tx = 6.0;
        }
        self.close();
        if kind == 1 {
            let sb = Boxed {
                height: FILL,
                gap: 16.0,
                ..Default::default()
            };
            let sid = self.make_id("#sheet-body");
            self.scroll_begin_ex(sid, &sb, false);
        }
        true
    }

    fn modal_end(&mut self, kind: i32) {
        if kind == 1 {
            self.scroll_end_ex();
        }
        self.pop_id();
        self.close();
        self.float_end();
        if self.dialog_depth > 0 {
            self.dialog_depth -= 1;
        }
        if let Some(b) = self.mb_stack.pop() {
            if b.disabled_pushed {
                self.pop_disabled();
            }
        }
    }

    /// Modal dialog, shown while `*open`; closing sets it to false.
    pub fn dialog_begin(&mut self, title: &str, open: &mut bool, o: &DialogOpts) -> bool {
        let id = self.make_id(title) ^ 0xD1A106;
        self.modal_fx = (o.backdrop_blur, o.scrim_alpha, o.inset_top);
        self.modal_begin(
            id,
            title,
            open,
            o.description,
            if o.width > 0.0 { o.width } else { 440.0 },
            o.persistent,
            !o.no_close_button,
            0,
            Side::Right,
            o.padding,
            o.density,
        )
    }
    pub fn dialog_end(&mut self) {
        self.modal_end(0);
    }
    pub fn dialog(
        &mut self,
        title: &str,
        open: &mut bool,
        o: DialogOpts,
        f: impl FnOnce(&mut Ctx),
    ) {
        if self.dialog_begin(title, open, &o) {
            f(self);
            self.dialog_end();
        }
    }

    /// A right-aligned row for dialog actions.
    pub fn dialog_footer_begin(&mut self) {
        let row = self.node_new(0);
        let pt = self.tune(self.theme.pads.dialog_footer, Pad::NONE, None);
        let n = self.node(row);
        n.dir = Dir::Row as u8;
        n.gap = 8.0;
        n.justify = Justify::End as u8;
        n.pad[0] = 8.0;
        pt.apply(&mut n.pad);
        self.open(row);
    }
    pub fn dialog_footer_end(&mut self) {
        self.close();
    }
    pub fn dialog_footer(&mut self, f: impl FnOnce(&mut Ctx)) {
        self.dialog_footer_begin();
        f(self);
        self.dialog_footer_end();
    }

    pub fn sheet_begin(&mut self, title: &str, open: &mut bool, o: &SheetOpts) -> bool {
        let id = self.make_id(title) ^ 0x5EE7;
        self.modal_begin(
            id,
            title,
            open,
            o.description,
            if o.size > 0.0 { o.size } else { 400.0 },
            false,
            true,
            1,
            o.side,
            o.padding,
            o.density,
        )
    }
    pub fn sheet_end(&mut self) {
        self.modal_end(1);
    }
    pub fn sheet(&mut self, title: &str, open: &mut bool, o: SheetOpts, f: impl FnOnce(&mut Ctx)) {
        if self.sheet_begin(title, open, &o) {
            f(self);
            self.sheet_end();
        }
    }

    // ---- toasts ----

    /// Queues a toast; returns a handle for `toast_action_clicked`.
    pub fn toast(&mut self, title: &str, o: ToastOpts) -> i32 {
        if self.toasts.len() >= 16 {
            self.toasts.remove(0);
        }
        let handle = self.toast_next_handle;
        self.toast_next_handle += 1;
        self.toasts.push(ToastItem {
            handle,
            title: truncate(title, 127),
            desc: o.description.map(|d| truncate(d, 255)).unwrap_or_default(),
            action: o.action.map(|a| truncate(a, 47)).unwrap_or_default(),
            tone: o.tone,
            show_timer: o.show_timer,
            duration: if o.duration != 0.0 {
                o.duration
            } else if o.show_timer {
                6.0
            } else {
                4.0
            },
            height: 64.0,
            ..Default::default()
        });
        self.animating = true;
        handle
    }

    pub fn toast_action_clicked(&mut self, handle: i32) -> bool {
        for t in self.toasts.iter_mut() {
            if t.handle == handle && t.action_clicked {
                t.action_clicked = false;
                return true;
            }
        }
        false
    }

    pub fn toast_dismiss(&mut self, handle: i32) {
        for t in self.toasts.iter_mut() {
            if t.handle == handle {
                t.dismissed = true;
            }
        }
    }

    pub(crate) fn toasts_render_impl(&mut self) {
        if self.toasts.is_empty() {
            return;
        }
        let root_id: Id = 0x70A57;
        let ts = self.st::<ToastsState>(root_id);
        let hovered = self.hot_layer == root_id;
        self.tween(&mut ts.hover, if hovered { 1.0 } else { 0.0 }, T_HOVER);
        let w = fmin(360.0, self.vw - 32.0);
        let mut toasts = std::mem::take(&mut self.toasts);
        for t in toasts.iter_mut() {
            if !hovered && t.duration > 0.0 && !t.dismissed {
                t.age += self.dt;
                if t.age >= t.duration {
                    t.dismissed = true;
                } else {
                    self.wakeup_after(t.duration - t.age + 0.01);
                }
            }
            let tgt = if t.dismissed { 0.0 } else { 1.0 };
            self.spring(
                &mut t.enter,
                tgt,
                (if t.dismissed { 0.22 } else { 0.38 }, 0.0),
            );
        }
        toasts.retain(|rt| {
            let gone = if rt.sx.x > 0.5 {
                rt.sx.x >= w + 40.0
            } else {
                rt.enter.x <= 0.01
            };
            !(rt.dismissed && gone)
        });
        if toasts.is_empty() {
            self.toasts = toasts;
            return;
        }
        let (gap, peek) = (8.0f32, 10.0f32);
        let expanded = ts.hover > 0.5;
        let mut total = 0.0f32;
        let mut visible = 0;
        for t in toasts.iter().rev() {
            if t.dismissed {
                continue;
            }
            total += t.height + if visible > 0 { gap } else { 0.0 };
            visible += 1;
        }
        let n = toasts.len();
        let front_h = toasts[n - 1].height;
        let collapsed_h = front_h + peek * (visible - 1).min(2) as f32;
        let mut hh = if expanded { total } else { collapsed_h };
        if hh < 1.0 {
            hh = front_h;
        }
        let root = self.float_begin(root_id, 0x7FFFFF00, 0, PLACE_POINT, 0.0);
        {
            let (vw, vh) = (self.vw, self.vh);
            let rn = self.node(root);
            rn.fx = vw - w - 16.0;
            rn.fy = vh - 16.0 - hh;
            rn.w = px(w);
            rn.h = px(hh);
            rn.flags |= NF_HIT_OPAQUE;
        }
        let mut ty = [0.0f32; 16];
        let mut tsc = [0.0f32; 16];
        let mut talpha = [0.0f32; 16];
        let mut tlevel = [0i32; 16];
        {
            let mut y_expanded = hh;
            let mut depth = 0;
            for i in (0..n).rev() {
                let t = &mut toasts[i];
                let level = depth;
                let target_y_exp = y_expanded - t.height;
                let mut target_y_col =
                    hh - front_h - peek * level.min(3) as f32 + (front_h - t.height);
                if level == 0 {
                    target_y_col = hh - t.height;
                }
                let target = lerp(target_y_col, target_y_exp, ts.hover);
                if t.y.x == 0.0 && t.y.v == 0.0 {
                    t.y.x = target;
                }
                self.spring(&mut t.y, target, SPRING_SMOOTH);
                ty[i] = t.y.x;
                tsc[i] = lerp(1.0 - 0.05 * level.min(3) as f32, 1.0, ts.hover);
                talpha[i] = if level >= 3 && !expanded { 0.0 } else { 1.0 };
                tlevel[i] = level;
                if !t.dismissed {
                    y_expanded -= t.height + gap;
                    depth += 1;
                }
            }
        }
        for i in 0..n {
            let t = &mut toasts[i];
            let (sc, al) = (tsc[i], talpha[i]);
            let e = clampf(t.enter.x, 0.0, 1.0);
            let tid = hash(&t.handle.to_le_bytes(), root_id);
            if !t.dismissed {
                let sr = self.interact(tid, IF_DRAG);
                if sr.pressed && !t.swiping && self.mpressed[0] {
                    t.swiping = true;
                    t.grab_x = self.mx - t.sx.x;
                    t.vel = 0.0;
                }
                if t.swiping {
                    if self.mdown[0] {
                        let raw = self.mx - t.grab_x;
                        let dx = if raw >= 0.0 {
                            raw
                        } else {
                            raw * w * 0.55 / (w + 0.55 * -raw) * 0.35
                        };
                        if self.dt > 0.0 {
                            t.vel = lerp(t.vel, (dx - t.sx.x) / self.dt, 0.5);
                        }
                        t.sx.x = dx;
                        t.sx.v = 0.0;
                        if raw.abs() > 3.0 {
                            self.set_cursor(Cursor::Move);
                        }
                        self.animating = true;
                    } else {
                        t.swiping = false;
                        if t.sx.x > w * 0.35 || t.vel > 600.0 {
                            t.dismissed = true;
                            t.sx.v = fmin(fmax(t.vel, 900.0), 2400.0);
                        } else {
                            t.sx.v = clampf(t.vel, -1500.0, 1500.0);
                        }
                    }
                }
            }
            if !t.swiping {
                let flung = t.dismissed && t.sx.x > 0.5;
                self.spring(
                    &mut t.sx,
                    if flung { w + 48.0 } else { 0.0 },
                    if flung { (0.3, 0.0) } else { (0.42, 0.2) },
                );
            }
            let swipe_fade = 1.0 - 0.7 * clampf(t.sx.x / w, 0.0, 1.0);
            let tn = self.absolute(
                tid,
                t.sx.x,
                ty[i] + if t.sx.x > 0.5 { 0.0 } else { (1.0 - e) * 24.0 },
                w,
                t.height,
            );
            self.mark_interactive(tn, 0);
            let (bg, bc, rc) = (
                self.c(Token::SurfaceRaised),
                self.float_border(0.07),
                self.theme.radius_control,
            );
            {
                let pt = self.tune(self.theme.pads.toast, Pad::NONE, None);
                let nd = self.node(tn);
                nd.h = FIT;
                nd.dir = Dir::Row as u8;
                nd.gap = 12.0;
                nd.align = Align::Start as u8;
                nd.pad = [14.0, 12.0, 14.0, 16.0];
                pt.apply(&mut nd.pad);
                nd.bg = bg;
                nd.border = 1.0;
                nd.border_color = bc;
                nd.radius = corners(rc);
                nd.elevation = Elevation::Floating;
                nd.elevation_alpha = 0.8;
                nd.opacity = (if t.sx.x > 0.5 && t.dismissed { 1.0 } else { e }) * al * swipe_fade;
                nd.scale = sc;
            }
            if t.show_timer && t.duration > 0.0 {
                let frac = 1.0 - t.age / t.duration;
                let c = if self.accent == Accent::Neutral {
                    self.c(Token::TextMuted)
                } else {
                    self.c(Token::Accent)
                };
                let nd = self.node(tn);
                nd.paint = Some(std::rc::Rc::new(move |ui: &mut Ctx, k: usize| {
                    let r = ui.nodes[k].rect;
                    let inset = ui.nodes[k].radius.bl;
                    let ww = (r.w - inset * 2.0) * clampf(frac, 0.0, 1.0);
                    if ww > 0.0 {
                        ui.draw_rect(rect(r.x + inset, r.y + r.h - 3.0, ww, 2.0), corners(1.0), c);
                    }
                }));
                nd.flags |= NF_PAINT_AFTER;
                if !hovered && !t.dismissed {
                    self.animating = true;
                }
            }
            self.push_id_int(t.handle);
            self.open(tn);
            let (icon, ic) = match t.tone {
                Tone::Success => (Some(icons::CIRCLE_CHECK), self.c(Token::Success)),
                Tone::Warning => (Some(icons::TRIANGLE_ALERT), self.c(Token::Warning)),
                Tone::Danger => (Some(icons::CIRCLE_ALERT), self.c(Token::Danger)),
                Tone::Info => (Some(icons::INFO), self.theme.tone_sky),
                _ => (None, self.c(Token::TextSecondary)),
            };
            if let Some(icon) = icon {
                let ib = self.node_new(0);
                self.node(ib).pad[0] = 1.0;
                self.open(ib);
                self.icon_node(icon, 16.0, ic);
                self.close();
            }
            let col = self.node_new(0);
            self.node(col).gap = 2.0;
            self.node(col).w = FILL;
            self.open(col);
            let fs = self.fsz(self.theme.text_body);
            let fg = self.c(Token::Foreground);
            let tt = self.text_node(t.title.as_bytes(), FONT_MEDIUM, fs, fg, true);
            self.node(tt).line_height = 1.4;
            if !t.desc.is_empty() {
                let fs2 = self.fsz(self.theme.text_body - 0.5);
                let c2 = self.c(Token::TextSecondary);
                self.text_node(t.desc.as_bytes(), FONT_BODY, fs2, c2, true);
            }
            self.close();
            if !t.action.is_empty() {
                let a = t.action.clone();
                if self.button(
                    &a,
                    ButtonOpts {
                        size: ControlSize::Sm,
                        ..Default::default()
                    },
                ) {
                    t.action_clicked = true;
                    t.dismissed = true;
                }
            }
            if self.icon_button(
                icons::X,
                ButtonOpts {
                    size: ControlSize::Sm,
                    color: Color::TEXT_MUTED,
                    ..Default::default()
                },
            ) {
                t.dismissed = true;
            }
            let ln = self.last_node;
            {
                let nd = self.node(ln);
                nd.w = px(24.0);
                nd.h = px(24.0);
                nd.opacity = 0.35 + 0.65 * ts.hover;
            }
            self.close();
            self.pop_id();
            if tlevel[i] > 0 {
                let mut c = self.nodes[tn as usize].first;
                while c >= 0 {
                    self.nodes[c as usize].opacity = fmax(0.001, ts.hover);
                    c = self.nodes[c as usize].next;
                }
            }
            let pr = self.prev_rect(tid);
            if pr.h > 0.0 {
                t.height = pr.h;
            }
        }
        self.float_end();
        self.toasts = toasts;
    }
}

/// A calendar date; month 1..12.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Date {
    pub year: i32,
    pub month: i32,
    pub day: i32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DateOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub label: Option<&'a str>,
    pub placeholder: Option<&'a str>,
    pub width: Size,
    /// days before this one are dimmed and cannot be picked
    pub min: Option<Date>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Command<'a> {
    pub title: &'a str,
    pub icon: Option<&'a str>,
    pub shortcut: Option<&'a str>,
    pub group: Option<&'a str>,
}

/// Today's local date.
pub fn date_today() -> Date {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct SystemTime {
            year: u16,
            month: u16,
            dow: u16,
            day: u16,
            hour: u16,
            min: u16,
            sec: u16,
            ms: u16,
        }
        extern "system" {
            fn GetLocalTime(st: *mut SystemTime);
        }
        let mut st = SystemTime {
            year: 0,
            month: 0,
            dow: 0,
            day: 0,
            hour: 0,
            min: 0,
            sec: 0,
            ms: 0,
        };
        unsafe { GetLocalTime(&mut st) };
        Date {
            year: st.year as i32,
            month: st.month as i32,
            day: st.day as i32,
        }
    }
    #[cfg(unix)]
    {
        #[repr(C)]
        struct Tm {
            sec: i32,
            min: i32,
            hour: i32,
            mday: i32,
            mon: i32,
            year: i32,
            wday: i32,
            yday: i32,
            isdst: i32,
            gmtoff: i64,
            zone: *const u8,
        }
        extern "C" {
            fn time(t: *mut i64) -> i64;
            fn localtime_r(t: *const i64, tm: *mut Tm) -> *mut Tm;
        }
        let mut tm = Tm {
            sec: 0,
            min: 0,
            hour: 0,
            mday: 0,
            mon: 0,
            year: 0,
            wday: 0,
            yday: 0,
            isdst: 0,
            gmtoff: 0,
            zone: std::ptr::null(),
        };
        unsafe {
            let now = time(std::ptr::null_mut());
            localtime_r(&now, &mut tm);
        }
        Date {
            year: tm.year + 1900,
            month: tm.mon + 1,
            day: tm.mday,
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        let days = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() / 86400)
            .unwrap_or(0) as i64;
        let z = days + 719468;
        let era = z.div_euclid(146097);
        let doe = z - era * 146097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        Date {
            year: (yoe + era * 400 + if m <= 2 { 1 } else { 0 }) as i32,
            month: m as i32,
            day: d as i32,
        }
    }
}

fn days_in_month(y: i32, m: i32) -> i32 {
    const DM: [i32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if m == 2 && ((y % 4 == 0 && y % 100 != 0) || y % 400 == 0) {
        return 29;
    }
    DM[((m - 1) % 12) as usize]
}

/// 0 = Monday.
fn weekday(mut y: i32, m: i32, d: i32) -> i32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    if m < 3 {
        y -= 1;
    }
    let w = (y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + d) % 7;
    (w + 6) % 7
}

pub(crate) const MONTH_NAMES: [&str; 12] = [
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

fn rgb_to_hsv(c: Color) -> (f32, f32, f32) {
    let (r, g, b) = (c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0);
    let mx = fmax(r, fmax(g, b));
    let mn = fmin(r, fmin(g, b));
    let d = mx - mn;
    let v = mx;
    let s = if mx > 0.0 { d / mx } else { 0.0 };
    if d <= 0.0 {
        return (0.0, s, v);
    }
    let mut hh = if mx == r {
        ((g - b) / d) % 6.0
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    hh *= 60.0;
    if hh < 0.0 {
        hh += 360.0;
    }
    (hh, s, v)
}

pub(crate) fn hsv(h: f32, s: f32, v: f32) -> Color {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    rgba(
        ((r + m) * 255.0 + 0.5) as i32,
        ((g + m) * 255.0 + 0.5) as i32,
        ((b + m) * 255.0 + 0.5) as i32,
        255,
    )
}

fn fuzzy(text: &str, q: &[u8]) -> i32 {
    if q.is_empty() {
        return 1;
    }
    let t = text.as_bytes();
    let (mut score, mut run) = (0i32, 0i32);
    let mut ti = 0usize;
    for &c in q {
        let qc = c.to_ascii_lowercase_az();
        if qc == b' ' {
            continue;
        }
        let mut found = false;
        while ti < t.len() {
            let tc = t[ti].to_ascii_lowercase_az();
            let word_start = ti == 0 || t[ti - 1] == b' ';
            ti += 1;
            if tc == qc {
                found = true;
                run += 1;
                score += 1 + run + if word_start { 3 } else { 0 };
                break;
            }
            run = 0;
        }
        if !found {
            return -1;
        }
    }
    score
}

#[derive(Default)]
struct CalState {
    view_y: i32,
    view_m: i32,
    init: bool,
}

#[derive(Default)]
struct ColorState {
    h: f32,
    s: f32,
    v: f32,
    init: bool,
}

#[derive(Default)]
struct PaletteState {
    query: Vec<u8>,
    highlight: i32,
    was_open: bool,
    t: Spring,
}

impl Ctx {
    /// Overrides "today" (for deterministic screenshots); None uses the clock.
    pub fn set_today(&mut self, d: Option<Date>) {
        self.today_override = d;
    }
    pub(crate) fn today(&self) -> Date {
        self.today_override.unwrap_or_else(date_today)
    }

    pub fn calendar(&mut self, id_str: &str, value: Option<&mut Date>) -> bool {
        self.calendar_from(id_str, value, None)
    }

    /// `calendar` where days before `min` are dimmed and cannot be picked.
    pub fn calendar_from(
        &mut self,
        id_str: &str,
        mut value: Option<&mut Date>,
        min: Option<Date>,
    ) -> bool {
        let id = self.make_id(id_str);
        let st = self.st::<CalState>(id);
        let today = self.today();
        if !st.init {
            let base = match &value {
                Some(v) if v.year != 0 => **v,
                _ => today,
            };
            st.view_y = base.year;
            st.view_m = base.month;
            st.init = true;
        }
        let mut changed = false;
        self.push_id(id_str);
        let col = self.node_new(id);
        {
            let n = self.node(col);
            n.gap = 8.0;
            n.w = px(7.0 * 34.0 + 6.0 * 2.0);
            n.self_align = ALIGN_NOSTRETCH;
        }
        self.open(col);
        let head = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.calendar_week, Pad::NONE, None);
            let n = self.node(head);
            n.dir = Dir::Row as u8;
            n.gap = 2.0;
            n.pad[3] = 6.0;
            pt.apply(&mut n.pad);
        }
        self.open(head);
        let title = format!("{} {}", MONTH_NAMES[(st.view_m - 1) as usize], st.view_y);
        let fs = self.fsz(self.theme.text_body + 1.0);
        let fg = self.c(Token::Foreground);
        let ht = self.text_node(title.as_bytes(), FONT_MEDIUM, fs, fg, false);
        self.node(ht).line_height = 1.3;
        self.node(ht).w = FILL;
        if self.icon_button(
            icons::CHEVRON_LEFT,
            ButtonOpts {
                size: ControlSize::Sm,
                tooltip: Some("Previous month"),
                ..Default::default()
            },
        ) {
            st.view_m -= 1;
            if st.view_m < 1 {
                st.view_m = 12;
                st.view_y -= 1;
            }
        }
        if self.icon_button(
            icons::CHEVRON_RIGHT,
            ButtonOpts {
                size: ControlSize::Sm,
                tooltip: Some("Next month"),
                ..Default::default()
            },
        ) {
            st.view_m += 1;
            if st.view_m > 12 {
                st.view_m = 1;
                st.view_y += 1;
            }
        }
        self.close();
        let grid = self.node_new(0);
        self.apply_box(
            grid,
            &Boxed {
                dir: Dir::Grid,
                columns: 7,
                gap: 2.0,
                ..Default::default()
            },
        );
        self.open(grid);
        for wd in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"] {
            let fs = self.fsz(self.theme.text_sm);
            let m = self.c(Token::TextMuted);
            let t = self.text_node(wd.as_bytes(), FONT_BODY, fs, m, false);
            self.node(t).text_align = TextAlign::Center as u8;
            self.node(t).line_height = 2.0;
        }
        let first = weekday(st.view_y, st.view_m, 1);
        let dim = days_in_month(st.view_y, st.view_m);
        let pm = if st.view_m == 1 { 12 } else { st.view_m - 1 };
        let py = if st.view_m == 1 {
            st.view_y - 1
        } else {
            st.view_y
        };
        let pdim = days_in_month(py, pm);
        for cell in 0..42 {
            let mut day = cell - first + 1;
            let (mut y, mut m) = (st.view_y, st.view_m);
            let mut outside = false;
            if day < 1 {
                day += pdim;
                m = pm;
                y = py;
                outside = true;
            } else if day > dim {
                day -= dim;
                m = if st.view_m == 12 { 1 } else { st.view_m + 1 };
                y = if st.view_m == 12 {
                    st.view_y + 1
                } else {
                    st.view_y
                };
                outside = true;
            }
            let key = y * 10000 + m * 100 + day;
            let did = hash(&key.to_le_bytes(), id);
            let r = self.interact(did, IF_FOCUSABLE);
            let blocked = min.is_some_and(|floor| {
                date_to_days(Date {
                    year: y,
                    month: m,
                    day,
                }) < date_to_days(floor)
            });
            let hv = self.st::<f32>(did);
            self.tween(hv, if r.hovered && !blocked { 1.0 } else { 0.0 }, T_HOVER);
            let sel = value
                .as_ref()
                .is_some_and(|v| v.year == y && v.month == m && v.day == day);
            let is_today = today.year == y && today.month == m && today.day == day;
            let bg = if sel {
                self.c(Token::ControlOn)
            } else {
                alpha(self.c(Token::Hover), *hv * 1.4)
            };
            let bs = self.c(Token::BorderStrong);
            let c = self.node_new(did);
            {
                let cn = self.node(c);
                cn.h = px(34.0);
                cn.dir = Dir::Row as u8;
                cn.align = Align::Center as u8;
                cn.justify = Justify::Center as u8;
                cn.radius = corners(17.0);
                cn.bg = bg;
                if is_today && !sel {
                    cn.border = 1.0;
                    cn.border_color = bs;
                }
            }
            self.mark_interactive(c, IF_FOCUSABLE);
            if r.hovered && !blocked {
                self.set_cursor(Cursor::Hand);
            }
            self.open(c);
            let buf = format!("{}", day);
            let fg = if sel {
                self.c(Token::ControlGlyph)
            } else if blocked {
                alpha(self.c(Token::TextMuted), 0.45)
            } else if outside {
                self.c(Token::TextMuted)
            } else {
                self.c(Token::Foreground)
            };
            let fs = self.fsz(self.theme.text_body);
            let t = self.text_node(
                buf.as_bytes(),
                if sel || is_today {
                    FONT_MEDIUM
                } else {
                    FONT_BODY
                },
                fs,
                fg,
                false,
            );
            self.node(t).line_height = 1.0;
            self.node(t).flags |= NF_TABULAR;
            self.close();
            if r.focus_visible {
                let n = self.node(c);
                n.paint = Some(std::rc::Rc::new(crate::controls::paint_focus_ring_node));
                n.flags |= NF_PAINT_AFTER;
            }
            if r.clicked && !blocked {
                if let Some(v) = value.as_deref_mut() {
                    *v = Date {
                        year: y,
                        month: m,
                        day,
                    };
                    if outside {
                        st.view_y = y;
                        st.view_m = m;
                    }
                    changed = true;
                }
            }
        }
        self.close();
        self.close();
        self.pop_id();
        changed
    }

    pub fn date_picker(&mut self, id_str: &str, value: &mut Date, o: DateOpts) -> bool {
        let id = self.make_id(id_str);
        let pid = id ^ 0xDA7E;
        let pi = self.popup_get(pid, true);
        let r = self.interact(id, IF_FOCUSABLE);
        if let Some(i) = pi {
            if r.clicked {
                let o2 = self.popups[i].open;
                self.popup_set(pid, !o2);
                self.popups[i].at_mouse = false;
            }
        }
        let hv = self.st::<f32>(id);
        self.tween(hv, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        let mut col = -1;
        if o.label.is_some() {
            col = self.node_new(0);
            self.node(col).gap = 6.0;
            self.node(col).w = if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            };
            self.open(col);
            self.field_label(o.label);
        }
        let h = self.control_height(ControlSize::Md);
        let open = pi.is_some_and(|i| self.popups[i].open);
        let bc = mix(
            self.control_edge(*hv),
            self.edge_on(),
            if open { 1.0 } else { 0.0 },
        );
        let (surf, rc) = (
            self.c(Token::Surface),
            fmin(self.theme.radius_control, h * 0.5),
        );
        let i = self.node_new(id);
        {
            let n = self.node(i);
            n.dir = Dir::Row as u8;
            n.align = Align::Center as u8;
            n.gap = 8.0;
            n.h = px(h);
        }
        if col >= 0 {
            self.node(i).w = FILL;
        } else {
            self.soft_width(i, o.width, 220.0);
        }
        {
            let pt = self.tune(self.theme.pads.date_picker, o.padding, o.density);
            let n = self.node(i);
            n.pad[1] = FIELD_PAD;
            n.pad[3] = FIELD_PAD_ICON;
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
        self.open(i);
        let m = self.c(Token::TextMuted);
        self.icon_node(icons::CALENDAR, 16.0, m);
        let has = value.year > 0;
        let txt = if has {
            format!(
                "{} {}, {}",
                &MONTH_NAMES[((value.month - 1) % 12) as usize][..3],
                value.day,
                value.year
            )
        } else {
            o.placeholder.unwrap_or("Pick a date").to_string()
        };
        let fs = self.fsz(self.theme.text_body);
        let c = if has { self.c(Token::Foreground) } else { m };
        let t = self.text_node(txt.as_bytes(), FONT_BODY, fs, c, false);
        self.node(t).line_height = 1.3;
        self.node(t).w = FILL;
        self.close();
        if col >= 0 {
            self.close();
        }
        self.last_id = id;
        let mut changed = false;
        if self.popup_begin(pid, id, Placement::BottomStart as u8, 0.0, 12.0, 0.0, false) {
            if self.calendar_from("#cal", Some(&mut *value), o.min) {
                changed = true;
                self.popup_set(pid, false);
            }
            self.popup_end();
        }
        changed
    }

    /// Opens the popover of the color picker with this id from code (a double
    /// click on a gradient stop), in sync with the color it will edit.
    pub(crate) fn color_picker_open(&mut self, id: Id, value: Color) {
        let st = self.st::<ColorState>(id);
        (st.h, st.s, st.v) = rgb_to_hsv(value);
        st.init = true;
        self.popup_set(id ^ 0xC010E, true);
        if let Some(i) = self.popup_get(id ^ 0xC010E, false) {
            self.popups[i].at_mouse = false;
        }
    }

    pub fn color_picker(&mut self, id_str: &str, value: &mut Color) -> bool {
        let id = self.make_id(id_str);
        let pid = id ^ 0xC010E;
        let st = self.st::<ColorState>(id);
        let old = *value;
        if !st.init {
            (st.h, st.s, st.v) = rgb_to_hsv(*value);
            st.init = true;
        }
        let pi = self.popup_get(pid, true);
        let r = self.interact(id, IF_FOCUSABLE);
        if let Some(i) = pi {
            if r.clicked {
                let o2 = self.popups[i].open;
                self.popup_set(pid, !o2);
                self.popups[i].at_mouse = false;
                (st.h, st.s, st.v) = rgb_to_hsv(*value);
            }
        }
        let hv = self.st::<f32>(id ^ 1);
        self.tween(hv, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        let (surf, edge, rc) = (
            self.c(Token::Surface),
            self.control_edge(*hv),
            fmin(self.theme.radius_control, 36.0 * 0.5),
        );
        let i = self.node_new(id);
        {
            let pt = self.tune(self.theme.pads.color_field, Pad::NONE, None);
            let n = self.node(i);
            n.dir = Dir::Row as u8;
            n.align = Align::Center as u8;
            n.gap = 8.0;
            n.h = px(36.0);
            n.pad[1] = FIELD_PAD;
            n.pad[3] = 6.0;
            pt.apply(&mut n.pad);
            n.radius = corners(rc);
            n.bg = surf;
            n.border = 1.0;
            n.border_color = edge;
            n.self_align = ALIGN_NOSTRETCH;
        }
        self.mark_interactive(i, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(i);
        let sw = self.leaf(0, px(24.0), px(24.0));
        {
            let n = self.node(sw);
            n.bg = *value;
            n.radius = corners(12.0);
            n.border = 1.0;
            n.border_color = rgba(0, 0, 0, 30);
        }
        let hex = format!("#{:02X}{:02X}{:02X}", value.r, value.g, value.b);
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        let t = self.text_node(hex.as_bytes(), FONT_MONO, fs, fg, false);
        self.node(t).line_height = 1.3;
        self.close();
        self.last_id = id;
        if self.popup_begin(
            pid,
            id,
            Placement::BottomStart as u8,
            240.0,
            12.0,
            12.0,
            false,
        ) {
            let svid = self.make_id("#sv");
            let hid = self.make_id("#hue");
            let sr = self.interact(svid, IF_DRAG);
            let hr = self.interact(hid, IF_DRAG);
            let svr = self.prev_rect(svid);
            let hrr = self.prev_rect(hid);
            if sr.active && self.mdown[0] && svr.w > 0.0 {
                st.s = clampf((self.mx - svr.x) / svr.w, 0.0, 1.0);
                st.v = 1.0 - clampf((self.my - svr.y) / svr.h, 0.0, 1.0);
            }
            if hr.active && self.mdown[0] && hrr.w > 0.0 {
                st.h = clampf((self.mx - hrr.x) / hrr.w, 0.0, 0.9999) * 360.0;
            }
            if (sr.active || hr.active) && self.mdown[0] {
                *value = hsv(st.h, st.s, st.v);
            }
            let svn = self.leaf(svid, FILL, px(150.0));
            self.mark_interactive(svn, 0);
            let (h, s, v) = (st.h, st.s, st.v);
            self.node(svn).radius = corners(10.0);
            self.node(svn).paint = Some(std::rc::Rc::new(move |ui: &mut Ctx, k: usize| {
                let r = ui.nodes[k].rect;
                let hue = hsv(h, 1.0, 1.0);
                let white = rgba(255, 255, 255, 255);
                let idx = [0u32, 1, 2, 0, 2, 3];
                let v1 = [
                    CVert {
                        x: r.x,
                        y: r.y,
                        c: white,
                    },
                    CVert {
                        x: r.x + r.w,
                        y: r.y,
                        c: hue,
                    },
                    CVert {
                        x: r.x + r.w,
                        y: r.y + r.h,
                        c: hue,
                    },
                    CVert {
                        x: r.x,
                        y: r.y + r.h,
                        c: white,
                    },
                ];
                ui.draw_triangles(&v1, &idx);
                let (clear, black) = (rgba(0, 0, 0, 0), rgba(0, 0, 0, 255));
                let v2 = [
                    CVert {
                        x: r.x,
                        y: r.y,
                        c: clear,
                    },
                    CVert {
                        x: r.x + r.w,
                        y: r.y,
                        c: clear,
                    },
                    CVert {
                        x: r.x + r.w,
                        y: r.y + r.h,
                        c: black,
                    },
                    CVert {
                        x: r.x,
                        y: r.y + r.h,
                        c: black,
                    },
                ];
                ui.draw_triangles(&v2, &idx);
                ui.draw_rect_border(r, corners(0.0), rgba(0, 0, 0, 0), rgba(0, 0, 0, 30), 1.0);
                let c = vec2(r.x + s * r.w, r.y + (1.0 - v) * r.h);
                ui.draw_circle(c, 7.0, rgba(255, 255, 255, 255));
                ui.draw_circle(c, 5.0, hsv(h, s, v));
            }));
            let hn = self.leaf(hid, FILL, px(14.0));
            self.mark_interactive(hn, 0);
            self.node(hn).paint = Some(std::rc::Rc::new(move |ui: &mut Ctx, k: usize| {
                let r = ui.nodes[k].rect;
                let mut v = [CVert::default(); 14];
                let mut idx = [0u32; 36];
                for k in 0..=6 {
                    let c = hsv(fmin(k as f32 * 60.0, 359.9), 1.0, 1.0);
                    let x = r.x + r.w * k as f32 / 6.0;
                    v[k * 2] = CVert { x, y: r.y + 2.0, c };
                    v[k * 2 + 1] = CVert {
                        x,
                        y: r.y + r.h - 2.0,
                        c,
                    };
                }
                for k in 0..6 {
                    let a = k as u32 * 2;
                    idx[k * 6..k * 6 + 6].copy_from_slice(&[a, a + 2, a + 3, a, a + 3, a + 1]);
                }
                ui.push_clip(r);
                ui.draw_triangles(&v, &idx);
                ui.pop_clip();
                let th = rect(r.x + r.w * h / 360.0 - 4.0, r.y, 8.0, r.h);
                ui.draw_rect_border(
                    th,
                    corners(4.0),
                    hsv(h, 1.0, 1.0),
                    rgba(255, 255, 255, 255),
                    2.0,
                );
            }));
            const PRESETS: [u32; 8] = [
                0x111111, 0x7747ff, 0x0562ef, 0x00864b, 0xf3ad20, 0xc25300, 0xd1403a, 0xd23286,
            ];
            let row = self.node_new(0);
            self.node(row).dir = Dir::Row as u8;
            self.node(row).justify = Justify::Between as u8;
            self.open(row);
            let sr2 = self.c(Token::SurfaceRaised);
            for k in 0..8i32 {
                let cid = hash(&k.to_le_bytes(), pid);
                let cr = self.interact(cid, 0);
                let c = self.leaf(cid, px(22.0), px(22.0));
                let pc = Color::hex(PRESETS[k as usize]);
                let same = pc.r == value.r && pc.g == value.g && pc.b == value.b;
                {
                    let n = self.node(c);
                    n.bg = pc;
                    n.radius = corners(11.0);
                    if same {
                        n.border = 2.0;
                        n.border_color = sr2;
                        n.elevation = Elevation::Resting;
                    }
                }
                self.mark_interactive(c, 0);
                if cr.hovered {
                    self.set_cursor(Cursor::Hand);
                }
                if cr.clicked {
                    *value = pc;
                    (st.h, st.s, st.v) = rgb_to_hsv(pc);
                }
            }
            self.close();
            self.popup_end();
        }
        old != *value
    }

    /// Command palette; returns the chosen command index or -1.
    pub fn command_palette(&mut self, open: &mut bool, cmds: &[Command]) -> i32 {
        let id = self.make_id("#command-palette");
        let st = self.st::<PaletteState>(id);
        let is_open = *open;
        if is_open && !st.was_open {
            st.query.clear();
            st.highlight = 0;
        }
        st.was_open = is_open;
        if is_open {
            self.spring(&mut st.t, 1.0, SPRING_ENTER);
        } else {
            self.spring(&mut st.t, 0.0, SPRING_EXIT);
        }
        if !is_open && st.t.x <= 0.01 {
            st.t = Spring::default();
            return -1;
        }
        let t = clampf(st.t.x, 0.0, 1.0);
        let mut chosen = -1i32;
        let scrim_id = id ^ 0x5C819;
        if is_open {
            if self.key_pressed(Key::Escape) {
                *open = false;
                self.kpressed[Key::Escape as usize] = 0;
            }
            if self.mreleased[0] && self.hot == scrim_id && self.active == scrim_id {
                *open = false;
            }
        }
        self.interact(scrim_id, 0);
        if is_open {
            self.modal_layer = id;
            self.modal_z = 0x7FFF0000;
        }
        let root = self.float_begin(id, 0x7FFF0000, 0, PLACE_FULL, 0.0);
        let scrim = alpha(self.c(Token::Scrim), t * 0.7);
        let vh = self.vh;
        {
            let rn = self.node(root);
            rn.id = scrim_id;
            rn.bg = scrim;
            rn.flags |= NF_BLOCKER | NF_INTERACTIVE;
            rn.dir = Dir::Stack as u8;
            rn.align = Align::Center as u8;
            rn.justify = Justify::Start as u8;
            rn.pad[0] = fmax(24.0, vh * 0.14);
        }
        if !is_open {
            self.push_disabled(true);
        }
        self.push_id("#palette");
        let panel = self.node_new(id ^ 0x9A4E);
        let (bg, bc, rp, vw) = (
            self.c(Token::SurfaceRaised),
            self.float_border(0.07),
            self.theme.radius_panel,
            self.vw,
        );
        {
            let pn = self.node(panel);
            pn.w = px(fmin(580.0, vw - 32.0));
            pn.bg = bg;
            pn.border = 1.0;
            pn.border_color = bc;
            pn.radius = corners(rp);
            pn.elevation = Elevation::Floating;
            pn.flags |= NF_HIT_OPAQUE | NF_CLIP;
            pn.opacity = t;
            pn.scale = ENTER_SCALE + (1.0 - ENTER_SCALE) * t;
            pn.ty = (1.0 - t) * -8.0;
        }
        self.open(panel);
        let sr = self.node_new(0);
        self.node(sr).pad = [8.0, 10.0, 8.0, 10.0];
        self.tune(self.theme.pads.palette_search, Pad::NONE, None)
            .apply(&mut self.node(sr).pad);
        self.open(sr);
        let io = crate::InputOpts {
            placeholder: Some("Type a command or search"),
            size: ControlSize::Lg,
            ..Default::default()
        };
        let qid = self.make_id("#query");
        if is_open {
            self.focus = qid;
        }
        let mut q = std::mem::take(&mut st.query);
        let f = self.text_field(qid, &mut q, 128, &io, false, true, Some(icons::SEARCH));
        st.query = q;
        if f & CHANGED != 0 {
            st.highlight = 0;
        }
        self.close();
        let sep = self.leaf(0, FILL, px(1.0));
        let border = self.c(Token::Border);
        self.node(sep).bg = border;
        let mut order: Vec<i32> = Vec::new();
        let mut scores: Vec<i32> = Vec::new();
        for (k, c) in cmds.iter().enumerate() {
            let s = fuzzy(c.title, &st.query);
            if s < 0 {
                continue;
            }
            order.push(k as i32);
            scores.push(s);
        }
        let n = order.len();
        if !st.query.is_empty() {
            for a in 1..n {
                let (o2, s2) = (order[a], scores[a]);
                let mut b = a as i32 - 1;
                while b >= 0 && scores[b as usize] < s2 {
                    order[b as usize + 1] = order[b as usize];
                    scores[b as usize + 1] = scores[b as usize];
                    b -= 1;
                }
                order[(b + 1) as usize] = o2;
                scores[(b + 1) as usize] = s2;
            }
        }
        if n > 0 {
            let ni = n as i32;
            if self.key_pressed(Key::Down) {
                st.highlight = (st.highlight + 1) % ni;
            }
            if self.key_pressed(Key::Up) {
                st.highlight = (st.highlight + ni - 1) % ni;
            }
            if st.highlight >= ni {
                st.highlight = ni - 1;
            }
        }
        let pad = self
            .tune(self.theme.pads.palette_list, Pad::NONE, None)
            .side(6.0, 0);
        let sb = Boxed {
            max_height: 340.0,
            pad,
            ..Default::default()
        };
        let list_id = self.make_id("#list");
        self.scroll_begin_ex(list_id, &sb, false);
        let cur = self.current();
        self.node(cur).h = FIT;
        let mut last_group: Option<&str> = None;
        for j in 0..n {
            let c = &cmds[order[j] as usize];
            if st.query.is_empty() {
                if let Some(g) = c.group {
                    if last_group != Some(g) {
                        let gl = self.node_new(0);
                        {
                            let pt = self.tune(self.theme.pads.palette_group, Pad::NONE, None);
                            let nd = self.node(gl);
                            nd.pad[0] = if j == 0 { 4.0 } else { 10.0 };
                            nd.pad[2] = 4.0;
                            nd.pad[3] = 10.0;
                            pt.apply(&mut nd.pad);
                        }
                        self.open(gl);
                        let fs = self.fsz(self.theme.text_sm);
                        let m = self.c(Token::TextMuted);
                        let gt = self.text_node(g.as_bytes(), FONT_MEDIUM, fs, m, false);
                        self.node(gt).line_height = 1.3;
                        self.close();
                        last_group = Some(g);
                    }
                }
            }
            let cid = hash(&order[j].to_le_bytes(), id);
            let r = self.interact(cid, 0);
            if r.hovered && (self.mx != self.pmx || self.my != self.pmy) {
                st.highlight = j as i32;
            }
            let hl = st.highlight == j as i32;
            let act = self.c(Token::Active);
            let it = self.node_new(cid);
            {
                let pt = self.tune(self.theme.pads.palette_item, Pad::NONE, None);
                let nd = self.node(it);
                nd.dir = Dir::Row as u8;
                nd.align = Align::Center as u8;
                nd.gap = 12.0;
                nd.h = px(40.0);
                nd.pad[1] = 12.0;
                nd.pad[3] = 12.0;
                pt.apply(&mut nd.pad);
                nd.radius = corners(rp - 6.0);
                nd.bg = if hl { act } else { rgba(0, 0, 0, 0) };
            }
            self.mark_interactive(it, 0);
            if r.hovered {
                self.set_cursor(Cursor::Hand);
            }
            self.open(it);
            if let Some(ic) = c.icon {
                let col = if hl {
                    self.c(Token::Foreground)
                } else {
                    self.c(Token::TextSecondary)
                };
                self.icon_node(ic, 16.0, col);
            }
            let fs = self.fsz(self.theme.text_body + 0.5);
            let fg = self.c(Token::Foreground);
            let tt = self.text_node(c.title.as_bytes(), FONT_BODY, fs, fg, false);
            self.node(tt).line_height = 1.3;
            self.node(tt).w = FILL;
            if let Some(sc) = c.shortcut {
                self.kbd(sc);
            }
            self.close();
            if hl && self.has_prev_rect(cid) {
                let ss = self.st::<crate::widgets::ScrollState>(list_id);
                let rr = self.prev_rect(cid);
                let lr = self.prev_rect(list_id);
                if self.key_pressed(Key::Down) || self.key_pressed(Key::Up) {
                    if rr.y + rr.h > lr.y + lr.h {
                        ss.ty += rr.y + rr.h - (lr.y + lr.h) + 6.0;
                    }
                    if rr.y < lr.y {
                        ss.ty -= lr.y - rr.y + 6.0;
                    }
                }
            }
            if r.clicked || (hl && self.key_pressed(Key::Enter)) {
                chosen = order[j];
            }
        }
        if n == 0 {
            let e = self.node_new(0);
            {
                let pt = self.tune(self.theme.pads.palette_empty, Pad::NONE, None);
                let nd = self.node(e);
                nd.pad[0] = 28.0;
                nd.pad[2] = 28.0;
                pt.apply(&mut nd.pad);
                nd.align = Align::Center as u8;
            }
            self.open(e);
            let fs = self.fsz(self.theme.text_body);
            let m = self.c(Token::TextMuted);
            self.text_node(b"No results found", FONT_BODY, fs, m, false);
            self.close();
        }
        self.scroll_end_ex();
        let sep2 = self.leaf(0, FILL, px(1.0));
        self.node(sep2).bg = border;
        let foot = self.node_new(0);
        let sm = self.c(Token::SurfaceMuted);
        {
            let pt = self.tune(self.theme.pads.palette_footer, Pad::NONE, None);
            let nd = self.node(foot);
            nd.dir = Dir::Row as u8;
            nd.gap = 16.0;
            nd.pad = [10.0, 14.0, 10.0, 14.0];
            pt.apply(&mut nd.pad);
            nd.bg = sm;
            nd.radius.bl = rp - 1.0;
            nd.radius.br = rp - 1.0;
        }
        self.open(foot);
        let hints = [
            ("\u{2191} \u{2193}", "Navigate"),
            ("\u{21b5}", "Select"),
            ("Esc", "Close"),
        ];
        for (k, l) in hints {
            let hrow = self.node_new(0);
            self.node(hrow).dir = Dir::Row as u8;
            self.node(hrow).gap = 6.0;
            self.open(hrow);
            self.kbd(k);
            let fs = self.fsz(self.theme.text_sm);
            let c = self.c(Token::TextSecondary);
            let ht = self.text_node(l.as_bytes(), FONT_BODY, fs, c, false);
            self.node(ht).line_height = 1.3;
            self.close();
        }
        self.close();
        self.close();
        self.pop_id();
        if !is_open {
            self.pop_disabled();
        }
        self.float_end();
        if chosen >= 0 {
            *open = false;
            self.kpressed[Key::Enter as usize] = 0;
        }
        chosen
    }
}
