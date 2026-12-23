#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! One exe, four roles, picked by the arguments:
//! - `--daemon`: the background PrtSc watcher (started at logon by the "Snapz" task).
//! - `--snip <file> [--copied]`: the thumbnail widget for a snip that was just taken.
//! - `--stop`: stops the background watcher.
//! - no arguments (Start menu): starts the watcher if needed and shows the latest snip.
//!
//! Clicking the widget's thumbnail turns the same window into the image viewer.

mod annotate;
mod capture;
mod daemon;
mod viewer;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use annotate::Tool;
use capture::Image;
use grail::*;
use viewer::Viewer;

/// How long a fresh snip's widget stays up when the mouse isn't on it.
const AUTO_CLOSE: Duration = Duration::from_secs(5);
/// Time for the widget to vanish before "New snip" grabs the screen.
const HIDE_BEFORE_SNIP: Duration = Duration::from_millis(200);
/// The viewer's size in points (capped to 90% of the screen).
const VIEWER_SIZE: (i32, i32) = (1100, 760);

struct Snap {
    path: PathBuf,
    img: Image,
    tex: Texture,
}

#[derive(Default)]
struct App {
    title_bar: TitleBar,
    /// What to show: the fresh snip, or the newest file for a Start menu launch.
    file: Option<PathBuf>,
    /// Opened for a snip that was just taken (auto-close, "saved" label).
    fresh: bool,
    copied_on_snip: bool,
    last: Option<Snap>,
    started: bool,
    /// Counting down to auto-close since this instant; None while the user is using the widget.
    auto_close: Option<Instant>,
    copied_at: Option<Instant>,
    /// "New snip" was pressed: the window is hiding, the snip starts at this instant.
    snip_at: Option<Instant>,
    /// Set once the thumbnail was clicked: the window is now the image viewer.
    viewer: Option<Viewer>,
    /// The viewer canvas's rectangle last frame (the toolbar is built before the canvas).
    view_rect: Rect,
    /// The last save, for the toolbar's short "Saved" note.
    saved: Option<(Instant, &'static str)>,
    /// Leaving with unsaved edits: the "Save changes?" dialog is open for this.
    confirm: Option<Leave>,
}

/// Ways out of the viewer that would lose unsaved edits.
#[derive(Clone, Copy)]
enum Leave {
    Close,
    NewSnip,
}

#[derive(Clone, Copy, PartialEq)]
enum SaveMode {
    Overwrite,
    Copy,
}

/// `name (edited).png`, then `name (edited 2).png` and so on, next to `path`.
fn copy_path(path: &Path) -> PathBuf {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Snap".into());
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut out = dir.join(format!("{stem} (edited).png"));
    let mut n = 2;
    while out.exists() {
        out = dir.join(format!("{stem} (edited {n}).png"));
        n += 1;
    }
    out
}

/// What Copy puts on the clipboard: the image with its annotations, and the quoted path. No path
/// while there are unsaved edits: the file still shows what a redaction hides.
fn copy_content(img: &Image, shapes: &[annotate::Shape], dirty: bool, path: &Path) -> (Image, Option<String>) {
    (annotate::burn(img, shapes), (!dirty).then(|| format!("\"{}\"", path.display())))
}

impl App {
    /// Copies the image together with the file's path (quoted like Explorer's "Copy as path"):
    /// image-aware places paste the picture, text-only ones such as a terminal paste the path.
    /// In the viewer the picture includes the annotations, so a redaction never leaks.
    fn copy(&mut self) {
        if let Some(s) = &self.last {
            let (shapes, dirty) = self.viewer.as_ref().map_or((&[][..], false), |v| (v.shapes(), v.is_dirty()));
            let (img, text) = copy_content(&s.img, shapes, dirty, &s.path);
            if capture::copy_image(&img, text.as_deref()) {
                self.copied_at = Some(Instant::now());
            }
        }
    }

    fn new_snip(&mut self) {
        app::set_visible(false);
        self.snip_at = Some(Instant::now() + HIDE_BEFORE_SNIP);
    }

    /// Writes the edits into the file (or a copy, which then becomes the open file) and puts
    /// the result on the clipboard. True when saved.
    fn save(&mut self, ui: &mut Ctx, mode: SaveMode) -> bool {
        let (Some(v), Some(s)) = (self.viewer.as_mut(), self.last.as_mut()) else { return false };
        let out = annotate::burn(&s.img, v.shapes());
        let target = if mode == SaveMode::Copy { copy_path(&s.path) } else { s.path.clone() };
        if let Err(e) = capture::save_png(&out, &target) {
            ui.toast("Couldn't save the snip", ToastOpts { description: Some(&e), tone: Tone::Danger, ..Default::default() });
            return false;
        }
        capture::copy_image(&out, None);
        v.mark_saved();
        s.path = target;
        self.saved = Some((Instant::now(), if mode == SaveMode::Copy { "Saved as a copy" } else { "Saved" }));
        true
    }

    /// Close or start a new snip, first asking about unsaved edits.
    fn leave(&mut self, how: Leave) {
        if self.viewer.as_ref().is_some_and(|v| v.is_dirty()) {
            self.confirm = Some(how);
        } else {
            self.go(how);
        }
    }

    fn go(&mut self, how: Leave) {
        match how {
            Leave::Close => app::quit(),
            Leave::NewSnip => self.new_snip(),
        }
    }

    /// Turns the widget into the viewer: bigger, centered, no longer on top of everything.
    fn open_viewer(&mut self, ui: &mut Ctx) {
        let Some(s) = &self.last else { return };
        self.viewer = Some(Viewer::new(ui, &s.img));
        self.auto_close = None;
        if let Some(hwnd) = app::native_window() {
            capture::center_window(hwnd as _, VIEWER_SIZE.0, VIEWER_SIZE.1);
        }
    }
}

fn newest_snip() -> Option<PathBuf> {
    std::fs::read_dir(capture::snap_dir())
        .ok()?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("png")))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn dims(s: &Snap) -> String {
    format!("{} \u{00d7} {} px", s.img.w, s.img.h)
}

/// First frame: decode the file, then show the window in the bottom-right corner without
/// taking focus (grail's first show doesn't activate).
fn start(ui: &mut Ctx, app: &mut App) {
    if let Some(img) = app.file.as_deref().and_then(capture::load_png) {
        let t = capture::thumbnail(&img, 800);
        let tex = ui.image_create(t.w, t.h, &t.rgba);
        app.last = Some(Snap { path: app.file.clone().unwrap_or_default(), img, tex });
    }
    if app.fresh {
        app.auto_close = Some(Instant::now());
    }
    #[cfg(debug_assertions)]
    if std::env::var_os("SNAPZ_VIEWER").is_some() {
        app.open_viewer(ui); // screenshots of the viewer
        if let Some(v) = app.viewer.as_mut() {
            v.demo();
        }
        if std::env::var_os("SNAPZ_CONFIRM").is_some() {
            app.confirm = Some(Leave::Close);
        }
    }
    if std::env::var_os("GRAIL_SCREENSHOT").is_none() {
        if let Some(hwnd) = app::native_window() {
            capture::place_bottom_right(hwnd as _);
        }
        app::set_visible(true);
    }
}

/// The widget's thumbnail; true when clicked (open the viewer).
fn thumbnail(ui: &mut Ctx, s: &Snap) -> bool {
    let (tex, w, h) = (s.tex, s.img.w as f32, s.img.h as f32);
    let r = ui.canvas(
        Some("thumb"),
        FILL,
        FILL,
        Some(Rc::new(move |ui: &mut Ctx, r: Rect| {
            // Always the full width of the panel. A wide snip is centered on a muted band; a tall
            // one is cut at the bottom, keeping its top (where titles and headers are).
            let ih = h * r.w / w;
            let white = Color::rgba(255, 255, 255, 255);
            if ih <= r.h {
                ui.draw_rect(r, corners(10.0), Color::HOVER);
                let ir = rect(r.x, r.y + (r.h - ih) / 2.0, r.w, ih);
                ui.draw_image(tex, ir, rect(0.0, 0.0, 1.0, 1.0), corners(10.0), white);
            } else {
                ui.draw_image(tex, r, rect(0.0, 0.0, 1.0, r.h / ih), corners(10.0), white);
            }
        })),
    );
    if r.hovered {
        ui.request_cursor(Cursor::Hand);
        ui.tooltip("View");
    }
    r.clicked
}

/// The widget's lower part: full-width name, then size on the left and actions on the right.
fn details(ui: &mut Ctx, app: &mut App) {
    let Some(s) = &app.last else { return };
    let (name, size) = (file_name(&s.path), dims(s));
    // nowrap text in a FILL box ends in an ellipsis when it doesn't fit
    ui.text_ex(&name, &TextOpts { font: FONT_MEDIUM, size: 13.0, nowrap: true, width: FILL, ..Default::default() });
    ui.row(Boxed { width: FILL, justify: Justify::Between, align: Align::Center, ..Default::default() }, |ui| {
        ui.text_ex(&size, &TextOpts { size: 12.0, color: Color::TEXT_MUTED, tabular: true, nowrap: true, ..Default::default() });
        actions(ui, app);
    });
}

/// Copy image and path, (viewer: open in the default app), show in folder, delete, new snip.
fn actions(ui: &mut Ctx, app: &mut App) {
    let Some(s) = &app.last else { return };
    let path = s.path.clone();
    let copied = app.copied_at.is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
    if copied {
        ui.request_wakeup(1.5);
    }
    let in_viewer = app.viewer.is_some();
    let mut delete = false;
    ui.row(Boxed { gap: 2.0, align: Align::Center, ..Default::default() }, |ui| {
        let copy_icon = if copied { icons::CHECK } else { icons::COPY };
        let copy_color = if copied { Color::SUCCESS } else { Color::default() };
        if ui.icon_button(copy_icon, ButtonOpts { color: copy_color, shortcut: Some("Ctrl C"), ..small(if copied { "Copied" } else { "Copy image and path" }) }) {
            app.copy();
        }
        if in_viewer && ui.icon_button(icons::EXTERNAL_LINK, small("Open in the default app")) {
            open_url(&path.to_string_lossy());
        }
        if ui.icon_button(icons::FOLDER_OPEN, small("Show in folder")) {
            capture::reveal(&path);
        }
        if ui.icon_button(icons::TRASH_2, small("Move to Recycle Bin")) {
            delete = true;
        }
        if ui.icon_button(icons::SCISSORS, ButtonOpts { shortcut: Some("PrtSc"), ..small("New snip") }) {
            app.leave(Leave::NewSnip);
        }
    });
    if delete {
        if capture::recycle(&path) {
            app::quit();
        } else {
            ui.toast("Couldn't delete the snip", ToastOpts { description: Some("It may be open in another app."), tone: Tone::Danger, ..Default::default() });
        }
    }
}

/// A small ghost icon button for the action rows.
fn small(tip: &str) -> ButtonOpts<'_> {
    ButtonOpts { size: ControlSize::Sm, variant: ButtonVariant::Ghost, tooltip: Some(tip), ..Default::default() }
}

#[derive(Clone, Copy)]
enum ZoomCmd {
    In,
    Out,
    Fit,
    Real,
}

/// The viewer: a toolbar (zoom controls, size, actions) above the zoom/pan canvas.
fn viewer_panel(ui: &mut Ctx, app: &mut App) {
    let r = app.view_rect;
    let (Some(v), Some(s)) = (app.viewer.as_ref(), app.last.as_ref()) else { return };
    let size = dims(s);
    let pct = format!("{}%", v.percent(ui, r));
    let fitted = v.is_fit();
    let has_shapes = !v.shapes().is_empty();
    let outline_tool = matches!(v.tool, Tool::Rect | Tool::Ellipse);
    let mut tools = TOOLS.map(|t| t == v.tool);
    let mut color = v.color;
    let dirty = v.is_dirty();
    let saved_note = app.saved.filter(|(t, _)| t.elapsed() < Duration::from_secs(2)).map(|(_, note)| note);
    if saved_note.is_some() {
        ui.request_wakeup(2.0);
    }
    let mut cmd = None;
    let mut undo = ui.shortcut(MOD_CTRL, Key::Z);
    let mut save = if ui.shortcut(MOD_CTRL, Key::S) {
        Some(SaveMode::Overwrite)
    } else if ui.shortcut(MOD_CTRL | MOD_SHIFT, Key::S) {
        Some(SaveMode::Copy)
    } else {
        None
    };
    if !ui.wants_keyboard() {
        if ui.key_pressed(Key::Equal) {
            cmd = Some(ZoomCmd::In);
        } else if ui.key_pressed(Key::Minus) {
            cmd = Some(ZoomCmd::Out);
        } else if ui.key_pressed(Key::Num0) {
            cmd = Some(ZoomCmd::Fit);
        } else if ui.key_pressed(Key::Num1) {
            cmd = Some(ZoomCmd::Real);
        }
        for (i, k) in [Key::H, Key::R, Key::E, Key::X].into_iter().enumerate() {
            if ui.shortcut(0, k) {
                tools = [false; 4];
                tools[i] = true;
            }
        }
    }
    ui.row(Boxed { width: FILL, pad_x: 10.0, pad_y: 6.0, gap: 2.0, align: Align::Center, ..Default::default() }, |ui| {
        if ui.icon_button(icons::MINUS, ButtonOpts { shortcut: Some("-"), ..small("Zoom out") }) {
            cmd = Some(ZoomCmd::Out);
        }
        ui.text_ex(&pct, &TextOpts { size: 12.0, tabular: true, align: TextAlign::Center, width: px(46.0), ..Default::default() });
        if ui.icon_button(icons::PLUS, ButtonOpts { shortcut: Some("+"), ..small("Zoom in") }) {
            cmd = Some(ZoomCmd::In);
        }
        ui.gap(6.0);
        if ui.button("Fit", ButtonOpts { selected: fitted, shortcut: Some("0"), ..small("Fit to window") }) {
            cmd = Some(ZoomCmd::Fit);
        }
        if ui.button("1:1", ButtonOpts { shortcut: Some("1"), ..small("Actual size") }) {
            cmd = Some(ZoomCmd::Real);
        }
        divider(ui);
        ui.toggle_group(
            "tools",
            &["Pan  H", "Rectangle  R", "Ellipse  E", "Redact  X"],
            &mut tools,
            ToggleGroupOpts { icons: Some(&[icons::MOVE, icons::SQUARE, icons::CIRCLE, icons::EYE_OFF]), exclusive: true, icon_only: true, size: ControlSize::Sm, ..Default::default() },
        );
        if outline_tool {
            ui.gap(6.0);
            for (i, c) in annotate::COLORS.iter().enumerate() {
                ui.push_id_int(i as i32);
                if swatch(ui, *c, annotate::COLOR_NAMES[i], i == color) {
                    color = i;
                }
                ui.pop_id();
            }
        }
        ui.gap(4.0);
        if ui.icon_button(icons::UNDO_2, ButtonOpts { disabled: !has_shapes, shortcut: Some("Ctrl Z"), ..small("Undo") }) {
            undo = true;
        }
        ui.spacer();
        let muted = TextOpts { size: 12.0, color: Color::TEXT_MUTED, tabular: true, nowrap: true, ..Default::default() };
        if let Some(note) = saved_note {
            ui.row(Boxed { gap: 4.0, align: Align::Center, ..Default::default() }, |ui| {
                ui.icon(icons::CHECK, 12.0, Color::SUCCESS);
                ui.text_ex(&format!("{note} and copied"), &muted);
            });
            ui.gap(10.0);
        } else if dirty {
            ui.text_ex("Unsaved changes", &muted);
            ui.gap(10.0);
        }
        ui.text_ex(&size, &muted);
        ui.gap(8.0);
        actions(ui, app);
        ui.gap(6.0);
        let o = SplitButtonOpts { size: ControlSize::Sm, icon: Some(icons::SAVE), disabled: !dirty && !has_shapes, ..Default::default() };
        match ui.split_button("Save", &["Save as copy"], o) {
            0 => save = Some(SaveMode::Overwrite),
            1 => save = Some(SaveMode::Copy),
            _ => {}
        }
    });
    if let Some(mode) = save {
        app.save(ui, mode);
    }
    if let Some(v) = app.viewer.as_mut() {
        if let Some(i) = tools.iter().position(|&on| on) {
            v.tool = TOOLS[i];
        }
        v.color = color;
        if undo {
            v.undo();
        }
        match cmd {
            Some(ZoomCmd::In) => v.zoom_in(ui, r),
            Some(ZoomCmd::Out) => v.zoom_out(ui, r),
            Some(ZoomCmd::Fit) => v.fit(),
            Some(ZoomCmd::Real) => v.real_size(ui, r),
            None => {}
        }
    }
    ui.separator();
    ui.boxed(Boxed { width: FILL, height: FILL, bg: Color::HOVER, ..Default::default() }, |ui| {
        if let Some(v) = app.viewer.as_mut() {
            app.view_rect = v.canvas(ui);
        }
    });
    confirm_dialog(ui, app);
}

/// The annotation tools, in toolbar order.
const TOOLS: [Tool; 4] = [Tool::Pan, Tool::Rect, Tool::Ellipse, Tool::Redact];

/// "Save changes?" when leaving the viewer with unsaved edits.
fn confirm_dialog(ui: &mut Ctx, app: &mut App) {
    let Some(how) = app.confirm else { return };
    let name = app.last.as_ref().map(|s| file_name(&s.path)).unwrap_or_default();
    let desc = format!("Your edits to {name} aren't saved. Save overwrites the file; the edits are lost if you don't save.");
    let mut open = true;
    let mut choice = None;
    ui.dialog("Save changes?", &mut open, DialogOpts { description: Some(&desc), width: 420.0, ..Default::default() }, |ui| {
        ui.dialog_footer(|ui| {
            if ui.button("Cancel", ButtonOpts { variant: ButtonVariant::Ghost, ..Default::default() }) {
                choice = Some(None);
            }
            if ui.button("Don't save", ButtonOpts { variant: ButtonVariant::Outline, ..Default::default() }) {
                choice = Some(Some(false));
            }
            if ui.button("Save", ButtonOpts { variant: ButtonVariant::Primary, ..Default::default() }) {
                choice = Some(Some(true));
            }
        });
    });
    match choice {
        Some(Some(save)) => {
            app.confirm = None;
            if !save || app.save(ui, SaveMode::Overwrite) {
                app.go(how);
            }
        }
        Some(None) => app.confirm = None,
        None if !open => app.confirm = None, // closed with Esc, the X or a click outside
        None => {}
    }
}

/// A thin vertical line between toolbar groups.
fn divider(ui: &mut Ctx) {
    ui.gap(6.0);
    ui.boxed(Boxed { width: px(1.0), height: px(18.0), bg: Color::BORDER, ..Default::default() }, |_| {});
    ui.gap(6.0);
}

/// A round color choice; a ring marks the selected one. True when clicked.
fn swatch(ui: &mut Ctx, c: [u8; 3], name: &str, selected: bool) -> bool {
    let fill = Color::rgba(c[0], c[1], c[2], 255);
    let r = ui.canvas(
        Some("swatch"),
        px(22.0),
        px(22.0),
        Some(Rc::new(move |ui: &mut Ctx, r: Rect| {
            let center = vec2(r.x + r.w / 2.0, r.y + r.h / 2.0);
            if selected {
                ui.draw_arc(center, 9.5, 0.0, std::f32::consts::TAU, 1.5, Color::FOREGROUND);
            }
            ui.draw_circle(center, 6.5, fill);
        })),
    );
    if r.hovered {
        ui.request_cursor(Cursor::Hand);
        ui.tooltip(name);
    }
    r.clicked
}

/// No snips in the folder yet: an empty thumbnail area and the same rows, with a key hint.
fn empty(ui: &mut Ctx, app: &mut App) {
    ui.boxed(Boxed { dir: Dir::Stack, width: FILL, height: FILL, radius: 10.0, bg: Color::HOVER, align: Align::Center, justify: Justify::Center, ..Default::default() }, |ui| {
        ui.icon(icons::IMAGE, 28.0, Color::TEXT_MUTED);
    });
    ui.text_ex("No snips yet", &TextOpts { font: FONT_MEDIUM, size: 13.0, nowrap: true, width: FILL, ..Default::default() });
    ui.row(Boxed { width: FILL, justify: Justify::Between, align: Align::Center, ..Default::default() }, |ui| {
        ui.row(Boxed { gap: 6.0, align: Align::Center, ..Default::default() }, |ui| {
            ui.kbd("PrtSc");
            ui.text_ex("to snip", &TextOpts { size: 12.0, color: Color::TEXT_MUTED, nowrap: true, ..Default::default() });
        });
        if ui.icon_button(icons::SCISSORS, ButtonOpts { shortcut: Some("PrtSc"), ..small("New snip") }) {
            app.new_snip();
        }
    });
}

fn frame(ui: &mut Ctx, app: &mut App) {
    if !app.started {
        app.started = true;
        start(ui, app);
    }
    if let Some(at) = app.snip_at {
        if Instant::now() >= at {
            daemon::request_snip();
            app::quit();
        } else {
            ui.request_wakeup(0.05);
        }
    }
    if let Some(t) = app.auto_close {
        // A real press, not focus: Windows may hand the new widget focus on its own after the
        // overlay closes, which would wrongly cancel the countdown.
        if ui.mouse_clicked(MouseButton::Left) || ui.mouse_clicked(MouseButton::Right) {
            app.auto_close = None; // the user clicked into it: keep it until they close it
        } else if app::native_window().is_some_and(|h| capture::mouse_over(h as _)) {
            app.auto_close = Some(Instant::now());
            ui.request_wakeup(0.25);
        } else if t.elapsed() >= AUTO_CLOSE {
            app::quit();
        } else {
            ui.request_wakeup(0.25);
        }
    }
    if ui.shortcut(MOD_CTRL, Key::C) {
        app.copy();
    }
    // In the viewer, closing (X, Alt+F4, Esc) first asks about unsaved edits.
    app::set_close_guard(app.viewer.is_some());
    if ui.key_pressed(Key::Escape) && app.confirm.is_none() {
        app.leave(Leave::Close);
    }

    let dark = ui.theme_mode() == ThemeMode::Dark;
    let mut open = false;
    ui.column(Boxed { width: FILL, height: FILL, bg: if dark { Color::BACKGROUND } else { Color::SURFACE_MUTED }, ..Default::default() }, |ui| {
        let name = app.last.as_ref().map(|s| file_name(&s.path)).unwrap_or_default();
        let dirty = app.viewer.as_ref().is_some_and(|v| v.is_dirty());
        let (label, dot) = match (app.viewer.is_some(), app.fresh, app.copied_on_snip) {
            (true, _, _) => (name.as_str(), dirty.then_some(Color::WARNING)), // dot: unsaved edits
            (false, true, true) => ("Snip saved and copied", Some(Color::SUCCESS)),
            (false, true, false) => ("Snip saved", Some(Color::SUCCESS)),
            _ => ("Snapz", None),
        };
        ui.title_bar(&mut app.title_bar, TitleBarOpts { label, dot, theme_toggle: false, ..Default::default() });
        if app::take_close_request() && app.confirm.is_none() {
            app.leave(Leave::Close);
        }
        ui.column(Boxed { width: FILL, height: FILL, pad_x: 8.0, pad_bottom: 8.0, ..Default::default() }, |ui| {
            let viewing = app.viewer.is_some();
            let panel = Boxed {
                width: FILL,
                height: FILL,
                pad: if viewing { 0.0 } else { 12.0 },
                gap: if viewing { 0.0 } else { 10.0 },
                radius: 14.0,
                border: 1.0,
                clip: true,
                bg: if dark { Color::SURFACE_MUTED } else { Color::BACKGROUND },
                ..Default::default()
            };
            ui.column(panel, |ui| {
                if viewing {
                    viewer_panel(ui, app);
                } else if let Some(s) = &app.last {
                    open = thumbnail(ui, s);
                    details(ui, app);
                } else {
                    empty(ui, app);
                }
            });
        });
    });
    if open {
        app.open_viewer(ui);
    }
}

fn widget(app: App) {
    let mut app = app;
    let desc = AppDesc {
        title: "Snapz".into(),
        width: 360,
        height: 300,
        min_width: 360,
        min_height: 240,
        borderless: true,
        // shown by the first frame, once it sits in the corner
        hidden: std::env::var_os("GRAIL_SCREENSHOT").is_none(),
        follow_system_theme: true,
        ..Default::default()
    };
    grail::run(desc, move |ui| frame(ui, &mut app)).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--daemon") => daemon::run(),
        Some("--stop") => daemon::request_quit(),
        Some("--snip") => {
            let file = args.get(1).map(PathBuf::from);
            let copied = args.iter().any(|a| a == "--copied");
            widget(App { file, fresh: true, copied_on_snip: copied, ..Default::default() });
        }
        _ => {
            if std::env::var_os("GRAIL_SCREENSHOT").is_none() && !daemon::running() {
                daemon::launch();
            }
            widget(App { file: newest_snip(), ..Default::default() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_never_leaks_what_is_redacted() {
        let img = Image { w: 4, h: 4, rgba: vec![255; 4 * 4 * 4] };
        let redaction = annotate::Shape { tool: Tool::Redact, a: (0.0, 0.0), b: (4.0, 4.0), color: [0; 3] };
        let path = Path::new("a.png");

        let (out, text) = copy_content(&img, &[redaction], true, path);
        assert!(out.rgba.chunks_exact(4).all(|p| p == [0, 0, 0, 255]));
        assert_eq!(text, None); // the file isn't redacted yet

        let (out, text) = copy_content(&img, &[redaction], false, path);
        assert!(out.rgba.chunks_exact(4).all(|p| p == [0, 0, 0, 255]));
        assert_eq!(text.as_deref(), Some("\"a.png\""));

        assert_eq!(copy_content(&img, &[], false, path).0.rgba, img.rgba);
    }
}
