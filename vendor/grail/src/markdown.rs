//! A read-only Markdown view: headings, paragraphs, emphasis, code, links, lists, quotes,
//! tables and rules. Parse once with [`Markdown::parse`] and keep it; drawing is per frame.
use crate::ctx::*;
use crate::layout::*;
use crate::*;
use std::rc::Rc;

#[derive(Clone, Debug, Default, PartialEq)]
struct Style {
    bold: bool,
    italic: bool,
    code: bool,
    strike: bool,
    link: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct Inline {
    text: String,
    style: Style,
}

#[derive(Clone, Debug, PartialEq)]
enum Block {
    Heading(u8, Vec<Inline>),
    Para(Vec<Inline>),
    Code(String, String),
    Quote(Vec<Block>),
    List {
        start: Option<u32>,
        items: Vec<Vec<Block>>,
        tasks: Vec<Option<Task>>,
    },
    Table(Vec<String>, Vec<Vec<String>>),
    Rule,
}

/// A list item that starts with `[ ]` or `[x]` (only from [`Markdown::parse_tasks`]).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Task {
    line: usize, // in the parsed text, from 0
    done: bool,
}

/// A parsed Markdown document.
#[derive(Clone, Debug, Default)]
pub struct Markdown {
    blocks: Vec<Block>,
}

/// Options for [`Ctx::markdown`].
#[derive(Clone, Copy, Debug)]
pub struct MarkdownOpts {
    /// Body text size.
    pub size: f32,
}

impl Default for MarkdownOpts {
    fn default() -> Self {
        MarkdownOpts { size: 14.0 }
    }
}

/// Colors for [`Ctx::markdown_ex`]; `None` keeps [`Ctx::markdown`]'s look (inline code and links in the text color).
#[derive(Clone, Copy, Debug, Default)]
pub struct MarkdownColors {
    /// Inline code: file paths, commands and names stand out from the prose.
    pub code: Option<Color>,
    /// Links (still underlined).
    pub link: Option<Color>,
}

fn is_rule(t: &str) -> bool {
    let s: String = t.chars().filter(|c| !c.is_whitespace()).collect();
    s.len() >= 3
        && ["-", "*", "_"]
            .iter()
            .any(|m| s.chars().all(|c| m.starts_with(c)))
}

fn heading_of(t: &str) -> Option<(u8, &str)> {
    let n = t.chars().take_while(|c| *c == '#').count();
    let rest = t.get(n..)?;
    ((1..=6).contains(&n) && (rest.is_empty() || rest.starts_with(' ')))
        .then(|| (n as u8, rest.trim().trim_end_matches('#').trim_end()))
}

fn fence_of(t: &str) -> Option<&'static str> {
    if t.starts_with("```") {
        Some("```")
    } else if t.starts_with("~~~") {
        Some("~~~")
    } else {
        None
    }
}

/// (ordered start, text offset) for a list item line, measured from its first non-space.
fn bullet_of(t: &str) -> Option<(Option<u32>, usize)> {
    if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") {
        return Some((None, 2));
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    let rest = t.get(digits..)?;
    if (1..=9).contains(&digits) && (rest.starts_with(". ") || rest.starts_with(") ")) {
        return Some((t[..digits].parse().ok(), digits + 2));
    }
    None
}

/// A task's mark at the start of a list item's text: done or not, and the text after it.
fn task_of(t: &str) -> Option<(bool, &str)> {
    let rest = t.trim_start();
    let (done, rest) = match rest.get(..3)? {
        "[ ]" => (false, &rest[3..]),
        "[x]" | "[X]" => (true, &rest[3..]),
        _ => return None,
    };
    rest.starts_with([' ', '\t'])
        .then(|| (done, rest.trim_start()))
}

fn indent_of(l: &str) -> usize {
    l.chars().take_while(|c| *c == ' ').count() + l.chars().take_while(|c| *c == '\t').count() * 4
}

fn cells_of(l: &str) -> Vec<String> {
    let t = l.trim().trim_start_matches('|').trim_end_matches('|');
    t.split('|')
        .map(|c| plain(&parse_inline(c.trim())))
        .collect()
}

fn is_delimiter(l: &str) -> bool {
    let t = l.trim();
    t.contains('-') && t.contains('|') && t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

fn starts_block(l: &str) -> bool {
    let t = l.trim_start();
    heading_of(t).is_some()
        || fence_of(t).is_some()
        || t.starts_with('>')
        || bullet_of(t).is_some()
        || is_rule(t)
}

/// `starts`: the address each line of the whole text starts at, to tell which line a task is on; None reads no tasks.
fn parse_blocks(lines: &[&str], starts: Option<&[usize]>) -> Vec<Block> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim_start();
        if t.is_empty() {
            i += 1;
        } else if let Some(fence) = fence_of(t) {
            let lang = t[3..].trim().to_string();
            let mut body = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with(fence) {
                body.push(lines[i]);
                i += 1;
            }
            i += 1;
            out.push(Block::Code(lang, body.join("\n")));
        } else if let Some((level, text)) = heading_of(t) {
            out.push(Block::Heading(level, parse_inline(text)));
            i += 1;
        } else if is_rule(t) {
            out.push(Block::Rule);
            i += 1;
        } else if t.starts_with('>') {
            let mut inner = Vec::new();
            while i < lines.len() && lines[i].trim_start().starts_with('>') {
                let s = &lines[i].trim_start()[1..];
                inner.push(s.strip_prefix(' ').unwrap_or(s));
                i += 1;
            }
            out.push(Block::Quote(parse_blocks(&inner, starts)));
        } else if let Some((start, _)) = bullet_of(t) {
            let base = indent_of(line);
            let mut items: Vec<Vec<&str>> = Vec::new();
            let mut tasks = Vec::new();
            while i < lines.len() {
                let l = lines[i];
                let lt = l.trim_start();
                match bullet_of(lt) {
                    Some((s, _)) if indent_of(l) <= base + 1 && s.is_some() != start.is_some() => {
                        break
                    }
                    Some((_, offset)) if indent_of(l) <= base + 1 => {
                        let text = &lt[offset..];
                        let task = starts.and_then(|s| {
                            let (done, rest) = task_of(text)?;
                            // every line is a slice of the whole text
                            let line = s.partition_point(|&a| a <= text.as_ptr() as usize) - 1;
                            Some((Task { line, done }, rest))
                        });
                        tasks.push(task.map(|t| t.0));
                        items.push(vec![task.map_or(text, |t| t.1)]);
                        i += 1;
                    }
                    _ if lt.is_empty() => {
                        // A blank line stays in the list only if more of the list follows.
                        let next = lines.get(i + 1).copied().unwrap_or("");
                        if indent_of(next) > base + 1 || bullet_of(next.trim_start()).is_some() {
                            items.last_mut().unwrap().push("");
                            i += 1;
                        } else {
                            break;
                        }
                    }
                    _ if indent_of(l) > base + 1 => {
                        let cut = l.len() - l.trim_start().len();
                        items.last_mut().unwrap().push(&l[cut.min(base + 2)..]);
                        i += 1;
                    }
                    _ if starts_block(l) => break,
                    _ => {
                        items.last_mut().unwrap().push(lt);
                        i += 1;
                    }
                }
            }
            out.push(Block::List {
                start,
                items: items.iter().map(|it| parse_blocks(it, starts)).collect(),
                tasks,
            });
        } else if line.contains('|') && lines.get(i + 1).is_some_and(|n| is_delimiter(n)) {
            let head = cells_of(line);
            let mut rows = Vec::new();
            i += 2;
            while i < lines.len() && lines[i].contains('|') && !lines[i].trim().is_empty() {
                rows.push(cells_of(lines[i]));
                i += 1;
            }
            out.push(Block::Table(head, rows));
        } else {
            let (mut body, mut raw) = (vec![t.trim_end()], vec![t]);
            i += 1;
            while i < lines.len() && !lines[i].trim().is_empty() && !starts_block(lines[i]) {
                body.push(lines[i].trim());
                raw.push(lines[i]);
                i += 1;
            }
            // "Title" underlined with === or --- is a heading; starts_block treats --- as a rule.
            if body.len() == 1
                && lines
                    .get(i)
                    .is_some_and(|n| n.trim().len() >= 2 && n.trim().chars().all(|c| c == '-'))
            {
                out.push(Block::Heading(2, parse_inline(body[0])));
                i += 1;
            } else if body.len() >= 2 && body.last().unwrap().chars().all(|c| c == '=') {
                body.pop();
                out.push(Block::Heading(1, parse_inline(&body.join("\n"))));
            } else {
                out.push(Block::Para(parse_inline(&joined(
                    &body,
                    &raw,
                    starts.is_some(),
                ))));
            }
        }
    }
    out
}

/// A paragraph's lines as one text. `soft` (a document's file, from [`Markdown::parse_tasks`]): a line break is a space,
/// as in CommonMark, unless the line ends in two spaces or `\\`; else every line break is kept.
fn joined(body: &[&str], raw: &[&str], soft: bool) -> String {
    if !soft {
        return body.join("\n");
    }
    let mut out = String::new();
    for (n, (line, raw)) in body.iter().zip(raw).enumerate() {
        let hard = raw.ends_with("  ") || (line.ends_with('\\') && !line.ends_with("\\\\"));
        out.push_str(if hard {
            line.strip_suffix('\\').unwrap_or(line)
        } else {
            line
        });
        if n + 1 < body.len() {
            out.push(if hard { '\n' } else { ' ' });
        }
    }
    out
}

fn push(out: &mut Vec<Inline>, buf: &mut String, style: &Style) {
    if !buf.is_empty() {
        out.push(Inline {
            text: std::mem::take(buf),
            style: style.clone(),
        });
    }
}

fn parse_inline(s: &str) -> Vec<Inline> {
    let chars: Vec<char> = s.chars().collect();
    let find = |from: usize, pat: &[char]| {
        (from..chars.len().saturating_sub(pat.len() - 1)).find(|&k| &chars[k..k + pat.len()] == pat)
    };
    let (mut out, mut buf, mut style, mut i) = (Vec::new(), String::new(), Style::default(), 0);
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '\\' && next.is_some_and(|n| n.is_ascii_punctuation()) {
            buf.push(next.unwrap());
            i += 2;
        } else if c == '\n' {
            push(&mut out, &mut buf, &style);
            out.push(Inline {
                text: "\n".to_string(),
                style: Style::default(),
            });
            i += 1;
        } else if c == '`' {
            match find(i + 1, &['`']) {
                Some(end) => {
                    push(&mut out, &mut buf, &style);
                    out.push(Inline {
                        text: chars[i + 1..end].iter().collect(),
                        style: Style {
                            code: true,
                            ..style.clone()
                        },
                    });
                    i = end + 1;
                }
                None => {
                    buf.push(c);
                    i += 1;
                }
            }
        } else if (c == '*' || c == '_' || c == '~')
            && next == Some(c)
            && (style_on(&style, c) || find(i + 2, &[c, c]).is_some())
        {
            push(&mut out, &mut buf, &style);
            if c == '~' {
                style.strike = !style.strike;
            } else {
                style.bold = !style.bold;
            }
            i += 2;
        } else if (c == '*'
            || (c == '_' && (style.italic || i == 0 || !chars[i - 1].is_alphanumeric())))
            && (style.italic
                || (next != Some(c)
                    && next.is_some_and(|n| !n.is_whitespace())
                    && find(i + 1, &[c]).is_some()))
        {
            push(&mut out, &mut buf, &style);
            style.italic = !style.italic;
            i += 1;
        } else if c == '[' || (c == '!' && next == Some('[')) {
            let open = if c == '!' { i + 1 } else { i };
            let link = find(open + 1, &[']', '('])
                .and_then(|close| find(close + 2, &[')']).map(|end| (close, end)));
            match link {
                Some((close, end)) => {
                    push(&mut out, &mut buf, &style);
                    let label: String = chars[open + 1..close].iter().collect();
                    let url: String = chars[close + 2..end].iter().collect();
                    let url = url
                        .split_whitespace()
                        .next()
                        .unwrap_or_default()
                        .to_string();
                    let inner = Style {
                        link: (c == '[').then_some(url),
                        ..style.clone()
                    };
                    for mut piece in parse_inline(&label) {
                        piece.style.link = inner.link.clone();
                        piece.style.bold |= inner.bold;
                        piece.style.italic |= inner.italic;
                        out.push(piece);
                    }
                    i = end + 1;
                }
                None => {
                    buf.push(c);
                    i += 1;
                }
            }
        } else if c == '<'
            && find(i + 1, &['>'])
                .is_some_and(|e| is_url(&chars[i + 1..e].iter().collect::<String>()))
        {
            let end = find(i + 1, &['>']).unwrap();
            push(&mut out, &mut buf, &style);
            let url: String = chars[i + 1..end].iter().collect();
            out.push(Inline {
                text: url.clone(),
                style: Style {
                    link: Some(url),
                    ..style.clone()
                },
            });
            i = end + 1;
        } else if (c == 'h')
            && (i == 0 || !chars[i - 1].is_alphanumeric())
            && is_url(
                &chars[i..(i + 8).min(chars.len())]
                    .iter()
                    .collect::<String>(),
            )
        {
            let mut end = i;
            while end < chars.len()
                && !chars[end].is_whitespace()
                && chars[end] != ')'
                && chars[end] != '>'
            {
                end += 1;
            }
            while end > i && matches!(chars[end - 1], '.' | ',' | ';' | ':' | '!' | '?') {
                end -= 1;
            }
            push(&mut out, &mut buf, &style);
            let url: String = chars[i..end].iter().collect();
            out.push(Inline {
                text: url.clone(),
                style: Style {
                    link: Some(url),
                    ..style.clone()
                },
            });
            i = end;
        } else {
            buf.push(c);
            i += 1;
        }
    }
    push(&mut out, &mut buf, &style);
    out
}

fn style_on(s: &Style, c: char) -> bool {
    if c == '~' {
        s.strike
    } else {
        s.bold
    }
}

fn is_url(s: &str) -> bool {
    s.starts_with("http://") || s.starts_with("https://")
}

fn plain(inl: &[Inline]) -> String {
    inl.iter().map(|i| i.text.as_str()).collect()
}

impl Markdown {
    pub fn parse(text: &str) -> Self {
        let clean = text.replace("\r\n", "\n");
        let lines: Vec<&str> = clean.split('\n').collect();
        Markdown {
            blocks: parse_blocks(&lines, None),
        }
    }

    /// [`Markdown::parse`] for a document's file, with list items that start with `[ ]` or `[x]` read as tasks: they draw
    /// a checkbox in place of their bullet or number. See [`Ctx::markdown_tasks`]. Lines wrapped in the file join into
    /// one paragraph, as in CommonMark (a line ending in two spaces or `\\` still breaks); [`Markdown::parse`] keeps
    /// every line break, as chat text wants.
    pub fn parse_tasks(text: &str) -> Self {
        let clean = text.replace("\r\n", "\n");
        let lines: Vec<&str> = clean.split('\n').collect();
        let starts: Vec<usize> = lines.iter().map(|l| l.as_ptr() as usize).collect();
        Markdown {
            blocks: parse_blocks(&lines, Some(&starts)),
        }
    }
}

/// Words of one line; pieces of a word touch, words wrap.
fn words(line: &[&Inline]) -> Vec<Vec<(String, Style)>> {
    let (mut all, mut word): (Vec<Vec<(String, Style)>>, Vec<(String, Style)>) =
        (Vec::new(), Vec::new());
    for inl in line {
        let mut start = 0;
        for (k, ch) in inl.text.char_indices() {
            if ch.is_whitespace() && !inl.style.code {
                if k > start {
                    word.push((inl.text[start..k].to_string(), inl.style.clone()));
                }
                if !word.is_empty() {
                    all.push(std::mem::take(&mut word));
                }
                start = k + ch.len_utf8();
            }
        }
        if start < inl.text.len() {
            word.push((inl.text[start..].to_string(), inl.style.clone()));
        }
    }
    if !word.is_empty() {
        all.push(word);
    }
    all
}

struct Draw {
    size: f32,
    color: Color,
    font: Font,
    clicked: Option<String>,
    links: i32,
    colors: MarkdownColors,
    tickable: bool,
    ticked: Option<usize>,
}

impl Ctx {
    /// Draws a parsed document. Returns a link's URL on the frame it is clicked;
    /// opening it is up to you, so check the scheme first.
    pub fn markdown(&mut self, id: &str, doc: &Markdown, o: MarkdownOpts) -> Option<String> {
        self.markdown_ex(id, doc, o, MarkdownColors::default())
    }

    /// [`Ctx::markdown`] with inline code and links in colors of their own.
    pub fn markdown_ex(
        &mut self,
        id: &str,
        doc: &Markdown,
        o: MarkdownOpts,
        colors: MarkdownColors,
    ) -> Option<String> {
        self.md_doc(id, doc, o, colors, false).clicked
    }

    /// Draws a document from [`Markdown::parse_tasks`] whose checkboxes can be clicked (`enabled`) or only read. Returns
    /// the line (from 0, in the parsed text) of the task clicked this frame. The document stays as it is: change the
    /// text and parse it again.
    pub fn markdown_tasks(
        &mut self,
        id: &str,
        doc: &Markdown,
        o: MarkdownOpts,
        enabled: bool,
    ) -> Option<usize> {
        self.md_doc(id, doc, o, MarkdownColors::default(), enabled)
            .ticked
    }

    fn md_doc(
        &mut self,
        id: &str,
        doc: &Markdown,
        o: MarkdownOpts,
        colors: MarkdownColors,
        tickable: bool,
    ) -> Draw {
        let mut d = Draw {
            size: o.size,
            color: Color::FOREGROUND,
            font: FONT_BODY,
            clicked: None,
            links: 0,
            colors,
            tickable,
            ticked: None,
        };
        self.push_id(id);
        self.column(
            Boxed {
                width: FILL,
                gap: 10.0,
                ..Default::default()
            },
            |ui| ui.md_blocks(&doc.blocks, &mut d),
        );
        self.pop_id();
        d
    }

    fn md_blocks(&mut self, blocks: &[Block], d: &mut Draw) {
        for (k, b) in blocks.iter().enumerate() {
            self.push_id_int(k as i32);
            match b {
                Block::Heading(level, inl) => {
                    if k > 0 {
                        self.gap(6.0);
                    }
                    let (font, size) = match level {
                        1 => (FONT_DISPLAY, 22.0),
                        2 => (FONT_MEDIUM, 18.0),
                        3 => (FONT_MEDIUM, 16.0),
                        _ => (FONT_MEDIUM, d.size),
                    };
                    let (s, f) = (d.size, d.font);
                    d.size = size;
                    d.font = font;
                    self.md_inline(inl, d);
                    d.size = s;
                    d.font = f;
                }
                Block::Para(inl) => self.md_inline(inl, d),
                Block::Code(lang, code) => self.code_block(
                    "code",
                    code,
                    CodeOpts {
                        lang: (!lang.is_empty()).then_some(lang.as_str()),
                        ..Default::default()
                    },
                ),
                Block::Rule => self.separator(),
                Block::Quote(inner) => {
                    let c = d.color;
                    d.color = Color::TEXT_SECONDARY;
                    self.row(
                        Boxed {
                            width: FILL,
                            gap: 12.0,
                            align: Align::Stretch,
                            ..Default::default()
                        },
                        |ui| {
                            ui.boxed(
                                Boxed {
                                    width: px(3.0),
                                    radius: 2.0,
                                    bg: Color::BORDER,
                                    ..Default::default()
                                },
                                |_| {},
                            );
                            ui.column(
                                Boxed {
                                    width: FILL,
                                    gap: 8.0,
                                    ..Default::default()
                                },
                                |ui| ui.md_blocks(inner, d),
                            );
                        },
                    );
                    d.color = c;
                }
                Block::List {
                    start,
                    items,
                    tasks,
                } => {
                    let gap = if tasks.iter().any(Option::is_some) {
                        8.0
                    } else {
                        4.0
                    }; // room to click one, not its neighbor
                    self.column(
                        Boxed {
                            width: FILL,
                            gap,
                            ..Default::default()
                        },
                        |ui| {
                            for (n, item) in items.iter().enumerate() {
                                ui.push_id_int(n as i32);
                                let marker = start
                                    .map_or("•".to_string(), |s| format!("{}.", s as usize + n));
                                let size = d.size;
                                let color = d.color;
                                let task = tasks.get(n).copied().flatten();
                                ui.row(
                                    Boxed {
                                        width: FILL,
                                        gap: if task.is_some() { 8.0 } else { 4.0 },
                                        align: Align::Start,
                                        ..Default::default()
                                    },
                                    |ui| {
                                        if let Some(t) = task {
                                            let mut done = t.done;
                                            if ui.checkbox_ex(
                                                "",
                                                &mut done,
                                                CheckOpts {
                                                    disabled: !d.tickable,
                                                    ..Default::default()
                                                },
                                            ) {
                                                d.ticked = Some(t.line);
                                            }
                                            ui.column(
                                                Boxed {
                                                    width: FILL,
                                                    gap: 6.0,
                                                    ..Default::default()
                                                },
                                                |ui| ui.md_blocks(item, d),
                                            );
                                            return;
                                        }
                                        ui.row(
                                            Boxed {
                                                width: px(22.0),
                                                justify: Justify::End,
                                                pad_right: 4.0,
                                                ..Default::default()
                                            },
                                            |ui| {
                                                ui.text_ex(
                                                    &marker,
                                                    &TextOpts {
                                                        size,
                                                        color: if start.is_some() {
                                                            color
                                                        } else {
                                                            Color::TEXT_MUTED
                                                        },
                                                        tabular: true,
                                                        ..Default::default()
                                                    },
                                                );
                                            },
                                        );
                                        ui.column(
                                            Boxed {
                                                width: FILL,
                                                gap: 6.0,
                                                ..Default::default()
                                            },
                                            |ui| ui.md_blocks(item, d),
                                        );
                                    },
                                );
                                ui.pop_id();
                            }
                        },
                    );
                }
                Block::Table(head, rows) => {
                    let cols: Vec<TableColumn> = head
                        .iter()
                        .map(|c| TableColumn {
                            title: c,
                            ..Default::default()
                        })
                        .collect();
                    self.table_begin(
                        "table",
                        &cols,
                        TableOpts {
                            compact: true,
                            ..Default::default()
                        },
                    );
                    for row in rows {
                        self.table_row(false);
                        // a cell's words wrap: a document's table is read, and a narrow one would cut every cell
                        for c in row.iter().take(cols.len()) {
                            self.table_cell();
                            self.text_ex(
                                c,
                                &TextOpts {
                                    size: d.size,
                                    color: d.color,
                                    width: FILL,
                                    ..Default::default()
                                },
                            );
                        }
                    }
                    self.table_end();
                }
            }
            self.pop_id();
        }
    }

    fn md_inline(&mut self, inl: &[Inline], d: &mut Draw) {
        let lines: Vec<Vec<&Inline>> = inl
            .split(|i| i.text == "\n")
            .map(|l| l.iter().collect())
            .collect();
        self.column(
            Boxed {
                width: FILL,
                gap: 2.0,
                ..Default::default()
            },
            |ui| {
                for (n, line) in lines.iter().enumerate() {
                    if line.iter().all(|i| i.style == Style::default()) {
                        let text: String = line.iter().map(|i| i.text.as_str()).collect();
                        ui.text_ex(
                            &text,
                            &TextOpts {
                                font: d.font,
                                size: d.size,
                                color: d.color,
                                width: FILL,
                                ..Default::default()
                            },
                        );
                        continue;
                    }
                    ui.push_id_int(n as i32);
                    let space = d.size * 0.28;
                    // the space between words is inside each word, not the row's gap: a wrapped row puts its gap between
                    // lines too, which spread a styled paragraph's lines wider than a plain one's
                    ui.row(
                        Boxed {
                            width: FILL,
                            wrap: true,
                            ..Default::default()
                        },
                        |ui| {
                            for word in words(line) {
                                ui.row(
                                    Boxed {
                                        pad_right: space,
                                        ..Default::default()
                                    },
                                    |ui| {
                                        for (text, style) in &word {
                                            ui.md_piece(text, style, d);
                                        }
                                    },
                                );
                            }
                        },
                    );
                    ui.pop_id();
                }
            },
        );
    }

    fn md_piece(&mut self, text: &str, s: &Style, d: &mut Draw) {
        let font = if s.code {
            FONT_MONO
        } else if s.bold {
            FONT_MEDIUM
        } else {
            d.font
        };
        let size = if s.code { d.size - 1.0 } else { d.size };
        let color = match (s.code, &s.link) {
            (true, _) if d.colors.code.is_some() => d.colors.code.unwrap_or(d.color),
            (_, Some(_)) if d.colors.link.is_some() => d.colors.link.unwrap_or(d.color),
            _ if s.italic => Color::TEXT_SECONDARY,
            _ => d.color,
        };
        if s.code {
            self.row(
                Boxed {
                    pad_x: 4.0,
                    radius: 4.0,
                    bg: Color::SURFACE_MUTED,
                    ..Default::default()
                },
                |ui| {
                    // wraps inside its chip when it is wider than the line, rather than being cut
                    ui.text_ex(
                        text,
                        &TextOpts {
                            font,
                            size,
                            color,
                            ..Default::default()
                        },
                    );
                },
            );
            return;
        }
        let fg = self.color_of(color);
        let scaled = self.fsz(size);
        let t = self.text_node(text.as_bytes(), font, scaled, fg, false); // the line height of plain text, so lines keep one pitch
        if let Some(url) = &s.link {
            d.links += 1;
            let id = self.make_id(&format!("#link{}", d.links));
            let r = self.interact(id, IF_FOCUSABLE);
            self.node(t).id = id;
            self.mark_interactive(t, IF_FOCUSABLE);
            if r.hovered {
                self.set_cursor(Cursor::Hand);
            }
            if r.clicked {
                d.clicked = Some(url.clone());
            }
        }
        if s.link.is_some() || s.strike {
            let strike = s.strike;
            let n = self.node(t);
            n.flags |= NF_PAINT_AFTER;
            n.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let r = ui.nodes[k].rect;
                let y = if strike {
                    r.y + r.h * 0.52
                } else {
                    r.y + r.h - 2.0
                };
                ui.draw_rect(rect(r.x, y, r.w, 1.0), corners(0.0), fg);
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(text: &str) -> Block {
        Markdown::parse(text).blocks.remove(0)
    }

    #[test]
    fn blocks_are_told_apart() {
        assert!(matches!(one("## Title"), Block::Heading(2, _)));
        assert!(matches!(one("Title\n==="), Block::Heading(1, _)));
        assert!(matches!(one("Title\n---"), Block::Heading(2, _)));
        assert_eq!(one("---"), Block::Rule);
        assert_eq!(
            one("```rust\nlet a;\n```"),
            Block::Code("rust".to_string(), "let a;".to_string())
        );
        assert!(matches!(one("> quoted"), Block::Quote(_)));
        assert!(matches!(one("#nothash"), Block::Para(_)));
    }

    #[test]
    fn a_bulleted_list_after_a_numbered_one_is_its_own() {
        let doc = Markdown::parse("4. `a.tsx` (server):\n- one\n- two\n5. next");
        let kinds: Vec<(Option<u32>, usize)> = doc
            .blocks
            .iter()
            .map(|b| match b {
                Block::List { start, items, .. } => (*start, items.len()),
                _ => panic!("{b:?}"),
            })
            .collect();
        assert_eq!(kinds, vec![(Some(4), 1), (None, 2), (Some(5), 1)]);
    }

    #[test]
    fn lists_nest_and_keep_their_number() {
        let Block::List { start, items, .. } = one("3. a\n4. b\n   - c") else {
            panic!()
        };
        assert_eq!(start, Some(3));
        assert_eq!(items.len(), 2);
        assert!(matches!(items[1][1], Block::List { start: None, .. }));
    }

    fn tasks_in(blocks: &[Block], out: &mut Vec<(usize, bool)>) {
        for b in blocks {
            match b {
                Block::List { items, tasks, .. } => {
                    for (it, t) in items.iter().zip(tasks) {
                        out.extend(t.map(|t| (t.line, t.done)));
                        tasks_in(it, out);
                    }
                }
                Block::Quote(inner) => tasks_in(inner, out),
                _ => {}
            }
        }
    }

    #[test]
    fn tasks_know_their_line_nested_quoted_and_not_in_code() {
        let text = "# é\r\n\r\n- [ ] one\r\n  more\r\n\r\n  - [x] two\r\n```\n- [ ] code\n```\n> 1. [X] three\n\n- [~] no\n- [ ]no\n- plain\n- [ ] four [a](http://b.c)";
        let mut got = Vec::new();
        tasks_in(&Markdown::parse_tasks(text).blocks, &mut got);
        assert_eq!(got, [(2, false), (5, true), (9, true), (14, false)]);
        let mut none = Vec::new();
        tasks_in(&Markdown::parse(text).blocks, &mut none);
        assert!(none.is_empty(), "parse draws them as text, as before");
    }

    #[test]
    fn tables_read_cells() {
        assert_eq!(
            one("| a | b |\n|---|---|\n| 1 | **2** |"),
            Block::Table(
                vec!["a".to_string(), "b".to_string()],
                vec![vec!["1".to_string(), "2".to_string()]]
            )
        );
    }

    #[test]
    fn inline_styles() {
        let i = parse_inline("a **b** *c* `d` [e](http://x.y \"t\") \\*f");
        assert!(i.iter().any(|p| p.text == "b" && p.style.bold));
        assert!(i.iter().any(|p| p.text == "c" && p.style.italic));
        assert!(i.iter().any(|p| p.text == "d" && p.style.code));
        assert!(i
            .iter()
            .any(|p| p.text == "e" && p.style.link.as_deref() == Some("http://x.y")));
        assert!(i.last().unwrap().text.ends_with("*f"));
    }

    #[test]
    fn stray_markers_stay_as_text() {
        assert_eq!(
            plain(&parse_inline("2 * 3 and snake_case_name and **open")),
            "2 * 3 and snake_case_name and **open"
        );
    }

    #[test]
    fn bare_urls_link_without_trailing_punctuation() {
        let i = parse_inline("see https://a.b/c.");
        assert_eq!(i[1].style.link.as_deref(), Some("https://a.b/c"));
        assert_eq!(i[2].text, ".");
    }

    #[test]
    fn a_documents_wrapped_lines_join_but_hard_breaks_stay() {
        let text = "a long\nline, `c`\nend\n\n- item\n  more\n\nhard  \nbreak\\\nhere";
        let paras: Vec<String> = Markdown::parse_tasks(text)
            .blocks
            .iter()
            .flat_map(|b| match b {
                Block::Para(i) => vec![plain(i)],
                Block::List { items, .. } => items
                    .iter()
                    .flatten()
                    .filter_map(|b| {
                        if let Block::Para(i) = b {
                            Some(plain(i))
                        } else {
                            None
                        }
                    })
                    .collect(),
                _ => vec![],
            })
            .collect();
        assert_eq!(
            paras,
            ["a long line, c end", "item more", "hard\nbreak\nhere"]
        );
    }

    #[test]
    fn line_breaks_are_kept() {
        let Block::Para(i) = one("a\nb") else {
            panic!()
        };
        assert_eq!(i.iter().filter(|p| p.text == "\n").count(), 1);
    }
}
