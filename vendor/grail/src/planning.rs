//! Planning views: kanban board, week calendar and gantt chart.
use crate::ctx::*;
use crate::layout::*;
use crate::theme::{alpha, mix};
use crate::widgets::ScrollState;
use crate::*;
use std::rc::Rc;

fn acc(ui: &Ctx) -> Color {
    if ui.accent == Accent::Neutral {
        ui.c(Token::Foreground)
    } else {
        ui.c(Token::Accent)
    }
}

/// A neutral tone becomes the accent tone.
fn tone_or_accent(t: Tone) -> Tone {
    if t == Tone::Neutral {
        Tone::Accent
    } else {
        t
    }
}

/// min(max(x, lo), hi).
fn clampi(x: i32, lo: i32, hi: i32) -> i32 {
    x.max(lo).min(hi)
}

// ===========================================================================
// Kanban
// ===========================================================================

#[derive(Default)]
struct KbState {
    drag_card: i32, // card id being dragged, or -1
    from_col: i32,
    grab_x: f32,
    grab_y: f32,
    drag_h: f32, // height of the lifted card: the size of the hole it leaves and opens
    pending: bool,
    press_card: i32,
    press_col: i32,
    press_x: f32,
    press_y: f32,
    lift: Spring,
    gen: i32, // bumps on every drop: cards reset their shift
    settle_card: i32,
    settle_dx: f32,
    settle_dy: f32,
    settle_pending: bool,
    slot_x: f32,
    slot_y: f32,
    // keyboard moves: Space lifts the focused card, arrows choose the slot, Enter drops
    kbd: bool,
    kdrop: bool,
    kcol: i32,
    kidx: i32,
    ncols: i32,
    hole_x: f32,
    hole_y: f32,
    kx: Spring,
    ky: Spring,
    init: bool,
}

#[derive(Default)]
struct KbCardState {
    y: Spring,
    sx: Spring,
    sy: Spring,
    hover: f32,
    gen: i32,
}

#[derive(Default)]
struct KbColState {
    hl: f32,
    grow: f32,
    gen: i32,
}

struct KbBuild {
    id: Id,
    st: &'static mut KbState,
    col: i32, // current column index
    col_node: i32,
    hole_node: i32,
    card_pos: i32,     // position of the next card, the dragged card left out
    passed_drag: bool, // the dragged card came earlier in this column
    target_col: i32,
    target_index: i32,
    hole_y: f32, // where the dragged card would land (absolute)
    hole_x: f32,
    col_is_target: bool,
    bare: bool, // the current column's cards are bare
}

/// The kanban boards being built.
#[derive(Default)]
struct KbSlot {
    stack: Vec<KbBuild>,
}
const KB_SLOT: u32 = 0x4B41_4E42;

const KB_GAP: f32 = 8.0;
const KB_HEAD: f32 = 50.0; // column padding, header and gap above the first card

/// A card dropped somewhere: which card, and where it goes.
#[derive(Clone, Copy, Debug, Default)]
pub struct KanbanMove {
    pub card: i32,
    pub from_column: i32,
    pub to_column: i32,
    pub to_index: i32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct KanbanColumnOpts {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    /// color of the dot before the title
    pub dot: Color,
    /// card limit, shown as "n / limit" (0 = none)
    pub limit: i32,
    /// default 280
    pub width: f32,
    /// icon before the title (in place of the dot)
    pub icon: Option<&'static str>,
    /// colour of `icon`; unset = TextSecondary
    pub icon_color: Color,
    /// no box: a transparent column with a 1 px line on its left (none on the first column),
    /// columns touching, 12 px side padding. Give every column the same `min_height` for
    /// full-height lines.
    pub lined: bool,
    /// no "+" button in the header
    pub no_add: bool,
    /// cards in this column have no fill, border, shadow or padding: the content draws its own
    /// card (e.g. a task card with its subtasks under `tree_guides`), dragged as one
    pub bare_cards: bool,
    /// minimum column height (default 120)
    pub min_height: f32,
}

impl Ctx {
    fn kb_cur(&mut self) -> Option<&'static mut KbBuild> {
        self.st::<KbSlot>(KB_SLOT).stack.last_mut()
    }

    /// A kanban board: columns of draggable cards. Build columns with
    /// `kanban_column_begin`, cards with `kanban_card_begin`; `kanban_end`
    /// reports a drop.
    pub fn kanban_begin(&mut self, id_str: &str) {
        let id = self.make_id(id_str);
        let st = self.st::<KbState>(id);
        if !st.init {
            st.drag_card = -1;
            st.settle_card = -1;
            st.init = true;
        }
        let b = KbBuild {
            id,
            st,
            col: -1,
            col_node: 0,
            hole_node: 0,
            card_pos: 0,
            passed_drag: false,
            target_col: -1,
            target_index: 0,
            hole_y: 0.0,
            hole_x: 0.0,
            col_is_target: false,
            bare: false,
        };
        let st = self.st::<KbState>(id);
        // start a drag once the pointer moves a few points from the press
        if st.pending && self.mdown[0] && st.drag_card < 0 {
            let dx = self.mx - st.press_x;
            let dy = self.my - st.press_y;
            if dx * dx + dy * dy > 25.0 {
                st.drag_card = st.press_card;
                st.from_col = st.press_col;
                st.pending = false;
                st.settle_card = -1;
            }
        }
        if !self.mdown[0] {
            st.pending = false;
        }
        self.spring(
            &mut st.lift,
            if st.drag_card >= 0 { 1.0 } else { 0.0 },
            SPRING_SNAPPY,
        );
        if st.kbd && st.drag_card >= 0 {
            if self.key_pressed(Key::Up) {
                st.kidx = (st.kidx - 1).max(0);
                self.kpressed[Key::Up as usize] = 0;
            }
            if self.key_pressed(Key::Down) {
                st.kidx += 1;
                self.kpressed[Key::Down as usize] = 0;
            }
            if self.key_pressed(Key::Left) {
                st.kcol = (st.kcol - 1).max(0);
                self.kpressed[Key::Left as usize] = 0;
            }
            if self.key_pressed(Key::Right) {
                st.kcol = i32::min((st.ncols - 1).max(0), st.kcol + 1);
                self.kpressed[Key::Right as usize] = 0;
            }
            if self.key_pressed(Key::Enter) || self.key_pressed(Key::Space) {
                st.kdrop = true;
                self.kpressed[Key::Enter as usize] = 0;
                self.kpressed[Key::Space as usize] = 0;
            }
            if self.key_pressed(Key::Escape) {
                st.drag_card = -1;
                st.kbd = false;
                self.kpressed[Key::Escape as usize] = 0;
            }
            self.animating = true;
        } else if st.drag_card >= 0 {
            self.active = id;
            self.animating = true;
            self.set_cursor(Cursor::Move);
        }
        let sb = Boxed {
            width: FILL,
            ..Default::default()
        };
        let ss = self.st::<ScrollState>(id ^ 0x5C2);
        ss.fade = self.backdrop(); // columns past the edge fade out
        self.scroll_begin_ex(id ^ 0x5C2, &sb, true);
        let cur = self.current();
        self.node(cur).h = FIT;
        self.node(cur).min_h = 0.0;
        let row = self.node_new(id);
        {
            let pt = self.tune(self.theme.pads.kanban, Pad::NONE, None);
            let n = self.node(row);
            n.dir = Dir::Row as u8;
            n.gap = 14.0;
            n.align = Align::Start as u8;
            n.pad[2] = 8.0;
            pt.apply(&mut n.pad);
        }
        self.open(row);
        self.push_id(id_str);
        self.st::<KbSlot>(KB_SLOT).stack.push(b);
    }

    pub fn kanban_column_begin(
        &mut self,
        title: &str,
        card_count: i32,
        o: KanbanColumnOpts,
    ) -> bool {
        let Some(b) = self.kb_cur() else { return false };
        let st: &'static mut KbState = unsafe { &mut *(b.st as *mut KbState) };
        b.col += 1;
        b.card_pos = 0;
        b.passed_drag = false;
        b.bare = o.bare_cards;
        let inset = if o.lined { 12.0 } else { 8.0 }; // the slot's side inset
        let c = b.col;
        let cid = hash(&c.to_le_bytes(), b.id ^ 0xC01);
        let cr = self.prev_rect(cid);
        b.col_is_target = st.drag_card >= 0
            && self.has_prev_rect(cid)
            && (if st.kbd {
                c == st.kcol
            } else {
                self.mx >= cr.x - 7.0 && self.mx < cr.x + cr.w + 7.0
            });
        if b.col_is_target {
            b.target_col = c;
            b.target_index = 0;
            b.hole_y = cr.y + KB_HEAD;
            b.hole_x = cr.x + inset;
        }
        let cs = self.st::<KbColState>(cid);
        if cs.gen != st.gen {
            cs.grow = 0.0; // the dropped card fills the room now
            cs.gen = st.gen;
        }
        self.tween(&mut cs.hl, if b.col_is_target { 1.0 } else { 0.0 }, T_STATE);
        let col = self.node_new(cid);
        let width = if o.width > 0.0 { o.width } else { 280.0 };
        let dark = self.mode == ThemeMode::Dark;
        let bg = if dark {
            mix(self.c(Token::Background), self.c(Token::Surface), 0.55)
        } else {
            self.c(Token::SurfaceMuted)
        };
        let radius = corners(self.theme.radius_panel);
        {
            let pt = self.tune(self.theme.pads.kanban_column, o.padding, o.density);
            let cn = self.node(col);
            cn.w = px(width);
            cn.gap = KB_GAP;
            cn.pad[0] = 10.0;
            cn.pad[1] = 8.0;
            cn.pad[3] = 8.0;
            cn.pad[2] = 10.0;
            pt.apply(&mut cn.pad);
            cn.radius = radius;
            cn.bg = bg;
            cn.min_h = if o.min_height > 0.0 {
                o.min_height
            } else {
                120.0
            };
            if o.lined {
                cn.pad[1] = 12.0;
                cn.pad[3] = 12.0;
                pt.apply(&mut cn.pad);
                cn.radius = corners(0.0);
                cn.bg = rgba(0, 0, 0, 0);
            }
            if st.drag_card >= 0 && st.from_col == c {
                cn.flags |= NF_ON_TOP; // the lifted card paints above other columns
            }
        }
        let neutral = self.accent == Accent::Neutral;
        let hl = cs.hl;
        let hl_c = if neutral {
            self.c(Token::BorderStrong)
        } else {
            alpha(acc(self), 0.45)
        };
        if o.lined {
            // columns touch: a hairline on the left of every column but the first
            let row = self.current();
            self.node(row).gap = 0.0;
            let line = self.c(Token::Border);
            let wash = if neutral {
                alpha(self.c(Token::Foreground), 0.03)
            } else {
                alpha(acc(self), 0.05)
            };
            let first = c == 0;
            let cn = self.node(col);
            cn.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let r = ui.nodes[k].rect;
                if hl > 0.01 {
                    ui.draw_rect(r, corners(0.0), alpha(wash, hl));
                }
                if !first {
                    let s = ui.scale.max(0.5);
                    let x = (r.x * s).round() / s;
                    ui.draw_rect(
                        rect(x, r.y, s.round().max(1.0) / s, r.h),
                        corners(0.0),
                        line,
                    );
                }
            }));
        } else {
            let cn = self.node(col);
            cn.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                if hl > 0.01 {
                    let (r, rad) = (ui.nodes[k].rect, ui.nodes[k].radius);
                    ui.draw_rect_border(r, rad, rgba(0, 0, 0, 0), alpha(hl_c, hl), 1.0);
                }
            }));
            cn.flags |= NF_PAINT_AFTER;
        }
        self.kb_cur().unwrap().col_node = col;
        self.open(col);
        // the slot the card would drop into; placed in column_end
        let hole = self.absolute(0, inset, KB_HEAD, width - inset * 2.0, 0.0);
        let hr = corners(self.theme.radius_control - 2.0);
        self.node(hole).radius = hr;
        self.kb_cur().unwrap().hole_node = hole;
        let head = self.node_new(0);
        {
            let pt = self.tune(self.theme.pads.kanban_column_header, Pad::NONE, None);
            let n = self.node(head);
            n.dir = Dir::Row as u8;
            n.gap = 8.0;
            n.align = Align::Center as u8;
            n.pad[1] = 2.0;
            n.pad[3] = 6.0;
            pt.apply(&mut n.pad);
            n.h = px(32.0);
        }
        self.open(head);
        if let Some(ic) = o.icon {
            let icc = if o.icon_color.is_set() {
                self.color_of(o.icon_color)
            } else {
                self.c(Token::TextSecondary)
            };
            self.icon_node(ic, 14.0, icc);
        } else if o.dot.is_set() {
            let dot = self.leaf(0, px(8.0), px(8.0));
            let dc = self.color_of(o.dot);
            self.node(dot).radius = corners(4.0);
            self.node(dot).bg = dc;
        }
        let fs = self.fsz(self.theme.text_sm);
        let fg = self.c(Token::Foreground);
        let t = self.text_node(
            &title.as_bytes()[..display_len(title)],
            FONT_MEDIUM,
            fs,
            fg,
            false,
        );
        self.node(t).line_height = 1.3;
        let over = o.limit > 0 && card_count > o.limit;
        let cnt_s = if o.limit > 0 {
            format!("{} / {}", card_count, o.limit)
        } else {
            format!("{}", card_count)
        };
        let fs = self.fsz(self.theme.text_xs);
        let cc = if over {
            self.c(Token::Danger)
        } else {
            self.c(Token::TextMuted)
        };
        let cnt = self.text_node(cnt_s.as_bytes(), FONT_MEDIUM, fs, cc, false);
        self.node(cnt).line_height = 1.3;
        self.spacer();
        let mut add = false;
        if !o.no_add {
            self.push_id_int(c);
            add = self.icon_button(
                icons::PLUS,
                ButtonOpts {
                    size: ControlSize::Sm,
                    tooltip: Some("Add card"),
                    ..Default::default()
                },
            );
            self.pop_id();
            let ln = self.last_node;
            self.node(ln).w = px(26.0);
            self.node(ln).h = px(26.0);
        }
        self.close();
        self.push_id_int(c);
        add
    }

    /// A card of the current column; true when clicked.
    pub fn kanban_card_begin(&mut self, card_id: i32) -> bool {
        let Some(b) = self.kb_cur() else {
            let n = self.node_new(0);
            self.open(n);
            self.push_id_int(card_id);
            return false;
        };
        let st: &'static mut KbState = unsafe { &mut *(b.st as *mut KbState) };
        let kid = hash(&card_id.to_le_bytes(), b.id ^ 0xCA2D);
        let r = self.interact(kid, IF_FOCUSABLE);
        let kr = self.prev_rect(kid); // the layout slot, without the shift
        let dragged = st.drag_card == card_id;
        let cs = self.st::<KbCardState>(kid ^ 0x51);
        if cs.gen != st.gen {
            // a drop reordered the data: every card now sits where it was shown
            cs.y = Spring::default();
            cs.gen = st.gen;
        }
        if st.settle_pending && card_id == st.settle_card {
            cs.sx.x = st.settle_dx;
            cs.sy.x = st.settle_dy;
            cs.sx.v = 0.0;
            cs.sy.v = 0.0;
            st.settle_pending = false;
        }
        if r.focus_visible && st.drag_card < 0 && self.key_pressed(Key::Space) {
            self.kpressed[Key::Space as usize] = 0;
            st.drag_card = card_id;
            st.from_col = b.col;
            st.kbd = true;
            st.kdrop = false;
            st.kcol = b.col;
            st.kidx = b.card_pos;
            st.drag_h = kr.h;
            st.kx.x = kr.x;
            st.ky.x = kr.y;
            st.kx.v = 0.0;
            st.ky.v = 0.0;
            st.hole_x = kr.x;
            st.hole_y = kr.y;
            st.settle_card = -1;
        }
        if r.hovered && self.mpressed[0] && st.drag_card < 0 {
            st.pending = true;
            st.press_card = card_id;
            st.press_col = b.col;
            st.press_x = self.mx;
            st.press_y = self.my;
            st.grab_x = self.mx - kr.x;
            st.grab_y = self.my - kr.y;
            st.drag_h = kr.h;
        }
        let mut shift = 0.0f32;
        if st.drag_card >= 0 && !dragged && self.has_prev_rect(kid) {
            let step = st.drag_h + KB_GAP;
            // where the card shows with the lifted card's hole closed
            let mut closed = if b.col == st.from_col && b.passed_drag {
                -step
            } else {
                0.0
            };
            if b.col_is_target {
                let below = if st.kbd {
                    b.card_pos < st.kidx
                } else {
                    self.my > kr.y + closed + kr.h * 0.5
                };
                if below {
                    b.target_index = b.card_pos + 1;
                    b.hole_y = kr.y + closed + kr.h + KB_GAP;
                } else {
                    closed += step; // below the drop point: make room
                }
            }
            shift = closed;
        }
        if dragged {
            b.passed_drag = true;
        } else {
            b.card_pos += 1;
        }
        self.spring(&mut cs.y, shift, SPRING_SMOOTH);
        self.spring(&mut cs.sx, 0.0, SPRING_SMOOTH);
        self.spring(&mut cs.sy, 0.0, SPRING_SMOOTH);
        self.tween(
            &mut cs.hover,
            if r.hovered && st.drag_card < 0 {
                1.0
            } else {
                0.0
            },
            T_HOVER,
        );
        let settling = card_id == st.settle_card && (cs.sx.x.abs() > 0.5 || cs.sy.x.abs() > 0.5);
        let n = self.node_new(kid);
        let rad = corners(self.theme.radius_control - 2.0);
        let surface = self.c(Token::Surface);
        let bc = mix(self.c(Token::Border), self.c(Token::BorderStrong), cs.hover);
        {
            let pt = self.tune(self.theme.pads.kanban_card, Pad::NONE, None);
            let cn = self.node(n);
            cn.w = FILL;
            cn.gap = 8.0;
            cn.pad[0] = 12.0;
            cn.pad[2] = 12.0;
            cn.pad[1] = 12.0;
            cn.pad[3] = 12.0;
            pt.apply(&mut cn.pad);
            cn.radius = rad;
            cn.bg = surface;
            cn.border = 1.0;
            cn.border_color = bc;
            cn.elevation = Elevation::Resting;
            cn.elevation_alpha = 1.0;
            if b.bare {
                cn.pad = [0.0; 4];
                cn.gap = 6.0;
                cn.bg = rgba(0, 0, 0, 0);
                cn.border = 0.0;
                cn.elevation = Elevation::None;
            }
            cn.tx = cs.sx.x;
            cn.ty = cs.y.x + cs.sy.x - 1.5 * cs.hover; // a hovered card rises a little
            if cs.hover > 0.01 && !b.bare {
                cn.elevation = Elevation::Raised;
                cn.elevation_alpha = 0.4 + 0.6 * cs.hover;
            }
        }
        if dragged && kr.w > 0.0 && st.kbd {
            self.spring(&mut st.kx, st.hole_x, SPRING_SMOOTH);
            self.spring(&mut st.ky, st.hole_y, SPRING_SMOOTH);
            st.slot_x = kr.x;
            st.slot_y = kr.y;
            self.node(n).tx = st.kx.x - kr.x;
            self.node(n).ty = st.ky.x - kr.y;
        } else if dragged && kr.w > 0.0 {
            st.slot_x = kr.x;
            st.slot_y = kr.y;
            self.node(n).tx = self.mx - st.grab_x - kr.x;
            self.node(n).ty = self.my - st.grab_y - kr.y;
        }
        if dragged || settling {
            let lift = st.lift.x;
            {
                let cn = self.node(n);
                cn.scale = 1.0 + 0.03 * lift;
                cn.elevation = Elevation::Floating;
                cn.elevation_alpha = fmax(0.25, lift);
                cn.flags |= NF_ON_TOP;
            }
            if b.bare {
                // a lifted group needs a plate under its shadow
                let sf = self.c(Token::Surface);
                self.node(n).bg = sf;
            }
            let colnode = b.col_node;
            self.node(colnode).flags |= NF_ON_TOP; // above the neighbouring columns too
        }
        self.mark_interactive(n, IF_FOCUSABLE);
        if r.hovered && st.drag_card < 0 {
            self.set_cursor(Cursor::Hand);
        }
        self.open(n);
        self.focus_ring(n, if r.focus_visible { 1.0 } else { 0.0 });
        self.last_id = kid;
        self.push_id_int(card_id);
        r.clicked && st.drag_card < 0
    }

    pub fn kanban_card_end(&mut self) {
        self.pop_id();
        self.close();
    }

    pub fn kanban_column_end(&mut self) {
        self.pop_id();
        if let Some(b) = self.kb_cur() {
            let st: &'static mut KbState = unsafe { &mut *(b.st as *mut KbState) };
            let c = b.col;
            let cid = hash(&c.to_le_bytes(), b.id ^ 0xC01);
            let cs = self.st::<KbColState>(cid);
            let opens = b.col_is_target && st.drag_card >= 0;
            // room for the card when it comes from another column
            self.tween(
                &mut cs.grow,
                if opens && st.from_col != c {
                    st.drag_h + KB_GAP
                } else {
                    0.0
                },
                0.16,
            );
            if cs.grow > 0.5 {
                self.gap(cs.grow - KB_GAP);
            }
            if opens {
                let cr = self.prev_rect(cid);
                let neutral = self.accent == Accent::Neutral;
                let dark = self.mode == ThemeMode::Dark;
                let bg = if neutral {
                    alpha(self.c(Token::Foreground), 0.025)
                } else {
                    alpha(acc(self), if dark { 0.07 } else { 0.045 })
                };
                let bc = if neutral {
                    self.c(Token::BorderStrong)
                } else {
                    alpha(acc(self), 0.4)
                };
                let h = self.node(b.hole_node);
                h.fy = b.hole_y - cr.y;
                h.h = px(st.drag_h);
                // a flat, quiet slot: a hairline and the faintest fill, no tinted glow
                h.bg = bg;
                h.border = 1.0;
                h.border_color = bc;
            }
        }
        self.close();
    }

    /// Ends the board. True when a card was dropped (`mv` says where).
    pub fn kanban_end(&mut self, mv: Option<&mut KanbanMove>) -> bool {
        if self.kb_cur().is_none() {
            return false;
        }
        self.pop_id();
        self.close();
        self.scroll_end_ex();
        let b = self.kb_cur().unwrap();
        let st: &'static mut KbState = unsafe { &mut *(b.st as *mut KbState) };
        let mut dropped = false;
        st.ncols = b.col + 1;
        if st.kbd && st.drag_card >= 0 {
            if b.target_col >= 0 {
                st.kidx = b.target_index;
                st.hole_x = b.hole_x;
                st.hole_y = b.hole_y;
            }
            if st.kdrop && b.target_col >= 0 {
                dropped = true;
                if let Some(m) = mv {
                    *m = KanbanMove {
                        card: st.drag_card,
                        from_column: st.from_col,
                        to_column: b.target_col,
                        to_index: b.target_index,
                    };
                }
                st.settle_dx = st.kx.x - b.hole_x;
                st.settle_dy = st.ky.x - b.hole_y;
                st.settle_card = st.drag_card;
                st.settle_pending = true;
                st.gen += 1;
                st.drag_card = -1;
                st.kbd = false;
                st.kdrop = false;
            }
        } else if st.drag_card >= 0 && !self.mdown[0] {
            if b.target_col >= 0 {
                dropped = true;
                if let Some(m) = mv {
                    *m = KanbanMove {
                        card: st.drag_card,
                        from_column: st.from_col,
                        to_column: b.target_col,
                        to_index: b.target_index,
                    };
                }
                // glide from where it was let go into its new slot
                st.settle_dx = self.mx - st.grab_x - b.hole_x;
                st.settle_dy = self.my - st.grab_y - b.hole_y;
                st.gen += 1;
            } else {
                // let go outside the board: glide home
                st.settle_dx = self.mx - st.grab_x - st.slot_x;
                st.settle_dy = self.my - st.grab_y - st.slot_y;
            }
            st.settle_card = st.drag_card;
            st.settle_pending = true;
            st.drag_card = -1;
        }
        let id = b.id;
        self.st::<KbSlot>(KB_SLOT).stack.pop();
        self.last_id = id;
        dropped
    }

    /// Scope form of a column; `f` gets true when "+" was clicked.
    pub fn kanban_column(
        &mut self,
        title: &str,
        card_count: i32,
        o: KanbanColumnOpts,
        f: impl FnOnce(&mut Ctx, bool),
    ) {
        let add = self.kanban_column_begin(title, card_count, o);
        f(self, add);
        self.kanban_column_end();
    }

    /// Scope form of a card; `f` gets true when it was clicked.
    pub fn kanban_card(&mut self, card_id: i32, f: impl FnOnce(&mut Ctx, bool)) {
        let clicked = self.kanban_card_begin(card_id);
        f(self, clicked);
        self.kanban_card_end();
    }
}

// ===========================================================================
// Week calendar
// ===========================================================================

#[derive(Default)]
struct WeekState {
    drag: i32,
    mode: i32, // 1 move, 2 resize
    grab: f32,
    moved: bool,
    press_x: f32,
    press_y: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CalEvent<'a> {
    pub title: &'a str,
    pub detail: Option<&'a str>,
    /// 0 = Monday .. 6 = Sunday
    pub day: i32,
    /// hours, e.g. 9.5 for 9:30
    pub start: f32,
    pub end: f32,
    pub tone: Tone,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WeekOpts {
    /// visible hours (default 7..21)
    pub start_hour: f32,
    pub end_hour: f32,
    /// default 52
    pub hour_height: f32,
    /// default 460
    pub height: Size,
    pub read_only: bool,
}

const WD_SHORT: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const WEEK_MIN_DAY: f32 = 76.0; // narrowest readable day column

#[derive(Clone, Copy)]
struct WeekPaint {
    h0: f32,
    h1: f32,
    hh: f32,
    gutter: f32,
    dw: f32,
    today: i32,
    now: f32,
    line: Color,
    faint: Color,
    label: Color,
    now_c: Color,
}

fn paint_week_grid(ui: &mut Ctx, k: usize, p: &WeekPaint) {
    let r = ui.nodes[k].rect;
    let fs = ui.fsz(ui.theme.text_xs);
    let mut h = p.h0 as i32;
    while h <= p.h1 as i32 {
        let y = r.y + (h as f32 - p.h0) * p.hh;
        // the frame's own border closes the last hour, so its rounded corners stay clean
        if h < p.h1 as i32 {
            ui.draw_rect(
                rect(r.x + p.gutter, y, r.w - p.gutter, 1.0),
                corners(0.0),
                p.line,
            );
        }
        if h < p.h1 as i32 {
            ui.draw_rect(
                rect(r.x + p.gutter, y + p.hh * 0.5, r.w - p.gutter, 1.0),
                corners(0.0),
                p.faint,
            );
        }
        if h > p.h0 as i32 && h < p.h1 as i32 {
            let s = format!("{:02}:00", h);
            let w = ui.text_width(FONT_BODY, fs, s.as_bytes(), true);
            let lh = ui.font_line_height(FONT_BODY, fs);
            ui.draw_text_line(
                FONT_BODY,
                fs,
                r.x + p.gutter - 10.0 - w,
                y - lh * 0.5,
                p.label,
                s.as_bytes(),
                true,
            );
        }
        h += 1;
    }
    for d in 0..7 {
        ui.draw_rect(
            rect(r.x + p.gutter + d as f32 * p.dw, r.y, 1.0, r.h),
            corners(0.0),
            p.line,
        );
    }
    if p.today >= 0 && p.now >= p.h0 && p.now <= p.h1 {
        let y = r.y + (p.now - p.h0) * p.hh;
        let x = r.x + p.gutter + p.today as f32 * p.dw;
        ui.draw_rect(rect(x, y - 1.0, p.dw, 2.0), corners(1.0), p.now_c);
        ui.draw_circle(vec2(x, y), 4.5, p.now_c);
    }
}

/// Local (hour, minute, second).
pub fn local_hms() -> (i32, i32, i32) {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct SystemTime {
            year: u16,
            month: u16,
            dow: u16,
            day: u16,
            hour: u16,
            min: u16,
            sec: u16,
            ms: u16,
        }
        extern "system" {
            fn GetLocalTime(st: *mut SystemTime);
        }
        let mut st = SystemTime {
            year: 0,
            month: 0,
            dow: 0,
            day: 0,
            hour: 0,
            min: 0,
            sec: 0,
            ms: 0,
        };
        unsafe { GetLocalTime(&mut st) };
        (st.hour as i32, st.min as i32, st.sec as i32)
    }
    #[cfg(unix)]
    {
        #[repr(C)]
        struct Tm {
            sec: i32,
            min: i32,
            hour: i32,
            mday: i32,
            mon: i32,
            year: i32,
            wday: i32,
            yday: i32,
            isdst: i32,
            gmtoff: i64,
            zone: *const u8,
        }
        extern "C" {
            fn time(t: *mut i64) -> i64;
            fn localtime_r(t: *const i64, tm: *mut Tm) -> *mut Tm;
        }
        let mut tm = Tm {
            sec: 0,
            min: 0,
            hour: 0,
            mday: 0,
            mon: 0,
            year: 0,
            wday: 0,
            yday: 0,
            isdst: 0,
            gmtoff: 0,
            zone: std::ptr::null(),
        };
        unsafe {
            let now = time(std::ptr::null_mut());
            localtime_r(&now, &mut tm);
        }
        (tm.hour, tm.min, tm.sec)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let s = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
            % 86400;
        ((s / 3600) as i32, ((s / 60) % 60) as i32, (s % 60) as i32)
    }
}

/// One entry in a `month_calendar` day.
#[derive(Clone, Copy, Debug, Default)]
pub struct MonthEvent<'a> {
    pub date: Date,
    /// short time shown before the title, such as "9:00"
    pub time: Option<&'a str>,
    pub title: &'a str,
    pub tone: Tone,
    /// over or cancelled: drawn faded
    pub muted: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MonthOpts {
    /// entries shown per day before "+N more"; 0 = 3
    pub max_events: i32,
    /// day cell height; 0 = 92
    pub cell_height: f32,
    /// days before today are shaded and cannot be clicked
    pub no_past: bool,
}

/// What a `month_calendar` click landed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonthHit {
    None,
    Day(Date),
    /// index into the `events` slice
    Event(usize),
}

impl Ctx {
    /// A full month of day cells with entries in them. `year` and `month` are the
    /// page shown; the header's arrows and Today button change them.
    pub fn month_calendar(
        &mut self,
        id_str: &str,
        year: &mut i32,
        month: &mut i32,
        events: &[MonthEvent],
        o: MonthOpts,
    ) -> MonthHit {
        let id = self.make_id(id_str);
        let today = self.today();
        let today_days = date_to_days(today);
        let cap = if o.max_events > 0 {
            o.max_events as usize
        } else {
            3
        };
        let cell_h = if o.cell_height > 0.0 {
            o.cell_height
        } else {
            92.0
        };
        let mut hit = MonthHit::None;
        self.push_id(id_str);
        self.column(
            Boxed {
                width: FILL,
                gap: 10.0,
                ..Default::default()
            },
            |ui| {
                ui.row(
                    Boxed {
                        width: FILL,
                        gap: 4.0,
                        align: Align::Center,
                        ..Default::default()
                    },
                    |ui| {
                        let step = |ui: &mut Ctx, icon, tip| {
                            ui.icon_button(
                                icon,
                                ButtonOpts {
                                    size: ControlSize::Sm,
                                    tooltip: Some(tip),
                                    ..Default::default()
                                },
                            )
                        };
                        if step(ui, icons::CHEVRON_LEFT, "Previous month") {
                            *month -= 1;
                            if *month < 1 {
                                *month = 12;
                                *year -= 1;
                            }
                        }
                        if step(ui, icons::CHEVRON_RIGHT, "Next month") {
                            *month += 1;
                            if *month > 12 {
                                *month = 1;
                                *year += 1;
                            }
                        }
                        ui.gap(4.0);
                        let title = format!(
                            "{} {}",
                            crate::overlay::MONTH_NAMES[(*month - 1) as usize],
                            *year
                        );
                        ui.text_ex(
                            &title,
                            &TextOpts {
                                font: FONT_MEDIUM,
                                size: 15.0,
                                ..Default::default()
                            },
                        );
                        ui.spacer();
                        if ui.button(
                            "Today",
                            ButtonOpts {
                                variant: ButtonVariant::Outline,
                                size: ControlSize::Sm,
                                ..Default::default()
                            },
                        ) {
                            *year = today.year;
                            *month = today.month;
                        }
                    },
                );
                let border = ui.c(Token::Border);
                let surface = ui.c(Token::Surface);
                let hover_c = ui.c(Token::Hover);
                let muted_bg = ui.c(Token::SurfaceMuted);
                let dark = ui.mode == ThemeMode::Dark;
                // Clipping is rectangular, so the four corner cells round their own fill to the
                // frame's inner radius; square fills would poke out past its rounded corners.
                const FRAME_R: f32 = 14.0;
                let inner = FRAME_R - 1.0;
                let corner = |cell: usize| Corners {
                    tl: if cell == 0 { inner } else { 0.0 },
                    tr: if cell == 6 { inner } else { 0.0 },
                    bl: if cell == 7 + 35 { inner } else { 0.0 },
                    br: if cell == 7 + 41 { inner } else { 0.0 },
                };
                ui.boxed(
                    Boxed {
                        dir: Dir::Grid,
                        columns: 7,
                        gap: 1.0,
                        width: FILL,
                        bg: border,
                        border: 1.0,
                        border_color: border,
                        radius: FRAME_R,
                        clip: true,
                        ..Default::default()
                    },
                    |ui| {
                        for (k, wd) in WD_SHORT.iter().enumerate() {
                            let n = ui.node_new(0);
                            ui.apply_box(
                                n,
                                &Boxed {
                                    dir: Dir::Row,
                                    width: FILL,
                                    pad_y: 6.0,
                                    bg: surface,
                                    justify: Justify::Center,
                                    ..Default::default()
                                },
                            );
                            ui.node(n).radius = corner(k);
                            ui.open(n);
                            {
                                ui.text_ex(
                                    wd,
                                    &TextOpts {
                                        size: 11.0,
                                        color: Color::TEXT_MUTED,
                                        ..Default::default()
                                    },
                                );
                            }
                            ui.close();
                        }
                        let first = date_to_days(Date {
                            year: *year,
                            month: *month,
                            day: 1,
                        });
                        let start = first - (first + 3).rem_euclid(7);
                        for cell in 0..42 {
                            let days = start + cell;
                            let d = date_from_days(days);
                            let did = hash(&days.to_le_bytes(), id);
                            let past = o.no_past && days < today_days;
                            let r = ui.interact(did, IF_FOCUSABLE);
                            let hv = ui.st::<f32>(did);
                            ui.tween(hv, if r.hovered && !past { 1.0 } else { 0.0 }, T_HOVER);
                            if (r.clicked || r.keyboard_activate) && !past {
                                hit = MonthHit::Day(d);
                            }
                            if r.hovered && !past {
                                ui.set_cursor(Cursor::Hand);
                            }
                            let n = ui.node_new(did);
                            let bg = if past {
                                muted_bg
                            } else {
                                mix(surface, hover_c, *hv)
                            };
                            ui.apply_box(
                                n,
                                &Boxed {
                                    width: FILL,
                                    min_height: cell_h,
                                    pad: 4.0,
                                    gap: 2.0,
                                    bg,
                                    clip: true,
                                    ..Default::default()
                                },
                            );
                            ui.node(n).radius = corner(7 + cell as usize);
                            ui.mark_interactive(n, IF_FOCUSABLE);
                            ui.open(n);
                            let is_today = days == today_days;
                            let in_month = d.month == *month;
                            let (circle, num_c) = if is_today {
                                (ui.c(Token::ControlOn), ui.c(Token::ControlGlyph))
                            } else {
                                (
                                    Color::TRANSPARENT,
                                    if in_month {
                                        ui.c(Token::TextSecondary)
                                    } else {
                                        alpha(ui.c(Token::TextMuted), 0.6)
                                    },
                                )
                            };
                            ui.row(
                                Boxed {
                                    width: px(20.0),
                                    height: px(20.0),
                                    radius: 10.0,
                                    bg: circle,
                                    align: Align::Center,
                                    justify: Justify::Center,
                                    ..Default::default()
                                },
                                |ui| {
                                    ui.text_ex(
                                        &d.day.to_string(),
                                        &TextOpts {
                                            size: 12.0,
                                            color: num_c,
                                            tabular: true,
                                            ..Default::default()
                                        },
                                    );
                                },
                            );
                            let here: Vec<(usize, &MonthEvent)> = events
                                .iter()
                                .enumerate()
                                .filter(|(_, e)| e.date == d)
                                .collect();
                            for (i, e) in here.iter().take(cap) {
                                let eid = hash(&(*i as i32).to_le_bytes(), id ^ 0xE7);
                                let er = ui.interact(eid, IF_FOCUSABLE);
                                if er.clicked || er.keyboard_activate {
                                    hit = MonthHit::Event(*i);
                                }
                                if er.hovered {
                                    ui.set_cursor(Cursor::Hand);
                                }
                                let tone = ui.tone_color(tone_or_accent(e.tone));
                                let base = if dark {
                                    if er.hovered {
                                        0.34
                                    } else {
                                        0.24
                                    }
                                } else if er.hovered {
                                    0.24
                                } else {
                                    0.14
                                };
                                let en = ui.node_new(eid);
                                ui.apply_box(
                                    en,
                                    &Boxed {
                                        dir: Dir::Row,
                                        width: FILL,
                                        pad_x: 4.0,
                                        pad_y: 1.0,
                                        gap: 4.0,
                                        radius: 4.0,
                                        align: Align::Center,
                                        bg: mix(
                                            surface,
                                            tone,
                                            if e.muted { base * 0.5 } else { base },
                                        ),
                                        clip: true,
                                        ..Default::default()
                                    },
                                );
                                ui.mark_interactive(en, IF_FOCUSABLE);
                                ui.open(en);
                                let fg = alpha(
                                    ui.c(Token::Foreground),
                                    if e.muted { 0.55 } else { 1.0 },
                                );
                                if let Some(t) = e.time {
                                    ui.text_ex(
                                        t,
                                        &TextOpts {
                                            font: FONT_MEDIUM,
                                            size: 11.0,
                                            color: fg,
                                            tabular: true,
                                            ..Default::default()
                                        },
                                    );
                                }
                                ui.text_ex(
                                    e.title,
                                    &TextOpts {
                                        size: 11.0,
                                        color: fg,
                                        nowrap: true,
                                        width: FILL,
                                        ..Default::default()
                                    },
                                );
                                ui.close();
                                ui.focus_ring(en, if er.focus_visible { 1.0 } else { 0.0 });
                            }
                            if here.len() > cap {
                                ui.text_ex(
                                    &format!("+{} more", here.len() - cap),
                                    &TextOpts {
                                        size: 11.0,
                                        color: Color::TEXT_MUTED,
                                        ..Default::default()
                                    },
                                );
                            }
                            ui.close();
                            ui.focus_ring(n, if r.focus_visible { 1.0 } else { 0.0 });
                        }
                    },
                );
            },
        );
        self.pop_id();
        hit
    }

    /// Seven day columns on an hour grid. Drag an event to move it (15 minute
    /// steps), drag its bottom edge to resize it. Returns the index of a clicked
    /// event, or -1. With a fixed "today" (`set_today`) the clock reads midnight,
    /// so screenshots do not show the now line.
    pub fn week_calendar(
        &mut self,
        id_str: &str,
        week_start: Date,
        ev: &mut [CalEvent],
        o: WeekOpts,
    ) -> i32 {
        let count = ev.len();
        let h0 = if o.end_hour > o.start_hour {
            o.start_hour
        } else {
            7.0
        };
        let h1 = if o.end_hour > o.start_hour {
            o.end_hour
        } else {
            21.0
        };
        let hh = if o.hour_height > 0.0 {
            o.hour_height
        } else {
            52.0
        };
        let gutter = 60.0f32;
        let id = self.make_id(id_str);
        let gid = id ^ 0x6E1D;
        let st = self.st::<WeekState>(id);
        let gr = self.prev_rect(gid);
        let dw = if gr.w > gutter {
            (gr.w - gutter) / 7.0
        } else {
            110.0
        };
        let mut clicked = -1;
        let base = date_to_days(week_start);
        let today = self.today();
        let mut tday = date_to_days(today) - base;
        if !(0..=6).contains(&tday) {
            tday = -1;
        }
        let (lh, lm, ls) = if self.today_override.is_some() {
            (0, 0, 0)
        } else {
            local_hms()
        };
        let now = lh as f32 + lm as f32 / 60.0;
        // drag in progress
        if st.drag > 0 && st.drag as usize <= count && !o.read_only {
            let e = &mut ev[(st.drag - 1) as usize];
            if self.mdown[0] {
                if (self.mx - st.press_x).abs() + (self.my - st.press_y).abs() > 4.0 {
                    st.moved = true;
                }
                if st.moved && gr.w > 0.0 {
                    let gy = self.my - gr.y;
                    if st.mode == 1 {
                        let dur = e.end - e.start;
                        let day = ((self.mx - gr.x - gutter) / dw).floor() as i32;
                        e.day = clampi(day, 0, 6);
                        let mut start = (((gy - st.grab) / hh + h0) * 4.0).round() / 4.0;
                        start = clampf(start, h0, h1 - dur);
                        e.start = start;
                        e.end = start + dur;
                    } else {
                        let end = ((gy / hh + h0) * 4.0).round() / 4.0;
                        e.end = clampf(end, e.start + 0.25, h1);
                    }
                }
                self.active = id;
                self.set_cursor(if st.mode == 2 {
                    Cursor::ResizeNs
                } else {
                    Cursor::Move
                });
            } else {
                if !st.moved {
                    clicked = st.drag - 1;
                }
                st.drag = 0;
            }
        }
        let outer = self.node_new(id);
        let rp = corners(self.theme.radius_panel);
        let (bc, sf) = (self.c(Token::Border), self.c(Token::Surface));
        {
            let on = self.node(outer);
            on.w = FILL;
            on.radius = rp;
            on.border = 1.0;
            on.border_color = bc;
            on.bg = sf;
            on.flags |= NF_CLIP;
        }
        self.open(outer);
        // narrower than seven readable days, the week scrolls sideways
        let xb = Boxed {
            width: FILL,
            ..Default::default()
        };
        let xs = self.scroll_begin_ex(id ^ 0x7EE4, &xb, true);
        self.node(xs).flags &= !NF_SCROLL_Y;
        let content = self.node_new(0);
        self.node(content).pref_hint = gutter + 7.0 * WEEK_MIN_DAY;
        self.node(content).self_align = Align::Stretch as u8;
        self.open(content);
        // day headers
        let head = self.node_new(0);
        {
            let n = self.node(head);
            n.dir = Dir::Row as u8;
            n.w = FILL;
            n.h = px(56.0);
            n.align = Align::Center as u8;
        }
        self.open(head);
        self.gap(gutter);
        for k in 0..7 {
            let dd = date_from_days(base + k);
            let is_today = k == tday;
            let c = self.node_new(0);
            {
                let n = self.node(c);
                n.w = FILL;
                n.dir = Dir::Row as u8;
                n.gap = 8.0;
                n.align = Align::Center as u8;
                n.justify = Justify::Center as u8;
            }
            self.open(c);
            let fs = self.fsz(self.theme.text_xs);
            let tc = if is_today {
                acc(self)
            } else {
                self.c(Token::TextMuted)
            };
            let t = self.text_node(WD_SHORT[k as usize].as_bytes(), FONT_MEDIUM, fs, tc, false);
            self.node(t).line_height = 1.3;
            let nb = self.node_new(0);
            let neutral = self.accent == Accent::Neutral;
            let nbg = if is_today {
                Some(if neutral {
                    self.c(Token::ControlOn)
                } else {
                    self.c(Token::Accent)
                })
            } else {
                None
            };
            {
                let nn = self.node(nb);
                nn.w = px(30.0);
                nn.h = px(30.0);
                nn.radius = corners(15.0);
                nn.dir = Dir::Stack as u8;
                nn.align = Align::Center as u8;
                nn.justify = Justify::Center as u8;
                if let Some(c) = nbg {
                    nn.bg = c;
                }
            }
            self.open(nb);
            let fs = self.fsz(16.0);
            let dc = if is_today {
                if neutral {
                    self.c(Token::ControlGlyph)
                } else {
                    self.c(Token::AccentForeground)
                }
            } else {
                self.c(Token::Foreground)
            };
            let dn = self.text_node(
                format!("{}", dd.day).as_bytes(),
                FONT_DISPLAY,
                fs,
                dc,
                false,
            );
            self.node(dn).line_height = 1.0;
            self.node(dn).flags |= NF_TABULAR;
            self.close();
            self.close();
        }
        self.close();
        let hline = self.leaf(0, FILL, px(1.0));
        let bcol = self.c(Token::Border);
        self.node(hline).bg = bcol;
        let sb = Boxed {
            width: FILL,
            height: if o.height.kind != SizeKind::Fit {
                o.height
            } else {
                px(460.0)
            },
            ..Default::default()
        };
        self.scroll_begin_ex(id ^ 0x5C3, &sb, false);
        let total_h = (h1 - h0) * hh;
        let grid = self.node_new(gid);
        {
            let gn = self.node(grid);
            gn.w = FILL;
            gn.h = px(total_h + 1.0);
        }
        let wp = WeekPaint {
            h0,
            h1,
            hh,
            gutter,
            dw,
            today: tday,
            now,
            line: self.c(Token::BorderSubtle),
            faint: alpha(self.c(Token::BorderSubtle), 0.5),
            label: self.c(Token::TextMuted),
            now_c: self.c(Token::Danger),
        };
        self.node(grid).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            paint_week_grid(ui, k, &wp)
        }));
        self.open(grid);
        if tday >= 0 {
            self.wakeup_after(60.0 - ls as f32);
        }
        // lay out overlapping events side by side within each day
        let mut colk = vec![0i32; count.max(1)];
        let mut ncol = vec![1i32; count.max(1)];
        for k in 0..count {
            let mut c = 0;
            loop {
                let mut clash = false;
                for j in 0..k {
                    if ev[j].day == ev[k].day
                        && colk[j] == c
                        && ev[j].start < ev[k].end
                        && ev[k].start < ev[j].end
                    {
                        clash = true;
                    }
                }
                if !clash {
                    break;
                }
                c += 1;
            }
            colk[k] = c;
        }
        // events that start together split the day into lanes; one that starts at least half an hour
        // into another cascades over it, so the earlier title stays readable
        let mut lanes = vec![false; count.max(1)];
        for k in 0..count {
            lanes[k] = false;
            ncol[k] = colk[k] + 1;
        }
        for k in 0..count {
            for j in 0..count {
                if j != k
                    && ev[j].day == ev[k].day
                    && ev[j].start < ev[k].end
                    && ev[k].start < ev[j].end
                {
                    ncol[k] = ncol[k].max(colk[j] + 1);
                    if (ev[j].start - ev[k].start).abs() < 0.5 {
                        lanes[k] = true;
                    }
                }
            }
        }
        for k in 0..count {
            let e = &mut ev[k];
            if e.day < 0 || e.day > 6 || e.end <= h0 || e.start >= h1 {
                continue;
            }
            let eid = hash(&(k as i32).to_le_bytes(), id ^ 0xE7);
            let r = self.interact(eid, IF_DRAG | IF_FOCUSABLE);
            if r.focus_visible && !o.read_only {
                // Up and Down move the event 15 minutes, Left and Right a day; Shift changes its end
                let dur = e.end - e.start;
                let dt = if self.key_pressed(Key::Down) {
                    0.25
                } else if self.key_pressed(Key::Up) {
                    -0.25
                } else {
                    0.0
                };
                let dday = if self.key_pressed(Key::Right) {
                    1
                } else if self.key_pressed(Key::Left) {
                    -1
                } else {
                    0
                };
                if dt != 0.0 {
                    if self.mods & MOD_SHIFT != 0 {
                        e.end = clampf(e.end + dt, e.start + 0.25, h1);
                    } else {
                        e.start = clampf(e.start + dt, h0, h1 - dur);
                        e.end = e.start + dur;
                    }
                    self.kpressed[Key::Down as usize] = 0;
                    self.kpressed[Key::Up as usize] = 0;
                }
                if dday != 0 {
                    e.day = clampi(e.day + dday, 0, 6);
                    self.kpressed[Key::Right as usize] = 0;
                    self.kpressed[Key::Left as usize] = 0;
                }
                if r.keyboard_activate {
                    clicked = k as i32;
                }
            }
            let er = self.prev_rect(eid);
            if r.hovered && self.mpressed[0] && st.drag == 0 {
                st.drag = k as i32 + 1;
                st.moved = false;
                st.press_x = self.mx;
                st.press_y = self.my;
                st.mode = if !o.read_only && self.my > er.y + er.h - 7.0 {
                    2
                } else {
                    1
                };
                st.grab = self.my - er.y;
            }
            let mut lane_w = (dw - 6.0) / ncol[k] as f32;
            let x;
            let cascade = !lanes[k] && ncol[k] > 1;
            if cascade {
                let indent = fmin(dw * 0.3, 32.0) * colk[k] as f32;
                x = gutter + e.day as f32 * dw + 3.0 + indent;
                lane_w = dw - 6.0 - indent;
            } else {
                x = gutter + e.day as f32 * dw + 3.0 + colk[k] as f32 * lane_w;
            }
            let y = (fmax(e.start, h0) - h0) * hh + 1.0;
            let h = (fmin(e.end, h1) - fmax(e.start, h0)) * hh - 2.0;
            let short_ev = h < 30.0;
            let tone = self.tone_color(tone_or_accent(e.tone));
            let active = st.drag == k as i32 + 1 && st.moved;
            let en = self.absolute(eid, x, y, lane_w - 2.0, fmax(18.0, h));
            let dark = self.mode == ThemeMode::Dark;
            let nbg = mix(
                self.c(Token::Surface),
                tone,
                if dark {
                    if r.hovered {
                        0.3
                    } else {
                        0.24
                    }
                } else if r.hovered {
                    0.2
                } else {
                    0.14
                },
            );
            let sf = self.c(Token::Surface);
            {
                let pt = self.tune(self.theme.pads.week_event, Pad::NONE, None);
                let nd = self.node(en);
                nd.radius = corners(R_SMALL);
                nd.bg = nbg;
                nd.pad[0] = 5.0;
                nd.pad[1] = 6.0;
                nd.pad[3] = 12.0;
                nd.pad[2] = 4.0;
                pt.apply(&mut nd.pad);
                nd.gap = 1.0;
                nd.flags |= NF_CLIP;
                if short_ev {
                    // too short for two lines: title and start time on one centered line
                    nd.pad[0] = 0.0;
                    nd.pad[2] = 0.0;
                    nd.dir = Dir::Row as u8;
                    nd.align = Align::Center as u8;
                    nd.gap = 6.0;
                }
                if cascade && colk[k] > 0 {
                    nd.border = 1.5;
                    nd.border_color = sf;
                }
                if active {
                    nd.elevation = Elevation::Floating;
                    nd.elevation_alpha = 1.0;
                    nd.flags |= NF_ON_TOP;
                }
                nd.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                    let r = ui.nodes[k].rect;
                    ui.draw_rect(
                        rect(r.x + 3.0, r.y + 4.0, 3.0, r.h - 8.0),
                        corners(1.5),
                        tone,
                    );
                }));
            }
            self.mark_interactive(en, IF_DRAG | IF_FOCUSABLE);
            if r.hovered && st.drag == 0 {
                self.set_cursor(if !o.read_only && self.my > er.y + er.h - 7.0 {
                    Cursor::ResizeNs
                } else {
                    Cursor::Hand
                });
            }
            self.open(en);
            let fg = mix(
                self.c(Token::Foreground),
                tone,
                if dark { 0.2 } else { 0.45 },
            );
            let title_fs = self.fsz(self.theme.text_xs + 0.5);
            let t = self.text_node(e.title.as_bytes(), FONT_MEDIUM, title_fs, fg, false);
            self.node(t).line_height = 1.3;
            let sh = e.start as i32;
            let sm = ((e.start - sh as f32) * 60.0).round() as i32;
            let eh = e.end as i32;
            let em = ((e.end - eh as f32) * 60.0).round() as i32;
            let meta_fs = self.fsz(self.theme.text_xs);
            if short_ev {
                let tm = format!("{}:{:02}", sh, sm);
                let tw = self.text_width(FONT_MEDIUM, title_fs, e.title.as_bytes(), false)
                    + self.text_width(FONT_BODY, meta_fs, tm.as_bytes(), true)
                    + 6.0;
                if tw <= lane_w - 2.0 - 18.0 {
                    // the time only when the title still fits whole
                    let tt =
                        self.text_node(tm.as_bytes(), FONT_BODY, meta_fs, alpha(fg, 0.75), false);
                    self.node(tt).line_height = 1.3;
                    self.node(tt).flags |= NF_TABULAR;
                }
            } else if h > 34.0 && lane_w > 78.0 {
                // narrow lanes keep just the title
                let mut tm = format!("{}:{:02} \u{2013} {}:{:02}", sh, sm, eh, em);
                if self.text_width(FONT_BODY, meta_fs, tm.as_bytes(), true) > lane_w - 2.0 - 18.0 {
                    tm = format!("{}:{:02}", sh, sm);
                }
                let tt = self.text_node(tm.as_bytes(), FONT_BODY, meta_fs, alpha(fg, 0.75), false);
                self.node(tt).line_height = 1.3;
                self.node(tt).flags |= NF_TABULAR;
                // the place gets its own line when there is room for it, never a dangling "·…"
                if let Some(detail) = e.detail {
                    if h > 54.0 {
                        let dt = self.text_node(
                            detail.as_bytes(),
                            FONT_BODY,
                            meta_fs,
                            alpha(fg, 0.75),
                            false,
                        );
                        self.node(dt).line_height = 1.3;
                    }
                }
            }
            self.close();
            self.focus_ring(en, if r.focus_visible { 1.0 } else { 0.0 });
        }
        self.close();
        self.scroll_end_ex();
        self.close(); // content
        self.scroll_end_ex();
        self.close();
        self.last_id = id;
        clicked
    }
}

// ===========================================================================
// Gantt
// ===========================================================================

#[derive(Default)]
struct GanttState {
    drag: i32,
    mode: i32, // 1 move, 2 left, 3 right
    orig_start: i32,
    orig_end: i32,
    press_x: f32,
    moved: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct GanttTask<'a> {
    pub name: &'a str,
    pub owner: Option<&'a str>,
    /// day offsets from the origin; `end` is exclusive
    pub start: i32,
    pub end: i32,
    /// 0..1
    pub progress: f32,
    pub tone: Tone,
    /// index of the task this one depends on, or -1
    pub depends_on: i32,
    pub milestone: bool,
}

impl Default for GanttTask<'_> {
    fn default() -> Self {
        GanttTask {
            name: "",
            owner: None,
            start: 0,
            end: 0,
            progress: 0.0,
            tone: Tone::Neutral,
            depends_on: -1,
            milestone: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GanttOpts {
    /// default 30
    pub day_width: f32,
    /// default 40
    pub row_height: f32,
    pub height: Size,
    /// day offset of today (a marker line); 0 = none
    pub today: i32,
    pub read_only: bool,
}

struct GanttPaint {
    /// (start, end, depends_on) of every task
    tasks: Vec<(i32, i32, i32)>,
    count: i32,
    days: i32,
    today: i32,
    dw: f32,
    rh: f32,
    first_weekday: i32,
    weekend: Color,
    line: Color,
    today_c: Color,
    dep: Color,
}

fn paint_gantt_body(ui: &mut Ctx, k: usize, p: &GanttPaint) {
    let r = ui.nodes[k].rect;
    for d in 0..p.days {
        let wd = (p.first_weekday + d) % 7;
        let x = r.x + d as f32 * p.dw;
        if wd >= 5 {
            ui.draw_rect(rect(x, r.y, p.dw, r.h), corners(0.0), p.weekend);
        }
        if wd == 0 {
            ui.draw_rect(rect(x, r.y, 1.0, r.h), corners(0.0), p.line);
        }
    }
    for k in 1..p.count {
        ui.draw_rect(
            rect(r.x, r.y + k as f32 * p.rh, r.w, 1.0),
            corners(0.0),
            alpha(p.line, 0.5),
        );
    }
    // dependencies: elbow from the end of one bar to the start of another
    for k in 0..p.count {
        let dep = p.tasks[k as usize].2;
        if dep < 0 || dep >= p.count || dep == k {
            continue;
        }
        let a = p.tasks[dep as usize];
        let b = p.tasks[k as usize];
        let x0 = r.x + a.1 as f32 * p.dw;
        let y0 = r.y + dep as f32 * p.rh + p.rh * 0.5;
        let x1 = r.x + b.0 as f32 * p.dw;
        let y1 = r.y + k as f32 * p.rh + p.rh * 0.5;
        let xm = x0 + 8.0;
        ui.draw_line(vec2(x0, y0), vec2(xm, y0), 1.4, p.dep);
        if x1 - 10.0 >= xm {
            ui.draw_line(vec2(xm, y0), vec2(xm, y1), 1.4, p.dep);
            ui.draw_line(vec2(xm, y1), vec2(x1 - 2.0, y1), 1.4, p.dep);
        } else {
            let ym = y0 + if y1 > y0 { p.rh * 0.5 } else { -p.rh * 0.5 };
            ui.draw_line(vec2(xm, y0), vec2(xm, ym), 1.4, p.dep);
            ui.draw_line(vec2(xm, ym), vec2(x1 - 10.0, ym), 1.4, p.dep);
            ui.draw_line(vec2(x1 - 10.0, ym), vec2(x1 - 10.0, y1), 1.4, p.dep);
            ui.draw_line(vec2(x1 - 10.0, y1), vec2(x1 - 2.0, y1), 1.4, p.dep);
        }
        let head = [
            vec2(x1 - 1.0, y1),
            vec2(x1 - 6.0, y1 - 3.5),
            vec2(x1 - 6.0, y1 + 3.5),
        ];
        ui.draw_polygon(&head, p.dep);
    }
    if p.today >= 0 && p.today < p.days {
        let x = r.x + (p.today as f32 + 0.5) * p.dw;
        ui.draw_rect(rect(x - 0.75, r.y, 1.5, r.h), corners(0.0), p.today_c);
    }
}

fn paint_gantt_bar(
    ui: &mut Ctx,
    k: usize,
    progress: f32,
    fill: Color,
    prog: Color,
    milestone: bool,
) {
    let r = ui.nodes[k].rect;
    if milestone {
        let c = vec2(r.x + r.w * 0.5, r.y + r.h * 0.5);
        let s = r.h * 0.5;
        let pts = [
            vec2(c.x, c.y - s),
            vec2(c.x + s, c.y),
            vec2(c.x, c.y + s),
            vec2(c.x - s, c.y),
        ];
        ui.draw_polygon(&pts, prog);
        return;
    }
    let rad = ui.nodes[k].radius;
    ui.draw_rect(r, rad, fill);
    if progress > 0.0 {
        ui.push_clip(rect(r.x, r.y, r.w * clampf(progress, 0.0, 1.0), r.h));
        ui.draw_rect(r, rad, prog);
        ui.pop_clip();
    }
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

impl Ctx {
    /// A task list beside a timeline of bars. Drag a bar to move it, its ends to
    /// resize it. Dependencies are drawn as elbow arrows. Returns the index of a
    /// clicked task, or -1.
    pub fn gantt(
        &mut self,
        id_str: &str,
        tasks: &mut [GanttTask],
        origin: Date,
        days: i32,
        o: GanttOpts,
    ) -> i32 {
        let count = tasks.len() as i32;
        let dw = if o.day_width > 0.0 { o.day_width } else { 30.0 };
        let rh = if o.row_height > 0.0 {
            o.row_height
        } else {
            40.0
        };
        let head_h = 52.0f32;
        let id = self.make_id(id_str);
        let body_id = id ^ 0xB0D7;
        let st = self.st::<GanttState>(id);
        let mut clicked = -1;
        if st.drag > 0 && st.drag <= count {
            let t = &mut tasks[(st.drag - 1) as usize];
            if self.mdown[0] {
                if (self.mx - st.press_x).abs() > 3.0 {
                    st.moved = true;
                }
                if st.moved && !o.read_only {
                    let dd = ((self.mx - st.press_x) / dw).round() as i32;
                    let len = st.orig_end - st.orig_start;
                    if st.mode == 1 {
                        t.start = clampi(st.orig_start + dd, 0, days - len);
                        t.end = t.start + len;
                    } else if st.mode == 2 {
                        t.start = clampi(st.orig_start + dd, 0, st.orig_end - 1);
                    } else {
                        t.end = clampi(st.orig_end + dd, st.orig_start + 1, days);
                    }
                }
                self.active = id;
                self.set_cursor(if st.mode == 1 {
                    Cursor::Move
                } else {
                    Cursor::ResizeEw
                });
            } else {
                if !st.moved {
                    clicked = st.drag - 1;
                }
                st.drag = 0;
            }
        }
        let outer = self.node_new(id);
        let rp = corners(self.theme.radius_panel);
        let (bc, sf) = (self.c(Token::Border), self.c(Token::Surface));
        {
            let on = self.node(outer);
            on.dir = Dir::Row as u8;
            on.w = FILL;
            on.align = Align::Stretch as u8;
            on.radius = rp;
            on.border = 1.0;
            on.border_color = bc;
            on.bg = sf;
            on.flags |= NF_CLIP;
        }
        self.open(outer);
        // task list
        let list = self.node_new(0);
        self.node(list).w = px(230.0);
        self.node(list).gap = 0.0;
        self.open(list);
        let lh = self.node_new(0);
        let muted_bg = self.c(Token::SurfaceMuted);
        {
            let pt = self.tune(self.theme.pads.gantt_header, Pad::NONE, None);
            let n = self.node(lh);
            n.dir = Dir::Row as u8;
            n.align = Align::End as u8;
            n.h = px(head_h);
            n.pad[3] = 16.0;
            n.pad[2] = 9.0;
            pt.apply(&mut n.pad);
            n.w = FILL;
            n.bg = muted_bg;
        }
        self.open(lh);
        let fs = self.fsz(self.theme.text_xs);
        let tm = self.c(Token::TextMuted);
        let lt = self.text_node(b"Task", FONT_MEDIUM, fs, tm, false);
        self.node(lt).line_height = 1.3;
        self.close();
        let lline = self.leaf(0, FILL, px(1.0));
        self.node(lline).bg = bc;
        for k in 0..count as usize {
            let row = self.node_new(0);
            let hover_c = self.c(Token::Hover);
            {
                let pt = self.tune(self.theme.pads.gantt_row, Pad::NONE, None);
                let rn = self.node(row);
                rn.dir = Dir::Row as u8;
                rn.align = Align::Center as u8;
                rn.gap = 10.0;
                rn.h = px(rh);
                rn.w = FILL;
                rn.pad[3] = 16.0;
                rn.pad[1] = 12.0;
                pt.apply(&mut rn.pad);
                if st.drag == k as i32 + 1 {
                    rn.bg = hover_c;
                }
            }
            self.open(row);
            let tone = self.tone_color(tone_or_accent(tasks[k].tone));
            let dot = self.leaf(0, px(8.0), px(8.0));
            self.node(dot).radius = corners(if tasks[k].milestone { 1.0 } else { 4.0 });
            self.node(dot).bg = tone;
            let fs = self.fsz(self.theme.text_sm);
            let fg = self.c(Token::Foreground);
            let t = self.text_node(tasks[k].name.as_bytes(), FONT_BODY, fs, fg, false);
            self.node(t).line_height = 1.3;
            self.node(t).w = FILL;
            if let Some(owner) = tasks[k].owner {
                self.avatar(
                    owner,
                    AvatarOpts {
                        size: 22.0,
                        ..Default::default()
                    },
                );
            }
            self.close();
        }
        self.close();
        let vsep = self.leaf(0, px(1.0), FILL);
        self.node(vsep).bg = bc;
        // timeline
        let sb = Boxed {
            width: FILL,
            ..Default::default()
        };
        let gss = self.st::<ScrollState>(id ^ 0x5C4);
        gss.fade = self.backdrop(); // days past the edge fade out
        self.scroll_begin_ex(id ^ 0x5C4, &sb, true);
        let cur = self.current();
        self.node(cur).h = FIT;
        self.node(cur).min_h = 0.0;
        let tl = self.node_new(0);
        self.node(tl).w = px(days as f32 * dw);
        self.open(tl);
        let base = date_to_days(origin);
        let first_wd = ((base + 3) % 7 + 7) % 7;
        // header: months, then day numbers
        let hh = self.node_new(0);
        self.node(hh).h = px(head_h);
        self.node(hh).w = px(days as f32 * dw);
        self.node(hh).bg = muted_bg;
        self.open(hh);
        let mrow = self.node_new(0);
        self.node(mrow).dir = Dir::Row as u8;
        self.node(mrow).h = px(24.0);
        self.open(mrow);
        let mut dd = 0;
        while dd < days {
            let cd = date_from_days(base + dd);
            let mut left = 0;
            while dd + left < days && date_from_days(base + dd + left).month == cd.month {
                left += 1;
            }
            let mc = self.node_new(0);
            {
                let pt = self.tune(self.theme.pads.gantt_label, Pad::NONE, None);
                let n = self.node(mc);
                n.w = px(left as f32 * dw);
                n.pad[3] = 8.0;
                pt.apply(&mut n.pad);
                n.dir = Dir::Row as u8;
                n.align = Align::End as u8;
                n.flags |= NF_CLIP;
            }
            self.open(mc);
            let fs = self.fsz(self.theme.text_xs);
            let c = self.c(Token::TextSecondary);
            let s = format!("{} {}", MONTHS[(cd.month - 1) as usize], cd.year);
            let mt = self.text_node(s.as_bytes(), FONT_MEDIUM, fs, c, false);
            self.node(mt).line_height = 1.6;
            self.close();
            dd += left;
        }
        self.close();
        let drow = self.node_new(0);
        {
            let n = self.node(drow);
            n.dir = Dir::Row as u8;
            n.h = px(28.0);
            n.align = Align::Center as u8;
        }
        self.open(drow);
        for dd in 0..days {
            let cd = date_from_days(base + dd);
            let is_today = dd == o.today && o.today > 0;
            let dc = self.node_new(0);
            {
                let n = self.node(dc);
                n.w = px(dw);
                n.dir = Dir::Row as u8;
                n.justify = Justify::Center as u8;
            }
            self.open(dc);
            let wd = (first_wd + dd) % 7;
            let fs = self.fsz(self.theme.text_xs);
            let col = if is_today {
                self.c(Token::Danger)
            } else if wd >= 5 {
                self.c(Token::TextMuted)
            } else {
                self.c(Token::TextSecondary)
            };
            let dt = self.text_node(
                format!("{}", cd.day).as_bytes(),
                if is_today { FONT_MEDIUM } else { FONT_BODY },
                fs,
                col,
                false,
            );
            self.node(dt).line_height = 1.3;
            self.node(dt).flags |= NF_TABULAR;
            self.close();
        }
        self.close();
        self.close();
        let tline = self.leaf(0, px(days as f32 * dw), px(1.0));
        self.node(tline).bg = bc;
        // body
        let body = self.node_new(body_id);
        {
            let bn = self.node(body);
            bn.w = px(days as f32 * dw);
            bn.h = px(count as f32 * rh);
        }
        let dark = self.mode == ThemeMode::Dark;
        let gp = GanttPaint {
            tasks: tasks
                .iter()
                .map(|t| (t.start, t.end, t.depends_on))
                .collect(),
            count,
            days,
            today: if o.today > 0 { o.today } else { -1 },
            dw,
            rh,
            first_weekday: first_wd,
            weekend: alpha(self.c(Token::Foreground), if dark { 0.025 } else { 0.022 }),
            line: self.c(Token::BorderSubtle),
            today_c: alpha(self.c(Token::Danger), 0.8),
            dep: self.c(Token::TextMuted),
        };
        self.node(body).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            paint_gantt_body(ui, k, &gp)
        }));
        self.open(body);
        for k in 0..count as usize {
            let t = &mut tasks[k];
            let tid = hash(&(k as i32).to_le_bytes(), id ^ 0x6A7);
            let r = self.interact(tid, IF_DRAG | IF_FOCUSABLE);
            if r.focus_visible && !o.read_only {
                // arrows move the task a day; with Shift they change its length
                let dd = if self.key_pressed(Key::Right) {
                    1
                } else if self.key_pressed(Key::Left) {
                    -1
                } else {
                    0
                };
                if dd != 0 {
                    let len = t.end - t.start;
                    if self.mods & MOD_SHIFT != 0 {
                        if !t.milestone {
                            t.end = clampi(t.end + dd, t.start + 1, days);
                        }
                    } else {
                        t.start = clampi(t.start + dd, 0, days - len);
                        t.end = t.start + len;
                    }
                    self.kpressed[Key::Right as usize] = 0;
                    self.kpressed[Key::Left as usize] = 0;
                }
                if r.keyboard_activate {
                    clicked = k as i32;
                }
            }
            let tr = self.prev_rect(tid);
            let near_l = r.hovered && self.mx < tr.x + 7.0 && !t.milestone;
            let near_r = r.hovered && self.mx > tr.x + tr.w - 7.0 && !t.milestone;
            if r.hovered && self.mpressed[0] && st.drag == 0 {
                st.drag = k as i32 + 1;
                st.moved = false;
                st.press_x = self.mx;
                st.orig_start = t.start;
                st.orig_end = t.end;
                st.mode = if near_l {
                    2
                } else if near_r {
                    3
                } else {
                    1
                };
            }
            let tone = self.tone_color(tone_or_accent(t.tone));
            let mut x = t.start as f32 * dw + 2.0;
            let mut w = fmax(dw - 4.0, (t.end - t.start) as f32 * dw - 4.0);
            let bh = rh - 16.0;
            if t.milestone {
                w = bh + 4.0;
                x = t.start as f32 * dw - w * 0.5;
            }
            let bnode = self.absolute(tid, x, k as f32 * rh + 8.0, w, bh);
            {
                let pt = self.tune(self.theme.pads.gantt_bar, Pad::NONE, None);
                let nd = self.node(bnode);
                nd.radius = corners(R_SMALL);
                nd.dir = Dir::Row as u8;
                nd.align = Align::Center as u8;
                nd.pad[3] = 10.0;
                nd.pad[1] = 8.0;
                pt.apply(&mut nd.pad);
                nd.flags |= NF_CLIP;
                if st.drag == k as i32 + 1 && st.moved {
                    nd.elevation = Elevation::Raised;
                    nd.elevation_alpha = 1.0;
                    nd.flags |= NF_ON_TOP;
                }
            }
            let progress = t.progress;
            let fill = mix(
                self.c(Token::Surface),
                tone,
                if dark {
                    if r.hovered {
                        0.36
                    } else {
                        0.28
                    }
                } else if r.hovered {
                    0.3
                } else {
                    0.22
                },
            );
            // in dark mode the tones are light, so the done part is deepened until white labels read on it
            let prog = if dark {
                mix(tone, self.c(Token::Surface), 0.5)
            } else {
                tone
            };
            let milestone = t.milestone;
            self.node(bnode).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                paint_gantt_bar(ui, k, progress, fill, prog, milestone)
            }));
            self.mark_interactive(bnode, IF_DRAG | IF_FOCUSABLE);
            if r.hovered && st.drag == 0 {
                self.set_cursor(if near_l || near_r {
                    Cursor::ResizeEw
                } else {
                    Cursor::Hand
                });
            }
            if !t.milestone && w > 60.0 {
                self.open(bnode);
                let light_text = t.progress > 0.5;
                let fg = if light_text {
                    rgba(255, 255, 255, 255)
                } else {
                    mix(self.c(Token::Foreground), tone, 0.3)
                };
                let fs = self.fsz(self.theme.text_xs);
                let bt = self.text_node(t.name.as_bytes(), FONT_MEDIUM, fs, fg, false);
                self.node(bt).line_height = 1.2;
                self.close();
            }
            self.focus_ring(bnode, if r.focus_visible { 1.0 } else { 0.0 });
        }
        self.close(); // body
        self.close(); // timeline
        self.scroll_end_ex();
        self.close(); // outer
        self.last_id = id;
        clicked
    }
}

// ===========================================================================
// Time lanes: a clock-time timeline with one lane per task
// ===========================================================================

/// One piece of a lane's bar: a run of work from `start` for `len` minutes.
#[derive(Clone, Copy, Debug, Default)]
pub struct TimeSeg<'a> {
    /// minutes from the timeline's origin
    pub start: f32,
    /// minutes
    pub len: f32,
    /// fill colour from the theme (Info blue, Success green, Danger red, Violet, Neutral gray)
    pub tone: Tone,
    /// overrides `tone` when set
    pub color: Color,
    /// text inside the segment ("coding", "fix", "est. 10:25"); left out when it does not fit
    pub label: Option<&'a str>,
    /// not started yet: a soft wash of its colour with a thin edge of it, and its label in that colour
    pub queued: bool,
    /// a white (foreground) outline around the segment
    pub selected: bool,
}

/// One row of the timeline: a two-line label on the left and a bar of segments.
#[derive(Clone, Copy, Debug, Default)]
pub struct TimeLane<'a> {
    pub title: &'a str,
    /// muted second line
    pub detail: Option<&'a str>,
    /// colour of `detail`; unset = TextMuted
    pub detail_color: Color,
    /// small icon before `detail` (e.g. a red `icons::BUG`)
    pub detail_icon: Option<&'a str>,
    /// colour of `detail_icon`; unset = the detail colour
    pub detail_icon_color: Color,
    /// icon before the title
    pub icon: Option<&'a str>,
    /// colour of `icon`; unset = TextSecondary
    pub icon_color: Color,
    pub segs: &'a [TimeSeg<'a>],
    /// a foreground outline around the whole bar
    pub selected: bool,
    /// a faint accent wash over the lane (e.g. while something is dragged over it)
    pub highlight: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TimeLanesOpts<'a> {
    /// clock time of minute 0, in minutes since midnight (600 = 10:00); tick labels read H:MM
    pub origin: i32,
    /// minutes shown across the bar area; 0 = up to the last segment end or `now`, plus 10 %
    pub span: f32,
    /// minutes between ticks and gridlines; 0 = picked so labels are at least 64 px apart
    pub tick: f32,
    /// width of the label column; 0 = 200
    pub label_width: f32,
    /// lane height; 0 = 38
    pub lane_height: f32,
    /// segment height; 0 = 16
    pub bar_height: f32,
    /// minutes from the origin of the "now" line; None = no line
    pub now: Option<f32>,
    /// colour of the now line and tag; unset = Warning
    pub now_color: Color,
    /// text of the now tag; None = "now"
    pub now_label: Option<&'a str>,
    /// a dashed "drop here" row under the lanes, in the bar column, with this text; its id is `TimeLanesResp::drop_id`
    pub drop_hint: Option<&'a str>,
    /// draw the drop row as hovered (the caller's `drop_target` said `Over`)
    pub drop_over: bool,
    pub read_only: bool,
    /// a legend right-aligned above the axis: a swatch (the bars' own fill) and a label per entry
    pub legend: &'a [(&'a str, Tone)],
    /// a last legend entry with a soft swatch for queued segments, e.g. "Queued"
    /// (in `legend_queued_color`)
    pub legend_queued: Option<&'a str>,
    /// the queued swatch's colour; unset = TextMuted
    pub legend_queued_color: Color,
}

/// What `time_lanes` reports. Lane and segment indices are -1 when nothing.
#[derive(Clone, Copy, Debug)]
pub struct TimeLanesResp {
    /// the component's id (also `ui.last_id()`)
    pub id: Id,
    pub clicked_lane: i32,
    /// index into the clicked lane's `segs`, or -1 when the lane was clicked off its bar
    pub clicked_seg: i32,
    pub hovered_lane: i32,
    pub hovered_seg: i32,
}

impl Default for TimeLanesResp {
    fn default() -> Self {
        TimeLanesResp {
            id: 0,
            clicked_lane: -1,
            clicked_seg: -1,
            hovered_lane: -1,
            hovered_seg: -1,
        }
    }
}

impl TimeLanesResp {
    /// Id of lane `lane`'s whole row (label and bar): pass it to `drop_target` or `get_rect`.
    pub fn lane_id(&self, lane: usize) -> Id {
        hash(&(lane as i32).to_le_bytes(), self.id ^ 0x7A4E)
    }
    /// Id of lane `lane`'s bar area (the part right of the label).
    pub fn bar_id(&self, lane: usize) -> Id {
        self.lane_id(lane) ^ 0xA2EA
    }
    /// Id of the drop row (`TimeLanesOpts::drop_hint`).
    pub fn drop_id(&self) -> Id {
        self.id ^ 0xD20B
    }
}

/// Minutes shown when `span` is 0: the last end (or now) plus 10 %, at least 30.
pub(crate) fn time_lanes_span(lanes: &[TimeLane], now: Option<f32>, span: f32) -> f32 {
    if span > 0.0 {
        return span;
    }
    let mut end = now.unwrap_or(0.0);
    for l in lanes {
        for s in l.segs {
            end = end.max(s.start + s.len.max(0.0));
        }
    }
    (end * 1.1).max(30.0)
}

/// Tick step in minutes: the smallest "nice" step whose labels sit `min_px` apart.
pub(crate) fn time_lanes_tick(span: f32, width: f32, min_px: f32) -> f32 {
    const STEPS: [f32; 12] = [
        1.0, 2.0, 5.0, 6.0, 10.0, 15.0, 20.0, 30.0, 60.0, 120.0, 240.0, 360.0,
    ];
    if span <= 0.0 || width <= 0.0 {
        return 60.0;
    }
    for s in STEPS {
        if s * width / span >= min_px {
            return s;
        }
    }
    720.0
}

/// x of minute `m` in a bar area starting at `x0`, `w` wide, showing `span` minutes.
pub(crate) fn time_lanes_x(m: f32, x0: f32, w: f32, span: f32) -> f32 {
    x0 + m / span.max(1e-3) * w
}

/// "H:MM" of a clock time in minutes since midnight (wraps at 24 h).
pub(crate) fn clock_label(min: i32) -> String {
    let m = min.rem_euclid(24 * 60);
    format!("{}:{:02}", m / 60, m % 60)
}

/// Segment rectangles of one lane in its bar area `r`. Adjacent segments keep a 1 px seam.
pub(crate) fn time_seg_rects(segs: &[TimeSeg], r: Rect, span: f32, bar_h: f32) -> Vec<Rect> {
    let y = r.y + ((r.h - bar_h) * 0.5).round();
    segs.iter()
        .map(|s| {
            let x0 = time_lanes_x(s.start, r.x, r.w, span);
            let x1 = time_lanes_x(s.start + s.len.max(0.0), r.x, r.w, span);
            let w = (x1 - x0 - 1.0).max(3.0);
            rect(x0, y, w, bar_h)
        })
        .collect()
}

/// Index of the segment under point (x, y) in a bar area `r` (3 px of slack around each), or -1.
/// The last matching segment wins (it is drawn on top).
pub(crate) fn time_seg_at(segs: &[TimeSeg], r: Rect, span: f32, bar_h: f32, x: f32, y: f32) -> i32 {
    let rs = time_seg_rects(segs, r, span, bar_h);
    let mut hit = -1;
    for (i, sr) in rs.iter().enumerate() {
        if x >= sr.x - 1.0 && x < sr.x + sr.w + 1.0 && y >= sr.y - 3.0 && y < sr.y + sr.h + 3.0 {
            hit = i as i32;
        }
    }
    hit
}

/// Draws a 1-device-pixel-snapped vertical hairline.
fn vline(ui: &mut Ctx, x: f32, y0: f32, y1: f32, w: f32, c: Color) {
    let s = ui.scale.max(0.5);
    let dw = (w * s).round().max(1.0) / s;
    let x = (x * s).round() / s;
    ui.draw_rect(
        rect(x - (dw * 0.5 * s).floor() / s, y0, dw, y1 - y0),
        corners(0.0),
        c,
    );
}

/// Draws a 1-device-pixel-snapped horizontal hairline.
fn hline(ui: &mut Ctx, x0: f32, x1: f32, y: f32, c: Color) {
    let s = ui.scale.max(0.5);
    let y = (y * s).round() / s;
    ui.draw_rect(
        rect(x0, y, x1 - x0, 1.0f32.max((s).round()) / s),
        corners(0.0),
        c,
    );
}

struct TlAxisPaint {
    span: f32,
    tick: f32,
    origin: i32,
    fs: f32,
    muted: Color,
    line: Color,
    now: Option<f32>,
    now_c: Color,
    now_label: String,
}

fn paint_tl_axis(ui: &mut Ctx, k: usize, p: &TlAxisPaint) {
    let r = ui.nodes[k].rect;
    let tick = if p.tick > 0.0 {
        p.tick
    } else {
        time_lanes_tick(p.span, r.w, 64.0)
    };
    let fh = ui.font_line_height(FONT_BODY, p.fs);
    let ty = r.y + r.h - 5.0 - fh;
    // the now tag sits on the tick row; ticks it would touch are left out
    let mut tag: Option<(f32, f32, f32)> = None; // (left, width, line x)
    if let Some(now) = p.now {
        if now >= 0.0 && now <= p.span {
            let x = time_lanes_x(now, r.x, r.w, p.span);
            let tw = ui.text_width(FONT_MEDIUM, p.fs, p.now_label.as_bytes(), false);
            let total = p.fs + 1.0 + 4.0 + tw;
            tag = Some(((x - total * 0.5).max(r.x).min(r.x + r.w - total), total, x));
        }
    }
    let mut m = 0.0f32;
    while m <= p.span + 1e-3 {
        let x = time_lanes_x(m, r.x, r.w, p.span);
        let s = clock_label(p.origin + m.round() as i32);
        let tw = ui.text_width(FONT_BODY, p.fs, s.as_bytes(), true);
        // centred on its tick, kept inside the area
        let lx = (x - tw * 0.5).max(r.x).min(r.x + r.w - tw);
        if !tag.is_some_and(|(tl, tw2, _)| lx < tl + tw2 + 6.0 && lx + tw > tl - 6.0) {
            ui.draw_text_line(FONT_BODY, p.fs, lx, ty, p.muted, s.as_bytes(), true);
        }
        m += tick;
    }
    hline(ui, r.x, r.x + r.w, r.y + r.h - 1.0, p.line);
    if let Some((lx, _, x)) = tag {
        let isz = p.fs + 1.0;
        let fhm = ui.font_line_height(FONT_MEDIUM, p.fs);
        let ty = ty + (fh - fhm) * 0.5;
        ui.draw_icon(
            icons::CLOCK,
            rect(lx, ty + (fhm - isz) * 0.5, isz, isz),
            isz,
            p.now_c,
        );
        ui.draw_text_line(
            FONT_MEDIUM,
            p.fs,
            lx + isz + 4.0,
            ty,
            p.now_c,
            p.now_label.as_bytes(),
            false,
        );
        vline(ui, x, ty + fhm + 1.0, r.y + r.h, 1.5, p.now_c);
    }
}

struct TlLanePaint {
    segs: Vec<(f32, f32, Color, bool, bool, Option<String>)>, // start, len, fill, queued, selected, label
    span: f32,
    tick: f32,
    bar_h: f32,
    grid: Color,
    sep: Color,
    dark: bool,
    sel: Color,
    lane_sel: bool,
    now: Option<f32>,
    now_c: Color,
    fs: f32,
    radius: f32,
}

fn paint_tl_lane(ui: &mut Ctx, k: usize, p: &TlLanePaint) {
    let r = ui.nodes[k].rect;
    let tick = if p.tick > 0.0 {
        p.tick
    } else {
        time_lanes_tick(p.span, r.w, 64.0)
    };
    let mut m = tick;
    while m < p.span - 1e-3 {
        vline(
            ui,
            time_lanes_x(m, r.x, r.w, p.span),
            r.y,
            r.y + r.h,
            1.0,
            p.grid,
        );
        m += tick;
    }
    let segs: Vec<TimeSeg> = p
        .segs
        .iter()
        .map(|s| TimeSeg {
            start: s.0,
            len: s.1,
            ..Default::default()
        })
        .collect();
    let rects = time_seg_rects(&segs, r, p.span, p.bar_h);
    let fh = ui.font_line_height(FONT_MEDIUM, p.fs);
    for (i, s) in p.segs.iter().enumerate() {
        let sr = rects[i];
        let rad = corners(p.radius.min(sr.h * 0.5).min(sr.w * 0.5));
        if s.3 {
            let (fill, edge, _) = queued_look(s.2, p.dark);
            ui.draw_rect_border(sr, rad, fill, edge, 1.0);
        } else {
            ui.draw_rect(sr, rad, s.2);
        }
        if let Some(lbl) = &s.5 {
            let pad = 6.0;
            // a queued one says its time whole or not at all
            let room = if s.3 {
                ui.text_width(FONT_MEDIUM, p.fs, lbl.as_bytes(), false)
            } else {
                8.0
            };
            if sr.w > pad * 2.0 + room {
                let fg = if s.3 {
                    queued_look(s.2, p.dark).2
                } else if luma(s.2) > 0.62 {
                    rgba(24, 24, 27, 255)
                } else {
                    rgba(255, 255, 255, 255)
                };
                ui.push_clip(sr);
                ui.draw_text_ellipsis(
                    FONT_MEDIUM,
                    p.fs,
                    sr.x + pad,
                    sr.y + (sr.h - fh) * 0.5,
                    sr.w - pad * 2.0,
                    fg,
                    lbl.as_bytes(),
                    false,
                );
                ui.pop_clip();
            }
        }
    }
    if p.lane_sel && !rects.is_empty() {
        let x0 = rects.iter().map(|r| r.x).fold(f32::MAX, f32::min);
        let x1 = rects.iter().map(|r| r.x + r.w).fold(f32::MIN, f32::max);
        let u = rect(x0 - 2.0, rects[0].y - 2.0, x1 - x0 + 4.0, p.bar_h + 4.0);
        ui.draw_rect_border(u, corners(p.radius + 2.0), rgba(0, 0, 0, 0), p.sel, 1.5);
    }
    for (i, s) in p.segs.iter().enumerate() {
        if s.4 {
            let sr = rects[i];
            let u = rect(sr.x - 2.0, sr.y - 2.0, sr.w + 4.0, sr.h + 4.0);
            ui.draw_rect_border(u, corners(p.radius + 2.0), rgba(0, 0, 0, 0), p.sel, 1.5);
        }
    }
    if let Some(now) = p.now {
        if now >= 0.0 && now <= p.span {
            vline(
                ui,
                time_lanes_x(now, r.x, r.w, p.span),
                r.y,
                r.y + r.h,
                1.5,
                p.now_c,
            );
        }
    }
    let _ = p.sep;
}

/// A queued segment of colour `c`: its wash, its edge and its label. Quiet next to a filled one.
fn queued_look(c: Color, dark: bool) -> (Color, Color, Color) {
    if dark {
        (alpha(c, 0.32), alpha(c, 0.60), crate::theme::with_lightness(c, 0.80, 0.8))
    } else {
        (alpha(c, 0.20), alpha(c, 0.55), crate::theme::with_lightness(c, 0.45, 1.0))
    }
}

/// Relative luminance 0..1 (sRGB weights, no gamma).
fn luma(c: Color) -> f32 {
    (0.299 * c.r as f32 + 0.587 * c.g as f32 + 0.114 * c.b as f32) / 255.0
}

impl Ctx {
    /// The fill `time_lanes` gives a segment of `tone` (for a legend of your own): the theme's tone,
    /// deepened at the same hue in the dark theme so white labels read; Neutral is BorderStrong.
    pub fn time_seg_fill(&self, tone: Tone) -> Color {
        let t = self.tone_color(tone);
        if tone == Tone::Neutral {
            self.c(Token::BorderStrong)
        } else if self.mode == ThemeMode::Dark {
            crate::theme::with_lightness(t, 0.55, 1.25)
        } else {
            t
        }
    }

    /// A timeline in clock time: an axis of H:MM ticks with gridlines, then one lane per
    /// task, each a two-line label and a bar made of segments. An optional "now" line and a
    /// dashed drop row. Read-only: it reports clicks; the caller owns the data.
    pub fn time_lanes(
        &mut self,
        id_str: &str,
        lanes: &[TimeLane],
        o: TimeLanesOpts,
    ) -> TimeLanesResp {
        let id = self.make_id(id_str);
        let mut resp = TimeLanesResp {
            id,
            ..Default::default()
        };
        let span = time_lanes_span(lanes, o.now, o.span);
        let lw = if o.label_width > 0.0 {
            o.label_width
        } else {
            200.0
        };
        let lh = if o.lane_height > 0.0 {
            o.lane_height
        } else {
            38.0
        };
        let bar_h = if o.bar_height > 0.0 {
            o.bar_height
        } else {
            16.0
        };
        let dark = self.mode == ThemeMode::Dark;
        let border = self.c(Token::Border);
        let subtle = self.c(Token::BorderSubtle);
        let muted = self.c(Token::TextMuted);
        let fg = self.c(Token::Foreground);
        let now_c = if o.now_color.is_set() {
            self.color_of(o.now_color)
        } else {
            self.c(Token::Warning)
        };
        let fs_xs = self.fsz(self.theme.text_xs);
        let outer = self.node_new(id);
        {
            let n = self.node(outer);
            n.w = FILL;
            n.gap = 0.0;
        }
        self.open(outer);
        // legend
        if !o.legend.is_empty() || o.legend_queued.is_some() {
            let lg = self.node_new(id ^ 0x1E6D);
            {
                let n = self.node(lg);
                n.dir = Dir::Row as u8;
                n.w = FILL;
                n.gap = 12.0;
                n.align = Align::Center as u8;
                n.justify = Justify::End as u8;
                n.pad[2] = 6.0;
            }
            self.open(lg);
            let fs = self.fsz(self.theme.text_xs + 1.0);
            let items: Vec<(&str, Option<Color>)> = o
                .legend
                .iter()
                .map(|(l, t)| (*l, Some(self.time_seg_fill(*t))))
                .chain(o.legend_queued.map(|l| (l, None)))
                .collect();
            for (label, fill) in items {
                let it = self.node_new(0);
                {
                    let n = self.node(it);
                    n.dir = Dir::Row as u8;
                    n.gap = 5.0;
                    n.align = Align::Center as u8;
                }
                self.open(it);
                let sw = self.leaf(0, px(12.0), px(8.0));
                match fill {
                    Some(c) => {
                        let n = self.node(sw);
                        n.bg = c;
                        n.radius = corners(2.0);
                    }
                    None => {
                        let c = if o.legend_queued_color.is_set() {
                            self.color_of(o.legend_queued_color)
                        } else {
                            muted
                        };
                        let (fill, edge, _) = queued_look(c, dark);
                        self.node(sw).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                            let r = ui.nodes[k].rect;
                            ui.draw_rect_border(r, corners(2.0), fill, edge, 1.0);
                        }));
                    }
                }
                let t = self.text_node(
                    &label.as_bytes()[..display_len(label)],
                    FONT_BODY,
                    fs,
                    muted,
                    false,
                );
                self.node(t).line_height = 1.3;
                self.close();
            }
            self.close();
        }
        // axis
        let axis_row = self.node_new(0);
        {
            let n = self.node(axis_row);
            n.dir = Dir::Row as u8;
            n.w = FILL;
            n.h = px(26.0);
        }
        self.open(axis_row);
        self.leaf(0, px(lw), px(1.0));
        let axis = self.leaf(id ^ 0xA815, FILL, FILL);
        let ap = TlAxisPaint {
            span,
            tick: o.tick,
            origin: o.origin,
            fs: fs_xs,
            muted,
            line: border,
            now: o.now,
            now_c,
            now_label: o.now_label.unwrap_or("now").to_string(),
        };
        self.node(axis).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
            paint_tl_axis(ui, k, &ap)
        }));
        self.close();
        // lanes
        let grid = if dark {
            alpha(subtle, 0.55)
        } else {
            alpha(subtle, 0.7)
        };
        let hover_c = self.c(Token::Hover);
        let wash = alpha(acc(self), if dark { 0.10 } else { 0.07 });
        for (li, lane) in lanes.iter().enumerate() {
            let lid = resp.lane_id(li);
            let bid = resp.bar_id(li);
            let flags = if o.read_only { 0 } else { IF_FOCUSABLE };
            let r = self.interact(lid, flags);
            let mut seg_hit = -1;
            if self.has_prev_rect(bid) {
                let br = self.prev_rect(bid);
                seg_hit = time_seg_at(lane.segs, br, span, bar_h, self.mx, self.my);
            }
            if r.hovered {
                resp.hovered_lane = li as i32;
                resp.hovered_seg = seg_hit;
                if !o.read_only {
                    self.set_cursor(Cursor::Hand);
                }
            }
            if r.clicked && !o.read_only {
                resp.clicked_lane = li as i32;
                resp.clicked_seg = if r.focus_visible { -1 } else { seg_hit };
            }
            let hv = self.st::<f32>(lid ^ 0x40E7);
            self.tween(
                hv,
                if r.hovered && !o.read_only { 1.0 } else { 0.0 },
                T_HOVER,
            );
            let hv = *hv;
            let row = self.node_new(lid);
            {
                let n = self.node(row);
                n.dir = Dir::Row as u8;
                n.w = FILL;
                n.h = px(lh);
                n.align = Align::Stretch as u8;
                n.bg = if lane.highlight {
                    wash
                } else {
                    alpha(hover_c, hv * 0.6)
                };
            }
            let sep = alpha(subtle, 0.8);
            self.node(row).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let r = ui.nodes[k].rect;
                hline(ui, r.x, r.x + r.w, r.y + r.h - 1.0, sep);
            }));
            self.node(row).flags |= NF_PAINT_AFTER;
            if !o.read_only {
                self.mark_interactive(row, IF_FOCUSABLE);
            }
            self.open(row);
            // label: icon, title over a muted detail line
            let lab = self.node_new(0);
            {
                let n = self.node(lab);
                n.dir = Dir::Row as u8;
                n.w = px(lw);
                n.gap = 6.0;
                n.align = Align::Center as u8;
                n.pad[1] = 10.0;
                n.flags |= NF_CLIP;
            }
            self.open(lab);
            if let Some(ic) = lane.icon {
                let icc = if lane.icon_color.is_set() {
                    self.color_of(lane.icon_color)
                } else {
                    self.c(Token::TextSecondary)
                };
                let col = self.node_new(0);
                {
                    let n = self.node(col);
                    n.h = FILL;
                    n.pad[0] = ((lh - 2.0 * 16.0) * 0.5).max(0.0) + 2.0;
                }
                self.open(col);
                self.icon_node(ic, 13.0, icc);
                self.close();
            }
            let tc = self.node_new(0);
            {
                let n = self.node(tc);
                n.w = FILL;
                n.gap = 0.0;
            }
            self.open(tc);
            let fs = self.fsz(12.5);
            let t = self.text_node(
                &lane.title.as_bytes()[..display_len(lane.title)],
                FONT_MEDIUM,
                fs,
                fg,
                false,
            );
            self.node(t).line_height = 1.25;
            self.node(t).w = FILL;
            if let Some(d) = lane.detail {
                let dc = if lane.detail_color.is_set() {
                    self.color_of(lane.detail_color)
                } else {
                    muted
                };
                let fs = self.fsz(self.theme.text_xs + 0.5);
                if let Some(di) = lane.detail_icon {
                    let dr = self.node_new(0);
                    {
                        let n = self.node(dr);
                        n.dir = Dir::Row as u8;
                        n.gap = 4.0;
                        n.align = Align::Center as u8;
                        n.w = FILL;
                    }
                    self.open(dr);
                    let dic = if lane.detail_icon_color.is_set() {
                        self.color_of(lane.detail_icon_color)
                    } else {
                        dc
                    };
                    self.icon_node(di, 11.0, dic);
                }
                let dn = self.text_node(&d.as_bytes()[..display_len(d)], FONT_BODY, fs, dc, false);
                self.node(dn).line_height = 1.3;
                self.node(dn).w = FILL;
                if lane.detail_icon.is_some() {
                    self.close();
                }
            }
            self.close();
            self.close();
            // bar area
            let bar = self.leaf(bid, FILL, FILL);
            let segs = lane
                .segs
                .iter()
                .map(|s| {
                    let fill = if s.color.is_set() {
                        self.color_of(s.color)
                    } else if s.queued && s.tone == Tone::Neutral {
                        muted
                    } else {
                        self.time_seg_fill(s.tone)
                    };
                    (
                        s.start,
                        s.len,
                        fill,
                        s.queued,
                        s.selected,
                        s.label.map(|l| l.to_string()),
                    )
                })
                .collect();
            let lp = TlLanePaint {
                segs,
                span,
                tick: o.tick,
                bar_h,
                grid,
                sep,
                dark,
                sel: fg,
                lane_sel: lane.selected,
                now: o.now,
                now_c,
                fs: self.fsz(10.5),
                radius: 4.0,
            };
            self.node(bar).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                paint_tl_lane(ui, k, &lp)
            }));
            self.close();
            self.focus_ring(row, if r.focus_visible { 1.0 } else { 0.0 });
        }
        if let Some(hint) = o.drop_hint {
            let drow = self.node_new(0);
            {
                let n = self.node(drow);
                n.dir = Dir::Row as u8;
                n.w = FILL;
                n.pad[0] = 8.0;
            }
            self.open(drow);
            self.leaf(0, px(lw), px(1.0));
            let did = resp.drop_id();
            let dz = self.node_new(did);
            let over = o.drop_over;
            let bc = if over {
                alpha(acc(self), 0.6)
            } else {
                self.c(Token::BorderStrong)
            };
            let bg = if over {
                alpha(acc(self), if dark { 0.08 } else { 0.05 })
            } else {
                rgba(0, 0, 0, 0)
            };
            {
                let n = self.node(dz);
                n.dir = Dir::Row as u8;
                n.w = FILL;
                n.h = px(34.0);
                n.gap = 6.0;
                n.align = Align::Center as u8;
                n.justify = Justify::Center as u8;
                n.radius = corners(8.0);
                n.bg = bg;
            }
            self.node(dz).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                let r = ui.nodes[k].rect;
                crate::pickers::draw_dashed_rrect(ui, r, 8.0, bc, 1.0, 4.0, 3.0);
            }));
            self.node(dz).flags |= NF_PAINT_AFTER;
            self.open(dz);
            let ic = if over { fg } else { muted };
            self.icon_node(icons::PLUS_CIRCLE, 13.0, ic);
            let fs = self.fsz(self.theme.text_sm);
            let t = self.text_node(
                &hint.as_bytes()[..display_len(hint)],
                FONT_BODY,
                fs,
                ic,
                false,
            );
            self.node(t).line_height = 1.3;
            self.close();
            self.close();
        }
        self.close();
        self.last_id = id;
        resp
    }
}

#[cfg(test)]
mod time_lanes_tests {
    use super::*;

    fn seg(start: f32, len: f32) -> TimeSeg<'static> {
        TimeSeg {
            start,
            len,
            ..Default::default()
        }
    }

    #[test]
    fn minute_to_x() {
        // 60 minutes over 600 px: 10 px a minute
        assert_eq!(time_lanes_x(0.0, 100.0, 600.0, 60.0), 100.0);
        assert_eq!(time_lanes_x(6.0, 100.0, 600.0, 60.0), 160.0);
        assert_eq!(time_lanes_x(60.0, 100.0, 600.0, 60.0), 700.0);
        // a zero span does not divide by zero
        assert!(time_lanes_x(1.0, 0.0, 100.0, 0.0).is_finite());
    }

    #[test]
    fn clock_labels() {
        assert_eq!(clock_label(600), "10:00");
        assert_eq!(clock_label(606), "10:06");
        assert_eq!(clock_label(65), "1:05");
        assert_eq!(clock_label(24 * 60 + 30), "0:30");
        assert_eq!(clock_label(-30), "23:30");
    }

    #[test]
    fn ticks_and_span() {
        // 72 minutes over 960 px: 13.3 px a minute, so 5-minute ticks are 67 px apart
        assert_eq!(time_lanes_tick(72.0, 960.0, 64.0), 5.0);
        assert_eq!(time_lanes_tick(72.0, 300.0, 64.0), 20.0);
        assert_eq!(time_lanes_tick(600.0, 200.0, 64.0), 240.0);
        let segs = [seg(0.0, 10.0), seg(40.0, 10.0)];
        let lanes = [TimeLane {
            segs: &segs,
            ..Default::default()
        }];
        assert_eq!(time_lanes_span(&lanes, None, 90.0), 90.0);
        assert!((time_lanes_span(&lanes, None, 0.0) - 55.0).abs() < 1e-3);
        assert!((time_lanes_span(&lanes, Some(100.0), 0.0) - 110.0).abs() < 1e-3);
        assert_eq!(time_lanes_span(&[], None, 0.0), 30.0);
    }

    #[test]
    fn segment_rects_and_hits() {
        let segs = [seg(0.0, 10.0), seg(10.0, 5.0), seg(30.0, 0.1)];
        let r = rect(100.0, 50.0, 600.0, 38.0); // 60 min: 10 px a minute
        let rs = time_seg_rects(&segs, r, 60.0, 16.0);
        assert_eq!(rs[0], rect(100.0, 61.0, 99.0, 16.0)); // a 1 px seam before the next
        assert_eq!(rs[1].x, 200.0);
        assert_eq!(rs[2].w, 3.0); // tiny segments stay visible
        let y = 69.0;
        assert_eq!(time_seg_at(&segs, r, 60.0, 16.0, 150.0, y), 0);
        assert_eq!(time_seg_at(&segs, r, 60.0, 16.0, 220.0, y), 1);
        assert_eq!(time_seg_at(&segs, r, 60.0, 16.0, 260.0, y), -1);
        assert_eq!(time_seg_at(&segs, r, 60.0, 16.0, 150.0, 59.0), 0); // 3 px of slack above
        assert_eq!(time_seg_at(&segs, r, 60.0, 16.0, 150.0, 55.0), -1);
        // overlapping: the later (drawn on top) wins
        let ov = [seg(0.0, 20.0), seg(5.0, 5.0)];
        assert_eq!(time_seg_at(&ov, r, 60.0, 16.0, 170.0, y), 1);
    }

    #[test]
    fn resp_ids() {
        let r = TimeLanesResp {
            id: 1234,
            ..Default::default()
        };
        assert_eq!(r.clicked_lane, -1);
        assert_eq!(r.clicked_seg, -1);
        assert_ne!(r.lane_id(0), r.lane_id(1));
        assert_ne!(r.lane_id(0), r.bar_id(0));
        assert_ne!(r.drop_id(), r.id);
    }
}
