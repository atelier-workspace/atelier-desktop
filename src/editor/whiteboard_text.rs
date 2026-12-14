//! Texts on a whiteboard (ADR 0067): inside the shapes and the tables'
//! cells, free on the board, on a section or along an arrow.
//!
//! - A text is laid out here ([`LaidOutText`]), the same way whether it is
//!   read or typed: wrapped at the width of its box, following the zoom,
//!   centred in a shape and from the top left elsewhere. Nothing moves when
//!   typing starts.
//! - A double-click on an element (or Enter while it is selected) types in
//!   its text ([`BoardTextEditing`]). The typed text lives in a field, like
//!   a database cell: it is written on the board, as one undo step, when the
//!   field is left (Escape, a press elsewhere).
//! - Enter goes to the next line in a shape and in a free text. It ends a
//!   section's title, a label and a document's title; in a table, it goes
//!   to the cell below, and Tab to the next one.
//! - A free text grows downwards with what is typed, and goes away when it
//!   is left empty.

use std::{cell::RefCell, ops::Range, rc::Rc};

use atelier_core::{
    BlockFont, BlockKind, CanvasRect, CanvasSize, DocumentId, DocumentKind, ElementId, ElementKind,
    OptionColor, TABLE_CELL_SIZE, WhiteboardElement,
};
use gpui::{
    AnyElement, App, Bounds, Context, FontWeight, Hsla, Pixels, Point, SharedString, TextAlign,
    TextRun, Window, WindowTextSystem, WrappedLine, canvas, fill, font, point, prelude::*, px,
    size,
};

use super::Editor;
use super::text_field::TextField;
use crate::theme;

/// How a text of the board is drawn. Sizes are in pixels: the zoom is
/// already applied.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct BoardTextStyle {
    pub(super) font_size: f32,
    pub(super) color: Hsla,
    pub(super) weight: FontWeight,
    /// Centred both ways (in a shape), or from the top left.
    pub(super) is_centred: bool,
    /// The font chosen for the text.
    pub(super) font: BlockFont,
}

/// One row of a laid out text: a line, or a piece of a line too long for
/// the box.
#[derive(Clone, Debug, PartialEq)]
struct TextRow {
    /// Its bytes in the whole text.
    range: Range<usize>,
    /// Which line it belongs to, in [`LaidOutText::lines`].
    line: usize,
    /// Where it starts in its line, before wrapping.
    start_x: Pixels,
    /// How far it is moved right, to be centred.
    shift: Pixels,
}

/// A text placed in its box on screen: what is drawn, and what turns a
/// press into a place in the text and back.
pub(super) struct LaidOutText {
    /// The lines of the text, each with the byte it starts at.
    lines: Vec<(usize, WrappedLine)>,
    rows: Vec<TextRow>,
    bounds: Bounds<Pixels>,
    /// The top of the first row: below the box's top for a text centred in
    /// a taller box.
    top: Pixels,
    line_height: Pixels,
    is_centred: bool,
}

impl LaidOutText {
    /// Lays `text` out in `bounds`.
    pub(super) fn new(
        text: &str,
        bounds: Bounds<Pixels>,
        style: &BoardTextStyle,
        text_system: &WindowTextSystem,
    ) -> Self {
        let mut text_font = font(theme::block_font_family(BlockKind::Paragraph, style.font));
        text_font.weight = style.weight;
        let run = TextRun {
            len: text.len(),
            font: text_font,
            color: style.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let width = bounds.size.width.max(px(1.));
        let shaped = text_system
            .shape_text(
                SharedString::from(text.to_string()),
                px(style.font_size),
                &[run],
                Some(width),
                None,
            )
            .unwrap_or_default();
        let line_height = px(style.font_size * theme::BOARD_LINE_HEIGHT);
        let mut lines = Vec::new();
        let mut rows = Vec::new();
        let mut line_start = 0;
        for line in shaped {
            let line_index = lines.len();
            let layout = &line.unwrapped_layout;
            let cuts = line.wrap_boundaries().iter().filter_map(|boundary| {
                let glyph = layout
                    .runs
                    .get(boundary.run_ix)?
                    .glyphs
                    .get(boundary.glyph_ix)?;
                Some((glyph.index, glyph.position.x))
            });
            let mut row_start = (0, px(0.));
            for (end, end_x) in cuts.chain([(line.len(), layout.width)]) {
                let (start, start_x) = row_start;
                let shift = if style.is_centred {
                    (width - (end_x - start_x)) / 2.
                } else {
                    px(0.)
                };
                rows.push(TextRow {
                    range: line_start + start..line_start + end,
                    line: line_index,
                    start_x,
                    shift,
                });
                row_start = (end, end_x);
            }
            let next_line_start = line_start + line.len() + 1;
            lines.push((line_start, line));
            line_start = next_line_start;
        }
        let height = line_height * rows.len() as f32;
        // A text taller than its box starts at its top: its beginning is
        // what stays readable.
        let free_height = (bounds.size.height - height).max(px(0.));
        let top = if style.is_centred {
            bounds.top() + free_height / 2.
        } else {
            bounds.top()
        };
        Self {
            lines,
            rows,
            bounds,
            top,
            line_height,
            is_centred: style.is_centred,
        }
    }

    /// How tall the text is, in pixels.
    pub(super) fn height(&self) -> Pixels {
        self.line_height * self.rows.len() as f32
    }

    /// The row the place `offset` is on.
    fn row_of(&self, offset: usize) -> usize {
        // The end of a wrapped row is the start of the next: the place is
        // shown there, where the next letter goes.
        self.rows
            .iter()
            .rposition(|row| row.range.start <= offset)
            .unwrap_or(0)
    }

    /// Where `offset` is on the row `row_index`, from the window's left.
    fn x_on_row(&self, row_index: usize, offset: usize) -> Pixels {
        let Some(row) = self.rows.get(row_index) else {
            return self.bounds.left();
        };
        let Some((line_start, line)) = self.lines.get(row.line) else {
            return self.bounds.left();
        };
        let x = if offset >= line_start + line.len() {
            line.unwrapped_layout.width
        } else {
            line.unwrapped_layout
                .x_for_index(offset.saturating_sub(*line_start))
        };
        self.bounds.left() + row.shift + x - row.start_x
    }

    /// The top of the cursor at `offset`, on screen.
    pub(super) fn caret_place(&self, offset: usize) -> Point<Pixels> {
        let row = self.row_of(offset);
        point(
            self.x_on_row(row, offset),
            self.top + self.line_height * row as f32,
        )
    }

    /// The place in the text nearest to `position`.
    pub(super) fn offset_at(&self, position: Point<Pixels>) -> usize {
        let row_index = ((position.y - self.top) / self.line_height).max(0.) as usize;
        self.offset_on_row(row_index.min(self.rows.len().saturating_sub(1)), position.x)
    }

    fn offset_on_row(&self, row_index: usize, x: Pixels) -> usize {
        let Some(row) = self.rows.get(row_index) else {
            return 0;
        };
        let Some((line_start, line)) = self.lines.get(row.line) else {
            return 0;
        };
        let in_line = x - self.bounds.left() - row.shift + row.start_x;
        let nearest = line_start + line.unwrapped_layout.closest_index_for_x(in_line);
        nearest.clamp(row.range.start, row.range.end)
    }

    /// The place above (or below) `offset`; the start or the end of the
    /// text from its first or last row.
    pub(super) fn offset_beside(&self, offset: usize, below: bool) -> usize {
        let row = self.row_of(offset);
        let x = self.x_on_row(row, offset);
        match (below, row) {
            (false, 0) => 0,
            (false, _) => self.offset_on_row(row - 1, x),
            (true, _) if row + 1 >= self.rows.len() => {
                self.rows.last().map_or(0, |row| row.range.end)
            }
            (true, _) => self.offset_on_row(row + 1, x),
        }
    }

    /// Draws the selected part of the text's background.
    fn paint_selection(&self, selection: &Range<usize>, color: Hsla, window: &mut Window) {
        for (row_index, row) in self.rows.iter().enumerate() {
            let start = selection.start.max(row.range.start);
            let end = selection.end.min(row.range.end);
            // A selected empty line shows as a thin strip.
            let holds_the_break = selection.start <= row.range.end
                && selection.end > row.range.end
                && row.range.is_empty();
            if start >= end && !holds_the_break {
                continue;
            }
            let left = self.x_on_row(row_index, start);
            let right = self.x_on_row(row_index, end).max(left + px(4.));
            let top = self.top + self.line_height * row_index as f32;
            window.paint_quad(fill(
                Bounds::new(point(left, top), size(right - left, self.line_height)),
                color,
            ));
        }
    }

    /// Draws the text.
    fn paint(&self, window: &mut Window, cx: &mut App) {
        let align = if self.is_centred {
            TextAlign::Center
        } else {
            TextAlign::Left
        };
        let mut top = self.top;
        for (_, line) in &self.lines {
            line.paint(
                point(self.bounds.left(), top),
                self.line_height,
                align,
                Some(self.bounds),
                window,
                cx,
            )
            .ok();
            top += self.line_height * (line.wrap_boundaries().len() + 1) as f32;
        }
    }
}

/// Where the laid out text being typed is kept, for the mouse and the
/// arrow keys.
pub(super) type LayoutSlot = Rc<RefCell<Option<LaidOutText>>>;

/// The cursor and the selection drawn over a text being typed.
#[derive(Clone)]
pub(super) struct TypedTextLook {
    selection: Range<usize>,
    caret: usize,
    layout: LayoutSlot,
}

/// Draws `text` in the whole of its parent, with the cursor and the
/// selection of `typed` when it is being typed.
pub(super) fn board_text(
    text: String,
    style: BoardTextStyle,
    typed: Option<TypedTextLook>,
) -> AnyElement {
    canvas(
        {
            let style = style.clone();
            move |bounds, window, _| LaidOutText::new(&text, bounds, &style, window.text_system())
        },
        move |_, layout, window, cx| {
            if let Some(typed) = &typed {
                let selection_color = theme::palette(cx).selection;
                layout.paint_selection(&typed.selection, selection_color, window);
            }
            layout.paint(window, cx);
            if let Some(typed) = typed {
                let place = layout.caret_place(typed.caret);
                window.paint_quad(fill(
                    Bounds::new(place, size(px(1.5), layout.line_height)),
                    style.color,
                ));
                typed.layout.replace(Some(layout));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

/// Which text of an element is typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BoardTextPlace {
    /// Its own: a shape's text, a free text, a section's title, an arrow's
    /// label.
    Element,
    /// A cell of a table.
    Cell { row: usize, column: usize },
    /// The title of the document it shows (a database or a whiteboard just
    /// placed).
    DocumentTitle(DocumentId),
}

/// A text of the board being typed.
pub(super) struct BoardTextEditing {
    pub(super) element: ElementId,
    pub(super) place: BoardTextPlace,
    pub(super) field: TextField,
    /// Whether the element was just placed: its text belongs to the same
    /// undo step, and a free text left empty never was.
    is_new: bool,
    layout: LayoutSlot,
}

impl std::fmt::Debug for BoardTextEditing {
    /// The laid out text holds the window's glyphs: it isn't written.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BoardTextEditing")
            .field("element", &self.element)
            .field("place", &self.place)
            .field("field", &self.field)
            .finish_non_exhaustive()
    }
}

impl BoardTextEditing {
    /// What the drawing shows over the typed text.
    pub(super) fn look(&self) -> TypedTextLook {
        TypedTextLook {
            selection: self.field.selected_range(),
            caret: self.field.caret(),
            layout: self.layout.clone(),
        }
    }

    /// The place of the typed text under `position`, if it is in its box.
    pub(super) fn offset_under(&self, position: Point<Pixels>) -> Option<usize> {
        let layout = self.layout.borrow();
        let layout = layout.as_ref()?;
        layout
            .bounds
            .contains(&position)
            .then(|| layout.offset_at(position))
    }

    /// The place of the typed text nearest to `position`.
    pub(super) fn offset_near(&self, position: Point<Pixels>) -> Option<usize> {
        Some(self.layout.borrow().as_ref()?.offset_at(position))
    }
}

/// How tall a free text is once wrapped at `width`, in canvas units.
pub(super) fn text_height(
    text: &str,
    font: BlockFont,
    font_size: f32,
    width: f32,
    cx: &App,
) -> f32 {
    let style = BoardTextStyle {
        font_size,
        color: gpui::black(),
        weight: FontWeight::NORMAL,
        is_centred: false,
        font,
    };
    let bounds = Bounds::new(Point::default(), size(px(width), px(0.)));
    let text_system = WindowTextSystem::new(cx.text_system().clone());
    f32::from(LaidOutText::new(text, bounds, &style, &text_system).height())
}

/// How tall the free text `element` is at its width; `None` for any other
/// element.
pub(super) fn free_text_height(element: &WhiteboardElement, cx: &App) -> Option<f32> {
    let ElementKind::Text(text) = &element.kind else {
        return None;
    };
    Some(text_height(
        &text.text,
        text.font,
        text.size.in_canvas_units(),
        element.frame.size.width,
        cx,
    ))
}

/// The colour of a text written in `color` on the board's background.
pub(super) fn text_color(color: OptionColor, cx: &App) -> Hsla {
    theme::palette(cx).board_ink(color)
}

/// The text `place` of `element`, `None` if it has none there.
fn written_text(element: &WhiteboardElement, place: BoardTextPlace) -> Option<String> {
    match place {
        BoardTextPlace::Element => element.text().map(str::to_string),
        BoardTextPlace::Cell { row, column } => match &element.kind {
            ElementKind::Table(table) => table.cell(row, column).map(str::to_string),
            _ => None,
        },
        BoardTextPlace::DocumentTitle(_) => None,
    }
}

impl Editor {
    /// The same, to type in it.
    pub(super) fn board_text_field_mut(&mut self) -> Option<&mut TextField> {
        let view = self.pane.whiteboard.as_mut()?;
        view.text_editing.as_mut().map(|editing| &mut editing.field)
    }

    /// Starts typing in a text of `element`, the cursor at its end (or its
    /// whole text selected when `selects_all`). Does nothing for an element
    /// without text, or in a read-only workspace. `is_new` says the element
    /// was just placed.
    pub(super) fn edit_board_text(
        &mut self,
        element: ElementId,
        place: BoardTextPlace,
        selects_all: bool,
        is_new: bool,
        cx: &mut Context<Self>,
    ) {
        self.finish_board_text(cx);
        if self.is_read_only() {
            return;
        }
        let Some(view) = &self.pane.whiteboard else {
            return;
        };
        let Some(written) = self
            .workspace
            .whiteboard(view.id)
            .and_then(|board| board.element(element))
            .and_then(|element| match place {
                BoardTextPlace::DocumentTitle(document) => {
                    self.workspace.info(document).map(|info| info.title.clone())
                }
                _ => written_text(element, place),
            })
        else {
            return;
        };
        let field = if selects_all {
            TextField::all_selected(written)
        } else {
            TextField::new(written)
        };
        // A title stays on one line.
        let field = match place {
            BoardTextPlace::DocumentTitle(_) => field,
            _ => field.of_several_lines(),
        };
        if let Some(view) = &mut self.pane.whiteboard {
            view.selected = vec![element];
            view.text_editing = Some(BoardTextEditing {
                element,
                place,
                field,
                is_new,
                layout: LayoutSlot::default(),
            });
        }
        cx.notify();
    }

    /// Leaves the text being typed: writes it on the board if it changed.
    /// A free text left empty goes away. Returns `false` when none was.
    pub(super) fn finish_board_text(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(view) = &mut self.pane.whiteboard else {
            return false;
        };
        let Some(editing) = view.text_editing.take() else {
            return false;
        };
        view.set_preview(None);
        let board = view.id;
        let typed = editing.field.text().to_string();
        cx.notify();
        let Some(element) = self
            .workspace
            .whiteboard(board)
            .and_then(|board| board.element(editing.element))
            .cloned()
        else {
            return true;
        };
        if let BoardTextPlace::DocumentTitle(document) = editing.place {
            self.rename_shown_document(board, document, typed.trim(), editing.is_new);
            return true;
        }
        let is_free_text = matches!(element.kind, ElementKind::Text(_));
        if is_free_text && typed.trim().is_empty() {
            if !editing.is_new {
                self.start_whiteboard_undo_step(board);
            }
            self.workspace
                .remove_from_whiteboard(board, &[editing.element]);
            if let Some(view) = &mut self.pane.whiteboard {
                view.selected
                    .retain(|&selected| selected != editing.element);
            }
            return true;
        }
        if written_text(&element, editing.place).as_deref() == Some(typed.as_str()) {
            return true;
        }
        if !editing.is_new {
            self.start_whiteboard_undo_step(board);
        }
        let new_height = self.fitting_height(&element, editing.place, &typed, cx);
        self.workspace.edit_whiteboard(board, |board| {
            match editing.place {
                BoardTextPlace::Cell { row, column } => {
                    board.change_table(editing.element, |table| table.set_cell(row, column, &typed))
                }
                _ => board.change_element(editing.element, |element| element.set_text(&typed)),
            };
            if let Some(height) = new_height {
                let frame = CanvasRect::new(
                    element.frame.origin,
                    CanvasSize::new(element.frame.size.width, height),
                );
                board.set_frame(editing.element, frame);
            }
        });
        true
    }

    /// Before a frame: the element whose text is typed is drawn as tall as
    /// what is typed needs. The board itself changes when the typing ends.
    pub(super) fn fit_typed_board_text(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.pane.whiteboard else {
            return;
        };
        let Some(editing) = &view.text_editing else {
            return;
        };
        let Some(board) = self.workspace.whiteboard(view.id) else {
            return;
        };
        let Some(element) = board.element(editing.element) else {
            return;
        };
        let typed = editing.field.text();
        let height = self
            .fitting_height(element, editing.place, typed, cx)
            .unwrap_or(element.frame.size.height);
        let drawn = view.preview().unwrap_or(board);
        let is_drawn_so = drawn
            .element(element.id)
            .is_some_and(|drawn| drawn.frame.size.height == height);
        if is_drawn_so {
            return;
        }
        let mut fitted = board.clone();
        let frame = CanvasRect::new(
            element.frame.origin,
            CanvasSize::new(element.frame.size.width, height),
        );
        fitted.set_frame(element.id, frame);
        if let Some(view) = &mut self.pane.whiteboard {
            view.set_preview(Some(Rc::new(fitted)));
        }
    }

    /// The height `element` takes to show `typed` whole: a free text has
    /// exactly its text's, a table grows when a cell needs it. `None`
    /// leaves it as it is.
    fn fitting_height(
        &self,
        element: &WhiteboardElement,
        place: BoardTextPlace,
        typed: &str,
        cx: &App,
    ) -> Option<f32> {
        let frame = element.frame;
        match (&element.kind, place) {
            (ElementKind::Text(text), _) => Some(text_height(
                typed,
                text.font,
                text.size.in_canvas_units(),
                frame.size.width,
                cx,
            )),
            (ElementKind::Table(table), BoardTextPlace::Cell { .. }) => {
                let cell_width = frame.size.width / table.column_count().max(1) as f32;
                let needed = text_height(
                    typed,
                    BlockFont::Sans,
                    theme::BOARD_CELL_TEXT_SIZE,
                    cell_width - 2. * theme::BOARD_CELL_PADDING,
                    cx,
                ) + 2. * theme::BOARD_CELL_PADDING;
                let row_height = frame.size.height / table.row_count().max(1) as f32;
                (needed > row_height).then(|| needed * table.row_count() as f32)
            }
            _ => None,
        }
    }

    /// Gives `document`, shown on `board`, the title typed on its card.
    fn rename_shown_document(
        &mut self,
        board: DocumentId,
        document: DocumentId,
        new_title: &str,
        is_new: bool,
    ) {
        let Some(info) = self.workspace.info(document) else {
            return;
        };
        if info.title == new_title {
            return;
        }
        let kind = info.kind;
        if !is_new {
            self.start_whiteboard_undo_step(board);
        }
        if kind == DocumentKind::Whiteboard {
            self.workspace.rename_whiteboard(document, new_title);
        } else {
            self.workspace.edit_page(document, |page| {
                let title_end = page.blocks[0].text.len();
                page.replace_text(0, 0..title_end, new_title);
            });
        }
    }

    /// Enter in a text of the board: a new line, or the end of a text that
    /// has only one. In a table, the cell below. Returns `false` when no
    /// text is typed.
    pub(super) fn board_text_enter(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((board, element, place)) = self.pane.whiteboard.as_ref().and_then(|view| {
            let editing = view.text_editing.as_ref()?;
            Some((view.id, editing.element, editing.place))
        }) else {
            return false;
        };
        match place {
            BoardTextPlace::Cell { row, column } => {
                self.finish_board_text(cx);
                let row_count = self
                    .workspace
                    .whiteboard(board)
                    .and_then(|board| match &board.element(element)?.kind {
                        ElementKind::Table(table) => Some(table.row_count()),
                        _ => None,
                    })
                    .unwrap_or(0);
                if row + 1 < row_count {
                    let below = BoardTextPlace::Cell {
                        row: row + 1,
                        column,
                    };
                    self.edit_board_text(element, below, false, false, cx);
                }
            }
            BoardTextPlace::Element if self.element_has_several_lines(board, element) => {
                return self.board_text_line_break(cx);
            }
            _ => {
                self.finish_board_text(cx);
            }
        }
        true
    }

    /// Whether Enter goes to a new line in `element`'s text.
    fn element_has_several_lines(&self, board: DocumentId, element: ElementId) -> bool {
        self.workspace
            .whiteboard(board)
            .and_then(|board| board.element(element))
            .is_some_and(|element| {
                matches!(element.kind, ElementKind::Shape(_) | ElementKind::Text(_))
            })
    }

    /// Shift+Enter in a text of the board: a line break, whatever the text.
    /// Returns `false` when no text is typed.
    pub(super) fn board_text_line_break(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(field) = self.board_text_field_mut() else {
            return false;
        };
        field.replace(None, "\n", false);
        cx.notify();
        true
    }

    /// Up and Down in a text of the board. Returns `false` when no text is
    /// typed.
    pub(super) fn move_board_caret(&mut self, below: bool, cx: &mut Context<Self>) -> bool {
        let Some(editing) = self
            .pane
            .whiteboard
            .as_mut()
            .and_then(|view| view.text_editing.as_mut())
        else {
            return false;
        };
        let target = editing
            .layout
            .borrow()
            .as_ref()
            .map(|layout| layout.offset_beside(editing.field.caret(), below));
        if let Some(target) = target {
            editing.field.place_caret(target, false);
        }
        cx.notify();
        true
    }

    /// Tab (or Shift+Tab) in a table's cell: the next (or previous) one,
    /// row after row. Returns `false` outside a table's cell.
    pub(super) fn move_to_board_cell(&mut self, forwards: bool, cx: &mut Context<Self>) -> bool {
        let Some(view) = &self.pane.whiteboard else {
            return false;
        };
        let Some(editing) = &view.text_editing else {
            return false;
        };
        let (element, BoardTextPlace::Cell { row, column }) = (editing.element, editing.place)
        else {
            return false;
        };
        let Some((row_count, column_count)) =
            self.workspace.whiteboard(view.id).and_then(|board| {
                match &board.element(element)?.kind {
                    ElementKind::Table(table) => Some((table.row_count(), table.column_count())),
                    _ => None,
                }
            })
        else {
            return false;
        };
        let cell = row * column_count + column;
        let target = if forwards {
            (cell + 1 < row_count * column_count).then_some(cell + 1)
        } else {
            cell.checked_sub(1)
        };
        match target {
            Some(target) => {
                let place = BoardTextPlace::Cell {
                    row: target / column_count,
                    column: target % column_count,
                };
                self.edit_board_text(element, place, false, false, cx);
            }
            None => {
                self.finish_board_text(cx);
            }
        }
        true
    }
}

/// The size of a new table, from its cells.
pub(super) fn new_table_size(row_count: usize, column_count: usize) -> CanvasSize {
    CanvasSize::new(
        TABLE_CELL_SIZE.width * column_count as f32,
        TABLE_CELL_SIZE.height * row_count as f32,
    )
}
