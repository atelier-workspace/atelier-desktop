//! The tools of a whiteboard and its toolbar (ADR 0067).
//!
//! - A click on a tool puts it "in hand": the next click on the board
//!   places its element there, at its usual size, and a drag draws its
//!   size. The pointer tool then comes back. The pen, the highlighter and
//!   the eraser stay in hand until Escape, V or another tool.
//! - A tool can also be dragged from the toolbar and dropped on the board.
//! - The shapes and arrows used most are small tools of the toolbar, one
//!   click away: the square, the circle, the arrow, and the last other shape
//!   taken ([`Editor::quick_shape`]). The button beside them lists all of
//!   them above the toolbar. The file button lists what a file can come
//!   from: the computer, or the address of an image.
//! - The sticky note has a button of its own, a small pile of notes: it is
//!   placed yellow, and written in at once.
//! - One button makes every kind of document: its list shows while the
//!   pointer is on the button or on the list, and a click keeps it open.
//! - What the tool in hand would place follows the pointer, faded.
//! - Everything is placed on the dots of the board.

use atelier_core::{
    BlockFont, BoardText, BoardTextSize, CanvasOffset, CanvasPoint, CanvasRect, CanvasSize,
    Connector, ConnectorEnd, ConnectorRoute, DOCUMENT_CARD_SIZE, DocumentDisplay, DocumentId,
    DocumentKind, ElementId, ElementKind, FILE_CARD_SIZE, NEW_TABLE_SIZE, OptionColor,
    PropertyType, SECTION_SIZE, SHAPE_SIZE, Shape, ShapeForm, TEXT_SIZE, TextTable,
    WhiteboardElement,
};
use gpui::{
    Action, AnyElement, Context, CursorStyle, MouseButton, MouseDownEvent, Pixels, Point, canvas,
    div, prelude::*, px, svg,
};

use super::Editor;
use super::page_palette::PalettePurpose;
use super::text_field::TextField;
use super::tooltip;
use super::whiteboard_gestures::BoardGesture;
use super::whiteboard_pens::HandTool;
use super::whiteboard_text::{BoardTextPlace, new_table_size};
use super::whiteboard_view::WhiteboardView;
use crate::theme;

/// The smallest drag, in canvas units, that draws a size instead of placing
/// the usual one.
const SMALLEST_DRAWN_SIZE: f32 = 18.;

/// What a press on the board does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum BoardTool {
    /// Selects, moves and opens.
    #[default]
    Select,
    /// Writes by hand, with one of the pens.
    Write(HandTool),
    /// Erases the lines drawn by hand.
    Eraser,
    /// Selects what is inside the line it draws (in the tablet mode).
    Lasso,
    /// Places a shape.
    Shape(ShapeForm),
    /// Draws an arrow, or a line when it has no head.
    Arrow {
        route: ConnectorRoute,
        has_head: bool,
    },
    /// Places a free text.
    Text,
    /// Places a section.
    Section,
    /// Places a simple table.
    Table,
    /// Creates a document and places its card (a database: its content).
    Document(DocumentKind),
    /// Places the card of a document that exists already.
    Link,
    /// Places a file chosen on the computer.
    File,
}

/// Every arrow of the toolbar's list, with its icon and its name.
const ARROWS: [(BoardTool, &str, &str); 4] = [
    (
        BoardTool::Arrow {
            route: ConnectorRoute::Curved,
            has_head: true,
        },
        "icons/arrow-curved.svg",
        "Curved arrow",
    ),
    (
        BoardTool::Arrow {
            route: ConnectorRoute::Elbow,
            has_head: true,
        },
        "icons/arrow-elbow.svg",
        "Elbow arrow",
    ),
    (
        BoardTool::Arrow {
            route: ConnectorRoute::Straight,
            has_head: true,
        },
        "icons/arrow-straight.svg",
        "Straight arrow",
    ),
    (
        BoardTool::Arrow {
            route: ConnectorRoute::Straight,
            has_head: false,
        },
        "icons/line.svg",
        "Line",
    ),
];

/// The icon and the name of a shape.
fn shape_look(form: ShapeForm) -> (&'static str, &'static str) {
    match form {
        ShapeForm::Rectangle => ("icons/shape-square.svg", "Square"),
        ShapeForm::Ellipse => ("icons/shape-circle.svg", "Circle"),
        ShapeForm::Diamond => ("icons/shape-diamond.svg", "Diamond"),
        ShapeForm::TriangleUp => ("icons/shape-triangle-up.svg", "Triangle up"),
        ShapeForm::TriangleDown => ("icons/shape-triangle-down.svg", "Triangle down"),
        ShapeForm::Pill => ("icons/shape-pill.svg", "Pill"),
        ShapeForm::Cylinder => ("icons/shape-cylinder.svg", "Cylinder"),
        ShapeForm::StickyNote => ("icons/sticky-note.svg", "Sticky note"),
    }
}

/// The shapes that always have their small tool in the toolbar.
const PINNED_SHAPES: [ShapeForm; 2] = [ShapeForm::Rectangle, ShapeForm::Ellipse];

/// The shape of the last small tool before another one is taken from the
/// list.
pub(super) const FIRST_QUICK_SHAPE: ShapeForm = ShapeForm::Diamond;

/// The colour of a new sticky note.
const NEW_NOTE_COLOR: OptionColor = OptionColor::Yellow;

impl BoardTool {
    /// Whether a click on the board places something with it.
    pub(super) fn places_an_element(self) -> bool {
        !matches!(
            self,
            Self::Select | Self::Write(_) | Self::Eraser | Self::Lasso | Self::Arrow { .. }
        )
    }

    /// The size of what it places with a click.
    pub(super) fn usual_size(self) -> CanvasSize {
        match self {
            Self::Shape(ShapeForm::Pill) => {
                CanvasSize::new(SHAPE_SIZE.width, theme::BOARD_PILL_HEIGHT)
            }
            Self::Shape(ShapeForm::StickyNote) => ShapeForm::StickyNote.default_size(),
            Self::Shape(_) | Self::Arrow { .. } => SHAPE_SIZE,
            Self::Text => TEXT_SIZE,
            Self::Section => SECTION_SIZE,
            Self::Table => new_table_size(NEW_TABLE_SIZE.0, NEW_TABLE_SIZE.1),
            Self::Document(DocumentKind::Database) => atelier_core::DATABASE_PREVIEW_SIZE,
            Self::File => FILE_CARD_SIZE,
            Self::Select
            | Self::Write(_)
            | Self::Eraser
            | Self::Lasso
            | Self::Document(_)
            | Self::Link => DOCUMENT_CARD_SIZE,
        }
    }

    /// Whether a drag can draw the size of what it places: cards have
    /// theirs, unless a page is drawn big enough to show its content.
    fn can_be_drawn(self, size: CanvasSize) -> bool {
        match self {
            Self::Link | Self::File | Self::Document(DocumentKind::Whiteboard) => false,
            Self::Document(_) => size.height > 2. * DOCUMENT_CARD_SIZE.height,
            _ => true,
        }
    }

    /// Where its element goes after a press at `start` released at `end`:
    /// between the two, or centred on the press at its usual size when they
    /// are about the same place. On the dots either way. With
    /// `keeps_proportions` (Shift), the drawn frame has those of the usual
    /// size: a square stays square.
    pub(super) fn drawn_frame(
        self,
        start: CanvasPoint,
        end: CanvasPoint,
        keeps_proportions: bool,
    ) -> CanvasRect {
        let (start_dot, end_dot) = (start.on_grid(), end.on_grid());
        let drawn = if keeps_proportions {
            CanvasRect::drawn_like(start_dot, end_dot, self.usual_size())
        } else {
            CanvasRect::between(start_dot, end_dot)
        };
        let is_big_enough =
            drawn.size.width >= SMALLEST_DRAWN_SIZE && drawn.size.height >= SMALLEST_DRAWN_SIZE;
        if is_big_enough && self.can_be_drawn(drawn.size) {
            return drawn;
        }
        let size = self.usual_size();
        // A text starts where the click is: its box follows what is typed.
        let left = if self == Self::Text {
            0.
        } else {
            size.width / 2.
        };
        let corner = start.moved_by(CanvasOffset::new(-left, -size.height / 2.));
        CanvasRect::new(corner.on_grid(), size)
    }

    /// The element it places in `frame`, for the tools that need nothing
    /// else: `None` for those that create a document or ask for a file.
    pub(super) fn new_element(self, frame: CanvasRect) -> Option<WhiteboardElement> {
        let kind = match self {
            Self::Shape(ShapeForm::StickyNote) => ElementKind::Shape(Shape {
                color: NEW_NOTE_COLOR,
                ..Shape::new(ShapeForm::StickyNote)
            }),
            Self::Shape(form) => ElementKind::Shape(Shape::new(form)),
            Self::Text => ElementKind::Text(BoardText {
                text: String::new(),
                size: BoardTextSize::Medium,
                color: OptionColor::Default,
                font: BlockFont::Sans,
            }),
            Self::Section => ElementKind::Section {
                title: "Section".to_string(),
                color: OptionColor::Default,
            },
            Self::Table => ElementKind::Table(TextTable::new(NEW_TABLE_SIZE.0, NEW_TABLE_SIZE.1)),
            Self::Arrow { route, has_head } => ElementKind::Connector(Connector::new(
                ConnectorEnd::Free(CanvasPoint::new(frame.origin.x, frame.bottom())),
                ConnectorEnd::Free(CanvasPoint::new(frame.right(), frame.origin.y)),
                route,
                has_head,
            )),
            _ => return None,
        };
        Some(WhiteboardElement::new(kind, frame))
    }

    /// Its icon and its name, for the ghost following the pointer and the
    /// menu at the end of an arrow.
    pub(super) fn look(self) -> (&'static str, &'static str) {
        match self {
            Self::Select => ("icons/mouse-pointer-2.svg", "Select"),
            Self::Write(HandTool::Pen) => ("icons/pen.svg", "Pen"),
            Self::Write(HandTool::Highlighter) => ("icons/highlighter.svg", "Highlighter"),
            Self::Write(HandTool::Pencil) => ("icons/pencil-line.svg", "Pencil"),
            Self::Write(HandTool::FineLiner) => ("icons/fine-liner.svg", "Fine liner"),
            Self::Eraser => ("icons/eraser.svg", "Eraser"),
            Self::Lasso => ("icons/lasso.svg", "Lasso"),
            Self::Shape(form) => shape_look(form),
            Self::Arrow { .. } => ARROWS
                .iter()
                .find(|(tool, ..)| *tool == self)
                .map_or(("icons/arrow-straight.svg", "Arrow"), |(_, icon, name)| {
                    (icon, name)
                }),
            Self::Text => ("icons/type.svg", "Text"),
            Self::Section => ("icons/section.svg", "Section"),
            Self::Table => ("icons/table.svg", "Table"),
            Self::Document(DocumentKind::Page) => ("icons/file.svg", "New page"),
            Self::Document(DocumentKind::Database) => ("icons/database.svg", "New database"),
            Self::Document(DocumentKind::Whiteboard) => {
                ("icons/presentation.svg", "New whiteboard")
            }
            Self::Link => ("icons/at-sign.svg", "Link to a document"),
            Self::File => ("icons/paperclip.svg", "File"),
        }
    }
}

/// A list opened above the toolbar or the zoom menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BoardPopover {
    /// Every shape and every arrow.
    Shapes,
    /// The kinds of document, kept open by a click (see [`DocumentsHover`]).
    Documents,
    Files,
    /// The board's scenes (see `whiteboard_scenes`).
    Scenes,
    /// The options of the whiteboards (see `whiteboard_options`).
    Options,
}

/// Where the pointer is around the button of the documents. The list is above
/// the toolbar, outside the button: each says when the pointer is on it.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct DocumentsHover {
    is_on_button: bool,
    is_on_list: bool,
    /// A click on the button just closed the list: it stays closed until the
    /// pointer has left the button.
    is_dismissed: bool,
}

impl DocumentsHover {
    /// The pointer came on the button, or left it.
    fn point_at_button(&mut self, is_on_button: bool) {
        self.is_on_button = is_on_button;
        self.is_dismissed &= is_on_button;
    }

    fn opens_the_list(self) -> bool {
        !self.is_dismissed && (self.is_on_button || self.is_on_list)
    }
}

impl WhiteboardView {
    /// Whether the list of the documents shows: kept open by a click, or
    /// while the pointer is there, unless another list of the toolbar has
    /// the place.
    fn shows_documents(&self) -> bool {
        match self.popover {
            Some(BoardPopover::Documents) => true,
            Some(BoardPopover::Shapes | BoardPopover::Files) => false,
            Some(BoardPopover::Scenes | BoardPopover::Options) | None => {
                self.documents_hover.opens_the_list()
            }
        }
    }

    /// The tool held by a drag from the toolbar, and where it is on screen.
    fn dragged_tool(&self) -> Option<(BoardTool, Point<Pixels>)> {
        match &self.gesture {
            Some(BoardGesture::DragTool {
                tool,
                position,
                is_dragged: true,
                ..
            }) => Some((*tool, *position)),
            _ => None,
        }
    }

    /// Whether `position` is over the toolbar.
    fn is_on_toolbar(&self, position: Point<Pixels>) -> bool {
        self.toolbar_bounds
            .get()
            .is_some_and(|bounds| bounds.contains(&position))
    }
}

impl Editor {
    /// Takes `tool` in hand; what was selected no longer is, except for the
    /// pointer tool.
    pub(super) fn take_board_tool(&mut self, tool: BoardTool, cx: &mut Context<Self>) {
        self.finish_board_text(cx);
        if self.is_read_only() && tool != BoardTool::Select {
            return;
        }
        self.remember_quick_shape(tool);
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        view.tool = tool;
        view.popover = None;
        view.documents_hover = DocumentsHover::default();
        if tool != BoardTool::Select {
            view.selected.clear();
        }
        cx.notify();
    }

    /// The last small tool of the toolbar becomes the shape of `tool`, when
    /// it is one that has no small tool of its own.
    fn remember_quick_shape(&mut self, tool: BoardTool) {
        if let BoardTool::Shape(form) = tool
            && ShapeForm::ALL.contains(&form)
            && !PINNED_SHAPES.contains(&form)
        {
            self.quick_shape = form;
        }
    }

    /// A tool of the toolbar is released: a click takes it in hand (or puts
    /// it back when it already was), a drag drops its element on the board.
    pub(super) fn finish_tool_drag(
        &mut self,
        tool: BoardTool,
        position: Point<Pixels>,
        is_dragged: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        view.popover = None;
        let can_be_dropped = tool.places_an_element() || matches!(tool, BoardTool::Arrow { .. });
        if !is_dragged || !can_be_dropped {
            let is_put_back = view.tool == tool;
            let tool = if is_put_back { BoardTool::Select } else { tool };
            return self.take_board_tool(tool, cx);
        }
        if view.is_on_toolbar(position) || self.pointer_is_on_sidebar(position) {
            return;
        }
        let Some(point) = self
            .pane
            .whiteboard
            .as_ref()
            .and_then(|view| view.canvas_point(position))
        else {
            return;
        };
        self.place_board_tool(tool, tool.drawn_frame(point, point, false), cx);
    }

    /// Places what `tool` makes in `frame`, in one undo step, and takes the
    /// pointer tool back.
    pub(super) fn place_board_tool(
        &mut self,
        tool: BoardTool,
        frame: CanvasRect,
        cx: &mut Context<Self>,
    ) {
        self.remember_quick_shape(tool);
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        view.tool = BoardTool::Select;
        let board = view.id;
        match tool {
            BoardTool::Document(kind) => return self.create_on_board(board, kind, frame, cx),
            BoardTool::Link => {
                view.link_place = Some(frame.origin);
                return self.open_page_palette(PalettePurpose::PlaceBoardLink, None, cx);
            }
            BoardTool::File => return self.choose_board_files(frame.origin, cx),
            _ => {}
        }
        let Some(element) = tool.new_element(frame) else {
            return;
        };
        self.start_whiteboard_undo_step(board);
        let placed = self
            .workspace
            .edit_whiteboard(board, |board| board.add_element(element));
        let Some(placed) = placed else {
            return cx.notify();
        };
        if let Some(view) = &mut self.pane.whiteboard {
            view.selected = vec![placed];
        }
        // A text, a sticky note and a section's title are typed at once; a
        // shape waits for a double-click or Enter, so the arrow keys still
        // move it.
        match tool {
            BoardTool::Text | BoardTool::Shape(ShapeForm::StickyNote) => {
                self.edit_board_text(placed, BoardTextPlace::Element, false, true, cx);
            }
            BoardTool::Section => {
                self.edit_board_text(placed, BoardTextPlace::Element, true, true, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    /// Creates a document of `kind` on the board, in `frame`. A page opens
    /// where the options say, ready for its title; a database shows its content
    /// and, like a whiteboard, gets its title on the board.
    fn create_on_board(
        &mut self,
        board: DocumentId,
        kind: DocumentKind,
        frame: CanvasRect,
        cx: &mut Context<Self>,
    ) {
        self.start_whiteboard_undo_step(board);
        let Some(document) = self
            .workspace
            .create_on_whiteboard(board, kind, "", frame.origin)
        else {
            return cx.notify();
        };
        let Some(element) = self.element_showing(board, document) else {
            return cx.notify();
        };
        if let Some(view) = &mut self.pane.whiteboard {
            view.selected = vec![element];
        }
        let shows_content = match kind {
            DocumentKind::Page => frame.size != DOCUMENT_CARD_SIZE,
            DocumentKind::Database => true,
            DocumentKind::Whiteboard => false,
        };
        if kind == DocumentKind::Database {
            let tags = PropertyType::MultiSelect {
                options: Vec::new(),
            };
            if let Err(error) = self.workspace.add_property(document, "Tags", tags) {
                self.show_notice(error.to_string());
            }
        }
        if shows_content {
            self.workspace
                .show_on_whiteboard(board, element, DocumentDisplay::Content);
            self.workspace
                .edit_whiteboard(board, |board| board.set_frame(element, frame));
        }
        if kind == DocumentKind::Page {
            self.open_page_of_board(document, Some(element), cx);
        } else {
            let title = BoardTextPlace::DocumentTitle(document);
            self.edit_board_text(element, title, true, true, cx);
        }
        cx.notify();
    }

    /// The card of the sub-document `document` on `board`.
    pub(super) fn element_showing(
        &self,
        board: DocumentId,
        document: DocumentId,
    ) -> Option<ElementId> {
        let board = self.workspace.whiteboard(board)?;
        let index = board.card_of(document)?;
        board.elements.get(index).map(|element| element.id)
    }

    /// The document chosen in the palette for the "Link" tool: its card goes
    /// where the tool was clicked.
    pub(super) fn place_board_link(&mut self, document: DocumentId, cx: &mut Context<Self>) {
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        let (board, Some(corner)) = (view.id, view.link_place.take()) else {
            return;
        };
        self.start_whiteboard_undo_step(board);
        let placed = self
            .workspace
            .place_link_on_whiteboard(board, document, corner);
        if let Some(view) = &mut self.pane.whiteboard {
            view.selected = placed.into_iter().collect();
        }
        cx.notify();
    }

    // --- The lists above the toolbar ----------------------------------------------

    /// Opens `popover`, or closes it when it is open.
    pub(super) fn toggle_board_popover(&mut self, popover: BoardPopover, cx: &mut Context<Self>) {
        self.finish_board_text(cx);
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        view.image_address = None;
        view.scene_name = None;
        view.popover = (view.popover != Some(popover)).then_some(popover);
        if view.popover.is_none() && popover == BoardPopover::Documents {
            view.documents_hover = DocumentsHover {
                is_dismissed: true,
                ..DocumentsHover::default()
            };
        }
        cx.notify();
    }

    /// Closes the board's menu and the lists above its toolbar. Returns
    /// `false` when none was open.
    pub(super) fn close_board_popovers(&mut self) -> bool {
        let Some(view) = &mut self.pane.whiteboard else {
            return false;
        };
        view.image_address = None;
        let had_menu = view.menu.take().is_some();
        let had_popover = view.popover.take().is_some();
        had_menu || had_popover
    }

    /// "Image from an address…": the file list becomes the field of the
    /// address.
    fn ask_for_image_address(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.pane.whiteboard {
            view.image_address = Some(TextField::new(""));
        }
        cx.notify();
    }

    // --- Drawing ----------------------------------------------------------------

    /// The toolbar, at the bottom of the board, with the list opened above
    /// it.
    pub(super) fn render_whiteboard_toolbar(
        &self,
        free_left: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(view) = &self.pane.whiteboard else {
            return div().into_any_element();
        };
        let toolbar_bounds = view.toolbar_bounds.clone();
        let files_open = view.popover == Some(BoardPopover::Files);
        let bar = div()
            .id("whiteboard-toolbar")
            .debug_selector(|| "whiteboard-toolbar".to_string())
            .occlude()
            .flex()
            .items_center()
            .gap(px(2.))
            .p(px(4.))
            .rounded(px(12.))
            .bg(theme::palette(cx).surface)
            .border_1()
            .border_color(theme::palette(cx).stroke)
            .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                canvas(
                    move |bounds, _, _| toolbar_bounds.set(Some(bounds)),
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(self.render_tool("whiteboard-select", BoardTool::Select, cx))
            .child(tool_separator(cx))
            .children(self.render_writing_tools(cx))
            .child(self.render_note_tool(cx))
            .child(self.render_quick_shapes(view, cx))
            .child(self.render_tool("whiteboard-text", BoardTool::Text, cx))
            .child(self.render_tool("whiteboard-section", BoardTool::Section, cx))
            .child(self.render_tool("whiteboard-table", BoardTool::Table, cx))
            .child(tool_separator(cx))
            .child(self.render_documents_button(view, cx))
            .child(self.render_tool("whiteboard-link", BoardTool::Link, cx))
            .child(tool_separator(cx))
            .child(self.render_tool_list_button(
                "whiteboard-files",
                "icons/image.svg",
                "Files and images",
                BoardPopover::Files,
                files_open || view.tool == BoardTool::File,
                cx,
            ))
            .child(tool_separator(cx))
            .child(self.render_tablet_mode_button(cx));
        let list = match view.popover {
            Some(BoardPopover::Shapes) => Some(self.render_shape_list(cx)),
            Some(BoardPopover::Files) => Some(self.render_file_list(view, cx)),
            Some(BoardPopover::Documents | BoardPopover::Scenes | BoardPopover::Options) | None => {
                None
            }
        };
        div()
            .absolute()
            .bottom(px(20.))
            .left(px(free_left))
            .right_0()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .children(list)
            .child(bar)
            .into_any_element()
    }

    /// The pen, the pencil, the highlighter and the eraser. None in the tablet mode,
    /// whose own bar has them (see `whiteboard_tablet`).
    fn render_writing_tools(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.board_options.tablet_mode {
            return Vec::new();
        }
        let highlighter = BoardTool::Write(HandTool::Highlighter);
        vec![
            self.render_tool("whiteboard-pen", BoardTool::Write(HandTool::Pen), cx),
            self.render_tool("whiteboard-pencil", BoardTool::Write(HandTool::Pencil), cx),
            self.render_tool("whiteboard-highlighter", highlighter, cx),
            self.render_tool("whiteboard-eraser", BoardTool::Eraser, cx),
            tool_separator(cx).into_any_element(),
        ]
    }

    /// A tool of the toolbar: a click takes it in hand, a drag places it.
    fn render_tool(&self, id: &'static str, tool: BoardTool, cx: &mut Context<Self>) -> AnyElement {
        self.tool_to_press(id, tool, theme::BOARD_TOOL_ICON_SIZE, cx)
            .into_any_element()
    }

    /// The button of `tool`, its icon of `icon_size`, lit while it is in
    /// hand.
    fn tool_to_press(
        &self,
        id: &'static str,
        tool: BoardTool,
        icon_size: f32,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let (icon, _) = tool.look();
        let button = sized_tool_button(id, icon, icon_size, self.is_in_hand(tool), cx);
        self.pressed_for_tool(button, tool, cx)
    }

    /// Whether `tool` is the one a press on the board uses.
    pub(super) fn is_in_hand(&self, tool: BoardTool) -> bool {
        let view = self.pane.whiteboard.as_ref();
        view.is_some_and(|view| view.tool == tool)
    }

    /// The action that takes `tool` from the keyboard, if it has one. An
    /// arrow has it for the route new arrows take.
    pub(super) fn action_taking(&self, tool: BoardTool) -> Option<Box<dyn Action>> {
        Some(match tool {
            BoardTool::Select => Box::new(super::TakePointer),
            BoardTool::Write(HandTool::Pen) => Box::new(super::TakePen),
            BoardTool::Write(HandTool::Pencil) => Box::new(super::TakePencil),
            BoardTool::Write(HandTool::Highlighter) => Box::new(super::TakeHighlighter),
            BoardTool::Eraser => Box::new(super::TakeEraser),
            BoardTool::Shape(ShapeForm::Rectangle) => Box::new(super::TakeRectangle),
            BoardTool::Shape(ShapeForm::Ellipse) => Box::new(super::TakeEllipse),
            BoardTool::Shape(ShapeForm::StickyNote) => Box::new(super::TakeStickyNote),
            BoardTool::Arrow {
                route,
                has_head: true,
            } if route == self.board_options.arrow_route => Box::new(super::TakeArrow),
            BoardTool::Arrow {
                route: ConnectorRoute::Straight,
                has_head: false,
            } => Box::new(super::TakeLine),
            BoardTool::Text => Box::new(super::TakeText),
            BoardTool::Section => Box::new(super::TakeSection),
            BoardTool::Table => Box::new(super::TakeTable),
            _ => return None,
        })
    }

    /// `button`, named after `tool`, which a press on it takes. Its tooltip
    /// also says the key that takes it.
    fn pressed_for_tool(
        &self,
        button: gpui::Stateful<gpui::Div>,
        tool: BoardTool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let (_, name) = tool.look();
        button
            .tooltip(tooltip::with_shortcut(name, self.action_taking(tool)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |editor, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&editor.focus_handle, cx);
                    editor.press_board_tool(tool, event.position, cx);
                }),
            )
    }

    /// The sticky note tool: a small pile of notes, in the colour a new one
    /// takes.
    fn render_note_tool(&self, cx: &mut Context<Self>) -> AnyElement {
        let tool = BoardTool::Shape(ShapeForm::StickyNote);
        let is_in_hand = self.is_in_hand(tool);
        let palette = theme::palette(cx);
        let edge = if is_in_hand {
            palette.accent
        } else {
            palette.board_ink(NEW_NOTE_COLOR)
        };
        let paper = palette.board_note(NEW_NOTE_COLOR);
        let shift = theme::BOARD_NOTE_TOOL_SHIFT;
        let note = |distance: f32| {
            div()
                .absolute()
                .left(px(distance))
                .top(px(shift - distance))
                .size(px(theme::BOARD_NOTE_TOOL_SIDE))
                .rounded(px(theme::BOARD_NOTE_RADIUS))
                .border_1()
                .border_color(edge)
                .bg(paper)
        };
        let pile = div()
            .relative()
            .flex_none()
            .size(px(theme::BOARD_NOTE_TOOL_SIDE + shift))
            .child(note(shift))
            .child(note(0.));
        let button = tool_box("whiteboard-sticky-note", is_in_hand, cx)
            .w(px(theme::BOARD_NOTE_TOOL_WIDTH))
            .child(pile);
        self.pressed_for_tool(button, tool, cx).into_any_element()
    }

    /// The small tools of the shapes and arrows used most, two by two, and
    /// the button that lists them all.
    fn render_quick_shapes(&self, view: &WhiteboardView, cx: &mut Context<Self>) -> AnyElement {
        // The arrow in hand, taken from the list or not, shows here.
        let arrow = match view.tool {
            BoardTool::Arrow { .. } => view.tool,
            _ => BoardTool::Arrow {
                route: self.board_options.arrow_route,
                has_head: true,
            },
        };
        let column = |top: AnyElement, bottom: AnyElement| {
            div().flex().flex_col().flex_none().child(top).child(bottom)
        };
        let square = BoardTool::Shape(ShapeForm::Rectangle);
        let circle = BoardTool::Shape(ShapeForm::Ellipse);
        let last_taken = BoardTool::Shape(self.quick_shape);
        div()
            .flex()
            .flex_none()
            .items_center()
            .child(column(
                self.render_small_tool("whiteboard-quick-square", square, cx),
                self.render_small_tool("whiteboard-quick-circle", circle, cx),
            ))
            .child(column(
                self.render_small_tool("whiteboard-quick-arrow", arrow, cx),
                self.render_small_tool("whiteboard-quick-shape", last_taken, cx),
            ))
            .child(self.render_all_shapes_button(view, cx))
            .into_any_element()
    }

    /// A tool as [`render_tool`](Self::render_tool), half as high: two of
    /// them fit in the height of the toolbar.
    fn render_small_tool(
        &self,
        id: &'static str,
        tool: BoardTool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.tool_to_press(id, tool, theme::BOARD_SMALL_TOOL_ICON_SIZE, cx)
            .w(px(theme::BOARD_SMALL_TOOL_WIDTH))
            .h(px(theme::BOARD_SMALL_TOOL_HEIGHT))
            .rounded(px(5.))
            .into_any_element()
    }

    /// The narrow button that lists every shape and every arrow.
    fn render_all_shapes_button(
        &self,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_open = view.popover == Some(BoardPopover::Shapes);
        list_button("whiteboard-shapes", is_open, cx)
            .tooltip(tooltip::plain("All shapes and arrows"))
            .on_click(cx.listener(|editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.toggle_board_popover(BoardPopover::Shapes, cx);
            }))
            .into_any_element()
    }

    /// The button of the documents, with their list right above it. It shows
    /// the kind in hand.
    fn render_documents_button(&self, view: &WhiteboardView, cx: &mut Context<Self>) -> AnyElement {
        let is_open = view.shows_documents();
        let kind_in_hand = matches!(view.tool, BoardTool::Document(_)).then_some(view.tool);
        let (icon, _) = kind_in_hand
            .unwrap_or(BoardTool::Document(DocumentKind::Page))
            .look();
        let button = with_list_arrow(
            tool_button(
                "whiteboard-documents",
                icon,
                is_open || kind_in_hand.is_some(),
                cx,
            ),
            cx,
        )
        .on_hover(cx.listener(|editor, &hovered: &bool, _, cx| {
            editor.hover_documents(|hover| hover.point_at_button(hovered), cx);
        }))
        .on_click(cx.listener(|editor, _, window, cx| {
            window.focus(&editor.focus_handle, cx);
            editor.toggle_board_popover(BoardPopover::Documents, cx);
        }));
        div()
            .relative()
            .flex_none()
            .child(button)
            .children(is_open.then(|| self.render_document_list(cx)))
            .into_any_element()
    }

    /// Notes where the pointer is around the documents. A gesture going over
    /// them opens nothing.
    fn hover_documents(
        &mut self,
        change: impl FnOnce(&mut DocumentsHover),
        cx: &mut Context<Self>,
    ) {
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        if view.gesture.is_some() {
            view.documents_hover = DocumentsHover::default();
        } else {
            change(&mut view.documents_hover);
        }
        cx.notify();
    }

    /// The three kinds of document, one per line.
    fn render_document_list(&self, cx: &mut Context<Self>) -> AnyElement {
        const LINES: [(&str, DocumentKind); 3] = [
            ("whiteboard-new-page", DocumentKind::Page),
            ("whiteboard-new-database", DocumentKind::Database),
            ("whiteboard-new-whiteboard", DocumentKind::Whiteboard),
        ];
        let mut list = tool_panel("whiteboard-document-list", cx)
            .flex_col()
            .items_stretch();
        for (id, kind) in LINES {
            let tool = BoardTool::Document(kind);
            let (icon, name) = tool.look();
            let line = tool_line(id, icon, name, cx)
                .when(self.is_in_hand(tool), |line| {
                    line.bg(theme::palette(cx).hover)
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |editor, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        window.focus(&editor.focus_handle, cx);
                        editor.press_board_tool(tool, event.position, cx);
                    }),
                );
            list = list.child(line);
        }
        div()
            .id("whiteboard-document-list-box")
            .occlude()
            .absolute()
            .bottom_full()
            .left(px(-theme::BOARD_DOCUMENT_LIST_SHIFT))
            // From the button to the list, the pointer stays on this box: it
            // covers the padding of the toolbar and the gap above it.
            .pb(px(theme::BOARD_TOOL_LIST_GAP))
            .on_hover(cx.listener(|editor, &hovered: &bool, _, cx| {
                editor.hover_documents(|hover| hover.is_on_list = hovered, cx);
            }))
            .child(list)
            .into_any_element()
    }

    /// A button of the toolbar that opens a list above it.
    fn render_tool_list_button(
        &self,
        id: &'static str,
        icon: &'static str,
        name: &'static str,
        popover: BoardPopover,
        is_lit: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        with_list_arrow(tool_button(id, icon, is_lit, cx), cx)
            .tooltip(tooltip::plain(name))
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.toggle_board_popover(popover, cx);
            }))
            .into_any_element()
    }

    /// Every shape in one row, every arrow in another under it.
    fn render_shape_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut shapes = tool_row();
        for (index, form) in ShapeForm::ALL.into_iter().enumerate() {
            const IDS: [&str; 7] = [
                "whiteboard-shape-0",
                "whiteboard-shape-1",
                "whiteboard-shape-2",
                "whiteboard-shape-3",
                "whiteboard-shape-4",
                "whiteboard-shape-5",
                "whiteboard-shape-6",
            ];
            shapes = shapes.child(self.render_tool(IDS[index], BoardTool::Shape(form), cx));
        }
        tool_list("whiteboard-shape-list", cx)
            .flex_col()
            .items_start()
            .child(shapes)
            .child(self.render_arrow_row(cx))
            .into_any_element()
    }

    /// The arrows, the line and "Auto snap", in one row.
    fn render_arrow_row(&self, cx: &mut Context<Self>) -> AnyElement {
        const IDS: [&str; 4] = [
            "whiteboard-arrow-curved",
            "whiteboard-arrow-elbow",
            "whiteboard-arrow-straight",
            "whiteboard-arrow-line",
        ];
        let mut list = tool_row();
        for (id, (tool, ..)) in IDS.into_iter().zip(ARROWS) {
            list = list.child(self.render_tool(id, tool, cx));
        }
        list.child(tool_separator(cx))
            .child(self.render_arrow_snap_button(cx))
            .into_any_element()
    }

    /// "Auto snap", lit while it is on.
    pub(super) fn render_arrow_snap_button(&self, cx: &mut Context<Self>) -> AnyElement {
        tool_button(
            "whiteboard-auto-snap",
            "icons/magnet.svg",
            self.board_options.arrows_snap,
            cx,
        )
        .tooltip(tooltip::plain(if self.board_options.arrows_snap {
            "Auto snap: on"
        } else {
            "Auto snap: off"
        }))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|editor, _, _, cx| editor.toggle_arrow_snap(cx)))
        .into_any_element()
    }

    /// Where a file comes from, or the field of an image's address.
    fn render_file_list(&self, view: &WhiteboardView, cx: &mut Context<Self>) -> AnyElement {
        let list = tool_list("whiteboard-file-list", cx);
        if let Some(address) = &view.image_address {
            let field = div()
                .debug_selector(|| "whiteboard-image-address".to_string())
                .w(px(320.))
                .h(px(theme::BOARD_TOOL_SIZE))
                .px(px(10.))
                .flex()
                .items_center()
                .text_size(px(14.));
            return list
                .child(address.render_in_line(field, "Paste the image's address, then Enter", cx))
                .into_any_element();
        }
        let choose = tool_line(
            "whiteboard-choose-file",
            "icons/paperclip.svg",
            "Choose a file…",
            cx,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|editor, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                editor.press_board_tool(BoardTool::File, event.position, cx);
            }),
        );
        let from_address = tool_line(
            "whiteboard-image-from-address",
            "icons/globe.svg",
            "Image from an address…",
            cx,
        )
        .on_click(cx.listener(|editor, _, window, cx| {
            window.focus(&editor.focus_handle, cx);
            editor.ask_for_image_address(cx);
        }));
        list.flex_col()
            .items_stretch()
            .child(choose)
            .child(from_address)
            .into_any_element()
    }

    /// What the tool in hand (or dragged from the toolbar) would place,
    /// faded, where the pointer is.
    pub(super) fn render_tool_ghost(
        &self,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (tool, position) = match view.dragged_tool() {
            Some(dragged) => dragged,
            None if view.gesture.is_none() && view.tool.places_an_element() => {
                (view.tool, view.pointer?)
            }
            None => return None,
        };
        if view.is_on_toolbar(position) {
            return None;
        }
        let point = view.canvas_point(position)?;
        let frame = tool.drawn_frame(point, point, false);
        let corner = view.camera.to_view(frame.origin);
        let zoom = view.camera.zoom;
        let ghost = div()
            .debug_selector(|| "whiteboard-tool-ghost".to_string())
            .absolute()
            .left(corner.x)
            .top(corner.y)
            .w(px(frame.size.width * zoom))
            .h(px(frame.size.height * zoom))
            .opacity(0.55);
        if let Some(element) = tool.new_element(frame) {
            let drawn = self.render_ghost_element(&element, view, cx);
            return Some(ghost.child(drawn).into_any_element());
        }
        let (icon, name) = tool.look();
        let text_size = theme::WHITEBOARD_CARD_TEXT_SIZE * zoom;
        Some(
            ghost
                .flex()
                .items_center()
                .gap(px(8. * zoom))
                .px(px(theme::WHITEBOARD_CARD_PADDING * zoom))
                .rounded(px(theme::WHITEBOARD_CARD_RADIUS * zoom))
                .bg(theme::palette(cx).surface)
                .border_1()
                .border_color(theme::palette(cx).accent)
                .text_size(px(text_size))
                .child(
                    svg()
                        .path(icon)
                        .size(px(text_size))
                        .text_color(theme::palette(cx).text_muted),
                )
                .child(name)
                .into_any_element(),
        )
    }
}

/// A square button of the toolbar.
pub(super) fn tool_button(
    id: &'static str,
    icon: &'static str,
    is_lit: bool,
    cx: &gpui::App,
) -> gpui::Stateful<gpui::Div> {
    sized_tool_button(id, icon, theme::BOARD_TOOL_ICON_SIZE, is_lit, cx)
}

/// A button of the toolbar, its icon of `icon_size`.
fn sized_tool_button(
    id: &'static str,
    icon: &'static str,
    icon_size: f32,
    is_lit: bool,
    cx: &gpui::App,
) -> gpui::Stateful<gpui::Div> {
    let palette = theme::palette(cx);
    let icon_color = if is_lit { palette.accent } else { palette.text };
    tool_box(id, is_lit, cx).child(svg().path(icon).size(px(icon_size)).text_color(icon_color))
}

/// A button of the toolbar, before what is drawn on it.
pub(super) fn tool_box(
    id: &'static str,
    is_lit: bool,
    cx: &gpui::App,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .flex_none()
        .size(px(theme::BOARD_TOOL_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .cursor(CursorStyle::PointingHand)
        .hover(|style| style.bg(theme::palette(cx).hover))
        .when(is_lit, |button| button.bg(theme::palette(cx).hover))
}

/// The narrow button beside some tools, opening the list of all of them.
fn list_button(id: &'static str, is_lit: bool, cx: &gpui::App) -> gpui::Stateful<gpui::Div> {
    let palette = theme::palette(cx);
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .flex_none()
        .w(px(theme::BOARD_LIST_BUTTON_WIDTH))
        .h(px(theme::BOARD_TOOL_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .cursor(CursorStyle::PointingHand)
        .hover(|style| style.bg(theme::palette(cx).hover))
        .when(is_lit, |button| button.bg(palette.hover))
        .child(
            svg()
                .path("icons/chevron-up.svg")
                .size(px(10.))
                .text_color(if is_lit {
                    palette.accent
                } else {
                    palette.text_muted
                }),
        )
}

/// `button`, made wider for the small arrow saying that it opens a list.
fn with_list_arrow(button: gpui::Stateful<gpui::Div>, cx: &gpui::App) -> gpui::Stateful<gpui::Div> {
    button
        .w(px(theme::BOARD_TOOL_SIZE + 10.))
        .gap(px(2.))
        .child(
            svg()
                .path("icons/chevron-up.svg")
                .size(px(10.))
                .text_color(theme::palette(cx).text_muted),
        )
}

/// A line of a list above the toolbar: an icon and a name.
fn tool_line(
    id: &'static str,
    icon: &'static str,
    name: &'static str,
    cx: &gpui::App,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .h(px(theme::BOARD_TOOL_SIZE))
        .px(px(10.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(8.))
        .text_size(px(14.))
        .whitespace_nowrap()
        .cursor(CursorStyle::PointingHand)
        .hover(|style| style.bg(theme::palette(cx).hover))
        .child(
            svg()
                .path(icon)
                .size(px(16.))
                .text_color(theme::palette(cx).text),
        )
        .child(name)
}

/// A row of tools, in a list above the toolbar.
fn tool_row() -> gpui::Div {
    div().flex().items_center().gap(px(2.))
}

/// The thin line between two groups of tools.
fn tool_separator(cx: &gpui::App) -> impl IntoElement {
    div()
        .flex_none()
        .w(px(1.))
        .h(px(20.))
        .mx(px(4.))
        .bg(theme::palette(cx).stroke)
}

/// The panel of a list above the toolbar.
fn tool_list(id: &'static str, cx: &gpui::App) -> gpui::Stateful<gpui::Div> {
    tool_panel(id, cx).occlude()
}

/// The look of such a list, for one inside a box that follows the pointer:
/// it must not hide the pointer from this box.
fn tool_panel(id: &'static str, cx: &gpui::App) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .flex()
        .items_center()
        .gap(px(2.))
        .p(px(4.))
        .rounded(px(12.))
        .bg(theme::palette(cx).surface)
        .border_1()
        .border_color(theme::palette(cx).stroke)
        .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_centres_the_usual_size_on_the_dots() {
        let click = CanvasPoint::new(101., 103.);
        let frame = BoardTool::Shape(ShapeForm::Rectangle).drawn_frame(click, click, false);
        assert_eq!(frame.size, SHAPE_SIZE);
        assert_eq!(frame.origin, CanvasPoint::new(36., 36.));
    }

    #[test]
    fn a_drag_draws_the_size() {
        let start = CanvasPoint::new(0., 0.);
        let end = CanvasPoint::new(-181., 92.);
        let frame = BoardTool::Section.drawn_frame(start, end, false);
        assert_eq!(frame.origin, CanvasPoint::new(-180., 0.));
        assert_eq!(frame.size, CanvasSize::new(180., 90.));
    }

    #[test]
    fn a_card_keeps_its_size_unless_a_page_is_drawn_tall() {
        let start = CanvasPoint::default();
        let page = BoardTool::Document(DocumentKind::Page);
        let flat = page.drawn_frame(start, CanvasPoint::new(360., 72.), false);
        assert_eq!(flat.size, DOCUMENT_CARD_SIZE);
        let tall = page.drawn_frame(start, CanvasPoint::new(360., 360.), false);
        assert_eq!(tall.size, CanvasSize::new(360., 360.));
        let link = BoardTool::Link.drawn_frame(start, CanvasPoint::new(360., 360.), false);
        assert_eq!(link.size, DOCUMENT_CARD_SIZE);
    }
}
