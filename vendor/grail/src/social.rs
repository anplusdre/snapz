//! Conversation: chat bubbles, typing indicator, comments and presence.
use crate::ctx::*;
use crate::layout::*;
use crate::theme::{alpha, mix};
use crate::*;
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default)]
pub struct ChatOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    /// right aligned, accent bubble
    pub mine: bool,
    /// name above the first bubble of a group
    pub author: Option<&'a str>,
    pub time: Option<&'a str>,
    /// under your own last message, e.g. "Read"
    pub status: Option<&'a str>,
    /// continues the previous message
    pub grouped: bool,
    /// shows the avatar (others) and status (mine)
    pub last_in_group: bool,
    pub avatar: Texture,
    /// bubble corner radius; 0 = the default rounded (pill-like) bubble
    pub radius: f32,
    /// with `mine`: a quiet bubble in the neutral bubble surface with foreground text, not the accent
    pub muted: bool,
    /// a muted icon before the text, inside the bubble (e.g. `icons::CIRCLE_USER`)
    pub icon: Option<&'a str>,
    /// widest bubble column in px; 0 = 480
    pub max_width: f32,
    /// widest bubble column as a fraction of the row's width (0.8 = 80 %), from last frame's layout;
    /// 0 = use `max_width`. When both are set the smaller wins.
    pub max_frac: f32,
    /// bubble fill (e.g. `Color::SURFACE_MUTED` or an exact colour); unset = the accent (mine) or the neutral bubble
    pub bg: Color,
}

pub const COMMENT_LIKE: i32 = 1;
pub const COMMENT_REPLY: i32 = 2;

#[derive(Default)]
pub struct CommentOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub time: Option<&'a str>,
    pub depth: i32,
    pub likes: Option<&'a mut i32>,
    pub liked: Option<&'a mut bool>,
    pub edited: bool,
    pub badge: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PresenceUser<'a> {
    pub name: &'a str,
    pub color: Color,
    pub avatar: Texture,
    pub idle: bool,
}

#[derive(Default)]
struct PresState {
    spread: Spring,
}

#[derive(Default)]
struct ThreadRail {
    bottom: [Cell<f32>; 8],
}

impl Ctx {
    fn social_accent_bg(&self) -> Color {
        if self.accent == Accent::Neutral {
            self.c(Token::ControlOn)
        } else {
            self.c(Token::Accent)
        }
    }
    fn social_accent_text(&self) -> Color {
        if self.accent == Accent::Neutral {
            self.c(Token::ControlGlyph)
        } else {
            self.c(Token::AccentForeground)
        }
    }
    fn bubble_bg(&self) -> Color {
        if self.mode == ThemeMode::Dark {
            mix(self.c(Token::Surface), self.c(Token::Foreground), 0.08)
        } else {
            self.c(Token::SurfaceMuted)
        }
    }

    // ---- chat ----

    pub fn chat_message(&mut self, text: &str, o: ChatOpts) {
        let row_id = self.chat_open(text, o, false);
        let fs = self.fsz(self.theme.text_body);
        let tc = if o.mine && !o.muted {
            self.social_accent_text()
        } else {
            self.c(Token::Foreground)
        };
        let t = self.text_node(text.as_bytes(), FONT_BODY, fs, tc, true);
        self.node(t).line_height = 1.45;
        self.chat_close(o, row_id);
    }

    /// A chat message whose bubble holds what you build next (markdown, buttons), closed by `chat_message_end` with
    /// the same `o`. `key` stands for the text in `chat_message` (the ease-in state is keyed by it): keep it stable
    /// and distinct per message. The bubble (and its column) fill the message row up to `max_width` / `max_frac`, and
    /// what is built inside is a column (gap 8) as wide as the bubble's inside.
    pub fn chat_message_begin(&mut self, key: &str, o: ChatOpts) {
        let row_id = self.chat_open(key, o, true);
        let inner = self.node_new(0);
        {
            let n = self.node(inner);
            n.gap = 8.0;
            n.w = FILL;
        }
        self.open(inner);
        self.chat_rows.push(row_id);
    }

    /// Ends `chat_message_begin`; `o` as given there.
    pub fn chat_message_end(&mut self, o: ChatOpts) {
        let Some(row_id) = self.chat_rows.pop() else {
            return;
        };
        self.close();
        self.chat_close(o, row_id);
    }

    /// The message's row, column and header, its bubble open (with the icon in it when set). Its row's id.
    fn chat_open(&mut self, text: &str, o: ChatOpts, fill: bool) -> Id {
        // new messages ease in
        let mid = self.position_id(hash_str(text, 0xC4A7));
        let inn = self.st::<[f32; 2]>(mid);
        if inn[1] == 0.0 {
            inn[1] = 1.0;
            inn[0] = if self.frame <= 2 { 1.0 } else { 0.0 };
        }
        self.tween(&mut inn[0], 1.0, 0.22);
        let row_id = mid ^ 0x40C0;
        let row_w = if self.has_prev_rect(row_id) {
            self.prev_rect(row_id).w
        } else {
            0.0
        };
        let row = self.node_new(row_id);
        {
            let pt = self.tune(self.theme.pads.chat_message, o.padding, o.density);
            let rn = self.node(row);
            rn.dir = Dir::Row as u8;
            rn.gap = 8.0;
            rn.align = Align::End as u8;
            rn.w = FILL;
            rn.self_align = Align::Stretch as u8;
            rn.justify = if o.mine {
                Justify::End as u8
            } else {
                Justify::Start as u8
            };
            rn.pad[0] = if o.grouped { 2.0 } else { 10.0 };
            pt.apply(&mut rn.pad);
            rn.opacity = fmax(0.001, inn[0]);
            rn.ty = (1.0 - inn[0]) * 8.0;
        }
        self.open(row);
        if !o.mine {
            if o.last_in_group {
                self.avatar(
                    o.author.unwrap_or("?"),
                    AvatarOpts {
                        size: 28.0,
                        image: o.avatar,
                        ..Default::default()
                    },
                );
            } else {
                self.gap(28.0);
            }
        }
        let col = self.node_new(0);
        {
            let cn = self.node(col);
            cn.gap = 3.0;
            cn.align = if o.mine {
                Align::End as u8
            } else {
                Align::Start as u8
            };
            cn.max_w = chat_max_w(o.max_width, o.max_frac, row_w);
            if fill {
                cn.w = FILL;
            }
        }
        self.open(col);
        if !o.grouped && (o.author.is_some() || o.time.is_some()) && !o.mine {
            let head = self.node_new(0);
            {
                let pt = self.tune(self.theme.pads.chat_message_header, Pad::NONE, None);
                let h = self.node(head);
                h.dir = Dir::Row as u8;
                h.gap = 6.0;
                h.pad[3] = 4.0;
                pt.apply(&mut h.pad);
            }
            self.open(head);
            let xs = self.fsz(self.theme.text_xs);
            if let Some(a) = o.author {
                let c = self.c(Token::TextSecondary);
                let n = self.text_node(a.as_bytes(), FONT_MEDIUM, xs, c, false);
                self.node(n).line_height = 1.3;
            }
            if let Some(t) = o.time {
                let c = self.c(Token::TextMuted);
                let n = self.text_node(t.as_bytes(), FONT_BODY, xs, c, false);
                self.node(n).line_height = 1.3;
            }
            self.close();
        }
        let bubble = self.node_new(0);
        let (big, small) = if o.radius > 0.0 {
            (o.radius, fmin(o.radius, 6.0))
        } else {
            (18.0f32, 6.0f32)
        };
        let bg = if o.bg.is_set() {
            self.color_of(o.bg)
        } else if o.mine && !o.muted {
            self.social_accent_bg()
        } else {
            self.bubble_bg()
        };
        {
            let pt = self.tune(self.theme.pads.chat_bubble, Pad::NONE, None);
            let bn = self.node(bubble);
            bn.pad[0] = 8.0;
            bn.pad[2] = 8.0;
            bn.pad[1] = 13.0;
            bn.pad[3] = 13.0;
            pt.apply(&mut bn.pad);
            bn.radius = if o.mine {
                Corners {
                    tl: big,
                    tr: if o.grouped { small } else { big },
                    br: if o.last_in_group { big } else { small },
                    bl: big,
                }
            } else {
                Corners {
                    tl: if o.grouped { small } else { big },
                    tr: big,
                    br: big,
                    bl: if o.last_in_group { big } else { small },
                }
            };
            bn.bg = bg;
            if fill {
                bn.w = FILL;
                bn.self_align = Align::Stretch as u8;
            }
            if o.icon.is_some() {
                bn.dir = Dir::Row as u8;
                bn.gap = 8.0;
                bn.align = Align::Start as u8;
            }
        }
        self.open(bubble);
        let fs = self.fsz(self.theme.text_body);
        if let Some(ic) = o.icon {
            // centred on the first line
            let mc = self.c(Token::TextMuted);
            let holder = self.node_new(0);
            self.node(holder).pad[0] = ((fs * 1.45 - 14.0) * 0.5).max(0.0);
            self.open(holder);
            self.icon_node(ic, 14.0, mc);
            self.close();
        }
        row_id
    }

    /// Closes the bubble opened by `chat_open`, then the status line and the message.
    fn chat_close(&mut self, o: ChatOpts, row_id: Id) {
        self.close();
        if let (true, Some(status)) = (o.mine, o.status) {
            if o.last_in_group || !o.grouped {
                let st = self.node_new(0);
                {
                    let pt = self.tune(self.theme.pads.chat_stamp, Pad::NONE, None);
                    let s = self.node(st);
                    s.dir = Dir::Row as u8;
                    s.gap = 4.0;
                    s.align = Align::Center as u8;
                    s.pad[1] = 4.0;
                    pt.apply(&mut s.pad);
                }
                self.open(st);
                let ec = self.edge_on();
                self.icon_node(icons::CHECK_CHECK, 12.0, ec);
                let label = match o.time {
                    Some(t) => format!("{} {}", status, t),
                    None => status.to_string(),
                };
                let xs = self.fsz(self.theme.text_xs);
                let c = self.c(Token::TextMuted);
                let s = self.text_node(label.as_bytes(), FONT_BODY, xs, c, false);
                self.node(s).line_height = 1.3;
                self.close();
            }
        }
        self.close();
        self.close();
        self.last_id = row_id; // the message's full-width row: `ui.last_rect()` after the call
    }

    pub fn chat_divider(&mut self, label: &str) {
        let row = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.chat_divider, Pad::NONE, None);
            let r = self.node(row);
            r.dir = Dir::Row as u8;
            r.gap = 12.0;
            r.align = Align::Center as u8;
            r.w = FILL;
            r.pad[0] = 14.0;
            r.pad[2] = 6.0;
            pt.apply(&mut r.pad);
        }
        self.open(row);
        let bc = self.c(Token::Border);
        let l = self.leaf(0, FILL, px(1.0));
        self.node(l).bg = bc;
        let xs = self.fsz(self.theme.text_xs);
        let mc = self.c(Token::TextMuted);
        let t = self.text_node(label.as_bytes(), FONT_MEDIUM, xs, mc, false);
        self.node(t).line_height = 1.2;
        let r = self.leaf(0, FILL, px(1.0));
        self.node(r).bg = bc;
        self.close();
    }

    pub fn typing_indicator(&mut self, name: Option<&str>) {
        let row = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.typing_row, Pad::NONE, None);
            let r = self.node(row);
            r.dir = Dir::Row as u8;
            r.gap = 8.0;
            r.align = Align::End as u8;
            r.pad[0] = 8.0;
            pt.apply(&mut r.pad);
        }
        self.open(row);
        self.avatar(
            name.unwrap_or("?"),
            AvatarOpts {
                size: 28.0,
                ..Default::default()
            },
        );
        let bubble = self.node_new(0);
        let bg = self.bubble_bg();
        {
            let pt = self.tune(self.theme.pads.typing_bubble, Pad::NONE, None);
            let bn = self.node(bubble);
            bn.pad[0] = 13.0;
            bn.pad[2] = 13.0;
            bn.pad[1] = 14.0;
            bn.pad[3] = 14.0;
            pt.apply(&mut bn.pad);
            bn.radius = Corners {
                tl: 18.0,
                tr: 18.0,
                br: 18.0,
                bl: 6.0,
            };
            bn.bg = bg;
        }
        self.open(bubble);
        let dots = self.leaf(0, px(28.0), px(12.0));
        let time = self.time;
        let c = self.c(Token::TextSecondary);
        self.node(dots).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let r = ui.nodes[k].rect;
            for k in 0..3 {
                let ph = time as f32 * 7.0 - k as f32 * 0.7;
                let b = 0.5 + 0.5 * ph.sin();
                let y = r.y + r.h * 0.5 - b * 3.0;
                ui.draw_circle(
                    vec2(r.x + 5.0 + k as f32 * 9.0, y),
                    3.0,
                    alpha(c, 0.45 + 0.55 * b),
                );
            }
        }));
        self.close();
        if let Some(name) = name {
            let xs = self.fsz(self.theme.text_xs);
            let mc = self.c(Token::TextMuted);
            let t = self.text_node(
                format!("{} is typing", name).as_bytes(),
                FONT_BODY,
                xs,
                mc,
                false,
            );
            let n = self.node(t);
            n.line_height = 1.3;
            n.self_align = Align::Center as u8;
        }
        self.close();
        self.animating = true;
    }

    // ---- comments ----

    /// A comment with replies; depth indents replies under a connector line.
    /// Returns COMMENT_LIKE / COMMENT_REPLY flags for what was clicked.
    pub fn comment(&mut self, id_str: &str, author: &str, text: &str, mut o: CommentOpts) -> i32 {
        let mut result = 0;
        let indent = 44.0 * (o.depth.max(0) as f32);
        let av = if o.depth > 0 { 28.0f32 } else { 34.0 };
        self.push_id(id_str);
        let row = self.node_new(0);
        let bc = self.c(Token::Border);
        let depth = o.depth.max(0);
        let parent_indent = fmax(0.0, indent - 44.0);
        let parent_av = if o.depth > 1 { 28.0f32 } else { 34.0 };
        let rail: &'static ThreadRail = self.st::<ThreadRail>(0x7EAD5EED);
        {
            let pt = self.tune(self.theme.pads.comment, o.padding, o.density);
            let rn = self.node(row);
            rn.dir = Dir::Row as u8;
            rn.gap = 12.0;
            rn.align = Align::Start as u8;
            rn.w = FILL;
            rn.pad[3] = indent;
            rn.pad[0] = 6.0;
            rn.pad[2] = 6.0;
            pt.apply(&mut rn.pad);
            rn.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let r = ui.nodes[k].rect;
                let ay = r.y + 6.0;
                let mid = ay + av * 0.5;
                if depth > 0 && depth < 8 {
                    // down from the parent's avatar, then a soft elbow into this reply's avatar
                    let x = r.x + parent_indent + parent_av * 0.5 - 0.75;
                    let top = fmin(rail.bottom[(depth - 1) as usize].get() + 6.0, mid - 8.0);
                    let end = r.x + indent - 6.0;
                    ui.draw_rect(rect(x, top, 1.5, mid - 8.0 - top), corners(0.75), bc);
                    ui.draw_arc(
                        vec2(x + 8.75, mid - 8.0),
                        8.0,
                        std::f32::consts::PI * 0.5,
                        std::f32::consts::PI,
                        1.5,
                        bc,
                    );
                    if end > x + 8.75 {
                        ui.draw_rect(
                            rect(x + 8.75, mid - 0.75, end - x - 8.75, 1.5),
                            corners(0.75),
                            bc,
                        );
                    }
                }
                if depth < 8 {
                    rail.bottom[depth as usize].set(ay + av);
                }
            }));
        }
        self.open(row);
        let avn = self.nodes.len() as i32;
        self.avatar(
            author,
            AvatarOpts {
                size: av,
                ..Default::default()
            },
        );
        self.node(avn).self_align = Align::Start as u8; // beside the name, not the middle of a long comment
        let col = self.node_new(0);
        {
            let c = self.node(col);
            c.w = FILL;
            c.gap = 4.0;
        }
        self.open(col);
        let head = self.node_new(0);
        {
            let h = self.node(head);
            h.dir = Dir::Row as u8;
            h.gap = 8.0;
            h.align = Align::Center as u8;
        }
        self.open(head);
        let sm = self.fsz(self.theme.text_sm);
        let fg = self.c(Token::Foreground);
        let an = self.text_node(author.as_bytes(), FONT_MEDIUM, sm, fg, false);
        self.node(an).line_height = 1.4;
        if let Some(b) = o.badge {
            self.badge(
                b,
                BadgeOpts {
                    size: ControlSize::Sm,
                    ..Default::default()
                },
            );
        }
        if let Some(t) = o.time {
            let s = if o.edited {
                format!("{} \u{b7} edited", t)
            } else {
                t.to_string()
            };
            let xs = self.fsz(self.theme.text_xs);
            let mc = self.c(Token::TextMuted);
            let tt = self.text_node(s.as_bytes(), FONT_BODY, xs, mc, false);
            self.node(tt).line_height = 1.4;
        }
        self.close();
        let bodyfs = self.fsz(self.theme.text_body);
        let body = self.text_node(text.as_bytes(), FONT_BODY, bodyfs, fg, true);
        self.node(body).line_height = 1.5;
        let acts = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.comment_actions, Pad::NONE, None);
            let a = self.node(acts);
            a.dir = Dir::Row as u8;
            a.gap = 2.0;
            a.pad[0] = 2.0;
            pt.apply(&mut a.pad);
            a.tx = -11.0; // the first icon lines up with the text above
        }
        self.open(acts);
        let liked = o.liked.as_deref().copied().unwrap_or(false); // liked tints the heart; no pill, so the row keeps its rhythm
        let color = if liked {
            if self.accent == Accent::Neutral {
                self.c(Token::Danger)
            } else {
                self.c(Token::Accent)
            }
        } else {
            self.c(Token::TextSecondary)
        };
        let lk = match o.likes.as_deref() {
            Some(&n) if n > 0 => format!("{}###like", n),
            _ => "###like".to_string(),
        };
        let bo = ButtonOpts {
            size: ControlSize::Sm,
            variant: ButtonVariant::Ghost,
            icon: Some(icons::HEART),
            color,
            ..Default::default()
        };
        if self.button(&lk, bo) {
            result |= COMMENT_LIKE;
            if let Some(l) = o.liked.as_deref_mut() {
                *l = !*l;
                let now = *l;
                if let Some(n) = o.likes.as_deref_mut() {
                    *n += if now { 1 } else { -1 };
                }
            }
        }
        let tc = self.c(Token::TextSecondary);
        let bo = ButtonOpts {
            size: ControlSize::Sm,
            variant: ButtonVariant::Ghost,
            icon: Some(icons::MESSAGE_SQUARE),
            color: tc,
            ..Default::default()
        };
        if self.button("Reply", bo) {
            result |= COMMENT_REPLY;
        }
        self.close();
        self.close();
        self.close();
        self.pop_id();
        result
    }

    // ---- presence ----

    /// Who is here now: overlapping avatars with a colored ring each, that spread
    /// out on hover and name themselves.
    pub fn presence(&mut self, id_str: &str, users: &[PresenceUser], max_visible: i32, size: f32) {
        let size = if size <= 0.0 { 30.0 } else { size };
        let max_visible = if max_visible <= 0 { 5 } else { max_visible };
        let count = users.len() as i32;
        let id = self.make_id(id_str);
        let st = self.st::<PresState>(id);
        let r = self.interact(id, 0);
        self.spring(
            &mut st.spread,
            if r.hovered { 1.0 } else { 0.0 },
            SPRING_SNAPPY,
        );
        let t = clampf(st.spread.x, 0.0, 1.2);
        let ring = 2.0f32;
        let outer = size + ring * 2.0 + 2.0;
        let row = self.node_new(id);
        {
            let rn = self.node(row);
            rn.dir = Dir::Row as u8;
            rn.align = Align::Center as u8;
            rn.gap = lerp(-outer * 0.24, 4.0, t); // overlapped, yet the next ring stops short of two wide initials
            rn.self_align = ALIGN_NOSTRETCH;
        }
        self.mark_interactive(row, 0);
        self.open(row);
        let shown = count.min(max_visible);
        for k in 0..shown {
            let u = &users[k as usize];
            let uid = hash(&k.to_le_bytes(), id);
            let ur = self.interact(uid, 0);
            let w = self.node_new(uid);
            let bg = self.c(Token::Background);
            {
                let wn = self.node(w);
                wn.w = px(outer);
                wn.h = px(outer);
                wn.radius = corners(outer * 0.5);
                wn.bg = bg; // cuts the avatar out of its neighbor
                wn.dir = Dir::Stack as u8;
                wn.align = Align::Center as u8;
                wn.justify = Justify::Center as u8;
            }
            self.mark_interactive(w, 0);
            self.open(w);
            let ringn = self.node_new(0);
            let rc = if u.idle {
                self.c(Token::BorderStrong)
            } else if u.color.is_set() {
                self.color_of(u.color)
            } else {
                self.social_accent_bg()
            };
            {
                let rg = self.node(ringn);
                rg.w = px(size + ring * 2.0);
                rg.h = px(size + ring * 2.0);
                rg.radius = corners((size + ring * 2.0) * 0.5);
                rg.border = ring;
                rg.border_color = rc;
                rg.dir = Dir::Stack as u8;
                rg.align = Align::Center as u8;
                rg.justify = Justify::Center as u8;
            }
            self.open(ringn);
            self.avatar(
                u.name,
                AvatarOpts {
                    size: size - 2.0,
                    image: u.avatar,
                    ..Default::default()
                },
            );
            if u.idle {
                let ln = self.last_node;
                self.node(ln).opacity = 0.55;
            }
            self.close();
            self.close();
            if ur.hovered || r.hovered {
                self.last_id = uid;
                if u.idle {
                    self.tooltip(&format!("{} (away)", u.name));
                } else {
                    self.tooltip(u.name);
                }
            }
        }
        if count > shown {
            let m = self.node_new(0);
            let bg = self.c(Token::Background);
            {
                let mn = self.node(m);
                mn.w = px(outer);
                mn.h = px(outer);
                mn.radius = corners(outer * 0.5);
                mn.bg = bg;
                mn.dir = Dir::Stack as u8;
                mn.align = Align::Center as u8;
                mn.justify = Justify::Center as u8;
            }
            self.open(m);
            let inn = self.node_new(0);
            let (sm, bc) = (self.c(Token::SurfaceMuted), self.c(Token::Border));
            {
                let n = self.node(inn);
                n.w = px(size + ring * 2.0);
                n.h = px(size + ring * 2.0);
                n.radius = corners((size + ring * 2.0) * 0.5);
                n.bg = sm;
                n.border = 1.0;
                n.border_color = bc;
                n.dir = Dir::Stack as u8;
                n.align = Align::Center as u8;
                n.justify = Justify::Center as u8;
            }
            self.open(inn);
            let fs = self.fsz(size * 0.36);
            let c = self.c(Token::TextSecondary);
            let t2 = self.text_node(
                format!("+{}", count - shown).as_bytes(),
                FONT_MEDIUM,
                fs,
                c,
                false,
            );
            self.node(t2).line_height = 1.0;
            self.close();
            self.close();
        }
        self.close();
        self.last_id = id;
    }
}

/// Widest bubble column: `max_width` px (0 = 480), or `frac` of the row width when that is smaller.
pub(crate) fn chat_max_w(max_width: f32, frac: f32, row_w: f32) -> f32 {
    let px_w = if max_width > 0.0 { max_width } else { 480.0 };
    if frac > 0.0 && row_w > 0.0 {
        if max_width > 0.0 {
            px_w.min(row_w * frac)
        } else {
            row_w * frac
        }
    } else {
        px_w
    }
}

#[cfg(test)]
mod chat_width_tests {
    use super::chat_max_w;

    #[test]
    fn bubble_max_width() {
        assert_eq!(chat_max_w(0.0, 0.0, 600.0), 480.0); // the default
        assert_eq!(chat_max_w(300.0, 0.0, 600.0), 300.0);
        assert_eq!(chat_max_w(0.0, 0.8, 500.0), 400.0);
        assert_eq!(chat_max_w(0.0, 0.8, 0.0), 480.0); // first frame: no row width yet
        assert_eq!(chat_max_w(350.0, 0.8, 500.0), 350.0); // the smaller wins
        assert_eq!(chat_max_w(450.0, 0.8, 500.0), 400.0);
    }
}
