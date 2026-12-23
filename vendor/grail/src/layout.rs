//! Layout tree, flex style layout and the paint pass.
use crate::ctx::{clampf, fmax, fmin, hash_u32s, rect_intersect, PARENT_STACK};
use crate::text::Line;
use crate::*;
use std::rc::Rc;

pub(crate) const NF_TEXT: u32 = 1 << 0;
pub(crate) const NF_INTERACTIVE: u32 = 1 << 1;
pub(crate) const NF_SCROLL_X: u32 = 1 << 2;
pub(crate) const NF_SCROLL_Y: u32 = 1 << 3;
pub(crate) const NF_CLIP: u32 = 1 << 4;
pub(crate) const NF_FLOATING: u32 = 1 << 5;
pub(crate) const NF_BLOCKER: u32 = 1 << 6;
pub(crate) const NF_WRAP: u32 = 1 << 7;
pub(crate) const NF_TABULAR: u32 = 1 << 8;
pub(crate) const NF_FOCUSABLE: u32 = 1 << 9;
pub(crate) const NF_HIT_OPAQUE: u32 = 1 << 11;
pub(crate) const NF_PAINT_AFTER: u32 = 1 << 12;
pub(crate) const NF_ABSOLUTE: u32 = 1 << 13;
pub(crate) const NF_ON_TOP: u32 = 1 << 14;
pub(crate) const NF_ROW_WRAP: u32 = 1 << 15;
pub(crate) const NF_LINE_START: u32 = 1 << 16;
pub(crate) const NF_KEEP_W: u32 = 1 << 17;
/// No min-content size: a clipped pane that may shrink below what it holds (split panes).
pub(crate) const NF_SHRINK: u32 = 1 << 18;

/// self_align for intrinsic size components: never stretched.
pub(crate) const ALIGN_NOSTRETCH: u8 = 7;
pub(crate) const PLACE_FULL: u8 = 100;
pub(crate) const PLACE_CENTER: u8 = 101;
pub(crate) const PLACE_POINT: u8 = 102;

const COLUMN: u8 = Dir::Column as u8;
const ROW: u8 = Dir::Row as u8;
const STACK: u8 = Dir::Stack as u8;
const GRID: u8 = Dir::Grid as u8;
const A_START: i32 = Align::Start as i32;
const A_CENTER: i32 = Align::Center as i32;
const A_END: i32 = Align::End as i32;
const A_STRETCH: i32 = Align::Stretch as i32;

pub(crate) type PaintFn = Rc<dyn Fn(&mut Ctx, usize)>;

#[derive(Clone)]
pub(crate) struct Node {
    pub id: Id,
    pub parent: i32,
    pub first: i32,
    pub last: i32,
    pub next: i32,
    pub abs_first: i32,
    pub abs_last: i32,
    pub abs_anchor: i32,
    pub child_count: i32,
    pub flags: u32,

    pub dir: u8,
    pub align: u8,
    pub justify: u8,
    pub self_align: u8,
    pub w: Size,
    pub h: Size,
    pub min_w: f32,
    pub max_w: f32,
    pub min_h: f32,
    pub max_h: f32,
    pub pad: [f32; 4],
    pub gap: f32,
    pub columns: i32,
    pub col_min: f32,
    pub pref_hint: f32,

    /// byte range in the frame arena
    pub text: (u32, u32),
    pub font: Font,
    pub font_size: f32,
    pub line_height: f32,
    pub text_align: u8,
    pub text_color: Color,

    pub bg: Color,
    pub border_color: Color,
    pub border: f32,
    pub radius: Corners,
    pub elevation: Elevation,
    pub elevation_alpha: f32,
    /// gaussian sigma (logical px) of the backdrop blur drawn under this node's fill
    pub backdrop_blur: f32,
    /// PLACE_FULL floats: leave this many logical px at the top uncovered
    pub inset_top: f32,
    pub opacity: f32,
    pub scale: f32,
    pub tx: f32,
    pub ty: f32,

    pub paint: Option<PaintFn>,
    pub text_fx: Option<crate::ctx::TextFx>,

    pub z: i32,
    pub anchor: Id,
    pub placement: u8,
    pub offset: f32,
    pub fx: f32,
    pub fy: f32,
    pub root_index: i32,

    pub scroll_x: f32,
    pub scroll_y: f32,

    pub pref_w: f32,
    pub pref_h: f32,
    pub minc_w: f32,
    pub minc_h: f32,
    pub rect: Rect,
    pub content_w: f32,
    pub content_h: f32,
    pub text_lines: i32,
    pub lines: Vec<Line>,
    pub grid_cols: i32,
    /// How far (x, y) past its rect a clipping node lets children paint. Layout is unaffected.
    /// Lets focus rings, which draw outside their item, survive a tight clip (tabs strip).
    pub clip_out: [f32; 2],
}

impl Node {
    fn new(id: Id, parent: i32) -> Node {
        Node {
            id,
            parent,
            first: -1,
            last: -1,
            next: -1,
            abs_first: -1,
            abs_last: -1,
            abs_anchor: -1,
            child_count: 0,
            flags: 0,
            dir: 0,
            align: 0,
            justify: 0,
            self_align: 0,
            w: FIT,
            h: FIT,
            min_w: 0.0,
            max_w: 1e9,
            min_h: 0.0,
            max_h: 1e9,
            pad: [0.0; 4],
            gap: 0.0,
            columns: 0,
            col_min: 0.0,
            pref_hint: 0.0,
            text: (0, 0),
            font: 0,
            font_size: 0.0,
            line_height: 1.45,
            text_align: 0,
            text_color: Color::TRANSPARENT,
            bg: Color::TRANSPARENT,
            border_color: Color::TRANSPARENT,
            border: 0.0,
            radius: Corners::default(),
            elevation: Elevation::None,
            elevation_alpha: 0.0,
            backdrop_blur: 0.0,
            inset_top: 0.0,
            opacity: 1.0,
            scale: 1.0,
            tx: 0.0,
            ty: 0.0,
            paint: None,
            text_fx: None,
            z: 0,
            anchor: 0,
            placement: 0,
            offset: 0.0,
            fx: 0.0,
            fy: 0.0,
            root_index: 0,
            scroll_x: 0.0,
            scroll_y: 0.0,
            pref_w: 0.0,
            pref_h: 0.0,
            minc_w: 0.0,
            minc_h: 0.0,
            rect: Rect::default(),
            content_w: 0.0,
            content_h: 0.0,
            text_lines: 0,
            lines: Vec::new(),
            grid_cols: 0,
            clip_out: [0.0, 0.0],
        }
    }
}

#[inline]
fn clamp_size(mut v: f32, lo: f32, hi: f32) -> f32 {
    if v > hi {
        v = hi;
    }
    if v < lo {
        v = lo;
    }
    v
}

fn eff_align(parent: &Node, child: &Node) -> i32 {
    let pa = if parent.align != 0 {
        parent.align as i32
    } else if parent.dir == ROW {
        A_CENTER
    } else if parent.dir == STACK {
        A_START
    } else {
        A_STRETCH
    };
    if child.self_align == ALIGN_NOSTRETCH {
        return if pa == A_STRETCH { A_START } else { pa };
    }
    if child.self_align != 0 {
        return child.self_align as i32;
    }
    pa
}

#[inline]
fn text_line_px(n: &Node) -> f32 {
    n.font_size * n.line_height
}

fn grid_cols(n: &Node) -> i32 {
    if n.grid_cols > 0 {
        n.grid_cols
    } else if n.columns > 0 {
        n.columns
    } else {
        1
    }
}

impl Ctx {
    #[inline]
    pub(crate) fn node(&mut self, i: i32) -> &mut Node {
        &mut self.nodes[i as usize]
    }

    pub(crate) fn current(&self) -> i32 {
        *self.parents.last().unwrap_or(&-1)
    }

    pub(crate) fn node_new(&mut self, id: Id) -> i32 {
        let idx = self.nodes.len() as i32;
        let parent = self.current();
        self.nodes.push(Node::new(id, parent));
        if parent >= 0 {
            let last = self.nodes[parent as usize].last;
            if last >= 0 {
                self.nodes[last as usize].next = idx;
            } else {
                self.nodes[parent as usize].first = idx;
            }
            let p = &mut self.nodes[parent as usize];
            p.last = idx;
            p.child_count += 1;
        }
        self.last_node = idx;
        idx
    }

    pub(crate) fn open(&mut self, node: i32) -> i32 {
        if self.parents.len() < PARENT_STACK {
            self.parents.push(node);
        }
        node
    }

    pub(crate) fn close(&mut self) {
        self.parents.pop();
    }

    pub(crate) fn auto_id(&mut self) -> Id {
        let d = self.id_depth;
        let slot = if d < crate::ctx::ID_STACK {
            d
        } else {
            crate::ctx::ID_STACK - 1
        };
        let c = self.auto_counter[slot];
        self.auto_counter[slot] += 1;
        let seed = if d > 0 {
            self.id_stack[d - 1]
        } else {
            0x51ED270B
        };
        let cur = self.current();
        let key = [
            c as u32,
            if cur >= 0 {
                self.nodes[cur as usize].id
            } else {
                0
            },
        ];
        hash_u32s(&key, seed)
    }

    pub(crate) fn apply_box(&mut self, i: i32, b: &Boxed) {
        let border_default = self.c(Token::Border);
        let bg = self.color_of(b.bg);
        let bc = if b.border_color.is_set() {
            self.color_of(b.border_color)
        } else {
            border_default
        };
        let n = self.node(i);
        n.dir = b.dir as u8;
        n.w = b.width;
        n.h = b.height;
        if b.min_width > 0.0 {
            n.min_w = b.min_width;
        }
        if b.max_width > 0.0 {
            n.max_w = b.max_width;
        }
        if b.min_height > 0.0 {
            n.min_h = b.min_height;
        }
        if b.max_height > 0.0 {
            n.max_h = b.max_height;
        }
        let px = if b.pad_x > 0.0 { b.pad_x } else { b.pad };
        let py = if b.pad_y > 0.0 { b.pad_y } else { b.pad };
        n.pad[0] = if b.pad_top > 0.0 { b.pad_top } else { py };
        n.pad[1] = if b.pad_right > 0.0 { b.pad_right } else { px };
        n.pad[2] = if b.pad_bottom > 0.0 { b.pad_bottom } else { py };
        n.pad[3] = if b.pad_left > 0.0 { b.pad_left } else { px };
        n.pad = b.padding.over(n.pad);
        n.gap = b.gap;
        n.columns = b.columns;
        if b.min_column_width > 0.0 {
            n.col_min = b.min_column_width;
        }
        if b.wrap && b.dir == Dir::Row {
            n.flags |= NF_ROW_WRAP;
        }
        n.align = b.align as u8;
        n.justify = b.justify as u8;
        n.bg = bg;
        n.border = b.border;
        n.border_color = bc;
        let r = b.radius;
        n.radius.tl = if b.radius_tl > 0.0 { b.radius_tl } else { r };
        n.radius.tr = if b.radius_tr > 0.0 { b.radius_tr } else { r };
        n.radius.br = if b.radius_br > 0.0 { b.radius_br } else { r };
        n.radius.bl = if b.radius_bl > 0.0 { b.radius_bl } else { r };
        n.elevation = b.elevation;
        n.elevation_alpha = 1.0;
        if b.clip {
            n.flags |= NF_CLIP;
        }
        if b.opacity > 0.0 {
            n.opacity = b.opacity;
        }
    }

    pub(crate) fn leaf(&mut self, id: Id, w: Size, h: Size) -> i32 {
        let i = self.node_new(id);
        let n = self.node(i);
        n.w = w;
        n.h = h;
        i
    }

    /// Width for a component with a default size: `requested` when set,
    /// otherwise `def` while there is room, shrinking in narrow containers.
    pub(crate) fn soft_width(&mut self, i: i32, requested: Size, def: f32) {
        let n = self.node(i);
        if requested.kind != SizeKind::Fit {
            n.w = requested;
            return;
        }
        n.w = FIT;
        n.pref_hint = def;
        n.self_align = ALIGN_NOSTRETCH;
    }

    pub(crate) fn text_node(
        &mut self,
        text: &[u8],
        font: Font,
        size: f32,
        color: Color,
        wrap: bool,
    ) -> i32 {
        let i = self.node_new(0);
        let range = self.arena_str(text);
        let color = self.color_of(color);
        let n = self.node(i);
        n.flags |= NF_TEXT | if wrap { NF_WRAP } else { 0 };
        n.text = range;
        n.font = font;
        n.font_size = size;
        n.text_color = color;
        i
    }

    pub(crate) fn float_begin(
        &mut self,
        id: Id,
        z: i32,
        anchor: Id,
        placement: u8,
        offset: f32,
    ) -> i32 {
        let saved = std::mem::take(&mut self.parents);
        let i = self.node_new(id);
        self.parents = saved;
        let ri = self.float_roots.len() as i32;
        let n = self.node(i);
        n.flags |= NF_FLOATING;
        n.z = z;
        n.anchor = anchor;
        n.placement = placement;
        n.offset = offset;
        n.root_index = ri;
        self.float_roots.push(i);
        self.open(i);
        if self.layer_stack.len() < 32 {
            self.layer_stack.push(self.current_layer);
        }
        self.current_layer = id;
        i
    }

    pub(crate) fn float_end(&mut self) {
        self.close();
        if let Some(l) = self.layer_stack.pop() {
            self.current_layer = l;
        }
    }

    pub(crate) fn absolute(&mut self, id: Id, x: f32, y: f32, w: f32, h: f32) -> i32 {
        let parent = self.current();
        let saved = std::mem::take(&mut self.parents);
        let i = self.node_new(id);
        self.parents = saved;
        {
            let n = self.node(i);
            n.flags |= NF_ABSOLUTE;
            n.parent = parent;
            n.fx = x;
            n.fy = y;
            n.w = px(w);
            n.h = px(h);
        }
        if parent >= 0 {
            let al = self.nodes[parent as usize].abs_last;
            if al >= 0 {
                self.nodes[al as usize].next = i;
            } else {
                self.nodes[parent as usize].abs_first = i;
            }
            self.nodes[parent as usize].abs_last = i;
        }
        i
    }

    // ---- public containers ----

    pub fn box_begin(&mut self, b: &Boxed) -> Id {
        let mut id = b.id.map(|s| self.make_id(s)).unwrap_or(0);
        if b.scroll_x || b.scroll_y {
            if id == 0 {
                id = self.auto_id();
            }
            self.scroll_begin_ex(id, b, b.scroll_x);
            return id;
        }
        let i = self.node_new(id);
        self.apply_box(i, b);
        self.open(i);
        id
    }

    pub fn box_end(&mut self) {
        let cur = self.current();
        if cur >= 0 && (self.nodes[cur as usize].flags & (NF_SCROLL_X | NF_SCROLL_Y)) != 0 {
            self.scroll_end_ex();
            return;
        }
        self.close();
    }

    pub fn row_begin(&mut self, b: &Boxed) -> Id {
        let mut o = *b;
        o.dir = Dir::Row;
        self.box_begin(&o)
    }

    pub fn column_begin(&mut self, b: &Boxed) -> Id {
        let mut o = *b;
        o.dir = Dir::Column;
        self.box_begin(&o)
    }

    /// A container; `b.dir` picks the direction.
    pub fn boxed<R>(&mut self, b: Boxed, f: impl FnOnce(&mut Ctx) -> R) -> R {
        self.box_begin(&b);
        let r = f(self);
        self.box_end();
        r
    }
    pub fn row<R>(&mut self, b: Boxed, f: impl FnOnce(&mut Ctx) -> R) -> R {
        self.row_begin(&b);
        let r = f(self);
        self.box_end();
        r
    }
    pub fn column<R>(&mut self, b: Boxed, f: impl FnOnce(&mut Ctx) -> R) -> R {
        self.column_begin(&b);
        let r = f(self);
        self.box_end();
        r
    }

    /// Flexible space.
    pub fn spacer(&mut self) {
        let cur = self.current();
        let row = cur >= 0 && self.nodes[cur as usize].dir == ROW;
        self.leaf(
            0,
            if row { FILL } else { FIT },
            if row { FIT } else { FILL },
        );
    }

    /// Fixed space.
    pub fn gap(&mut self, size: f32) {
        let cur = self.current();
        let row = cur >= 0 && self.nodes[cur as usize].dir == ROW;
        let i = self.leaf(
            0,
            if row { px(size) } else { px(0.0) },
            if row { px(0.0) } else { px(size) },
        );
        self.node(i).self_align = Align::Start as u8;
    }

    /// Hairline, follows the parent direction.
    pub fn separator(&mut self) {
        let cur = self.current();
        let row = cur >= 0 && self.nodes[cur as usize].dir == ROW;
        let i = self.leaf(
            0,
            if row { px(1.0) } else { FILL },
            if row { FILL } else { px(1.0) },
        );
        let bc = self.c(Token::Border);
        let n = self.node(i);
        n.bg = bc;
        n.self_align = Align::Stretch as u8;
    }

    // ---- layout ----

    fn multiline(&self, i: usize) -> bool {
        let n = &self.nodes[i];
        if n.flags & NF_ROW_WRAP == 0 || n.first < 0 {
            return false;
        }
        let mut c = self.nodes[n.first as usize].next;
        while c >= 0 {
            if self.nodes[c as usize].flags & NF_LINE_START != 0 {
                return true;
            }
            c = self.nodes[c as usize].next;
        }
        false
    }

    fn line_count(&self, c: i32) -> i32 {
        let mut k = 0;
        let mut i = c;
        while i >= 0 && (i == c || self.nodes[i as usize].flags & NF_LINE_START == 0) {
            k += 1;
            i = self.nodes[i as usize].next;
        }
        k
    }

    fn measure_w(&mut self, i: usize, arena: &[u8]) {
        let mut c = self.nodes[i].first;
        while c >= 0 {
            self.measure_w(c as usize, arena);
            c = self.nodes[c as usize].next;
        }
        let mut c = self.nodes[i].abs_first;
        while c >= 0 {
            self.measure_w(c as usize, arena);
            c = self.nodes[c as usize].next;
        }
        let (mut pref, mut minc);
        if self.nodes[i].flags & NF_TEXT != 0 {
            let n = &self.nodes[i];
            let (font, fs, flags) = (n.font, n.font_size, n.flags);
            let t = &arena[n.text.0 as usize..(n.text.0 + n.text.1) as usize];
            pref = self.text_width(font, fs, t, flags & NF_TABULAR != 0);
            minc = if flags & NF_WRAP != 0 {
                self.text_min_width(font, fs, t)
            } else {
                fmin(pref, fs * 2.5)
            };
            pref = (pref * 4.0).ceil() / 4.0;
            minc = (minc * 4.0).ceil() / 4.0;
        } else {
            let mut count = 0;
            let (mut sum, mut sum_min, mut mx, mut mx_min) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            let mut c = self.nodes[i].first;
            while c >= 0 {
                let ch = &self.nodes[c as usize];
                c = ch.next;
                if ch.flags & NF_ABSOLUTE != 0 {
                    continue;
                }
                let (mut cp, mut cm) = match ch.w.kind {
                    SizeKind::Fixed => (ch.w.value, ch.w.value),
                    SizeKind::Percent => (0.0, ch.minc_w),
                    _ => (ch.pref_w, ch.minc_w),
                };
                cp = clamp_size(cp, ch.min_w, ch.max_w);
                cm = clamp_size(cm, ch.min_w, ch.max_w);
                sum += cp;
                sum_min += cm;
                if cp > mx {
                    mx = cp;
                }
                if cm > mx_min {
                    mx_min = cm;
                }
                count += 1;
            }
            let n = &self.nodes[i];
            let gaps = if count > 1 {
                n.gap * (count - 1) as f32
            } else {
                0.0
            };
            if n.dir == ROW {
                pref = sum + gaps;
                minc = if n.flags & NF_ROW_WRAP != 0 {
                    mx_min
                } else {
                    sum_min + gaps
                };
            } else if n.dir == GRID {
                let mut cols = if n.columns > 0 { n.columns } else { 1 };
                if n.col_min > 0.0 {
                    cols = if n.columns > 0 {
                        n.columns
                    } else if count > 0 {
                        count
                    } else {
                        1
                    };
                    let cg = if cols > 1 {
                        n.gap * (cols - 1) as f32
                    } else {
                        0.0
                    };
                    pref = fmax(mx, n.col_min) * cols as f32 + cg;
                    minc = mx_min;
                } else {
                    let cg = if cols > 1 {
                        n.gap * (cols - 1) as f32
                    } else {
                        0.0
                    };
                    pref = mx * cols as f32 + cg;
                    minc = mx_min * cols as f32 + cg;
                }
            } else {
                pref = mx;
                minc = mx_min;
            }
            let padw = n.pad[1] + n.pad[3];
            pref += padw;
            minc += padw;
            if n.flags & (NF_SCROLL_X | NF_SHRINK) != 0 {
                minc = padw;
            }
        }
        let n = &mut self.nodes[i];
        if n.pref_hint > 0.0 && n.w.kind == SizeKind::Fit {
            pref = n.pref_hint;
            minc = fmin(minc, pref);
        }
        if n.flags & NF_KEEP_W != 0 {
            minc = pref;
        }
        if n.w.kind == SizeKind::Fixed {
            pref = n.w.value;
            minc = n.w.value;
        }
        n.pref_w = clamp_size(pref, n.min_w, n.max_w);
        n.minc_w = clamp_size(fmin(minc, n.pref_w), n.min_w, n.max_w);
    }

    /// Distributes `inner` along a main axis (flex grow / shrink).
    fn distribute(
        &mut self,
        n_i: usize,
        first: i32,
        count: i32,
        inner: f32,
        horizontal: bool,
        can_shrink: bool,
    ) {
        if count <= 0 {
            return;
        }
        let gap = self.nodes[n_i].gap;
        let gaps = if count > 1 {
            gap * (count - 1) as f32
        } else {
            0.0
        };
        let avail = inner - gaps;
        let mut used = 0.0f32;
        let mut grow_total = 0.0f32;
        let sz = |ch: &Node| if horizontal { ch.w } else { ch.h };
        let mn = |ch: &Node| {
            if horizontal {
                fmax(ch.minc_w, ch.min_w)
            } else {
                fmax(ch.minc_h, ch.min_h)
            }
        };
        let mxv = |ch: &Node| if horizontal { ch.max_w } else { ch.max_h };
        fn dst(ch: &mut Node, horizontal: bool) -> &mut f32 {
            if horizontal {
                &mut ch.rect.w
            } else {
                &mut ch.rect.h
            }
        }
        let mut c = first;
        let mut k = 0;
        while c >= 0 && k < count {
            let ch = &mut self.nodes[c as usize];
            let s = sz(ch);
            let mut v = match s.kind {
                SizeKind::Fixed => s.value,
                SizeKind::Percent => inner * s.value / 100.0,
                SizeKind::Grow => {
                    grow_total += if s.value > 0.0 { s.value } else { 1.0 };
                    0.0
                }
                SizeKind::Fit => {
                    if horizontal {
                        ch.pref_w
                    } else {
                        ch.pref_h
                    }
                }
            };
            if s.kind != SizeKind::Grow {
                v = clamp_size(v, if horizontal { ch.min_w } else { ch.min_h }, mxv(ch));
            }
            *dst(ch, horizontal) = v;
            used += v;
            c = ch.next;
            k += 1;
        }
        let mut free_space = avail - used;
        if grow_total > 0.0 {
            let mut remaining = if free_space > 0.0 { free_space } else { 0.0 };
            let mut frozen = vec![false; count as usize];
            for _pass in 0..6 {
                let per = if grow_total > 0.0 {
                    remaining / grow_total
                } else {
                    0.0
                };
                let mut any = false;
                let mut c = first;
                let mut k = 0;
                while c >= 0 && k < count {
                    let ch = &mut self.nodes[c as usize];
                    let s = sz(ch);
                    if s.kind == SizeKind::Grow && !frozen[k as usize] {
                        let wgt = if s.value > 0.0 { s.value } else { 1.0 };
                        let mut v = per * wgt;
                        let (lo, hi) = (mn(ch), mxv(ch));
                        if v < lo || v > hi {
                            v = if v < lo { lo } else { hi };
                            frozen[k as usize] = true;
                            any = true;
                            remaining -= v;
                            grow_total -= wgt;
                        }
                        *dst(ch, horizontal) = v;
                    }
                    c = ch.next;
                    k += 1;
                }
                if !any {
                    break;
                }
                if remaining < 0.0 {
                    remaining = 0.0;
                }
            }
            used = 0.0;
            let mut c = first;
            let mut k = 0;
            while c >= 0 && k < count {
                let ch = &mut self.nodes[c as usize];
                used += *dst(ch, horizontal);
                c = ch.next;
                k += 1;
            }
            free_space = avail - used;
        }
        if free_space < -0.01 && can_shrink {
            let mut pass = 0;
            while pass < 3 && free_space < -0.01 {
                pass += 1;
                let mut shrinkable = 0.0f32;
                let mut c = first;
                let mut k = 0;
                while c >= 0 && k < count {
                    let ch = &mut self.nodes[c as usize];
                    let s = sz(ch);
                    if s.kind != SizeKind::Fixed && s.kind != SizeKind::Percent {
                        let lo = mn(ch);
                        let cur = *dst(ch, horizontal);
                        if cur > lo {
                            shrinkable += cur - lo;
                        }
                    }
                    c = ch.next;
                    k += 1;
                }
                if shrinkable <= 0.0 {
                    break;
                }
                let kf = fmin(1.0, -free_space / shrinkable);
                let mut c = first;
                let mut k = 0;
                while c >= 0 && k < count {
                    let ch = &mut self.nodes[c as usize];
                    let s = sz(ch);
                    if s.kind != SizeKind::Fixed && s.kind != SizeKind::Percent {
                        let lo = mn(ch);
                        let d = dst(ch, horizontal);
                        if *d > lo {
                            let dd = (*d - lo) * kf;
                            *d -= dd;
                            free_space += dd;
                        }
                    }
                    c = ch.next;
                    k += 1;
                }
            }
        }
    }

    fn resolve_w(&mut self, i: usize) {
        let (dir, flags, first, child_count, gap, columns, col_min) = {
            let n = &self.nodes[i];
            (
                n.dir,
                n.flags,
                n.first,
                n.child_count,
                n.gap,
                n.columns,
                n.col_min,
            )
        };
        let mut inner = self.nodes[i].rect.w - self.nodes[i].pad[1] - self.nodes[i].pad[3];
        if inner < 0.0 {
            inner = 0.0;
        }
        if dir == ROW && flags & NF_ROW_WRAP != 0 {
            let mut c = first;
            while c >= 0 {
                let start = c;
                let mut count = 0;
                let mut used = 0.0f32;
                while c >= 0 {
                    let ch = &mut self.nodes[c as usize];
                    ch.flags &= !NF_LINE_START;
                    let mut b = match ch.w.kind {
                        SizeKind::Fixed => ch.w.value,
                        SizeKind::Percent => inner * ch.w.value / 100.0,
                        SizeKind::Grow => fmax(ch.minc_w, ch.min_w),
                        SizeKind::Fit => ch.pref_w,
                    };
                    b = clamp_size(b, ch.min_w, ch.max_w);
                    let need = if count > 0 { used + gap + b } else { b };
                    if count > 0 && need > inner + 0.01 {
                        break;
                    }
                    used = need;
                    count += 1;
                    c = ch.next;
                }
                self.nodes[start as usize].flags |= NF_LINE_START;
                self.distribute(i, start, count, inner, true, true);
            }
        } else if dir == ROW {
            self.distribute(i, first, child_count, inner, true, flags & NF_SCROLL_X == 0);
        } else if dir == GRID {
            let mut cols = if columns > 0 { columns } else { 1 };
            if col_min > 0.0 {
                let most = if columns > 0 {
                    columns
                } else if child_count > 0 {
                    child_count
                } else {
                    1
                };
                cols = ((inner + gap) / (col_min + gap)).floor() as i32;
                if cols > most {
                    cols = most;
                }
                if cols < 1 {
                    cols = 1;
                }
            }
            self.nodes[i].grid_cols = cols;
            let mut cell = (inner - gap * (cols - 1) as f32) / cols as f32;
            if cell < 0.0 {
                cell = 0.0;
            }
            let mut c = first;
            while c >= 0 {
                let ch = &mut self.nodes[c as usize];
                ch.rect.w = if ch.w.kind == SizeKind::Fixed {
                    ch.w.value
                } else if ch.pref_hint > 0.0 {
                    fmax(ch.minc_w, fmin(ch.pref_w, cell))
                } else {
                    cell
                };
                c = ch.next;
            }
        } else {
            let sx = flags & NF_SCROLL_X != 0;
            let mut c = first;
            while c >= 0 {
                let al = eff_align(&self.nodes[i], &self.nodes[c as usize]);
                let ch = &mut self.nodes[c as usize];
                let v = match ch.w.kind {
                    SizeKind::Fixed => ch.w.value,
                    SizeKind::Percent => inner * ch.w.value / 100.0,
                    SizeKind::Grow => {
                        if sx {
                            fmax(inner, ch.pref_w)
                        } else {
                            inner
                        }
                    }
                    SizeKind::Fit => {
                        if al == A_STRETCH {
                            if sx {
                                fmax(inner, ch.pref_w)
                            } else {
                                inner
                            }
                        } else if sx {
                            ch.pref_w
                        } else {
                            fmax(ch.minc_w, fmin(ch.pref_w, inner))
                        }
                    }
                };
                ch.rect.w = clamp_size(v, ch.min_w, ch.max_w);
                c = ch.next;
            }
        }
        let mut c = self.nodes[i].first;
        while c >= 0 {
            self.resolve_w(c as usize);
            c = self.nodes[c as usize].next;
        }
        let mut c = self.nodes[i].abs_first;
        while c >= 0 {
            let ch = &mut self.nodes[c as usize];
            ch.rect.w = if ch.w.kind == SizeKind::Fixed {
                ch.w.value
            } else {
                ch.pref_w
            };
            self.resolve_w(c as usize);
            c = self.nodes[c as usize].next;
        }
    }

    fn measure_h(&mut self, i: usize, arena: &[u8]) {
        let mut c = self.nodes[i].first;
        while c >= 0 {
            self.measure_h(c as usize, arena);
            c = self.nodes[c as usize].next;
        }
        let mut c = self.nodes[i].abs_first;
        while c >= 0 {
            self.measure_h(c as usize, arena);
            c = self.nodes[c as usize].next;
        }
        let (mut pref, mut minc);
        if self.nodes[i].flags & NF_TEXT != 0 {
            let n = &self.nodes[i];
            let t = &arena[n.text.0 as usize..(n.text.0 + n.text.1) as usize];
            let lines;
            if n.flags & NF_WRAP != 0 {
                let (font, fs, w) = (n.font, n.font_size, n.rect.w + 0.5);
                let ls = self.text_wrap(font, fs, t, w);
                lines = (ls.len() as i32).max(1);
                self.nodes[i].lines = ls;
            } else {
                lines = 1 + t.iter().filter(|&&b| b == b'\n').count() as i32;
            }
            let n = &mut self.nodes[i];
            n.text_lines = lines;
            pref = text_line_px(n) * lines as f32;
            minc = pref;
        } else {
            let (mut sum, mut sum_min, mut mx, mut mx_min) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            let dir = self.nodes[i].dir;
            if dir == GRID || self.multiline(i) {
                let grid = dir == GRID;
                let cols = grid_cols(&self.nodes[i]);
                let mut k = 0;
                let mut row_max = 0.0f32;
                let mut rows = 0;
                let mut c = self.nodes[i].first;
                while c >= 0 {
                    let ch = &self.nodes[c as usize];
                    let ph = if ch.h.kind == SizeKind::Fixed {
                        ch.h.value
                    } else {
                        ch.pref_h
                    };
                    if ph > row_max {
                        row_max = ph;
                    }
                    let end = if grid {
                        k % cols == cols - 1
                    } else {
                        ch.next >= 0 && self.nodes[ch.next as usize].flags & NF_LINE_START != 0
                    };
                    if end || ch.next < 0 {
                        sum += row_max;
                        row_max = 0.0;
                        rows += 1;
                    }
                    c = ch.next;
                    k += 1;
                }
                pref = sum
                    + if rows > 1 {
                        self.nodes[i].gap * (rows - 1) as f32
                    } else {
                        0.0
                    };
                minc = pref;
            } else {
                let mut count = 0;
                let mut c = self.nodes[i].first;
                while c >= 0 {
                    let ch = &self.nodes[c as usize];
                    c = ch.next;
                    if ch.flags & NF_ABSOLUTE != 0 {
                        continue;
                    }
                    let (mut cp, mut cm) = match ch.h.kind {
                        SizeKind::Fixed => (ch.h.value, ch.h.value),
                        SizeKind::Percent => (0.0, ch.min_h),
                        _ => (ch.pref_h, ch.minc_h),
                    };
                    cp = clamp_size(cp, ch.min_h, ch.max_h);
                    cm = clamp_size(cm, ch.min_h, ch.max_h);
                    sum += cp;
                    sum_min += cm;
                    if cp > mx {
                        mx = cp;
                    }
                    if cm > mx_min {
                        mx_min = cm;
                    }
                    count += 1;
                }
                let gaps = if count > 1 {
                    self.nodes[i].gap * (count - 1) as f32
                } else {
                    0.0
                };
                if dir == COLUMN {
                    pref = sum + gaps;
                    minc = sum_min + gaps;
                } else {
                    pref = mx;
                    minc = mx_min;
                }
            }
            let n = &self.nodes[i];
            let padh = n.pad[0] + n.pad[2];
            pref += padh;
            minc += padh;
            if n.flags & (NF_SCROLL_Y | NF_SHRINK) != 0 {
                minc = padh;
            }
        }
        let n = &mut self.nodes[i];
        if n.h.kind == SizeKind::Fixed {
            pref = n.h.value;
            minc = n.h.value;
        }
        n.pref_h = clamp_size(pref, n.min_h, n.max_h);
        n.minc_h = clamp_size(fmin(minc, n.pref_h), n.min_h, n.max_h);
    }

    fn resolve_h(&mut self, i: usize) {
        let (dir, flags, first, child_count) = {
            let n = &self.nodes[i];
            (n.dir, n.flags, n.first, n.child_count)
        };
        let mut inner = self.nodes[i].rect.h - self.nodes[i].pad[0] - self.nodes[i].pad[2];
        if inner < 0.0 {
            inner = 0.0;
        }
        let sy = flags & NF_SCROLL_Y != 0;
        if dir == COLUMN {
            if sy {
                let mut c = first;
                while c >= 0 {
                    let ch = &mut self.nodes[c as usize];
                    let mut v = if ch.h.kind == SizeKind::Fixed {
                        ch.h.value
                    } else {
                        ch.pref_h
                    };
                    if ch.h.kind == SizeKind::Grow && child_count == 1 {
                        v = fmax(v, inner);
                    }
                    ch.rect.h = clamp_size(v, ch.min_h, ch.max_h);
                    c = ch.next;
                }
            } else {
                self.distribute(i, first, child_count, inner, false, true);
            }
        } else if dir == GRID {
            let cols = grid_cols(&self.nodes[i]);
            let mut first_in_row = first;
            let mut k = 0;
            let mut row_max = 0.0f32;
            let mut c = first;
            while c >= 0 {
                let (ph, next) = {
                    let ch = &self.nodes[c as usize];
                    (
                        if ch.h.kind == SizeKind::Fixed {
                            ch.h.value
                        } else {
                            ch.pref_h
                        },
                        ch.next,
                    )
                };
                if ph > row_max {
                    row_max = ph;
                }
                if k % cols == cols - 1 || next < 0 {
                    let mut r = first_in_row;
                    while r >= 0 {
                        let rc = &mut self.nodes[r as usize];
                        rc.rect.h = if rc.h.kind == SizeKind::Fixed {
                            rc.h.value
                        } else {
                            row_max
                        };
                        if r == c {
                            break;
                        }
                        r = rc.next;
                    }
                    first_in_row = next;
                    row_max = 0.0;
                }
                c = next;
                k += 1;
            }
        } else if self.multiline(i) {
            let mut c = first;
            while c >= 0 {
                let count = self.line_count(c);
                let mut line_h = 0.0f32;
                let mut j = c;
                for _ in 0..count {
                    let ch = &self.nodes[j as usize];
                    line_h = fmax(
                        line_h,
                        if ch.h.kind == SizeKind::Fixed {
                            ch.h.value
                        } else {
                            ch.pref_h
                        },
                    );
                    j = ch.next;
                }
                for _ in 0..count {
                    let al = eff_align(&self.nodes[i], &self.nodes[c as usize]);
                    let ch = &mut self.nodes[c as usize];
                    let v = match ch.h.kind {
                        SizeKind::Fixed => ch.h.value,
                        SizeKind::Percent => line_h * ch.h.value / 100.0,
                        SizeKind::Grow => line_h,
                        SizeKind::Fit => {
                            if al == A_STRETCH {
                                line_h
                            } else {
                                ch.pref_h
                            }
                        }
                    };
                    ch.rect.h = clamp_size(v, ch.min_h, ch.max_h);
                    c = ch.next;
                }
            }
        } else {
            let mut c = first;
            while c >= 0 {
                let al = if dir == STACK {
                    if self.nodes[c as usize].self_align == Align::Stretch as u8 {
                        A_STRETCH
                    } else {
                        A_START
                    }
                } else {
                    eff_align(&self.nodes[i], &self.nodes[c as usize])
                };
                let ch = &mut self.nodes[c as usize];
                let v = match ch.h.kind {
                    SizeKind::Fixed => ch.h.value,
                    SizeKind::Percent => inner * ch.h.value / 100.0,
                    SizeKind::Grow => {
                        if sy {
                            fmax(inner, ch.pref_h)
                        } else {
                            inner
                        }
                    }
                    SizeKind::Fit => {
                        if al == A_STRETCH && !sy {
                            inner
                        } else {
                            ch.pref_h
                        }
                    }
                };
                ch.rect.h = clamp_size(v, ch.min_h, ch.max_h);
                c = ch.next;
            }
        }
        let mut c = self.nodes[i].first;
        while c >= 0 {
            self.resolve_h(c as usize);
            c = self.nodes[c as usize].next;
        }
        let mut c = self.nodes[i].abs_first;
        while c >= 0 {
            let ch = &mut self.nodes[c as usize];
            ch.rect.h = if ch.h.kind == SizeKind::Fixed {
                ch.h.value
            } else {
                ch.pref_h
            };
            self.resolve_h(c as usize);
            c = self.nodes[c as usize].next;
        }
    }

    fn record_rect(&mut self, i: usize) {
        let (id, r) = (self.nodes[i].id, self.nodes[i].rect);
        if id == 0 {
            return;
        }
        let e = self.state_entry(id);
        e.rect = r;
        e.has_rect = true;
    }

    fn place(&mut self, i: usize) {
        self.record_rect(i);
        let (ox, oy, iw, ih, count, dir, justify, gap0, first) = {
            let n = &self.nodes[i];
            (
                n.rect.x + n.pad[3] - n.scroll_x,
                n.rect.y + n.pad[0] - n.scroll_y,
                n.rect.w - n.pad[1] - n.pad[3],
                n.rect.h - n.pad[0] - n.pad[2],
                n.child_count,
                n.dir,
                n.justify,
                n.gap,
                n.first,
            )
        };
        let (mut max_r, mut max_b) = (0.0f32, 0.0f32);
        if count > 0 {
            if self.multiline(i) {
                let mut y = 0.0f32;
                let mut c = first;
                while c >= 0 {
                    let lc = self.line_count(c);
                    let (mut total, mut line_h) = (0.0f32, 0.0f32);
                    let mut j = c;
                    for _ in 0..lc {
                        total += self.nodes[j as usize].rect.w;
                        line_h = fmax(line_h, self.nodes[j as usize].rect.h);
                        j = self.nodes[j as usize].next;
                    }
                    let mut gap = gap0;
                    let mut pos = 0.0f32;
                    total += if lc > 1 { gap * (lc - 1) as f32 } else { 0.0 };
                    let free_space = iw - total;
                    if free_space > 0.0 {
                        match justify {
                            1 => pos = free_space * 0.5,
                            2 => pos = free_space,
                            3 => {
                                if lc > 1 {
                                    gap += free_space / (lc - 1) as f32
                                }
                            }
                            4 => {
                                pos = free_space / lc as f32 * 0.5;
                                gap += free_space / lc as f32;
                            }
                            _ => {}
                        }
                    }
                    for _ in 0..lc {
                        let al = eff_align(&self.nodes[i], &self.nodes[c as usize]);
                        let ch = &mut self.nodes[c as usize];
                        let mut cpos = 0.0;
                        if al == A_CENTER {
                            cpos = (line_h - ch.rect.h) * 0.5;
                        } else if al == A_END {
                            cpos = line_h - ch.rect.h;
                        }
                        ch.rect.x = ox + pos;
                        ch.rect.y = oy + y + cpos;
                        pos += ch.rect.w + gap;
                        c = ch.next;
                    }
                    y += line_h + gap0;
                }
            } else if dir == ROW || dir == COLUMN {
                let row = dir == ROW;
                let mut total = 0.0f32;
                let mut c = first;
                while c >= 0 {
                    let ch = &self.nodes[c as usize];
                    total += if row { ch.rect.w } else { ch.rect.h };
                    c = ch.next;
                }
                let mut gap = gap0;
                total += if count > 1 {
                    gap * (count - 1) as f32
                } else {
                    0.0
                };
                let free_space = (if row { iw } else { ih }) - total;
                let mut pos = 0.0f32;
                if free_space > 0.0 {
                    match justify {
                        1 => pos = free_space * 0.5,
                        2 => pos = free_space,
                        3 => {
                            if count > 1 {
                                gap += free_space / (count - 1) as f32
                            }
                        }
                        4 => {
                            pos = free_space / count as f32 * 0.5;
                            gap += free_space / count as f32;
                        }
                        _ => {}
                    }
                }
                let mut c = first;
                while c >= 0 {
                    let al = eff_align(&self.nodes[i], &self.nodes[c as usize]);
                    let ch = &mut self.nodes[c as usize];
                    let cross_avail = if row { ih } else { iw };
                    let csize = if row { ch.rect.h } else { ch.rect.w };
                    let mut cpos = 0.0;
                    if al == A_CENTER {
                        cpos = (cross_avail - csize) * 0.5;
                    } else if al == A_END {
                        cpos = cross_avail - csize;
                    }
                    if row {
                        ch.rect.x = ox + pos;
                        ch.rect.y = oy + cpos;
                        pos += ch.rect.w + gap;
                    } else {
                        ch.rect.x = ox + cpos;
                        ch.rect.y = oy + pos;
                        pos += ch.rect.h + gap;
                    }
                    c = ch.next;
                }
            } else if dir == STACK {
                let nalign = self.nodes[i].align;
                let mut c = first;
                while c >= 0 {
                    let ch = &mut self.nodes[c as usize];
                    let al = if ch.self_align != 0 && ch.self_align != ALIGN_NOSTRETCH {
                        ch.self_align as i32
                    } else if nalign != 0 {
                        nalign as i32
                    } else {
                        A_START
                    };
                    let (mut x, mut y) = (ox, oy);
                    if al == A_CENTER {
                        x = ox + (iw - ch.rect.w) * 0.5;
                    } else if al == A_END {
                        x = ox + iw - ch.rect.w;
                    }
                    if justify == Justify::Center as u8 {
                        y = oy + (ih - ch.rect.h) * 0.5;
                    } else if justify == Justify::End as u8 {
                        y = oy + ih - ch.rect.h;
                    }
                    ch.rect.x = x;
                    ch.rect.y = y;
                    c = ch.next;
                }
            } else if dir == GRID {
                let cols = grid_cols(&self.nodes[i]);
                let cell = (iw - gap0 * (cols - 1) as f32) / cols as f32;
                let mut k = 0;
                let (mut y, mut row_h) = (oy, 0.0f32);
                let mut c = first;
                while c >= 0 {
                    let ch = &mut self.nodes[c as usize];
                    let col = k % cols;
                    if col == 0 && k > 0 {
                        y += row_h + gap0;
                        row_h = 0.0;
                    }
                    ch.rect.x = ox + (cell + gap0) * col as f32;
                    ch.rect.y = y;
                    if ch.rect.h > row_h {
                        row_h = ch.rect.h;
                    }
                    c = ch.next;
                    k += 1;
                }
            }
            let mut c = first;
            while c >= 0 {
                let ch = &self.nodes[c as usize];
                let r = ch.rect.x + ch.rect.w - ox;
                let b = ch.rect.y + ch.rect.h - oy;
                if r > max_r {
                    max_r = r;
                }
                if b > max_b {
                    max_b = b;
                }
                c = ch.next;
            }
        }
        let (id, flags, rw, rh) = {
            let n = &mut self.nodes[i];
            n.content_w = max_r + n.pad[1] + n.pad[3];
            n.content_h = max_b + n.pad[0] + n.pad[2];
            (n.id, n.flags, n.rect.w, n.rect.h)
        };
        if flags & (NF_SCROLL_X | NF_SCROLL_Y) != 0 {
            let (cw, chh) = (self.nodes[i].content_w, self.nodes[i].content_h);
            // The offset was clamped against LAST frame's size. If the content shrank since (a
            // height animating near the end), clamp it now and move the children, or this frame
            // shows a gap past the end and the next slides back: the view shakes.
            let (sx, sy) = (self.nodes[i].scroll_x, self.nodes[i].scroll_y);
            let over_x = fmax(0.0, sx - fmax(0.0, cw - rw));
            let over_y = fmax(0.0, sy - fmax(0.0, chh - rh));
            if over_x > 0.0 || over_y > 0.0 {
                let mut c = self.nodes[i].first;
                while c >= 0 {
                    let ch = &mut self.nodes[c as usize];
                    ch.rect.x += over_x;
                    ch.rect.y += over_y;
                    c = ch.next;
                }
                self.nodes[i].scroll_x = sx - over_x;
                self.nodes[i].scroll_y = sy - over_y;
            }
            let ss = self.st::<crate::widgets::ScrollState>(id);
            ss.content_w = cw;
            ss.content_h = chh;
            ss.view_w = rw;
            ss.view_h = rh;
            if over_y > 0.0 {
                ss.y = sy - over_y;
                ss.ty = fmin(ss.ty, ss.y);
            }
            if over_x > 0.0 {
                ss.x = sx - over_x;
                ss.tx = fmin(ss.tx, ss.x);
            }
        }
        let mut c = self.nodes[i].first;
        while c >= 0 {
            self.place(c as usize);
            c = self.nodes[c as usize].next;
        }
        let mut c = self.nodes[i].abs_first;
        while c >= 0 {
            let (anchor, fx, fy) = {
                let ab = &self.nodes[c as usize];
                (ab.abs_anchor, ab.fx, ab.fy)
            };
            let (x, y) = if anchor >= 0 {
                let a = self.nodes[anchor as usize].rect;
                (a.x + fx, a.y + fy)
            } else {
                let n = &self.nodes[i];
                (n.rect.x + fx - n.scroll_x, n.rect.y + fy - n.scroll_y)
            };
            self.nodes[c as usize].rect.x = x;
            self.nodes[c as usize].rect.y = y;
            self.place(c as usize);
            c = self.nodes[c as usize].next;
        }
    }

    fn layout_float(&mut self, i: usize, arena: &[u8]) {
        let (vw, vh, margin) = (self.vw, self.vh, 8.0f32);
        self.measure_w(i, arena);
        {
            let n = &mut self.nodes[i];
            n.rect.w = if n.placement == PLACE_FULL {
                vw
            } else {
                match n.w.kind {
                    SizeKind::Fixed => n.w.value,
                    SizeKind::Percent => vw * n.w.value / 100.0,
                    SizeKind::Grow => vw,
                    SizeKind::Fit => fmin(n.pref_w, vw - 2.0 * margin),
                }
            };
            n.rect.w = clamp_size(
                n.rect.w,
                n.min_w,
                fmin(
                    n.max_w,
                    if n.placement == PLACE_FULL {
                        vw
                    } else {
                        vw - 2.0 * margin
                    },
                ),
            );
        }
        self.resolve_w(i);
        self.measure_h(i, arena);
        let (pl, anchor, off, fxp, fyp) = {
            let n = &mut self.nodes[i];
            n.rect.h = if n.placement == PLACE_FULL {
                vh - n.inset_top
            } else {
                match n.h.kind {
                    SizeKind::Fixed => n.h.value,
                    SizeKind::Percent => vh * n.h.value / 100.0,
                    SizeKind::Grow => vh,
                    SizeKind::Fit => n.pref_h,
                }
            };
            if n.placement != PLACE_FULL {
                n.rect.h = fmin(n.rect.h, fmin(n.max_h, vh - 2.0 * margin));
            }
            (n.placement, n.anchor, n.offset, n.fx, n.fy)
        };
        let (w, h) = (self.nodes[i].rect.w, self.nodes[i].rect.h);
        let (mut x, mut y) = (0.0f32, 0.0f32);
        if pl == PLACE_FULL {
            y = self.nodes[i].inset_top;
        } else if pl == PLACE_CENTER {
            x = (vw - w) * 0.5;
            y = (vh - h) * 0.5;
        } else if pl == PLACE_POINT {
            x = fxp;
            y = fyp;
        } else {
            let a = self.state_entry(anchor).rect;
            match pl {
                0..=2 => {
                    y = a.y + a.h + off;
                    if y + h > vh - margin && a.y - off - h >= margin {
                        y = a.y - off - h;
                    }
                }
                3..=5 => {
                    y = a.y - off - h;
                    if y < margin && a.y + a.h + off + h <= vh - margin {
                        y = a.y + a.h + off;
                    }
                }
                6 | 8 => {
                    x = a.x + a.w + off;
                    if x + w > vw - margin && a.x - off - w >= margin {
                        x = a.x - off - w;
                    }
                }
                7 | 9 => {
                    x = a.x - off - w;
                    if x < margin && a.x + a.w + off + w <= vw - margin {
                        x = a.x + a.w + off;
                    }
                }
                _ => {}
            }
            match pl {
                0 | 3 => x = a.x,
                1 | 4 => x = a.x + (a.w - w) * 0.5,
                2 | 5 => x = a.x + a.w - w,
                6 | 7 => y = a.y,
                8 | 9 => y = a.y + (a.h - h) * 0.5,
                _ => {}
            }
        }
        if pl != PLACE_FULL {
            x = clampf(x, margin, fmax(margin, vw - margin - w));
            y = clampf(y, margin, fmax(margin, vh - margin - h));
        }
        self.nodes[i].rect.x = x.round();
        self.nodes[i].rect.y = y.round();
        self.resolve_h(i);
        self.place(i);
    }

    pub(crate) fn layout(&mut self) {
        if self.nodes.is_empty() {
            return;
        }
        let arena = std::mem::take(&mut self.arena);
        self.measure_w(0, &arena);
        self.nodes[0].rect.x = 0.0;
        self.nodes[0].rect.y = 0.0;
        self.nodes[0].rect.w = self.vw;
        self.resolve_w(0);
        self.measure_h(0, &arena);
        self.nodes[0].rect.h = self.vh;
        self.resolve_h(0);
        self.place(0);
        for k in 0..self.float_roots.len() {
            let r = self.float_roots[k] as usize;
            self.layout_float(r, &arena);
        }
        self.arena = arena;
    }

    // ---- paint ----

    fn add_hit(&mut self, id: Id, r: Rect, flags: u32) {
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        self.hits.push(crate::ctx::Hit {
            id,
            rect: r,
            flags,
            layer: self.current_layer,
        });
    }
    pub(crate) fn paint_add_hit(&mut self, id: Id, r: Rect, flags: u32) {
        self.add_hit(id, r, flags);
    }

    fn xform_rect(&self, r: Rect) -> Rect {
        let x = self.xf();
        if x.scale == 1.0 && x.ox == 0.0 && x.oy == 0.0 {
            return r;
        }
        let s = self.scale;
        Rect {
            x: (r.x * s * x.scale + x.ox) / s,
            y: (r.y * s * x.scale + x.oy) / s,
            w: r.w * x.scale,
            h: r.h * x.scale,
        }
    }

    fn paint_text(&mut self, i: usize, arena: &[u8]) {
        self.text_fx = self.nodes[i].text_fx.clone();
        {
            let t = self.nodes[i].text;
            self.shape_paragraph_begin(&arena[t.0 as usize..(t.0 + t.1) as usize]);
        }
        self.paint_text_lines(i, arena);
        self.shape_paragraph_end();
        self.text_fx = None;
        self.text_fx_base = 0;
    }

    fn paint_text_lines(&mut self, i: usize, arena: &[u8]) {
        let n = &self.nodes[i];
        let (font, fs, color, align, rect, flags) = (
            n.font,
            n.font_size,
            n.text_color,
            n.text_align,
            n.rect,
            n.flags,
        );
        let text = &arena[n.text.0 as usize..(n.text.0 + n.text.1) as usize];
        let lh = text_line_px(n);
        let fh = self.font_line_height(font, fs);
        let top_pad = (lh - fh) * 0.5;
        let tab = flags & NF_TABULAR != 0;
        if flags & NF_WRAP != 0 && !n.lines.is_empty() {
            let lines = std::mem::take(&mut self.nodes[i].lines);
            for k in 0..self.nodes[i].text_lines as usize {
                let l = lines[k];
                let lt = &text[l.start as usize..l.end as usize];
                let mut x = rect.x;
                let lw = if tab && align != TextAlign::Left as u8 {
                    self.text_width(font, fs, lt, true)
                } else {
                    l.width
                };
                if align == TextAlign::Center as u8 {
                    x += (rect.w - lw) * 0.5;
                } else if align == TextAlign::Right as u8 {
                    x += rect.w - lw;
                }
                self.text_fx_base = l.start;
                self.text_fx_line_y = rect.y + lh * k as f32;
                self.draw_text_line(
                    font,
                    fs,
                    x,
                    rect.y + top_pad + lh * k as f32,
                    color,
                    lt,
                    tab,
                );
            }
            self.nodes[i].lines = lines;
            return;
        }
        let mut start = 0usize;
        let mut k = 0;
        for p in 0..=text.len() {
            if p == text.len() || text[p] == b'\n' {
                let lt = &text[start..p];
                let w = self.text_width(font, fs, lt, tab);
                let mut x = rect.x;
                if w < rect.w {
                    if align == TextAlign::Center as u8 {
                        x += (rect.w - w) * 0.5;
                    } else if align == TextAlign::Right as u8 {
                        x += rect.w - w;
                    }
                }
                self.text_fx_base = start as i32;
                self.text_fx_line_y = rect.y + lh * k as f32;
                self.draw_text_ellipsis(
                    font,
                    fs,
                    x,
                    rect.y + top_pad + lh * k as f32,
                    rect.w,
                    color,
                    lt,
                    tab,
                );
                start = p + 1;
                k += 1;
            }
        }
    }

    fn paint_node(&mut self, i: usize, clip: Rect, arena: &[u8]) {
        let r = self.nodes[i].rect;
        let flags = self.nodes[i].flags;
        if flags & NF_FLOATING == 0 {
            let vis = rect_intersect(self.xform_rect(r), clip);
            if (vis.w <= 0.0 || vis.h <= 0.0) && !(r.w == 0.0 || r.h == 0.0) {
                return;
            }
        }
        let (opacity, scale, tx, ty) = {
            let n = &self.nodes[i];
            (n.opacity, n.scale, n.tx, n.ty)
        };
        let xf = opacity < 0.999 || scale != 1.0 || tx != 0.0 || ty != 0.0;
        if xf {
            self.push_xform(scale, r.x + r.w * 0.5, r.y + r.h * 0.5, opacity, tx, ty);
        }
        if flags & (NF_INTERACTIVE | NF_BLOCKER | NF_HIT_OPAQUE | NF_SCROLL_X | NF_SCROLL_Y) != 0 {
            let hr = if flags & NF_BLOCKER != 0 {
                r
            } else {
                rect_intersect(self.xform_rect(r), clip)
            };
            self.add_hit(self.nodes[i].id, hr, flags);
        }
        let n = &self.nodes[i];
        let (elev, ealpha, radius, bg, border, bcol) = (
            n.elevation,
            n.elevation_alpha,
            n.radius,
            n.bg,
            n.border,
            n.border_color,
        );
        let bblur = n.backdrop_blur;
        if bblur > 0.0 {
            let rad = radius.tl.max(radius.tr).max(radius.br).max(radius.bl);
            self.draw_backdrop_blur_rounded(r, bblur, rad);
        }
        if elev != Elevation::None {
            self.draw_elevation(r, radius, elev, ealpha);
        }
        let border_after = flags & NF_CLIP != 0 && border > 0.0 && bcol.a != 0;
        if border_after {
            if bg.a != 0 {
                self.draw_rect(r, radius, bg);
            }
        } else if bg.a != 0 || (border > 0.0 && bcol.a != 0) {
            self.draw_rect_border(r, radius, bg, bcol, border);
        }
        if elev != Elevation::None && bg.a > 200 && self.mode == ThemeMode::Dark {
            self.draw_top_light(
                r,
                radius,
                if elev == Elevation::Resting {
                    0.045
                } else {
                    0.085
                },
            );
        }
        let paint = self.nodes[i].paint.clone();
        if let Some(p) = &paint {
            if flags & NF_PAINT_AFTER == 0 {
                p(self, i);
            }
        }
        if flags & NF_TEXT != 0 {
            self.paint_text(i, arena);
        }
        let clips = flags & (NF_CLIP | NF_SCROLL_X | NF_SCROLL_Y) != 0;
        let mut child_clip = clip;
        if clips {
            let [ox, oy] = self.nodes[i].clip_out;
            let cr = Rect {
                x: r.x - ox,
                y: r.y - oy,
                w: r.w + 2.0 * ox,
                h: r.h + 2.0 * oy,
            };
            self.push_clip(cr);
            child_clip = rect_intersect(clip, self.xform_rect(cr));
        }
        let mut c = self.nodes[i].abs_first;
        while c >= 0 {
            self.paint_node(c as usize, child_clip, arena);
            c = self.nodes[c as usize].next;
        }
        let mut any_top = false;
        let mut c = self.nodes[i].first;
        while c >= 0 {
            if self.nodes[c as usize].flags & NF_ON_TOP != 0 {
                any_top = true;
            } else {
                self.paint_node(c as usize, child_clip, arena);
            }
            c = self.nodes[c as usize].next;
        }
        if any_top {
            let mut c = self.nodes[i].first;
            while c >= 0 {
                if self.nodes[c as usize].flags & NF_ON_TOP != 0 {
                    self.paint_node(c as usize, child_clip, arena);
                }
                c = self.nodes[c as usize].next;
            }
        }
        if clips {
            self.pop_clip();
        }
        if border_after {
            let radius = self.nodes[i].radius;
            self.draw_rect_border(r, radius, crate::ctx::rgba(0, 0, 0, 0), bcol, border);
        }
        if let Some(p) = &paint {
            if flags & NF_PAINT_AFTER != 0 {
                p(self, i);
            }
        }
        if flags & (NF_SCROLL_X | NF_SCROLL_Y) != 0 {
            self.paint_scrollbars(i, clip);
        }
        if xf {
            self.pop_xform();
        }
    }

    pub(crate) fn paint(&mut self) {
        if self.nodes.is_empty() {
            return;
        }
        let arena = std::mem::take(&mut self.arena);
        let full = Rect {
            x: 0.0,
            y: 0.0,
            w: self.vw,
            h: self.vh,
        };
        self.current_layer = 0;
        self.paint_node(0, full, &arena);
        let mut order: Vec<i32> = self.float_roots.clone();
        for a in 1..order.len() {
            let v = order[a];
            let mut b = a as i32 - 1;
            while b >= 0 && self.nodes[order[b as usize] as usize].z > self.nodes[v as usize].z {
                order[b as usize + 1] = order[b as usize];
                b -= 1;
            }
            order[(b + 1) as usize] = v;
        }
        for &k in &order {
            self.current_layer = self.nodes[k as usize].id;
            self.paint_node(k as usize, full, &arena);
        }
        self.current_layer = 0;
        self.arena = arena;
    }
}
