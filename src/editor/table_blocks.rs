//! A simple table inside a page (`BlockKind::Table`, ADR 0074): a grid of
//! plain text cells. A database shown in a page is another thing: see
//! `inline_database`.
//!
//! - `/table` puts one at the cursor and types in its first cell.
//! - A press on a cell types in it, where the press was
//!   ([`TableCellEditing`]). The typed text lives in a field, like a
//!   database cell: it is written in the page, as one undo step, when the
//!   cell is left.
//! - Enter goes to the cell below and Tab to the next one (Shift+Tab to the
//!   one before); from the last, they go back to the text below the table.
//!   Shift+Enter is a new line in the cell. Up and Down move between the
//!   lines of the cell, then between cells, then out of the table.
//! - The bars along the right and bottom edges, shown under the mouse, add
//!   a column or a row at the end. The typed cell has two handles: the one
//!   on its top edge selects its column, the one on its left edge its row,
//!   and opens what can be done to them (insert, delete, the header row).
//!   A right-click on a cell opens all of it at once.
//! - The columns share the width of the page. Once they would be too
//!   narrow to read, the table scrolls sideways instead.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use atelier_core::{BlockId, BlockKind, Caret, DocumentId, EditKind, MAX_TABLE_SIDE, TextTable};
use gpui::{
    AnyElement, Bounds, Context, CursorStyle, FontWeight, HighlightStyle, MouseButton,
    MouseDownEvent, MouseMoveEvent, Pixels, Point, ScrollEvent, SharedString, Stateful, StyledText,
    TextLayout, UnderlineStyle, canvas, div, fill, point, prelude::*, px, size,
};

use super::Editor;
use super::menu::{self, Shortcut};
use super::text_field::TextField;
use crate::theme;

/// How wide each table was drawn in the last frame, in its page: its
/// columns share that width.
pub(super) type TableWidths = Rc<RefCell<HashMap<BlockId, Pixels>>>;

/// A cell of a page's table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TableCellPlace {
    /// The table's block.
    pub(super) block: BlockId,
    pub(super) row: usize,
    pub(super) column: usize,
}

/// A cell being typed in.
pub(super) struct TableCellEditing {
    page: DocumentId,
    place: TableCellPlace,
    /// Whether it is typed in the side panel: the same page may be open on
    /// both sides.
    in_panel: bool,
    field: TextField,
    /// Whether the next frame must scroll to show the cursor.
    reveals_caret: Rc<std::cell::Cell<bool>>,
    /// The cell's text as drawn in the last frame, for the arrow keys.
    layout: Rc<RefCell<Option<TextLayout>>>,
}

impl TableCellEditing {
    /// The field that receives the typing.
    pub(super) fn field(&self) -> &TextField {
        &self.field
    }

    /// The field that receives the typing.
    pub(super) fn field_mut(&mut self) -> &mut TextField {
        self.reveals_caret.set(true);
        &mut self.field
    }

    /// The place one line above (or below) the cursor, `None` when it is on
    /// the cell's first (or last) line.
    fn offset_beside_caret(&self, below: bool) -> Option<usize> {
        let layout = self.layout.borrow();
        let layout = layout.as_ref()?;
        let caret = layout.position_for_index(self.field.caret())?;
        let line_height = layout.line_height();
        let target_y = caret.y + line_height * if below { 1.5 } else { -0.5 };
        let bounds = layout.bounds();
        (target_y > bounds.top() && target_y < bounds.bottom())
            .then(|| offset_at(layout, point(caret.x, target_y)).min(self.field.text().len()))
    }
}

/// What the menu of a table acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TableMenuTarget {
    /// A cell (a right-click): its row and its column.
    Cell,
    /// The row of the cell, selected by its handle.
    Row,
    /// The column of the cell, selected by its handle.
    Column,
}

/// The menu of a cell, while open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TableMenu {
    place: TableCellPlace,
    target: TableMenuTarget,
    /// Where it opens, in the window.
    position: Point<Pixels>,
}

/// A change to the rows or columns of a table, around a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TableChange {
    InsertRow(usize),
    InsertColumn(usize),
    RemoveRow(usize),
    RemoveColumn(usize),
    ToggleHeader,
}

impl TableChange {
    /// Makes the change. Returns `false` when the table refuses it.
    fn apply(self, table: &mut TextTable) -> bool {
        match self {
            Self::InsertRow(index) => table.insert_row(index),
            Self::InsertColumn(index) => table.insert_column(index),
            Self::RemoveRow(index) => table.remove_row(index),
            Self::RemoveColumn(index) => table.remove_column(index),
            Self::ToggleHeader => {
                table.has_header = !table.has_header;
                true
            }
        }
    }
}

/// The byte of a drawn text nearest to `position`.
fn offset_at(layout: &TextLayout, position: Point<Pixels>) -> usize {
    let bounds = layout.bounds();
    let last_line = (bounds.bottom() - px(1.)).max(bounds.top());
    let on_a_line = point(position.x, position.y.clamp(bounds.top(), last_line));
    layout
        .index_for_position(on_a_line)
        .unwrap_or_else(|nearest| nearest)
}

/// How wide a table of `column_count` columns is drawn in a page leaving
/// it `available` pixels.
fn drawn_table_width(column_count: usize, available: Pixels) -> Pixels {
    available.max(px(theme::TABLE_BLOCK_MIN_COLUMN_WIDTH * column_count as f32))
}

impl Editor {
    // --- Placing one ----------------------------------------------------------

    /// `/table`: puts a table at `block_index`, the cursor in the text
    /// below it, and types in its first cell. Part of the current undo
    /// step.
    pub(super) fn place_table(&mut self, block_index: usize, cx: &mut Context<Self>) {
        let (table, caret_below) = self.edit_page(|page| {
            let index = page.place_table_block(block_index);
            let caret_below = match page.blocks.get(index + 1) {
                Some(next) if next.kind.has_text() => Some(Caret::new(index + 1, 0)),
                _ => page.insert_block_after(index, BlockKind::Paragraph),
            };
            (page.blocks[index].id, caret_below)
        });
        if let Some(caret) = caret_below {
            self.set_caret(caret, cx);
        }
        let first_cell = TableCellPlace {
            block: table,
            row: 0,
            column: 0,
        };
        self.edit_table_cell(first_cell, cx);
    }

    // --- Typing in a cell -------------------------------------------------------

    /// Whether this cell, in the pane in place, is the one typed in.
    fn is_typing_in_table_cell(&self, place: TableCellPlace) -> bool {
        self.table_cell_editing.as_ref().is_some_and(|editing| {
            editing.place == place
                && editing.page == self.pane.shown_page
                && editing.in_panel == self.panel_in_place
        })
    }

    /// Starts typing in a cell, the cursor at its end, after saving the
    /// field open before. Returns `false` when there is no such cell, or
    /// when the workspace is read-only.
    pub(super) fn edit_table_cell(
        &mut self,
        place: TableCellPlace,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.is_read_only() {
            return false;
        }
        self.close_fields(cx);
        let Some(text) = self
            .page()
            .table(place.block)
            .and_then(|table| table.cell(place.row, place.column))
        else {
            return false;
        };
        let field = TextField::new(text).of_several_lines();
        self.slash_menu = None;
        self.mention_menu = None;
        self.table_menu = None;
        self.pane.block_selection = None;
        self.sidebar_keyboard_page = None;
        self.clear_row_selection(cx);
        self.table_cell_editing = Some(TableCellEditing {
            page: self.pane.shown_page,
            place,
            in_panel: self.panel_in_place,
            field,
            reveals_caret: Rc::new(std::cell::Cell::new(true)),
            layout: Rc::default(),
        });
        self.reveal_table_column(place);
        cx.notify();
        true
    }

    /// Stops typing in a cell, and writes its text in the page as one undo
    /// step, unless it didn't change. Returns `false` when no cell was
    /// typed in.
    pub(super) fn finish_table_cell(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(editing) = self.table_cell_editing.take() else {
            return false;
        };
        cx.notify();
        let place = editing.place;
        let typed = editing.field.text();
        let is_unchanged = self
            .workspace
            .page(editing.page)
            .and_then(|page| page.table(place.block)?.cell(place.row, place.column))
            .is_none_or(|written| written == typed);
        if is_unchanged {
            return true;
        }
        self.start_undo_step(EditKind::Other);
        self.workspace.edit_page(editing.page, |page| {
            if let Some(table) = page.table_mut(place.block) {
                table.set_cell(place.row, place.column, typed);
            }
        });
        true
    }

    /// Shift+Enter in a cell: a new line in it. Returns `false` when no
    /// cell is typed in.
    pub(super) fn table_cell_line_break(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(editing) = &mut self.table_cell_editing else {
            return false;
        };
        editing.field_mut().replace(None, "\n", false);
        cx.notify();
        true
    }

    /// Enter in a cell: types in the one below. Returns `false` when no
    /// cell is typed in.
    pub(super) fn table_cell_enter(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(place) = self.typed_table_cell() else {
            return false;
        };
        let below = TableCellPlace {
            row: place.row + 1,
            ..place
        };
        if !self.edit_table_cell(below, cx) {
            self.leave_table(place.block, true, cx);
        }
        true
    }

    /// Tab (or Shift+Tab) in a cell: types in the next (or previous) one,
    /// row after row. Returns `false` when no cell is typed in.
    pub(super) fn move_to_table_cell(&mut self, forwards: bool, cx: &mut Context<Self>) -> bool {
        let Some(place) = self.typed_table_cell() else {
            return false;
        };
        let Some(column_count) = self.page().table(place.block).map(TextTable::column_count) else {
            return false;
        };
        let cell = place.row * column_count + place.column;
        let target = if forwards {
            Some(cell + 1)
        } else {
            cell.checked_sub(1)
        };
        let is_typing = target.is_some_and(|target| {
            let place = TableCellPlace {
                block: place.block,
                row: target / column_count,
                column: target % column_count,
            };
            self.edit_table_cell(place, cx)
        });
        if !is_typing {
            self.leave_table(place.block, forwards, cx);
        }
        true
    }

    /// Up and Down in a cell: the line above or below, then the cell there,
    /// then the text around the table. Returns `false` when no cell is
    /// typed in.
    pub(super) fn move_table_caret(&mut self, below: bool, cx: &mut Context<Self>) -> bool {
        let Some(editing) = &mut self.table_cell_editing else {
            return false;
        };
        let place = editing.place;
        if let Some(offset) = editing.offset_beside_caret(below) {
            editing.field_mut().place_caret(offset, false);
            cx.notify();
            return true;
        }
        let row = if below {
            Some(place.row + 1)
        } else {
            place.row.checked_sub(1)
        };
        let is_typing =
            row.is_some_and(|row| self.edit_table_cell(TableCellPlace { row, ..place }, cx));
        if !is_typing {
            self.leave_table(place.block, below, cx);
        }
        true
    }

    /// The cell typed in, when its page is the one the keys act on.
    fn typed_table_cell(&self) -> Option<TableCellPlace> {
        let editing = self.table_cell_editing.as_ref()?;
        (editing.page == self.pane.shown_page).then_some(editing.place)
    }

    /// Saves the typed cell and puts the cursor in the text below (or
    /// above) the table. With no text there, only saves the cell.
    fn leave_table(&mut self, table: BlockId, below: bool, cx: &mut Context<Self>) {
        self.finish_table_cell(cx);
        let Some(table_index) = self
            .page()
            .blocks
            .iter()
            .position(|block| block.id == table)
        else {
            return;
        };
        let caret = if below {
            self.next_text_block(table_index)
                .map(|index| Caret::new(index, 0))
        } else {
            self.previous_text_block(table_index)
                .map(|index| Caret::new(index, self.page().blocks[index].text.len()))
        };
        if let Some(caret) = caret {
            self.set_caret(caret, cx);
        }
    }

    /// A press on a cell: types in it, the cursor where the press was. In
    /// the cell already typed in, it moves the cursor (Shift extends the
    /// selection, a double-click selects everything).
    fn press_table_cell(
        &mut self,
        place: TableCellPlace,
        layout: &TextLayout,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        if !self.is_typing_in_table_cell(place) && !self.edit_table_cell(place, cx) {
            return;
        }
        let Some(editing) = &mut self.table_cell_editing else {
            return;
        };
        // An empty cell is drawn with a space.
        let offset = offset_at(layout, event.position).min(editing.field.text().len());
        if event.click_count >= 2 {
            editing.field.place_caret(0, false);
            editing.field.place_caret(usize::MAX, true);
        } else {
            editing.field.place_caret(offset, event.modifiers.shift);
        }
        cx.notify();
    }

    /// The mouse moved over the typed cell with the button held: extends
    /// the selection.
    fn drag_in_table_cell(
        &mut self,
        layout: &TextLayout,
        event: &MouseMoveEvent,
        cx: &mut Context<Self>,
    ) {
        if event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        if let Some(editing) = &mut self.table_cell_editing {
            let offset = offset_at(layout, event.position).min(editing.field.text().len());
            editing.field.place_caret(offset, true);
            cx.notify();
        }
    }

    // --- Rows and columns ---------------------------------------------------------

    /// Changes the rows or columns of a table, as one undo step. A change
    /// the table refuses (its size has limits) says so.
    fn change_table(&mut self, table: BlockId, change: TableChange, cx: &mut Context<Self>) {
        self.close_fields(cx);
        self.table_menu = None;
        cx.notify();
        let Some(mut changed) = self.page().table(table).cloned() else {
            return;
        };
        if !change.apply(&mut changed) {
            return self.show_notice(match change {
                TableChange::InsertRow(_) => {
                    format!("A table holds at most {MAX_TABLE_SIDE} rows")
                }
                TableChange::InsertColumn(_) => {
                    format!("A table holds at most {MAX_TABLE_SIDE} columns")
                }
                _ => "A table keeps at least one row and one column".to_string(),
            });
        }
        self.start_undo_step(EditKind::Other);
        self.edit_page(|page| {
            if let Some(table) = page.table_mut(table) {
                *table = changed;
            }
        });
    }

    /// Opens the menu of a cell at `position`. Nothing opens in a read-only
    /// workspace.
    fn open_table_menu(
        &mut self,
        place: TableCellPlace,
        target: TableMenuTarget,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.close_fields(cx);
        if self.is_read_only() {
            return;
        }
        self.table_menu = Some(TableMenu {
            place,
            target,
            position,
        });
        cx.notify();
    }

    // --- Scrolling sideways ---------------------------------------------------------

    /// How far a table is scrolled sideways, never past its last column.
    fn table_block_scroll(&self, table: BlockId) -> Pixels {
        let scroll_x = self.pane.table_block_scroll.get(&table).copied();
        scroll_x
            .unwrap_or_default()
            .min(self.hidden_table_width(table))
    }

    /// How much of a table doesn't fit in the page's width.
    fn hidden_table_width(&self, table: BlockId) -> Pixels {
        let available = self.pane.table_block_widths.borrow().get(&table).copied();
        let column_count = self.page().table(table).map(TextTable::column_count);
        match (available, column_count) {
            (Some(available), Some(column_count)) => {
                drawn_table_width(column_count, available) - available
            }
            _ => px(0.),
        }
    }

    /// Scrolls a table wider than the page sideways, unless the gesture is
    /// a swipe between documents.
    fn scroll_table_block(&mut self, table: BlockId, event: &ScrollEvent, cx: &mut Context<Self>) {
        let sideways = event.delta.pixel_delta(px(20.)).x;
        if sideways == px(0.) || self.swipe_holds(event) || self.scroll_axis.holds_sideways() {
            return;
        }
        let scroll_before = self.table_block_scroll(table);
        let scroll_x = (scroll_before - sideways).clamp(px(0.), self.hidden_table_width(table));
        if scroll_x != scroll_before {
            self.scroll_moved_content_sideways = true;
            self.pane.table_block_scroll.insert(table, scroll_x);
            cx.notify();
        }
    }

    /// Scrolls a table sideways just enough to show the column of `place`.
    fn reveal_table_column(&mut self, place: TableCellPlace) {
        let available = self
            .pane
            .table_block_widths
            .borrow()
            .get(&place.block)
            .copied();
        let column_count = self.page().table(place.block).map(TextTable::column_count);
        let (Some(available), Some(column_count)) = (available, column_count) else {
            return;
        };
        let column_width = drawn_table_width(column_count, available) / column_count as f32;
        let left = column_width * place.column as f32;
        let scroll_x = self
            .table_block_scroll(place.block)
            .max(left + column_width - available)
            .min(left);
        self.pane.table_block_scroll.insert(place.block, scroll_x);
    }

    // --- Drawing ------------------------------------------------------------------

    /// A table block: its rows of cells, and the bars that add to it.
    pub(super) fn render_table_block(
        &self,
        block_index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let block = &self.page().blocks[block_index];
        let table_id = block.id;
        let Some(table) = &block.table else {
            return div().into_any_element();
        };
        let (row_count, column_count) = (table.row_count(), table.column_count());
        let read_only = self.is_read_only();
        let stroke = theme::palette(cx).stroke;
        let rows = (0..row_count).map(|row| {
            let is_header = table.has_header && row == 0;
            div()
                .flex()
                .w_full()
                .border_b_1()
                .border_color(stroke)
                .when(row == 0, |line| line.border_t_1())
                .when(is_header, |line| {
                    line.bg(theme::palette(cx).hover)
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(self.is_selected_by_handle(table_id, row, None), |line| {
                    line.bg(theme::palette(cx).selection)
                })
                .children((0..column_count).map(|column| {
                    let place = TableCellPlace {
                        block: table_id,
                        row,
                        column,
                    };
                    let text = table.cell(row, column).unwrap_or_default();
                    self.render_table_cell(block_index, place, text, cx)
                }))
                .into_any_element()
        });
        // Built now: the drawing below needs the context too.
        let rows: Vec<AnyElement> = rows.collect();
        let widths = self.pane.table_block_widths.clone();
        let width_probe = canvas(
            move |bounds, _, _| {
                // Without the room left for the handles.
                let width = bounds.size.width - px(theme::TABLE_BLOCK_HANDLE_ROOM);
                widths.borrow_mut().insert(table_id, width);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let group = SharedString::from(format!("table-block-{block_index}"));
        let bar = theme::TABLE_BLOCK_BAR_SIZE;
        div()
            .id(("table-block", block_index))
            .debug_selector(move || format!("table-block-{block_index}"))
            .group(group.clone())
            .relative()
            // Room for the bars: one under the table, the other in the
            // page's margin.
            .pb(px(bar + theme::TABLE_BLOCK_MARGIN))
            .pr(px(bar))
            .mr(px(-bar))
            // The table's own controls take presses: they never move the
            // page's cursor or start a selection rectangle.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id(("table-block-rows", block_index))
                    .relative()
                    // It clips what goes past it: room for the handles of
                    // the typed cell, over its top and left edges.
                    .pt(px(theme::TABLE_BLOCK_HANDLE_ROOM))
                    .pl(px(theme::TABLE_BLOCK_HANDLE_ROOM))
                    .ml(px(-theme::TABLE_BLOCK_HANDLE_ROOM))
                    .overflow_x_hidden()
                    .on_scroll(cx.listener(move |editor, event, _, cx| {
                        editor.scroll_table_block(table_id, event, cx);
                    }))
                    .child(width_probe)
                    .child(
                        div()
                            .relative()
                            .left(-self.table_block_scroll(table_id))
                            .w_full()
                            .min_w(px(theme::TABLE_BLOCK_MIN_COLUMN_WIDTH * column_count as f32))
                            .flex()
                            .flex_col()
                            .children(rows),
                    ),
            )
            .when(!read_only, |block| {
                block
                    .child(
                        self.render_table_bar("add-table-column", block_index, &group, cx)
                            .top(px(theme::TABLE_BLOCK_HANDLE_ROOM))
                            .bottom(px(bar + theme::TABLE_BLOCK_MARGIN))
                            .right_0()
                            .w(px(bar - theme::TABLE_BLOCK_BAR_GAP))
                            .on_click(cx.listener(move |editor, _, _, cx| {
                                let change = TableChange::InsertColumn(column_count);
                                editor.change_table(table_id, change, cx);
                            })),
                    )
                    .child(
                        self.render_table_bar("add-table-row", block_index, &group, cx)
                            .bottom(px(theme::TABLE_BLOCK_MARGIN))
                            .left_0()
                            .right(px(bar))
                            .h(px(bar - theme::TABLE_BLOCK_BAR_GAP))
                            .on_click(cx.listener(move |editor, _, _, cx| {
                                let change = TableChange::InsertRow(row_count);
                                editor.change_table(table_id, change, cx);
                            })),
                    )
            })
            .into_any_element()
    }

    /// A bar along an edge of a table, with a "+", shown while the mouse is
    /// over the table. The caller places it and adds its click.
    fn render_table_bar(
        &self,
        name: &'static str,
        block_index: usize,
        group: &SharedString,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let hover = theme::palette(cx).hover;
        div()
            .id((name, block_index))
            .debug_selector(move || format!("{name}-{block_index}"))
            .absolute()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(theme::TABLE_BLOCK_BAR_RADIUS))
            .cursor(CursorStyle::PointingHand)
            .opacity(0.)
            .group_hover(group.clone(), |bar| bar.opacity(1.))
            .hover(move |bar| bar.bg(hover))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                menu::icon("icons/plus.svg", theme::TABLE_BLOCK_BAR_ICON_SIZE, cx)
                    .text_color(theme::palette(cx).text_muted),
            )
    }

    /// One cell: its text, with the cursor and the selection when it is
    /// the one typed in.
    fn render_table_cell(
        &self,
        block_index: usize,
        place: TableCellPlace,
        written: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let TableCellPlace { row, column, .. } = place;
        let palette = theme::palette(cx);
        let (stroke, accent, selection_color, text_color) = (
            palette.stroke,
            palette.accent,
            palette.selection,
            palette.text,
        );
        let typed = self
            .table_cell_editing
            .as_ref()
            .filter(|_| self.is_typing_in_table_cell(place));
        let text = typed.map_or(written, |editing| editing.field.text());
        // An empty text has no line: a space gives the cell its height.
        let shown = if text.is_empty() { " " } else { text };
        let mut highlights = Vec::new();
        if let Some(editing) = typed {
            let selected = editing.field.selected_range();
            if !selected.is_empty() {
                let style = HighlightStyle {
                    background_color: Some(selection_color),
                    ..HighlightStyle::default()
                };
                highlights.push((selected, style));
            } else if let Some(marked) = editing.field.marked_range() {
                let style = HighlightStyle {
                    underline: Some(UnderlineStyle {
                        thickness: px(1.),
                        color: Some(text_color),
                        wavy: false,
                    }),
                    ..HighlightStyle::default()
                };
                highlights.push((marked, style));
            }
        }
        let styled = StyledText::new(shown.to_string()).with_highlights(highlights);
        let layout = styled.layout().clone();
        let pressed_layout = layout.clone();
        let cell = div()
            .id((
                gpui::ElementId::from(("table-cell", block_index)),
                format!("{row}-{column}"),
            ))
            .debug_selector(move || format!("table-cell-{block_index}-{row}-{column}"))
            .relative()
            .flex_1()
            // Every column is as wide, whatever its texts.
            .flex_basis(px(0.))
            .min_w_0()
            .px(px(theme::TABLE_BLOCK_CELL_PADDING_X))
            .py(px(theme::TABLE_BLOCK_CELL_PADDING_Y))
            .border_r_1()
            .border_color(stroke)
            .when(column == 0, |cell| cell.border_l_1())
            .when(
                self.is_selected_by_handle(place.block, row, Some(column)),
                |cell| cell.bg(selection_color),
            )
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |editor, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&editor.focus_handle, cx);
                    editor.press_table_cell(place, &pressed_layout, event, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |editor, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    editor.open_table_menu(place, TableMenuTarget::Cell, event.position, cx);
                }),
            )
            .child(styled);
        let Some(editing) = typed else {
            return cell.into_any_element();
        };

        let dragged_layout = layout.clone();
        let caret = editing.field.caret();
        let caret_opacity = editing.field.caret_opacity();
        let shows_caret = editing.field.selected_range().is_empty();
        let (reveals_caret, kept_layout) = (editing.reveals_caret.clone(), editing.layout.clone());
        let caret_overlay = canvas(
            move |_, window, _| {
                let line_height = layout.line_height();
                let position = layout
                    .position_for_index(caret)
                    .unwrap_or(layout.bounds().origin);
                let caret_bounds = Bounds::new(position, size(px(theme::CARET_WIDTH), line_height));
                if reveals_caret.take() {
                    let margin = px(super::CARET_SCROLL_MARGIN);
                    window.request_autoscroll(Bounds::from_corners(
                        point(caret_bounds.left(), caret_bounds.top() - margin),
                        point(caret_bounds.right(), caret_bounds.bottom() + margin),
                    ));
                }
                kept_layout.replace(Some(layout));
                caret_bounds
            },
            move |_, caret_bounds, window, _| {
                if shows_caret {
                    window.paint_quad(fill(caret_bounds, text_color.opacity(caret_opacity)));
                }
            },
        )
        .absolute()
        .size_full();
        // Drawn inside the cell's lines rather than as its border: nothing
        // moves when the typing starts, and no side is clipped.
        let frame = div().absolute().inset_0().border_1().border_color(accent);
        cell.on_mouse_move(cx.listener(move |editor, event: &MouseMoveEvent, _, cx| {
            editor.drag_in_table_cell(&dragged_layout, event, cx);
        }))
        .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
            editor.finish_table_cell(cx);
        }))
        .child(caret_overlay)
        .child(frame)
        .child(self.render_table_handle(place, TableMenuTarget::Column, cx))
        .child(self.render_table_handle(place, TableMenuTarget::Row, cx))
        .into_any_element()
    }

    /// Whether a handle selected this row (`column` `None`: the whole
    /// row), or this cell's column, of `table`: its menu is open.
    fn is_selected_by_handle(&self, table: BlockId, row: usize, column: Option<usize>) -> bool {
        let Some(menu) = self.table_menu else {
            return false;
        };
        if menu.place.block != table {
            return false;
        }
        match (menu.target, column) {
            (TableMenuTarget::Row, None) => menu.place.row == row,
            (TableMenuTarget::Column, Some(column)) => menu.place.column == column,
            _ => false,
        }
    }

    /// A handle of the typed cell: on its top edge for its column, on its
    /// left edge for its row. A click selects them and opens their menu.
    fn render_table_handle(
        &self,
        place: TableCellPlace,
        target: TableMenuTarget,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = theme::palette(cx);
        let (long, short) = (theme::TABLE_BLOCK_TAB_WIDTH, theme::TABLE_BLOCK_TAB_HEIGHT);
        let (name, icon, width, height) = match target {
            TableMenuTarget::Row => (
                "table-row-handle",
                "icons/ellipsis-vertical.svg",
                short,
                long,
            ),
            _ => ("table-column-handle", "icons/ellipsis.svg", long, short),
        };
        let handle = div()
            .id(name)
            .debug_selector(move || name.to_string())
            .w(px(width))
            .h(px(height))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(short / 2.))
            .bg(palette.surface)
            .border_1()
            .border_color(palette.accent)
            .cursor(CursorStyle::PointingHand)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |editor, click: &gpui::ClickEvent, _, cx| {
                editor.open_table_menu(place, target, click.position(), cx);
            }))
            .child(menu::icon(icon, theme::TABLE_BLOCK_BAR_ICON_SIZE, cx));
        // Centred on the edge, half outside the cell.
        let line = div().absolute().flex().items_center().justify_center();
        match target {
            TableMenuTarget::Row => line.top_0().bottom_0().left(px(-short / 2.)).w(px(short)),
            _ => line.left_0().right_0().top(px(-short / 2.)).h(px(short)),
        }
        .child(handle)
        .into_any_element()
    }

    /// The menu of a cell, when open, above everything else.
    pub(super) fn render_table_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let TableMenu {
            place,
            target,
            position,
        } = self.table_menu?;
        let (shows_row, shows_column) = (
            target != TableMenuTarget::Column,
            target != TableMenuTarget::Row,
        );
        let table = self.page().table(place.block)?;
        let TableCellPlace { row, column, .. } = place;
        let has_header = table.has_header;
        let (keeps_row, keeps_column) = (table.row_count() == 1, table.column_count() == 1);
        let mut line = |index: usize, icon, label: &'static str, shortcut, change: TableChange| {
            let button = menu::button(("table-menu", index), icon, label, shortcut, cx)
                .debug_selector(move || format!("table-menu-{index}"))
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.change_table(place.block, change, cx);
                }));
            self.with_menu_hover(button, ("table-menu", index), cx)
        };
        let tick = if has_header {
            Shortcut::Hint("✓")
        } else {
            Shortcut::None
        };
        let none = || Shortcut::None;
        let row_lines = menu::group()
            .child(line(
                0,
                "icons/row-add.svg",
                "Insert row above",
                none(),
                TableChange::InsertRow(row),
            ))
            .child(line(
                1,
                "icons/row-add.svg",
                "Insert row below",
                none(),
                TableChange::InsertRow(row + 1),
            ))
            .when(!keeps_row, |group| {
                group.child(line(
                    2,
                    "icons/row-remove.svg",
                    "Delete row",
                    none(),
                    TableChange::RemoveRow(row),
                ))
            });
        let column_lines = menu::group()
            .child(line(
                3,
                "icons/column-add.svg",
                "Insert column left",
                none(),
                TableChange::InsertColumn(column),
            ))
            .child(line(
                4,
                "icons/column-add.svg",
                "Insert column right",
                none(),
                TableChange::InsertColumn(column + 1),
            ))
            .when(!keeps_column, |group| {
                group.child(line(
                    5,
                    "icons/column-remove.svg",
                    "Delete column",
                    none(),
                    TableChange::RemoveColumn(column),
                ))
            });
        let header_line = menu::group().child(line(
            6,
            "icons/table-header.svg",
            "Header row",
            tick,
            TableChange::ToggleHeader,
        ));
        let panel = menu::panel("table-menu", cx)
            .debug_selector(|| "table-menu".to_string())
            .child(self.popover_layers(cx))
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                editor.table_menu = None;
                cx.notify();
            }))
            .child(menu::title(
                match target {
                    TableMenuTarget::Cell => "Table",
                    TableMenuTarget::Row => "Row",
                    TableMenuTarget::Column => "Column",
                },
                cx,
            ))
            .when(shows_row, |panel| panel.child(row_lines))
            .when(shows_row && shows_column, |panel| {
                panel.child(menu::separator(cx))
            })
            .when(shows_column, |panel| panel.child(column_lines))
            // The header is a row: a column has none.
            .when(shows_row, |panel| {
                panel.child(menu::separator(cx)).child(header_line)
            });
        Some(
            menu::at_position(position, menu::fade_in("table-menu-fade", panel)).into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Block, Workspace};
    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};

    /// A page with "Above", a 2×2 table (a header and a row) and "Below",
    /// the cursor at the end of "Above".
    fn page_with_a_table(cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext) {
        page_with(cx, &[&["City", "Days"], &["Kyoto", "4"]])
    }

    fn page_with<'test>(
        cx: &'test mut TestAppContext,
        cells: &[&[&str]],
    ) -> (Entity<Editor>, &'test mut VisualTestContext) {
        let rows = cells
            .iter()
            .map(|row| row.iter().map(|cell| cell.to_string()).collect())
            .collect();
        let table = TextTable::from_rows(rows, true).remove(0);
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Trip");
        workspace.edit_page(page, |page| {
            page.blocks[1].text = "Above".to_string();
            page.blocks.push(Block::of_table(table));
            page.blocks.push(Block::new(BlockKind::Paragraph, "Below"));
        });
        open_editor_on(cx, workspace, page, Caret::new(1, 5))
    }

    /// The cells of the open page's table.
    fn cells(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<Vec<String>> {
        editor.read_with(cx, |editor, _| {
            let mut tables = editor.page().blocks.iter().filter_map(|b| b.table.as_ref());
            tables.next().expect("the page has a table").rows().to_vec()
        })
    }

    /// The row and column of the cell typed in.
    fn typed_cell(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<(usize, usize)> {
        editor.read_with(cx, |editor, _| {
            let place = editor.typed_table_cell()?;
            Some((place.row, place.column))
        })
    }

    fn caret(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Caret {
        editor.read_with(cx, |editor, _| editor.pane.caret)
    }

    fn right_click(selector: &'static str, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let bounds = cx.debug_bounds(selector).expect("drawn");
        cx.simulate_mouse_down(bounds.center(), MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(bounds.center(), MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn slash_table_places_a_table_and_types_in_its_first_cell(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Trip");
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(1, 0));
        cx.simulate_input("/table");
        cx.simulate_keystrokes("enter");
        cx.simulate_input("City");
        cx.simulate_keystrokes("tab");
        assert_eq!(cells(&editor, cx)[0], ["City", "", ""]);
        assert_eq!(typed_cell(&editor, cx), Some((0, 1)));
        editor.read_with(cx, |editor, _| {
            let kinds: Vec<_> = editor.page().blocks.iter().map(|b| b.kind).collect();
            assert_eq!(
                kinds,
                [BlockKind::Title, BlockKind::Table, BlockKind::Paragraph]
            );
        });
        // One undo for the cell, one for the table.
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(cells(&editor, cx)[0], ["", "", ""]);
        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert!(editor.page().blocks.iter().all(|b| b.table.is_none()));
        });
    }

    #[gpui::test]
    fn a_press_types_in_a_cell_and_one_elsewhere_saves_it(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_a_table(cx);
        click("table-cell-2-1-0", cx);
        assert_eq!(typed_cell(&editor, cx), Some((1, 0)));
        cx.simulate_keystrokes("secondary-a");
        cx.simulate_input("Osaka");
        assert_eq!(cells(&editor, cx)[1][0], "Kyoto", "not written yet");
        click("table-cell-2-0-1", cx);
        assert_eq!(cells(&editor, cx)[1][0], "Osaka");
        assert_eq!(typed_cell(&editor, cx), Some((0, 1)));
        cx.simulate_keystrokes("escape");
        assert_eq!(typed_cell(&editor, cx), None);
    }

    #[gpui::test]
    fn enter_goes_down_then_out_of_the_table(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_a_table(cx);
        click("table-cell-2-0-1", cx);
        cx.simulate_keystrokes("enter");
        assert_eq!(typed_cell(&editor, cx), Some((1, 1)));
        cx.simulate_keystrokes("enter");
        assert_eq!(typed_cell(&editor, cx), None);
        assert_eq!(caret(&editor, cx), Caret::new(3, 0));
    }

    #[gpui::test]
    fn shift_enter_writes_a_second_line_in_the_cell(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_a_table(cx);
        click("table-cell-2-1-0", cx);
        cx.run_until_parked();
        let height_before = cx.debug_bounds("table-cell-2-1-0").unwrap().size.height;
        cx.simulate_keystrokes("end shift-enter");
        cx.simulate_input("and Nara");
        cx.run_until_parked();
        let height_after = cx.debug_bounds("table-cell-2-1-0").unwrap().size.height;
        assert!(height_after > height_before, "the row grows with its text");
        cx.simulate_keystrokes("escape");
        assert_eq!(cells(&editor, cx)[1][0], "Kyoto\nand Nara");
    }

    #[gpui::test]
    fn tab_goes_through_the_cells_and_out_at_both_ends(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_a_table(cx);
        click("table-cell-2-0-1", cx);
        cx.simulate_keystrokes("tab");
        assert_eq!(typed_cell(&editor, cx), Some((1, 0)));
        cx.simulate_keystrokes("shift-tab shift-tab");
        assert_eq!(typed_cell(&editor, cx), Some((0, 0)));
        cx.simulate_keystrokes("shift-tab");
        assert_eq!(typed_cell(&editor, cx), None);
        assert_eq!(caret(&editor, cx), Caret::new(1, 5));
        click("table-cell-2-1-1", cx);
        cx.simulate_keystrokes("tab");
        assert_eq!(caret(&editor, cx), Caret::new(3, 0));
        let rows = cells(&editor, cx);
        assert_eq!(rows, [["City", "Days"], ["Kyoto", "4"]]);
    }

    #[gpui::test]
    fn up_and_down_go_through_lines_then_cells_then_out(cx: &mut TestAppContext) {
        let (editor, cx) = page_with(cx, &[&["City"], &["Kyoto\nNara"]]);
        click("table-cell-2-0-0", cx);
        cx.run_until_parked();
        cx.simulate_keystrokes("down");
        assert_eq!(typed_cell(&editor, cx), Some((1, 0)));
        cx.run_until_parked();
        cx.simulate_keystrokes("up");
        assert_eq!(typed_cell(&editor, cx), Some((1, 0)), "the line above");
        cx.run_until_parked();
        cx.simulate_keystrokes("up");
        assert_eq!(typed_cell(&editor, cx), Some((0, 0)));
        cx.run_until_parked();
        cx.simulate_keystrokes("up");
        assert_eq!(typed_cell(&editor, cx), None);
        assert_eq!(caret(&editor, cx), Caret::new(1, 5));
    }

    #[gpui::test]
    fn the_bars_add_a_row_and_a_column_at_the_end(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_a_table(cx);
        click("add-table-row-2", cx);
        click("add-table-column-2", cx);
        assert_eq!(
            cells(&editor, cx),
            [["City", "Days", ""], ["Kyoto", "4", ""], ["", "", ""]]
        );
        cx.simulate_keystrokes("secondary-z secondary-z");
        assert_eq!(cells(&editor, cx), [["City", "Days"], ["Kyoto", "4"]]);
    }

    #[gpui::test]
    fn the_menu_of_a_cell_changes_the_rows_and_columns_around_it(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_a_table(cx);
        right_click("table-cell-2-1-1", cx);
        click("table-menu-0", cx);
        assert_eq!(
            cells(&editor, cx),
            [["City", "Days"], ["", ""], ["Kyoto", "4"]]
        );
        assert!(!is_drawn("table-menu", cx));
        right_click("table-cell-2-1-1", cx);
        click("table-menu-2", cx);
        right_click("table-cell-2-0-0", cx);
        click("table-menu-5", cx);
        assert_eq!(cells(&editor, cx), [["Days"], ["4"]]);
        // The last column can't go.
        right_click("table-cell-2-0-0", cx);
        assert!(!is_drawn("table-menu-5", cx));
        click("table-menu-6", cx);
        editor.read_with(cx, |editor, _| {
            assert!(!editor.page().blocks[2].table.as_ref().unwrap().has_header);
        });
    }

    #[gpui::test]
    fn the_tab_of_the_typed_cell_opens_its_menu_and_keeps_the_text(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_a_table(cx);
        click("table-cell-2-1-1", cx);
        cx.simulate_input(" nights");
        click("table-column-handle", cx);
        assert!(is_drawn("table-menu", cx));
        assert_eq!(cells(&editor, cx)[1][1], "4 nights");
        cx.simulate_keystrokes("escape");
        assert!(!is_drawn("table-menu", cx));
    }

    #[gpui::test]
    fn a_handle_selects_its_row_or_column_and_shows_only_their_actions(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_a_table(cx);
        click("table-cell-2-1-1", cx);
        click("table-row-handle", cx);
        assert!(is_drawn("table-menu-2", cx), "Delete row");
        assert!(!is_drawn("table-menu-5", cx), "no Delete column");
        let selected = |row: usize, column: usize, cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| {
                let table = editor.page().blocks[2].id;
                editor.is_selected_by_handle(table, row, None)
                    || editor.is_selected_by_handle(table, row, Some(column))
            })
        };
        assert!(selected(1, 0, cx) && selected(1, 1, cx));
        assert!(!selected(0, 1, cx));
        click("table-menu-2", cx);
        assert_eq!(cells(&editor, cx), [["City", "Days"]]);
        click("table-cell-2-0-0", cx);
        click("table-column-handle", cx);
        assert!(is_drawn("table-menu-5", cx), "Delete column");
        assert!(!is_drawn("table-menu-2", cx), "no Delete row");
        assert!(!is_drawn("table-menu-6", cx), "no header row");
        assert!(selected(0, 0, cx) && !selected(0, 1, cx));
        cx.simulate_keystrokes("escape");
        assert!(!selected(0, 0, cx));
    }

    #[gpui::test]
    fn a_full_table_says_why_it_takes_no_more_rows(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_a_table(cx);
        editor.update(cx, |editor, cx| {
            let table = editor.page().blocks[2].id;
            for _ in 0..MAX_TABLE_SIDE {
                editor.change_table(table, TableChange::InsertRow(2), cx);
            }
            let rows = editor.page().table(table).unwrap().row_count();
            assert_eq!(rows, MAX_TABLE_SIDE);
            assert!(editor.notice.is_some());
        });
    }

    #[gpui::test]
    fn a_table_of_many_columns_scrolls_to_the_typed_one(cx: &mut TestAppContext) {
        let wide: Vec<&str> = vec!["x"; 20];
        let (editor, cx) = page_with(cx, &[&wide]);
        cx.run_until_parked();
        editor.update(cx, |editor, cx| {
            let place = TableCellPlace {
                block: editor.page().blocks[2].id,
                row: 0,
                column: 19,
            };
            assert!(editor.edit_table_cell(place, cx));
            let scrolled = editor.table_block_scroll(place.block);
            assert!(scrolled > px(0.));
            assert_eq!(scrolled, editor.hidden_table_width(place.block));
        });
    }

    #[gpui::test]
    fn enter_on_a_selected_table_types_in_it_and_backspace_deletes_it(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_a_table(cx);
        editor.update(cx, |editor, cx| editor.select_blocks(2, 2, cx));
        cx.simulate_keystrokes("enter");
        assert_eq!(typed_cell(&editor, cx), Some((0, 0)));
        // In the cell, Backspace is for its text only.
        cx.simulate_keystrokes("home backspace");
        assert_eq!(cells(&editor, cx).len(), 2);
        editor.update(cx, |editor, cx| editor.select_blocks(2, 2, cx));
        cx.simulate_keystrokes("backspace");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks.len(), 3);
            assert!(editor.page().blocks.iter().all(|b| b.table.is_none()));
        });
    }

    #[gpui::test]
    fn a_read_only_table_shows_its_cells_and_takes_no_typing(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Trip");
        workspace.edit_page(page, |page| page.place_table_block(1));
        let workspace = workspace.into_read_only().unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(0, 0));
        click("table-cell-1-0-0", cx);
        assert_eq!(typed_cell(&editor, cx), None);
        right_click("table-cell-1-0-0", cx);
        assert!(!is_drawn("table-menu", cx));
        assert!(!is_drawn("add-table-row-1", cx));
    }

    #[gpui::test]
    fn the_typed_text_is_kept_when_another_page_opens(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_a_table(cx);
        click("table-cell-2-1-1", cx);
        cx.simulate_input("0");
        let trip = editor.update(cx, |editor, cx| {
            let trip = editor.pane.shown_page;
            let other = editor.workspace.create_page("Other");
            editor.open_document(other, cx);
            trip
        });
        editor.read_with(cx, |editor, _| {
            let page = editor.workspace.page(trip).unwrap();
            assert_eq!(
                page.blocks[2].table.as_ref().unwrap().cell(1, 1),
                Some("40")
            );
            assert!(editor.table_cell_editing.is_none());
        });
    }
}
