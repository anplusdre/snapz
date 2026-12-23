//! Port of the parts of stb_truetype 1.26 that grail uses (TrueType glyf and
//! CFF outlines, cmap, hmtx, kern/GPOS pair kerning, rasterizer version 2).
//! Arithmetic follows each operation by operation (including the places
//! where C promotes to double), so glyph bitmaps come out bit identical.

#[derive(Clone, Copy, Default)]
struct Buf {
    off: usize,
    size: i32,
    cursor: i32,
}

#[inline]
fn rd8(d: &[u8], i: usize) -> u8 {
    *d.get(i).unwrap_or(&0)
}
#[inline]
fn us(d: &[u8], i: usize) -> u16 {
    (rd8(d, i) as u16) << 8 | rd8(d, i + 1) as u16
}
#[inline]
fn ss(d: &[u8], i: usize) -> i16 {
    us(d, i) as i16
}
#[inline]
fn ul(d: &[u8], i: usize) -> u32 {
    (rd8(d, i) as u32) << 24
        | (rd8(d, i + 1) as u32) << 16
        | (rd8(d, i + 2) as u32) << 8
        | rd8(d, i + 3) as u32
}

impl Buf {
    fn new(off: usize, size: usize) -> Buf {
        Buf {
            off,
            size: size as i32,
            cursor: 0,
        }
    }
    fn get8(&mut self, d: &[u8]) -> u8 {
        if self.cursor >= self.size {
            return 0;
        }
        let v = rd8(d, self.off + self.cursor as usize);
        self.cursor += 1;
        v
    }
    fn peek8(&self, d: &[u8]) -> u8 {
        if self.cursor >= self.size {
            return 0;
        }
        rd8(d, self.off + self.cursor as usize)
    }
    fn seek(&mut self, o: i32) {
        self.cursor = if o > self.size || o < 0 { self.size } else { o };
    }
    fn skip(&mut self, o: i32) {
        self.seek(self.cursor + o);
    }
    fn get(&mut self, d: &[u8], n: i32) -> u32 {
        let mut v = 0u32;
        for _ in 0..n {
            v = (v << 8) | self.get8(d) as u32;
        }
        v
    }
    fn get16(&mut self, d: &[u8]) -> u32 {
        self.get(d, 2)
    }
    fn get32(&mut self, d: &[u8]) -> u32 {
        self.get(d, 4)
    }
    fn range(&self, o: i32, s: i32) -> Buf {
        if o < 0 || s < 0 || o > self.size || s > self.size - o {
            return Buf::default();
        }
        Buf {
            off: self.off + o as usize,
            size: s,
            cursor: 0,
        }
    }
}

fn cff_get_index(b: &mut Buf, d: &[u8]) -> Buf {
    let start = b.cursor;
    let count = b.get16(d) as i32;
    if count != 0 {
        let offsize = b.get8(d) as i32;
        b.skip(offsize * count);
        let v = b.get(d, offsize) as i32;
        b.skip(v - 1);
    }
    b.range(start, b.cursor - start)
}

fn cff_int(b: &mut Buf, d: &[u8]) -> u32 {
    let b0 = b.get8(d) as i32;
    if (32..=246).contains(&b0) {
        (b0 - 139) as u32
    } else if (247..=250).contains(&b0) {
        ((b0 - 247) * 256 + b.get8(d) as i32 + 108) as u32
    } else if (251..=254).contains(&b0) {
        (-(b0 - 251) * 256 - b.get8(d) as i32 - 108) as u32
    } else if b0 == 28 {
        b.get16(d)
    } else if b0 == 29 {
        b.get32(d)
    } else {
        0
    }
}

fn cff_skip_operand(b: &mut Buf, d: &[u8]) {
    let b0 = b.peek8(d);
    if b0 == 30 {
        b.skip(1);
        while b.cursor < b.size {
            let v = b.get8(d);
            if (v & 0xF) == 0xF || (v >> 4) == 0xF {
                break;
            }
        }
    } else {
        cff_int(b, d);
    }
}

fn dict_get(b: &mut Buf, d: &[u8], key: i32) -> Buf {
    b.seek(0);
    while b.cursor < b.size {
        let start = b.cursor;
        while b.peek8(d) >= 28 {
            cff_skip_operand(b, d);
        }
        let end = b.cursor;
        let mut op = b.get8(d) as i32;
        if op == 12 {
            op = b.get8(d) as i32 | 0x100;
        }
        if op == key {
            return b.range(start, end - start);
        }
    }
    b.range(0, 0)
}

fn dict_get_ints(b: &mut Buf, d: &[u8], key: i32, out: &mut [u32]) {
    let mut operands = dict_get(b, d, key);
    let mut i = 0;
    while i < out.len() && operands.cursor < operands.size {
        out[i] = cff_int(&mut operands, d);
        i += 1;
    }
}

fn cff_index_count(b: &mut Buf, d: &[u8]) -> i32 {
    b.seek(0);
    b.get16(d) as i32
}

fn cff_index_get(mut b: Buf, d: &[u8], i: i32) -> Buf {
    b.seek(0);
    let count = b.get16(d) as i32;
    let offsize = b.get8(d) as i32;
    b.skip(i * offsize);
    let start = b.get(d, offsize) as i32;
    let end = b.get(d, offsize) as i32;
    b.range(2 + (count + 1) * offsize + start, end - start)
}

fn find_table(d: &[u8], fontstart: usize, tag: &[u8; 4]) -> u32 {
    let num_tables = us(d, fontstart + 4) as usize;
    let tabledir = fontstart + 12;
    for i in 0..num_tables {
        let loc = tabledir + 16 * i;
        if d.get(loc..loc + 4) == Some(&tag[..]) {
            return ul(d, loc + 8);
        }
    }
    0
}

fn get_subrs(d: &[u8], mut cff: Buf, mut fontdict: Buf) -> Buf {
    let mut private_loc = [0u32; 2];
    dict_get_ints(&mut fontdict, d, 18, &mut private_loc);
    if private_loc[1] == 0 || private_loc[0] == 0 {
        return Buf::default();
    }
    let mut pdict = cff.range(private_loc[1] as i32, private_loc[0] as i32);
    let mut subrsoff = [0u32; 1];
    dict_get_ints(&mut pdict, d, 19, &mut subrsoff);
    if subrsoff[0] == 0 {
        return Buf::default();
    }
    cff.seek((private_loc[1] + subrsoff[0]) as i32);
    cff_get_index(&mut cff, d)
}

pub const V_MOVE: u8 = 1;
pub const V_LINE: u8 = 2;
pub const V_CURVE: u8 = 3;
pub const V_CUBIC: u8 = 4;

#[derive(Clone, Copy, Default)]
pub struct Vertex {
    pub x: i16,
    pub y: i16,
    pub cx: i16,
    pub cy: i16,
    pub cx1: i16,
    pub cy1: i16,
    pub kind: u8,
}

fn setvertex(v: &mut Vertex, kind: u8, x: i32, y: i32, cx: i32, cy: i32) {
    v.kind = kind;
    v.x = x as i16;
    v.y = y as i16;
    v.cx = cx as i16;
    v.cy = cy as i16;
}

pub struct FontInfo {
    pub data: Vec<u8>,
    fontstart: usize,
    num_glyphs: i32,
    loca: usize,
    head: usize,
    glyf: usize,
    hhea: usize,
    hmtx: usize,
    kern: usize,
    gpos: usize,
    index_map: usize,
    index_to_loc_format: i32,
    cff: Buf,
    charstrings: Buf,
    gsubrs: Buf,
    subrs: Buf,
    fontdicts: Buf,
    fdselect: Buf,
}

impl FontInfo {
    pub fn new(data: Vec<u8>) -> Option<FontInfo> {
        let d = &data[..];
        if d.len() < 12 {
            return None;
        }
        let t4 = |c: [u8; 4]| d[0..4] == c;
        let isfont =
            t4([b'1', 0, 0, 0]) || t4(*b"typ1") || t4(*b"OTTO") || t4([0, 1, 0, 0]) || t4(*b"true");
        if !isfont {
            return None;
        }
        let fontstart = 0usize;
        let cmap = find_table(d, fontstart, b"cmap") as usize;
        let mut info = FontInfo {
            fontstart,
            num_glyphs: 0,
            loca: find_table(d, fontstart, b"loca") as usize,
            head: find_table(d, fontstart, b"head") as usize,
            glyf: find_table(d, fontstart, b"glyf") as usize,
            hhea: find_table(d, fontstart, b"hhea") as usize,
            hmtx: find_table(d, fontstart, b"hmtx") as usize,
            kern: find_table(d, fontstart, b"kern") as usize,
            gpos: find_table(d, fontstart, b"GPOS") as usize,
            index_map: 0,
            index_to_loc_format: 0,
            cff: Buf::default(),
            charstrings: Buf::default(),
            gsubrs: Buf::default(),
            subrs: Buf::default(),
            fontdicts: Buf::default(),
            fdselect: Buf::default(),
            data: Vec::new(),
        };
        if cmap == 0 || info.head == 0 || info.hhea == 0 || info.hmtx == 0 {
            return None;
        }
        if info.glyf != 0 {
            if info.loca == 0 {
                return None;
            }
        } else {
            let cff = find_table(d, fontstart, b"CFF ") as usize;
            if cff == 0 {
                return None;
            }
            // the reference decoder allows 512MB here; the real table end bounds it the same for valid fonts
            info.cff = Buf::new(cff, d.len() - cff);
            let mut b = info.cff;
            b.skip(2);
            let hdr = b.get8(d) as i32;
            b.seek(hdr);
            cff_get_index(&mut b, d);
            let topdictidx = cff_get_index(&mut b, d);
            let mut topdict = cff_index_get(topdictidx, d, 0);
            cff_get_index(&mut b, d);
            info.gsubrs = cff_get_index(&mut b, d);
            let (mut charstrings, mut cstype, mut fdarrayoff, mut fdselectoff) =
                ([0u32], [2u32], [0u32], [0u32]);
            dict_get_ints(&mut topdict, d, 17, &mut charstrings);
            dict_get_ints(&mut topdict, d, 0x100 | 6, &mut cstype);
            dict_get_ints(&mut topdict, d, 0x100 | 36, &mut fdarrayoff);
            dict_get_ints(&mut topdict, d, 0x100 | 37, &mut fdselectoff);
            info.subrs = get_subrs(d, b, topdict);
            if cstype[0] != 2 || charstrings[0] == 0 {
                return None;
            }
            if fdarrayoff[0] != 0 {
                if fdselectoff[0] == 0 {
                    return None;
                }
                b.seek(fdarrayoff[0] as i32);
                info.fontdicts = cff_get_index(&mut b, d);
                info.fdselect = b.range(fdselectoff[0] as i32, b.size - fdselectoff[0] as i32);
            }
            b.seek(charstrings[0] as i32);
            info.charstrings = cff_get_index(&mut b, d);
        }
        let t = find_table(d, fontstart, b"maxp") as usize;
        info.num_glyphs = if t != 0 { us(d, t + 4) as i32 } else { 0xffff };
        let num_tables = us(d, cmap + 2) as usize;
        for i in 0..num_tables {
            let er = cmap + 4 + 8 * i;
            match us(d, er) {
                3 => {
                    let e = us(d, er + 2);
                    if e == 1 || e == 10 {
                        info.index_map = cmap + ul(d, er + 4) as usize;
                    }
                }
                0 => info.index_map = cmap + ul(d, er + 4) as usize,
                _ => {}
            }
        }
        if info.index_map == 0 {
            return None;
        }
        info.index_to_loc_format = us(d, info.head + 50) as i32;
        info.data = data;
        Some(info)
    }

    pub fn find_glyph_index(&self, cp: i32) -> i32 {
        let d = &self.data[..];
        let im = self.index_map;
        let format = us(d, im);
        match format {
            0 => {
                let bytes = us(d, im + 2) as i32;
                if cp < bytes - 6 {
                    return rd8(d, im + 6 + cp as usize) as i32;
                }
                0
            }
            6 => {
                let first = us(d, im + 6) as u32;
                let count = us(d, im + 8) as u32;
                if (cp as u32) >= first && (cp as u32) < first + count {
                    return us(d, im + 10 + (cp as u32 - first) as usize * 2) as i32;
                }
                0
            }
            4 => {
                let segcount = (us(d, im + 6) >> 1) as usize;
                let mut search_range = us(d, im + 8) >> 1;
                let mut entry_selector = us(d, im + 10);
                let range_shift = (us(d, im + 12) >> 1) as usize;
                let end_count = im + 14;
                let mut search = end_count;
                if cp > 0xffff {
                    return 0;
                }
                if cp >= us(d, search + range_shift * 2) as i32 {
                    search += range_shift * 2;
                }
                search -= 2;
                while entry_selector != 0 {
                    search_range >>= 1;
                    let end = us(d, search + search_range as usize * 2);
                    if cp > end as i32 {
                        search += search_range as usize * 2;
                    }
                    entry_selector -= 1;
                }
                search += 2;
                let item = ((search - end_count) >> 1) as u16 as usize;
                let start = us(d, im + 14 + segcount * 2 + 2 + 2 * item);
                let last = us(d, end_count + 2 * item);
                if cp < start as i32 || cp > last as i32 {
                    return 0;
                }
                let offset = us(d, im + 14 + segcount * 6 + 2 + 2 * item) as usize;
                if offset == 0 {
                    return (cp + ss(d, im + 14 + segcount * 4 + 2 + 2 * item) as i32) as u16
                        as i32;
                }
                us(
                    d,
                    offset
                        + (cp as usize - start as usize) * 2
                        + im
                        + 14
                        + segcount * 6
                        + 2
                        + 2 * item,
                ) as i32
            }
            12 | 13 => {
                let ngroups = ul(d, im + 12) as i32;
                let (mut low, mut high) = (0i32, ngroups);
                while low < high {
                    let mid = low + ((high - low) >> 1);
                    let start_char = ul(d, im + 16 + mid as usize * 12);
                    let end_char = ul(d, im + 16 + mid as usize * 12 + 4);
                    if (cp as u32) < start_char {
                        high = mid;
                    } else if (cp as u32) > end_char {
                        low = mid + 1;
                    } else {
                        let start_glyph = ul(d, im + 16 + mid as usize * 12 + 8);
                        return if format == 12 {
                            (start_glyph + cp as u32 - start_char) as i32
                        } else {
                            start_glyph as i32
                        };
                    }
                }
                0
            }
            _ => 0,
        }
    }

    fn glyf_offset(&self, gi: i32) -> i32 {
        let d = &self.data[..];
        if gi >= self.num_glyphs || self.index_to_loc_format >= 2 {
            return -1;
        }
        let (g1, g2) = if self.index_to_loc_format == 0 {
            (
                self.glyf + us(d, self.loca + gi as usize * 2) as usize * 2,
                self.glyf + us(d, self.loca + gi as usize * 2 + 2) as usize * 2,
            )
        } else {
            (
                self.glyf + ul(d, self.loca + gi as usize * 4) as usize,
                self.glyf + ul(d, self.loca + gi as usize * 4 + 4) as usize,
            )
        };
        if g1 == g2 {
            -1
        } else {
            g1 as i32
        }
    }

    /// stbtt_GetGlyphBox
    pub fn glyph_box(&self, gi: i32) -> Option<(i32, i32, i32, i32)> {
        if self.cff.size != 0 {
            let (_, b) = self.glyph_info_t2(gi);
            return Some(b);
        }
        let g = self.glyf_offset(gi);
        if g < 0 {
            return None;
        }
        let d = &self.data[..];
        let g = g as usize;
        Some((
            ss(d, g + 2) as i32,
            ss(d, g + 4) as i32,
            ss(d, g + 6) as i32,
            ss(d, g + 8) as i32,
        ))
    }

    pub fn hmetrics(&self, gi: i32) -> (i32, i32) {
        let d = &self.data[..];
        let n = us(d, self.hhea + 34) as i32;
        if gi < n {
            (
                ss(d, self.hmtx + 4 * gi as usize) as i32,
                ss(d, self.hmtx + 4 * gi as usize + 2) as i32,
            )
        } else {
            (
                ss(d, self.hmtx + 4 * (n - 1) as usize) as i32,
                ss(d, self.hmtx + 4 * n as usize + 2 * (gi - n) as usize) as i32,
            )
        }
    }

    pub fn vmetrics(&self) -> (i32, i32, i32) {
        let d = &self.data[..];
        (
            ss(d, self.hhea + 4) as i32,
            ss(d, self.hhea + 6) as i32,
            ss(d, self.hhea + 8) as i32,
        )
    }

    pub fn vmetrics_os2(&self) -> Option<(i32, i32, i32)> {
        let d = &self.data[..];
        let tab = find_table(d, self.fontstart, b"OS/2") as usize;
        if tab == 0 {
            return None;
        }
        Some((
            ss(d, tab + 68) as i32,
            ss(d, tab + 70) as i32,
            ss(d, tab + 72) as i32,
        ))
    }

    pub fn scale_for_mapping_em_to_pixels(&self, pixels: f32) -> f32 {
        let upem = us(&self.data, self.head + 18) as i32;
        pixels / upem as f32
    }

    fn kern_info_advance(&self, g1: i32, g2: i32) -> i32 {
        let d = &self.data[..];
        let k = self.kern;
        if k == 0 || us(d, k + 2) < 1 || us(d, k + 8) != 1 {
            return 0;
        }
        let mut l = 0i32;
        let mut r = us(d, k + 10) as i32 - 1;
        let needle = (g1 as u32) << 16 | g2 as u32;
        while l <= r {
            let m = (l + r) >> 1;
            let straw = ul(d, k + 18 + m as usize * 6);
            if needle < straw {
                r = m - 1;
            } else if needle > straw {
                l = m + 1;
            } else {
                return ss(d, k + 22 + m as usize * 6) as i32;
            }
        }
        0
    }

    fn gpos_info_advance(&self, glyph1: i32, glyph2: i32) -> i32 {
        let d = &self.data[..];
        if self.gpos == 0 {
            return 0;
        }
        let data = self.gpos;
        if us(d, data) != 1 || us(d, data + 2) != 0 {
            return 0;
        }
        let lookup_list = data + us(d, data + 8) as usize;
        let lookup_count = us(d, lookup_list) as usize;
        for i in 0..lookup_count {
            let lookup_table = lookup_list + us(d, lookup_list + 2 + 2 * i) as usize;
            let lookup_type = us(d, lookup_table);
            let sub_count = us(d, lookup_table + 4) as usize;
            let sub_offsets = lookup_table + 6;
            if lookup_type != 2 {
                continue;
            }
            for sti in 0..sub_count {
                let table = lookup_table + us(d, sub_offsets + 2 * sti) as usize;
                let pos_format = us(d, table);
                let coverage = table + us(d, table + 2) as usize;
                let ci = coverage_index(d, coverage, glyph1);
                if ci == -1 {
                    continue;
                }
                match pos_format {
                    1 => {
                        let vf1 = us(d, table + 4);
                        let vf2 = us(d, table + 6);
                        if vf1 == 4 && vf2 == 0 {
                            let pair_set_count = us(d, table + 8) as i32;
                            let pv_table = table + us(d, table + 10 + 2 * ci as usize) as usize;
                            let pv_count = us(d, pv_table) as i32;
                            let pv_array = pv_table + 2;
                            if ci >= pair_set_count {
                                return 0;
                            }
                            let (mut l, mut r) = (0i32, pv_count - 1);
                            while l <= r {
                                let m = (l + r) >> 1;
                                let pv = pv_array + 4 * m as usize;
                                let straw = us(d, pv) as i32;
                                if glyph2 < straw {
                                    r = m - 1;
                                } else if glyph2 > straw {
                                    l = m + 1;
                                } else {
                                    return ss(d, pv + 2) as i32;
                                }
                            }
                        } else {
                            return 0;
                        }
                    }
                    2 => {
                        let vf1 = us(d, table + 4);
                        let vf2 = us(d, table + 6);
                        if vf1 == 4 && vf2 == 0 {
                            let c1 = glyph_class(d, table + us(d, table + 8) as usize, glyph1);
                            let c2 = glyph_class(d, table + us(d, table + 10) as usize, glyph2);
                            let class1_count = us(d, table + 12) as i32;
                            let class2_count = us(d, table + 14) as i32;
                            if c1 < 0 || c1 >= class1_count || c2 < 0 || c2 >= class2_count {
                                return 0;
                            }
                            let class2_records = table + 16 + 2 * (c1 * class2_count) as usize;
                            return ss(d, class2_records + 2 * c2 as usize) as i32;
                        } else {
                            return 0;
                        }
                    }
                    _ => return 0,
                }
            }
        }
        0
    }

    pub fn kern_advance(&self, g1: i32, g2: i32) -> i32 {
        if self.gpos != 0 {
            self.gpos_info_advance(g1, g2)
        } else if self.kern != 0 {
            self.kern_info_advance(g1, g2)
        } else {
            0
        }
    }

    // ---- shapes ----

    fn glyph_shape_tt(&self, gi: i32) -> Vec<Vertex> {
        let d = &self.data[..];
        let g = self.glyf_offset(gi);
        if g < 0 {
            return Vec::new();
        }
        let g = g as usize;
        let ncont = ss(d, g) as i32;
        if ncont > 0 {
            let end_pts = g + 10;
            let ins = us(d, g + 10 + ncont as usize * 2) as usize;
            let mut points = g + 10 + ncont as usize * 2 + 2 + ins;
            let n = 1 + us(d, end_pts + ncont as usize * 2 - 2) as i32;
            let m = n + 2 * ncont;
            let mut v = vec![Vertex::default(); m as usize];
            let mut next_move = 0i32;
            let mut flagcount = 0u8;
            let off = (m - n) as usize;
            let mut flags = 0u8;
            for i in 0..n as usize {
                if flagcount == 0 {
                    flags = rd8(d, points);
                    points += 1;
                    if flags & 8 != 0 {
                        flagcount = rd8(d, points);
                        points += 1;
                    }
                } else {
                    flagcount -= 1;
                }
                v[off + i].kind = flags;
            }
            let mut x = 0i32;
            for i in 0..n as usize {
                let f = v[off + i].kind;
                if f & 2 != 0 {
                    let dx = rd8(d, points) as i32;
                    points += 1;
                    x += if f & 16 != 0 { dx } else { -dx };
                } else if f & 16 == 0 {
                    x += ((rd8(d, points) as i32 * 256 + rd8(d, points + 1) as i32) as i16) as i32;
                    points += 2;
                }
                v[off + i].x = x as i16;
            }
            let mut y = 0i32;
            for i in 0..n as usize {
                let f = v[off + i].kind;
                if f & 4 != 0 {
                    let dy = rd8(d, points) as i32;
                    points += 1;
                    y += if f & 32 != 0 { dy } else { -dy };
                } else if f & 32 == 0 {
                    y += ((rd8(d, points) as i32 * 256 + rd8(d, points + 1) as i32) as i16) as i32;
                    points += 2;
                }
                v[off + i].y = y as i16;
            }
            let mut nv = 0usize;
            let (mut sx, mut sy, mut cx, mut cy, mut scx, mut scy) =
                (0i32, 0i32, 0i32, 0i32, 0i32, 0i32);
            let (mut was_off, mut start_off) = (false, false);
            let mut j = 0usize;
            let mut i = 0i32;
            while i < n {
                let iu = i as usize;
                let f = v[off + iu].kind;
                let x = v[off + iu].x as i32;
                let y = v[off + iu].y as i32;
                if next_move == i {
                    if i != 0 {
                        nv = close_shape(&mut v, nv, was_off, start_off, sx, sy, scx, scy, cx, cy);
                    }
                    start_off = f & 1 == 0;
                    if start_off {
                        scx = x;
                        scy = y;
                        if v[off + iu + 1].kind & 1 == 0 {
                            sx = (x + v[off + iu + 1].x as i32) >> 1;
                            sy = (y + v[off + iu + 1].y as i32) >> 1;
                        } else {
                            sx = v[off + iu + 1].x as i32;
                            sy = v[off + iu + 1].y as i32;
                            i += 1;
                        }
                    } else {
                        sx = x;
                        sy = y;
                    }
                    setvertex(&mut v[nv], V_MOVE, sx, sy, 0, 0);
                    nv += 1;
                    was_off = false;
                    next_move = 1 + us(d, end_pts + j * 2) as i32;
                    j += 1;
                } else if f & 1 == 0 {
                    if was_off {
                        setvertex(&mut v[nv], V_CURVE, (cx + x) >> 1, (cy + y) >> 1, cx, cy);
                        nv += 1;
                    }
                    cx = x;
                    cy = y;
                    was_off = true;
                } else {
                    if was_off {
                        setvertex(&mut v[nv], V_CURVE, x, y, cx, cy);
                    } else {
                        setvertex(&mut v[nv], V_LINE, x, y, 0, 0);
                    }
                    nv += 1;
                    was_off = false;
                }
                i += 1;
            }
            nv = close_shape(&mut v, nv, was_off, start_off, sx, sy, scx, scy, cx, cy);
            v.truncate(nv);
            v
        } else if ncont < 0 {
            let mut out: Vec<Vertex> = Vec::new();
            let mut comp = g + 10;
            loop {
                let mut mtx = [1.0f32, 0.0, 0.0, 1.0, 0.0, 0.0];
                let flags = ss(d, comp) as u16;
                comp += 2;
                let gidx = ss(d, comp) as u16;
                comp += 2;
                if flags & 2 != 0 {
                    if flags & 1 != 0 {
                        mtx[4] = ss(d, comp) as f32;
                        comp += 2;
                        mtx[5] = ss(d, comp) as f32;
                        comp += 2;
                    } else {
                        mtx[4] = rd8(d, comp) as i8 as f32;
                        comp += 1;
                        mtx[5] = rd8(d, comp) as i8 as f32;
                        comp += 1;
                    }
                }
                if flags & (1 << 3) != 0 {
                    mtx[0] = ss(d, comp) as f32 / 16384.0;
                    mtx[3] = mtx[0];
                    comp += 2;
                    mtx[1] = 0.0;
                    mtx[2] = 0.0;
                } else if flags & (1 << 6) != 0 {
                    mtx[0] = ss(d, comp) as f32 / 16384.0;
                    comp += 2;
                    mtx[1] = 0.0;
                    mtx[2] = 0.0;
                    mtx[3] = ss(d, comp) as f32 / 16384.0;
                    comp += 2;
                } else if flags & (1 << 7) != 0 {
                    for k in 0..4 {
                        mtx[k] = ss(d, comp) as f32 / 16384.0;
                        comp += 2;
                    }
                }
                let m = ((mtx[0] * mtx[0] + mtx[1] * mtx[1]) as f64).sqrt() as f32;
                let n = ((mtx[2] * mtx[2] + mtx[3] * mtx[3]) as f64).sqrt() as f32;
                let mut cv = self.glyph_shape(gidx as i32);
                for v in cv.iter_mut() {
                    let (x, y) = (v.x as f32, v.y as f32);
                    v.x = (m * (mtx[0] * x + mtx[2] * y + mtx[4])) as i16;
                    v.y = (n * (mtx[1] * x + mtx[3] * y + mtx[5])) as i16;
                    let (x, y) = (v.cx as f32, v.cy as f32);
                    v.cx = (m * (mtx[0] * x + mtx[2] * y + mtx[4])) as i16;
                    v.cy = (n * (mtx[1] * x + mtx[3] * y + mtx[5])) as i16;
                }
                out.extend_from_slice(&cv);
                if flags & (1 << 5) == 0 {
                    break;
                }
            }
            out
        } else {
            Vec::new()
        }
    }

    fn cid_glyph_subrs(&self, gi: i32) -> Buf {
        let d = &self.data[..];
        let mut fdselect = self.fdselect;
        fdselect.seek(0);
        let fmt = fdselect.get8(d);
        let mut fdselector = -1i32;
        if fmt == 0 {
            fdselect.skip(gi);
            fdselector = fdselect.get8(d) as i32;
        } else if fmt == 3 {
            let nranges = fdselect.get16(d) as i32;
            let mut start = fdselect.get16(d) as i32;
            for _ in 0..nranges {
                let v = fdselect.get8(d) as i32;
                let end = fdselect.get16(d) as i32;
                if gi >= start && gi < end {
                    fdselector = v;
                    break;
                }
                start = end;
            }
        }
        get_subrs(d, self.cff, cff_index_get(self.fontdicts, d, fdselector))
    }

    fn get_subr(&self, mut idx: Buf, mut n: i32) -> Buf {
        let d = &self.data[..];
        let count = cff_index_count(&mut idx, d);
        let bias = if count >= 33900 {
            32768
        } else if count >= 1240 {
            1131
        } else {
            107
        };
        n += bias;
        if n < 0 || n >= count {
            return Buf::default();
        }
        cff_index_get(idx, d, n)
    }

    fn run_charstring(&self, gi: i32, c: &mut Csctx) -> bool {
        let d = &self.data[..];
        let mut in_header = true;
        let mut maskbits = 0i32;
        let mut subr_stack_height = 0usize;
        let mut sp = 0usize;
        let mut has_subrs = false;
        let mut s = [0.0f32; 48];
        let mut subr_stack = [Buf::default(); 10];
        let mut subrs = self.subrs;
        let mut b = cff_index_get(self.charstrings, d, gi);
        while b.cursor < b.size {
            let mut i = 0usize;
            let mut clear_stack = true;
            let b0 = b.get8(d) as i32;
            match b0 {
                0x13 | 0x14 => {
                    if in_header {
                        maskbits += (sp / 2) as i32;
                    }
                    in_header = false;
                    b.skip((maskbits + 7) / 8);
                }
                0x01 | 0x03 | 0x12 | 0x17 => maskbits += (sp / 2) as i32,
                0x15 => {
                    in_header = false;
                    if sp < 2 {
                        return false;
                    }
                    c.rmove_to(s[sp - 2], s[sp - 1]);
                }
                0x04 => {
                    in_header = false;
                    if sp < 1 {
                        return false;
                    }
                    c.rmove_to(0.0, s[sp - 1]);
                }
                0x16 => {
                    in_header = false;
                    if sp < 1 {
                        return false;
                    }
                    c.rmove_to(s[sp - 1], 0.0);
                }
                0x05 => {
                    if sp < 2 {
                        return false;
                    }
                    while i + 1 < sp {
                        c.rline_to(s[i], s[i + 1]);
                        i += 2;
                    }
                }
                0x06 | 0x07 => {
                    if sp < 1 {
                        return false;
                    }
                    let mut vert = b0 == 0x07;
                    loop {
                        if i >= sp {
                            break;
                        }
                        if vert {
                            c.rline_to(0.0, s[i]);
                        } else {
                            c.rline_to(s[i], 0.0);
                        }
                        i += 1;
                        vert = !vert;
                    }
                }
                0x1E | 0x1F => {
                    if sp < 4 {
                        return false;
                    }
                    let mut hv = b0 == 0x1F;
                    loop {
                        if i + 3 >= sp {
                            break;
                        }
                        let last = if sp - i == 5 { s[i + 4] } else { 0.0 };
                        if hv {
                            c.rccurve_to(s[i], 0.0, s[i + 1], s[i + 2], last, s[i + 3]);
                        } else {
                            c.rccurve_to(0.0, s[i], s[i + 1], s[i + 2], s[i + 3], last);
                        }
                        i += 4;
                        hv = !hv;
                    }
                }
                0x08 => {
                    if sp < 6 {
                        return false;
                    }
                    while i + 5 < sp {
                        c.rccurve_to(s[i], s[i + 1], s[i + 2], s[i + 3], s[i + 4], s[i + 5]);
                        i += 6;
                    }
                }
                0x18 => {
                    if sp < 8 {
                        return false;
                    }
                    while i + 5 < sp - 2 {
                        c.rccurve_to(s[i], s[i + 1], s[i + 2], s[i + 3], s[i + 4], s[i + 5]);
                        i += 6;
                    }
                    if i + 1 >= sp {
                        return false;
                    }
                    c.rline_to(s[i], s[i + 1]);
                }
                0x19 => {
                    if sp < 8 {
                        return false;
                    }
                    while i + 1 < sp - 6 {
                        c.rline_to(s[i], s[i + 1]);
                        i += 2;
                    }
                    if i + 5 >= sp {
                        return false;
                    }
                    c.rccurve_to(s[i], s[i + 1], s[i + 2], s[i + 3], s[i + 4], s[i + 5]);
                }
                0x1A | 0x1B => {
                    if sp < 4 {
                        return false;
                    }
                    let mut f = 0.0f32;
                    if sp & 1 != 0 {
                        f = s[i];
                        i += 1;
                    }
                    while i + 3 < sp {
                        if b0 == 0x1B {
                            c.rccurve_to(s[i], f, s[i + 1], s[i + 2], s[i + 3], 0.0);
                        } else {
                            c.rccurve_to(f, s[i], s[i + 1], s[i + 2], 0.0, s[i + 3]);
                        }
                        f = 0.0;
                        i += 4;
                    }
                }
                0x0A | 0x1D => {
                    if b0 == 0x0A && !has_subrs {
                        if self.fdselect.size != 0 {
                            subrs = self.cid_glyph_subrs(gi);
                        }
                        has_subrs = true;
                    }
                    if sp < 1 {
                        return false;
                    }
                    sp -= 1;
                    let v = s[sp] as i32;
                    if subr_stack_height >= 10 {
                        return false;
                    }
                    subr_stack[subr_stack_height] = b;
                    subr_stack_height += 1;
                    b = self.get_subr(if b0 == 0x0A { subrs } else { self.gsubrs }, v);
                    if b.size == 0 {
                        return false;
                    }
                    b.cursor = 0;
                    clear_stack = false;
                }
                0x0B => {
                    if subr_stack_height == 0 {
                        return false;
                    }
                    subr_stack_height -= 1;
                    b = subr_stack[subr_stack_height];
                    clear_stack = false;
                }
                0x0E => {
                    c.close_shape();
                    return true;
                }
                0x0C => {
                    let b1 = b.get8(d);
                    match b1 {
                        0x22 => {
                            if sp < 7 {
                                return false;
                            }
                            let (dx1, dx2, dy2, dx3, dx4, dx5, dx6) =
                                (s[0], s[1], s[2], s[3], s[4], s[5], s[6]);
                            c.rccurve_to(dx1, 0.0, dx2, dy2, dx3, 0.0);
                            c.rccurve_to(dx4, 0.0, dx5, -dy2, dx6, 0.0);
                        }
                        0x23 => {
                            if sp < 13 {
                                return false;
                            }
                            c.rccurve_to(s[0], s[1], s[2], s[3], s[4], s[5]);
                            c.rccurve_to(s[6], s[7], s[8], s[9], s[10], s[11]);
                        }
                        0x24 => {
                            if sp < 9 {
                                return false;
                            }
                            let (dx1, dy1, dx2, dy2, dx3, dx4, dx5, dy5, dx6) =
                                (s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7], s[8]);
                            c.rccurve_to(dx1, dy1, dx2, dy2, dx3, 0.0);
                            c.rccurve_to(dx4, 0.0, dx5, dy5, dx6, -(dy1 + dy2 + dy5));
                        }
                        0x25 => {
                            if sp < 11 {
                                return false;
                            }
                            let (dx1, dy1, dx2, dy2, dx3, dy3, dx4, dy4, dx5, dy5) =
                                (s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7], s[8], s[9]);
                            let (mut dx6, mut dy6) = (s[10], s[10]);
                            let dx = dx1 + dx2 + dx3 + dx4 + dx5;
                            let dy = dy1 + dy2 + dy3 + dy4 + dy5;
                            if (dx as f64).abs() > (dy as f64).abs() {
                                dy6 = -dy;
                            } else {
                                dx6 = -dx;
                            }
                            c.rccurve_to(dx1, dy1, dx2, dy2, dx3, dy3);
                            c.rccurve_to(dx4, dy4, dx5, dy5, dx6, dy6);
                        }
                        _ => return false,
                    }
                }
                _ => {
                    if b0 != 255 && b0 != 28 && b0 < 32 {
                        return false;
                    }
                    let f = if b0 == 255 {
                        b.get32(d) as i32 as f32 / 65536.0
                    } else {
                        b.skip(-1);
                        cff_int(&mut b, d) as i16 as f32
                    };
                    if sp >= 48 {
                        return false;
                    }
                    s[sp] = f;
                    sp += 1;
                    clear_stack = false;
                }
            }
            if clear_stack {
                sp = 0;
            }
        }
        false
    }

    fn glyph_info_t2(&self, gi: i32) -> (i32, (i32, i32, i32, i32)) {
        let mut c = Csctx::new(true);
        let r = self.run_charstring(gi, &mut c);
        if r {
            (c.num_vertices, (c.min_x, c.min_y, c.max_x, c.max_y))
        } else {
            (0, (0, 0, 0, 0))
        }
    }

    pub fn glyph_shape(&self, gi: i32) -> Vec<Vertex> {
        if self.cff.size == 0 {
            return self.glyph_shape_tt(gi);
        }
        let mut count = Csctx::new(true);
        if self.run_charstring(gi, &mut count) {
            let mut out = Csctx::new(false);
            out.out.reserve(count.num_vertices as usize);
            if self.run_charstring(gi, &mut out) {
                return out.out;
            }
        }
        Vec::new()
    }

    /// stbtt_GetGlyphBitmapBoxSubpixel
    pub fn glyph_bitmap_box_subpixel(
        &self,
        gi: i32,
        sx: f32,
        sy: f32,
        shx: f32,
        shy: f32,
    ) -> (i32, i32, i32, i32) {
        match self.glyph_box(gi) {
            None => (0, 0, 0, 0),
            Some((x0, y0, x1, y1)) => (
                (x0 as f32 * sx + shx).floor() as i32,
                (-y1 as f32 * sy + shy).floor() as i32,
                (x1 as f32 * sx + shx).ceil() as i32,
                (-y0 as f32 * sy + shy).ceil() as i32,
            ),
        }
    }

    /// stbtt_MakeGlyphBitmapSubpixel: renders into `out` starting at `base`.
    #[allow(clippy::too_many_arguments)]
    pub fn make_glyph_bitmap_subpixel(
        &self,
        out: &mut [u8],
        base: usize,
        w: i32,
        h: i32,
        stride: i32,
        sx: f32,
        sy: f32,
        shx: f32,
        shy: f32,
        gi: i32,
    ) {
        let verts = self.glyph_shape(gi);
        let (ix0, iy0, _, _) = self.glyph_bitmap_box_subpixel(gi, sx, sy, shx, shy);
        if w != 0 && h != 0 {
            let mut bm = Bitmap {
                w,
                h,
                stride,
                pixels: out,
                base,
            };
            rasterize(&mut bm, 0.35, &verts, sx, sy, shx, shy, ix0, iy0, true);
        }
    }
}

fn coverage_index(d: &[u8], ct: usize, glyph: i32) -> i32 {
    match us(d, ct) {
        1 => {
            let count = us(d, ct + 2) as i32;
            let (mut l, mut r) = (0i32, count - 1);
            while l <= r {
                let m = (l + r) >> 1;
                let straw = us(d, ct + 4 + 2 * m as usize) as i32;
                if glyph < straw {
                    r = m - 1;
                } else if glyph > straw {
                    l = m + 1;
                } else {
                    return m;
                }
            }
            -1
        }
        2 => {
            let count = us(d, ct + 2) as i32;
            let (mut l, mut r) = (0i32, count - 1);
            while l <= r {
                let m = (l + r) >> 1;
                let rec = ct + 4 + 6 * m as usize;
                let (s, e) = (us(d, rec) as i32, us(d, rec + 2) as i32);
                if glyph < s {
                    r = m - 1;
                } else if glyph > e {
                    l = m + 1;
                } else {
                    return us(d, rec + 4) as i32 + glyph - s;
                }
            }
            -1
        }
        _ => -1,
    }
}

fn glyph_class(d: &[u8], ct: usize, glyph: i32) -> i32 {
    match us(d, ct) {
        1 => {
            let start = us(d, ct + 2) as i32;
            let count = us(d, ct + 4) as i32;
            if glyph >= start && glyph < start + count {
                return us(d, ct + 6 + 2 * (glyph - start) as usize) as i32;
            }
            0
        }
        2 => {
            let count = us(d, ct + 2) as i32;
            let (mut l, mut r) = (0i32, count - 1);
            while l <= r {
                let m = (l + r) >> 1;
                let rec = ct + 4 + 6 * m as usize;
                let (s, e) = (us(d, rec) as i32, us(d, rec + 2) as i32);
                if glyph < s {
                    r = m - 1;
                } else if glyph > e {
                    l = m + 1;
                } else {
                    return us(d, rec + 4) as i32;
                }
            }
            0
        }
        _ => -1,
    }
}

#[allow(clippy::too_many_arguments)]
fn close_shape(
    v: &mut [Vertex],
    mut nv: usize,
    was_off: bool,
    start_off: bool,
    sx: i32,
    sy: i32,
    scx: i32,
    scy: i32,
    cx: i32,
    cy: i32,
) -> usize {
    if start_off {
        if was_off {
            setvertex(
                &mut v[nv],
                V_CURVE,
                (cx + scx) >> 1,
                (cy + scy) >> 1,
                cx,
                cy,
            );
            nv += 1;
        }
        setvertex(&mut v[nv], V_CURVE, sx, sy, scx, scy);
        nv += 1;
    } else {
        if was_off {
            setvertex(&mut v[nv], V_CURVE, sx, sy, cx, cy);
        } else {
            setvertex(&mut v[nv], V_LINE, sx, sy, 0, 0);
        }
        nv += 1;
    }
    nv
}

struct Csctx {
    bounds: bool,
    started: bool,
    first_x: f32,
    first_y: f32,
    x: f32,
    y: f32,
    min_x: i32,
    max_x: i32,
    min_y: i32,
    max_y: i32,
    num_vertices: i32,
    out: Vec<Vertex>,
}

impl Csctx {
    fn new(bounds: bool) -> Csctx {
        Csctx {
            bounds,
            started: false,
            first_x: 0.0,
            first_y: 0.0,
            x: 0.0,
            y: 0.0,
            min_x: 0,
            max_x: 0,
            min_y: 0,
            max_y: 0,
            num_vertices: 0,
            out: Vec::new(),
        }
    }
    fn track(&mut self, x: i32, y: i32) {
        if x > self.max_x || !self.started {
            self.max_x = x;
        }
        if y > self.max_y || !self.started {
            self.max_y = y;
        }
        if x < self.min_x || !self.started {
            self.min_x = x;
        }
        if y < self.min_y || !self.started {
            self.min_y = y;
        }
        self.started = true;
    }
    #[allow(clippy::too_many_arguments)]
    fn v(&mut self, kind: u8, x: i32, y: i32, cx: i32, cy: i32, cx1: i32, cy1: i32) {
        if self.bounds {
            self.track(x, y);
            if kind == V_CUBIC {
                self.track(cx, cy);
                self.track(cx1, cy1);
            }
        } else {
            let mut v = Vertex::default();
            setvertex(&mut v, kind, x, y, cx, cy);
            v.cx1 = cx1 as i16;
            v.cy1 = cy1 as i16;
            self.out.push(v);
        }
        self.num_vertices += 1;
    }
    fn close_shape(&mut self) {
        if self.first_x != self.x || self.first_y != self.y {
            self.v(V_LINE, self.first_x as i32, self.first_y as i32, 0, 0, 0, 0);
        }
    }
    fn rmove_to(&mut self, dx: f32, dy: f32) {
        self.close_shape();
        self.x += dx;
        self.first_x = self.x;
        self.y += dy;
        self.first_y = self.y;
        self.v(V_MOVE, self.x as i32, self.y as i32, 0, 0, 0, 0);
    }
    fn rline_to(&mut self, dx: f32, dy: f32) {
        self.x += dx;
        self.y += dy;
        self.v(V_LINE, self.x as i32, self.y as i32, 0, 0, 0, 0);
    }
    fn rccurve_to(&mut self, dx1: f32, dy1: f32, dx2: f32, dy2: f32, dx3: f32, dy3: f32) {
        let cx1 = self.x + dx1;
        let cy1 = self.y + dy1;
        let cx2 = cx1 + dx2;
        let cy2 = cy1 + dy2;
        self.x = cx2 + dx3;
        self.y = cy2 + dy3;
        self.v(
            V_CUBIC,
            self.x as i32,
            self.y as i32,
            cx1 as i32,
            cy1 as i32,
            cx2 as i32,
            cy2 as i32,
        );
    }
}

// ---- rasterizer (version 2) ----

struct Bitmap<'a> {
    w: i32,
    h: i32,
    stride: i32,
    pixels: &'a mut [u8],
    base: usize,
}

#[derive(Clone, Copy, Default)]
struct Edge {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    invert: bool,
}

#[derive(Clone, Copy)]
struct Active {
    fx: f32,
    fdx: f32,
    fdy: f32,
    direction: f32,
    sy: f32,
    ey: f32,
}

fn new_active(e: &Edge, off_x: i32, start_point: f32) -> Active {
    let dxdy = (e.x1 - e.x0) / (e.y1 - e.y0);
    let mut fx = e.x0 + dxdy * (start_point - e.y0);
    fx -= off_x as f32;
    Active {
        fdx: dxdy,
        fdy: if dxdy != 0.0 { 1.0 / dxdy } else { 0.0 },
        fx,
        direction: if e.invert { 1.0 } else { -1.0 },
        sy: e.y0,
        ey: e.y1,
    }
}

/// `sl` is the scanline; index `base + x` is pixel x.
#[allow(clippy::too_many_arguments)]
fn handle_clipped_edge(
    sl: &mut [f32],
    base: usize,
    x: i32,
    e: &Active,
    mut x0: f32,
    mut y0: f32,
    mut x1: f32,
    mut y1: f32,
) {
    if y0 == y1 {
        return;
    }
    if y0 > e.ey || y1 < e.sy {
        return;
    }
    if y0 < e.sy {
        x0 += (x1 - x0) * (e.sy - y0) / (y1 - y0);
        y0 = e.sy;
    }
    if y1 > e.ey {
        x1 += (x1 - x0) * (e.ey - y1) / (y1 - y0);
        y1 = e.ey;
    }
    let xf = x as f32;
    let idx = (base as isize + x as isize) as usize;
    if x0 <= xf && x1 <= xf {
        sl[idx] += e.direction * (y1 - y0);
    } else if x0 >= (x + 1) as f32 && x1 >= (x + 1) as f32 {
    } else {
        sl[idx] += e.direction * (y1 - y0) * (1.0 - ((x0 - xf) + (x1 - xf)) / 2.0);
    }
}

#[inline]
fn sized_trapezoid_area(height: f32, top_width: f32, bottom_width: f32) -> f32 {
    (top_width + bottom_width) / 2.0 * height
}
#[inline]
fn position_trapezoid_area(height: f32, tx0: f32, tx1: f32, bx0: f32, bx1: f32) -> f32 {
    sized_trapezoid_area(height, tx1 - tx0, bx1 - bx0)
}
#[inline]
fn sized_triangle_area(height: f32, width: f32) -> f32 {
    height * width / 2.0
}

/// scanline is `sl[0..len]`, scanline2 is `s2[0..len+1]`; `scanline_fill` = s2 + 1.
fn fill_active_edges_new(sl: &mut [f32], s2: &mut [f32], len: i32, active: &[Active], y_top: f32) {
    let y_bottom = y_top + 1.0;
    let lenf = len as f32;
    for e in active {
        if e.fdx == 0.0 {
            let x0 = e.fx;
            if x0 < lenf {
                if x0 >= 0.0 {
                    handle_clipped_edge(sl, 0, x0 as i32, e, x0, y_top, x0, y_bottom);
                    handle_clipped_edge(s2, 0, x0 as i32 + 1, e, x0, y_top, x0, y_bottom);
                } else {
                    handle_clipped_edge(s2, 0, 0, e, x0, y_top, x0, y_bottom);
                }
            }
        } else {
            let mut x0 = e.fx;
            let mut dx = e.fdx;
            let mut xb = x0 + dx;
            let mut dy = e.fdy;
            let (mut x_top, mut x_bottom, mut sy0, mut sy1);
            if e.sy > y_top {
                x_top = x0 + dx * (e.sy - y_top);
                sy0 = e.sy;
            } else {
                x_top = x0;
                sy0 = y_top;
            }
            if e.ey < y_bottom {
                x_bottom = x0 + dx * (e.ey - y_top);
                sy1 = e.ey;
            } else {
                x_bottom = xb;
                sy1 = y_bottom;
            }
            if x_top >= 0.0 && x_bottom >= 0.0 && x_top < lenf && x_bottom < lenf {
                if x_top as i32 == x_bottom as i32 {
                    let x = x_top as i32;
                    let height = (sy1 - sy0) * e.direction;
                    sl[x as usize] += position_trapezoid_area(
                        height,
                        x_top,
                        x as f32 + 1.0,
                        x_bottom,
                        x as f32 + 1.0,
                    );
                    s2[x as usize + 1] += height;
                } else {
                    if x_top > x_bottom {
                        sy0 = y_bottom - (sy0 - y_top);
                        sy1 = y_bottom - (sy1 - y_top);
                        std::mem::swap(&mut sy0, &mut sy1);
                        std::mem::swap(&mut x_bottom, &mut x_top);
                        dx = -dx;
                        dy = -dy;
                        std::mem::swap(&mut x0, &mut xb);
                    }
                    let _ = dx;
                    let x1 = x_top as i32;
                    let x2 = x_bottom as i32;
                    let mut y_crossing = y_top + dy * ((x1 + 1) as f32 - x0);
                    let mut y_final = y_top + dy * (x2 as f32 - x0);
                    if y_crossing > y_bottom {
                        y_crossing = y_bottom;
                    }
                    let sign = e.direction;
                    let mut area = sign * (y_crossing - sy0);
                    sl[x1 as usize] += sized_triangle_area(area, (x1 + 1) as f32 - x_top);
                    if y_final > y_bottom {
                        y_final = y_bottom;
                        dy = (y_final - y_crossing) / (x2 - (x1 + 1)) as f32;
                    }
                    let step = sign * dy * 1.0;
                    for x in (x1 + 1)..x2 {
                        sl[x as usize] += area + step / 2.0;
                        area += step;
                    }
                    sl[x2 as usize] += area
                        + sign
                            * position_trapezoid_area(
                                sy1 - y_final,
                                x2 as f32,
                                x2 as f32 + 1.0,
                                x_bottom,
                                x2 as f32 + 1.0,
                            );
                    s2[x2 as usize + 1] += sign * (sy1 - sy0);
                }
            } else {
                for x in 0..len {
                    let y0 = y_top;
                    let x1 = x as f32;
                    let x2 = (x + 1) as f32;
                    let x3 = xb;
                    let y3 = y_bottom;
                    let y1 = (x as f32 - x0) / dx + y_top;
                    let y2 = ((x + 1) as f32 - x0) / dx + y_top;
                    if x0 < x1 && x3 > x2 {
                        handle_clipped_edge(sl, 0, x, e, x0, y0, x1, y1);
                        handle_clipped_edge(sl, 0, x, e, x1, y1, x2, y2);
                        handle_clipped_edge(sl, 0, x, e, x2, y2, x3, y3);
                    } else if x3 < x1 && x0 > x2 {
                        handle_clipped_edge(sl, 0, x, e, x0, y0, x2, y2);
                        handle_clipped_edge(sl, 0, x, e, x2, y2, x1, y1);
                        handle_clipped_edge(sl, 0, x, e, x1, y1, x3, y3);
                    } else if x0 < x1 && x3 > x1 {
                        handle_clipped_edge(sl, 0, x, e, x0, y0, x1, y1);
                        handle_clipped_edge(sl, 0, x, e, x1, y1, x3, y3);
                    } else if x3 < x1 && x0 > x1 {
                        handle_clipped_edge(sl, 0, x, e, x0, y0, x1, y1);
                        handle_clipped_edge(sl, 0, x, e, x1, y1, x3, y3);
                    } else if x0 < x2 && x3 > x2 {
                        handle_clipped_edge(sl, 0, x, e, x0, y0, x2, y2);
                        handle_clipped_edge(sl, 0, x, e, x2, y2, x3, y3);
                    } else if x3 < x2 && x0 > x2 {
                        handle_clipped_edge(sl, 0, x, e, x0, y0, x2, y2);
                        handle_clipped_edge(sl, 0, x, e, x2, y2, x3, y3);
                    } else {
                        handle_clipped_edge(sl, 0, x, e, x0, y0, x3, y3);
                    }
                }
            }
        }
    }
}

fn rasterize_sorted_edges(r: &mut Bitmap, edges: &[Edge], off_x: i32, off_y: i32) {
    // the active list is a linked list with new edges pushed at the front;
    // keeping it as a Vec in the same order keeps the float sums identical
    let mut active: Vec<Active> = Vec::new();
    let w = r.w as usize;
    let mut sl = vec![0.0f32; w];
    let mut s2 = vec![0.0f32; w + 1];
    let mut y = off_y;
    let mut ei = 0usize;
    let mut j = 0;
    while j < r.h {
        let scan_y_top = y as f32 + 0.0;
        let scan_y_bottom = y as f32 + 1.0;
        sl.iter_mut().for_each(|v| *v = 0.0);
        s2.iter_mut().for_each(|v| *v = 0.0);
        active.retain(|z| z.ey > scan_y_top);
        while edges[ei].y0 <= scan_y_bottom {
            let e = &edges[ei];
            if e.y0 != e.y1 {
                let mut z = new_active(e, off_x, scan_y_top);
                if j == 0 && off_y != 0 && z.ey < scan_y_top {
                    z.ey = scan_y_top;
                }
                active.insert(0, z);
            }
            ei += 1;
        }
        if !active.is_empty() {
            fill_active_edges_new(&mut sl, &mut s2, r.w, &active, scan_y_top);
        }
        let mut sum = 0.0f32;
        let row = r.base + (j * r.stride) as usize;
        for i in 0..w {
            sum += s2[i];
            let mut k = sl[i] + sum;
            k = ((k as f64).abs() * 255.0 + 0.5) as f32;
            let mut m = k as i32;
            if m > 255 {
                m = 255;
            }
            r.pixels[row + i] = m as u8;
        }
        for z in active.iter_mut() {
            z.fx += z.fdx;
        }
        y += 1;
        j += 1;
    }
}

fn sort_edges_ins_sort(p: &mut [Edge]) {
    for i in 1..p.len() {
        let t = p[i];
        let mut j = i;
        while j > 0 {
            if !(t.y0 < p[j - 1].y0) {
                break;
            }
            p[j] = p[j - 1];
            j -= 1;
        }
        if i != j {
            p[j] = t;
        }
    }
}

fn sort_edges_quicksort(mut p: &mut [Edge]) {
    let lt = |a: &Edge, b: &Edge| a.y0 < b.y0;
    while p.len() > 12 {
        let n = p.len();
        let m = n >> 1;
        let c01 = lt(&p[0], &p[m]);
        let c12 = lt(&p[m], &p[n - 1]);
        if c01 != c12 {
            let c = lt(&p[0], &p[n - 1]);
            let z = if c == c12 { 0 } else { n - 1 };
            p.swap(z, m);
        }
        p.swap(0, m);
        let mut i = 1usize;
        let mut j = n - 1;
        loop {
            while lt(&p[i], &p[0]) {
                i += 1;
            }
            while lt(&p[0], &p[j]) {
                j -= 1;
            }
            if i >= j {
                break;
            }
            p.swap(i, j);
            i += 1;
            j -= 1;
        }
        if j < n - i {
            sort_edges_quicksort(&mut p[..j]);
            p = &mut p[i..];
        } else {
            sort_edges_quicksort(&mut p[i..]);
            p = &mut p[..j];
        }
    }
}

#[derive(Clone, Copy)]
struct Point {
    x: f32,
    y: f32,
}

#[allow(clippy::too_many_arguments)]
fn tesselate_curve(
    pts: &mut Vec<Point>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    flat2: f32,
    n: i32,
) {
    let mx = (x0 + 2.0 * x1 + x2) / 4.0;
    let my = (y0 + 2.0 * y1 + y2) / 4.0;
    let dx = (x0 + x2) / 2.0 - mx;
    let dy = (y0 + y2) / 2.0 - my;
    if n > 16 {
        return;
    }
    if dx * dx + dy * dy > flat2 {
        tesselate_curve(
            pts,
            x0,
            y0,
            (x0 + x1) / 2.0,
            (y0 + y1) / 2.0,
            mx,
            my,
            flat2,
            n + 1,
        );
        tesselate_curve(
            pts,
            mx,
            my,
            (x1 + x2) / 2.0,
            (y1 + y2) / 2.0,
            x2,
            y2,
            flat2,
            n + 1,
        );
    } else {
        pts.push(Point { x: x2, y: y2 });
    }
}

#[allow(clippy::too_many_arguments)]
fn tesselate_cubic(
    pts: &mut Vec<Point>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    x3: f32,
    y3: f32,
    flat2: f32,
    n: i32,
) {
    let dx0 = x1 - x0;
    let dy0 = y1 - y0;
    let dx1 = x2 - x1;
    let dy1 = y2 - y1;
    let dx2 = x3 - x2;
    let dy2 = y3 - y2;
    let dx = x3 - x0;
    let dy = y3 - y0;
    let longlen = (((dx0 * dx0 + dy0 * dy0) as f64).sqrt()
        + ((dx1 * dx1 + dy1 * dy1) as f64).sqrt()
        + ((dx2 * dx2 + dy2 * dy2) as f64).sqrt()) as f32;
    let shortlen = ((dx * dx + dy * dy) as f64).sqrt() as f32;
    let flatness_squared = longlen * longlen - shortlen * shortlen;
    if n > 16 {
        return;
    }
    if flatness_squared > flat2 {
        let x01 = (x0 + x1) / 2.0;
        let y01 = (y0 + y1) / 2.0;
        let x12 = (x1 + x2) / 2.0;
        let y12 = (y1 + y2) / 2.0;
        let x23 = (x2 + x3) / 2.0;
        let y23 = (y2 + y3) / 2.0;
        let xa = (x01 + x12) / 2.0;
        let ya = (y01 + y12) / 2.0;
        let xb = (x12 + x23) / 2.0;
        let yb = (y12 + y23) / 2.0;
        let mx = (xa + xb) / 2.0;
        let my = (ya + yb) / 2.0;
        tesselate_cubic(pts, x0, y0, x01, y01, xa, ya, mx, my, flat2, n + 1);
        tesselate_cubic(pts, mx, my, xb, yb, x23, y23, x3, y3, flat2, n + 1);
    } else {
        pts.push(Point { x: x3, y: y3 });
    }
}

fn flatten_curves(v: &[Vertex], flatness: f32) -> (Vec<Point>, Vec<i32>) {
    let flat2 = flatness * flatness;
    let mut pts = Vec::new();
    let mut lens = Vec::new();
    let mut start = 0usize;
    let (mut x, mut y) = (0.0f32, 0.0f32);
    for vi in v {
        match vi.kind {
            V_MOVE => {
                if !lens.is_empty() || start != 0 || !pts.is_empty() {
                    lens.push((pts.len() - start) as i32);
                }
                start = pts.len();
                x = vi.x as f32;
                y = vi.y as f32;
                pts.push(Point { x, y });
            }
            V_LINE => {
                x = vi.x as f32;
                y = vi.y as f32;
                pts.push(Point { x, y });
            }
            V_CURVE => {
                tesselate_curve(
                    &mut pts,
                    x,
                    y,
                    vi.cx as f32,
                    vi.cy as f32,
                    vi.x as f32,
                    vi.y as f32,
                    flat2,
                    0,
                );
                x = vi.x as f32;
                y = vi.y as f32;
            }
            V_CUBIC => {
                tesselate_cubic(
                    &mut pts,
                    x,
                    y,
                    vi.cx as f32,
                    vi.cy as f32,
                    vi.cx1 as f32,
                    vi.cy1 as f32,
                    vi.x as f32,
                    vi.y as f32,
                    flat2,
                    0,
                );
                x = vi.x as f32;
                y = vi.y as f32;
            }
            _ => {}
        }
    }
    if !pts.is_empty() {
        lens.push((pts.len() - start) as i32);
    }
    (pts, lens)
}

#[allow(clippy::too_many_arguments)]
fn rasterize(
    r: &mut Bitmap,
    flatness_px: f32,
    v: &[Vertex],
    sx: f32,
    sy: f32,
    shx: f32,
    shy: f32,
    off_x: i32,
    off_y: i32,
    invert: bool,
) {
    let scale = if sx > sy { sy } else { sx };
    let nmoves = v.iter().filter(|q| q.kind == V_MOVE).count();
    if nmoves == 0 {
        return;
    }
    let (pts, wcount) = flatten_curves(v, flatness_px / scale);
    let y_scale_inv = if invert { -sy } else { sy };
    let total: i32 = wcount.iter().sum();
    let mut e: Vec<Edge> = Vec::with_capacity(total as usize + 1);
    let mut m = 0usize;
    for &wc in &wcount {
        let p = &pts[m..m + wc as usize];
        m += wc as usize;
        let mut j = wc as usize - 1;
        for k in 0..wc as usize {
            let (mut a, mut b) = (k, j);
            if p[j].y != p[k].y {
                let mut ed = Edge::default();
                if if invert {
                    p[j].y > p[k].y
                } else {
                    p[j].y < p[k].y
                } {
                    ed.invert = true;
                    a = j;
                    b = k;
                }
                ed.x0 = p[a].x * sx + shx;
                ed.y0 = (p[a].y * y_scale_inv + shy) * 1.0;
                ed.x1 = p[b].x * sx + shx;
                ed.y1 = (p[b].y * y_scale_inv + shy) * 1.0;
                e.push(ed);
            }
            j = k;
        }
    }
    let n = e.len();
    sort_edges_quicksort(&mut e[..n]);
    sort_edges_ins_sort(&mut e[..n]);
    e.push(Edge {
        y0: (off_y + r.h) as f32 + 1.0,
        ..Default::default()
    });
    rasterize_sorted_edges(r, &e, off_x, off_y);
}
