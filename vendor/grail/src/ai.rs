//! AI interface pieces: reasoning, tool calls, plans, status, sources,
//! context meter, response actions, prompt suggestions, model picker, chat
//! composer and a voice orb.
use crate::ctx::*;
use crate::draw::CVert;
use crate::layout::*;
use crate::overlay::MenuNav;
use crate::theme::{alpha, mix};
use crate::widgets::ScrollState;
use crate::*;
use std::cell::RefCell;
use std::rc::Rc;

fn ai_accent(ui: &Ctx) -> Color {
    if ui.accent == Accent::Neutral {
        ui.c(Token::Foreground)
    } else {
        ui.c(Token::Accent)
    }
}

fn pr(s: &str) -> &[u8] {
    s.as_bytes()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskStatus {
    #[default]
    Pending = 0,
    Running,
    Done,
    Failed,
    Skipped,
}

/// A row that opens a body below it with a height spring (shared by the
/// reasoning block and tool calls).
#[derive(Default)]
struct FoldState {
    t: Spring,
    hover: f32,
    content_h: f32,
    init: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ReasoningOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub thinking: bool,
    pub seconds: f32,
    pub title: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ToolCallOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub status: TaskStatus,
    pub icon: Option<&'a str>,
    pub detail: Option<&'a str>,
    pub input: Option<&'a str>,
    pub output: Option<&'a str>,
    pub seconds: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PlanStep<'a> {
    pub title: &'a str,
    pub detail: Option<&'a str>,
    pub status: TaskStatus,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AgentPlanOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub title: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AgentStatusOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub status: TaskStatus,
    pub seconds: f32,
    pub icon: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Source<'a> {
    pub title: Option<&'a str>,
    pub url: Option<&'a str>,
    pub snippet: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ContextOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub parts: &'a [VizItem<'a>],
    /// default "tokens"
    pub unit: Option<&'a str>,
}

pub const RESPONSE_COPY: i32 = 1;
pub const RESPONSE_REGENERATE: i32 = 2;
pub const RESPONSE_UP: i32 = 4;
pub const RESPONSE_DOWN: i32 = 8;
pub const RESPONSE_SHARE: i32 = 16;

#[derive(Default)]
pub struct ResponseActionsOpts<'a> {
    pub copy_text: Option<&'a str>,
    /// 1 up, -1 down, 0 none; toggled by the buttons
    pub vote: Option<&'a mut i32>,
    pub no_regenerate: bool,
    pub no_share: bool,
    /// hide the thumbs up / down buttons
    pub no_vote: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PromptSuggestion<'a> {
    pub icon: Option<&'a str>,
    pub title: &'a str,
    pub detail: Option<&'a str>,
}

/// A model in the picker. An empty `name` counts as unnamed.
#[derive(Clone, Copy, Debug, Default)]
pub struct Model<'a> {
    pub name: &'a str,
    pub detail: Option<&'a str>,
    pub badge: Option<&'a str>,
    pub icon: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ModelPickerOpts {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub ghost: bool,
    /// 0 (bottom start) counts as unset, the default is top start
    pub placement: Placement,
}

pub const COMPOSER_SEND: i32 = 1;
pub const COMPOSER_STOP: i32 = 2;
pub const COMPOSER_ATTACH: i32 = 4;
pub const COMPOSER_REMOVE: i32 = 8;
pub const COMPOSER_MODEL: i32 = 16;

/// A frosted-glass look for the composer, in place of its raised surface: `tint` over the app behind it blurred by
/// `blur` (gaussian sigma, logical px), a `border` hairline that turns `border_lit` while the box is hovered or
/// focused, and no shadow.
#[derive(Clone, Copy, Debug)]
pub struct ComposerGlass {
    pub tint: Color,
    pub blur: f32,
    pub border: Color,
    pub border_lit: Color,
}

#[derive(Default)]
pub struct ComposerOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// frosted glass in place of the surface; None keeps the theme's raised surface
    pub glass: Option<ComposerGlass>,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    /// default "Ask anything"
    pub placeholder: Option<&'a str>,
    pub busy: bool,
    pub attachments: &'a [&'a str],
    /// the attachment whose x was clicked
    pub removed: Option<&'a mut i32>,
    pub models: &'a [Model<'a>],
    pub model: Option<&'a mut i32>,
    /// default 8
    pub max_lines: i32,
    /// lines of height while empty or short; default 1
    pub min_lines: i32,
    pub width: Size,
    /// most bytes the text may hold; 0 = unlimited
    pub max_len: usize,
    /// hide the attach (+) button
    pub no_attach: bool,
    /// gray out the send button; Enter does not send either
    pub send_disabled: bool,
    /// the caller reads Up / Down (e.g. to move through suggestions): the composer leaves them alone
    /// while it has focus. Read `key_pressed` before drawing the composer.
    pub claim_arrows: bool,
    /// a spinner in the send button while the message is on its way; sending is off meanwhile
    pub sending: bool,
    /// default "Send"
    pub send_tooltip: Option<&'a str>,
    /// pictures alone can be sent: the send button and Enter work with an empty text when
    /// there is at least one attachment
    pub send_with_attachments: bool,
    /// a thumbnail per attachment (same order as `attachments`), from `image_create`;
    /// 0 or a missing entry keeps the file icon
    pub thumbs: &'a [Texture],
    /// one row, 42 px high: [lead_icon] text [send icon]. 10 px radius, 1 px Border (BorderStrong
    /// while focused), no fill or shadow, a plain icon send button. Attachments, the attach button and the
    /// model picker are not shown. Enter sends as in the full form.
    pub compact: bool,
    /// a muted icon before the text (e.g. `icons::CIRCLE_USER`); compact form only
    pub lead_icon: Option<&'a str>,
    /// the send button's icon in the compact form; None = `icons::SEND`
    pub send_icon: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VoiceState {
    #[default]
    Idle = 0,
    Listening,
    Thinking,
    Speaking,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct VoiceOrbOpts {
    /// default 160
    pub size: f32,
    pub color: Color,
}

struct ReasonBuild {
    open: bool,
}

#[derive(Default)]
struct ReasonStack {
    v: Vec<ReasonBuild>,
}

#[derive(Default)]
struct RsState {
    f: FoldState,
    open: bool,
    was_thinking: bool,
    user_set: bool,
}

#[derive(Default)]
struct TcState {
    f: FoldState,
    open: bool,
}

#[derive(Default)]
struct CmpState {
    focus: f32,
    hover: f32,
    send: Spring,
}

#[derive(Default)]
struct SuggState {
    hover: f32,
    press: Spring,
}

#[derive(Default)]
struct OrbState {
    level: Spring,
    scale: Spring,
    state_t: [f32; 4],
    init: bool,
}

#[derive(Default)]
struct PlanRail {
    y0: f32,
    y1: f32,
    x: f32,
    done: Color,
    rest: Color,
    split: f32,
}

fn domain(url: Option<&str>) -> String {
    let Some(url) = url else { return String::new() };
    let p = match url.find("://") {
        Some(i) => &url[i + 3..],
        None => url,
    };
    let p = p.strip_prefix("www.").unwrap_or(p);
    let n = p.bytes().position(|c| c == b'/' || c == b'?' || c == b'#').unwrap_or(p.len());
    p[..n].to_string()
}

fn looks_json(s: &str) -> bool {
    let t = s.trim_start_matches([' ', '\n', '\t']);
    t.starts_with('{') || t.starts_with('[')
}

fn st_hash(k: i32, seed: Id) -> Id {
    hash(&k.to_le_bytes(), seed)
}

impl Ctx {
    fn fold_body_begin(&mut self, id: Id, st: &mut FoldState, open: bool, indent: f32) -> bool {
        let t = clampf(st.t.x, 0.0, 1.0);
        if t <= 0.001 && !open {
            return false;
        }
        let cid = id ^ 0xF01D;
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
            let pt = self.tune(self.theme.pads.fold_body, Pad::NONE, None);
            let ct = self.node(content);
            ct.w = FILL;
            ct.gap = 8.0;
            ct.pad[3] = indent;
            ct.pad[0] = 6.0;
            ct.pad[2] = 4.0;
            pt.apply(&mut ct.pad);
            ct.ty = (1.0 - t) * -4.0;
        }
        self.open(content);
        if !open {
            self.push_disabled(true);
        }
        true
    }

    fn fold_body_end(&mut self, open: bool) {
        if !open {
            self.pop_disabled();
        }
        self.close();
        self.close();
    }

    // ---- reasoning ----

    /// A collapsible "Thinking..." block. Open while thinking, folds away once it is done,
    /// unless the user chose. Build the thoughts when this returns true, then `reasoning_end`.
    pub fn reasoning_begin(&mut self, id_str: &str, o: ReasoningOpts) -> bool {
        let id = self.make_id(id_str);
        let st = self.st::<RsState>(id);
        // open while thinking, fold away once it is done, unless the user chose
        if !st.f.init {
            st.open = o.thinking;
            st.f.t.x = if st.open { 1.0 } else { 0.0 };
            st.f.init = true;
        }
        if st.was_thinking && !o.thinking && !st.user_set {
            st.open = false;
        }
        if !st.was_thinking && o.thinking && !st.user_set {
            st.open = true;
        }
        st.was_thinking = o.thinking;
        let r = self.interact(id, IF_FOCUSABLE);
        if r.clicked {
            st.open = !st.open;
            st.user_set = true;
        }
        self.spring(&mut st.f.t, if st.open { 1.0 } else { 0.0 }, SPRING_EXPAND);
        self.tween(&mut st.f.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        let wrap = self.node_new(0);
        {
            let n = self.node(wrap);
            n.w = FILL;
            n.gap = 0.0;
        }
        self.open(wrap);
        let head = self.node_new(id);
        let r_item = fmax(6.0, self.theme.radius_panel - 6.0);
        {
            let pt = self.tune(self.theme.pads.reasoning, o.padding, o.density);
            let hn = self.node(head);
            hn.dir = Dir::Row as u8;
            hn.align = Align::Center as u8;
            hn.gap = 8.0;
            hn.pad[0] = 4.0;
            hn.pad[2] = 4.0;
            hn.pad[1] = 8.0;
            pt.apply(&mut hn.pad);
            hn.radius = corners(r_item);
            hn.self_align = ALIGN_NOSTRETCH;
        }
        self.mark_interactive(head, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(head);
        let (ts, tm, fgc) = (self.c(Token::TextSecondary), self.c(Token::TextMuted), self.c(Token::Foreground));
        let fg = mix(ts, fgc, st.f.hover);
        let title: String = if let Some(t) = o.title {
            t.to_string()
        } else if o.thinking {
            if o.seconds >= 1.0 {
                format!("Thinking for {}s", cfmt("%.0f", o.seconds as f64))
            } else {
                "Thinking".to_string()
            }
        } else if o.seconds >= 1.0 {
            format!("Thought for {}s", cfmt("%.0f", o.seconds as f64))
        } else {
            "Thought for a moment".to_string()
        };
        if o.thinking {
            let sz = self.theme.text_sm;
            self.ai_shimmer(&title, FONT_MEDIUM, sz, true, Color::TRANSPARENT);
        } else {
            let fs = self.fsz(self.theme.text_sm);
            let t = self.text_node(pr(&title), FONT_MEDIUM, fs, fg, false);
            self.node(t).line_height = 1.3;
        }
        self.chevron_node(clampf(st.f.t.x, 0.0, 1.0) * PI * 0.5 - PI * 0.5, 14.0, mix(tm, fgc, st.f.hover));
        self.close();
        self.focus_ring(head, if r.focus_visible { 1.0 } else { 0.0 });
        let open = st.open;
        let f: &mut FoldState = &mut st.f;
        if !self.fold_body_begin(id, f, open, 20.0) {
            self.close();
            return false;
        }
        // a quiet rail on the left of the thoughts
        let ct = self.current();
        let rc = self.c(Token::Border);
        {
            let n = self.node(ct);
            n.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let r = ui.nodes[k].rect;
                ui.draw_rect(rect(r.x + 7.0, r.y + 4.0, 1.5, fmax(0.0, r.h - 8.0)), corners(0.75), rc);
            }));
            n.gap = 6.0;
        }
        self.st::<ReasonStack>(0x7EA50).v.push(ReasonBuild { open });
        // thoughts read quieter than the answer
        self.push_id(id_str);
        true
    }

    pub fn reasoning_end(&mut self) {
        let Some(b) = self.st::<ReasonStack>(0x7EA50).v.pop() else { return };
        self.pop_id();
        self.fold_body_end(b.open);
        self.close();
    }

    /// Scope form of `reasoning_begin` / `reasoning_end`.
    pub fn reasoning(&mut self, id_str: &str, o: ReasoningOpts, f: impl FnOnce(&mut Ctx)) {
        if self.reasoning_begin(id_str, o) {
            f(self);
            self.reasoning_end();
        }
    }

    // ---- status icons ----

    fn status_node(&mut self, s: TaskStatus, size: f32) {
        let n = self.leaf(0, px(size), px(size));
        let t = (self.time % 1000.0) as f32;
        let c = if s == TaskStatus::Done {
            if self.accent == Accent::Neutral {
                self.c(Token::Success)
            } else {
                self.c(Token::Accent)
            }
        } else {
            ai_accent(self)
        };
        let ring = self.c(Token::BorderStrong);
        self.node(n).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let r = ui.nodes[k].rect;
            let c0 = vec2(r.x + r.w * 0.5, r.y + r.h * 0.5);
            let rad = r.w * 0.5 - 1.0;
            match s {
                TaskStatus::Pending => ui.draw_arc(c0, rad - 0.5, 0.0, 2.0 * PI, 1.5, ring),
                TaskStatus::Running => {
                    ui.draw_arc(c0, rad - 0.5, 0.0, 2.0 * PI, 1.5, alpha(c, 0.2));
                    let a0 = t * 2.0 * PI * 1.1;
                    ui.draw_arc(c0, rad - 0.5, a0, a0 + PI * 0.6, 1.8, c);
                }
                TaskStatus::Done => {
                    ui.draw_circle(c0, rad, c);
                    let sf = ui.c(Token::Surface);
                    ui.draw_check(rect(c0.x - rad * 0.62, c0.y - rad * 0.62, rad * 1.24, rad * 1.24), 1.0, 1.7, sf);
                }
                TaskStatus::Failed => {
                    let dg = ui.c(Token::Danger);
                    ui.draw_circle(c0, rad, dg);
                    let k = rad * 0.38;
                    let w = rgba(255, 255, 255, 255);
                    ui.draw_line(vec2(c0.x - k, c0.y - k), vec2(c0.x + k, c0.y + k), 1.7, w);
                    ui.draw_line(vec2(c0.x + k, c0.y - k), vec2(c0.x - k, c0.y + k), 1.7, w);
                }
                TaskStatus::Skipped => {
                    ui.draw_arc(c0, rad - 0.5, 0.0, 2.0 * PI, 1.5, ring);
                    ui.draw_line(vec2(c0.x - rad * 0.4, c0.y), vec2(c0.x + rad * 0.4, c0.y), 1.5, ring);
                }
            }
        }));
        self.node(n).self_align = Align::Center as u8;
        if s == TaskStatus::Running {
            self.animating = true;
        }
    }

    // ---- tool call ----

    fn tool_payload(&mut self, label: &str, body: &str, id: &str) {
        let fs = self.fsz(self.theme.text_xs);
        let m = self.c(Token::TextMuted);
        let t = self.text_node(pr(label), FONT_MEDIUM, fs, m, false);
        self.node(t).line_height = 1.3;
        let co = CodeOpts { lang: if looks_json(body) { Some("json") } else { None }, max_height: 180.0, size: 12.0, no_header: true, ..Default::default() };
        self.code_block(id, body, co);
    }

    /// One tool invocation as a card: icon, name, detail, a status mark and, when it has
    /// input or output, a body that opens on click.
    pub fn tool_call(&mut self, id_str: &str, name: &str, o: ToolCallOpts) {
        let id = self.make_id(id_str);
        let st = self.st::<TcState>(id);
        let expandable = o.input.is_some() || o.output.is_some();
        let r = self.interact(id, if expandable { IF_FOCUSABLE } else { 0 });
        if r.clicked && expandable {
            st.open = !st.open;
        }
        if !st.f.init {
            st.f.t.x = if st.open { 1.0 } else { 0.0 };
            st.f.init = true;
        }
        self.spring(&mut st.f.t, if st.open { 1.0 } else { 0.0 }, SPRING_EXPAND);
        self.tween(&mut st.f.hover, if r.hovered && expandable { 1.0 } else { 0.0 }, T_HOVER);
        let wrap = self.node_new(0);
        let (danger, border, border_s, surface, fg) = (self.c(Token::Danger), self.c(Token::Border), self.c(Token::BorderStrong), self.c(Token::Surface), self.c(Token::Foreground));
        let rc = self.theme.radius_control;
        let dark = self.mode == ThemeMode::Dark;
        {
            let wn = self.node(wrap);
            wn.w = FILL;
            wn.radius = corners(rc - 4.0);
            wn.border = 1.0;
            wn.border_color = if o.status == TaskStatus::Failed { alpha(danger, 0.45) } else { mix(border, border_s, st.f.hover) };
            wn.bg = if dark { mix(surface, fg, 0.03) } else { surface };
            wn.flags |= NF_CLIP;
        }
        self.open(wrap);
        let head = self.node_new(id);
        {
            let pt = self.tune(self.theme.pads.tool_call, o.padding, o.density);
            let hn = self.node(head);
            hn.dir = Dir::Row as u8;
            hn.align = Align::Center as u8;
            hn.gap = 10.0;
            hn.pad[0] = 9.0;
            hn.pad[2] = 9.0;
            hn.pad[1] = 12.0;
            hn.pad[3] = 12.0;
            pt.apply(&mut hn.pad);
            hn.w = FILL;
        }
        if expandable {
            self.mark_interactive(head, IF_FOCUSABLE);
            if r.hovered {
                self.set_cursor(Cursor::Hand);
            }
        }
        self.open(head);
        let ib = self.node_new(0);
        {
            let n = self.node(ib);
            n.w = px(16.0);
            n.h = px(24.0); // a bare icon: no tile behind it
            n.dir = Dir::Stack as u8;
            n.align = Align::Center as u8;
            n.justify = Justify::Center as u8;
        }
        self.open(ib);
        let ts = self.c(Token::TextSecondary);
        self.icon_node(o.icon.unwrap_or(icons::TERMINAL), 14.0, ts);
        self.close();
        let fs = self.fsz(self.theme.text_sm - 0.5);
        let nt = self.text_node(pr(name), FONT_MONO, fs, fg, false);
        self.node(nt).line_height = 1.3;
        let tm = self.c(Token::TextMuted);
        if let Some(d) = o.detail {
            let fs = self.fsz(self.theme.text_sm);
            let dt = self.text_node(pr(d), FONT_BODY, fs, tm, false);
            let n = self.node(dt);
            n.line_height = 1.3;
            n.w = FILL;
        } else {
            self.spacer();
        }
        if o.seconds > 0.0 && o.status != TaskStatus::Pending {
            let s = if o.seconds < 10.0 { cfmt("%.1f", o.seconds as f64) + "s" } else { cfmt("%.0f", o.seconds as f64) + "s" };
            let fs = self.fsz(self.theme.text_xs);
            let tt = self.text_node(pr(&s), FONT_BODY, fs, tm, false);
            let n = self.node(tt);
            n.flags |= NF_TABULAR;
            n.line_height = 1.3;
        }
        self.status_node(o.status, 16.0);
        if expandable {
            self.chevron_node(clampf(st.f.t.x, 0.0, 1.0) * PI, 14.0, tm);
        }
        self.close();
        self.focus_ring(head, if r.focus_visible { 1.0 } else { 0.0 });
        let open = st.open;
        if expandable && self.fold_body_begin(id, &mut st.f, open, 12.0) {
            let ct = self.current();
            {
                let pt = self.tune(self.theme.pads.tool_call_body, Pad::NONE, None);
                let n = self.node(ct);
                n.pad[1] = 12.0;
                n.pad[2] = 12.0;
                n.pad[0] = 2.0;
                pt.apply(&mut n.pad);
            }
            self.push_id(id_str);
            if let Some(i) = o.input {
                self.tool_payload("Input", i, "in");
            }
            if let Some(out) = o.output {
                self.tool_payload(if o.status == TaskStatus::Failed { "Error" } else { "Output" }, out, "out");
            }
            self.pop_id();
            self.fold_body_end(open);
        }
        self.close();
        self.last_id = id;
    }

    // ---- agent plan ----

    /// A plan card: steps on a rail with a status mark each. Returns the clicked step or -1.
    pub fn agent_plan(&mut self, id_str: &str, steps: &[PlanStep], o: AgentPlanOpts) -> i32 {
        let id = self.make_id(id_str);
        let count = steps.len() as i32;
        let mut done = 0;
        let mut clicked = -1;
        for s in steps {
            if s.status == TaskStatus::Done || s.status == TaskStatus::Skipped {
                done += 1;
            }
        }
        let prog = self.st::<f32>(id);
        self.tween(prog, if count > 0 { done as f32 / count as f32 } else { 0.0 }, 0.4);
        let card = self.node_new(id);
        let (surface, border) = (self.c(Token::Surface), self.c(Token::Border));
        let rp = self.theme.radius_panel;
        {
            let pt = self.tune(self.theme.pads.agent_plan, o.padding, o.density);
            let cn = self.node(card);
            cn.w = FILL;
            cn.gap = 2.0;
            cn.pad[0] = 14.0;
            cn.pad[2] = 10.0;
            cn.pad[1] = 16.0;
            cn.pad[3] = 16.0;
            pt.apply(&mut cn.pad);
            cn.radius = corners(rp);
            cn.bg = surface;
            cn.border = 1.0;
            cn.border_color = border;
        }
        self.open(card);
        let head = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.agent_plan_title, Pad::NONE, None);
            let n = self.node(head);
            n.dir = Dir::Row as u8;
            n.align = Align::Center as u8;
            n.gap = 10.0;
            n.w = FILL;
            n.pad[2] = 8.0;
            pt.apply(&mut n.pad);
        }
        self.open(head);
        let fg = self.c(Token::Foreground);
        let fs = self.fsz(self.theme.text_sm);
        let tt = self.text_node(pr(o.title.unwrap_or("Plan")), FONT_MEDIUM, fs, fg, false);
        {
            let n = self.node(tt);
            n.line_height = 1.3;
            n.w = FILL;
        }
        let tm = self.c(Token::TextMuted);
        let fs = self.fsz(self.theme.text_xs);
        let ct = self.text_node(format!("{} of {}", done, count).as_bytes(), FONT_BODY, fs, tm, false);
        {
            let n = self.node(ct);
            n.flags |= NF_TABULAR;
            n.line_height = 1.3;
        }
        self.progress(*prog, ProgressOpts { width: px(64.0), height: 4.0, ..Default::default() });
        self.close();
        // steps on a rail
        let list = self.node_new(0);
        {
            let n = self.node(list);
            n.w = FILL;
            n.gap = 0.0;
        }
        let rail = Rc::new(RefCell::new(PlanRail::default()));
        {
            let mut rl = rail.borrow_mut();
            rl.done = if self.accent == Accent::Neutral { self.c(Token::Success) } else { self.c(Token::Accent) };
            rl.rest = self.c(Token::Border);
        }
        {
            let rl = rail.clone();
            self.node(list).paint = Some(Rc::new(move |ui: &mut Ctx, _k: usize| {
                let p = rl.borrow();
                if p.y1 <= p.y0 {
                    return;
                }
                let split = clampf(p.split, p.y0, p.y1);
                if split > p.y0 {
                    ui.draw_rect(rect(p.x - 0.75, p.y0, 1.5, split - p.y0), corners(0.75), p.done);
                }
                if p.y1 > split {
                    ui.draw_rect(rect(p.x - 0.75, split, 1.5, p.y1 - split), corners(0.75), p.rest);
                }
            }));
        }
        self.open(list);
        self.push_id(id_str);
        let (mut first_y, mut last_y, mut split) = (0.0f32, 0.0f32, 0.0f32);
        for (k, s) in steps.iter().enumerate() {
            let k = k as i32;
            let sid = st_hash(k, id ^ 0x57E9);
            let r = self.interact(sid, 0);
            if r.clicked {
                clicked = k;
            }
            let hv = self.st::<f32>(sid);
            self.tween(hv, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
            let pr_ = self.prev_rect(sid);
            let cy = pr_.y + 9.0 + 10.0;
            if k == 0 {
                first_y = cy;
            }
            if k == count - 1 {
                last_y = cy;
            }
            if s.status == TaskStatus::Done || s.status == TaskStatus::Skipped || s.status == TaskStatus::Running {
                split = cy;
            }
            rail.borrow_mut().x = pr_.x + 10.0;
            let row = self.node_new(sid);
            {
                let pt = self.tune(self.theme.pads.agent_plan_row, Pad::NONE, None);
                let rn = self.node(row);
                rn.dir = Dir::Row as u8;
                rn.align = Align::Start as u8;
                rn.gap = 12.0;
                rn.w = FILL;
                rn.pad[0] = 9.0;
                rn.pad[2] = 9.0;
                pt.apply(&mut rn.pad);
                rn.radius = corners(10.0);
            }
            self.mark_interactive(row, 0);
            self.open(row);
            let sb = self.node_new(0);
            {
                let n = self.node(sb);
                n.w = px(20.0);
                n.h = px(20.0);
                n.dir = Dir::Stack as u8;
                n.align = Align::Center as u8;
                n.justify = Justify::Center as u8;
                n.bg = surface;
                n.radius = corners(10.0); // masks the rail behind the icon
            }
            self.open(sb);
            self.status_node(s.status, 18.0);
            self.close();
            let col = self.node_new(0);
            {
                let n = self.node(col);
                n.w = FILL;
                n.gap = 2.0;
                n.pad[0] = 1.0;
            }
            self.open(col);
            let running = s.status == TaskStatus::Running;
            let (tsec, fg) = (self.c(Token::TextSecondary), self.c(Token::Foreground));
            let tc = if s.status == TaskStatus::Pending || s.status == TaskStatus::Skipped { tsec } else { fg };
            if running {
                let sz = self.theme.text_sm;
                self.ai_shimmer(s.title, FONT_MEDIUM, sz, false, tsec);
            } else {
                let fs = self.fsz(self.theme.text_sm);
                let t = self.text_node(pr(s.title), if s.status == TaskStatus::Done { FONT_BODY } else { FONT_MEDIUM }, fs, tc, true);
                self.node(t).line_height = 1.4;
            }
            if let Some(d) = s.detail {
                let fs = self.fsz(self.theme.text_xs);
                let c = if s.status == TaskStatus::Failed { self.c(Token::Danger) } else { self.c(Token::TextMuted) };
                let dt = self.text_node(pr(d), FONT_BODY, fs, c, true);
                self.node(dt).line_height = 1.4;
            }
            self.close();
            self.close();
        }
        {
            let mut rl = rail.borrow_mut();
            rl.y0 = first_y;
            rl.y1 = last_y;
            rl.split = split;
        }
        self.pop_id();
        self.close();
        self.close();
        self.last_id = id;
        clicked
    }

    // ---- agent status ----

    /// A pill that says what the agent is doing, with a spinner while it works.
    pub fn agent_status(&mut self, text: &str, o: AgentStatusOpts) {
        let n = self.node_new(0);
        let dark = self.mode == ThemeMode::Dark;
        let (surface, fg, smuted, bsub) = (self.c(Token::Surface), self.c(Token::Foreground), self.c(Token::SurfaceMuted), self.c(Token::BorderSubtle));
        {
            let pt = self.tune(self.theme.pads.agent_status, o.padding, o.density);
            let nd = self.node(n);
            nd.dir = Dir::Row as u8;
            nd.align = Align::Center as u8;
            nd.gap = 8.0;
            nd.pad[0] = 6.0;
            nd.pad[2] = 6.0;
            nd.pad[1] = 14.0;
            nd.pad[3] = 10.0;
            pt.apply(&mut nd.pad);
            nd.radius = corners(16.0);
            nd.bg = if dark { mix(surface, fg, 0.06) } else { smuted };
            nd.border = 1.0;
            nd.border_color = bsub;
            nd.self_align = ALIGN_NOSTRETCH;
        }
        self.open(n);
        let working = o.status == TaskStatus::Running || o.status == TaskStatus::Pending;
        let ts = self.c(Token::TextSecondary);
        if o.status == TaskStatus::Running {
            let ac = ai_accent(self);
            self.ai_loader_dots(18.0, ac);
        } else if let Some(ic) = o.icon {
            self.icon_node(ic, 14.0, ts);
        } else {
            self.status_node(o.status, 15.0);
        }
        if working {
            let sz = self.theme.text_sm;
            self.ai_shimmer(text, FONT_BODY, sz, true, ts);
        } else {
            let fs = self.fsz(self.theme.text_sm);
            let c = if o.status == TaskStatus::Failed { self.c(Token::Danger) } else { ts };
            let t = self.text_node(pr(text), FONT_BODY, fs, c, false);
            self.node(t).line_height = 1.3;
        }
        if o.seconds > 0.0 {
            let s = o.seconds as i32;
            let ts_ = if s >= 60 { format!("{}m {:02}s", s / 60, s % 60) } else { format!("{}s", s) };
            let fs = self.fsz(self.theme.text_xs);
            let tm = self.c(Token::TextMuted);
            let t = self.text_node(ts_.as_bytes(), FONT_BODY, fs, tm, false);
            let nn = self.node(t);
            nn.flags |= NF_TABULAR;
            nn.line_height = 1.3;
        }
        self.close();
    }

    // ---- sources and citations ----

    fn favicon(&mut self, domain: &str, size: f32) {
        let h = hash_str(domain, 0xFA7);
        let c = self.theme.colors[Token::Series1 as usize + (h % 6) as usize];
        let n = self.node_new(0);
        let dark = self.mode == ThemeMode::Dark;
        {
            let nd = self.node(n);
            nd.w = px(size);
            nd.h = px(size);
            nd.radius = corners(size * 0.3);
            nd.bg = alpha(c, if dark { 0.3 } else { 0.16 });
            nd.dir = Dir::Stack as u8;
            nd.align = Align::Center as u8;
            nd.justify = Justify::Center as u8;
        }
        self.open(n);
        let d0 = domain.as_bytes().first().copied().unwrap_or(0);
        let letter = if d0 != 0 { if d0.is_ascii_lowercase() { d0 - 32 } else { d0 } } else { b'?' };
        let fs = self.fsz(size * 0.56);
        let col = if dark { mix(c, rgba(255, 255, 255, 255), 0.4) } else { mix(c, rgba(0, 0, 0, 255), 0.25) };
        let t = self.text_node(&[letter], FONT_MEDIUM, fs, col, false);
        self.node(t).line_height = 1.0;
        self.close();
    }

    /// A row of source cards that scrolls sideways. Returns the clicked source or -1.
    pub fn source_list(&mut self, id_str: &str, sources: &[Source]) -> i32 {
        let id = self.make_id(id_str);
        let mut clicked = -1;
        let sb = Boxed { width: FILL, ..Default::default() };
        let bd = self.backdrop();
        self.st::<ScrollState>(id).fade = bd; // cards that run past the edge fade out instead of being cut
        self.scroll_begin_ex(id, &sb, true);
        let cur = self.current();
        {
            let n = self.node(cur);
            n.h = FIT;
            n.min_h = 0.0;
        }
        let row = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.source_list_title, Pad::NONE, None);
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.gap = 8.0;
            n.pad[2] = 4.0;
            pt.apply(&mut n.pad);
            n.align = Align::Stretch as u8;
        }
        self.open(row);
        for (k, s) in sources.iter().enumerate() {
            let k = k as i32;
            let cid = st_hash(k, id ^ 0x50C);
            let r = self.interact(cid, IF_FOCUSABLE);
            if r.clicked {
                clicked = k;
            }
            let hv = self.st::<f32>(cid);
            self.tween(hv, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
            let hvv = *hv;
            let c = self.node_new(cid);
            let dark = self.mode == ThemeMode::Dark;
            let (surface, fg, smuted, bsub, border) = (self.c(Token::Surface), self.c(Token::Foreground), self.c(Token::SurfaceMuted), self.c(Token::BorderSubtle), self.c(Token::Border));
            let rp = self.theme.radius_panel;
            {
                let pt = self.tune(self.theme.pads.source_item, Pad::NONE, None);
                let cn = self.node(c);
                cn.w = px(196.0);
                cn.gap = 6.0;
                cn.pad[0] = 10.0;
                cn.pad[2] = 10.0;
                cn.pad[1] = 12.0;
                cn.pad[3] = 12.0;
                pt.apply(&mut cn.pad);
                cn.radius = corners(rp);
                cn.bg = mix(if dark { mix(surface, fg, 0.04) } else { smuted }, fg, 0.04 * hvv);
                cn.border = 1.0;
                cn.border_color = mix(bsub, border, hvv);
            }
            self.mark_interactive(c, IF_FOCUSABLE);
            if r.hovered {
                self.set_cursor(Cursor::Hand);
            }
            self.open(c);
            let top = self.node_new(0);
            {
                let n = self.node(top);
                n.dir = Dir::Row as u8;
                n.gap = 6.0;
                n.align = Align::Center as u8;
                n.w = FILL;
            }
            self.open(top);
            let dom = domain(s.url);
            self.favicon(&dom, 16.0);
            let tm = self.c(Token::TextMuted);
            let fs = self.fsz(self.theme.text_xs);
            let dt = self.text_node(pr(&dom), FONT_BODY, fs, tm, false);
            {
                let n = self.node(dt);
                n.w = FILL;
                n.line_height = 1.3;
            }
            let fs = self.fsz(10.5);
            let nt = self.text_node(format!("{}", k + 1).as_bytes(), FONT_MEDIUM, fs, tm, false);
            {
                let n = self.node(nt);
                n.line_height = 1.3;
                n.flags |= NF_TABULAR;
            }
            self.close();
            let fs = self.fsz(self.theme.text_sm - 0.5);
            let t = self.text_node(pr(s.title.unwrap_or(&dom)), FONT_MEDIUM, fs, fg, true);
            {
                let n = self.node(t);
                n.line_height = 1.35;
                n.max_h = fs * 1.35 * 2.0 + 1.0;
                n.flags |= NF_CLIP;
            }
            self.close();
            self.focus_ring(c, if r.focus_visible { 1.0 } else { 0.0 });
            if s.snippet.is_some() || s.url.is_some() {
                self.last_id = cid;
                if let Some(u) = s.url {
                    self.tooltip(u);
                }
            }
        }
        self.close();
        self.scroll_end_ex();
        self.last_id = id;
        clicked
    }

    /// A numbered citation chip; hovering it shows the source. Returns true when clicked.
    pub fn citation(&mut self, number: i32, s: Option<&Source>) -> bool {
        let key = format!("cite{}", number);
        let id = self.make_id(&key);
        let r = self.interact(id, IF_FOCUSABLE);
        let hv = self.st::<f32>(id);
        self.tween(hv, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        let hvv = *hv;
        let n = self.node_new(id);
        let dark = self.mode == ThemeMode::Dark;
        let (surface, fg, smuted, ts) = (self.c(Token::Surface), self.c(Token::Foreground), self.c(Token::SurfaceMuted), self.c(Token::TextSecondary));
        let acc = ai_accent(self);
        {
            let pt = self.tune(self.theme.pads.citation, Pad::NONE, None);
            let nd = self.node(n);
            nd.dir = Dir::Row as u8;
            nd.align = Align::Center as u8;
            nd.gap = 4.0;
            nd.pad[0] = 1.0;
            nd.pad[2] = 1.0;
            nd.pad[1] = 7.0;
            nd.pad[3] = 7.0;
            pt.apply(&mut nd.pad);
            nd.radius = corners(9.0);
            nd.bg = mix(if dark { mix(surface, fg, 0.1) } else { smuted }, acc, 0.16 * hvv);
            nd.self_align = Align::Center as u8;
        }
        self.mark_interactive(n, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(n);
        let dom = s.map(|s| domain(s.url)).unwrap_or_default();
        let lab = if !dom.is_empty() { dom.clone() } else { format!("{}", number) };
        let fs = self.fsz(11.0);
        let t = self.text_node(pr(&lab), FONT_MEDIUM, fs, mix(ts, fg, hvv), false);
        self.node(t).line_height = 1.5;
        self.close();
        self.focus_ring(n, if r.focus_visible { 1.0 } else { 0.0 });
        self.last_id = id;
        if let Some(s) = s {
            let ho = HoverCardOpts { width: 300.0, delay: 0.3, placement: Placement::TopStart, ..Default::default() };
            if self.hover_card_begin(&key, ho) {
                let top = self.node_new(0);
                {
                    let nd = self.node(top);
                    nd.dir = Dir::Row as u8;
                    nd.gap = 8.0;
                    nd.align = Align::Center as u8;
                }
                self.open(top);
                self.favicon(&dom, 18.0);
                let tm = self.c(Token::TextMuted);
                let fs = self.fsz(self.theme.text_xs);
                let dt = self.text_node(pr(&dom), FONT_BODY, fs, tm, false);
                self.node(dt).line_height = 1.3;
                self.close();
                if let Some(title) = s.title {
                    let fs = self.fsz(self.theme.text_sm);
                    let tt = self.text_node(pr(title), FONT_MEDIUM, fs, fg, true);
                    self.node(tt).line_height = 1.35;
                }
                if let Some(sn) = s.snippet {
                    let fs = self.fsz(self.theme.text_xs + 0.5);
                    let st = self.text_node(pr(sn), FONT_BODY, fs, ts, true);
                    self.node(st).line_height = 1.45;
                }
                self.hover_card_end();
            }
        }
        self.last_id = id;
        r.clicked
    }

    // ---- context meter ----

    /// A small ring with the percentage of the context window used; hover for the breakdown.
    pub fn context_meter(&mut self, id_str: &str, used: f32, limit: f32, o: ContextOpts) {
        let id = self.make_id(id_str);
        let frac = if limit > 0.0 { used / limit } else { 0.0 };
        let anim = self.st::<f32>(id);
        self.tween(anim, frac, 0.3);
        let animv = *anim;
        let r = self.interact(id, IF_FOCUSABLE);
        let n = self.node_new(id);
        let hover = self.c(Token::Hover);
        {
            let pt = self.tune(self.theme.pads.context_meter, o.padding, o.density);
            let nd = self.node(n);
            nd.dir = Dir::Row as u8;
            nd.align = Align::Center as u8;
            nd.gap = 6.0;
            nd.pad[0] = 4.0;
            nd.pad[2] = 4.0;
            nd.pad[1] = 8.0;
            nd.pad[3] = 8.0;
            pt.apply(&mut nd.pad);
            nd.radius = corners(12.0);
            nd.bg = if r.hovered { hover } else { rgba(0, 0, 0, 0) };
            nd.self_align = ALIGN_NOSTRETCH;
        }
        self.mark_interactive(n, IF_FOCUSABLE);
        self.open(n);
        let ring = self.leaf(0, px(16.0), px(16.0));
        let pc = if frac >= 0.95 {
            self.c(Token::Danger)
        } else if frac >= 0.8 {
            self.c(Token::Warning)
        } else {
            ai_accent(self)
        };
        let track = self.c(Token::ControlTrack);
        self.node(ring).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let nr = ui.nodes[k].rect;
            let c = vec2(nr.x + nr.w * 0.5, nr.y + nr.h * 0.5);
            let r = nr.w * 0.5 - 1.5;
            ui.draw_arc(c, r, 0.0, 2.0 * PI, 2.5, track);
            if animv > 0.001 {
                ui.draw_arc(c, r, -PI * 0.5, -PI * 0.5 + 2.0 * PI * clampf(animv, 0.0, 1.0), 2.5, pc);
            }
        }));
        let fs = self.fsz(self.theme.text_xs);
        let ts = self.c(Token::TextSecondary);
        let t = self.text_node(format!("{}%", cfmt("%.0f", (frac * 100.0) as f64)).as_bytes(), FONT_MEDIUM, fs, ts, false);
        {
            let nn = self.node(t);
            nn.flags |= NF_TABULAR;
            nn.line_height = 1.3;
        }
        self.close();
        self.focus_ring(n, if r.focus_visible { 1.0 } else { 0.0 });
        self.last_id = id;
        let ho = HoverCardOpts { width: 260.0, delay: 0.2, placement: Placement::Top, ..Default::default() };
        if self.hover_card_begin(id_str, ho) {
            let unit = o.unit.unwrap_or("tokens");
            let (fg, tm) = (self.c(Token::Foreground), self.c(Token::TextMuted));
            let head = self.node_new(0);
            {
                let nn = self.node(head);
                nn.dir = Dir::Row as u8;
                nn.w = FILL;
                nn.align = Align::End as u8;
            }
            self.open(head);
            let fs = self.fsz(self.theme.text_sm);
            let a = self.text_node(b"Context", FONT_MEDIUM, fs, fg, false);
            {
                let nn = self.node(a);
                nn.w = FILL;
                nn.line_height = 1.3;
            }
            let fs = self.fsz(self.theme.text_xs);
            let txt = format!("{} / {} {}", crate::charts::fmt_value(None, used), crate::charts::fmt_value(None, limit), unit);
            let b = self.text_node(txt.as_bytes(), FONT_BODY, fs, tm, false);
            {
                let nn = self.node(b);
                nn.flags |= NF_TABULAR;
                nn.line_height = 1.3;
            }
            self.close();
            let so = SplitBarOpts { no_legend: true, height: 8.0, ..Default::default() };
            if !o.parts.is_empty() {
                let mut items: Vec<VizItem> = o.parts.to_vec();
                let sum: f32 = items.iter().fold(0.0, |s, i| s + i.value);
                let tr = self.c(Token::ControlTrack);
                items.push(VizItem { label: Some("Free"), value: fmax(0.0, limit - sum), color: alpha(tr, 1.0) });
                self.split_bar("ctx-bar", &items, so);
                let np = o.parts.len();
                for k in 0..np {
                    let row = self.node_new(0);
                    {
                        let nn = self.node(row);
                        nn.dir = Dir::Row as u8;
                        nn.gap = 8.0;
                        nn.align = Align::Center as u8;
                        nn.w = FILL;
                    }
                    self.open(row);
                    let sw = self.leaf(0, px(8.0), px(8.0));
                    let col = if items[k].color.is_set() { self.color_of(items[k].color) } else { self.theme.colors[Token::Series1 as usize + (k % 6)] };
                    {
                        let nn = self.node(sw);
                        nn.radius = corners(2.5);
                        nn.bg = col;
                    }
                    let (ts, fg) = (self.c(Token::TextSecondary), self.c(Token::Foreground));
                    let fs = self.fsz(self.theme.text_xs + 0.5);
                    let l = self.text_node(pr(items[k].label.unwrap_or("")), FONT_BODY, fs, ts, false);
                    {
                        let nn = self.node(l);
                        nn.w = FILL;
                        nn.line_height = 1.4;
                    }
                    let v = self.text_node(crate::charts::fmt_value(None, items[k].value).as_bytes(), FONT_MEDIUM, fs, fg, false);
                    {
                        let nn = self.node(v);
                        nn.flags |= NF_TABULAR;
                        nn.line_height = 1.4;
                    }
                    self.close();
                }
            }
            if frac >= 0.8 {
                let fs = self.fsz(self.theme.text_xs);
                let msg = if frac >= 0.95 { "Nearly full: older messages will be summarized." } else { "Filling up: consider starting a new conversation." };
                let c = if frac >= 0.95 { self.c(Token::Danger) } else { self.c(Token::Warning) };
                let w = self.text_node(pr(msg), FONT_BODY, fs, c, true);
                self.node(w).line_height = 1.4;
            }
            self.hover_card_end();
        }
        self.last_id = id;
    }

    // ---- response actions ----

    /// Copy, regenerate, thumbs up/down and share under an answer. Returns RESPONSE_* flags.
    pub fn response_actions(&mut self, id_str: &str, mut o: ResponseActionsOpts) -> i32 {
        let mut result = 0;
        let row = self.node_new(0);
        {
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.gap = 2.0;
            n.align = Align::Center as u8;
            n.self_align = ALIGN_NOSTRETCH;
        }
        self.open(row);
        self.push_id(id_str);
        if let Some(t) = o.copy_text {
            if self.copy_button("copy", t) {
                result |= RESPONSE_COPY;
            }
        }
        let mut bo = ButtonOpts { variant: ButtonVariant::Ghost, size: ControlSize::Sm, ..Default::default() };
        if !o.no_regenerate {
            bo.tooltip = Some("Regenerate");
            if self.icon_button(icons::REFRESH_CW, bo) {
                result |= RESPONSE_REGENERATE;
            }
        }
        let vote = o.vote.as_deref().copied().unwrap_or(0);
        let acc = ai_accent(self);
        if !o.no_vote {
            bo.tooltip = Some("Good response");
            bo.selected = vote > 0;
            bo.color = if vote > 0 { acc } else { rgba(0, 0, 0, 0) };
            if self.icon_button(icons::THUMBS_UP, bo) {
                result |= RESPONSE_UP;
                if let Some(v) = o.vote.as_deref_mut() {
                    *v = if vote > 0 { 0 } else { 1 };
                }
            }
            bo.tooltip = Some("Bad response");
            bo.selected = vote < 0;
            bo.color = if vote < 0 { acc } else { rgba(0, 0, 0, 0) };
            if self.icon_button(icons::THUMBS_DOWN, bo) {
                result |= RESPONSE_DOWN;
                if let Some(v) = o.vote.as_deref_mut() {
                    *v = if vote < 0 { 0 } else { -1 };
                }
            }
        }
        bo.selected = false;
        bo.color = rgba(0, 0, 0, 0);
        if !o.no_share {
            bo.tooltip = Some("Share");
            if self.icon_button(icons::SHARE_2, bo) {
                result |= RESPONSE_SHARE;
            }
        }
        self.pop_id();
        self.close();
        result
    }

    // ---- prompt suggestions ----

    /// A grid of starter prompts. Returns the clicked one or -1.
    pub fn prompt_suggestions(&mut self, id_str: &str, items: &[PromptSuggestion], columns: i32) -> i32 {
        let id = self.make_id(id_str);
        let mut clicked = -1;
        let grid = self.node_new(id);
        {
            let n = self.node(grid);
            n.dir = Dir::Grid as u8;
            n.columns = if columns > 0 { columns } else { 2 };
            n.gap = 10.0;
            n.w = FILL;
        }
        self.open(grid);
        for (k, it) in items.iter().enumerate() {
            let k = k as i32;
            let cid = st_hash(k, id ^ 0x9A0);
            let r = self.interact(cid, IF_FOCUSABLE);
            if r.clicked {
                clicked = k;
            }
            let st = self.st::<SuggState>(cid);
            self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
            if st.press.x <= 0.0 {
                st.press.x = 1.0;
            }
            self.spring(&mut st.press, if r.pressed { PRESS_WIDE } else { 1.0 }, SPRING_SNAPPY);
            let c = self.node_new(cid);
            let dark = self.mode == ThemeMode::Dark;
            let (surface, fg, border, border_s) = (self.c(Token::Surface), self.c(Token::Foreground), self.c(Token::Border), self.c(Token::BorderStrong));
            let rp = self.theme.radius_panel;
            {
                let pt = self.tune(self.theme.pads.prompt_suggestion, Pad::NONE, None);
                let cn = self.node(c);
                cn.dir = Dir::Row as u8;
                cn.gap = 12.0;
                cn.align = Align::Start as u8;
                cn.pad[0] = 12.0;
                cn.pad[2] = 12.0;
                cn.pad[1] = 14.0;
                cn.pad[3] = 14.0;
                pt.apply(&mut cn.pad);
                cn.radius = corners(rp);
                cn.bg = mix(surface, fg, (if dark { 0.04 } else { 0.0 }) + 0.03 * st.hover);
                cn.border = 1.0;
                cn.border_color = mix(border, border_s, st.hover);
                cn.scale = st.press.x;
            }
            self.mark_interactive(c, IF_FOCUSABLE);
            if r.hovered {
                self.set_cursor(Cursor::Hand);
            }
            self.open(c);
            let ts = self.c(Token::TextSecondary);
            if let Some(ic) = it.icon {
                let ib = self.node_new(0);
                {
                    let n = self.node(ib);
                    n.w = px(18.0);
                    n.h = px(20.0); // a bare icon, aligned with the title's first line
                    n.dir = Dir::Stack as u8;
                    n.align = Align::Center as u8;
                    n.justify = Justify::Center as u8;
                }
                self.open(ib);
                self.icon_node(ic, 16.0, ts);
                self.close();
            }
            let col = self.node_new(0);
            {
                let n = self.node(col);
                n.w = FILL;
                n.gap = 2.0;
            }
            self.open(col);
            let fs = self.fsz(self.theme.text_sm);
            let t = self.text_node(pr(it.title), FONT_MEDIUM, fs, fg, true);
            self.node(t).line_height = 1.35;
            if let Some(d) = it.detail {
                let fs = self.fsz(self.theme.text_xs + 0.5);
                let tm = self.c(Token::TextMuted);
                let dt = self.text_node(pr(d), FONT_BODY, fs, tm, true);
                self.node(dt).line_height = 1.4;
            }
            self.close();
            let cpr = self.prev_rect(cid);
            let ar = self.absolute(0, if cpr.w > 0.0 { cpr.w - 26.0 } else { -100.0 }, 12.0, 14.0, 14.0); // top right, out of the text's way
            {
                let n = self.node(ar);
                n.tx = 3.0 * st.hover;
                n.ty = -3.0 * st.hover;
                n.opacity = fmax(0.001, st.hover); // appears with the hover, not repeated on every card at rest
            }
            self.open(ar);
            let tm = self.c(Token::TextMuted);
            self.icon_node(icons::ARROW_UP_RIGHT, 14.0, tm);
            self.close();
            self.close();
            self.focus_ring(c, if r.focus_visible { 1.0 } else { 0.0 });
        }
        self.close();
        self.last_id = id;
        clicked
    }

    // ---- model picker ----

    fn model_item(&mut self, m: &Model, checked: bool) -> bool {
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
        let id = self.make_id(if m.name.is_empty() { "model" } else { m.name });
        let r = self.interact(id, 0);
        let mut hl = false;
        if let Some(nav) = nav {
            if r.hovered && (self.mx != self.pmx || self.my != self.pmy || !nav.keyboard) {
                nav.highlight = index;
                nav.keyboard = false;
            }
            hl = nav.highlight == index;
        }
        let hv = self.st::<f32>(id);
        self.tween(hv, if hl { 1.0 } else { 0.0 }, T_HIGHLIGHT);
        let hvv = *hv;
        let n = self.node_new(id);
        let rp = self.theme.radius_panel;
        let active = self.c(Token::Active);
        {
            let pt = self.tune(self.theme.pads.model_item, Pad::NONE, None);
            let nd = self.node(n);
            nd.dir = Dir::Row as u8;
            nd.align = Align::Center as u8;
            nd.gap = 10.0;
            nd.pad[0] = 8.0;
            nd.pad[2] = 8.0;
            nd.pad[1] = 10.0;
            nd.pad[3] = 10.0;
            pt.apply(&mut nd.pad);
            nd.w = FILL;
            nd.self_align = Align::Stretch as u8;
            nd.radius = corners(fmax(6.0, rp - 6.0));
            nd.bg = alpha(active, hvv);
        }
        self.mark_interactive(n, 0);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(n);
        let ts = self.c(Token::TextSecondary);
        if let Some(ic) = m.icon {
            self.icon_node(ic, 16.0, ts);
        }
        let col = self.node_new(0);
        {
            let nd = self.node(col);
            nd.w = FILL;
            nd.gap = 1.0;
        }
        self.open(col);
        let top = self.node_new(0);
        {
            let nd = self.node(top);
            nd.dir = Dir::Row as u8;
            nd.gap = 6.0;
            nd.align = Align::Center as u8;
        }
        self.open(top);
        let fg = self.c(Token::Foreground);
        let fs = self.fsz(self.theme.text_sm);
        let t = self.text_node(pr(m.name), FONT_MEDIUM, fs, fg, false);
        self.node(t).line_height = 1.35;
        if let Some(bd) = m.badge {
            self.badge(bd, BadgeOpts { size: ControlSize::Sm, tone: Tone::Accent, ..Default::default() });
        }
        self.close();
        if let Some(d) = m.detail {
            let fs = self.fsz(self.theme.text_xs);
            let tm = self.c(Token::TextMuted);
            let dt = self.text_node(pr(d), FONT_BODY, fs, tm, true);
            self.node(dt).line_height = 1.4;
        }
        self.close();
        if checked {
            self.icon_node(icons::CHECK, 16.0, fg);
        }
        self.close();
        let chosen = r.clicked || (hl && self.key_pressed(Key::Enter));
        if chosen {
            self.close_all_popups();
            self.kpressed[Key::Enter as usize] = 0;
        }
        chosen
    }

    /// A button with the current model's name that opens a list of models. Returns true when
    /// another model was picked.
    pub fn model_picker(&mut self, id_str: &str, models: &[Model], selected: Option<&mut i32>, o: ModelPickerOpts) -> bool {
        let count = models.len() as i32;
        let id = self.make_id(id_str);
        let pid = id ^ 0x30DE;
        let pi = self.popup_get(pid, true);
        let open = pi.is_some_and(|i| self.popups[i].open);
        let mut sel = selected.as_deref().copied().unwrap_or(0);
        if sel < 0 || sel >= count {
            sel = 0;
        }
        let r = self.interact(id, IF_FOCUSABLE);
        let key = self.focus == id && self.focus_visible && (self.key_pressed(Key::Enter) || self.key_pressed(Key::Space));
        if r.clicked && !(open && key) {
            if let Some(i) = pi {
                let now = self.popups[i].open;
                self.popup_set(pid, !now);
                self.popups[i].at_mouse = false;
            }
        }
        let hv = self.st::<f32>(id);
        self.tween(hv, if r.hovered || open { 1.0 } else { 0.0 }, T_HOVER);
        let hvv = *hv;
        let b = self.node_new(id);
        let (hover, smuted, fg, border) = (self.c(Token::Hover), self.c(Token::SurfaceMuted), self.c(Token::Foreground), self.c(Token::Border));
        let rc = self.theme.radius_control;
        {
            let pt = self.tune(self.theme.pads.model_picker, o.padding, o.density);
            let bn = self.node(b);
            bn.dir = Dir::Row as u8;
            bn.align = Align::Center as u8;
            bn.gap = 6.0;
            bn.h = px(30.0);
            bn.pad[1] = 8.0;
            bn.pad[3] = 10.0;
            pt.apply(&mut bn.pad);
            bn.radius = corners(fmin(rc, 30.0 * 0.5));
            bn.bg = if o.ghost { alpha(hover, hvv * 1.4) } else { mix(smuted, fg, 0.04 * hvv) };
            if !o.ghost {
                bn.border = 1.0;
                bn.border_color = border;
            }
            bn.self_align = ALIGN_NOSTRETCH;
        }
        self.mark_interactive(b, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(b);
        let ts = self.c(Token::TextSecondary);
        if count > 0 {
            if let Some(ic) = models[sel as usize].icon {
                self.icon_node(ic, 14.0, ts);
            }
        }
        let fs = self.fsz(self.theme.text_sm);
        let name = if count > 0 && !models[sel as usize].name.is_empty() { models[sel as usize].name } else { "Model" };
        let t = self.text_node(pr(name), FONT_MEDIUM, fs, fg, false);
        self.node(t).line_height = 1.3;
        let tm = self.c(Token::TextMuted);
        self.chevron_node(if open { PI } else { 0.0 }, 13.0, tm);
        self.close();
        self.focus_ring(b, if r.focus_visible { 1.0 } else { 0.0 });
        let mut changed = false;
        let place = if o.placement as u8 != 0 { o.placement as u8 } else { Placement::TopStart as u8 };
        if self.popup_begin(pid, id, place, 300.0, 6.0, 0.0, true) {
            for k in 0..count {
                self.push_id_int(k);
                if self.model_item(&models[k as usize], k == sel) && k != sel {
                    sel = k;
                    changed = true;
                }
                self.pop_id();
            }
            self.popup_end();
        }
        if let Some(s) = selected {
            *s = sel;
        }
        self.last_id = id;
        changed
    }

    // ---- chat composer ----

    /// A prompt box: attachments, a text area that grows with its lines (Enter sends, Shift+Enter
    /// is a new line), an attach button, a model picker and a send / stop button.
    /// Returns COMPOSER_* flags.
    pub fn chat_composer(&mut self, id_str: &str, buf: &mut String, mut o: ComposerOpts) -> i32 {
        let mut result = 0;
        let id = self.make_id(id_str);
        let fid = id ^ 0xF1E1D;
        let st = self.st::<CmpState>(id);
        let mut bytes = std::mem::take(buf).into_bytes();
        let empty = !bytes.iter().any(|&c| c != b' ' && c != b'\n' && c != b'\t');
        let has_content = !empty || (o.send_with_attachments && !o.attachments.is_empty());
        let can_send = has_content && !o.send_disabled && !o.sending;
        // Enter sends; Shift+Enter is a new line
        if self.focus == fid && self.key_pressed(Key::Enter) && (self.mods & (MOD_SHIFT | MOD_CTRL | MOD_SUPER)) == 0 {
            self.kpressed[Key::Enter as usize] = 0;
            if can_send && !o.busy {
                result |= COMPOSER_SEND;
            }
        }
        if o.claim_arrows && self.focus == fid {
            self.kpressed[Key::Up as usize] = 0;
            self.kpressed[Key::Down as usize] = 0;
        }
        self.tween(&mut st.focus, if self.focus == fid { 1.0 } else { 0.0 }, T_FOCUS);
        if o.glass.is_some() {
            let (r, m) = (self.get_rect(id), self.mouse_pos());
            let over = m.x >= r.x && m.x < r.x + r.w && m.y >= r.y && m.y < r.y + r.h;
            let st = self.st::<CmpState>(id);
            self.tween(&mut st.hover, if over { 1.0 } else { 0.0 }, T_FOCUS);
        }
        let lit = {
            let st = self.st::<CmpState>(id);
            st.focus.max(st.hover)
        };
        if o.compact {
            return self.composer_compact(id_str, id, fid, buf, bytes, can_send, result, &o);
        }
        let bx = self.node_new(id);
        let dark = self.mode == ThemeMode::Dark;
        let (surface, fg, border, border_s) = (self.c(Token::Surface), self.c(Token::Foreground), self.c(Token::Border), self.c(Token::BorderStrong));
        let rs = self.theme.radius_surface;
        {
            let pt = self.tune(self.theme.pads.chat_composer, o.padding, o.density);
            let bn = self.node(bx);
            bn.w = if o.width.kind != SizeKind::Fit || o.width.value != 0.0 { o.width } else { FILL };
            bn.gap = 4.0;
            bn.pad = [crate::ctx::TEXTAREA_PAD; 4];
            pt.apply(&mut bn.pad);
            bn.radius = corners(rs);
            bn.bg = if dark { mix(surface, fg, 0.04) } else { surface };
            bn.border = 1.0;
            bn.border_color = mix(border, border_s, st.focus);
            bn.elevation = Elevation::Raised;
            bn.elevation_alpha = 0.6 + 0.4 * st.focus;
            if let Some(g) = o.glass {
                bn.bg = g.tint;
                bn.border_color = mix(g.border, g.border_lit, lit);
                bn.elevation = Elevation::None;
                bn.backdrop_blur = g.blur;
            }
        }
        self.open(bx);
        self.push_id(id_str);
        // attachments
        if !o.attachments.is_empty() {
            let row = self.node_new(0);
            {
                let pt = self.tune(self.theme.pads.chat_composer_attachments, Pad::NONE, None);
                let n = self.node(row);
                n.dir = Dir::Row as u8;
                n.gap = 6.0;
                n.flags |= NF_WRAP;
                n.w = FILL;
                n.pad[1] = 2.0;
                n.pad[3] = 2.0;
                n.pad[2] = 4.0;
                pt.apply(&mut n.pad);
            }
            self.open(row);
            for (k, a) in o.attachments.iter().enumerate() {
                let chip = self.node_new(0);
                let r_item = fmax(6.0, self.theme.radius_panel - 6.0);
                let (smuted, bsub) = (self.c(Token::SurfaceMuted), self.c(Token::BorderSubtle));
                {
                    let pt = self.tune(self.theme.pads.chat_composer_chip, Pad::NONE, None);
                    let cn = self.node(chip);
                    cn.dir = Dir::Row as u8;
                    cn.align = Align::Center as u8;
                    cn.gap = 6.0;
                    cn.pad[0] = 4.0;
                    cn.pad[2] = 4.0;
                    cn.pad[3] = 6.0;
                    cn.pad[1] = 4.0;
                    pt.apply(&mut cn.pad);
                    cn.radius = corners(r_item);
                    cn.bg = if dark { mix(surface, fg, 0.08) } else { smuted };
                    cn.border = 1.0;
                    cn.border_color = bsub;
                }
                self.open(chip);
                let ib = self.node_new(0);
                {
                    let n = self.node(ib);
                    n.w = px(24.0);
                    n.h = px(24.0);
                    n.radius = corners(R_SMALL);
                    n.bg = surface;
                    n.dir = Dir::Stack as u8;
                    n.align = Align::Center as u8;
                    n.justify = Justify::Center as u8;
                }
                self.open(ib);
                match o.thumbs.get(k).copied().filter(|&t| t != 0) {
                    Some(t) => self.image(t, ImageOpts { width: px(24.0), height: px(24.0), radius: R_SMALL, ..Default::default() }),
                    None => {
                        let ts = self.c(Token::TextSecondary);
                        self.icon_node(icons::FILE_TEXT, 14.0, ts);
                    }
                }
                self.close();
                let fs = self.fsz(self.theme.text_xs + 0.5);
                let t = self.text_node(pr(a), FONT_MEDIUM, fs, fg, false);
                {
                    let n = self.node(t);
                    n.line_height = 1.3;
                    n.max_w = 160.0;
                }
                let xo = ButtonOpts { variant: ButtonVariant::Ghost, size: ControlSize::Sm, tooltip: Some("Remove"), ..Default::default() };
                self.push_id_int(k as i32);
                if self.icon_button(icons::X, xo) {
                    result |= COMPOSER_REMOVE;
                    if let Some(rm) = o.removed.as_deref_mut() {
                        *rm = k as i32;
                    }
                }
                self.pop_id();
                let ln = self.last_node as usize;
                self.nodes[ln].w = px(22.0);
                self.nodes[ln].h = px(22.0);
                self.close();
            }
            self.close();
        }
        // the text grows with its lines
        let size = self.fsz(self.theme.text_body);
        let line_h = size * 1.5;
        let fr = self.prev_rect(fid ^ 0xED17);
        let mut lines = 1;
        if fr.w > 0.0 {
            lines = self.edit_lines(FONT_BODY, size, &bytes, fr.w).len() as i32;
        }
        let maxl = if o.max_lines > 0 { o.max_lines } else { 8 };
        lines = lines.clamp(o.min_lines.clamp(1, maxl), maxl);
        let io = InputOpts { placeholder: Some(o.placeholder.unwrap_or("Ask anything")), height: lines as f32 * line_h + 12.0, width: FILL, ..Default::default() };
        let cap = if o.max_len > 0 { o.max_len + 1 } else { usize::MAX / 2 };
        self.text_field(fid, &mut bytes, cap, &io, true, true, None);
        *buf = String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
        // toolbar
        let bar = self.node_new(0);
        {
            let n = self.node(bar);
            n.dir = Dir::Row as u8;
            n.align = Align::Center as u8;
            n.gap = 6.0;
            n.w = FILL;
        }
        self.open(bar);
        if !o.no_attach {
            let bo = ButtonOpts { variant: ButtonVariant::Outline, size: ControlSize::Sm, tooltip: Some("Attach files"), ..Default::default() };
            if self.icon_button(icons::PLUS, bo) {
                result |= COMPOSER_ATTACH;
            }
            let ln = self.last_node as usize;
            self.nodes[ln].radius = corners(rs - 10.0); // concentric with the composer (pad 10)
        }
        if !o.models.is_empty() {
            let mo = ModelPickerOpts { ghost: true, ..Default::default() };
            if self.model_picker("model", o.models, o.model.as_deref_mut(), mo) {
                result |= COMPOSER_MODEL;
            }
        }
        self.spacer();
        // send / stop
        let sid = id ^ 0x5E7D;
        let can = o.busy || can_send;
        let sr = self.interact(sid, IF_FOCUSABLE);
        if (sr.clicked || sr.keyboard_activate) && can {
            result |= if o.busy { COMPOSER_STOP } else { COMPOSER_SEND };
        }
        if st.send.x <= 0.0 {
            st.send.x = 1.0;
        }
        self.spring(&mut st.send, if sr.pressed { 0.88 } else { 1.0 }, SPRING_SNAPPY);
        let sb = self.node_new(sid);
        let neutral = self.accent == Accent::Neutral;
        let (bgc, ctrl_track) = (self.c(Token::Background), self.c(Token::ControlTrack));
        let on_bg = if neutral { fg } else { self.c(Token::Accent) };
        let on_fg = if neutral { bgc } else { self.c(Token::AccentForeground) };
        {
            let sn = self.node(sb);
            sn.w = px(32.0);
            sn.h = px(32.0);
            sn.radius = corners(rs - 10.0);
            sn.dir = Dir::Stack as u8;
            sn.align = Align::Center as u8;
            sn.justify = Justify::Center as u8;
            sn.bg = if can { mix(on_bg, bgc, if sr.hovered { 0.12 } else { 0.0 }) } else { ctrl_track };
            if can {
                sn.elevation = Elevation::Resting;
                sn.elevation_alpha = 1.0;
            }
            sn.scale = st.send.x;
        }
        if can {
            self.set_sheen(sb, None);
        }
        self.mark_interactive(sb, IF_FOCUSABLE);
        if sr.hovered && can {
            self.set_cursor(Cursor::Hand);
        }
        self.open(sb);
        if o.busy {
            let sq = self.leaf(0, px(10.0), px(10.0));
            let n = self.node(sq);
            n.radius = corners(2.5);
            n.bg = on_fg;
        } else if o.sending {
            let tm = self.c(Token::TextMuted);
            self.spinner_node(14.0, tm);
        } else {
            let tm = self.c(Token::TextMuted);
            self.icon_node(icons::ARROW_UP, 16.0, if can { on_fg } else { tm });
        }
        self.close();
        self.focus_ring(sb, if sr.focus_visible { 1.0 } else { 0.0 });
        self.last_id = sid;
        self.tooltip(if o.busy { "Stop" } else { o.send_tooltip.unwrap_or("Send") });
        self.close();
        self.pop_id();
        self.close();
        self.last_id = id;
        result
    }

    /// The compact one-row form of `chat_composer`.
    #[allow(clippy::too_many_arguments)]
    fn composer_compact(&mut self, id_str: &str, id: Id, fid: Id, buf: &mut String, mut bytes: Vec<u8>, can_send: bool, mut result: i32, o: &ComposerOpts) -> i32 {
        let st = self.st::<CmpState>(id);
        let (border, border_s, muted, fg, hover) = (self.c(Token::Border), self.c(Token::BorderStrong), self.c(Token::TextMuted), self.c(Token::Foreground), self.c(Token::Hover));
        let bx = self.node_new(id);
        {
            let pt = self.tune(Pad::NONE, o.padding, o.density);
            let bn = self.node(bx);
            bn.w = if o.width.kind != SizeKind::Fit || o.width.value != 0.0 { o.width } else { FILL };
            bn.h = px(42.0);
            bn.dir = Dir::Row as u8;
            bn.align = Align::Center as u8;
            bn.gap = 8.0;
            bn.pad = [0.0, 6.0, 0.0, 12.0];
            pt.apply(&mut bn.pad);
            bn.radius = corners(10.0);
            bn.border = 1.0;
            bn.border_color = mix(border, border_s, st.focus);
        }
        self.open(bx);
        self.push_id(id_str);
        if let Some(ic) = o.lead_icon {
            self.icon_node(ic, 14.0, muted);
        }
        let io = InputOpts { placeholder: Some(o.placeholder.unwrap_or("Ask anything")), height: 40.0, width: FILL, ..Default::default() };
        let cap = if o.max_len > 0 { o.max_len + 1 } else { usize::MAX / 2 };
        self.text_field(fid, &mut bytes, cap, &io, false, true, None);
        *buf = String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
        // a plain icon send / stop button
        let sid = id ^ 0x5E7D;
        let can = o.busy || can_send;
        let sr = self.interact(sid, IF_FOCUSABLE);
        if (sr.clicked || sr.keyboard_activate) && can {
            result |= if o.busy { COMPOSER_STOP } else { COMPOSER_SEND };
        }
        let st = self.st::<CmpState>(id);
        self.tween(&mut st.hover, if sr.hovered && can { 1.0 } else { 0.0 }, T_HOVER);
        let hv = st.hover;
        let sb = self.node_new(sid);
        {
            let sn = self.node(sb);
            sn.w = px(30.0);
            sn.h = px(30.0);
            sn.radius = corners(7.0);
            sn.dir = Dir::Stack as u8;
            sn.align = Align::Center as u8;
            sn.justify = Justify::Center as u8;
            sn.bg = alpha(hover, hv);
        }
        self.mark_interactive(sb, IF_FOCUSABLE);
        if sr.hovered && can {
            self.set_cursor(Cursor::Hand);
        }
        self.open(sb);
        let ic = if can { fg } else { muted };
        if o.busy {
            let sq = self.leaf(0, px(10.0), px(10.0));
            let n = self.node(sq);
            n.radius = corners(2.5);
            n.bg = fg;
        } else if o.sending {
            self.spinner_node(14.0, muted);
        } else {
            self.icon_node(o.send_icon.unwrap_or(icons::SEND), 16.0, ic);
        }
        self.close();
        self.focus_ring(sb, if sr.focus_visible { 1.0 } else { 0.0 });
        self.last_id = sid;
        self.tooltip(if o.busy { "Stop" } else { o.send_tooltip.unwrap_or("Send") });
        self.pop_id();
        self.close();
        self.last_id = id;
        result
    }

    /// The selection of a chat composer as byte offsets `(anchor, cursor)`; the caret is `cursor`
    /// when they are equal. None before the first frame. `id_str` as given to `chat_composer`.
    pub fn composer_caret(&mut self, id_str: &str) -> Option<(usize, usize)> {
        let id = self.make_id(id_str) ^ 0xF1E1D;
        self.edit_caret(id)
    }

    /// True while the composer's text field has keyboard focus.
    pub fn composer_focused(&mut self, id_str: &str) -> bool {
        let id = self.make_id(id_str) ^ 0xF1E1D;
        self.focus == id
    }

    /// Moves the composer's caret / selection (byte offsets, clamped to the text) and focuses it.
    pub fn set_composer_caret(&mut self, id_str: &str, anchor: usize, cursor: usize) {
        let id = self.make_id(id_str) ^ 0xF1E1D;
        self.set_edit_caret(id, anchor, cursor);
    }

    // ---- voice orb ----

    /// A glowing orb for voice mode: idle, listening, thinking or speaking. `level` (0..1) is
    /// the audio level. Returns true when clicked.
    pub fn voice_orb(&mut self, id_str: &str, state: VoiceState, level: f32, o: VoiceOrbOpts) -> bool {
        let id = self.make_id(id_str);
        let r = self.interact(id, IF_FOCUSABLE);
        let st = self.st::<OrbState>(id);
        if !st.init {
            st.state_t[(state as usize) & 3] = 1.0;
            st.scale.x = 1.0;
            st.init = true;
        }
        for k in 0..4 {
            self.tween(&mut st.state_t[k], if k == state as usize { 1.0 } else { 0.0 }, T_STATE);
        }
        self.spring(&mut st.level, clampf(level, 0.0, 1.0), (0.18, 0.0));
        self.spring(&mut st.scale, if r.pressed { PRESS } else { 1.0 }, SPRING_SNAPPY);
        let size = if o.size > 0.0 { o.size } else { 160.0 };
        let n = self.leaf(id, px(size), px(size));
        {
            let nd = self.node(n);
            nd.scale = st.scale.x;
            nd.self_align = Align::Center as u8;
        }
        let t = if self.theme.motion > 0.0 { (self.time % 10000.0) as f32 } else { 0.0 };
        let lvl = st.level.x;
        let w = st.state_t;
        let base = if o.color.is_set() {
            self.color_of(o.color)
        } else if self.accent == Accent::Neutral {
            rgba(0x4f, 0x7c, 0xf6, 255)
        } else {
            self.c(Token::Accent)
        };
        // every tone comes from the accent: a lighter core and a deeper edge, no borrowed hues
        let white = rgba(255, 255, 255, 255);
        let b = mix(base, white, 0.28);
        let c = mix(base, white, 0.5);
        let hover = if r.hovered { 1.0 } else { 0.0 };
        self.node(n).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| paint_orb(ui, k, t, lvl, w, base, b, c, hover)));
        self.mark_interactive(n, IF_FOCUSABLE);
        self.focus_ring(n, if r.focus_visible { 1.0 } else { 0.0 });
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        if self.theme.motion > 0.0 {
            self.animating = true;
        }
        self.last_id = id;
        r.clicked || r.keyboard_activate
    }
}

fn orb_blob(ui: &mut Ctx, c: Vec2, r: f32, amp: f32, t: f32, seed: f32, inner: Color, outer: Color, edged: bool) {
    const N: usize = 72;
    let mut v = [CVert::default(); N + 1];
    let mut idx = [0u32; N * 3];
    let mut edge = [Vec2::default(); N];
    v[0] = CVert { x: c.x, y: c.y, c: inner };
    for i in 0..N {
        let a = 2.0 * PI * i as f32 / N as f32;
        let k = 1.0 + amp * (0.55 * (a * 3.0 + t * 1.7 + seed).sin() + 0.3 * (a * 5.0 - t * 2.3 + seed * 2.0).sin() + 0.15 * (a * 2.0 + t * 0.9).sin());
        edge[i] = vec2(c.x + a.cos() * r * k, c.y + a.sin() * r * k);
        v[i + 1] = CVert { x: edge[i].x, y: edge[i].y, c: outer };
    }
    for i in 0..N {
        idx[i * 3] = 0;
        idx[i * 3 + 1] = (i + 1) as u32;
        idx[i * 3 + 2] = ((i + 1) % N + 1) as u32;
    }
    ui.draw_triangles(&v, &idx);
    if edged {
        ui.draw_polyline(&edge, 1.2, alpha(outer, 0.8), true); // a soft edge
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_orb(ui: &mut Ctx, k: usize, t: f32, level: f32, w: [f32; 4], a: Color, b: Color, cc: Color, hover: f32) {
    let r = ui.nodes[k].rect;
    let c = vec2(r.x + r.w * 0.5, r.y + r.h * 0.5);
    let rr0 = r.w * 0.34;
    let (idle, listen, think, speak) = (w[VoiceState::Idle as usize], w[VoiceState::Listening as usize], w[VoiceState::Thinking as usize], w[VoiceState::Speaking as usize]);
    let breath = 1.0 + 0.025 * (t * 1.6).sin() * idle;
    let pulse = 1.0 + (0.1 * speak + 0.05 * listen) * level;
    let amp = 0.03 + 0.05 * idle * 0.3 + (0.09 * listen + 0.06 * speak) * (0.3 + level);
    // glow
    let gr = rr0 * 1.05 * pulse;
    ui.draw_shadow(rect(c.x - gr, c.y - gr, gr * 2.0, gr * 2.0), corners(gr), rr0 * 0.55, 0.0, vec2(0.0, 0.0), alpha(a, 0.14 + 0.1 * hover + 0.3 * level * (listen + speak))); // the glow reports the level
    let rr = rr0 * breath * pulse;
    let black = rgba(0, 0, 0, 255);
    let white = rgba(255, 255, 255, 255);
    // one silhouette; the color inside drifts in swirls that fade out before they reach the edge
    orb_blob(ui, c, rr, amp, t, 0.0, b, mix(a, black, 0.08), true);
    let sa = t * 0.7;
    let sb = t * 0.55 + 2.4;
    orb_blob(ui, vec2(c.x + sa.cos() * rr0 * 0.2, c.y + sa.sin() * rr0 * 0.2), rr * 0.56, amp * 1.6, t * 1.2, 2.1, alpha(cc, 0.85), alpha(cc, 0.0), false);
    orb_blob(ui, vec2(c.x + sb.cos() * rr0 * 0.22, c.y + sb.sin() * rr0 * 0.22), rr * 0.5, amp * 1.4, t * 0.9, 4.2, alpha(mix(a, black, 0.18), 0.55), alpha(a, 0.0), false);
    orb_blob(ui, vec2(c.x - rr0 * 0.08, c.y - rr0 * 0.1), rr * 0.62, amp, t * 0.8, 5.3, alpha(white, 0.42), alpha(white, 0.0), false);
    // a soft specular light, upper left, like glass catching a lamp
    let hs = rr * 0.42;
    let hl = rect(c.x - rr * 0.42 - hs * 0.5, c.y - rr * 0.46 - hs * 0.5, hs, hs * 0.8);
    ui.draw_shadow(hl, corners(hs * 0.45), hs * 0.55, 0.0, vec2(0.0, 0.0), alpha(white, 0.38));
    // thinking: a ring of dots sweeping around
    if think > 0.01 {
        for k in 0..12 {
            let ang = t * 2.4 + k as f32 * (2.0 * PI / 12.0);
            let fade = 0.5 + 0.5 * (t * 4.0 - k as f32 * 0.6).sin();
            ui.draw_circle(vec2(c.x + ang.cos() * rr0 * 1.28, c.y + ang.sin() * rr0 * 1.28), 2.2, alpha(a, think * (0.25 + 0.6 * fade)));
        }
    }
}

impl Ctx {
    fn ai_shimmer(&mut self, text: &str, font: Font, size: f32, nowrap: bool, color: Color) {
        self.shimmer_text(text, crate::motion::TextFxOpts { font, size, color, nowrap, ..Default::default() });
    }

    fn ai_loader_dots(&mut self, size: f32, color: Color) {
        self.loader(crate::motion::LoaderOpts { style: crate::motion::LoaderStyle::Dots, size, color });
    }
}
