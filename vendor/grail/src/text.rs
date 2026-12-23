//! Fonts and text: glyph atlas with subpixel positioning, kerning, fallback,
//! measuring and word wrap.
use crate::ctx::{fmax, utf8_decode};
use crate::truetype::FontInfo;
use crate::*;
use std::sync::OnceLock;

pub(crate) struct FontData {
    pub info: FontInfo,
    pub upem: f32,
    pub ascent: f32,
    pub descent: f32,
    pub cap_height: f32,
    pub is_icon: bool,
    pub fallbacks: Vec<i32>,
    pub gi_ascii: [i32; 128],
    pub adv_ascii: [f32; 128],
    pub tab_adv: f32,
    pub kern_ascii: Option<Vec<f32>>,
    #[cfg(feature = "text-shaping")]
    pub shaped: crate::shape::ShapeFont,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Glyph {
    pub key_cp: u32,
    pub font: u16,
    pub size_q: u16,
    pub subpx: u8,
    pub x0: i16,
    pub y0: i16,
    pub w: u16,
    pub h: u16,
    pub ax: u16,
    pub ay: u16,
    pub next: i32,
}

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Line {
    pub start: i32,
    pub end: i32,
    pub width: f32,
}

const ATLAS_MIN: i32 = 1024;
const ATLAS_MAX: i32 = 4096;
const USER_FONT_BASE: i32 = 16;

static INTER_REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
static INTER_MEDIUM: &[u8] = include_bytes!("../assets/fonts/Inter-Medium.ttf");
static GEIST_MEDIUM: &[u8] = include_bytes!("../assets/fonts/Geist-Medium.ttf");
static GEIST_MONO: &[u8] = include_bytes!("../assets/fonts/GeistMono-Regular.ttf");
static LUCIDE: &[u8] = include_bytes!("../assets/fonts/Lucide-icons.ttf");

fn gamma_lut() -> &'static [u8; 256] {
    static LUT: OnceLock<[u8; 256]> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut l = [0u8; 256];
        for i in 0..256 {
            l[i] = ((i as f32 / 255.0).powf(0.82) * 255.0 + 0.5) as u8;
        }
        l
    })
}

fn font_prepare(info: FontInfo) -> FontData {
    let (mut asc, mut desc, _) = info.vmetrics();
    if let Some((a, d, _)) = info.vmetrics_os2() {
        asc = a;
        desc = d;
    }
    let em = 1.0 / info.scale_for_mapping_em_to_pixels(1.0);
    let mut fd = FontData {
        upem: em,
        ascent: asc as f32 / em,
        descent: desc as f32 / em,
        cap_height: 0.0,
        is_icon: false,
        fallbacks: Vec::new(),
        gi_ascii: [0; 128],
        adv_ascii: [0.0; 128],
        tab_adv: 0.0,
        kern_ascii: None,
        #[cfg(feature = "text-shaping")]
        shaped: {
            let off = crate::shape::font_offset(&info.data);
            crate::shape::shape_font_init(&info.data, off).0
        },
        info,
    };
    let gh = fd.info.find_glyph_index('H' as i32);
    fd.cap_height = match if gh != 0 { fd.info.glyph_box(gh) } else { None } {
        Some((_, _, _, y1)) => y1 as f32 / em,
        None => fd.ascent * 0.72,
    };
    for c in 0..128 {
        let gi = fd.info.find_glyph_index(c as i32);
        fd.gi_ascii[c] = gi;
        let (adv, _) = fd.info.hmetrics(gi);
        fd.adv_ascii[c] = if gi != 0 { adv as f32 / em } else { 0.0 };
        if (b'0' as usize..=b'9' as usize).contains(&c) && fd.adv_ascii[c] > fd.tab_adv {
            fd.tab_adv = fd.adv_ascii[c];
        }
    }
    fd
}

/// Iterates glyphs with their pen positions (points).
pub(crate) struct GlyphIter<'a> {
    font: i32,
    size: f32,
    tabular: bool,
    s: &'a [u8],
    pub pos: usize,
    pub x: f32,
    prev_cp: u32,
    pub prev_gi: i32,
    prev_font: i32,
    pub cp: u32,
    pub gi: i32,
    pub gfont: i32,
    pub gx: f32,
    pub gsize: f32,
    pub adv: f32,
    pub center_off: f32,
    pub start: usize,
    pub end: usize,
    track: f32,
}

impl<'a> GlyphIter<'a> {
    pub fn new(font: i32, size: f32, s: &'a [u8], tabular: bool) -> Self {
        GlyphIter {
            font,
            size,
            tabular,
            s,
            pos: 0,
            x: 0.0,
            prev_cp: 0,
            prev_gi: 0,
            prev_font: -1,
            cp: 0,
            gi: 0,
            gfont: 0,
            gx: 0.0,
            gsize: 0.0,
            adv: 0.0,
            center_off: 0.0,
            start: 0,
            end: 0,
            track: size * (-0.0223 + 0.185 * (-0.1745 * size).exp()),
        }
    }

    pub fn next(&mut self, ui: &mut Ctx) -> bool {
        if self.pos >= self.s.len() {
            return false;
        }
        let (n, cp) = utf8_decode(&self.s[self.pos..]);
        self.start = self.pos;
        self.end = self.pos + n;
        self.pos += n;
        let (gf, gi) = ui.find_glyph(self.font, cp);
        if gf < 0 {
            return false;
        }
        let gs = ui.glyph_size(self.font, gf, self.size);
        let isdig = |c: u32| (b'0' as u32..=b'9' as u32).contains(&c);
        let tab_pair = self.tabular && (isdig(cp) || isdig(self.prev_cp));
        if self.prev_font == gf && self.prev_gi != 0 && gi != 0 && !tab_pair {
            self.x += ui.kern_em(gf as usize, self.prev_cp, cp, self.prev_gi, gi) * gs;
        }
        let fd = &ui.fonts[gf as usize];
        let mut adv = advance_em(fd, gi, cp) * gs;
        self.center_off = 0.0;
        if self.tabular && isdig(cp) && fd.tab_adv > 0.0 {
            let ta = fd.tab_adv * gs;
            self.center_off = (ta - adv) * 0.5;
            adv = ta;
        }
        if !fd.is_icon {
            adv += self.track;
            self.center_off += self.track * 0.5;
        }
        self.cp = cp;
        self.gi = gi;
        self.gfont = gf;
        self.gsize = gs;
        self.gx = self.x;
        self.adv = adv;
        self.x += adv;
        self.prev_cp = cp;
        self.prev_gi = gi;
        self.prev_font = gf;
        true
    }
}

fn advance_em(fd: &FontData, gi: i32, cp: u32) -> f32 {
    if cp < 128 && fd.gi_ascii[cp as usize] == gi {
        return fd.adv_ascii[cp as usize];
    }
    let (adv, _) = fd.info.hmetrics(gi);
    adv as f32 / fd.upem
}

fn is_space(c: u32) -> bool {
    c == b' ' as u32 || c == b'\t' as u32
}

impl Ctx {
    fn fd(&self, f: i32) -> Option<&FontData> {
        if f < 0 || f as usize >= self.fonts.len() {
            None
        } else {
            Some(&self.fonts[f as usize])
        }
    }

    /// Public font ids: 0..4 are the roles, loaded fonts are 16 + index.
    pub(crate) fn resolve_font(&self, f: i32) -> i32 {
        let mut f = if (0..5).contains(&f) {
            self.roles[f as usize]
        } else if f >= USER_FONT_BASE {
            f - USER_FONT_BASE
        } else {
            -1
        };
        if f < 0 || f as usize >= self.fonts.len() {
            f = if !self.fonts.is_empty() { 0 } else { -1 };
        }
        f
    }

    /// Loads a TrueType/OpenType font. Returns a font id, or -1 on failure.
    pub fn font_load_memory(&mut self, data: Vec<u8>) -> Font {
        if data.len() < 12 {
            return -1;
        }
        match FontInfo::new(data) {
            None => -1,
            Some(info) => {
                self.shape_cache_clear();
                self.fonts.push(font_prepare(info));
                USER_FONT_BASE + self.fonts.len() as i32 - 1
            }
        }
    }

    pub fn font_load_file(&mut self, path: &str) -> Font {
        match std::fs::read(path) {
            Ok(d) if !d.is_empty() => self.font_load_memory(d),
            _ => -1,
        }
    }

    /// Replace one of the built-in roles (e.g. your brand font as FONT_BODY).
    pub fn font_set_role(&mut self, role: Font, font: Font) {
        if !(0..5).contains(&role) {
            return;
        }
        let real = self.resolve_font(font);
        if real < 0 {
            return;
        }
        if self.roles[role as usize] != real {
            self.shape_cache_clear();
        }
        self.roles[role as usize] = real;
        self.fonts[real as usize].is_icon = role == FONT_ICONS;
    }

    /// Glyphs missing from `font` are looked up in `fallback`.
    pub fn font_add_fallback(&mut self, font: Font, fallback: Font) {
        let f = self.resolve_font(font);
        let fb = self.resolve_font(fallback);
        if f < 0 || fb < 0 || self.fonts[f as usize].fallbacks.len() >= 4 {
            return;
        }
        self.shape_cache_clear();
        self.fonts[f as usize].fallbacks.push(fb);
    }

    pub(crate) fn fonts_init(&mut self, defaults: bool) {
        self.glyph_buckets.iter_mut().for_each(|b| *b = -1);
        self.atlas_w = ATLAS_MIN;
        self.atlas_h = ATLAS_MIN;
        self.atlas = vec![0u8; (self.atlas_w * self.atlas_h) as usize];
        self.pack_x = 1;
        self.pack_y = 1;
        self.pack_row_h = 0;
        self.roles = [-1; 5];
        if defaults {
            let data: [&[u8]; 5] = [
                INTER_REGULAR,
                INTER_MEDIUM,
                GEIST_MEDIUM,
                GEIST_MONO,
                LUCIDE,
            ];
            for i in 0..5 {
                let f = self.font_load_memory(data[i].to_vec());
                self.roles[i] = if f >= 0 { f - USER_FONT_BASE } else { -1 };
            }
            if self.roles[4] >= 0 {
                let r = self.roles[4] as usize;
                self.fonts[r].is_icon = true;
            }
            self.font_add_fallback(FONT_DISPLAY, FONT_MEDIUM);
            self.font_add_fallback(FONT_MONO, FONT_BODY);
        }
    }

    fn glyph_index(&self, f: usize, cp: u32) -> i32 {
        let fd = &self.fonts[f];
        if cp < 128 {
            return fd.gi_ascii[cp as usize];
        }
        fd.info.find_glyph_index(cp as i32)
    }

    pub(crate) fn find_glyph(&self, font: i32, cp: u32) -> (i32, i32) {
        if self.fd(font).is_none() {
            return (-1, 0);
        }
        let gi = self.glyph_index(font as usize, cp);
        if gi != 0 || cp == b' ' as u32 {
            return (font, gi);
        }
        for &fb in &self.fonts[font as usize].fallbacks {
            let g2 = if self.fd(fb).is_some() {
                self.glyph_index(fb as usize, cp)
            } else {
                0
            };
            if g2 != 0 {
                return (fb, g2);
            }
        }
        let icons = self.roles[FONT_ICONS as usize];
        if icons >= 0 && icons != font && (0xE000..=0xF8FF).contains(&cp) {
            let g2 = self.glyph_index(icons as usize, cp);
            if g2 != 0 {
                return (icons, g2);
            }
        }
        for i in 0..self.fonts.len() {
            if i as i32 == font || self.fonts[i].is_icon {
                continue;
            }
            let g2 = self.glyph_index(i, cp);
            if g2 != 0 {
                return (i as i32, g2);
            }
        }
        (font, 0)
    }

    pub(crate) fn glyph_size(&self, f: i32, gf: i32, size: f32) -> f32 {
        if gf != f && self.fonts[gf as usize].is_icon {
            return size * 1.15;
        }
        size
    }

    fn kern_em(&mut self, f: usize, a: u32, b: u32, ga: i32, gb: i32) -> f32 {
        let fd = &mut self.fonts[f];
        if fd.is_icon {
            return 0.0;
        }
        if (32..127).contains(&a) && (32..127).contains(&b) {
            if fd.kern_ascii.is_none() {
                let mut k = vec![0.0f32; 95 * 95];
                for i in 0..95 {
                    for j in 0..95 {
                        let g1 = fd.gi_ascii[i + 32];
                        let g2 = fd.gi_ascii[j + 32];
                        k[i * 95 + j] = if g1 != 0 && g2 != 0 {
                            fd.info.kern_advance(g1, g2) as f32 / fd.upem
                        } else {
                            0.0
                        };
                    }
                }
                fd.kern_ascii = Some(k);
            }
            return fd.kern_ascii.as_ref().unwrap()[(a - 32) as usize * 95 + (b - 32) as usize];
        }
        fd.info.kern_advance(ga, gb) as f32 / fd.upem
    }

    pub(crate) fn text_width_raw(
        &mut self,
        font: i32,
        size: f32,
        text: &[u8],
        tabular: bool,
    ) -> f32 {
        if font < 0 {
            return 0.0;
        }
        #[cfg(feature = "text-shaping")]
        if self.text_needs_shaping(text) {
            return self.shaped_text_width(font, size, text, tabular);
        }
        let mut it = GlyphIter::new(font, size, text, tabular);
        let mut maxw = 0.0f32;
        while it.next(self) {
            if it.cp == b'\n' as u32 {
                maxw = fmax(maxw, it.gx);
                it.x = 0.0;
                it.prev_gi = 0;
            }
        }
        fmax(maxw, it.x)
    }

    pub(crate) fn text_width(&mut self, font: i32, size: f32, text: &[u8], tabular: bool) -> f32 {
        let f = self.resolve_font(font);
        self.text_width_raw(f, size, text, tabular)
    }

    pub(crate) fn font_line_height(&self, font: i32, size: f32) -> f32 {
        let f = self.resolve_font(font);
        match self.fd(f) {
            None => size,
            Some(fd) if fd.is_icon => size,
            Some(fd) => (fd.ascent - fd.descent) * size,
        }
    }

    pub(crate) fn font_ascent(&self, font: i32, size: f32) -> f32 {
        let f = self.resolve_font(font);
        self.fd(f).map(|fd| fd.ascent * size).unwrap_or(size)
    }

    pub fn measure_text(&mut self, font: Font, size: f32, text: &str) -> TextMetrics {
        let f = self.resolve_font(font);
        let width = self.text_width_raw(f, size, text.as_bytes(), false);
        let (ascent, descent) = match self.fd(f) {
            Some(fd) => (fd.ascent * size, fd.descent * size),
            None => (size, 0.0),
        };
        let line_height = size * 1.45;
        let lines = 1 + text.bytes().filter(|&c| c == b'\n').count();
        TextMetrics {
            width,
            height: line_height * lines as f32,
            ascent,
            descent,
            line_height,
        }
    }

    /// Index of the byte boundary closest to x within a single line.
    pub(crate) fn text_hit(&mut self, font: i32, size: f32, text: &[u8], x: f32) -> usize {
        let f = self.resolve_font(font);
        if f < 0 || x <= 0.0 {
            return 0;
        }
        let mut it = GlyphIter::new(f, size, text, false);
        while it.next(self) {
            if x < it.gx + it.adv * 0.5 {
                return it.start;
            }
        }
        text.len()
    }

    fn text_wrap_greedy(
        &mut self,
        font: i32,
        size: f32,
        text: &[u8],
        width: f32,
        lines: &mut Vec<Line>,
    ) -> i32 {
        let font = self.resolve_font(font);
        if font < 0 {
            return 0;
        }
        let len = text.len();
        let first = lines.len();
        let mut line_start = 0usize;
        let mut last_break: i64 = -1;
        let mut width_at_break = 0.0f32;
        let mut it = GlyphIter::new(font, size, text, false);
        let mut base_x = 0.0f32;
        let emit = |lines: &mut Vec<Line>, s: usize, e: usize, w: f32| {
            lines.push(Line {
                start: s as i32,
                end: e as i32,
                width: w,
            });
        };
        while it.next(self) {
            if it.cp == b'\n' as u32 {
                emit(lines, line_start, it.start, it.gx - base_x);
                line_start = it.end;
                base_x = it.x;
                last_break = -1;
                it.prev_gi = 0;
                continue;
            }
            let right = it.gx + it.adv - base_x;
            if is_space(it.cp) {
                last_break = it.start as i64;
                width_at_break = it.gx - base_x;
                continue;
            }
            if right > width + 0.01 && it.start > line_start {
                if last_break > line_start as i64 {
                    emit(lines, line_start, last_break as usize, width_at_break);
                    let mut p = last_break as usize;
                    while p < len && (text[p] == b' ' || text[p] == b'\t') {
                        p += 1;
                    }
                    line_start = p;
                    let gx = it.gx;
                    let st = it.start;
                    base_x = gx - self.text_width_raw(font, size, &text[line_start..st], false);
                } else {
                    emit(lines, line_start, it.start, it.gx - base_x);
                    line_start = it.start;
                    base_x = it.gx;
                }
                last_break = -1;
            }
        }
        let mut e = len;
        while e > line_start && (text[e - 1] == b' ' || text[e - 1] == b'\t') {
            e -= 1;
        }
        let w = self.text_width_raw(font, size, &text[line_start..e], false);
        emit(lines, line_start, e, w);
        (lines.len() - first) as i32
    }

    /// Greedy wrap, then balance headings and avoid single word last lines
    /// (the line count never changes).
    pub(crate) fn text_wrap(&mut self, font: i32, size: f32, text: &[u8], width: f32) -> Vec<Line> {
        #[cfg(feature = "text-shaping")]
        if self.text_needs_shaping(text) {
            return self.shaped_text_wrap(font, size, text, width);
        }
        let mut tmp = Vec::new();
        let n = self.text_wrap_greedy(font, size, text, width, &mut tmp) as usize;
        let span_has_space = |s: i32, e: i32| {
            text[s as usize..e as usize]
                .iter()
                .any(|&c| c == b' ' || c == b'\t')
        };
        let span_spaces = |s: i32, e: i32| {
            text[s as usize..e as usize]
                .iter()
                .filter(|&&c| c == b' ')
                .count()
        };
        let mut orphan = false;
        if n >= 2 && n <= 96 {
            let a = tmp[n - 2];
            let b = tmp[n - 1];
            let same_paragraph =
                !text[a.end as usize..b.start.max(a.end) as usize].contains(&b'\n');
            orphan = same_paragraph
                && b.end > b.start
                && !span_has_space(b.start, b.end)
                && span_spaces(a.start, a.end) >= 2;
        }
        if size >= 20.0 && (2..=4).contains(&n) && !text.contains(&b'\n') {
            let mut alt = Vec::new();
            let (mut lo, mut hi, mut best) = (width * 0.5, width, width);
            for _ in 0..9 {
                let mid = (lo + hi) * 0.5;
                alt.clear();
                if self.text_wrap_greedy(font, size, text, mid, &mut alt) as usize == n {
                    best = mid;
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            if best < width {
                alt.clear();
                let m = self.text_wrap_greedy(font, size, text, best + 0.5, &mut alt) as usize;
                if m == n {
                    return alt;
                }
            }
        }
        if orphan {
            let mut alt = Vec::new();
            for k in 1..=10 {
                let w = width * (1.0 - 0.03 * k as f32);
                alt.clear();
                let m = self.text_wrap_greedy(font, size, text, w, &mut alt) as usize;
                if m != n {
                    break;
                }
                if span_has_space(alt[m - 1].start, alt[m - 1].end) {
                    return alt;
                }
            }
        }
        tmp
    }

    /// Widest word.
    pub(crate) fn text_min_width(&mut self, font: i32, size: f32, text: &[u8]) -> f32 {
        let font = self.resolve_font(font);
        let mut best = 0.0f32;
        let mut ws = 0usize;
        let len = text.len();
        for i in 0..=len {
            if i == len || text[i] == b' ' || text[i] == b'\n' || text[i] == b'\t' {
                if i > ws {
                    let w = self.text_width_raw(font, size, &text[ws..i], false);
                    if w > best {
                        best = w;
                    }
                }
                ws = i + 1;
            }
        }
        best
    }

    // ---- atlas ----

    fn atlas_grow(&mut self) {
        let nw = self.atlas_w * 2;
        let nh = self.atlas_h * 2;
        let mut na = vec![0u8; (nw * nh) as usize];
        for y in 0..self.atlas_h as usize {
            let w = self.atlas_w as usize;
            na[y * nw as usize..y * nw as usize + w].copy_from_slice(&self.atlas[y * w..y * w + w]);
        }
        self.atlas = na;
        self.atlas_w = nw;
        self.atlas_h = nh;
        self.atlas_dirty = true;
        self.dirty_x0 = 0;
        self.dirty_y0 = 0;
        self.dirty_x1 = nw;
        self.dirty_y1 = nh;
    }

    fn atlas_pack(&mut self, w: i32, h: i32) -> Option<(i32, i32)> {
        loop {
            if self.pack_x + w + 1 > self.atlas_w {
                self.pack_x = 1;
                self.pack_y += self.pack_row_h + 1;
                self.pack_row_h = 0;
            }
            if self.pack_y + h + 1 <= self.atlas_h {
                break;
            }
            if self.atlas_w >= ATLAS_MAX {
                return None;
            }
            self.atlas_grow();
        }
        let r = (self.pack_x, self.pack_y);
        self.pack_x += w + 1;
        if h > self.pack_row_h {
            self.pack_row_h = h;
        }
        Some(r)
    }

    pub(crate) fn glyph_get(
        &mut self,
        font: i32,
        gi: i32,
        px_size: f32,
        subpx: i32,
    ) -> Option<Glyph> {
        let sq = fmin_f(65535.0, px_size * 4.0 + 0.5) as u16;
        let key = [gi as u32, font as u32 | (sq as u32) << 16, subpx as u32];
        let h = (crate::ctx::hash_u32s(&key, 77) & 4095) as usize;
        let mut i = self.glyph_buckets[h];
        while i >= 0 {
            let g = &self.glyphs[i as usize];
            if g.key_cp == gi as u32
                && g.font as i32 == font
                && g.size_q == sq
                && g.subpx as i32 == subpx
            {
                return Some(*g);
            }
            i = g.next;
        }
        let lut = gamma_lut();
        let fdi = font as usize;
        let scale = self.fonts[fdi]
            .info
            .scale_for_mapping_em_to_pixels(sq as f32 / 4.0);
        let shift = subpx as f32 / 3.0;
        let (x0, y0, x1, y1) = self.fonts[fdi]
            .info
            .glyph_bitmap_box_subpixel(gi, scale, scale, shift, 0.0);
        let w = x1 - x0;
        let hgt = y1 - y0;
        let (mut ax, mut ay) = (0, 0);
        if w > 0 && hgt > 0 {
            match self.atlas_pack(w, hgt) {
                None => {
                    self.atlas_reset_pending = true;
                    return None;
                }
                Some((x, y)) => {
                    ax = x;
                    ay = y;
                }
            }
            let aw = self.atlas_w;
            let base = (ay * aw + ax) as usize;
            let fd = &self.fonts[fdi];
            fd.info.make_glyph_bitmap_subpixel(
                &mut self.atlas,
                base,
                w,
                hgt,
                aw,
                scale,
                scale,
                shift,
                0.0,
                gi,
            );
            if !fd.is_icon {
                for y in 0..hgt as usize {
                    let row = base + y * aw as usize;
                    for p in &mut self.atlas[row..row + w as usize] {
                        *p = lut[*p as usize];
                    }
                }
            }
            if !self.atlas_dirty {
                self.dirty_x0 = ax;
                self.dirty_y0 = ay;
                self.dirty_x1 = ax + w;
                self.dirty_y1 = ay + hgt;
            } else {
                self.dirty_x0 = self.dirty_x0.min(ax);
                self.dirty_y0 = self.dirty_y0.min(ay);
                self.dirty_x1 = self.dirty_x1.max(ax + w);
                self.dirty_y1 = self.dirty_y1.max(ay + hgt);
            }
            self.atlas_dirty = true;
        }
        let g = Glyph {
            key_cp: gi as u32,
            font: font as u16,
            size_q: sq,
            subpx: subpx as u8,
            x0: x0 as i16,
            y0: y0 as i16,
            w: w.max(0) as u16,
            h: hgt.max(0) as u16,
            ax: ax as u16,
            ay: ay as u16,
            next: self.glyph_buckets[h],
        };
        self.glyph_buckets[h] = self.glyphs.len() as i32;
        self.glyphs.push(g);
        Some(g)
    }

    pub(crate) fn fonts_begin_frame(&mut self) {
        if !self.atlas_reset_pending {
            return;
        }
        self.atlas_reset_pending = false;
        self.glyphs.clear();
        self.glyph_buckets.iter_mut().for_each(|b| *b = -1);
        self.atlas.iter_mut().for_each(|p| *p = 0);
        self.pack_x = 1;
        self.pack_y = 1;
        self.pack_row_h = 0;
        self.atlas_dirty = true;
        self.dirty_x0 = 0;
        self.dirty_y0 = 0;
        self.dirty_x1 = self.atlas_w;
        self.dirty_y1 = self.atlas_h;
        self.settle_frames = self.settle_frames.max(1);
    }

    pub(crate) fn fonts_upload(&mut self) {
        let Some(r) = self.renderer.as_mut() else {
            return;
        };
        if self.atlas_tex != 0
            && (self.atlas_tex_w != self.atlas_w || self.atlas_tex_h != self.atlas_h)
        {
            r.texture_destroy(self.atlas_tex);
            self.atlas_tex = 0;
        }
        if self.atlas_tex == 0 {
            self.atlas_tex = r.texture_create(
                self.atlas_w,
                self.atlas_h,
                TextureFormat::R8,
                Some(&self.atlas),
            );
            self.atlas_tex_w = self.atlas_w;
            self.atlas_tex_h = self.atlas_h;
            self.atlas_dirty = false;
            return;
        }
        if self.atlas_dirty {
            let (x0, y0) = (self.dirty_x0, self.dirty_y0);
            let w = self.dirty_x1 - x0;
            let h = self.dirty_y1 - y0;
            if w > 0 && h > 0 {
                let off = (y0 * self.atlas_w + x0) as usize;
                r.texture_update(
                    self.atlas_tex,
                    x0,
                    y0,
                    w,
                    h,
                    &self.atlas[off..],
                    self.atlas_w,
                );
            }
        }
        self.atlas_dirty = false;
    }

    // ---- drawing ----

    fn draw_run(
        &mut self,
        font: i32,
        size: f32,
        x: f32,
        y: f32,
        color: Color,
        text: &[u8],
        tabular: bool,
        max_x: f32,
    ) {
        let font = self.resolve_font(font);
        if font < 0 || text.is_empty() {
            return;
        }
        let color = self.color_of(color);
        if color.a == 0 {
            return;
        }
        #[cfg(feature = "text-shaping")]
        if self.text_needs_shaping(text) {
            self.shape_run(font, size, text, tabular, true, x, y, color, max_x);
            return;
        }
        let s = self.scale;
        let (base_ascent, base_icon, base_cap) = {
            let b = &self.fonts[font as usize];
            (b.ascent, b.is_icon, b.cap_height)
        };
        let mut baseline = y + base_ascent * size;
        if base_icon {
            baseline = y + size;
        }
        let by_px = (baseline * s).round();
        let inv_w = 1.0 / self.atlas_w as f32;
        let inv_h = 1.0 / self.atlas_h as f32;
        let mut it = GlyphIter::new(font, size, text, tabular);
        while it.next(self) {
            if it.gx + x > max_x {
                break;
            }
            if it.cp == b' ' as u32 || it.cp == b'\n' as u32 || it.cp == b'\t' as u32 || it.gi == 0
            {
                continue;
            }
            let gs_px = it.gsize * s;
            let pen = (x + it.gx + it.center_off) * s;
            let fl = pen.floor();
            let mut subpx = ((pen - fl) * 3.0) as i32;
            if subpx > 2 {
                subpx = 2;
            }
            let mut gy = by_px;
            let gicon = self.fonts[it.gfont as usize].is_icon;
            if gicon && it.gfont != font {
                let center = baseline - base_cap * size * 0.5;
                gy = ((center + it.gsize * 0.5) * s).round();
            } else if gicon {
                gy = ((y + size) * s).round();
            }
            if gs_px < 1.0 {
                continue;
            }
            let mut gc = color;
            if let Some(fx) = self.text_fx.clone() {
                let mut dy = 0.0f32;
                gc = fx(
                    self,
                    self.text_fx_base + it.start as i32,
                    x + it.gx,
                    self.text_fx_line_y,
                    &mut dy,
                    color,
                );
                if gc.a == 0 {
                    continue;
                }
                gy += (dy * s).round();
            }
            let Some(g) = self.glyph_get(it.gfont, it.gi, gs_px, subpx) else {
                continue;
            };
            if g.w == 0 {
                continue;
            }
            let qx0 = fl + g.x0 as f32;
            let qy0 = gy + g.y0 as f32;
            self.draw_glyph_quad(
                qx0,
                qy0,
                qx0 + g.w as f32,
                qy0 + g.h as f32,
                g.ax as f32 * inv_w,
                g.ay as f32 * inv_h,
                (g.ax + g.w) as f32 * inv_w,
                (g.ay + g.h) as f32 * inv_h,
                gc,
            );
        }
    }

    pub(crate) fn draw_text_line(
        &mut self,
        font: i32,
        size: f32,
        x: f32,
        y: f32,
        color: Color,
        text: &[u8],
        tabular: bool,
    ) {
        self.draw_run(font, size, x, y, color, text, tabular, 1e30);
    }

    pub(crate) fn draw_text_ellipsis(
        &mut self,
        font: i32,
        size: f32,
        x: f32,
        y: f32,
        max_w: f32,
        color: Color,
        text: &[u8],
        tabular: bool,
    ) {
        let w = self.text_width(font, size, text, tabular);
        if w <= max_w + 0.5 {
            self.draw_run(font, size, x, y, color, text, tabular, 1e30);
            return;
        }
        let ell = "\u{2026}".as_bytes();
        let ew = self.text_width(font, size, ell, false);
        let avail = max_w - ew;
        if avail <= 0.0 {
            return;
        }
        let rf = self.resolve_font(font);
        let mut it = GlyphIter::new(rf, size, text, tabular);
        let mut cut = 0usize;
        let mut cut_w = 0.0f32;
        while it.next(self) {
            if it.x > avail {
                break;
            }
            cut = it.end;
            cut_w = it.x;
        }
        while cut > 0 && text[cut - 1] == b' ' {
            cut -= 1;
            cut_w = self.text_width(font, size, &text[..cut], tabular);
        }
        self.draw_run(font, size, x, y, color, &text[..cut], tabular, 1e30);
        let fx = self.text_fx.take();
        self.draw_run(font, size, x + cut_w, y, color, ell, false, 1e30);
        self.text_fx = fx;
    }

    pub fn draw_text(&mut self, font: Font, size: f32, pos: Vec2, color: Color, text: &str) {
        self.draw_text_line(font, size, pos.x, pos.y, color, text.as_bytes(), false);
    }

    pub fn draw_icon(&mut self, icon: &str, r: Rect, size: f32, color: Color) {
        let x = r.x + (r.w - size) * 0.5;
        let y = r.y + (r.h - size) * 0.5;
        self.draw_text_line(FONT_ICONS, size, x, y, color, icon.as_bytes(), false);
    }
}

#[inline]
fn fmin_f(a: f32, b: f32) -> f32 {
    if a < b {
        a
    } else {
        b
    }
}

#[cfg(test)]
mod tests {
    use crate::*;

    /// tests/test_main.c build_fixed_wrap: a fixed 100 px wide, 20 pt text wraps to 5 lines of 29.
    #[test]
    fn fixed_width_text_wraps() {
        let mut ui = Ctx::new(&CtxDesc::default());
        ui.set_viewport(800.0, 600.0, 1.0);
        for _ in 0..2 {
            ui.begin_frame(1.0 / 60.0);
            ui.column(
                Boxed {
                    id: Some("fixed_wrap"),
                    width: px(600.0),
                    ..Default::default()
                },
                |ui| {
                    ui.text_ex(
                        "The quick brown fox jumps over the lazy dog.",
                        &TextOpts {
                            width: px(100.0),
                            size: 20.0,
                            ..Default::default()
                        },
                    );
                },
            );
            ui.end_frame();
        }
        let col = ui.nodes.iter().find(|n| n.rect.w == 600.0).expect("column");
        assert!((col.rect.h - 5.0 * 29.0).abs() < 0.01, "h = {}", col.rect.h);
    }
}
