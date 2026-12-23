//! Unicode bidi for one paragraph.
//! UAX #9: P2/P3, W1-W7, N0-N2, I1/I2 and per-line L1/L2/L4.
//! Explicit directional formatting is intentionally treated as boundary neutral.
use crate::bidi_data::{BRACKETS, CLASSES, MIRRORS};

const L: u8 = 0;
const R: u8 = 1;
const AL: u8 = 2;
const EN: u8 = 3;
const ES: u8 = 4;
const ET: u8 = 5;
const AN: u8 = 6;
const CS: u8 = 7;
const NSM: u8 = 8;
const BN: u8 = 9;
const B: u8 = 10;
const S: u8 = 11;
const WS: u8 = 12;
const ON: u8 = 13;
const LRE: u8 = 14;

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct BidiChar {
    pub cp: u32,
    pub pair: i32,
    pub original: u8,
    pub ty: u8,
    pub level: u8,
}

fn bidi_class(cp: u32) -> u8 {
    let (mut lo, mut hi) = (0usize, CLASSES.len());
    while lo + 1 < hi {
        let m = (lo + hi) / 2;
        if (CLASSES[m] >> 5) <= cp {
            lo = m;
        } else {
            hi = m;
        }
    }
    let t = (CLASSES[lo] & 31) as u8;
    if t >= LRE {
        BN
    } else {
        t
    }
}

/// First-strong classification for layout: -1 neutral, 0 LTR, 1 RTL.
#[allow(dead_code)]
pub(crate) fn strong_direction(cp: u32) -> i32 {
    let t = bidi_class(cp);
    if t == L {
        0
    } else if t == R || t == AL {
        1
    } else {
        -1
    }
}

fn bracket(cp: u32) -> i32 {
    let (mut lo, mut hi) = (0usize, BRACKETS.len());
    while lo < hi {
        let m = (lo + hi) / 2;
        if (BRACKETS[m].0 as u32) < cp {
            lo = m + 1;
        } else {
            hi = m;
        }
    }
    if lo < BRACKETS.len() && BRACKETS[lo].0 as u32 == cp {
        lo as i32
    } else {
        -1
    }
}

fn strong(t: u8) -> u8 {
    if t == EN || t == AN {
        R
    } else {
        t
    }
}
fn neutral(t: u8) -> bool {
    t == B || t == S || t == WS || t == ON
}
fn canonical(cp: u32) -> u32 {
    if cp == 0x232A {
        0x3009
    } else {
        cp
    }
}

/// Set `cp` before calling. base: -1 = first strong (default LTR), otherwise 0/1.
/// Returns the paragraph level.
pub(crate) fn paragraph(c: &mut [BidiChar], base: i32) -> i32 {
    let n = c.len();
    for ch in c.iter_mut() {
        ch.original = bidi_class(ch.cp);
        ch.ty = ch.original;
        ch.pair = -1;
    }
    let mut base = base;
    if base < 0 {
        base = 0;
        for ch in c.iter() {
            let t = ch.ty;
            if t == L || t == R || t == AL {
                base = (t != L) as i32;
                break;
            }
        }
    }
    let sos = if base != 0 { R } else { L };
    // W1-W3: BN does not interrupt context, including Arabic before EN.
    let (mut prev, mut last) = (sos, sos);
    for ch in c.iter_mut() {
        let mut t = ch.ty;
        if t == BN {
            continue;
        }
        if t == NSM {
            t = prev;
        }
        prev = t;
        if t == EN && last == AL {
            t = AN;
        }
        if t == L || t == R || t == AL {
            last = t;
        }
        if t == AL {
            t = R;
        }
        ch.ty = t;
    }
    // W4
    let mut prevp: i32 = -1;
    for i in 0..n {
        let t = c[i].ty;
        if t == BN {
            continue;
        }
        let mut j = i + 1;
        while j < n && c[j].ty == BN {
            j += 1;
        }
        if prevp >= 0
            && j < n
            && c[prevp as usize].ty == c[j].ty
            && ((t == ES && c[j].ty == EN) || (t == CS && (c[j].ty == EN || c[j].ty == AN)))
        {
            c[i].ty = c[j].ty;
        }
        prevp = i as i32;
    }
    // W5
    let mut prev = sos;
    let mut i = 0;
    while i < n {
        if c[i].ty == BN {
            i += 1;
            continue;
        }
        if c[i].ty == ET {
            let mut j = i;
            while j < n && (c[j].ty == ET || c[j].ty == BN) {
                j += 1;
            }
            if prev == EN || (j < n && c[j].ty == EN) {
                for k in i..j {
                    if c[k].ty != BN {
                        c[k].ty = EN;
                    }
                }
            }
            i = j;
        } else {
            prev = c[i].ty;
            i += 1;
        }
    }
    // W6/W7
    let mut last = sos;
    for ch in c.iter_mut() {
        let mut t = ch.ty;
        if t == ES || t == ET || t == CS {
            t = ON;
        }
        if t == EN && last == L {
            t = L;
        }
        if t == L || t == R {
            last = t;
        }
        ch.ty = t;
    }
    // BD16: stack capacity and canonical equivalents are prescribed by UAX #9.
    let mut stack = [0usize; 63];
    let mut top = 0usize;
    let mut i = 0;
    while i < n {
        if c[i].ty == ON {
            let b = bracket(c[i].cp);
            if b >= 0 {
                if BRACKETS[b as usize].2 != 0 {
                    if top == stack.len() {
                        break;
                    }
                    stack[top] = i;
                    top += 1;
                } else {
                    let mut j = top as i32 - 1;
                    while j >= 0 {
                        let open = stack[j as usize];
                        let ob = bracket(c[open].cp);
                        if canonical(BRACKETS[ob as usize].1 as u32) == canonical(c[i].cp) {
                            c[open].pair = i as i32;
                            top = j as usize;
                            break;
                        }
                        j -= 1;
                    }
                }
            }
        }
        i += 1;
    }
    // N0, in opening-bracket order; nested brackets see earlier resolutions.
    for i in 0..n {
        let j = c[i].pair;
        if j < 0 {
            continue;
        }
        let j = j as usize;
        let mut found: i32 = -1;
        for k in i + 1..j {
            let t = strong(c[k].ty);
            if t == sos {
                found = sos as i32;
                break;
            }
            if t == L || t == R {
                found = t as i32;
            }
        }
        if found < 0 {
            continue;
        }
        if found != sos as i32 {
            found = sos as i32;
            let mut k = i as i32 - 1;
            while k >= 0 {
                let t = strong(c[k as usize].ty);
                if t == L || t == R {
                    found = t as i32;
                    break;
                }
                k -= 1;
            }
        }
        c[i].ty = found as u8;
        c[j].ty = found as u8;
        let mut k = i + 1;
        while k < n && (c[k].original == NSM || c[k].original == BN) {
            if c[k].original == NSM {
                c[k].ty = found as u8;
            }
            k += 1;
        }
        let mut k = j + 1;
        while k < n && (c[k].original == NSM || c[k].original == BN) {
            if c[k].original == NSM {
                c[k].ty = found as u8;
            }
            k += 1;
        }
    }
    // N1/N2
    let mut prev = sos;
    let mut i = 0;
    while i < n {
        if c[i].ty == BN {
            i += 1;
            continue;
        }
        if neutral(c[i].ty) {
            let mut j = i;
            while j < n && (neutral(c[j].ty) || c[j].ty == BN) {
                j += 1;
            }
            let after = if j < n { strong(c[j].ty) } else { sos };
            let resolved = if prev == after { prev } else { sos };
            for k in i..j {
                if c[k].ty != BN {
                    c[k].ty = resolved;
                }
            }
            i = j;
        } else {
            prev = strong(c[i].ty);
            i += 1;
        }
    }
    // I1/I2. Retained BN follows its preceding level for shaping.
    let mut prev = base as u8;
    for ch in c.iter_mut() {
        let t = ch.ty;
        ch.level = if t == BN {
            prev
        } else {
            let add = if base != 0 {
                (t != R) as i32
            } else if t == R {
                1
            } else if t == EN || t == AN {
                2
            } else {
                0
            };
            (base + add) as u8
        };
        prev = ch.level;
    }
    base
}

/// L1/L2 for chars[start..start+n], preserving paragraph levels. `order` receives
/// absolute paragraph indices, including BN (joiners must survive until shaping).
pub(crate) fn line(
    c: &[BidiChar],
    start: usize,
    n: usize,
    base: i32,
    order: &mut [usize],
    levels: &mut [u8],
) {
    let mut max = base as u8;
    for i in 0..n {
        order[i] = start + i;
        levels[i] = c[start + i].level;
    }
    // L1 uses original classes, including retained BN in reset sequences.
    for i in 0..=n {
        if i == n || c[start + i].original == B || c[start + i].original == S {
            if i < n {
                levels[i] = base as u8;
            }
            let mut j = i as i32 - 1;
            while j >= 0
                && (c[start + j as usize].original == WS || c[start + j as usize].original == BN)
            {
                levels[j as usize] = base as u8;
                j -= 1;
            }
        }
    }
    for i in 0..n {
        if levels[i] > max {
            max = levels[i];
        }
    }
    // L2
    let mut k = max;
    while k >= 1 {
        let mut i = 0;
        while i < n {
            if levels[order[i] - start] < k {
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < n && levels[order[j] - start] >= k {
                j += 1;
            }
            let end = j;
            let mut jj = j as i32 - 1;
            while (i as i32) < jj {
                order.swap(i, jj as usize);
                i += 1;
                jj -= 1;
            }
            i = end;
        }
        k -= 1;
    }
}

/// L4 character substitution; an RTL-aware shaper can mirror glyphs instead.
pub(crate) fn mirror(cp: u32, level: i32) -> u32 {
    if level & 1 == 0 {
        return cp;
    }
    let (mut lo, mut hi) = (0usize, MIRRORS.len());
    while lo < hi {
        let m = (lo + hi) / 2;
        if (MIRRORS[m][0] as u32) < cp {
            lo = m + 1;
        } else {
            hi = m;
        }
    }
    if lo < MIRRORS.len() && MIRRORS[lo][0] as u32 == cp {
        MIRRORS[lo][1] as u32
    } else {
        cp
    }
}
