//! What the mouse does on a whiteboard (ADR 0067): selecting, moving,
//! copying, resizing, drawing a shape or an arrow, writing by hand.
//!
//! Every press on the canvas comes to [`Editor::on_board_mouse_down`], which
//! asks the core what is under the pointer (`Whiteboard::element_at`): what
//! is drawn in front is what is taken, hand-drawn lines included. What the
//! button does until it is released is a [`BoardGesture`].
//!
//! While a gesture changes the board, the window draws a copy of it with the
//! change applied ([`WhiteboardView::preview`]): the arrows follow what they
//! hold, the sections carry what is in them, by the core's own rules. The
//! workspace only changes when the button is released, in one undo step;
//! Escape just forgets the copy.
//!
//! - A click selects an element; with Shift, it joins or leaves the
//!   selection. A drag moves every selected element; with Option held, it
//!   leaves them in place and moves copies.
//! - Elements snap to the dots of the board; Cmd held lets go of them.
//!   Lines drawn by hand move freely.
//! - A drag on the empty canvas draws a rectangle that selects what it
//!   touches (ADR 0031).
//! - Dragged over the sidebar, the documents of the selected cards leave the
//!   board for the tree (see `document_drop`).

use std::rc::Rc;

use atelier_core::{
    CanvasOffset, CanvasPoint, CanvasRect, Connector, ConnectorEnd, ConnectorRoute, DocumentId,
    ElementId, ElementKind, ElementSide, NearbyAnchor, PagePlace, ResizeHandle, Whiteboard,
    WhiteboardElement,
};
use gpui::{Context, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Window};

use super::Editor;
use super::sidebar_drag::SidebarPlace;
use super::whiteboard_documents::ContentPart;
use super::whiteboard_elements::arrow_dot_place;
use super::whiteboard_panning::BoardPan;
use super::whiteboard_strokes::{DrawnLine, FinishedLine, ReadyPen};
use super::whiteboard_text::{BoardTextPlace, free_text_size};
use super::whiteboard_tools::BoardTool;
use super::whiteboard_view::WhiteboardView;
use crate::haptics;
use crate::theme;

/// How far the mouse moves, in pixels, before a press becomes a drag.
const DRAG_START_DISTANCE: f32 = 4.;

/// What the held button is doing on the board.
#[derive(Debug)]
pub(super) enum BoardGesture {
    /// Pressing elements, or moving them.
    Move(ElementMove),
    /// Pressing the empty canvas, or selecting with a rectangle.
    Marquee(BoardMarquee),
    /// Resizing an element by one of its handles.
    Resize {
        element: ElementId,
        handle: ResizeHandle,
        /// Its frame when the handle was pressed, and now.
        start: CanvasRect,
        frame: CanvasRect,
    },
    /// A tool in hand pressed on the canvas: a click places the element at
    /// its usual size, a drag draws its frame.
    DrawFrame {
        tool: BoardTool,
        start: CanvasPoint,
        end: CanvasPoint,
        /// Whether it keeps the proportions of the usual size (Shift).
        keeps_proportions: bool,
    },
    /// Drawing an arrow, or moving an end of one.
    Connect(ArrowInHand),
    /// Drawing a line by hand.
    Write(Box<DrawnLine>),
    /// Drawing the lasso: its line so far.
    Lasso(Vec<CanvasPoint>),
    /// Erasing lines: those touched so far.
    Erase(Vec<ElementId>),
    /// A tool pressed in the toolbar: a click puts it in hand, a drag drops
    /// its element on the board.
    DragTool {
        tool: BoardTool,
        pressed_at: Point<Pixels>,
        position: Point<Pixels>,
        is_dragged: bool,
    },
    /// Selecting in the text being typed.
    SelectText,
    /// Moving the board itself: Space held with the left button, or the
    /// middle button.
    Pan(BoardPan),
}

/// Elements pressed, then moved.
#[derive(Clone, Debug)]
pub(super) struct ElementMove {
    /// The element under the pointer.
    pressed: ElementId,
    /// What the drag moves: the whole selection.
    moved: Vec<ElementId>,
    /// Where the mouse was pressed, and is now, on screen.
    pressed_at: Point<Pixels>,
    position: Point<Pixels>,
    /// The corner of the pressed element when pressed: what snaps to the
    /// dots. `None` for a line drawn by hand, which moves freely.
    corner: Option<CanvasPoint>,
    /// How far it all moved on the canvas; `None` until the press became a
    /// drag.
    offset: Option<CanvasOffset>,
    /// Whether the drag moves copies (Option held).
    copies: bool,
    /// Whether the pointer is over the sidebar with documents to take
    /// there: the cards then wait at their place, faded.
    over_sidebar: bool,
    /// Where the documents would land in the sidebar.
    tree_drop: Option<SidebarPlace>,
    /// What was pressed inside a page or a database shown by its content.
    part: Option<ContentPart>,
}

/// A press on the empty canvas, until the mouse is released: a click if it
/// is released there, a selection rectangle once the mouse moved away.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct BoardMarquee {
    pressed_at: Point<Pixels>,
    /// The canvas point under the press: the rectangle's fixed corner
    /// stays on it when the canvas scrolls.
    pub(super) start: CanvasPoint,
    /// Where the mouse is now, on screen: the rectangle's other corner.
    pub(super) end: Point<Pixels>,
    /// Whether the mouse moved far enough for the press to be a rectangle.
    pub(super) is_drawn: bool,
    /// What was selected before, kept with Shift.
    kept_selection: Vec<ElementId>,
}

/// An arrow whose one end follows the pointer.
#[derive(Clone, Debug)]
pub(super) struct ArrowInHand {
    /// The arrow on the board whose end moves; `None` for a new one.
    existing: Option<ElementId>,
    /// The arrow as it is now.
    connector: Connector,
    /// The dot of an element it is pulled from, if it is: only clicked, the
    /// dot adds a sibling (see `whiteboard_siblings`).
    pulled_from: Option<(ElementId, ElementSide)>,
    /// Whether the start moves, rather than the end.
    moves_start: bool,
    pressed_at: Point<Pixels>,
    is_dragged: bool,
    /// The dot the moving end holds on when it is released ("Auto snap").
    /// Until then, it stays under the pointer.
    aimed_dot: Option<NearbyAnchor>,
}

/// How far around an arrow's end, on the canvas, the dots show and take it.
pub(super) fn snap_reach(zoom: f32) -> f32 {
    theme::BOARD_SNAP_REACH / zoom
}

/// The distance between two points of the window, in pixels.
fn screen_distance(from: Point<Pixels>, to: Point<Pixels>) -> f32 {
    f32::from(to.x - from.x).hypot(f32::from(to.y - from.y))
}

impl WhiteboardView {
    /// The canvas point under `position`; `None` before the first frame.
    pub(super) fn canvas_point(&self, position: Point<Pixels>) -> Option<CanvasPoint> {
        Some(self.camera.to_canvas(position, self.canvas_bounds()?))
    }

    /// What a press at `point` takes on `board`. A line drawn by hand is
    /// hard to aim at: it is taken from further away, and once selected,
    /// from anywhere in its box that shows nothing else.
    pub(super) fn element_pressed_at(
        &self,
        board: &Whiteboard,
        point: CanvasPoint,
    ) -> Option<ElementId> {
        let reach = theme::BOARD_STROKE_PRESS_MARGIN / self.camera.zoom;
        let stroke_near = |id: &ElementId| {
            board
                .strokes
                .get(*id)
                .is_some_and(|stroke| stroke.is_near(point, reach))
        };
        let in_selected_box = |id: &ElementId| {
            board
                .strokes
                .get(*id)
                .is_some_and(|stroke| stroke.bounds().grown_by(reach).contains(point))
        };
        let selected = || self.selected.iter().copied();
        selected()
            .find(stroke_near)
            .or_else(|| board.element_at(point, self.press_margin()))
            .or_else(|| board.element_at(point, reach).filter(stroke_near))
            .or_else(|| selected().find(in_selected_box))
    }

    /// How near, on the canvas, a line must be pressed to be taken.
    fn press_margin(&self) -> f32 {
        theme::BOARD_PRESS_MARGIN / self.camera.zoom
    }
}

/// The end of an arrow at `point`: held by the element there, by its
/// nearest side (or by whichever side faces the other end, near its
/// middle); free, on the grid, elsewhere.
///
/// With `snap_reach` ("Auto snap"), also the dot it goes to when it is
/// released: the nearest one, unless the pointer is near the middle of an
/// element. `other` is the element holding the arrow's other end, where
/// this one can't go.
fn connector_end_at(
    board: &Whiteboard,
    point: CanvasPoint,
    margin: f32,
    snap_reach: Option<f32>,
    other: Option<ElementId>,
) -> (ConnectorEnd, Option<NearbyAnchor>) {
    let aimed_dot = || {
        let near = board.anchors_near(point, snap_reach?, other);
        near.first().copied()
    };
    let holder = board
        .drawing_order()
        .iter()
        .rev()
        .filter_map(|drawn| board.element(drawn.id()))
        .find(|element| {
            element.connector().is_none()
                && !element.is_section()
                && element.frame.grown_by(margin).contains(point)
        });
    let Some(element) = holder else {
        let aimed_dot = aimed_dot();
        let end = match aimed_dot {
            Some(_) => point,
            None => point.on_grid(),
        };
        return (ConnectorEnd::Free(end), aimed_dot);
    };
    // Near the middle, the arrow chooses its side by itself and keeps
    // choosing when the elements move.
    let frame = element.frame;
    let centre = frame.centre();
    let is_near_middle = (point.x - centre.x).abs() < frame.size.width / 4.
        && (point.y - centre.y).abs() < frame.size.height / 4.;
    if !is_near_middle && let Some(aimed_dot) = aimed_dot() {
        return (ConnectorEnd::Free(point), Some(aimed_dot));
    }
    let side = (!is_near_middle).then(|| nearest_side(element, point));
    let end = ConnectorEnd::Attached {
        element: element.id,
        side,
    };
    (end, None)
}

/// The end of an arrow held at `dot`.
fn held_at(dot: NearbyAnchor) -> ConnectorEnd {
    ConnectorEnd::Attached {
        element: dot.element,
        side: Some(dot.side),
    }
}

/// The side of `element` whose middle is the nearest to `point`.
fn nearest_side(element: &WhiteboardElement, point: CanvasPoint) -> ElementSide {
    ElementSide::ALL
        .into_iter()
        .min_by(|&first, &second| {
            let distance = |side| element.anchor(side).distance_to(point);
            distance(first).total_cmp(&distance(second))
        })
        .unwrap_or(ElementSide::Right)
}

impl Editor {
    // --- Pressing ---------------------------------------------------------------

    /// A press on the canvas: whatever is there, the tool in hand says what
    /// it does. The keyboard leaves the sidebar's tree, as with a click in a
    /// page.
    pub(super) fn on_board_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        self.leave_sidebar_keyboard(cx);
        // Space held: the press takes the board, whatever is under it.
        if self.space_holds_board() {
            return self.start_board_pan(MouseButton::Left, event.position, cx);
        }
        if self.press_typed_text(event, cx) {
            return;
        }
        self.close_fields(cx);
        self.close_board_popovers();
        let read_only = self.is_read_only();
        let pen = self.pen.get();
        let tablet_mode = self.board_options.tablet_mode;
        let pens = self.board_pens;
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        let Some(point) = view.canvas_point(event.position) else {
            return;
        };
        let tool = if read_only {
            BoardTool::Select
        } else if pen.erases {
            BoardTool::Eraser
        } else if pen.is_finger && !view.tool.places_with_a_finger() {
            BoardTool::Select
        } else {
            view.tool
        };
        match tool {
            BoardTool::Select => return self.press_on_board(event, point, cx),
            BoardTool::Write(hand_tool) => {
                view.selected.clear();
                let ready_pen = ReadyPen {
                    tool: hand_tool,
                    color: pens.choice(hand_tool).color,
                    width: if tablet_mode {
                        pens.width(hand_tool)
                    } else {
                        hand_tool.usual_width()
                    },
                    follows_the_hand: tablet_mode,
                };
                let line = DrawnLine::start(ready_pen, point, pen.tip);
                view.gesture = Some(BoardGesture::Write(Box::new(line)));
                self.watched_pen = None;
                self.watch_writing_pen(event.position, cx);
            }
            BoardTool::Lasso => return self.press_with_lasso(event, point, cx),
            BoardTool::Eraser => {
                view.selected.clear();
                view.gesture = Some(BoardGesture::Erase(Vec::new()));
                self.erase_at(event.position, cx);
            }
            BoardTool::Arrow { route, has_head } => {
                self.start_arrow(route, has_head, event.position, None, cx);
            }
            _ => {
                view.gesture = Some(BoardGesture::DrawFrame {
                    tool,
                    start: point,
                    end: point,
                    keeps_proportions: event.modifiers.shift,
                });
            }
        }
        cx.notify();
    }

    /// A press in the text being typed: puts the cursor there (a double
    /// click selects everything). Returns `false` outside it.
    fn press_typed_text(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(view) = &mut self.pane.whiteboard else {
            return false;
        };
        let Some(editing) = &mut view.text_editing else {
            return false;
        };
        let Some(offset) = editing.offset_under(event.position) else {
            return false;
        };
        if event.click_count >= 2 {
            editing.field.place_caret(0, false);
            editing.field.place_caret(usize::MAX, true);
        } else {
            editing.field.place_caret(offset, event.modifiers.shift);
        }
        view.gesture = Some(BoardGesture::SelectText);
        cx.notify();
        true
    }

    /// A press with the pointer tool: on an element, it selects it and may
    /// move it; on the canvas, it may draw a rectangle.
    fn press_on_board(
        &mut self,
        event: &MouseDownEvent,
        point: CanvasPoint,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        let Some(view) = &self.pane.whiteboard else {
            return;
        };
        let Some(board) = self.workspace.whiteboard(view.id) else {
            return;
        };
        let Some(pressed) = view.element_pressed_at(board, point) else {
            return self.press_empty_canvas(event, point);
        };
        let part = view.content_part_at(pressed, event.position);
        if event.click_count >= 2 {
            if let Some(view) = &mut self.pane.whiteboard {
                view.gesture = None;
            }
            return self.open_board_element(pressed, point, part, cx);
        }
        let corner = board
            .element(pressed)
            .map(|element| match element.connector() {
                // An arrow moves by whole steps of the grid too.
                Some(_) => CanvasPoint::default(),
                None => element.frame.origin,
            });
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        if event.modifiers.shift {
            // Shift+click selects; it never drags.
            if let Some(index) = view.selected.iter().position(|&each| each == pressed) {
                view.selected.remove(index);
            } else {
                view.selected.push(pressed);
            }
            return;
        }
        if !view.selected.contains(&pressed) {
            view.selected = vec![pressed];
        }
        view.gesture = Some(BoardGesture::Move(ElementMove {
            pressed,
            moved: view.selected.clone(),
            pressed_at: event.position,
            position: event.position,
            corner,
            offset: None,
            copies: event.modifiers.alt,
            over_sidebar: false,
            tree_drop: None,
            part,
        }));
    }

    /// A press on the canvas, outside the elements: leaves the selection
    /// (unless Shift is held) and may become a selection rectangle.
    fn press_empty_canvas(&mut self, event: &MouseDownEvent, point: CanvasPoint) {
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        if !event.modifiers.shift {
            view.selected.clear();
        }
        if event.click_count == 1 {
            view.gesture = Some(BoardGesture::Marquee(BoardMarquee {
                pressed_at: event.position,
                start: point,
                end: event.position,
                is_drawn: false,
                kept_selection: view.selected.clone(),
            }));
        }
    }

    /// A right-click on the canvas: selects the element there, unless it is
    /// already selected with others, and opens the selection's menu at the
    /// pointer. On the empty canvas, closes it.
    pub(super) fn on_board_right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        self.close_fields(cx);
        self.close_board_popovers();
        cx.notify();
        let Some(view) = &self.pane.whiteboard else {
            return;
        };
        let pressed = view
            .canvas_point(event.position)
            .and_then(|point| view.element_pressed_at(self.workspace.whiteboard(view.id)?, point));
        // Every line of the menu but "Export…" changes the board: a
        // read-only workspace only selects the element.
        let opens_menu = !self.is_read_only();
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        view.gesture = None;
        let Some(pressed) = pressed else {
            return view.selected.clear();
        };
        if !view.selected.contains(&pressed) {
            view.selected = vec![pressed];
        }
        if opens_menu {
            self.open_selection_menu(event.position);
        }
    }

    /// A press on a resizing handle of `element`.
    pub(super) fn start_resizing(
        &mut self,
        element: ElementId,
        handle: ResizeHandle,
        cx: &mut Context<Self>,
    ) {
        self.close_fields(cx);
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        let Some(start) = self
            .workspace
            .whiteboard(view.id)
            .and_then(|board| board.element(element))
            .map(|element| element.frame)
        else {
            return;
        };
        view.gesture = Some(BoardGesture::Resize {
            element,
            handle,
            start,
            frame: start,
        });
        cx.notify();
    }

    /// Starts a new arrow at `position` on screen: from the side `from` of
    /// an element (one of its dots), or from whatever is there.
    pub(super) fn start_arrow(
        &mut self,
        route: ConnectorRoute,
        has_head: bool,
        position: Point<Pixels>,
        from: Option<(ElementId, ElementSide)>,
        cx: &mut Context<Self>,
    ) {
        self.close_fields(cx);
        let Some(view) = &self.pane.whiteboard else {
            return;
        };
        let (Some(board), Some(point)) = (
            self.workspace.whiteboard(view.id),
            view.canvas_point(position),
        ) else {
            return;
        };
        let start = match from {
            Some((element, side)) => ConnectorEnd::Attached {
                element,
                side: Some(side),
            },
            None => {
                let reach = self
                    .board_options
                    .arrows_snap
                    .then(|| snap_reach(view.camera.zoom));
                let (end, aimed_dot) =
                    connector_end_at(board, point, view.press_margin(), reach, None);
                aimed_dot.map_or(end, held_at)
            }
        };
        let connector = Connector::new(start, ConnectorEnd::Free(point), route, has_head);
        if let Some(view) = &mut self.pane.whiteboard {
            view.gesture = Some(BoardGesture::Connect(ArrowInHand {
                existing: None,
                connector,
                pulled_from: from,
                moves_start: false,
                pressed_at: position,
                is_dragged: false,
                aimed_dot: None,
            }));
        }
        cx.notify();
    }

    /// A press on an end of the arrow `element`: the end follows the
    /// pointer until it is released on another place.
    pub(super) fn start_moving_arrow_end(
        &mut self,
        element: ElementId,
        moves_start: bool,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.close_fields(cx);
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        let Some(connector) = self
            .workspace
            .whiteboard(view.id)
            .and_then(|board| board.element(element)?.connector().cloned())
        else {
            return;
        };
        view.gesture = Some(BoardGesture::Connect(ArrowInHand {
            existing: Some(element),
            connector,
            pulled_from: None,
            moves_start,
            pressed_at: position,
            is_dragged: false,
            aimed_dot: None,
        }));
        cx.notify();
    }

    /// A press at `position` inside the box of what is selected, with the
    /// lasso: a drag moves it all.
    pub(super) fn press_selection(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        let Some(&pressed) = view.selected.first() else {
            return;
        };
        let corner = self
            .workspace
            .whiteboard(view.id)
            .and_then(|board| board.element(pressed))
            .map(|element| match element.connector() {
                Some(_) => CanvasPoint::default(),
                None => element.frame.origin,
            });
        view.gesture = Some(BoardGesture::Move(ElementMove {
            pressed,
            moved: view.selected.clone(),
            pressed_at: position,
            position,
            corner,
            offset: None,
            copies: false,
            over_sidebar: false,
            tree_drop: None,
            part: None,
        }));
        cx.notify();
    }

    /// A press on a tool of the toolbar.
    pub(super) fn press_board_tool(
        &mut self,
        tool: BoardTool,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.close_fields(cx);
        if let Some(view) = &mut self.pane.whiteboard {
            view.gesture = Some(BoardGesture::DragTool {
                tool,
                pressed_at: position,
                position,
                is_dragged: false,
            });
        }
        cx.notify();
    }

    // --- Moving the mouse -------------------------------------------------------

    /// The mouse moves over the board: the gesture going on follows it.
    /// Returns `false` without one, so the move goes on to the rest of the
    /// window.
    pub(super) fn follow_board_pointer(
        &mut self,
        event: &MouseMoveEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(view) = &mut self.pane.whiteboard else {
            return false;
        };
        view.pointer = Some(event.position);
        if view.gesture.is_none() {
            // What the tool in hand would place follows the pointer, and
            // the dots an arrow can start from show around it.
            if view.tool.places_an_element() || matches!(view.tool, BoardTool::Arrow { .. }) {
                cx.notify();
            }
            if self.follow_hovered_element() {
                cx.notify();
            }
            return false;
        }
        let held_button = match &view.gesture {
            Some(BoardGesture::Pan(pan)) => pan.button,
            _ => MouseButton::Left,
        };
        if event.pressed_button != Some(held_button) {
            // The release was missed (outside the window).
            view.gesture = None;
            view.set_preview(None);
            cx.notify();
            return true;
        }
        if matches!(view.gesture, Some(BoardGesture::Pan(_))) {
            self.follow_board_pan(event.position);
        } else {
            self.update_board_gesture(event, cx);
        }
        cx.notify();
        true
    }

    /// Finds the element under the pointer whose dots show: arrows start
    /// from any but the sections and the arrows. It stays found while the
    /// pointer goes to one of its dots, outside of it. Returns whether it
    /// changed.
    fn follow_hovered_element(&mut self) -> bool {
        let Some(view) = &self.pane.whiteboard else {
            return false;
        };
        let camera = view.camera;
        let found = self
            .workspace
            .whiteboard(view.id)
            .zip(view.pointer)
            .and_then(|(board, pointer)| {
                let point = view.canvas_point(pointer)?;
                let on_view = camera.to_view(point);
                let previous = view
                    .hovered_element
                    .and_then(|previous| board.element(previous));
                let on_a_dot = |element: &WhiteboardElement| {
                    ElementSide::ALL.into_iter().any(|side| {
                        let dot = arrow_dot_place(element, side, camera);
                        screen_distance(dot, on_view) <= theme::BOARD_KNOB_SIZE
                    })
                };
                if let Some(previous) = previous.filter(|previous| on_a_dot(previous)) {
                    return Some(previous.id);
                }
                // Too small on screen, the dots would hide it.
                let takes_dots = |element: &&WhiteboardElement| {
                    let size = element.frame.size;
                    !element.is_section()
                        && element.connector().is_none()
                        && size.width.min(size.height) * camera.zoom
                            >= theme::BOARD_ARROW_DOTS_MIN_SIDE
                };
                let margin = theme::BOARD_ARROW_DOT_DISTANCE / camera.zoom;
                board
                    .elements
                    .iter()
                    .rev()
                    .filter(takes_dots)
                    .find(|element| element.frame.contains(point))
                    // Between an element and its dots.
                    .or(previous.filter(|previous| previous.frame.grown_by(margin).contains(point)))
                    .map(|element| element.id)
            });
        let Some(view) = &mut self.pane.whiteboard else {
            return false;
        };
        let has_changed = view.hovered_element != found;
        view.hovered_element = found;
        has_changed
    }

    /// Whether something of the board is being dragged: the hand is closed
    /// over the whole window.
    pub(super) fn drags_on_board(&self) -> bool {
        match self
            .board_in_any_pane()
            .and_then(|view| view.gesture.as_ref())
        {
            Some(BoardGesture::Move(moving)) => moving.offset.is_some(),
            Some(BoardGesture::DragTool { is_dragged, .. }) => *is_dragged,
            Some(BoardGesture::Pan(_)) => true,
            _ => false,
        }
    }

    /// Carries the gesture on to where the mouse is now.
    fn update_board_gesture(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let snaps = !event.modifiers.platform;
        let read_only = self.is_read_only();
        let arrows_snap = self.board_options.arrows_snap;
        let pen_tip = self.pen.get().tip;
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        let Some(point) = view.canvas_point(event.position) else {
            return;
        };
        let zoom = view.camera.zoom;
        let margin = view.press_margin();
        match &mut view.gesture {
            // A read-only workspace keeps its elements in place: the press
            // stays a click.
            Some(BoardGesture::Move(_)) if !read_only => {
                return self.update_element_move(event, snaps, cx);
            }
            Some(BoardGesture::Marquee(marquee)) => {
                marquee.end = event.position;
                marquee.is_drawn |=
                    screen_distance(marquee.pressed_at, event.position) >= DRAG_START_DISTANCE;
                return self.select_in_marquee();
            }
            Some(BoardGesture::Resize {
                element,
                handle,
                start,
                frame,
            }) => {
                let pointer = if snaps { point.on_grid() } else { point };
                // An image is never stretched; Shift keeps anything's
                // proportions.
                let resized = self
                    .workspace
                    .whiteboard(view.id)
                    .and_then(|board| board.element(*element));
                let is_image = resized
                    .is_some_and(|element| matches!(element.kind, ElementKind::Image { .. }));
                *frame = handle.drag(*start, pointer, is_image || event.modifiers.shift);
                // A free text only wraps: its box is never wider than its
                // lines, nor taller, from the top it had.
                if let Some(ElementKind::Text(text)) = resized.map(|element| &element.kind) {
                    frame.origin.y = start.origin.y;
                    let font_size = text.size.in_canvas_units();
                    let width = frame.size.width;
                    let size = free_text_size(&text.text, text.font, font_size, width, cx);
                    // Dragged by its left side, it keeps its right one.
                    if frame.origin.x != start.origin.x {
                        frame.origin.x = frame.right() - size.width;
                    }
                    frame.size = size;
                }
            }
            Some(BoardGesture::DrawFrame {
                end,
                keeps_proportions,
                ..
            }) => {
                *end = point;
                *keeps_proportions = event.modifiers.shift;
            }
            Some(BoardGesture::Connect(arrow)) => {
                arrow.is_dragged |=
                    screen_distance(arrow.pressed_at, event.position) >= DRAG_START_DISTANCE;
                let Some(board) = self.workspace.whiteboard(view.id) else {
                    return;
                };
                let previous_dot = arrow.snapped_dot();
                // Cmd held lets go of the dots too.
                let reach = (arrows_snap && snaps).then(|| snap_reach(zoom));
                let (mut end, aimed_dot) =
                    connector_end_at(board, point, margin, reach, arrow.still_holder());
                arrow.aimed_dot = aimed_dot;
                if let (ConnectorEnd::Free(free), false) = (&mut end, snaps) {
                    *free = point;
                }
                let other = if arrow.moves_start {
                    arrow.connector.end
                } else {
                    arrow.connector.start
                };
                // Both ends on the same element would hide the arrow.
                if end.element().is_some() && end.element() == other.element() {
                    end = ConnectorEnd::Free(point);
                }
                if arrow.moves_start {
                    arrow.connector.start = end;
                } else {
                    arrow.connector.end = end;
                }
                haptics::tick_on_new_drop_target(&previous_dot, &arrow.snapped_dot(), cx);
            }
            Some(BoardGesture::Write(line)) => {
                line.go_to(point, zoom, pen_tip);
                self.watch_writing_pen(event.position, cx);
            }
            Some(BoardGesture::Lasso(line)) => line.push(point),
            Some(BoardGesture::Erase(_)) => return self.erase_at(event.position, cx),
            Some(BoardGesture::DragTool {
                pressed_at,
                position,
                is_dragged,
                ..
            }) => {
                *position = event.position;
                *is_dragged |= screen_distance(*pressed_at, event.position) >= DRAG_START_DISTANCE;
                if *is_dragged {
                    // The list it came from no longer covers the board.
                    view.popover = None;
                }
            }
            Some(BoardGesture::SelectText) => {
                if let Some(editing) = &mut view.text_editing
                    && let Some(offset) = editing.offset_near(event.position)
                {
                    editing.field.place_caret(offset, true);
                }
            }
            Some(BoardGesture::Move(_) | BoardGesture::Pan(_)) | None => {}
        }
        self.refresh_board_preview();
    }

    /// Moves the pressed elements with the mouse, once it moved far enough
    /// to be a drag. Over the sidebar, their documents would land in the
    /// tree instead.
    fn update_element_move(&mut self, event: &MouseMoveEvent, snaps: bool, cx: &mut Context<Self>) {
        let on_sidebar = self.pointer_is_on_sidebar(event.position);
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        let zoom = view.camera.zoom;
        let Some(BoardGesture::Move(element_move)) = &mut view.gesture else {
            return;
        };
        let distance = screen_distance(element_move.pressed_at, event.position);
        if element_move.offset.is_none() && distance < DRAG_START_DISTANCE {
            return;
        }
        let moved = event.position - element_move.pressed_at;
        let free = CanvasOffset::new(f32::from(moved.x) / zoom, f32::from(moved.y) / zoom);
        element_move.offset = Some(match element_move.corner {
            Some(corner) if snaps => corner.offset_to(corner.moved_by(free).on_grid()),
            _ => free,
        });
        element_move.position = event.position;
        element_move.copies = event.modifiers.alt;
        let moved = element_move.moved.clone();
        // Only documents go to the tree.
        let documents = self.sub_documents_among(&moved);
        let over_sidebar = on_sidebar && !documents.is_empty();
        let tree_drop = over_sidebar
            .then(|| self.sidebar_place_at(&documents, event.position))
            .flatten();
        if let Some(BoardGesture::Move(element_move)) = self
            .pane
            .whiteboard
            .as_mut()
            .and_then(|view| view.gesture.as_mut())
        {
            element_move.over_sidebar = over_sidebar;
            element_move.tree_drop = tree_drop;
        }
        self.follow_tree_place(tree_drop.and_then(SidebarPlace::tree_place), cx);
        if over_sidebar {
            self.scroll_sidebar_near_edges(event.position.y);
        }
        self.refresh_board_preview();
    }

    /// Selects what the rectangle touches, after what is kept with Shift.
    /// Called when the mouse moves and when the canvas scrolls under the
    /// rectangle.
    pub(super) fn select_in_marquee(&mut self) {
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        let Some(BoardGesture::Marquee(marquee)) = &view.gesture else {
            return;
        };
        if !marquee.is_drawn {
            return;
        }
        let (Some(board), Some(end)) = (
            self.workspace.whiteboard(view.id),
            view.canvas_point(marquee.end),
        ) else {
            return;
        };
        let mut selected = marquee.kept_selection.clone();
        let already: std::collections::HashSet<ElementId> = selected.iter().copied().collect();
        selected.extend(
            board
                .elements_touching(CanvasRect::between(marquee.start, end))
                .into_iter()
                .filter(|element| !already.contains(element)),
        );
        view.selected = selected;
    }

    /// Adds the lines under the eraser at `position` to what is erased.
    fn erase_at(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        let (Some(point), Some(board)) = (
            view.canvas_point(position),
            self.workspace.whiteboard(view.id),
        ) else {
            return;
        };
        let radius = if self.board_options.tablet_mode {
            self.board_pens.eraser_radius()
        } else {
            theme::BOARD_ERASER_RADIUS
        } / view.camera.zoom;
        let Some(BoardGesture::Erase(erased)) = &mut view.gesture else {
            return;
        };
        for stroke in board.strokes.iter() {
            if stroke.is_near(point, radius) && !erased.contains(&stroke.id) {
                erased.push(stroke.id);
            }
        }
        cx.notify();
    }

    // --- The board as the gesture changes it --------------------------------------

    /// Draws the gesture's change on a copy of the board. The copy is
    /// cheap: hand-drawn lines are shared, not copied.
    pub(super) fn refresh_board_preview(&mut self) {
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        let Some(board) = self.workspace.whiteboard(view.id) else {
            return;
        };
        let preview = match &view.gesture {
            Some(BoardGesture::Move(ElementMove {
                moved,
                offset: Some(offset),
                over_sidebar: false,
                copies,
                ..
            })) => {
                let mut preview = board.clone();
                let left_in_place: Vec<WhiteboardElement> = if *copies {
                    let mut originals = board.copy(moved).elements;
                    for original in &mut originals {
                        original.id = ElementId::new();
                    }
                    originals
                } else {
                    Vec::new()
                };
                if *copies {
                    preview.move_by(moved, *offset);
                } else {
                    preview.move_carrying_ink(moved, *offset);
                }
                // The originals stay drawn under their moving copies.
                preview.elements.extend(left_in_place);
                Some(preview)
            }
            Some(BoardGesture::Resize { element, frame, .. }) => {
                let mut preview = board.clone();
                preview.set_frame(*element, *frame);
                Some(preview)
            }
            Some(BoardGesture::DrawFrame {
                tool,
                start,
                end,
                keeps_proportions,
            }) => {
                let frame = tool.drawn_frame(*start, *end, *keeps_proportions);
                tool.new_element(frame).map(|element| {
                    let mut preview = board.clone();
                    preview.add_element(element);
                    preview
                })
            }
            // A drawing that became a real shape.
            Some(BoardGesture::Write(line)) => line.shape().map(|shape| {
                let mut preview = board.clone();
                preview.add_element(shape.clone());
                preview
            }),
            Some(BoardGesture::Connect(arrow)) if arrow.is_dragged => {
                let mut preview = board.clone();
                arrow.put_on(&mut preview);
                Some(preview)
            }
            _ => None,
        };
        view.set_preview(preview.map(Rc::new));
    }

    // --- Releasing --------------------------------------------------------------

    /// The button is released: the gesture's change goes on the board, in
    /// one undo step.
    pub(super) fn finish_board_gesture(&mut self, cx: &mut Context<Self>) {
        self.release_zoom_slider(cx);
        self.watched_pen = None;
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        view.set_preview(None);
        let board = view.id;
        let Some(gesture) = view.gesture.take() else {
            return;
        };
        cx.notify();
        match gesture {
            BoardGesture::Move(element_move) => self.finish_element_move(board, element_move, cx),
            BoardGesture::Marquee(_) | BoardGesture::SelectText | BoardGesture::Pan(_) => {}
            BoardGesture::Resize {
                element,
                start,
                frame,
                ..
            } => {
                if frame != start {
                    self.start_whiteboard_undo_step(board);
                    self.workspace
                        .edit_whiteboard(board, |board| board.set_frame(element, frame));
                }
            }
            BoardGesture::DrawFrame {
                tool,
                start,
                end,
                keeps_proportions,
            } => {
                let frame = tool.drawn_frame(start, end, keeps_proportions);
                self.place_board_tool(tool, frame, cx);
            }
            BoardGesture::Connect(arrow) => self.finish_arrow(board, arrow, cx),
            BoardGesture::Write(line) => {
                self.start_whiteboard_undo_step(board);
                self.workspace
                    .edit_whiteboard(board, |board| match line.finish() {
                        FinishedLine::Stroke(stroke) => board.add_stroke(stroke),
                        FinishedLine::Shape(shape) => board.add_element(shape),
                    });
            }
            BoardGesture::Lasso(line) => self.finish_lasso(&line),
            BoardGesture::Erase(erased) => {
                if !erased.is_empty() {
                    self.start_whiteboard_undo_step(board);
                    self.workspace.remove_from_whiteboard(board, &erased);
                }
            }
            BoardGesture::DragTool {
                tool,
                position,
                is_dragged,
                ..
            } => self.finish_tool_drag(tool, position, is_dragged, cx),
        }
    }

    /// Dragged elements stay where they were dropped. Over the sidebar,
    /// their documents go to the tree, or they go back to their place. A
    /// press that never moved is a click.
    fn finish_element_move(
        &mut self,
        board: DocumentId,
        element_move: ElementMove,
        cx: &mut Context<Self>,
    ) {
        self.pending_unfold = None;
        let Some(offset) = element_move.offset else {
            // A click on one of several selected elements selects it alone;
            // the lasso keeps them.
            if let Some(view) = &mut self.pane.whiteboard
                && view.tool != BoardTool::Lasso
            {
                view.selected = vec![element_move.pressed];
            }
            if let Some(part) = element_move.part {
                self.click_content_part(element_move.pressed, part, cx);
            }
            return;
        };
        if element_move.over_sidebar {
            if let Some(place) = element_move.tree_drop {
                let documents = self.sub_documents_among(&element_move.moved);
                // Only a move to the tree takes the cards off the board.
                if place.tree_place().is_some()
                    && let Some(view) = &mut self.pane.whiteboard
                {
                    view.selected.clear();
                }
                self.drop_documents_in_sidebar(&documents, place, cx);
            }
            return;
        }
        if offset == CanvasOffset::default() {
            return;
        }
        if element_move.copies {
            return self.copy_on_board(&element_move.moved, offset, cx);
        }
        self.start_whiteboard_undo_step(board);
        // What is written on an element goes with it.
        self.workspace.edit_whiteboard(board, |board| {
            board.move_carrying_ink(&element_move.moved, offset)
        });
    }

    /// Puts the drawn arrow, or the moved end, on the board. A click with an
    /// arrow in hand places one of a usual length; a click on a dot adds a
    /// sibling. One drawn from an element to nothing asks what goes there
    /// (see `whiteboard_spawn`).
    fn finish_arrow(&mut self, board: DocumentId, mut arrow: ArrowInHand, cx: &mut Context<Self>) {
        if !arrow.is_dragged {
            if arrow.existing.is_some() {
                return;
            }
            if let Some((element, side)) = arrow.pulled_from {
                return self.click_arrow_dot(board, element, side, cx);
            }
            let Some(start) = self.arrow_start_place(board, &arrow.connector) else {
                return;
            };
            let length = atelier_core::SHAPE_SIZE.width;
            let end = match arrow.connector.route {
                ConnectorRoute::Straight => CanvasOffset::new(length, 0.),
                ConnectorRoute::Elbow | ConnectorRoute::Curved => {
                    CanvasOffset::new(length, length / 2.)
                }
            };
            arrow.connector.end = ConnectorEnd::Free(start.moved_by(end).on_grid());
        }
        if let Some(dot) = arrow.aimed_dot {
            let end = held_at(dot);
            if arrow.moves_start {
                arrow.connector.start = end;
            } else {
                arrow.connector.end = end;
            }
        }
        self.start_whiteboard_undo_step(board);
        let placed = self
            .workspace
            .edit_whiteboard(board, |board| arrow.put_on(board));
        if let Some(view) = &mut self.pane.whiteboard {
            view.tool = BoardTool::Select;
            view.selected = placed.into_iter().collect();
        }
        let leads_to_nothing = arrow.is_dragged
            && arrow.existing.is_none()
            && arrow.connector.start.element().is_some()
            && arrow.connector.end.element().is_none();
        if leads_to_nothing && let Some(placed) = placed {
            self.ask_what_to_spawn(placed, cx);
        }
    }

    /// Where `connector` starts on the canvas.
    fn arrow_start_place(&self, board: DocumentId, connector: &Connector) -> Option<CanvasPoint> {
        match connector.start {
            ConnectorEnd::Free(point) => Some(point),
            ConnectorEnd::Attached { element, side } => {
                let side = side.unwrap_or(ElementSide::Right);
                self.workspace.whiteboard(board)?.anchor_of(element, side)
            }
        }
    }

    /// Escape during a gesture: everything goes back to its place. Returns
    /// `false` when nothing but a click was going on; a drawn rectangle
    /// goes away with what it selected kept.
    pub(super) fn cancel_board_gesture(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(view) = &mut self.pane.whiteboard else {
            return false;
        };
        view.set_preview(None);
        let Some(gesture) = view.gesture.take() else {
            return false;
        };
        self.pending_unfold = None;
        cx.notify();
        match gesture {
            BoardGesture::Move(element_move) => element_move.offset.is_some(),
            BoardGesture::Marquee(marquee) => marquee.is_drawn,
            BoardGesture::SelectText => false,
            _ => true,
        }
    }

    // --- Documents dragged to the sidebar -------------------------------------------

    /// The sub-documents whose cards are among `elements`, in the order of
    /// the cards (the sidebar's), which is the order they keep when moved
    /// together.
    pub(super) fn sub_documents_among(&self, elements: &[ElementId]) -> Vec<DocumentId> {
        let Some(view) = &self.pane.whiteboard else {
            return Vec::new();
        };
        self.workspace
            .whiteboard(view.id)
            .map(|board| {
                board
                    .elements
                    .iter()
                    .filter(|element| elements.contains(&element.id))
                    .filter_map(WhiteboardElement::document)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The move going on, once it is a drag.
    fn element_drag(&self) -> Option<&ElementMove> {
        match &self.pane.whiteboard.as_ref()?.gesture {
            Some(BoardGesture::Move(element_move)) if element_move.offset.is_some() => {
                Some(element_move)
            }
            _ => None,
        }
    }

    /// The documents of the cards dragged on the board, which the tree may
    /// take; empty before the press became a drag.
    pub(super) fn card_press_documents(&self) -> Vec<DocumentId> {
        self.element_drag()
            .map(|drag| self.sub_documents_among(&drag.moved))
            .unwrap_or_default()
    }

    /// Where the dragged cards' documents would land in the tree.
    pub(super) fn card_press_tree_place(&self) -> Option<PagePlace> {
        self.element_drag()?.tree_drop?.tree_place()
    }

    /// Where the dragged cards' documents would land among the favourites.
    pub(super) fn card_press_favourites_index(&self) -> Option<usize> {
        self.element_drag()?.tree_drop?.favourites_index()
    }

    /// Over the sidebar, the dragged cards' documents and the pointer, for
    /// their label.
    pub(super) fn card_press_label_place(&self) -> Option<(Vec<DocumentId>, Point<Pixels>)> {
        let drag = self.element_drag().filter(|drag| drag.over_sidebar)?;
        Some((self.sub_documents_among(&drag.moved), drag.position))
    }

    /// The elements waiting at their place, faded, while their documents
    /// are over the sidebar.
    pub(super) fn elements_leaving_for_the_tree(&self) -> &[ElementId] {
        self.element_drag()
            .filter(|drag| drag.over_sidebar)
            .map_or(&[], |drag| &drag.moved)
    }

    // --- Opening ----------------------------------------------------------------

    /// A double-click on `element` (or Enter while it is selected): a page
    /// opens where the options say, another document in full page, a text is typed in, a file opens in its app.
    pub(super) fn open_board_element(
        &mut self,
        element: ElementId,
        point: CanvasPoint,
        part: Option<ContentPart>,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = &self.pane.whiteboard else {
            return;
        };
        let Some(found) = self
            .workspace
            .whiteboard(view.id)
            .and_then(|board| board.element(element))
            .cloned()
        else {
            return;
        };
        match &found.kind {
            ElementKind::Document(card) | ElementKind::Link(card) => {
                self.open_shown_document(element, card.document, card.display, part, cx);
            }
            ElementKind::Table(table) => {
                let frame = found.frame;
                let share = |distance: f32, length: f32, count: usize| {
                    let index = distance / length * count as f32;
                    (index.max(0.) as usize).min(count.saturating_sub(1))
                };
                let place = BoardTextPlace::Cell {
                    row: share(
                        point.y - frame.origin.y,
                        frame.size.height,
                        table.row_count(),
                    ),
                    column: share(
                        point.x - frame.origin.x,
                        frame.size.width,
                        table.column_count(),
                    ),
                };
                self.edit_board_text(element, place, false, false, cx);
            }
            ElementKind::File { file, name, .. } => self.open_block_file(*file, name.clone(), cx),
            ElementKind::Image { .. } => {}
            _ => self.edit_board_text(element, BoardTextPlace::Element, false, false, cx),
        }
    }
}

impl ArrowInHand {
    /// The elements its ends hold, shown while it is drawn.
    pub(super) fn held_elements(&self) -> Vec<ElementId> {
        [self.connector.start, self.connector.end]
            .into_iter()
            .filter_map(ConnectorEnd::element)
            .collect()
    }

    /// The element holding the end that doesn't move: the other end can't
    /// go there.
    pub(super) fn still_holder(&self) -> Option<ElementId> {
        if self.moves_start {
            self.connector.end.element()
        } else {
            self.connector.start.element()
        }
    }

    /// The dot the moving end is on: the one it would take when released,
    /// or the side that holds it already.
    fn snapped_dot(&self) -> Option<(ElementId, ElementSide)> {
        if let Some(dot) = self.aimed_dot {
            return Some((dot.element, dot.side));
        }
        let end = if self.moves_start {
            self.connector.start
        } else {
            self.connector.end
        };
        match end {
            ConnectorEnd::Attached { element, side } => Some((element, side?)),
            ConnectorEnd::Free(_) => None,
        }
    }

    /// The dot the moving end goes to when it is released.
    pub(super) fn aimed_dot(&self) -> Option<NearbyAnchor> {
        self.aimed_dot
    }

    /// Puts the arrow on `board`: its end moved, or a new arrow. Returns its
    /// id.
    fn put_on(&self, board: &mut Whiteboard) -> ElementId {
        match self.existing {
            Some(id) => {
                board.change_element(id, |element| {
                    element.kind = ElementKind::Connector(self.connector.clone());
                });
                id
            }
            None => board.add_element(WhiteboardElement::new(
                ElementKind::Connector(self.connector.clone()),
                CanvasRect::default(),
            )),
        }
    }
}
