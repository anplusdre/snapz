//! Code block with syntax highlighting, and a JSON viewer.
use crate::ctx::*;
use crate::layout::*;
use crate::theme::{alpha, mix, oklch};
use crate::widgets::ScrollState;
use crate::*;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default)]
pub struct CodeOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub lang: Option<&'a str>,
    /// e.g. a file name
    pub title: Option<&'a str>,
    pub line_numbers: bool,
    /// 1 based line range to emphasize
    pub highlight_from: i32,
    pub highlight_to: i32,
    /// scrolls beyond this, default none
    pub max_height: f32,
    /// font size, default 13
    pub size: f32,
    /// no title bar, even with a lang
    pub no_header: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct JsonOpts {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    /// containers this deep start collapsed, default 2
    pub expand_depth: i32,
    pub max_height: f32,
}

// token kinds
const TK_TEXT: u8 = 0;
const TK_KEYWORD: u8 = 1;
const TK_TYPE: u8 = 2;
const TK_STRING: u8 = 3;
const TK_NUMBER: u8 = 4;
const TK_COMMENT: u8 = 5;
const TK_FUNC: u8 = 6;
const TK_PREPROC: u8 = 7;
const TK_PUNCT: u8 = 8;
const TK_CONST: u8 = 9;
const TK_COUNT: usize = 10;

#[derive(Clone, Copy)]
struct Lang {
    kw: &'static [&'static str],
    types: &'static [&'static str],
    line_comment: Option<&'static str>,
    block_comments: bool,
    hash_preproc: bool,
    backtick: bool,
    no_caps_types: bool,
}

const KW_C: &[&str] = &[
    "if",
    "else",
    "for",
    "while",
    "do",
    "switch",
    "case",
    "default",
    "break",
    "continue",
    "return",
    "goto",
    "typedef",
    "struct",
    "union",
    "enum",
    "static",
    "const",
    "extern",
    "volatile",
    "inline",
    "sizeof",
    "class",
    "public",
    "private",
    "protected",
    "namespace",
    "template",
    "typename",
    "new",
    "delete",
    "using",
    "virtual",
    "override",
    "auto",
    "constexpr",
    "nullptr",
    "this",
    "operator",
    "try",
    "catch",
    "throw",
];
const TY_C: &[&str] = &[
    "void", "char", "short", "int", "long", "float", "double", "bool", "unsigned", "signed",
    "size_t", "uint8_t", "uint16_t", "uint32_t", "uint64_t", "int8_t", "int16_t", "int32_t",
    "int64_t", "FILE",
];
const KW_JS: &[&str] = &[
    "if",
    "else",
    "for",
    "while",
    "do",
    "switch",
    "case",
    "default",
    "break",
    "continue",
    "return",
    "function",
    "const",
    "let",
    "var",
    "new",
    "class",
    "extends",
    "import",
    "export",
    "from",
    "async",
    "await",
    "try",
    "catch",
    "throw",
    "typeof",
    "instanceof",
    "in",
    "of",
    "this",
    "yield",
    "interface",
    "type",
    "implements",
    "public",
    "private",
    "readonly",
    "as",
];
const TY_JS: &[&str] = &[
    "string", "number", "boolean", "any", "unknown", "never", "void", "Promise", "Array", "Record",
];
const KW_PY: &[&str] = &[
    "if", "elif", "else", "for", "while", "def", "class", "return", "import", "from", "as", "with",
    "try", "except", "finally", "raise", "lambda", "yield", "pass", "break", "continue", "in",
    "is", "not", "and", "or", "global", "nonlocal", "async", "await", "del", "assert",
];
const TY_PY: &[&str] = &[
    "int", "float", "str", "bool", "list", "dict", "tuple", "set", "bytes", "self",
];
const KW_RS: &[&str] = &[
    "fn", "let", "mut", "if", "else", "match", "for", "while", "loop", "return", "struct", "enum",
    "impl", "trait", "pub", "use", "mod", "crate", "self", "Self", "where", "as", "ref", "move",
    "async", "await", "const", "static", "unsafe", "dyn", "in", "break", "continue",
];
const TY_RS: &[&str] = &[
    "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64", "usize", "isize", "bool",
    "char", "str", "String", "Vec", "Option", "Result", "Box",
];
const KW_GO: &[&str] = &[
    "func",
    "package",
    "import",
    "var",
    "const",
    "type",
    "struct",
    "interface",
    "map",
    "chan",
    "if",
    "else",
    "for",
    "range",
    "switch",
    "case",
    "default",
    "return",
    "break",
    "continue",
    "go",
    "defer",
    "select",
    "fallthrough",
    "goto",
];
const TY_GO: &[&str] = &[
    "int", "int64", "int32", "uint", "uint64", "float64", "float32", "string", "bool", "byte",
    "rune", "error",
];
const KW_SH: &[&str] = &[
    "if", "then", "else", "elif", "fi", "for", "in", "do", "done", "while", "case", "esac",
    "function", "return", "export", "local", "echo", "cd", "sudo", "cmake", "make", "git", "apt",
    "brew",
];

fn lang_for(lang: Option<&str>) -> Lang {
    let mut l = Lang {
        kw: &[],
        types: &[],
        line_comment: None,
        block_comments: false,
        hash_preproc: false,
        backtick: false,
        no_caps_types: false,
    };
    match lang {
        Some("c" | "cpp" | "c++" | "h") => {
            l.kw = KW_C;
            l.types = TY_C;
            l.line_comment = Some("//");
            l.block_comments = true;
            l.hash_preproc = true;
        }
        Some("js" | "ts" | "javascript" | "typescript") => {
            l.kw = KW_JS;
            l.types = TY_JS;
            l.line_comment = Some("//");
            l.block_comments = true;
            l.backtick = true;
        }
        Some("python" | "py") => {
            l.kw = KW_PY;
            l.types = TY_PY;
            l.line_comment = Some("#");
        }
        Some("rust" | "rs") => {
            l.kw = KW_RS;
            l.types = TY_RS;
            l.line_comment = Some("//");
            l.block_comments = true;
        }
        Some("go") => {
            l.kw = KW_GO;
            l.types = TY_GO;
            l.line_comment = Some("//");
            l.block_comments = true;
            l.backtick = true;
        }
        Some("shell" | "sh" | "bash") => {
            l.kw = KW_SH;
            l.line_comment = Some("#");
            l.no_caps_types = true;
        }
        _ => {}
    }
    l
}

fn ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c >= 0x80
}
fn ident_char(c: u8) -> bool {
    ident_start(c) || c.is_ascii_digit()
}

#[derive(Clone, Copy)]
struct Tok {
    start: usize,
    len: usize,
    kind: u8,
}

/// Tokenize one line. `in_block` carries an open block comment between lines.
fn tokenize(l: &Lang, json: bool, s: &[u8], in_block: &mut bool, out: &mut Vec<Tok>) {
    out.clear();
    let n = s.len();
    let mut i = 0;
    let emit = |out: &mut Vec<Tok>, start: usize, len: usize, kind: u8| {
        if out.len() < 256 {
            out.push(Tok { start, len, kind });
        }
    };
    while i < n {
        if *in_block {
            let st = i;
            while i < n && !(s[i] == b'*' && i + 1 < n && s[i + 1] == b'/') {
                i += 1;
            }
            if i < n {
                i += 2;
                *in_block = false;
            }
            emit(out, st, i - st, TK_COMMENT);
            continue;
        }
        let c = s[i];
        if c == b' ' || c == b'\t' {
            let st = i;
            while i < n && (s[i] == b' ' || s[i] == b'\t') {
                i += 1;
            }
            emit(out, st, i - st, TK_TEXT);
            continue;
        }
        if let Some(lc) = l.line_comment {
            if s[i..].starts_with(lc.as_bytes()) {
                emit(out, i, n - i, TK_COMMENT);
                break;
            }
        }
        if l.block_comments && c == b'/' && i + 1 < n && s[i + 1] == b'*' {
            *in_block = true;
            continue;
        }
        if l.hash_preproc && c == b'#' {
            let st = i;
            i += 1;
            while i < n && ident_char(s[i]) {
                i += 1;
            }
            emit(out, st, i - st, TK_PREPROC);
            continue;
        }
        if c == b'"' || c == b'\'' || (c == b'`' && l.backtick) {
            let st = i;
            i += 1;
            while i < n && s[i] != c {
                if s[i] == b'\\' && i + 1 < n {
                    i += 1;
                }
                i += 1;
            }
            if i < n {
                i += 1;
            }
            // JSON keys are strings followed by a colon
            let mut k = i;
            while k < n && s[k] == b' ' {
                k += 1;
            }
            emit(
                out,
                st,
                i - st,
                if json && k < n && s[k] == b':' {
                    TK_FUNC
                } else {
                    TK_STRING
                },
            );
            continue;
        }
        if c.is_ascii_digit() || (c == b'-' && json && i + 1 < n && s[i + 1].is_ascii_digit()) {
            let st = i;
            i += 1;
            while i < n && (ident_char(s[i]) || s[i] == b'.') {
                i += 1;
            }
            emit(out, st, i - st, TK_NUMBER);
            continue;
        }
        if ident_start(c) {
            let st = i;
            while i < n && ident_char(s[i]) {
                i += 1;
            }
            let w = &s[st..i];
            let len = w.len();
            let in_list = |list: &[&str]| list.iter().any(|k| k.as_bytes() == w);
            let kind = if json {
                TK_CONST
            } else if in_list(l.kw) {
                TK_KEYWORD
            } else if in_list(l.types) {
                TK_TYPE
            } else if matches!(
                w,
                b"true" | b"NULL" | b"None" | b"null" | b"false" | b"False" | b"True"
            ) {
                TK_CONST
            } else {
                let mut k = i;
                while k < n && s[k] == b' ' {
                    k += 1;
                }
                if k < n && s[k] == b'(' {
                    TK_FUNC
                } else if !l.no_caps_types && s[st].is_ascii_uppercase() && len > 1 {
                    TK_TYPE
                } else {
                    TK_TEXT
                }
            };
            emit(out, st, len, kind);
            continue;
        }
        emit(out, i, 1, TK_PUNCT);
        i += 1;
    }
}

fn syntax_colors(ui: &Ctx) -> [Color; TK_COUNT] {
    let dark = ui.mode == ThemeMode::Dark;
    let pick = |d: (f32, f32, f32), l: (f32, f32, f32)| {
        if dark {
            oklch(d.0, d.1, d.2, 1.0)
        } else {
            oklch(l.0, l.1, l.2, 1.0)
        }
    };
    [
        ui.c(Token::Foreground),
        pick((0.76, 0.14, 305.0), (0.52, 0.20, 305.0)),
        pick((0.80, 0.11, 195.0), (0.52, 0.11, 200.0)),
        pick((0.80, 0.13, 145.0), (0.52, 0.14, 150.0)),
        pick((0.80, 0.13, 60.0), (0.58, 0.16, 50.0)),
        ui.c(Token::TextMuted),
        pick((0.78, 0.12, 250.0), (0.50, 0.17, 255.0)),
        pick((0.76, 0.12, 350.0), (0.52, 0.18, 355.0)),
        ui.c(Token::TextSecondary),
        pick((0.80, 0.13, 60.0), (0.58, 0.16, 50.0)),
    ]
}

struct CodePaint {
    code: Vec<u8>,
    lang: Lang,
    json: bool,
    line_numbers: bool,
    hl_from: i32,
    hl_to: i32,
    size: f32,
    lh: f32,
    gutter: f32,
    pad: f32,
    colors: [Color; TK_COUNT],
    gutter_c: Color,
    hl_c: Color,
}

fn paint_code(ui: &mut Ctx, k: usize, p: &CodePaint) {
    let r = ui.nodes[k].rect;
    let fh = ui.font_line_height(FONT_MONO, p.size);
    let x0 = r.x + p.pad + p.gutter;
    let mut y = r.y + p.pad;
    let mut block = false;
    let mut line = 1;
    let mut i = 0usize;
    let len = p.code.len();
    let mut toks = Vec::with_capacity(256);
    while i <= len {
        if i == len && len > 0 && p.code[len - 1] == b'\n' {
            break; // no phantom line after a final newline
        }
        let mut e = i;
        while e < len && p.code[e] != b'\n' {
            e += 1;
        }
        if line >= p.hl_from && line <= p.hl_to && p.hl_from > 0 {
            ui.draw_rect(rect(r.x, y - 1.0, r.w, p.lh), corners(0.0), p.hl_c);
        }
        let ty = y + (p.lh - fh) * 0.5 - 1.0;
        if p.line_numbers {
            let ln = line.to_string();
            let w = ui.text_width(FONT_MONO, p.size, ln.as_bytes(), true);
            ui.draw_text_line(
                FONT_MONO,
                p.size,
                r.x + p.pad + p.gutter - 16.0 - w,
                ty,
                p.gutter_c,
                ln.as_bytes(),
                true,
            );
        }
        let s = &p.code[i..e];
        tokenize(&p.lang, p.json, s, &mut block, &mut toks);
        let mut x = x0;
        for t in &toks {
            let ts = &s[t.start..t.start + t.len];
            // tabs become four spaces
            if !ts.is_empty() && ts[0] == b'\t' {
                x += ui.text_width(FONT_MONO, p.size, b"    ", true) * t.len as f32;
                continue;
            }
            if t.kind != TK_TEXT || ts[0] != b' ' {
                ui.draw_text_line(
                    FONT_MONO,
                    p.size,
                    x,
                    ty,
                    p.colors[t.kind as usize],
                    ts,
                    true,
                );
            }
            x += ui.text_width(FONT_MONO, p.size, ts, true);
        }
        y += p.lh;
        line += 1;
        if e >= len {
            break;
        }
        i = e + 1;
    }
}

// ---- JSON ----

const JV_NULL: u8 = 0;
const JV_BOOL: u8 = 1;
const JV_NUM: u8 = 2;
const JV_STR: u8 = 3;
const JV_ARR: u8 = 4;
const JV_OBJ: u8 = 5;

#[derive(Clone, Copy, Default)]
struct JNode {
    ty: u8,
    key_start: i32,
    key_len: i32,
    val_start: i32,
    val_len: i32,
    parent: i32,
    first: i32,
    next: i32,
    count: i32,
    depth: i32,
}

struct JParse<'a> {
    s: &'a [u8],
    i: usize,
    nodes: Vec<JNode>,
    cap: usize,
    err: Option<&'static str>,
    err_at: usize,
}

impl JParse<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn fail(&mut self, msg: &'static str) -> bool {
        if self.err.is_none() {
            self.err = Some(msg);
            self.err_at = self.i;
        }
        false
    }
    fn string(&mut self) -> Option<(i32, i32)> {
        if self.i >= self.s.len() || self.s[self.i] != b'"' {
            self.fail("expected a string");
            return None;
        }
        self.i += 1;
        let st = self.i;
        while self.i < self.s.len() && self.s[self.i] != b'"' {
            if self.s[self.i] == b'\\' {
                self.i += 1;
            } else if self.s[self.i] < 0x20 {
                self.fail("control character in string");
                return None;
            }
            self.i += 1;
        }
        if self.i >= self.s.len() {
            self.fail("unterminated string");
            return None;
        }
        let r = (st as i32, (self.i - st) as i32);
        self.i += 1;
        Some(r)
    }
    fn new_node(&mut self, parent: i32, depth: i32, key_start: i32, key_len: i32) -> i32 {
        if self.nodes.len() >= self.cap {
            self.fail("too large");
            return -1;
        }
        self.nodes.push(JNode {
            parent,
            first: -1,
            next: -1,
            depth,
            key_start,
            key_len,
            ..Default::default()
        });
        (self.nodes.len() - 1) as i32
    }
    fn value(&mut self, parent: i32, depth: i32, key_start: i32, key_len: i32) -> i32 {
        if depth > 64 {
            self.fail("nested too deeply");
            return -1;
        }
        self.ws();
        if self.i >= self.s.len() {
            self.fail("unexpected end");
            return -1;
        }
        let me = self.new_node(parent, depth, key_start, key_len);
        if me < 0 {
            return -1;
        }
        let mu = me as usize;
        let c = self.s[self.i];
        let st = self.i;
        if c == b'{' || c == b'[' {
            let obj = c == b'{';
            let close = if obj { b'}' } else { b']' };
            self.nodes[mu].ty = if obj { JV_OBJ } else { JV_ARR };
            self.i += 1;
            self.ws();
            let mut last = -1i32;
            if self.i < self.s.len() && self.s[self.i] == close {
                self.i += 1;
                return me;
            }
            loop {
                let (mut ks, mut kl) = (0, -1);
                self.ws();
                if obj {
                    let Some((a, b)) = self.string() else {
                        return -1;
                    };
                    ks = a;
                    kl = b;
                    self.ws();
                    if self.i >= self.s.len() || self.s[self.i] != b':' {
                        self.fail("expected ':'");
                        return -1;
                    }
                    self.i += 1;
                }
                let child = self.value(me, depth + 1, ks, kl);
                if child < 0 {
                    return -1;
                }
                if last < 0 {
                    self.nodes[mu].first = child;
                } else {
                    self.nodes[last as usize].next = child;
                }
                last = child;
                self.nodes[mu].count += 1;
                self.ws();
                if self.i < self.s.len() && self.s[self.i] == b',' {
                    self.i += 1;
                    continue;
                }
                if self.i < self.s.len() && self.s[self.i] == close {
                    self.i += 1;
                    break;
                }
                self.fail(if obj {
                    "expected ',' or '}'"
                } else {
                    "expected ',' or ']'"
                });
                return -1;
            }
            return me;
        }
        if c == b'"' {
            let Some((s0, l0)) = self.string() else {
                return -1;
            };
            let n = &mut self.nodes[mu];
            n.ty = JV_STR;
            n.val_start = s0 - 1;
            n.val_len = l0 + 2;
            return me;
        }
        let rest = &self.s[self.i..];
        if c == b'-' || c.is_ascii_digit() {
            self.i += 1;
            while self.i < self.s.len()
                && matches!(
                    self.s[self.i],
                    b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-'
                )
            {
                self.i += 1;
            }
            self.nodes[mu].ty = JV_NUM;
        } else if rest.starts_with(b"true") || rest.starts_with(b"null") {
            self.nodes[mu].ty = if c == b't' { JV_BOOL } else { JV_NULL };
            self.i += 4;
        } else if rest.starts_with(b"false") {
            self.nodes[mu].ty = JV_BOOL;
            self.i += 5;
        } else {
            self.fail("unexpected character");
            return -1;
        }
        self.nodes[mu].val_start = st as i32;
        self.nodes[mu].val_len = (self.i - st) as i32;
        me
    }
}

/// By node index, a bit per node.
struct JsonState {
    collapsed: [u8; 512],
    init: bool,
}
impl Default for JsonState {
    fn default() -> Self {
        JsonState {
            collapsed: [0; 512],
            init: false,
        }
    }
}

impl Ctx {
    /// A code block with syntax highlighting, a title bar and a copy button.
    pub fn code_block(&mut self, id_str: &str, code: &str, o: CodeOpts) {
        let id = self.make_id(id_str);
        let size = self.fsz(if o.size > 0.0 { o.size } else { 13.0 });
        let lh = size * 1.6;
        let cb = code.as_bytes();
        let len = cb.len();
        let mut lines = 1;
        let mut maxw = 0.0f32;
        {
            let mut i = 0;
            while i <= len {
                let mut e = i;
                while e < len && cb[e] != b'\n' {
                    e += 1;
                }
                let tabs = cb[i..e].iter().filter(|&&c| c == b'\t').count();
                let w = self.text_width(FONT_MONO, size, &cb[i..e], true)
                    + tabs as f32 * self.text_width(FONT_MONO, size, b"   ", true);
                if w > maxw {
                    maxw = w;
                }
                if e >= len {
                    break;
                }
                i = e + 1;
                lines += 1;
            }
            if len > 0 && cb[len - 1] == b'\n' {
                lines -= 1;
            }
        }
        let pad = self
            .tune(self.theme.pads.code_block, o.padding, o.density)
            .side(16.0, 0);
        let gutter = if o.line_numbers {
            16.0 + self.text_width(
                FONT_MONO,
                size,
                &b"000"[..if lines >= 100 { 3 } else { 2 }],
                true,
            ) + 4.0
        } else {
            0.0
        };
        let content_h = lines as f32 * lh + pad * 2.0;
        let outer = self.node_new(id);
        {
            let rc = self.theme.radius_control;
            let bg = if self.mode == ThemeMode::Dark {
                mix(self.c(Token::Surface), self.c(Token::Background), 0.4)
            } else {
                self.c(Token::SurfaceMuted)
            };
            let border = self.c(Token::Border);
            let on = self.node(outer);
            on.w = FILL;
            on.radius = corners(rc);
            on.bg = bg;
            on.border = 1.0;
            on.border_color = border;
            on.flags |= NF_CLIP; // the outline is drawn over the title bar
        }
        self.open(outer);
        if (o.title.is_some() || o.lang.is_some()) && !o.no_header {
            let head = self.node_new(0);
            {
                let (surf, rc) = (self.c(Token::Surface), self.theme.radius_control);
                let pt = self.tune(self.theme.pads.code_header, Pad::NONE, None);
                let hn = self.node(head);
                hn.dir = Dir::Row as u8;
                hn.align = Align::Center as u8;
                hn.gap = 8.0;
                hn.w = FILL;
                hn.h = px(40.0);
                hn.pad[1] = 6.0;
                hn.pad[3] = 14.0;
                pt.apply(&mut hn.pad);
                hn.bg = surf;
                hn.radius = Corners {
                    tl: rc,
                    tr: rc,
                    br: 0.0,
                    bl: 0.0,
                };
            }
            self.open(head);
            let m = self.c(Token::TextMuted);
            self.icon_node(
                if o.title.is_some() {
                    icons::FILE_TEXT
                } else {
                    icons::CODE
                },
                14.0,
                m,
            );
            let fs = self.fsz(self.theme.text_sm);
            let sc = self.c(Token::TextSecondary);
            let t = self.text_node(
                o.title.or(o.lang).unwrap().as_bytes(),
                FONT_MEDIUM,
                fs,
                sc,
                false,
            );
            self.node(t).line_height = 1.3;
            self.node(t).w = FILL;
            if let (Some(_), Some(lang)) = (o.title, o.lang) {
                self.badge(
                    lang,
                    BadgeOpts {
                        size: ControlSize::Sm,
                        ..Default::default()
                    },
                );
            }
            self.push_id(id_str);
            self.copy_button("copy", code);
            self.pop_id();
            self.close();
            let line = self.leaf(0, FILL, px(1.0));
            self.node(line).bg = self.c(Token::Border);
        }
        let scrolls = o.max_height > 0.0 && content_h > o.max_height;
        let sb = Boxed {
            width: FILL,
            height: if scrolls { px(o.max_height) } else { FIT },
            ..Default::default()
        };
        let sid = id ^ 0x5C0D;
        let bd = self.backdrop();
        self.st::<ScrollState>(sid).fade = bd; // long lines fade out at the edge
        self.scroll_begin_ex(sid, &sb, true);
        if !scrolls {
            let cur = self.current();
            self.node(cur).h = FIT;
            self.node(cur).min_h = 0.0;
        }
        let canvas = self.leaf(0, FILL, px(content_h));
        self.node(canvas).min_w = maxw + gutter + pad * 2.0 + 8.0; // at least as wide as the code; the band spans the block
        let json = o.lang == Some("json");
        let accent = if self.accent == Accent::Neutral {
            self.c(Token::Foreground)
        } else {
            self.c(Token::Accent)
        };
        let p = CodePaint {
            code: cb.to_vec(),
            lang: lang_for(if json { None } else { o.lang }),
            json,
            line_numbers: o.line_numbers,
            hl_from: o.highlight_from,
            hl_to: if o.highlight_to > 0 {
                o.highlight_to
            } else {
                o.highlight_from
            },
            size,
            lh,
            gutter,
            pad,
            colors: syntax_colors(self),
            gutter_c: alpha(self.c(Token::TextMuted), 0.7),
            hl_c: alpha(
                accent,
                if self.mode == ThemeMode::Dark {
                    0.12
                } else {
                    0.08
                },
            ),
        };
        self.node(canvas).paint =
            Some(Rc::new(move |ui: &mut Ctx, k: usize| paint_code(ui, k, &p)));
        self.scroll_end_ex();
        self.close();
        self.last_id = id;
    }

    #[allow(clippy::too_many_arguments)]
    fn json_rows(
        &mut self,
        id: Id,
        p: &JParse,
        st: &mut JsonState,
        node: i32,
        col: &[Color; TK_COUNT],
        last: bool,
    ) {
        let nd = p.nodes[node as usize];
        let container = nd.ty == JV_ARR || nd.ty == JV_OBJ;
        let bit = |st: &JsonState| {
            node < 4096 && (st.collapsed[(node >> 3) as usize] >> (node & 7)) & 1 != 0
        };
        let mut collapsed = bit(st);
        let rid = hash(&node.to_le_bytes(), id);
        let r = self.interact(rid, 0);
        if r.clicked && container && node < 4096 {
            st.collapsed[(node >> 3) as usize] ^= 1u8 << (node & 7);
            collapsed = !collapsed;
        }
        let hv = self.st::<f32>(rid);
        self.tween(
            hv,
            if r.hovered && container { 1.0 } else { 0.0 },
            T_HIGHLIGHT,
        );
        let fs = self.fsz(13.0);
        let row = self.node_new(rid);
        {
            let bg = alpha(self.c(Token::Hover), *hv);
            let rn = self.node(row);
            rn.dir = Dir::Row as u8;
            rn.align = Align::Center as u8;
            rn.gap = 0.0;
            rn.h = px(24.0);
            rn.w = FILL;
            rn.pad[3] = 8.0 + 16.0 * nd.depth as f32;
            rn.radius = corners(6.0);
            rn.bg = bg;
        }
        if container {
            self.mark_interactive(row, 0);
            if r.hovered {
                self.set_cursor(Cursor::Hand);
            }
        }
        self.open(row);
        if container {
            let m = self.c(Token::TextMuted);
            self.chevron_node(if collapsed { -PI * 0.5 } else { 0.0 }, 12.0, m);
        } else {
            self.gap(12.0);
        }
        self.gap(4.0);
        if nd.key_len >= 0 && nd.parent >= 0 && p.nodes[nd.parent as usize].ty == JV_OBJ {
            let mut key = Vec::with_capacity(nd.key_len as usize + 2);
            key.push(b'"');
            key.extend_from_slice(
                &p.s[nd.key_start as usize..(nd.key_start + nd.key_len) as usize],
            );
            key.push(b'"');
            let k = self.text_node(&key, FONT_MONO, fs, col[TK_FUNC as usize], false);
            self.node(k).line_height = 1.3;
            let c = self.text_node(b": ", FONT_MONO, fs, col[TK_PUNCT as usize], false);
            self.node(c).line_height = 1.3;
        }
        let raw = || p.s[nd.val_start as usize..(nd.val_start + nd.val_len) as usize].to_vec();
        let (val, vc): (Vec<u8>, Color) = match nd.ty {
            JV_OBJ => (
                if collapsed {
                    format!(
                        "{{ {} key{} }}",
                        nd.count,
                        if nd.count == 1 { "" } else { "s" }
                    )
                    .into_bytes()
                } else {
                    b"{".to_vec()
                },
                col[TK_PUNCT as usize],
            ),
            JV_ARR => (
                if collapsed {
                    format!(
                        "[ {} item{} ]",
                        nd.count,
                        if nd.count == 1 { "" } else { "s" }
                    )
                    .into_bytes()
                } else {
                    b"[".to_vec()
                },
                col[TK_PUNCT as usize],
            ),
            JV_STR => (raw(), col[TK_STRING as usize]),
            JV_NUM => (raw(), col[TK_NUMBER as usize]),
            _ => (raw(), col[TK_CONST as usize]),
        };
        let v = self.text_node(&val, FONT_MONO, fs, vc, false);
        self.node(v).line_height = 1.3;
        if (!container || collapsed) && !last {
            let c = self.text_node(b",", FONT_MONO, fs, col[TK_PUNCT as usize], false);
            self.node(c).line_height = 1.3;
        }
        self.close();
        if container && !collapsed {
            let mut c = nd.first;
            while c >= 0 {
                let next = p.nodes[c as usize].next;
                self.json_rows(id, p, st, c, col, next < 0);
                c = next;
            }
            let close = self.node_new(0);
            {
                let cn = self.node(close);
                cn.dir = Dir::Row as u8;
                cn.align = Align::Center as u8;
                cn.h = px(24.0);
                cn.pad[3] = 8.0 + 16.0 * nd.depth as f32 + 16.0;
            }
            self.open(close);
            let s: &[u8] = if nd.ty == JV_OBJ {
                if last {
                    b"}"
                } else {
                    b"},"
                }
            } else if last {
                b"]"
            } else {
                b"],"
            };
            let t = self.text_node(s, FONT_MONO, fs, col[TK_PUNCT as usize], false);
            self.node(t).line_height = 1.3;
            self.close();
        }
    }

    /// A collapsible JSON tree with typed colors and item counts. Returns false
    /// (and shows the error) when the text is not valid JSON.
    pub fn json_view(&mut self, id_str: &str, json: &str, o: JsonOpts) -> bool {
        let id = self.make_id(id_str);
        let st = self.st::<JsonState>(id);
        let mut p = JParse {
            s: json.as_bytes(),
            i: 0,
            nodes: Vec::new(),
            cap: 4096,
            err: None,
            err_at: 0,
        };
        let root = p.value(-1, 0, 0, -1);
        if root >= 0 {
            p.ws();
            if p.i < p.s.len() {
                p.fail("unexpected text after the value");
            }
        }
        let ok = root >= 0 && p.err.is_none();
        if ok && !st.init {
            let depth = if o.expand_depth > 0 {
                o.expand_depth
            } else {
                2
            };
            for (k, n) in p.nodes.iter().enumerate().take(4096) {
                if (n.ty == JV_ARR || n.ty == JV_OBJ) && n.depth >= depth {
                    st.collapsed[k >> 3] |= 1u8 << (k & 7);
                }
            }
            st.init = true;
        }
        let col = syntax_colors(self);
        let outer = self.node_new(id);
        {
            let rc = self.theme.radius_control;
            let bg = if self.mode == ThemeMode::Dark {
                mix(self.c(Token::Surface), self.c(Token::Background), 0.4)
            } else {
                self.c(Token::SurfaceMuted)
            };
            let border = self.c(Token::Border);
            let on = self.node(outer);
            on.w = FILL;
            on.radius = corners(rc);
            on.bg = bg;
            on.border = 1.0;
            on.border_color = border;
            on.flags |= NF_CLIP; // the outline is drawn over the title bar
        }
        self.open(outer);
        let pad = self
            .tune(self.theme.pads.json_view, o.padding, o.density)
            .side(8.0, 0);
        let sb = Boxed {
            width: FILL,
            pad,
            max_height: if o.max_height > 0.0 {
                o.max_height
            } else {
                0.0
            },
            ..Default::default()
        };
        self.scroll_begin_ex(id ^ 0x15011, &sb, false);
        let cur = self.current();
        self.node(cur).h = FIT;
        self.node(cur).min_h = 0.0;
        if o.max_height > 0.0 {
            self.node(cur).max_h = o.max_height;
        }
        if ok {
            self.push_id(id_str);
            self.json_rows(id, &p, st, root, &col, true);
            self.pop_id();
        } else {
            let (mut line, mut colno) = (1, 1);
            for k in 0..p.err_at.min(p.s.len()) {
                if p.s[k] == b'\n' {
                    line += 1;
                    colno = 1;
                } else {
                    colno += 1;
                }
            }
            let row = self.node_new(0);
            {
                let pt = self.tune(self.theme.pads.json_row, Pad::NONE, None);
                let n = self.node(row);
                n.dir = Dir::Row as u8;
                n.gap = 8.0;
                n.align = Align::Center as u8;
                n.pad[0] = 6.0;
                n.pad[2] = 6.0;
                n.pad[3] = 6.0;
                pt.apply(&mut n.pad);
            }
            self.open(row);
            let d = self.c(Token::Danger);
            self.icon_node(icons::CIRCLE_ALERT, 16.0, d);
            let msg = format!(
                "Invalid JSON: {} (line {}, column {})",
                p.err.unwrap_or("error"),
                line,
                colno
            );
            let fs = self.fsz(self.theme.text_sm);
            let t = self.text_node(msg.as_bytes(), FONT_BODY, fs, d, true);
            self.node(t).line_height = 1.4;
            self.close();
        }
        self.scroll_end_ex();
        self.close();
        self.last_id = id;
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tokenize_c_line() {
        let l = lang_for(Some("c"));
        let mut b = false;
        let mut t = Vec::new();
        tokenize(&l, false, b"static int f(x); // hi", &mut b, &mut t);
        let kinds: Vec<u8> = t.iter().map(|t| t.kind).collect();
        assert_eq!(
            kinds,
            vec![
                TK_KEYWORD, TK_TEXT, TK_TYPE, TK_TEXT, TK_FUNC, TK_PUNCT, TK_TEXT, TK_PUNCT,
                TK_PUNCT, TK_TEXT, TK_COMMENT
            ]
        );
        let mut p = JParse {
            s: b"{\"a\": [1, true]}",
            i: 0,
            nodes: Vec::new(),
            cap: 64,
            err: None,
            err_at: 0,
        };
        assert_eq!(p.value(-1, 0, 0, -1), 0);
        assert_eq!(p.nodes.len(), 4);
        assert!(p.err.is_none());
    }
}
