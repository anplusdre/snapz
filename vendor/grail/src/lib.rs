#![deny(warnings)]
//! grail: a standalone, pure Rust immediate mode UI library. It has its own
//! layout, draw list and software rasterizer, plus a port of stb_truetype for
//! glyphs, and renders pixel for pixel the same on every platform.
//!
//! ```no_run
//! use grail::*;
//! let mut ui = Ctx::new(&CtxDesc::default());
//! ui.set_viewport(420.0, 300.0, 2.0);
//! let mut on = true;
//! ui.begin_frame(1.0 / 60.0);
//! ui.column(Boxed { pad: 32.0, gap: 16.0, ..Default::default() }, |ui| {
//!     ui.heading("Hello, grail", 2);
//!     ui.switch("Notifications", &mut on);
//!     if ui.button("Click me", ButtonOpts { variant: ButtonVariant::Primary, ..Default::default() }) {}
//! });
//! ui.end_frame();
//! ```
#![allow(
    clippy::needless_range_loop,
    clippy::too_many_arguments,
    clippy::collapsible_else_if
)]

mod ctx;
pub mod icons;
mod pad;
mod theme;
mod truetype;
mod wheel;
pub use pad::{Density, Pad, Pads};
pub use theme::mix;
mod actions;
mod ai;
#[cfg(feature = "app")]
pub mod app;
#[cfg(feature = "text-shaping")]
mod bidi;
#[cfg(feature = "text-shaping")]
mod bidi_data;
mod charts;
mod chrome;
mod code;
mod controls;
mod curves;
mod data;
#[cfg(feature = "app")]
mod dialogs;
mod disclosure;
mod draw;
mod extras;
mod flame;
mod grid;
mod hex;
pub mod image;
mod item_drag;
#[cfg(feature = "text-shaping")]
mod joining_data;
mod layout;
mod markdown;
mod media;
mod motion;
mod nodes;
pub(crate) mod overlay;
mod pickers;
mod planning;
pub mod png;
#[cfg(feature = "gl")]
pub mod render_gl;
pub mod render_sw;
#[cfg(feature = "text-shaping")]
mod shape;
#[cfg(all(test, feature = "text-shaping"))]
mod shape_tests;
mod social;
mod text;
mod text_shape;
mod textedit;
mod titlebar;
mod tools;
#[cfg(feature = "app")]
mod tray;
mod viz;
mod widgets;
#[cfg(feature = "app")]
pub use app::{file_dialog, run, AppDesc, RendererKind};
#[cfg(feature = "app")]
pub use dialogs::{open_url, FileDialogKind, FileDialogOpts};
pub use item_drag::DropState;
pub use markdown::{Markdown, MarkdownColors, MarkdownOpts};
pub use titlebar::{TitleBar, TitleBarOpts, TITLE_BAR_HEIGHT};

pub use actions::{
    key_name, shortcut_label, ConfirmOpts, InlineEditOpts, KeyCombo, MoneyOpts, Reaction,
    ScrubOpts, ShortcutRecorderOpts, SpeedAction, SpeedDialOpts, SplitButtonOpts, Status,
    StatusButtonOpts, SwipeAction, ToggleGroupOpts, UserMenuOpts,
};
pub use ai::{
    AgentPlanOpts, AgentStatusOpts, ComposerGlass, ComposerOpts, ContextOpts, Model,
    ModelPickerOpts, PlanStep, PromptSuggestion, ReasoningOpts, ResponseActionsOpts, Source,
    TaskStatus, ToolCallOpts, VoiceOrbOpts, VoiceState, COMPOSER_ATTACH, COMPOSER_MODEL,
    COMPOSER_REMOVE, COMPOSER_SEND, COMPOSER_STOP, RESPONSE_COPY, RESPONSE_DOWN,
    RESPONSE_REGENERATE, RESPONSE_SHARE, RESPONSE_UP,
};
pub use charts::{ChartOpts, Series};
pub use chrome::{
    DocTab, DocTabsOpts, DocTabsResult, MenuBarMenuOpts, MenuBarOpts, StatusBarOpts,
    StatusItemOpts, StatusProgressOpts, ToolOpts, ToolbarOpts,
};
pub use code::{CodeOpts, JsonOpts};
pub use controls::{
    ChipOpts, NavOpts, ScrollBarOpts, SegmentedOpts, SliderOpts, TabsOpts, TabsVariant,
};
pub use ctx::Ctx;
pub use curves::{
    curve_eval, gradient_eval, CurveKey, CurveOpts, CurveResult, GradientOpts, GradientResult,
    GradientStop, CURVE_FREE, CURVE_LINEAR, CURVE_SMOOTH, CURVE_STEP,
};
pub use data::{ListItemOpts, TableColumn, TableOpts, TableSort, TreeGuideOpts, TreeOpts};
pub use disclosure::{
    BannerOpts, CheckStep, ChecklistOpts, ConfirmPopoverOpts, CountdownOpts, ExpandableCardOpts,
    ExpandableTextOpts, HoverCardOpts, TocItem,
};
pub use extras::{Choice, HoldOpts, RadioCardsOpts, TagOpts, TimelineOpts};
pub use flame::{flame_sort, FlameOpts, FlameResult, FlameSpan, FlameView};
pub use grid::{FilterField, GridColumn, GridOpts};
pub use hex::{HexRange, HexResult, HexSelection, HexViewOpts};
pub use media::{CardStackOpts, CarouselOpts, CompareOpts, CounterOpts, TickerItem, TickerOpts};
pub use motion::{
    DockItemOpts, DockOpts, GradientTextOpts, LoaderOpts, LoaderStyle, NowPlaying, NowPlayingOpts,
    SpotlightOpts, TabBarItem, TabBarOpts, TextFxOpts, TileOpts, WaveformOpts, PLAYER_NEXT,
    PLAYER_PREV, PLAYER_SEEK, PLAYER_TOGGLE,
};
pub use nodes::{
    LinkEnd, LinkShape, LinkStyle, NodeEditorOpts, NodeOpts, NodeView, PinOpts, PinSide,
};
pub use overlay::{
    date_today, Command, Date, DateOpts, DialogOpts, MenuItemOpts, MenuOpts, SelectOpts, SheetOpts,
    Side, ToastOpts,
};
pub use pickers::{
    date_from_days, date_to_days, path_has_extension, DateRange, DateRangeOpts, DropzoneOpts,
    HistogramOpts, MultiSelectOpts, RulerOpts, SignatureOpts, TimeOpts, WheelOpts,
};
pub use planning::{
    local_hms, CalEvent, GanttOpts, GanttTask, KanbanColumnOpts, KanbanMove, MonthEvent, MonthHit,
    MonthOpts, TimeLane, TimeLanesOpts, TimeLanesResp, TimeSeg, WeekOpts,
};
pub use render_sw::SwRenderer;
pub use social::{ChatOpts, CommentOpts, PresenceUser, COMMENT_LIKE, COMMENT_REPLY};
pub use textedit::{InputOpts, NumberOpts};
pub use tools::{
    InspectorOpts, LogBuffer, LogLevel, LogLine, LogViewOpts, PropOpts, LOG_LEVEL_COUNT,
};
pub use viz::{
    BarListOpts, CalendarHeatmapOpts, FunnelOpts, HeatmapOpts, RadarOpts, RingsOpts, SankeyLink,
    SankeyOpts, ScatterOpts, ScatterSeries, SplitBarOpts, TreemapOpts, VizItem, WaffleOpts,
};
pub use widgets::{
    CanvasResult, ImageOpts, MetricOpts, PanelEdge, PanelFold, PanelSplitOpts, PanelState,
    SplitOpts,
};

/// Identity of a component (FNV-1a hash of its label or id string).
pub type Id = u32;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}
pub const fn vec2(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

/// A color, or a semantic token (see [`Token`]) that resolves through the theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const TRANSPARENT: Color = Color {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
        Color { r, g, b, a }
    }
    /// 0xRRGGBB, opaque.
    pub const fn hex(v: u32) -> Color {
        Color {
            r: (v >> 16) as u8,
            g: (v >> 8) as u8,
            b: v as u8,
            a: 255,
        }
    }
    /// 0xRRGGBBAA.
    pub const fn hexa(v: u32) -> Color {
        Color {
            r: (v >> 24) as u8,
            g: (v >> 16) as u8,
            b: (v >> 8) as u8,
            a: v as u8,
        }
    }
    /// A theme token as a color value: it follows light/dark and the accent.
    pub const fn token(t: Token) -> Color {
        Color {
            r: t as u8,
            g: 0xC5,
            b: 0x1D,
            a: 0,
        }
    }
    pub const BACKGROUND: Color = Color::token(Token::Background);
    pub const SURFACE: Color = Color::token(Token::Surface);
    pub const SURFACE_RAISED: Color = Color::token(Token::SurfaceRaised);
    pub const SURFACE_MUTED: Color = Color::token(Token::SurfaceMuted);
    pub const FOREGROUND: Color = Color::token(Token::Foreground);
    pub const TEXT_SECONDARY: Color = Color::token(Token::TextSecondary);
    pub const TEXT_MUTED: Color = Color::token(Token::TextMuted);
    pub const BORDER: Color = Color::token(Token::Border);
    pub const BORDER_SUBTLE: Color = Color::token(Token::BorderSubtle);
    pub const BORDER_STRONG: Color = Color::token(Token::BorderStrong);
    pub const ACCENT: Color = Color::token(Token::Accent);
    pub const ACCENT_STRONG: Color = Color::token(Token::AccentStrong);
    pub const ACCENT_SUBTLE: Color = Color::token(Token::AccentSubtle);
    pub const ACCENT_FOREGROUND: Color = Color::token(Token::AccentForeground);
    pub const SUCCESS: Color = Color::token(Token::Success);
    pub const WARNING: Color = Color::token(Token::Warning);
    pub const DANGER: Color = Color::token(Token::Danger);
    pub const INFO: Color = Color::token(Token::Info);
    pub const HOVER: Color = Color::token(Token::Hover);
    pub const SCRIM: Color = Color::token(Token::Scrim);
    pub const fn series(n: usize) -> Color {
        Color {
            r: Token::Series1 as u8 + (n % 6) as u8,
            g: 0xC5,
            b: 0x1D,
            a: 0,
        }
    }
    #[inline]
    pub(crate) fn is_token(self) -> bool {
        self.a == 0 && self.g == 0xC5 && self.b == 0x1D && self.r != 0
    }
    /// Set: opaque-ish or a token (zero means "use the default").
    #[inline]
    pub(crate) fn is_set(self) -> bool {
        self.a != 0 || self.is_token()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Token {
    None = 0,
    Background,
    Surface,
    SurfaceRaised,
    SurfaceMuted,
    Foreground,
    TextSecondary,
    TextMuted,
    Border,
    BorderSubtle,
    BorderStrong,
    Accent,
    AccentStrong,
    AccentSubtle,
    AccentForeground,
    Success,
    Warning,
    Danger,
    Info,
    ControlOn,
    ControlGlyph,
    ControlTrack,
    ControlTrackHover,
    ControlThumb,
    ControlThumbOn,
    Hover,
    Active,
    Scrim,
    FocusRing,
    Series1,
    Series2,
    Series3,
    Series4,
    Series5,
    Series6,
}
pub const TOKEN_COUNT: usize = 35;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeMode {
    #[default]
    Light = 0,
    Dark = 1,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Accent {
    #[default]
    Neutral = 0,
    Violet,
    Blue,
    Green,
    Amber,
    Orange,
    Coral,
    Rose,
}
pub const ACCENT_COUNT: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Neutral = 0,
    Info,
    Success,
    Warning,
    Danger,
    Violet,
    Teal,
    Rose,
    Accent,
}

pub type Font = i32;
pub const FONT_BODY: Font = 0;
pub const FONT_MEDIUM: Font = 1;
pub const FONT_DISPLAY: Font = 2;
pub const FONT_MONO: Font = 3;
pub const FONT_ICONS: Font = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SizeKind {
    #[default]
    Fit = 0,
    Grow,
    Fixed,
    Percent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub kind: SizeKind,
    pub value: f32,
}
pub const FIT: Size = Size {
    kind: SizeKind::Fit,
    value: 0.0,
};
pub const FILL: Size = Size {
    kind: SizeKind::Grow,
    value: 1.0,
};
pub const fn grow(w: f32) -> Size {
    Size {
        kind: SizeKind::Grow,
        value: w,
    }
}
pub const fn px(v: f32) -> Size {
    Size {
        kind: SizeKind::Fixed,
        value: v,
    }
}
/// 0..100 of the parent.
pub const fn pct(p: f32) -> Size {
    Size {
        kind: SizeKind::Percent,
        value: p,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dir {
    #[default]
    Column = 0,
    Row,
    Stack,
    Grid,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Default = 0,
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Justify {
    #[default]
    Start = 0,
    Center,
    End,
    Between,
    Around,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Elevation {
    #[default]
    None = 0,
    Resting,
    Raised,
    Floating,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextAlign {
    #[default]
    Left = 0,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    #[default]
    Default = 0,
    Secondary,
    Primary,
    Outline,
    Ghost,
    Danger,
    Link,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ControlSize {
    #[default]
    Md = 0,
    Sm,
    Lg,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    #[default]
    BottomStart = 0,
    Bottom,
    BottomEnd,
    TopStart,
    Top,
    TopEnd,
    RightStart,
    LeftStart,
    Right,
    Left,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left = 0,
    Right = 1,
    Middle = 2,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    #[default]
    Arrow = 0,
    Hand,
    Text,
    ResizeEw,
    ResizeNs,
    ResizeNwse,
    ResizeNesw,
    Move,
    NotAllowed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Key {
    None = 0,
    Tab,
    Enter,
    Escape,
    Backspace,
    Delete,
    Space,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    Num0,
    Num1,
    Num2,
    Num3,
    Num4,
    Num5,
    Num6,
    Num7,
    Num8,
    Num9,
    Minus,
    Equal,
    Comma,
    Period,
    Slash,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
}
pub const KEY_COUNT: usize = 68;

pub const MOD_SHIFT: i32 = 1;
pub const MOD_CTRL: i32 = 2;
pub const MOD_ALT: i32 = 4;
pub const MOD_SUPER: i32 = 8;
#[cfg(target_os = "macos")]
pub const MOD_PRIMARY: i32 = MOD_SUPER;
#[cfg(not(target_os = "macos"))]
pub const MOD_PRIMARY: i32 = MOD_CTRL;

/// Result flags of text fields.
pub const CHANGED: i32 = 1;
pub const SUBMITTED: i32 = 2;
pub const FOCUSED: i32 = 4;
pub const BLURRED: i32 = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Corners {
    pub tl: f32,
    pub tr: f32,
    pub br: f32,
    pub bl: f32,
}
pub const fn corners(r: f32) -> Corners {
    Corners {
        tl: r,
        tr: r,
        br: r,
        bl: r,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shadow {
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub alpha: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub colors: [Color; TOKEN_COUNT],
    pub tone_sky: Color,
    pub tone_teal: Color,
    pub tone_green: Color,
    pub tone_amber: Color,
    pub tone_rose: Color,
    pub tone_orchid: Color,
    pub tone_violet: Color,
    pub radius_control: f32,
    pub radius_panel: f32,
    pub radius_surface: f32,
    pub control_sm: f32,
    pub control_md: f32,
    pub control_lg: f32,
    pub text_xs: f32,
    pub text_sm: f32,
    pub text_body: f32,
    pub text_lg: f32,
    pub heading: [f32; 4],
    pub shadow_resting: [Shadow; 2],
    pub shadow_raised: [Shadow; 2],
    pub shadow_floating: [Shadow; 2],
    /// 1 = normal, 0 = reduced motion, >1 slow motion.
    pub motion: f32,
    pub font_scale: f32,
    /// spacing and control heights of every component; `Default` is the built-in look
    pub density: Density,
    /// per-part padding overrides, all unset by default
    pub pads: Pads,
    /// the border of floating layers (dialogs, sheets, popovers, menus, toasts, the command palette); unset: the
    /// Border token in dark mode, a faint black hairline in light mode
    pub float_border: Option<Color>,
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            colors: [Color::TRANSPARENT; TOKEN_COUNT],
            tone_sky: Color::TRANSPARENT,
            tone_teal: Color::TRANSPARENT,
            tone_green: Color::TRANSPARENT,
            tone_amber: Color::TRANSPARENT,
            tone_rose: Color::TRANSPARENT,
            tone_orchid: Color::TRANSPARENT,
            tone_violet: Color::TRANSPARENT,
            radius_control: 0.0,
            radius_panel: 0.0,
            radius_surface: 0.0,
            control_sm: 0.0,
            control_md: 0.0,
            control_lg: 0.0,
            text_xs: 0.0,
            text_sm: 0.0,
            text_body: 0.0,
            text_lg: 0.0,
            heading: [0.0; 4],
            shadow_resting: [Shadow::default(); 2],
            shadow_raised: [Shadow::default(); 2],
            shadow_floating: [Shadow::default(); 2],
            motion: 0.0,
            font_scale: 0.0,
            density: Density::Default,
            pads: Pads::default(),
            float_border: None,
        }
    }
}

pub type Texture = usize;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureFormat {
    R8 = 1,
    Rgba8 = 4,
}

pub const SHADE_TEXT: f32 = 0.0;
pub const SHADE_RRECT: f32 = 1.0;
pub const SHADE_SHADOW: f32 = 2.0;
pub const SHADE_IMAGE: f32 = 3.0;
pub const SHADE_SOLID: f32 = 4.0;

#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Vertex {
    pub x: f32,
    pub y: f32,
    pub u: f32,
    pub v: f32,
    pub lx: f32,
    pub ly: f32,
    pub hw: f32,
    pub hh: f32,
    pub r_tl: f32,
    pub r_tr: f32,
    pub r_br: f32,
    pub r_bl: f32,
    pub border: f32,
    pub mode: f32,
    pub color: Color,
    pub border_color: Color,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DrawCmd {
    pub clip: Rect,
    pub texture: Texture,
    pub index_offset: u32,
    pub index_count: u32,
    /// > 0: not a triangle batch but a backdrop blur of the pixels already drawn inside `clip`
    /// (gaussian sigma in device pixels). The GL and software renderers implement it.
    pub blur: f32,
    /// with `blur`: the blurred area's corner radius (device pixels); outside the rounded corners stays sharp
    pub blur_radius: f32,
}

/// What a renderer consumes. Valid after `end_frame` until the next `begin_frame`.
pub struct DrawData<'a> {
    pub vertices: &'a [Vertex],
    pub indices: &'a [u32],
    pub commands: &'a [DrawCmd],
    pub width_px: i32,
    pub height_px: i32,
    pub clear_color: Color,
    pub font_atlas: Texture,
}

/// How grail talks to a renderer about textures.
pub trait Renderer {
    fn texture_create(
        &mut self,
        w: i32,
        h: i32,
        fmt: TextureFormat,
        pixels: Option<&[u8]>,
    ) -> Texture;
    fn texture_update(
        &mut self,
        tex: Texture,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        pixels: &[u8],
        stride: i32,
    );
    fn texture_destroy(&mut self, tex: Texture);
}

/// Platform services (clipboard, cursor). The app layer sets these.
pub trait Platform {
    fn set_clipboard(&mut self, _text: &str) {}
    fn get_clipboard(&mut self) -> Option<String> {
        None
    }
    fn set_cursor(&mut self, _cursor: Cursor) {}
    fn set_text_input_rect(&mut self, _caret: Rect) {}
    /// A window button or the drag area of `title_bar` was used. Only called without the `app` feature, where the
    /// host owns the window (with it, grail's own window layer does these).
    fn window_action(&mut self, _a: WindowAction) {}
    /// Whether the host's window is maximized (`title_bar` shows restore instead of maximize). Without `app` only.
    fn window_maximized(&mut self) -> bool {
        false
    }
}

/// What `title_bar` asks of the window (see `Platform::window_action`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowAction {
    /// Start moving the window: the left button is down on the drag area. The OS move loop swallows the release;
    /// send `input_mouse_button(Left, false)` once the move ends.
    Drag,
    Minimize,
    ToggleMaximize,
    Close,
}

#[derive(Default)]
pub struct CtxDesc {
    pub theme: ThemeMode,
    pub accent: Accent,
    /// skip the embedded Inter/Geist/Lucide fonts
    pub no_default_fonts: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TextMetrics {
    pub width: f32,
    pub height: f32,
    pub ascent: f32,
    pub descent: f32,
    pub line_height: f32,
}

// ---------------------------------------------------------------------------
// Options. Every field is optional: start from `Default::default()`.
// ---------------------------------------------------------------------------

/// Options for every container.
#[derive(Clone, Copy, Debug, Default)]
pub struct Boxed<'a> {
    /// exact padding, per side; wins over the `pad*` fields and honors 0
    pub padding: crate::Pad,
    pub id: Option<&'a str>,
    pub dir: Dir,
    pub width: Size,
    pub height: Size,
    pub min_width: f32,
    pub max_width: f32,
    pub min_height: f32,
    pub max_height: f32,
    pub pad: f32,
    pub pad_x: f32,
    pub pad_y: f32,
    pub pad_top: f32,
    pub pad_right: f32,
    pub pad_bottom: f32,
    pub pad_left: f32,
    pub gap: f32,
    pub columns: i32,
    pub min_column_width: f32,
    pub wrap: bool,
    pub align: Align,
    pub justify: Justify,
    pub bg: Color,
    pub border_color: Color,
    pub border: f32,
    pub radius: f32,
    pub radius_tl: f32,
    pub radius_tr: f32,
    pub radius_br: f32,
    pub radius_bl: f32,
    pub elevation: Elevation,
    pub scroll_x: bool,
    pub scroll_y: bool,
    pub clip: bool,
    pub opacity: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CardOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub id: Option<&'a str>,
    pub width: Size,
    pub height: Size,
    pub min_width: f32,
    pub max_width: f32,
    pub pad: f32,
    pub pad_x: f32,
    pub pad_y: f32,
    pub gap: f32,
    pub dir: Dir,
    pub align: Align,
    pub wrap: bool,
    pub hoverable: bool,
    /// hoverable without the shadow and lift: a 3 px accent outline at 12% fades in instead
    pub flat_hover: bool,
    pub muted: bool,
    pub selected: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ScrollOpts<'a> {
    /// exact padding, per side; wins over the `pad*` fields and honors 0
    pub padding: crate::Pad,
    pub id: Option<&'a str>,
    pub width: Size,
    pub height: Size,
    pub horizontal: bool,
    pub pad: f32,
    pub gap: f32,
    pub fade_edges: bool,
    pub fade_color: Color,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TextOpts {
    pub font: Font,
    pub size: f32,
    pub color: Color,
    pub align: TextAlign,
    pub nowrap: bool,
    pub tabular: bool,
    pub selectable: bool,
    pub width: Size,
    pub line_height: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ButtonOpts<'a> {
    /// exact control height; None uses the size and density
    pub control_height: Option<f32>,
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub variant: ButtonVariant,
    pub size: ControlSize,
    pub icon: Option<&'a str>,
    pub icon_right: Option<&'a str>,
    pub disabled: bool,
    pub loading: bool,
    pub full_width: bool,
    pub selected: bool,
    pub tooltip: Option<&'a str>,
    pub shortcut: Option<&'a str>,
    pub width: Size,
    pub color: Color,
    /// tint of `icon` and `icon_right` (e.g. an amber star on a recommended answer); unset = the label colour
    pub icon_color: Color,
    /// tint of `icon_right` alone; unset = `icon_color`, then the label colour
    pub icon_right_color: Color,
    /// a 1 px border in this colour (e.g. `Color::BORDER_STRONG` to set one outline button apart); unset = the variant's own
    pub border_color: Color,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BadgeOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub tone: Tone,
    pub dot: bool,
    pub solid: bool,
    pub icon: Option<&'a str>,
    pub size: ControlSize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AvatarOpts<'a> {
    pub size: f32,
    pub image: Texture,
    pub status: Option<&'a str>,
    pub square: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ProgressOpts<'a> {
    pub indeterminate: bool,
    pub tone: Tone,
    pub label: Option<&'a str>,
    pub show_value: bool,
    pub width: Size,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AlertOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub description: Option<&'a str>,
    pub tone: Tone,
    pub icon: Option<&'a str>,
    pub dismissible: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct EmptyOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub icon: Option<&'a str>,
    pub description: Option<&'a str>,
    pub action: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CheckOpts<'a> {
    pub description: Option<&'a str>,
    pub disabled: bool,
    pub indeterminate: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PopoverOpts {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    pub placement: Placement,
    pub width: f32,
    pub pad: f32,
    pub gap: f32,
    /// A menu: the menu panel's look and keys (Up/Down move the highlight, Enter picks) for `menu_item`s inside.
    /// With `popover_open`, this is a menu opened from code (a tray icon, a shortcut) instead of from a button.
    pub menu: bool,
}
