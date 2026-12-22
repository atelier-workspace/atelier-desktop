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
//! - Enter ends the typing, and Shift+Enter goes to the next line. In a
//!   table, Enter goes to the cell below, and Tab to the next one.
//! - The box of a free text follows its text ([`free_text_size`]): as wide
//!   as its longest line, and as tall as its lines. Made narrower by its
//!   sides, it wraps and keeps its width. It goes away when left empty.

use std::{cell::RefCell, ops::Range, rc::Rc};

use atelier_core::{
    BlockFont, BlockKind, BoardText, CanvasRect, CanvasSize, DocumentId, DocumentKind, ElementId,
    ElementKind, OptionColor, TABLE_CELL_SIZE, TEXT_SIZE, WhiteboardElement,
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
    /// The box of a free text, which its text may not need to wrap in.
    pub(super) free_box: Option<FreeTextBox>,
}

/// The box of a free text, in canvas units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct FreeTextBox {
    pub(super) font_size: f32,
    pub(super) width: f32,
}

impl FreeTextBox {
    /// Whether `text` is too wide for the box. Worked out without the zoom:
    /// small letters are wider than their size says, and a text as wide as
    /// its box would wrap when zooming out.
    fn wraps(self, text: &str, text_font: BlockFont, text_system: &WindowTextSystem) -> bool {
        let font = font(theme::block_font_family(BlockKind::Paragraph, text_font));
        let run = TextRun {
            len: text.len(),
            font,
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let text = SharedString::from(text.to_string());
        text_system
            .shape_text(text, px(self.font_size), &[run], None, None)
            .unwrap_or_default()
            .iter()
            .any(|line| f32::from(line.unwrapped_layout.width) > self.width + 1.)
    }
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
        let wraps = style
            .free_box
            .is_none_or(|free_box| free_box.wraps(text, style.font, text_system));
        let shaped = text_system
            .shape_text(
                SharedString::from(text.to_string()),
                px(style.font_size),
                &[run],
                wraps.then_some(width),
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

    /// How wide its longest line is, without wrapping, in pixels.
    fn longest_line(&self) -> Pixels {
        self.lines
            .iter()
            .map(|(_, line)| line.unwrapped_layout.width)
            .fold(px(0.), Pixels::max)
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
    /// How opaque the cursor is, as it blinks.
    caret_opacity: f32,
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
                    Bounds::new(place, size(px(theme::CARET_WIDTH), layout.line_height)),
                    style.color.opacity(typed.caret_opacity),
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
    /// Where a free text wraps.
    wrap_width: f32,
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
            caret_opacity: self.field.caret_opacity(),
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

/// How tall a text is once wrapped at `width`, in canvas units.
fn text_height(text: &str, font: BlockFont, font_size: f32, width: f32, cx: &App) -> f32 {
    let style = BoardTextStyle {
        font_size,
        color: gpui::black(),
        weight: FontWeight::NORMAL,
        is_centred: false,
        font,
        free_box: None,
    };
    let bounds = Bounds::new(Point::default(), size(px(width), px(0.)));
    let text_system = WindowTextSystem::new(cx.text_system().clone());
    f32::from(LaidOutText::new(text, bounds, &style, &text_system).height())
}

/// The size of the box of a free text: as wide as its longest line, up to
/// `wrap_width` where it wraps, and as tall as its lines.
pub(super) fn free_text_size(
    text: &str,
    font: BlockFont,
    font_size: f32,
    wrap_width: f32,
    cx: &App,
) -> CanvasSize {
    let style = BoardTextStyle {
        font_size,
        color: gpui::black(),
        weight: FontWeight::NORMAL,
        is_centred: false,
        font,
        free_box: None,
    };
    let bounds = Bounds::new(Point::default(), size(px(wrap_width), px(0.)));
    let text_system = WindowTextSystem::new(cx.text_system().clone());
    let laid_out = LaidOutText::new(text, bounds, &style, &text_system);
    let width = f32::from(laid_out.longest_line()).ceil();
    CanvasSize::new(
        // Room for the cursor before the first letter.
        width.max(font_size / 2.).min(wrap_width),
        f32::from(laid_out.height()),
    )
}

/// Where the free text `text` of a box `box_width` wide wraps: at its sides
/// when it is already wrapped there, since it was made narrower; far away
/// when its box follows it.
pub(super) fn wrap_width_of(text: &BoardText, box_width: f32, cx: &App) -> f32 {
    let font_size = text.size.in_canvas_units();
    let text_system = WindowTextSystem::new(cx.text_system().clone());
    let free_box = FreeTextBox {
        font_size,
        width: box_width,
    };
    if free_box.wraps(&text.text, text.font, &text_system) {
        box_width
    } else {
        theme::BOARD_TEXT_WRAP_WIDTH
    }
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

/// The size `element` takes to show `typed` whole: a free text has exactly
/// its text's, a table grows when a cell needs it. `None` leaves it as it
/// is.
fn fitting_size(
    element: &WhiteboardElement,
    editing: &BoardTextEditing,
    typed: &str,
    cx: &App,
) -> Option<CanvasSize> {
    let current = element.frame.size;
    match (&element.kind, editing.place) {
        (ElementKind::Text(text), _) => {
            let font_size = text.size.in_canvas_units();
            let size = free_text_size(typed, text.font, font_size, editing.wrap_width, cx);
            // Empty, it has room for what it says ("Type something").
            let width = if typed.is_empty() {
                current.width
            } else {
                size.width
            };
            Some(CanvasSize::new(width, size.height))
        }
        (ElementKind::Table(table), BoardTextPlace::Cell { .. }) => {
            let cell_width = current.width / table.column_count().max(1) as f32;
            let needed = text_height(
                typed,
                BlockFont::Sans,
                theme::BOARD_CELL_TEXT_SIZE,
                cell_width - 2. * theme::BOARD_CELL_PADDING,
                cx,
            ) + 2. * theme::BOARD_CELL_PADDING;
            let row_height = current.height / table.row_count().max(1) as f32;
            (needed > row_height)
                .then(|| CanvasSize::new(current.width, needed * table.row_count() as f32))
        }
        _ => None,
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
        let edited = self
            .workspace
            .whiteboard(view.id)
            .and_then(|board| board.element(element));
        let wrap_width = match edited.map(|element| (&element.kind, element.frame.size)) {
            // Its size was drawn: it doesn't go past it.
            Some((ElementKind::Text(_), size)) if is_new && size != TEXT_SIZE => size.width,
            Some((ElementKind::Text(text), size)) if !is_new => wrap_width_of(text, size.width, cx),
            _ => theme::BOARD_TEXT_WRAP_WIDTH,
        };
        let Some(written) = edited.and_then(|element| match place {
            BoardTextPlace::DocumentTitle(document) => {
                self.workspace.info(document).map(|info| info.title.clone())
            }
            _ => written_text(element, place),
        }) else {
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
                wrap_width,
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
        let new_size = fitting_size(&element, &editing, &typed, cx);
        self.workspace.edit_whiteboard(board, |board| {
            match editing.place {
                BoardTextPlace::Cell { row, column } => {
                    board.change_table(editing.element, |table| table.set_cell(row, column, &typed))
                }
                _ => board.change_element(editing.element, |element| element.set_text(&typed)),
            };
            if let Some(size) = new_size {
                let frame = CanvasRect::new(element.frame.origin, size);
                board.set_frame(editing.element, frame);
            }
        });
        true
    }

    /// What is typed in the own text of `element`, `None` while it isn't.
    pub(super) fn typed_board_text(&self, element: ElementId) -> Option<String> {
        let editing = self.pane.whiteboard.as_ref()?.text_editing.as_ref()?;
        let is_typed = editing.element == element && editing.place == BoardTextPlace::Element;
        is_typed.then(|| editing.field.text().to_string())
    }

    /// Before the look of an element changes from the style bar: starts an
    /// undo step. The typing of an element's own text goes on through it,
    /// even when nothing is written yet; it ends in a table's cell, which
    /// the change may move or take away.
    pub(super) fn start_board_style_step(&mut self, board: DocumentId, cx: &mut Context<Self>) {
        let editing = self
            .pane
            .whiteboard
            .as_mut()
            .and_then(|view| view.text_editing.as_mut().map(|editing| editing.place))
            .filter(|place| *place == BoardTextPlace::Element);
        if editing.is_none() {
            self.finish_board_text(cx);
            self.start_whiteboard_undo_step(board);
            return;
        }
        let is_new = self.pane.whiteboard.as_mut().is_some_and(|view| {
            // The preview has the old look: the next frame makes another.
            view.set_preview(None);
            view.text_editing
                .as_ref()
                .is_some_and(|editing| editing.is_new)
        });
        // An element just placed keeps one step for all of its making.
        if !is_new {
            self.start_whiteboard_undo_step(board);
        }
    }

    /// Before a frame: the element whose text is typed is drawn as big as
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
        let size = fitting_size(element, editing, typed, cx).unwrap_or(element.frame.size);
        let drawn = view.preview().unwrap_or(board);
        let is_drawn_so = drawn
            .element(element.id)
            .is_some_and(|drawn| drawn.frame.size == size);
        if is_drawn_so {
            return;
        }
        let mut fitted = board.clone();
        let frame = CanvasRect::new(element.frame.origin, size);
        fitted.set_frame(element.id, frame);
        if let Some(view) = &mut self.pane.whiteboard {
            view.set_preview(Some(Rc::new(fitted)));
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

    /// Enter in a text of the board: the end of the typing. In a table,
    /// the cell below. Returns `false` when no text is typed.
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
            _ => {
                self.finish_board_text(cx);
            }
        }
        true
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
