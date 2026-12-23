//! Disclosure and feedback: hover card, confirm popover, expandable text and
//! card, table of contents, banner, countdown and onboarding checklist
use crate::ctx::*;
use crate::layout::*;
use crate::theme::{alpha, mix};
use crate::widgets::ScrollState;
use crate::*;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default)]
pub struct HoverCardOpts {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub placement: Placement,
    pub width: f32,
    /// seconds before it opens, default 0.45
    pub delay: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ConfirmPopoverOpts<'a> {
    pub title: Option<&'a str>,
    pub description: Option<&'a str>,
    pub confirm_label: Option<&'a str>,
    pub cancel_label: Option<&'a str>,
    pub danger: bool,
    pub placement: Placement,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ExpandableTextOpts {
    /// lines shown while collapsed, default 3
    pub lines: i32,
    pub size: f32,
    pub color: Color,
    /// the background the last line fades into
    pub fade_to: Color,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ExpandableCardOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub description: Option<&'a str>,
    pub icon: Option<&'a str>,
    pub badge: Option<&'a str>,
    pub badge_tone: Tone,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TocItem<'a> {
    pub title: &'a str,
    pub anchor: &'a str,
    pub level: i32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BannerOpts<'a> {
    /// exact control height; None uses the size and density
    pub control_height: Option<f32>,
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    /// default accent
    pub tone: Tone,
    pub icon: Option<&'a str>,
    pub action: Option<&'a str>,
    pub dismissible: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CountdownOpts {
    pub hide_days: bool,
    pub compact: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CheckStep<'a> {
    pub title: &'a str,
    pub description: Option<&'a str>,
    pub action: Option<&'a str>,
    pub done: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ChecklistOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub title: Option<&'a str>,
    pub description: Option<&'a str>,
}

#[derive(Default)]
struct HcState {
    enter_t: f64,
    leave_t: f64,
    _anchor: Id,
}

#[derive(Default)]
struct EtState {
    h: Spring,
    open: bool,
    init: bool,
}

#[derive(Default)]
struct EcState {
    t: Spring,
    hover: f32,
    content_h: f32,
    init: bool,
}

struct TocState {
    y: Spring,
    h: Spring,
    progress: f32,
    init: bool,
    hover: [f32; 64],
}
impl Default for TocState {
    fn default() -> Self {
        TocState {
            y: Spring::default(),
            h: Spring::default(),
            progress: 0.0,
            init: false,
            hover: [0.0; 64],
        }
    }
}

#[derive(Default)]
struct BannerState {
    t: Spring,
    h: f32,
    init: bool,
}

#[derive(Default)]
struct RollState {
    shown: i32,
    prev: i32,
    t: f32,
    init: bool,
}

#[derive(Default)]
struct StepState {
    open: Spring,
    done: f32,
    hover: f32,
    init: bool,
}

fn anchor_id(anchor: &str) -> Id {
    hash_str(anchor, 0x70C0A7)
}

impl Ctx {
    fn accent_or_fg(&self) -> Color {
        if self.accent == Accent::Neutral {
            self.c(Token::Foreground)
        } else {
            self.c(Token::Accent)
        }
    }

    // ---- hover card ----

    /// Opens after hovering the previous component; build its content, then `hover_card_end`.
    pub fn hover_card_begin(&mut self, id_str: &str, o: HoverCardOpts) -> bool {
        let delay = if o.delay > 0.0 { o.delay } else { 0.45 };
        let pid = self.make_id(id_str) ^ 0x4C4D;
        let st = self.st::<HcState>(pid ^ 0x1);
        let anchor = self.last_id;
        let Some(pi) = self.popup_get(pid, true) else {
            return false;
        };
        let on_anchor = anchor != 0 && self.hot == anchor;
        let on_card = self.popups[pi].open && self.hot_layer == pid;
        if on_anchor || on_card {
            if st.enter_t == 0.0 {
                st.enter_t = self.time;
            }
            st.leave_t = 0.0;
        } else {
            st.enter_t = 0.0;
            if st.leave_t == 0.0 {
                st.leave_t = self.time;
            }
        }
        if !self.popups[pi].open && on_anchor {
            let waited = self.time - st.enter_t;
            if waited >= delay as f64 && !self.mdown[0] {
                self.popup_set(pid, true);
                self.popups[pi].at_mouse = false;
            } else {
                self.wakeup_after((delay as f64 - waited) as f32 + 0.01);
            }
        }
        if self.popups[pi].open && !on_anchor && !on_card {
            let gone = self.time - st.leave_t;
            if gone > 0.2 {
                self.popups[pi].open = false; // a short grace period lets the pointer cross the gap
            } else {
                self.wakeup_after((0.2 - gone) as f32 + 0.01);
            }
        }
        if self.popups[pi].open && on_anchor && self.mpressed[0] {
            self.popups[pi].open = false; // clicking the anchor means something else
        }
        self.popup_begin_tuned(
            pid,
            anchor,
            o.placement as u8,
            if o.width > 0.0 { o.width } else { 300.0 },
            16.0,
            10.0,
            false,
            o.padding,
            o.density,
        )
    }

    pub fn hover_card_end(&mut self) {
        self.popup_end();
    }

    pub fn hover_card(&mut self, id: &str, o: HoverCardOpts, f: impl FnOnce(&mut Ctx)) {
        if self.hover_card_begin(id, o) {
            f(self);
            self.hover_card_end();
        }
    }

    // ---- confirm popover ----

    /// A small "are you sure" popover; open it with `popover_open(id)`. Returns true when confirmed.
    pub fn confirm_popover(&mut self, id: &str, o: ConfirmPopoverOpts) -> bool {
        let pid = self.make_id(id); // resolved out here: the popover pushes its own id scope
        let frame = self.frame;
        let just_opened = self.popup_get(pid, false).is_some_and(|i| {
            self.popups[i].open && frame.wrapping_sub(self.popups[i].opened_frame) as i64 <= 1
        });
        let po = PopoverOpts {
            placement: o.placement,
            width: 290.0,
            pad: 16.0,
            gap: 6.0,
            ..Default::default()
        };
        if !self.popover_begin(id, &po) {
            return false;
        }
        let mut confirmed = false;
        if let Some(t) = o.title {
            let fs = self.fsz(self.theme.text_body);
            let c = self.c(Token::Foreground);
            let n = self.text_node(t.as_bytes(), FONT_MEDIUM, fs, c, true);
            self.node(n).line_height = 1.4;
        }
        if let Some(d) = o.description {
            let fs = self.fsz(self.theme.text_sm);
            let c = self.c(Token::TextSecondary);
            let n = self.text_node(d.as_bytes(), FONT_BODY, fs, c, true);
            self.node(n).line_height = 1.45;
        }
        let row = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.confirm_actions, Pad::NONE, None);
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.gap = 8.0;
            n.justify = Justify::End as u8;
            n.w = FILL;
            n.pad[0] = 8.0;
            pt.apply(&mut n.pad);
        }
        self.open(row);
        let mut bo = ButtonOpts {
            size: ControlSize::Sm,
            ..Default::default()
        };
        if self.button(o.cancel_label.unwrap_or("Cancel"), bo) {
            self.popup_set(pid, false);
        }
        bo.variant = if o.danger {
            ButtonVariant::Danger
        } else {
            ButtonVariant::Primary
        };
        if self.button(o.confirm_label.unwrap_or("Confirm"), bo) {
            confirmed = true;
        }
        // move focus into the question so Enter answers it instead of re-pressing the trigger
        if just_opened {
            self.focus = self.last_id;
        }
        self.close();
        let open = self
            .popup_get(pid, false)
            .is_some_and(|i| self.popups[i].open);
        if !self.edit && self.key_pressed(Key::Enter) && open {
            confirmed = true;
            self.kpressed[Key::Enter as usize] = 0;
        }
        self.popover_end();
        if confirmed {
            self.popup_set(pid, false);
        }
        confirmed
    }

    // ---- expandable text ----

    /// Text clamped to a few lines with "Show more". Returns true when toggled.
    pub fn expandable_text(&mut self, id_str: &str, text: &str, o: ExpandableTextOpts) -> bool {
        let lines = if o.lines > 0 { o.lines } else { 3 };
        let size = self.fsz(if o.size > 0.0 {
            o.size
        } else {
            self.theme.text_body
        });
        let lh = size * 1.45;
        let id = self.make_id(id_str);
        let clip_id = id ^ 0xC11F;
        let st = self.st::<EtState>(id);
        let pr = self.prev_rect(clip_id);
        let mut total = lines;
        if pr.w > 0.0 {
            total = self.text_wrap(FONT_BODY, size, text.as_bytes(), pr.w).len() as i32;
        }
        let expandable = total > lines;
        let clamp_h = lines as f32 * lh;
        let full_h = total as f32 * lh;
        let target = if st.open || !expandable {
            full_h
        } else {
            clamp_h
        };
        if !st.init {
            st.h.x = target;
            st.init = true;
        }
        self.spring(&mut st.h, target, SPRING_SMOOTH);
        let mut toggled = false;
        let col = self.node_new(id);
        self.node(col).gap = 6.0;
        self.node(col).w = FILL;
        self.open(col);
        let openness = if full_h > clamp_h {
            clampf((st.h.x - clamp_h) / (full_h - clamp_h), 0.0, 1.0)
        } else {
            1.0
        };
        let fade = if expandable { 1.0 - openness } else { 0.0 };
        let fc = if o.fade_to.is_set() {
            self.color_of(o.fade_to)
        } else {
            self.c(Token::Background)
        };
        let clip = self.node_new(clip_id);
        {
            let cn = self.node(clip);
            cn.w = FILL;
            cn.flags |= NF_CLIP | NF_PAINT_AFTER;
            if expandable || pr.w <= 0.0 {
                cn.h = px(fmax(lh, st.h.x)
                    + if expandable {
                        2.0 * (1.0 - if st.open { 1.0 } else { 0.0 })
                    } else {
                        0.0
                    });
            }
            cn.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                if fade <= 0.01 {
                    return;
                }
                let r = ui.nodes[k].rect;
                // the last line dims but stays legible, descenders included
                let h = fmin(r.h, lh * 1.3);
                let mut clear = fc;
                clear.a = 0;
                ui.draw_rect_gradient(
                    rect(r.x, r.y + r.h - h, r.w, h),
                    corners(0.0),
                    clear,
                    alpha(fc, fade * 0.82),
                );
            }));
        }
        self.open(clip);
        let tc = if o.color.is_set() {
            self.color_of(o.color)
        } else {
            self.c(Token::Foreground)
        };
        let t = self.text_node(text.as_bytes(), FONT_BODY, size, tc, true);
        self.node(t).line_height = 1.45;
        self.node(t).w = FILL;
        self.close();
        if expandable {
            self.push_id(id_str);
            if self.link(if st.open { "Show less" } else { "Show more" }) {
                st.open = !st.open;
                toggled = true;
            }
            self.pop_id();
        }
        self.close();
        self.last_id = id;
        toggled
    }

    // ---- expandable card ----

    pub fn expandable_card_begin(
        &mut self,
        title: &str,
        open: &mut bool,
        o: ExpandableCardOpts,
    ) -> bool {
        let id = self.make_id(title) ^ 0xEC4D;
        let st = self.st::<EcState>(id);
        let r = self.interact(id, IF_FOCUSABLE);
        if r.clicked {
            *open = !*open;
        }
        if !st.init {
            st.t.x = if *open { 1.0 } else { 0.0 };
            st.init = true;
        }
        self.spring(&mut st.t, if *open { 1.0 } else { 0.0 }, SPRING_EXPAND);
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        let t = clampf(st.t.x, 0.0, 1.0);
        let wrap = self.node_new(0);
        {
            let surf = self.c(Token::Surface);
            let bc = mix(
                self.c(Token::Border),
                self.c(Token::BorderStrong),
                clampf(st.hover + t * 0.6, 0.0, 1.0),
            );
            let rc = self.theme.radius_control + 2.0;
            let wn = self.node(wrap);
            wn.w = FILL;
            wn.self_align = Align::Stretch as u8;
            wn.bg = surf;
            wn.border = 1.0;
            wn.border_color = bc;
            wn.radius = corners(rc);
            wn.flags |= NF_CLIP;
            wn.elevation = Elevation::Resting;
            wn.elevation_alpha = t;
        }
        self.open(wrap);
        let head = self.node_new(id);
        {
            let hb = alpha(self.c(Token::Hover), st.hover * 0.6);
            let pt = self.tune(self.theme.pads.expandable_card, o.padding, o.density);
            let hn = self.node(head);
            hn.dir = Dir::Row as u8;
            hn.align = Align::Center as u8;
            hn.gap = 12.0;
            hn.pad[0] = 14.0;
            hn.pad[2] = 14.0;
            hn.pad[1] = 16.0;
            hn.pad[3] = 16.0;
            pt.apply(&mut hn.pad);
            hn.w = FILL;
            hn.bg = hb;
        }
        self.mark_interactive(head, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(head);
        if let Some(ic) = o.icon {
            let ib = self.node_new(0);
            {
                let n = self.node(ib);
                n.w = px(20.0);
                n.h = px(36.0); // a bare icon: no tile behind it
                n.dir = Dir::Stack as u8;
                n.align = Align::Center as u8;
                n.justify = Justify::Center as u8;
            }
            self.open(ib);
            let c = self.c(Token::TextSecondary);
            self.icon_node(ic, 18.0, c);
            self.close();
        }
        let col = self.node_new(0);
        self.node(col).w = FILL;
        self.node(col).gap = 2.0;
        self.open(col);
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        let tt = self.text_node(
            &title.as_bytes()[..display_len(title)],
            FONT_MEDIUM,
            fs,
            fg,
            true,
        );
        self.node(tt).line_height = 1.35;
        if let Some(d) = o.description {
            let fs = self.fsz(self.theme.text_sm);
            let c = self.c(Token::TextSecondary);
            let dt = self.text_node(d.as_bytes(), FONT_BODY, fs, c, true);
            self.node(dt).line_height = 1.4;
        }
        self.close();
        if let Some(b) = o.badge {
            self.badge(
                b,
                BadgeOpts {
                    tone: o.badge_tone,
                    size: ControlSize::Sm,
                    ..Default::default()
                },
            );
        }
        let cc = mix(
            self.c(Token::TextMuted),
            self.c(Token::Foreground),
            st.hover,
        );
        self.chevron_node(t * PI, 16.0, cc);
        self.close();
        self.focus_ring(head, if r.focus_visible { 1.0 } else { 0.0 });
        if t <= 0.001 && !*open {
            self.close();
            return false;
        }
        let line = self.leaf(0, FILL, px(1.0));
        self.node(line).bg = alpha(self.c(Token::Border), t);
        let cid = id ^ 0xC0;
        let cr = self.prev_rect(cid);
        if cr.h > 0.0 {
            st.content_h = cr.h;
        }
        let clip = self.node_new(0);
        {
            let cn = self.node(clip);
            cn.flags |= NF_CLIP;
            cn.w = FILL;
            if t < 0.999 && st.content_h > 0.0 {
                cn.h = px(st.content_h * t);
            }
            cn.opacity = fmax(0.001, t);
        }
        self.open(clip);
        let content = self.node_new(cid);
        {
            let pt = self.tune(self.theme.pads.expandable_card_body, Pad::NONE, None);
            let ct = self.node(content);
            ct.gap = 10.0;
            ct.w = FILL;
            ct.pad[0] = 14.0;
            ct.pad[1] = 16.0;
            ct.pad[3] = 16.0;
            ct.pad[2] = 16.0;
            pt.apply(&mut ct.pad);
            ct.ty = (1.0 - t) * -6.0;
        }
        self.open(content);
        let closing = !*open;
        if self.acc_depth < 32 {
            self.acc_dis[self.acc_depth as usize] = closing;
        }
        self.acc_depth += 1;
        if closing {
            self.push_disabled(true);
        }
        true
    }

    pub fn expandable_card_end(&mut self) {
        if self.acc_depth > 0 {
            self.acc_depth -= 1;
            if self.acc_depth < 32 && self.acc_dis[self.acc_depth as usize] {
                self.pop_disabled();
            }
        }
        self.close(); // content
        self.close(); // clip
        self.close(); // card
    }

    pub fn expandable_card(
        &mut self,
        title: &str,
        open: &mut bool,
        o: ExpandableCardOpts,
        f: impl FnOnce(&mut Ctx),
    ) {
        if self.expandable_card_begin(title, open, o) {
            f(self);
            self.expandable_card_end();
        }
    }

    // ---- table of contents ----

    /// Marks where a `toc` entry scrolls to.
    pub fn toc_anchor(&mut self, anchor: &str) {
        let n = self.leaf(anchor_id(anchor), FILL, px(0.0));
        self.node(n).self_align = Align::Stretch as u8;
    }

    /// A table of contents for the scroll area `scroll_id`. Returns the active item.
    pub fn toc(&mut self, scroll_id: &str, items: &[TocItem]) -> i32 {
        let count = items.len().min(64);
        let items = &items[..count];
        let scid = self.make_id(scroll_id);
        let tid = scid ^ 0x70CC;
        let st = self.st::<TocState>(tid);
        let ss = self.st::<ScrollState>(scid);
        let view = self.prev_rect(scid);
        let range = ss.content_h - ss.view_h;
        let progress = if range > 1.0 {
            clampf(ss.y / range, 0.0, 1.0)
        } else {
            0.0
        };
        let mut active = 0i32;
        for (k, it) in items.iter().enumerate() {
            let aid = anchor_id(it.anchor);
            if !self.has_prev_rect(aid) {
                continue;
            }
            let ar = self.prev_rect(aid);
            if ar.y - view.y <= view.h * 0.3 + 1.0 {
                active = k as i32;
            }
        }
        if range > 1.0 && progress >= 0.995 {
            active = count as i32 - 1;
        }
        self.tween(&mut st.progress, progress, 0.08);
        let mut clicked = -1i32;
        let row = self.node_new(tid);
        {
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.gap = 14.0;
            n.align = Align::Stretch as u8;
        }
        self.open(row);
        let rail = self.leaf(0, px(1.0), FILL);
        let list = self.node_new(0);
        self.node(list).gap = 2.0;
        self.node(list).w = FILL;
        self.open(list);
        let rail_r = self.prev_rect(tid);
        let (mut mark_y, mut mark_h) = (0.0f32, 0.0f32);
        let mut have_mark = false;
        for (k, it) in items.iter().enumerate() {
            let iid = hash(&(k as i32).to_le_bytes(), tid);
            let r = self.interact(iid, IF_FOCUSABLE);
            self.tween(&mut st.hover[k], if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
            if r.clicked {
                clicked = k as i32;
            }
            let on = k as i32 == active;
            let itn = self.node_new(iid);
            {
                let pt = self.tune(self.theme.pads.toc_item, Pad::NONE, None);
                let n = self.node(itn);
                n.dir = Dir::Row as u8;
                n.align = Align::Center as u8;
                n.pad[0] = 5.0;
                n.pad[2] = 5.0;
                n.pad[3] = 12.0 * it.level.clamp(0, 4) as f32;
                pt.apply(&mut n.pad);
                n.w = FILL;
            }
            self.mark_interactive(itn, IF_FOCUSABLE);
            if r.hovered {
                self.set_cursor(Cursor::Hand);
            }
            self.open(itn);
            let fg = if on {
                self.c(Token::Foreground)
            } else {
                mix(
                    self.c(Token::TextSecondary),
                    self.c(Token::Foreground),
                    st.hover[k] * 0.7,
                )
            };
            let fs = self.fsz(self.theme.text_sm);
            let t = self.text_node(
                it.title.as_bytes(),
                if on { FONT_MEDIUM } else { FONT_BODY },
                fs,
                fg,
                true,
            );
            self.node(t).line_height = 1.4;
            self.node(t).w = FILL;
            self.close();
            self.focus_ring(itn, if r.focus_visible { 1.0 } else { 0.0 });
            if on && self.has_prev_rect(iid) && rail_r.h > 0.0 {
                let ir = self.prev_rect(iid);
                mark_y = ir.y - rail_r.y;
                mark_h = ir.h;
                have_mark = true;
            }
        }
        self.close();
        self.close();
        if have_mark {
            if !st.init {
                st.y.x = mark_y;
                st.h.x = mark_h;
                st.init = true;
            }
            self.spring(&mut st.y, mark_y, SPRING_MORPH);
            self.spring(&mut st.h, mark_h, SPRING_MORPH);
        }
        let (py, ph, pprog) = (st.y.x, if st.init { st.h.x } else { 0.0 }, st.progress);
        let (track, fill, mark) = (
            self.c(Token::Border),
            self.c(Token::BorderStrong),
            self.accent_or_fg(),
        );
        self.node(rail).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let r = ui.nodes[k].rect;
            ui.draw_rect(rect(r.x, r.y, 1.0, r.h), corners(0.0), track);
            ui.draw_rect(
                rect(r.x, r.y, 1.0, r.h * clampf(pprog, 0.0, 1.0)),
                corners(0.0),
                fill,
            );
            if ph > 0.0 {
                ui.draw_rect(rect(r.x - 0.5, r.y + py, 2.0, ph), corners(1.0), mark);
            }
        }));
        if clicked >= 0 {
            let aid = anchor_id(items[clicked as usize].anchor);
            if self.has_prev_rect(aid) && view.h > 0.0 {
                let ar = self.prev_rect(aid);
                let y = ar.y - view.y + ss.y - 12.0;
                self.scroll_to(scroll_id, fmax(0.0, y));
            }
            active = clicked;
        }
        self.last_id = tid;
        active
    }

    // ---- banner ----

    /// A full-width announcement bar. Returns true when its action is clicked.
    pub fn banner(&mut self, text: &str, open: Option<&mut bool>, o: BannerOpts) -> bool {
        let shown = open.as_deref().copied().unwrap_or(true);
        let id = self.make_id(text) ^ 0xBA22;
        let st = self.st::<BannerState>(id);
        if !st.init {
            st.t.x = if shown { 1.0 } else { 0.0 };
            st.init = true;
        }
        self.spring(&mut st.t, if shown { 1.0 } else { 0.0 }, SPRING_EXPAND);
        let t = clampf(st.t.x, 0.0, 1.0);
        if t <= 0.002 && !shown {
            return false;
        }
        let inner_id = id ^ 0x1;
        let ir = self.prev_rect(inner_id);
        if ir.h > 0.0 {
            st.h = ir.h;
        }
        let tone = if o.tone != Tone::Neutral {
            o.tone
        } else {
            Tone::Accent
        };
        let tc = self.tone_color(tone);
        let clip = self.node_new(id);
        {
            let cn = self.node(clip);
            cn.w = FILL;
            cn.self_align = Align::Stretch as u8;
            cn.flags |= NF_CLIP;
            if t < 0.999 && st.h > 0.0 {
                cn.h = px(st.h * t);
            }
        }
        self.open(clip);
        // a gray tint reads heavy: keep it light
        let neutral = tone == Tone::Accent && self.accent == Accent::Neutral;
        let dark = self.mode == ThemeMode::Dark;
        let bg = mix(
            self.c(Token::Surface),
            tc,
            if dark {
                if neutral {
                    0.1
                } else {
                    0.16
                }
            } else if neutral {
                0.045
            } else {
                0.09
            },
        );
        let lc = mix(self.c(Token::Border), tc, 0.25);
        let row = self.node_new(inner_id);
        {
            let pt = self.tune(self.theme.pads.banner, o.padding, o.density);
            let rn = self.node(row);
            rn.dir = Dir::Row as u8;
            rn.align = Align::Center as u8;
            rn.gap = 10.0;
            rn.w = FILL;
            rn.pad[0] = 9.0;
            rn.pad[2] = 9.0;
            rn.pad[1] = 10.0;
            rn.pad[3] = 16.0;
            pt.apply(&mut rn.pad);
            rn.bg = bg;
            rn.opacity = fmax(0.001, t);
            rn.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let r = ui.nodes[k].rect;
                ui.draw_rect(rect(r.x, r.y + r.h - 1.0, r.w, 1.0), corners(0.0), lc);
            }));
        }
        self.open(row);
        self.spacer();
        let fg = mix(
            self.c(Token::Foreground),
            tc,
            if dark { 0.25 } else { 0.35 },
        );
        if let Some(ic) = o.icon {
            self.icon_node(ic, 16.0, tc);
        }
        // on a narrow screen the message wraps and the action keeps its label
        let fs = self.fsz(self.theme.text_sm);
        let tt = self.text_node(
            &text.as_bytes()[..display_len(text)],
            FONT_MEDIUM,
            fs,
            fg,
            true,
        );
        self.node(tt).line_height = 1.35;
        let mut action = false;
        if let Some(a) = o.action {
            let keep = self.node_new(0);
            self.node(keep).flags |= NF_KEEP_W;
            self.open(keep);
            self.push_id(text);
            let bo = ButtonOpts {
                size: ControlSize::Sm,
                density: o.density,
                control_height: o.control_height,
                variant: ButtonVariant::Link,
                icon_right: Some(icons::ARROW_RIGHT),
                color: tc,
                ..Default::default()
            };
            action = self.button(a, bo);
            self.pop_id();
            self.close();
        }
        self.spacer();
        if o.dismissible {
            if let Some(op) = open {
                self.push_id(text);
                if self.icon_button(
                    icons::X,
                    ButtonOpts {
                        size: ControlSize::Sm,
                        tooltip: Some("Dismiss"),
                        ..Default::default()
                    },
                ) {
                    *op = false;
                }
                let ln = self.last_node;
                self.node(ln).w = px(24.0);
                self.node(ln).h = px(24.0);
                self.pop_id();
            }
        }
        self.close();
        self.close();
        self.last_id = id;
        action
    }

    // ---- countdown ----

    /// Two-digit tile whose digits roll when the value changes.
    fn roll_tile(&mut self, sid: Id, value: i32, w: f32, h: f32, fs: f32, compact: bool) {
        let st = self.st::<RollState>(sid);
        if !st.init {
            st.shown = value;
            st.prev = value;
            st.t = 1.0;
            st.init = true;
        }
        if value != st.shown {
            st.prev = st.shown;
            st.shown = value;
            st.t = 0.0;
        }
        self.tween(&mut st.t, 1.0, 0.3);
        let (surf, border) = (self.c(Token::Surface), self.c(Token::Border));
        let bx = self.node_new(0);
        {
            let bn = self.node(bx);
            bn.w = px(w);
            bn.h = px(h);
            bn.radius = corners(if compact { 8.0 } else { 12.0 });
            bn.bg = surf;
            bn.border = 1.0;
            bn.border_color = border;
            bn.dir = Dir::Stack as u8;
            bn.align = Align::Center as u8;
            bn.justify = Justify::Center as u8;
            bn.flags |= NF_CLIP;
        }
        self.open(bx);
        let travel = h * 0.6;
        let fg = self.c(Token::Foreground);
        if st.t < 1.0 {
            let s = format!("{:02}", st.prev);
            let a = self.text_node(s.as_bytes(), FONT_DISPLAY, fs, fg, false);
            let n = self.node(a);
            n.flags |= NF_TABULAR;
            n.line_height = 1.0;
            n.ty = -travel * st.t; // counting down: old digits leave upward
            n.opacity = fmax(0.001, 1.0 - st.t);
        }
        let s = format!("{:02}", st.shown);
        let b = self.text_node(s.as_bytes(), FONT_DISPLAY, fs, fg, false);
        let n = self.node(b);
        n.flags |= NF_TABULAR;
        n.line_height = 1.0;
        n.ty = travel * (1.0 - st.t);
        n.opacity = fmax(0.001, st.t);
        self.close();
    }

    pub fn countdown(&mut self, id_str: &str, mut seconds_left: f64, o: CountdownOpts) {
        if seconds_left < 0.0 {
            seconds_left = 0.0;
        }
        let total = seconds_left as i64;
        let mut v = [
            (total / 86400) as i32,
            (total / 3600 % 24) as i32,
            (total / 60 % 60) as i32,
            (total % 60) as i32,
        ];
        if o.hide_days {
            v[1] += v[0] * 24;
        }
        const NAMES: [&str; 4] = ["Days", "Hours", "Minutes", "Seconds"];
        let id = self.make_id(id_str);
        let (w, h) = if o.compact {
            (44.0, 44.0)
        } else {
            (68.0, 72.0)
        };
        let fs = self.fsz(if o.compact { 20.0 } else { 32.0 });
        let row = self.node_new(id);
        {
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.gap = if o.compact { 6.0 } else { 12.0 };
            n.align = Align::Start as u8;
            n.self_align = ALIGN_NOSTRETCH;
        }
        self.open(row);
        let mut first = true;
        for k in (if o.hide_days { 1 } else { 0 })..4i32 {
            if !first && o.compact {
                let m = self.c(Token::TextMuted);
                let c = self.text_node(b":", FONT_DISPLAY, fs, m, false);
                self.node(c).line_height = h / fs;
            }
            first = false;
            let col = self.node_new(0);
            self.node(col).gap = 8.0;
            self.node(col).align = Align::Center as u8;
            self.open(col);
            self.roll_tile(
                hash(&k.to_le_bytes(), id),
                v[k as usize],
                w,
                h,
                fs,
                o.compact,
            );
            if !o.compact {
                let fs2 = self.fsz(self.theme.text_xs);
                let m = self.c(Token::TextMuted);
                let lt = self.text_node(NAMES[k as usize].as_bytes(), FONT_MEDIUM, fs2, m, false);
                self.node(lt).line_height = 1.2;
            }
            self.close();
        }
        self.close();
        let frac = seconds_left - seconds_left.floor();
        if seconds_left > 0.0 {
            self.wakeup_after((if frac > 0.001 { frac } else { 1.0 }) as f32 + 0.005);
        }
        self.last_id = id;
    }

    // ---- onboarding checklist ----

    /// Steps with one expanded at a time. Returns the index whose action was clicked, or -1.
    pub fn checklist(&mut self, id_str: &str, steps: &mut [CheckStep], o: ChecklistOpts) -> i32 {
        let id = self.make_id(id_str);
        let count = steps.len() as i32;
        let (mut done, mut current) = (0, -1i32);
        for (k, s) in steps.iter().enumerate() {
            if s.done {
                done += 1;
            } else if current < 0 {
                current = k as i32;
            }
        }
        let mut result = -1;
        let card = self.node_new(id);
        {
            let (surf, border, rp) = (
                self.c(Token::Surface),
                self.c(Token::Border),
                self.theme.radius_panel,
            );
            let pt = self.tune(self.theme.pads.checklist, o.padding, o.density);
            let cn = self.node(card);
            cn.w = FILL;
            cn.gap = 0.0;
            cn.bg = surf;
            cn.border = 1.0;
            cn.border_color = border;
            cn.radius = corners(rp);
            cn.pad = [8.0; 4];
            pt.apply(&mut cn.pad);
        }
        self.open(card);
        // header
        let head = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.checklist_header, Pad::NONE, None);
            let n = self.node(head);
            n.dir = Dir::Row as u8;
            n.align = Align::Center as u8;
            n.gap = 14.0;
            n.pad = [10.0, 12.0, 12.0, 12.0];
            pt.apply(&mut n.pad);
        }
        self.open(head);
        let hc = self.node_new(0);
        self.node(hc).w = FILL;
        self.node(hc).gap = 3.0;
        self.open(hc);
        let fs = self.fsz(self.theme.text_body + 1.0);
        let fg = self.c(Token::Foreground);
        let ht = self.text_node(
            o.title.unwrap_or("Get started").as_bytes(),
            FONT_MEDIUM,
            fs,
            fg,
            true,
        );
        self.node(ht).line_height = 1.35;
        let desc = match o.description {
            Some(d) => d.to_string(),
            None => format!("{done} of {count} complete"),
        };
        let fs = self.fsz(self.theme.text_sm);
        let c = self.c(Token::TextSecondary);
        let hd = self.text_node(desc.as_bytes(), FONT_BODY, fs, c, true);
        self.node(hd).line_height = 1.4;
        self.close();
        self.progress_ring(
            Some(&format!("##{id_str}-ring")),
            if count != 0 {
                done as f32 / count as f32
            } else {
                0.0
            },
            46.0,
        );
        self.close();
        let on = self.c(Token::Success);
        for k in 0..count {
            let s = &mut steps[k as usize];
            let sid = hash(&k.to_le_bytes(), id);
            let st = self.st::<StepState>(sid);
            let expanded = k == current;
            if !st.init {
                st.open.x = if expanded { 1.0 } else { 0.0 };
                st.done = if s.done { 1.0 } else { 0.0 };
                st.init = true;
            }
            self.spring(
                &mut st.open,
                if expanded { 1.0 } else { 0.0 },
                SPRING_EXPAND,
            );
            self.tween(&mut st.done, if s.done { 1.0 } else { 0.0 }, T_STATE);
            let circle_id = sid ^ 0xC1;
            let cr = self.interact(circle_id, IF_FOCUSABLE);
            self.tween(&mut st.hover, if cr.hovered { 1.0 } else { 0.0 }, T_HOVER);
            if cr.clicked {
                s.done = !s.done;
            }
            let ot = clampf(st.open.x, 0.0, 1.0);
            let row = self.node_new(sid);
            {
                let (rc, bg) = (
                    self.theme.radius_control - 2.0,
                    alpha(self.c(Token::SurfaceMuted), ot),
                );
                let pt = self.tune(self.theme.pads.checklist_row, Pad::NONE, None);
                let rn = self.node(row);
                rn.dir = Dir::Row as u8;
                rn.gap = 12.0;
                rn.align = Align::Start as u8;
                rn.pad[0] = 10.0;
                rn.pad[2] = 10.0;
                rn.pad[1] = 12.0;
                rn.pad[3] = 12.0;
                pt.apply(&mut rn.pad);
                rn.radius = corners(rc);
                rn.bg = bg;
            }
            self.open(row);
            let circ = self.leaf(circle_id, px(22.0), px(22.0));
            let (pdone, phover, ring) = (st.done, st.hover, self.c(Token::BorderStrong));
            let glyph = if self.mode == ThemeMode::Dark {
                rgba(8, 26, 16, 255)
            } else {
                rgba(255, 255, 255, 255)
            };
            self.node(circ).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let r = ui.nodes[k].rect;
                let rad = r.w * 0.5;
                let c = vec2(r.x + rad, r.y + rad);
                if pdone < 0.999 {
                    ui.draw_arc(
                        c,
                        rad - 1.0,
                        0.0,
                        2.0 * PI,
                        1.5,
                        mix(ring, on, phover * 0.5),
                    );
                }
                if pdone > 0.001 {
                    ui.draw_circle(c, rad * (0.55 + 0.45 * pdone), alpha(on, pdone));
                    ui.draw_check(rect_inset(r, r.w * 0.27), pdone, 1.7, glyph);
                }
            }));
            self.mark_interactive(circ, IF_FOCUSABLE);
            if cr.hovered {
                self.set_cursor(Cursor::Hand);
            }
            self.focus_ring(circ, if cr.focus_visible { 1.0 } else { 0.0 });
            let col = self.node_new(0);
            self.node(col).w = FILL;
            self.node(col).gap = 4.0;
            self.open(col);
            let fs = self.fsz(self.theme.text_body);
            let tc = mix(self.c(Token::Foreground), self.c(Token::TextMuted), st.done);
            let tt = self.text_node(s.title.as_bytes(), FONT_MEDIUM, fs, tc, true);
            self.node(tt).line_height = 1.45;
            if ot > 0.001 && (s.description.is_some() || s.action.is_some()) {
                let bid = sid ^ 0xB0;
                let br = self.prev_rect(bid);
                let clip = self.node_new(0);
                {
                    let n = self.node(clip);
                    n.flags |= NF_CLIP;
                    n.w = FILL;
                    if ot < 0.999 && br.h > 0.0 {
                        n.h = px(br.h * ot);
                    }
                    n.opacity = fmax(0.001, ot);
                }
                self.open(clip);
                let body = self.node_new(bid);
                {
                    let pt = self.tune(self.theme.pads.checklist_step_title, Pad::NONE, None);
                    let n = self.node(body);
                    n.gap = 10.0;
                    n.w = FILL;
                    n.pad[2] = 2.0;
                    pt.apply(&mut n.pad);
                }
                self.open(body);
                if let Some(d) = s.description {
                    let fs = self.fsz(self.theme.text_sm);
                    let c = self.c(Token::TextSecondary);
                    let dt = self.text_node(d.as_bytes(), FONT_BODY, fs, c, true);
                    self.node(dt).line_height = 1.45;
                }
                if let Some(a) = s.action {
                    let bo = ButtonOpts {
                        size: ControlSize::Sm,
                        variant: ButtonVariant::Primary,
                        icon_right: Some(icons::ARROW_RIGHT),
                        ..Default::default()
                    };
                    if !expanded {
                        self.push_disabled(true);
                    }
                    self.push_id_int(k);
                    if self.button(a, bo) && expanded {
                        result = k;
                    }
                    self.pop_id();
                    if !expanded {
                        self.pop_disabled();
                    }
                }
                self.close();
                self.close();
            }
            self.close();
            self.close();
        }
        self.close();
        self.last_id = id;
        result
    }
}
