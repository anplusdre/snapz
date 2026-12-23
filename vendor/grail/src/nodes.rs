//! Node editor: a canvas of nodes with pins, joined by curved links.
//!
//! Everything the editor draws itself (cards, titles, labels, pins, wires,
//! the grid) is drawn at the current zoom, so text is rasterized at its zoomed
//! size and stays sharp. Components hosted inside a node are laid out at 100%
//! and scaled with the view; they stay interactive at any zoom (the pointer is
//! mapped into their space while they are built).
use crate::ctx::*;
use crate::layout::*;
use crate::theme::{alpha, mix};
use crate::widgets::ScrollState;
use crate::*;
use std::cell::RefCell;
use std::rc::Rc;

const NE_W: f32 = 184.0; // default node width
const NE_HEAD: f32 = 34.0; // title row
const NE_ROW: f32 = 26.0; // pin row
const NE_PAD_TOP: f32 = 6.0;
const NE_PAD_BOT: f32 = 8.0;
const NE_INSET: f32 = 14.0; // labels and hosted content from the card edge
const NE_PIN_R: f32 = 4.5;
const NE_GRID: f32 = 24.0;
const NE_SNAP: f32 = 18.0; // a dropped wire finds a pin this close (screen points)
const NE_DRAG: f32 = 3.0; // travel before a press becomes a drag

const NE_IDLE: i32 = 0;
const NE_PAN: i32 = 1;
const NE_PEND_DRAG: i32 = 2;
const NE_DRAG_MODE: i32 = 3;
const NE_PEND_MARQUEE: i32 = 4;
const NE_MARQUEE: i32 = 5;
const NE_WIRE: i32 = 6;
const NE_MINIMAP: i32 = 7;
const NE_BEND: i32 = 8;
const NE_LABEL: i32 = 9;
const NE_RESIZE: i32 = 10;

const NE_IN: i32 = 0;
const NE_OUT: i32 = 1;
const NE_CONTENT: i32 = 2;

/// Pan (in points) and zoom of a node editor; zoom 0 means 1.
#[derive(Clone, Copy, Debug, Default)]
pub struct NodeView {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NodeEditorOpts {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    /// default: fill the width
    pub width: Size,
    /// default 440
    pub height: Size,
    /// default 0.25
    pub min_zoom: f32,
    /// default 2
    pub max_zoom: f32,
    pub no_grid: bool,
    /// an overview of the graph in the bottom right corner; click it to move there
    pub minimap: bool,
    /// grid step in canvas units that dragged nodes, resized cards and bend points snap to; 0 = off
    pub snap: f32,
    /// distance in points from a line that still selects it; default 10
    pub link_hit: f32,
    /// links are drawn faint until a node they join is hovered or selected (or the link itself is selected): a
    /// dense graph stays readable and the hovered node's connections stand out
    pub quiet_links: bool,
    /// no border and square corners: for a canvas that fills a frame which already has its own edge (a panel, a
    /// card, a window region), so the two edges don't stack and the outer one doesn't clip the inner
    pub bare: bool,
    /// with `bare`: the canvas's corner radii, rounding the corners that touch a rounded frame so its fill doesn't
    /// paint over the frame's curve (clipping is square); default square
    pub corners: crate::Corners,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NodeOpts<'a> {
    /// default 184
    pub width: f32,
    pub icon: Option<&'a str>,
    /// status accent: tints the border and the title icon (Neutral = none)
    pub status: Tone,
    /// minimum card height; 0 = fit the content
    pub height: f32,
    /// icon at the right end of the title row, in the status colour
    pub status_icon: Option<&'a str>,
    /// edge pins fade in only while the node is hovered or selected, or while a wire is dragged
    pub pins_on_select: bool,
    /// dashed card border (for value nodes)
    pub dashed: bool,
    /// the card and its content drawn at this opacity, 0..1 (to set other nodes back while one is focused); 0 = opaque
    pub opacity: f32,
}

/// Which edge of the card a pin sits on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PinSide {
    /// a labelled row: inputs left, outputs right
    #[default]
    Auto,
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LinkShape {
    #[default]
    Curve,
    Step,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LinkEnd {
    #[default]
    None,
    Arrow,
    Dot,
}

/// Per-link style the app stores with each edge. The editor writes `bend` and `label_t` while the user drags.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LinkStyle {
    pub shape: LinkShape,
    /// Step only: canvas coordinate of the middle segment (x when it runs vertically, y when horizontally). None = midway.
    pub bend: Option<f32>,
    /// label position along the line, 0..1; 0 means the middle
    pub label_t: f32,
    pub start: LinkEnd,
    pub end: LinkEnd,
    /// drawn as a dashed line (a link that is only proposed)
    pub dashed: bool,
}

/// Pins join only when their types match (0 connects to anything).
#[derive(Clone, Copy, Debug, Default)]
pub struct PinOpts {
    pub ty: i32,
    /// Auto = a labelled row; any other side is an edge pin: no row, no label
    pub side: PinSide,
    /// edge pins: position along the edge, 0..1 from the left or top; 0 = automatic (pins with 0 are spread evenly, one sits at the centre)
    pub at: f32,
    /// colour of the pin and of links leaving it; Neutral = the type colour
    pub tone: Tone,
    /// this pin refuses the wire being dragged (never a drop target)
    pub blocked: bool,
}

#[derive(Clone, Copy, Default)]
struct NeNode {
    id: i32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    /// height of the content alone
    min_h: f32,
}
#[derive(Clone, Copy, Default)]
struct NePin {
    pin: i32,
    node: i32,
    kind: i32,
    ty: i32,
    x: f32,
    y: f32,
    /// outward normal
    nx: f32,
    ny: f32,
    tone: Tone,
    blocked: bool,
}
#[derive(Clone, Default)]
struct NeLink {
    id: i32,
    from: i32,
    to: i32,
    shape: LinkShape,
    bend: Option<f32>,
    label: Vec<u8>,
    label_t: f32,
    start: LinkEnd,
    end: LinkEnd,
    dashed: bool,
}
/// An edge pin, placed in `node_end` when the card size is known.
#[derive(Clone, Copy)]
struct NeEdge {
    row: usize,
    pin: usize,
    node: i32,
    side: i32,
    at: f32,
}
#[derive(Clone, Default)]
struct NeRow {
    kind: i32,
    pin: i32,
    ty: i32,
    connected: bool,
    label: Vec<u8>,
    y: f32,
    h: f32,
    hover: f32,
    /// 0 = a row pin, 1 left, 2 right, 3 top, 4 bottom (edge pins)
    edge: i32,
    right: bool,
    tone: Tone,
    /// edge pins: centre, card relative, canvas units
    ex: f32,
    ey: f32,
}

#[derive(Clone, Default)]
struct NeSet {
    nodes: Vec<NeNode>,
    pins: Vec<NePin>,
    links: Vec<NeLink>,
}

#[derive(Default)]
struct NeState {
    /// set[cur] fills this frame, the other is the last frame
    set: [NeSet; 2],
    cur: usize,
    rows: Vec<NeRow>,
    /// selected node ids
    sel: Vec<i32>,
    /// selection kept by a Shift marquee
    mq_base: Vec<i32>,
    sel_link: i32,
    link_selected: bool,
    mode: i32,
    // screen points
    press_x: f32,
    press_y: f32,
    last_x: f32,
    last_y: f32,
    press_node: i32,
    press_mod: bool,
    press_was_sel: bool,
    // marquee, canvas units
    mq_x0: f32,
    mq_y0: f32,
    mq_x1: f32,
    mq_y1: f32,
    wire_pin: i32,
    wire_kind: i32,
    wire_type: i32,
    wire_node: i32,
    wire_link: i32,
    wire_orig: i32,
    wire_detached: bool,
    has_target: bool,
    target_pin: i32,
    ev_new: Vec<i32>,
    ev_rm: Vec<i32>,
    ev_del: Vec<i32>,
    ev_new_read: usize,
    ev_rm_read: usize,
    ev_del_read: usize,
    // canvas units, applied to the selected nodes this frame
    move_dx: f32,
    move_dy: f32,
    frame_all: bool,
    /// node whose card has keyboard focus
    kb_node: i32,
    kb_has: bool,
    lift: Spring,
    // minimap mapping, from the last paint
    mm_x: f32,
    mm_y: f32,
    mm_s: f32,
    mm_bx: f32,
    mm_by: f32,
    mm_valid: bool,
    mm_rect: Rect,
    // snapped node drag, canvas units
    drag_raw_x: f32,
    drag_raw_y: f32,
    drag_ap_x: f32,
    drag_ap_y: f32,
    drag_sx: f32,
    drag_sy: f32,
    // link bend / label drag
    lk_id: i32,
    lk_has: bool,
    lk_vert: bool,
    lk_bend: f32,
    lk_t: f32,
    // card resize
    rs_node: i32,
    rs_corner: i32,
    rs_x0: f32,
    rs_y0: f32,
    rs_w0: f32,
    rs_h0: f32,
    // last laid out frame, for node_canvas_at
    valid: bool,
    v_r: Rect,
    v_ox: f32,
    v_oy: f32,
    v_z: f32,
    /// screen paths of the links painted last frame
    paths: Vec<(i32, Vec<Vec2>)>,
    /// the node under the pointer this frame (quiet links light up its connections)
    hot: Option<i32>,
}

struct NeBuild {
    id: Id,
    frame: u64,
    st: *mut NeState,
    z: f32,
    min_zoom: f32,
    max_zoom: f32,
    /// editor rect, last frame
    r: Rect,
    /// screen position of canvas (0, 0)
    ox: f32,
    oy: f32,
    editor_node: i32,
    grid: bool,
    minimap: bool,
    snap: f32,
    link_hit: f32,
    quiet: bool,
    edge: Vec<NeEdge>,
    handles: Vec<(i32, i32)>,
    has_rows: bool,
    opt_h: f32,
    consumed: bool,
    has_rect: bool,
    bg_focus: bool,
    /// nested or misplaced begin calls
    inert: i32,
    inert_content: i32,
    // node being built
    in_node: bool,
    node_id: i32,
    card_node: i32,
    row_first: usize,
    content_index: i32,
    card_id: Id,
    nx: f32,
    ny: f32,
    nw: f32,
    row_y: f32,
    card_sx: f32,
    card_sy: f32,
    card_paint: Option<Rc<RefCell<NeCard>>>,
    content_node: i32,
    c_sx: f32,
    c_sy: f32,
    saved_mx: f32,
    saved_my: f32,
    saved_pmx: f32,
    saved_pmy: f32,
    in_content: bool,
    content_id: Id,
    /// card node indices and whether they are raised
    cards: Vec<(i32, bool)>,
    // snapshot for painting
    pins: Vec<NePin>,
    links: Vec<NeLink>,
    nodes: Vec<NeNode>,
    rows: Vec<NeRow>,
    prev: Option<Rc<RefCell<NeBuild>>>,
}

struct NeCard {
    b: Rc<RefCell<NeBuild>>,
    row_first: usize,
    row_n: usize,
    title: Vec<u8>,
    icon: Option<String>,
    status: Tone,
    status_icon: Option<String>,
    selected: bool,
    hover: f32,
    lift: f32,
    focus: f32,
    pins_fade: bool,
    pin_vis: f32,
    dashed: bool,
    resize: bool,
}

#[derive(Default)]
struct NeReg {
    cur: Option<Rc<RefCell<NeBuild>>>,
    last: Id,
    last_frame: u64,
}

fn ne_card_id(eid: Id, node: i32) -> Id {
    hash(&node.to_le_bytes(), eid ^ 0x4E0D)
}
fn ne_pin_id(eid: Id, pin: i32) -> Id {
    hash(&pin.to_le_bytes(), eid ^ 0x9113)
}
fn ne_scroll_id(eid: Id) -> Id {
    eid ^ 0x5C2E11
}
fn ne_minimap_id(eid: Id) -> Id {
    eid ^ 0x313A9
}

fn find_pin(p: &[NePin], pin: i32) -> Option<NePin> {
    p.iter().find(|q| q.pin == pin).copied()
}
fn find_node(p: &[NeNode], id: i32) -> Option<NeNode> {
    p.iter().find(|q| q.id == id).copied()
}
fn has(a: &[i32], v: i32) -> bool {
    a.contains(&v)
}
fn remove(a: &mut Vec<i32>, v: i32) {
    if let Some(i) = a.iter().position(|&x| x == v) {
        a.swap_remove(i);
    }
}

fn type_color(ui: &Ctx, ty: i32) -> Color {
    if ty <= 0 {
        return ui.c(Token::TextMuted);
    }
    ui.theme.colors[Token::Series1 as usize + ((ty - 1) % 6) as usize]
}
fn ne_accent(ui: &Ctx) -> Color {
    ui.c(Token::Accent)
}

/// Bezier between two pins: each end leaves along its outward normal (na, nd).
fn ne_curve(a: Vec2, na: Vec2, d: Vec2, nd: Vec2, z: f32, out: &mut [Vec2], max: i32) -> usize {
    let dx = d.x - a.x;
    let dy = d.y - a.y;
    let dist = (dx * dx + dy * dy).sqrt();
    // how far d lies ahead of a's exit, and a ahead of d's exit
    let fa = dx * na.x + dy * na.y;
    let fd = -(dx * nd.x + dy * nd.y);
    // tangents grow with the run, so short links stay a gentle curve, not a loop
    let mut k = fmax(fmax(fa.abs(), fd.abs()) * 0.5, fmin(40.0 * z, dist * 0.5));
    let back = fmin(fa, fd);
    if back < 0.0 {
        let lat = (dx * na.y - dy * na.x).abs();
        k = fmax(k, fmin(back.abs() * 0.5 + lat * 0.25, 160.0 * z)); // backwards: loop round
    }
    let b = vec2(a.x + na.x * k, a.y + na.y * k);
    let c = vec2(d.x + nd.x * k, d.y + nd.y * k);
    let len = dist + 2.0 * k;
    let n = clampf(len / 5.0, 12.0, (max - 1) as f32) as i32;
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let u = 1.0 - t;
        let w0 = u * u * u;
        let w1 = 3.0 * u * u * t;
        let w2 = 3.0 * u * t * t;
        let w3 = t * t * t;
        out[i as usize].x = w0 * a.x + w1 * b.x + w2 * c.x + w3 * d.x;
        out[i as usize].y = w0 * a.y + w1 * b.y + w2 * c.y + w3 * d.y;
    }
    (n + 1) as usize
}

fn vadd(a: Vec2, b: Vec2, k: f32) -> Vec2 {
    vec2(a.x + b.x * k, a.y + b.y * k)
}

type NeMid = Option<(Vec2, Vec2, bool)>;

/// Right-angled path following the pin normals, with a short stub out of each pin.
/// Returns the points and the middle segment (start, end, runs vertically) when it has one.
fn ne_step(
    a: Vec2,
    na: Vec2,
    d: Vec2,
    nd: Vec2,
    bend: Option<f32>,
    org: Vec2,
    z: f32,
) -> (Vec<Vec2>, NeMid) {
    let s = fmax(6.0, 14.0 * z);
    let a1 = vadd(a, na, s);
    let d1 = vadd(d, nd, s);
    let ah = na.x.abs() > 0.5;
    let dh = nd.x.abs() > 0.5;
    if ah && dh {
        let mx = bend.map(|v| org.x + v * z).unwrap_or((a1.x + d1.x) * 0.5);
        let m = (vec2(mx, a1.y), vec2(mx, d1.y), true);
        (vec![a, a1, m.0, m.1, d1, d], Some(m))
    } else if !ah && !dh {
        let my = bend.map(|v| org.y + v * z).unwrap_or((a1.y + d1.y) * 0.5);
        let m = (vec2(a1.x, my), vec2(d1.x, my), false);
        (vec![a, a1, m.0, m.1, d1, d], Some(m))
    } else if ah {
        (vec![a, a1, vec2(d1.x, a1.y), d1, d], None)
    } else {
        (vec![a, a1, vec2(a1.x, d1.y), d1, d], None)
    }
}

/// Replace the corners of a polyline with short arcs.
fn round_corners(p: &[Vec2], r: f32) -> Vec<Vec2> {
    if p.len() < 3 {
        return p.to_vec();
    }
    let mut o = vec![p[0]];
    for i in 1..p.len() - 1 {
        let (pa, pb, pc) = (p[i - 1], p[i], p[i + 1]);
        let l1 = (pb.x - pa.x).hypot(pb.y - pa.y);
        let l2 = (pc.x - pb.x).hypot(pc.y - pb.y);
        let rr = fmin(r, fmin(l1, l2) * 0.5);
        if rr < 1.0 {
            o.push(pb);
            continue;
        }
        let q0 = vec2(
            pb.x + (pa.x - pb.x) / l1 * rr,
            pb.y + (pa.y - pb.y) / l1 * rr,
        );
        let q1 = vec2(
            pb.x + (pc.x - pb.x) / l2 * rr,
            pb.y + (pc.y - pb.y) / l2 * rr,
        );
        for k in 0..=4 {
            let t = k as f32 / 4.0;
            let u = 1.0 - t;
            o.push(vec2(
                u * u * q0.x + 2.0 * u * t * pb.x + t * t * q1.x,
                u * u * q0.y + 2.0 * u * t * pb.y + t * t * q1.y,
            ));
        }
    }
    o.push(p[p.len() - 1]);
    o
}

fn path_len(p: &[Vec2]) -> f32 {
    let mut l = 0.0;
    for k in 1..p.len() {
        l += (p[k].x - p[k - 1].x).hypot(p[k].y - p[k - 1].y);
    }
    l
}

/// Point and unit tangent at arc length `s`.
fn path_at(p: &[Vec2], s: f32) -> (Vec2, Vec2) {
    let mut acc = 0.0;
    let mut last_t = vec2(1.0, 0.0);
    for k in 1..p.len() {
        let dx = p[k].x - p[k - 1].x;
        let dy = p[k].y - p[k - 1].y;
        let l = dx.hypot(dy);
        if l < 1e-4 {
            continue;
        }
        last_t = vec2(dx / l, dy / l);
        if s <= acc + l {
            let t = fmax(0.0, s - acc);
            return (
                vec2(p[k - 1].x + last_t.x * t, p[k - 1].y + last_t.y * t),
                last_t,
            );
        }
        acc += l;
    }
    (p.last().copied().unwrap_or_default(), last_t)
}

/// The part of the path between arc lengths s0 and s1.
fn path_sub(p: &[Vec2], s0: f32, s1: f32) -> Vec<Vec2> {
    let mut o = vec![path_at(p, s0).0];
    let mut acc = 0.0;
    for k in 1..p.len() {
        acc += (p[k].x - p[k - 1].x).hypot(p[k].y - p[k - 1].y);
        if acc > s0 && acc < s1 {
            o.push(p[k]);
        }
    }
    o.push(path_at(p, s1).0);
    o
}

/// The path between arc lengths s0 and s1 drawn dashed (`dash` on, `gap` off), in one walk along it.
#[allow(clippy::too_many_arguments)]
/// Segments outside `view` (the editor) are skipped.
fn dashed_path(
    ui: &mut Ctx,
    p: &[Vec2],
    s0: f32,
    s1: f32,
    dash: f32,
    gap: f32,
    thick: f32,
    col: Color,
    view: Rect,
) {
    let period = dash + gap;
    let mut acc = 0.0f32;
    for k in 1..p.len() {
        let (a, b) = (p[k - 1], p[k]);
        let len = (b.x - a.x).hypot(b.y - a.y);
        let (lo, hi) = (fmax(acc, s0), fmin(acc + len, s1));
        let m = thick + 2.0;
        let out = fmax(a.x, b.x) < view.x - m
            || fmin(a.x, b.x) > view.x + view.w + m
            || fmax(a.y, b.y) < view.y - m
            || fmin(a.y, b.y) > view.y + view.h + m;
        if len > 0.0 && hi > lo && !out {
            // the dashes' "on" parts that fall on this segment
            let mut t = lo;
            while t < hi {
                let start = s0 + ((t - s0) / period).floor() * period; // this dash's start
                let on_end = start + dash;
                if t < on_end {
                    let e = fmin(hi, on_end);
                    let at = |d: f32| {
                        let f = (d - acc) / len;
                        vec2(a.x + (b.x - a.x) * f, a.y + (b.y - a.y) * f)
                    };
                    ui.draw_line(at(t), at(e), thick, col);
                }
                let next = start + period;
                t = if t < on_end {
                    fmin(on_end, hi).max(t + 1e-3)
                } else {
                    next.max(t + 1e-3)
                };
            }
        }
        acc += len;
        if acc >= s1 {
            break;
        }
    }
}

/// Arc length of the point on the path closest to m.
fn path_project(p: &[Vec2], m: Vec2) -> f32 {
    let (mut best, mut bs, mut acc) = (1e30f32, 0.0, 0.0);
    for k in 1..p.len() {
        let (a, b) = (p[k - 1], p[k]);
        let (vx, vy) = (b.x - a.x, b.y - a.y);
        let l2 = vx * vx + vy * vy;
        let t = if l2 > 0.0 {
            clampf(((m.x - a.x) * vx + (m.y - a.y) * vy) / l2, 0.0, 1.0)
        } else {
            0.0
        };
        let (ex, ey) = (a.x + vx * t - m.x, a.y + vy * t - m.y);
        let dd = ex * ex + ey * ey;
        if dd < best {
            best = dd;
            bs = acc + l2.sqrt() * t;
        }
        acc += l2.sqrt();
    }
    bs
}

fn path_dist(p: &[Vec2], m: Vec2) -> f32 {
    let mut best = 1e30f32;
    for k in 1..p.len() {
        best = fmin(best, seg_dist(m, p[k - 1], p[k]));
    }
    best
}

struct NeGeom {
    pts: Vec<Vec2>,
    /// Step links: the middle segment (start, end, runs vertically)
    mid: NeMid,
}

/// The one path function: paint, hit test and drags all use it.
fn ne_link_geom(b: &NeBuild, l: &NeLink, pa: &NePin, pd: &NePin) -> NeGeom {
    let a = b.screen(pa.x, pa.y);
    let d = b.screen(pd.x, pd.y);
    let (na, nd) = (vec2(pa.nx, pa.ny), vec2(pd.nx, pd.ny));
    // aligned ends: one straight segment, whatever the shape
    let av = pa.ny.abs() > 0.5 && pd.ny.abs() > 0.5 && (pa.x - pd.x).abs() < 0.5;
    let ah = pa.nx.abs() > 0.5 && pd.nx.abs() > 0.5 && (pa.y - pd.y).abs() < 0.5;
    if av || ah {
        return NeGeom {
            pts: vec![a, d],
            mid: None,
        };
    }
    if l.shape == LinkShape::Step {
        let (pts, mid) = ne_step(a, na, d, nd, l.bend, vec2(b.ox, b.oy), b.z);
        return NeGeom {
            pts: round_corners(&pts, 8.0 * b.z),
            mid,
        };
    }
    let mut buf = [Vec2::default(); 96];
    let n = ne_curve(a, na, d, nd, b.z, &mut buf, 96);
    NeGeom {
        pts: buf[..n].to_vec(),
        mid: None,
    }
}

/// The label pill on a link: its rect and the text size.
fn ne_label_rect(ui: &mut Ctx, z: f32, l: &NeLink, pts: &[Vec2]) -> Option<(Rect, f32)> {
    if l.label.is_empty() {
        return None;
    }
    let ls = ui.fsz(ui.theme.text_sm) * z;
    if ls < 5.0 {
        return None;
    }
    let tw = ui.text_width(FONT_BODY, ls, &l.label, false);
    let lfh = ui.font_line_height(FONT_BODY, ls);
    let (w, h) = (tw + 14.0 * z, lfh + 6.0 * z);
    let t = if l.label_t > 0.0 { l.label_t } else { 0.5 };
    let (p, _) = path_at(pts, t * path_len(pts));
    Some((rect(p.x - w * 0.5, p.y - h * 0.5, w, h), ls))
}

/// Dashed outline of a rounded rect.
fn dashed_rrect(ui: &mut Ctx, r: Rect, rad: f32, thick: f32, col: Color) {
    let rad = fmin(rad, fmin(r.w, r.h) * 0.5);
    let pi = std::f32::consts::PI;
    let mut p: Vec<Vec2> = Vec::new();
    let cs = [
        (r.x + rad, r.y + rad, pi),
        (r.x + r.w - rad, r.y + rad, 1.5 * pi),
        (r.x + r.w - rad, r.y + r.h - rad, 0.0),
        (r.x + rad, r.y + r.h - rad, 0.5 * pi),
    ];
    for (cx, cy, a0) in cs {
        for k in 0..=4 {
            let a = a0 + k as f32 * pi * 0.5 / 4.0;
            p.push(vec2(cx + rad * a.cos(), cy + rad * a.sin()));
        }
    }
    p.push(p[0]);
    let total = path_len(&p);
    let (dash, gap) = (5.0, 4.0);
    let mut s = 0.0;
    while s < total {
        let sub = path_sub(&p, s, fmin(s + dash, total));
        ui.draw_polyline(&sub, thick, col, false);
        s += dash + gap;
    }
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let vx = b.x - a.x;
    let vy = b.y - a.y;
    let wx = p.x - a.x;
    let wy = p.y - a.y;
    let l2 = vx * vx + vy * vy;
    let t = if l2 > 0.0 {
        clampf((wx * vx + wy * vy) / l2, 0.0, 1.0)
    } else {
        0.0
    };
    let ex = a.x + vx * t - p.x;
    let ey = a.y + vy * t - p.y;
    (ex * ex + ey * ey).sqrt()
}

impl NeBuild {
    fn stm(&self) -> &'static mut NeState {
        unsafe { &mut *self.st }
    }
    fn screen(&self, x: f32, y: f32) -> Vec2 {
        vec2(self.ox + x * self.z, self.oy + y * self.z)
    }
}

fn compatible(st: &NeState, p: &NePin) -> bool {
    if p.blocked || p.kind == st.wire_kind || p.node == st.wire_node {
        return false;
    }
    st.wire_type <= 0 || p.ty <= 0 || p.ty == st.wire_type
}

fn select_only(st: &mut NeState, node: i32) {
    st.sel.clear();
    st.sel.push(node);
    st.link_selected = false;
}

// ---------------------------------------------------------------------------
// Painting
// ---------------------------------------------------------------------------

fn draw_wire(ui: &mut Ctx, a: Vec2, na: Vec2, d: Vec2, nd: Vec2, z: f32, thick: f32, c: Color) {
    let mut pts = [Vec2::default(); 96];
    let n = ne_curve(a, na, d, nd, z, &mut pts, 96);
    ui.draw_polyline(&pts[..n], thick, c, false);
}

fn wire_thickness(z: f32) -> f32 {
    clampf(1.75 * z, 1.1, 3.0)
}

fn paint_ne_canvas(ui: &mut Ctx, k: usize, brc: &Rc<RefCell<NeBuild>>) {
    let b = brc.borrow();
    let st = &*b.stm();
    let r = ui.nodes[k].rect;
    // the wheel goes to the editor while the pointer is over its visible part
    {
        let clip = *ui.dl.clip_stack.last().unwrap();
        let s = ui.scale;
        let cp = rect(clip.x / s, clip.y / s, clip.w / s, clip.h / s);
        let sid = ne_scroll_id(b.id);
        let ss = ui.st::<ScrollState>(sid);
        ss.view_w = r.w;
        ss.view_h = r.h;
        ss.content_w = r.w + 1e6;
        ss.content_h = r.h + 1e6;
        ui.paint_add_hit(sid, rect_intersect(r, cp), NF_SCROLL_X | NF_SCROLL_Y);
    }
    let z = b.z;
    ui.push_clip(rect_inset(r, 1.0)); // the node's own clip starts after this paint
    if b.grid {
        let mut step = (if b.snap > 0.0 { b.snap } else { NE_GRID }) * z;
        while step < 14.0 {
            step *= 2.0;
        }
        let bs = ui.c(Token::BorderStrong);
        let dot = alpha(
            bs,
            if ui.mode == ThemeMode::Dark {
                0.62
            } else {
                0.78
            },
        );
        let x0 = b.ox + ((r.x - b.ox) / step).ceil() * step;
        let y0 = b.oy + ((r.y - b.oy) / step).ceil() * step;
        let d = clampf(1.3 + 0.5 * z, 1.7, 2.4);
        let mut y = y0;
        while y < r.y + r.h {
            let mut x = x0;
            while x < r.x + r.w {
                ui.draw_rect(rect(x - d * 0.5, y - d * 0.5, d, d), corners(d * 0.5), dot);
                x += step;
            }
            y += step;
        }
    }
    // links, under the nodes
    let th = wire_thickness(z);
    b.stm().paths.clear();
    for l in b.links.iter() {
        if st.mode == NE_WIRE && st.wire_detached && l.id == st.wire_link {
            continue;
        }
        let (Some(pa), Some(pd)) = (find_pin(&b.pins, l.from), find_pin(&b.pins, l.to)) else {
            continue;
        };
        let g = ne_link_geom(&b, l, &pa, &pd);
        b.stm().paths.push((l.id, g.pts.clone()));
        let sel = st.link_selected && st.sel_link == l.id;
        let base = if pa.tone != Tone::Neutral {
            ui.tone_color(pa.tone)
        } else {
            type_color(ui, pa.ty)
        };
        let joins = |n: i32| has(&st.sel, n) || st.hot == Some(n);
        let lit = !b.quiet || joins(pa.node) || joins(pd.node);
        let c = if sel {
            ne_accent(ui)
        } else {
            alpha(base, if lit { 0.85 } else { 0.1 })
        };
        let thick = if sel { th + 0.5 } else { th };
        let total = path_len(&g.pts);
        let off = fmax(2.5, NE_PIN_R * z) + 1.5;
        let (al, aw, dr) = (fmax(6.0, 9.0 * z), fmax(3.0, 4.5 * z), fmax(2.5, 3.4 * z));
        let (mut s0, mut s1) = (0.0f32, total);
        let room = total > 2.0 * (off + al) + 4.0;
        let mut marks: Vec<(Vec2, Vec2, LinkEnd)> = Vec::new();
        for (is_start, kind) in [(true, l.start), (false, l.end)] {
            if kind == LinkEnd::None || !room {
                continue;
            }
            if kind == LinkEnd::Arrow {
                let s_tip = if is_start { off } else { total - off };
                let (tip, tan) = path_at(&g.pts, s_tip);
                let f = if is_start { vec2(-tan.x, -tan.y) } else { tan };
                marks.push((tip, f, kind));
                if is_start {
                    s0 = off + al - 0.5;
                } else {
                    s1 = total - off - al + 0.5;
                }
            } else {
                let s_c = if is_start { off + dr } else { total - off - dr };
                marks.push((path_at(&g.pts, s_c).0, vec2(0.0, 0.0), kind));
                if is_start {
                    s0 = s_c;
                } else {
                    s1 = s_c;
                }
            }
        }
        if s1 > s0 && l.dashed {
            dashed_path(
                ui,
                &g.pts,
                s0,
                s1,
                fmax(4.0, 7.0 * z),
                fmax(3.0, 5.0 * z),
                thick,
                c,
                r,
            );
        } else if s1 > s0 {
            let sub = path_sub(&g.pts, s0, s1);
            ui.draw_polyline(&sub, thick, c, false);
        }
        for (p, f, kind) in marks {
            if kind == LinkEnd::Arrow {
                let base_p = vec2(p.x - f.x * al, p.y - f.y * al);
                let pp = vec2(-f.y, f.x);
                ui.draw_polygon(
                    &[
                        p,
                        vec2(base_p.x + pp.x * aw, base_p.y + pp.y * aw),
                        vec2(base_p.x - pp.x * aw, base_p.y - pp.y * aw),
                    ],
                    c,
                );
            } else {
                ui.draw_circle(p, dr, c);
            }
        }
        if let Some((lr, ls)) = ne_label_rect(ui, z, l, &g.pts) {
            let (sf, bd) = (ui.c(Token::Surface), ui.c(Token::Border));
            ui.draw_rect_border(
                lr,
                corners(lr.h * 0.5),
                sf,
                if sel { ne_accent(ui) } else { bd },
                1.0,
            );
            let lfh = ui.font_line_height(FONT_BODY, ls);
            let fg = ui.c(Token::TextSecondary);
            ui.draw_text_ellipsis(
                FONT_BODY,
                ls,
                lr.x + 7.0 * z,
                lr.y + (lr.h - lfh) * 0.5,
                lr.w - 14.0 * z + 1.0,
                fg,
                &l.label,
                false,
            );
        }
        if sel {
            if let Some((m0, m1, _)) = g.mid {
                let hp = vec2((m0.x + m1.x) * 0.5, (m0.y + m1.y) * 0.5);
                let (sf, ac) = (ui.c(Token::Surface), ne_accent(ui));
                let hr = fmax(3.5, 4.5 * z);
                ui.draw_circle(hp, hr + 1.5, sf);
                ui.draw_circle(hp, hr, ac);
            }
        }
    }
    ui.pop_clip();
}

/// Over the nodes: the wire being dragged, the marquee and the minimap.
fn paint_ne_overlay(ui: &mut Ctx, _k: usize, brc: &Rc<RefCell<NeBuild>>) {
    let b = brc.borrow();
    let st = b.stm();
    let z = b.z;
    let r = ui.nodes[b.editor_node as usize].rect;
    let acc = ne_accent(ui);
    if st.mode == NE_WIRE {
        if let Some(src) = find_pin(&b.pins, st.wire_pin) {
            let a = b.screen(src.x, src.y);
            let na = vec2(src.nx, src.ny);
            let mut m = vec2(ui.mx, ui.my);
            let mut nm = vec2(-na.x, -na.y);
            let tp = if st.has_target {
                find_pin(&b.pins, st.target_pin)
            } else {
                None
            };
            if let Some(tp) = tp {
                m = b.screen(tp.x, tp.y);
                nm = vec2(tp.nx, tp.ny);
            }
            if src.kind == NE_OUT {
                draw_wire(ui, a, na, m, nm, z, wire_thickness(z), acc);
            } else {
                draw_wire(ui, m, nm, a, na, z, wire_thickness(z), acc);
            }
            if tp.is_none() {
                ui.draw_circle(m, fmax(2.5, 3.0 * z), acc);
            }
        }
    }
    if st.mode == NE_MARQUEE {
        let x0 = fmin(st.mq_x0, st.mq_x1);
        let y0 = fmin(st.mq_y0, st.mq_y1);
        let x1 = fmax(st.mq_x0, st.mq_x1);
        let y1 = fmax(st.mq_y0, st.mq_y1);
        let p0 = b.screen(x0, y0);
        let p1 = b.screen(x1, y1);
        let mr = rect(p0.x, p0.y, p1.x - p0.x, p1.y - p0.y);
        let neutral = ui.accent == Accent::Neutral;
        let fg = ui.c(Token::Foreground);
        let fill = if neutral {
            alpha(fg, 0.04)
        } else {
            ui.c(Token::AccentSubtle)
        };
        ui.draw_rect_border(mr, corners(2.0), fill, alpha(acc, 0.55), 1.0);
    }
    if b.bg_focus {
        let rad = ui.theme.radius_panel;
        let fr = ui.c(Token::FocusRing);
        ui.draw_rect_border(
            rect_inset(r, 1.0),
            corners(rad - 1.0),
            rgba(0, 0, 0, 0),
            fr,
            2.0,
        );
    }
    st.mm_valid = false;
    if b.minimap && !b.nodes.is_empty() {
        // full size on a roomy canvas; on a narrow one (a phone) it shrinks to
        // a corner instead of covering the graph
        let k = clampf(r.w * 0.28 / 168.0, 0.5, 1.0);
        let mw = 168.0 * k;
        let mh = 108.0 * k;
        let m = 12.0;
        let mm = rect(r.x + r.w - mw - m, r.y + r.h - mh - m, mw, mh);
        if mm.x > r.x + m && mm.y > r.y + m {
            // bounds of the nodes and the view, in canvas units
            let (mut bx0, mut by0, mut bx1, mut by1) = (1e9f32, 1e9f32, -1e9f32, -1e9f32);
            for nd in b.nodes.iter() {
                bx0 = fmin(bx0, nd.x);
                by0 = fmin(by0, nd.y);
                bx1 = fmax(bx1, nd.x + nd.w);
                by1 = fmax(by1, nd.y + nd.h);
            }
            let vx0 = (r.x - b.ox) / z;
            let vy0 = (r.y - b.oy) / z;
            let vx1 = vx0 + r.w / z;
            let vy1 = vy0 + r.h / z;
            bx0 = fmin(bx0, vx0);
            by0 = fmin(by0, vy0);
            bx1 = fmax(bx1, vx1);
            by1 = fmax(by1, vy1);
            let pad = 8.0;
            let s = fmin(
                (mw - 2.0 * pad) / fmax(1.0, bx1 - bx0),
                (mh - 2.0 * pad) / fmax(1.0, by1 - by0),
            );
            let offx = mm.x + pad + ((mw - 2.0 * pad) - (bx1 - bx0) * s) * 0.5;
            let offy = mm.y + pad + ((mh - 2.0 * pad) - (by1 - by0) * s) * 0.5;
            st.mm_valid = true;
            st.mm_rect = mm;
            st.mm_s = s;
            st.mm_x = offx;
            st.mm_y = offy;
            st.mm_bx = bx0;
            st.mm_by = by0;
            let bg = ui.c(Token::Surface);
            let rad = fmax(6.0, ui.theme.radius_panel - 6.0);
            let bd = ui.c(Token::Border);
            ui.draw_rect_border(mm, corners(rad), bg, bd, 1.0);
            ui.push_clip(rect_inset(mm, 1.0));
            for nd in b.nodes.iter() {
                let q = rect(
                    offx + (nd.x - bx0) * s,
                    offy + (nd.y - by0) * s,
                    fmax(2.0, nd.w * s),
                    fmax(2.0, nd.h * s),
                );
                let sel = has(&st.sel, nd.id);
                let (bo, bst) = (ui.c(Token::Border), ui.c(Token::BorderStrong));
                ui.draw_rect(
                    q,
                    corners(1.5),
                    if sel {
                        alpha(acc, 0.7)
                    } else {
                        mix(bo, bst, 0.35)
                    },
                );
            }
            let vr = rect(
                offx + (vx0 - bx0) * s,
                offy + (vy0 - by0) * s,
                (vx1 - vx0) * s,
                (vy1 - vy0) * s,
            );
            let fg = ui.c(Token::Foreground);
            ui.draw_rect_border(vr, corners(2.0), alpha(fg, 0.025), alpha(fg, 0.3), 1.0);
            ui.pop_clip();
        }
    }
}

fn draw_pin(ui: &mut Ctx, b: &NeBuild, row: &NeRow, c: Vec2, card_bg: Color, vis: f32) {
    let st = &*b.stm();
    let z = b.z;
    let pr = fmax(2.5, NE_PIN_R * z) * (1.0 + 0.22 * row.hover);
    let tc = if row.tone != Tone::Neutral {
        ui.tone_color(row.tone)
    } else {
        type_color(ui, row.ty)
    };
    let tc = alpha(tc, vis);
    let card_bg = alpha(card_bg, vis);
    let acc = ne_accent(ui);
    let wiring = st.mode == NE_WIRE;
    let p = find_pin(&b.pins, row.pin);
    let compat = wiring && p.is_some_and(|p| compatible(st, &p));
    let target = wiring && st.has_target && st.target_pin == row.pin;
    let source = wiring && st.wire_pin == row.pin;
    if compat && !target {
        // a quiet ring says "this one fits"
        ui.draw_rect_border(
            rect(
                c.x - pr - 3.0,
                c.y - pr - 3.0,
                (pr + 3.0) * 2.0,
                (pr + 3.0) * 2.0,
            ),
            corners(pr + 3.0),
            rgba(0, 0, 0, 0),
            alpha(acc, 0.45),
            1.0,
        );
    }
    if target {
        let tr = pr * 1.3;
        ui.draw_circle(c, tr + 2.5, alpha(acc, 0.18));
        ui.draw_circle(c, tr, acc);
        return;
    }
    let filled = row.connected || source;
    let bw = fmax(1.0, 1.5 * z);
    let pr_r = rect(c.x - pr, c.y - pr, pr * 2.0, pr * 2.0);
    if filled {
        ui.draw_rect_border(
            pr_r,
            corners(pr),
            if source { acc } else { tc },
            card_bg,
            fmin(bw, 1.25),
        );
    } else {
        ui.draw_rect_border(pr_r, corners(pr), card_bg, tc, bw);
    }
}

fn paint_ne_card(ui: &mut Ctx, k: usize, cpr: &Rc<RefCell<NeCard>>) {
    let cp = cpr.borrow();
    let b = cp.b.borrow();
    let z = b.z;
    let r = ui.nodes[k].rect;
    let rad = ui.theme.radius_control * z;
    let rc = corners(rad);
    let dark = ui.mode == ThemeMode::Dark;
    let bg = if dark {
        ui.c(Token::SurfaceRaised)
    } else {
        ui.c(Token::Surface)
    };
    let acc = ne_accent(ui);
    if cp.lift > 0.01 {
        ui.draw_elevation(r, rc, Elevation::Floating, cp.lift);
    }
    let (bo, bst) = (ui.c(Token::Border), ui.c(Token::BorderStrong));
    let status = if cp.status != Tone::Neutral {
        Some(ui.tone_color(cp.status))
    } else {
        None
    };
    let edge = match status {
        Some(sc) if cp.selected => sc,
        Some(sc) => mix(mix(bo, bst, cp.hover * 0.7), sc, 0.75),
        None if cp.selected => acc,
        None => mix(bo, bst, cp.hover * 0.7),
    };
    if cp.selected {
        // a soft outer ring so the selection reads at a glance
        let ring = alpha(status.unwrap_or(acc), if dark { 0.34 } else { 0.28 });
        ui.draw_rect_border(
            rect_inset(r, -2.0),
            corners(rad + 2.0),
            rgba(0, 0, 0, 0),
            ring,
            2.0,
        );
    }
    if cp.dashed {
        ui.draw_rect(r, rc, bg);
        dashed_rrect(ui, rect_inset(r, 0.5), rad, 1.0, edge);
    } else {
        ui.draw_rect_border(r, rc, bg, edge, 1.0);
    }
    if dark {
        ui.draw_top_light(r, rc, 0.045);
    }
    // title
    let head = NE_HEAD * z;
    let ts = ui.fsz(ui.theme.text_body) * z;
    let mut x = r.x + 12.0 * z;
    if let Some(icon) = cp.icon.as_deref() {
        let is = 14.0 * z;
        if is >= 4.0 {
            let c = status.unwrap_or_else(|| ui.c(Token::TextSecondary));
            ui.draw_icon(icon, rect(x, r.y, is, head), is, c);
        }
        x += is + 7.0 * z;
    }
    let mut right = r.x + r.w - 12.0 * z;
    if let Some(icon) = cp.status_icon.as_deref() {
        let is = 14.0 * z;
        if is >= 4.0 {
            let c = status.unwrap_or_else(|| ui.c(Token::TextSecondary));
            ui.draw_icon(icon, rect(right - is, r.y, is, head), is, c);
        }
        right -= is + 7.0 * z;
    }
    if ts >= 3.0 {
        let fh = ui.font_line_height(FONT_MEDIUM, ts);
        let fg = ui.c(Token::Foreground);
        ui.draw_text_ellipsis(
            FONT_MEDIUM,
            ts,
            x,
            r.y + (head - fh) * 0.5,
            right - x,
            fg,
            &cp.title,
            false,
        );
    }
    let hair = 1.0;
    let bd = ui.c(Token::Border);
    ui.draw_rect(
        rect(r.x + 1.0, r.y + head, r.w - 2.0, hair),
        corners(0.0),
        bd,
    );
    // rows
    let ls = ui.fsz(ui.theme.text_sm) * z;
    let lfh = ui.font_line_height(FONT_BODY, ls);
    let inset = NE_INSET * z;
    for i in 0..cp.row_n {
        let row = &b.rows[cp.row_first + i];
        if row.kind == NE_CONTENT {
            continue;
        }
        let cy = r.y + (row.y + row.h * 0.5) * z;
        let vis = if row.edge > 0 && cp.pins_fade {
            cp.pin_vis
        } else {
            1.0
        };
        if row.edge == 0 && ls >= 3.0 && !row.label.is_empty() {
            let lc = ui.c(Token::TextSecondary);
            let maxw = r.w - 2.0 * inset;
            if !row.right {
                ui.draw_text_ellipsis(
                    FONT_BODY,
                    ls,
                    r.x + inset,
                    cy - lfh * 0.5,
                    maxw,
                    lc,
                    &row.label,
                    false,
                );
            } else {
                let w = fmin(maxw, ui.text_width(FONT_BODY, ls, &row.label, false));
                ui.draw_text_ellipsis(
                    FONT_BODY,
                    ls,
                    r.x + r.w - inset - w,
                    cy - lfh * 0.5,
                    maxw,
                    lc,
                    &row.label,
                    false,
                );
            }
        }
        let pc = if row.edge > 0 {
            vec2(r.x + row.ex * z, r.y + row.ey * z)
        } else {
            vec2(if row.right { r.x + r.w } else { r.x }, cy)
        };
        if vis > 0.01 {
            draw_pin(ui, &b, row, pc, bg, vis);
        }
    }
    if cp.resize {
        let hs = fmax(6.0, 7.0 * z);
        let sf = ui.c(Token::Surface);
        for (cx, cy) in [
            (r.x, r.y),
            (r.x + r.w, r.y),
            (r.x, r.y + r.h),
            (r.x + r.w, r.y + r.h),
        ] {
            ui.draw_rect_border(
                rect(cx - hs * 0.5, cy - hs * 0.5, hs, hs),
                corners(2.0),
                sf,
                acc,
                1.5,
            );
        }
    }
    if cp.focus > 0.01 {
        ui.draw_focus_ring(r, rc, cp.focus);
    }
}

// ---------------------------------------------------------------------------
// Editor
// ---------------------------------------------------------------------------

fn delete_selection(st: &mut NeState, prev: &NeSet) {
    for i in 0..st.sel.len() {
        if find_node(&prev.nodes, st.sel[i]).is_some() {
            st.ev_del.push(st.sel[i]);
        }
    }
    for l in prev.links.iter() {
        let pa = find_pin(&prev.pins, l.from);
        let pd = find_pin(&prev.pins, l.to);
        let gone = pa.is_some_and(|p| has(&st.sel, p.node))
            || pd.is_some_and(|p| has(&st.sel, p.node))
            || (st.link_selected && st.sel_link == l.id);
        if gone {
            st.ev_rm.push(l.id);
        }
    }
    st.sel.clear();
    st.link_selected = false;
}

fn zoom_at(b: &mut NeBuild, view: &mut NodeView, nz: f32, sx: f32, sy: f32) {
    let nz = clampf(nz, b.min_zoom, b.max_zoom);
    let cx = (sx - b.ox) / b.z;
    let cy = (sy - b.oy) / b.z;
    view.x = sx - b.r.x - cx * nz;
    view.y = sy - b.r.y - cy * nz;
    view.zoom = nz;
    b.z = nz;
    b.ox = b.r.x + view.x;
    b.oy = b.r.y + view.y;
}

fn finish_wire(st: &mut NeState, prev: &NeSet) {
    let dx = st.last_x - st.press_x;
    let dy = st.last_y - st.press_y;
    if dx * dx + dy * dy < NE_DRAG * NE_DRAG {
        return; // a click on a pin changes nothing
    }
    let tgt = if st.has_target {
        find_pin(&prev.pins, st.target_pin)
    } else {
        None
    };
    if st.wire_detached && tgt.is_some_and(|t| t.pin == st.wire_orig) {
        return; // put back where it was
    }
    if st.wire_detached {
        st.ev_rm.push(st.wire_link);
    }
    let Some(tgt) = tgt else { return };
    let out = if st.wire_kind == NE_OUT {
        st.wire_pin
    } else {
        tgt.pin
    };
    let inp = if st.wire_kind == NE_OUT {
        tgt.pin
    } else {
        st.wire_pin
    };
    let mut dup = false;
    for l in prev.links.iter() {
        if st.wire_detached && l.id == st.wire_link {
            continue;
        }
        if l.to == inp && l.from == out {
            dup = true;
        } else if l.to == inp && !has(&st.ev_rm, l.id) {
            st.ev_rm.push(l.id); // an input takes one link
        }
    }
    if !dup {
        st.ev_new.push(out);
        st.ev_new.push(inp);
    }
}

impl Ctx {
    fn ne_registry(&mut self) -> &'static mut NeReg {
        self.st::<NeReg>(hash_str("grail.node_editor", 0x4E0D))
    }

    fn ne_cur(&mut self) -> Option<Rc<RefCell<NeBuild>>> {
        let frame = self.frame;
        let reg = self.ne_registry();
        if let Some(c) = &reg.cur {
            if c.borrow().frame != frame {
                reg.cur = None;
            }
        }
        reg.cur.clone()
    }

    /// Ids of the nodes currently selected in the editor `editor_id_str` (the id passed to
    /// `node_editor_begin`).
    pub fn node_selected_ids(&mut self, editor_id_str: &str) -> Vec<i32> {
        let id = self.make_id(if editor_id_str.is_empty() {
            "node-editor"
        } else {
            editor_id_str
        });
        self.st::<NeState>(id).sel.clone()
    }

    /// Select exactly one node, or clear the selection with `None`.
    pub fn node_select(&mut self, editor_id_str: &str, node_id: Option<i32>) {
        let id = self.make_id(if editor_id_str.is_empty() {
            "node-editor"
        } else {
            editor_id_str
        });
        let st = self.st::<NeState>(id);
        match node_id {
            Some(n) => select_only(st, n),
            None => {
                st.sel.clear();
                st.link_selected = false;
            }
        }
    }

    /// Select exactly these nodes (an empty slice clears the selection).
    pub fn node_select_ids(&mut self, editor_id_str: &str, node_ids: &[i32]) {
        let id = self.make_id(if editor_id_str.is_empty() {
            "node-editor"
        } else {
            editor_id_str
        });
        let st = self.st::<NeState>(id);
        st.sel.clear();
        st.sel.extend_from_slice(node_ids);
        st.link_selected = false;
    }

    /// True while the editor `editor_id_str` or one of its cards has keyboard focus and no text
    /// field is being edited: the moment to act on shortcuts such as copy and paste.
    pub fn node_editor_focused(&mut self, editor_id_str: &str) -> bool {
        let id = self.make_id(if editor_id_str.is_empty() {
            "node-editor"
        } else {
            editor_id_str
        });
        if self.edit_prev {
            return false;
        }
        if self.focus == id {
            return true;
        }
        let st = self.st::<NeState>(id);
        let nodes: Vec<i32> = st.set[0]
            .nodes
            .iter()
            .chain(st.set[1].nodes.iter())
            .map(|n| n.id)
            .collect();
        nodes.into_iter().any(|n| self.focus == ne_card_id(id, n))
    }

    /// A canvas of nodes that pans (middle button, or Space and drag) and zooms (wheel),
    /// joined by curved links. You own the nodes, pins and links; the editor moves the
    /// node positions you pass and reports what the user did (see `node_link_created`,
    /// `node_link_removed`, `node_deleted`). Build the nodes between begin and end.
    pub fn node_editor_begin(
        &mut self,
        id_str: &str,
        view: &mut NodeView,
        o: NodeEditorOpts,
    ) -> bool {
        if self.ne_cur().is_some() {
            return false; // editors do not nest
        }
        let id = self.make_id(if id_str.is_empty() {
            "node-editor"
        } else {
            id_str
        });
        let frame = self.frame;
        let st = self.st::<NeState>(id);
        let min_zoom = if o.min_zoom > 0.0 { o.min_zoom } else { 0.25 };
        let max_zoom = if o.max_zoom > min_zoom {
            o.max_zoom
        } else {
            fmax(2.0, min_zoom)
        };
        let mut b = NeBuild {
            id,
            frame,
            st: st as *mut NeState,
            z: 0.0,
            min_zoom,
            max_zoom,
            r: Rect::default(),
            ox: 0.0,
            oy: 0.0,
            editor_node: 0,
            grid: !o.no_grid,
            minimap: o.minimap,
            snap: fmax(0.0, o.snap),
            link_hit: if o.link_hit > 0.0 { o.link_hit } else { 10.0 },
            quiet: o.quiet_links,
            edge: Vec::new(),
            handles: Vec::new(),
            has_rows: false,
            opt_h: 0.0,
            consumed: false,
            has_rect: false,
            bg_focus: false,
            inert: 0,
            inert_content: 0,
            in_node: false,
            node_id: 0,
            card_node: 0,
            row_first: 0,
            content_index: 0,
            card_id: 0,
            nx: 0.0,
            ny: 0.0,
            nw: 0.0,
            row_y: 0.0,
            card_sx: 0.0,
            card_sy: 0.0,
            card_paint: None,
            content_node: 0,
            c_sx: 0.0,
            c_sy: 0.0,
            saved_mx: 0.0,
            saved_my: 0.0,
            saved_pmx: 0.0,
            saved_pmy: 0.0,
            in_content: false,
            content_id: 0,
            cards: Vec::new(),
            pins: Vec::new(),
            links: Vec::new(),
            nodes: Vec::new(),
            rows: Vec::new(),
            prev: None,
        };
        let st: &'static mut NeState = b.stm();
        // swap the frame sets: the other one now holds last frame
        st.cur ^= 1;
        let cur_i = st.cur;
        st.set[cur_i].nodes.clear();
        st.set[cur_i].pins.clear();
        st.set[cur_i].links.clear();
        let prev: &NeSet = unsafe { &*(&st.set[cur_i ^ 1] as *const NeSet) };
        st.rows.clear();
        st.paths.clear();
        st.hot = None;
        st.ev_new.clear();
        st.ev_rm.clear();
        st.ev_del.clear();
        st.ev_new_read = 0;
        st.ev_rm_read = 0;
        st.ev_del_read = 0;
        st.move_dx = 0.0;
        st.move_dy = 0.0;
        if view.zoom <= 0.0 {
            view.zoom = 1.0;
        }
        view.zoom = clampf(view.zoom, b.min_zoom, b.max_zoom);
        b.has_rect = self.has_prev_rect(b.id);
        b.r = self.prev_rect(b.id);
        b.z = view.zoom;
        b.ox = b.r.x + view.x;
        b.oy = b.r.y + view.y;

        let bi = self.interact(b.id, IF_FOCUSABLE | IF_DRAG);
        let mmid = ne_minimap_id(b.id);
        let mi = self.interact(mmid, IF_DRAG | IF_KEEP_FOCUS);
        let mut hot_mine = self.hot == b.id || self.hot == mmid;
        let mut focus_mine = self.focus == b.id;
        for nd in prev.nodes.iter() {
            let cid = ne_card_id(b.id, nd.id);
            if self.hot == cid {
                hot_mine = true;
            }
            if self.focus == cid {
                focus_mine = true;
            }
        }
        let mut i = 0;
        while i < prev.pins.len() && !hot_mine {
            if self.hot == ne_pin_id(b.id, prev.pins[i].pin) {
                hot_mine = true;
            }
            i += 1;
        }
        let mx = self.mx;
        let my = self.my;

        // the wheel zooms around the pointer; a sideways scroll pans. Both follow the fingers as they
        // move: a touchpad's coast and inertia (smoothing made for lists) would go on zooming and
        // panning after the fingers stop, in uneven steps
        if b.has_rect
            && self.scroll_target == ne_scroll_id(b.id)
            && (self.scroll_dy != 0.0 || self.scroll_dx != 0.0)
        {
            let (dx, dy) = self.follow_scroll();
            if dy != 0.0 {
                let nz = b.z * 1.12f32.powf(dy);
                zoom_at(&mut b, view, nz, mx, my);
            }
            if dx != 0.0 {
                view.x += dx * 40.0;
                b.ox = b.r.x + view.x;
            }
        }

        // keyboard: Delete, F, Ctrl+A, Esc, arrows, + - 0
        if focus_mine && !self.edit_prev {
            let prim = (self.mods & MOD_PRIMARY) != 0;
            if self.key_pressed(Key::Delete) || self.key_pressed(Key::Backspace) {
                delete_selection(st, prev);
                self.kpressed[Key::Delete as usize] = 0;
                self.kpressed[Key::Backspace as usize] = 0;
            }
            if self.key_pressed(Key::F) && !prim {
                st.frame_all = true;
                self.kpressed[Key::F as usize] = 0;
            }
            if prim && self.key_pressed(Key::A) {
                st.sel.clear();
                for nd in prev.nodes.iter() {
                    st.sel.push(nd.id);
                }
                self.kpressed[Key::A as usize] = 0;
            }
            // Esc cancels a wire or a marquee, else drops the selection; with nothing to cancel it is left to the
            // host (a full-screen view closes on it)
            if self.key_pressed(Key::Escape) {
                let used = if st.mode == NE_WIRE || st.mode == NE_MARQUEE {
                    st.mode = NE_IDLE;
                    true
                } else if !st.sel.is_empty() || st.link_selected {
                    st.sel.clear();
                    st.link_selected = false;
                    true
                } else {
                    false
                };
                if used {
                    self.kpressed[Key::Escape as usize] = 0;
                }
            }
            if !st.sel.is_empty() {
                let step = if (self.mods & MOD_SHIFT) != 0 {
                    1.0
                } else if b.snap > 0.0 {
                    b.snap
                } else {
                    10.0
                };
                if self.key_pressed(Key::Left) {
                    st.move_dx -= step;
                    self.kpressed[Key::Left as usize] = 0;
                }
                if self.key_pressed(Key::Right) {
                    st.move_dx += step;
                    self.kpressed[Key::Right as usize] = 0;
                }
                if self.key_pressed(Key::Up) {
                    st.move_dy -= step;
                    self.kpressed[Key::Up as usize] = 0;
                }
                if self.key_pressed(Key::Down) {
                    st.move_dy += step;
                    self.kpressed[Key::Down as usize] = 0;
                }
            }
            let cx = b.r.x + b.r.w * 0.5;
            let cy = b.r.y + b.r.h * 0.5;
            if self.key_pressed(Key::Equal) {
                let nz = b.z * 1.25;
                zoom_at(&mut b, view, nz, cx, cy);
                self.kpressed[Key::Equal as usize] = 0;
            }
            if self.key_pressed(Key::Minus) {
                let nz = b.z / 1.25;
                zoom_at(&mut b, view, nz, cx, cy);
                self.kpressed[Key::Minus as usize] = 0;
            }
            if self.key_pressed(Key::Num0) {
                zoom_at(&mut b, view, 1.0, cx, cy);
                self.kpressed[Key::Num0 as usize] = 0;
            }
        }
        if st.frame_all && b.has_rect {
            st.frame_all = false;
            if !prev.nodes.is_empty() {
                let (mut bx0, mut by0, mut bx1, mut by1) = (1e9f32, 1e9f32, -1e9f32, -1e9f32);
                for nd in prev.nodes.iter() {
                    bx0 = fmin(bx0, nd.x);
                    by0 = fmin(by0, nd.y);
                    bx1 = fmax(bx1, nd.x + nd.w);
                    by1 = fmax(by1, nd.y + nd.h);
                }
                let m = 40.0;
                let mut nz = fmin(
                    (b.r.w - 2.0 * m) / fmax(1.0, bx1 - bx0),
                    (b.r.h - 2.0 * m) / fmax(1.0, by1 - by0),
                );
                nz = clampf(fmin(nz, 1.0), b.min_zoom, b.max_zoom);
                view.zoom = nz;
                b.z = nz;
                view.x = b.r.w * 0.5 - (bx0 + bx1) * 0.5 * nz;
                view.y = b.r.h * 0.5 - (by0 + by1) * 0.5 * nz;
                b.ox = b.r.x + view.x;
                b.oy = b.r.y + view.y;
            }
        }

        // pan: the middle button, or Space and drag, anywhere over the canvas
        let over = b.has_rect
            && rect_contains(b.r, mx, my)
            && self.hot_layer == self.current_layer
            && (hot_mine || self.hot != 0);
        if over
            && st.mode == NE_IDLE
            && !self.edit_prev
            && (self.mpressed[2] || (self.mpressed[0] && self.kdown[Key::Space as usize]))
        {
            st.mode = NE_PAN;
            st.last_x = mx;
            st.last_y = my;
            b.consumed = true;
        }
        match st.mode {
            NE_PAN => {
                if !self.mdown[2] && !self.mdown[0] {
                    st.mode = NE_IDLE;
                } else {
                    view.x += mx - st.last_x;
                    view.y += my - st.last_y;
                    b.ox = b.r.x + view.x;
                    b.oy = b.r.y + view.y;
                    st.last_x = mx;
                    st.last_y = my;
                    self.active = b.id;
                    self.set_cursor(Cursor::Move);
                }
            }
            NE_PEND_DRAG | NE_DRAG_MODE => {
                if st.mode == NE_PEND_DRAG && self.mdown[0] {
                    let dx = mx - st.press_x;
                    let dy = my - st.press_y;
                    if dx * dx + dy * dy > NE_DRAG * NE_DRAG {
                        st.mode = NE_DRAG_MODE;
                    }
                }
                if st.mode == NE_DRAG_MODE {
                    let ddx = (mx - st.last_x) / b.z;
                    let ddy = (my - st.last_y) / b.z;
                    if b.snap > 0.0 {
                        // anchor on the pressed node so a multi-selection keeps its offsets
                        st.drag_raw_x += ddx;
                        st.drag_raw_y += ddy;
                        let tx =
                            ((st.drag_sx + st.drag_raw_x) / b.snap).round() * b.snap - st.drag_sx;
                        let ty =
                            ((st.drag_sy + st.drag_raw_y) / b.snap).round() * b.snap - st.drag_sy;
                        st.move_dx += tx - st.drag_ap_x;
                        st.move_dy += ty - st.drag_ap_y;
                        st.drag_ap_x = tx;
                        st.drag_ap_y = ty;
                    } else {
                        st.move_dx += ddx;
                        st.move_dy += ddy;
                    }
                    self.set_cursor(Cursor::Move);
                    self.animating = true;
                }
                st.last_x = mx;
                st.last_y = my;
                if !self.mdown[0] {
                    // a plain click on one of several selected nodes selects just that one
                    if st.mode == NE_PEND_DRAG && !st.press_mod && st.press_was_sel {
                        select_only(st, st.press_node);
                    }
                    st.mode = NE_IDLE;
                }
            }
            NE_PEND_MARQUEE | NE_MARQUEE => {
                if st.mode == NE_PEND_MARQUEE && self.mdown[0] {
                    let dx = mx - st.press_x;
                    let dy = my - st.press_y;
                    if dx * dx + dy * dy > NE_DRAG * NE_DRAG {
                        st.mode = NE_MARQUEE;
                    }
                }
                st.mq_x1 = (mx - b.ox) / b.z;
                st.mq_y1 = (my - b.oy) / b.z;
                if st.mode == NE_MARQUEE {
                    let x0 = fmin(st.mq_x0, st.mq_x1);
                    let y0 = fmin(st.mq_y0, st.mq_y1);
                    let x1 = fmax(st.mq_x0, st.mq_x1);
                    let y1 = fmax(st.mq_y0, st.mq_y1);
                    st.sel.clear();
                    for i in 0..st.mq_base.len() {
                        st.sel.push(st.mq_base[i]);
                    }
                    for nd in prev.nodes.iter() {
                        let hit = nd.x < x1 && nd.x + nd.w > x0 && nd.y < y1 && nd.y + nd.h > y0;
                        if hit && !has(&st.sel, nd.id) {
                            st.sel.push(nd.id);
                        }
                    }
                    self.animating = true;
                }
                if !self.mdown[0] {
                    st.mode = NE_IDLE;
                }
            }
            NE_WIRE => {
                st.last_x = mx;
                st.last_y = my;
                st.has_target = false;
                let mut best = NE_SNAP;
                for p in prev.pins.iter() {
                    if !compatible(st, p) {
                        continue;
                    }
                    let s = b.screen(p.x, p.y);
                    let dd = (s.x - mx).hypot(s.y - my);
                    if dd < best {
                        best = dd;
                        st.has_target = true;
                        st.target_pin = p.pin;
                    }
                }
                self.animating = true;
                if !self.mdown[0] {
                    finish_wire(st, prev);
                    st.mode = NE_IDLE;
                    st.has_target = false;
                }
            }
            NE_LABEL | NE_BEND => {
                if !self.mdown[0] {
                    st.mode = NE_IDLE;
                } else {
                    let dx = mx - st.press_x;
                    let dy = my - st.press_y;
                    let moved = st.lk_has || dx * dx + dy * dy > NE_DRAG * NE_DRAG;
                    let l = prev.links.iter().find(|l| l.id == st.lk_id);
                    let pins = l.and_then(|l| {
                        Some((find_pin(&prev.pins, l.from)?, find_pin(&prev.pins, l.to)?))
                    });
                    if let (Some(l), Some((pa, pd))) = (l, pins) {
                        if st.mode == NE_LABEL {
                            self.set_cursor(Cursor::Move);
                            if moved {
                                let g = ne_link_geom(&b, l, &pa, &pd);
                                let tl = path_len(&g.pts);
                                if tl > 1.0 {
                                    st.lk_t =
                                        clampf(path_project(&g.pts, vec2(mx, my)) / tl, 0.05, 0.95);
                                    st.lk_has = true;
                                }
                            }
                        } else {
                            self.set_cursor(if st.lk_vert {
                                Cursor::ResizeEw
                            } else {
                                Cursor::ResizeNs
                            });
                            if moved {
                                let v = if st.lk_vert {
                                    (mx - b.ox) / b.z
                                } else {
                                    (my - b.oy) / b.z
                                };
                                st.lk_bend = if b.snap > 0.0 {
                                    (v / b.snap).round() * b.snap
                                } else {
                                    v
                                };
                                st.lk_has = true;
                            }
                        }
                    }
                    self.animating = true;
                }
            }
            NE_RESIZE => {
                if !self.mdown[0] {
                    st.mode = NE_IDLE;
                } else {
                    self.animating = true;
                }
            }
            NE_MINIMAP => {
                if !self.mdown[0] {
                    st.mode = NE_IDLE;
                } else {
                    if st.mm_valid && st.mm_s > 0.0 {
                        let cx = st.mm_bx + (mx - st.mm_x) / st.mm_s;
                        let cy = st.mm_by + (my - st.mm_y) / st.mm_s;
                        view.x = b.r.w * 0.5 - cx * b.z;
                        view.y = b.r.h * 0.5 - cy * b.z;
                        b.ox = b.r.x + view.x;
                        b.oy = b.r.y + view.y;
                    }
                    self.active = mmid;
                }
            }
            _ => {}
        }
        if mi.hovered && self.mpressed[0] && !b.consumed && st.mode == NE_IDLE {
            st.mode = NE_MINIMAP;
            b.consumed = true;
        }
        // a press on the empty canvas: a wire under it is selected, otherwise a marquee starts
        if bi.hovered && self.mpressed[0] && !b.consumed && st.mode == NE_IDLE {
            b.consumed = true;
            let add = (self.mods & (MOD_SHIFT | MOD_PRIMARY)) != 0;
            let mut hit_link: i32 = -1;
            let mut hit_kind = 0; // 0 the line, 1 its label, 2 its bend handle
            let mut best = b.link_hit;
            let mp = vec2(mx, my);
            for (i, l) in prev.links.iter().enumerate() {
                let (Some(pa), Some(pd)) =
                    (find_pin(&prev.pins, l.from), find_pin(&prev.pins, l.to))
                else {
                    continue;
                };
                let g = ne_link_geom(&b, l, &pa, &pd);
                if st.link_selected && st.sel_link == l.id {
                    if let Some((m0, m1, _)) = g.mid {
                        let hp = vec2((m0.x + m1.x) * 0.5, (m0.y + m1.y) * 0.5);
                        if (hp.x - mx).hypot(hp.y - my) < fmax(8.0, 8.0 * b.z) {
                            hit_link = i as i32;
                            hit_kind = 2;
                            break;
                        }
                    }
                }
                if let Some((lr, _)) = ne_label_rect(self, b.z, l, &g.pts) {
                    if rect_contains(lr, mx, my) {
                        hit_link = i as i32;
                        hit_kind = 1;
                        break;
                    }
                }
                let dd = path_dist(&g.pts, mp);
                if dd < best {
                    best = dd;
                    hit_link = i as i32;
                    hit_kind = 0;
                }
            }
            if hit_link >= 0 {
                if !add {
                    st.sel.clear();
                }
                st.link_selected = true;
                st.sel_link = prev.links[hit_link as usize].id;
                if hit_kind > 0 {
                    st.mode = if hit_kind == 1 { NE_LABEL } else { NE_BEND };
                    st.lk_id = st.sel_link;
                    st.lk_has = false;
                    st.press_x = mx;
                    st.press_y = my;
                    st.lk_vert = prev.links[hit_link as usize].shape == LinkShape::Step
                        && find_pin(&prev.pins, prev.links[hit_link as usize].from)
                            .is_some_and(|p| p.nx.abs() > 0.5);
                }
            } else {
                st.link_selected = false;
                st.mq_base.clear();
                if add {
                    for i in 0..st.sel.len() {
                        st.mq_base.push(st.sel[i]);
                    }
                } else {
                    st.sel.clear();
                }
                st.mode = NE_PEND_MARQUEE;
                st.press_x = mx;
                st.press_y = my;
                st.mq_x0 = (mx - b.ox) / b.z;
                st.mq_x1 = st.mq_x0;
                st.mq_y0 = (my - b.oy) / b.z;
                st.mq_y1 = st.mq_y0;
            }
        }
        if bi.hovered && st.mode == NE_IDLE && st.link_selected {
            if let Some(l) = prev.links.iter().find(|l| l.id == st.sel_link) {
                if let (Some(pa), Some(pd)) =
                    (find_pin(&prev.pins, l.from), find_pin(&prev.pins, l.to))
                {
                    if let Some((m0, m1, vert)) = ne_link_geom(&b, l, &pa, &pd).mid {
                        let hp = vec2((m0.x + m1.x) * 0.5, (m0.y + m1.y) * 0.5);
                        if (hp.x - mx).hypot(hp.y - my) < fmax(8.0, 8.0 * b.z) {
                            self.set_cursor(if vert {
                                Cursor::ResizeEw
                            } else {
                                Cursor::ResizeNs
                            });
                        }
                    }
                }
            }
        }
        if st.mode != NE_IDLE
            && st.mode != NE_PAN
            && st.mode != NE_MINIMAP
            && self.mdown[0]
            && self.active == 0
        {
            self.active = b.id;
        }
        self.spring(
            &mut st.lift,
            if st.mode == NE_DRAG_MODE { 1.0 } else { 0.0 },
            SPRING_SNAPPY,
        );

        // the canvas
        let en = self.node_new(b.id);
        let dark = self.mode == ThemeMode::Dark;
        let bgc = self.c(Token::Background);
        let sfc = self.c(Token::Surface);
        let smc = self.c(Token::SurfaceMuted);
        let bdc = self.c(Token::Border);
        let rp = self.theme.radius_panel;
        {
            let pt = self.tune(self.theme.pads.node_toolbar, o.padding, o.density);
            let n = self.node(en);
            n.w = if o.width.kind == SizeKind::Fit && o.width.value == 0.0 {
                FILL
            } else {
                o.width
            };
            n.h = if o.height.kind == SizeKind::Fit && o.height.value == 0.0 {
                px(440.0)
            } else {
                o.height
            };
            n.bg = if dark { mix(bgc, sfc, 0.45) } else { smc };
            if o.bare {
                n.radius = o.corners;
            } else {
                n.border = 1.0;
                n.border_color = bdc;
                n.radius = corners(rp);
            }
            n.flags |= NF_CLIP;
            n.pad = [12.0; 4];
            pt.apply(&mut n.pad);
            n.gap = 8.0;
            n.align = Align::Start as u8;
        }
        self.mark_interactive(en, IF_FOCUSABLE);
        b.bg_focus = bi.focus_visible;
        b.editor_node = en;
        if hot_mine && st.mode == NE_IDLE && self.kdown[Key::Space as usize] {
            self.set_cursor(Cursor::Move);
        }
        self.open(en);
        self.push_id(if id_str.is_empty() {
            "node-editor"
        } else {
            id_str
        });
        let reg = self.ne_registry();
        b.prev = reg.cur.take();
        let brc = Rc::new(RefCell::new(b));
        {
            let bc = brc.clone();
            self.node(en).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                paint_ne_canvas(ui, k, &bc)
            }));
        }
        reg.cur = Some(brc);
        true
    }

    /// Scope form of `node_editor_begin` / `node_editor_end`.
    pub fn node_editor(
        &mut self,
        id_str: &str,
        view: &mut NodeView,
        o: NodeEditorOpts,
        f: impl FnOnce(&mut Ctx),
    ) {
        if self.node_editor_begin(id_str, view, o) {
            f(self);
            self.node_editor_end();
        }
    }

    pub fn node_editor_end(&mut self) {
        let Some(brc) = self.ne_cur() else { return };
        let in_node = brc.borrow().in_node;
        if in_node {
            self.node_end();
        }
        self.pop_id();
        let (bid, minimap, editor_node) = {
            let b = brc.borrow();
            (b.id, b.minimap, b.editor_node)
        };
        let st: &'static mut NeState = brc.borrow().stm();
        // the wire, marquee and minimap paint over the nodes
        let ov = self.absolute(0, 0.0, 0.0, 0.0, 0.0);
        {
            let bc = brc.clone();
            self.node(ov).paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                paint_ne_overlay(ui, k, &bc)
            }));
        }
        let mut mm = -1;
        if minimap && st.mm_valid {
            let er = brc.borrow().r;
            mm = self.absolute(
                ne_minimap_id(bid),
                st.mm_rect.x - er.x,
                st.mm_rect.y - er.y,
                st.mm_rect.w,
                st.mm_rect.h,
            );
            self.mark_interactive(mm, 0);
        }
        // selected nodes paint (and take the pointer) above the rest: relink the
        // canvas' absolute children as resting cards, raised cards, then the
        // overlay and the minimap
        let mut order: Vec<i32> = Vec::new();
        {
            let b = brc.borrow();
            let mut total = 0;
            let mut c = self.nodes[editor_node as usize].abs_first;
            while c >= 0 {
                total += 1;
                c = self.nodes[c as usize].next;
            }
            order.reserve(total + 1);
            for pass in 0..3 {
                let mut c = self.nodes[editor_node as usize].abs_first;
                while c >= 0 {
                    let mut kind = 0; // 0 resting, 1 raised card, 2 overlay or minimap
                    if c == ov || c == mm {
                        kind = 2;
                    } else if let Some(&(_, raise)) = b.cards.iter().find(|(ci, _)| *ci == c) {
                        kind = if raise { 1 } else { 0 };
                    }
                    if kind == pass {
                        order.push(c);
                    }
                    c = self.nodes[c as usize].next;
                }
            }
        }
        let on = order.len();
        for k in 0..on {
            self.nodes[order[k] as usize].next = if k + 1 < on { order[k + 1] } else { -1 };
        }
        self.nodes[editor_node as usize].abs_first = if on > 0 { order[0] } else { -1 };
        self.nodes[editor_node as usize].abs_last = if on > 0 { order[on - 1] } else { -1 };
        self.close(); // the canvas
                      // forget selected nodes that are gone
        let cur_i = st.cur;
        let mut i = st.sel.len() as i32 - 1;
        while i >= 0 {
            if find_node(&st.set[cur_i].nodes, st.sel[i as usize]).is_none() {
                st.sel.swap_remove(i as usize);
            }
            i -= 1;
        }
        if st.link_selected {
            let found = st.set[cur_i].links.iter().any(|l| l.id == st.sel_link);
            if !found {
                st.link_selected = false;
            }
        }
        if st.mode == NE_WIRE && find_pin(&st.set[cur_i].pins, st.wire_pin).is_none() {
            st.mode = NE_IDLE;
        }
        if (st.mode == NE_BEND || st.mode == NE_LABEL)
            && !st.set[cur_i].links.iter().any(|l| l.id == st.lk_id)
        {
            st.mode = NE_IDLE;
        }
        if st.mode == NE_RESIZE && find_node(&st.set[cur_i].nodes, st.rs_node).is_none() {
            st.mode = NE_IDLE;
        }
        {
            let b = brc.borrow();
            st.valid = b.has_rect;
            st.v_r = b.r;
            st.v_ox = b.ox;
            st.v_oy = b.oy;
            st.v_z = b.z;
        }
        {
            let mut b = brc.borrow_mut();
            b.pins = st.set[cur_i].pins.clone();
            b.links = st.set[cur_i].links.clone();
            b.nodes = st.set[cur_i].nodes.clone();
            b.rows = st.rows.clone();
        }
        let frame = self.frame;
        let reg = self.ne_registry();
        reg.cur = brc.borrow_mut().prev.take();
        reg.last = bid;
        reg.last_frame = frame;
        self.last_id = bid;
        self.last_node = editor_node;
    }

    // ---- nodes ----

    /// A node at canvas position (*x, *y), updated while it is dragged. Returns true
    /// while the node is selected. Add pins and content, then `node_end`.
    pub fn node_begin(
        &mut self,
        node_id: i32,
        x: &mut f32,
        y: &mut f32,
        title: &str,
        o: NodeOpts,
    ) -> bool {
        let cur = self.ne_cur();
        let Some(brc) = cur.filter(|b| !b.borrow().in_node) else {
            // outside an editor or nested: an inert box keeps the scope balanced
            let n = self.node_new(0);
            self.open(n);
            self.push_id_int(node_id);
            if let Some(b) = self.ne_cur() {
                b.borrow_mut().inert += 1;
            }
            return false;
        };
        let mut b = brc.borrow_mut();
        let st: &'static mut NeState = b.stm();
        let z = b.z;
        let mut selected = has(&st.sel, node_id);
        if selected && (st.move_dx != 0.0 || st.move_dy != 0.0) {
            *x += st.move_dx;
            *y += st.move_dy;
        }
        let cid = ne_card_id(b.id, node_id);
        let r = self.interact(cid, IF_FOCUSABLE | IF_DRAG);
        if r.hovered && self.mpressed[0] && !b.consumed && st.mode == NE_IDLE {
            b.consumed = true;
            let toggle = (self.mods & MOD_PRIMARY) != 0;
            let add = (self.mods & MOD_SHIFT) != 0;
            st.press_was_sel = selected;
            st.press_mod = toggle || add;
            if toggle && selected {
                remove(&mut st.sel, node_id);
            } else if (toggle || add) && !selected {
                st.sel.push(node_id);
            } else if !selected {
                select_only(st, node_id);
            }
            st.link_selected = false;
            selected = has(&st.sel, node_id);
            if selected {
                st.mode = NE_PEND_DRAG;
                st.press_node = node_id;
                st.drag_sx = *x;
                st.drag_sy = *y;
                st.drag_raw_x = 0.0;
                st.drag_raw_y = 0.0;
                st.drag_ap_x = 0.0;
                st.drag_ap_y = 0.0;
                st.press_x = self.mx;
                st.last_x = self.mx;
                st.press_y = self.my;
                st.last_y = self.my;
            }
        }
        // keyboard focus arriving on a card selects it
        if r.focus_visible && (!st.kb_has || st.kb_node != node_id) && !selected {
            select_only(st, node_id);
            selected = true;
        }
        if r.focused {
            st.kb_has = true;
            st.kb_node = node_id;
        } else if st.kb_has && st.kb_node == node_id {
            st.kb_has = false;
        }
        let hover = self.st::<f32>(cid ^ 0x51);
        self.tween(
            hover,
            if r.hovered && st.mode == NE_IDLE {
                1.0
            } else {
                0.0
            },
            T_HOVER,
        );
        if r.hovered || r.focused {
            st.hot = Some(node_id);
        }
        let pin_vis = self.st::<f32>(cid ^ 0x53);
        let mut pin_hot = r.hovered || selected || st.mode == NE_WIRE;
        if o.pins_on_select && !pin_hot {
            let prevs: &NeSet = unsafe { &*(&st.set[st.cur ^ 1] as *const NeSet) };
            pin_hot = prevs
                .pins
                .iter()
                .any(|p| p.node == node_id && self.hot == ne_pin_id(b.id, p.pin));
        }
        self.tween(pin_vis, if pin_hot { 1.0 } else { 0.0 }, T_HOVER);
        let focus = self.st::<f32>(cid ^ 0x52);
        self.tween(focus, if r.focus_visible { 1.0 } else { 0.0 }, T_FOCUS);
        if r.hovered && st.mode == NE_IDLE {
            self.set_cursor(Cursor::Hand);
        }

        let w = if o.width > 0.0 { o.width } else { NE_W };
        b.in_node = true;
        b.node_id = node_id;
        b.nx = *x;
        b.ny = *y;
        b.nw = w;
        b.card_id = cid;
        b.row_y = NE_HEAD + NE_PAD_TOP;
        b.row_first = st.rows.len();
        b.edge.clear();
        b.handles.clear();
        b.has_rows = false;
        b.opt_h = fmax(0.0, o.height);
        b.content_index = 0;
        let s = b.screen(*x, *y);
        b.card_sx = s.x;
        b.card_sy = s.y;
        let cn = self.absolute(cid, s.x - b.r.x, s.y - b.r.y, w * z, 0.0);
        b.card_node = cn;
        let title_b = &title.as_bytes()[..display_len(title)];
        let cp = Rc::new(RefCell::new(NeCard {
            b: brc.clone(),
            row_first: st.rows.len(),
            row_n: 0,
            title: title_b.to_vec(),
            icon: o.icon.map(|s| s.to_string()),
            status: o.status,
            status_icon: o.status_icon.map(|s| s.to_string()),
            selected,
            hover: *hover,
            lift: if selected && st.lift.x > 0.01 {
                st.lift.x
            } else {
                0.0
            },
            focus: *focus,
            pins_fade: o.pins_on_select,
            pin_vis: *pin_vis,
            dashed: o.dashed,
            resize: false,
        }));
        b.card_paint = Some(cp.clone());
        let rc = self.theme.radius_control * z;
        {
            let n = self.node(cn);
            n.paint = Some(Rc::new(move |ui: &mut Ctx, k: usize| {
                paint_ne_card(ui, k, &cp)
            }));
            n.radius = corners(rc);
            if o.opacity > 0.0 && o.opacity < 1.0 {
                n.opacity = o.opacity;
            }
        }
        self.mark_interactive(cn, IF_FOCUSABLE);
        b.cards.push((cn, selected));
        self.open(cn);
        self.push_id_int(node_id);
        self.last_id = cid;
        selected
    }

    /// Scope form of `node_begin` / `node_end`.
    pub fn node_block(
        &mut self,
        node_id: i32,
        x: &mut f32,
        y: &mut f32,
        title: &str,
        o: NodeOpts,
        f: impl FnOnce(&mut Ctx, bool),
    ) {
        let sel = self.node_begin(node_id, x, y, title, o);
        f(self, sel);
        self.node_end();
    }

    pub fn node_end(&mut self) {
        let cur = self.ne_cur();
        let Some(brc) = cur.filter(|b| {
            let b = b.borrow();
            b.inert <= 0 && b.in_node
        }) else {
            if let Some(b) = self.ne_cur() {
                let mut b = b.borrow_mut();
                if b.inert > 0 {
                    b.inert -= 1;
                }
            }
            self.pop_id();
            self.close();
            return;
        };
        let in_content = brc.borrow().in_content;
        if in_content {
            self.node_content_end();
        }
        self.pop_id();
        let mut b = brc.borrow_mut();
        let st: &'static mut NeState = b.stm();
        let content_h = if b.has_rows {
            b.row_y + NE_PAD_BOT
        } else {
            NE_HEAD + 2.0
        };
        let h = fmax(content_h, b.opt_h);
        let z = b.z;
        let ch = h * z;
        self.node(b.card_node).h = px(ch);
        if let Some(cp) = &b.card_paint {
            cp.borrow_mut().row_n = st.rows.len() - b.row_first;
        }
        let ci = st.cur;
        // edge pins: now that the card size is known, spread them along their edge
        let hs = fmax(14.0, 18.0 * z);
        for side in 1..=4 {
            let n_auto = b
                .edge
                .iter()
                .filter(|e| e.side == side && e.at <= 0.0)
                .count();
            let mut k = 0;
            for e in b.edge.iter().filter(|e| e.side == side) {
                let f = if e.at > 0.0 {
                    clampf(e.at, 0.0, 1.0)
                } else {
                    k += 1;
                    k as f32 / (n_auto + 1) as f32
                };
                let (ex, ey) = match side {
                    1 => (0.0, f * h),
                    2 => (b.nw, f * h),
                    3 => (f * b.nw, 0.0),
                    _ => (f * b.nw, h),
                };
                st.rows[e.row].ex = ex;
                st.rows[e.row].ey = ey;
                st.set[ci].pins[e.pin].x = b.nx + ex;
                st.set[ci].pins[e.pin].y = b.ny + ey;
                let n = self.node(e.node);
                n.fx = ex * z - hs * 0.5;
                n.fy = ey * z - hs * 0.5;
            }
        }
        for &(hn, c) in b.handles.iter() {
            let n = self.node(hn);
            n.fx = (if c % 2 == 0 { 0.0 } else { b.nw }) * z - 7.0;
            n.fy = (if c < 2 { 0.0 } else { h }) * z - 7.0;
        }
        st.set[ci].nodes.push(NeNode {
            id: b.node_id,
            x: b.nx,
            y: b.ny,
            w: b.nw,
            h,
            min_h: content_h,
        });
        b.card_paint = None; // breaks the card <-> build reference cycle
        self.close();
        b.in_node = false;
        self.last_id = b.card_id;
    }

    fn ne_pin_row(&mut self, pin: i32, label: &str, o: PinOpts, kind: i32) -> bool {
        let Some(brc) = self.ne_cur() else {
            return false;
        };
        let mut b = brc.borrow_mut();
        if !b.in_node || b.in_content || b.inert != 0 {
            return false;
        }
        let st: &'static mut NeState = b.stm();
        let ci = st.cur;
        let prev: &NeSet = unsafe { &*(&st.set[ci ^ 1] as *const NeSet) };
        let z = b.z;
        let mut connected = false;
        for l in prev.links.iter() {
            if (if kind == NE_IN { l.to } else { l.from }) == pin
                && !(st.mode == NE_WIRE && st.wire_detached && l.id == st.wire_link)
            {
                connected = true;
            }
        }
        let edge = match o.side {
            PinSide::Auto => 0,
            PinSide::Left => 1,
            PinSide::Right => 2,
            PinSide::Top => 3,
            PinSide::Bottom => 4,
        };
        // row pins sit on their row; edge pins are placed in node_end
        let cy = if edge == 0 {
            b.row_y + NE_ROW * 0.5
        } else {
            0.0
        };
        let cx = if edge > 0 {
            0.0
        } else if kind == NE_IN {
            0.0
        } else {
            b.nw
        };
        // the pin's hit area: a little larger than the dot, never tiny
        let pid = ne_pin_id(b.id, pin);
        let r = self.interact(pid, IF_DRAG | IF_KEEP_FOCUS);
        let hs = fmax(14.0, 18.0 * z);
        let hn = self.absolute(pid, cx * z - hs * 0.5, cy * z - hs * 0.5, hs, hs);
        self.mark_interactive(hn, 0);
        if r.hovered && self.mpressed[0] && !b.consumed && st.mode == NE_IDLE {
            b.consumed = true;
            st.wire_detached = false;
            st.wire_orig = pin;
            st.wire_pin = pin;
            st.wire_kind = kind;
            st.wire_type = o.ty;
            st.wire_node = b.node_id;
            if kind == NE_IN {
                // grabbing a connected input lifts the link off it
                for l in prev.links.iter() {
                    if l.to != pin {
                        continue;
                    }
                    let Some(src) = find_pin(&prev.pins, l.from) else {
                        continue;
                    };
                    st.wire_detached = true;
                    st.wire_link = l.id;
                    st.wire_pin = src.pin;
                    st.wire_kind = NE_OUT;
                    st.wire_type = src.ty;
                    st.wire_node = src.node;
                    break;
                }
            }
            st.mode = NE_WIRE;
            st.has_target = false;
            st.press_x = self.mx;
            st.last_x = self.mx;
            st.press_y = self.my;
            st.last_y = self.my;
        }
        let hover = self.st::<f32>(pid ^ 1);
        let lit = (r.hovered && st.mode == NE_IDLE)
            || (st.mode == NE_WIRE && st.has_target && st.target_pin == pin);
        self.tween(hover, if lit { 1.0 } else { 0.0 }, T_HOVER);
        if r.hovered && st.mode == NE_IDLE {
            self.set_cursor(Cursor::Hand);
        }
        let (nxv, nyv) = match edge {
            0 => (if kind == NE_IN { -1.0 } else { 1.0 }, 0.0),
            1 => (-1.0, 0.0),
            2 => (1.0, 0.0),
            3 => (0.0, -1.0),
            _ => (0.0, 1.0),
        };
        let pin_idx = st.set[ci].pins.len();
        st.set[ci].pins.push(NePin {
            pin,
            node: b.node_id,
            kind,
            ty: o.ty,
            x: b.nx + cx,
            y: b.ny + cy,
            nx: nxv,
            ny: nyv,
            tone: o.tone,
            blocked: o.blocked,
        });
        let row_idx = st.rows.len();
        st.rows.push(NeRow {
            kind,
            pin,
            ty: o.ty,
            connected,
            label: if edge == 0 {
                label.as_bytes()[..display_len(label)].to_vec()
            } else {
                Vec::new()
            },
            y: b.row_y,
            h: if edge == 0 { NE_ROW } else { 0.0 },
            hover: *hover,
            edge,
            right: kind == NE_OUT,
            tone: o.tone,
            ex: 0.0,
            ey: 0.0,
        });
        if edge == 0 {
            b.row_y += NE_ROW;
            b.has_rows = true;
        } else {
            let node_id = hn;
            b.edge.push(NeEdge {
                row: row_idx,
                pin: pin_idx,
                node: node_id,
                side: edge,
                at: o.at,
            });
        }
        self.last_id = pid;
        connected
    }

    /// An input pin row. Returns true when the pin has a link.
    pub fn node_input(&mut self, pin: i32, label: &str, o: PinOpts) -> bool {
        self.ne_pin_row(pin, label, o, NE_IN)
    }

    /// An output pin row. Returns true when the pin has a link.
    pub fn node_output(&mut self, pin: i32, label: &str, o: PinOpts) -> bool {
        self.ne_pin_row(pin, label, o, NE_OUT)
    }

    /// A row for ordinary components. They are laid out at 100% and scaled with
    /// the view, so their text is sharpest at 100% zoom and below.
    pub fn node_content_begin(&mut self) {
        let cur = self.ne_cur();
        let Some(brc) = cur.filter(|b| {
            let b = b.borrow();
            b.in_node && !b.in_content && b.inert == 0
        }) else {
            let n = self.node_new(0);
            self.open(n);
            if let Some(b) = self.ne_cur() {
                b.borrow_mut().inert_content += 1;
            }
            return;
        };
        let mut b = brc.borrow_mut();
        let z = b.z;
        let k = b.content_index;
        b.content_index += 1;
        let id = hash(&k.to_le_bytes(), b.card_id ^ 0xC0E7);
        let inner = b.nw - 2.0 * NE_INSET;
        let fx = NE_INSET * z;
        let fy = (b.row_y + 3.0) * z;
        let ph = if self.has_prev_rect(id) {
            self.prev_rect(id).h
        } else {
            30.0
        };
        let cn = self.absolute(id, fx, fy, inner, 0.0);
        {
            let n = self.node(cn);
            n.h = FIT;
            n.gap = 6.0;
            // laid out at 100%, shown at the zoom: scaled around its center, then
            // moved so its top left stays at (fx, fy)
            if (z - 1.0).abs() > 0.0001 {
                n.scale = z;
                n.tx = inner * 0.5 * (z - 1.0);
                n.ty = ph * 0.5 * (z - 1.0);
            }
        }
        b.content_node = cn;
        b.content_id = id;
        b.c_sx = b.card_sx + fx;
        b.c_sy = b.card_sy + fy;
        // components inside see the pointer in their own (unscaled) space
        b.saved_mx = self.mx;
        b.saved_my = self.my;
        b.saved_pmx = self.pmx;
        b.saved_pmy = self.pmy;
        self.mx = b.c_sx + (self.mx - b.c_sx) / z;
        self.my = b.c_sy + (self.my - b.c_sy) / z;
        self.pmx = b.c_sx + (self.pmx - b.c_sx) / z;
        self.pmy = b.c_sy + (self.pmy - b.c_sy) / z;
        b.in_content = true;
        self.open(cn);
        self.push_id_int(0x7000 + k);
    }

    pub fn node_content_end(&mut self) {
        let cur = self.ne_cur();
        let Some(brc) = cur.filter(|b| {
            let b = b.borrow();
            b.inert_content <= 0 && b.in_content
        }) else {
            if let Some(b) = self.ne_cur() {
                let mut b = b.borrow_mut();
                if b.inert_content > 0 {
                    b.inert_content -= 1;
                }
            }
            self.close();
            return;
        };
        let mut b = brc.borrow_mut();
        self.pop_id();
        self.close();
        self.mx = b.saved_mx;
        self.my = b.saved_my;
        self.pmx = b.saved_pmx;
        self.pmy = b.saved_pmy;
        b.in_content = false;
        let st: &'static mut NeState = b.stm();
        let ph = if self.has_prev_rect(b.content_id) {
            self.prev_rect(b.content_id).h
        } else {
            30.0
        };
        st.rows.push(NeRow {
            kind: NE_CONTENT,
            y: b.row_y,
            h: ph + 6.0,
            ..Default::default()
        });
        b.row_y += ph + 6.0;
        b.has_rows = true;
    }

    /// Scope form of `node_content_begin` / `node_content_end`.
    pub fn node_content(&mut self, f: impl FnOnce(&mut Ctx)) {
        self.node_content_begin();
        f(self);
        self.node_content_end();
    }

    // ---- links and events ----

    /// A link from an output pin to an input pin. Returns true while it is selected.
    pub fn node_link(&mut self, link_id: i32, from_pin: i32, to_pin: i32) -> bool {
        let mut style = LinkStyle::default();
        self.node_link_styled(link_id, from_pin, to_pin, "", &mut style)
    }

    /// A link with a style and an optional label. The editor writes `style.bend` and
    /// `style.label_t` while the user drags the handle or the label. Returns true while selected.
    pub fn node_link_styled(
        &mut self,
        link_id: i32,
        from_pin: i32,
        to_pin: i32,
        label: &str,
        style: &mut LinkStyle,
    ) -> bool {
        let Some(brc) = self.ne_cur() else {
            return false;
        };
        let b = brc.borrow();
        let st = b.stm();
        if st.lk_has && st.lk_id == link_id {
            if st.mode == NE_BEND {
                style.bend = Some(st.lk_bend);
            } else if st.mode == NE_LABEL {
                style.label_t = st.lk_t;
            }
        }
        let ci = st.cur;
        st.set[ci].links.push(NeLink {
            id: link_id,
            from: from_pin,
            to: to_pin,
            shape: style.shape,
            bend: style.bend,
            label: label.as_bytes()[..display_len(label)].to_vec(),
            label_t: style.label_t,
            start: style.start,
            end: style.end,
            dashed: style.dashed,
        });
        st.link_selected && st.sel_link == link_id
    }

    /// The pin a wire is being dragged from, and whether it is an output. None when no wire is
    /// being dragged. Use it to set `PinOpts::blocked` on pins that refuse the wire.
    pub fn node_wiring(&mut self) -> Option<(i32, bool)> {
        let st = self.ne_events()?;
        if st.mode == NE_WIRE {
            Some((st.wire_pin, st.wire_kind == NE_OUT))
        } else {
            None
        }
    }

    /// Canvas coordinates of a screen point in the editor `editor_id_str`. None when the point is
    /// outside the editor or it has not been laid out yet. For dropping palette items.
    pub fn node_canvas_at(
        &mut self,
        editor_id_str: &str,
        screen_x: f32,
        screen_y: f32,
    ) -> Option<(f32, f32)> {
        let id = self.make_id(if editor_id_str.is_empty() {
            "node-editor"
        } else {
            editor_id_str
        });
        let st = self.st::<NeState>(id);
        if !st.valid || st.v_z <= 0.0 || !rect_contains(st.v_r, screen_x, screen_y) {
            return None;
        }
        Some(((screen_x - st.v_ox) / st.v_z, (screen_y - st.v_oy) / st.v_z))
    }

    /// Screen points of the path a link was painted along last frame (for tests and overlays).
    pub fn node_link_path(&mut self, editor_id_str: &str, link_id: i32) -> Option<Vec<(f32, f32)>> {
        let id = self.make_id(if editor_id_str.is_empty() {
            "node-editor"
        } else {
            editor_id_str
        });
        let st = self.st::<NeState>(id);
        st.paths
            .iter()
            .find(|(i, _)| *i == link_id)
            .map(|(_, p)| p.iter().map(|v| (v.x, v.y)).collect())
    }

    /// Resize handles for the node being built: while it is the only selection it shows four
    /// corner handles. Dragging one updates the size (and the position for the top and left
    /// corners). Min width 120, min height the content height; snapped when the editor has a snap.
    /// Call between `node_begin` and `node_end`, and pass the same w/h back through
    /// `NodeOpts { width, height }`. Returns true on frames where it changed something.
    pub fn node_resizable(&mut self, x: &mut f32, y: &mut f32, w: &mut f32, h: &mut f32) -> bool {
        let cur = self.ne_cur();
        let Some(brc) = cur.filter(|b| {
            let b = b.borrow();
            b.in_node && !b.in_content && b.inert == 0
        }) else {
            return false;
        };
        let mut b = brc.borrow_mut();
        let st: &'static mut NeState = b.stm();
        let nid = b.node_id;
        let prev: &NeSet = unsafe { &*(&st.set[st.cur ^ 1] as *const NeSet) };
        let pn = find_node(&prev.nodes, nid);
        let min_h = pn.map(|n| n.min_h).unwrap_or(0.0);
        let resizing = st.mode == NE_RESIZE && st.rs_node == nid;
        if !(resizing || (st.sel.len() == 1 && st.sel[0] == nid)) {
            return false;
        }
        if let Some(cp) = &b.card_paint {
            cp.borrow_mut().resize = true;
        }
        for c in 0i32..4 {
            let hid = hash(&c.to_le_bytes(), b.card_id ^ 0x2E51);
            let r = self.interact(hid, IF_DRAG | IF_KEEP_FOCUS);
            let hn = self.absolute(hid, 0.0, 0.0, 14.0, 14.0);
            self.mark_interactive(hn, 0);
            b.handles.push((hn, c));
            if (r.hovered && st.mode == NE_IDLE) || (resizing && st.rs_corner == c) {
                self.set_cursor(if c == 0 || c == 3 {
                    Cursor::ResizeNwse
                } else {
                    Cursor::ResizeNesw
                });
            }
            if r.hovered && self.mpressed[0] && !b.consumed && st.mode == NE_IDLE {
                b.consumed = true;
                st.mode = NE_RESIZE;
                st.rs_node = nid;
                st.rs_corner = c;
                st.rs_x0 = *x;
                st.rs_y0 = *y;
                st.rs_w0 = b.nw;
                st.rs_h0 = pn.map(|n| n.h).unwrap_or(*h);
                st.press_x = self.mx;
                st.press_y = self.my;
            }
        }
        if !(st.mode == NE_RESIZE && st.rs_node == nid) {
            return false;
        }
        let dx = (self.mx - st.press_x) / b.z;
        let dy = (self.my - st.press_y) / b.z;
        let snap = b.snap;
        let sn = |v: f32| {
            if snap > 0.0 {
                (v / snap).round() * snap
            } else {
                v
            }
        };
        let c = st.rs_corner;
        let (x0, y0, w0, h0) = (st.rs_x0, st.rs_y0, st.rs_w0, st.rs_h0);
        let (nx, nw) = if c % 2 == 0 {
            let right = x0 + w0;
            let lx = fmin(sn(x0 + dx), right - 120.0);
            (lx, right - lx)
        } else {
            let rx = fmax(sn(x0 + w0 + dx), x0 + 120.0);
            (x0, rx - x0)
        };
        let (ny, nh) = if c < 2 {
            let bot = y0 + h0;
            let ty = fmin(sn(y0 + dy), bot - min_h);
            (ty, bot - ty)
        } else {
            let by = fmax(sn(y0 + h0 + dy), y0 + min_h);
            (y0, by - y0)
        };
        let changed = nx != *x || ny != *y || nw != *w || nh != *h;
        *x = nx;
        *y = ny;
        *w = nw;
        *h = nh;
        changed
    }

    fn ne_events(&mut self) -> Option<&'static mut NeState> {
        if let Some(b) = self.ne_cur() {
            return Some(b.borrow().stm());
        }
        let frame = self.frame;
        let reg = self.ne_registry();
        if reg.last != 0 && reg.last_frame == frame {
            let last = reg.last;
            return Some(self.st::<NeState>(last));
        }
        None
    }

    /// The next link the user made, as (output pin, input pin). Call after the nodes
    /// were built, in a loop, to apply what happened to your graph.
    pub fn node_link_created(&mut self) -> Option<(i32, i32)> {
        let st = self.ne_events()?;
        if st.ev_new_read + 2 > st.ev_new.len() {
            return None;
        }
        let r = (st.ev_new[st.ev_new_read], st.ev_new[st.ev_new_read + 1]);
        st.ev_new_read += 2;
        Some(r)
    }

    /// The id of the next link the user removed.
    pub fn node_link_removed(&mut self) -> Option<i32> {
        let st = self.ne_events()?;
        if st.ev_rm_read >= st.ev_rm.len() {
            return None;
        }
        let r = st.ev_rm[st.ev_rm_read];
        st.ev_rm_read += 1;
        Some(r)
    }

    /// The id of the next node the user deleted.
    pub fn node_deleted(&mut self) -> Option<i32> {
        let st = self.ne_events()?;
        if st.ev_del_read >= st.ev_del.len() {
            return None;
        }
        let r = st.ev_del[st.ev_del_read];
        st.ev_del_read += 1;
        Some(r)
    }
}
