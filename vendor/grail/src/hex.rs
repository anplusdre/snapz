//! Hex viewer: offsets, bytes in hex and as ASCII, for binary tools
//!. The view scrolls by itself, in rows kept as a double, so
//! only the rows in sight are built and very large buffers stay exact.
use crate::ctx::*;
use crate::layout::*;
use crate::theme::{alpha, mix};
use crate::widgets::ScrollState;
use crate::*;
use std::rc::Rc;

const HEX_SALT: u32 = 0x4E3A11;
const HEX_BAR: f32 = 12.0; // scrollbar zone along the right edge
const HEX_INSET: f32 = 4.0; // above the first row and below the last
const HEX_COPY_MAX: usize = 1 << 22; // bytes copied at most (4 MiB)

#[derive(Clone, Copy, Debug, Default)]
pub struct HexRange<'a> {
    pub offset: usize,
    pub length: usize,
    /// tints the range's background
    pub tone: Tone,
    /// tooltip for the range
    pub label: Option<&'a str>,
}

/// The selected bytes. length 0 means nothing is selected; cursor is the byte
/// the keys move from and is one end of a selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HexSelection {
    pub start: usize,
    pub length: usize,
    pub cursor: usize,
}

#[derive(Default)]
pub struct HexViewOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    /// default fill
    pub width: Size,
    /// default: the rows, up to 320; negative fills the space
    pub height: f32,
    /// address shown for byte 0 in the offset column
    pub base: u64,
    /// 8, 16 (default) or 32
    pub bytes_per_row: i32,
    /// drawn in order, later ones on top
    pub ranges: &'a [HexRange<'a>],
    /// writable bytes to show and overwrite instead of `data`
    pub edit: Option<&'a mut [u8]>,
    pub no_ascii: bool,
    pub no_header: bool,
    /// font size, default 12
    pub size: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct HexResult {
    pub selection: HexSelection,
    pub selection_changed: bool,
    pub edited: bool,
    pub edit_offset: usize,
    pub edit_length: usize,
    /// byte under the pointer, or -1
    pub hovered: i64,
    pub copied: bool,
}

#[derive(Default)]
struct HexState {
    pos: f64,
    target: f64, // top of the view, in rows
    own: HexSelection,
    goto_off: usize,
    nibble_at: usize,
    last_activity: f64,
    bar_t: f32,
    bar_grab: f32,
    tip: Id,
    goto_pending: bool,
    dragging: bool,
    bar_drag: bool,
    nibble: bool,
}

#[derive(Clone, Copy, Default)]
struct HexGeom {
    bpr: i32,
    digits: i32,
    ascii: bool,
    cw: f32,
    pad: f32,
    x_off: f32,
    x_hex: f32,
    gg: f32,
    x_ascii: f32,
    need: f32,
}

fn hex_cell_x(g: &HexGeom, i: i32) -> f32 {
    g.x_hex + (i as f32) * 3.0 * g.cw + ((i / 8) as f32) * g.gg
}
fn hex_hex_end(g: &HexGeom) -> f32 {
    hex_cell_x(g, g.bpr - 1) + 2.0 * g.cw
}

fn hex_make(
    pt: crate::pad::PadTune,
    cw: f32,
    digits: i32,
    bpr: i32,
    ascii: bool,
    tight: bool,
) -> HexGeom {
    let mut g = HexGeom {
        bpr,
        digits,
        ascii,
        cw,
        ..Default::default()
    };
    g.pad = pt.side(if tight { 8.0 } else { 12.0 }, 0);
    g.gg = cw; // the small gap after every 8 bytes
    g.x_off = g.pad;
    g.x_hex = g.pad + (digits as f32) * cw + (if tight { 1.5 } else { 2.0 }) * cw;
    let end = hex_hex_end(&g);
    g.x_ascii = end + 2.0 * cw;
    g.need = (if ascii {
        g.x_ascii + (bpr as f32) * cw
    } else {
        end
    }) + g.pad;
    g
}

/// The widest layout that fits w: fewer bytes per row first (down to 8), then
/// no ASCII column, then tighter margins, then 4 bytes per row.
fn hex_fit(
    pt: crate::pad::PadTune,
    cw: f32,
    digits: i32,
    mut bpr: i32,
    ascii: bool,
    w: f32,
) -> HexGeom {
    let mut g = hex_make(pt, cw, digits, bpr, ascii, false);
    if w <= 0.0 {
        return g;
    }
    while g.need > w && bpr > 8 {
        bpr /= 2;
        g = hex_make(pt, cw, digits, bpr, ascii, false);
    }
    if g.need <= w {
        return g;
    }
    if ascii {
        g = hex_make(pt, cw, digits, 8, false, false);
        if g.need <= w {
            return g;
        }
    }
    g = hex_make(pt, cw, digits, 8, false, true);
    if g.need <= w {
        return g;
    }
    hex_make(pt, cw, digits, 4, false, true)
}

fn hex_digits(mut v: u64, n: i32) -> Vec<u8> {
    const HX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = vec![0u8; n as usize];
    for i in (0..n as usize).rev() {
        out[i] = HX[(v & 15) as usize];
        v >>= 4;
    }
    out
}

fn hex_printable(c: u8) -> bool {
    (0x20..0x7F).contains(&c)
}

/// the fixed end of the selection (the cursor is the moving end)
fn hex_anchor(s: &HexSelection) -> usize {
    if s.length == 0 {
        return s.cursor;
    }
    let last = s.start + s.length - 1;
    if s.cursor == s.start && s.length > 1 {
        last
    } else {
        s.start
    }
}
fn hex_select(s: &mut HexSelection, anchor: usize, cursor: usize) {
    s.start = anchor.min(cursor);
    s.length = anchor.max(cursor) - s.start + 1;
    s.cursor = cursor;
}

/// Byte at x (relative to the view) in row `row`. With clamp, a point beside
/// the columns or past the end picks the nearest byte; otherwise -1.
fn hex_hit(g: &HexGeom, x: f32, row: usize, size: usize, clamp: bool) -> i64 {
    let mut col: i32 = -1;
    let cw = g.cw;
    let hex_end = hex_hex_end(g);
    if x >= g.x_hex - cw * 0.5 && x < hex_end + cw * 0.5 {
        col = 0;
        while col < g.bpr - 1 {
            let next = hex_cell_x(g, col + 1);
            if x < (hex_cell_x(g, col) + 2.0 * cw + next) * 0.5 {
                break;
            }
            col += 1;
        }
    } else if g.ascii && x >= g.x_ascii - cw * 0.5 && x < g.x_ascii + (g.bpr as f32) * cw + cw * 0.5
    {
        col = ((x - g.x_ascii) / cw).floor() as i32;
        col = col.clamp(0, g.bpr - 1);
    } else if clamp {
        if x < g.x_hex {
            col = 0;
        } else if g.ascii && x >= (hex_end + g.x_ascii) * 0.5 && x < g.x_ascii {
            col = 0;
        } else {
            col = g.bpr - 1;
        }
        if g.ascii && x >= g.x_ascii + (g.bpr as f32) * cw {
            col = g.bpr - 1;
        }
    }
    if col < 0 {
        return -1;
    }
    let bpr = g.bpr as usize;
    if row > (usize::MAX - col as usize) / bpr {
        return if clamp && size > 0 {
            (size - 1) as i64
        } else {
            -1
        };
    }
    let b = row * bpr + col as usize;
    if b >= size {
        return if clamp && size > 0 {
            (size - 1) as i64
        } else {
            -1
        };
    }
    b as i64
}

fn hex_value(c: u8) -> i32 {
    match c {
        b'0'..=b'9' => (c - b'0') as i32,
        b'a'..=b'f' => (c - b'a') as i32 + 10,
        b'A'..=b'F' => (c - b'A') as i32 + 10,
        _ => -1,
    }
}

/// bytes [a, b)
#[derive(Clone, Copy)]
struct HexMark {
    a: usize,
    b: usize,
    tint: Color,
    text: Color,
}

struct HexPaint {
    g: HexGeom,
    bpr_req: i32,
    pt: crate::pad::PadTune,
    ascii_req: bool,
    sid: Id,
    size: f32,
    row_h: f32,
    header_h: f32,
    bar_t: f32,
    pos: f64,
    max_top: f64,
    view_rows: f64,
    size_bytes: usize,
    first_row: usize,
    row_count: usize, // rows [first_row, first_row + row_count)
    bytes: Vec<u8>,   // a copy of those rows
    base: u64,
    header: bool,
    empty: bool,
    has_sel: bool,
    bar_big: bool,
    show_cursor: bool,
    nibble: bool,
    sel_lo: usize,
    sel_hi: usize,
    cursor: usize,
    hover: i64,
    marks: Vec<HexMark>,
    fg: Color,
    muted: Color,
    secondary: Color,
    sel: Color,
    hover_c: Color,
    bar: Color,
    line: Color,
}

/// one tinted run per row: bytes a..b (columns) in both columns
fn hex_run(ui: &mut Ctx, p: &HexPaint, r: Rect, y: f32, a: i32, b: i32, c: Color) {
    let g = &p.g;
    let h = p.row_h - 2.0;
    let x0 = hex_cell_x(g, a) - g.cw * 0.4;
    let x1 = hex_cell_x(g, b) + 2.0 * g.cw + g.cw * 0.4;
    ui.draw_rect(rect(r.x + x0, y + 1.0, x1 - x0, h), corners(4.0), c);
    if g.ascii {
        let a0 = g.x_ascii + (a as f32) * g.cw - 1.0;
        let a1 = g.x_ascii + ((b + 1) as f32) * g.cw + 1.0;
        ui.draw_rect(rect(r.x + a0, y + 1.0, a1 - a0, h), corners(4.0), c);
    }
}

fn hex_cell_rects(p: &HexPaint, r: Rect, y: f32, col: i32) -> (Rect, Rect) {
    let g = &p.g;
    let hex = rect(
        r.x + hex_cell_x(g, col) - 3.0,
        y + 1.0,
        2.0 * g.cw + 6.0,
        p.row_h - 2.0,
    );
    let asc = rect(
        r.x + g.x_ascii + (col as f32) * g.cw - 1.0,
        y + 1.0,
        g.cw + 2.0,
        p.row_h - 2.0,
    );
    (hex, asc)
}

fn paint_hex(ui: &mut Ctx, k: usize, p: &HexPaint) {
    let r = ui.nodes[k].rect;
    let g = &p.g;
    // the wheel comes here while the pointer is over the view and it can scroll
    {
        let clip = *ui.dl.clip_stack.last().unwrap();
        let s = ui.scale;
        let cp = rect(clip.x / s, clip.y / s, clip.w / s, clip.h / s);
        let ss = ui.st::<ScrollState>(p.sid);
        ss.view_w = r.w;
        ss.view_h = r.h;
        ss.content_w = r.w;
        ss.content_h = if p.max_top > 0.0 { r.h + 1e6 } else { r.h };
        ui.paint_add_hit(p.sid, rect_intersect(r, cp), NF_SCROLL_Y);
    }
    if p.empty {
        let msg = b"No data";
        let fs = ui.fsz(ui.theme.text_body);
        let w = ui.text_width(FONT_BODY, fs, msg, false);
        let fh = ui.font_line_height(FONT_BODY, fs);
        ui.draw_text_line(
            FONT_BODY,
            fs,
            r.x + (r.w - w) * 0.5,
            r.y + (r.h - fh) * 0.5,
            p.muted,
            msg,
            false,
        );
        return;
    }
    // laid out for last frame's width; ask again when this one needs another layout
    let now = hex_fit(p.pt, g.cw, g.digits, p.bpr_req, p.ascii_req, r.w);
    if now.bpr != g.bpr || now.ascii != g.ascii {
        ui.request_redraw();
    }
    let size = p.size;
    let cw = g.cw;
    let fh = ui.font_line_height(FONT_MONO, size);
    let ty = (p.row_h - fh) * 0.5;
    let hover_col: i32 = if p.hover >= 0 {
        ((p.hover as usize) % (g.bpr as usize)) as i32
    } else {
        -1
    };
    let hover_row: usize = if p.hover >= 0 {
        (p.hover as usize) / (g.bpr as usize)
    } else {
        usize::MAX
    };
    if p.header {
        for i in 0..g.bpr {
            let buf = hex_digits(i as u64, 2);
            let c = if i == hover_col { p.secondary } else { p.muted };
            ui.draw_text_line(
                FONT_MONO,
                size,
                r.x + hex_cell_x(g, i),
                r.y + ty,
                c,
                &buf,
                true,
            );
            if g.ascii {
                let buf = hex_digits(i as u64, 1);
                ui.draw_text_line(
                    FONT_MONO,
                    size,
                    r.x + g.x_ascii + (i as f32) * cw,
                    r.y + ty,
                    c,
                    &buf,
                    true,
                );
            }
        }
        ui.draw_rect(
            rect(r.x, r.y + p.header_h - 1.0, r.w, 1.0),
            corners(0.0),
            p.line,
        );
    }
    let area = rect(r.x, r.y + p.header_h, r.w, r.h - p.header_h);
    ui.push_clip(area);
    let bpr = g.bpr as usize;
    for kk in 0..p.row_count {
        let row = p.first_row + kk;
        let b0 = row * bpr;
        let ncols = bpr.min(p.size_bytes - b0) as i32;
        let y = area.y + HEX_INSET + (((row as f64) - p.pos) as f32) * p.row_h;
        let b1 = b0 + ncols as usize - 1;
        // highlighted ranges, then the selection over them
        for mk in &p.marks {
            if mk.b <= b0 || mk.a > b1 {
                continue;
            }
            let a = (mk.a.max(b0) - b0) as i32;
            let b = ((mk.b - 1).min(b1) - b0) as i32;
            hex_run(ui, p, r, y, a, b, mk.tint);
        }
        if p.has_sel && p.sel_hi >= b0 && p.sel_lo <= b1 {
            let a = (p.sel_lo.max(b0) - b0) as i32;
            let b = (p.sel_hi.min(b1) - b0) as i32;
            hex_run(ui, p, r, y, a, b, p.sel);
        }
        if row == hover_row {
            let (hr, ar) = hex_cell_rects(p, r, y, hover_col);
            ui.draw_rect(hr, corners(4.0), p.hover_c);
            if g.ascii {
                ui.draw_rect(ar, corners(3.0), p.hover_c);
            }
        }
        if p.show_cursor && p.cursor >= b0 && p.cursor <= b1 {
            let col = (p.cursor - b0) as i32;
            let (hr, ar) = hex_cell_rects(p, r, y, col);
            ui.draw_rect_border(hr, corners(4.0), Color::TRANSPARENT, p.bar, 1.5);
            if g.ascii {
                ui.draw_rect_border(ar, corners(3.0), Color::TRANSPARENT, p.bar, 1.5);
            }
            if p.nibble {
                // the high digit is typed: a block over the low one, which is next
                ui.draw_rect(
                    rect(r.x + hex_cell_x(g, col) + cw, y + 4.0, cw, p.row_h - 8.0),
                    corners(2.0),
                    alpha(p.bar, 0.28),
                );
            }
        }
        // text
        let buf = hex_digits(p.base.wrapping_add(b0 as u64), g.digits);
        let here = row == hover_row || (p.show_cursor && p.cursor >= b0 && p.cursor <= b1);
        ui.draw_text_line(
            FONT_MONO,
            size,
            r.x + g.x_off,
            y + ty,
            if here { p.secondary } else { p.muted },
            &buf,
            true,
        );
        let src = &p.bytes[kk * bpr..];
        for i in 0..ncols {
            let c = src[i as usize];
            let at = b0 + i as usize;
            let mut tc = p.fg;
            for m in p.marks.iter().rev() {
                if at >= m.a && at < m.b {
                    tc = m.text;
                    break;
                }
            }
            // zero bytes and dots step back, less so on a selection or under the pointer
            let mut quiet = p.muted;
            if (p.has_sel && at >= p.sel_lo && at <= p.sel_hi) || at as i64 == p.hover {
                tc = p.fg;
                quiet = p.secondary;
            }
            let buf = hex_digits(c as u64, 2);
            ui.draw_text_line(
                FONT_MONO,
                size,
                r.x + hex_cell_x(g, i),
                y + ty,
                if c != 0 { tc } else { quiet },
                &buf,
                true,
            );
            if g.ascii {
                let pr = hex_printable(c);
                let ch = [if pr { c } else { b'.' }];
                ui.draw_text_line(
                    FONT_MONO,
                    size,
                    r.x + g.x_ascii + (i as f32) * cw,
                    y + ty,
                    if pr { tc } else { quiet },
                    &ch,
                    true,
                );
            }
        }
    }
    ui.pop_clip();
    if p.max_top > 0.0 && p.bar_t > 0.01 {
        let track_h = area.h - 6.0;
        let total = p.view_rows + p.max_top;
        let thumb_h = fmax(28.0, track_h * ((p.view_rows / total) as f32));
        let y = area.y + 3.0 + ((p.pos / p.max_top) as f32) * (track_h - thumb_h);
        let w = if p.bar_big { 8.0 } else { 6.0 };
        let c = alpha(p.bar, (if p.bar_big { 0.38 } else { 0.26 }) * p.bar_t);
        ui.draw_rect(
            rect(r.x + r.w - w - 3.0, y, w, thumb_h),
            corners(w * 0.5),
            c,
        );
    }
}

fn hex_copy(ui: &mut Ctx, bytes: &[u8], start: usize, mut len: usize, ascii: bool) {
    if ui.platform.is_none() || len == 0 {
        return;
    }
    if len > HEX_COPY_MAX {
        len = HEX_COPY_MAX;
    }
    const HX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out: Vec<u8> = Vec::with_capacity(if ascii { len + 1 } else { len * 3 });
    for i in 0..len {
        let c = bytes[start + i];
        if ascii {
            out.push(if hex_printable(c) { c } else { b'.' });
        } else {
            if i > 0 {
                out.push(b' ');
            }
            out.push(HX[(c >> 4) as usize]);
            out.push(HX[(c & 15) as usize]);
        }
    }
    let text = String::from_utf8_lossy(&out).into_owned();
    if let Some(p) = ui.platform.as_mut() {
        p.set_clipboard(&text);
    }
}

fn hex_bytes<'b>(edit: &'b Option<&mut [u8]>, data: &'b [u8]) -> &'b [u8] {
    match edit {
        Some(e) => &e[..],
        None => data,
    }
}

impl Ctx {
    /// Go to offset: on the view's next frame its cursor moves to offset, that
    /// byte becomes the selection and it scrolls into view.
    pub fn hex_view_goto(&mut self, id: &str, offset: usize) {
        let key = self.make_id(id) ^ HEX_SALT;
        let s = self.st::<HexState>(key);
        s.goto_pending = true;
        s.goto_off = offset;
        self.animating = true;
    }

    /// `sel` may be None: the view then keeps the selection itself. With
    /// `o.edit` set, that slice is shown (and overwritten) instead of `data`.
    pub fn hex_view(
        &mut self,
        id_str: &str,
        data: &[u8],
        sel: Option<&mut HexSelection>,
        o: HexViewOpts,
    ) -> HexResult {
        let mut res = HexResult {
            hovered: -1,
            ..Default::default()
        };
        let mut edit = o.edit;
        let size = hex_bytes(&edit, data).len();
        let id = self.make_id(id_str);
        let lid = id ^ 0x4E5B0D1;
        let sid = id ^ 0x4E5C011;
        let s = self.st::<HexState>(id ^ HEX_SALT);
        let sel: &mut HexSelection = match sel {
            Some(x) => x,
            None => &mut s.own,
        };
        // keep the caller's selection inside the data
        if size == 0 {
            *sel = HexSelection::default();
        } else {
            if sel.cursor >= size {
                sel.cursor = size - 1;
            }
            if sel.start >= size {
                sel.length = 0;
            } else if sel.length > size - sel.start {
                sel.length = size - sel.start;
            }
        }
        let before = *sel;

        let fsize = self.fsz(if o.size > 0.0 { o.size } else { 12.0 });
        let row_h = (fsize * 1.7).round();
        let cw = self.text_width(FONT_MONO, fsize, b"0000000000000000", true) / 16.0;
        let bpr_req = if o.bytes_per_row == 8 || o.bytes_per_row == 32 {
            o.bytes_per_row
        } else {
            16
        };
        // offset digits: enough for the last address, at least 4, an even count
        let mut last_addr = o
            .base
            .wrapping_add(if size > 0 { size as u64 - 1 } else { 0 });
        if last_addr < o.base {
            last_addr = u64::MAX; // wrapped
        }
        let mut digits: i32 = 1;
        let mut v = last_addr >> 4;
        while v != 0 {
            digits += 1;
            v >>= 4;
        }
        digits = 4.max((digits + 1) & !1);
        let header = !o.no_header && size > 0;
        let header_h = if header { row_h + 1.0 } else { 0.0 };

        let br = self.prev_rect(lid);
        let known = self.has_prev_rect(lid);
        let has_rect = known && br.w > 0.0;
        if !known {
            self.animating = true; // lay out again once the width is known
        }
        let pt = self.tune(self.theme.pads.hex_view, o.padding, o.density);
        let g = hex_fit(
            pt,
            cw,
            digits,
            bpr_req,
            !o.no_ascii,
            if has_rect { br.w } else { 0.0 },
        );
        let bpr = g.bpr as usize;
        let rows: usize = if size > 0 { (size - 1) / bpr + 1 } else { 0 };
        let content_h = (rows as f32) * row_h + 2.0 * HEX_INSET;
        let height = if o.height > 0.0 {
            o.height
        } else {
            fmin(
                320.0,
                header_h + (if size > 0 { content_h } else { 96.0 }) + 2.0,
            )
        };
        let rows_h = (if has_rect { br.h } else { height - 2.0 }) - header_h;
        let view_rows = f64::max(1.0, ((rows_h - 2.0 * HEX_INSET) as f64) / (row_h as f64));
        let max_top = f64::max(0.0, rows as f64 - view_rows);
        let rows_top = br.y + header_h;

        // ---- pointer ----
        let lr = self.interact(lid, IF_FOCUSABLE | IF_DRAG);
        let over_bar = has_rect && max_top > 0.0 && self.mx >= br.x + br.w - HEX_BAR;
        if has_rect && size > 0 {
            let lx = self.mx - br.x;
            let row_f = s.pos + ((self.my - rows_top - HEX_INSET) as f64) / (row_h as f64);
            if lr.hovered && self.mpressed[0] {
                s.nibble = false;
                if over_bar {
                    let track_h = rows_h - 6.0;
                    let thumb_h =
                        fmax(28.0, track_h * ((view_rows / (view_rows + max_top)) as f32));
                    let thumb_y = rows_top + 3.0 + ((s.pos / max_top) as f32) * (track_h - thumb_h);
                    s.bar_grab = if self.my >= thumb_y && self.my <= thumb_y + thumb_h {
                        self.my - thumb_y
                    } else {
                        thumb_h * 0.5
                    };
                    s.bar_drag = true;
                } else if self.my >= rows_top {
                    let b = if row_f >= 0.0 && row_f < rows as f64 {
                        hex_hit(&g, lx, row_f as usize, size, true)
                    } else {
                        -1
                    };
                    if b >= 0 {
                        let anchor = if self.mods & MOD_SHIFT != 0 {
                            hex_anchor(sel)
                        } else {
                            b as usize
                        };
                        hex_select(sel, anchor, b as usize);
                        s.dragging = true;
                    } else {
                        sel.length = 0;
                    }
                }
            }
            if s.bar_drag && lr.active && self.mdown[0] {
                let track_h = rows_h - 6.0;
                let thumb_h = fmax(28.0, track_h * ((view_rows / (view_rows + max_top)) as f32));
                let t = (self.my - rows_top - 3.0 - s.bar_grab) / fmax(1.0, track_h - thumb_h);
                s.pos = clampf(t, 0.0, 1.0) as f64 * max_top;
                s.target = s.pos;
                s.last_activity = self.time;
            }
            if s.dragging && lr.active && self.mdown[0] {
                // past the top or bottom edge the view scrolls, faster further out
                let top = rows_top;
                let bottom = br.y + br.h;
                if self.my < top || self.my > bottom {
                    let dist = if self.my < top {
                        top - self.my
                    } else {
                        self.my - bottom
                    };
                    let step = (self.dt as f64) * (6.0 + 8.0 * (dist as f64) / (row_h as f64));
                    s.pos = f64::max(
                        0.0,
                        f64::min(max_top, s.pos + if self.my < top { -step } else { step }),
                    );
                    s.target = s.pos;
                    self.animating = true;
                }
                let lo = s.pos.floor();
                let hi = f64::max(lo, (s.pos + view_rows).ceil() - 1.0);
                let mut rf = f64::max(lo, f64::min(hi, row_f));
                rf = f64::max(0.0, f64::min(rows as f64 - 1.0, rf));
                let b = hex_hit(&g, lx, rf as usize, size, true);
                if b >= 0 && b as usize != sel.cursor {
                    hex_select(sel, hex_anchor(sel), b as usize);
                }
            }
            if lr.hovered
                && !lr.active
                && !over_bar
                && self.my >= rows_top
                && row_f >= 0.0
                && row_f < rows as f64
            {
                res.hovered = hex_hit(&g, lx, row_f as usize, size, false);
            }
        }
        if !self.mdown[0] {
            s.dragging = false;
            s.bar_drag = false;
        }
        if self.scroll_target == sid && self.scroll_dy != 0.0 && max_top > 0.0 {
            s.target -= (self.scroll_dy as f64) * 3.0;
            s.last_activity = self.time;
            self.scroll_dy = 0.0; // consumed
        }

        // ---- go to offset ----
        let mut center = false;
        if s.goto_pending && size > 0 {
            let off = s.goto_off.min(size - 1);
            hex_select(sel, off, off);
            s.nibble = false;
            center = true;
        }
        s.goto_pending = false;

        // ---- keys ----
        let mut reveal = center;
        if self.focus == lid && size > 0 {
            let mods = self.mods;
            let shift = mods & MOD_SHIFT != 0;
            let prim = mods & MOD_PRIMARY != 0;
            let far = mods & (MOD_CTRL | MOD_PRIMARY) != 0;
            let cur = sel.cursor;
            let mut to = cur;
            let last = size - 1;
            let page = (f64::max(1.0, view_rows.floor() - 1.0) as usize) * bpr;
            let mut moved = false;
            if self.key_pressed(Key::Left) {
                to = if to > 0 { to - 1 } else { 0 };
                moved = true;
            }
            if self.key_pressed(Key::Right) {
                to = if to < last { to + 1 } else { last };
                moved = true;
            }
            if self.key_pressed(Key::Up) {
                if to >= bpr {
                    to -= bpr;
                }
                moved = true;
            }
            if self.key_pressed(Key::Down) {
                to = if last - to >= bpr {
                    to + bpr
                } else if to / bpr < last / bpr {
                    last
                } else {
                    to
                };
                moved = true;
            }
            if self.key_pressed(Key::PageUp) {
                to = if to >= page { to - page } else { to % bpr };
                moved = true;
            }
            if self.key_pressed(Key::PageDown) {
                to = if last - to >= page { to + page } else { last };
                moved = true;
            }
            if self.key_pressed(Key::Home) {
                to = if far { 0 } else { to - to % bpr };
                moved = true;
            }
            if self.key_pressed(Key::End) {
                to = if far {
                    last
                } else {
                    last.min(to - to % bpr + bpr - 1)
                };
                moved = true;
            }
            if moved {
                let anchor = if shift { hex_anchor(sel) } else { to };
                hex_select(sel, anchor, to);
                s.nibble = false;
                reveal = true;
            }
            if prim && self.key_pressed(Key::A) {
                hex_select(sel, 0, last);
            }
            if prim && self.key_pressed(Key::C) && sel.length > 0 {
                let (st, ln) = (sel.start, sel.length);
                hex_copy(self, hex_bytes(&edit, data), st, ln, shift);
                res.copied = true;
            }
            if self.key_pressed(Key::Escape) && sel.length > 0 {
                sel.length = 0;
                s.nibble = false;
                self.kpressed[Key::Escape as usize] = 0;
            }
            // typing hex digits overwrites the byte at the cursor
            if edit.is_some()
                && !self.text_in.is_empty()
                && mods & (MOD_CTRL | MOD_SUPER | MOD_ALT) == 0
            {
                let mut used = false;
                let mut lo = usize::MAX;
                let mut hi = 0usize;
                if s.nibble && s.nibble_at != sel.cursor {
                    s.nibble = false;
                }
                let text_in = self.text_in.clone();
                let e = edit.as_mut().unwrap();
                for &ch in &text_in {
                    let v = hex_value(ch);
                    if v < 0 {
                        continue;
                    }
                    used = true;
                    let at = sel.cursor;
                    let p = &mut e[at];
                    if !s.nibble {
                        *p = ((v << 4) as u8) | (*p & 0x0F);
                        s.nibble = true;
                        s.nibble_at = at;
                    } else {
                        *p = (*p & 0xF0) | v as u8;
                        s.nibble = false;
                        if at < last {
                            sel.cursor = at + 1;
                        }
                    }
                    lo = lo.min(at);
                    hi = hi.max(at);
                    let c = sel.cursor;
                    hex_select(sel, c, c);
                }
                if used {
                    res.edited = true;
                    res.edit_offset = lo;
                    res.edit_length = hi - lo + 1;
                    self.text_in.clear();
                    self.focus_visible = true; // typing is keyboard use: show the cursor
                    reveal = true;
                }
            }
        }
        if reveal && size > 0 {
            let row = (sel.cursor / bpr) as f64;
            if center && (row < s.target || row + 1.0 > s.target + view_rows) {
                s.target = row - view_rows * 0.5 + 0.5;
            } else if row < s.target {
                s.target = row;
            } else if row + 1.0 > s.target + view_rows {
                s.target = row + 1.0 - view_rows;
            }
            self.animating = true;
        }

        // ---- scrolling ----
        s.target = f64::max(0.0, f64::min(max_top, s.target));
        if s.pos > max_top {
            s.pos = max_top;
        }
        let motion = self.theme.motion;
        if motion <= 0.0 || self.frame <= 1 {
            s.pos = s.target;
        } else {
            let a = 1.0 - (-(self.dt as f64) * 4.6 / (0.14 * (motion as f64))).exp();
            s.pos += (s.target - s.pos) * a;
            if (s.pos - s.target).abs() < 0.01 {
                s.pos = s.target;
            } else {
                self.animating = true;
            }
        }
        let recent = s.last_activity > 0.0 && self.time - s.last_activity < 0.9;
        let bar_hover = over_bar && (lr.hovered || s.bar_drag);
        let show_bar = recent || bar_hover || s.bar_drag;
        if recent {
            self.wakeup_after((0.9 - (self.time - s.last_activity)) as f32 + 0.01);
        }
        self.tween(
            &mut s.bar_t,
            if show_bar { 1.0 } else { 0.0 },
            if show_bar { 0.12 } else { 0.3 },
        );

        // ---- build ----
        let outer = self.node_new(id);
        let dark = self.mode == ThemeMode::Dark;
        let bg = if dark {
            mix(self.c(Token::Surface), self.c(Token::Background), 0.4)
        } else {
            self.c(Token::SurfaceMuted)
        };
        {
            let (w, hh, rad, bc) = (
                if o.width.kind != SizeKind::Fit {
                    o.width
                } else {
                    FILL
                },
                if o.height < 0.0 { FILL } else { px(height) },
                self.theme.radius_control,
                self.c(Token::Border),
            );
            let on = self.node(outer);
            on.w = w;
            on.h = hh;
            on.radius = corners(rad);
            on.border = 1.0;
            on.border_color = bc;
            on.bg = bg; // the code block's surface
            on.flags |= NF_CLIP;
        }
        self.open(outer);
        let body = self.node_new(lid);
        {
            let bn = self.node(body);
            bn.w = FILL;
            bn.h = FILL;
        }
        self.mark_interactive(body, IF_FOCUSABLE | IF_DRAG);

        let fg = self.c(Token::Foreground);
        let accent_c = self.c(Token::Accent);
        let neutral = self.accent == Accent::Neutral;
        let mut p = HexPaint {
            g,
            bpr_req,
            pt,
            ascii_req: !o.no_ascii,
            sid,
            size: fsize,
            row_h,
            header_h,
            bar_t: s.bar_t,
            pos: s.pos,
            max_top,
            view_rows,
            size_bytes: size,
            first_row: 0,
            row_count: 0,
            bytes: Vec::new(),
            base: o.base,
            header,
            empty: size == 0,
            has_sel: sel.length > 0,
            bar_big: bar_hover || s.bar_drag,
            show_cursor: self.focus == lid && self.focus_visible && size > 0,
            nibble: s.nibble && s.nibble_at == sel.cursor,
            sel_lo: sel.start,
            sel_hi: sel.start + (if sel.length > 0 { sel.length - 1 } else { 0 }),
            cursor: sel.cursor,
            hover: res.hovered,
            marks: Vec::new(),
            fg,
            muted: self.c(Token::TextMuted),
            secondary: self.c(Token::TextSecondary),
            sel: if neutral {
                mix(bg, fg, if dark { 0.20 } else { 0.13 })
            } else {
                mix(bg, accent_c, if dark { 0.32 } else { 0.22 })
            },
            hover_c: alpha(fg, if dark { 0.14 } else { 0.09 }),
            bar: if neutral { fg } else { accent_c },
            line: self.c(Token::Border),
        };
        if size > 0 {
            // the rows in sight, copied: the caller may change its bytes before painting
            let mut first = s.pos.floor() as usize;
            let last_row = f64::min(
                rows as f64,
                (s.pos + view_rows + ((2.0 * HEX_INSET) as f64) / (row_h as f64)).ceil() + 1.0,
            ) as usize;
            if first > last_row {
                first = last_row;
            }
            let nb = (size - first * bpr).min((last_row - first) * bpr);
            let bytes = hex_bytes(&edit, data);
            p.bytes = bytes[first * bpr..first * bpr + nb].to_vec();
            p.first_row = first;
            p.row_count = last_row - first;
            // ranges that reach the rows in sight
            let va = first * bpr;
            let vb = first * bpr + nb;
            for rg in o.ranges {
                if rg.length == 0 || rg.offset >= size {
                    continue;
                }
                let a = rg.offset;
                let b = if rg.length > size - a {
                    size
                } else {
                    a + rg.length
                };
                if b <= va || a >= vb {
                    continue;
                }
                let tone = self.tone_color(rg.tone);
                p.marks.push(HexMark {
                    a,
                    b,
                    tint: alpha(tone, if dark { 0.22 } else { 0.15 }),
                    text: mix(fg, tone, if dark { 0.22 } else { 0.30 }),
                });
            }
        }
        let p = Rc::new(p);
        let pc = p.clone();
        self.node(body).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| paint_hex(ui, k, &pc)));

        // the label of the range under the pointer, as a tooltip over that byte
        let mut tip: Id = 0;
        if res.hovered >= 0 && !o.ranges.is_empty() && has_rect {
            let at = res.hovered as usize;
            for i in (0..o.ranges.len()).rev() {
                let rg = &o.ranges[i];
                let label = match rg.label {
                    Some(l) if !l.is_empty() => l,
                    _ => continue,
                };
                if at < rg.offset || at - rg.offset >= rg.length {
                    continue;
                }
                tip = lid ^ 0x9E3779B1u32.wrapping_mul((i + 1) as Id);
                let row = at / bpr;
                let col = (at % bpr) as i32;
                let y = header_h + HEX_INSET + (((row as f64) - s.pos) as f32) * row_h;
                self.open(body);
                self.absolute(tip, hex_cell_x(&g, col) - 3.0, y, 2.0 * g.cw + 6.0, row_h);
                self.close();
                let n = rg.length.min(size - rg.offset) as u64;
                let text = format!("{}, {} byte{}", label, n, if n == 1 { "" } else { "s" });
                self.tooltip_passive(tip, &text);
                break;
            }
        }
        if tip == 0 && s.tip != 0 && self.tooltip_id == s.tip {
            self.tooltip_id = 0; // the next range waits its delay again
        }
        s.tip = tip;

        if self.focus == lid {
            self.focus_ring(outer, if self.focus_visible { 1.0 } else { 0.0 });
        }
        self.close(); // outer
        self.last_id = id;

        res.selection = *sel;
        res.selection_changed = before != *sel;
        res
    }
}
