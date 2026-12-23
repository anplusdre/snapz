//! Per-side padding overrides and named densities, shared by every component.

/// Padding override. An unset side keeps the component's built-in value; `0.0` really is zero.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pad {
    pub top: Option<f32>,
    pub right: Option<f32>,
    pub bottom: Option<f32>,
    pub left: Option<f32>,
}

impl Pad {
    pub const NONE: Pad = Pad {
        top: None,
        right: None,
        bottom: None,
        left: None,
    };
    pub const fn sides(top: f32, right: f32, bottom: f32, left: f32) -> Pad {
        Pad {
            top: Some(top),
            right: Some(right),
            bottom: Some(bottom),
            left: Some(left),
        }
    }
    pub const fn all(v: f32) -> Pad {
        Pad::sides(v, v, v, v)
    }
    pub const fn xy(x: f32, y: f32) -> Pad {
        Pad::sides(y, x, y, x)
    }
    pub const fn x(v: f32) -> Pad {
        Pad {
            right: Some(v),
            left: Some(v),
            ..Pad::NONE
        }
    }
    pub const fn y(v: f32) -> Pad {
        Pad {
            top: Some(v),
            bottom: Some(v),
            ..Pad::NONE
        }
    }
    pub const fn with_top(mut self, v: f32) -> Pad {
        self.top = Some(v);
        self
    }
    pub const fn with_right(mut self, v: f32) -> Pad {
        self.right = Some(v);
        self
    }
    pub const fn with_bottom(mut self, v: f32) -> Pad {
        self.bottom = Some(v);
        self
    }
    pub const fn with_left(mut self, v: f32) -> Pad {
        self.left = Some(v);
        self
    }
    /// The set sides of `self` over `base`. Order is top, right, bottom, left.
    pub(crate) fn over(self, base: [f32; 4]) -> [f32; 4] {
        [
            self.top.unwrap_or(base[0]),
            self.right.unwrap_or(base[1]),
            self.bottom.unwrap_or(base[2]),
            self.left.unwrap_or(base[3]),
        ]
    }
}

/// How tight components are. `Default` is exactly the built-in spacing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Density {
    /// Padding x 2/3, control heights 24 / 30 / 36.
    Compact,
    #[default]
    Default,
    /// Padding x 1.25, control heights 34 / 40 / 48.
    Comfortable,
}

/// A padding recipe: density first, then the theme part, then the per-use override.
#[derive(Clone, Copy)]
pub(crate) struct PadTune {
    density: Density,
    part: Pad,
    own: Pad,
}

impl PadTune {
    pub(crate) fn apply(self, pad: &mut [f32; 4]) {
        let k = match self.density {
            Density::Default => 1.0,
            Density::Compact => 2.0 / 3.0,
            Density::Comfortable => 1.25,
        };
        if k != 1.0 {
            *pad = pad.map(|v| (v * k * 2.0).round() / 2.0); // stay on the half-point grid
        }
        *pad = self.own.over(self.part.over(*pad));
    }
    /// One inset drawn by hand: `side` is 0 top, 1 right, 2 bottom, 3 left.
    pub(crate) fn side(self, v: f32, side: usize) -> f32 {
        let mut p = [v; 4];
        self.apply(&mut p);
        p[side]
    }
}

impl crate::Ctx {
    pub(crate) fn tune(&self, part: Pad, own: Pad, density: Option<Density>) -> PadTune {
        PadTune {
            density: density.unwrap_or(self.theme.density),
            part,
            own,
        }
    }
    /// The height of a control at the current density, or an exact override.
    pub(crate) fn control_height_for(
        &self,
        s: crate::ControlSize,
        density: Option<Density>,
        exact: Option<f32>,
    ) -> f32 {
        use crate::ControlSize::*;
        let t = &self.theme;
        let base = match s {
            Sm => t.control_sm,
            Md => t.control_md,
            Lg => t.control_lg,
        };
        exact.unwrap_or(
            base + match (density.unwrap_or(t.density), s) {
                (Density::Default, _) => 0.0,
                (Density::Compact, Lg) => -8.0,
                (Density::Compact, _) => -6.0,
                (Density::Comfortable, _) => 4.0,
            },
        )
    }
    /// Sets the density of everything built inside `f`.
    pub fn density_scope<R>(
        &mut self,
        density: Density,
        f: impl FnOnce(&mut crate::Ctx) -> R,
    ) -> R {
        let saved = std::mem::replace(&mut self.theme.density, density);
        let r = f(self);
        self.theme.density = saved;
        r
    }
    /// Overrides any part's padding for everything built inside `f`.
    pub fn with_pads<R>(
        &mut self,
        set: impl FnOnce(&mut crate::Pads),
        f: impl FnOnce(&mut crate::Ctx) -> R,
    ) -> R {
        let saved = self.theme.pads;
        set(&mut self.theme.pads);
        let r = f(self);
        self.theme.pads = saved;
        r
    }
}

/// One padding override per component part, all unset by default. Set through `ui.theme_mut().pads` or `ui.with_pads`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pads {
    pub split_button_menu: Pad,
    pub toggle_group: Pad,
    pub toggle_group_item: Pad,
    pub reactions: Pad,
    pub speed_dial_label: Pad,
    pub user_menu: Pad,
    pub user_menu_header: Pad,
    pub swipe_action: Pad,
    pub inline_edit: Pad,
    pub scrub: Pad,
    pub shortcut_recorder: Pad,
    pub fold_body: Pad,
    pub reasoning: Pad,
    pub tool_call: Pad,
    pub tool_call_body: Pad,
    pub agent_plan: Pad,
    pub agent_plan_title: Pad,
    pub agent_plan_row: Pad,
    pub agent_status: Pad,
    pub source_list_title: Pad,
    pub source_item: Pad,
    pub citation: Pad,
    pub context_meter: Pad,
    pub prompt_suggestion: Pad,
    pub model_item: Pad,
    pub model_picker: Pad,
    pub chat_composer: Pad,
    pub chat_composer_attachments: Pad,
    pub chat_composer_chip: Pad,
    pub menu_bar_item: Pad,
    pub toolbar_separator: Pad,
    pub status_item: Pad,
    pub doc_tabs: Pad,
    pub doc_tab: Pad,
    pub code_header: Pad,
    pub json_row: Pad,
    pub chip: Pad,
    pub nav_item: Pad,
    pub nav_section: Pad,
    pub curve_field: Pad,
    pub gradient_field: Pad,
    pub gradient_row: Pad,
    pub accordion_header: Pad,
    pub accordion_body: Pad,
    pub tree_row: Pad,
    pub list_item: Pad,
    pub table_header: Pad,
    pub table_header_cell: Pad,
    pub table_row: Pad,
    pub table_cell: Pad,
    pub confirm_actions: Pad,
    pub expandable_card: Pad,
    pub expandable_card_body: Pad,
    pub toc_item: Pad,
    pub banner: Pad,
    pub checklist: Pad,
    pub checklist_header: Pad,
    pub checklist_row: Pad,
    pub checklist_step_title: Pad,
    pub radio_card: Pad,
    pub tag_input: Pad,
    pub tag_chip: Pad,
    pub timeline_rail: Pad,
    pub timeline_item: Pad,
    pub reorder_item: Pad,
    pub grid_header_cell: Pad,
    pub grid_cell: Pad,
    pub grid_empty: Pad,
    pub filter_chip: Pad,
    pub filter_item: Pad,
    pub ticker_item: Pad,
    pub spotlight: Pad,
    pub dock: Pad,
    pub tab_bar: Pad,
    pub control_tile: Pad,
    pub now_playing: Pad,
    pub node_toolbar: Pad,
    pub tooltip: Pad,
    pub tooltip_shortcut: Pad,
    pub tooltip_key: Pad,
    pub menu_item: Pad,
    pub menu_separator: Pad,
    pub menu_label: Pad,
    pub select: Pad,
    pub select_list: Pad,
    pub select_empty: Pad,
    pub dialog: Pad,
    pub dialog_footer: Pad,
    pub toast: Pad,
    pub calendar_week: Pad,
    pub date_picker: Pad,
    pub color_field: Pad,
    pub palette_search: Pad,
    pub palette_group: Pad,
    pub palette_item: Pad,
    pub palette_empty: Pad,
    pub palette_footer: Pad,
    pub picker_field: Pad,
    pub check_item: Pad,
    pub multi_select_chip: Pad,
    pub multi_select_chips: Pad,
    pub multi_select_list: Pad,
    pub multi_select_search: Pad,
    pub multi_select_empty: Pad,
    pub date_range_presets: Pad,
    pub date_range_calendar: Pad,
    pub time_list: Pad,
    pub time_dial_field: Pad,
    pub signature_actions: Pad,
    pub dropzone: Pad,
    pub kanban: Pad,
    pub kanban_column: Pad,
    pub kanban_column_header: Pad,
    pub kanban_card: Pad,
    pub gantt_header: Pad,
    pub gantt_row: Pad,
    pub gantt_label: Pad,
    pub gantt_bar: Pad,
    pub chat_message: Pad,
    pub chat_message_header: Pad,
    pub chat_bubble: Pad,
    pub chat_stamp: Pad,
    pub chat_divider: Pad,
    pub typing_row: Pad,
    pub typing_bubble: Pad,
    pub comment: Pad,
    pub comment_actions: Pad,
    pub number: Pad,
    pub inspector_body: Pad,
    pub prop_row: Pad,
    pub prop_scrub: Pad,
    pub kbd: Pad,
    pub button: Pad,
    pub badge: Pad,
    pub card: Pad,
    pub alert: Pad,
    pub empty_state: Pad,
    pub metric_header: Pad,
    pub menu_panel: Pad,
    pub popup_panel: Pad,
    pub toolbar: Pad,
    pub menu_bar: Pad,
    pub status_bar: Pad,
    pub segmented: Pad,
    pub segmented_item: Pad,
    pub input: Pad,
    pub sheet: Pad,
    pub code_block: Pad,
    pub json_view: Pad,
    pub inline_code: Pad,
    pub title_bar: Pad,
    pub log_view: Pad,
    pub hex_view: Pad,
    pub chart_tooltip: Pad,
    pub palette_list: Pad,
    pub week_event: Pad,
    pub input_affix: Pad,
}
