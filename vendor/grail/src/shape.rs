//! Small horizontal OpenType interpreter for the optional Arabic text path
//!. Font units in, font units out.
//! Fonts must be trusted: offsets are bounds checked, but lookups are not validated.
use crate::joining_data::{COMBINING, COMPOSITIONS, JOINING};

const fn tag(a: u8, b: u8, c: u8, d: u8) -> u32 {
    (a as u32) << 24 | (b as u32) << 16 | (c as u32) << 8 | d as u32
}
pub(crate) const TAG_ARAB: u32 = tag(b'a', b'r', b'a', b'b');
pub(crate) const TAG_HEBR: u32 = tag(b'h', b'e', b'b', b'r');
pub(crate) const TAG_LATN: u32 = tag(b'l', b'a', b't', b'n');

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct ShapeGlyph {
    pub codepoint: u32,
    pub id: i32,
    pub cluster: i32,
    pub advance: i32,
    pub x: i32,
    pub y: i32,
    pub form: i32,
    pub ligature: i32,
    pub component: i32,
}

/// Table offsets into the font bytes (which the caller keeps and passes in).
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct ShapeFont {
    pub gsub: u32,
    pub gpos: u32,
    pub gdef: u32,
    pub cmap: u32,
    pub hmtx: u32,
    pub metrics: i32,
}

fn u16(d: &[u8], p: u32) -> u32 {
    let (p, size) = (p as usize, d.len());
    if p <= size && size - p >= 2 {
        d[p] as u32 * 256 + d[p + 1] as u32
    } else {
        0
    }
}
fn s16(d: &[u8], p: u32) -> i32 {
    u16(d, p) as u16 as i16 as i32
}
fn u32_(d: &[u8], p: u32) -> u32 {
    let (pp, size) = (p as usize, d.len());
    if pp <= size && size - pp >= 4 {
        (u16(d, p) * 65536).wrapping_add(u16(d, p.wrapping_add(2)))
    } else {
        0
    }
}
fn rel(d: &[u8], p: u32, delta: u32) -> u32 {
    let size = d.len() as u32;
    if p != 0 && delta != 0 && delta < size && p < size - delta {
        p + delta
    } else {
        0
    }
}
fn table(d: &[u8], sfnt: u32, t: u32) -> u32 {
    let n = u16(d, sfnt.wrapping_add(4));
    for i in 0..n {
        let p = sfnt.wrapping_add(12).wrapping_add(16 * i);
        if u32_(d, p) == t {
            let o = u32_(d, p.wrapping_add(8));
            let len = u32_(d, p.wrapping_add(12));
            let size = d.len() as u32;
            return if o != 0 && o <= size && len <= size - o {
                o
            } else {
                0
            };
        }
    }
    0
}

/// Offset of the first font in the file (TrueType collections start elsewhere).
pub(crate) fn font_offset(d: &[u8]) -> i32 {
    if d.len() >= 16 && &d[0..4] == b"ttcf" {
        u32_(d, 12) as i32
    } else {
        0
    }
}

/// Returns the font tables and whether the font is usable for shaping.
pub(crate) fn shape_font_init(d: &[u8], offset: i32) -> (ShapeFont, bool) {
    let mut f = ShapeFont::default();
    if d.len() > i32::MAX as usize || offset < 0 || offset as usize + 12 > d.len() {
        return (f, false);
    }
    let off = offset as u32;
    f.gsub = table(d, off, tag(b'G', b'S', b'U', b'B'));
    f.gpos = table(d, off, tag(b'G', b'P', b'O', b'S'));
    f.gdef = table(d, off, tag(b'G', b'D', b'E', b'F'));
    f.hmtx = table(d, off, tag(b'h', b'm', b't', b'x'));
    let hhea = table(d, off, tag(b'h', b'h', b'e', b'a'));
    f.metrics = if hhea != 0 {
        u16(d, hhea + 34) as i32
    } else {
        0
    };
    let cmap = table(d, off, tag(b'c', b'm', b'a', b'p'));
    let mut best = 0;
    let mut i = 0;
    while cmap != 0 && i < u16(d, cmap + 2) {
        let p = cmap + 4 + 8 * i;
        let sub = rel(d, cmap, u32_(d, p + 4));
        let platform = u16(d, p);
        let enc = u16(d, p + 2);
        let format = u16(d, sub);
        let rank = if format == 12 {
            2
        } else if format == 4 {
            1
        } else {
            0
        };
        if (platform == 0 || (platform == 3 && (enc == 1 || enc == 10))) && rank > best {
            f.cmap = sub;
            best = rank;
        }
        i += 1;
    }
    let ok = f.cmap != 0 && f.metrics != 0 && f.hmtx != 0;
    (f, ok)
}

pub(crate) fn shape_map(d: &[u8], f: &ShapeFont, cp: u32) -> i32 {
    let p = f.cmap;
    if u16(d, p) == 12 {
        let (mut lo, mut hi) = (0u32, u32_(d, p + 12));
        while lo < hi {
            let m = lo + (hi - lo) / 2;
            let r = p.wrapping_add(16).wrapping_add(12u32.wrapping_mul(m));
            if cp < u32_(d, r) {
                hi = m;
            } else if cp > u32_(d, r.wrapping_add(4)) {
                lo = m + 1;
            } else {
                return u32_(d, r.wrapping_add(8))
                    .wrapping_add(cp)
                    .wrapping_sub(u32_(d, r)) as i32;
            }
        }
    } else if cp <= 65535 {
        let n = u16(d, p + 6) / 2;
        for i in 0..n {
            let e = p + 14 + 2 * i;
            let s = e + 2 * n + 2;
            let dl = s + 2 * n;
            let r = dl + 2 * n;
            if cp > u16(d, e) {
                continue;
            }
            if cp < u16(d, s) {
                return 0;
            }
            let mut g = u16(d, r);
            if g != 0 {
                g = u16(d, r + g + 2 * (cp - u16(d, s)));
                if g == 0 {
                    return 0;
                }
            } else {
                g = cp;
            }
            return ((g as i32 + s16(d, dl)) & 65535) as i32;
        }
    }
    0
}

fn coverage(d: &[u8], p: u32, glyph: i32) -> i32 {
    if p == 0 {
        return -1;
    }
    let (mut lo, mut hi, fmt) = (0u32, u16(d, p + 2), u16(d, p));
    while lo < hi {
        let m = lo + (hi - lo) / 2;
        let r = p + 4 + (if fmt == 1 { 2 } else { 6 }) * m;
        let first = u16(d, r);
        let last = if fmt == 1 { first } else { u16(d, r + 2) };
        let g = glyph as u32;
        if g < first {
            hi = m;
        } else if g > last {
            lo = m + 1;
        } else {
            return if fmt == 1 {
                m as i32
            } else {
                (u16(d, r + 4) as i32)
                    .wrapping_add(glyph)
                    .wrapping_sub(first as i32)
            };
        }
    }
    -1
}

fn klass(d: &[u8], p: u32, glyph: i32) -> i32 {
    if p == 0 {
        return 0;
    }
    if u16(d, p) == 1 {
        let i = glyph.wrapping_sub(u16(d, p + 2) as i32);
        return if i >= 0 && i < u16(d, p + 4) as i32 {
            u16(d, p + 6 + 2 * i as u32) as i32
        } else {
            0
        };
    }
    let (mut lo, mut hi) = (0u32, u16(d, p + 2));
    while lo < hi {
        let m = lo + (hi - lo) / 2;
        let r = p + 4 + 6 * m;
        if glyph < u16(d, r) as i32 {
            hi = m;
        } else if glyph > u16(d, r + 2) as i32 {
            lo = m + 1;
        } else {
            return u16(d, r + 4) as i32;
        }
    }
    0
}

struct Sh<'a, 'b> {
    d: &'a [u8],
    f: ShapeFont,
    g: &'b mut [ShapeGlyph],
    n: i32,
    cap: i32,
    rtl: bool,
    position: bool,
    failed: bool,
    operations: i32,
    layout: u32,
    list: u32,
}

fn value_size(format: u32) -> u32 {
    2 * format.count_ones()
}

impl<'a, 'b> Sh<'a, 'b> {
    fn glyph_class(&self, i: i32) -> i32 {
        let p = self.f.gdef;
        if p != 0 {
            klass(
                self.d,
                rel(self.d, p, u16(self.d, p + 4)),
                self.g[i as usize].id,
            )
        } else {
            0
        }
    }

    fn ignored(&self, i: i32, flags: u32, lookup: u32) -> bool {
        let d = self.d;
        let cl = self.glyph_class(i);
        if (cl == 1 && flags & 2 != 0) || (cl == 2 && flags & 4 != 0) || (cl == 3 && flags & 8 != 0)
        {
            return true;
        }
        if cl == 3 && self.f.gdef != 0 {
            let p = self.f.gdef;
            if flags & 16 != 0 {
                let sets = rel(d, p, u16(d, p + 12));
                let index = u16(d, lookup + 6 + 2 * u16(d, lookup + 4));
                if index >= u16(d, sets + 2)
                    || coverage(
                        d,
                        rel(d, sets, u32_(d, sets + 4 + 4 * index)),
                        self.g[i as usize].id,
                    ) < 0
                {
                    return true;
                }
            } else if (flags >> 8) != 0
                && klass(d, rel(d, p, u16(d, p + 10)), self.g[i as usize].id) != (flags >> 8) as i32
            {
                return true;
            }
        }
        false
    }

    fn next(&self, mut i: i32, step: i32, flags: u32, lookup: u32) -> i32 {
        loop {
            i += step;
            if !(i >= 0 && i < self.n && self.ignored(i, flags, lookup)) {
                break;
            }
        }
        i
    }

    #[allow(clippy::too_many_arguments)]
    fn matches(
        &self,
        values: u32,
        count: i32,
        at: &mut i32,
        step: i32,
        mode: i32,
        classes: u32,
        flags: u32,
        lookup: u32,
    ) -> bool {
        let d = self.d;
        for k in 0..count {
            let j = self.next(*at, step, flags, lookup);
            if j < 0 || j >= self.n {
                return false;
            }
            let value = u16(d, values + 2 * k as u32) as i32;
            let g = self.g[j as usize].id;
            let bad = if mode == 0 {
                g != value
            } else if mode == 1 {
                klass(d, classes, g) != value
            } else {
                coverage(d, rel(d, classes, value as u32), g) < 0
            };
            if bad {
                return false;
            }
            *at = j;
        }
        true
    }

    /// Context formats share the same sequence-lookup records after matching.
    fn context(
        &mut self,
        p: u32,
        i: i32,
        chained: bool,
        flags: u32,
        lookup: u32,
        depth: i32,
    ) -> i32 {
        let d = self.d;
        let fmt = u16(d, p);
        let mut rules = 1u32;
        let mut set = 0u32;
        let mut classes = [0u32; 3];
        let mode = if fmt == 3 {
            2
        } else if fmt == 2 {
            1
        } else {
            0
        };
        if fmt != 3 {
            let mut cov = coverage(d, rel(d, p, u16(d, p + 2)), self.g[i as usize].id);
            if cov < 0 {
                return 0;
            }
            let mut q = p + 4;
            if fmt == 2 {
                for k in 0..(if chained { 3 } else { 1 }) {
                    classes[k] = rel(d, p, u16(d, q));
                    q += 2;
                }
                cov = klass(
                    d,
                    classes[if chained { 1 } else { 0 }],
                    self.g[i as usize].id,
                );
            }
            let n = u16(d, q);
            if cov >= n as i32 {
                return 0;
            }
            set = rel(d, p, u16(d, q + 2 + 2 * cov as u32));
            if set == 0 {
                return 0;
            }
            rules = u16(d, set);
        }
        for r in 0..rules {
            let mut q = if fmt == 3 {
                p + 2
            } else {
                rel(d, set, u16(d, set + 2 + 2 * r))
            };
            let mut at: i32;
            let mut n: i32;
            let mut positions = [0i32; 256];
            let mut records = 0u32;
            if chained {
                n = u16(d, q) as i32;
                q += 2;
                at = i;
                if !self.matches(
                    q,
                    n,
                    &mut at,
                    -1,
                    mode,
                    if fmt == 3 { p } else { classes[0] },
                    flags,
                    lookup,
                ) {
                    continue;
                }
                q += 2 * n as u32;
                n = u16(d, q) as i32;
                q += 2;
            } else {
                n = u16(d, q) as i32;
                q += 2;
            }
            if n < 1 || n > 256 {
                continue;
            }
            if !chained {
                records = u16(d, q);
                q += 2;
            }
            if fmt == 3 {
                if coverage(d, rel(d, p, u16(d, q)), self.g[i as usize].id) < 0 {
                    continue;
                }
                q += 2;
            }
            positions[0] = i;
            at = i;
            let mut ok = true;
            for k in 1..n {
                if !self.matches(
                    q,
                    1,
                    &mut at,
                    1,
                    mode,
                    if fmt == 3 {
                        p
                    } else {
                        classes[if chained { 1 } else { 0 }]
                    },
                    flags,
                    lookup,
                ) {
                    ok = false;
                    break;
                }
                positions[k as usize] = at;
                q += 2;
            }
            if !ok {
                continue;
            }
            if chained {
                let ahead = u16(d, q) as i32;
                q += 2;
                if !self.matches(
                    q,
                    ahead,
                    &mut at,
                    1,
                    mode,
                    if fmt == 3 { p } else { classes[2] },
                    flags,
                    lookup,
                ) {
                    continue;
                }
                q += 2 * ahead as u32;
                records = u16(d, q);
                q += 2;
            }
            for k in 0..records {
                let seq = u16(d, q + 4 * k);
                let li = u16(d, q + 4 * k + 2);
                if seq >= n as u32 {
                    continue;
                }
                let before = self.n;
                let pos = positions[seq as usize];
                self.apply(li, pos, depth + 1);
                let delta = self.n - before;
                for j in seq as i32 + 1..n {
                    positions[j as usize] += delta;
                }
            }
            return 1;
        }
        0
    }

    fn value(&mut self, i: i32, mut p: u32, fmt: u32) {
        for k in 0..8u32 {
            if fmt & (1 << k) != 0 {
                if k < 3 {
                    let v = s16(self.d, p);
                    let g = &mut self.g[i as usize];
                    match k {
                        0 => g.x = g.x.wrapping_add(v),
                        1 => g.y = g.y.wrapping_add(v),
                        _ => g.advance = g.advance.wrapping_add(v),
                    }
                }
                p += 2;
            }
        }
    }

    fn anchor(&self, p: u32) -> Option<(i32, i32)> {
        if p == 0 {
            return None;
        }
        Some((s16(self.d, p + 2), s16(self.d, p + 4)))
    }

    fn subtable(&mut self, p: u32, ty: u32, i: i32, flags: u32, lookup: u32, depth: i32) -> i32 {
        let d = self.d;
        if depth > 12 || p == 0 {
            return 0;
        }
        let fmt = u16(d, p);
        if (!self.position && ty == 7) || (self.position && ty == 9) {
            if fmt != 1 {
                return 0;
            }
            return self.subtable(
                rel(d, p, u32_(d, p + 4)),
                u16(d, p + 2),
                i,
                flags,
                lookup,
                depth + 1,
            );
        }
        if (!self.position && (ty == 5 || ty == 6)) || (self.position && (ty == 7 || ty == 8)) {
            let chained = ty == if self.position { 8 } else { 6 };
            return self.context(p, i, chained, flags, lookup, depth);
        }
        let ci = coverage(d, rel(d, p, u16(d, p + 2)), self.g[i as usize].id);
        if ci < 0 {
            return 0;
        }
        let iu = i as usize;
        if !self.position {
            if ty == 1 {
                if fmt == 1 {
                    self.g[iu].id = self.g[iu].id.wrapping_add(s16(d, p + 4)) & 65535;
                } else if fmt == 2 && ci < u16(d, p + 4) as i32 {
                    self.g[iu].id = u16(d, p + 6 + 2 * ci as u32) as i32;
                }
                return 1;
            }
            if ty == 2 || ty == 3 {
                if fmt != 1 || ci >= u16(d, p + 4) as i32 {
                    return 0;
                }
                let q = rel(d, p, u16(d, p + 6 + 2 * ci as u32));
                let n = u16(d, q) as i32;
                if ty == 3 {
                    if n != 0 {
                        self.g[iu].id = u16(d, q + 2) as i32;
                    }
                    return (n != 0) as i32;
                }
                if n > self.cap - self.n + 1 {
                    self.failed = true;
                    return 0;
                }
                let total = self.n as usize;
                self.g.copy_within(iu + 1..total, iu + n as usize);
                let old = self.g[iu];
                for k in 0..n {
                    self.g[iu + k as usize] = old;
                    self.g[iu + k as usize].id = u16(d, q + 2 + 2 * k as u32) as i32;
                }
                self.n += n - 1;
                return if n != 0 { n } else { 1 };
            }
            if ty == 4 && fmt == 1 && ci < u16(d, p + 4) as i32 {
                let set = rel(d, p, u16(d, p + 6 + 2 * ci as u32));
                for k in 0..u16(d, set) {
                    let q = rel(d, set, u16(d, set + 2 + 2 * k));
                    let n = u16(d, q + 2) as i32;
                    let mut positions = [0i32; 256];
                    positions[0] = i;
                    if n < 1 || n > 256 {
                        continue;
                    }
                    let mut ok = true;
                    let mut at = i;
                    for j in 1..n {
                        at = self.next(at, 1, flags, lookup);
                        if at >= self.n
                            || self.g[at as usize].id != u16(d, q + 2 + 2 * j as u32) as i32
                            || self.g[at as usize].form != self.g[iu].form
                        {
                            ok = false;
                            break;
                        }
                        positions[j as usize] = at;
                    }
                    if !ok {
                        continue;
                    }
                    self.g[iu].id = u16(d, q) as i32;
                    self.g[iu].ligature = n;
                    for j in (1..n).rev() {
                        let atj = positions[j as usize];
                        for a in positions[j as usize - 1] + 1..atj {
                            self.g[a as usize].component = j;
                        }
                        let total = self.n as usize;
                        self.g.copy_within(atj as usize + 1..total, atj as usize);
                        self.n -= 1;
                    }
                    return 1;
                }
            }
            return 0;
        }
        if ty == 1 {
            let vf = u16(d, p + 4);
            let mut q = p + 6;
            if fmt == 2 {
                q = q.wrapping_add(2u32.wrapping_add((ci as u32).wrapping_mul(value_size(vf))));
            }
            self.value(i, q, vf);
            return 1;
        }
        if ty == 2 {
            let v1 = u16(d, p + 4);
            let v2 = u16(d, p + 6);
            let j = self.next(i, 1, flags, lookup);
            if j >= self.n {
                return 0;
            }
            let mut q = 0u32;
            if fmt == 1 && ci < u16(d, p + 8) as i32 {
                let set = rel(d, p, u16(d, p + 10 + 2 * ci as u32));
                let sz = 2 + value_size(v1) + value_size(v2);
                for k in 0..u16(d, set) {
                    let r = set + 2 + k * sz;
                    if self.g[j as usize].id == u16(d, r) as i32 {
                        q = r + 2;
                        break;
                    }
                }
            } else if fmt == 2 {
                let c1 = klass(d, rel(d, p, u16(d, p + 8)), self.g[iu].id);
                let c2 = klass(d, rel(d, p, u16(d, p + 10)), self.g[j as usize].id);
                if c1 < u16(d, p + 12) as i32 && c2 < u16(d, p + 14) as i32 {
                    q = p.wrapping_add(16).wrapping_add(
                        ((c1 as u32)
                            .wrapping_mul(u16(d, p + 14))
                            .wrapping_add(c2 as u32))
                        .wrapping_mul(value_size(v1) + value_size(v2)),
                    );
                }
            }
            if q == 0 {
                return 0;
            }
            self.value(i, q, v1);
            self.value(j, q + value_size(v1), v2);
            return if v2 != 0 { 2 } else { 1 };
        }
        if (ty == 4 || ty == 5 || ty == 6) && fmt == 1 {
            let mut j = i - 1;
            if ty == 6 {
                while j >= 0 && self.ignored(j, flags, lookup) {
                    j -= 1;
                }
                if j >= 0 && self.glyph_class(j) != 3 {
                    return 0;
                }
            } else {
                while j >= 0 && self.glyph_class(j) == 3 {
                    j -= 1;
                }
            }
            if j < 0 {
                return 0;
            }
            let bi = coverage(d, rel(d, p, u16(d, p + 4)), self.g[j as usize].id);
            let marks = rel(d, p, u16(d, p + 8));
            let bases = rel(d, p, u16(d, p + 10));
            let classes = u16(d, p + 6);
            let mc = u16(d, marks + 2 + 4 * ci as u32);
            if bi < 0 || ci >= u16(d, marks) as i32 || mc >= classes || bi >= u16(d, bases) as i32 {
                return 0;
            }
            let a;
            if ty == 5 {
                let attach = rel(d, bases, u16(d, bases + 2 + 2 * bi as u32));
                let n = u16(d, attach) as i32;
                let component = if self.g[iu].component != 0 {
                    self.g[iu].component - 1
                } else {
                    n - 1
                };
                if component < 0 || component >= n {
                    return 0;
                }
                a = rel(
                    d,
                    attach,
                    u16(d, attach + 2 + 2 * (component as u32 * classes + mc)),
                );
            } else {
                a = rel(d, bases, u16(d, bases + 2 + 2 * (bi as u32 * classes + mc)));
            }
            let Some((mx, my)) = self.anchor(rel(d, marks, u16(d, marks + 4 + 4 * ci as u32)))
            else {
                return 0;
            };
            let Some((bx, by)) = self.anchor(a) else {
                return 0;
            };
            let mut distance = 0i32;
            for k in j..i {
                distance = distance.wrapping_add(self.g[k as usize].advance);
            }
            let ju = j as usize;
            self.g[iu].x =
                self.g[ju]
                    .x
                    .wrapping_add(bx)
                    .wrapping_sub(mx)
                    .wrapping_add(if self.rtl {
                        self.g[iu].advance
                    } else {
                        distance.wrapping_neg()
                    });
            self.g[iu].y = self.g[ju].y.wrapping_add(by).wrapping_sub(my);
            return 1;
        }
        0
    }

    fn apply(&mut self, index: u32, i: i32, depth: i32) -> i32 {
        let d = self.d;
        if depth > 12 || i < 0 || i >= self.n || index >= u16(d, self.list) {
            return 0;
        }
        self.operations += 1;
        if self.operations > 1000000 {
            self.failed = true;
            return 0;
        }
        let p = rel(d, self.list, u16(d, self.list + 2 + 2 * index));
        let flags = u16(d, p + 2);
        if p == 0 || self.ignored(i, flags, p) {
            return 0;
        }
        for j in 0..u16(d, p + 4) {
            let n = self.subtable(
                rel(d, p, u16(d, p + 6 + 2 * j)),
                u16(d, p),
                i,
                flags,
                p,
                depth,
            );
            if n != 0 {
                return n;
            }
        }
        0
    }

    fn feature(&mut self, lang: u32, t: u32, form: i32) {
        let d = self.d;
        let features = rel(d, self.layout, u16(d, self.layout + 6));
        if lang == 0 {
            return;
        }
        for k in 0..u16(d, lang + 4) {
            let index = u16(d, lang + 6 + 2 * k);
            if index >= u16(d, features) {
                continue;
            }
            let r = features + 2 + 6 * index;
            if u32_(d, r) != t {
                continue;
            }
            let p = rel(d, features, u16(d, r + 4));
            for l in 0..u16(d, p + 2) {
                let lookup = u16(d, p + 4 + 2 * l);
                let mut i = 0;
                while i < self.n {
                    if form < 0 || self.g[i as usize].form == form {
                        let n = self.apply(lookup, i, 0);
                        i += if n > 0 { n } else { 1 };
                    } else {
                        i += 1;
                    }
                }
            }
        }
    }
}

fn language(d: &[u8], layout: u32, script: u32) -> u32 {
    let list = rel(d, layout, u16(d, layout + 4));
    let (mut found, mut default_script) = (0u32, 0u32);
    for k in 0..u16(d, list) {
        let r = list + 2 + 6 * k;
        let t = u32_(d, r);
        if t == script {
            found = rel(d, list, u16(d, r + 4));
        }
        if t == tag(b'D', b'F', b'L', b'T') {
            default_script = rel(d, list, u16(d, r + 4));
        }
    }
    if found == 0 {
        found = default_script;
    }
    if found != 0 {
        rel(d, found, u16(d, found))
    } else {
        0
    }
}

fn combining(cp: u32) -> i32 {
    let (mut lo, mut hi) = (0i32, COMBINING.len() as i32);
    while lo < hi {
        let m = lo + (hi - lo) / 2;
        let e = COMBINING[m as usize];
        if cp < e.0 as u32 {
            hi = m;
        } else if cp > e.0 as u32 {
            lo = m + 1;
        } else {
            return e.1 as i32;
        }
    }
    0
}

/// Unicode TR53 modifier combining marks, reordered closest to the base.
fn modifier(cp: u32) -> bool {
    matches!(
        cp,
        0x654
            | 0x655
            | 0x658
            | 0x6dc
            | 0x6e3
            | 0x6e7
            | 0x6e8
            | 0x8ca
            | 0x8cb
            | 0x8cd
            | 0x8ce
            | 0x8cf
            | 0x8d3
            | 0x8f3
    )
}

/// Canonical order, then compose only when the font has the composed glyph.
fn normalize(d: &[u8], f: &ShapeFont, g: &mut [ShapeGlyph], mut n: i32, arabic: bool) -> i32 {
    for i in 0..n as usize {
        let c = combining(g[i].codepoint);
        g[i].form = if arabic {
            if c == 33 {
                27
            } else if c >= 27 && c < 33 {
                c + 1
            } else {
                c
            }
        } else {
            c
        };
    }
    for i in 1..n as usize {
        let c = g[i].form;
        let mut j = i;
        while c != 0 && j > 0 && g[j - 1].form > c {
            g.swap(j, j - 1);
            j -= 1;
        }
    }
    if arabic {
        let mut start = 0usize;
        while start < n as usize {
            if g[start].form == 0 {
                start += 1;
                continue;
            }
            let mut end = start + 1;
            while end < n as usize && g[end].form != 0 {
                end += 1;
            }
            let mut front = start;
            let mut c = 220;
            while c <= 230 {
                let mut at = front;
                while at < end && g[at].form < c {
                    at += 1;
                }
                let mut last = at;
                while last < end && g[last].form == c && modifier(g[last].codepoint) {
                    last += 1;
                }
                for k in at..last {
                    let mut t = g[k];
                    t.form = if c == 220 { 25 } else { 26 };
                    g.copy_within(front..k, front + 1);
                    g[front] = t;
                    front += 1;
                }
                c += 10;
            }
            start = end;
        }
    }
    let mut base: i32 = -1;
    let mut last = 0;
    let mut i: i32 = 0;
    while i < n {
        let c = g[i as usize].form;
        let mut composed = false;
        if base >= 0 && c != 0 && (last < c || last == 0) {
            for e in COMPOSITIONS.iter() {
                if g[base as usize].codepoint == e.1 as u32
                    && g[i as usize].codepoint == e.2 as u32
                    && shape_map(d, f, e.0 as u32) != 0
                {
                    g[base as usize].codepoint = e.0 as u32;
                    g.copy_within(i as usize + 1..n as usize, i as usize);
                    n -= 1;
                    i -= 1;
                    composed = true;
                    break;
                }
            }
        }
        if composed {
            i += 1;
            continue;
        }
        if c == 0 {
            base = i;
        }
        last = c;
        i += 1;
    }
    n
}

fn joining(cp: u32) -> i32 {
    let (mut lo, mut hi) = (0i32, JOINING.len() as i32);
    while lo < hi {
        let m = lo + (hi - lo) / 2;
        let e = JOINING[m as usize];
        if cp < e.0 {
            hi = m;
        } else if cp > e.0 + e.1 as u32 {
            lo = m + 1;
        } else {
            return e.2 as i32;
        }
    }
    0
}

/// Shapes one font/script/direction run. `g[..count]` holds the input (codepoint and
/// cluster set); `g.len()` is the capacity. Returns the glyph count, or -1 on failure.
pub(crate) fn shape(
    d: &[u8],
    f: &ShapeFont,
    g: &mut [ShapeGlyph],
    count: i32,
    script: u32,
    rtl: bool,
    tabular: bool,
) -> i32 {
    let capacity = g.len() as i32;
    if count < 0 || count > capacity || f.cmap == 0 {
        return -1;
    }
    let count = normalize(d, f, g, count, script == TAG_ARAB);
    let mut s = Sh {
        d,
        f: *f,
        g,
        n: count,
        cap: capacity,
        rtl,
        position: false,
        failed: false,
        operations: 0,
        layout: 0,
        list: 0,
    };
    let mut prev: i32 = -1;
    let mut prev_type = 0;
    for i in 0..count as usize {
        s.g[i].id = shape_map(d, f, s.g[i].codepoint);
        s.g[i].x = 0;
        s.g[i].y = 0;
        s.g[i].form = -1;
        s.g[i].ligature = 0;
        s.g[i].component = 0;
        let jt = joining(s.g[i].codepoint);
        if script == TAG_ARAB && jt != 4 {
            if jt != 0 {
                s.g[i].form = 0;
            }
            if prev >= 0 && (prev_type & 1) != 0 && (jt & 2) != 0 {
                let pg = &mut s.g[prev as usize];
                pg.form = if pg.form == 1 { 2 } else { 3 };
                s.g[i].form = 1;
            }
            prev = i as i32;
            prev_type = jt;
        }
    }
    const TAGS: [u32; 15] = [
        tag(b'r', b't', b'l', b'a'),
        tag(b'r', b't', b'l', b'm'),
        tag(b's', b't', b'c', b'h'),
        tag(b'c', b'c', b'm', b'p'),
        tag(b'l', b'o', b'c', b'l'),
        tag(b'i', b's', b'o', b'l'),
        tag(b'f', b'i', b'n', b'a'),
        tag(b'm', b'e', b'd', b'i'),
        tag(b'i', b'n', b'i', b't'),
        tag(b'r', b'l', b'i', b'g'),
        tag(b'c', b'a', b'l', b't'),
        tag(b'r', b'c', b'l', b't'),
        tag(b'l', b'i', b'g', b'a'),
        tag(b'c', b'l', b'i', b'g'),
        tag(b'm', b's', b'e', b't'),
    ];
    s.layout = f.gsub;
    s.list = rel(d, s.layout, u16(d, s.layout + 8));
    let mut lang = language(d, s.layout, script);
    for k in 0..TAGS.len() {
        if k < 2 && !rtl {
            continue;
        }
        if k == 9 {
            for i in 0..s.n as usize {
                s.g[i].form = -1;
            }
        }
        s.feature(
            lang,
            TAGS[k],
            if (5..=8).contains(&k) {
                k as i32 - 5
            } else {
                -1
            },
        );
    }
    if tabular {
        s.feature(lang, tag(b't', b'n', b'u', b'm'), -1);
    }
    for i in 0..s.n {
        let glyph = s.g[i as usize].id;
        let m = if glyph < f.metrics {
            glyph
        } else {
            f.metrics - 1
        };
        s.g[i as usize].advance = u16(d, f.hmtx.wrapping_add((4i32.wrapping_mul(m)) as u32)) as i32;
        if s.glyph_class(i) == 3 {
            s.g[i as usize].advance = 0;
        }
    }
    s.position = true;
    s.layout = f.gpos;
    s.list = rel(d, s.layout, u16(d, s.layout + 8));
    lang = language(d, s.layout, script);
    const POS: [u32; 5] = [
        tag(b'c', b'u', b'r', b's'),
        tag(b'k', b'e', b'r', b'n'),
        tag(b'm', b'a', b'r', b'k'),
        tag(b'm', b'k', b'm', b'k'),
        tag(b'd', b'i', b's', b't'),
    ];
    for k in 0..5 {
        s.feature(lang, POS[k], -1);
    }
    for i in 0..s.n as usize {
        let cp = s.g[i].codepoint;
        if (0x200b..=0x200f).contains(&cp)
            || (0x202a..=0x202e).contains(&cp)
            || (0x2066..=0x2069).contains(&cp)
        {
            s.g[i].id = shape_map(d, f, b' ' as u32);
            s.g[i].advance = 0;
            s.g[i].x = 0;
            s.g[i].y = 0;
        }
    }
    if rtl {
        let n = s.n as usize;
        s.g[..n].reverse();
    }
    if s.failed {
        -1
    } else {
        s.n
    }
}
