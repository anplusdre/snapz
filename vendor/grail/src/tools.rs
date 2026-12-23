//! Tool panels: a property inspector and a log console.
use crate::ctx::*;
use crate::layout::*;
use crate::theme::{alpha, mix};
use crate::widgets::ScrollState;
use crate::*;
use std::rc::Rc;

fn tools_accent(ui: &Ctx) -> Color {
    if ui.accent == Accent::Neutral {
        ui.c(Token::Foreground)
    } else {
        ui.c(Token::Accent)
    }
}

// ===========================================================================
// Property inspector
// ===========================================================================

const INSP_GAP: f32 = 12.0; // between the label and the editor column
const INSP_ROW: f32 = 36.0; // rows are as tall as the controls in them
const INSP_STACK: f32 = 380.0; // narrower than this, rows stack
const INSP_SLOT: u32 = 0x1D5EC7A1;

#[derive(Default)]
struct InspState {
    ratio: f32,
    press_x: f32,
    start_w: f32,
    hover: f32,
}

#[derive(Clone, Copy, Default)]
struct InspBuild {
    id: Id,
    resize_id: Id,
    label_w: f32,
    width: f32,
    height: f32,
    /// too narrow for two columns: labels sit above their editors
    stacked: bool,
    /// a group body is open and must be closed
    group_open: bool,
    /// it pushed a disabled scope (animating closed)
    group_disabled: bool,
    groups: i32,
}

#[derive(Default)]
struct InspSlot {
    b: InspBuild,
    active: bool,
    frame: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct InspectorOpts {
    /// default fill
    pub width: Size,
    /// initial label column in points, default 38% of the width
    pub label_width: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PropOpts<'a> {
    /// number and vector rows; both 0 = unbounded
    pub min: f32,
    pub max: f32,
    /// drag and arrow step, default 1/100 of the range (0.1 unbounded)
    pub step: f32,
    /// printf format, default from the step ("%.2f" for 0.01)
    pub format: Option<&'a str>,
    /// unit after the value, e.g. "px" or "deg"
    pub suffix: Option<&'a str>,
    /// text rows
    pub placeholder: Option<&'a str>,
    /// shown on the label
    pub tooltip: Option<&'a str>,
    pub disabled: bool,
    /// bool rows: a checkbox instead of a switch
    pub checkbox: bool,
    /// text rows: most bytes the text may hold; 0 = unlimited
    pub max_len: usize,
}

#[derive(Default)]
struct InspGroupState {
    t: Spring,
    hover: f32,
    content_h: f32,
    init: bool,
}

#[derive(Default)]
struct PropDrag {
    press_x: f32,
    start: f32,
    moved: bool,
}

impl Ctx {
    fn insp_current(&mut self) -> Option<&'static mut InspBuild> {
        let frame = self.frame;
        let s = self.st::<InspSlot>(INSP_SLOT);
        if s.active && s.frame == frame {
            Some(&mut s.b)
        } else {
            None
        }
    }

    /// A property inspector: labelled rows in folding groups, a label column on the
    /// left (drag the line between the columns to resize it) and an editor on the
    /// right. Groups end at the next group or at `inspector_end`.
    pub fn inspector_begin(&mut self, id_str: &str, o: InspectorOpts) -> bool {
        let id = self.make_id(id_str);
        let st = self.st::<InspState>(id ^ 0x15EC0);
        let pr = self.prev_rect(id);
        let mut b = InspBuild {
            id,
            resize_id: id ^ 0x1E5A7,
            width: pr.w,
            height: pr.h,
            ..Default::default()
        };
        // the label column keeps its share of the width; dragging the line between
        // the columns changes that share
        let w = pr.w;
        if st.ratio <= 0.0 && w > 0.0 {
            st.ratio = if o.label_width > 0.0 {
                o.label_width / w
            } else {
                0.38
            };
        }
        let mut lw = if w > 0.0 {
            st.ratio * w
        } else if o.label_width > 0.0 {
            o.label_width
        } else {
            120.0
        };
        let rr = self.interact(b.resize_id, IF_DRAG);
        if rr.hovered && self.mpressed[0] {
            st.press_x = self.mx;
            st.start_w = lw;
        }
        if rr.active && self.mdown[0] && w > 0.0 {
            lw = st.start_w + self.mx - st.press_x;
        }
        if w > 0.0 {
            let lo = fmin(56.0, w * 0.3);
            let hi = fmax(lo, w - 160.0);
            lw = clampf(lw, lo, hi);
            if rr.active {
                st.ratio = lw / w; // a narrow moment does not change the share
            }
        }
        b.stacked = w > 0.0 && w < INSP_STACK;
        if rr.hovered || rr.active {
            self.set_cursor(Cursor::ResizeEw);
        }
        self.tween(
            &mut st.hover,
            if rr.hovered || rr.active { 1.0 } else { 0.0 },
            T_HOVER,
        );
        b.label_w = lw.round();
        let outer = self.node_new(id);
        {
            let on = self.node(outer);
            on.w = if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            };
            on.gap = 0.0;
        }
        self.open(outer);
        self.push_id(id_str);
        let frame = self.frame;
        let s = self.st::<InspSlot>(INSP_SLOT);
        s.b = b;
        s.active = true;
        s.frame = frame;
        true
    }

    /// Scope form of `inspector_begin` / `inspector_end`.
    pub fn inspector(&mut self, id_str: &str, o: InspectorOpts, f: impl FnOnce(&mut Ctx)) {
        if self.inspector_begin(id_str, o) {
            f(self);
            self.inspector_end();
        }
    }

    fn insp_close_group(&mut self, b: &mut InspBuild) {
        if !b.group_open {
            return;
        }
        if b.group_disabled {
            self.pop_disabled();
        }
        self.pop_id();
        self.close(); // content
        self.close(); // clip
        self.close(); // group
        b.group_open = false;
        b.group_disabled = false;
    }

    /// A folding group header. Build its rows only when this returns true (it
    /// stays true while the group animates closed). `open` may be None for a plain
    /// section that does not fold.
    pub fn inspector_group(&mut self, title: &str, mut open: Option<&mut bool>) -> bool {
        let mut b = self.insp_current();
        if let Some(b) = b.as_deref_mut() {
            self.insp_close_group(b);
        }
        let id = self.make_id(title) ^ 0x6A0B9;
        let st = self.st::<InspGroupState>(id);
        let has_open = open.is_some();
        let mut is_open = open.as_deref().copied().unwrap_or(true);
        let r = self.interact(id, if has_open { IF_FOCUSABLE } else { 0 });
        if let Some(o) = open.as_deref_mut() {
            if r.clicked {
                *o = !*o;
                is_open = *o;
            }
            if r.focus_visible {
                // arrows open and close, as in a tree
                if self.key_pressed(Key::Right) && !*o {
                    *o = true;
                    is_open = true;
                }
                if self.key_pressed(Key::Left) && *o {
                    *o = false;
                    is_open = false;
                }
            }
        }
        if !st.init {
            st.t.x = if is_open { 1.0 } else { 0.0 };
            st.init = true;
        }
        self.spring(&mut st.t, if is_open { 1.0 } else { 0.0 }, SPRING_EXPAND);
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        let t = clampf(st.t.x, 0.0, 1.0);
        let first = match b.as_deref() {
            Some(b) => b.groups == 0,
            None => {
                let cur = self.current();
                self.nodes[cur as usize].child_count == 0
            }
        };
        if let Some(b) = b.as_deref_mut() {
            b.groups += 1;
        }
        let wrap = self.node_new(0);
        self.node(wrap).w = FILL;
        self.node(wrap).self_align = Align::Stretch as u8;
        self.open(wrap);
        if !first {
            // hairlines between groups, none above the first
            let line = self.leaf(0, FILL, px(1.0));
            let c = self.c(Token::BorderSubtle);
            self.node(line).bg = c;
        }
        let head = self.node_new(id);
        {
            let r_item = fmax(6.0, self.theme.radius_panel - 6.0);
            let hn = self.node(head);
            hn.dir = Dir::Row as u8;
            hn.align = Align::Center as u8;
            hn.gap = 6.0;
            hn.w = FILL;
            hn.h = px(40.0);
            hn.radius = corners(r_item);
        }
        if has_open {
            self.mark_interactive(head, IF_FOCUSABLE);
            if r.hovered {
                self.set_cursor(Cursor::Hand);
            }
        }
        self.open(head);
        if has_open {
            let c = mix(
                self.c(Token::TextMuted),
                self.c(Token::Foreground),
                st.hover,
            );
            self.chevron_node((t - 1.0) * PI * 0.5, 14.0, c);
        }
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        let tt = self.text_node(
            &title.as_bytes()[..display_len(title)],
            FONT_MEDIUM,
            fs,
            fg,
            false,
        );
        self.node(tt).line_height = 1.3;
        self.node(tt).w = FILL;
        self.close();
        self.focus_ring(head, if r.focus_visible { 1.0 } else { 0.0 });
        if t <= 0.001 && !is_open {
            self.close(); // group
            return false;
        }
        // the body's height follows the spring; its natural height comes from the
        // previous frame
        let cid = id ^ 0xB0D7;
        let cr = self.prev_rect(cid);
        if cr.h > 0.0 {
            st.content_h = cr.h;
        }
        let clip = self.node_new(0);
        {
            let cn = self.node(clip);
            cn.w = FILL;
            // clip only while moving, so focus rings at the edges show when it rests
            if t < 0.999 && st.content_h > 0.0 {
                cn.h = px(st.content_h * t);
                cn.flags |= NF_CLIP;
            }
            cn.opacity = 0.25 + 0.75 * t;
        }
        self.open(clip);
        let content = self.node_new(cid);
        {
            let pt = self.tune(self.theme.pads.inspector_body, Pad::NONE, None);
            let ct = self.node(content);
            ct.gap = 6.0;
            ct.pad[2] = 14.0;
            pt.apply(&mut ct.pad);
            ct.w = FILL;
        }
        self.open(content);
        self.push_id(title);
        let closing = !is_open;
        if closing {
            self.push_disabled(true);
        }
        if let Some(b) = b.as_deref_mut() {
            b.group_open = true;
            b.group_disabled = closing;
        } else {
            // outside an inspector nothing closes the group later, so the header
            // stands alone and the rows follow it
            if closing {
                self.pop_disabled();
            }
            self.pop_id();
            self.close();
            self.close();
            self.close();
        }
        true
    }

    pub fn inspector_end(&mut self) {
        let Some(b) = self.insp_current() else { return };
        self.insp_close_group(b);
        if b.width > 0.0 && b.height > 0.0 && !b.stacked {
            // the line between the columns: drag it to resize the labels
            let h = self.absolute(
                b.resize_id,
                b.label_w + INSP_GAP * 0.5 - 4.0,
                0.0,
                8.0,
                b.height,
            );
            self.mark_interactive(h, IF_DRAG);
            let st = self.st::<InspState>(b.id ^ 0x15EC0);
            let hover = st.hover;
            let active = if self.active == b.resize_id { 1.0 } else { 0.0 };
            let line = self.c(Token::BorderStrong);
            let on = tools_accent(self);
            self.node(h).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let a = fmax(hover, active);
                if a <= 0.01 {
                    return;
                }
                let r = ui.nodes[k].rect;
                let c = mix(line, on, active);
                ui.draw_rect(
                    rect(r.x + r.w * 0.5 - 1.0, r.y + 4.0, 2.0, fmax(0.0, r.h - 8.0)),
                    corners(1.0),
                    alpha(c, a),
                );
            }));
        }
        self.pop_id();
        self.close();
        let id = b.id;
        let s = self.st::<InspSlot>(INSP_SLOT);
        s.active = false;
        self.last_id = id;
    }

    // ---- rows ----

    /// Opens [label][editor] and pushes the row's id scope. Returns the
    /// label's id (it can scrub number rows).
    fn prop_row_begin(&mut self, label: &str, o: &PropOpts, scrub_label: bool) -> Id {
        let b = self.insp_current().map(|b| *b);
        let lw = b.map_or(120.0, |b| b.label_w);
        let stacked = b.is_some_and(|b| b.stacked);
        let row = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.prop_row, Pad::NONE, None);
            let rn = self.node(row);
            rn.w = FILL;
            if stacked {
                rn.dir = Dir::Column as u8;
                rn.gap = 6.0;
                rn.pad[2] = 4.0;
                pt.apply(&mut rn.pad);
            } else {
                rn.dir = Dir::Row as u8;
                rn.align = Align::Center as u8;
                rn.gap = INSP_GAP;
                rn.min_h = INSP_ROW;
            }
        }
        self.open(row);
        self.push_id(label);
        if o.disabled {
            self.push_disabled(true);
        }
        let lid = self.make_id("#label");
        let ln = self.node_new(lid);
        let dis = self.is_disabled();
        {
            let lnn = self.node(ln);
            lnn.dir = Dir::Row as u8;
            lnn.align = Align::Center as u8;
            if stacked {
                lnn.w = FILL;
            } else {
                lnn.w = px(lw);
                lnn.h = px(INSP_ROW);
                lnn.flags |= NF_KEEP_W;
            }
            if dis {
                lnn.opacity = DISABLED;
            }
        }
        if scrub_label {
            self.mark_interactive(ln, 0);
        }
        self.open(ln);
        let fs = self.fsz(self.theme.text_body);
        let c = self.c(Token::TextSecondary);
        let t = self.text_node(
            &label.as_bytes()[..display_len(label)],
            FONT_BODY,
            fs,
            c,
            false,
        );
        self.node(t).line_height = 1.3;
        self.close();
        if let Some(tip) = o.tooltip {
            if rect_contains(self.prev_rect(lid), self.mx, self.my) && self.mouse_inside {
                self.tooltip_passive(lid, tip);
            }
        }
        let ed = self.node_new(0);
        {
            let en = self.node(ed);
            en.dir = Dir::Row as u8;
            en.align = Align::Center as u8;
            en.gap = 6.0;
            en.w = FILL;
        }
        self.open(ed);
        lid
    }

    fn prop_row_end(&mut self, o: &PropOpts) {
        self.close(); // editor
        if o.disabled {
            self.pop_disabled();
        }
        self.pop_id();
        self.close(); // row
    }

    /// The label of a number row scrubs like the field: drag sideways.
    fn prop_label_scrub(&mut self, lid: Id, v: &mut f32, min: f32, max: f32, step: f32) -> bool {
        if self.is_disabled() {
            return false;
        }
        let dr = self.st::<PropDrag>(lid ^ 0xD4A6);
        let r = self.interact(lid, IF_DRAG);
        let old = *v;
        if r.hovered && self.mpressed[0] {
            dr.press_x = self.mx;
            dr.start = *v;
            dr.moved = false;
        }
        if r.active && self.mdown[0] {
            let dx = self.mx - dr.press_x;
            if dx.abs() > 3.0 {
                dr.moved = true;
            }
            if dr.moved {
                let per_px = step
                    / if self.mods & MOD_SHIFT != 0 {
                        10.0
                    } else {
                        1.0
                    };
                let nv = ((dr.start + dx * per_px) / per_px).round() * per_px;
                *v = clampf(nv, min, max);
            }
        }
        if r.hovered || r.active {
            self.set_cursor(Cursor::ResizeEw);
        }
        *v != old
    }
}

/// (min, max, step, bounded)
fn prop_range(o: &PropOpts, def_step: f32) -> (f32, f32, f32, bool) {
    let bounded = o.max > o.min;
    let min = if bounded { o.min } else { -1e30 };
    let max = if bounded { o.max } else { 1e30 };
    let mut step = if o.step > 0.0 {
        o.step
    } else if bounded {
        (o.max - o.min) / 100.0
    } else {
        def_step
    };
    if step <= 0.0 {
        step = def_step;
    }
    (min, max, step, bounded)
}

fn prop_format<'a>(o: &PropOpts<'a>, step: f32) -> &'a str {
    if let Some(f) = o.format {
        return f;
    }
    if step >= 0.999 {
        "%.0f"
    } else if step >= 0.0999 {
        "%.1f"
    } else if step >= 0.00999 {
        "%.2f"
    } else {
        "%.3f"
    }
}

impl Ctx {
    /// After scrub: the field node it built, or -1 while it is being typed in.
    fn prop_scrub_node(&self, sid: Id) -> i32 {
        let last = self.nodes[self.current() as usize].last;
        if last >= 0 && self.nodes[last as usize].id == sid {
            last
        } else {
            -1
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn prop_scrub(
        &mut self,
        sid_str: &str,
        v: &mut f32,
        min: f32,
        max: f32,
        step: f32,
        bounded: bool,
        format: &str,
        suffix: Option<&str>,
        tint: Color,
        compact: bool,
    ) -> bool {
        let fmt = |x: f32| cfmt(format, x as f64);
        let so = ScrubOpts {
            step,
            format: Some(&fmt),
            suffix,
            width: FILL,
            ..Default::default()
        };
        let sid = self.make_id(sid_str);
        let disabled = self.is_disabled();
        let changed = self.scrub(sid_str, v, min, max, so);
        let n = self.prop_scrub_node(sid);
        if n >= 0 {
            let first = self.nodes[n as usize].first;
            let first_text = first >= 0 && (self.nodes[first as usize].flags & NF_TEXT) != 0;
            let pt = self.tune(self.theme.pads.prop_scrub, Pad::NONE, None);
            let bn = self.node(n);
            bn.min_w = 0.0;
            // an unbounded value has no place in a range: drop the range line
            // (the focus ring, painted after the children, stays)
            if !bounded && (bn.flags & NF_PAINT_AFTER) == 0 {
                bn.paint = None;
            }
            if compact {
                bn.pad[1] = 9.0;
                bn.pad[3] = 9.0;
                pt.apply(&mut bn.pad);
                bn.gap = 4.0;
            }
            if disabled {
                bn.opacity = DISABLED;
            }
            if tint.a != 0 && first_text {
                self.node(first).text_color = tint;
            }
        }
        changed
    }

    pub fn prop_float(&mut self, label: &str, value: &mut f32, o: PropOpts) -> bool {
        let (min, max, step, bounded) = prop_range(&o, 0.1);
        let old = *value;
        let lid = self.prop_row_begin(label, &o, true);
        self.prop_label_scrub(lid, value, min, max, step);
        self.prop_scrub(
            "##v",
            value,
            min,
            max,
            step,
            bounded,
            prop_format(&o, step),
            o.suffix,
            Color::TRANSPARENT,
            false,
        );
        self.prop_row_end(&o);
        *value != old
    }

    pub fn prop_int(&mut self, label: &str, value: &mut i32, o: PropOpts) -> bool {
        let (mut min, mut max, mut step, bounded) = prop_range(&o, 1.0);
        step = fmax(1.0, step.round());
        if !bounded {
            // the int range a float holds
            min = -2147483520.0;
            max = 2147483520.0;
        }
        let old = *value;
        let mut fv = *value as f32;
        let lid = self.prop_row_begin(label, &o, true);
        self.prop_label_scrub(lid, &mut fv, min, max, step);
        self.prop_scrub(
            "##v",
            &mut fv,
            min,
            max,
            step,
            bounded,
            o.format.unwrap_or("%.0f"),
            o.suffix,
            Color::TRANSPARENT,
            false,
        );
        self.prop_row_end(&o);
        if fv != old as f32 {
            *value = clampf(fv, min, max).round() as i32;
        }
        *value != old
    }

    pub fn prop_text(&mut self, label: &str, text: &mut String, o: PropOpts) -> bool {
        self.prop_row_begin(label, &o, false);
        let io = InputOpts {
            width: FILL,
            placeholder: o.placeholder,
            suffix: o.suffix,
            max_len: o.max_len,
            ..Default::default()
        };
        let f = self.input("##v", text, io);
        self.prop_row_end(&o);
        (f & CHANGED) != 0
    }

    pub fn prop_bool(&mut self, label: &str, value: &mut bool, o: PropOpts) -> bool {
        self.prop_row_begin(label, &o, false);
        let changed = if o.checkbox {
            self.checkbox_ex("##v", value, CheckOpts::default())
        } else {
            self.switch_ex("##v", value, CheckOpts::default())
        };
        self.prop_row_end(&o);
        changed
    }

    pub fn prop_enum(&mut self, label: &str, items: &[&str], index: &mut i32, o: PropOpts) -> bool {
        self.prop_row_begin(label, &o, false);
        let changed = self.select(
            "##v",
            items,
            index,
            SelectOpts {
                width: FILL,
                placeholder: o.placeholder,
                ..Default::default()
            },
        );
        self.prop_row_end(&o);
        changed
    }

    /// A swatch and hex value that opens the color picker.
    pub fn prop_color(&mut self, label: &str, value: &mut Color, o: PropOpts) -> bool {
        self.prop_row_begin(label, &o, false);
        let cid = self.make_id("##v");
        let changed = self.color_picker("##v", value);
        let n = self.nodes[self.current() as usize].last;
        if n >= 0 && self.nodes[n as usize].id == cid {
            let dis = self.is_disabled();
            let cn = self.node(n);
            cn.w = FILL; // the trigger lines up with the fields above and below
            if dis {
                cn.opacity = DISABLED;
            }
            let a = if self.focus == cid && self.focus_visible {
                1.0
            } else {
                0.0
            };
            self.focus_ring(n, a);
        }
        self.prop_row_end(&o);
        changed
    }

    /// Compact X, Y (Z, W) scrub fields side by side; `value` holds 2, 3 or 4 floats.
    pub fn prop_vec(&mut self, label: &str, value: &mut [f32], o: PropOpts) -> bool {
        const AXES: [&str; 4] = ["X##0", "Y##1", "Z##2", "W##3"];
        let components = value.len().clamp(1, 4);
        let (min, max, step, bounded) = prop_range(&o, 0.1);
        let fmt = prop_format(&o, step);
        // axis letters carry the usual axis hues, from the theme's tones
        let tints = [
            self.theme.tone_rose,
            self.theme.tone_green,
            self.theme.tone_sky,
            self.theme.tone_violet,
        ];
        let mut changed = false;
        self.prop_row_begin(label, &o, false);
        for k in 0..components {
            changed |= self.prop_scrub(
                AXES[k],
                &mut value[k],
                min,
                max,
                step,
                bounded,
                fmt,
                o.suffix,
                tints[k],
                true,
            );
        }
        self.prop_row_end(&o);
        changed
    }
}

// ===========================================================================
// Log buffer
// ===========================================================================

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum LogLevel {
    Trace = 0,
    Debug,
    #[default]
    Info,
    Warn,
    Error,
}

pub const LOG_LEVEL_COUNT: usize = 5;

#[derive(Clone, Copy, Debug, Default)]
pub struct LogLine {
    pub offset: u32,
    pub len: u32,
    pub time: f64,
    pub level: u8,
}

/// A ring of log lines in storage of fixed size. Appending never allocates;
/// when either the line records or the text bytes are full the oldest lines
/// are dropped. Lines longer than the text buffer are cut to fit.
#[derive(Clone, Debug, Default)]
pub struct LogBuffer {
    /// timestamp given to the next appended line (seconds)
    pub now: f64,
    lines: Vec<LogLine>,
    line_cap: i32,
    text: Vec<u8>,
    text_cap: u32,
    first: i32,
    count: i32,
    text_end: u32,
    total: u64,
    level_count: [i32; LOG_LEVEL_COUNT],
}

impl LogBuffer {
    /// `line_cap` line records and `text_cap` bytes of text.
    pub fn new(line_cap: usize, text_cap: usize) -> LogBuffer {
        let mut b = LogBuffer::default();
        if line_cap == 0 || text_cap == 0 {
            return b; // nothing can be stored
        }
        b.lines = vec![LogLine::default(); line_cap];
        b.line_cap = line_cap as i32;
        b.text_cap = if text_cap > 0x7FFF_FFFF {
            0x7FFF_FFFF
        } else {
            text_cap as u32
        };
        b.text = vec![0; b.text_cap as usize];
        b
    }

    /// Lines in the buffer.
    pub fn len(&self) -> usize {
        self.count as usize
    }
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
    /// Lines ever appended.
    pub fn total(&self) -> u64 {
        self.total
    }
    pub fn level_count(&self, level: LogLevel) -> i32 {
        self.level_count[level as usize]
    }

    fn drop_oldest(&mut self) {
        let l = self.lines[self.first as usize];
        if (l.level as usize) < LOG_LEVEL_COUNT && self.level_count[l.level as usize] > 0 {
            self.level_count[l.level as usize] -= 1;
        }
        self.first = (self.first + 1) % self.line_cap;
        self.count -= 1;
    }

    /// Room for a line of len bytes plus its terminator. Every line's text is
    /// contiguous; when it does not fit before the end it starts over at 0.
    /// Lines whose text the new one overwrites are dropped, oldest first: in age
    /// order the stored text runs from the oldest line's offset around to
    /// text_end, so the oldest line is always the next one in the way.
    fn reserve(&mut self, len: u32) -> u32 {
        let need = len + 1;
        if self.count >= self.line_cap {
            self.drop_oldest();
        }
        let mut start = self.text_end;
        if need > self.text_cap - start {
            // the tail past text_end is abandoned; any lines there are the oldest
            while self.count > 0 && self.lines[self.first as usize].offset >= start {
                self.drop_oldest();
            }
            start = 0;
        }
        while self.count > 0 {
            let o = self.lines[self.first as usize];
            if o.offset < start + need && o.offset + o.len + 1 > start {
                self.drop_oldest();
            } else {
                break;
            }
        }
        self.text_end = start + need;
        start
    }

    fn commit(&mut self, level: LogLevel, time: f64, off: u32, mut len: u32) {
        let s = &mut self.text[off as usize..];
        while len > 0 && (s[len as usize - 1] == b'\n' || s[len as usize - 1] == b'\r') {
            len -= 1;
        }
        for c in s[..len as usize].iter_mut() {
            if *c < 0x20 || *c == 0x7F {
                *c = b' ';
            }
        }
        s[len as usize] = 0;
        let idx = ((self.first + self.count) % self.line_cap) as usize;
        self.lines[idx] = LogLine {
            offset: off,
            len,
            time,
            level: level as u8,
        };
        self.count += 1;
        self.total += 1;
        self.level_count[level as usize] += 1;
    }

    /// Appends text stamped with `time` (`len` bytes, or None for all of it).
    pub fn append_text(&mut self, level: LogLevel, time: f64, text: &[u8], len: Option<usize>) {
        if self.lines.is_empty() || self.text_cap == 0 {
            return;
        }
        let mut n = len.map_or(text.len(), |l| l.min(text.len()));
        if n > self.text_cap as usize - 1 {
            n = self.text_cap as usize - 1; // a line longer than the whole buffer is cut
        }
        let off = self.reserve(n as u32);
        self.text[off as usize..off as usize + n].copy_from_slice(&text[..n]);
        self.commit(level, time, off, n as u32);
    }

    /// Appends one line stamped with `now`. Use `format!` for printf style lines.
    pub fn append(&mut self, level: LogLevel, text: &str) {
        let now = self.now;
        self.append_text(level, now, text.as_bytes(), None);
    }

    pub fn clear(&mut self) {
        self.first = 0;
        self.count = 0;
        self.text_end = 0;
        self.level_count = [0; LOG_LEVEL_COUNT];
    }

    /// Line i (0 = oldest), or None when out of range.
    pub fn get(&self, i: usize) -> Option<(&LogLine, &[u8])> {
        if i >= self.count as usize {
            return None;
        }
        let l = &self.lines[(self.first as usize + i) % self.line_cap as usize];
        Some((
            l,
            &self.text[l.offset as usize..(l.offset + l.len) as usize],
        ))
    }

    /// line number (total - count .. total - 1) to its record
    fn at(&self, seq: u64) -> Option<&LogLine> {
        let oldest = self.total - self.count as u64;
        if seq < oldest || seq >= self.total {
            return None;
        }
        Some(&self.lines[(self.first as usize + (seq - oldest) as usize) % self.line_cap as usize])
    }

    fn line_text(&self, l: &LogLine) -> &[u8] {
        &self.text[l.offset as usize..(l.offset + l.len) as usize]
    }
}

// ===========================================================================
// Log view
// ===========================================================================

/// bytes of a line that are measured and drawn; copy gets them all
const LOG_DRAW_MAX: i32 = 1024;

const LOG_TAGS: [&str; LOG_LEVEL_COUNT] = ["trace", "debug", "info", "warn", "error"];

#[derive(Clone, Copy, Debug, Default)]
pub struct LogViewOpts {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    /// default fill
    pub width: Size,
    /// default 320; negative fills the space
    pub height: f32,
    /// show each line's time as HH:MM:SS.mmm
    pub timestamps: bool,
    /// just the lines
    pub no_toolbar: bool,
    /// font size, default 12
    pub size: f32,
    /// cut long lines with an ellipsis at the view's right edge instead of scrolling sideways
    pub truncate: bool,
}

#[derive(Default)]
struct LogvState {
    init: bool,
    follow: bool,
    dragging: bool,
    levels: [bool; LOG_LEVEL_COUNT],
    search: String,
    /// the lines that pass the filter, as line numbers in ascending order
    buf_addr: usize,
    /// next line number to look at
    scanned: u64,
    mask: u32,
    applied: String,
    rows: Vec<u64>,
    /// selection and keyboard cursor, as line numbers
    has_sel: bool,
    has_cursor: bool,
    anchor: u64,
    cursor: u64,
    max_w: f32,
    hover: f32,
    copied_at: f64,
}

fn lower(c: u8) -> u8 {
    if c.is_ascii_uppercase() {
        c + 32
    } else {
        c
    }
}

/// case-insensitive (ASCII) search; the index of the first match or None
fn ci_find(h: &[u8], q: &[u8]) -> Option<usize> {
    if q.is_empty() {
        return Some(0);
    }
    let (hn, qn) = (h.len(), q.len());
    let mut i = 0;
    while i + qn <= hn {
        let mut k = 0;
        while k < qn && lower(h[i + k]) == lower(q[k]) {
            k += 1;
        }
        if k == qn {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Brings the filtered index up to date: drops lines that left the buffer,
/// scans new ones. Returns how many shown rows were dropped from the top.
fn logv_refresh(s: &mut LogvState, b: &LogBuffer, addr: usize) -> i32 {
    let mut mask = 0u32;
    for k in 0..LOG_LEVEL_COUNT {
        if s.levels[k] {
            mask |= 1 << k;
        }
    }
    let oldest = b.total - b.count as u64;
    let mut dropped = 0;
    if s.buf_addr != addr || s.mask != mask || s.applied != s.search || s.scanned > b.total {
        s.buf_addr = addr;
        s.mask = mask;
        s.applied = s.search.clone();
        s.rows.clear();
        s.scanned = oldest;
        s.max_w = 0.0;
    } else {
        let k = s.rows.iter().take_while(|&&r| r < oldest).count();
        if k > 0 {
            s.rows.drain(..k);
            dropped = k as i32;
        }
    }
    if s.scanned < oldest {
        s.scanned = oldest;
    }
    let q = s.applied.clone();
    let mut seq = s.scanned;
    while seq < b.total {
        if let Some(l) = b.at(seq) {
            if mask & (1 << l.level) != 0
                && (q.is_empty() || ci_find(b.line_text(l), q.as_bytes()).is_some())
            {
                s.rows.push(seq);
            }
        }
        seq += 1;
    }
    s.scanned = b.total;
    dropped
}

/// first shown row at or after line number seq
fn logv_lower(s: &LogvState, seq: u64) -> i32 {
    let (mut lo, mut hi) = (0usize, s.rows.len());
    while lo < hi {
        let m = (lo + hi) / 2;
        if s.rows[m] < seq {
            lo = m + 1;
        } else {
            hi = m;
        }
    }
    lo as i32
}

fn log_time(t: f64) -> String {
    let t = if !(t >= 0.0) || t > 1e12 { 0.0 } else { t }; // also NaN; unsigned keeps every field in range
    let ms = (t * 1000.0 + 0.5) as u64;
    let sec = ms / 1000;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        (sec / 3600) % 24,
        (sec / 60) % 60,
        sec % 60,
        ms % 1000
    )
}

/// cut at a character boundary
fn utf8_cut(s: &[u8], max: i32) -> i32 {
    let len = s.len() as i32;
    if len <= max {
        return len;
    }
    let mut n = max;
    while n > 0 && (s[n as usize] & 0xC0) == 0x80 {
        n -= 1;
    }
    n
}

struct LogvCommon {
    size: f32,
    x_time: f32,
    x_tag: f32,
    x_text: f32,
    timestamps: bool,
    truncate: bool,
    pad_r: f32,
    query: Vec<u8>,
    text: [Color; LOG_LEVEL_COUNT],
    tag: [Color; LOG_LEVEL_COUNT],
    tint: [Color; LOG_LEVEL_COUNT],
    muted: Color,
    sel: Color,
    hover: Color,
    matchc: Color,
    bar: Color,
}

struct LogvRow {
    text: Vec<u8>,
    more: i32,
    time: String,
    level: usize,
    selected: bool,
    cursor: bool,
    hover: f32,
}

fn paint_log_row(ui: &mut Ctx, n: usize, c: &LogvCommon, p: &LogvRow) {
    let r = ui.nodes[n].rect;
    if p.selected {
        ui.draw_rect(r, corners(0.0), c.sel);
    } else {
        if c.tint[p.level].a != 0 {
            ui.draw_rect(r, corners(0.0), c.tint[p.level]);
        }
        if p.hover > 0.0 {
            ui.draw_rect(r, corners(0.0), alpha(c.hover, p.hover));
        }
    }
    if p.cursor {
        ui.draw_rect(rect(r.x, r.y, 2.0, r.h), corners(0.0), c.bar);
    }
    let fh = ui.font_line_height(FONT_MONO, c.size);
    let ty = r.y + (r.h - fh) * 0.5;
    if c.timestamps {
        ui.draw_text_line(
            FONT_MONO,
            c.size,
            r.x + c.x_time,
            ty,
            c.muted,
            p.time.as_bytes(),
            true,
        );
    }
    ui.draw_text_line(
        FONT_MONO,
        c.size,
        r.x + c.x_tag,
        ty,
        c.tag[p.level],
        LOG_TAGS[p.level].as_bytes(),
        true,
    );
    let x = r.x + c.x_text;
    let qn = c.query.len();
    let avail = r.w - c.x_text - c.pad_r;
    if qn > 0 {
        // every match gets a quiet mark behind it
        let len = p.text.len();
        let mut from = 0usize;
        while from < len {
            let Some(at) = ci_find(&p.text[from..], &c.query) else {
                break;
            };
            let at = at + from;
            let end = len.min(at + qn);
            let x0 = ui.text_width(FONT_MONO, c.size, &p.text[..at], true);
            let mut x1 = ui.text_width(FONT_MONO, c.size, &p.text[..end], true);
            if c.truncate {
                if x0 >= avail {
                    break;
                }
                x1 = x1.min(avail);
            }
            ui.draw_rect(
                rect(x + x0 - 1.0, r.y + 3.0, x1 - x0 + 2.0, r.h - 6.0),
                corners(3.0),
                c.matchc,
            );
            from = if end > at { end } else { at + 1 };
        }
    }
    if c.truncate {
        ui.draw_text_ellipsis(
            FONT_MONO,
            c.size,
            x,
            ty,
            avail,
            c.text[p.level],
            &p.text,
            true,
        );
        return;
    }
    ui.draw_text_line(FONT_MONO, c.size, x, ty, c.text[p.level], &p.text, true);
    if p.more > 0 {
        let w = ui.text_width(FONT_MONO, c.size, &p.text, true);
        let m = format!("  ... {} more bytes", p.more);
        ui.draw_text_line(FONT_MONO, c.size, x + w, ty, c.muted, m.as_bytes(), true);
    }
}

impl Ctx {
    /// Copies the selected shown lines (or every shown line) as text.
    fn logv_copy(&mut self, s: &LogvState, b: &LogBuffer, timestamps: bool) {
        if self.platform.is_none() || s.rows.is_empty() {
            return;
        }
        let (mut lo, mut hi) = (0u64, u64::MAX);
        if s.has_sel {
            lo = s.anchor.min(s.cursor);
            hi = s.anchor.max(s.cursor);
        }
        let a = logv_lower(s, lo) as usize;
        let mut out: Vec<u8> = Vec::new();
        for &seq in &s.rows[a..] {
            if seq > hi {
                break;
            }
            let Some(l) = b.at(seq) else { continue };
            let tag = LOG_TAGS[l.level as usize];
            let head = if timestamps {
                format!("{} {:<5} ", log_time(l.time), tag)
            } else {
                format!("{:<5} ", tag)
            };
            out.extend_from_slice(head.as_bytes());
            out.extend_from_slice(b.line_text(l));
            out.push(b'\n');
        }
        out.pop(); // no newline after the last line
        let text = String::from_utf8_lossy(&out).into_owned();
        if let Some(p) = self.platform.as_mut() {
            p.set_clipboard(&text);
        }
    }

    /// The log console: toolbar (level filters, a search field that filters and
    /// highlights, Follow, Copy, Clear) over a virtualized list of lines. Click a
    /// line to select it, Shift+click for a range; with the list focused, arrows
    /// move, Shift+arrows extend, Ctrl+A selects all, Ctrl+C copies, Esc clears
    /// the selection, End follows again. `buf` may be None (an empty view).
    pub fn log_view(&mut self, id_str: &str, mut buf: Option<&mut LogBuffer>, o: LogViewOpts) {
        let empty_buf = LogBuffer::default(); // stands in for None: never written
        let id = self.make_id(id_str);
        let lid = id ^ 0x11575;
        let sid = id ^ 0x5C2011;
        let s = self.st::<LogvState>(id ^ 0x106B);
        if !s.init {
            s.levels = [true; LOG_LEVEL_COUNT];
            s.follow = true;
            s.init = true;
        }
        let size = self.fsz(if o.size > 0.0 { o.size } else { 12.0 });
        let row_h = (size * 1.8).round();
        let pt = self.tune(self.theme.pads.log_view, o.padding, o.density);
        let pad_y = pt.side(6.0, 0);
        let ss = self.st::<ScrollState>(sid);
        let view_h = if ss.view_h > 0.0 { ss.view_h } else { 300.0 };

        let outer = self.node_new(id);
        {
            let on = self.node(outer);
            on.gap = 8.0;
            on.w = if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            };
            on.h = if o.height < 0.0 {
                FILL
            } else {
                px(if o.height > 0.0 { o.height } else { 320.0 })
            };
        }
        self.open(outer);
        self.push_id(id_str);

        // ---- toolbar ----
        let mut copy_now = false;
        if !o.no_toolbar {
            let (warn_n, err_n, count, has_buf) = {
                let b = buf.as_deref().unwrap_or(&empty_buf);
                (
                    b.level_count[LogLevel::Warn as usize],
                    b.level_count[LogLevel::Error as usize],
                    b.count,
                    buf.is_some(),
                )
            };
            self.box_begin(&Boxed {
                dir: Dir::Row,
                align: Align::Center,
                gap: 8.0,
                wrap: true,
                width: FILL,
                ..Default::default()
            });
            // narrow (a phone): initials, so the counts stay readable instead of
            // every label being cut to "Tra..."
            let opr = self.prev_rect(id);
            let narrow = opr.w > 0.0 && opr.w < 460.0;
            let mut labels: Vec<String> = if narrow {
                ["T", "D", "I", "W", "E"]
            } else {
                ["Trace", "Debug", "Info", "Warn", "Error"]
            }
            .iter()
            .map(|x| x.to_string())
            .collect();
            if warn_n > 0 {
                labels[LogLevel::Warn as usize] =
                    format!("{} {}", labels[LogLevel::Warn as usize], warn_n);
            }
            if err_n > 0 {
                labels[LogLevel::Error as usize] =
                    format!("{} {}", labels[LogLevel::Error as usize], err_n);
            }
            let lrefs: Vec<&str> = labels.iter().map(|x| x.as_str()).collect();
            self.toggle_group(
                "levels",
                &lrefs,
                &mut s.levels,
                ToggleGroupOpts {
                    size: ControlSize::Sm,
                    ..Default::default()
                },
            );
            let suffix = if !s.search.is_empty() && !s.applied.is_empty() && s.search == s.applied {
                Some(format!("{} found", s.rows.len()))
            } else {
                None
            };
            let io = InputOpts {
                size: ControlSize::Sm,
                width: FILL,
                placeholder: Some("Filter lines"),
                suffix: suffix.as_deref(),
                max_len: 127,
                ..Default::default()
            };
            self.search("search", &mut s.search, io);
            let ln = self.last_node as usize;
            self.nodes[ln].min_w = 140.0;
            // the actions stay together when the toolbar wraps
            self.box_begin(&Boxed {
                dir: Dir::Row,
                align: Align::Center,
                gap: 4.0,
                ..Default::default()
            });
            let follow_was = s.follow;
            let follow_icons = [icons::ARROW_DOWN];
            let go = ToggleGroupOpts {
                size: ControlSize::Sm,
                icons: Some(&follow_icons),
                ..Default::default()
            };
            self.toggle_group(
                "follow",
                &["Follow"],
                std::slice::from_mut(&mut s.follow),
                go,
            );
            if s.follow && !follow_was {
                ss.ty = 1e9; // clamped to the bottom next frame
            }
            let copied = s.copied_at > 0.0 && self.time - s.copied_at < 1.2;
            if copied {
                self.wakeup_after((1.2 - (self.time - s.copied_at)) as f32 + 0.01);
            }
            // the selection, or every line shown
            let bo = ButtonOpts {
                size: ControlSize::Sm,
                tooltip: Some("Copy lines"),
                disabled: s.rows.is_empty(),
                ..Default::default()
            };
            if self.icon_button(icons::COPY, bo) {
                copy_now = true;
            }
            if copied {
                // confirm with a green check in place, keeping the button (and its focus)
                let bn = self.last_node;
                let ok = self.c(Token::Success);
                let mut k = self.nodes[bn as usize].first;
                while k >= 0 {
                    if self.nodes[k as usize].font == FONT_ICONS {
                        let r = self.arena_str(icons::CHECK.as_bytes());
                        let nk = self.node(k);
                        nk.text = r;
                        nk.text_color = ok;
                    }
                    k = self.nodes[k as usize].next;
                }
            }
            let bo = ButtonOpts {
                size: ControlSize::Sm,
                tooltip: Some("Clear log"),
                disabled: count == 0 || !has_buf,
                ..Default::default()
            };
            if self.icon_button(icons::TRASH_2, bo) {
                if let Some(bm) = buf.as_deref_mut() {
                    bm.clear();
                    s.has_sel = false;
                    s.has_cursor = false;
                }
            }
            self.box_end();
            self.box_end();
        }

        // ---- filter ----
        let b = buf.as_deref().unwrap_or(&empty_buf);
        let addr = if buf.is_some() {
            b as *const LogBuffer as usize
        } else {
            0
        };
        let dropped = logv_refresh(s, b, addr);
        let nrows = s.rows.len() as i32;
        if s.has_sel && nrows > 0 && s.anchor.max(s.cursor) < s.rows[0] {
            s.has_sel = false;
        }
        if dropped > 0 && !s.follow {
            // lines left the top of the buffer: keep the ones in view still
            ss.y = fmax(0.0, ss.y - dropped as f32 * row_h);
            ss.ty = fmax(0.0, ss.ty - dropped as f32 * row_h);
        }

        // ---- input on the list ----
        let lr = self.interact(lid, IF_FOCUSABLE | IF_DRAG);
        let cr = self.prev_rect(lid);
        let mut hover_row: i32 = -1;
        if cr.h > 0.0 && (lr.hovered || lr.active) {
            let fy = (self.my - cr.y - pad_y) / row_h;
            let mut ri = fy.floor() as i32;
            if fy >= 0.0 && ri < nrows {
                hover_row = ri;
            }
            if lr.active && nrows > 0 {
                // dragging past the ends picks the end rows
                if ri < 0 {
                    ri = 0;
                }
                if ri >= nrows {
                    ri = nrows - 1;
                }
            }
            if lr.hovered && self.mpressed[0] {
                if hover_row >= 0 {
                    let seq = s.rows[hover_row as usize];
                    if (self.mods & MOD_SHIFT) != 0 && s.has_cursor {
                        if !s.has_sel {
                            s.anchor = s.cursor;
                        }
                    } else {
                        s.anchor = seq;
                    }
                    s.cursor = seq;
                    s.has_sel = true;
                    s.has_cursor = true;
                    s.dragging = true;
                } else {
                    s.has_sel = false;
                }
            }
            if s.dragging
                && lr.active
                && self.mdown[0]
                && nrows > 0
                && ri >= 0
                && ri < nrows
                && s.rows[ri as usize] != s.cursor
            {
                s.cursor = s.rows[ri as usize];
                s.has_sel = true;
            }
        }
        if !self.mdown[0] {
            s.dragging = false;
        }
        let wheel = if self.scroll_target == sid {
            self.scroll_dy
        } else {
            0.0
        };
        let mut key_up = false;
        let mut key_end = false;
        if self.focus == lid && nrows > 0 {
            let mut ci = if s.has_cursor {
                logv_lower(s, s.cursor)
            } else {
                nrows
            };
            if ci >= nrows {
                ci = nrows - 1;
            }
            let page = 1.max((view_h / row_h) as i32 - 1);
            let mut to = ci;
            let mut moved = false;
            if self.key_pressed(Key::Down) {
                to += 1;
                moved = true;
            }
            if self.key_pressed(Key::Up) {
                to -= 1;
                moved = true;
            }
            if self.key_pressed(Key::PageDown) {
                to += page;
                moved = true;
            }
            if self.key_pressed(Key::PageUp) {
                to -= page;
                moved = true;
            }
            if self.key_pressed(Key::Home) {
                to = 0;
                moved = true;
            }
            if self.key_pressed(Key::End) {
                to = nrows - 1;
                moved = true;
                key_end = true;
            }
            if moved {
                to = to.clamp(0, nrows - 1);
                let prev = if s.has_cursor {
                    s.cursor
                } else {
                    s.rows[to as usize]
                };
                s.cursor = s.rows[to as usize];
                if self.mods & MOD_SHIFT != 0 {
                    if !s.has_sel {
                        s.anchor = prev;
                    }
                } else {
                    s.anchor = s.cursor;
                }
                s.has_sel = true;
                s.has_cursor = true;
                if to < nrows - 1 {
                    key_up = true;
                }
                // keep the cursor row in view
                let top = pad_y + to as f32 * row_h;
                let bottom = top + row_h;
                if top - pad_y < ss.ty {
                    ss.ty = top - pad_y;
                }
                if bottom + pad_y > ss.ty + view_h {
                    ss.ty = bottom + pad_y - view_h;
                }
                self.animating = true;
            }
            if (self.mods & MOD_PRIMARY) != 0 && self.key_pressed(Key::A) {
                s.anchor = s.rows[0];
                s.cursor = s.rows[nrows as usize - 1];
                s.has_sel = true;
                s.has_cursor = true;
            }
            if (self.mods & MOD_PRIMARY) != 0 && self.key_pressed(Key::C) {
                copy_now = true;
            }
            if self.key_pressed(Key::Escape) && s.has_sel {
                s.has_sel = false;
                self.kpressed[Key::Escape as usize] = 0;
            }
        }
        if copy_now {
            self.logv_copy(s, b, o.timestamps);
            s.copied_at = self.time;
        }
        self.tween(
            &mut s.hover,
            if hover_row >= 0 && !lr.active {
                1.0
            } else {
                0.0
            },
            T_HIGHLIGHT,
        );

        // ---- the list ----
        let total_h = nrows as f32 * row_h + pad_y * 2.0;
        let frame = self.node_new(0);
        let dark = self.mode == ThemeMode::Dark;
        let list_bg = if dark {
            mix(self.c(Token::Surface), self.c(Token::Background), 0.4)
        } else {
            self.c(Token::SurfaceMuted)
        };
        {
            let rc = self.theme.radius_control;
            let border = self.c(Token::Border);
            let fnn = self.node(frame);
            fnn.w = FILL;
            fnn.h = FILL;
            fnn.min_h = 80.0;
            fnn.radius = corners(rc);
            fnn.border = 1.0;
            fnn.border_color = border;
            fnn.bg = list_bg; // the code block's surface
            fnn.flags |= NF_CLIP;
        }
        self.open(frame);
        let sb = Boxed {
            width: FILL,
            height: FILL,
            ..Default::default()
        };
        let scroll = self.scroll_begin_ex(sid, &sb, true);
        // follow: scrolling up turns it off, coming back to the bottom turns it on
        let max_y = fmax(0.0, ss.content_h - ss.view_h);
        if s.follow && (wheel > 0.0 || key_up || (ss.drag_y && ss.ty < max_y - 1.0)) {
            s.follow = false;
        } else if !s.follow && (wheel < 0.0 || ss.drag_y || key_end) && ss.ty >= max_y - 1.0 {
            s.follow = true;
        }
        if s.follow {
            let bottom = fmax(0.0, total_h - view_h);
            if ss.ty != bottom {
                ss.ty = bottom;
                self.animating = true;
            }
        }
        let y = self.nodes[scroll as usize].scroll_y;
        let mut first = ((y - pad_y) / row_h).floor() as i32 - 2;
        let mut last = ((y + view_h) / row_h).ceil() as i32 + 2;
        if first < 0 {
            first = 0;
        }
        if last > nrows {
            last = nrows;
        }
        if first > last {
            first = last;
        }

        let pad_x = pt.side(12.0, 3);
        let time_w = self.text_width(FONT_MONO, size, b"00:00:00.000", true);
        let tag_w = self.text_width(FONT_MONO, size, b"error", true);
        let x_time = pad_x;
        let x_tag = if o.timestamps {
            pad_x + time_w + 14.0
        } else {
            pad_x
        };
        let x_text = x_tag + tag_w + 14.0;
        let fg = self.c(Token::Foreground);
        let mut text = [Color::TRANSPARENT; LOG_LEVEL_COUNT];
        let mut tag = [Color::TRANSPARENT; LOG_LEVEL_COUNT];
        let mut tint = [Color::TRANSPARENT; LOG_LEVEL_COUNT];
        text[LogLevel::Trace as usize] = self.c(Token::TextMuted);
        text[LogLevel::Debug as usize] = self.c(Token::TextSecondary);
        text[LogLevel::Info as usize] = fg;
        text[LogLevel::Warn as usize] =
            mix(fg, self.c(Token::Warning), if dark { 0.45 } else { 0.35 });
        text[LogLevel::Error as usize] =
            mix(fg, self.c(Token::Danger), if dark { 0.5 } else { 0.4 });
        tag[LogLevel::Trace as usize] = self.c(Token::TextMuted);
        tag[LogLevel::Debug as usize] = self.c(Token::TextMuted);
        tag[LogLevel::Info as usize] = self.c(Token::Info);
        tag[LogLevel::Warn as usize] = self.c(Token::Warning);
        tag[LogLevel::Error as usize] = self.c(Token::Danger);
        tint[LogLevel::Warn as usize] =
            alpha(self.c(Token::Warning), if dark { 0.10 } else { 0.08 });
        tint[LogLevel::Error as usize] =
            alpha(self.c(Token::Danger), if dark { 0.12 } else { 0.07 });
        let acc = tools_accent(self);
        let c = Rc::new(LogvCommon {
            size,
            x_time,
            x_tag,
            x_text,
            timestamps: o.timestamps,
            truncate: o.truncate,
            pad_r: pad_x,
            query: s.applied.clone().into_bytes(),
            text,
            tag,
            tint,
            muted: self.c(Token::TextMuted),
            sel: if self.accent == Accent::Neutral {
                self.c(Token::Active)
            } else {
                mix(
                    list_bg,
                    self.c(Token::Accent),
                    if dark { 0.18 } else { 0.11 },
                )
            },
            hover: self.c(Token::Hover),
            matchc: alpha(acc, if dark { 0.32 } else { 0.20 }),
            bar: acc,
        });

        let content = self.node_new(lid);
        {
            let cn = self.node(content);
            cn.w = FILL;
            cn.h = px(fmax(total_h, view_h));
            cn.gap = 0.0;
        }
        self.mark_interactive(content, IF_FOCUSABLE | IF_DRAG);
        self.open(content);
        if nrows == 0 {
            let e = self.node_new(0);
            {
                let en = self.node(e);
                en.w = FILL;
                en.h = FILL;
                en.align = Align::Center as u8;
                en.justify = Justify::Center as u8;
            }
            self.open(e);
            let msg = if b.count == 0 {
                "No log lines yet"
            } else {
                "No lines match the filter"
            };
            let fs = self.fsz(self.theme.text_body);
            let mc = self.c(Token::TextMuted);
            self.text_node(msg.as_bytes(), FONT_BODY, fs, mc, false);
            self.close();
        } else {
            self.leaf(0, FILL, px(pad_y + first as f32 * row_h));
            let sel_lo = s.anchor.min(s.cursor);
            let sel_hi = s.anchor.max(s.cursor);
            let show_cursor = self.focus == lid && self.focus_visible && s.has_cursor;
            for i in first..last {
                let seq = s.rows[i as usize];
                let Some(l) = b.at(seq) else { continue };
                let src = b.line_text(l);
                let len = utf8_cut(src, LOG_DRAW_MAX);
                // a copy: the app may append (and overwrite this text) before painting
                let ptext = src[..len as usize].to_vec();
                let more = l.len as i32 - len;
                let p = LogvRow {
                    time: if o.timestamps {
                        log_time(l.time)
                    } else {
                        String::new()
                    },
                    level: l.level as usize,
                    selected: s.has_sel && seq >= sel_lo && seq <= sel_hi,
                    cursor: show_cursor && seq == s.cursor,
                    hover: if i == hover_row { s.hover } else { 0.0 },
                    more,
                    text: ptext,
                };
                let mut w = if o.truncate {
                    0.0
                } else {
                    self.text_width(FONT_MONO, size, &p.text, true)
                };
                if p.more > 0 && !o.truncate {
                    w += self.text_width(FONT_MONO, size, b"  ... 000000 more bytes", true);
                }
                if w > s.max_w {
                    s.max_w = w;
                }
                let rn = self.leaf(0, FILL, px(row_h));
                let cc = c.clone();
                self.node(rn).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                    paint_log_row(ui, k, &cc, &p)
                }));
            }
        }
        self.close(); // content
        if !o.truncate {
            self.node(content).min_w = c.x_text + s.max_w + pad_x;
        }
        self.scroll_end_ex();
        self.close(); // frame
        if self.focus == lid {
            self.focus_ring(frame, if self.focus_visible { 1.0 } else { 0.0 });
        }
        self.pop_id();
        self.close(); // outer
        self.last_id = id;
    }
}
