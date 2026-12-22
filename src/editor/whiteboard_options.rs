//! The options of the whiteboards (ADR 0071): what every board does unless
//! told otherwise. The button is in the capsule over the board, its list
//! under it.
//!
//! They belong to this device, like "Auto snap" before them, and hold for
//! every whiteboard. They are read when something is done: changing one
//! never changes what is on a board already.

use atelier_core::ConnectorRoute;
use gpui::{
    AnyElement, Context, CursorStyle, Div, MouseButton, anchored, deferred, div, prelude::*, px,
    svg,
};

use super::Editor;
use super::settings::render_choices;
use super::tooltip;
use super::view_menu::{PAGE_OPENINGS, page_opening_name};
use super::whiteboard_tools::BoardPopover;
use crate::preferences::{BoardOptions, DevicePreferences};
use crate::theme;

/// The shapes a new arrow can take, as the list shows them.
const ARROW_ROUTES: [ConnectorRoute; 3] = [
    ConnectorRoute::Curved,
    ConnectorRoute::Elbow,
    ConnectorRoute::Straight,
];

fn arrow_route_name(route: ConnectorRoute) -> &'static str {
    match route {
        ConnectorRoute::Curved => "Curved",
        ConnectorRoute::Elbow => "Elbow",
        ConnectorRoute::Straight => "Straight",
    }
}

fn on_or_off(is_on: bool) -> &'static str {
    if is_on { "On" } else { "Off" }
}

impl Editor {
    /// Takes the options this device's preferences keep.
    pub(super) fn use_saved_board_options(&mut self, preferences: &DevicePreferences) {
        self.board_options = preferences.board_options;
    }

    /// Changes the options of the whiteboards, and remembers them on this
    /// device.
    pub(super) fn set_board_options(&mut self, options: BoardOptions, cx: &mut Context<Self>) {
        self.board_options = options;
        cx.notify();
        let Some(preferences_file) = &self.preferences_file else {
            return;
        };
        let preferences = DevicePreferences {
            board_options: options,
            ..preferences_file.load()
        };
        if let Err(error) = preferences_file.save(preferences) {
            log::warn!("the options of the whiteboards weren't saved: {error}");
        }
    }

    /// "Auto snap": whether an arrow released near a dot holds on it.
    pub(super) fn toggle_arrow_snap(&mut self, cx: &mut Context<Self>) {
        let options = BoardOptions {
            arrows_snap: !self.board_options.arrows_snap,
            ..self.board_options
        };
        self.set_board_options(options, cx);
    }

    /// The button in the capsule, and the options under it when open.
    pub(super) fn render_board_options_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let is_open = self
            .pane
            .whiteboard
            .as_ref()
            .is_some_and(|view| view.popover == Some(BoardPopover::Options));
        let button = div()
            .id("whiteboard-options")
            .debug_selector(|| "whiteboard-options".to_string())
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .tooltip(tooltip::plain("Whiteboard options"))
            .child(
                svg()
                    .path("icons/sliders-horizontal.svg")
                    .size(px(16.))
                    .text_color(if is_open {
                        theme::palette(cx).accent
                    } else {
                        theme::palette(cx).text_muted
                    }),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.toggle_board_popover(BoardPopover::Options, cx);
            }));
        div()
            .relative()
            .flex_none()
            .child(button)
            .children(is_open.then(|| {
                div().absolute().left_0().top(px(40.)).child(
                    deferred(
                        anchored()
                            .snap_to_window_with_margin(px(theme::PAGE_INSET))
                            .child(self.render_board_options(cx)),
                    )
                    .with_priority(1),
                )
            }))
            .into_any_element()
    }

    /// The list of options.
    fn render_board_options(&self, cx: &mut Context<Self>) -> AnyElement {
        let options = self.board_options;
        let muted = theme::palette(cx).text_muted;
        let line = |name: &'static str, choices: Div| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .child(div().flex_none().child(name))
                .child(choices)
        };
        let pages_open = render_choices(
            "board-option-pages",
            &PAGE_OPENINGS,
            options.pages_open,
            page_opening_name,
            |editor, pages_open, cx| {
                let options = BoardOptions {
                    pages_open,
                    ..editor.board_options
                };
                editor.set_board_options(options, cx);
            },
            cx,
        );
        let new_arrows = render_choices(
            "board-option-arrows",
            &ARROW_ROUTES,
            options.arrow_route,
            arrow_route_name,
            |editor, arrow_route, cx| {
                let options = BoardOptions {
                    arrow_route,
                    ..editor.board_options
                };
                editor.set_board_options(options, cx);
            },
            cx,
        );
        let arrows_snap = render_choices(
            "board-option-snap",
            &[true, false],
            options.arrows_snap,
            on_or_off,
            |editor, arrows_snap, cx| {
                let options = BoardOptions {
                    arrows_snap,
                    ..editor.board_options
                };
                editor.set_board_options(options, cx);
            },
            cx,
        );
        let tablet_mode = render_choices(
            "board-option-tablet",
            &[true, false],
            options.tablet_mode,
            on_or_off,
            |editor, is_on, cx| editor.set_tablet_mode(is_on, cx),
            cx,
        );
        div()
            .id("whiteboard-option-list")
            .debug_selector(|| "whiteboard-option-list".to_string())
            .occlude()
            .w(px(360.))
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .rounded(px(theme::BOARD_CAPSULE_RADIUS))
            .bg(theme::palette(cx).surface)
            .border_1()
            .border_color(theme::palette(cx).stroke)
            .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
            .text_size(px(13.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(line("Open pages in", pages_open))
            .child(line("New arrows", new_arrows))
            .child(line("Auto snap arrows", arrows_snap))
            .child(line("Tablet mode", tablet_mode))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(muted)
                    .child("For every whiteboard, on this device."),
            )
            .into_any_element()
    }
}
