//! The default window title bar. Every grail app draws this instead of the OS title bar
//! (`AppDesc { borderless: true, .. }`): same surface as the sidebar, 34 pt high, no bottom
//! border, an optional status dot and label at the left, a drag area, a theme toggle and the
//! minimize / maximize / close buttons.
use crate::*;
use std::{cell::Cell, rc::Rc};

/// Height of the title bar in points.
pub const TITLE_BAR_HEIGHT: f32 = 34.0;

/// State between frames (a press on the drag area that may become a window drag).
/// Keep one next to your app state.
#[derive(Default)]
pub struct TitleBar {
    /// Where the press landed, while moving past `DRAG_START` should still start a window drag.
    drag_from: Option<Vec2>,
}

/// Points the mouse must move with the button held before the window starts to move.
const DRAG_START: f32 = 3.0;

#[derive(Clone, Copy)]
pub struct TitleBarOpts<'a> {
    /// outer padding; unset sides keep the default, 0 is honored
    pub padding: crate::Pad,
    /// density for this use; None follows the theme
    pub density: Option<crate::Density>,
    /// Text at the left (app name, model or document status). Empty: none.
    pub label: &'a str,
    /// A small status dot before the label (success / warning / muted). None: no dot.
    pub dot: Option<Color>,
    /// Show the light/dark toggle before the window buttons.
    pub theme_toggle: bool,
    /// Background. None: the shell chrome color (the sidebar's): `SURFACE_MUTED` in light mode,
    /// `BACKGROUND` in dark mode, so the content panel reads as raised.
    pub bg: Option<Color>,
}

impl Default for TitleBarOpts<'_> {
    fn default() -> Self {
        TitleBarOpts {
            label: "",
            dot: None,
            theme_toggle: true,
            bg: None,
            padding: Pad::NONE,
            density: None,
        }
    }
}

/// Carries out a window action: grail's window layer with the `app` feature, otherwise the host's `Platform`.
#[cfg(feature = "app")]
fn act(_ui: &mut Ctx, a: WindowAction) {
    match a {
        WindowAction::Drag => crate::app::drag_window(),
        WindowAction::Minimize => crate::app::minimize(),
        WindowAction::ToggleMaximize => crate::app::toggle_maximize(),
        WindowAction::Close => crate::app::close(),
    }
}

#[cfg(not(feature = "app"))]
fn act(ui: &mut Ctx, a: WindowAction) {
    if let Some(p) = ui.platform.as_mut() {
        p.window_action(a);
    }
}

#[cfg(feature = "app")]
fn maximized(_ui: &mut Ctx) -> bool {
    crate::app::is_maximized()
}

#[cfg(not(feature = "app"))]
fn maximized(ui: &mut Ctx) -> bool {
    ui.platform.as_mut().is_some_and(|p| p.window_maximized())
}

/// A compact 32 x 26 window button: rounded hover fill, icon centered; `danger` turns the hover red (close).
fn window_button(ui: &mut Ctx, id: &str, icon: &'static str, danger: bool) -> bool {
    let hover = Rc::new(Cell::new(false));
    let h = hover.clone();
    let r = ui.canvas(
        Some(id),
        px(32.0),
        px(26.0),
        Some(Rc::new(move |ui: &mut Ctx, r: Rect| {
            let (bg, fg) = match (h.get(), danger) {
                (true, true) => (Color::hex(0xC42B1C), Color::hex(0xFFFFFF)),
                (true, false) => (Color::HOVER, Color::FOREGROUND),
                _ => (Color::TRANSPARENT, Color::TEXT_SECONDARY),
            };
            ui.draw_rect(r, corners(6.0), bg);
            ui.draw_icon(icon, r, 13.0, fg);
        })),
    );
    hover.set(r.hovered);
    r.clicked
}

impl Ctx {
    /// The default window title bar; call it first in the frame, above the rest of the window.
    /// Needs `AppDesc { borderless: true, .. }`.
    pub fn title_bar(&mut self, tb: &mut TitleBar, o: TitleBarOpts) {
        self.title_bar_ex(tb, o, |_| {});
    }

    /// Like `title_bar`, with more content at the left, after the label. Use plain boxes and text
    /// there, not widgets: a press on a widget does not reach the drag area.
    pub fn title_bar_ex(
        &mut self,
        tb: &mut TitleBar,
        o: TitleBarOpts,
        left: impl FnOnce(&mut Ctx),
    ) {
        self.title_bar_with(tb, o, left, |_| {});
    }

    /// Like `title_bar_ex`, with content at the right too, before the theme toggle and the window buttons (a
    /// status, a few icon buttons). Widgets work on both sides; only their own area stops dragging the window.
    pub fn title_bar_with(
        &mut self,
        tb: &mut TitleBar,
        o: TitleBarOpts,
        left: impl FnOnce(&mut Ctx),
        right: impl FnOnce(&mut Ctx),
    ) {
        let bg = o.bg.unwrap_or(if self.theme_mode() == ThemeMode::Dark {
            Color::BACKGROUND
        } else {
            Color::SURFACE_MUTED
        });
        self.boxed(
            Boxed {
                dir: Dir::Stack,
                width: FILL,
                height: px(TITLE_BAR_HEIGHT),
                bg,
                ..Default::default()
            },
            |ui| {
                // Behind everything: the drag area. Press and move to move the window, double-click to
                // maximize. The OS drag starts only on movement: its move loop swallows the release and
                // grail loses the mouse position, so starting it on press would break the second click.
                // Presses are read from input events, not by comparing frames: a quick click's down and
                // up can land in one frame, and no later frame may run to show the button went up.
                let r = ui.canvas(Some("titlebar-drag"), FILL, FILL, None);
                if r.double_clicked {
                    act(ui, WindowAction::ToggleMaximize);
                    tb.drag_from = None;
                } else if r.pressed && ui.mpressed[0] {
                    tb.drag_from = Some(r.mouse);
                }
                if !r.pressed {
                    tb.drag_from = None;
                }
                if let Some(from) = tb.drag_from {
                    let (dx, dy) = (r.mouse.x - from.x, r.mouse.y - from.y);
                    if dx * dx + dy * dy >= DRAG_START * DRAG_START {
                        tb.drag_from = None;
                        act(ui, WindowAction::Drag);
                    }
                }

                let pt = ui.tune(ui.theme.pads.title_bar, o.padding, o.density);
                ui.row(
                    Boxed {
                        width: FILL,
                        height: FILL,
                        pad_left: pt.side(16.0, 3),
                        pad_right: pt.side(8.0, 1),
                        gap: 2.0,
                        align: Align::Center,
                        ..Default::default()
                    },
                    |ui| {
                        // Plain boxes, not widgets: presses here still reach the drag area.
                        ui.row(
                            Boxed {
                                gap: 7.0,
                                align: Align::Center,
                                ..Default::default()
                            },
                            |ui| {
                                if let Some(dot) = o.dot {
                                    ui.boxed(
                                        Boxed {
                                            width: px(7.0),
                                            height: px(7.0),
                                            radius: 3.5,
                                            bg: dot,
                                            ..Default::default()
                                        },
                                        |_| {},
                                    );
                                }
                                if !o.label.is_empty() {
                                    ui.text_ex(
                                        o.label,
                                        &TextOpts {
                                            size: 12.0,
                                            color: Color::TEXT_SECONDARY,
                                            ..Default::default()
                                        },
                                    );
                                }
                                left(ui);
                            },
                        );
                        ui.spacer();
                        right(ui);
                        if o.theme_toggle {
                            let dark = ui.theme_mode() == ThemeMode::Dark;
                            if window_button(
                                ui,
                                "win-theme",
                                if dark { icons::SUN } else { icons::MOON },
                                false,
                            ) {
                                ui.set_theme(if dark {
                                    ThemeMode::Light
                                } else {
                                    ThemeMode::Dark
                                });
                            }
                            ui.gap(6.0);
                        }
                        if window_button(ui, "win-min", icons::MINUS, false) {
                            act(ui, WindowAction::Minimize);
                        }
                        let max_icon = if maximized(ui) {
                            icons::MINIMIZE_2
                        } else {
                            icons::SQUARE
                        };
                        if window_button(ui, "win-max", max_icon, false) {
                            act(ui, WindowAction::ToggleMaximize);
                        }
                        if window_button(ui, "win-close", icons::X, true) {
                            act(ui, WindowAction::Close);
                        }
                    },
                );
            },
        );
    }
}
