//! Data display: accordion, tree view, list items, virtual lists and tables
use crate::controls::paint_focus_ring_node;
use crate::ctx::*;
use crate::layout::*;
use crate::theme::{alpha, mix};
use crate::widgets::ScrollState;
use crate::*;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default)]
pub struct TreeOpts<'a> {
    pub icon: Option<&'a str>,
    pub leaf: bool,
    pub selected: bool,
    /// when open, guide lines join this node to its children: a vertical line under its
    /// chevron down to the last child and a short branch to each child row
    pub guides: bool,
}

/// Guide lines around arbitrary children (cards, rows): `tree_guides_begin` / `tree_guides_end`.
#[derive(Clone, Copy, Debug, Default)]
pub struct TreeGuideOpts {
    /// left indent of the children; 0 = 20
    pub indent: f32,
    /// x of the vertical line from the container's left edge; 0 = indent - 12
    pub line_x: f32,
    /// gap between the children; 0 = 6
    pub gap: f32,
    /// how far above the container the line starts (to reach the parent above); 0 = `gap`, negative = 0
    pub top: f32,
    /// y of each branch from its child's top; 0 = the child's middle
    pub branch_y: f32,
    /// line colour; unset = BorderStrong
    pub color: Color,
}

/// Where the guide lines go: one vertical line and a branch per child.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct GuideGeom {
    pub x: f32,
    pub y0: f32,
    pub y1: f32,
    /// (x where the branch ends, y) per child
    pub branches: Vec<(f32, f32)>,
}

/// Guide geometry for children `kids` (rect, x where its branch ends). The vertical line
/// runs at `x` from `y0` down to the last branch; no children, no line.
pub(crate) fn guide_geom(
    x: f32,
    y0: f32,
    kids: &[(Rect, f32)],
    branch_y: f32,
) -> Option<GuideGeom> {
    let branches: Vec<(f32, f32)> = kids
        .iter()
        .filter(|(r, _)| r.h > 0.0)
        .map(|(r, end)| {
            (
                *end,
                r.y + if branch_y > 0.0 {
                    branch_y.min(r.h)
                } else {
                    r.h * 0.5
                },
            )
        })
        .collect();
    let y1 = branches.last()?.1;
    Some(GuideGeom {
        x,
        y0,
        y1,
        branches,
    })
}

/// Paints guides for node `k`'s direct children. `rows_only` keeps to interactive children
/// (tree rows, not the nested child containers); branches then end at the child's left padding.
fn paint_guides(
    ui: &mut Ctx,
    k: usize,
    line_x: f32,
    top: f32,
    branch_y: f32,
    color: Color,
    rows_only: bool,
) {
    let r = ui.nodes[k].rect;
    let mut kids = Vec::new();
    let mut c = ui.nodes[k].first;
    while c >= 0 {
        let n = &ui.nodes[c as usize];
        if !rows_only || n.flags & NF_INTERACTIVE != 0 {
            let end = if rows_only {
                n.rect.x + n.pad[3] + 1.0
            } else {
                n.rect.x - 1.0
            };
            kids.push((n.rect, end));
        }
        c = n.next;
    }
    let s = ui.scale.max(0.5);
    let snap = |v: f32| (v * s).round() / s;
    let hw = (s.round().max(1.0)) / s;
    let x = snap(r.x + line_x);
    let Some(g) = guide_geom(x, r.y - top, &kids, branch_y) else {
        return;
    };
    ui.draw_rect(rect(g.x, g.y0, hw, g.y1 - g.y0 + hw), corners(0.0), color);
    for (end, y) in g.branches {
        let y = snap(y);
        if end > g.x + hw {
            ui.draw_rect(rect(g.x, y, end - g.x, hw), corners(0.0), color);
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ListItemOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub icon: Option<&'a str>,
    pub subtitle: Option<&'a str>,
    pub trailing: Option<&'a str>,
    pub selected: bool,
    /// name for an initials avatar
    pub avatar: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TableColumn<'a> {
    pub title: &'a str,
    /// default fill
    pub width: Size,
    pub align: TextAlign,
    pub sortable: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TableSort {
    pub column: i32,
    pub descending: bool,
}

#[derive(Debug, Default)]
pub struct TableOpts<'a> {
    /// updated when a sortable header is clicked
    pub sort: Option<&'a mut TableSort>,
    /// scrolls when set
    pub height: Size,
    pub striped: bool,
    pub compact: bool,
    pub selectable: bool,
}

#[derive(Clone, Copy, Default)]
struct AccState {
    t: Spring,
    hover: f32,
    content_h: f32,
    init: bool,
}

#[derive(Clone, Copy, Default)]
struct TreeState {
    t: Spring,
    hover: f32,
    init: bool,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct VlistBuild {
    count: i32,
    row_h: f32,
    first: i32,
}

/// Narrowest a flexible column gets before the table scrolls.
const TABLE_MIN_COL: f32 = 96.0;

pub(crate) struct TableBuild {
    id: Id,
    /// width and align of each column
    cols: Vec<(Size, TextAlign)>,
    col: usize,
    row_index: i32,
    in_row: bool,
    compact: bool,
    striped: bool,
    selectable: bool,
    scroll: bool,
    last_row: i32,
}

fn paint_rot_icon(ui: &mut Ctx, k: usize, angle: f32, color: Color, size: f32) {
    // rotate a chevron by drawing it as a path: 0 = pointing down
    let r = ui.nodes[k].rect;
    let cx = r.x + r.w * 0.5;
    let cy = r.y + r.h * 0.5;
    let s = size * 0.22;
    let ca = angle.cos();
    let sa = angle.sin();
    let mut pts = [
        vec2(-s * 1.6, -s * 0.8),
        vec2(0.0, s * 0.8),
        vec2(s * 1.6, -s * 0.8),
    ];
    for p in pts.iter_mut() {
        let (x, y) = (p.x, p.y);
        p.x = cx + x * ca - y * sa;
        p.y = cy + x * sa + y * ca;
    }
    ui.draw_polyline(&pts, 1.6, color, false);
}

fn justify_of(a: TextAlign) -> u8 {
    match a {
        TextAlign::Right => Justify::End as u8,
        TextAlign::Center => Justify::Center as u8,
        TextAlign::Left => Justify::Start as u8,
    }
}

impl Ctx {
    pub(crate) fn chevron_node(&mut self, angle: f32, size: f32, color: Color) {
        let i = self.leaf(0, px(size), px(size));
        let n = self.node(i);
        n.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            paint_rot_icon(ui, k, angle, color, size)
        }));
        n.self_align = Align::Center as u8;
    }

    fn focus_ring_after(&mut self, i: i32) {
        let n = self.node(i);
        n.paint = Some(Rc::new(paint_focus_ring_node));
        n.flags |= NF_PAINT_AFTER;
    }

    // ---- accordion ----

    pub fn accordion_begin(&mut self, title: &str, open: &mut bool) -> bool {
        let id = self.make_id(title) ^ 0xACC00006;
        let st = self.st::<AccState>(id);
        let r = self.interact(id, IF_FOCUSABLE);
        if r.clicked {
            *open = !*open;
        }
        if !st.init {
            st.t.x = if *open { 1.0 } else { 0.0 };
            st.init = true;
        }
        self.spring(&mut st.t, if *open { 1.0 } else { 0.0 }, SPRING_SMOOTH);
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        let t = clampf(st.t.x, 0.0, 1.0);
        let first = self.nodes[self.current() as usize].child_count == 0;
        let wrap = self.node_new(0);
        {
            let wn = self.node(wrap);
            wn.w = FILL;
            wn.self_align = Align::Stretch as u8;
        }
        self.open(wrap);
        if !first {
            // hairlines between items, none above the first or below the last
            let line = self.leaf(0, FILL, px(1.0));
            self.node(line).bg = self.c(Token::BorderSubtle);
        }
        let r_item = fmax(6.0, self.theme.radius_panel - 6.0);
        let head = self.node_new(id);
        {
            let pt = self.tune(self.theme.pads.accordion_header, Pad::NONE, None);
            let hn = self.node(head);
            hn.dir = Dir::Row as u8;
            hn.align = Align::Center as u8;
            hn.gap = 12.0;
            hn.pad[0] = 14.0;
            hn.pad[2] = 14.0;
            pt.apply(&mut hn.pad);
            hn.w = FILL;
            hn.radius = corners(r_item);
        }
        self.mark_interactive(head, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(head);
        let fs = self.fsz(self.theme.text_body + 1.0);
        let fg = self.c(Token::Foreground);
        let tt = self.text_node(
            &title.as_bytes()[..display_len(title)],
            FONT_MEDIUM,
            fs,
            fg,
            true,
        );
        self.node(tt).w = FILL;
        self.node(tt).line_height = 1.35;
        let cc = mix(
            self.c(Token::TextMuted),
            self.c(Token::Foreground),
            st.hover,
        );
        self.chevron_node(t * PI, 16.0, cc);
        self.close();
        if r.focus_visible {
            self.focus_ring_after(head);
        }
        if t <= 0.001 && !*open {
            self.close();
            return false;
        }
        // clip box whose height animates; content measured from the previous frame
        let cid = id ^ 0xC0;
        let cr = self.prev_rect(cid);
        if cr.h > 0.0 {
            st.content_h = cr.h;
        }
        let clip = self.node_new(0);
        {
            let cn = self.node(clip);
            cn.flags |= NF_CLIP;
            cn.w = FILL;
            if t < 0.999 && st.content_h > 0.0 {
                cn.h = px(st.content_h * t);
            }
            cn.opacity = 0.25 + 0.75 * t;
        }
        self.open(clip);
        let content = self.node_new(cid);
        {
            let pt = self.tune(self.theme.pads.accordion_body, Pad::NONE, None);
            let ct = self.node(content);
            ct.gap = 8.0;
            ct.pad[2] = 16.0;
            pt.apply(&mut ct.pad);
            ct.w = FILL;
        }
        self.open(content);
        let closing = !*open;
        if self.acc_depth < 32 {
            self.acc_dis[self.acc_depth as usize] = closing;
        }
        self.acc_depth += 1;
        if closing {
            self.push_disabled(true);
        }
        true
    }

    pub fn accordion_end(&mut self) {
        if self.acc_depth > 0 {
            self.acc_depth -= 1;
            if self.acc_depth < 32 && self.acc_dis[self.acc_depth as usize] {
                self.pop_disabled();
            }
        }
        self.close(); // content
        self.close(); // clip
        self.close(); // wrap
    }

    /// `accordion_begin` + body + `accordion_end`.
    pub fn accordion(&mut self, title: &str, open: &mut bool, f: impl FnOnce(&mut Ctx)) {
        if self.accordion_begin(title, open) {
            f(self);
            self.accordion_end();
        }
    }

    // ---- tree ----

    /// Returns true when the node is open: build its children, then call `tree_end`.
    pub fn tree_begin(&mut self, label: &str, open: Option<&mut bool>, o: TreeOpts) -> bool {
        let id = self.make_id(label) ^ 0x7EEE0007;
        let st = self.st::<TreeState>(id);
        let r = self.interact(id, IF_FOCUSABLE);
        let mut open = open;
        let mut is_open = open.as_deref().is_some_and(|v| *v) && !o.leaf;
        if !o.leaf {
            if let Some(v) = open.as_deref_mut() {
                if r.clicked {
                    *v = !*v;
                    is_open = *v;
                }
                if r.focus_visible {
                    if self.key_pressed(Key::Right) {
                        *v = true;
                        is_open = true;
                    }
                    if self.key_pressed(Key::Left) {
                        *v = false;
                        is_open = false;
                    }
                }
            }
        }
        self.tree_clicked = r.clicked;
        if !st.init {
            st.t.x = if is_open { 1.0 } else { 0.0 };
            st.init = true;
        }
        self.spring(&mut st.t, if is_open { 1.0 } else { 0.0 }, SPRING_EXPAND);
        self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        let r_item = fmax(6.0, self.theme.radius_panel - 6.0);
        let bg = if o.selected {
            self.c(Token::Active)
        } else {
            alpha(self.c(Token::Hover), st.hover)
        };
        let depth = self.tree_depth;
        let row = self.node_new(id);
        {
            let pt = self.tune(self.theme.pads.tree_row, Pad::NONE, None);
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.align = Align::Center as u8;
            n.gap = 6.0;
            n.h = px(30.0);
            n.pad[3] = 6.0 + 16.0 * depth as f32;
            n.pad[1] = 8.0;
            pt.apply(&mut n.pad);
            n.w = FILL;
            n.self_align = Align::Stretch as u8;
            n.radius = corners(r_item);
            n.bg = bg;
        }
        self.mark_interactive(row, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(row);
        if o.leaf {
            self.gap(14.0);
        } else {
            let c = self.c(Token::TextMuted);
            self.chevron_node(-PI * 0.5 + st.t.x * PI * 0.5, 14.0, c);
        }
        let icon = o.icon.unwrap_or(if o.leaf {
            icons::FILE
        } else if is_open {
            icons::FOLDER_OPEN
        } else {
            icons::FOLDER
        });
        let ic = if o.selected {
            self.c(Token::Foreground)
        } else {
            self.c(Token::TextSecondary)
        };
        self.icon_node(icon, 16.0, ic);
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        let t = self.text_node(
            &label.as_bytes()[..display_len(label)],
            if o.selected { FONT_MEDIUM } else { FONT_BODY },
            fs,
            fg,
            false,
        );
        self.node(t).line_height = 1.3;
        self.node(t).w = FILL;
        self.close();
        if r.focus_visible {
            self.focus_ring_after(row);
        }
        self.last_id = id;
        if !is_open {
            return false;
        }
        self.push_id(label);
        self.tree_depth += 1;
        let kids = self.node_new(0);
        let tx = clampf(st.t.x, 0.0, 1.0);
        let line_x = self.node(row).pad[3] + 7.0; // under the chevron
        let n = self.node(kids);
        n.gap = 1.0;
        n.w = FILL;
        n.opacity = 0.3 + 0.7 * tx;
        n.ty = (1.0 - tx) * -4.0;
        if o.guides {
            let gc = self.c(Token::BorderStrong);
            self.node(kids).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                paint_guides(ui, k, line_x, 7.0, 0.0, gc, true)
            }));
        }
        self.open(kids);
        true
    }

    pub fn tree_end(&mut self) {
        self.close();
        if self.tree_depth > 0 {
            self.tree_depth -= 1;
        }
        self.pop_id();
    }

    /// Indents what follows and draws tree guide lines to each child: a vertical line from
    /// above the container (the parent's bottom) down to the last child and a short branch
    /// to each. Children can be any widgets (cards, rows). Close with `tree_guides_end`.
    pub fn tree_guides_begin(&mut self, o: TreeGuideOpts) {
        let indent = if o.indent > 0.0 { o.indent } else { 20.0 };
        let gap = if o.gap > 0.0 { o.gap } else { 6.0 };
        let line_x = if o.line_x > 0.0 {
            o.line_x
        } else {
            (indent - 12.0).max(0.0)
        };
        let top = if o.top > 0.0 {
            o.top
        } else if o.top < 0.0 {
            0.0
        } else {
            gap
        };
        let color = if o.color.is_set() {
            self.color_of(o.color)
        } else {
            self.c(Token::BorderStrong)
        };
        let branch_y = o.branch_y;
        let n = self.node_new(0);
        {
            let nd = self.node(n);
            nd.w = FILL;
            nd.gap = gap;
            nd.pad[3] = indent;
        }
        // the container's left padding is the indent: children start at r.x + indent
        self.node(n).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            paint_guides(ui, k, line_x, top, branch_y, color, false)
        }));
        self.open(n);
    }

    pub fn tree_guides_end(&mut self) {
        self.close();
    }

    /// Scope form of `tree_guides_begin` / `tree_guides_end`.
    pub fn tree_guides(&mut self, o: TreeGuideOpts, f: impl FnOnce(&mut Ctx)) {
        self.tree_guides_begin(o);
        f(self);
        self.tree_guides_end();
    }

    /// The node created by the last `tree_begin` was clicked.
    pub fn tree_clicked(&self) -> bool {
        self.tree_clicked
    }

    // ---- list item ----

    pub fn list_item(&mut self, title: &str, o: ListItemOpts) -> bool {
        let id = self.make_id(title) ^ 0x115E0008;
        let r = self.interact(id, IF_FOCUSABLE);
        let hv = self.st::<f32>(id);
        self.tween(hv, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
        let r_item = fmax(6.0, self.theme.radius_panel - 6.0);
        let bg = if o.selected {
            self.c(Token::Active)
        } else {
            alpha(self.c(Token::Hover), *hv)
        };
        let row = self.node_new(id);
        {
            let pt = self.tune(self.theme.pads.list_item, o.padding, o.density);
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.align = Align::Center as u8;
            n.gap = 12.0;
            let pv = if o.subtitle.is_some() { 10.0 } else { 8.0 };
            n.pad[0] = pv;
            n.pad[2] = pv;
            n.pad[1] = 12.0;
            n.pad[3] = 12.0;
            pt.apply(&mut n.pad);
            n.min_h = if o.subtitle.is_some() { 52.0 } else { 38.0 };
            n.w = FILL;
            n.self_align = Align::Stretch as u8;
            n.radius = corners(r_item);
            n.bg = bg;
        }
        self.mark_interactive(row, IF_FOCUSABLE);
        if r.hovered {
            self.set_cursor(Cursor::Hand);
        }
        self.open(row);
        if let Some(a) = o.avatar {
            self.avatar(
                a,
                AvatarOpts {
                    size: if o.subtitle.is_some() { 34.0 } else { 26.0 },
                    ..Default::default()
                },
            );
        } else if let Some(ic) = o.icon {
            let c = self.c(Token::TextSecondary);
            self.icon_node(ic, 16.0, c);
        }
        let col = self.node_new(0);
        self.node(col).gap = 1.0;
        self.node(col).w = FILL;
        self.open(col);
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        let t = self.text_node(
            &title.as_bytes()[..display_len(title)],
            FONT_MEDIUM,
            fs,
            fg,
            false,
        );
        self.node(t).line_height = 1.35;
        if let Some(sub) = o.subtitle {
            let fs = self.fsz(self.theme.text_sm);
            let c = self.c(Token::TextSecondary);
            let s = self.text_node(sub.as_bytes(), FONT_BODY, fs, c, false);
            self.node(s).line_height = 1.4;
        }
        self.close();
        if let Some(tr) = o.trailing {
            let fs = self.fsz(self.theme.text_sm);
            let c = self.c(Token::TextMuted);
            let t = self.text_node(tr.as_bytes(), FONT_BODY, fs, c, false);
            self.node(t).line_height = 1.3;
            self.node(t).flags |= NF_TABULAR;
        }
        self.close();
        if r.focus_visible {
            self.focus_ring_after(row);
        }
        self.last_id = id;
        r.clicked
    }

    // ---- virtual list ----

    /// Only the visible rows are built. Returns the visible range `first..last`;
    /// build exactly those rows, then call `virtual_list_end`.
    pub fn virtual_list_begin(
        &mut self,
        id_str: &str,
        count: i32,
        mut row_h: f32,
        height: Size,
    ) -> (i32, i32) {
        let id = self.make_id(id_str);
        let st_view_h = self.st::<ScrollState>(id).view_h;
        let b = Boxed {
            height: if height.kind == SizeKind::Fit {
                FILL
            } else {
                height
            },
            width: FILL,
            ..Default::default()
        };
        if row_h <= 0.0 {
            row_h = 36.0;
        }
        let view_h = if st_view_h > 0.0 { st_view_h } else { 400.0 };
        // figure out the visible window from the target offset so fast scrolls do not flash
        self.scroll_begin_ex(id, &b, false);
        let y = self.nodes[self.current() as usize].scroll_y;
        let mut f = (y / row_h).floor() as i32 - 2;
        let mut l = ((y + view_h) / row_h).ceil() as i32 + 2;
        if f < 0 {
            f = 0;
        }
        if l > count {
            l = count;
        }
        if l < f {
            l = f;
        }
        // spacer above
        if f > 0 {
            self.leaf(0, FILL, px(f as f32 * row_h));
        }
        let slot = if self.vl_depth < 8 { self.vl_depth } else { 7 } as usize;
        if self.vl_depth < 8 {
            self.vl_depth += 1;
        }
        self.vl_stack[slot] = VlistBuild {
            count,
            row_h,
            first: f,
        };
        // rows are placed in a column of fixed-height rows
        let rows = self.node_new(0);
        self.node(rows).w = FILL;
        self.node(rows).h = px((l - f) as f32 * row_h);
        self.open(rows);
        (f, l)
    }

    pub fn virtual_list_end(&mut self) {
        self.close();
        if self.vl_depth > 0 {
            self.vl_depth -= 1;
            let vb = self.vl_stack[self.vl_depth as usize];
            let rows = self.nodes[self.current() as usize].last;
            let shown = if rows >= 0 {
                self.nodes[rows as usize].h.value
            } else {
                0.0
            };
            let rest = vb.count as f32 * vb.row_h - vb.first as f32 * vb.row_h - shown;
            if rest > 0.0 {
                self.leaf(0, FILL, px(rest));
            }
        }
        self.scroll_end_ex();
    }

    /// `virtual_list_begin` + `f(ui, first, last)` + `virtual_list_end`.
    pub fn virtual_list(
        &mut self,
        id: &str,
        count: i32,
        row_h: f32,
        height: Size,
        f: impl FnOnce(&mut Ctx, i32, i32),
    ) {
        let (a, b) = self.virtual_list_begin(id, count, row_h, height);
        f(self, a, b);
        self.virtual_list_end();
    }

    // ---- table ----

    fn table_close_row(&mut self) {
        let Some(t) = self.tables.last_mut() else {
            return;
        };
        if !t.in_row {
            return;
        }
        let had_cell = t.col > 0;
        if had_cell {
            self.close(); // last cell
        }
        loop {
            // missing cells
            let t = self.tables.last_mut().unwrap();
            if t.col >= t.cols.len() {
                break;
            }
            let w = t.cols[t.col].0;
            t.col += 1;
            let c = self.node_new(0);
            self.node(c).w = if w.kind != SizeKind::Fit { w } else { FILL };
        }
        self.close(); // row
        self.tables.last_mut().unwrap().in_row = false;
    }

    pub fn table_begin(&mut self, id_str: &str, cols: &[TableColumn], mut o: TableOpts) -> bool {
        let id = self.make_id(id_str);
        let ncols = cols.len();
        self.tables.push(TableBuild {
            id,
            cols: cols.iter().map(|c| (c.width, c.align)).collect(),
            col: 0,
            row_index: 0,
            in_row: false,
            compact: o.compact,
            striped: o.striped,
            selectable: o.selectable,
            scroll: false,
            last_row: 0,
        });
        self.push_id(id_str);
        let has_h = o.height.kind != SizeKind::Fit;
        let wrap = self.node_new(id);
        {
            let (border, rc, surf) = (
                self.c(Token::Border),
                self.theme.radius_control,
                self.c(Token::Surface),
            );
            let wn = self.node(wrap);
            wn.w = FILL;
            wn.self_align = Align::Stretch as u8;
            wn.border = 1.0;
            wn.border_color = border;
            wn.radius = corners(rc);
            wn.bg = surf;
            wn.flags |= NF_CLIP;
            if has_h {
                wn.h = o.height;
            }
        }
        self.open(wrap);
        // Narrower than its columns need, the table scrolls sideways instead of
        // squeezing cells: flexible columns keep at least TABLE_MIN_COL.
        let mut min_w = 16.0f32;
        for c in cols {
            min_w += if c.width.kind == SizeKind::Fixed {
                c.width.value
            } else {
                TABLE_MIN_COL
            };
        }
        let xb = Boxed {
            width: FILL,
            height: if has_h { FILL } else { FIT },
            ..Default::default()
        };
        let xs = self.scroll_begin_ex(id ^ 0x7AB1E5, &xb, true);
        self.node(xs).flags &= !NF_SCROLL_Y;
        let content = self.node_new(0);
        {
            let ct = self.node(content);
            ct.pref_hint = min_w;
            ct.self_align = Align::Stretch as u8;
            if has_h {
                ct.h = FILL;
            }
        }
        self.open(content);
        // header
        let head = self.node_new(0);
        {
            let (bg, rc) = (self.c(Token::SurfaceMuted), self.theme.radius_control - 1.0);
            let pt = self.tune(self.theme.pads.table_header, Pad::NONE, None);
            let hn = self.node(head);
            hn.dir = Dir::Row as u8;
            hn.align = Align::Center as u8;
            hn.h = px(38.0);
            hn.pad[1] = 8.0;
            hn.pad[3] = 8.0;
            pt.apply(&mut hn.pad);
            hn.bg = bg;
            hn.w = FILL;
            hn.radius.tl = rc;
            hn.radius.tr = rc;
        }
        self.open(head);
        for (k, c) in cols.iter().enumerate() {
            let k = k as i32;
            let hid = hash(&k.to_le_bytes(), id ^ 0x4EAD);
            let sortable = c.sortable && o.sort.is_some();
            let mut r = Interact::default();
            if sortable {
                r = self.interact(hid, IF_FOCUSABLE);
                if r.clicked {
                    let s = o.sort.as_deref_mut().unwrap();
                    if s.column == k {
                        s.descending = !s.descending;
                    } else {
                        s.column = k;
                        s.descending = false;
                    }
                }
            }
            let cell = self.node_new(hid);
            {
                let pt = self.tune(self.theme.pads.table_header_cell, Pad::NONE, None);
                let cn = self.node(cell);
                cn.dir = Dir::Row as u8;
                cn.align = Align::Center as u8;
                cn.gap = 4.0;
                cn.w = if c.width.kind != SizeKind::Fit {
                    c.width
                } else {
                    FILL
                };
                cn.h = FILL;
                cn.pad[1] = 8.0;
                cn.pad[3] = 8.0;
                pt.apply(&mut cn.pad);
                cn.justify = justify_of(c.align);
            }
            if sortable {
                self.mark_interactive(cell, IF_FOCUSABLE);
                if r.hovered {
                    self.set_cursor(Cursor::Hand);
                }
            }
            self.open(cell);
            let sort = o.sort.as_deref().copied();
            let sorted = sort.is_some_and(|s| s.column == k) && c.sortable;
            let fs = self.fsz(self.theme.text_sm);
            let tc = if sorted || r.hovered {
                self.c(Token::Foreground)
            } else {
                self.c(Token::TextSecondary)
            };
            let tx = self.text_node(c.title.as_bytes(), FONT_MEDIUM, fs, tc, false);
            self.node(tx).line_height = 1.3;
            if sortable {
                let ic = if sorted {
                    if sort.unwrap().descending {
                        icons::ARROW_DOWN
                    } else {
                        icons::ARROW_UP
                    }
                } else {
                    icons::CHEVRONS_UP_DOWN
                };
                let icc = if sorted {
                    self.c(Token::Foreground)
                } else {
                    self.c(Token::TextMuted)
                };
                self.icon_node(ic, 12.0, icc);
            }
            self.close();
        }
        let _ = ncols;
        self.close();
        let line = self.leaf(0, FILL, px(1.0));
        self.node(line).bg = self.c(Token::Border);
        let scroll = has_h;
        self.tables.last_mut().unwrap().scroll = scroll;
        if scroll {
            let sb = Boxed {
                height: FILL,
                ..Default::default()
            };
            let bid = self.make_id("#body");
            self.scroll_begin_ex(bid, &sb, false);
        }
        true
    }

    /// The id of the row `table_row` just began, for `drag_source` and `drop_target`.
    pub fn table_row_id(&self) -> Id {
        self.tables
            .last()
            .map_or(0, |t| self.nodes[t.last_row as usize].id)
    }

    /// Begins a row. Returns true when the row is clicked.
    pub fn table_row(&mut self, selected: bool) -> bool {
        if self.tables.is_empty() {
            return false;
        }
        self.table_close_row();
        if self.tables.last().unwrap().row_index > 0 {
            let line = self.leaf(0, FILL, px(1.0));
            self.node(line).bg = self.c(Token::BorderSubtle);
        }
        let t = self.tables.last_mut().unwrap();
        let ri = t.row_index;
        t.row_index += 1;
        let (tid, compact, striped, selectable) = (t.id, t.compact, t.striped, t.selectable);
        let rid = hash(&ri.to_le_bytes(), tid ^ 0x20B);
        let flags = if selectable { IF_FOCUSABLE } else { 0 };
        let r = self.interact(rid, flags);
        let hv = self.st::<f32>(rid);
        self.tween(hv, if r.hovered { 1.0 } else { 0.0 }, T_HIGHLIGHT);
        let mut bg = rgba(0, 0, 0, 0);
        if striped && (ri & 1) != 0 {
            bg = alpha(self.c(Token::Foreground), 0.018);
        }
        if selected {
            bg = self.c(Token::AccentSubtle);
        } else {
            bg = mix(bg, self.c(Token::Hover), *hv);
        }
        let row = self.node_new(rid);
        {
            let pt = self.tune(self.theme.pads.table_row, Pad::NONE, None);
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.align = Align::Center as u8;
            n.min_h = if compact { 36.0 } else { 44.0 };
            n.pad[1] = 8.0;
            n.pad[3] = 8.0;
            pt.apply(&mut n.pad);
            n.w = FILL;
            n.bg = bg;
        }
        self.tables.last_mut().unwrap().last_row = row;
        self.mark_interactive(row, flags);
        if r.hovered && selectable {
            self.set_cursor(Cursor::Hand);
        }
        self.open(row);
        let t = self.tables.last_mut().unwrap();
        t.in_row = true;
        t.col = 0;
        self.push_id_int(ri);
        self.pop_id();
        r.clicked
    }

    pub fn table_cell(&mut self) {
        let Some(t) = self.tables.last() else { return };
        if !t.in_row {
            return;
        }
        if t.col > 0 {
            self.close();
        }
        let t = self.tables.last_mut().unwrap();
        if t.col >= t.cols.len() {
            t.col += 1;
            let c = self.node_new(0);
            self.open(c);
            return;
        }
        let (w, align) = t.cols[t.col];
        t.col += 1;
        let cell = self.node_new(0);
        let pt = self.tune(self.theme.pads.table_cell, Pad::NONE, None);
        let cn = self.node(cell);
        cn.dir = Dir::Row as u8;
        cn.align = Align::Center as u8;
        cn.gap = 8.0;
        cn.w = if w.kind != SizeKind::Fit { w } else { FILL };
        cn.pad[0] = 6.0;
        cn.pad[2] = 6.0;
        cn.pad[1] = 8.0;
        cn.pad[3] = 8.0;
        pt.apply(&mut cn.pad);
        cn.justify = justify_of(align);
        cn.flags |= NF_CLIP;
        self.open(cell);
    }

    pub fn table_cell_text(&mut self, text: &str) {
        self.table_cell();
        let right = self.tables.last().is_some_and(|t| {
            t.col >= 1 && t.col - 1 < t.cols.len() && t.cols[t.col - 1].1 == TextAlign::Right
        });
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        let tx = self.text_node(text.as_bytes(), FONT_BODY, fs, fg, false);
        self.node(tx).line_height = 1.3;
        if right {
            self.node(tx).flags |= NF_TABULAR;
        }
    }

    pub fn table_end(&mut self) {
        if self.tables.is_empty() {
            return;
        }
        self.table_close_row();
        // grail fix: round the last row's bottom corners
        // like the table's inner radius so its hover/selected fill follows the border
        let lr = self.tables.last().unwrap().last_row;
        if lr != 0 && self.tables.last().unwrap().row_index > 0 {
            let rc = self.theme.radius_control - 1.0;
            let n = self.node(lr);
            if n.bg.a > 0 {
                n.radius.bl = rc;
                n.radius.br = rc;
            }
        }
        if self.tables.last().unwrap().scroll {
            self.scroll_end_ex();
        }
        self.close(); // content
        self.scroll_end_ex();
        self.close(); // wrap
        self.pop_id();
        self.tables.pop();
    }

    /// `table_begin` + body + `table_end`.
    pub fn table(
        &mut self,
        id: &str,
        cols: &[TableColumn],
        o: TableOpts,
        f: impl FnOnce(&mut Ctx),
    ) {
        self.table_begin(id, cols, o);
        f(self);
        self.table_end();
    }
}

#[cfg(test)]
mod guide_tests {
    use super::*;

    #[test]
    fn guide_geometry() {
        let kids = [
            (rect(20.0, 100.0, 200.0, 32.0), 19.0),
            (rect(20.0, 138.0, 200.0, 32.0), 19.0),
        ];
        let g = guide_geom(8.0, 94.0, &kids, 0.0).unwrap();
        assert_eq!(g.x, 8.0);
        assert_eq!(g.y0, 94.0);
        // the line stops at the last branch, each branch at its child's middle
        assert_eq!(g.branches, vec![(19.0, 116.0), (19.0, 154.0)]);
        assert_eq!(g.y1, 154.0);
        // a fixed branch y from each child's top, clamped to the child
        let g = guide_geom(8.0, 94.0, &kids, 16.0).unwrap();
        assert_eq!(g.branches, vec![(19.0, 116.0), (19.0, 154.0)]);
        let g = guide_geom(8.0, 94.0, &kids, 10.0).unwrap();
        assert_eq!(g.y1, 148.0);
        // no children (or only empty ones): nothing to draw
        assert!(guide_geom(8.0, 0.0, &[], 0.0).is_none());
        assert!(guide_geom(8.0, 0.0, &[(rect(0.0, 0.0, 10.0, 0.0), 0.0)], 0.0).is_none());
    }
}
