//! A whiteboard shown in the window (ADR 0025, ADR 0067): its canvas of
//! dots, its title and what is placed on it.
//!
//! A board lies right on the app's background (its colour, grain and
//! dots), not in the page's white sheet. It fills the whole window: a
//! pinned sidebar is transparent and lets the board show through, a
//! floating one covers it. Its title, its toolbar and the top bar (with the
//! path) stay in the part right of a pinned sidebar.
//!
//! This file holds the view itself: its state, its framing (see
//! [`board_scroll`]: a trackpad's scrolling moves around, a mouse wheel,
//! pinching or Cmd with scrolling zooms around the pointer; each board's
//! framing is remembered for the session), its title and its canvas. The rest is beside it:
//!
//! - `whiteboard_gestures`: what the mouse does (select, move, resize,
//!   draw);
//! - `whiteboard_tools`: the toolbar and what each tool places;
//! - `whiteboard_elements`: how the elements, the arrows and the selection
//!   are drawn, `whiteboard_documents` the pages and databases shown by
//!   their content, `whiteboard_strokes` the lines drawn by hand;
//! - `whiteboard_text`: typing in the elements;
//! - `whiteboard_menu`: the right-click menu and what the keyboard does to
//!   the selection, `whiteboard_style_bar` the bar above it;
//! - `whiteboard_clipboard`: copy, paste, duplicate, files and images;
//! - `whiteboard_scenes`: the named groups one can go back to;
//! - `whiteboard_zoom`: the zoom menu and the glides of the view.
//!
//! The rules (where a card goes, what a move changes, what an arrow
//! follows) are in the core; the app turns pixels into canvas points and
//! back, and draws.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use atelier_core::{
    CanvasPoint, CanvasRect, CanvasSize, Caret, ConnectorRoute, DocumentId, EditKind, ElementId,
    ElementSide, PageCaret, SceneId, ShapeForm, Whiteboard,
};
use gpui::{
    AnyElement, Bounds, Context, CursorStyle, ExternalPaths, Modifiers, MouseButton,
    MouseDownEvent, PinchEvent, Pixels, Point, ScrollDelta, ScrollEvent, Window, canvas, div,
    point, prelude::*, px,
};

use super::Editor;
use super::document_drop::DocumentDrop;
use super::material;
use super::text_field::TextField;
use super::whiteboard_documents::{ContentScroll, ContentTarget};
use super::whiteboard_gestures::BoardGesture;
use super::whiteboard_marks::{BoardMarks, render_board_marks};
use super::whiteboard_menu::SelectionMenu;
use super::whiteboard_pens::HandTool;
use super::whiteboard_strokes::DrawnBoard;
use super::whiteboard_tablet::render_lasso;
use super::whiteboard_text::BoardTextEditing;
use super::whiteboard_tools::{BoardPopover, BoardTool, DocumentsHover};
use super::whiteboard_zoom::{ZoomMenu, ZoomStep, board_centre_cross};
use super::{SCROLL_TEST_FRAMES, SCROLL_TEST_STEP};
use crate::theme;

/// Pixels of a scroll by lines (a mouse wheel), per line.
const PIXELS_PER_SCROLL_LINE: f32 = 40.;

/// How fast Cmd+scroll zooms: the zoom is multiplied by `e` to the power of
/// this times the pixels scrolled.
const SCROLL_ZOOM_SPEED: f32 = 0.01;

/// How much one notch of a mouse wheel zooms: the zoom is multiplied by
/// this.
const WHEEL_ZOOM_PER_NOTCH: f32 = 1.1;

/// The zoom of a wheel's scroll of `lines`: one notch at most per event.
/// macOS speeds a quick turn up to many lines in one event (more than ten);
/// counted as lines, a flick would jump from one end of the zoom to the
/// other. Spinning faster still zooms faster, as there are more events.
fn wheel_zoom(lines: f32) -> f32 {
    WHEEL_ZOOM_PER_NOTCH.powf(lines.clamp(-1., 1.))
}

/// What a scroll does to a board.
#[derive(Clone, Copy, Debug, PartialEq)]
enum BoardScroll {
    /// Moves the view by these pixels: the canvas follows the fingers.
    Pan(Point<f32>),
    /// Zooms by this factor around the pointer.
    Zoom(f32),
}

/// What a scroll of `delta` with `modifiers` held does to a board.
///
/// A trackpad (and a Magic Mouse) scrolls by pixels: it moves around, and
/// zooms with Cmd. A mouse wheel scrolls by lines, so the two can be told
/// apart: the wheel zooms (see [`wheel_zoom`]), Shift+wheel (or a wheel
/// tilted sideways) moves sideways, Option+wheel moves up and down,
/// Cmd+wheel zooms too.
fn board_scroll(delta: ScrollDelta, modifiers: Modifiers) -> BoardScroll {
    match delta {
        ScrollDelta::Pixels(pixels) => {
            if modifiers.platform {
                BoardScroll::Zoom((f32::from(pixels.y) * SCROLL_ZOOM_SPEED).exp())
            } else {
                BoardScroll::Pan(point(f32::from(pixels.x), f32::from(pixels.y)))
            }
        }
        ScrollDelta::Lines(lines) => {
            let sideways_only = lines.y == 0. && lines.x != 0.;
            if modifiers.platform {
                BoardScroll::Zoom(wheel_zoom(lines.y))
            } else if modifiers.shift || sideways_only {
                // macOS already turns Shift+wheel into a sideways scroll;
                // other systems may not.
                let sideways = if lines.x != 0. { lines.x } else { lines.y };
                BoardScroll::Pan(point(sideways * PIXELS_PER_SCROLL_LINE, 0.))
            } else if modifiers.alt {
                BoardScroll::Pan(point(
                    lines.x * PIXELS_PER_SCROLL_LINE,
                    lines.y * PIXELS_PER_SCROLL_LINE,
                ))
            } else {
                BoardScroll::Zoom(wheel_zoom(lines.y))
            }
        }
    }
}

/// What part of a board the window shows: the canvas point at the view's
/// top-left corner, and the zoom (1 is 100 %).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Camera {
    /// The canvas point at the view's top-left corner.
    pub(super) origin: CanvasPoint,
    /// Screen pixels per canvas unit.
    pub(super) zoom: f32,
}

impl Default for Camera {
    /// A board opened for the first time: at 100 %, its origin a little
    /// inside the view.
    fn default() -> Self {
        Self {
            origin: CanvasPoint::new(
                -theme::WHITEBOARD_FIRST_VIEW_MARGIN,
                -theme::WHITEBOARD_FIRST_VIEW_MARGIN,
            ),
            zoom: 1.,
        }
    }
}

impl Camera {
    /// The canvas point under `screen_point`, in a view drawn in `view`.
    pub(super) fn to_canvas(
        self,
        screen_point: Point<Pixels>,
        view: Bounds<Pixels>,
    ) -> CanvasPoint {
        CanvasPoint::new(
            self.origin.x + f32::from(screen_point.x - view.origin.x) / self.zoom,
            self.origin.y + f32::from(screen_point.y - view.origin.y) / self.zoom,
        )
    }

    /// Where `canvas_point` is, in pixels from the view's top-left corner.
    pub(super) fn to_view(self, canvas_point: CanvasPoint) -> Point<Pixels> {
        point(
            px((canvas_point.x - self.origin.x) * self.zoom),
            px((canvas_point.y - self.origin.y) * self.zoom),
        )
    }

    /// Zooms by `factor`, keeping the canvas point under `screen_point`
    /// where it is. The zoom stays within [`theme::WHITEBOARD_ZOOM_RANGE`].
    pub(super) fn zoom_around(
        &mut self,
        factor: f32,
        screen_point: Point<Pixels>,
        view: Bounds<Pixels>,
    ) {
        if !factor.is_finite() || factor <= 0. {
            return;
        }
        let anchor = self.to_canvas(screen_point, view);
        let (closest, farthest) = theme::WHITEBOARD_ZOOM_RANGE;
        self.zoom = (self.zoom * factor).clamp(closest, farthest);
        self.origin = CanvasPoint::new(
            anchor.x - f32::from(screen_point.x - view.origin.x) / self.zoom,
            anchor.y - f32::from(screen_point.y - view.origin.y) / self.zoom,
        );
    }

    /// Moves the view by `delta` pixels (a scroll): the canvas follows the
    /// fingers.
    pub(super) fn pan(&mut self, delta: Point<f32>) {
        self.origin = CanvasPoint::new(
            self.origin.x - delta.x / self.zoom,
            self.origin.y - delta.y / self.zoom,
        );
    }
}

/// What the views of one board can share when none of them changes it: its
/// drawing and the version of the board it was made from. The previews of a
/// board in a page use one, so a big board is drawn once for all of them.
#[derive(Clone)]
pub(super) struct SharedDrawing {
    drawn: Rc<RefCell<DrawnBoard>>,
    last_seen: Rc<RefCell<Option<SeenBoard>>>,
}

impl SharedDrawing {
    /// A new one, for the previews of a board: their drawing uses a coarser
    /// level of detail, as they show the whole board in a small frame.
    pub(super) fn for_previews() -> Self {
        Self {
            drawn: Rc::new(RefCell::new(DrawnBoard::for_previews())),
            last_seen: Rc::default(),
        }
    }
}

/// A board as it was last looked at.
#[derive(Debug)]
struct SeenBoard {
    /// The workspace's revision when the board last changed.
    version: u64,
    /// The last revision at which the board was still this one.
    revision: u64,
    /// A copy of it, its strokes shared.
    board: Whiteboard,
}

/// The whiteboard shown in the window.
#[derive(Debug)]
pub(super) struct WhiteboardView {
    /// The board shown.
    pub(super) id: DocumentId,
    /// What part of it the window shows.
    pub(super) camera: Camera,
    /// The tool in hand.
    pub(super) tool: BoardTool,
    /// What the held button is doing.
    pub(super) gesture: Option<BoardGesture>,
    /// Whether Space is held: a press then moves the board (see
    /// `whiteboard_panning`).
    pub(super) space_held: bool,
    /// The board as the gesture going on changes it, drawn instead of the
    /// workspace's.
    preview: Option<Rc<Whiteboard>>,
    /// Goes up with each new preview: tells [`DrawnBoard`] to follow.
    preview_version: u64,
    /// Where the mouse was seen last over the board, on screen.
    pub(super) pointer: Option<Point<Pixels>>,
    /// Where the canvas was drawn last, on screen: what turns the mouse's
    /// pixels into canvas points.
    pub(super) canvas_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Where the toolbar was drawn last: nothing is dropped on it.
    pub(super) toolbar_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The title's field while the board is renamed.
    pub(super) title_field: Option<TextField>,
    /// What is selected, in the order it was.
    pub(super) selected: Vec<ElementId>,
    /// The text of an element being typed.
    pub(super) text_editing: Option<BoardTextEditing>,
    /// The selection's menu, while it is open.
    pub(super) menu: Option<SelectionMenu>,
    /// The list open above the toolbar or the zoom menu.
    pub(super) popover: Option<BoardPopover>,
    /// The field of an image's address, in the files' list.
    pub(super) image_address: Option<TextField>,
    /// The scene being renamed, in the scenes' list.
    pub(super) scene_name: Option<(SceneId, TextField)>,
    /// Where the "Link" tool was clicked, while its palette is open.
    pub(super) link_place: Option<CanvasPoint>,
    /// The board as last looked at (see [`WhiteboardView::board_version`]).
    last_seen: Rc<RefCell<Option<SeenBoard>>>,
    /// The board centre, with the board's version it was worked out at
    /// (see `Editor::board_centre`).
    pub(super) centre: Cell<Option<(u64, CanvasPoint)>>,
    /// What the board draws, kept between frames.
    pub(super) drawn: Rc<RefCell<DrawnBoard>>,
    /// Where the documents shown by their content are scrolled.
    pub(super) content_scrolls: Rc<RefCell<HashMap<ElementId, ContentScroll>>>,
    /// What can be clicked in them, where the last frame drew it.
    pub(super) content_targets: Rc<RefCell<Vec<ContentTarget>>>,
    /// The zoom menu in the bottom-right corner.
    pub(super) zoom_menu: ZoomMenu,
    /// Whether the pointer is on the scenes' button or its list.
    pub(super) scenes_are_hovered: bool,
    /// Where the pointer is around the toolbar's documents, whose list shows
    /// meanwhile.
    pub(super) documents_hover: DocumentsHover,
    /// What shows over the elements for a moment.
    pub(super) marks: BoardMarks,
    /// The element under the pointer, or next to it on its way to one of
    /// its dots, when arrows can start from it.
    pub(super) hovered_element: Option<ElementId>,
    /// What to glide to once the board has been drawn: a link leads to a
    /// place of a board that was just opened.
    pub(super) frame_to_show: Option<CanvasRect>,
    /// The board opened out of a preview in a page, until its first frame
    /// tells how big the canvas is and the animation starts (see
    /// `whiteboard_opening`).
    pub(super) opening: Option<super::whiteboard_opening::BoardOpening>,
}

impl WhiteboardView {
    /// Draws with what `shared` keeps: the views of one board then build
    /// its drawing, and its version, once between them.
    pub(super) fn share_drawing(&mut self, shared: &SharedDrawing) {
        self.drawn = shared.drawn.clone();
        self.last_seen = shared.last_seen.clone();
    }

    /// A number that changes with `board`, the saved one, and not with the
    /// rest of the workspace: typing in a page beside a big board works
    /// nothing out again. `revision` is the workspace's: while it stays the
    /// same, the board isn't even compared.
    pub(super) fn board_version(&self, board: &Whiteboard, revision: u64) -> u64 {
        let mut last_seen = self.last_seen.borrow_mut();
        match last_seen.as_mut() {
            Some(seen) if seen.revision == revision => {}
            // The strokes are shared with the copy: comparing them is quick.
            Some(seen) if seen.board == *board => seen.revision = revision,
            _ => {
                *last_seen = Some(SeenBoard {
                    version: revision,
                    revision,
                    board: board.clone(),
                });
            }
        }
        last_seen.as_ref().map_or(revision, |seen| seen.version)
    }

    /// The frame number `frame` (from 1) of `--scroll-test`: an eighth of
    /// the frames go down the board, then the view zooms all the way out,
    /// back in, and goes up again. A whole board seen from afar is what
    /// draws the most.
    pub(super) fn run_scroll_test_step(&mut self, frame: usize) {
        let eighth = SCROLL_TEST_FRAMES / 8;
        let zooming_frames = eighth * 3;
        let furthest = theme::WHITEBOARD_ZOOM_RANGE.0;
        let factor = furthest.powf(1. / zooming_frames as f32);
        let Some(bounds) = self.canvas_bounds.get() else {
            return;
        };
        if frame <= eighth {
            self.camera.pan(point(0., -SCROLL_TEST_STEP));
        } else if frame <= eighth + zooming_frames {
            self.camera.zoom_around(factor, bounds.center(), bounds);
        } else if frame <= eighth + 2 * zooming_frames {
            self.camera
                .zoom_around(1. / factor, bounds.center(), bounds);
        } else {
            self.camera.pan(point(0., SCROLL_TEST_STEP));
        }
    }

    /// Where the canvas was drawn last, on screen; `None` before the first
    /// frame.
    pub(super) fn canvas_bounds(&self) -> Option<Bounds<Pixels>> {
        self.canvas_bounds.get()
    }

    /// The versions of what is drawn: the saved board's, and the one of the
    /// change going on.
    pub(super) fn drawn_versions(&self, saved_board: &Whiteboard, revision: u64) -> (u64, u64) {
        (
            self.board_version(saved_board, revision),
            self.preview_version,
        )
    }

    /// The part of the canvas on screen, with some room around. Everything
    /// before the first frame.
    pub(super) fn seen_rect(&self) -> CanvasRect {
        /// More than any board holds, without reaching the numbers where
        /// positions lose their precision.
        const EVERYWHERE: f32 = 1e7;
        match self.canvas_bounds.get() {
            Some(bounds) => CanvasRect::new(
                self.camera.origin,
                CanvasSize::new(
                    f32::from(bounds.size.width) / self.camera.zoom,
                    f32::from(bounds.size.height) / self.camera.zoom,
                ),
            )
            .grown_by(theme::DOT_PITCH),
            None => CanvasRect::new(
                CanvasPoint::new(-EVERYWHERE, -EVERYWHERE),
                CanvasSize::new(2. * EVERYWHERE, 2. * EVERYWHERE),
            ),
        }
    }

    /// The board as drawn while it isn't the saved one: changed by the
    /// gesture going on, or by the text being typed.
    pub(super) fn preview(&self) -> Option<&Whiteboard> {
        self.preview.as_deref()
    }

    /// Draws `preview` from now on, or the workspace's board again.
    pub(super) fn set_preview(&mut self, preview: Option<Rc<Whiteboard>>) {
        if preview.is_some() || self.preview.is_some() {
            self.preview = preview;
            self.preview_version += 1;
        }
    }

    /// The field that takes the typing (see `Editor::whiteboard_field`).
    pub(super) fn field_mut(&mut self) -> Option<&mut TextField> {
        self.title_field
            .as_mut()
            .or_else(|| self.text_editing.as_mut().map(|editing| &mut editing.field))
            .or_else(|| self.scene_name.as_mut().map(|(_, field)| field))
            .or(self.image_address.as_mut())
    }

    pub(super) fn new(id: DocumentId, camera: Camera) -> Self {
        Self {
            id,
            camera,
            tool: BoardTool::default(),
            gesture: None,
            space_held: false,
            preview: None,
            preview_version: 0,
            pointer: None,
            canvas_bounds: Rc::default(),
            toolbar_bounds: Rc::default(),
            title_field: None,
            selected: Vec::new(),
            text_editing: None,
            menu: None,
            popover: None,
            image_address: None,
            scene_name: None,
            link_place: None,
            last_seen: Rc::default(),
            centre: Cell::new(None),
            drawn: Rc::default(),
            content_scrolls: Rc::default(),
            content_targets: Rc::default(),
            zoom_menu: ZoomMenu::default(),
            scenes_are_hovered: false,
            documents_hover: DocumentsHover::default(),
            marks: BoardMarks::default(),
            hovered_element: None,
            frame_to_show: None,
            opening: None,
        }
    }
}

impl Editor {
    /// Opens the first whiteboard of the sidebar, for `--stress-whiteboard`.
    pub fn open_first_whiteboard(&mut self, cx: &mut Context<Self>) {
        let board = self
            .workspace
            .root_documents()
            .iter()
            .copied()
            .find(|&document| self.workspace.whiteboard(document).is_some());
        if let Some(board) = board {
            self.open_document(board, cx);
        }
    }

    /// The field of the board that takes the typing, if any: its title, the
    /// text of an element, the name of a scene or an image's address.
    pub(super) fn whiteboard_field(&self) -> Option<&TextField> {
        let view = self.pane.whiteboard.as_ref()?;
        view.title_field
            .as_ref()
            .or_else(|| view.text_editing.as_ref().map(|editing| &editing.field))
            .or_else(|| view.scene_name.as_ref().map(|(_, field)| field))
            .or(view.image_address.as_ref())
    }

    /// Whether a letter typed now takes a tool of the board: nothing is
    /// typed elsewhere. The sidebar's tree may have the keyboard, as after
    /// a click on the board's row: it only uses the arrows, Enter and the
    /// shortcuts of its pages, so the letters stay the board's.
    pub(super) fn board_has_keys(&self) -> bool {
        self.shows_whiteboard()
            && !self.panel_has_focus
            && !self.typing_goes_to_field()
            && self.confirmation.is_none()
    }

    /// The actions that take a tool of the board by its letter, the one
    /// that frames the selection, and those that zoom by steps.
    pub(super) fn with_board_tool_actions(root: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        let straight_line = |has_head| BoardTool::Arrow {
            route: ConnectorRoute::Straight,
            has_head,
        };
        root.on_action(cx.listener(|editor, _: &super::TakePointer, _, cx| {
            editor.take_board_tool(BoardTool::Select, cx);
        }))
        .on_action(cx.listener(|editor, _: &super::TakeText, _, cx| {
            editor.take_board_tool(BoardTool::Text, cx);
        }))
        .on_action(cx.listener(|editor, _: &super::TakeRectangle, _, cx| {
            editor.take_board_tool(BoardTool::Shape(ShapeForm::Rectangle), cx);
        }))
        .on_action(cx.listener(|editor, _: &super::TakeEllipse, _, cx| {
            editor.take_board_tool(BoardTool::Shape(ShapeForm::Ellipse), cx);
        }))
        .on_action(cx.listener(|editor, _: &super::TakeArrow, _, cx| {
            let arrow = BoardTool::Arrow {
                route: editor.board_options.arrow_route,
                has_head: true,
            };
            editor.take_board_tool(arrow, cx);
        }))
        .on_action(cx.listener(move |editor, _: &super::TakeLine, _, cx| {
            editor.take_board_tool(straight_line(false), cx);
        }))
        .on_action(cx.listener(|editor, _: &super::TakeStickyNote, _, cx| {
            editor.take_board_tool(BoardTool::Shape(ShapeForm::StickyNote), cx);
        }))
        .on_action(cx.listener(|editor, _: &super::TakeSection, _, cx| {
            editor.take_board_tool(BoardTool::Section, cx);
        }))
        .on_action(cx.listener(|editor, _: &super::TakeTable, _, cx| {
            editor.take_board_tool(BoardTool::Table, cx);
        }))
        .on_action(cx.listener(|editor, _: &super::AddSiblingLeft, _, cx| {
            editor.add_sibling_of_selection(ElementSide::Left, cx);
        }))
        .on_action(cx.listener(|editor, _: &super::AddSiblingRight, _, cx| {
            editor.add_sibling_of_selection(ElementSide::Right, cx);
        }))
        .on_action(cx.listener(|editor, _: &super::AddSiblingAbove, _, cx| {
            editor.add_sibling_of_selection(ElementSide::Top, cx);
        }))
        .on_action(cx.listener(|editor, _: &super::AddSiblingBelow, _, cx| {
            editor.add_sibling_of_selection(ElementSide::Bottom, cx);
        }))
        .on_action(cx.listener(|editor, _: &super::TakePen, _, cx| {
            editor.take_board_tool(BoardTool::Write(HandTool::Pen), cx);
        }))
        .on_action(cx.listener(|editor, _: &super::TakePencil, _, cx| {
            editor.take_board_tool(BoardTool::Write(HandTool::Pencil), cx);
        }))
        .on_action(cx.listener(|editor, _: &super::TakeHighlighter, _, cx| {
            editor.take_board_tool(BoardTool::Write(HandTool::Highlighter), cx);
        }))
        .on_action(cx.listener(|editor, _: &super::TakeEraser, _, cx| {
            editor.take_board_tool(BoardTool::Eraser, cx);
        }))
        .on_action(cx.listener(|editor, _: &super::FrameSelection, _, cx| {
            editor.focus_board_selection(cx);
        }))
        .on_action(cx.listener(|editor, _: &super::ZoomInOnBoard, _, cx| {
            editor.zoom_board_by_step(ZoomStep::In, cx);
        }))
        .on_action(cx.listener(|editor, _: &super::ZoomOutOnBoard, _, cx| {
            editor.zoom_board_by_step(ZoomStep::Out, cx);
        }))
        .on_action(
            cx.listener(|editor, _: &super::ZoomBoardToFullSize, _, cx| {
                editor.set_whiteboard_zoom(1., cx);
            }),
        )
    }

    /// Whether a whiteboard fills the window instead of a page.
    pub(super) fn shows_whiteboard(&self) -> bool {
        self.pane.whiteboard.is_some()
    }

    /// Whether the page's keys (typing, arrows, Enter…) reach the page: not
    /// while a whiteboard is shown, unless a field or the sidebar's tree
    /// has the keyboard.
    pub(super) fn keys_go_to_page(&self) -> bool {
        !(self.shows_whiteboard() || self.on_new_tab)
            || self.has_focused_field()
            || self.sidebar_keyboard_target().is_some()
    }

    /// Shows `board`, framed as it was left in this session. The page under
    /// it keeps its cursor for when the user comes back.
    pub(super) fn show_whiteboard(&mut self, board: DocumentId) {
        self.leave_whiteboard();
        // Opened for the first time, the canvas's origin is right of a
        // pinned sidebar, not under it.
        let free_left = self.sidebar_motion.board_free_left();
        let camera = self
            .whiteboard_cameras
            .get(&board)
            .copied()
            .unwrap_or_else(|| {
                let mut camera = Camera::default();
                camera.origin.x -= free_left;
                camera
            });
        self.pane.whiteboard = Some(WhiteboardView::new(board, camera));
    }

    /// Stops showing the whiteboard, if one is shown: saves its title and
    /// remembers its framing.
    pub(super) fn leave_whiteboard(&mut self) {
        self.finish_renaming_whiteboard();
        if let Some(view) = self.pane.whiteboard.take() {
            self.whiteboard_cameras.insert(view.id, view.camera);
        }
    }

    /// Starts an undo step for a change made on the board: undo brings the
    /// window back to the board, not to a page.
    pub(super) fn start_whiteboard_undo_step(&mut self, board: DocumentId) {
        self.workspace.start_undo_step(
            PageCaret {
                page: board,
                caret: Caret::new(0, 0),
            },
            EditKind::Other,
        );
    }

    /// "New whiteboard" in the sidebar: creates an empty top-level board
    /// and opens it, its title ready to type.
    pub(super) fn create_top_level_whiteboard(&mut self, cx: &mut Context<Self>) {
        self.start_undo_step(EditKind::Other);
        let board = self.workspace.create_whiteboard("");
        self.open_document(board, cx);
        self.start_renaming_whiteboard(cx);
    }

    /// `/whiteboard`: creates an empty board linked at `block_index` of the
    /// open page, and opens it, its title ready to type.
    pub(super) fn create_sub_whiteboard(&mut self, block_index: usize, cx: &mut Context<Self>) {
        let parent = self.pane.shown_page;
        if let Some(board) = self
            .workspace
            .create_sub_whiteboard(parent, block_index, "")
        {
            self.open_document(board, cx);
            self.start_renaming_whiteboard(cx);
        }
    }

    // --- The title ------------------------------------------------------------

    /// Turns the board's title into a field, its whole text selected.
    pub(super) fn start_renaming_whiteboard(&mut self, cx: &mut Context<Self>) {
        if self.is_read_only() {
            return;
        }
        let Some(board) = self.pane.whiteboard.as_ref().map(|view| view.id) else {
            return;
        };
        let title = self
            .workspace
            .info(board)
            .map(|info| info.title.clone())
            .unwrap_or_default();
        if let Some(view) = &mut self.pane.whiteboard {
            view.title_field = Some(TextField::all_selected(title));
        }
        cx.notify();
    }

    /// Saves the typed title and closes the field. Returns `false` when the
    /// field wasn't open.
    pub(super) fn finish_renaming_whiteboard(&mut self) -> bool {
        let Some(view) = &mut self.pane.whiteboard else {
            return false;
        };
        let Some(field) = view.title_field.take() else {
            return false;
        };
        let board = view.id;
        let unchanged = self
            .workspace
            .info(board)
            .is_some_and(|info| info.title == field.text());
        if !unchanged {
            self.start_whiteboard_undo_step(board);
            self.workspace.rename_whiteboard(board, field.text());
        }
        true
    }

    // --- The mouse ------------------------------------------------------------

    /// Scrolling moves around or zooms around the pointer (see
    /// [`board_scroll`]). Over a selected document, it scrolls its content
    /// first.
    fn on_whiteboard_scroll(
        &mut self,
        event: &ScrollEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The end of a swipe that opened this whiteboard doesn't move it.
        if self.swipe_holds(event) {
            return;
        }
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        let Some(bounds) = view.canvas_bounds.get() else {
            return;
        };
        view.zoom_menu.stop_glide();
        let zoom = view.camera.zoom;
        let content_under_pointer = view
            .canvas_point(event.position)
            .zip(self.workspace.whiteboard(view.id))
            .and_then(|(point, board)| board.element_at(point, 0.))
            // A document's content scrolls once it is selected, alone:
            // moving over the board never stops on one.
            .filter(|element| view.selected == [*element]);
        // A document's content scrolls with the fingers or the wheel,
        // never with Cmd (which zooms).
        let content_delta = match event.delta {
            ScrollDelta::Pixels(delta) => point(f32::from(delta.x), f32::from(delta.y)),
            ScrollDelta::Lines(lines) => point(
                lines.x * PIXELS_PER_SCROLL_LINE,
                lines.y * PIXELS_PER_SCROLL_LINE,
            ),
        };
        let scrolled = !event.modifiers.platform
            && content_under_pointer.is_some_and(|element| {
                view.scroll_content(
                    element,
                    point(content_delta.x / zoom, content_delta.y / zoom),
                )
            });
        if !scrolled {
            match board_scroll(event.delta, event.modifiers) {
                BoardScroll::Pan(delta) => view.camera.pan(delta),
                BoardScroll::Zoom(factor) => {
                    let pitch_before = DotSpacing::at_zoom(view.camera.zoom).pitch;
                    view.camera.zoom_around(factor, event.position, bounds);
                    tick_on_new_dot_spacing(pitch_before, view.camera.zoom, cx);
                }
            }
        }
        // The canvas takes every gesture: never a swipe between documents.
        self.scroll_moved_content_sideways = true;
        // A rectangle being drawn stays on the canvas: what it touches
        // changes as the canvas moves under the pointer.
        self.select_in_marquee();
        cx.notify();
    }

    /// Pinching zooms around the fingers.
    fn on_whiteboard_pinch(&mut self, event: &PinchEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        let Some(bounds) = view.canvas_bounds.get() else {
            return;
        };
        view.zoom_menu.stop_glide();
        let pitch_before = DotSpacing::at_zoom(view.camera.zoom).pitch;
        view.camera
            .zoom_around(1. + event.delta, event.position, bounds);
        tick_on_new_dot_spacing(pitch_before, view.camera.zoom, cx);
        cx.notify();
    }

    // --- Drawing ----------------------------------------------------------------

    /// The board: its canvas with what it holds over the whole window, then
    /// its toolbar in the part from `free_left`, right of a
    /// pinned sidebar.
    pub(super) fn render_whiteboard(&self, free_left: f32, cx: &mut Context<Self>) -> AnyElement {
        let Some(view) = &self.pane.whiteboard else {
            return div().into_any_element();
        };
        let Some(saved_board) = self.workspace.whiteboard(view.id) else {
            return div().into_any_element();
        };
        let board: &Whiteboard = view.preview.as_deref().unwrap_or(saved_board);
        view.drawn.borrow_mut().refresh(
            board,
            view.drawn_versions(saved_board, self.workspace.revision()),
        );
        let camera = view.camera;
        let canvas_bounds = view.canvas_bounds.clone();
        let writes = matches!(view.tool, BoardTool::Write(_) | BoardTool::Eraser);
        let cursor = match view.tool {
            BoardTool::Select => CursorStyle::Arrow,
            _ => CursorStyle::Crosshair,
        };
        // Opening out of a preview in a page: the canvas starts as its
        // frame and grows (see `whiteboard_opening`). Until then it is
        // drawn invisible at full size, to learn how big it will be.
        let growing = view.zoom_menu.opening();
        let is_opening = growing.is_some() || view.opening.is_some();
        div()
            .id("whiteboard-canvas")
            .debug_selector(|| "whiteboard-canvas".to_string())
            .absolute()
            .when_some(growing, |canvas, opening| {
                canvas
                    .left(opening.container.origin.x - opening.full.origin.x)
                    .top(opening.container.origin.y - opening.full.origin.y)
                    .w(opening.container.size.width)
                    .h(opening.container.size.height)
                    .rounded(px(opening.corner_radius(theme::PAGE_CORNER_RADIUS)))
                    .border_1()
                    .border_color(theme::palette(cx).stroke)
            })
            .when(growing.is_none(), |canvas| {
                canvas.top_0().left_0().size_full()
            })
            .when(growing.is_none() && view.opening.is_some(), |canvas| {
                canvas.opacity(0.)
            })
            .overflow_hidden()
            .cursor(cursor)
            // Each press and scroll belongs to the board, even while the
            // side panel has the keyboard.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|editor, event: &MouseDownEvent, window, cx| {
                    editor.on_board_mouse_down(event, window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|editor, event: &MouseDownEvent, window, cx| {
                    window.focus(&editor.focus_handle, cx);
                    editor.on_board_right_mouse_down(event, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|editor, event: &MouseDownEvent, window, cx| {
                    window.focus(&editor.focus_handle, cx);
                    editor.start_board_pan(MouseButton::Middle, event.position, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|editor, _, _, cx| editor.finish_board_pan(MouseButton::Middle, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Middle,
                cx.listener(|editor, _, _, cx| editor.finish_board_pan(MouseButton::Middle, cx)),
            )
            .on_scroll(cx.listener(|editor, event: &ScrollEvent, window, cx| {
                editor.with_pane(false, |editor| {
                    editor.on_whiteboard_scroll(event, window, cx);
                });
            }))
            .on_pinch(cx.listener(|editor, event: &PinchEvent, window, cx| {
                editor.with_pane(false, |editor| {
                    editor.on_whiteboard_pinch(event, window, cx);
                });
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|editor, _, _, cx| editor.finish_board_gesture(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|editor, _, _, cx| editor.finish_board_gesture(cx)),
            )
            .on_drop(cx.listener(|editor, paths: &ExternalPaths, window, cx| {
                editor.drop_files_on_board(paths, window.mouse_position(), cx);
            }))
            .child(dot_grid(camera, canvas_bounds))
            .children(
                self.board_centre()
                    .map(|centre| board_centre_cross(camera, centre)),
            )
            .children(self.render_board_parts(board, view, cx))
            .children((!writes).then(|| self.render_selection(board, view, cx)))
            .children(self.render_hovered_arrow_dots(board, view, cx))
            .children(render_board_marks(board, view, cx))
            .children(self.render_tool_ghost(view, cx))
            .children(self.render_card_drop_outline(view, cx))
            .children(render_marquee(view, cx))
            .children(render_lasso(view, cx))
            // Every tool changes the board.
            .when(!self.is_read_only() && !is_opening, |canvas| {
                canvas
                    .children(self.render_style_bar(board, view, cx))
                    .child(self.render_whiteboard_toolbar(free_left, cx))
                    .children(self.render_ink_bar(free_left, cx))
            })
            .children(
                (!is_opening)
                    .then(|| self.render_scenes_button(saved_board, view, cx))
                    .flatten(),
            )
            .children((!is_opening).then(|| self.render_zoom_menu(cx)).flatten())
            .into_any_element()
    }

    /// Where a document dragged from the tree would land on the board: the
    /// outline of its card.
    fn render_card_drop_outline(
        &self,
        view: &WhiteboardView,
        cx: &gpui::App,
    ) -> Option<AnyElement> {
        let Some(DocumentDrop::Whiteboard(corner)) = self.sidebar_drag_drop() else {
            return None;
        };
        let zoom = view.camera.zoom;
        let screen_corner = view.camera.to_view(corner);
        Some(
            div()
                .debug_selector(|| "whiteboard-drop-outline".to_string())
                .absolute()
                .left(screen_corner.x)
                .top(screen_corner.y)
                .w(px(theme::WHITEBOARD_CARD_WIDTH * zoom))
                .h(px(theme::WHITEBOARD_CARD_HEIGHT * zoom))
                .rounded(px(theme::WHITEBOARD_CARD_RADIUS * zoom))
                .border_2()
                .border_color(theme::palette(cx).accent)
                .into_any_element(),
        )
    }
}

/// The selection rectangle, while it is drawn: from the canvas point where
/// it started (which follows the canvas when it scrolls) to the pointer.
fn render_marquee(view: &WhiteboardView, cx: &gpui::App) -> Option<AnyElement> {
    let Some(BoardGesture::Marquee(marquee)) = &view.gesture else {
        return None;
    };
    if !marquee.is_drawn {
        return None;
    }
    let bounds = view.canvas_bounds.get()?;
    let start = view.camera.to_view(marquee.start);
    let end = marquee.end - bounds.origin;
    Some(
        div()
            .debug_selector(|| "whiteboard-marquee".to_string())
            .absolute()
            .left(start.x.min(end.x))
            .top(start.y.min(end.y))
            .w((start.x - end.x).abs())
            .h((start.y - end.y).abs())
            .bg(theme::palette(cx).block_selection())
            .border_1()
            .border_color(theme::palette(cx).accent)
            .rounded(px(2.))
            .into_any_element(),
    )
}

/// Plays a light click under the fingers when zooming to `zoom` changed
/// the spacing of the dots from `pitch_before`: the grid stepped to a finer
/// or a coarser one. Only the gestures that zoom smoothly (pinching,
/// scrolling, the wheel) zoom through here: the system plays nothing
/// without a finger on the trackpad. The keys and the slider zoom by steps,
/// with no click.
fn tick_on_new_dot_spacing(pitch_before: f32, zoom: f32, cx: &gpui::App) {
    if DotSpacing::at_zoom(zoom).pitch != pitch_before {
        crate::haptics::perform(crate::haptics::HapticFeedback::GridStep, cx);
    }
}

/// How the board's dots are spread at a zoom: the canvas distance between
/// two dots, and how visible the dots in between are.
#[derive(Clone, Copy, Debug, PartialEq)]
struct DotSpacing {
    /// Canvas units between two dots: [`theme::DOT_PITCH`] doubled or halved
    /// until it lies between [`theme::WHITEBOARD_MIN_DOT_SPACING`] and twice
    /// it on screen.
    pitch: f32,
    /// Opacity, 0 to 1, of the dots that are not on the grid twice as wide.
    /// They fade out as zooming out brings them closer, so the switch to
    /// the next spacing never shows.
    in_between_opacity: f32,
}

impl DotSpacing {
    /// The spacing at `zoom`. The screen keeps about the same number of
    /// dots, whatever the zoom.
    fn at_zoom(zoom: f32) -> Self {
        let min_spacing = theme::WHITEBOARD_MIN_DOT_SPACING;
        let mut pitch = theme::DOT_PITCH;
        while pitch * zoom < min_spacing {
            pitch *= 2.;
        }
        while pitch * zoom >= 2. * min_spacing {
            pitch /= 2.;
        }
        let in_between_opacity =
            ((pitch * zoom - min_spacing) / theme::WHITEBOARD_DOT_FADE_SPAN).clamp(0., 1.);
        Self {
            pitch,
            in_between_opacity,
        }
    }
}

/// The canvas's dots, the app background's own, following the camera; and
/// the canvas's place on screen, kept in `canvas_bounds` for the mouse.
/// The dots keep about the same spacing on screen (see [`DotSpacing`]). The
/// grain is the app background's, under the board.
pub(super) fn dot_grid(
    camera: Camera,
    canvas_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
) -> impl IntoElement {
    canvas(
        move |bounds, _, _| canvas_bounds.set(Some(bounds)),
        move |bounds, _, window, cx| {
            let dot_colour = theme::palette(cx).dot;
            let spacing = DotSpacing::at_zoom(camera.zoom);
            let pitch = spacing.pitch;
            let last = camera.to_canvas(bounds.bottom_right(), bounds);
            let first_row = (camera.origin.y / pitch).ceil() as i64;
            let last_row = (last.y / pitch).floor() as i64;
            let first_column = (camera.origin.x / pitch).ceil() as i64;
            let last_column = (last.x / pitch).floor() as i64;
            for row in first_row..=last_row {
                for column in first_column..=last_column {
                    // The dots of the grid twice as wide are always there.
                    let on_wider_grid = row.rem_euclid(2) == 0 && column.rem_euclid(2) == 0;
                    let opacity = if on_wider_grid {
                        1.
                    } else {
                        spacing.in_between_opacity
                    };
                    if opacity <= 0. {
                        continue;
                    }
                    let canvas_point = CanvasPoint::new(column as f32 * pitch, row as f32 * pitch);
                    material::paint_background_dot(
                        bounds.origin + camera.to_view(canvas_point),
                        dot_colour.opacity(opacity),
                        window,
                    );
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[cfg(test)]
pub(super) mod tests {
    use atelier_core::{BlockKind, DocumentKind, Workspace};
    use gpui::{
        Entity, Modifiers, MouseDownEvent, MouseUpEvent, TestAppContext, TouchPhase,
        VisualTestContext, size,
    };

    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};

    fn view() -> Bounds<Pixels> {
        Bounds::new(point(px(100.), px(50.)), size(px(800.), px(600.)))
    }

    #[test]
    fn at_full_size_the_board_has_the_page_background_dots() {
        assert_eq!(
            DotSpacing::at_zoom(1.),
            DotSpacing {
                pitch: theme::DOT_PITCH,
                in_between_opacity: 1.
            }
        );
    }

    #[test]
    fn the_dots_keep_about_the_same_spacing_on_screen_at_any_zoom() {
        let (closest, farthest) = theme::WHITEBOARD_ZOOM_RANGE;
        let mut zoom = closest;
        while zoom <= farthest {
            let spacing = DotSpacing::at_zoom(zoom);
            let on_screen = spacing.pitch * zoom;
            assert!(
                (theme::WHITEBOARD_MIN_DOT_SPACING..2. * theme::WHITEBOARD_MIN_DOT_SPACING)
                    .contains(&on_screen),
                "{on_screen} pixels apart at zoom {zoom}"
            );
            // Always the page's dots, doubled or halved: they line up with
            // them at every zoom.
            let doublings = (spacing.pitch / theme::DOT_PITCH).log2();
            assert!((doublings - doublings.round()).abs() < 1e-4);
            zoom *= 1.01;
        }
    }

    #[test]
    fn the_dots_in_between_fade_out_before_the_spacing_doubles() {
        let min_spacing = theme::WHITEBOARD_MIN_DOT_SPACING;
        // Just before the switch, the dots in between are gone...
        let before = DotSpacing::at_zoom(min_spacing / theme::DOT_PITCH + 1e-4);
        assert_eq!(before.pitch, theme::DOT_PITCH);
        assert!(before.in_between_opacity < 0.01);
        // ...and just after it, the new grid's dots in between are the
        // old ones, all there: nothing pops.
        let after = DotSpacing::at_zoom(min_spacing / theme::DOT_PITCH - 1e-4);
        assert_eq!(after.pitch, 2. * theme::DOT_PITCH);
        assert_eq!(after.in_between_opacity, 1.);
    }

    #[test]
    fn a_point_goes_to_the_canvas_and_back() {
        let camera = Camera {
            origin: CanvasPoint::new(-40., 30.),
            zoom: 2.,
        };
        let canvas_point = camera.to_canvas(point(px(300.), px(250.)), view());
        assert_eq!(canvas_point, CanvasPoint::new(60., 130.));
        assert_eq!(
            view().origin + camera.to_view(canvas_point),
            point(px(300.), px(250.))
        );
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let mut camera = Camera::default();
        let pointer = point(px(420.), px(310.));
        let before = camera.to_canvas(pointer, view());
        camera.zoom_around(1.5, pointer, view());
        assert_eq!(camera.zoom, 1.5);
        let after = camera.to_canvas(pointer, view());
        assert!((after.x - before.x).abs() < 1e-3 && (after.y - before.y).abs() < 1e-3);
    }

    #[test]
    fn the_zoom_stays_in_its_range() {
        let mut camera = Camera::default();
        camera.zoom_around(1000., point(px(0.), px(0.)), view());
        assert_eq!(camera.zoom, theme::WHITEBOARD_ZOOM_RANGE.1);
        camera.zoom_around(0.0001, point(px(0.), px(0.)), view());
        assert_eq!(camera.zoom, theme::WHITEBOARD_ZOOM_RANGE.0);
        camera.zoom_around(f32::NAN, point(px(0.), px(0.)), view());
        assert_eq!(camera.zoom, theme::WHITEBOARD_ZOOM_RANGE.0);
    }

    #[test]
    fn scrolling_moves_the_canvas_with_the_fingers() {
        let mut camera = Camera {
            origin: CanvasPoint::new(0., 0.),
            zoom: 2.,
        };
        camera.pan(point(10., -20.));
        assert_eq!(camera.origin, CanvasPoint::new(-5., 10.));
    }

    fn lines(sideways: f32, vertical: f32) -> ScrollDelta {
        ScrollDelta::Lines(point(sideways, vertical))
    }

    fn pixels(sideways: f32, vertical: f32) -> ScrollDelta {
        ScrollDelta::Pixels(point(px(sideways), px(vertical)))
    }

    #[test]
    fn a_trackpad_moves_around_and_zooms_with_cmd() {
        assert_eq!(
            board_scroll(pixels(3., -7.), Modifiers::none()),
            BoardScroll::Pan(point(3., -7.))
        );
        assert_eq!(
            board_scroll(pixels(0., 50.), Modifiers::command()),
            BoardScroll::Zoom((50. * SCROLL_ZOOM_SPEED).exp())
        );
    }

    #[test]
    fn a_mouse_wheel_zooms_in_when_rolled_up_and_out_when_rolled_down() {
        assert_eq!(
            board_scroll(lines(0., 1.), Modifiers::none()),
            BoardScroll::Zoom(WHEEL_ZOOM_PER_NOTCH)
        );
        assert_eq!(
            board_scroll(lines(0., -1.), Modifiers::none()),
            BoardScroll::Zoom(1. / WHEEL_ZOOM_PER_NOTCH)
        );
        assert_eq!(
            board_scroll(lines(0., 1.), Modifiers::command()),
            BoardScroll::Zoom(WHEEL_ZOOM_PER_NOTCH)
        );
    }

    #[test]
    fn a_wheel_sped_up_by_the_system_zooms_one_notch_per_event() {
        // macOS speeds a quick turn of the wheel up: 12 lines in one event
        // would zoom 5 times at once.
        assert_eq!(
            board_scroll(lines(0., 12.), Modifiers::none()),
            BoardScroll::Zoom(WHEEL_ZOOM_PER_NOTCH)
        );
        assert_eq!(
            board_scroll(lines(0., -7.5), Modifiers::command()),
            BoardScroll::Zoom(1. / WHEEL_ZOOM_PER_NOTCH)
        );
        // Part of a notch zooms by part of a step.
        assert_eq!(
            board_scroll(lines(0., 0.5), Modifiers::none()),
            BoardScroll::Zoom(WHEEL_ZOOM_PER_NOTCH.sqrt())
        );
    }

    #[test]
    fn shift_with_the_wheel_moves_sideways() {
        let sideways = BoardScroll::Pan(point(PIXELS_PER_SCROLL_LINE, 0.));
        // As the system leaves it, or already turned sideways (macOS).
        assert_eq!(board_scroll(lines(0., 1.), Modifiers::shift()), sideways);
        assert_eq!(board_scroll(lines(1., 0.), Modifiers::shift()), sideways);
        // A wheel tilted sideways, without Shift.
        assert_eq!(board_scroll(lines(1., 0.), Modifiers::none()), sideways);
    }

    #[test]
    fn option_with_the_wheel_moves_up_and_down() {
        assert_eq!(
            board_scroll(lines(0., -1.), Modifiers::alt()),
            BoardScroll::Pan(point(0., -PIXELS_PER_SCROLL_LINE))
        );
    }

    // --- In the window ----------------------------------------------------

    /// A page "Notes" ("Hello" under its title), and a board "Board"
    /// holding a page "Kyoto" at the canvas's origin.
    pub(in crate::editor) fn notes_and_board() -> (Workspace, DocumentId, DocumentId, DocumentId) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        workspace.edit_page(notes, |page| page.blocks[1].text = "Hello".into());
        let board = workspace.create_whiteboard("Board");
        let kyoto = workspace
            .create_on_whiteboard(board, DocumentKind::Page, "Kyoto", CanvasPoint::default())
            .unwrap();
        (workspace, notes, board, kyoto)
    }

    /// Opens the editor on "Notes", then the board.
    pub(in crate::editor) fn open_board(
        cx: &mut TestAppContext,
    ) -> (Entity<Editor>, &mut VisualTestContext, [DocumentId; 3]) {
        let (workspace, notes, board, kyoto) = notes_and_board();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(1, 5));
        editor.update(cx, |editor, cx| editor.open_document(board, cx));
        cx.run_until_parked();
        (editor, cx, [notes, board, kyoto])
    }

    /// Opens the board "Cities" with three cards, in this order: Kyoto,
    /// Osaka, Nara, side by side.
    pub(in crate::editor) fn open_cities(
        cx: &mut TestAppContext,
    ) -> (Entity<Editor>, &mut VisualTestContext, [DocumentId; 4]) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let board = workspace.create_whiteboard("Cities");
        let mut place = |title: &str, x: f32| {
            workspace
                .create_on_whiteboard(board, DocumentKind::Page, title, CanvasPoint::new(x, 0.))
                .unwrap()
        };
        let cities = [
            place("Kyoto", 0.),
            place("Osaka", 306.),
            place("Nara", 612.),
        ];
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.open_document(board, cx));
        cx.run_until_parked();
        (editor, cx, [board, cities[0], cities[1], cities[2]])
    }

    fn camera(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Camera {
        editor.read_with(cx, |editor, _| editor.board_in_any_pane().unwrap().camera)
    }

    fn scroll(
        position: Point<Pixels>,
        delta: ScrollDelta,
        modifiers: Modifiers,
        cx: &mut VisualTestContext,
    ) {
        cx.simulate_event(ScrollEvent {
            position,
            delta,
            modifiers,
            touch_phase: TouchPhase::Moved,
            ..ScrollEvent::default()
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_mouse_wheel_zooms_around_the_pointer(cx: &mut TestAppContext) {
        let haptics = crate::haptics::HapticRecorder::install(cx);
        let (editor, cx, _) = open_cities(cx);
        let bounds = cx.debug_bounds("whiteboard-canvas").unwrap();
        let pointer = bounds.origin + point(px(500.), px(400.));
        let under_pointer = camera(&editor, cx).to_canvas(pointer, bounds);
        // Rolled up, notch by notch, until the dots change spacing.
        for _ in 0..6 {
            scroll(pointer, lines(0., 1.), Modifiers::none(), cx);
        }
        let zoomed = camera(&editor, cx);
        assert!((zoomed.zoom - WHEEL_ZOOM_PER_NOTCH.powi(6)).abs() < 1e-4);
        let still_under = zoomed.to_canvas(pointer, bounds);
        assert!((still_under.x - under_pointer.x).abs() < 1e-2);
        assert!((still_under.y - under_pointer.y).abs() < 1e-2);
        assert!(
            haptics
                .played()
                .contains(&crate::haptics::HapticFeedback::GridStep),
            "the same light click as a pinch"
        );
        // Rolled down, back where it was.
        for _ in 0..6 {
            scroll(pointer, lines(0., -1.), Modifiers::none(), cx);
        }
        assert!((camera(&editor, cx).zoom - 1.).abs() < 1e-4);
    }

    #[gpui::test]
    fn the_mouse_wheel_never_zooms_past_the_zoom_range(cx: &mut TestAppContext) {
        let (editor, cx, _) = open_cities(cx);
        let middle = cx.debug_bounds("whiteboard-canvas").unwrap().center();
        // Far more notches than the range holds, each way.
        for _ in 0..30 {
            scroll(middle, lines(0., 3.), Modifiers::none(), cx);
        }
        assert_eq!(camera(&editor, cx).zoom, theme::WHITEBOARD_ZOOM_RANGE.1);
        for _ in 0..60 {
            scroll(middle, lines(0., -3.), Modifiers::none(), cx);
        }
        assert_eq!(camera(&editor, cx).zoom, theme::WHITEBOARD_ZOOM_RANGE.0);
    }

    #[gpui::test]
    fn the_trackpad_still_moves_around_without_zooming(cx: &mut TestAppContext) {
        let (editor, cx, _) = open_cities(cx);
        let middle = cx.debug_bounds("whiteboard-canvas").unwrap().center();
        let before = camera(&editor, cx);
        scroll(middle, pixels(-30., 40.), Modifiers::none(), cx);
        let after = camera(&editor, cx);
        assert_eq!(after.zoom, before.zoom);
        assert_eq!(
            after.origin,
            CanvasPoint::new(before.origin.x + 30., before.origin.y - 40.)
        );
    }

    #[gpui::test]
    fn shift_with_the_wheel_moves_the_board_sideways(cx: &mut TestAppContext) {
        let (editor, cx, _) = open_cities(cx);
        let middle = cx.debug_bounds("whiteboard-canvas").unwrap().center();
        let before = camera(&editor, cx);
        scroll(middle, lines(0., -1.), Modifiers::shift(), cx);
        let after = camera(&editor, cx);
        assert_eq!(after.zoom, before.zoom);
        assert_eq!(
            after.origin,
            CanvasPoint::new(before.origin.x + PIXELS_PER_SCROLL_LINE, before.origin.y)
        );
    }

    #[gpui::test]
    fn pinching_clicks_lightly_each_time_the_dots_change_spacing(cx: &mut TestAppContext) {
        let haptics = crate::haptics::HapticRecorder::install(cx);
        let (editor, cx, _) = open_cities(cx);
        let middle = cx.debug_bounds("whiteboard-canvas").unwrap().center();
        let pinch = |delta: f32, cx: &mut VisualTestContext| {
            cx.simulate_event(PinchEvent {
                position: middle,
                delta,
                modifiers: Modifiers::none(),
                phase: gpui::TouchPhase::Moved,
            });
            cx.run_until_parked();
        };
        let pitch = |cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| {
                DotSpacing::at_zoom(editor.board_in_any_pane().unwrap().camera.zoom).pitch
            })
        };
        // Small steps out, then back in: one click per change of spacing.
        let mut changes = 0;
        for delta in [-0.05; 40].into_iter().chain([0.05; 40]) {
            let before = pitch(cx);
            pinch(delta, cx);
            changes += usize::from(pitch(cx) != before);
        }
        assert!(changes >= 2, "{changes}");
        assert_eq!(
            haptics.played(),
            vec![crate::haptics::HapticFeedback::GridStep; changes]
        );
    }

    pub(in crate::editor) fn center_of_card(
        card_index: usize,
        cx: &mut VisualTestContext,
    ) -> Point<Pixels> {
        cx.run_until_parked();
        let selector: &'static str = match card_index {
            0 => "whiteboard-card-0",
            1 => "whiteboard-card-1",
            _ => "whiteboard-card-2",
        };
        cx.debug_bounds(selector)
            .expect("the card is drawn")
            .center()
    }

    pub(in crate::editor) fn shift_click_card(card_index: usize, cx: &mut VisualTestContext) {
        let center = center_of_card(card_index, cx);
        cx.simulate_click(center, Modifiers::shift());
    }

    fn selected_cards(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<DocumentId> {
        editor.read_with(cx, |editor, _| {
            editor
                .pane
                .whiteboard
                .as_ref()
                .map(|view| {
                    let board = editor.workspace.whiteboard(view.id).unwrap();
                    view.selected
                        .iter()
                        .filter_map(|&selected| board.element(selected)?.document())
                        .collect()
                })
                .unwrap()
        })
    }

    fn card_center(cx: &mut VisualTestContext) -> Point<Pixels> {
        cx.run_until_parked();
        cx.debug_bounds("whiteboard-card-0")
            .expect("the card is drawn")
            .center()
    }

    fn card_position(
        editor: &Entity<Editor>,
        board: DocumentId,
        cx: &mut VisualTestContext,
    ) -> CanvasPoint {
        editor.read_with(cx, |editor, _| {
            editor.workspace.whiteboard(board).unwrap().elements[0]
                .frame
                .origin
        })
    }

    pub(in crate::editor) fn double_click(at: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 2,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 2,
        });
    }

    #[gpui::test]
    fn the_sidebar_button_creates_a_board_and_opens_its_title(cx: &mut TestAppContext) {
        let (workspace, notes, _, _) = notes_and_board();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(1, 5));
        click("new-whiteboard", cx);
        cx.simulate_input("Ideas");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            let board = editor.history.current_document();
            let info = editor.workspace.info(board).unwrap();
            assert_eq!(info.kind, DocumentKind::Whiteboard);
            assert_eq!(info.title, "Ideas");
            assert!(editor.shows_whiteboard());
            assert!(
                editor.whiteboard_field().is_none(),
                "Enter closes the field"
            );
            assert_eq!(
                editor.workspace.page(notes).unwrap().blocks[1].text,
                "Hello"
            );
        });
    }

    #[gpui::test]
    fn typing_on_a_board_never_reaches_the_page_under_it(cx: &mut TestAppContext) {
        let (editor, cx, [notes, board, _]) = open_board(cx);
        cx.simulate_input("xyz");
        cx.simulate_keystrokes("backspace enter left");
        editor.read_with(cx, |editor, _| {
            let page = editor.workspace.page(notes).unwrap();
            assert_eq!(page.blocks.len(), 2);
            assert_eq!(page.blocks[1].text, "Hello");
            assert_eq!(editor.history.current_document(), board);
        });
    }

    #[gpui::test]
    fn a_click_on_the_title_renames_the_board(cx: &mut TestAppContext) {
        let (editor, cx, [_, board, _]) = open_board(cx);
        click("whiteboard-title", cx);
        cx.simulate_input("Trip");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.info(board).unwrap().title, "Trip");
        });
        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.info(board).unwrap().title, "Board");
            assert_eq!(
                editor.history.current_document(),
                board,
                "undo stays on the board"
            );
        });
    }

    #[gpui::test]
    fn a_dragged_card_stays_where_it_is_dropped_and_undo_puts_it_back(cx: &mut TestAppContext) {
        let (editor, cx, [_, board, _]) = open_board(cx);
        let start = card_center(cx);
        let end = start + point(px(100.), px(50.));
        // It falls on the grid, 18 apart.
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(
            start + point(px(30.), px(10.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        assert_eq!(
            card_position(&editor, board, cx),
            CanvasPoint::new(108., 54.)
        );

        cx.simulate_keystrokes("secondary-z");
        assert_eq!(card_position(&editor, board, cx), CanvasPoint::default());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), board);
        });
    }

    #[gpui::test]
    fn shift_click_selects_cards_and_a_click_on_the_canvas_leaves_them(cx: &mut TestAppContext) {
        let (editor, cx, [_, kyoto, _, nara]) = open_cities(cx);
        shift_click_card(2, cx);
        shift_click_card(0, cx);
        assert_eq!(selected_cards(&editor, cx), [nara, kyoto]);
        shift_click_card(2, cx);
        assert_eq!(
            selected_cards(&editor, cx),
            [kyoto],
            "Shift+click again unselects"
        );

        let canvas = cx.debug_bounds("whiteboard-canvas").unwrap();
        cx.simulate_click(
            canvas.bottom_right() - point(px(40.), px(120.)),
            Modifiers::none(),
        );
        assert!(selected_cards(&editor, cx).is_empty());

        shift_click_card(1, cx);
        cx.simulate_keystrokes("escape");
        assert!(selected_cards(&editor, cx).is_empty(), "Escape leaves them");
    }

    #[gpui::test]
    fn collapse_to_page_puts_the_selected_cards_in_a_new_page(cx: &mut TestAppContext) {
        let (editor, cx, [board, kyoto, osaka, nara]) = open_cities(cx);
        shift_click_card(1, cx);
        shift_click_card(2, cx);
        let on_nara = center_of_card(2, cx);
        cx.simulate_mouse_down(on_nara, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(on_nara, MouseButton::Right, Modifiers::none());
        assert_eq!(
            selected_cards(&editor, cx),
            [osaka, nara],
            "the selection stays"
        );
        click("card-menu-collapse-to-page", cx);

        let new_page = editor.read_with(cx, |editor, _| {
            let new_page = editor.history.current_document();
            assert!(!editor.shows_whiteboard(), "the new page opens");
            assert_eq!(editor.pane.caret, Caret::new(0, 0), "ready for its title");
            assert_eq!(
                editor.workspace.info(new_page).unwrap().children,
                [osaka, nara]
            );
            let board_info = editor.workspace.info(board).unwrap();
            assert_eq!(board_info.children, [kyoto, new_page]);
            new_page
        });

        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.history.current_document(),
                board,
                "back on the board"
            );
            assert!(editor.workspace.info(new_page).is_none());
            assert_eq!(
                editor.workspace.info(board).unwrap().children,
                [kyoto, osaka, nara]
            );
        });
    }

    #[gpui::test]
    fn a_right_click_on_an_unselected_card_selects_only_it(cx: &mut TestAppContext) {
        let (editor, cx, [_, kyoto, osaka, _]) = open_cities(cx);
        shift_click_card(1, cx);
        assert_eq!(selected_cards(&editor, cx), [osaka]);
        let on_kyoto = center_of_card(0, cx);
        cx.simulate_mouse_down(on_kyoto, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(on_kyoto, MouseButton::Right, Modifiers::none());
        assert_eq!(selected_cards(&editor, cx), [kyoto]);
        assert!(cx.debug_bounds("card-menu").is_some());
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("card-menu").is_none(),
            "Escape closes the menu first"
        );
        assert_eq!(selected_cards(&editor, cx), [kyoto]);
    }

    #[gpui::test]
    fn a_click_without_moving_leaves_the_card_in_place(cx: &mut TestAppContext) {
        let (editor, cx, [_, board, _]) = open_board(cx);
        let center = card_center(cx);
        cx.simulate_click(center, Modifiers::none());
        assert_eq!(card_position(&editor, board, cx), CanvasPoint::default());
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.history.current_document(),
                board,
                "one click opens nothing"
            );
        });
    }

    #[gpui::test]
    fn a_double_click_opens_the_card_and_back_returns_to_the_board(cx: &mut TestAppContext) {
        let (editor, cx, [_, board, kyoto]) = open_board(cx);
        editor.update(cx, |editor, _| {
            editor.board_options.pages_open = atelier_core::PageOpening::FullPage;
        });
        let center = card_center(cx);
        // Moved around first: coming back finds the board framed the same.
        cx.simulate_event(ScrollEvent {
            position: center,
            delta: ScrollDelta::Pixels(point(px(-30.), px(-20.))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
            source: gpui::ScrollSource::Pointer,
        });
        let framing = editor.read_with(cx, |editor, _| {
            editor.pane.whiteboard.as_ref().unwrap().camera
        });
        double_click(card_center(cx), cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), kyoto);
            assert!(!editor.shows_whiteboard());
            assert_eq!(editor.page().title(), "Kyoto");
        });
        cx.simulate_keystrokes("secondary-[");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), board);
            assert_eq!(editor.pane.whiteboard.as_ref().unwrap().camera, framing);
        });
    }

    #[gpui::test]
    fn slash_whiteboard_links_a_new_board_from_the_page(cx: &mut TestAppContext) {
        let (workspace, notes, _, _) = notes_and_board();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(1, 5));
        cx.simulate_keystrokes("enter");
        cx.simulate_input("/whiteboard");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            let board = editor.history.current_document();
            assert_eq!(
                editor.workspace.info(board).unwrap().kind,
                DocumentKind::Whiteboard
            );
            assert_eq!(editor.workspace.info(board).unwrap().parent, Some(notes));
            let page = editor.workspace.page(notes).unwrap();
            assert!(
                page.blocks
                    .iter()
                    .any(|block| block.kind == BlockKind::Page { page: board })
            );
        });
    }

    #[gpui::test]
    fn undoing_a_new_board_goes_back_to_the_page(cx: &mut TestAppContext) {
        let (workspace, notes, _, _) = notes_and_board();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(1, 5));
        click("new-whiteboard", cx);
        cx.simulate_keystrokes("escape secondary-z");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), notes);
            assert!(!editor.shows_whiteboard());
            assert_eq!(editor.workspace.root_documents().len(), 2);
        });
    }

    #[gpui::test]
    fn a_click_on_the_boards_icon_opens_the_icon_picker(cx: &mut TestAppContext) {
        let (editor, cx, [_, board, _]) = open_board(cx);
        click("whiteboard-icon", cx);
        editor.read_with(cx, |editor, _| {
            assert!(editor.icon_picker.is_some(), "the picker opens");
            assert_eq!(editor.history.current_document(), board);
        });
    }

    #[gpui::test]
    fn the_board_lies_on_the_background_under_the_top_bar(cx: &mut TestAppContext) {
        let (_, cx, _) = open_board(cx);
        cx.run_until_parked();
        let board = cx.debug_bounds("whiteboard-canvas").expect("drawn");
        let title = cx.debug_bounds("whiteboard-title").expect("drawn");
        assert_eq!(board.top(), px(0.), "no sheet around the board");
        assert_eq!(board.left(), px(0.), "under the sidebar too");
        let capsule = cx.debug_bounds("whiteboard-capsule").expect("drawn");
        assert!(capsule.contains(&title.center()), "with the path");
    }

    #[gpui::test]
    fn undoing_on_a_board_stays_on_the_board(cx: &mut TestAppContext) {
        let (editor, cx, [notes, board, kyoto]) = open_board(cx);
        // From the board, the card's page goes to the Bin (its sidebar
        // menu), then Cmd+Z brings it back.
        editor.update(cx, |editor, cx| editor.move_page_to_trash(kyoto, cx));
        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert!(!editor.workspace.is_in_trash(kyoto));
            assert_eq!(
                editor.history.current_document(),
                board,
                "not {:?}, the page shown before the board",
                notes
            );
            assert!(editor.shows_whiteboard());
        });
    }

    #[gpui::test]
    fn cmd_slash_opens_the_cards_menu_and_enter_collapses_them(cx: &mut TestAppContext) {
        let (editor, cx, [board, kyoto, osaka, nara]) = open_cities(cx);
        shift_click_card(1, cx);
        shift_click_card(2, cx);
        cx.simulate_keystrokes("secondary-/");
        cx.run_until_parked();
        let menu = cx.debug_bounds("card-menu").expect("the cards' menu opens");
        let nara_card = cx.debug_bounds("whiteboard-card-2").expect("drawn");
        assert!(
            menu.top() > nara_card.bottom(),
            "under the last selected card"
        );
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            let new_page = editor.history.current_document();
            assert_ne!(new_page, board, "the new page opens");
            assert_eq!(
                editor.workspace.info(new_page).unwrap().children,
                [osaka, nara]
            );
            assert_eq!(
                editor.workspace.info(board).unwrap().children,
                [kyoto, new_page]
            );
        });
    }

    #[gpui::test]
    fn escape_closes_the_keyboard_cards_menu_and_keeps_the_selection(cx: &mut TestAppContext) {
        let (editor, cx, [_, _, osaka, _]) = open_cities(cx);
        shift_click_card(1, cx);
        cx.simulate_keystrokes("secondary-/");
        assert!(is_drawn("card-menu", cx));
        cx.simulate_keystrokes("escape");
        assert!(!is_drawn("card-menu", cx));
        assert_eq!(selected_cards(&editor, cx), [osaka]);
        cx.simulate_keystrokes("secondary-/ secondary-/");
        assert!(!is_drawn("card-menu", cx), "a second Cmd+/ closes it");
    }

    #[gpui::test]
    fn cmd_slash_without_selected_cards_opens_nothing(cx: &mut TestAppContext) {
        let (editor, cx, [board, ..]) = open_cities(cx);
        cx.simulate_keystrokes("secondary-/ enter");
        assert!(!is_drawn("card-menu", cx));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), board);
            assert!(editor.block_menu.is_none());
        });
    }

    #[gpui::test]
    fn enter_in_a_mouse_opened_cards_menu_waits_for_an_arrow(cx: &mut TestAppContext) {
        let (editor, cx, [board, kyoto, ..]) = open_cities(cx);
        let on_kyoto = center_of_card(0, cx);
        cx.simulate_mouse_down(on_kyoto, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(on_kyoto, MouseButton::Right, Modifiers::none());
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), board, "nothing picked");
        });
        cx.simulate_keystrokes("down enter");
        editor.read_with(cx, |editor, _| {
            let new_page = editor.history.current_document();
            assert_ne!(new_page, board);
            assert_eq!(editor.workspace.info(new_page).unwrap().children, [kyoto]);
        });
    }

    // --- Selecting with a rectangle (ADR 0031) ----------------------------

    /// Presses at `from`, moves to `to` in two steps and releases there,
    /// with `modifiers` held.
    pub(in crate::editor) fn drag(
        from: Point<Pixels>,
        to: Point<Pixels>,
        modifiers: Modifiers,
        cx: &mut VisualTestContext,
    ) {
        cx.simulate_mouse_down(from, MouseButton::Left, modifiers);
        cx.simulate_mouse_move(
            from + point(px(10.), px(-10.)),
            MouseButton::Left,
            modifiers,
        );
        cx.simulate_mouse_move(to, MouseButton::Left, modifiers);
        cx.simulate_mouse_up(to, MouseButton::Left, modifiers);
    }

    /// A point of the empty canvas, under the card `card_index`.
    pub(in crate::editor) fn under_card(
        card_index: usize,
        cx: &mut VisualTestContext,
    ) -> Point<Pixels> {
        center_of_card(card_index, cx) + point(px(0.), px(100.))
    }

    #[gpui::test]
    fn dragging_on_the_canvas_selects_the_cards_the_rectangle_touches(cx: &mut TestAppContext) {
        let (editor, cx, [_, kyoto, osaka, _]) = open_cities(cx);
        let from = under_card(0, cx);
        let to = center_of_card(1, cx);
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        assert!(is_drawn("whiteboard-marquee", cx), "the rectangle shows");
        assert_eq!(selected_cards(&editor, cx), [kyoto, osaka]);
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        assert!(!is_drawn("whiteboard-marquee", cx));
        assert_eq!(
            selected_cards(&editor, cx),
            [kyoto, osaka],
            "they stay selected"
        );

        // A new rectangle, without Shift, starts a new selection.
        let around_osaka = center_of_card(1, cx) + point(px(10.), px(10.));
        drag(under_card(1, cx), around_osaka, Modifiers::none(), cx);
        assert_eq!(selected_cards(&editor, cx), [osaka]);
    }

    #[gpui::test]
    fn shift_adds_the_rectangles_cards_to_the_selection(cx: &mut TestAppContext) {
        let (editor, cx, [_, kyoto, _, nara]) = open_cities(cx);
        shift_click_card(2, cx);
        drag(
            under_card(0, cx),
            center_of_card(0, cx),
            Modifiers::shift(),
            cx,
        );
        assert_eq!(selected_cards(&editor, cx), [nara, kyoto]);
    }

    #[gpui::test]
    fn escape_stops_the_rectangle_and_keeps_its_cards(cx: &mut TestAppContext) {
        let (editor, cx, [_, kyoto, ..]) = open_cities(cx);
        let from = under_card(0, cx);
        let to = center_of_card(0, cx);
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        cx.simulate_keystrokes("escape");
        assert!(!is_drawn("whiteboard-marquee", cx));
        assert_eq!(selected_cards(&editor, cx), [kyoto]);
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        cx.simulate_keystrokes("escape");
        assert!(
            selected_cards(&editor, cx).is_empty(),
            "a second Escape leaves them"
        );
    }

    #[gpui::test]
    fn scrolling_while_drawing_keeps_the_rectangles_corner_on_the_canvas(cx: &mut TestAppContext) {
        let (editor, cx, [_, kyoto, osaka, _]) = open_cities(cx);
        let from = under_card(0, cx);
        let to = from + point(px(20.), px(0.));
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        assert!(selected_cards(&editor, cx).is_empty());
        // The canvas moves left and down under the pointer: the rectangle
        // now reaches the row of cards and Osaka.
        cx.simulate_event(ScrollEvent {
            position: to,
            delta: ScrollDelta::Pixels(point(px(-330.), px(120.))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
            ..ScrollEvent::default()
        });
        assert_eq!(selected_cards(&editor, cx), [kyoto, osaka]);
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    }

    #[gpui::test]
    fn the_selected_cards_are_dragged_together_in_one_undo_step(cx: &mut TestAppContext) {
        let (editor, cx, [board, kyoto, osaka, nara]) = open_cities(cx);
        shift_click_card(0, cx);
        shift_click_card(1, cx);
        let on_osaka = center_of_card(1, cx);
        drag(
            on_osaka,
            on_osaka + point(px(54.), px(72.)),
            Modifiers::none(),
            cx,
        );

        let positions = |editor: &Entity<Editor>, cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| {
                let elements = &editor.workspace.whiteboard(board).unwrap().elements;
                elements
                    .iter()
                    .map(|element| element.frame.origin)
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(
            positions(&editor, cx),
            [
                CanvasPoint::new(54., 72.),
                CanvasPoint::new(360., 72.),
                CanvasPoint::new(612., 0.)
            ]
        );
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.workspace.info(board).unwrap().children,
                [kyoto, osaka, nara],
                "the sidebar's order stays"
            );
        });
        assert_eq!(selected_cards(&editor, cx), [kyoto, osaka]);

        cx.simulate_keystrokes("secondary-z");
        assert_eq!(
            positions(&editor, cx),
            [
                CanvasPoint::new(0., 0.),
                CanvasPoint::new(306., 0.),
                CanvasPoint::new(612., 0.)
            ],
            "one undo puts both back"
        );
    }

    #[gpui::test]
    fn backspace_moves_the_selected_cards_to_the_bin_in_one_undo_step(cx: &mut TestAppContext) {
        let (editor, cx, [board, kyoto, osaka, nara]) = open_cities(cx);
        shift_click_card(0, cx);
        shift_click_card(2, cx);
        cx.simulate_keystrokes("backspace");
        editor.read_with(cx, |editor, _| {
            assert!(editor.workspace.is_in_trash(kyoto));
            assert!(editor.workspace.is_in_trash(nara));
            assert_eq!(editor.workspace.info(board).unwrap().children, [osaka]);
            assert!(editor.shows_whiteboard());
        });
        assert!(selected_cards(&editor, cx).is_empty());

        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.workspace.info(board).unwrap().children,
                [kyoto, osaka, nara]
            );
            assert_eq!(editor.history.current_document(), board);
        });

        shift_click_card(1, cx);
        cx.simulate_keystrokes("delete");
        editor.read_with(cx, |editor, _| {
            assert!(editor.workspace.is_in_trash(osaka), "Delete does it too");
        });
    }

    #[gpui::test]
    fn move_to_puts_the_selected_cards_in_the_chosen_page(cx: &mut TestAppContext) {
        let (editor, cx, [board, kyoto, osaka, nara]) = open_cities(cx);
        let notes = editor.read_with(cx, |editor, _| editor.workspace.root_documents()[0]);
        shift_click_card(1, cx);
        shift_click_card(0, cx);
        let on_kyoto = center_of_card(0, cx);
        cx.simulate_mouse_down(on_kyoto, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(on_kyoto, MouseButton::Right, Modifiers::none());
        click("card-menu-move-to", cx);
        cx.simulate_input("Notes");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.workspace.info(notes).unwrap().children,
                [kyoto, osaka],
                "side by side, in the cards' order"
            );
            assert_eq!(editor.workspace.info(board).unwrap().children, [nara]);
            assert!(editor.shows_whiteboard(), "the board stays shown");
        });
        assert!(selected_cards(&editor, cx).is_empty());

        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.workspace.info(board).unwrap().children,
                [kyoto, osaka, nara]
            );
        });
    }

    #[gpui::test]
    fn up_from_the_keyboard_menus_first_line_reaches_move_to_bin(cx: &mut TestAppContext) {
        let (editor, cx, [board, kyoto, ..]) = open_cities(cx);
        shift_click_card(0, cx);
        cx.simulate_keystrokes("secondary-/ up enter");
        editor.read_with(cx, |editor, _| {
            assert!(editor.workspace.is_in_trash(kyoto));
            assert_eq!(editor.history.current_document(), board);
        });
        assert!(!is_drawn("card-menu", cx));
    }
}
