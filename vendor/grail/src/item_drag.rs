//! Dragging one item (a table row, a list row) onto a drop target, inside the app.
//! The source is the widget the press started on; a chip follows the mouse.
use crate::ctx::*;
use crate::layout::*;
use crate::*;

const START_DISTANCE: f32 = 4.0;

#[derive(Default)]
pub(crate) struct ItemDrag {
    source: Id,
    payload: String,
    label: String,
    start: Vec2,
    live: bool,
    cancelled: bool,
}

/// What the dragged item is doing over a [`Ctx::drop_target`].
#[derive(Clone, Debug, PartialEq)]
pub enum DropState {
    None,
    /// The item is over this target and would land here.
    Over,
    /// The item was released here this frame; holds its payload.
    Dropped(String),
}

impl Ctx {
    /// Makes the widget `id` draggable. Call it each frame after building the widget.
    /// `payload` comes back from [`Ctx::drop_target`]; `label` shows next to the mouse.
    pub fn drag_source(&mut self, id: Id, payload: &str, label: &str) {
        if self.active != id {
            return;
        }
        let mouse = self.mouse_pos();
        if self.item_drag.source != id {
            self.item_drag = ItemDrag {
                source: id,
                payload: payload.to_string(),
                label: label.to_string(),
                start: mouse,
                live: false,
                cancelled: false,
            };
        }
        let d = &mut self.item_drag;
        if !d.live
            && !d.cancelled
            && (mouse.x - d.start.x).hypot(mouse.y - d.start.y) >= START_DISTANCE
        {
            d.live = true;
        }
    }

    /// The payload while an item is being dragged. Still set on the frame it is released,
    /// so a row can ignore the click that ends its own drag.
    pub fn dragged_item(&self) -> Option<&str> {
        self.item_drag
            .live
            .then_some(self.item_drag.payload.as_str())
    }

    /// Makes the widget `id` accept drops. Pass the id of something drawn last frame,
    /// and only call it for targets that can take the current item.
    pub fn drop_target(&mut self, id: Id) -> DropState {
        if !self.item_drag.live || !self.has_prev_rect(id) {
            return DropState::None;
        }
        let (r, m) = (self.prev_rect(id), self.mouse_pos());
        if !(m.x >= r.x && m.x < r.x + r.w && m.y >= r.y && m.y < r.y + r.h) {
            return DropState::None;
        }
        if self.mouse_down(MouseButton::Left) {
            DropState::Over
        } else {
            DropState::Dropped(self.item_drag.payload.clone())
        }
    }

    pub(crate) fn item_drag_end_frame(&mut self) {
        if self.item_drag.live && self.key_pressed(Key::Escape) {
            self.item_drag.live = false;
            self.item_drag.cancelled = true;
            self.kpressed[Key::Escape as usize] = 0;
        }
        if self.item_drag.source != 0 && !self.mouse_down(MouseButton::Left) {
            self.item_drag = ItemDrag::default();
            return;
        }
        if !self.item_drag.live {
            return;
        }
        self.set_cursor(Cursor::Move);
        let m = self.mouse_pos();
        let root = self.float_begin(0x7001719, 0x7FFFFFE0, 0, PLACE_POINT, 0.0);
        let (bg, border, radius) = (
            self.c(Token::SurfaceRaised),
            self.c(Token::Border),
            self.theme.radius_control,
        );
        let n = self.node(root);
        n.fx = m.x + 12.0;
        n.fy = m.y + 10.0;
        n.dir = Dir::Row as u8;
        n.pad = [6.0, 10.0, 6.0, 10.0];
        n.max_w = 280.0;
        n.bg = bg;
        n.border_color = border;
        n.border = 1.0;
        n.radius = corners(radius);
        n.elevation = Elevation::Raised;
        let (fg, fs) = (self.c(Token::Foreground), self.fsz(self.theme.text_sm));
        let label = self.item_drag.label.clone();
        self.text_node(label.as_bytes(), FONT_MEDIUM, fs, fg, false);
        self.float_end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two table rows; returns (row 0 id, row 1 id, what row 1 reports as a drop target, row 0 clicked).
    fn frame(ui: &mut Ctx) -> (Id, Id, DropState, bool) {
        ui.begin_frame(1.0 / 60.0);
        let cols = [TableColumn {
            title: "Name",
            width: FILL,
            ..Default::default()
        }];
        ui.table_begin(
            "t",
            &cols,
            TableOpts {
                selectable: true,
                ..Default::default()
            },
        );
        let clicked = ui.table_row(false);
        let a = ui.table_row_id();
        ui.drag_source(a, "file", "file.txt");
        ui.table_cell_text("file");
        ui.table_row(false);
        let b = ui.table_row_id();
        let state = ui.drop_target(b);
        ui.table_cell_text("folder");
        ui.table_end();
        let clicked = clicked && ui.dragged_item().is_none();
        ui.end_frame();
        (a, b, state, clicked)
    }

    fn centre(ui: &Ctx, id: Id) -> Vec2 {
        let r = ui.get_rect(id);
        Vec2 {
            x: r.x + r.w / 2.0,
            y: r.y + r.h / 2.0,
        }
    }

    fn setup() -> (Ctx, Vec2, Vec2) {
        let mut ui = Ctx::new(&CtxDesc::default());
        ui.set_viewport(400.0, 300.0, 1.0);
        frame(&mut ui);
        let (a, b, ..) = frame(&mut ui);
        let (pa, pb) = (centre(&ui, a), centre(&ui, b));
        (ui, pa, pb)
    }

    fn press_and_drag(ui: &mut Ctx, from: Vec2, to: Vec2) {
        ui.input_mouse_move(from.x, from.y);
        frame(ui);
        ui.input_mouse_button(MouseButton::Left, true);
        frame(ui);
        ui.input_mouse_move(to.x, to.y);
        frame(ui);
    }

    #[test]
    fn dragging_onto_a_target_delivers_the_payload() {
        let (mut ui, a, b) = setup();
        press_and_drag(&mut ui, a, b);
        assert_eq!(ui.dragged_item(), Some("file"));
        assert_eq!(frame(&mut ui).2, DropState::Over);
        ui.input_mouse_button(MouseButton::Left, false);
        assert_eq!(frame(&mut ui).2, DropState::Dropped("file".to_string()));
        assert_eq!(ui.dragged_item(), None);
        assert_eq!(frame(&mut ui).2, DropState::None);
    }

    #[test]
    fn a_plain_click_stays_a_click() {
        let (mut ui, a, _) = setup();
        ui.input_mouse_move(a.x, a.y);
        frame(&mut ui);
        ui.input_mouse_button(MouseButton::Left, true);
        frame(&mut ui);
        ui.input_mouse_button(MouseButton::Left, false);
        assert!(frame(&mut ui).3);
    }

    #[test]
    fn a_drag_released_on_itself_is_not_a_click() {
        let (mut ui, a, _) = setup();
        press_and_drag(
            &mut ui,
            a,
            Vec2 {
                x: a.x + 20.0,
                y: a.y,
            },
        );
        ui.input_mouse_button(MouseButton::Left, false);
        assert!(!frame(&mut ui).3);
    }
}
