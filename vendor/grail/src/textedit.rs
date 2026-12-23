//! Text fields: single line input, password, search, multi-line text area and
//! number field, with selection, word jumps, clipboard, undo/redo,
//! placeholder, clear button and IME positioning.
use crate::ctx::*;
use crate::layout::*;
use crate::text::Line;
use crate::theme::{alpha, mix, oklch};
use crate::*;
use std::rc::Rc;

const UNDO_MAX: usize = 48;

#[derive(Clone, Copy, Debug, Default)]
pub struct InputOpts<'a> {
    /// exact control height; None uses the size and density
    pub control_height: Option<f32>,
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    /// label above the field
    pub label: Option<&'a str>,
    pub placeholder: Option<&'a str>,
    /// leading icon
    pub icon: Option<&'a str>,
    /// helper text below
    pub hint: Option<&'a str>,
    /// error text below (red)
    pub error: Option<&'a str>,
    pub password: bool,
    pub disabled: bool,
    /// x button when not empty
    pub clearable: bool,
    pub autofocus: bool,
    pub read_only: bool,
    pub size: ControlSize,
    pub width: Size,
    /// textarea: height in points; negative fills the space
    pub height: f32,
    /// muted text before the value, e.g. "$"
    pub prefix: Option<&'a str>,
    /// muted text after the value, e.g. "kg"
    pub suffix: Option<&'a str>,
    /// most bytes the text may hold; 0 = unlimited
    pub max_len: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NumberOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub label: Option<&'a str>,
    pub step: f64,
    pub decimals: usize,
    pub disabled: bool,
    pub width: Size,
    pub suffix: Option<&'a str>,
}

#[derive(Default)]
pub(crate) struct EditState {
    cursor: usize,
    anchor: usize,
    scroll_x: f32,
    scroll_y: f32,
    preferred_x: f32,
    selecting: bool,
    hover: f32,
    focus: f32,
    undo: Vec<(Vec<u8>, usize)>,
    undo_pos: usize,
    last_edit: f64,
    last_kind: i32,
    last_cursor: usize,
    had_focus: bool,
    init: bool,
    show_password: bool,
}

#[derive(Default, Clone, Copy)]
struct EditResult {
    focused: bool,
    changed: bool,
    submitted: bool,
    blurred: bool,
    gained: bool,
}

fn edit_mask(cps: usize) -> Vec<u8> {
    "\u{2022}".repeat(cps).into_bytes()
}

fn cp_count(s: &[u8]) -> usize {
    s.iter().filter(|&&b| (b & 0xC0) != 0x80).count()
}

fn is_word(c: u8) -> bool {
    c >= 128 || c.is_ascii_alphanumeric() || c == b'_'
}

fn word_left(s: &[u8], mut pos: usize) -> usize {
    while pos > 0 && !is_word(s[pos - 1]) {
        pos -= 1;
    }
    while pos > 0 && is_word(s[pos - 1]) {
        pos -= 1;
    }
    pos
}

fn word_right(s: &[u8], mut pos: usize) -> usize {
    let len = s.len();
    while pos < len && !is_word(s[pos]) {
        pos += 1;
    }
    while pos < len && is_word(s[pos]) {
        pos += 1;
    }
    pos
}

fn delete_range(buf: &mut Vec<u8>, a: usize, b: usize) {
    if b > a {
        buf.drain(a..b);
    }
}

/// Inserts filtered text; returns the bytes added.
fn insert(buf: &mut Vec<u8>, cap: usize, pos: usize, s: &[u8], multiline: bool) -> usize {
    let n = s.len();
    let mut m = s.iter().filter(|&&c| c != b'\r').count() as i64;
    let room = cap as i64 - 1 - buf.len() as i64;
    if m > room {
        m = room;
    }
    if m <= 0 {
        return 0;
    }
    let (mut take, mut kept) = (0usize, 0i64);
    while take < n && kept < m {
        if s[take] != b'\r' {
            kept += 1;
        }
        take += 1;
    }
    while take < n && take > 0 && (s[take] & 0xC0) == 0x80 {
        take -= 1;
        if s[take] != b'\r' {
            kept -= 1;
        }
        while take > 0 && (s[take] & 0xC0) == 0x80 {
            take -= 1;
            if s[take] != b'\r' {
                kept -= 1;
            }
        }
    }
    if kept <= 0 {
        return 0;
    }
    let ins: Vec<u8> = s[..take]
        .iter()
        .filter(|&&c| c != b'\r')
        .map(|&c| {
            if !multiline && (c == b'\n' || c == b'\t') {
                b' '
            } else {
                c
            }
        })
        .collect();
    let k = ins.len();
    buf.splice(pos..pos, ins);
    k
}

fn line_of(lines: &[Line], pos: usize) -> usize {
    let n = lines.len();
    let pos = pos as i32;
    for k in 0..n {
        if pos < lines[k].end {
            return k;
        }
        if pos == lines[k].end && (k == n - 1 || lines[k + 1].start > pos) {
            return k;
        }
    }
    n - 1
}

/// C strtod on a prefix: Some(value) when a number was parsed.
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

impl Ctx {
    fn x_at(&mut self, font: Font, size: f32, password: bool, line: &[u8], off: usize) -> f32 {
        if password {
            let tmp = edit_mask(cp_count(&line[..off]).min(341));
            return self.text_width(font, size, &tmp, false);
        }
        self.text_width(font, size, &line[..off], false)
    }

    /// Lines for a multi-line layout at the given width.
    pub(crate) fn edit_lines(
        &mut self,
        f: Font,
        size: f32,
        buf: &[u8],
        mut width: f32,
    ) -> Vec<Line> {
        if width <= 0.0 {
            width = 1.0;
        }
        let mut lines = self.text_wrap(f, size, buf, width);
        if lines.is_empty() {
            lines.push(Line::default());
        }
        let n = lines.len();
        for k in 0..n - 1 {
            if lines[k].end < lines[k + 1].start && buf[lines[k].end as usize] != b'\n' {
                lines[k].end = lines[k + 1].start;
            }
        }
        let len = buf.len() as i32;
        if len > 0 && buf[len as usize - 1] == b'\n' {
            lines.push(Line {
                start: len,
                end: len,
                width: 0.0,
            });
        }
        let last = lines.len() - 1;
        lines[last].end = len;
        lines
    }

    fn undo_push_kind(&mut self, e: &mut EditState, buf: &[u8], kind: i32) {
        if self.time - e.last_edit < 1.0
            && e.undo_pos > 0
            && e.undo_pos == e.undo.len()
            && kind == e.last_kind
            && kind != 3
            && e.cursor == e.last_cursor
        {
            e.last_edit = self.time;
            return;
        }
        e.last_edit = self.time;
        e.last_kind = kind;
        e.undo.truncate(e.undo_pos);
        if e.undo.len() == UNDO_MAX {
            e.undo.remove(0);
        }
        e.undo.push((buf.to_vec(), e.cursor));
        e.undo_pos = e.undo.len();
    }

    fn undo_push(&mut self, e: &mut EditState, buf: &[u8]) {
        self.undo_push_kind(e, buf, 3);
    }

    #[allow(clippy::too_many_arguments)]
    fn edit_logic(
        &mut self,
        id: Id,
        e: &mut EditState,
        buf: &mut Vec<u8>,
        cap: usize,
        multiline: bool,
        password: bool,
        read_only: bool,
        area: Rect,
        font: Font,
        size: f32,
        line_h: f32,
        r: Interact,
    ) -> EditResult {
        let mut res = EditResult::default();
        let mut len = buf.len();
        if e.cursor > len {
            e.cursor = len;
        }
        if e.anchor > len {
            e.anchor = len;
        }
        // a caret set from outside may sit inside a character
        let on_boundary = |i: usize| i >= len || (buf[i] & 0xC0) != 0x80;
        while !on_boundary(e.cursor) {
            e.cursor -= 1;
        }
        while !on_boundary(e.anchor) {
            e.anchor -= 1;
        }
        let focused = self.focus == id;
        if focused && !e.had_focus {
            res.gained = true;
        }
        if !focused && e.had_focus {
            res.blurred = true;
        }
        e.had_focus = focused;
        if !focused {
            e.selecting = false;
            return res;
        }
        res.focused = true;
        self.edit = true;

        let mut lines: Vec<Line> = Vec::new();
        if multiline {
            lines = self.edit_lines(font, size, buf, area.w);
        }
        let nlines = lines.len();

        if r.active && (self.mdown[0] || self.mpressed[0]) && area.w > 0.0 {
            let mut pos;
            if !multiline {
                let x = self.mx - area.x + e.scroll_x;
                if password {
                    let (mut p, mut best) = (0usize, 0usize);
                    let mut bestd = 1e9f32;
                    loop {
                        let pxv = self.x_at(font, size, true, buf, p);
                        let dd = (pxv - x).abs();
                        if dd < bestd {
                            bestd = dd;
                            best = p;
                        }
                        if p >= len {
                            break;
                        }
                        p = utf8_next(buf, p);
                    }
                    pos = best;
                } else {
                    pos = self.text_hit(font, size, buf, x);
                }
            } else {
                let y = self.my - area.y + e.scroll_y;
                let ln = ((y / line_h).floor() as i32).clamp(0, nlines as i32 - 1) as usize;
                let l = lines[ln];
                pos = l.start as usize
                    + self.text_hit(
                        font,
                        size,
                        &buf[l.start as usize..l.end as usize],
                        self.mx - area.x,
                    );
                if pos > l.end as usize {
                    pos = l.end as usize;
                }
                if ln < nlines - 1
                    && pos == l.end as usize
                    && l.end == lines[ln + 1].start
                    && pos > l.start as usize
                {
                    pos = utf8_prev(buf, pos);
                }
            }
            if self.mpressed[0] {
                if r.double_clicked || self.click_count >= 2 {
                    e.anchor = word_left(buf, pos);
                    if pos < len && is_word(buf[pos]) {
                        e.anchor = word_left(buf, pos + 1);
                    }
                    e.cursor = word_right(buf, pos);
                    if self.click_count >= 3 {
                        e.anchor = 0;
                        e.cursor = len;
                    }
                } else {
                    e.cursor = pos;
                    if self.mods & MOD_SHIFT == 0 {
                        e.anchor = pos;
                    }
                }
                e.selecting = true;
            } else if e.selecting && self.click_count < 2 {
                e.cursor = pos;
            }
            self.caret_time = self.time;
            e.preferred_x = -1.0;
        }
        if !self.mdown[0] {
            e.selecting = false;
        }

        let mods = self.mods;
        let shift = mods & MOD_SHIFT != 0;
        let word_mod = if cfg!(target_os = "macos") {
            mods & MOD_ALT != 0
        } else {
            mods & MOD_CTRL != 0
        };
        let line_mod = cfg!(target_os = "macos") && mods & MOD_SUPER != 0;
        let prim = mods & MOD_PRIMARY != 0;
        let (mut moved, mut edited) = (false, false);
        let mut s0 = e.cursor.min(e.anchor);
        let mut s1 = e.cursor.max(e.anchor);
        macro_rules! mv {
            ($to:expr) => {{
                e.cursor = $to;
                if !shift {
                    e.anchor = e.cursor;
                }
                moved = true;
            }};
        }
        let reps = if self.key_pressed(Key::Left) {
            self.kpressed[Key::Left as usize]
        } else {
            0
        };
        for _ in 0..reps {
            if !shift && s1 > s0 && !word_mod {
                e.cursor = s0;
                e.anchor = s0;
                moved = true;
                continue;
            }
            mv!(if line_mod {
                0
            } else if word_mod {
                word_left(buf, e.cursor)
            } else {
                utf8_prev(buf, e.cursor)
            });
        }
        let reps = if self.key_pressed(Key::Right) {
            self.kpressed[Key::Right as usize]
        } else {
            0
        };
        for _ in 0..reps {
            if !shift && s1 > s0 && !word_mod {
                e.cursor = s1;
                e.anchor = s1;
                moved = true;
                continue;
            }
            mv!(if line_mod {
                len
            } else if word_mod {
                word_right(buf, e.cursor)
            } else {
                utf8_next(buf, e.cursor)
            });
        }
        let vertical = multiline && (self.key_pressed(Key::Up) || self.key_pressed(Key::Down));
        if vertical {
            let ln = line_of(&lines, e.cursor);
            let l = lines[ln];
            let x = if e.preferred_x >= 0.0 {
                e.preferred_x
            } else {
                self.text_width(font, size, &buf[l.start as usize..e.cursor], false)
            };
            let dir: i32 = if self.key_pressed(Key::Up) { -1 } else { 1 };
            let target = ln as i32 + dir;
            if target < 0 {
                mv!(0);
            } else if target >= nlines as i32 {
                mv!(len);
            } else {
                let t = lines[target as usize];
                let mut pos = t.start as usize
                    + self.text_hit(font, size, &buf[t.start as usize..t.end as usize], x);
                if (target as usize) < nlines - 1
                    && pos == t.end as usize
                    && t.end == lines[target as usize + 1].start
                    && pos > t.start as usize
                {
                    pos = utf8_prev(buf, pos);
                }
                mv!(pos);
            }
            e.preferred_x = x;
        }
        if self.key_pressed(Key::Home) {
            if multiline && !prim {
                let ln = line_of(&lines, e.cursor);
                mv!(lines[ln].start as usize);
            } else {
                mv!(0);
            }
        }
        if self.key_pressed(Key::End) {
            if multiline && !prim {
                let ln = line_of(&lines, e.cursor);
                let mut end = lines[ln].end as usize;
                if ln < nlines - 1
                    && end as i32 == lines[ln + 1].start
                    && end as i32 > lines[ln].start
                    && buf[end - 1] == b' '
                {
                    end -= 1;
                }
                mv!(end);
            } else {
                mv!(len);
            }
        }
        if prim && self.key_pressed(Key::A) {
            e.anchor = 0;
            e.cursor = len;
            moved = true;
        }
        s0 = e.cursor.min(e.anchor);
        s1 = e.cursor.max(e.anchor);
        if prim && (self.key_pressed(Key::C) || self.key_pressed(Key::X)) && s1 > s0 && !password {
            let txt = String::from_utf8_lossy(&buf[s0..s1]).into_owned();
            if let Some(p) = self.platform.as_mut() {
                p.set_clipboard(&txt);
            }
            if self.key_pressed(Key::X) && !read_only {
                self.undo_push(e, buf);
                delete_range(buf, s0, s1);
                len = buf.len();
                e.cursor = s0;
                e.anchor = s0;
                s1 = s0;
                edited = true;
            }
        }
        if !read_only {
            if prim && self.key_pressed(Key::V) {
                let clip = self.platform.as_mut().and_then(|p| p.get_clipboard());
                if let Some(clip) = clip.filter(|c| !c.is_empty()) {
                    self.undo_push(e, buf);
                    delete_range(buf, s0, s1);
                    e.cursor = s0;
                    e.anchor = s0;
                    let m = insert(buf, cap, e.cursor, clip.as_bytes(), multiline);
                    len = buf.len();
                    e.cursor += m;
                    e.anchor = e.cursor;
                    edited = true;
                    e.last_edit = 0.0;
                }
            }
            let redo = prim && ((shift && self.key_pressed(Key::Z)) || self.key_pressed(Key::Y));
            if prim && self.key_pressed(Key::Z) && !shift {
                if e.undo_pos == e.undo.len() {
                    self.undo_push(e, buf);
                    e.undo_pos -= 1;
                    e.last_edit = 0.0;
                }
                if e.undo_pos > 0 {
                    e.undo_pos -= 1;
                    let (t, c) = e.undo[e.undo_pos].clone();
                    *buf = t;
                    buf.truncate(cap.saturating_sub(1));
                    len = buf.len();
                    e.cursor = c.min(len);
                    e.anchor = e.cursor;
                    res.changed = true;
                }
            } else if redo && e.undo_pos + 1 < e.undo.len() {
                e.undo_pos += 1;
                let (t, c) = e.undo[e.undo_pos].clone();
                *buf = t;
                buf.truncate(cap.saturating_sub(1));
                len = buf.len();
                e.cursor = c.min(len);
                e.anchor = e.cursor;
                res.changed = true;
            }
            for _ in 0..self.kpressed[Key::Backspace as usize] {
                s0 = e.cursor.min(e.anchor);
                s1 = e.cursor.max(e.anchor);
                self.undo_push_kind(e, buf, if s1 > s0 { 3 } else { 2 });
                if s1 > s0 {
                    delete_range(buf, s0, s1);
                    e.cursor = s0;
                    e.anchor = s0;
                } else if e.cursor > 0 {
                    let to = if word_mod {
                        word_left(buf, e.cursor)
                    } else if line_mod {
                        0
                    } else {
                        utf8_prev(buf, e.cursor)
                    };
                    delete_range(buf, to, e.cursor);
                    e.cursor = to;
                    e.anchor = to;
                }
                len = buf.len();
                edited = true;
            }
            for _ in 0..self.kpressed[Key::Delete as usize] {
                s0 = e.cursor.min(e.anchor);
                s1 = e.cursor.max(e.anchor);
                self.undo_push_kind(e, buf, if s1 > s0 { 3 } else { 2 });
                if s1 > s0 {
                    delete_range(buf, s0, s1);
                    e.cursor = s0;
                    e.anchor = s0;
                } else if e.cursor < len {
                    let to = if word_mod {
                        word_right(buf, e.cursor)
                    } else {
                        utf8_next(buf, e.cursor)
                    };
                    delete_range(buf, e.cursor, to);
                }
                len = buf.len();
                edited = true;
            }
            if multiline && self.key_pressed(Key::Enter) && !prim {
                s0 = e.cursor.min(e.anchor);
                s1 = e.cursor.max(e.anchor);
                self.undo_push(e, buf);
                delete_range(buf, s0, s1);
                e.cursor = s0;
                e.anchor = s0;
                let m = insert(buf, cap, e.cursor, b"\n", true);
                len = buf.len();
                e.cursor += m;
                e.anchor = e.cursor;
                edited = true;
            }
            if !self.text_in.is_empty() && !(prim && mods & MOD_ALT == 0) {
                s0 = e.cursor.min(e.anchor);
                s1 = e.cursor.max(e.anchor);
                self.undo_push_kind(e, buf, if s1 > s0 { 3 } else { 1 });
                delete_range(buf, s0, s1);
                e.cursor = s0;
                e.anchor = s0;
                let tin = self.text_in.clone();
                let m = insert(buf, cap, e.cursor, &tin, multiline);
                len = buf.len();
                e.cursor += m;
                e.anchor = e.cursor;
                edited = true;
            }
        }
        let _ = len;
        if (!multiline || prim) && self.key_pressed(Key::Enter) {
            res.submitted = true;
        }
        if self.key_pressed(Key::Escape) {
            if e.cursor != e.anchor {
                e.anchor = e.cursor;
            } else {
                self.focus = 0;
                res.blurred = true;
            }
        }
        if edited {
            res.changed = true;
        }
        if edited || moved {
            self.caret_time = self.time;
        }
        if edited {
            e.last_cursor = e.cursor;
        }
        if (edited || moved) && !vertical {
            e.preferred_x = -1.0;
        }

        let len = buf.len();
        if !multiline {
            let cx = self.x_at(font, size, password, buf, e.cursor);
            let full = self.x_at(font, size, password, buf, len);
            if area.w > 0.0 {
                if cx - e.scroll_x > area.w - 2.0 {
                    e.scroll_x = cx - area.w + 2.0;
                }
                if cx - e.scroll_x < 0.0 {
                    e.scroll_x = cx;
                }
                if full - e.scroll_x < area.w - 2.0 {
                    e.scroll_x = fmax(0.0, full - area.w + 2.0);
                }
            }
        } else if area.h > 0.0 {
            if res.changed {
                lines = self.edit_lines(font, size, buf, area.w);
            }
            if res.changed || moved || e.selecting {
                let ln = line_of(&lines, e.cursor);
                let cy = ln as f32 * line_h;
                if cy - e.scroll_y > area.h - line_h {
                    e.scroll_y = cy - area.h + line_h;
                }
                if cy - e.scroll_y < 0.0 {
                    e.scroll_y = cy;
                }
            }
            let total = lines.len() as f32 * line_h;
            if e.scroll_y > total - area.h {
                e.scroll_y = fmax(0.0, total - area.h);
            }
        }
        let mut cr = area;
        if !multiline {
            cr.x = area.x + self.x_at(font, size, password, buf, e.cursor) - e.scroll_x;
        }
        cr.w = 1.0;
        if let Some(p) = self.platform.as_mut() {
            p.set_text_input_rect(cr);
        }
        res
    }

    /// The text field core used by input, textarea, search and number.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn text_field(
        &mut self,
        id: Id,
        buf: &mut Vec<u8>,
        cap: usize,
        o: &InputOpts,
        multiline: bool,
        bare: bool,
        search_icon: Option<&str>,
    ) -> i32 {
        if cap == 0 {
            return 0;
        }
        let unshaped = self.shape.unshaped;
        self.shape.unshaped = true;
        let disabled = o.disabled || self.is_disabled();
        let e = self.st::<EditState>(id);
        if !e.init {
            e.init = true;
            e.preferred_x = -1.0;
            if o.autofocus {
                self.focus = id;
            }
        }
        let area_id = id ^ 0xED17;
        if self.tf_select_all == id && self.focus == id {
            e.anchor = 0;
            e.cursor = buf.len();
            e.scroll_x = 0.0;
            self.tf_select_all = 0;
        }
        self.push_disabled(disabled);
        let rf = self.interact(id, IF_FOCUSABLE | IF_TEXT | IF_DRAG);
        self.pop_disabled();
        if rf.hovered {
            self.set_cursor(Cursor::Text);
        }
        let mut size = self.fsz(if o.size == ControlSize::Sm {
            self.theme.text_sm
        } else {
            self.theme.text_body
        });
        let mut font = FONT_BODY;
        if self.tf_override {
            font = self.tf_font;
            size = self.tf_size;
            self.tf_override = false;
        }
        let line_h = size * if size > 18.0 { 1.3 } else { 1.5 };
        let area = self.prev_rect(area_id);
        let password = o.password && !e.show_password;
        let er = self.edit_logic(
            id,
            e,
            buf,
            cap,
            multiline,
            password,
            o.read_only || disabled,
            area,
            font,
            size,
            line_h,
            rf,
        );
        if multiline && rf.hovered && self.scroll_dy != 0.0 && area.h > 0.0 {
            let wl = self.edit_lines(font, size, buf, area.w);
            let total = wl.len() as f32 * line_h;
            e.scroll_y = clampf(
                e.scroll_y - self.scroll_dy * 40.0,
                0.0,
                fmax(0.0, total - area.h),
            );
            self.scroll_dy = 0.0;
        }
        let mut flags = 0;
        if er.changed {
            flags |= CHANGED;
        }
        if er.submitted {
            flags |= SUBMITTED;
        }
        if er.gained {
            flags |= FOCUSED;
        }
        if er.blurred {
            flags |= BLURRED;
        }
        self.tween(&mut e.hover, if rf.hovered { 1.0 } else { 0.0 }, T_HOVER);
        self.tween(
            &mut e.focus,
            if self.focus == id { 1.0 } else { 0.0 },
            T_FOCUS,
        );

        let len = buf.len();
        let has_error = o.error.is_some_and(|s| !s.is_empty());
        let h = if multiline {
            if o.height > 0.0 {
                o.height
            } else {
                96.0
            }
        } else {
            self.control_height_for(o.size, o.density, o.control_height)
        };
        let mut outer = -1;
        if !bare && (o.label.is_some() || o.hint.is_some() || o.error.is_some()) {
            outer = self.node_new(0);
            self.node(outer).gap = 6.0;
            self.node(outer).w = if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            };
            if multiline && o.height < 0.0 {
                self.node(outer).h = FILL;
            }
            self.open(outer);
            self.field_label(o.label);
        }
        let bx = self.node_new(id);
        let border = {
            let b = mix(self.control_edge(e.hover), self.edge_on(), e.focus);
            if has_error {
                self.c(Token::Danger)
            } else {
                b
            }
        };
        let (sm, surf) = (self.c(Token::SurfaceMuted), self.c(Token::Surface));
        let rc = self.theme.radius_control;
        {
            let pt = self.tune(self.theme.pads.input, o.padding, o.density);
            let bn = self.node(bx);
            bn.dir = Dir::Row as u8;
            bn.align = if multiline {
                Align::Start as u8
            } else {
                Align::Center as u8
            };
            bn.gap = 8.0;
            let fill_h = multiline && o.height < 0.0;
            bn.h = if fill_h { FILL } else { px(h) };
            if fill_h {
                bn.min_h = 80.0;
            }
            bn.w = if outer >= 0 {
                FILL
            } else if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            };
            bn.min_w = 80.0;
            if !bare {
                bn.radius = corners(fmin(rc, h * 0.5));
                bn.pad[1] = FIELD_PAD;
                bn.pad[3] = FIELD_PAD;
                if multiline {
                    bn.pad = [TEXTAREA_PAD; 4];
                }
                if o.icon.is_some() || search_icon.is_some() {
                    bn.pad[3] = FIELD_PAD_ICON;
                }
                pt.apply(&mut bn.pad);
                bn.bg = if disabled { sm } else { surf };
                bn.border = 1.0;
                bn.border_color = border;
                if e.focus > 0.01 {
                    bn.elevation = Elevation::None;
                }
            }
            bn.opacity = if disabled { DISABLED } else { 1.0 };
        }
        self.mark_interactive(bx, IF_FOCUSABLE);
        self.open(bx);
        let icon = o.icon.or(search_icon);
        let muted = self.c(Token::TextMuted);
        if let Some(pre) = o.prefix {
            let pt = self.text_node(pre.as_bytes(), FONT_BODY, size, muted, false);
            self.node(pt).line_height = 1.3;
            self.node(pt).self_align = Align::Center as u8;
            self.node(bx).gap = 4.0;
        }
        if let Some(ic) = icon {
            let ib = self.node_new(0);
            if multiline {
                self.node(ib).pad[0] = (line_h - 16.0) * 0.5;
            }
            self.open(ib);
            self.icon_node(ic, 16.0, muted);
            self.close();
        }
        let ar = self.leaf(area_id, FILL, if multiline { FILL } else { px(line_h) });
        self.node(ar).self_align = if multiline {
            Align::Stretch as u8
        } else {
            Align::Center as u8
        };
        let neutral = self.accent == Accent::Neutral;
        let p = EditPaint {
            buf: buf.clone(),
            cursor: e.cursor,
            anchor: e.anchor,
            focused: self.focus == id,
            password,
            multiline,
            scroll_x: e.scroll_x,
            scroll_y: e.scroll_y,
            caret_phase: self.time - self.caret_time,
            font,
            size,
            placeholder: o.placeholder.map(|s| s.as_bytes().to_vec()),
            text: self.c(Token::Foreground),
            placeholder_color: muted,
            caret: if neutral {
                self.c(Token::Foreground)
            } else {
                self.c(Token::Accent)
            },
            selection: if neutral {
                alpha(oklch(0.6, 0.13, 250.0, 1.0), 0.28)
            } else {
                alpha(self.c(Token::Accent), 0.26)
            },
            line_h,
            lines: if multiline {
                self.edit_lines(font, size, buf, if area.w > 0.0 { area.w } else { 200.0 })
            } else {
                Vec::new()
            },
        };
        let focused = p.focused;
        let p = Rc::new(p);
        self.node(ar).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| paint_edit(ui, k, &p)));
        if focused {
            self.wakeup_after(0.53);
        }
        if let Some(suf) = o.suffix {
            let st_ = self.text_node(suf.as_bytes(), FONT_BODY, size, muted, false);
            self.node(st_).line_height = 1.3;
            self.node(st_).self_align = Align::Center as u8;
        }
        if o.clearable && len > 0 && !disabled && !o.read_only {
            self.push_id_int(id as i32);
            if self.icon_button(
                icons::X,
                ButtonOpts {
                    size: ControlSize::Sm,
                    ..Default::default()
                },
            ) {
                self.undo_push(e, buf);
                e.last_edit = 0.0;
                buf.clear();
                e.cursor = 0;
                e.anchor = 0;
                e.scroll_x = 0.0;
                flags |= CHANGED;
                self.focus = id;
            }
            self.pop_id();
            let ln = self.last_node;
            let cb = self.node(ln);
            cb.w = px(22.0);
            cb.h = px(22.0);
            cb.ty = 0.0;
            self.node(bx).pad[1] = 8.0;
            self.tune(self.theme.pads.input_affix, Pad::NONE, None)
                .apply(&mut self.node(bx).pad);
        }
        if o.password {
            self.push_id_int(id as i32);
            let ic = if e.show_password {
                icons::EYE_OFF
            } else {
                icons::EYE
            };
            let tip = if e.show_password {
                "Hide password"
            } else {
                "Show password"
            };
            if self.icon_button(
                ic,
                ButtonOpts {
                    size: ControlSize::Sm,
                    color: Color::TEXT_MUTED,
                    tooltip: Some(tip),
                    ..Default::default()
                },
            ) {
                e.show_password = !e.show_password;
            }
            self.pop_id();
            let ln = self.last_node;
            let cb = self.node(ln);
            cb.w = px(26.0);
            cb.h = px(26.0);
            self.node(bx).pad[1] = 6.0;
            self.tune(self.theme.pads.input_affix, Pad::NONE, None)
                .apply(&mut self.node(bx).pad);
        }
        self.close();
        if !bare && e.focus > 0.01 {
            let n = self.node(bx);
            n.paint = Some(Rc::new(crate::controls::paint_focus_glow_node));
            n.flags |= NF_PAINT_AFTER;
        }
        if outer >= 0 {
            self.field_message(o.hint, o.error);
            self.close();
        }
        self.last_id = id;
        self.shape.unshaped = unshaped;
        flags
    }

    fn string_field(
        &mut self,
        id: Id,
        s: &mut String,
        o: &InputOpts,
        multiline: bool,
        search_icon: Option<&str>,
    ) -> i32 {
        let cap = if o.max_len > 0 {
            o.max_len + 1
        } else {
            usize::MAX / 2
        };
        let mut buf = std::mem::take(s).into_bytes();
        let f = self.text_field(id, &mut buf, cap, o, multiline, false, search_icon);
        *s = String::from_utf8(buf)
            .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
        f
    }

    /// Single line text field. Returns CHANGED / SUBMITTED / FOCUSED / BLURRED flags.
    pub fn input(&mut self, id: &str, text: &mut String, o: InputOpts) -> i32 {
        let id = self.make_id(id);
        self.string_field(id, text, &o, false, None)
    }

    /// The selection of an input / textarea as byte offsets `(anchor, cursor)`; the caret is
    /// `cursor` when they are equal. None before the field was first drawn.
    pub fn text_caret(&mut self, id: &str) -> Option<(usize, usize)> {
        let id = self.make_id(id);
        self.edit_caret(id)
    }

    /// Moves the caret / selection of an input / textarea (byte offsets, clamped to the text and
    /// moved back to a character boundary) and focuses it.
    pub fn set_text_caret(&mut self, id: &str, anchor: usize, cursor: usize) {
        let id = self.make_id(id);
        self.set_edit_caret(id, anchor, cursor);
    }

    pub(crate) fn edit_caret(&mut self, id: Id) -> Option<(usize, usize)> {
        let e = self.st::<EditState>(id);
        e.init.then_some((e.anchor, e.cursor))
    }

    pub(crate) fn set_edit_caret(&mut self, id: Id, anchor: usize, cursor: usize) {
        let e = self.st::<EditState>(id);
        e.anchor = anchor;
        e.cursor = cursor;
        e.preferred_x = -1.0;
        e.selecting = false;
        self.focus = id;
        self.caret_time = self.time;
    }

    /// Multi-line text area with word wrap.
    pub fn textarea(&mut self, id: &str, text: &mut String, o: InputOpts) -> i32 {
        let id = self.make_id(id);
        self.string_field(id, text, &o, true, None)
    }

    /// The height a `textarea` whose box is `width` wide needs to show all of `text` without
    /// scrolling: its wrapped lines (one when empty) and its padding, for the same `o` (size,
    /// padding, density; no icon). Lets a host grow the field with its text, up to a cap of its own.
    pub fn textarea_height(&mut self, text: &str, width: f32, o: &InputOpts) -> f32 {
        let size = self.fsz(if o.size == ControlSize::Sm {
            self.theme.text_sm
        } else {
            self.theme.text_body
        });
        let line_h = size * if size > 18.0 { 1.3 } else { 1.5 };
        let mut pad = [TEXTAREA_PAD; 4];
        self.tune(self.theme.pads.input, o.padding, o.density)
            .apply(&mut pad);
        let unshaped = std::mem::replace(&mut self.shape.unshaped, true);
        let n = self
            .edit_lines(FONT_BODY, size, text.as_bytes(), width - pad[1] - pad[3])
            .len();
        self.shape.unshaped = unshaped;
        n as f32 * line_h + pad[0] + pad[2]
    }

    /// Search field with a search icon and a clear button.
    pub fn search(&mut self, id: &str, text: &mut String, o: InputOpts) -> i32 {
        let mut d = o;
        d.clearable = true;
        if d.placeholder.is_none() {
            d.placeholder = Some("Search");
        }
        let id = self.make_id(id);
        self.string_field(id, text, &d, false, Some(icons::SEARCH))
    }

    pub fn number(
        &mut self,
        id_str: &str,
        value: &mut f64,
        min: f64,
        max: f64,
        o: NumberOpts,
    ) -> bool {
        #[derive(Default)]
        struct NumberState {
            text: Vec<u8>,
            last: f64,
            init: bool,
        }
        let id = self.make_id(id_str);
        let st = self.st::<NumberState>(id ^ 0x4E554D);
        let step = if o.step > 0.0 { o.step } else { 1.0 };
        let old = *value;
        let focused = self.focus == id;
        let fmt = |v: f64| {
            let mut s = format!("{:.*}", o.decimals, v).into_bytes();
            s.truncate(63);
            s
        };
        if !st.init || (!focused && st.last != *value) {
            st.text = fmt(*value);
            st.last = *value;
            st.init = true;
        }
        let mut col = -1;
        if o.label.is_some() {
            col = self.node_new(0);
            self.node(col).gap = 6.0;
            self.soft_width(col, o.width, 160.0);
            self.open(col);
            self.field_label(o.label);
        }
        let row = self.node_new(0);
        {
            let rn = self.node(row);
            rn.dir = Dir::Row as u8;
            rn.gap = 0.0;
            rn.align = Align::Center as u8;
        }
        if col >= 0 {
            self.node(row).w = FILL;
        } else {
            self.soft_width(row, o.width, 160.0);
        }
        self.open(row);
        let io = InputOpts {
            disabled: o.disabled,
            ..Default::default()
        };
        let mut text = std::mem::take(&mut st.text);
        let f = self.text_field(id, &mut text, 64, &io, false, false, None);
        st.text = text;
        let commit = (f & SUBMITTED) != 0 || (focused && self.focus != id);
        if f & CHANGED != 0 {
            if let Some(v) = strtod(&st.text) {
                *value = v;
            }
        }
        if self.focus == id {
            let mul = if self.mods & MOD_SHIFT != 0 {
                10.0
            } else {
                1.0
            };
            if self.key_pressed(Key::Up) {
                *value += step * mul;
            }
            if self.key_pressed(Key::Down) {
                *value -= step * mul;
            }
        }
        self.close();
        let field = self.nodes[row as usize].first;
        if field >= 0 {
            self.node(field).pad[1] = 4.0;
            self.tune(self.theme.pads.number, o.padding, o.density)
                .apply(&mut self.node(field).pad);
            self.open(field);
            if let Some(suf) = o.suffix {
                let fs = self.fsz(self.theme.text_body);
                let m = self.c(Token::TextMuted);
                let t = self.text_node(suf.as_bytes(), FONT_BODY, fs, m, false);
                self.node(t).line_height = 1.3;
            }
            self.push_id(id_str);
            if self.icon_button(
                icons::MINUS,
                ButtonOpts {
                    size: ControlSize::Sm,
                    disabled: o.disabled || *value <= min,
                    tooltip: Some("Decrease"),
                    ..Default::default()
                },
            ) {
                *value -= step;
            }
            let ln = self.last_node;
            self.node(ln).w = px(26.0);
            self.node(ln).h = px(26.0);
            if self.icon_button(
                icons::PLUS,
                ButtonOpts {
                    size: ControlSize::Sm,
                    disabled: o.disabled || *value >= max,
                    tooltip: Some("Increase"),
                    ..Default::default()
                },
            ) {
                *value += step;
            }
            let ln = self.last_node;
            self.node(ln).w = px(26.0);
            self.node(ln).h = px(26.0);
            self.pop_id();
            self.close();
        }
        if col >= 0 {
            self.close();
        }
        if *value < min {
            *value = min;
        }
        if *value > max {
            *value = max;
        }
        if *value != old || commit {
            if (self.focus != id || *value != old) && f & CHANGED == 0 {
                st.text = fmt(*value);
            }
            st.last = *value;
        }
        self.last_id = id;
        *value != old
    }
}

struct EditPaint {
    buf: Vec<u8>,
    cursor: usize,
    anchor: usize,
    focused: bool,
    password: bool,
    multiline: bool,
    scroll_x: f32,
    scroll_y: f32,
    caret_phase: f64,
    font: Font,
    size: f32,
    placeholder: Option<Vec<u8>>,
    text: Color,
    placeholder_color: Color,
    caret: Color,
    selection: Color,
    line_h: f32,
    lines: Vec<Line>,
}

fn paint_edit(ui: &mut Ctx, k: usize, p: &EditPaint) {
    let unshaped = ui.shape.unshaped;
    ui.shape.unshaped = true;
    let r = ui.nodes[k].rect;
    ui.push_clip(r);
    let fh = ui.font_line_height(p.font, p.size);
    let s0 = p.cursor.min(p.anchor);
    let s1 = p.cursor.max(p.anchor);
    let len = p.buf.len();
    if len == 0 {
        if let Some(ph) = &p.placeholder {
            let y = r.y
                + if p.multiline {
                    (p.line_h - fh) * 0.5
                } else {
                    (r.h - fh) * 0.5
                };
            ui.draw_text_ellipsis(p.font, p.size, r.x, y, r.w, p.placeholder_color, ph, false);
        }
    }
    if !p.multiline {
        let y = r.y + (r.h - fh) * 0.5;
        let x = r.x - p.scroll_x;
        let masked;
        let shown: &[u8] = if p.password {
            masked = edit_mask(cp_count(&p.buf));
            &masked
        } else {
            &p.buf
        };
        if p.focused && s1 > s0 {
            let a = ui.x_at(p.font, p.size, p.password, &p.buf, s0);
            let b = ui.x_at(p.font, p.size, p.password, &p.buf, s1);
            let sr = rect(x + a, r.y + (r.h - fh) * 0.5 - 1.0, b - a, fh + 2.0);
            ui.draw_rect(sr, corners(3.0), p.selection);
        }
        ui.draw_text_line(p.font, p.size, x, y, p.text, shown, false);
        if p.focused && s1 == s0 {
            let blink = 0.5 + 0.5 * (p.caret_phase as f32 * 2.0 * PI / 1.06).cos();
            let mut a = if blink > 0.35 { 1.0 } else { 0.0 };
            if p.caret_phase < 0.5 {
                a = 1.0;
            }
            let mut cx = x + ui.x_at(p.font, p.size, p.password, &p.buf, p.cursor);
            if p.cursor == 0 {
                cx -= 1.0;
            }
            let s = ui.scale;
            let cr = rect((cx * s).round() / s - 0.5, r.y + (r.h - fh) * 0.5, 1.5, fh);
            ui.draw_rect(cr, corners(0.75), alpha(p.caret, a));
        }
    } else {
        let y0 = r.y - p.scroll_y;
        let n = p.lines.len();
        for k in 0..n {
            let l = p.lines[k];
            let ly = y0 + p.line_h * k as f32;
            if ly > r.y + r.h || ly + p.line_h < r.y {
                continue;
            }
            let ty = ly + (p.line_h - fh) * 0.5;
            let (ls, le) = (l.start as usize, l.end as usize);
            let line = &p.buf[ls..le];
            if p.focused && s1 > s0 {
                let a0 = s0.max(ls);
                let a1 = s1.min(le);
                let extends = s1 > le && k < n - 1;
                if a1 > a0 || (extends && a0 <= le && s0 <= le) {
                    let xa = ui.text_width(p.font, p.size, &line[..a0 - ls], false);
                    let xb = ui.text_width(p.font, p.size, &line[..a1.max(a0) - ls], false)
                        + if extends { 4.0 } else { 0.0 };
                    ui.draw_rect(
                        rect(r.x + xa, ly, xb - xa, p.line_h),
                        corners(2.0),
                        p.selection,
                    );
                }
            }
            ui.draw_text_line(p.font, p.size, r.x, ty, p.text, line, false);
            if p.focused && s0 == s1 {
                let mut here = p.cursor >= ls
                    && (p.cursor < le
                        || (p.cursor == le && (k == n - 1 || p.lines[k + 1].start as usize > le)));
                if k + 1 < n && p.cursor == p.lines[k + 1].start as usize && p.cursor == le {
                    here = false;
                }
                if here {
                    let blink = 0.5 + 0.5 * (p.caret_phase as f32 * 2.0 * PI / 1.06).cos();
                    let a = if blink > 0.35 || p.caret_phase < 0.5 {
                        1.0
                    } else {
                        0.0
                    };
                    let cx = r.x + ui.text_width(p.font, p.size, &line[..p.cursor - ls], false);
                    let s = ui.scale;
                    ui.draw_rect(
                        rect((cx * s).round() / s - 0.5, ty, 1.5, fh),
                        corners(0.75),
                        alpha(p.caret, a),
                    );
                }
            }
        }
    }
    ui.pop_clip();
    ui.shape.unshaped = unshaped;
}
