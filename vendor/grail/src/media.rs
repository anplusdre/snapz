//! Media and motion data: carousel, image compare, card stack, odometer and
//! ticker.
// TODO(image): textures for `image_compare` come from `Ctx::image_create`; decoding
// image files (see image.rs) is not needed here.
use crate::ctx::*;
use crate::layout::*;
use crate::theme::{alpha, mix};
use crate::*;
use std::rc::Rc;

// ===========================================================================
// Carousel
// ===========================================================================

struct Dots([Spring; 64]);
impl Default for Dots {
    fn default() -> Self {
        Dots([Spring::default(); 64])
    }
}

#[derive(Default)]
struct CarState {
    pos: Spring,
    dragging: bool,
    init: bool,
    press_x: f32,
    start: f32,
    vel: f32,
    last_x: f32,
    last_t: f64,
    last_change: f64,
    hover: f32,
    dot: Dots,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CarouselOpts {
    pub height: f32,
    /// seconds between slides, 0 = off
    pub auto_advance: f32,
    pub gap: f32,
    pub no_arrows: bool,
    pub no_dots: bool,
    pub looped: bool,
}

struct CarBuild {
    id: Id,
    vid: Id,
    count: i32,
    o: CarouselOpts,
    st: &'static mut CarState,
    slide_w: f32,
}

#[derive(Default)]
struct CarStack(Vec<CarBuild>);

const CAR_SLOT: u32 = 0xCA2053A7;

impl Ctx {
    /// Slides that you swipe, drag, scroll or page with the arrows and dots.
    /// Build every slide between begin and end with `carousel_slide`.
    pub fn carousel_begin(
        &mut self,
        id_str: &str,
        count: i32,
        index: &mut i32,
        o: CarouselOpts,
    ) -> bool {
        let id = self.make_id(id_str);
        let vid = id ^ 0x71E3;
        let count = if count < 0 { 0 } else { count };
        let st = self.st::<CarState>(id);
        if *index < 0 {
            *index = 0;
        }
        if *index >= count {
            *index = if count > 0 { count - 1 } else { 0 };
        }
        if !st.init {
            st.pos.x = *index as f32;
            st.last_change = self.time;
            st.init = true;
        }
        let vr = self.prev_rect(vid);
        let gap = if o.gap > 0.0 { o.gap } else { 12.0 };
        let sw = if vr.w > 0.0 { vr.w } else { 600.0 };
        let stride = sw + gap;
        let r = self.interact(vid, IF_FOCUSABLE | IF_DRAG);
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        let mut target = *index;
        if r.hovered && self.mpressed[0] {
            st.dragging = true;
            st.press_x = self.mx;
            st.start = st.pos.x;
            st.vel = 0.0;
            st.last_x = self.mx;
            st.last_t = self.time;
        }
        if st.dragging {
            if self.mdown[0] {
                let mut p = st.start - (self.mx - st.press_x) / stride;
                if p < 0.0 {
                    p *= 0.3;
                }
                if p > (count - 1) as f32 {
                    p = (count - 1) as f32 + (p - (count - 1) as f32) * 0.3;
                }
                let dt = self.time - st.last_t;
                if dt > 0.001 {
                    st.vel = lerp(st.vel, -(self.mx - st.last_x) / stride / (dt as f32), 0.4);
                    st.last_t = self.time;
                    st.last_x = self.mx;
                }
                st.pos.x = p;
                st.pos.v = 0.0;
                self.active = vid;
                self.animating = true;
            } else {
                st.dragging = false;
                let land = st.pos.x + clampf(st.vel, -8.0, 8.0) * 0.12;
                target = land.round() as i32;
                // a quick flick always moves at least one slide
                if target == *index && st.vel.abs() > 1.2 {
                    target += if st.vel > 0.0 { 1 } else { -1 };
                }
            }
        }
        if r.hovered && self.scroll_dx != 0.0 && !st.dragging {
            target += if self.scroll_dx > 0.0 { 1 } else { -1 };
            self.scroll_dx = 0.0;
        }
        if self.focus == vid {
            if self.key_pressed(Key::Right) {
                target += 1;
            }
            if self.key_pressed(Key::Left) {
                target -= 1;
            }
        }
        if o.auto_advance > 0.0 && !r.hovered && !st.dragging && count > 1 {
            let since = self.time - st.last_change;
            if since >= o.auto_advance as f64 {
                target = if *index + 1 >= count { 0 } else { *index + 1 };
            } else {
                self.wakeup_after((o.auto_advance as f64 - since) as f32 + 0.01);
            }
        }
        if o.looped && count > 0 {
            if target >= count {
                target = 0;
            }
            if target < 0 {
                target = count - 1;
            }
        }
        target = target.clamp(0, if count > 0 { count - 1 } else { 0 });
        if target != *index {
            *index = target;
            st.last_change = self.time;
        }
        if !st.dragging {
            self.spring(&mut st.pos, *index as f32, (0.5, 0.02));
        }
        let h = if o.height > 0.0 { o.height } else { 220.0 };
        let col = self.node_new(id);
        {
            let c = self.node(col);
            c.gap = 12.0;
            c.w = FILL;
            c.align = Align::Center as u8;
        }
        self.open(col);
        let view = self.node_new(vid);
        let rad = self.theme.radius_panel;
        {
            let vn = self.node(view);
            vn.w = FILL;
            vn.h = px(h);
            vn.self_align = Align::Stretch as u8;
            vn.flags |= NF_CLIP;
            vn.radius = corners(rad);
        }
        self.mark_interactive(view, IF_FOCUSABLE | IF_DRAG);
        if r.hovered {
            self.set_cursor(if st.dragging {
                Cursor::Move
            } else {
                Cursor::Arrow
            });
        }
        self.open(view);
        let row = self.node_new(0);
        {
            let rn = self.node(row);
            rn.dir = Dir::Row as u8;
            rn.gap = gap;
            rn.h = FILL;
            rn.w = px(count as f32 * stride);
            rn.tx = -st.pos.x * stride;
        }
        self.open(row);
        self.focus_ring(view, if r.focus_visible { 1.0 } else { 0.0 });
        let stack = self.st::<CarStack>(CAR_SLOT);
        stack.0.push(CarBuild {
            id,
            vid,
            count,
            o,
            st,
            slide_w: sw,
        });
        true
    }

    pub fn carousel_slide_begin(&mut self) {
        let sw = self.st::<CarStack>(CAR_SLOT).0.last().map(|b| b.slide_w);
        let n = self.node_new(0);
        let rad = self.theme.radius_panel;
        {
            let sn = self.node(n);
            sn.w = px(sw.unwrap_or(600.0));
            sn.h = FILL;
            sn.radius = corners(rad);
            sn.flags |= NF_CLIP;
        }
        self.open(n);
    }

    pub fn carousel_slide_end(&mut self) {
        self.close();
    }

    pub fn carousel_slide(&mut self, f: impl FnOnce(&mut Ctx)) {
        self.carousel_slide_begin();
        f(self);
        self.carousel_slide_end();
    }

    pub fn carousel_end(&mut self, index: &mut i32) {
        let Some(b) = self.st::<CarStack>(CAR_SLOT).0.pop() else {
            return;
        };
        let st = b.st;
        self.close(); // row
        let h = if b.o.height > 0.0 { b.o.height } else { 220.0 };
        // arrows over the slides, shown on hover
        if !b.o.no_arrows && b.count > 1 {
            for k in 0..2 {
                let next = k == 1;
                let enabled = b.o.looped
                    || (if next {
                        *index < b.count - 1
                    } else {
                        *index > 0
                    });
                let x = if next { b.slide_w - 12.0 - 36.0 } else { 12.0 };
                let a = self.absolute(0, x, h * 0.5 - 18.0, 36.0, 36.0);
                self.open(a);
                let bo = ButtonOpts {
                    variant: ButtonVariant::Secondary,
                    tooltip: Some(if next { "Next" } else { "Previous" }),
                    disabled: !enabled,
                    ..Default::default()
                };
                self.push_id_int((b.id as i32).wrapping_add(k));
                let clicked = self.icon_button(
                    if next {
                        icons::CHEVRON_RIGHT
                    } else {
                        icons::CHEVRON_LEFT
                    },
                    bo,
                );
                if clicked {
                    let mut t = *index + if next { 1 } else { -1 };
                    if b.o.looped {
                        t = (t + b.count) % b.count;
                    }
                    *index = t.clamp(0, b.count - 1);
                    st.last_change = self.time;
                }
                self.pop_id();
                let (raised, border) = (self.c(Token::SurfaceRaised), self.c(Token::Border));
                let ln = self.last_node;
                let bn = self.node(ln);
                bn.bg = alpha(raised, 0.92);
                bn.border = 1.0;
                bn.border_color = border;
                bn.elevation = Elevation::Raised;
                bn.elevation_alpha = 1.0;
                bn.opacity = fmax(0.001, st.hover) * if enabled { 1.0 } else { 0.4 };
                self.close();
            }
        }
        self.close(); // viewport
        if !b.o.no_dots && b.count > 1 {
            let dots = self.node_new(0);
            {
                let d = self.node(dots);
                d.dir = Dir::Row as u8;
                d.gap = 6.0;
                d.align = Align::Center as u8;
            }
            self.open(dots);
            let mut k = 0;
            while k < b.count && k < 64 {
                let did = hash(&k.to_le_bytes(), b.id ^ 0xD07);
                let dr = self.interact(did, 0);
                if dr.clicked {
                    *index = k;
                    st.last_change = self.time;
                }
                self.spring(
                    &mut st.dot.0[k as usize],
                    if k == *index { 1.0 } else { 0.0 },
                    SPRING_SNAPPY,
                );
                let t = clampf(st.dot.0[k as usize].x, 0.0, 1.3);
                let dn = self.leaf(did, px(6.0 + 14.0 * t), px(6.0));
                let c = mix(
                    mix(
                        self.c(Token::BorderStrong),
                        self.c(Token::TextMuted),
                        if dr.hovered { 1.0 } else { 0.0 },
                    ),
                    self.c(Token::Foreground),
                    clampf(t, 0.0, 1.0),
                );
                {
                    let n = self.node(dn);
                    n.radius = corners(3.0);
                    n.bg = c;
                }
                self.mark_interactive(dn, 0);
                if dr.hovered {
                    self.set_cursor(Cursor::Hand);
                }
                k += 1;
            }
            self.close();
        }
        self.close(); // column
        self.last_id = b.id;
        let _ = b.vid;
    }

    /// Scope form: `ui.carousel("tour", 3, &mut idx, opts, |ui| { ui.carousel_slide(..) })`.
    pub fn carousel(
        &mut self,
        id_str: &str,
        count: i32,
        index: &mut i32,
        o: CarouselOpts,
        f: impl FnOnce(&mut Ctx),
    ) {
        if self.carousel_begin(id_str, count, index, o) {
            f(self);
            self.carousel_end(index);
        }
    }

    // ===========================================================================
    // Image compare
    // ===========================================================================

    /// Before and after: drag the divider to compare two images. `pos` is 0..1.
    pub fn image_compare(
        &mut self,
        id_str: &str,
        before: Texture,
        after: Texture,
        pos: &mut f32,
        o: CompareOpts,
    ) -> bool {
        let id = self.make_id(id_str);
        let old = *pos;
        let hv = self.st::<f32>(id);
        let r = self.interact(id, IF_FOCUSABLE | IF_DRAG);
        let pr = self.prev_rect(id);
        if r.active && self.mdown[0] && pr.w > 0.0 {
            *pos = clampf((self.mx - pr.x) / pr.w, 0.0, 1.0);
        }
        if self.focus == id {
            if self.key_pressed(Key::Left) {
                *pos = clampf(*pos - 0.05, 0.0, 1.0);
            }
            if self.key_pressed(Key::Right) {
                *pos = clampf(*pos + 0.05, 0.0, 1.0);
            }
        }
        self.tween(hv, if r.hovered || r.active { 1.0 } else { 0.0 }, T_HOVER);
        let n = self.leaf(
            id,
            if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            },
            px(if o.height > 0.0 { o.height } else { 280.0 }),
        );
        let rad = self.theme.radius_panel;
        let sm = self.c(Token::SurfaceMuted);
        {
            let nd = self.node(n);
            nd.radius = corners(rad);
            nd.bg = sm;
            nd.flags |= NF_CLIP;
        }
        self.mark_interactive(n, IF_FOCUSABLE | IF_DRAG);
        if r.hovered || r.active {
            self.set_cursor(Cursor::ResizeEw);
        }
        let lb = o.before_label.unwrap_or("Before").to_string();
        let la = o.after_label.unwrap_or("After").to_string();
        let (pos_v, hover, aspect) = (*pos, *hv, o.aspect);
        let handle = rgba(255, 255, 255, 255);
        let line = rgba(255, 255, 255, 230);
        let label_bg = rgba(0, 0, 0, 120);
        let label_fg = rgba(255, 255, 255, 255);
        self.node(n).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let r = ui.nodes[k].rect;
            let rad = ui.nodes[k].radius;
            let mut uv = rect(0.0, 0.0, 1.0, 1.0);
            if aspect > 0.0 && r.h > 0.0 {
                // cover: keep the picture's proportions and crop the overflow evenly
                let ra = r.w / r.h;
                if aspect > ra {
                    let u = ra / aspect;
                    uv = rect((1.0 - u) * 0.5, 0.0, u, 1.0);
                } else {
                    let v = aspect / ra;
                    uv = rect(0.0, (1.0 - v) * 0.5, 1.0, v);
                }
            }
            let white = rgba(255, 255, 255, 255);
            if after != 0 {
                ui.draw_image(after, r, uv, rad, white);
            }
            let split = r.w * clampf(pos_v, 0.0, 1.0);
            ui.push_clip(rect(r.x, r.y, split, r.h));
            if before != 0 {
                ui.draw_image(before, r, uv, rad, white);
            }
            ui.pop_clip();
            let cmp_label = |ui: &mut Ctx, s: &str, x: f32, y: f32, right: bool| {
                let fs = ui.fsz(ui.theme.text_xs);
                let w = ui.text_width(FONT_MEDIUM, fs, s.as_bytes(), false) + 16.0;
                let h = 22.0f32;
                let rr = rect(if right { x - w } else { x }, y, w, h);
                ui.draw_rect(rr, corners(6.0), label_bg);
                let lh = ui.font_line_height(FONT_MEDIUM, fs);
                ui.draw_text_line(
                    FONT_MEDIUM,
                    fs,
                    rr.x + 8.0,
                    rr.y + (h - lh) * 0.5,
                    label_fg,
                    s.as_bytes(),
                    false,
                );
            };
            cmp_label(ui, &lb, r.x + 12.0, r.y + 12.0, false);
            cmp_label(ui, &la, r.x + r.w - 12.0, r.y + 12.0, true);
            let x = r.x + split;
            ui.draw_rect(rect(x - 1.0, r.y, 2.0, r.h), corners(0.0), line);
            let hr = 17.0 + 2.0 * hover;
            let c = vec2(x, r.y + r.h * 0.5);
            ui.draw_shadow(
                rect(c.x - hr, c.y - hr, hr * 2.0, hr * 2.0),
                corners(hr),
                12.0,
                0.0,
                vec2(0.0, 3.0),
                rgba(0, 0, 0, 60),
            );
            ui.draw_circle(c, hr, handle);
            ui.draw_icon(
                icons::CHEVRON_LEFT,
                rect(c.x - 15.0, c.y - 8.0, 16.0, 16.0),
                12.0,
                rgba(30, 30, 34, 255),
            );
            ui.draw_icon(
                icons::CHEVRON_RIGHT,
                rect(c.x - 1.0, c.y - 8.0, 16.0, 16.0),
                12.0,
                rgba(30, 30, 34, 255),
            );
        }));
        self.focus_ring(n, if r.focus_visible { 1.0 } else { 0.0 });
        self.last_id = id;
        *pos != old
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CompareOpts<'a> {
    pub width: Size,
    pub height: f32,
    pub before_label: Option<&'a str>,
    pub after_label: Option<&'a str>,
    /// the images' width / height: they are cropped to fill, never stretched
    pub aspect: f32,
}

// ===========================================================================
// Card stack
// ===========================================================================

#[derive(Default)]
struct StackState {
    x: Spring,
    y: Spring,
    promote: Spring,
    dragging: bool,
    flying: bool,
    fly_dir: i32,
    press_x: f32,
    press_y: f32,
    vel: f32,
    last_x: f32,
    last_t: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CardStackOpts {
    pub width: Size,
    pub height: f32,
    pub visible: i32,
}

struct StackBuild {
    id: Id,
    visible: i32,
    h: f32,
    st: &'static mut StackState,
    result: i32,
}

#[derive(Default)]
struct StackStack(Vec<StackBuild>);

const STACK_SLOT: u32 = 0x57AC4B01;

impl Ctx {
    pub fn card_stack_begin(&mut self, id_str: &str, count: i32, o: CardStackOpts) {
        let id = self.make_id(id_str);
        let visible = if o.visible > 0 { o.visible } else { 3 };
        let h = if o.height > 0.0 { o.height } else { 320.0 };
        let st = self.st::<StackState>(id);
        let top_id = id ^ 0x70B;
        let tr = self.prev_rect(top_id);
        let w = if tr.w > 0.0 { tr.w } else { 300.0 };
        let mut b = StackBuild {
            id,
            visible,
            h,
            st: unsafe { &mut *(st as *mut StackState) },
            result: 0,
        };
        let r = self.interact(top_id, IF_DRAG | IF_FOCUSABLE);
        if !st.flying && r.hovered && self.mpressed[0] && count > 0 {
            st.dragging = true;
            st.press_x = self.mx;
            st.press_y = self.my;
            st.vel = 0.0;
            st.last_x = self.mx;
            st.last_t = self.time;
        }
        let mut throw_dir = 0;
        if st.dragging {
            if self.mdown[0] {
                st.x.x = self.mx - st.press_x;
                st.x.v = 0.0;
                st.y.x = (self.my - st.press_y) * 0.3;
                st.y.v = 0.0;
                let dt = self.time - st.last_t;
                if dt > 0.001 {
                    st.vel = lerp(st.vel, (self.mx - st.last_x) / (dt as f32), 0.4);
                    st.last_t = self.time;
                    st.last_x = self.mx;
                }
                self.active = top_id;
                self.animating = true;
            } else {
                st.dragging = false;
                if st.x.x.abs() > w * 0.35 || st.vel.abs() > 900.0 {
                    throw_dir = if (st.x.x + st.vel * 0.1) > 0.0 { 1 } else { -1 };
                }
            }
        }
        if self.focus == top_id && !st.flying {
            if self.key_pressed(Key::Left) {
                throw_dir = -1;
            }
            if self.key_pressed(Key::Right) {
                throw_dir = 1;
            }
        }
        if throw_dir != 0 && count > 0 {
            st.flying = true;
            st.fly_dir = throw_dir;
        }
        if st.flying {
            self.spring(&mut st.x, st.fly_dir as f32 * (w * 1.5 + 80.0), (0.32, 0.0));
            if st.x.x.abs() > w * 1.3 {
                // gone: the next card is on top now; let the rest of the deck move up
                b.result = st.fly_dir;
                st.flying = false;
                st.x.x = 0.0;
                st.x.v = 0.0;
                st.y.x = 0.0;
                st.y.v = 0.0;
                st.promote.x = 1.0;
                st.promote.v = 0.0;
            }
        } else if !st.dragging {
            self.spring(&mut st.x, 0.0, SPRING_SNAPPY);
            self.spring(&mut st.y, 0.0, SPRING_SNAPPY);
        }
        self.spring(&mut st.promote, 0.0, (0.38, 0.0));
        let bx = self.node_new(id);
        self.node(bx).dir = Dir::Stack as u8;
        self.soft_width(bx, o.width, 320.0);
        {
            let bn = self.node(bx);
            bn.h = px(h + 12.0 * (visible - 1) as f32);
            bn.self_align = ALIGN_NOSTRETCH;
        }
        self.open(bx);
        self.st::<StackStack>(STACK_SLOT).0.push(b);
    }

    pub fn card_stack_item_begin(&mut self, depth: i32) {
        let info = self
            .st::<StackStack>(STACK_SLOT)
            .0
            .last_mut()
            .map(|b| (b.id, b.visible, b.h, b.st as *mut StackState));
        let Some((bid, visible, bh, stp)) = info else {
            let n = self.node_new(0);
            self.open(n);
            return;
        };
        // SAFETY: the state box lives until the frame's gc
        let st: &StackState = unsafe { &*stp };
        let top = depth == 0;
        let dd = depth as f32 + st.promote.x; // deeper cards slide forward after a throw
        let n = self.node_new(if top { bid ^ 0x70B } else { 0 });
        let rad = self.theme.radius_panel + 4.0;
        let bg = self.c(Token::SurfaceRaised);
        let dark = self.mode == ThemeMode::Dark;
        let hot = self.hot;
        {
            let cn = self.node(n);
            cn.w = FILL;
            cn.h = px(bh);
            cn.radius = corners(rad);
            cn.bg = bg;
            // a translucent hairline, so it reads on the surface and on whatever fills the card
            cn.border = 1.0;
            cn.border_color = if dark {
                rgba(255, 255, 255, 26)
            } else {
                rgba(0, 0, 0, 22)
            };
            cn.elevation = if top {
                Elevation::Floating
            } else {
                Elevation::Resting
            };
            cn.elevation_alpha = if top {
                0.6 + 0.4 * clampf(st.x.x.abs() / 120.0, 0.0, 1.0)
            } else {
                1.0
            };
            cn.flags |= NF_CLIP;
            cn.scale = 1.0 - 0.05 * dd;
            cn.ty = 12.0 * dd;
        }
        if top {
            {
                let cn = self.node(n);
                cn.tx = st.x.x;
                cn.ty += st.y.x;
                cn.flags |= NF_ON_TOP;
            }
            self.mark_interactive(n, IF_DRAG | IF_FOCUSABLE);
            if hot == self.node(n).id {
                self.set_cursor(if st.dragging {
                    Cursor::Move
                } else {
                    Cursor::Hand
                });
            }
        }
        self.node(n).opacity = if depth >= visible {
            0.001
        } else {
            fmax(0.001, 1.0 - 0.12 * dd)
        };
        self.open(n);
        self.push_id_int(depth);
    }

    pub fn card_stack_item_end(&mut self) {
        self.pop_id();
        self.close();
    }

    pub fn card_stack_item(&mut self, depth: i32, f: impl FnOnce(&mut Ctx)) {
        self.card_stack_item_begin(depth);
        f(self);
        self.card_stack_item_end();
    }

    /// Returns -1 or 1 on the frame the top card leaves (left or right), else 0.
    pub fn card_stack_end(&mut self) -> i32 {
        let Some(b) = self.st::<StackStack>(STACK_SLOT).0.pop() else {
            return 0;
        };
        // paint deeper cards first: reverse the children so the top card is last
        self.close();
        let mut bx = -1;
        for k in (0..self.nodes.len()).rev() {
            if self.nodes[k].id == b.id {
                bx = k as i32;
                break;
            }
        }
        if bx >= 0 {
            let mut prev = -1;
            let mut c = self.nodes[bx as usize].first;
            self.nodes[bx as usize].last = c;
            while c >= 0 {
                let nx = self.nodes[c as usize].next;
                self.nodes[c as usize].next = prev;
                prev = c;
                c = nx;
            }
            self.nodes[bx as usize].first = prev;
        }
        self.last_id = b.id;
        b.result
    }

    pub fn card_stack(
        &mut self,
        id_str: &str,
        count: i32,
        o: CardStackOpts,
        f: impl FnOnce(&mut Ctx),
    ) -> i32 {
        self.card_stack_begin(id_str, count, o);
        f(self);
        self.card_stack_end()
    }
}

// ===========================================================================
// Odometer
// ===========================================================================

struct OdoState {
    d: [Spring; 24],
    init: bool,
}
impl Default for OdoState {
    fn default() -> Self {
        OdoState {
            d: [Spring::default(); 24],
            init: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CounterOpts<'a> {
    /// printf format for the value, default "%.0f"
    pub format: Option<&'a str>,
    pub size: f32,
    /// 0 = display font
    pub font: Font,
    pub color: Color,
    pub group_thousands: bool,
}

impl Ctx {
    /// An odometer: a number whose digits roll to their new values.
    pub fn counter(&mut self, id_str: &str, value: f64, o: CounterOpts) {
        let id = self.make_id(id_str);
        let st = self.st::<OdoState>(id);
        let size = self.fsz(if o.size > 0.0 { o.size } else { 32.0 });
        let font = if o.font != 0 { o.font } else { FONT_DISPLAY };
        let color = if o.color.is_set() {
            self.color_of(o.color)
        } else {
            self.c(Token::Foreground)
        };
        let mut s: Vec<u8> = cfmt(o.format.unwrap_or("%.0f"), value).into_bytes();
        s.truncate(47);
        if o.group_thousands {
            // commas in the first run of digits: 48210 -> 48,210
            let mut g: Vec<u8> = Vec::new();
            let mut a = 0;
            while a < s.len() && !s[a].is_ascii_digit() {
                a += 1;
            }
            let mut b2 = a;
            while b2 < s.len() && s[b2].is_ascii_digit() {
                b2 += 1;
            }
            for k in 0..a {
                if g.len() < 46 {
                    g.push(s[k]);
                }
            }
            for k in a..b2 {
                if g.len() < 46 {
                    g.push(s[k]);
                }
                let left = b2 - k - 1;
                if left > 0 && left % 3 == 0 && g.len() < 46 {
                    g.push(b',');
                }
            }
            for k in b2..s.len() {
                if g.len() < 46 {
                    g.push(s[k]);
                }
            }
            s = g;
        }
        let len = s.len();
        let lh = size * 1.15;
        let dw = self.text_width(font, size, b"0", true);
        let row = self.node_new(id);
        {
            let r = self.node(row);
            r.dir = Dir::Row as u8;
            r.align = Align::Center as u8;
            r.self_align = ALIGN_NOSTRETCH;
        }
        self.open(row);
        let digit_ix = s.iter().filter(|c| c.is_ascii_digit()).count() as i32;
        let mut pos_from_right = digit_ix;
        for k in 0..len {
            let c = s[k];
            if c.is_ascii_digit() {
                pos_from_right -= 1;
                let slot = pos_from_right.clamp(0, 23) as usize;
                let sp = &mut st.d[slot];
                // keep counting in the same direction: the spring target is the digit
                // plus whole turns, so 9 to 0 rolls forward through one step
                let target = (c - b'0') as f32;
                if !st.init {
                    sp.x = target;
                }
                let cur = sp.x;
                let turns = (cur / 10.0).floor() * 10.0;
                let mut t1 = turns + target;
                if t1 - cur > 5.0 {
                    t1 -= 10.0;
                }
                if cur - t1 > 5.0 {
                    t1 += 10.0;
                }
                self.spring(sp, t1, (0.55, 0.05));
                let leaf = self.leaf(0, px(dw), px(lh));
                let value = sp.x;
                self.node(leaf).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                    let r = ui.nodes[k].rect;
                    ui.push_clip(r);
                    let base = value.floor();
                    let fh = ui.font_line_height(font, size);
                    for k in -1..=1 {
                        let v = base + k as f32;
                        let digit = ((v as i32) % 10 + 10) % 10;
                        let y = r.y + (v - value) * lh; // the next digit waits below and rolls up
                        let ch = [b'0' + digit as u8];
                        let w = ui.text_width(font, size, &ch, true);
                        let dist = (v - value).abs();
                        if dist >= 1.0 {
                            continue;
                        }
                        ui.draw_text_line(
                            font,
                            size,
                            r.x + (r.w - w) * 0.5,
                            y + (lh - fh) * 0.5,
                            alpha(color, 1.0 - dist * 0.6),
                            &ch,
                            true,
                        );
                    }
                    ui.pop_clip();
                }));
            } else {
                let t = self.text_node(&s[k..k + 1], font, size, color, false);
                self.node(t).line_height = lh / size;
            }
        }
        st.init = true;
        self.close();
        self.last_id = id;
    }
}

// ===========================================================================
// Ticker
// ===========================================================================

#[derive(Default)]
struct TickerState {
    off: f32,
    set_w: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TickerItem<'a> {
    pub label: &'a str,
    pub value: Option<&'a str>,
    pub delta: f32,
    /// a fall is good: shown green
    pub lower_is_better: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TickerOpts {
    pub speed: f32,
    pub height: f32,
}

impl Ctx {
    fn ticker_set(&mut self, set_id: Id, items: &[TickerItem]) {
        let set = self.node_new(set_id);
        {
            let s = self.node(set);
            s.dir = Dir::Row as u8;
            s.align = Align::Center as u8;
        }
        self.open(set);
        for it in items {
            let item = self.node_new(0);
            {
                let pt = self.tune(self.theme.pads.ticker_item, Pad::NONE, None);
                let n = self.node(item);
                n.dir = Dir::Row as u8;
                n.gap = 8.0;
                n.align = Align::Center as u8;
                n.pad[1] = 18.0;
                n.pad[3] = 18.0;
                pt.apply(&mut n.pad);
            }
            self.open(item);
            let sm = self.fsz(self.theme.text_sm);
            let xs = self.fsz(self.theme.text_xs);
            let ts = self.c(Token::TextSecondary);
            let l = self.text_node(it.label.as_bytes(), FONT_MEDIUM, sm, ts, false);
            self.node(l).line_height = 1.3;
            if let Some(v) = it.value {
                let fg = self.c(Token::Foreground);
                let vn = self.text_node(v.as_bytes(), FONT_MEDIUM, sm, fg, false);
                let n = self.node(vn);
                n.line_height = 1.3;
                n.flags |= NF_TABULAR;
            }
            if it.delta != 0.0 {
                let good = if it.lower_is_better {
                    it.delta < 0.0
                } else {
                    it.delta > 0.0
                };
                let c = if good {
                    self.c(Token::Success)
                } else {
                    self.c(Token::Danger)
                };
                self.icon_node(
                    if it.delta > 0.0 {
                        icons::TRENDING_UP
                    } else {
                        icons::TRENDING_DOWN
                    },
                    12.0,
                    c,
                );
                let dt = self.text_node(
                    cfmt("%+.1f%%", it.delta as f64).as_bytes(),
                    FONT_MEDIUM,
                    xs,
                    c,
                    false,
                );
                let n = self.node(dt);
                n.line_height = 1.3;
                n.flags |= NF_TABULAR;
            }
            self.close();
            let bs = self.c(Token::BorderStrong);
            let sep = self.leaf(0, px(4.0), px(4.0));
            let n = self.node(sep);
            n.radius = corners(2.0);
            n.bg = bs;
        }
        self.close();
    }

    /// Items that scroll by continuously, pausing on hover.
    pub fn ticker(&mut self, id_str: &str, items: &[TickerItem], o: TickerOpts) {
        let id = self.make_id(id_str);
        let set_id = id ^ 0x5E7;
        let st = self.st::<TickerState>(id);
        let r = self.interact(id, 0);
        let sr = self.prev_rect(set_id);
        if sr.w > 0.0 {
            st.set_w = sr.w;
        }
        let speed = if o.speed > 0.0 { o.speed } else { 40.0 };
        if !r.hovered && st.set_w > 0.0 && self.theme.motion > 0.0 {
            st.off += self.dt * speed;
            if st.off >= st.set_w {
                st.off -= st.set_w;
            }
            self.animating = true;
        }
        let h = if o.height > 0.0 { o.height } else { 40.0 };
        let bx = self.node_new(id);
        let bg = self.c(Token::Background);
        {
            let bn = self.node(bx);
            bn.w = FILL;
            bn.h = px(h);
            bn.flags |= NF_CLIP | NF_PAINT_AFTER;
            bn.dir = Dir::Row as u8;
            bn.align = Align::Center as u8;
            let ew = 48.0f32;
            bn.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let r = ui.nodes[k].rect;
                let slices = 16;
                let sw = ew / slices as f32;
                for k in 0..slices {
                    let mut a = 1.0 - (k as f32 + 0.5) / slices as f32;
                    a = a * a;
                    ui.draw_rect(
                        rect(r.x + k as f32 * sw, r.y, sw + 0.5, r.h),
                        corners(0.0),
                        alpha(bg, a),
                    );
                    ui.draw_rect(
                        rect(r.x + r.w - (k + 1) as f32 * sw - 0.5, r.y, sw + 0.5, r.h),
                        corners(0.0),
                        alpha(bg, a),
                    );
                }
            }));
        }
        self.mark_interactive(bx, 0);
        self.open(bx);
        let strip = self.node_new(0);
        {
            let s = self.node(strip);
            s.dir = Dir::Row as u8;
            s.align = Align::Center as u8;
            s.tx = -st.off;
            // wider than the view so items keep their natural width instead of shrinking
            s.w = px(if st.set_w > 0.0 {
                st.set_w * 3.0 + 16.0
            } else {
                6000.0
            });
            s.self_align = ALIGN_NOSTRETCH;
        }
        self.open(strip);
        // enough copies to cover the width while one scrolls off
        self.ticker_set(set_id, items);
        self.ticker_set(0, items);
        self.ticker_set(0, items);
        self.close();
        self.close();
        self.last_id = id;
    }
}
