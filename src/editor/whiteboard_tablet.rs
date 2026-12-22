//! The tablet mode of the whiteboards (ADR 0103): drawing with a pen on a
//! touch screen or a graphics tablet.
//!
//! - A button at the end of the toolbar turns it on, for every whiteboard of
//!   this device.
//! - A bar on the left holds what the hand needs while it draws: the four
//!   pens, the eraser, the lasso, undo and redo. The pens leave the toolbar.
//!   The sizes of the tool in hand are above the toolbar, beside the
//!   colours (see `whiteboard_style_bar`).
//! - Lines follow the hand (see `whiteboard_pens`). The pen held still at
//!   the end of a line cleans it up: a shape becomes a real one, a line
//!   becomes straight.
//! - The lasso selects what is wholly inside the line it draws; dragged from
//!   inside what is selected, it moves it.
//! - What the pen and the fingers of a tablet say comes from
//!   `crate::tablet_input`. A finger never writes: it moves the board, and
//!   what is selected.

use std::time::Duration;

use atelier_core::{CanvasPoint, ElementId, Whiteboard};
use gpui::{
    AnyElement, App, Context, CursorStyle, MouseButton, MouseDownEvent, PathBuilder, Pixels, Point,
    Task, Window, canvas, div, prelude::*, px, svg,
};

use super::whiteboard_gestures::BoardGesture;
use super::whiteboard_pens::{HandTool, SIZE_COUNT};
use super::whiteboard_tools::{BoardTool, tool_box, tool_button};
use super::whiteboard_view::WhiteboardView;
use super::{Editor, Redo, Undo, tooltip};
use crate::preferences::BoardOptions;
use crate::tablet_input::TabletInput;
use crate::theme;

/// How long the pen stays still at the end of a line before it is cleaned
/// up.
const HOLD_TIME: Duration = Duration::from_millis(500);

/// How far a pen held still may tremble, in pixels.
const HOLD_TREMBLE: f64 = 4.;

/// The pen while it writes, watched to know when it is held still.
pub(super) struct WatchedPen {
    /// Where it was when the time started again.
    place: Point<Pixels>,
    /// Cleans the line up at the end of the time; dropped, it doesn't.
    _timer: Task<()>,
}

/// The tools of the bar, with their ids.
const INK_TOOLS: [(&str, BoardTool); 6] = [
    ("whiteboard-ink-pen", BoardTool::Write(HandTool::Pen)),
    ("whiteboard-ink-pencil", BoardTool::Write(HandTool::Pencil)),
    (
        "whiteboard-ink-highlighter",
        BoardTool::Write(HandTool::Highlighter),
    ),
    (
        "whiteboard-ink-fine-liner",
        BoardTool::Write(HandTool::FineLiner),
    ),
    ("whiteboard-ink-eraser", BoardTool::Eraser),
    ("whiteboard-ink-lasso", BoardTool::Lasso),
];

impl BoardTool {
    /// Whether it exists only in the tablet mode.
    fn needs_tablet_mode(self) -> bool {
        match self {
            Self::Write(tool) => tool.needs_tablet_mode(),
            Self::Lasso => true,
            _ => false,
        }
    }

    /// Whether a finger uses it. The pens, the eraser and the lasso wait for
    /// the pen: a finger then moves the board and selects.
    pub(super) fn places_with_a_finger(self) -> bool {
        !matches!(
            self,
            Self::Select | Self::Write(_) | Self::Eraser | Self::Lasso
        )
    }
}

impl WhiteboardView {
    /// Whether `point` is inside the box of what is selected: from there, the
    /// lasso moves it.
    pub(super) fn is_in_selection(&self, board: &Whiteboard, point: CanvasPoint) -> bool {
        let margin = theme::BOARD_PRESS_MARGIN / self.camera.zoom;
        board
            .bounds_of_all(&self.selected)
            .is_some_and(|bounds| bounds.grown_by(margin).contains(point))
    }
}

impl Editor {
    /// Turns the tablet mode on or off, on this device.
    pub(super) fn set_tablet_mode(&mut self, is_on: bool, cx: &mut Context<Self>) {
        let options = BoardOptions {
            tablet_mode: is_on,
            ..self.board_options
        };
        self.set_board_options(options, cx);
        let tool = self.pane.whiteboard.as_ref().map(|view| view.tool);
        if !is_on && tool.is_some_and(BoardTool::needs_tablet_mode) {
            self.take_board_tool(BoardTool::Select, cx);
        }
    }

    /// Listens to the tablet's pen and fingers while the mode is on.
    pub(super) fn follow_tablet_mode(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.board_options.tablet_mode {
            self.tablet_input = None;
        } else if self.tablet_input.is_none() {
            let editor = cx.weak_entity();
            let finger_grabs = move |position, cx: &App| {
                editor
                    .upgrade()
                    .is_some_and(|editor| editor.read(cx).finger_grabs(position))
            };
            let input = TabletInput::start(self.pen.clone(), finger_grabs, window, cx);
            self.tablet_input = Some(input);
        }
    }

    /// Whether a finger moving from `position` drags what is there: what is
    /// selected, or what the tool in hand places. Elsewhere it moves the
    /// board.
    fn finger_grabs(&self, position: Point<Pixels>) -> bool {
        let Some(view) = &self.pane.whiteboard else {
            return false;
        };
        let is_on_board = view
            .canvas_bounds()
            .is_some_and(|bounds| bounds.contains(&position));
        if !is_on_board {
            return false;
        }
        let Some(point) = view.canvas_point(position) else {
            return false;
        };
        view.tool.places_with_a_finger()
            || self
                .workspace
                .whiteboard(view.id)
                .is_some_and(|board| view.is_in_selection(board, point))
    }

    // --- The pen held still -------------------------------------------------------

    /// The pen writes at `position`: moving away starts the time again.
    pub(super) fn watch_writing_pen(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.board_options.tablet_mode {
            return;
        }
        let is_still = self
            .watched_pen
            .as_ref()
            .is_some_and(|pen| (pen.place - position).magnitude() <= HOLD_TREMBLE);
        if is_still {
            return;
        }
        let timer = cx.spawn(async move |editor, cx| {
            cx.background_executor().timer(HOLD_TIME).await;
            // The window may be closed meanwhile: nothing to clean up then.
            let _ = editor.update(cx, |editor, cx| {
                editor.with_pane(false, |editor| editor.clean_up_held_line(cx));
            });
        });
        self.watched_pen = Some(WatchedPen {
            place: position,
            _timer: timer,
        });
    }

    /// The pen stayed still at the end of the line being drawn.
    fn clean_up_held_line(&mut self, cx: &mut Context<Self>) {
        let line = self
            .pane
            .whiteboard
            .as_mut()
            .and_then(|view| match &mut view.gesture {
                Some(BoardGesture::Write(line)) => Some(line),
                _ => None,
            });
        if line.is_some_and(|line| line.clean_up()) {
            self.refresh_board_preview();
            cx.notify();
        }
    }

    // --- The lasso ------------------------------------------------------------------

    /// A press with the lasso in hand: moves what is selected from inside
    /// it, starts a new line elsewhere.
    pub(super) fn press_with_lasso(
        &mut self,
        event: &MouseDownEvent,
        point: CanvasPoint,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = &self.pane.whiteboard else {
            return;
        };
        let moves_selection = self
            .workspace
            .whiteboard(view.id)
            .is_some_and(|board| view.is_in_selection(board, point));
        if moves_selection {
            return self.press_selection(event.position, cx);
        }
        if let Some(view) = &mut self.pane.whiteboard {
            view.selected.clear();
            view.gesture = Some(BoardGesture::Lasso(vec![point]));
        }
        cx.notify();
    }

    /// The lasso is released: what is wholly inside its line is selected.
    /// Only tapped, it selects what is under it.
    pub(super) fn finish_lasso(&mut self, line: &[CanvasPoint]) {
        let Some(view) = &self.pane.whiteboard else {
            return;
        };
        let Some(board) = self.workspace.whiteboard(view.id) else {
            return;
        };
        let taken: Vec<ElementId> = match line {
            &[tapped] => view.element_pressed_at(board, tapped).into_iter().collect(),
            _ => board.inside_lasso(line),
        };
        if let Some(view) = &mut self.pane.whiteboard {
            view.selected = taken;
        }
    }

    // --- Drawing --------------------------------------------------------------------

    /// The button of the toolbar that turns the mode on and off.
    pub(super) fn render_tablet_mode_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let is_on = self.board_options.tablet_mode;
        tool_button("whiteboard-tablet-mode", "icons/tablet.svg", is_on, cx)
            .tooltip(tooltip::plain(if is_on {
                "Tablet mode: on"
            } else {
                "Tablet mode: off"
            }))
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.set_tablet_mode(!is_on, cx);
            }))
            .into_any_element()
    }

    /// The bar of the pens, on the left of the board from `free_left`.
    pub(super) fn render_ink_bar(
        &self,
        free_left: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.board_options.tablet_mode {
            return None;
        }
        let palette = theme::palette(cx);
        let line = div().h(px(1.)).mx(px(4.)).my(px(4.)).bg(palette.stroke);
        let mut bar = div()
            .id("whiteboard-ink-bar")
            .debug_selector(|| "whiteboard-ink-bar".to_string())
            .occlude()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(5.))
            .rounded(px(12.))
            .bg(palette.surface)
            .border_1()
            .border_color(palette.stroke)
            .shadow(vec![palette.overlay_shadow(1.)])
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for (id, tool) in INK_TOOLS {
            bar = bar.child(self.render_ink_tool(id, tool, cx));
        }
        let bar = bar
            .child(line)
            .child(
                ink_button("whiteboard-ink-undo", "icons/undo-2.svg", "Undo", cx)
                    .on_click(cx.listener(|editor, _, window, cx| editor.undo(&Undo, window, cx))),
            )
            .child(
                ink_button("whiteboard-ink-redo", "icons/redo-2.svg", "Redo", cx)
                    .on_click(cx.listener(|editor, _, window, cx| editor.redo(&Redo, window, cx))),
            );
        Some(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(free_left + theme::PAGE_INSET))
                .flex()
                .flex_col()
                .justify_center()
                .child(bar)
                .into_any_element(),
        )
    }

    /// A tool of the bar: a tap takes it in hand. A pen's icon has the
    /// colour of its ink.
    fn render_ink_tool(
        &self,
        id: &'static str,
        tool: BoardTool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (icon, name) = tool.look();
        let is_in_hand = self.is_in_hand(tool);
        let color = match tool {
            BoardTool::Write(pen) => {
                theme::palette(cx).board_ink(self.board_pens.choice(pen).color)
            }
            _ if is_in_hand => theme::palette(cx).accent,
            _ => theme::palette(cx).text,
        };
        tool_box(id, is_in_hand, cx)
            .size(px(theme::BOARD_INK_TOOL_SIZE))
            .border_1()
            .border_color(if is_in_hand {
                theme::palette(cx).accent
            } else {
                gpui::transparent_black()
            })
            .tooltip(tooltip::with_shortcut(name, self.action_taking(tool)))
            .child(
                svg()
                    .path(icon)
                    .size(px(theme::BOARD_INK_ICON_SIZE))
                    .text_color(color),
            )
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.take_board_tool(tool, cx);
            }))
            .into_any_element()
    }

    /// The five sizes of the pen or the eraser in hand; none outside the
    /// tablet mode.
    pub(super) fn render_size_buttons(
        &self,
        tool: BoardTool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let chosen = match tool {
            BoardTool::Write(pen) => self.board_pens.choice(pen).size,
            BoardTool::Eraser => self.board_pens.eraser_size,
            _ => return Vec::new(),
        };
        if !self.board_options.tablet_mode {
            return Vec::new();
        }
        (0..SIZE_COUNT)
            .map(|size| {
                let is_chosen = size == chosen;
                let dot = theme::BOARD_SIZE_DOTS[size];
                div()
                    .id(("board-size", size))
                    .debug_selector(move || format!("board-size-{size}"))
                    .flex_none()
                    .size(px(theme::BOARD_STYLE_BUTTON_SIZE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(7.))
                    .cursor(CursorStyle::PointingHand)
                    .hover(|style| style.bg(theme::palette(cx).hover))
                    .when(is_chosen, |button| button.bg(theme::palette(cx).hover))
                    .child(div().size(px(dot)).rounded_full().bg(if is_chosen {
                        theme::palette(cx).accent
                    } else {
                        theme::palette(cx).text
                    }))
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        match tool {
                            BoardTool::Write(pen) => editor.board_pens.choice_mut(pen).size = size,
                            _ => editor.board_pens.eraser_size = size,
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect()
    }

    /// "Duplicate" and "Delete" for what is selected: in the tablet mode
    /// there may be no keyboard at hand.
    pub(super) fn render_selection_buttons(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !self.board_options.tablet_mode {
            return Vec::new();
        }
        vec![
            ink_button(
                "whiteboard-ink-duplicate",
                "icons/copy-plus.svg",
                "Duplicate",
                cx,
            )
            .size(px(theme::BOARD_STYLE_BUTTON_SIZE))
            .on_click(cx.listener(|editor, _, _, cx| {
                editor.duplicate_on_board(cx);
            }))
            .into_any_element(),
            ink_button("whiteboard-ink-delete", "icons/trash.svg", "Delete", cx)
                .size(px(theme::BOARD_STYLE_BUTTON_SIZE))
                .on_click(cx.listener(|editor, _, _, cx| {
                    editor.trash_selected_cards(cx);
                }))
                .into_any_element(),
        ]
    }
}

/// A button of the bar that does something at once.
fn ink_button(
    id: &'static str,
    icon: &'static str,
    name: &'static str,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    tool_button(id, icon, false, cx)
        .size(px(theme::BOARD_INK_TOOL_SIZE))
        .tooltip(tooltip::plain(name))
}

/// The line of the lasso while it is drawn, closed by a straight dashed one.
pub(super) fn render_lasso(view: &WhiteboardView, cx: &App) -> Option<AnyElement> {
    let Some(BoardGesture::Lasso(line)) = &view.gesture else {
        return None;
    };
    let places: Vec<Point<Pixels>> = line
        .iter()
        .map(|&point| view.camera.to_view(point))
        .collect();
    let color = theme::palette(cx).accent;
    let width = px(theme::BOARD_SELECTION_WIDTH);
    Some(
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let (Some(&first), Some(&last)) = (places.first(), places.last()) else {
                    return;
                };
                let mut drawn = PathBuilder::stroke(width);
                drawn.move_to(bounds.origin + first);
                for &place in &places[1..] {
                    drawn.line_to(bounds.origin + place);
                }
                let mut closing = PathBuilder::stroke(width).dash_array(&[px(4.), px(4.)]);
                closing.move_to(bounds.origin + last);
                closing.line_to(bounds.origin + first);
                for builder in [drawn, closing] {
                    if let Ok(path) = builder.build() {
                        window.paint_path(path, color);
                    }
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element(),
    )
}
