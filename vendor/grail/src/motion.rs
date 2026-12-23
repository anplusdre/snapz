//! Motion and text effects: shimmer, typewriter, word reveal, rotating words,
//! loaders, dock, tab bar, control tiles, waveform and a now playing card
use crate::ctx::*;
use crate::layout::*;
use crate::theme::{alpha, mix};
use crate::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn still(ui: &Ctx) -> bool {
    ui.theme.motion <= 0.0
}

fn mo_accent(ui: &Ctx) -> Color {
    if ui.accent == Accent::Neutral {
        ui.c(Token::Foreground)
    } else {
        ui.c(Token::Accent)
    }
}

/// options of the text effects
#[derive(Clone, Copy, Debug, Default)]
pub struct TextFxOpts {
    pub font: Font,
    pub size: f32,
    pub color: Color,
    pub width: Size,
    pub nowrap: bool,
    /// shimmer: sweeps per second; typewriter: characters per second
    pub speed: f32,
    /// seconds before it starts
    pub delay: f32,
    /// typewriter: a blinking caret while typing
    pub caret: bool,
}

fn fx_text_node(ui: &mut Ctx, text: &str, o: &TextFxOpts, c: Color) -> i32 {
    let size = if o.size > 0.0 {
        o.size
    } else {
        ui.theme.text_body
    };
    let fs = ui.fsz(size);
    let i = ui.text_node(text.as_bytes(), o.font, fs, c, !o.nowrap);
    if o.width.kind != SizeKind::Fit {
        ui.node(i).w = o.width;
    }
    i
}

fn ease_out(t: f32) -> f32 {
    let t = clampf(t, 0.0, 1.0);
    let u = 1.0 - t;
    1.0 - u * u * u
}

fn set_fx(
    ui: &mut Ctx,
    i: i32,
    f: impl Fn(&mut Ctx, i32, f32, f32, &mut f32, Color) -> Color + 'static,
) {
    ui.node(i).text_fx = Some(Rc::new(f));
}

// ---------------------------------------------------------------------------
// Shimmer
// ---------------------------------------------------------------------------

impl Ctx {
    pub fn shimmer_text(&mut self, text: &str, o: TextFxOpts) {
        let base = if o.color.is_set() {
            self.color_of(o.color)
        } else {
            self.c(Token::TextMuted)
        };
        let i = fx_text_node(self, text, &o, base);
        if still(self) {
            let fg = self.c(Token::Foreground);
            self.node(i).text_color = mix(base, fg, 0.35);
            return;
        }
        let period = 1.0f32 / (if o.speed > 0.0 { o.speed } else { 0.6 });
        let t = (self.time % period as f64) / period as f64;
        let pt = t as f32;
        let hi = if self.mode == ThemeMode::Dark {
            rgba(255, 255, 255, 255)
        } else {
            self.c(Token::Foreground)
        };
        let fs = self.fsz(if o.size > 0.0 {
            o.size
        } else {
            self.theme.text_body
        });
        let band = fs * 3.2;
        set_fx(self, i, move |ui, _byte, x, _ly, _dy, c| {
            let r = ui.nodes[i as usize].rect;
            let travel = r.w + band * 2.0;
            let cx = r.x - band + travel * pt;
            let d = (x - cx) / band;
            let k = (-d * d * 2.2).exp();
            mix(c, hi, k)
        });
        self.animating = true;
    }
}

// ---------------------------------------------------------------------------
// Typewriter
// ---------------------------------------------------------------------------

#[derive(Default)]
struct TwState {
    chars: f32,
    bytes: i32,
    prev_len: i32,
    prev_hash: u32,
    started: f64,
    init: bool,
}

impl Ctx {
    pub fn typewriter(&mut self, id_str: &str, text: &str, o: TextFxOpts) -> bool {
        let tb = text.as_bytes();
        let len = tb.len() as i32;
        let id = self.make_id(id_str);
        let st = self.st::<TwState>(id);
        // grown from what was shown before? then keep going, otherwise start over
        let grew = st.init
            && len >= st.prev_len
            && hash(&tb[..st.prev_len as usize], 0x7E1) == st.prev_hash;
        if !grew {
            st.chars = 0.0;
            st.bytes = 0;
            st.started = self.time;
            st.init = true;
        }
        st.prev_len = len;
        st.prev_hash = hash(tb, 0x7E1);
        if still(self) {
            st.bytes = len;
        } else if self.time - st.started >= o.delay as f64 && st.bytes < len {
            let speed = if o.speed > 0.0 { o.speed } else { 45.0 };
            // catch up faster when far behind, as with streamed text
            let behind = len - st.bytes;
            let boost = if behind > 120 {
                behind as f32 / 120.0
            } else {
                1.0
            };
            st.chars += self.dt * speed * boost;
            while st.chars >= 1.0 && st.bytes < len {
                st.bytes = utf8_next(tb, st.bytes as usize) as i32;
                st.chars -= 1.0;
            }
            self.animating = true;
        } else if st.bytes < len {
            self.wakeup_after((o.delay as f64 - (self.time - st.started)) as f32);
        }
        if st.bytes > len {
            st.bytes = len;
        }
        let c = if o.color.is_set() {
            self.color_of(o.color)
        } else {
            self.c(Token::Foreground)
        };
        let i = fx_text_node(self, text, &o, c);
        let done = st.bytes >= len;
        if !done {
            let visible = st.bytes;
            let caret = o.caret;
            let (size, font) = (
                self.nodes[i as usize].font_size,
                self.nodes[i as usize].font,
            );
            let caret_c = mo_accent(self);
            let drawn = Cell::new(false);
            set_fx(self, i, move |ui, byte, x, line_y, _dy, mut c| {
                if byte < visible {
                    return c;
                }
                if caret && !drawn.get() {
                    drawn.set(true);
                    let fh = ui.font_line_height(font, size);
                    let lh = size * 1.45;
                    ui.draw_rect(
                        rect(
                            x + 2.0,
                            line_y + (lh - fh) * 0.5 + fh * 0.12,
                            2.0,
                            fh * 0.76,
                        ),
                        corners(1.0),
                        caret_c,
                    );
                }
                c.a = 0;
                c
            });
        }
        self.last_id = id;
        done
    }
}

// ---------------------------------------------------------------------------
// Word reveal
// ---------------------------------------------------------------------------

#[derive(Default)]
struct RvState {
    hash: u32,
    start: f64,
    init: bool,
}

impl Ctx {
    pub fn text_reveal(&mut self, id_str: &str, text: &str, o: TextFxOpts) {
        let tb = text.as_bytes();
        let len = tb.len();
        let id = self.make_id(id_str);
        let st = self.st::<RvState>(id);
        let h = hash(tb, 0x2E7);
        if !st.init || st.hash != h {
            st.hash = h;
            st.start = self.time;
            st.init = true;
        }
        let c = if o.color.is_set() {
            self.color_of(o.color)
        } else {
            self.c(Token::Foreground)
        };
        let i = fx_text_node(self, text, &o, c);
        self.last_id = id;
        if still(self) {
            return;
        }
        let stagger = if o.speed > 0.0 { 1.0 / o.speed } else { 0.045 };
        let dur = 0.55f32;
        let mut word = vec![0u16; len.max(1)];
        let mut w = 0i32;
        for k in 0..len {
            if k > 0 && tb[k - 1] == b' ' && tb[k] != b' ' {
                w += 1;
            }
            word[k] = w.min(65535) as u16;
        }
        let elapsed = (self.time - st.start) as f32 - o.delay;
        if elapsed < w as f32 * stagger + dur {
            set_fx(self, i, move |_ui, byte, _x, _ly, dy, mut c| {
                let w = if (byte as usize) < len && byte >= 0 {
                    word[byte as usize] as i32
                } else {
                    0
                };
                let t = (elapsed - w as f32 * stagger) / dur;
                let e = ease_out(t);
                *dy = (1.0 - e) * 7.0;
                c.a = (c.a as f32 * clampf(t * 1.4, 0.0, 1.0)) as u8;
                c
            });
            self.animating = true;
        }
    }
}

// ---------------------------------------------------------------------------
// Rotating words
// ---------------------------------------------------------------------------

#[derive(Default)]
struct WrState {
    index: i32,
    prev: i32,
    last: f64,
    w: Spring,
    t: Spring,
    init: bool,
}

impl Ctx {
    pub fn word_rotate(&mut self, id_str: &str, words: &[&str], interval: f32, o: TextFxOpts) {
        let id = self.make_id(id_str);
        let st = self.st::<WrState>(id);
        let interval = if interval <= 0.0 { 2.4 } else { interval };
        let size = self.fsz(if o.size > 0.0 {
            o.size
        } else {
            self.theme.text_body
        });
        let font = o.font;
        let count = words.len() as i32;
        if count <= 0 {
            self.leaf(id, px(0.0), px(size * 1.3));
            return;
        }
        if !st.init {
            st.index = 0;
            st.prev = -1;
            st.last = self.time;
            st.t.x = 1.0;
            st.init = true;
        }
        if st.index >= count {
            st.index = 0;
        }
        if count > 1 && !still(self) {
            let since = self.time - st.last;
            if since >= interval as f64 {
                st.prev = st.index;
                st.index = (st.index + 1) % count;
                st.last = self.time;
                st.t.x = 0.0;
                st.t.v = 0.0;
            } else {
                self.wakeup_after((interval as f64 - since) as f32 + 0.01);
            }
        }
        self.spring(&mut st.t, 1.0, (0.55, 0.12));
        let cur = words[st.index as usize];
        let tw = self.text_width(font, size, cur.as_bytes(), false);
        if st.w.x <= 0.0 {
            st.w.x = tw;
        }
        self.spring(&mut st.w, tw, (0.5, 0.0));
        let lh = size * 1.3;
        let n = self.leaf(id, px(fmax(1.0, st.w.x)), px(lh));
        let prev = if st.prev >= 0 && st.prev < count {
            Some(words[st.prev as usize].to_string())
        } else {
            None
        };
        let cur = cur.to_string();
        let t = st.t.x;
        let c = if o.color.is_set() {
            self.color_of(o.color)
        } else {
            mo_accent(self)
        };
        self.node(n).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let r = ui.nodes[k].rect;
            let fh = ui.font_line_height(font, size);
            let y = r.y + (r.h - fh) * 0.5;
            let t = clampf(t, 0.0, 1.2);
            ui.push_clip(rect(r.x - 4.0, r.y, r.w + 8.0, r.h));
            if let Some(prev) = &prev {
                if t < 1.0 {
                    let mut cc = c;
                    cc.a = (cc.a as f32 * clampf(1.0 - t * 1.3, 0.0, 1.0)) as u8;
                    ui.draw_text_line(
                        font,
                        size,
                        r.x,
                        y - t * r.h * 0.9,
                        cc,
                        prev.as_bytes(),
                        false,
                    );
                }
            }
            let mut cc = c;
            cc.a = (cc.a as f32 * clampf(t * 1.2, 0.0, 1.0)) as u8;
            ui.draw_text_line(
                font,
                size,
                r.x,
                y + (1.0 - t) * r.h * 0.9,
                cc,
                cur.as_bytes(),
                false,
            );
            ui.pop_clip();
        }));
        self.last_id = id;
    }
}

// ---------------------------------------------------------------------------
// Rolling number
// ---------------------------------------------------------------------------

const NR_MAX: usize = 24;

#[derive(Default, Clone)]
struct NrState {
    shown: String,
    /// "$" and " ms" stay put; only the figure rolls
    prefix: String,
    suffix: String,
    /// per slot, counted from the right
    from: [String; NR_MAX],
    to: [String; NR_MAX],
    t: [Spring; NR_MAX],
    start: [f64; NR_MAX],
    slots: usize,
    dir: i32,
    w: Spring,
    init: bool,
}

/// splits text into code points, last first
fn nr_split(text: &str) -> Vec<String> {
    let mut tmp: Vec<String> = text.chars().take(NR_MAX).map(|c| c.to_string()).collect();
    tmp.reverse();
    tmp
}

fn nr_value(s: &str) -> f64 {
    let mut buf = String::new();
    let mut neg = false;
    for ch in s.chars() {
        if buf.len() >= 62 {
            break;
        }
        if ch.is_ascii_digit() {
            buf.push(ch);
        } else if ch == '.' && !buf.is_empty() {
            buf.push('.');
        } else if ch == '-' && buf.is_empty() {
            neg = true;
        }
    }
    // atof stops at a second '.'
    if let Some(p) = buf.find('.') {
        if let Some(q) = buf[p + 1..].find('.') {
            buf.truncate(p + 1 + q);
        }
    }
    (if neg { -1.0 } else { 1.0 }) * buf.parse::<f64>().unwrap_or(0.0)
}

impl Ctx {
    pub fn number_roll(&mut self, id_str: &str, text: &str, o: TextFxOpts) {
        let id = self.make_id(id_str);
        let st = self.st::<NrState>(id);
        let size = self.fsz(if o.size > 0.0 {
            o.size
        } else {
            self.theme.text_body
        });
        let font = o.font;
        if !st.init || st.shown != text {
            // prefix up to the first digit, suffix after the last one
            let tb = text.as_bytes();
            let len = tb.len();
            let mut a = 0usize;
            let mut b = len;
            while a < len && !tb[a].is_ascii_digit() {
                a += 1;
            }
            while b > a && !tb[b - 1].is_ascii_digit() {
                b -= 1;
            }
            if a > 0 && tb[a - 1] == b'-' {
                a -= 1; // a sign rolls with the figure
            }
            st.prefix = String::from_utf8_lossy(&tb[..a]).into_owned();
            st.suffix = String::from_utf8_lossy(&tb[b..]).into_owned();
            let body = String::from_utf8_lossy(&tb[a..b]).into_owned();
            let nw = nr_split(&body);
            let nn = nw.len();
            if !st.init {
                for k in 0..nn {
                    st.from[k] = nw[k].clone();
                    st.to[k] = nw[k].clone();
                    st.t[k].x = 1.0;
                    st.t[k].v = 0.0;
                }
                st.slots = nn;
                st.dir = 1;
                st.init = true;
            } else {
                let ov = nr_value(&st.shown);
                let nv = nr_value(text);
                st.dir = if nv >= ov { 1 } else { -1 };
                let slots = nn.max(st.slots);
                // only the characters that change roll, a beat apart from the left
                let mut rank = 0;
                for k in (0..slots).rev() {
                    let mut cur = String::new();
                    let mut want = String::new();
                    if k < st.slots {
                        cur = if st.t[k].x >= 0.5 {
                            st.to[k].clone()
                        } else {
                            st.from[k].clone()
                        };
                    }
                    if k < nn {
                        want = nw[k].clone();
                    }
                    if cur == want && (k >= st.slots || st.t[k].x >= 0.999) {
                        st.from[k] = want.clone();
                        st.to[k] = want;
                        st.t[k].x = 1.0;
                        st.t[k].v = 0.0;
                        continue;
                    }
                    st.from[k] = cur;
                    st.to[k] = want;
                    st.t[k].x = 0.0;
                    st.t[k].v = 0.0;
                    st.start[k] = self.time + 0.035 * rank as f64;
                    rank += 1;
                }
                st.slots = slots;
            }
            st.shown = text.to_string();
        }
        let is_still = still(self);
        for k in 0..st.slots {
            if st.t[k].x >= 1.0 && st.t[k].v == 0.0 {
                continue;
            }
            if is_still {
                st.t[k].x = 1.0;
                st.t[k].v = 0.0;
                continue;
            }
            if self.time >= st.start[k] {
                self.spring(&mut st.t[k], 1.0, (0.5, 0.16));
            } else {
                self.animating = true;
                self.wakeup_after((st.start[k] - self.time) as f32);
            }
        }
        // a slot that is now empty on both sides is dropped once it has rolled out
        while st.slots > 0 && st.to[st.slots - 1].is_empty() && st.t[st.slots - 1].x >= 0.999 {
            st.slots -= 1;
        }
        let tw = self.text_width(font, size, text.as_bytes(), true);
        if st.w.x <= 0.0 {
            st.w.x = tw;
        }
        self.spring(&mut st.w, tw, (0.45, 0.0));
        let lh = size * 1.3;
        let n = self.leaf(id, px(fmax(1.0, st.w.x)), px(lh));
        let s = st.clone();
        let c = if o.color.is_set() {
            self.color_of(o.color)
        } else {
            self.c(Token::Foreground)
        };
        self.node(n).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let r = ui.nodes[k].rect;
            let fh = ui.font_line_height(font, size);
            let y = r.y + (r.h - fh) * 0.5;
            let mut x = r.x + r.w;
            ui.push_clip(rect(r.x - 6.0, r.y, r.w + 12.0, r.h));
            if !s.prefix.is_empty() {
                ui.draw_text_line(font, size, r.x, y, c, s.prefix.as_bytes(), true);
            }
            if !s.suffix.is_empty() {
                x -= ui.text_width(font, size, s.suffix.as_bytes(), true);
                ui.draw_text_line(font, size, x, y, c, s.suffix.as_bytes(), true);
            }
            for k in 0..s.slots {
                let a = &s.from[k];
                let b = &s.to[k];
                let t = s.t[k].x;
                let wa = if !a.is_empty() {
                    ui.text_width(font, size, a.as_bytes(), true)
                } else {
                    0.0
                };
                let wb = if !b.is_empty() {
                    ui.text_width(font, size, b.as_bytes(), true)
                } else {
                    0.0
                };
                let sw = lerp(wa, wb, clampf(t, 0.0, 1.0));
                x -= sw;
                if t >= 0.999 || a == b {
                    if !b.is_empty() {
                        ui.draw_text_line(
                            font,
                            size,
                            x + (sw - wb) * 0.5,
                            y,
                            c,
                            b.as_bytes(),
                            true,
                        );
                    }
                    continue;
                }
                // rising values roll up into place, falling ones roll down
                let d = lh * 0.85 * s.dir as f32;
                if !a.is_empty() {
                    let mut cc = c;
                    cc.a = (cc.a as f32 * clampf(1.0 - t * 1.4, 0.0, 1.0)) as u8;
                    ui.draw_text_line(
                        font,
                        size,
                        x + (sw - wa) * 0.5,
                        y - t * d,
                        cc,
                        a.as_bytes(),
                        true,
                    );
                }
                if !b.is_empty() {
                    let mut cc = c;
                    cc.a = (cc.a as f32 * clampf(t * 1.3, 0.0, 1.0)) as u8;
                    ui.draw_text_line(
                        font,
                        size,
                        x + (sw - wb) * 0.5,
                        y + (1.0 - t) * d,
                        cc,
                        b.as_bytes(),
                        true,
                    );
                }
            }
            ui.pop_clip();
        }));
        self.last_id = id;
    }
}

// ---------------------------------------------------------------------------
// Gradient text
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
pub struct GradientTextOpts {
    pub font: Font,
    pub size: f32,
    pub from: Color,
    pub to: Color,
    pub animate: bool,
    pub width: Size,
}

impl Ctx {
    pub fn gradient_text(&mut self, text: &str, o: GradientTextOpts) {
        let to = TextFxOpts {
            font: o.font,
            size: o.size,
            width: o.width,
            ..Default::default()
        };
        let fg = self.c(Token::Foreground);
        let i = fx_text_node(self, text, &to, fg);
        let a = if o.from.is_set() {
            self.color_of(o.from)
        } else {
            mo_accent(self)
        };
        // by default a tonal blend within the accent, not a second hue
        let b = if o.to.is_set() {
            self.color_of(o.to)
        } else {
            mix(a, fg, 0.6)
        };
        let mut shift = 0.0f32;
        if o.animate && !still(self) {
            shift = ((self.time * 0.12) % 1.0) as f32;
            self.animating = true;
        }
        // without a shift the left edge starts at the first color and the right ends at the second
        if !o.animate {
            shift = 0.0;
        }
        set_fx(self, i, move |ui, _byte, x, _ly, _dy, c| {
            let r = ui.nodes[i as usize].rect;
            let mut t = if r.w > 0.0 { (x - r.x) / r.w } else { 0.0 };
            t += shift;
            t -= t.floor();
            let k = if t < 0.5 { t * 2.0 } else { (1.0 - t) * 2.0 }; // there and back, so a drift loops
            let mut g = mix(a, b, k);
            g.a = (g.a as i32 * c.a as i32 / 255) as u8;
            g
        });
    }
}

// ---------------------------------------------------------------------------
// Spotlight card
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
pub struct SpotlightOpts {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub width: Size,
    pub height: Size,
    pub pad: f32,
    pub gap: f32,
    pub color: Color,
    pub beam: bool,
}

#[derive(Default)]
struct SpotState {
    hover: f32,
    mx: f32,
    my: f32,
    init: bool,
}

#[derive(Clone, Copy)]
struct SpotPaint {
    hover: f32,
    mx: f32,
    my: f32,
    c: Color,
    beam: bool,
    t: f32,
}

fn lit_border(ui: &mut Ctx, r: Rect, rad: Corners, cx: f32, cy: f32, reach: f32, c: Color) {
    // nested bands, each a little brighter: the edge fades out smoothly instead of in three hard steps
    const B: i32 = 12;
    for i in 0..B {
        let s = reach * (1.0 - i as f32 / B as f32);
        ui.push_clip(rect(cx - s, cy - s, s * 2.0, s * 2.0));
        ui.draw_rect_border(r, rad, rgba(0, 0, 0, 0), alpha(c, 1.0 / B as f32), 1.5);
        ui.pop_clip();
    }
}

fn paint_spot_under(ui: &mut Ctx, n: usize, p: &SpotPaint) {
    if p.hover <= 0.01 {
        return;
    }
    let r = ui.nodes[n].rect;
    let rr = fmin(220.0, fmax(r.w, r.h) * 0.45);
    ui.push_clip(rect(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 2.0));
    let dark = ui.mode == ThemeMode::Dark;
    ui.draw_shadow(
        rect(p.mx - rr * 0.5, p.my - rr * 0.5, rr, rr),
        corners(rr * 0.5),
        rr * 0.6,
        0.0,
        vec2(0.0, 0.0),
        alpha(p.c, (if dark { 0.16 } else { 0.1 }) * p.hover),
    );
    ui.pop_clip();
}

fn paint_spot_over(ui: &mut Ctx, n: usize, p: &SpotPaint) {
    let r = ui.nodes[n].rect;
    let radius = ui.nodes[n].radius;
    if p.hover > 0.01 {
        lit_border(ui, r, radius, p.mx, p.my, 120.0, alpha(p.c, p.hover));
    }
    if p.beam {
        // a light travelling around the edge
        let per = 2.0 * (r.w + r.h);
        let d = (p.t * 140.0) % per;
        let (x, y);
        if d < r.w {
            x = r.x + d;
            y = r.y;
        } else if d < r.w + r.h {
            x = r.x + r.w;
            y = r.y + d - r.w;
        } else if d < 2.0 * r.w + r.h {
            x = r.x + r.w - (d - r.w - r.h);
            y = r.y + r.h;
        } else {
            x = r.x;
            y = r.y + r.h - (d - 2.0 * r.w - r.h);
        }
        lit_border(ui, r, radius, x, y, 70.0, p.c);
    }
}

impl Ctx {
    pub fn spotlight<R>(
        &mut self,
        id_str: &str,
        o: SpotlightOpts,
        f: impl FnOnce(&mut Ctx) -> R,
    ) -> R {
        self.spotlight_begin(id_str, o);
        let r = f(self);
        self.spotlight_end();
        r
    }

    pub fn spotlight_begin(&mut self, id_str: &str, o: SpotlightOpts) {
        let id = self.make_id(id_str);
        let pr = self.prev_rect(id);
        let inside = pr.w > 0.0
            && self.mouse_inside
            && self.mx >= pr.x
            && self.mx < pr.x + pr.w
            && self.my >= pr.y
            && self.my < pr.y + pr.h;
        let st = self.st::<SpotState>(id);
        self.tween(&mut st.hover, if inside { 1.0 } else { 0.0 }, T_HOVER);
        if inside || !st.init {
            st.mx = self.mx;
            st.my = self.my;
            st.init = true;
        }
        let n = self.node_new(id);
        let pad = if o.pad > 0.0 { o.pad } else { 20.0 };
        let (rp, sf, bd, bg) = (
            self.theme.radius_panel,
            self.c(Token::Surface),
            self.c(Token::Border),
            (),
        );
        let _ = bg;
        {
            let pt = self.tune(self.theme.pads.spotlight, o.padding, o.density);
            let nd = self.node(n);
            nd.w = if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            };
            if o.height.kind != SizeKind::Fit {
                nd.h = o.height;
            }
            nd.pad = [pad; 4];
            pt.apply(&mut nd.pad);
            nd.gap = if o.gap > 0.0 { o.gap } else { 10.0 };
            nd.radius = corners(rp);
            nd.bg = sf;
            nd.border = 1.0;
            nd.border_color = bd; // rests on its edge, like any card: no shadow
        }
        let c = if o.color.is_set() {
            self.color_of(o.color)
        } else {
            mo_accent(self)
        };
        let p = SpotPaint {
            hover: st.hover,
            mx: st.mx,
            my: st.my,
            c,
            beam: o.beam && !still(self),
            t: (self.time % 10000.0) as f32,
        };
        self.node(n).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            paint_spot_over(ui, k, &p)
        })); // the lit edge, above the content
        self.node(n).flags |= NF_PAINT_AFTER;
        if p.beam || st.hover > 0.01 {
            self.animating = true;
        }
        self.open(n);
        // the light itself, under the content (absolute children paint first)
        let over = self.absolute(
            0,
            0.0,
            0.0,
            if pr.w > 0.0 { pr.w } else { 0.0 },
            if pr.h > 0.0 { pr.h } else { 0.0 },
        );
        self.node(over).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            paint_spot_under(ui, k, &p)
        }));
        self.last_id = id;
    }

    pub fn spotlight_end(&mut self) {
        self.close();
    }
}

// ---------------------------------------------------------------------------
// Loaders
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LoaderStyle {
    #[default]
    Dots = 0,
    Bars,
    Pulse,
    Orbit,
    Grid,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LoaderOpts {
    pub style: LoaderStyle,
    pub size: f32,
    pub color: Color,
}

fn paint_loader(ui: &mut Ctx, n: usize, style: LoaderStyle, t: f32, pc: Color) {
    let r = ui.nodes[n].rect;
    let s = fmin(
        r.w,
        r.h * if style == LoaderStyle::Dots { 2.0 } else { 1.0 },
    );
    let c = vec2(r.x + r.w * 0.5, r.y + r.h * 0.5);
    match style {
        LoaderStyle::Dots => {
            let rad = s * 0.1;
            let sp = s * 0.3;
            for k in 0..3 {
                let ph = t * 2.0 * PI * 1.2 - k as f32 * 0.7;
                let b = fmax(0.0, ph.sin());
                let mut col = pc;
                col.a = (col.a as f32 * (0.45 + 0.55 * b)) as u8;
                ui.draw_circle(
                    vec2(c.x + (k - 1) as f32 * sp, c.y + rad - b * s * 0.16),
                    rad,
                    col,
                );
            }
        }
        LoaderStyle::Bars => {
            let bw = s * 0.12;
            let gap = s * 0.1;
            for k in 0..4 {
                let ph = t * 2.0 * PI * 1.1 - k as f32 * 0.9;
                let h = s * (0.32 + 0.5 * (0.5 + 0.5 * ph.sin()));
                let x = c.x - (4.0 * bw + 3.0 * gap) * 0.5 + k as f32 * (bw + gap);
                ui.draw_rect(rect(x, c.y - h * 0.5, bw, h), corners(bw * 0.5), pc);
            }
        }
        LoaderStyle::Pulse => {
            for k in 0..2 {
                let ph = (t * 0.9 + k as f32 * 0.5) % 1.0;
                let rr = s * 0.5 * ease_out(ph);
                let mut col = pc;
                col.a = (col.a as f32 * (1.0 - ph) * 0.9) as u8;
                ui.draw_arc(c, fmax(1.0, rr), 0.0, 2.0 * PI, 2.0, col);
            }
            ui.draw_circle(c, s * 0.12, pc);
        }
        LoaderStyle::Orbit => {
            let rr = s * 0.36;
            ui.draw_arc(c, rr, 0.0, 2.0 * PI, 1.5, alpha(pc, 0.15));
            let a0 = t * 2.0 * PI * 0.9;
            for k in 0..7 {
                let a = a0 - k as f32 * 0.22;
                let mut col = pc;
                col.a = (col.a as f32 * (1.0 - k as f32 / 7.0)) as u8;
                ui.draw_circle(
                    vec2(c.x + a.cos() * rr, c.y + a.sin() * rr),
                    s * 0.075 * (1.0 - k as f32 * 0.08),
                    col,
                );
            }
        }
        LoaderStyle::Grid => {
            let cell = s * 0.24;
            let gap = s * 0.1;
            let x0 = c.x - (3.0 * cell + 2.0 * gap) * 0.5;
            let y0 = c.y - (3.0 * cell + 2.0 * gap) * 0.5;
            for i in 0..3 {
                for j in 0..3 {
                    let ph = t * 2.0 * PI - (i + j) as f32 * 0.55;
                    let k = 0.5 + 0.5 * ph.sin();
                    let sz = cell * (0.55 + 0.45 * k);
                    let mut col = pc;
                    col.a = (col.a as f32 * (0.3 + 0.7 * k)) as u8;
                    ui.draw_rect(
                        rect(
                            x0 + j as f32 * (cell + gap) + (cell - sz) * 0.5,
                            y0 + i as f32 * (cell + gap) + (cell - sz) * 0.5,
                            sz,
                            sz,
                        ),
                        corners(sz * 0.25),
                        col,
                    );
                }
            }
        }
    }
}

impl Ctx {
    pub fn loader(&mut self, o: LoaderOpts) {
        let s = if o.size > 0.0 { o.size } else { 24.0 };
        let h = if o.style == LoaderStyle::Dots {
            s * 0.5
        } else {
            s
        };
        let n = self.leaf(0, px(s), px(h));
        let t = (self.time % 1000.0) as f32;
        let c = if o.color.is_set() {
            self.color_of(o.color)
        } else {
            self.c(Token::TextSecondary)
        };
        let style = o.style;
        self.node(n).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            paint_loader(ui, k, style, t, c)
        }));
        self.node(n).self_align = Align::Center as u8;
        self.animating = true;
    }
}

// ---------------------------------------------------------------------------
// Dock
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
pub struct DockOpts {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub size: f32,
    pub magnify: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DockItemOpts {
    pub color: Color,
    pub running: bool,
    pub badge: i32,
}

#[derive(Clone, Copy, Default)]
struct DockBuild {
    id: Id,
    size: f32,
    mag: f32,
    hot: bool,
    k: i32,
    seps: i32,
}

thread_local! {
    static DOCKS: RefCell<Vec<DockBuild>> = const { RefCell::new(Vec::new()) };
}

fn dock_top() -> Option<DockBuild> {
    DOCKS.with(|d| d.borrow().last().copied())
}

#[derive(Default)]
struct DockCount {
    items: i32,
    seps: i32,
}

#[derive(Default)]
struct DockItemState {
    s: Spring,
    press: Spring,
    hover: f32,
}

struct DockPaint {
    icon: String,
    bg: Color,
    fg: Color,
    running: bool,
    badge: i32,
    hover: f32,
}

fn paint_dock_item(ui: &mut Ctx, n: usize, p: &DockPaint) {
    let r = ui.nodes[n].rect;
    let rad = r.w * 0.26;
    ui.draw_rect(r, corners(rad), p.bg);
    ui.draw_sheen(r, corners(rad), 0.9);
    if p.hover > 0.01 {
        ui.draw_rect(
            r,
            corners(rad),
            alpha(rgba(255, 255, 255, 255), 0.08 * p.hover),
        );
    }
    let is = r.w * 0.48;
    ui.draw_icon(&p.icon, r, is, p.fg);
    if p.running {
        let c = ui.c(Token::TextSecondary);
        ui.draw_circle(vec2(r.x + r.w * 0.5, r.y + r.h + 6.0), 2.0, c);
    }
    if p.badge > 0 {
        let s = if p.badge > 99 {
            "99+".to_string()
        } else {
            format!("{}", p.badge)
        };
        let fs = ui.fsz(11.0);
        let w = fmax(
            18.0,
            ui.text_width(FONT_MEDIUM, fs, s.as_bytes(), true) + 10.0,
        );
        let br = rect(r.x + r.w - w * 0.6, r.y - 5.0, w, 18.0);
        let (danger, sr) = (ui.c(Token::Danger), ui.c(Token::SurfaceRaised));
        ui.draw_rect_border(br, corners(9.0), danger, sr, 1.5);
        let fh = ui.font_line_height(FONT_MEDIUM, fs);
        let tw = ui.text_width(FONT_MEDIUM, fs, s.as_bytes(), true);
        ui.draw_text_line(
            FONT_MEDIUM,
            fs,
            br.x + (w - tw) * 0.5,
            br.y + (18.0 - fh) * 0.5,
            rgba(255, 255, 255, 255),
            s.as_bytes(),
            true,
        );
    }
}

impl Ctx {
    pub fn dock<R>(&mut self, id_str: &str, o: DockOpts, f: impl FnOnce(&mut Ctx) -> R) -> R {
        self.dock_begin(id_str, o);
        let r = f(self);
        self.dock_end();
        r
    }

    pub fn dock_begin(&mut self, id_str: &str, o: DockOpts) {
        let mut b = DockBuild {
            id: self.make_id(id_str),
            size: if o.size > 0.0 { o.size } else { 46.0 },
            mag: if o.magnify > 0.0 { o.magnify } else { 1.55 },
            ..Default::default()
        };
        // on a narrow screen the icons get smaller so the whole dock stays on it
        let dc = self.st::<DockCount>(b.id ^ 0xD0C5);
        if dc.items > 0 {
            let avail =
                self.vw - 16.0 - 16.0 - 8.0 * (dc.items + dc.seps - 1) as f32 - dc.seps as f32;
            let fit = (avail / dc.items as f32).floor();
            if fit < b.size {
                b.size = fmax(24.0, fit);
            }
        }
        let pr = self.prev_rect(b.id);
        let reach = b.size * (b.mag - 1.0) + 16.0;
        b.hot = pr.w > 0.0
            && self.mx >= pr.x - 8.0
            && self.mx < pr.x + pr.w + 8.0
            && self.my >= pr.y - reach
            && self.my < pr.y + pr.h + 4.0
            && self.mouse_inside;
        DOCKS.with(|d| d.borrow_mut().push(b));
        let n = self.node_new(b.id);
        let dark = self.mode == ThemeMode::Dark;
        let bg = alpha(self.c(Token::SurfaceRaised), if dark { 0.9 } else { 0.82 });
        let bc = if dark {
            self.c(Token::Border)
        } else {
            rgba(0, 0, 0, 20)
        };
        {
            let pt = self.tune(self.theme.pads.dock, o.padding, o.density);
            let nd = self.node(n);
            nd.dir = Dir::Row as u8;
            nd.align = Align::End as u8;
            nd.gap = 8.0;
            nd.pad = [8.0, 8.0, 12.0, 8.0];
            pt.apply(&mut nd.pad);
            nd.radius = corners(b.size * 0.5 + 4.0);
            nd.bg = bg;
            nd.border = 1.0;
            nd.border_color = bc;
            nd.elevation = Elevation::Floating;
            nd.elevation_alpha = 1.0;
            nd.self_align = Align::Center as u8;
            nd.h = px(b.size + 20.0);
        }
        self.open(n);
        self.push_id(id_str);
    }

    pub fn dock_item(&mut self, icon: &str, label: Option<&str>, o: DockItemOpts) -> bool {
        let b = match dock_top() {
            Some(b) => b,
            None => return false,
        };
        let k = DOCKS.with(|d| {
            let mut d = d.borrow_mut();
            let t = d.last_mut().unwrap();
            let k = t.k;
            t.k += 1;
            k
        });
        let iid = hash(&k.to_le_bytes(), b.id ^ 0xD0C);
        let r = self.interact(iid, IF_FOCUSABLE);
        let pr = self.prev_rect(iid);
        let st = self.st::<DockItemState>(iid);
        let mut target = 1.0f32;
        if b.hot && pr.w > 0.0 {
            let dist = (self.mx - (pr.x + pr.w * 0.5)) / (b.size * 2.4);
            if dist.abs() < 1.0 {
                target = 1.0 + (b.mag - 1.0) * (0.5 + 0.5 * (dist * PI).cos());
            }
        }
        if st.s.x <= 0.0 {
            st.s.x = 1.0;
        }
        self.spring(&mut st.s, target, (0.28, 0.0));
        self.spring(
            &mut st.press,
            if r.pressed { 0.9 } else { 1.0 },
            SPRING_SNAPPY,
        );
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        let sz = b.size * st.s.x;
        let n = self.leaf(iid, px(sz), px(sz));
        self.node(n).scale = st.press.x;
        let dark = self.mode == ThemeMode::Dark;
        let (bg, fg);
        if o.color.is_set() {
            bg = self.color_of(o.color);
            fg = rgba(255, 255, 255, 255);
        } else {
            bg = if dark {
                mix(self.c(Token::SurfaceRaised), self.c(Token::Foreground), 0.1)
            } else {
                self.c(Token::SurfaceMuted)
            };
            fg = self.c(Token::Foreground);
        }
        let p = DockPaint {
            icon: icon.to_string(),
            bg,
            fg,
            running: o.running,
            badge: o.badge,
            hover: st.hover,
        };
        self.node(n).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            paint_dock_item(ui, k, &p)
        }));
        self.mark_interactive(n, IF_FOCUSABLE);
        self.focus_ring(n, if r.focus_visible { 1.0 } else { 0.0 });
        self.last_id = iid;
        if let Some(l) = label {
            self.tooltip(l);
        }
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        if b.hot || (st.s.x - 1.0).abs() > 0.001 {
            self.animating = true;
        }
        r.clicked || r.keyboard_activate
    }

    pub fn dock_separator(&mut self) {
        let b = dock_top();
        let h = match b {
            Some(b) => b.size * 0.7,
            None => 30.0,
        };
        let n = self.leaf(0, px(1.0), px(h));
        let bc = self.c(Token::Border);
        self.node(n).bg = bc;
        self.node(n).self_align = Align::Center as u8;
        if b.is_some() {
            DOCKS.with(|d| d.borrow_mut().last_mut().unwrap().seps += 1);
        }
    }

    pub fn dock_end(&mut self) {
        let b = match DOCKS.with(|d| d.borrow().last().copied()) {
            Some(b) => b,
            None => return,
        };
        self.pop_id();
        self.close();
        let dc = self.st::<DockCount>(b.id ^ 0xD0C5);
        dc.items = b.k;
        dc.seps = b.seps;
        DOCKS.with(|d| d.borrow_mut().pop());
        self.last_id = b.id;
    }
}

// ---------------------------------------------------------------------------
// Tab bar
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
pub struct TabBarItem<'a> {
    pub icon: Option<&'a str>,
    pub label: Option<&'a str>,
    pub badge: i32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TabBarOpts {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub width: Size,
    pub labels_on_selected_only: bool,
}

#[derive(Default)]
struct TbState {
    x: Spring,
    w: Spring,
    init: bool,
}

impl Ctx {
    pub fn tab_bar(
        &mut self,
        id_str: &str,
        items: &[TabBarItem],
        selected: &mut i32,
        o: TabBarOpts,
    ) -> bool {
        let count = items.len() as i32;
        let id = self.make_id(id_str);
        let st = self.st::<TbState>(id);
        let mut sel = *selected;
        let mut changed = false;
        let n = self.node_new(id);
        let dark = self.mode == ThemeMode::Dark;
        let (rs, sr, bc) = (
            self.theme.radius_surface,
            self.c(Token::SurfaceRaised),
            if dark {
                self.c(Token::Border)
            } else {
                rgba(0, 0, 0, 18)
            },
        );
        {
            let pt = self.tune(self.theme.pads.tab_bar, o.padding, o.density);
            let nd = self.node(n);
            nd.dir = Dir::Row as u8;
            nd.pad = [6.0; 4];
            pt.apply(&mut nd.pad);
            nd.gap = 4.0;
            nd.w = if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            };
            nd.h = px(64.0);
            nd.radius = corners(rs);
            nd.bg = sr;
            nd.border = 1.0;
            nd.border_color = bc;
            nd.elevation = Elevation::Raised;
            nd.elevation_alpha = 1.0;
        }
        let pc = if self.accent == Accent::Neutral {
            alpha(self.c(Token::Foreground), if dark { 0.12 } else { 0.07 })
        } else {
            self.c(Token::AccentSubtle)
        };
        let pcell: Rc<Cell<(f32, f32)>> = Rc::new(Cell::new((0.0, 0.0)));
        let pc2 = pcell.clone();
        self.node(n).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let (px_, pw) = pc2.get();
            if pw <= 0.0 {
                return;
            }
            let r = ui.nodes[k].rect;
            ui.draw_rect(
                rect(px_, r.y + 6.0, pw, r.h - 12.0),
                corners((r.h - 12.0) * 0.5),
                pc,
            );
        }));
        self.open(n);
        self.push_id(id_str);
        for k in 0..count {
            let iid = hash(&k.to_le_bytes(), id ^ 0x7AB);
            let r = self.interact(iid, IF_FOCUSABLE);
            if (r.clicked || r.keyboard_activate) && sel != k {
                sel = k;
                changed = true;
            }
            if r.focused {
                if self.key_pressed(Key::Right) && k + 1 < count {
                    sel = k + 1;
                    changed = true;
                    self.focus = hash(&sel.to_le_bytes(), id ^ 0x7AB);
                }
                if self.key_pressed(Key::Left) && k > 0 {
                    sel = k - 1;
                    changed = true;
                    self.focus = hash(&sel.to_le_bytes(), id ^ 0x7AB);
                }
            }
            let on = k == sel;
            let hv = self.st::<[f32; 2]>(iid);
            self.tween(&mut hv[0], if on { 1.0 } else { 0.0 }, T_HOVER);
            self.tween(&mut hv[1], if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
            let it = self.node_new(iid);
            let rr = self.theme.radius_surface - 6.0;
            {
                let inn = self.node(it);
                inn.w = grow(1.0);
                inn.h = FILL;
                inn.dir = Dir::Column as u8;
                inn.align = Align::Center as u8;
                inn.justify = Justify::Center as u8;
                inn.gap = 3.0;
                inn.radius = corners(rr);
            }
            self.mark_interactive(it, IF_FOCUSABLE);
            if r.hovered {
                self.set_cursor(Cursor::Hand);
            }
            self.open(it);
            let fg = mix(
                mix(
                    self.c(Token::TextMuted),
                    self.c(Token::TextSecondary),
                    hv[1],
                ),
                mo_accent(self),
                hv[0],
            );
            let ic = self.node_new(0);
            {
                let n = self.node(ic);
                n.dir = Dir::Stack as u8;
                n.w = px(22.0);
                n.h = px(22.0);
                n.align = Align::Center as u8;
                n.justify = Justify::Center as u8;
                n.scale = 1.0 + 0.06 * hv[0];
            }
            self.open(ic);
            let item = items[k as usize];
            self.icon_node(item.icon.unwrap_or(crate::icons::CIRCLE), 20.0, fg);
            if item.badge > 0 {
                let bs = if item.badge > 9 {
                    "9+".to_string()
                } else {
                    format!("{}", item.badge)
                };
                let bd = self.absolute(0, 13.0, -4.0, 16.0, 16.0);
                let (dg, sr) = (self.c(Token::Danger), self.c(Token::SurfaceRaised));
                {
                    let bn = self.node(bd);
                    bn.radius = corners(8.0);
                    bn.bg = dg;
                    bn.border = 1.5;
                    bn.border_color = sr;
                    bn.dir = Dir::Stack as u8;
                    bn.align = Align::Center as u8;
                    bn.justify = Justify::Center as u8;
                }
                self.open(bd);
                let fs = self.fsz(10.0);
                let bt = self.text_node(
                    bs.as_bytes(),
                    FONT_MEDIUM,
                    fs,
                    rgba(255, 255, 255, 255),
                    false,
                );
                self.node(bt).line_height = 1.0;
                self.close();
            }
            self.close();
            if let Some(label) = item.label {
                if !o.labels_on_selected_only || on {
                    let fs = self.fsz(11.0);
                    let t = self.text_node(
                        label.as_bytes(),
                        if on { FONT_MEDIUM } else { FONT_BODY },
                        fs,
                        fg,
                        false,
                    );
                    self.node(t).line_height = 1.2;
                }
            }
            self.close();
            self.focus_ring(it, if r.focus_visible { 1.0 } else { 0.0 });
            if on {
                let ir = self.prev_rect(iid);
                if ir.w > 0.0 {
                    if !st.init {
                        st.x.x = ir.x;
                        st.w.x = ir.w;
                        st.init = true;
                    }
                    self.spring(&mut st.x, ir.x, SPRING_SMOOTH);
                    self.spring(&mut st.w, ir.w, SPRING_SMOOTH);
                    pcell.set((st.x.x, st.w.x));
                }
            }
        }
        self.pop_id();
        self.close();
        *selected = sel;
        self.last_id = id;
        changed
    }
}

// ---------------------------------------------------------------------------
// Control tile
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
pub struct TileOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub icon: Option<&'a str>,
    pub detail: Option<&'a str>,
    pub color: Color,
    pub width: Size,
    pub wide: bool,
}

#[derive(Default)]
struct TileState {
    on: f32,
    hover: f32,
    press: Spring,
    init: bool,
}

impl Ctx {
    pub fn control_tile(&mut self, label: &str, on: Option<&mut bool>, o: TileOpts) -> bool {
        let id = self.make_id(label);
        let r = self.interact(id, IF_FOCUSABLE);
        let mut changed = false;
        let mut on = on;
        if r.clicked || r.keyboard_activate {
            if let Some(v) = on.as_deref_mut() {
                *v = !*v;
                changed = true;
            }
        }
        let v = on.map(|v| *v).unwrap_or(false);
        let st = self.st::<TileState>(id);
        if !st.init {
            st.on = if v { 1.0 } else { 0.0 };
            st.press.x = 1.0;
            st.init = true;
        }
        self.tween(&mut st.on, if v { 1.0 } else { 0.0 }, T_STATE);
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        self.spring(
            &mut st.press,
            if r.pressed { PRESS } else { 1.0 },
            SPRING_SNAPPY,
        );
        let dark = self.mode == ThemeMode::Dark;
        let neutral = self.accent == Accent::Neutral;
        let (surface, fgc, muted) = (
            self.c(Token::Surface),
            self.c(Token::Foreground),
            self.c(Token::SurfaceMuted),
        );
        let off_bg = if dark {
            mix(surface, fgc, 0.08 + 0.04 * st.hover)
        } else {
            mix(muted, fgc, 0.035 * st.hover)
        };
        let on_bg = if o.color.is_set() {
            self.color_of(o.color)
        } else if neutral {
            self.c(Token::ControlOn)
        } else {
            self.c(Token::Accent)
        };
        let mut on_fg = if o.color.is_set() {
            rgba(255, 255, 255, 255)
        } else if neutral {
            self.c(Token::ControlGlyph)
        } else {
            self.c(Token::AccentForeground)
        };
        // a neutral tile in dark mode lights its icon, not the whole tile: a white slab glares on a dark page
        let lamp = dark && neutral && !o.color.is_set();
        let n = self.node_new(id);
        let rs = self.theme.radius_surface;
        let border_c = alpha(
            if dark {
                rgba(255, 255, 255, 255)
            } else {
                self.c(Token::Border)
            },
            if dark { 0.0 } else { 1.0 - st.on },
        );
        {
            let pt = self.tune(self.theme.pads.control_tile, o.padding, o.density);
            let nd = self.node(n);
            nd.dir = if o.wide {
                Dir::Row as u8
            } else {
                Dir::Column as u8
            };
            nd.align = if o.wide {
                Align::Center as u8
            } else {
                Align::Start as u8
            };
            nd.gap = if o.wide { 12.0 } else { 14.0 };
            nd.pad = [14.0; 4];
            pt.apply(&mut nd.pad);
            nd.w = if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            };
            nd.min_h = if o.wide { 64.0 } else { 112.0 };
            nd.radius = corners(rs);
        }
        let bg = if lamp {
            mix(off_bg, mix(surface, fgc, 0.15 + 0.03 * st.hover), st.on)
        } else {
            mix(off_bg, on_bg, st.on)
        };
        {
            let nd = self.node(n);
            nd.bg = bg;
            // off tiles in light mode keep a hairline so they do not melt into a white page
            nd.border = 1.0;
            nd.border_color = border_c;
        }
        if st.on > 0.01 && !lamp {
            self.set_sheen(n, Some(0.45 * st.on));
        }
        self.node(n).scale = st.press.x;
        self.mark_interactive(n, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(n);
        let ic = self.node_new(0);
        let icon_off = if dark {
            mix(surface, fgc, 0.14)
        } else {
            surface
        };
        let control_on = self.c(Token::ControlOn);
        let control_glyph = self.c(Token::ControlGlyph);
        {
            let icn = self.node(ic);
            icn.w = px(36.0);
            icn.h = px(36.0);
            icn.radius = corners(18.0);
            icn.dir = Dir::Stack as u8;
            icn.align = Align::Center as u8;
            icn.justify = Justify::Center as u8;
            icn.bg = mix(
                icon_off,
                if lamp { control_on } else { alpha(on_fg, 0.2) },
                st.on,
            );
        }
        self.open(ic);
        self.icon_node(
            o.icon.unwrap_or(crate::icons::ZAP),
            18.0,
            mix(fgc, if lamp { control_glyph } else { on_fg }, st.on),
        );
        if lamp {
            on_fg = fgc; // the label keeps its usual ink
        }
        self.close();
        let col = self.node_new(0);
        self.node(col).gap = 1.0;
        self.open(col);
        let fs = self.fsz(self.theme.text_sm);
        let dl = display_len(label);
        let t = self.text_node(
            &label.as_bytes()[..dl],
            FONT_MEDIUM,
            fs,
            mix(fgc, on_fg, st.on),
            false,
        );
        self.node(t).line_height = 1.3;
        let det = o.detail.unwrap_or(if v { "On" } else { "Off" });
        let fx = self.fsz(self.theme.text_xs);
        let ts = self.c(Token::TextSecondary);
        let dt = self.text_node(
            det.as_bytes(),
            FONT_BODY,
            fx,
            mix(ts, alpha(on_fg, 0.75), st.on),
            false,
        );
        self.node(dt).line_height = 1.3;
        self.close();
        self.close();
        self.focus_ring(n, if r.focus_visible { 1.0 } else { 0.0 });
        self.last_id = id;
        changed
    }
}

// ---------------------------------------------------------------------------
// Waveform
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
pub struct WaveformOpts {
    pub width: Size,
    pub height: f32,
    pub bar: f32,
    pub gap: f32,
    pub color: Color,
}

#[derive(Default)]
struct Wf2State {
    intro: Spring,
    dragging: bool,
}

struct Wf2Paint {
    peaks: Vec<f32>,
    progress: f32,
    hover_x: f32,
    bar: f32,
    gap: f32,
    played: Color,
    rest: Color,
    ghost: Color,
    intro: f32,
    has_progress: bool,
}

fn paint_waveform(ui: &mut Ctx, n: usize, p: &Wf2Paint) {
    let r = ui.nodes[n].rect;
    let count = p.peaks.len() as i32;
    let nb = ((r.w + p.gap) / (p.bar + p.gap)).floor() as i32;
    if nb <= 0 || count <= 0 {
        return;
    }
    let used = nb as f32 * (p.bar + p.gap) - p.gap;
    let x0 = r.x + (r.w - used) * 0.5;
    for k in 0..nb {
        let a = k * count / nb;
        let b = (a + 1).max((k + 1) * count / nb);
        let mut v = 0.0f32;
        let mut i = a;
        while i < b && i < count {
            v = fmax(v, p.peaks[i as usize]);
            i += 1;
        }
        let e = clampf(p.intro * 1.8 - k as f32 / nb as f32 * 0.8, 0.0, 1.0);
        let h = fmax(p.bar, r.h * clampf(v, 0.0, 1.0) * e);
        let x = x0 + k as f32 * (p.bar + p.gap);
        let mid = x + p.bar * 0.5;
        let mut c = p.rest;
        if p.has_progress && mid <= r.x + r.w * p.progress {
            c = p.played;
        } else if p.hover_x >= 0.0 && mid <= p.hover_x {
            c = p.ghost;
        }
        ui.draw_rect(
            rect(x, r.y + (r.h - h) * 0.5, p.bar, h),
            corners(p.bar * 0.5),
            c,
        );
    }
}

impl Ctx {
    pub fn waveform(
        &mut self,
        id_str: &str,
        peaks: &[f32],
        progress: Option<&mut f32>,
        o: WaveformOpts,
    ) -> bool {
        let id = self.make_id(id_str);
        let has = progress.is_some();
        let r = self.interact(id, if has { IF_DRAG | IF_FOCUSABLE } else { 0 });
        let pr = self.prev_rect(id);
        let st = self.st::<Wf2State>(id);
        self.spring(&mut st.intro, 1.0, (0.8, 0.0));
        let mut changed = false;
        let mut progress = progress;
        if let Some(prog) = progress.as_deref_mut() {
            if pr.w > 0.0 {
                if r.hovered && self.mpressed[0] {
                    st.dragging = true;
                }
                if !self.mdown[0] {
                    st.dragging = false;
                }
                if st.dragging {
                    let v = clampf((self.mx - pr.x) / pr.w, 0.0, 1.0);
                    if v != *prog {
                        *prog = v;
                        changed = true;
                    }
                    self.active = id;
                }
                if r.focused {
                    let step = 0.05f32;
                    if self.key_pressed(Key::Right) {
                        *prog = clampf(*prog + step, 0.0, 1.0);
                        changed = true;
                    }
                    if self.key_pressed(Key::Left) {
                        *prog = clampf(*prog - step, 0.0, 1.0);
                        changed = true;
                    }
                }
                if r.hovered || st.dragging {
                    self.set_cursor(Cursor::Hand);
                }
            }
        }
        let h = if o.height > 0.0 { o.height } else { 40.0 };
        let n = self.leaf(
            id,
            if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            },
            px(h),
        );
        let played = if o.color.is_set() {
            self.color_of(o.color)
        } else {
            mo_accent(self)
        };
        let rest = if has {
            self.c(Token::BorderStrong)
        } else if o.color.is_set() {
            self.color_of(o.color)
        } else {
            self.c(Token::TextMuted)
        };
        let p = Wf2Paint {
            peaks: peaks.to_vec(),
            bar: if o.bar > 0.0 { o.bar } else { 3.0 },
            gap: if o.gap > 0.0 { o.gap } else { 2.0 },
            has_progress: has,
            progress: progress
                .as_deref()
                .map(|v| clampf(*v, 0.0, 1.0))
                .unwrap_or(0.0),
            hover_x: if has && r.hovered && !st.dragging {
                self.mx
            } else {
                -1.0
            },
            played,
            rest,
            ghost: mix(rest, played, 0.45),
            intro: st.intro.x,
        };
        self.node(n).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            paint_waveform(ui, k, &p)
        }));
        if has {
            self.mark_interactive(n, IF_DRAG | IF_FOCUSABLE);
            self.focus_ring(n, if r.focus_visible { 1.0 } else { 0.0 });
        }
        self.last_id = id;
        changed
    }
}

// ---------------------------------------------------------------------------
// Now playing
// ---------------------------------------------------------------------------

pub const PLAYER_TOGGLE: i32 = 1;
pub const PLAYER_PREV: i32 = 2;
pub const PLAYER_NEXT: i32 = 4;
pub const PLAYER_SEEK: i32 = 8;

#[derive(Clone, Copy, Debug, Default)]
pub struct NowPlaying<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    /// 0 = no artwork
    pub art: Texture,
    pub art_color: Color,
    pub position: f32,
    pub duration: f32,
    pub playing: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NowPlayingOpts {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub width: Size,
    pub compact: bool,
}

fn mmss(mut s: f32) -> String {
    if !(s >= 0.0) {
        s = 0.0;
    }
    let t = s as i32;
    format!("{}:{:02}", t / 60, t % 60)
}

#[derive(Default)]
struct NpState {
    dragging: bool,
    hover: f32,
    drag_pos: f32,
    press: Spring,
}

impl Ctx {
    pub fn now_playing(&mut self, id_str: &str, np: &mut NowPlaying, o: NowPlayingOpts) -> i32 {
        let mut result = 0;
        let id = self.make_id(id_str);
        let sid = id ^ 0x5C8B;
        let pid = id ^ 0x91A7;
        let st = self.st::<NpState>(id);
        // scrubber input
        let sr = self.interact(sid, IF_DRAG);
        let srr = self.prev_rect(sid);
        if sr.hovered && self.mpressed[0] {
            st.dragging = true;
        }
        if st.dragging {
            if self.mdown[0] && srr.w > 0.0 {
                st.drag_pos = clampf((self.mx - srr.x) / srr.w, 0.0, 1.0) * np.duration;
                self.active = sid;
            } else {
                st.dragging = false;
                np.position = st.drag_pos;
                result |= PLAYER_SEEK;
            }
        }
        self.tween(
            &mut st.hover,
            if sr.hovered || st.dragging { 1.0 } else { 0.0 },
            T_HOVER,
        );
        if sr.hovered || st.dragging {
            self.set_cursor(Cursor::Hand);
        }
        let pos = if st.dragging {
            st.drag_pos
        } else {
            np.position
        };
        let frac = if np.duration > 0.0 {
            clampf(pos / np.duration, 0.0, 1.0)
        } else {
            0.0
        };
        let compact = o.compact;
        let art = if compact { 44.0 } else { 64.0 };
        let root = self.node_new(id);
        let (rp, sf, bc) = (
            self.theme.radius_panel,
            self.c(Token::Surface),
            self.c(Token::Border),
        );
        {
            let pt = self.tune(self.theme.pads.now_playing, o.padding, o.density);
            let rn = self.node(root);
            rn.dir = Dir::Column as u8;
            rn.gap = 14.0;
            rn.pad = [if compact { 10.0 } else { 16.0 }; 4];
            pt.apply(&mut rn.pad);
        }
        self.soft_width(root, o.width, if compact { 340.0 } else { 360.0 });
        {
            let rn = self.node(root);
            rn.radius = corners(rp);
            rn.bg = sf;
            rn.border = 1.0;
            rn.border_color = bc;
            rn.elevation = Elevation::Resting;
            rn.elevation_alpha = 1.0;
        }
        self.open(root);
        self.push_id(id_str);
        let top = self.node_new(0);
        {
            let t = self.node(top);
            t.dir = Dir::Row as u8;
            t.gap = 12.0;
            t.align = Align::Center as u8;
            t.w = FILL;
        }
        self.open(top);
        let an = self.leaf(0, px(art), px(art));
        let abg = if np.art_color.is_set() {
            self.color_of(np.art_color)
        } else {
            self.c(Token::SurfaceMuted)
        };
        {
            let ann = self.node(an);
            ann.radius = corners(art * 0.2);
            ann.bg = abg;
        }
        if np.art == 0 {
            // no artwork: a lit tile in its color with a note
            self.node(an).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let (r, rad) = (ui.nodes[k].rect, ui.nodes[k].radius);
                ui.draw_rect(r, rad, abg); // a flat placeholder, not a glossy tile
                ui.draw_icon(
                    crate::icons::MUSIC,
                    r,
                    r.w * 0.4,
                    alpha(rgba(255, 255, 255, 255), 0.85),
                );
            }));
        } else {
            let tex = np.art;
            self.node(an).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let (r, rad) = (ui.nodes[k].rect, ui.nodes[k].radius);
                ui.draw_image(
                    tex,
                    r,
                    rect(0.0, 0.0, 1.0, 1.0),
                    rad,
                    rgba(255, 255, 255, 255),
                );
            }));
        }
        let tc = self.node_new(0);
        {
            let t = self.node(tc);
            t.w = FILL;
            t.gap = 2.0;
        }
        self.open(tc);
        let fs = self.fsz(self.theme.text_sm + 0.5);
        let fg = self.c(Token::Foreground);
        let tt = self.text_node(np.title.as_bytes(), FONT_MEDIUM, fs, fg, false);
        self.node(tt).w = FILL;
        self.node(tt).line_height = 1.3;
        let fs = self.fsz(self.theme.text_xs + 0.5);
        let ts = self.c(Token::TextSecondary);
        let at = self.text_node(np.artist.as_bytes(), FONT_BODY, fs, ts, false);
        self.node(at).w = FILL;
        self.node(at).line_height = 1.3;
        self.close();
        let mut bo = ButtonOpts {
            variant: ButtonVariant::Ghost,
            size: ControlSize::Sm,
            ..Default::default()
        };
        if !compact {
            bo.tooltip = Some("Previous");
            if self.icon_button(crate::icons::SKIP_BACK, bo) {
                result |= PLAYER_PREV;
            }
        }
        // play / pause
        let pr = self.interact(pid, IF_FOCUSABLE);
        self.spring(
            &mut st.press,
            if pr.pressed { 0.9 } else { 1.0 },
            SPRING_SNAPPY,
        );
        if pr.clicked || pr.keyboard_activate {
            np.playing = !np.playing;
            result |= PLAYER_TOGGLE;
        }
        let pb = if compact { 36.0 } else { 40.0 };
        let pn = self.node_new(pid);
        let (fgc, bgc) = (self.c(Token::Foreground), self.c(Token::Background));
        {
            let pnn = self.node(pn);
            pnn.w = px(pb);
            pnn.h = px(pb);
            pnn.radius = corners(pb * 0.5);
            pnn.dir = Dir::Stack as u8;
            pnn.align = Align::Center as u8;
            pnn.justify = Justify::Center as u8;
            pnn.bg = mix(fgc, bgc, if pr.hovered { 0.12 } else { 0.0 });
            pnn.elevation = Elevation::Resting;
            pnn.elevation_alpha = 1.0;
            pnn.scale = st.press.x;
        }
        self.set_sheen(pn, None);
        self.mark_interactive(pn, IF_FOCUSABLE);
        if pr.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(pn);
        self.icon_swap(
            pid ^ 0x1,
            if np.playing {
                crate::icons::PAUSE
            } else {
                crate::icons::PLAY
            },
            18.0,
            bgc,
        );
        self.close();
        self.focus_ring(pn, if pr.focus_visible { 1.0 } else { 0.0 });
        bo.tooltip = Some("Next");
        if self.icon_button(crate::icons::SKIP_FORWARD, bo) {
            result |= PLAYER_NEXT;
        }
        self.close();
        // scrubber with times
        let sc = self.node_new(0);
        {
            let s = self.node(sc);
            s.dir = Dir::Row as u8;
            s.gap = 10.0;
            s.align = Align::Center as u8;
            s.w = FILL;
        }
        self.open(sc);
        let fx = self.fsz(self.theme.text_xs);
        let muted = self.c(Token::TextMuted);
        let t0 = self.text_node(mmss(pos).as_bytes(), FONT_BODY, fx, muted, false);
        self.node(t0).flags |= NF_TABULAR;
        self.node(t0).line_height = 1.2;
        let bar = self.leaf(sid, FILL, px(14.0));
        let (hover, ctrack, fgc) = (
            st.hover,
            self.c(Token::ControlTrack),
            self.c(Token::Foreground),
        );
        self.node(bar).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let r = ui.nodes[k].rect;
            let th = 4.0 + 2.0 * hover;
            let y = r.y + (r.h - th) * 0.5;
            ui.draw_rect(rect(r.x, y, r.w, th), corners(th * 0.5), ctrack);
            ui.draw_rect(
                rect(r.x, y, fmax(th, r.w * frac), th),
                corners(th * 0.5),
                fgc,
            );
            if hover > 0.01 {
                let c = vec2(r.x + r.w * frac, r.y + r.h * 0.5);
                ui.draw_circle(c, 6.5 * hover, fgc);
            }
        }));
        self.mark_interactive(bar, IF_DRAG);
        let t1 = self.text_node(
            format!("-{}", mmss(np.duration - pos)).as_bytes(),
            FONT_BODY,
            fx,
            muted,
            false,
        );
        self.node(t1).flags |= NF_TABULAR;
        self.node(t1).line_height = 1.2;
        self.close();
        self.pop_id();
        self.close();
        self.last_id = id;
        result
    }
}
