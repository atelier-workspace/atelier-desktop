//! The capsule over a whiteboard (ADR 0070): the path, the board's icon and
//! title, its star and the options, in one opaque bar that floats over the canvas like
//! the toolbar does. Whatever passes under it, it stays readable.
//!
//! - Without a pinned sidebar, it also has the arrows back and forward,
//!   which are otherwise in the sidebar. The macOS window buttons stay the
//!   sidebar's; those Atelier draws itself on Linux are here, or in the tab
//!   bar when it is out.
//! - It moves the window, like the top bar of a page; so does the margin
//!   above it. The rest of the top belongs to the board.
//! - Beside a pinned sidebar, it starts at the left edge of the tabs, level
//!   with the sidebar's search, and as tall.

use gpui::{AnyElement, Context, CursorStyle, MouseButton, Window, div, prelude::*, px};

use super::icon_picker::displayed_icon;
use super::sidebar_motion::SidebarMode;
use super::{Editor, GoBack, GoForward};
use crate::theme;
use crate::window_frame;

impl Editor {
    /// The capsule, and the margins around it. Nothing without a board.
    pub(super) fn render_board_top_bar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let board = self.pane.whiteboard.as_ref()?.id;
        let has_navigation = self.sidebar_motion.mode() != SidebarMode::Pinned;
        let own_buttons = |end, window: &Window, cx: &Context<Self>| {
            (!self.tab_bar_is_wanted())
                .then(|| window_frame::window_buttons(end, window, cx))
                .flatten()
        };
        let left_buttons = own_buttons(window_frame::TitleBarEnd::Left, window, cx);
        let right_buttons = own_buttons(window_frame::TitleBarEnd::Right, window, cx);
        let line_colour = theme::palette(cx).stroke;
        let separator = move || {
            div()
                .flex_none()
                .w(px(1.))
                .h(px(16.))
                .mx(px(6.))
                .bg(line_colour)
        };

        let path = self.render_path_of(board, cx);
        let capsule = capsule(window_frame::drag_area("top-bar-drag-area", window, cx), cx)
            .debug_selector(|| "whiteboard-capsule".to_string())
            .min_w_0()
            .when(has_navigation, |bar| {
                let holds_buttons = left_buttons.is_some();
                bar.children(left_buttons)
                    .when(holds_buttons, |bar| bar.child(separator()))
                    .child(self.render_history_button(
                        "go-back",
                        "←",
                        self.history.can_go_back(),
                        |editor, window, cx| editor.go_back(&GoBack, window, cx),
                        cx,
                    ))
                    .child(self.render_history_button(
                        "go-forward",
                        "→",
                        self.history.can_go_forward(),
                        |editor, window, cx| editor.go_forward(&GoForward, window, cx),
                        cx,
                    ))
                    .child(separator())
            })
            .children(path)
            .children(self.render_whiteboard_title(cx))
            .children(self.render_favourite_star(cx))
            .child(self.render_board_options_button(cx));

        Some(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .child(
                    window_frame::drag_area("top-edge-drag-area", window, cx)
                        .w_full()
                        .h(px(self.board_capsule_top_margin())),
                )
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .gap(px(theme::FLOATING_SIDEBAR_INSET))
                        // Beside a pinned sidebar, it starts where the tabs
                        // do.
                        .pl(px(if has_navigation {
                            theme::FLOATING_SIDEBAR_INSET
                        } else {
                            theme::PAGE_INSET
                        }))
                        .pr(px(theme::FLOATING_SIDEBAR_INSET))
                        .pb(px(8.))
                        .child(capsule)
                        .children(right_buttons.map(|buttons| {
                            self::capsule(div().id("board-window-buttons"), cx)
                                .flex_none()
                                .child(buttons)
                        })),
                )
                .into_any_element(),
        )
    }

    /// The room above the capsule, under the tabs if they show. Beside a
    /// pinned sidebar, the capsule is level with the sidebar's search.
    fn board_capsule_top_margin(&self) -> f32 {
        if self.sidebar_motion.mode() != SidebarMode::Pinned {
            return theme::FLOATING_SIDEBAR_INSET;
        }
        let layout = self.sidebar_motion.layout();
        let search_top = layout.panel_inset
            + layout.panel_padding
            + theme::SIDEBAR_CONTROLS_HEIGHT
            + theme::SIDEBAR_SEARCH_TOP_GAP;
        (search_top - self.tab_bar_room()).max(0.)
    }

    /// The board's icon and title: a click on the icon opens the icon
    /// picker, a click on the title renames the board.
    fn render_whiteboard_title(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.pane.whiteboard.as_ref()?;
        let board_id = view.id;
        let info = self.workspace.info(board_id)?;
        let icon = div()
            .id("whiteboard-icon")
            .debug_selector(|| "whiteboard-icon".to_string())
            .size(px(26.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .child(displayed_icon(Some(info)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.open_icon_picker(board_id, window.mouse_position(), cx);
            }));
        let title = match &view.title_field {
            Some(field) => {
                field.render(div().flex().items_center().min_w(px(120.)), "Untitled", cx)
            }
            None if info.title.is_empty() => div()
                .text_color(theme::palette(cx).placeholder)
                .child("Untitled")
                .into_any_element(),
            None => div()
                .truncate()
                .child(info.title.clone())
                .into_any_element(),
        };
        let title = div()
            .id("whiteboard-title")
            .debug_selector(|| "whiteboard-title".to_string())
            .min_w(px(40.))
            .max_w(px(theme::BOARD_CAPSULE_TITLE_WIDTH))
            .overflow_hidden()
            .px(px(6.))
            .py(px(3.))
            .rounded(px(6.))
            .font_weight(theme::UI_MEDIUM_WEIGHT)
            .cursor(CursorStyle::IBeam)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .child(title)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                if editor.finish_renaming_whiteboard() {
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|editor, _, window, cx| {
                let is_renaming = editor
                    .pane
                    .whiteboard
                    .as_ref()
                    .is_some_and(|view| view.title_field.is_some());
                if !is_renaming {
                    window.focus(&editor.focus_handle, cx);
                    editor.start_renaming_whiteboard(cx);
                }
            }));
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .child(icon)
                .child(title)
                .into_any_element(),
        )
    }
}

/// The look of what floats over a board: opaque, outlined, with the shadow
/// of the toolbar. Whatever passes under it can't be pressed through it.
fn board_surface<E: Styled + InteractiveElement>(surface: E, cx: &gpui::App) -> E {
    surface
        .occlude()
        .rounded(px(theme::BOARD_CAPSULE_RADIUS))
        .bg(theme::palette(cx).surface)
        .border_1()
        .border_color(theme::palette(cx).stroke)
        .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
}

/// The bars over a board, on a [`board_surface`].
fn capsule(bar: gpui::Stateful<gpui::Div>, cx: &gpui::App) -> gpui::Stateful<gpui::Div> {
    board_surface(bar, cx)
        .h(px(theme::BOARD_CAPSULE_HEIGHT))
        .px(px(theme::FLOATING_SIDEBAR_PADDING))
        .flex()
        .items_center()
        .gap(px(2.))
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(theme::palette(cx).text)
}
