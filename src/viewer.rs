//! The image viewer the widget turns into when its thumbnail is clicked: wheel to zoom around
//! the cursor, drag to pan (or to draw, with an annotation tool), double-click to switch
//! between fit and 100%.
use std::rc::Rc;

use grail::*;

use crate::annotate::{self, Shape, Tool};
use crate::capture::{self, Image};

/// Space kept around the image when it is fitted.
const FIT_MARGIN: f32 = 24.0;
/// Zoom limits, in screen pixels per image pixel.
const MIN_ZOOM: f32 = 0.02;
const MAX_ZOOM: f32 = 32.0;
/// One wheel notch or one +/- press.
const STEP: f32 = 1.25;
/// Smaller drags than this (image pixels) are clicks, not shapes.
const MIN_SHAPE: f32 = 3.0;

pub struct Viewer {
    /// The image and box-filtered halvings of it, largest first, as (texture, width).
    /// Zoomed out, the smallest one still at least as wide as the screen size is drawn, so text
    /// stays readable instead of aliasing.
    levels: Vec<(Texture, f32)>,
    w: f32,
    h: f32,
    /// Fitted to the window (follows resizes) until the user zooms or pans.
    fit: bool,
    /// Points per image pixel, used when not fitted.
    scale: f32,
    /// Offset of the image center from the canvas center, in points.
    pan: Vec2,
    drag_from: Option<Vec2>,

    pub tool: Tool,
    pub color: usize,
    shapes: Vec<Shape>,
    /// The shape being dragged out.
    draft: Option<Shape>,
    /// Shapes changed since the last save.
    dirty: bool,
    /// A zoom gliding toward its target.
    anim: Option<ZoomAnim>,
}

/// The zoom eases toward `target` while the image point `u` (image-center-relative, in
/// image pixels) stays under `at` (canvas-center-relative, in points).
#[derive(Clone, Copy)]
struct ZoomAnim {
    target: f32,
    at: Vec2,
    u: Vec2,
}

/// How fast the zoom catches up (per second; higher is snappier).
const ZOOM_SPEED: f32 = 22.0;

/// The scale and pan to draw with in canvas `r`.
fn view(r: Rect, w: f32, h: f32, dpi: f32, fit: bool, scale: f32, pan: Vec2) -> (f32, Vec2) {
    if fit {
        let s = ((r.w - 2.0 * FIT_MARGIN) / w).min((r.h - 2.0 * FIT_MARGIN) / h).min(1.0 / dpi); // never above 100%
        (s.max(MIN_ZOOM / dpi), vec2(0.0, 0.0))
    } else {
        (scale, pan)
    }
}

/// Points of an ellipse outline inside (l, t, r, b), for drawing.
fn ellipse_points(l: f32, t: f32, r: f32, b: f32) -> Vec<Vec2> {
    let (cx, cy, rx, ry) = ((l + r) / 2.0, (t + b) / 2.0, (r - l) / 2.0, (b - t) / 2.0);
    (0..72).map(|i| {
        let a = i as f32 / 72.0 * std::f32::consts::TAU;
        vec2(cx + rx * a.cos(), cy + ry * a.sin())
    })
    .collect()
}

impl Viewer {
    pub fn new(ui: &mut Ctx, img: &Image) -> Self {
        let mut levels = vec![(ui.image_create(img.w, img.h, &img.rgba), img.w as f32)];
        let longest = img.w.max(img.h);
        let mut max = longest / 2;
        while max >= 256 {
            let t = capture::thumbnail(img, max);
            levels.push((ui.image_create(t.w, t.h, &t.rgba), t.w as f32));
            max /= 2;
        }
        Viewer {
            levels,
            w: img.w as f32,
            h: img.h as f32,
            fit: true,
            scale: 1.0,
            pan: vec2(0.0, 0.0),
            drag_from: None,
            tool: Tool::Pan,
            color: 0,
            shapes: Vec::new(),
            draft: None,
            dirty: false,
            anim: None,
        }
    }

    /// Sample shapes for screenshots of the viewer (debug builds, SNAPZ_VIEWER).
    #[cfg(debug_assertions)]
    pub fn demo(&mut self) {
        let (w, h) = (self.w, self.h);
        let c = annotate::COLORS;
        self.shapes.push(Shape { tool: Tool::Rect, a: (w * 0.08, h * 0.1), b: (w * 0.45, h * 0.4), color: c[0] });
        self.shapes.push(Shape { tool: Tool::Ellipse, a: (w * 0.55, h * 0.15), b: (w * 0.9, h * 0.55), color: c[3] });
        self.shapes.push(Shape { tool: Tool::Redact, a: (w * 0.15, h * 0.65), b: (w * 0.6, h * 0.78), color: c[0] });
        self.tool = Tool::Rect;
        self.dirty = true;
    }

    pub fn shapes(&self) -> &[Shape] {
        &self.shapes
    }

    pub fn undo(&mut self) {
        if self.shapes.pop().is_some() {
            self.dirty = true;
        }
    }

    /// Edits not saved yet.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn mark_saved(&mut self) {
        self.dirty = false;
    }

    /// Zoom by `factor` (on top of a zoom still in flight) keeping the image point under `at`
    /// (relative to the canvas center) still. The change glides; see `step`.
    fn zoom(&mut self, r: Rect, dpi: f32, factor: f32, at: Vec2) {
        let base = self.anim.map(|a| a.target);
        self.zoom_to(r, dpi, base, factor, at);
    }

    fn zoom_to(&mut self, r: Rect, dpi: f32, base: Option<f32>, factor: f32, at: Vec2) {
        let (s, p) = view(r, self.w, self.h, dpi, self.fit, self.scale, self.pan);
        self.scale = s;
        self.pan = p;
        self.fit = false;
        let target = (base.unwrap_or(s) * factor).clamp(MIN_ZOOM / dpi, MAX_ZOOM / dpi);
        let u = vec2((at.x - p.x) / s, (at.y - p.y) / s);
        self.anim = Some(ZoomAnim { target, at, u });
    }

    fn actual_size(&mut self, r: Rect, dpi: f32, at: Vec2) {
        self.zoom_to(r, dpi, Some(1.0 / dpi), 1.0, at);
    }

    /// Advances a running zoom glide by this frame's time.
    fn step(&mut self, ui: &mut Ctx) {
        let Some(a) = self.anim else { return };
        let dt = ui.delta_time().clamp(0.0, 1.0 / 60.0); // the first frame after idle has a huge dt
        let k = 1.0 - (-dt * ZOOM_SPEED).exp();
        let ls = self.scale.ln() + (a.target.ln() - self.scale.ln()) * k;
        let done = (a.target.ln() - ls).abs() < 0.002;
        self.scale = if done { a.target } else { ls.exp() };
        self.pan = vec2(a.at.x - a.u.x * self.scale, a.at.y - a.u.y * self.scale);
        if done {
            self.anim = None;
        } else {
            ui.request_wakeup(0.0);
        }
    }

    /// Zoom in percent of real pixels, for the toolbar.
    pub fn percent(&self, ui: &Ctx, r: Rect) -> i32 {
        let dpi = ui.dpi_scale();
        (view(r, self.w, self.h, dpi, self.fit, self.scale, self.pan).0 * dpi * 100.0).round() as i32
    }

    /// Toolbar commands.
    pub fn zoom_in(&mut self, ui: &Ctx, r: Rect) {
        self.zoom(r, ui.dpi_scale(), STEP, vec2(0.0, 0.0));
    }
    pub fn zoom_out(&mut self, ui: &Ctx, r: Rect) {
        self.zoom(r, ui.dpi_scale(), 1.0 / STEP, vec2(0.0, 0.0));
    }
    pub fn is_fit(&self) -> bool {
        self.fit
    }
    pub fn fit(&mut self) {
        self.anim = None;
        self.fit = true;
    }
    pub fn real_size(&mut self, ui: &Ctx, r: Rect) {
        self.actual_size(r, ui.dpi_scale(), vec2(0.0, 0.0));
    }

    /// The canvas: fills its parent. Returns its rectangle (last frame's) for the toolbar.
    pub fn canvas(&mut self, ui: &mut Ctx) -> Rect {
        self.step(ui);
        let dpi = ui.dpi_scale();
        let (levels, w, h, fit, scale, pan) = (self.levels.clone(), self.w, self.h, self.fit, self.scale, self.pan);
        let mut shapes = self.shapes.clone();
        shapes.extend(self.draft);
        let stroke = annotate::stroke(w as i32, h as i32);
        let res = ui.canvas(
            Some("viewer"),
            FILL,
            FILL,
            Some(Rc::new(move |ui: &mut Ctx, r: Rect| {
                let (s, p) = view(r, w, h, dpi, fit, scale, pan);
                let (iw, ih) = (w * s, h * s);
                let (ox, oy) = (r.x + r.w / 2.0 + p.x - iw / 2.0, r.y + r.h / 2.0 + p.y - ih / 2.0);
                let on_screen = iw * dpi;
                let tex = levels.iter().rev().find(|(_, lw)| *lw >= on_screen).unwrap_or(&levels[0]).0;
                ui.push_clip(r);
                ui.draw_image(tex, rect(ox, oy, iw, ih), rect(0.0, 0.0, 1.0, 1.0), corners(0.0), Color::rgba(255, 255, 255, 255));
                for sh in &shapes {
                    let (l, t, rr, b) = sh.bounds();
                    let (l, t, rr, b) = (ox + l * s, oy + t * s, ox + rr * s, oy + b * s);
                    let c = Color::rgba(sh.color[0], sh.color[1], sh.color[2], 255);
                    match sh.tool {
                        Tool::Redact => ui.draw_rect(rect(l, t, rr - l, b - t), corners(0.0), Color::rgba(0, 0, 0, 255)),
                        Tool::Rect => ui.draw_polyline(&[vec2(l, t), vec2(rr, t), vec2(rr, b), vec2(l, b)], stroke * s, c, true),
                        Tool::Ellipse => ui.draw_polyline(&ellipse_points(l, t, rr, b), stroke * s, c, true),
                        Tool::Pan => {}
                    }
                }
                ui.pop_clip();
            })),
        );
        let r = res.rect;
        let at = vec2(res.mouse.x - r.w / 2.0, res.mouse.y - r.h / 2.0);
        let (s, p) = view(r, w, h, dpi, self.fit, self.scale, self.pan);
        // the mouse in image pixels, kept on the image
        let img_pt = (
            ((res.mouse.x - (r.w / 2.0 + p.x - w * s / 2.0)) / s).clamp(0.0, w),
            ((res.mouse.y - (r.h / 2.0 + p.y - h * s / 2.0)) / s).clamp(0.0, h),
        );

        if res.hovered {
            let dy = ui.scroll_delta().y;
            if dy != 0.0 {
                self.zoom(r, dpi, STEP.powf(dy), at);
            }
            ui.request_cursor(match self.tool {
                Tool::Pan => Cursor::Move,
                _ => Cursor::Arrow,
            });
        }

        if self.tool != Tool::Pan {
            if res.pressed {
                let color = annotate::COLORS[self.color];
                let d = self.draft.get_or_insert(Shape { tool: self.tool, a: img_pt, b: img_pt, color });
                d.b = img_pt;
            } else if let Some(d) = self.draft.take() {
                let (l, t, rr, b) = d.bounds();
                if rr - l >= MIN_SHAPE && b - t >= MIN_SHAPE {
                    self.shapes.push(d);
                    self.dirty = true;
                }
            }
        } else if res.double_clicked {
            if self.fit {
                self.actual_size(r, dpi, at);
            } else {
                self.anim = None;
                self.fit = true;
            }
            self.drag_from = None;
        } else if res.pressed {
            let m = ui.mouse_pos();
            if let Some(from) = self.drag_from {
                if from.x != m.x || from.y != m.y {
                    self.anim = None; // grabbing the image stops a zoom glide
                    self.scale = s;
                    self.pan = vec2(p.x + m.x - from.x, p.y + m.y - from.y);
                    self.fit = false;
                }
            }
            self.drag_from = Some(m);
        } else {
            self.drag_from = None;
        }
        if r.w == 0.0 {
            ui.request_wakeup(0.0); // first frame: no rectangle yet for the toolbar's numbers
        }
        r
    }
}
