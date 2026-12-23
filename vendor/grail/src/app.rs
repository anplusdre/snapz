//! The window layer: a window, an event loop and a renderer in one call
//!. Built on winit, so it runs on
//! Windows, macOS, X11 and Wayland. The renderer is the software one
//! (softbuffer) or, with the cargo feature `gl`, OpenGL 3.3 / ES 3.0
//! (glow + glutin), see [`RendererKind`].
//!
//! ```no_run
//! grail::run(grail::AppDesc { title: "Hello".into(), ..Default::default() }, |ui| {
//!     ui.heading("Hello, grail", 2);
//! }).unwrap();
//! ```
//!
//! Or drive the loop yourself ([`AppLoop`]):
//!
//! ```no_run
//! let mut app = grail::app::AppLoop::new(grail::AppDesc::default()).unwrap();
//! while app.frame() {
//!     let ui = app.ui();
//!     ui.heading("Hello, grail", 2);
//! }
//! ```
//!
//! The loop is event driven: when nothing animates and no input
//! arrives the app sleeps until `next_wakeup()` or the next event.
use crate::render_sw::SwFormat;
use crate::*;
use std::cell::{Cell, RefCell};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize, Size as WSize};
use winit::event::{ElementState, Ime, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key as WKey, ModifiersState, NamedKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};
use winit::window::{CursorIcon, ResizeDirection, Window, WindowId};

/// Which renderer to use. `Auto` tries OpenGL and
/// falls back to software. `OpenGl` does the same but says so on stderr when
/// it has to fall back. Without the cargo feature `gl` everything is software.
/// `GRAIL_RENDERER=software` forces the software renderer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RendererKind {
    #[default]
    Auto,
    OpenGl,
    Software,
}

/// Window options. The defaults suit most apps.
#[derive(Clone, Debug)]
pub struct AppDesc {
    pub title: String,
    /// Logical size.
    pub width: i32,
    pub height: i32,
    pub min_width: i32,
    pub min_height: i32,
    /// Not resizable.
    pub fixed_size: bool,
    /// Render every frame even when idle (games, video).
    pub continuous: bool,
    /// Do not wait for the display's refresh (OpenGL swap interval 0). The
    /// software path has no vsync switch and is always paced to about 120 Hz
    /// as in the default setup.
    pub no_vsync: bool,
    /// Create the window hidden (tests). Show it with `app::set_visible(true)`.
    pub hidden: bool,
    pub renderer: RendererKind,
    pub theme: ThemeMode,
    pub accent: Accent,
    /// Use the OS light/dark setting.
    pub follow_system_theme: bool,
    /// No OS title bar or frame: draw your own and wire it to [`drag_window`],
    /// [`minimize`], [`toggle_maximize`] and [`quit`]. Unless `fixed_size`, the
    /// window still resizes from a 6 pt grip along its edges. On Windows it keeps
    /// the system shadow and rounded corners.
    pub borderless: bool,
}

impl Default for AppDesc {
    fn default() -> Self {
        AppDesc {
            title: "grail".into(),
            width: 1080,
            height: 720,
            min_width: 360,
            min_height: 280,
            fixed_size: false,
            continuous: false,
            no_vsync: false,
            hidden: false,
            renderer: RendererKind::Auto,
            theme: ThemeMode::Light,
            accent: Accent::Neutral,
            follow_system_theme: false,
            borderless: false,
        }
    }
}

/// Opens a window and calls `frame` once per frame until it is closed.
///
/// Environment overrides (read at startup): `GRAIL_THEME=dark|light`,
/// `GRAIL_ACCENT=<name>`, `GRAIL_SCALE=<factor>`, and `GRAIL_SCREENSHOT=<file.png>`
/// (renders `GRAIL_SCREENSHOT_FRAMES` frames, default 90, saves a PNG and quits),
/// and `GRAIL_SIZE=<w>x<h>` (the window's starting size in logical pixels, for screenshots at a set size).
pub fn run(
    mut desc: AppDesc,
    frame: impl FnMut(&mut Ctx) + 'static,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some((w, h)) = std::env::var("GRAIL_SIZE").ok().and_then(|s| {
        let (w, h) = s.split_once('x')?;
        Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
    }) {
        desc.width = w;
        desc.height = h;
    }
    let el = EventLoop::new()?;
    let shot = std::env::var("GRAIL_SCREENSHOT").ok();
    let shot_frames = std::env::var("GRAIL_SCREENSHOT_FRAMES")
        .ok()
        .and_then(|f| f.parse().ok())
        .unwrap_or(90);
    QUIT.with(|q| q.set(false));
    let mut app = App::new(desc, Box::new(frame), shot, shot_frames, false);
    if app.shot.is_some() {
        app.desc.continuous = true;
    }
    let r = el.run_app(&mut app);
    app.win = None;
    SHARED.with(|s| *s.borrow_mut() = None);
    r?;
    Ok(())
}

/// The loop-style API: you own the loop, grail owns the window. Dropping the
/// value destroys the app. Only one app per thread.
///
/// Built on winit's `pump_app_events`, which every desktop platform except
/// iOS/web supports. Like `run`, it is event driven: `frame` sleeps while
/// nothing animates and no input arrives.
pub struct AppLoop {
    el: EventLoop<()>,
    app: App,
}

/// Same as [`AppLoop::new`].
pub fn create(desc: AppDesc) -> Result<AppLoop, Box<dyn std::error::Error>> {
    AppLoop::new(desc)
}

impl AppLoop {
    /// Creates the window (hidden when `desc.hidden`). Honors the same
    /// environment overrides as [`run`].
    pub fn new(desc: AppDesc) -> Result<AppLoop, Box<dyn std::error::Error>> {
        let mut el = EventLoop::new()?;
        QUIT.with(|q| q.set(false));
        let mut app = App::new(desc, Box::new(|_| {}), None, 0, true);
        // the first pump delivers `resumed`, which creates the window
        for _ in 0..50 {
            el.pump_app_events(Some(Duration::ZERO), &mut app);
            if app.win.is_some() || app.failed {
                break;
            }
        }
        if app.win.is_none() {
            return Err("grail: could not create a window".into());
        }
        Ok(AppLoop { el, app })
    }

    /// Presents the previous frame, waits for input or animation, then begins
    /// a new frame. False once the window was closed or [`quit`] was called;
    /// then do not use [`ui`](Self::ui) any more.
    pub fn frame(&mut self) -> bool {
        let app = &mut self.app;
        if app.open {
            app.finish(None);
        }
        if app.done || QUIT.with(|q| q.get()) {
            app.done = true;
            return false;
        }
        loop {
            let Some(w) = app.win.as_ref() else {
                return false;
            };
            let now = Instant::now();
            let due = if app.desc.continuous
                || w.ui.needs_redraw()
                || !app.presented
                || app.want_redraw
            {
                Some(app.last_present + app.frame_interval())
            } else {
                app.wake_at
            };
            let timeout = match due {
                Some(d) if now >= d => break,
                Some(d) => Some(d - now),
                None => None,
            };
            if let PumpStatus::Exit(_) = self.el.pump_app_events(timeout, app) {
                app.done = true;
            }
            if app.done || QUIT.with(|q| q.get()) {
                app.done = true;
                return false;
            }
        }
        app.want_redraw = false;
        app.begin()
    }

    /// The UI context of the current frame.
    pub fn ui(&mut self) -> &mut Ctx {
        &mut self.app.win.as_mut().expect("window").ui
    }

    /// Ends the loop after the current frame.
    pub fn quit(&mut self) {
        quit();
    }
}

impl Drop for AppLoop {
    fn drop(&mut self) {
        self.app.win = None;
        SHARED.with(|s| *s.borrow_mut() = None);
    }
}

/// What the free functions of this module act on: the running window.
struct Shared {
    window: Rc<Window>,
    renderer: Shared_,
}

/// The renderer behind `screenshot` and `is_software`.
#[derive(Clone)]
enum Shared_ {
    Sw(Rc<RefCell<SwRenderer>>),
    #[cfg(feature = "gl")]
    Gl(Rc<RefCell<crate::render_gl::GlRenderer>>),
}

thread_local! {
    static SHARED: RefCell<Option<Shared>> = const { RefCell::new(None) };
    static QUIT: Cell<bool> = const { Cell::new(false) };
    /// A dialog ran its own loop: input state is stale and time jumped.
    static DIALOG_RAN: Cell<bool> = const { Cell::new(false) };
    /// `drag_window` handed the mouse to the OS move loop, which swallows the release.
    static OS_DRAG: Cell<bool> = const { Cell::new(false) };
    /// `set_close_guard`: closing reports a request instead of quitting.
    static CLOSE_GUARD: Cell<bool> = const { Cell::new(false) };
    /// A guarded close is waiting for `take_close_request`.
    static CLOSE_REQUEST: Cell<bool> = const { Cell::new(false) };
    /// The window's maximized state, read from the OS only when its size or position changes
    /// (see `Win::refresh_maximized`). The title bar asks for it every frame, and on macOS
    /// winit's `is_maximized` briefly changes a borderless window's style mask, which rebuilds the
    /// window buttons and asks for another redraw: asked from inside a frame, that never ends.
    static MAXIMIZED: Cell<bool> = const { Cell::new(false) };
}

fn with_window<R>(f: impl FnOnce(&Shared) -> R) -> Option<R> {
    SHARED.with(|s| s.borrow().as_ref().map(f))
}

pub use crate::tray::{set_close_to_tray, tray_notify, tray_remove, tray_start, TrayOpts};

/// Closes the window after the current frame.
pub fn quit() {
    QUIT.with(|q| q.set(true));
}

/// What the window's close button does: hides to the tray when `set_close_to_tray` is on
/// and the icon is up, otherwise the same as [`quit`].
pub fn close() {
    if crate::tray::hide_on_close() {
        set_visible(false);
    } else if CLOSE_GUARD.with(|g| g.get()) {
        request_close();
    } else {
        quit();
    }
}

/// While on, closing the window (title bar close button, Alt+F4, the OS) doesn't quit: it
/// makes [`take_close_request`] return true on the next frame, and the app decides, for example
/// asking to save unsaved changes, then calling [`quit`]. Off by default. A tray-hide set with
/// `set_close_to_tray` still wins.
pub fn set_close_guard(on: bool) {
    CLOSE_GUARD.with(|g| g.set(on));
}

/// True once after a close was requested while [`set_close_guard`] is on.
pub fn take_close_request() -> bool {
    CLOSE_REQUEST.with(|r| r.replace(false))
}

fn request_close() {
    CLOSE_REQUEST.with(|r| r.set(true));
    with_window(|w| w.window.request_redraw());
}

/// Sets the window title.
pub fn set_title(title: &str) {
    with_window(|w| w.window.set_title(title));
}

/// Asks for a new logical window size.
pub fn set_size(width: i32, height: i32) {
    with_window(|w| {
        let _ = w.window.request_inner_size(logical_size(width, height));
    });
}

/// Starts moving the window with the mouse, for a custom title bar: call it on
/// the frame the left button goes down on your drag area. The OS takes over
/// until the button is released.
pub fn drag_window() {
    if with_window(|w| w.window.drag_window().is_ok()) == Some(true) {
        OS_DRAG.with(|d| d.set(true));
    }
}

/// Minimizes the window.
pub fn minimize() {
    with_window(|w| w.window.set_minimized(true));
}

/// Maximizes the window, or restores it when it is maximized.
pub fn toggle_maximize() {
    with_window(|w| w.window.set_maximized(!is_maximized()));
}

/// True while the window is maximized.
pub fn is_maximized() -> bool {
    MAXIMIZED.with(|m| m.get())
}

/// Shows or hides the window (see `AppDesc::hidden`).
pub fn set_visible(visible: bool) {
    with_window(|w| w.window.set_visible(visible));
}

/// The logical window size; zero before the window exists.
pub fn size() -> Vec2 {
    with_window(|w| {
        let p = w.window.inner_size();
        let s = window_scale(&w.window);
        Vec2 {
            x: p.width as f32 / s,
            y: p.height as f32 / s,
        }
    })
    .unwrap_or_default()
}

/// True when the software renderer draws the window; false for OpenGL.
/// True before a window exists.
pub fn is_software() -> bool {
    with_window(|w| matches!(w.renderer, Shared_::Sw(_))).unwrap_or(true)
}

/// The OS window handle (HWND on Windows, NSView* on macOS, X11 Window or
/// wl_surface* otherwise) as an integer.
pub fn native_window() -> Option<usize> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    with_window(|w| match w.window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as usize),
        RawWindowHandle::AppKit(h) => Some(h.ns_view.as_ptr() as usize),
        RawWindowHandle::Xlib(h) => Some(h.window as usize),
        RawWindowHandle::Xcb(h) => Some(h.window.get() as usize),
        RawWindowHandle::Wayland(h) => Some(h.surface.as_ptr() as usize),
        _ => None,
    })
    .flatten()
}

/// Name of the backend.
pub fn backend() -> &'static str {
    "winit"
}

/// Renders the current UI into an RGBA buffer.
/// Ends the frame first, so call it last in the frame closure. Returns
/// (width, height, pixels) in device pixels.
pub fn screenshot(ui: &mut Ctx) -> Option<(i32, i32, Vec<u8>)> {
    let r = with_window(|w| w.renderer.clone())?;
    ui.end_frame();
    let dd = ui.draw_data();
    let (w, h) = (dd.width_px, dd.height_px);
    if w <= 0 || h <= 0 {
        return None;
    }
    match r {
        Shared_::Sw(sw) => {
            let mut px = vec![0u8; (w * h * 4) as usize];
            sw.borrow()
                .render(&dd, &mut px, w, h, w * 4, SwFormat::Rgba);
            Some((w, h, px))
        }
        #[cfg(feature = "gl")]
        Shared_::Gl(gl) => {
            // the context is current on this thread; draw into the back buffer and read it
            let gl = gl.borrow();
            gl.render(&dd, true);
            Some((w, h, gl.read_pixels(w, h)))
        }
    }
}

/// Blocking native Open dialog that allows several files; empty when cancelled.
/// Input state is reset afterwards.
pub fn file_dialog_multi(opts: &crate::FileDialogOpts) -> Vec<String> {
    let r = crate::dialogs::file_dialog_multi(opts);
    DIALOG_RAN.with(|d| d.set(true));
    r
}

/// Blocking native file dialog; the chosen path when confirmed.
/// Input state is reset afterwards.
pub fn file_dialog(opts: &crate::FileDialogOpts) -> Option<String> {
    let r = crate::dialogs::file_dialog(opts);
    DIALOG_RAN.with(|d| d.set(true));
    r
}

/// Opens a dialog for a dropzone or avatar upload that returned -1 (clicked)
/// and feeds the chosen file to it as a drop at the mouse position, which is
/// still over the widget. Returns the path. `accept` is a dropzone filter such
/// as "png;jpg". Call it right where `dropzone`/`avatar_upload` returned -1.
pub fn browse(ui: &mut Ctx, accept: Option<&str>) -> Option<String> {
    let m = ui.mouse_pos();
    let o = crate::FileDialogOpts {
        filter: accept.map(str::to_string),
        filter_name: accept.map(|_| "Files".to_string()),
        ..Default::default()
    };
    let r = file_dialog(&o);
    after_dialog(ui);
    let path = r?;
    ui.input_file_drop(&[&path], m.x, m.y);
    Some(path)
}

/// Releases keys and buttons that a modal dialog swallowed the events for.
fn after_dialog(ui: &mut Ctx) {
    if DIALOG_RAN.with(|d| d.replace(false)) {
        ui.input_focus(false);
        ui.input_focus(true);
        ui.input_mouse_leave();
        ui.request_redraw();
    }
}

/// How a frame reaches the screen.
enum Present {
    Sw {
        surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
        sw: Rc<RefCell<SwRenderer>>,
    },
    #[cfg(feature = "gl")]
    Gl {
        gl: crate::render_gl::GlWindow,
        size: (u32, u32),
    },
}

struct Win {
    window: Rc<Window>,
    /// The platform's cursor cache (see `Plat::cursor`).
    cursor: Rc<Cell<Option<Cursor>>>,
    /// Borderless: the edge under the mouse, where a press starts an OS resize.
    grip: Option<ResizeDirection>,
    /// Mouse buttons held; the grip is ignored during drags.
    buttons: u8,
    /// Size and position when `MAXIMIZED` was last read from the OS.
    max_geom: Option<(
        winit::dpi::PhysicalSize<u32>,
        Option<winit::dpi::PhysicalPosition<i32>>,
    )>,
    // the Ctx owns a handle to the renderer: drop it before the GL context
    ui: Ctx,
    present: Present,
}

impl Win {
    /// Reads the maximized state from the OS again, but only when the window really moved or
    /// resized. On macOS the read itself queues resize events with an unchanged size: those are
    /// skipped here, so the read cannot set off another read.
    fn refresh_maximized(&mut self) {
        let geom = (self.window.inner_size(), self.window.outer_position().ok());
        if self.max_geom == Some(geom) {
            return;
        }
        self.max_geom = Some(geom);
        let max = self.window.is_maximized();
        // the read may have resized the window for a moment: remember where it ended up
        self.max_geom = Some((self.window.inner_size(), self.window.outer_position().ok()));
        if MAXIMIZED.with(|m| m.replace(max)) != max {
            self.ui.request_redraw();
        }
    }
}

struct App {
    desc: AppDesc,
    frame: Box<dyn FnMut(&mut Ctx)>,
    win: Option<Win>,
    shot: Option<String>,
    shot_frames: u32,
    frames: u32,
    mods: i32,
    last_time: Instant,
    last_present: Instant,
    presented: bool,
    wake_at: Option<Instant>,
    ime_on: bool,
    /// Driven by `AppLoop::frame` through pump_app_events instead of `run_app`.
    pump: bool,
    /// The loop-style frame has begun and is not yet presented.
    open: bool,
    /// A redraw was requested by the OS (resize, expose) in pump mode.
    want_redraw: bool,
    /// The window closed, `quit` was called or the screenshot is done.
    done: bool,
    /// Creating the window failed.
    failed: bool,
}

/// The window edge or corner within `grip` physical pixels of a point, if any.
fn edge_at(x: f64, y: f64, size: PhysicalSize<u32>, grip: f64) -> Option<ResizeDirection> {
    let (w, h) = (size.width as f64, size.height as f64);
    let (l, r, t, b) = (x < grip, x >= w - grip, y < grip, y >= h - grip);
    Some(match (l, r, t, b) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (_, true, true, _) => ResizeDirection::NorthEast,
        (true, _, _, true) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        (true, ..) => ResizeDirection::West,
        (_, true, ..) => ResizeDirection::East,
        (_, _, true, _) => ResizeDirection::North,
        (.., true) => ResizeDirection::South,
        _ => return None,
    })
}

fn env_is(name: &str, value: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v == value)
}

/// GRAIL_SCALE, else the monitor's scale factor.
fn window_scale(w: &Window) -> f32 {
    static ENV: OnceLock<Option<f32>> = OnceLock::new();
    let env = ENV.get_or_init(|| {
        std::env::var("GRAIL_SCALE")
            .ok()
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|s| *s > 0.25 && *s < 8.0)
    });
    env.unwrap_or(w.scale_factor() as f32)
}

fn logical_size(w: i32, h: i32) -> WSize {
    match std::env::var("GRAIL_SCALE")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|s| *s > 0.25 && *s < 8.0)
    {
        Some(s) => WSize::Physical(PhysicalSize::new(
            (w as f64 * s) as u32,
            (h as f64 * s) as u32,
        )),
        None => WSize::Logical(LogicalSize::new(w as f64, h as f64)),
    }
}

/// Clipboard, cursor and IME rect for the context.
struct Plat {
    window: Rc<Window>,
    clipboard: Option<arboard::Clipboard>,
    cache: Option<String>,
    /// Last cursor set; shared with the app so the resize grip can invalidate it.
    cursor: Rc<Cell<Option<Cursor>>>,
}

impl Platform for Plat {
    fn set_clipboard(&mut self, text: &str) {
        if let Some(c) = self.clipboard.as_mut() {
            let _ = c.set_text(text);
        }
        self.cache = Some(text.to_string());
    }
    fn get_clipboard(&mut self) -> Option<String> {
        if let Some(t) = self.clipboard.as_mut().and_then(|c| c.get_text().ok()) {
            // drop carriage returns
            self.cache = Some(t.replace('\r', ""));
        }
        self.cache.clone()
    }
    fn set_cursor(&mut self, c: Cursor) {
        if self.cursor.get() == Some(c) {
            return;
        }
        self.cursor.set(Some(c));
        self.window.set_cursor(match c {
            Cursor::Arrow => CursorIcon::Default,
            Cursor::Hand => CursorIcon::Pointer,
            Cursor::Text => CursorIcon::Text,
            Cursor::ResizeEw => CursorIcon::EwResize,
            Cursor::ResizeNs => CursorIcon::NsResize,
            Cursor::ResizeNwse => CursorIcon::NwseResize,
            Cursor::ResizeNesw => CursorIcon::NeswResize,
            Cursor::Move => CursorIcon::Move,
            Cursor::NotAllowed => CursorIcon::NotAllowed,
        });
    }
    fn set_text_input_rect(&mut self, r: Rect) {
        let s = window_scale(&self.window) as f64;
        self.window.set_ime_cursor_area(
            PhysicalPosition::new(r.x as f64 * s, r.y as f64 * s),
            PhysicalSize::new(r.w as f64 * s, r.h as f64 * s),
        );
    }
}

fn map_mods(m: ModifiersState) -> i32 {
    let mut r = 0;
    if m.shift_key() {
        r |= MOD_SHIFT;
    }
    if m.control_key() {
        r |= MOD_CTRL;
    }
    if m.alt_key() {
        r |= MOD_ALT;
    }
    if m.super_key() {
        r |= MOD_SUPER;
    }
    r
}

fn key_at(base: Key, i: u32) -> Key {
    // SAFETY: callers keep base + i inside the contiguous A..Z, Num0..Num9 or F1..F12 runs of the repr(u8) enum
    unsafe { std::mem::transmute::<u8, Key>(base as u8 + i as u8) }
}

fn map_key(k: &WKey) -> Key {
    match k {
        WKey::Named(n) => match n {
            NamedKey::Tab => Key::Tab,
            NamedKey::Enter => Key::Enter,
            NamedKey::Escape => Key::Escape,
            NamedKey::Backspace => Key::Backspace,
            NamedKey::Delete => Key::Delete,
            NamedKey::Space => Key::Space,
            NamedKey::ArrowLeft => Key::Left,
            NamedKey::ArrowRight => Key::Right,
            NamedKey::ArrowUp => Key::Up,
            NamedKey::ArrowDown => Key::Down,
            NamedKey::Home => Key::Home,
            NamedKey::End => Key::End,
            NamedKey::PageUp => Key::PageUp,
            NamedKey::PageDown => Key::PageDown,
            NamedKey::F1 => Key::F1,
            NamedKey::F2 => Key::F2,
            NamedKey::F3 => Key::F3,
            NamedKey::F4 => Key::F4,
            NamedKey::F5 => Key::F5,
            NamedKey::F6 => Key::F6,
            NamedKey::F7 => Key::F7,
            NamedKey::F8 => Key::F8,
            NamedKey::F9 => Key::F9,
            NamedKey::F10 => Key::F10,
            NamedKey::F11 => Key::F11,
            NamedKey::F12 => Key::F12,
            _ => Key::None,
        },
        WKey::Character(s) => match s.chars().next().map(|c| c.to_ascii_lowercase()) {
            Some(c @ 'a'..='z') => key_at(Key::A, c as u32 - 'a' as u32),
            Some(c @ '0'..='9') => key_at(Key::Num0, c as u32 - '0' as u32),
            Some('-') => Key::Minus,
            Some('=') => Key::Equal,
            Some(',') => Key::Comma,
            Some('.') => Key::Period,
            Some('/') => Key::Slash,
            Some(' ') => Key::Space,
            _ => Key::None,
        },
        _ => Key::None,
    }
}

impl App {
    fn new(
        desc: AppDesc,
        frame: Box<dyn FnMut(&mut Ctx)>,
        shot: Option<String>,
        shot_frames: u32,
        pump: bool,
    ) -> App {
        App {
            desc,
            frame,
            win: None,
            shot,
            shot_frames,
            frames: 0,
            mods: 0,
            last_time: Instant::now(),
            last_present: Instant::now() - Duration::from_secs(1),
            presented: false,
            wake_at: None,
            ime_on: false,
            pump,
            open: false,
            want_redraw: false,
            done: false,
            failed: false,
        }
    }

    /// Minimum time between animation frames: about 120 Hz, except when a
    /// visible OpenGL window waits for the display's vsync in its swap.
    fn frame_interval(&self) -> Duration {
        #[cfg(feature = "gl")]
        if let Some(Win {
            present: Present::Gl { .. },
            window,
            ..
        }) = self.win.as_ref()
        {
            if !self.desc.no_vsync && window.is_visible() != Some(false) {
                return Duration::ZERO;
            }
        }
        Duration::from_secs_f64(1.0 / 120.0)
    }

    /// Starts a frame. False when the window has no pixels (minimized).
    fn begin(&mut self) -> bool {
        let Some(w) = self.win.as_mut() else {
            return false;
        };
        let size = w.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return false;
        }
        let s = window_scale(&w.window);
        w.ui.set_viewport(size.width as f32 / s, size.height as f32 / s, s);
        let now = Instant::now();
        let mut dt = (now - self.last_time).as_secs_f32();
        self.last_time = now;
        if dt <= 0.0 {
            dt = 1.0 / 120.0;
        }
        w.ui.begin_frame(dt);
        self.open = true;
        true
    }

    fn render_frame(&mut self, el: &ActiveEventLoop) {
        if self.begin() {
            if let Some(w) = self.win.as_mut() {
                (self.frame)(&mut w.ui);
            }
            self.finish(Some(el));
        }
    }

    /// Ends the frame and presents it. `el` is None in loop mode, where the
    /// caller of `frame` checks `done` instead.
    fn finish(&mut self, el: Option<&ActiveEventLoop>) {
        self.open = false;
        let Some(w) = self.win.as_mut() else { return };
        w.ui.end_frame();
        if OS_DRAG.with(|d| d.replace(false)) {
            // the OS move loop ate the button release; release without a click
            w.ui.input_mouse_leave();
            w.ui.input_mouse_button(MouseButton::Left, false);
            w.buttons = 0;
        }
        if DIALOG_RAN.with(|d| d.get()) {
            // a dialog opened from the frame: time jumped while it ran
            after_dialog(&mut w.ui);
            self.last_time = Instant::now();
        }
        if QUIT.with(|q| q.get()) {
            self.done = true;
            if let Some(el) = el {
                el.exit();
            }
            return;
        }

        // IME only while a text field has focus, so plain keys stay keys
        let edit = w.ui.wants_keyboard();
        if edit != self.ime_on {
            self.ime_on = edit;
            w.window.set_ime_allowed(edit);
        }

        let dd = w.ui.draw_data();
        let (pw, ph) = (dd.width_px, dd.height_px);
        if pw <= 0 || ph <= 0 {
            return;
        }
        let shot_now = self.shot.is_some() && self.frames + 1 >= self.shot_frames;
        let mut shot_px = None;
        match &mut w.present {
            Present::Sw { surface, sw } => {
                if surface
                    .resize(
                        NonZeroU32::new(pw as u32).unwrap(),
                        NonZeroU32::new(ph as u32).unwrap(),
                    )
                    .is_err()
                {
                    return;
                }
                let Ok(mut buf) = surface.buffer_mut() else {
                    return;
                };
                // softbuffer pixels are 0x00RRGGBB u32s: B, G, R, X bytes on little endian.
                // ponytail: little endian only; big endian targets need SwFormat::Argb-style output
                let bytes = unsafe {
                    std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, buf.len() * 4)
                };
                sw.borrow()
                    .render(&dd, bytes, pw, ph, pw * 4, SwFormat::Bgra);
                w.window.pre_present_notify();
                let _ = buf.present();
                if shot_now {
                    let mut px = vec![0u8; (pw * ph * 4) as usize];
                    sw.borrow()
                        .render(&dd, &mut px, pw, ph, pw * 4, SwFormat::Rgba);
                    shot_px = Some(px);
                }
            }
            #[cfg(feature = "gl")]
            Present::Gl { gl, size } => {
                if *size != (pw as u32, ph as u32) {
                    gl.resize(pw as u32, ph as u32);
                    *size = (pw as u32, ph as u32);
                }
                gl.renderer.borrow().render(&dd, true);
                if shot_now {
                    shot_px = Some(gl.renderer.borrow().read_pixels(pw, ph));
                }
                w.window.pre_present_notify();
                gl.swap();
            }
        }
        self.presented = true;
        self.last_present = Instant::now();
        let wake = w.ui.next_wakeup();
        self.wake_at = if wake >= 0.0 {
            Some(self.last_present + Duration::from_secs_f32(wake))
        } else {
            None
        };

        if let Some(path) = self.shot.as_deref() {
            self.frames += 1;
            if let Some(px) = shot_px {
                let ok = png::write_png(path, &px, pw as u32, ph as u32, (pw * 4) as usize);
                eprintln!(
                    "grail: {} {}",
                    if ok { "saved" } else { "could not save" },
                    path
                );
                self.done = true;
                if let Some(el) = el {
                    el.exit();
                }
            }
        }
    }
}

impl App {
    /// The softbuffer present for `window`.
    fn sw_present(&self, window: &Rc<Window>) -> Option<(Present, Shared_)> {
        let surface = softbuffer::Context::new(window.clone())
            .and_then(|c| softbuffer::Surface::new(&c, window.clone()));
        match surface {
            Ok(surface) => {
                let sw = SwRenderer::shared();
                Some((
                    Present::Sw {
                        surface,
                        sw: sw.clone(),
                    },
                    Shared_::Sw(sw),
                ))
            }
            Err(e) => {
                eprintln!("grail: could not create a surface ({e})");
                None
            }
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.win.is_some() {
            return;
        }
        let d = &self.desc.clone();
        let mut attrs = Window::default_attributes()
            .with_title(d.title.clone())
            .with_inner_size(logical_size(d.width, d.height))
            .with_min_inner_size(logical_size(d.min_width, d.min_height))
            .with_resizable(!d.fixed_size)
            .with_decorations(!d.borderless)
            .with_visible(!d.hidden);
        #[cfg(windows)]
        if d.borderless {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs = attrs.with_undecorated_shadow(true);
        }
        if !d.follow_system_theme {
            attrs = attrs.with_theme(Some(if d.theme == ThemeMode::Dark {
                winit::window::Theme::Dark
            } else {
                winit::window::Theme::Light
            }));
        }
        // OpenGL first unless software was asked for; any failure falls back to a plain window
        #[cfg(feature = "gl")]
        let gl = if d.renderer != RendererKind::Software && !env_is("GRAIL_RENDERER", "software") {
            match crate::render_gl::GlWindow::new(el, attrs.clone(), !d.no_vsync) {
                Ok(g) => Some(g),
                Err(e) => {
                    if d.renderer == RendererKind::OpenGl || env_is("GRAIL_RENDERER", "gl") {
                        eprintln!("grail: OpenGL unavailable ({e}), using the software renderer");
                    }
                    None
                }
            }
        } else {
            None
        };
        #[cfg(feature = "gl")]
        let gl_window = gl.as_ref().map(|g| g.window.clone());
        #[cfg(not(feature = "gl"))]
        let gl_window: Option<Rc<Window>> = None;
        let window = match gl_window {
            Some(w) => w,
            None => match el.create_window(attrs) {
                Ok(w) => Rc::new(w),
                Err(e) => {
                    eprintln!("grail: could not create a window ({e})");
                    self.failed = true;
                    el.exit();
                    return;
                }
            },
        };
        let mut mode = d.theme;
        if d.follow_system_theme {
            if let Some(t) = window.theme() {
                mode = if t == winit::window::Theme::Dark {
                    ThemeMode::Dark
                } else {
                    ThemeMode::Light
                };
            }
        }
        // GRAIL_THEME=dark|light and GRAIL_ACCENT=<name> override the app's choice
        if env_is("GRAIL_THEME", "dark") {
            mode = ThemeMode::Dark;
        }
        if env_is("GRAIL_THEME", "light") {
            mode = ThemeMode::Light;
        }
        let accents = [
            Accent::Neutral,
            Accent::Violet,
            Accent::Blue,
            Accent::Green,
            Accent::Amber,
            Accent::Orange,
            Accent::Coral,
            Accent::Rose,
        ];
        let names = [
            "neutral", "violet", "blue", "green", "amber", "orange", "coral", "rose",
        ];
        let mut accent = d.accent;
        for (i, n) in names.iter().enumerate() {
            if env_is("GRAIL_ACCENT", n) {
                accent = accents[i];
            }
        }
        let mut ui = Ctx::new(&CtxDesc {
            theme: mode,
            accent,
            ..Default::default()
        });
        #[cfg(feature = "gl")]
        let (present, shared) = match gl {
            Some(g) => {
                ui.set_renderer(Some(Box::new(g.renderer.clone())));
                let s = Shared_::Gl(g.renderer.clone());
                let size = window.inner_size();
                (
                    Present::Gl {
                        gl: g,
                        size: (size.width, size.height),
                    },
                    s,
                )
            }
            None => match self.sw_present(&window) {
                Some(p) => p,
                None => {
                    self.failed = true;
                    el.exit();
                    return;
                }
            },
        };
        #[cfg(not(feature = "gl"))]
        let (present, shared) = match self.sw_present(&window) {
            Some(p) => p,
            None => {
                self.failed = true;
                el.exit();
                return;
            }
        };
        match &present {
            Present::Sw { sw, .. } => ui.set_renderer(Some(Box::new(sw.clone()))),
            #[cfg(feature = "gl")]
            _ => {}
        }
        let cursor = Rc::new(Cell::new(None));
        ui.set_platform(Some(Box::new(Plat {
            window: window.clone(),
            clipboard: arboard::Clipboard::new().ok(),
            cache: None,
            cursor: cursor.clone(),
        })));
        self.last_time = Instant::now();
        window.request_redraw();
        SHARED.with(|s| {
            *s.borrow_mut() = Some(Shared {
                window: window.clone(),
                renderer: shared,
            })
        });
        let mut w = Win {
            window,
            cursor,
            grip: None,
            buttons: 0,
            max_geom: None,
            ui,
            present,
        };
        w.refresh_maximized();
        self.win = Some(w);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(w) = self.win.as_mut() else { return };
        let ui = &mut w.ui;
        let s = window_scale(&w.window);
        match event {
            WindowEvent::CloseRequested => {
                if crate::tray::hide_on_close() {
                    w.window.set_visible(false);
                } else if CLOSE_GUARD.with(|g| g.get()) {
                    CLOSE_REQUEST.with(|r| r.set(true));
                    w.window.request_redraw();
                } else {
                    self.done = true;
                    el.exit()
                }
            }
            WindowEvent::RedrawRequested => {
                if self.pump {
                    self.want_redraw = true;
                } else {
                    self.render_frame(el)
                }
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                w.refresh_maximized();
                let ui = &mut w.ui;
                ui.request_redraw();
                // draw during the OS's live resize loop too
                w.window.request_redraw();
            }
            WindowEvent::ThemeChanged(t) => {
                if self.desc.follow_system_theme {
                    ui.set_theme(if t == winit::window::Theme::Dark {
                        ThemeMode::Dark
                    } else {
                        ThemeMode::Light
                    });
                }
            }
            // Moving a maximized window restores it on macOS without a resize; a restored window
            // only becomes maximized with a resize (Windows snap included), so plain moves skip the read.
            WindowEvent::Moved(_) if is_maximized() => w.refresh_maximized(),
            WindowEvent::Focused(f) => ui.input_focus(f),
            WindowEvent::CursorMoved { position, .. } => {
                let resizable = self.desc.borderless && !self.desc.fixed_size && !is_maximized();
                let grip = if resizable && w.buttons == 0 {
                    edge_at(
                        position.x,
                        position.y,
                        w.window.inner_size(),
                        6.0 * s as f64,
                    )
                } else {
                    None
                };
                if grip != w.grip {
                    w.grip = grip;
                    w.window
                        .set_cursor(grip.map_or(CursorIcon::Default, CursorIcon::from));
                    // On the grip the UI sees no mouse and asks for Arrow each frame: count that as already
                    // set so it does not replace the resize cursor. Off the grip, grail sets its own again.
                    w.cursor.set(grip.map(|_| Cursor::Arrow));
                    ui.request_redraw();
                }
                if grip.is_some() {
                    ui.input_mouse_leave();
                } else {
                    ui.input_mouse_move(position.x as f32 / s, position.y as f32 / s);
                }
            }
            WindowEvent::CursorLeft { .. } => ui.input_mouse_leave(),
            WindowEvent::MouseInput { state, button, .. } => {
                let b = match button {
                    winit::event::MouseButton::Left => MouseButton::Left,
                    winit::event::MouseButton::Right => MouseButton::Right,
                    winit::event::MouseButton::Middle => MouseButton::Middle,
                    _ => return,
                };
                let down = state == ElementState::Pressed;
                if let (Some(dir), true, MouseButton::Left) = (w.grip, down, b) {
                    let _ = w.window.drag_resize_window(dir);
                    return;
                }
                let bit = 1u8 << (b as u8);
                w.buttons = if down {
                    w.buttons | bit
                } else {
                    w.buttons & !bit
                };
                ui.input_mouse_button(b, down);
            }
            WindowEvent::MouseWheel { delta, .. } => match delta {
                MouseScrollDelta::LineDelta(x, y) => ui.input_scroll(x, y),
                // precise (touchpad) deltas: 44 points per line, as the Cocoa backend does
                MouseScrollDelta::PixelDelta(p) => {
                    ui.input_scroll(p.x as f32 / s / 44.0, p.y as f32 / s / 44.0)
                }
            },
            WindowEvent::ModifiersChanged(m) => {
                // a modifier on its own: releasing Ctrl after a shortcut must register
                self.mods = map_mods(m.state());
                ui.input_key(Key::None, true, self.mods);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let down = event.state == ElementState::Pressed;
                let k = map_key(&event.key_without_modifiers());
                if k != Key::None {
                    ui.input_key(k, down, self.mods);
                }
                if down {
                    if let Some(t) = event.text.as_deref() {
                        ui.input_text(t);
                    }
                }
            }
            WindowEvent::Ime(Ime::Commit(t)) => ui.input_text(&t),
            // ponytail: winit gives no pointer position for drags, so they land at the last known mouse position
            WindowEvent::HoveredFile(_) => {
                let m = ui.mouse_pos();
                ui.input_file_hover(true, m.x, m.y);
            }
            WindowEvent::HoveredFileCancelled => {
                let m = ui.mouse_pos();
                ui.input_file_hover(false, m.x, m.y);
            }
            WindowEvent::DroppedFile(path) => {
                let m = ui.mouse_pos();
                ui.input_file_drop(&[&path.to_string_lossy()], m.x, m.y);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if crate::tray::take_show() {
            if let Some(w) = self.win.as_mut() {
                w.window.set_visible(true);
                w.window.set_minimized(false);
                w.window.focus_window();
                w.ui.request_redraw();
                w.window.request_redraw();
            }
        }
        if self.pump {
            return;
        }
        let interval = self.frame_interval();
        let Some(w) = self.win.as_ref() else { return };
        let now = Instant::now();
        let mut redraw = false;
        if self.desc.continuous || w.ui.needs_redraw() || !self.presented {
            // pace animation frames to about 120 Hz
            let due = self.last_present + interval;
            if now >= due {
                redraw = true;
            } else {
                el.set_control_flow(ControlFlow::WaitUntil(due));
                return;
            }
        } else if let Some(t) = self.wake_at {
            if now >= t {
                redraw = true;
            } else {
                el.set_control_flow(ControlFlow::WaitUntil(t));
                return;
            }
        }
        if redraw {
            if w.window.is_visible() == Some(false) {
                // a hidden window gets no redraw events: render directly
                self.render_frame(el);
                // no redraw event will come back to run this again: poll at the frame pace
                el.set_control_flow(ControlFlow::WaitUntil(
                    Instant::now() + Duration::from_secs_f64(1.0 / 120.0),
                ));
                return;
            } else {
                w.window.request_redraw();
            }
        }
        el.set_control_flow(ControlFlow::Wait);
    }
}
