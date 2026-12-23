//! Context, identity, state, input and the frame loop.
use crate::draw::DrawList;
use crate::layout::Node;
use crate::overlay::{Popup, ToastItem};
use crate::text::{FontData, Glyph};
use crate::*;
use std::any::Any;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

pub(crate) const PI: f32 = std::f32::consts::PI;
pub(crate) const ID_STACK: usize = 64;
pub(crate) const PARENT_STACK: usize = 256;

// motion and state tokens
pub(crate) const T_HIGHLIGHT: f32 = 0.10;
pub(crate) const T_HOVER: f32 = 0.14;
pub(crate) const T_FOCUS: f32 = 0.14;
pub(crate) const T_STATE: f32 = 0.18;
pub(crate) const SPRING_SMOOTH: (f32, f32) = (0.40, 0.0);
pub(crate) const SPRING_SNAPPY: (f32, f32) = (0.26, 0.12);
pub(crate) const SPRING_MORPH: (f32, f32) = (0.42, 0.16);
pub(crate) const SPRING_EXPAND: (f32, f32) = (0.32, 0.0);
pub(crate) const SPRING_ENTER: (f32, f32) = (0.28, 0.0);
pub(crate) const SPRING_DIALOG: (f32, f32) = (0.34, 0.0);
pub(crate) const SPRING_EXIT: (f32, f32) = (0.16, 0.0);
pub(crate) const ENTER_SCALE: f32 = 0.96;
pub(crate) const PRESS: f32 = 0.97;
pub(crate) const PRESS_WIDE: f32 = 0.98;
pub(crate) const DISABLED: f32 = 0.45;
pub(crate) const FIELD_PAD: f32 = 12.0;
pub(crate) const FIELD_PAD_ICON: f32 = 10.0;
/// a textarea and the chat composer, on every side
pub(crate) const TEXTAREA_PAD: f32 = 16.0;
pub(crate) const R_SMALL: f32 = 6.0;

// interaction flags
pub(crate) const IF_FOCUSABLE: i32 = 1;
pub(crate) const IF_DRAG: i32 = 2;
pub(crate) const IF_KEEP_FOCUS: i32 = 4;
pub(crate) const IF_TEXT: i32 = 8;

#[inline]
pub(crate) fn clampf(x: f32, lo: f32, hi: f32) -> f32 {
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}
#[inline]
pub(crate) fn fmin(a: f32, b: f32) -> f32 {
    if a < b {
        a
    } else {
        b
    }
}
#[inline]
pub(crate) fn fmax(a: f32, b: f32) -> f32 {
    if a > b {
        a
    } else {
        b
    }
}
#[inline]
pub(crate) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
#[inline]
pub(crate) fn rect_contains(r: Rect, x: f32, y: f32) -> bool {
    x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h
}
#[inline]
pub(crate) fn rect_intersect(a: Rect, b: Rect) -> Rect {
    let x0 = fmax(a.x, b.x);
    let y0 = fmax(a.y, b.y);
    let x1 = fmin(a.x + a.w, b.x + b.w);
    let y1 = fmin(a.y + a.h, b.y + b.h);
    Rect {
        x: x0,
        y: y0,
        w: fmax(0.0, x1 - x0),
        h: fmax(0.0, y1 - y0),
    }
}
#[inline]
pub(crate) fn rect_inset(r: Rect, d: f32) -> Rect {
    Rect {
        x: r.x + d,
        y: r.y + d,
        w: fmax(0.0, r.w - 2.0 * d),
        h: fmax(0.0, r.h - 2.0 * d),
    }
}
#[inline]
pub(crate) const fn rgba(r: i32, g: i32, b: i32, a: i32) -> Color {
    Color {
        r: r as u8,
        g: g as u8,
        b: b as u8,
        a: a as u8,
    }
}

// ---- utf8 ----

/// Returns (bytes consumed >= 1, codepoint).
pub(crate) fn utf8_decode(s: &[u8]) -> (usize, u32) {
    let len = s.len();
    if len == 0 {
        return (1, 0);
    }
    let u = s;
    if u[0] < 0x80 {
        return (1, u[0] as u32);
    }
    if (u[0] & 0xE0) == 0xC0 && len >= 2 && (u[1] & 0xC0) == 0x80 {
        return (2, ((u[0] & 0x1F) as u32) << 6 | (u[1] & 0x3F) as u32);
    }
    if (u[0] & 0xF0) == 0xE0 && len >= 3 && (u[1] & 0xC0) == 0x80 && (u[2] & 0xC0) == 0x80 {
        return (
            3,
            ((u[0] & 0x0F) as u32) << 12 | ((u[1] & 0x3F) as u32) << 6 | (u[2] & 0x3F) as u32,
        );
    }
    if (u[0] & 0xF8) == 0xF0
        && len >= 4
        && (u[1] & 0xC0) == 0x80
        && (u[2] & 0xC0) == 0x80
        && (u[3] & 0xC0) == 0x80
    {
        return (
            4,
            ((u[0] & 0x07) as u32) << 18
                | ((u[1] & 0x3F) as u32) << 12
                | ((u[2] & 0x3F) as u32) << 6
                | (u[3] & 0x3F) as u32,
        );
    }
    (1, 0xFFFD)
}

pub(crate) fn utf8_encode(cp: u32, out: &mut Vec<u8>) {
    if cp < 0x80 {
        out.push(cp as u8);
    } else if cp < 0x800 {
        out.extend_from_slice(&[(0xC0 | (cp >> 6)) as u8, (0x80 | (cp & 0x3F)) as u8]);
    } else if cp < 0x10000 {
        out.extend_from_slice(&[
            (0xE0 | (cp >> 12)) as u8,
            (0x80 | ((cp >> 6) & 0x3F)) as u8,
            (0x80 | (cp & 0x3F)) as u8,
        ]);
    } else {
        out.extend_from_slice(&[
            (0xF0 | (cp >> 18)) as u8,
            (0x80 | ((cp >> 12) & 0x3F)) as u8,
            (0x80 | ((cp >> 6) & 0x3F)) as u8,
            (0x80 | (cp & 0x3F)) as u8,
        ]);
    }
}

pub(crate) fn utf8_prev(s: &[u8], mut pos: usize) -> usize {
    if pos == 0 {
        return 0;
    }
    pos -= 1;
    while pos > 0 && (s[pos] & 0xC0) == 0x80 {
        pos -= 1;
    }
    pos
}

pub(crate) fn utf8_next(s: &[u8], pos: usize) -> usize {
    let len = s.len();
    if pos >= len {
        return len;
    }
    let mut p = pos + 1;
    while p < len && (s[p] & 0xC0) == 0x80 {
        p += 1;
    }
    p
}

/// Length before "##".
pub(crate) fn display_len(label: &str) -> usize {
    label.find("##").unwrap_or(label.len())
}

// ---- hashing (FNV-1a with a final avalanche) ----

pub(crate) fn hash(data: &[u8], seed: u32) -> u32 {
    let mut h: u32 = 2166136261u32 ^ seed;
    for &b in data {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846ca68b);
    h ^= h >> 16;
    if h != 0 {
        h
    } else {
        1
    }
}
pub(crate) fn hash_str(s: &str, seed: u32) -> u32 {
    hash(s.as_bytes(), seed)
}
pub(crate) fn hash_u32s(v: &[u32], seed: u32) -> u32 {
    let mut b = [0u8; 16];
    for (i, x) in v.iter().enumerate() {
        b[i * 4..i * 4 + 4].copy_from_slice(&x.to_le_bytes());
    }
    hash(&b[..v.len() * 4], seed)
}

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Spring {
    pub x: f32,
    pub v: f32,
}

#[derive(Default)]
pub(crate) struct IdHasher(u64);
impl Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, _: &[u8]) {
        unreachable!()
    }
    fn write_u32(&mut self, v: u32) {
        self.0 = v as u64;
    }
}
pub(crate) type IdMap<V> = HashMap<Id, V, BuildHasherDefault<IdHasher>>;

pub(crate) struct StateEntry {
    pub last_frame: u64,
    pub rect: Rect,
    pub has_rect: bool,
    /// One box per state type: two components that share an id each keep their own state, and
    /// no box is ever replaced (freed) while a component still holds a reference into it.
    pub data: Vec<Box<dyn Any>>,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Hit {
    pub id: Id,
    pub rect: Rect,
    pub flags: u32,
    pub layer: Id,
}

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Interact {
    pub hovered: bool,
    pub pressed: bool,
    pub clicked: bool,
    pub right_clicked: bool,
    pub double_clicked: bool,
    pub focused: bool,
    pub active: bool,
    pub released: bool,
    pub keyboard_activate: bool,
    pub focus_visible: bool,
}

/// Per glyph text effect: byte offset in the node's text, the glyph's pen x
/// and the line's top; returns the glyph color and may move it.
pub(crate) type TextFx = std::rc::Rc<dyn Fn(&mut Ctx, i32, f32, f32, &mut f32, Color) -> Color>;

/// The UI context: one per window.
pub struct Ctx {
    pub(crate) renderer: Option<Box<dyn Renderer>>,
    pub(crate) platform: Option<Box<dyn Platform>>,

    pub(crate) vw: f32,
    pub(crate) vh: f32,
    pub(crate) scale: f32,

    pub(crate) time: f64,
    pub(crate) dt: f32,
    pub(crate) frame: u64,
    pub(crate) in_frame: bool,
    pub(crate) animating: bool,
    pub(crate) settle_frames: i32,
    pub(crate) wakeup: f32,

    /// frame text arena: node texts live here (byte ranges)
    pub(crate) arena: Vec<u8>,

    pub(crate) nodes: Vec<Node>,
    pub(crate) parents: Vec<i32>,
    pub(crate) float_roots: Vec<i32>,
    pub(crate) last_node: i32,
    pub(crate) last_id: Id,
    /// rows of the chat messages opened by `chat_message_begin`, closed by `chat_message_end`
    pub(crate) chat_rows: Vec<Id>,

    pub(crate) id_stack: [Id; ID_STACK],
    pub(crate) id_depth: usize,
    pub(crate) auto_counter: [i32; ID_STACK],
    pub(crate) disabled_depth: i32,
    pub(crate) disabled_stack: [bool; 32],
    pub(crate) disabled_n: usize,

    pub(crate) states: IdMap<StateEntry>,

    pub(crate) hits: Vec<Hit>,
    pub(crate) prev_hits: Vec<Hit>,
    pub(crate) hot: Id,
    pub(crate) hot_layer: Id,
    pub(crate) scroll_target: Id,
    pub(crate) active: Id,
    pub(crate) focus: Id,
    pub(crate) focus_visible: bool,
    pub(crate) focus_next_request: Id,
    pub(crate) focus_order: Vec<Id>,
    pub(crate) prev_focus_order: Vec<Id>,
    pub(crate) focus_layers: Vec<Id>,
    pub(crate) prev_focus_layers: Vec<Id>,
    pub(crate) modal_layer: Id,
    pub(crate) prev_modal_layer: Id,
    pub(crate) modal_fx: (f32, f32, f32),
    pub(crate) modal_z: i32,
    pub(crate) edit_prev: bool,
    pub(crate) hover_id_for_tooltip: Id,
    pub(crate) hover_start: f64,
    pub(crate) layer_stack: Vec<Id>,
    pub(crate) current_layer: Id,
    pub(crate) cursor: Cursor,

    pub(crate) mx: f32,
    pub(crate) my: f32,
    pub(crate) pmx: f32,
    pub(crate) pmy: f32,
    pub(crate) mouse_inside: bool,
    pub(crate) mdown: [bool; 3],
    pub(crate) mpressed: [bool; 3],
    pub(crate) mreleased: [bool; 3],
    pub(crate) click_count: i32,
    pub(crate) last_click_time: f64,
    pub(crate) last_click_x: f32,
    pub(crate) last_click_y: f32,
    pub(crate) scroll_dx: f32,
    pub(crate) scroll_dy: f32,
    /// This frame's scroll as it came (notched lines and touchpad fingers, with no smoothing, no
    /// coast and no inertia flush): for views that follow the fingers exactly (see `follow_scroll`).
    pub(crate) direct_dx: f32,
    pub(crate) direct_dy: f32,
    /// Touchpad scroll not yet smoothed (see `wheel.rs`), and the smoothers.
    touch_dx: f32,
    touch_dy: f32,
    touch_t: f64,
    wheel_x: crate::wheel::Wheel,
    wheel_y: crate::wheel::Wheel,
    pub(crate) kdown: [bool; KEY_COUNT],
    pub(crate) kpressed: [u8; KEY_COUNT],
    pub(crate) mods: i32,
    pub(crate) text_in: Vec<u8>,
    pub(crate) window_focused: bool,
    pub(crate) input_this_frame: bool,

    pub(crate) theme: Theme,
    pub(crate) target_theme: Theme,
    pub(crate) mode: ThemeMode,
    pub(crate) accent: Accent,
    pub(crate) reduced_motion: bool,
    pub(crate) theme_t: f32,
    pub(crate) from_theme: Theme,

    pub(crate) fonts: Vec<FontData>,
    pub(crate) roles: [i32; 5],
    pub(crate) glyphs: Vec<Glyph>,
    pub(crate) glyph_buckets: Vec<i32>,
    pub(crate) atlas: Vec<u8>,
    pub(crate) atlas_w: i32,
    pub(crate) atlas_h: i32,
    pub(crate) pack_x: i32,
    pub(crate) pack_y: i32,
    pub(crate) pack_row_h: i32,
    pub(crate) atlas_dirty: bool,
    pub(crate) dirty_x0: i32,
    pub(crate) dirty_y0: i32,
    pub(crate) dirty_x1: i32,
    pub(crate) dirty_y1: i32,
    pub(crate) atlas_reset_pending: bool,
    pub(crate) atlas_tex: Texture,
    pub(crate) atlas_tex_w: i32,
    pub(crate) atlas_tex_h: i32,

    pub(crate) dl: DrawList,
    pub(crate) clear_color: Color,
    pub(crate) width_px: i32,
    pub(crate) height_px: i32,

    // widgets
    pub(crate) popups: Vec<Popup>,
    pub(crate) toasts: Vec<ToastItem>,
    pub(crate) toast_next_handle: i32,
    pub(crate) dialog_depth: i32,
    pub(crate) tooltip_id: Id,
    pub(crate) item_drag: crate::item_drag::ItemDrag,
    pub(crate) edit: bool,
    pub(crate) caret_time: f64,
    pub(crate) pb_stack: Vec<crate::overlay::PopupBuild>,
    pub(crate) mb_stack: Vec<crate::overlay::ModalBuild>,
    pub(crate) vl_depth: i32,
    pub(crate) acc_depth: i32,
    pub(crate) tree_depth: i32,
    pub(crate) acc_dis: [bool; 32],
    pub(crate) tree_clicked: bool,
    pub(crate) vl_stack: [crate::data::VlistBuild; 8],
    pub(crate) tables: Vec<crate::data::TableBuild>,
    pub(crate) swipe_results: Vec<i32>,
    pub(crate) reorders: Vec<crate::extras::ReorderBuild>,
    pub(crate) grid: Option<crate::grid::GridBuild>,
    pub(crate) drop_files: Vec<String>,
    pub(crate) drop_x: f32,
    pub(crate) drop_y: f32,
    pub(crate) drop_claimed: bool,
    pub(crate) drag_hover: bool,
    pub(crate) drag_x: f32,
    pub(crate) drag_y: f32,
    pub(crate) button_group_depth: i32,
    pub(crate) layer_seq: i32,
    pub(crate) slider_no_header: bool,
    pub(crate) split_stack: Vec<crate::widgets::SplitBuild>,
    pub(crate) tf_override: bool,
    pub(crate) today_override: Option<crate::overlay::Date>,
    pub(crate) tf_font: Font,
    pub(crate) tf_size: f32,
    pub(crate) tf_select_all: Id,

    pub(crate) text_fx: Option<TextFx>,
    pub(crate) text_fx_base: i32,
    pub(crate) text_fx_line_y: f32,
    pub(crate) shape: crate::text_shape::ShapeState,
}

impl Ctx {
    pub fn new(desc: &CtxDesc) -> Ctx {
        let mut ui = Ctx {
            renderer: None,
            platform: None,
            vw: 800.0,
            vh: 600.0,
            scale: 1.0,
            time: 0.0,
            dt: 0.0,
            frame: 0,
            in_frame: false,
            animating: false,
            settle_frames: 2,
            wakeup: -1.0,
            arena: Vec::with_capacity(1 << 16),
            nodes: Vec::new(),
            parents: Vec::with_capacity(PARENT_STACK),
            float_roots: Vec::new(),
            last_node: -1,
            last_id: 0,
            chat_rows: Vec::new(),
            id_stack: [0; ID_STACK],
            id_depth: 0,
            auto_counter: [0; ID_STACK],
            disabled_depth: 0,
            disabled_stack: [false; 32],
            disabled_n: 0,
            states: IdMap::default(),
            hits: Vec::new(),
            prev_hits: Vec::new(),
            hot: 0,
            hot_layer: 0,
            scroll_target: 0,
            active: 0,
            focus: 0,
            focus_visible: false,
            focus_next_request: 0,
            focus_order: Vec::new(),
            prev_focus_order: Vec::new(),
            focus_layers: Vec::new(),
            prev_focus_layers: Vec::new(),
            modal_layer: 0,
            prev_modal_layer: 0,
            modal_fx: (0.0, 0.0, 0.0),
            modal_z: 0,
            edit_prev: false,
            hover_id_for_tooltip: 0,
            hover_start: 0.0,
            layer_stack: Vec::new(),
            current_layer: 0,
            cursor: Cursor::Arrow,
            mx: 0.0,
            my: 0.0,
            pmx: 0.0,
            pmy: 0.0,
            mouse_inside: false,
            mdown: [false; 3],
            mpressed: [false; 3],
            mreleased: [false; 3],
            click_count: 0,
            last_click_time: 0.0,
            last_click_x: 0.0,
            last_click_y: 0.0,
            scroll_dx: 0.0,
            scroll_dy: 0.0,
            direct_dx: 0.0,
            direct_dy: 0.0,
            touch_dx: 0.0,
            touch_dy: 0.0,
            touch_t: -10.0,
            wheel_x: Default::default(),
            wheel_y: Default::default(),
            kdown: [false; KEY_COUNT],
            kpressed: [0; KEY_COUNT],
            mods: 0,
            text_in: Vec::new(),
            window_focused: true,
            input_this_frame: false,
            theme: Theme::default(),
            target_theme: Theme::default(),
            mode: desc.theme,
            accent: desc.accent,
            reduced_motion: false,
            theme_t: 1.0,
            from_theme: Theme::default(),
            fonts: Vec::new(),
            roles: [-1; 5],
            glyphs: Vec::new(),
            glyph_buckets: vec![-1; 4096],
            atlas: Vec::new(),
            atlas_w: 0,
            atlas_h: 0,
            pack_x: 1,
            pack_y: 1,
            pack_row_h: 0,
            atlas_dirty: false,
            dirty_x0: 0,
            dirty_y0: 0,
            dirty_x1: 0,
            dirty_y1: 0,
            atlas_reset_pending: false,
            atlas_tex: 0,
            atlas_tex_w: 0,
            atlas_tex_h: 0,
            dl: DrawList::default(),
            clear_color: Color::TRANSPARENT,
            width_px: 0,
            height_px: 0,
            popups: Vec::new(),
            toasts: Vec::new(),
            toast_next_handle: 1,
            dialog_depth: 0,
            tooltip_id: 0,
            item_drag: Default::default(),
            edit: false,
            caret_time: 0.0,
            pb_stack: Vec::new(),
            mb_stack: Vec::new(),
            vl_depth: 0,
            acc_depth: 0,
            tree_depth: 0,
            acc_dis: [false; 32],
            tree_clicked: false,
            vl_stack: Default::default(),
            tables: Vec::new(),
            swipe_results: Vec::new(),
            reorders: Vec::new(),
            grid: None,
            drop_files: Vec::new(),
            drop_x: 0.0,
            drop_y: 0.0,
            drop_claimed: false,
            drag_hover: false,
            drag_x: 0.0,
            drag_y: 0.0,
            button_group_depth: 0,
            layer_seq: 0,
            slider_no_header: false,
            split_stack: Vec::new(),
            tf_override: false,
            today_override: None,
            tf_font: 0,
            tf_size: 0.0,
            tf_select_all: 0,
            text_fx: None,
            text_fx_base: 0,
            text_fx_line_y: 0.0,
            shape: Default::default(),
        };
        ui.theme_init(desc.theme, desc.accent);
        ui.fonts_init(!desc.no_default_fonts);
        ui
    }

    pub fn set_renderer(&mut self, r: Option<Box<dyn Renderer>>) {
        if self.atlas_tex != 0 {
            if let Some(old) = self.renderer.as_mut() {
                old.texture_destroy(self.atlas_tex);
            }
        }
        self.atlas_tex = 0;
        self.renderer = r;
        self.atlas_dirty = true;
        self.dirty_x0 = 0;
        self.dirty_y0 = 0;
        self.dirty_x1 = self.atlas_w;
        self.dirty_y1 = self.atlas_h;
    }

    pub fn set_platform(&mut self, p: Option<Box<dyn Platform>>) {
        self.platform = p;
    }

    pub fn set_viewport(&mut self, w: f32, h: f32, mut scale: f32) {
        if scale <= 0.0 {
            scale = 1.0;
        }
        if w != self.vw || h != self.vh || scale != self.scale {
            self.settle_frames = self.settle_frames.max(2);
        }
        self.vw = w;
        self.vh = h;
        self.scale = scale;
    }
    pub fn viewport_size(&self) -> Vec2 {
        vec2(self.vw, self.vh)
    }
    pub fn dpi_scale(&self) -> f32 {
        self.scale
    }
    pub fn time(&self) -> f64 {
        self.time
    }
    pub fn delta_time(&self) -> f32 {
        self.dt
    }
    pub fn frame_count(&self) -> u64 {
        self.frame
    }
    pub fn request_redraw(&mut self) {
        self.animating = true;
    }
    pub fn needs_redraw(&self) -> bool {
        self.animating || self.settle_frames > 0
    }
    /// Seconds until grail wants a frame. Negative means "only on input".
    pub fn next_wakeup(&self) -> f32 {
        self.wakeup
    }
    pub fn get_cursor(&self) -> Cursor {
        self.cursor
    }
    /// Overrides the cursor shape for this frame (call before `end_frame`).
    pub fn request_cursor(&mut self, c: Cursor) {
        self.cursor = c;
    }
    /// Asks for a frame in `seconds` (same as widgets scheduling an animation tick).
    pub fn request_wakeup(&mut self, seconds: f32) {
        self.wake_in(seconds);
    }
    /// Text typed this frame (what `input_text` queued); cleared by `end_frame`.
    pub fn typed_text(&self) -> String {
        String::from_utf8_lossy(&self.text_in).into_owned()
    }

    pub(crate) fn wake_in(&mut self, mut seconds: f32) {
        if seconds < 0.0 {
            seconds = 0.0;
        }
        if self.wakeup < 0.0 || seconds < self.wakeup {
            self.wakeup = seconds;
        }
    }
    pub(crate) fn wakeup_after(&mut self, seconds: f32) {
        self.wake_in(seconds);
    }

    // ---- state store ----

    pub(crate) fn state_entry(&mut self, id: Id) -> &mut StateEntry {
        let frame = self.frame;
        let e = self.states.entry(id).or_insert_with(|| StateEntry {
            last_frame: frame,
            rect: Rect::default(),
            has_rect: false,
            data: Vec::new(),
        });
        e.last_frame = frame;
        e
    }

    /// Persistent per id storage (zeroed on first use), like `state`.
    ///
    /// The returned reference is not tied to `self` so components can keep it
    /// while they build. It stays valid until the state is garbage collected
    /// at the end of a frame in which nothing touched it for 300 frames.
    pub(crate) fn st<T: Default + 'static>(&mut self, id: Id) -> &'static mut T {
        let e = self.state_entry(id);
        let k = match e.data.iter().position(|b| b.is::<T>()) {
            Some(k) => k,
            None => {
                e.data.push(Box::new(T::default()));
                e.data.len() - 1
            }
        };
        let p: *mut T = e.data[k].downcast_mut::<T>().unwrap();
        // SAFETY: the box is heap allocated, never replaced, and only freed by state_gc at frame
        // end (growing the Vec moves the Box pointers, not the boxes they point to)
        unsafe { &mut *p }
    }

    /// Persistent storage for your own components.
    pub fn state<T: Default + 'static>(&mut self, id: Id) -> &mut T {
        self.st::<T>(id)
    }

    pub(crate) fn prev_rect(&self, id: Id) -> Rect {
        match self.states.get(&id) {
            Some(e) if e.has_rect => e.rect,
            _ => Rect::default(),
        }
    }
    pub(crate) fn has_prev_rect(&self, id: Id) -> bool {
        matches!(self.states.get(&id), Some(e) if e.has_rect)
    }

    fn state_gc(&mut self) {
        if self.frame % 60 != 0 {
            return;
        }
        let frame = self.frame;
        self.states.retain(|_, e| frame - e.last_frame < 300);
    }

    // ---- identity ----

    fn seed(&self) -> Id {
        if self.id_depth > 0 {
            self.id_stack[self.id_depth - 1]
        } else {
            0x9E3779B9
        }
    }

    pub fn make_id(&self, s: &str) -> Id {
        let keep = s.find("###").map(|p| &s[p..]).unwrap_or(s);
        hash_str(keep, self.seed())
    }

    pub fn push_id(&mut self, s: &str) {
        let id = self.make_id(s);
        if self.id_depth < ID_STACK {
            self.auto_counter[self.id_depth] = 0;
            self.id_stack[self.id_depth] = id;
            self.id_depth += 1;
        }
    }

    pub fn push_id_int(&mut self, v: i32) {
        let id = hash(&v.to_le_bytes(), self.seed());
        if self.id_depth < ID_STACK {
            self.auto_counter[self.id_depth] = 0;
            self.id_stack[self.id_depth] = id;
            self.id_depth += 1;
        }
    }

    pub fn pop_id(&mut self) {
        if self.id_depth > 0 {
            self.id_depth -= 1;
        }
    }

    /// Runs `f` with `s` pushed on the id stack.
    pub fn id_scope<R>(&mut self, s: &str, f: impl FnOnce(&mut Ctx) -> R) -> R {
        self.push_id(s);
        let r = f(self);
        self.pop_id();
        r
    }

    pub fn last_id(&self) -> Id {
        self.last_id
    }
    pub fn last_rect(&self) -> Rect {
        self.prev_rect(self.last_id)
    }
    pub fn get_rect(&self, id: Id) -> Rect {
        self.prev_rect(id)
    }
    pub fn last_hovered(&self) -> bool {
        self.last_id != 0 && self.hot == self.last_id
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled_depth > 0
    }
    pub fn push_disabled(&mut self, d: bool) {
        if self.disabled_n < 32 {
            self.disabled_stack[self.disabled_n] = d;
            self.disabled_n += 1;
        }
        if d {
            self.disabled_depth += 1;
        }
    }
    pub fn pop_disabled(&mut self) {
        if self.disabled_n > 0 {
            self.disabled_n -= 1;
            if self.disabled_stack[self.disabled_n] {
                self.disabled_depth -= 1;
            }
        }
    }
    pub fn disabled_scope<R>(&mut self, d: bool, f: impl FnOnce(&mut Ctx) -> R) -> R {
        self.push_disabled(d);
        let r = f(self);
        self.pop_disabled();
        r
    }

    // ---- input ----

    fn poke(&mut self) {
        self.settle_frames = self.settle_frames.max(2);
        self.input_this_frame = true;
    }

    pub fn input_mouse_move(&mut self, x: f32, y: f32) {
        if x != self.mx || y != self.my || !self.mouse_inside {
            self.poke();
        }
        self.mx = x;
        self.my = y;
        self.mouse_inside = true;
    }

    pub fn input_mouse_leave(&mut self) {
        self.mouse_inside = false;
        self.mx = -1e6;
        self.my = -1e6;
        self.poke();
    }

    pub fn input_mouse_button(&mut self, b: MouseButton, down: bool) {
        let b = b as usize;
        self.poke();
        if down && !self.mdown[b] {
            self.mpressed[b] = true;
            if b == 0 {
                let t = self.time;
                let dx = self.mx - self.last_click_x;
                let dy = self.my - self.last_click_y;
                if t - self.last_click_time < 0.4 && dx * dx + dy * dy < 25.0 {
                    self.click_count += 1;
                } else {
                    self.click_count = 1;
                }
                self.last_click_time = t;
                self.last_click_x = self.mx;
                self.last_click_y = self.my;
            }
        }
        if !down && self.mdown[b] {
            self.mreleased[b] = true;
        }
        self.mdown[b] = down;
    }

    /// In lines; +dy scrolls up. A notched wheel sends whole lines and is applied as is. A precision
    /// touchpad sends fractional lines (and, on Windows, its inertia as one big event after a
    /// pause); those are smoothed over the next frames by `wheel.rs` so a swipe scrolls
    /// continuously instead of stopping and then lurching.
    pub fn input_scroll(&mut self, dx: f32, dy: f32) {
        if dx.fract() != 0.0 || dy.fract() != 0.0 {
            self.touch_t = self.time;
        }
        if self.time - self.touch_t < 1.0 {
            self.touch_dx += dx;
            self.touch_dy += dy;
        } else {
            self.scroll_dx += dx;
            self.scroll_dy += dy;
        }
        self.poke();
    }

    /// Applies a scroll as is, with no touchpad smoothing. For scripted tests whose result must not
    /// depend on the smoother.
    #[doc(hidden)]
    pub fn input_scroll_raw(&mut self, dx: f32, dy: f32) {
        self.scroll_dx += dx;
        self.scroll_dy += dy;
        self.poke();
    }

    /// Pays out the touchpad smoothers into this frame's scroll input (before the hit test, so the
    /// scroll area under the pointer is picked as for any other scroll).
    fn apply_touch_scroll(&mut self) {
        let (rx, ry) = (
            std::mem::take(&mut self.touch_dx),
            std::mem::take(&mut self.touch_dy),
        );
        let (nx, ny) = (self.scroll_dx, self.scroll_dy); // notched lines, applied as they are
        self.scroll_dx += self.wheel_x.step(self.time, rx);
        self.scroll_dy += self.wheel_y.step(self.time, ry);
        (self.direct_dx, self.direct_dy) = (nx + self.wheel_x.direct(), ny + self.wheel_y.direct());
        if self.wheel_x.busy() || self.wheel_y.busy() {
            self.wake_in(0.008);
        }
    }

    /// For a view that follows the fingers exactly (a canvas that pans and zooms, where a scroll
    /// that goes on after the fingers stop reads as the view drifting on its own): this frame's
    /// scroll as it came (see `direct_dx`), and the touchpad smoothers stopped so nothing of it
    /// is paid out later. Takes this frame's scroll, like a scroll area does.
    pub(crate) fn follow_scroll(&mut self) -> (f32, f32) {
        self.wheel_x.stop();
        self.wheel_y.stop();
        let d = (self.direct_dx, self.direct_dy);
        (
            self.scroll_dx,
            self.scroll_dy,
            self.direct_dx,
            self.direct_dy,
        ) = (0.0, 0.0, 0.0, 0.0);
        d
    }

    pub fn input_key(&mut self, key: Key, down: bool, mods: i32) {
        if down || key == Key::None {
            self.mods = mods;
        }
        self.poke();
        let k = key as usize;
        if k == 0 || k >= KEY_COUNT {
            return;
        }
        if down && self.kpressed[k] < 255 {
            self.kpressed[k] += 1;
        }
        self.kdown[k] = down;
    }

    /// Files are being dragged over the window (or the drag left: hovering false).
    pub fn input_file_hover(&mut self, hovering: bool, x: f32, y: f32) {
        self.drag_hover = hovering;
        self.drag_x = x;
        self.drag_y = y;
        if hovering {
            self.mx = x;
            self.my = y;
            self.mouse_inside = true;
        }
        self.poke();
    }

    /// Files dropped on the window at (x, y).
    pub fn input_file_drop(&mut self, paths: &[&str], x: f32, y: f32) {
        self.drag_hover = false;
        for p in paths {
            if self.drop_files.len() >= 64 {
                break;
            }
            self.drop_files.push(p.to_string());
        }
        self.drop_x = x;
        self.drop_y = y;
        self.mx = x;
        self.my = y;
        self.drop_claimed = false;
        self.poke();
    }

    /// Files dropped this frame (dropzones claim theirs first).
    pub fn dropped_file_count(&self) -> usize {
        if self.drop_claimed {
            0
        } else {
            self.drop_files.len()
        }
    }
    pub fn dropped_file(&self, index: usize) -> Option<&str> {
        self.drop_files.get(index).map(|s| s.as_str())
    }
    pub fn file_drag_active(&self) -> bool {
        self.drag_hover
    }

    pub fn input_text(&mut self, utf8: &str) {
        let n = utf8.len();
        if self.text_in.len() + n >= 256 {
            return;
        }
        for &c in utf8.as_bytes() {
            if c < 32 || c == 127 {
                continue;
            }
            self.text_in.push(c);
        }
        self.poke();
    }

    /// Whether the OS window has keyboard focus.
    pub fn is_window_focused(&self) -> bool {
        self.window_focused
    }

    pub fn input_focus(&mut self, focused: bool) {
        self.window_focused = focused;
        if !focused {
            self.kdown = [false; KEY_COUNT];
            for i in 0..3 {
                if self.mdown[i] {
                    self.mreleased[i] = true;
                }
                self.mdown[i] = false;
            }
            self.mods = 0;
        }
        self.poke();
    }

    pub fn key_pressed(&self, k: Key) -> bool {
        let k = k as usize;
        k > 0 && k < KEY_COUNT && self.kpressed[k] > 0
    }
    pub fn key_down(&self, k: Key) -> bool {
        let k = k as usize;
        k > 0 && k < KEY_COUNT && self.kdown[k]
    }
    pub fn key_mods(&self) -> i32 {
        self.mods
    }
    pub fn shortcut(&self, mods: i32, key: Key) -> bool {
        let relevant = MOD_SHIFT | MOD_CTRL | MOD_ALT | MOD_SUPER;
        self.key_pressed(key) && (self.mods & relevant) == mods
    }
    /// Wheel movement this frame in lines (+y is up).
    pub fn scroll_delta(&self) -> Vec2 {
        vec2(self.scroll_dx, self.scroll_dy)
    }
    pub fn mouse_pos(&self) -> Vec2 {
        vec2(self.mx, self.my)
    }
    pub fn mouse_down(&self, b: MouseButton) -> bool {
        self.mdown[b as usize]
    }
    pub fn mouse_clicked(&self, b: MouseButton) -> bool {
        self.mpressed[b as usize]
    }
    pub fn wants_keyboard(&self) -> bool {
        self.edit
    }
    pub fn wants_mouse(&self) -> bool {
        self.hot != 0 || self.active != 0
    }

    pub(crate) fn set_cursor(&mut self, c: Cursor) {
        self.cursor = c;
    }

    // ---- interaction ----

    fn compute_hot(&mut self) {
        self.hot = 0;
        self.hot_layer = 0;
        self.scroll_target = 0;
        if !self.mouse_inside {
            return;
        }
        let mut found_hot = false;
        let mut fits = false;
        let want_x =
            self.scroll_dx != 0.0 || ((self.mods & MOD_SHIFT) != 0 && self.scroll_dy != 0.0);
        let want_y = self.scroll_dy != 0.0 && !want_x;
        let (mx, my) = (self.mx, self.my);
        let mut i = self.prev_hits.len() as i32 - 1;
        while i >= 0 {
            let h = self.prev_hits[i as usize];
            i -= 1;
            if !rect_contains(h.rect, mx, my) {
                continue;
            }
            use crate::layout::*;
            if (h.flags & (NF_SCROLL_X | NF_SCROLL_Y)) != 0 && !fits {
                let ss = self.st::<crate::widgets::ScrollState>(h.id);
                let can = (want_x
                    && (h.flags & NF_SCROLL_X) != 0
                    && ss.content_w > ss.view_w + 0.5)
                    || (want_y && (h.flags & NF_SCROLL_Y) != 0 && ss.content_h > ss.view_h + 0.5);
                if self.scroll_target == 0 || can {
                    self.scroll_target = h.id;
                }
                fits = can || (!want_x && !want_y);
            }
            if !found_hot && (h.flags & (NF_INTERACTIVE | NF_BLOCKER | NF_HIT_OPAQUE)) != 0 {
                if (h.flags & NF_INTERACTIVE) != 0 {
                    self.hot = h.id;
                }
                self.hot_layer = h.layer;
                found_hot = true;
            }
            if (h.flags & NF_BLOCKER) != 0 {
                break;
            }
            if found_hot && fits {
                break;
            }
        }
    }

    pub(crate) fn interact(&mut self, id: Id, flags: i32) -> Interact {
        let mut r = Interact::default();
        if self.is_disabled() {
            if self.focus == id {
                self.focus = 0;
            }
            if self.active == id {
                self.active = 0;
            }
            return r;
        }
        if flags & IF_FOCUSABLE != 0 {
            self.focus_layers.push(self.current_layer);
            self.focus_order.push(id);
            if self.focus_next_request == id {
                self.focus = id;
                self.focus_next_request = 0;
            }
        }
        let hovered = self.hot == id && (self.active == 0 || self.active == id);
        r.hovered = hovered;
        if hovered && self.mpressed[0] {
            self.active = id;
            if flags & IF_FOCUSABLE != 0 {
                self.focus = id;
                self.focus_visible = false;
            } else if flags & IF_KEEP_FOCUS == 0 {
                self.focus = 0;
            }
            if self.click_count >= 2 {
                r.double_clicked = true;
            }
        }
        if hovered && self.mpressed[1] {
            r.right_clicked = true;
        }
        r.active = self.active == id;
        r.pressed =
            r.active && (self.mdown[0] || self.mpressed[0]) && (hovered || (flags & IF_DRAG) != 0);
        if self.active == id && self.mreleased[0] {
            r.released = true;
            if hovered {
                r.clicked = true;
            }
        }
        r.focused = self.focus == id;
        let mut my_z = 0;
        for p in &self.popups {
            if p.id == self.current_layer {
                my_z = p.z;
            }
        }
        let covered = self.popups.iter().any(|p| p.open && p.z > my_z);
        if r.focused
            && !self.focus_visible
            && !covered
            && flags & IF_TEXT == 0
            && (self.key_pressed(Key::Enter)
                || self.key_pressed(Key::Space)
                || self.key_pressed(Key::Left)
                || self.key_pressed(Key::Right)
                || self.key_pressed(Key::Up)
                || self.key_pressed(Key::Down)
                || self.key_pressed(Key::Home)
                || self.key_pressed(Key::End))
        {
            self.focus_visible = true;
        }
        r.focus_visible = r.focused && self.focus_visible;
        if r.focused
            && self.focus_visible
            && flags & IF_TEXT == 0
            && (self.key_pressed(Key::Enter) || self.key_pressed(Key::Space))
        {
            r.clicked = true;
            r.keyboard_activate = true;
        }
        if hovered && self.active == 0 {
            self.hover_id_for_tooltip = id;
        }
        r
    }

    pub(crate) fn mark_interactive(&mut self, node: i32, flags: i32) {
        let n = &mut self.nodes[node as usize];
        n.flags |= crate::layout::NF_INTERACTIVE;
        if flags & IF_FOCUSABLE != 0 {
            n.flags |= crate::layout::NF_FOCUSABLE;
        }
    }

    // ---- animation ----

    pub(crate) fn spring(
        &mut self,
        s: &mut Spring,
        target: f32,
        (mut duration, bounce): (f32, f32),
    ) -> f32 {
        let motion = self.theme.motion;
        if motion <= 0.0 || self.frame <= 1 {
            s.x = target;
            s.v = 0.0;
            return target;
        }
        duration *= motion;
        let w = 2.0 * PI / duration;
        let k = w * w;
        let c = 2.0 * (1.0 - bounce) * w;
        let mut dt = self.dt;
        if dt > 0.1 {
            dt = 0.1;
        }
        let mut steps = (dt / (1.0f32 / 240.0)).ceil() as i32;
        if steps < 1 {
            steps = 1;
        }
        let h = dt / steps as f32;
        for _ in 0..steps {
            let a = -k * (s.x - target) - c * s.v;
            s.v += a * h;
            s.x += s.v * h;
        }
        let eps = 0.002 + 0.0005 * target.abs();
        if (s.x - target).abs() < eps && s.v.abs() < eps * 10.0 {
            s.x = target;
            s.v = 0.0;
        } else {
            self.animating = true;
        }
        s.x
    }

    pub(crate) fn tween(&mut self, x: &mut f32, target: f32, mut duration: f32) -> f32 {
        let motion = self.theme.motion;
        if motion <= 0.0 || self.frame <= 1 {
            *x = target;
            return target;
        }
        duration *= motion;
        let a = 1.0 - (-self.dt * 4.6 / duration).exp();
        *x += (target - *x) * a;
        if (*x - target).abs() < 0.002 {
            *x = target;
        } else {
            self.animating = true;
        }
        *x
    }

    /// Smooth, no overshoot.
    pub fn animate(&mut self, id: Id, target: f32) -> f32 {
        self.animate_spring(id, target, 0.4, 0.0)
    }

    pub fn animate_spring(&mut self, id: Id, target: f32, duration: f32, bounce: f32) -> f32 {
        #[derive(Default)]
        struct AnimState {
            s: Spring,
            init: bool,
        }
        let st = self.st::<AnimState>(id ^ 0xA11A11);
        if !st.init {
            st.s.x = target;
            st.init = true;
        }
        self.spring(&mut st.s, target, (duration, bounce))
    }

    // ---- frame ----

    pub fn begin_frame(&mut self, mut dt: f32) {
        if self.in_frame {
            self.end_frame();
        }
        if dt < 0.0 {
            dt = 0.0;
        }
        if dt > 0.25 {
            dt = 0.25;
        }
        self.in_frame = true;
        self.dt = dt;
        self.time += dt as f64;
        self.frame += 1;
        self.animating = false;
        self.wakeup = -1.0;
        self.cursor = Cursor::Arrow;
        if self.settle_frames > 0 {
            self.settle_frames -= 1;
        }

        self.arena.clear();

        std::mem::swap(&mut self.prev_hits, &mut self.hits);
        self.hits.clear();
        std::mem::swap(&mut self.prev_focus_order, &mut self.focus_order);
        std::mem::swap(&mut self.prev_focus_layers, &mut self.focus_layers);
        self.focus_order.clear();
        self.focus_layers.clear();
        self.prev_modal_layer = self.modal_layer;
        self.modal_layer = 0;
        self.modal_z = 0;

        self.apply_touch_scroll();
        self.compute_hot();
        if self.active != 0 && !self.mdown[0] && !self.mreleased[0] && !self.mpressed[0] {
            self.active = 0;
        }

        if self.key_pressed(Key::Tab)
            && (self.mods & MOD_CTRL) == 0
            && !self.prev_focus_order.is_empty()
        {
            let mut cand: Vec<Id> = Vec::new();
            let mut cur = -1i32;
            for i in 0..self.prev_focus_order.len() {
                if self.prev_modal_layer != 0 && self.prev_focus_layers[i] != self.prev_modal_layer
                {
                    continue;
                }
                if self.prev_focus_order[i] == self.focus {
                    cur = cand.len() as i32;
                }
                cand.push(self.prev_focus_order[i]);
            }
            let n = cand.len() as i32;
            if n > 0 {
                let dir = if self.mods & MOD_SHIFT != 0 { -1 } else { 1 };
                let idx = if cur < 0 {
                    if dir > 0 {
                        0
                    } else {
                        n - 1
                    }
                } else {
                    (cur + dir + n) % n
                };
                self.focus = cand[idx as usize];
                self.focus_visible = true;
            }
            self.kpressed[Key::Tab as usize] = 0;
        }
        if self.mpressed[0] && self.hot == 0 {
            self.focus = 0;
        }

        self.theme_update();
        self.fonts_begin_frame();
        self.draw_reset();

        self.nodes.clear();
        self.float_roots.clear();
        self.parents.clear();
        self.id_depth = 0;
        self.auto_counter[0] = 0;
        self.disabled_depth = 0;
        self.disabled_n = 0;
        self.layer_stack.clear();
        self.current_layer = 0;
        self.last_node = -1;
        self.last_id = 0;
        self.hover_id_for_tooltip = 0;
        self.edit = false;

        let root = self.node_new(hash_str("#root", 0));
        {
            let r = &mut self.nodes[root as usize];
            r.w = px(self.vw);
            r.h = px(self.vh);
            r.dir = Dir::Column as u8;
            r.flags |= crate::layout::NF_CLIP;
        }
        self.open(root);

        self.widgets_begin_frame();
    }

    pub fn end_frame(&mut self) {
        if !self.in_frame {
            return;
        }
        self.widgets_end_frame();
        while !self.parents.is_empty() {
            self.close();
        }

        self.layout();
        self.paint();

        self.edit_prev = self.edit;
        if self.edit {
            let w = 0.53 - ((self.time - self.caret_time) % 0.53) as f32;
            self.wake_in(w);
        }

        self.mpressed = [false; 3];
        self.mreleased = [false; 3];
        self.scroll_dx = 0.0;
        self.scroll_dy = 0.0;
        (self.direct_dx, self.direct_dy) = (0.0, 0.0);
        self.kpressed = [0; KEY_COUNT];
        self.text_in.clear();
        self.input_this_frame = false;
        self.drop_files.clear();
        self.drop_claimed = false;

        let cursor = self.cursor;
        if let Some(p) = self.platform.as_mut() {
            p.set_cursor(cursor);
        }

        self.state_gc();
        self.fonts_upload();

        self.width_px = (self.vw * self.scale + 0.5) as i32;
        self.height_px = (self.vh * self.scale + 0.5) as i32;
        self.clear_color = self.theme.colors[Token::Background as usize];
        self.in_frame = false;
    }

    /// Valid after `end_frame` until the next `begin_frame`.
    pub fn draw_data(&self) -> DrawData<'_> {
        DrawData {
            vertices: &self.dl.vtx,
            indices: &self.dl.idx,
            commands: &self.dl.cmd,
            width_px: self.width_px,
            height_px: self.height_px,
            clear_color: self.clear_color,
            font_atlas: self.atlas_tex,
        }
    }

    // ---- frame text arena ----

    /// Copies text into the frame arena; returns (start, len).
    pub(crate) fn arena_str(&mut self, s: &[u8]) -> (u32, u32) {
        let start = self.arena.len() as u32;
        self.arena.extend_from_slice(s);
        (start, s.len() as u32)
    }
}

/// C printf with one numeric argument: "$%.0fk", "%.1f%%", "%02d", "%g".
/// Supports flags `-+ 0`, width, precision and the conversions f F d i u g %.
pub(crate) fn cfmt(fmt: &str, v: f64) -> String {
    let b = fmt.as_bytes();
    let mut out = String::with_capacity(fmt.len() + 12);
    let mut i = 0;
    let mut lit = 0;
    while i < b.len() {
        if b[i] != b'%' {
            i += 1;
            continue;
        }
        out.push_str(&fmt[lit..i]);
        i += 1;
        if i < b.len() && b[i] == b'%' {
            out.push('%');
            i += 1;
            lit = i;
            continue;
        }
        let (mut left, mut plus, mut space, mut zero) = (false, false, false, false);
        while i < b.len() && matches!(b[i], b'-' | b'+' | b' ' | b'0' | b'#') {
            match b[i] {
                b'-' => left = true,
                b'+' => plus = true,
                b' ' => space = true,
                b'0' => zero = true,
                _ => {}
            }
            i += 1;
        }
        let mut width = 0usize;
        while i < b.len() && b[i].is_ascii_digit() {
            width = width * 10 + (b[i] - b'0') as usize;
            i += 1;
        }
        let mut prec: Option<usize> = None;
        if i < b.len() && b[i] == b'.' {
            i += 1;
            let mut p = 0;
            while i < b.len() && b[i].is_ascii_digit() {
                p = p * 10 + (b[i] - b'0') as usize;
                i += 1;
            }
            prec = Some(p);
        }
        while i < b.len() && matches!(b[i], b'l' | b'h') {
            i += 1;
        }
        let conv = if i < b.len() { b[i] } else { b'f' };
        i += 1;
        lit = i;
        if width == 0 && !plus && !space && !matches!(conv, b'd' | b'i' | b'u' | b'g' | b'G') {
            // plain "%.Nf": same text as the general path below, without the temporary strings
            use std::fmt::Write;
            let _ = write!(out, "{:.*}", prec.unwrap_or(6), v);
            continue;
        }
        let body = match conv {
            b'd' | b'i' | b'u' => {
                let n = v as i64;
                let d = format!("{:0p$}", n.unsigned_abs(), p = prec.unwrap_or(1));
                if n < 0 {
                    format!("-{d}")
                } else {
                    d
                }
            }
            b'g' | b'G' => fmt_g(v),
            _ => format!("{:.*}", prec.unwrap_or(6), v),
        };
        let (neg, mut s) = match body.strip_prefix('-') {
            Some(d) => (true, d.to_string()),
            None => (false, body),
        };
        let sign = if neg {
            "-"
        } else if plus {
            "+"
        } else if space {
            " "
        } else {
            ""
        };
        let len = sign.len() + s.len();
        if len < width {
            let pad = width - len;
            if left {
                s = format!("{sign}{s}{}", " ".repeat(pad));
            } else if zero {
                s = format!("{sign}{}{s}", "0".repeat(pad));
            } else {
                s = format!("{}{sign}{s}", " ".repeat(pad));
            }
        } else {
            s = format!("{sign}{s}");
        }
        out.push_str(&s);
    }
    out.push_str(&fmt[lit..]);
    out
}

/// C printf "%g" (6 significant digits, trailing zeros removed).
pub(crate) fn fmt_g(v: f64) -> String {
    if v == 0.0 {
        return if v.is_sign_negative() {
            "-0".into()
        } else {
            "0".into()
        };
    }
    if !v.is_finite() {
        return if v.is_nan() {
            "nan".into()
        } else if v > 0.0 {
            "inf".into()
        } else {
            "-inf".into()
        };
    }
    let p = 6i32;
    let e_str = format!("{:.*e}", (p - 1) as usize, v);
    let (mant, exp) = e_str.split_once('e').unwrap();
    let x: i32 = exp.parse().unwrap();
    let strip = |s: &str| -> String {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s.to_string()
        }
    };
    if x < -4 || x >= p {
        format!(
            "{}e{}{:02}",
            strip(mant),
            if x < 0 { '-' } else { '+' },
            x.abs()
        )
    } else {
        strip(&format!("{:.*}", (p - 1 - x) as usize, v))
    }
}

#[cfg(test)]
mod tests {
    use super::{cfmt, fmt_g};
    #[test]
    fn g_format() {
        assert_eq!(fmt_g(42.0), "42");
        assert_eq!(fmt_g(0.5), "0.5");
        assert_eq!(fmt_g(1234567.0), "1.23457e+06");
        assert_eq!(fmt_g(0.0001), "0.0001");
        assert_eq!(fmt_g(0.00001), "1e-05");
        assert_eq!(fmt_g(3.14159265), "3.14159");
        assert_eq!(cfmt("$%.0fk", 58.0), "$58k");
        assert_eq!(cfmt("%.0f%%", 46.4), "46%");
        assert_eq!(cfmt("%02d", 7.0), "07");
        assert_eq!(cfmt("%5.1f|", -2.25), " -2.2|");
        assert_eq!(cfmt("%-4d|", 3.0), "3   |");
        assert_eq!(cfmt("%.0f", -0.4), "-0");
        assert_eq!(fmt_g(100000.0), "100000");
    }
}
