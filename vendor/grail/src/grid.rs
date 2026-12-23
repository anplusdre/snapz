//! Data grid, tree cells and the filter bar.
use crate::ctx::*;
use crate::layout::*;
use crate::theme::{alpha, mix};
use crate::widgets::ScrollState;
use crate::*;
use std::rc::Rc;

const GRID_COLS: usize = 32;
const GRID_HEAD: f32 = 40.0;
const GRID_CHECK: f32 = 44.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct GridColumn<'a> {
    pub title: &'a str,
    /// initial width in points, default 150
    pub width: f32,
    pub align: TextAlign,
    pub sortable: bool,
    /// not resizable
    pub fixed: bool,
}

#[derive(Default)]
pub struct GridOpts<'a> {
    /// default fill
    pub width: Size,
    pub height: Size,
    /// default 40
    pub row_height: f32,
    /// one bool per row; adds a checkbox column
    pub selected: Option<&'a mut [bool]>,
    pub sort: Option<&'a mut TableSort>,
    pub striped: bool,
    /// the keyboard row
    pub cursor: Option<&'a mut i32>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FilterField<'a> {
    pub name: &'a str,
    pub icon: Option<&'a str>,
    pub options: &'a [&'a str],
}

struct GridState {
    widths: [f32; GRID_COLS],
    init: bool,
    /// column being resized, -1 none
    resizing: i32,
    press_x: f32,
    start_w: f32,
    cursor: i32,
    anchor: i32,
    /// cell being edited, -1 none
    edit_row: i32,
    edit_col: i32,
    backup: String,
    _hover_row_t: f32,
}
impl Default for GridState {
    fn default() -> Self {
        GridState {
            widths: [0.0; GRID_COLS],
            init: false,
            resizing: 0,
            press_x: 0.0,
            start_w: 0.0,
            cursor: 0,
            anchor: 0,
            edit_row: 0,
            edit_col: 0,
            backup: String::new(),
            _hover_row_t: 0.0,
        }
    }
}

pub(crate) struct GridBuild {
    id: Id,
    /// align of each column
    aligns: Vec<TextAlign>,
    ncols: usize,
    nrows: i32,
    /// the caller's selection, written back when the grid ends
    selected: Option<Vec<bool>>,
    striped: bool,
    row_h: f32,
    total_w: f32,
    extra: f32,
    _first: i32,
    last: i32,
    row: i32,
    col: usize,
    in_row: bool,
    row_double: bool,
    focused: bool,
}

#[derive(Default)]
struct TcellState {
    t: Spring,
    init: bool,
    hover: f32,
}

#[derive(Default)]
struct FbState {
    /// fields shown as chips even with nothing picked
    active: u32,
}

fn accent_or_fg_c(ui: &Ctx) -> Color {
    if ui.accent == Accent::Neutral {
        ui.c(Token::Foreground)
    } else {
        ui.c(Token::Accent)
    }
}

fn justify_of(a: TextAlign) -> u8 {
    match a {
        TextAlign::Right => Justify::End as u8,
        TextAlign::Center => Justify::Center as u8,
        TextAlign::Left => Justify::Start as u8,
    }
}

fn paint_bottom_line(ui: &mut Ctx, k: usize, line: Color) {
    let r = ui.nodes[k].rect;
    ui.draw_rect(rect(r.x, r.y + r.h - 1.0, r.w, 1.0), corners(0.0), line);
}

impl Ctx {
    fn grid_checkbox(&mut self, id: Id, on: bool, mixed: bool) {
        let t = self.st::<[f32; 2]>(id);
        self.tween(&mut t[0], if on { 1.0 } else { 0.0 }, T_STATE);
        self.tween(&mut t[1], if mixed { 1.0 } else { 0.0 }, T_STATE);
        let c = self.leaf(id, px(16.0), px(16.0));
        let (pt, pm) = (t[0], t[1]);
        self.node(c).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            let r = ui.nodes[k].rect;
            let on = ui.c(Token::ControlOn);
            let t = fmax(pt, pm);
            let (surf, bs, g) = (
                ui.c(Token::Surface),
                ui.c(Token::BorderStrong),
                ui.c(Token::ControlGlyph),
            );
            ui.draw_rect_border(r, corners(5.0), mix(surf, on, t), mix(bs, on, t), 1.0);
            if pm > 0.01 && pt < 0.5 {
                ui.draw_rect(
                    rect(r.x + 4.0, r.y + r.h * 0.5 - 0.8, r.w - 8.0, 1.6),
                    corners(0.8),
                    g,
                );
            } else if pt > 0.02 {
                ui.draw_check(rect_inset(r, 3.5), pt, 1.6, g);
            }
        }));
        self.node(c).self_align = Align::Center as u8;
        self.mark_interactive(c, 0);
    }

    /// A spreadsheet-like table: resizable sortable columns, a sticky header,
    /// row selection with checkboxes, a keyboard cursor and virtual rows.
    /// `body(ui, first, last)` builds rows `first..last` with `data_grid_row`.
    pub fn data_grid(
        &mut self,
        id_str: &str,
        cols: &[GridColumn],
        nrows: i32,
        mut o: GridOpts,
        body: impl FnOnce(&mut Ctx, i32, i32),
    ) {
        let (first, last) = self.data_grid_begin(id_str, cols, nrows, &mut o);
        body(self, first, last);
        self.data_grid_end(&mut o);
    }

    fn data_grid_begin(
        &mut self,
        id_str: &str,
        cols: &[GridColumn],
        nrows: i32,
        o: &mut GridOpts,
    ) -> (i32, i32) {
        let ncols = cols.len().min(GRID_COLS);
        let cols = &cols[..ncols];
        let nrows = nrows.max(0);
        let id = self.make_id(id_str);
        let sid = id ^ 0x5C011;
        let row_h = if o.row_height > 0.0 {
            o.row_height
        } else {
            40.0
        };
        let has_sel = o.selected.is_some();
        let st = self.st::<GridState>(id);
        if !st.init {
            for k in 0..ncols {
                st.widths[k] = if cols[k].width > 0.0 {
                    cols[k].width
                } else {
                    150.0
                };
            }
            st.resizing = -1;
            st.edit_row = -1;
            st.edit_col = -1;
            st.cursor = -1;
            st.anchor = -1;
            st.init = true;
        }
        if let Some(c) = o.cursor.as_deref() {
            if *c >= 0 {
                st.cursor = *c;
            }
        }
        let ss = self.st::<ScrollState>(sid);
        let mut total = if has_sel { GRID_CHECK } else { 0.0 };
        for k in 0..ncols {
            total += st.widths[k];
        }
        // the last column takes any spare width, so rows and header reach the edge
        let extra = if ss.view_w > total {
            ss.view_w - total
        } else {
            0.0
        };
        total += extra;
        let view_h = if ss.view_h > 0.0 { ss.view_h } else { 400.0 };
        let mut f = ((ss.y - GRID_HEAD) / row_h).floor() as i32 - 2;
        if f < 0 {
            f = 0;
        }
        let mut l = f + (view_h / row_h).ceil() as i32 + 5;
        if l > nrows {
            l = nrows;
        }
        if f > l {
            f = l;
        }
        // keyboard: the grid is one tab stop; arrows move the cursor row
        self.interact(id, IF_FOCUSABLE);
        let focused = self.focus == id;
        if focused && nrows > 0 && st.edit_row < 0 {
            let mut c = if st.cursor < 0 { 0 } else { st.cursor };
            let page = (view_h / row_h) as i32 - 1;
            if self.key_pressed(Key::Down) {
                c += 1;
            }
            if self.key_pressed(Key::Up) {
                c -= 1;
            }
            if self.key_pressed(Key::PageDown) {
                c += page;
            }
            if self.key_pressed(Key::PageUp) {
                c -= page;
            }
            if self.key_pressed(Key::Home) {
                c = 0;
            }
            if self.key_pressed(Key::End) {
                c = nrows - 1;
            }
            c = c.clamp(0, nrows - 1);
            if c != st.cursor {
                if (self.mods & MOD_SHIFT) != 0 && has_sel {
                    if st.anchor < 0 {
                        st.anchor = if st.cursor < 0 { c } else { st.cursor };
                    }
                    let (lo, hi) = (st.anchor.min(c), st.anchor.max(c));
                    if let Some(s) = o.selected.as_deref_mut() {
                        for r in 0..nrows as usize {
                            s[r] = r as i32 >= lo && r as i32 <= hi;
                        }
                    }
                } else {
                    st.anchor = c;
                }
                st.cursor = c;
                // keep the cursor row in view (below the sticky header)
                let top = GRID_HEAD + c as f32 * row_h;
                let bottom = top + row_h;
                if top - GRID_HEAD < ss.ty {
                    ss.ty = top - GRID_HEAD;
                }
                if bottom > ss.ty + view_h {
                    ss.ty = bottom - view_h;
                }
                self.animating = true;
            }
            let space = self.key_pressed(Key::Space);
            let all = (self.mods & MOD_PRIMARY) != 0 && self.key_pressed(Key::A);
            let esc = self.key_pressed(Key::Escape);
            if let Some(s) = o.selected.as_deref_mut() {
                if space && st.cursor >= 0 {
                    s[st.cursor as usize] = !s[st.cursor as usize];
                }
                if all {
                    s[..nrows as usize].fill(true);
                }
                if esc {
                    s[..nrows as usize].fill(false);
                }
            }
        }
        if let Some(c) = o.cursor.as_deref_mut() {
            *c = st.cursor;
        }
        // frame
        let outer = self.node_new(id);
        {
            let (rc, border, surf) = (
                self.theme.radius_control,
                self.c(Token::Border),
                self.c(Token::Surface),
            );
            let on = self.node(outer);
            on.w = if o.width.kind != SizeKind::Fit {
                o.width
            } else {
                FILL
            };
            on.h = if o.height.kind != SizeKind::Fit {
                o.height
            } else {
                FILL
            };
            on.min_h = 120.0;
            on.radius = corners(rc);
            on.border = 1.0;
            on.border_color = border;
            on.bg = surf;
            on.flags |= NF_CLIP;
        }
        self.mark_interactive(outer, IF_FOCUSABLE);
        self.open(outer);
        let sb = Boxed {
            width: FILL,
            height: FILL,
            ..Default::default()
        };
        self.scroll_begin_ex(sid, &sb, true);
        let content = self.node_new(0);
        self.node(content).w = px(total);
        self.node(content).gap = 0.0;
        self.open(content);
        // sticky header: laid out at the top of the content, pushed down by the scroll offset
        let head = self.node_new(id ^ 0x4EAD);
        {
            let ir = fmax(0.0, self.theme.radius_control - 1.0);
            let (bg, line) = (self.c(Token::SurfaceMuted), self.c(Token::Border));
            let hn = self.node(head);
            hn.dir = Dir::Row as u8;
            hn.align = Align::Center as u8;
            hn.h = px(GRID_HEAD);
            hn.w = px(total);
            hn.bg = bg;
            // the header's fill follows the frame's top corners instead of poking past them
            hn.radius = Corners {
                tl: if ss.x > 0.5 { 0.0 } else { ir },
                tr: ir,
                br: 0.0,
                bl: 0.0,
            };
            hn.ty = ss.y;
            hn.flags |= NF_ON_TOP;
            hn.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                paint_bottom_line(ui, k, line)
            }));
            hn.flags |= NF_PAINT_AFTER;
        }
        self.open(head);
        self.push_id(id_str);
        if let Some(sel) = o.selected.as_deref_mut() {
            let n_sel = sel[..nrows as usize].iter().filter(|&&s| s).count() as i32;
            let cell = self.node_new(0);
            {
                let n = self.node(cell);
                n.w = px(GRID_CHECK);
                n.h = FILL;
                n.dir = Dir::Row as u8;
                n.align = Align::Center as u8;
                n.justify = Justify::Center as u8;
            }
            self.open(cell);
            let all_id = id ^ 0xA11;
            let ar = self.interact(all_id, 0);
            if ar.clicked {
                let to = n_sel < nrows;
                sel[..nrows as usize].fill(to);
            }
            self.grid_checkbox(
                all_id,
                nrows > 0 && n_sel == nrows,
                n_sel > 0 && n_sel < nrows,
            );
            if ar.hovered {
                self.set_cursor(Cursor::Hand);
            }
            self.close();
        }
        for (ku, c) in cols.iter().enumerate() {
            let k = ku as i32;
            let hid = hash(&k.to_le_bytes(), id ^ 0x4E1);
            let hr = self.interact(hid, if c.sortable { IF_FOCUSABLE } else { 0 });
            let hv = self.st::<f32>(hid);
            self.tween(
                hv,
                if hr.hovered && c.sortable { 1.0 } else { 0.0 },
                T_HOVER,
            );
            if hr.clicked && c.sortable {
                if let Some(s) = o.sort.as_deref_mut() {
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
                let bg = alpha(self.c(Token::Hover), *hv);
                let pt = self.tune(self.theme.pads.grid_header_cell, Pad::NONE, None);
                let cn = self.node(cell);
                cn.dir = Dir::Row as u8;
                cn.align = Align::Center as u8;
                cn.gap = 4.0;
                cn.w = px(st.widths[ku] + if ku == ncols - 1 { extra } else { 0.0 });
                cn.h = FILL;
                cn.pad[1] = 12.0;
                cn.pad[3] = 12.0;
                pt.apply(&mut cn.pad);
                cn.justify = justify_of(c.align);
                cn.bg = bg;
                cn.flags |= NF_CLIP;
            }
            if c.sortable {
                self.mark_interactive(cell, IF_FOCUSABLE);
                if hr.hovered {
                    self.set_cursor(Cursor::Hand);
                }
            }
            self.open(cell);
            let sort = o.sort.as_deref().copied();
            let sorted = sort.is_some_and(|s| s.column == k);
            let fs = self.fsz(self.theme.text_sm);
            let tc = if sorted {
                self.c(Token::Foreground)
            } else {
                self.c(Token::TextSecondary)
            };
            let t = self.text_node(c.title.as_bytes(), FONT_MEDIUM, fs, tc, false);
            self.node(t).line_height = 1.3;
            if c.sortable {
                let icon = if sorted {
                    if sort.unwrap().descending {
                        icons::ARROW_DOWN
                    } else {
                        icons::ARROW_UP
                    }
                } else {
                    icons::CHEVRONS_UP_DOWN
                };
                let ic = if sorted {
                    self.c(Token::Foreground)
                } else {
                    alpha(self.c(Token::TextMuted), 0.4 + 0.6 * *hv)
                };
                self.icon_node(icon, 12.0, ic);
            }
            // resize handle on the right edge
            if !c.fixed {
                let rid = hash(&k.to_le_bytes(), id ^ 0x7E5);
                let rr = self.interact(rid, IF_DRAG);
                if rr.hovered && self.mpressed[0] {
                    st.resizing = k;
                    st.press_x = self.mx;
                    st.start_w = st.widths[ku];
                }
                let active = st.resizing == k;
                if active {
                    if self.mdown[0] {
                        st.widths[ku] = clampf(st.start_w + self.mx - st.press_x, 60.0, 900.0);
                        self.active = rid;
                    } else {
                        st.resizing = -1;
                    }
                }
                let h = self.absolute(rid, st.widths[ku] - 6.0, 0.0, 12.0, GRID_HEAD);
                self.mark_interactive(h, IF_DRAG);
                if rr.hovered || active {
                    self.set_cursor(Cursor::ResizeEw);
                    let bar = self.absolute(0, 5.0, 9.0, 2.0, GRID_HEAD - 18.0);
                    let bg = if active {
                        accent_or_fg_c(self)
                    } else {
                        self.c(Token::BorderStrong)
                    };
                    self.node(bar).bg = bg;
                    self.node(bar).radius = corners(1.0);
                }
            }
            self.close();
            self.focus_ring(cell, if hr.focus_visible { 1.0 } else { 0.0 });
        }
        self.pop_id();
        self.close(); // header
        if f > 0 {
            self.leaf(0, px(total), px(f as f32 * row_h));
        }
        if focused {
            let fv = if self.focus_visible { 1.0 } else { 0.0 };
            self.focus_ring(outer, fv);
        }
        self.grid = Some(GridBuild {
            id,
            aligns: cols.iter().map(|c| c.align).collect(),
            ncols,
            nrows,
            selected: o.selected.as_deref().map(|s| s.to_vec()),
            striped: o.striped,
            row_h,
            total_w: total,
            extra,
            _first: f,
            last: l,
            row: -1,
            col: 0,
            in_row: false,
            row_double: false,
            focused,
        });
        (f, l)
    }

    fn grid_col_w(&mut self, b_id: Id, col: usize, ncols: usize, extra: f32) -> f32 {
        let st = self.st::<GridState>(b_id);
        st.widths[col] + if col == ncols - 1 { extra } else { 0.0 }
    }

    fn grid_close_row(&mut self) {
        let Some(b) = self.grid.as_ref() else { return };
        if !b.in_row {
            return;
        }
        let (id, ncols, extra) = (b.id, b.ncols, b.extra);
        if b.col > 0 {
            self.close();
        }
        loop {
            let col = self.grid.as_ref().unwrap().col;
            if col >= ncols {
                break;
            }
            let w = self.grid_col_w(id, col, ncols, extra);
            self.leaf(0, px(w), FILL);
            self.grid.as_mut().unwrap().col += 1;
        }
        self.pop_id();
        self.close();
        self.grid.as_mut().unwrap().in_row = false;
    }

    /// Begins row `row`. Returns true when it was clicked.
    pub fn data_grid_row(&mut self, row: i32) -> bool {
        if self.grid.is_none() {
            return false;
        }
        self.grid_close_row();
        let (bid, nrows, row_h, total_w, striped, focused) = {
            let b = self.grid.as_ref().unwrap();
            (b.id, b.nrows, b.row_h, b.total_w, b.striped, b.focused)
        };
        let st = self.st::<GridState>(bid);
        let rid = hash(&row.to_le_bytes(), bid ^ 0x20B);
        let r = self.interact(rid, 0);
        let has_sel = self.grid.as_ref().unwrap().selected.is_some();
        let mut sel = self
            .grid
            .as_ref()
            .unwrap()
            .selected
            .as_ref()
            .is_some_and(|s| s[row as usize]);
        let mut clicked = false;
        let double = r.double_clicked || (r.clicked && self.click_count >= 2);
        self.grid.as_mut().unwrap().row_double = double;
        if r.clicked {
            clicked = true;
            if st.edit_row < 0 {
                self.focus = bid; // a cell editor that just opened keeps the focus
            }
            let mods = self.mods;
            if let Some(s) = self.grid.as_mut().unwrap().selected.as_mut() {
                if mods & MOD_SHIFT != 0 {
                    let a = if st.anchor < 0 { row } else { st.anchor };
                    let (lo, hi) = (a.min(row), a.max(row));
                    for k in 0..nrows as usize {
                        s[k] = k as i32 >= lo && k as i32 <= hi;
                    }
                } else if mods & MOD_PRIMARY != 0 {
                    s[row as usize] = !s[row as usize];
                    st.anchor = row;
                } else {
                    for k in 0..nrows as usize {
                        s[k] = k as i32 == row;
                    }
                    st.anchor = row;
                }
                sel = s[row as usize];
            }
            st.cursor = row;
        }
        let hv = self.st::<f32>(rid);
        self.tween(hv, if r.hovered { 1.0 } else { 0.0 }, T_HIGHLIGHT);
        let mut bg = rgba(0, 0, 0, 0);
        if striped && (row & 1) != 0 {
            bg = alpha(self.c(Token::Foreground), 0.02);
        }
        bg = mix(bg, self.c(Token::Hover), *hv);
        if sel {
            bg = if self.accent == Accent::Neutral {
                self.c(Token::Active)
            } else {
                mix(
                    self.c(Token::Surface),
                    self.c(Token::Accent),
                    if self.mode == ThemeMode::Dark {
                        0.16
                    } else {
                        0.09
                    },
                )
            };
        }
        // the grid's own edge closes the last row
        let line = if row == nrows - 1 {
            rgba(0, 0, 0, 0)
        } else {
            self.c(Token::BorderSubtle)
        };
        let n = self.node_new(rid);
        {
            let rn = self.node(n);
            rn.dir = Dir::Row as u8;
            rn.align = Align::Center as u8;
            rn.h = px(row_h);
            rn.w = px(total_w);
            rn.bg = bg;
            rn.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                paint_bottom_line(ui, k, line)
            }));
            rn.flags |= NF_PAINT_AFTER;
        }
        self.mark_interactive(n, 0);
        self.open(n);
        if focused && st.cursor == row && self.focus_visible {
            // keyboard cursor: an accent bar on the left edge
            let bar = self.absolute(0, 0.0, 0.0, 2.0, row_h);
            self.node(bar).bg = accent_or_fg_c(self);
        }
        self.push_id_int(row);
        {
            let b = self.grid.as_mut().unwrap();
            b.row = row;
            b.col = 0;
            b.in_row = true;
        }
        if has_sel {
            let cell = self.node_new(0);
            {
                let n = self.node(cell);
                n.w = px(GRID_CHECK);
                n.h = FILL;
                n.dir = Dir::Row as u8;
                n.align = Align::Center as u8;
                n.justify = Justify::Center as u8;
            }
            self.open(cell);
            let cid = rid ^ 0xC4E;
            let cr = self.interact(cid, 0);
            let s = self.grid.as_mut().unwrap().selected.as_mut().unwrap();
            if cr.clicked {
                s[row as usize] = !s[row as usize];
                st.anchor = row;
            }
            let on = s[row as usize];
            self.grid_checkbox(cid, on, false);
            if cr.hovered {
                self.set_cursor(Cursor::Hand);
            }
            self.close();
        }
        clicked
    }

    /// Begins the next cell of the current row.
    pub fn data_grid_cell(&mut self) {
        let Some(b) = self.grid.as_ref() else { return };
        if !b.in_row {
            return;
        }
        let (bid, col, ncols, extra) = (b.id, b.col, b.ncols, b.extra);
        if col > 0 {
            self.close();
        }
        if col >= ncols {
            self.grid.as_mut().unwrap().col += 1;
            let c = self.node_new(0);
            self.open(c);
            return;
        }
        let align = self.grid.as_ref().unwrap().aligns[col];
        let w = self.grid_col_w(bid, col, ncols, extra);
        let cell = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.grid_cell, Pad::NONE, None);
            let cn = self.node(cell);
            cn.dir = Dir::Row as u8;
            cn.align = Align::Center as u8;
            cn.gap = 8.0;
            cn.w = px(w);
            cn.h = FILL;
            cn.pad[1] = 12.0;
            cn.pad[3] = 12.0;
            pt.apply(&mut cn.pad);
            cn.justify = justify_of(align);
            cn.flags |= NF_CLIP;
        }
        self.grid.as_mut().unwrap().col += 1;
        self.open(cell);
    }

    pub fn data_grid_cell_text(&mut self, text: &str) {
        self.data_grid_cell();
        let right = self.grid.as_ref().is_some_and(|b| {
            b.col >= 1 && b.col - 1 < b.ncols && b.aligns[b.col - 1] == TextAlign::Right
        });
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        let t = self.text_node(text.as_bytes(), FONT_BODY, fs, fg, false);
        self.node(t).line_height = 1.3;
        if right {
            self.node(t).flags |= NF_TABULAR;
        }
    }

    /// Editable text cell: double click (or Enter on the cursor row) to edit,
    /// Enter commits, Esc cancels. Returns true when an edit was committed.
    pub fn data_grid_cell_edit(&mut self, text: &mut String) -> bool {
        if !self.grid.as_ref().is_some_and(|b| b.in_row) {
            return false;
        }
        self.data_grid_cell();
        self.data_grid_edit(text)
    }

    /// Makes the current cell's text editable (see `data_grid_cell_edit`).
    pub fn data_grid_edit(&mut self, text: &mut String) -> bool {
        let Some(b) = self.grid.as_ref() else {
            return false;
        };
        if !b.in_row || b.col == 0 {
            return false;
        }
        let (bid, row, row_double, focused, col) =
            (b.id, b.row, b.row_double, b.focused, (b.col - 1) as i32);
        let st = self.st::<GridState>(bid);
        let cid = hash_u32s(&[row as u32, col as u32, 0xED17], bid);
        let fid = cid ^ 0xF1D;
        let editing = st.edit_row == row && st.edit_col == col;
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        if !editing {
            // the row takes the clicks; a double click inside this cell starts editing
            let cr = self.prev_rect(cid);
            let over = rect_contains(cr, self.mx, self.my);
            let mut start = row_double && over;
            // Enter on the cursor row edits its first editable cell
            if !start
                && focused
                && st.cursor == row
                && st.edit_row < 0
                && self.key_pressed(Key::Enter)
            {
                start = true;
                self.kpressed[Key::Enter as usize] = 0;
            }
            let t = self.text_node(text.as_bytes(), FONT_BODY, fs, fg, false);
            {
                let n = self.node(t);
                n.line_height = 1.3;
                n.id = cid;
                n.w = FILL;
            }
            if over && self.hot != 0 {
                self.set_cursor(Cursor::Text);
            }
            if start {
                st.edit_row = row;
                st.edit_col = col;
                st.backup = text.clone();
                self.focus = fid;
                self.tf_select_all = fid;
            }
            return false;
        }
        let cancel = self.focus == fid && self.key_pressed(Key::Escape);
        if cancel {
            *text = st.backup.clone();
            self.kpressed[Key::Escape as usize] = 0;
            st.edit_row = -1;
            st.edit_col = -1;
            self.focus = bid;
            let t = self.text_node(text.as_bytes(), FONT_BODY, fs, fg, false);
            self.node(t).line_height = 1.3;
            return false;
        }
        let io = InputOpts {
            size: ControlSize::Sm,
            max_len: 255,
            ..Default::default()
        };
        let mut buf = std::mem::take(text).into_bytes();
        let f = self.text_field(fid, &mut buf, 256, &io, false, false, None);
        *text = String::from_utf8(buf)
            .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
        let mut committed = false;
        if (f & SUBMITTED) != 0 || self.focus != fid {
            committed = *text != st.backup || (f & SUBMITTED) != 0;
            st.edit_row = -1;
            st.edit_col = -1;
            if f & SUBMITTED != 0 {
                self.focus = bid;
            }
        }
        committed
    }

    fn data_grid_end(&mut self, o: &mut GridOpts) {
        if self.grid.is_none() {
            return;
        }
        self.grid_close_row();
        let b = self.grid.take().unwrap();
        if b.last < b.nrows {
            self.leaf(0, px(b.total_w), px((b.nrows - b.last) as f32 * b.row_h));
        }
        if b.nrows == 0 {
            let e = self.node_new(0);
            {
                let pt = self.tune(self.theme.pads.grid_empty, Pad::NONE, None);
                let n = self.node(e);
                n.w = FILL;
                n.pad[0] = 36.0;
                n.pad[2] = 36.0;
                pt.apply(&mut n.pad);
                n.align = Align::Center as u8;
            }
            self.open(e);
            let fs = self.fsz(self.theme.text_body);
            let m = self.c(Token::TextMuted);
            self.text_node(b"No rows", FONT_BODY, fs, m, false);
            self.close();
        }
        self.close(); // content
        self.scroll_end_ex();
        self.close(); // frame
        self.last_id = b.id;
        if let (Some(dst), Some(src)) = (o.selected.as_deref_mut(), b.selected.as_ref()) {
            dst.copy_from_slice(src);
        }
        if let Some(c) = o.cursor.as_deref_mut() {
            *c = self.st::<GridState>(b.id).cursor;
        }
    }

    // ---- tree cell ----

    /// A label indented by depth with a disclosure chevron, for tree rows inside a grid.
    /// Returns true when toggled.
    pub fn tree_cell(
        &mut self,
        label: &str,
        depth: i32,
        has_children: bool,
        open: Option<&mut bool>,
        icon: Option<&str>,
    ) -> bool {
        let id = self.make_id(label) ^ 0x7CE1;
        let st = self.st::<TcellState>(id);
        let is_open = open.as_deref().is_some_and(|v| *v);
        if !st.init {
            st.t.x = if is_open { 1.0 } else { 0.0 };
            st.init = true;
        }
        self.spring(&mut st.t, if is_open { 1.0 } else { 0.0 }, SPRING_SNAPPY);
        let mut toggled = false;
        let row = self.node_new(0);
        {
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.align = Align::Center as u8;
            n.gap = 6.0;
            n.pad[3] = 18.0 * depth.max(0) as f32;
            n.w = FILL;
        }
        self.open(row);
        if has_children {
            let r = self.interact(id, 0);
            self.tween(&mut st.hover, if r.hovered { 1.0 } else { 0.0 }, T_HOVER);
            if r.clicked {
                if let Some(o) = open {
                    *o = !*o;
                    toggled = true;
                }
            }
            let b = self.node_new(id);
            {
                let bg = alpha(self.c(Token::Hover), st.hover * 1.2);
                let bn = self.node(b);
                bn.w = px(20.0);
                bn.h = px(20.0);
                bn.radius = corners(6.0);
                bn.bg = bg;
                bn.dir = Dir::Stack as u8;
                bn.align = Align::Center as u8;
                bn.justify = Justify::Center as u8;
            }
            self.mark_interactive(b, 0);
            if r.hovered {
                self.set_cursor(Cursor::Hand);
            }
            self.open(b);
            let c = self.c(Token::TextSecondary);
            self.chevron_node(-PI * 0.5 + st.t.x * PI * 0.5, 14.0, c);
            self.close();
        } else {
            self.gap(20.0);
        }
        if let Some(ic) = icon {
            let c = self.c(Token::TextSecondary);
            self.icon_node(ic, 16.0, c);
        }
        let fs = self.fsz(self.theme.text_body);
        let fg = self.c(Token::Foreground);
        let t = self.text_node(
            &label.as_bytes()[..display_len(label)],
            if has_children { FONT_MEDIUM } else { FONT_BODY },
            fs,
            fg,
            false,
        );
        self.node(t).line_height = 1.3;
        self.close();
        toggled
    }

    // ---- filter bar ----

    /// Search plus "field is value" chips. `selected[k]` is a bit set of field k's
    /// chosen options. Returns true when anything changed.
    pub fn filter_bar(
        &mut self,
        id_str: &str,
        fields: &[FilterField],
        selected: &mut [u32],
        mut search: Option<&mut String>,
    ) -> bool {
        let count = fields.len().min(selected.len()).min(32);
        let id = self.make_id(id_str);
        let st = self.st::<FbState>(id);
        let mut changed = false;
        self.push_id(id_str);
        let row = self.node_new(id);
        {
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.gap = 8.0;
            n.align = Align::Center as u8;
            n.w = FILL;
            n.flags |= NF_ROW_WRAP; // filter chips continue on a new line
        }
        self.open(row);
        if let Some(s) = search.as_deref_mut() {
            let io = InputOpts {
                placeholder: Some("Search"),
                size: ControlSize::Sm,
                width: px(200.0),
                clearable: true,
                ..Default::default()
            };
            let sid = self.make_id("#search");
            let mut buf = std::mem::take(s).into_bytes();
            let f = self.text_field(
                sid,
                &mut buf,
                usize::MAX / 2,
                &io,
                false,
                false,
                Some(icons::SEARCH),
            );
            *s = String::from_utf8(buf)
                .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
            if f & CHANGED != 0 {
                changed = true;
            }
        }
        for k in 0..count {
            if selected[k] == 0 && st.active & (1u32 << k) == 0 {
                continue;
            }
            let f = &fields[k];
            self.push_id_int(k as i32);
            let cid = self.make_id("chip");
            let pid = cid ^ 0x3E40;
            let pi = self.popup_get(pid, true);
            let r = self.interact(cid, IF_FOCUSABLE);
            if let Some(i) = pi {
                if r.clicked {
                    let o = self.popups[i].open;
                    self.popup_set(pid, !o);
                    self.popups[i].at_mouse = false;
                }
            }
            let hv = self.st::<f32>(cid);
            let popen = pi.is_some_and(|i| self.popups[i].open);
            self.tween(hv, if r.hovered || popen { 1.0 } else { 0.0 }, T_HOVER);
            let chip = self.node_new(cid);
            {
                let rc = fmin(self.theme.radius_control, 30.0 * 0.5);
                let bg = mix(
                    self.c(Token::Surface),
                    self.c(Token::Foreground),
                    0.04 + 0.04 * *hv,
                );
                let bs = self.c(Token::BorderStrong);
                let pt = self.tune(self.theme.pads.filter_chip, Pad::NONE, None);
                let cn = self.node(chip);
                cn.dir = Dir::Row as u8;
                cn.align = Align::Center as u8;
                cn.gap = 6.0;
                cn.h = px(30.0);
                cn.pad[3] = 10.0;
                cn.pad[1] = 4.0;
                pt.apply(&mut cn.pad);
                cn.radius = corners(rc);
                cn.bg = bg;
                cn.border = 1.0;
                cn.border_color = bs;
                cn.self_align = ALIGN_NOSTRETCH;
            }
            self.mark_interactive(chip, IF_FOCUSABLE);
            if r.hovered {
                self.set_cursor(Cursor::Hand);
            }
            self.open(chip);
            let sec = self.c(Token::TextSecondary);
            if let Some(ic) = f.icon {
                self.icon_node(ic, 14.0, sec);
            }
            let fs = self.fsz(self.theme.text_sm);
            let nt = self.text_node(f.name.as_bytes(), FONT_BODY, fs, sec, false);
            self.node(nt).line_height = 1.2;
            let n = selected[k].count_ones();
            let mut what = "any".to_string();
            if n == 1 {
                for (o, opt) in f.options.iter().enumerate().take(32) {
                    if selected[k] & (1u32 << o) != 0 {
                        what = opt.to_string();
                    }
                }
            } else if n > 1 {
                what = format!("{n} selected");
            }
            let m = self.c(Token::TextMuted);
            let is = self.text_node(b"is", FONT_BODY, fs, m, false);
            self.node(is).line_height = 1.2;
            let vc = if n != 0 { self.c(Token::Foreground) } else { m };
            let vt = self.text_node(what.as_bytes(), FONT_MEDIUM, fs, vc, false);
            self.node(vt).line_height = 1.2;
            if self.icon_button(
                icons::X,
                ButtonOpts {
                    size: ControlSize::Sm,
                    tooltip: Some("Remove filter"),
                    ..Default::default()
                },
            ) {
                selected[k] = 0;
                st.active &= !(1u32 << k);
                changed = true;
            }
            let ln = self.last_node;
            self.node(ln).w = px(22.0);
            self.node(ln).h = px(22.0);
            self.close();
            self.focus_ring(chip, if r.focus_visible { 1.0 } else { 0.0 });
            if self.popup_begin(
                pid,
                cid,
                Placement::BottomStart as u8,
                220.0,
                6.0,
                0.0,
                true,
            ) {
                self.menu_label(f.name);
                for (o, opt) in f.options.iter().enumerate().take(32) {
                    self.push_id_int(o as i32);
                    // options toggle without closing: rebuild a check row
                    let oid = self.make_id(opt);
                    let orr = self.interact(oid, 0);
                    let mut on = selected[k] & (1u32 << o) != 0;
                    if orr.clicked {
                        selected[k] ^= 1u32 << o;
                        changed = true;
                        on = !on;
                    }
                    let oh = self.st::<f32>(oid);
                    self.tween(oh, if orr.hovered { 1.0 } else { 0.0 }, T_HIGHLIGHT);
                    let it = self.node_new(oid);
                    {
                        let (rp, bg) = (
                            fmax(6.0, self.theme.radius_panel - 6.0),
                            alpha(self.c(Token::Active), *oh),
                        );
                        let pt = self.tune(self.theme.pads.filter_item, Pad::NONE, None);
                        let n = self.node(it);
                        n.dir = Dir::Row as u8;
                        n.align = Align::Center as u8;
                        n.gap = 10.0;
                        n.h = px(32.0);
                        n.pad[1] = 10.0;
                        n.pad[3] = 10.0;
                        pt.apply(&mut n.pad);
                        n.w = FILL;
                        n.self_align = Align::Stretch as u8;
                        n.radius = corners(rp);
                        n.bg = bg;
                    }
                    self.mark_interactive(it, 0);
                    if orr.hovered {
                        self.set_cursor(Cursor::Hand);
                    }
                    self.open(it);
                    self.grid_checkbox(oid ^ 0xCB, on, false);
                    let fs = self.fsz(self.theme.text_body);
                    let fg = self.c(Token::Foreground);
                    let ot = self.text_node(opt.as_bytes(), FONT_BODY, fs, fg, false);
                    self.node(ot).line_height = 1.3;
                    self.close();
                    self.pop_id();
                }
                self.popup_end();
            }
            self.pop_id();
        }
        // add a filter
        let mo = MenuOpts {
            icon: Some(icons::FILTER),
            variant: ButtonVariant::Ghost,
            ..Default::default()
        };
        let avail = (0..count)
            .filter(|&k| selected[k] == 0 && st.active & (1u32 << k) == 0)
            .count();
        if avail > 0 && self.menu_begin("Filter##add", &mo) {
            for k in 0..count {
                if selected[k] != 0 || st.active & (1u32 << k) != 0 {
                    continue;
                }
                self.push_id_int(k as i32);
                if self.menu_item_ex(
                    fields[k].name,
                    MenuItemOpts {
                        icon: fields[k].icon,
                        ..Default::default()
                    },
                ) {
                    st.active |= 1u32 << k;
                    // open the new chip's value list right away
                    self.push_id_int(k as i32);
                    self.pop_id();
                }
                self.pop_id();
            }
            self.menu_end();
        }
        if avail > 0 {
            let ln = self.last_node;
            self.node(ln).h = px(30.0);
        }
        let any = selected[..count].iter().any(|&s| s != 0);
        if any || search.as_deref().is_some_and(|s| !s.is_empty()) {
            if self.button(
                "Clear all",
                ButtonOpts {
                    variant: ButtonVariant::Link,
                    size: ControlSize::Sm,
                    ..Default::default()
                },
            ) {
                selected[..count].fill(0);
                st.active = 0;
                if let Some(s) = search.as_deref_mut() {
                    s.clear();
                }
                changed = true;
            }
        }
        self.close();
        self.pop_id();
        self.last_id = id;
        changed
    }
}
