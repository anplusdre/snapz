//! Optional Arabic-script shaping and bidirectional paragraphs for text
//!. Enable with the `text-shaping`
//! cargo feature. Without it, only the `unshaped` flag exists and every hook is a no-op.
#[cfg(feature = "text-shaping")]
use crate::text::Line;
use crate::*;

#[cfg(feature = "text-shaping")]
use crate::{bidi, ctx::utf8_decode, shape};

/// Shaping state of a context.
#[derive(Default)]
pub(crate) struct ShapeState {
    /// Editing keeps logical glyph positions.
    pub unshaped: bool,
    #[cfg(feature = "text-shaping")]
    cache: Vec<Paragraph>,
    /// The text of the node being painted or wrapped: (address, length). Set only while
    /// that text is alive and borrowed by the caller.
    #[cfg(feature = "text-shaping")]
    paragraph: Option<(usize, usize)>,
}

#[cfg(feature = "text-shaping")]
#[derive(Clone, Copy)]
struct ShapedGlyph {
    font: i32,
    id: i32,
    start: i32,
    x: f32,
    y: f32,
}

#[cfg(feature = "text-shaping")]
struct ShapedLine {
    start: i32,
    end: i32,
    font: i32,
    size: f32,
    width: f32,
    tabular: bool,
    glyphs: Vec<ShapedGlyph>,
}

#[cfg(feature = "text-shaping")]
struct Paragraph {
    text: Vec<u8>,
    requested_base: i32,
    base: i32,
    count: usize,
    offsets: Vec<i32>,
    chars: Vec<bidi::BidiChar>,
    /// Newest first, .
    lines: Vec<ShapedLine>,
    wrap_lines: Option<Vec<Line>>,
    wrap_font: i32,
    wrap_size: f32,
    wrap_width: f32,
}

/// Script boundaries needed by the supported Arabic, Hebrew and Latin runs.
/// shortcut: other scripts use latn; extend script data with their shaping support.
#[cfg(feature = "text-shaping")]
fn shape_script(cp: u32) -> u32 {
    if (0x600..=0x8ff).contains(&cp)
        || (0xfb50..=0xfdff).contains(&cp)
        || (0xfe70..=0xfeff).contains(&cp)
    {
        return shape::TAG_ARAB;
    }
    if (0x590..=0x5ff).contains(&cp) || (0xfb1d..=0xfb4f).contains(&cp) {
        return shape::TAG_HEBR;
    }
    if (b'A' as u32..=b'Z' as u32).contains(&cp)
        || (b'a' as u32..=b'z' as u32).contains(&cp)
        || (0xc0..=0x2af).contains(&cp)
    {
        return shape::TAG_LATN;
    }
    0
}

impl Ctx {
    /// Hook for layout's paint_text: the node's text becomes the paragraph context.
    #[allow(unused_variables)]
    pub(crate) fn shape_paragraph_begin(&mut self, text: &[u8]) {
        #[cfg(feature = "text-shaping")]
        {
            self.shape.paragraph = if self.text_needs_shaping(text) {
                Some((text.as_ptr() as usize, text.len()))
            } else {
                None
            };
        }
    }

    pub(crate) fn shape_paragraph_end(&mut self) {
        #[cfg(feature = "text-shaping")]
        {
            self.shape.paragraph = None;
        }
    }

    #[cfg(feature = "text-shaping")]
    pub(crate) fn text_needs_shaping(&self, text: &[u8]) -> bool {
        if self.shape.unshaped {
            return false;
        }
        if self.shape.paragraph.is_some() {
            return true;
        }
        // Every code point below is encoded with a lead byte of at least 0xD6.
        if !text.iter().any(|&b| b >= 0xD6) {
            return false;
        }
        let mut p = 0;
        while p < text.len() {
            let (n, cp) = utf8_decode(&text[p..]);
            p += n;
            if (0x590..=0x8ff).contains(&cp)
                || (0xfb1d..=0xfdff).contains(&cp)
                || (0xfe70..=0xfeff).contains(&cp)
                || (0x200c..=0x200f).contains(&cp)
                || (0x202a..=0x202e).contains(&cp)
                || (0x2066..=0x2069).contains(&cp)
            {
                return true;
            }
        }
        false
    }

    pub(crate) fn shape_cache_clear(&mut self) {
        #[cfg(feature = "text-shaping")]
        self.shape.cache.clear();
    }

    /// Widest line of text laid out with shaping.
    #[cfg(feature = "text-shaping")]
    pub(crate) fn shaped_text_width(
        &mut self,
        font: i32,
        size: f32,
        text: &[u8],
        tabular: bool,
    ) -> f32 {
        let mut maxw = 0.0f32;
        let len = text.len();
        let mut start = 0;
        while start <= len {
            let mut end = start;
            while end < len && text[end] != b'\n' {
                end += 1;
            }
            let w = self.shape_run(
                font,
                size,
                &text[start..end],
                tabular,
                false,
                0.0,
                0.0,
                Color::default(),
                1e30,
            );
            maxw = crate::ctx::fmax(maxw, w);
            start = end + 1;
        }
        maxw
    }

    /// Takes a paragraph out of the cache (most recently used first), creating it if needed.
    /// Put it back with `paragraph_put`.
    #[cfg(feature = "text-shaping")]
    fn paragraph_take(&mut self, text: &[u8], base: i32) -> Paragraph {
        if let Some(i) =
            self.shape.cache.iter().position(|p| {
                p.text.len() == text.len() && p.requested_base == base && p.text == text
            })
        {
            return self.shape.cache.remove(i);
        }
        // Bound retained text; evict the least recently used paragraph.
        if self.shape.cache.len() == 64 {
            self.shape.cache.pop();
        }
        let mut p = Paragraph {
            text: text.to_vec(),
            requested_base: base,
            base: 0,
            count: 0,
            offsets: Vec::with_capacity(text.len() + 1),
            chars: Vec::with_capacity(text.len() + 1),
            lines: Vec::new(),
            wrap_lines: None,
            wrap_font: 0,
            wrap_size: 0.0,
            wrap_width: 0.0,
        };
        let mut at = 0;
        while at < text.len() {
            p.offsets.push(at as i32);
            let (n, cp) = utf8_decode(&text[at..]);
            p.chars.push(bidi::BidiChar {
                cp,
                ..Default::default()
            });
            at += n;
        }
        p.count = p.chars.len();
        p.offsets.push(text.len() as i32);
        p.base = bidi::paragraph(&mut p.chars, base);
        p
    }

    #[cfg(feature = "text-shaping")]
    fn paragraph_put(&mut self, p: Paragraph) {
        self.shape.cache.insert(0, p);
        self.shape.cache.truncate(64);
    }

    /// Paragraph-aware wrapping of text that needs shaping.
    #[cfg(feature = "text-shaping")]
    pub(crate) fn shaped_text_wrap(
        &mut self,
        font: i32,
        size: f32,
        text: &[u8],
        width: f32,
    ) -> Vec<Line> {
        let font = self.resolve_font(font);
        if font < 0 {
            return Vec::new();
        }
        let requested = -1;
        let p = self.paragraph_take(text, requested);
        if let Some(w) = &p.wrap_lines {
            if p.wrap_font == font && p.wrap_size == size && p.wrap_width == width {
                let r = w.clone();
                self.paragraph_put(p);
                return r;
            }
        }
        self.paragraph_put(p);
        let saved = self.shape.paragraph;
        self.shape.paragraph = Some((text.as_ptr() as usize, text.len()));
        let len = text.len();
        let mut lines = Vec::new();
        let mut start = 0usize;
        loop {
            let (mut end, mut best, mut next) = (start, start, start);
            let mut best_width = 0.0f32;
            while end < len && text[end] != b'\n' {
                while end < len && text[end] != b' ' && text[end] != b'\t' && text[end] != b'\n' {
                    end += 1;
                }
                let w = self.shape_run(
                    font,
                    size,
                    &text[start..end],
                    false,
                    false,
                    0.0,
                    0.0,
                    Color::default(),
                    1e30,
                );
                if w > width + 0.01 && best > start {
                    break;
                }
                best = end;
                best_width = w;
                next = end;
                while next < len && (text[next] == b' ' || text[next] == b'\t') {
                    next += 1;
                }
                if next == len || text[next] == b'\n' {
                    break;
                }
                end = next;
            }
            lines.push(Line {
                start: start as i32,
                end: best as i32,
                width: best_width,
            });
            if next == len {
                break;
            }
            start = next;
            if text[start] == b'\n' {
                start += 1;
            }
        }
        self.shape.paragraph = saved;
        // Retain completed breaks, so next frame never remeasures wrap candidates.
        let mut p = self.paragraph_take(text, requested);
        p.wrap_lines = Some(lines.clone());
        p.wrap_font = font;
        p.wrap_size = size;
        p.wrap_width = width;
        self.paragraph_put(p);
        lines
    }

    /// Shapes (and optionally draws) one line of text. Returns its width.
    #[cfg(feature = "text-shaping")]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn shape_run(
        &mut self,
        font: i32,
        size: f32,
        text: &[u8],
        tabular: bool,
        draw: bool,
        x: f32,
        y: f32,
        color: Color,
        max_x: f32,
    ) -> f32 {
        let len = text.len();
        let base_ascent = self.fonts[font as usize].ascent;
        let mut paragraph: &[u8] = text;
        let mut line_start = 0usize;
        if let Some((pp, pl)) = self.shape.paragraph {
            let t = text.as_ptr() as usize;
            if t >= pp && t + len <= pp + pl {
                // SAFETY: `shape.paragraph` is only set while the caller keeps that text
                // borrowed (paint_text / text_wrap), and `text` lies inside it.
                let whole: &[u8] = unsafe { std::slice::from_raw_parts(pp as *const u8, pl) };
                line_start = t - pp;
                let (mut ps, mut pe) = (line_start, line_start + len);
                while ps > 0 && whole[ps - 1] != b'\n' {
                    ps -= 1;
                }
                while pe < pl && whole[pe] != b'\n' {
                    pe += 1;
                }
                paragraph = &whole[ps..pe];
                line_start -= ps;
            }
        }
        let requested = -1;
        let mut p = self.paragraph_take(paragraph, requested);
        let li = p.lines.iter().position(|c| {
            c.start == line_start as i32
                && c.end == (line_start + len) as i32
                && c.font == font
                && c.size == size
                && c.tabular == tabular
        });
        let li = match li {
            Some(i) => i,
            None => {
                if p.lines.len() == 128 {
                    p.lines.clear();
                }
                let line = self.shape_line(&p, font, size, tabular, line_start, len);
                p.lines.insert(0, line);
                0
            }
        };
        let width = p.lines[li].width;
        if draw {
            let scale = self.scale;
            let baseline = ((y + base_ascent * size) * scale).round();
            let inv_w = 1.0 / self.atlas_w as f32;
            let inv_h = 1.0 / self.atlas_h as f32;
            let fx = self.text_fx.clone();
            for j in 0..p.lines[li].glyphs.len() {
                let sg = p.lines[li].glyphs[j];
                let gx = sg.x;
                if sg.id == 0 || x + gx > max_x {
                    continue;
                }
                let px = (x + gx) * scale;
                let fl = px.floor();
                let subpx = ((((px - fl) * 3.0) as i32).min(2)) as i32;
                let mut gy = baseline - sg.y * scale;
                let mut gc = color;
                if let Some(fx) = &fx {
                    let mut dy = 0.0f32;
                    gc = fx(
                        self,
                        self.text_fx_base + sg.start,
                        x + gx,
                        self.text_fx_line_y,
                        &mut dy,
                        color,
                    );
                    gy += (dy * scale).round();
                }
                if let Some(g) = self.glyph_get(sg.font, sg.id, size * scale, subpx) {
                    if g.w != 0 && gc.a != 0 {
                        let qx = fl + g.x0 as f32;
                        let qy = gy + g.y0 as f32;
                        self.draw_glyph_quad(
                            qx,
                            qy,
                            qx + g.w as f32,
                            qy + g.h as f32,
                            g.ax as f32 * inv_w,
                            g.ay as f32 * inv_h,
                            (g.ax + g.w) as f32 * inv_w,
                            (g.ay + g.h) as f32 * inv_h,
                            gc,
                        );
                    }
                }
            }
        }
        self.paragraph_put(p);
        width
    }

    /// Lays out `len` bytes of the paragraph starting at `line_start`: bidi runs, script and
    /// font spans, then OpenType shaping of each.
    #[cfg(feature = "text-shaping")]
    fn shape_line(
        &self,
        p: &Paragraph,
        font: i32,
        size: f32,
        tabular: bool,
        line_start: usize,
        len: usize,
    ) -> ShapedLine {
        let mut cached = ShapedLine {
            start: line_start as i32,
            end: (line_start + len) as i32,
            font,
            size,
            width: 0.0,
            tabular,
            glyphs: Vec::new(),
        };
        let chars = &p.chars;
        let offsets = &p.offsets;
        let text = &p.text[..];
        let mut first_char = 0usize;
        let mut count = 0usize;
        while first_char < p.count && (offsets[first_char] as usize) < line_start {
            first_char += 1;
        }
        while first_char + count < p.count
            && (offsets[first_char + count] as usize) < line_start + len
        {
            count += 1;
        }
        let mut order = vec![0usize; count + 1];
        let mut levels = vec![0u8; count + 1];
        bidi::line(chars, first_char, count, p.base, &mut order, &mut levels);
        #[derive(Clone, Copy)]
        struct Span {
            first: usize,
            count: usize,
            width: f32,
        }
        let mut glyphs: Vec<ShapedGlyph> = Vec::new();
        let mut spans: Vec<Span> = Vec::new();
        let mut pen = 0.0f32;
        let mut b = 0usize;
        while b < count {
            let first = order[b] as i64;
            let mut last = first;
            let rtl = levels[(first as usize) - first_char] & 1 != 0;
            let step: i64 = if rtl { -1 } else { 1 };
            b += 1;
            while b < count
                && levels[order[b] - first_char] == levels[(first as usize) - first_char]
                && order[b] as i64 == last + step
            {
                last = order[b] as i64;
                b += 1;
            }
            let run_first = first.min(last) as usize;
            let run_last = first.max(last) as usize + 1;
            glyphs.clear();
            spans.clear();
            let mut si = run_first;
            while si < run_last {
                let mut tag = 0u32;
                let mut se = si;
                while se < run_last {
                    let next = shape_script(chars[se].cp);
                    if tag != 0 && next != 0 && tag != next {
                        break;
                    }
                    if next != 0 {
                        tag = next;
                    }
                    se += 1;
                }
                if tag == 0 {
                    tag = shape::TAG_LATN;
                }
                let mut start = offsets[si] as usize;
                let end = offsets[se] as usize;
                si = se;
                while start < end {
                    let (_, cp) = utf8_decode(&text[start..end]);
                    let (gf, _) = self.find_glyph(font, cp);
                    let mut input: Vec<shape::ShapeGlyph> = Vec::new();
                    let mut at = start;
                    while at < end {
                        let (bytes, cp) = utf8_decode(&text[at..end]);
                        let (cf, _) = self.find_glyph(font, cp);
                        let control = (0x200b..=0x200f).contains(&cp);
                        if !input.is_empty() && !control && cf != gf {
                            break;
                        }
                        let mirror = bidi::mirror(cp, rtl as i32);
                        input.push(shape::ShapeGlyph {
                            codepoint: if mirror != 0 { mirror } else { cp },
                            cluster: at as i32,
                            ..Default::default()
                        });
                        at += bytes;
                    }
                    let input_count = input.len() as i32;
                    let cap = ((end - start) * 4 + 16).max(input.len());
                    input.resize(cap, shape::ShapeGlyph::default());
                    let fd = &self.fonts[gf as usize];
                    let n = shape::shape(
                        &fd.info.data,
                        &fd.shaped,
                        &mut input,
                        input_count,
                        tag,
                        rtl,
                        tabular,
                    );
                    let mut span = Span {
                        first: glyphs.len(),
                        count: 0,
                        width: 0.0,
                    };
                    let em = size / fd.upem;
                    for g in input.iter().take(n.max(0) as usize) {
                        glyphs.push(ShapedGlyph {
                            font: gf,
                            id: g.id,
                            start: g.cluster,
                            x: span.width + g.x as f32 * em,
                            y: g.y as f32 * em,
                        });
                        span.width += g.advance as f32 * em;
                        span.count += 1;
                    }
                    spans.push(span);
                    start = at;
                }
            }
            // Script/font spans are logical; UBA orders the directional runs.
            for i in 0..spans.len() {
                let span = spans[if rtl { spans.len() - 1 - i } else { i }];
                for j in 0..span.count {
                    let mut g = glyphs[span.first + j];
                    g.x += pen;
                    g.start -= line_start as i32;
                    cached.glyphs.push(g);
                }
                pen += span.width;
            }
        }
        cached.width = pen;
        cached
    }
}
