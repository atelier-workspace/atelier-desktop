//! Selecting whole blocks (ADR 0010, step 2).
//!
//! Besides the text selection inside one block, the editor can select whole
//! blocks: they are highlighted, the cursor is hidden, and the keys act on
//! all of them. The selection is two block indexes (where it started, where
//! it is now); the core turns them into a group of whole branches
//! (`Page::group_between`) and does every change (`Page::delete_blocks`…).
//!
//! How it starts:
//!
//! - Escape, when there is nothing else to close or clear, selects the
//!   cursor's block;
//! - Cmd+/ (Cmd+: on a French keyboard) selects the cursor's block and
//!   opens its menu (see `block_menu`);
//! - Shift+Up or Shift+Down selects the cursor's block, then extends;
//! - dragging the mouse from one block into another;
//! - Shift+click on another block;
//! - Cmd+A when the block's text is already all selected selects every
//!   block;
//! - pressing the mouse outside any text (the margin, beside a line, between
//!   blocks, under the page) and dragging draws a rectangle:
//!   the blocks it crosses are selected (a click there leaves the
//!   selection).
//!
//! What it does: Up/Down move it, Shift+Up/Down extend it, Cmd+Shift+Up
//! and Cmd+Shift+Down move the blocks themselves (also without a selection:
//! then the cursor's block moves, and the cursor with it), Backspace and
//! Delete delete the blocks, Tab and Shift+Tab nest them, Cmd+D duplicates
//! them, Cmd+Option+0…7 turn them into another type, Cmd+C and Cmd+X copy
//! their text. Enter goes back to editing at the end of the selection;
//! Escape, a click or typing a cursor movement leave it. Typing does
//! nothing while blocks are selected.

use std::ops::Range;

use atelier_core::{
    BlockKind, Caret, DocumentId, EditKind, PagePlace, blocks_to_markdown_with_titles,
    encode_blocks,
};
use gpui::{
    AnyElement, ClipboardItem, Context, MouseDownEvent, Pixels, Point, Window, div, point,
    prelude::*, px,
};

use super::Editor;
use super::table_blocks::TableCellPlace;
use crate::theme;

/// The two ends of a block selection: block indexes in the open page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct BlockSelection {
    /// The block where the selection started; it stays selected.
    pub(super) anchor: usize,
    /// The block that Shift+Up/Down or the mouse moves.
    pub(super) focus: usize,
}

/// How far the mouse moves, button held, before a press outside the text
/// becomes a selection rectangle. Below that, it stays a plain click.
const MARQUEE_DRAG_DISTANCE: f32 = 4.;

/// A press on an empty part of the page: a click if the button is released
/// there, a selection rectangle if the mouse moves away first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PendingMarquee {
    start: Point<Pixels>,
    /// Pressed under the last block, where a click adds a paragraph.
    pub(super) is_page_tail: bool,
}

/// A selection rectangle being drawn with the mouse, from any empty part of
/// the page: where the button was pressed and where the mouse is now (window
/// coordinates).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Marquee {
    /// Where it started, held to the page's content so that it follows the
    /// scrolling.
    start: ListPoint,
    /// The mouse, on screen.
    end: Point<Pixels>,
}

/// A point of the page's content: it moves with the page.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ListPoint {
    /// Horizontal position on screen: the page never scrolls sideways.
    x: Pixels,
    /// The list item (a block's row, or the area under the last one).
    item: usize,
    /// Distance below the item's top.
    offset_y: Pixels,
}

impl Editor {
    /// The selected blocks, with their children, `None` when no block is
    /// selected (or the selection no longer fits the page).
    pub(super) fn selected_group(&self) -> Option<Range<usize>> {
        let selection = self.pane.block_selection?;
        let block_count = self.page().blocks.len();
        if selection.anchor >= block_count || selection.focus >= block_count {
            return None;
        }
        let group = self.page().group_between(selection.anchor, selection.focus);
        (!group.is_empty()).then_some(group)
    }

    /// Selects the blocks from `anchor` to `focus`. Leaves the text selection,
    /// the IME composition and the `/` menu.
    pub(super) fn select_blocks(&mut self, anchor: usize, focus: usize, cx: &mut Context<Self>) {
        self.close_fields(cx);
        self.pane.block_selection = Some(BlockSelection { anchor, focus });
        self.pane.selection_anchor = self.pane.caret.offset;
        self.pane.marked_range = None;
        self.slash_menu = None;
        cx.notify();
    }

    /// Escape with nothing else to close: selects the cursor's block (the
    /// title can't be selected).
    pub(super) fn select_caret_block(&mut self, cx: &mut Context<Self>) {
        let caret_block = self.pane.caret.block;
        if caret_block > 0 {
            self.select_blocks(caret_block, caret_block, cx);
        }
    }

    /// Shift+Up or Shift+Down: extends the selection by one visible block
    /// (or shrinks it, when moving back towards where it started). Without
    /// a block selection, the first press selects the cursor's block and the
    /// one above or below it at once (a single block is what Escape is for).
    pub(super) fn extend_block_selection(&mut self, moving_down: bool, cx: &mut Context<Self>) {
        let Some(selection) = self.pane.block_selection else {
            self.select_caret_block(cx);
            if self.pane.block_selection.is_some() {
                self.extend_block_selection(moving_down, cx);
            }
            return;
        };
        let page = self.page();
        let new_focus = if moving_down && selection.focus >= selection.anchor {
            // Growing downwards: past the children already selected.
            let group_end = page.group_between(selection.anchor, selection.focus).end;
            (group_end..page.blocks.len()).find(|&index| !page.is_hidden(index))
        } else if moving_down {
            page.next_visible(selection.focus)
        } else {
            // The title is never selected.
            page.previous_visible(selection.focus)
                .filter(|&index| index > 0)
        };
        if let Some(focus) = new_focus {
            self.select_blocks(selection.anchor, focus, cx);
        }
    }

    /// Up or Down while blocks are selected: selects the single visible
    /// block above or below. Returns `false` when no block is selected.
    pub(super) fn move_block_selection(
        &mut self,
        moving_down: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(group) = self.selected_group() else {
            return false;
        };
        let page = self.page();
        let neighbour = if moving_down {
            (group.end..page.blocks.len()).find(|&index| !page.is_hidden(index))
        } else {
            page.previous_visible(group.start)
                .filter(|&index| index > 0)
        };
        let new_block = neighbour.unwrap_or(if moving_down {
            group.end - 1
        } else {
            group.start
        });
        self.select_blocks(new_block, new_block, cx);
        true
    }

    /// Enter while blocks are selected: back to editing, at the end of the
    /// last selected text block. Returns `false` when no block is selected.
    pub(super) fn edit_after_block_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(group) = self.selected_group() else {
            return false;
        };
        // A table alone: its first cell.
        if group.len() == 1 && self.page().blocks[group.start].kind == BlockKind::Table {
            let first_cell = TableCellPlace {
                block: self.page().blocks[group.start].id,
                row: 0,
                column: 0,
            };
            if self.edit_table_cell(first_cell, cx) {
                return true;
            }
        }
        let page = self.page();
        let last_text_block = group
            .rev()
            .find(|&index| page.blocks[index].kind.has_text() && !page.is_hidden(index));
        match last_text_block {
            Some(index) => {
                let end = page.blocks[index].text.len();
                self.set_caret(Caret::new(index, end), cx);
            }
            None => self.set_caret(self.pane.caret, cx),
        }
        true
    }

    /// Backspace or Delete while blocks are selected (or "Delete" in the
    /// block menu): deletes them, and sends the sub-pages they link to the
    /// trash (`Workspace::delete_blocks`). Returns `false` when no block is
    /// selected.
    pub(super) fn delete_selected_blocks(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(group) = self.selected_group() else {
            return false;
        };
        self.start_undo_step(EditKind::Other);
        // Text blocks go, and linked sub-pages go to the trash (the core's
        // rule), all in one undo step.
        let page_id = self.pane.shown_page;
        if let Some(new_caret) = self.workspace.delete_blocks(page_id, group) {
            self.set_caret(new_caret, cx);
        }
        cx.notify();
        true
    }

    /// "Collapse to page" on the selected blocks (ADR 0028): they go into a
    /// new sub-page, which takes their place, and the new page opens,
    /// ready for its title, as with `/page`. One undo step puts everything
    /// back. Returns `false` when no block is selected (or the core refuses,
    /// in a database).
    pub(super) fn collapse_selected_blocks_to_page(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(group) = self.selected_group() else {
            return false;
        };
        self.start_undo_step(EditKind::Other);
        let page_id = self.pane.shown_page;
        let Some(new_page) = self.workspace.collapse_blocks_to_page(page_id, group) else {
            return false;
        };
        self.open_document(new_page, cx);
        true
    }

    /// Tab or Shift+Tab while blocks are selected: nests their list items
    /// and toggles, or un-nests them all.
    /// The selection stays on the same blocks (their positions don't
    /// change). Returns `false` when no block is selected.
    pub(super) fn indent_selected_blocks(&mut self, outdent: bool, cx: &mut Context<Self>) -> bool {
        let Some(group) = self.selected_group() else {
            return false;
        };
        self.start_undo_step(EditKind::Other);
        self.edit_page(|page| {
            if outdent {
                page.outdent_blocks(group)
            } else {
                page.tab_blocks(group)
            }
        });
        cx.notify();
        true
    }

    /// "Turn into…" shortcuts while blocks are selected. Returns `false` when
    /// no block is selected.
    pub(super) fn turn_selected_blocks_into(
        &mut self,
        new_kind: BlockKind,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(group) = self.selected_group() else {
            return false;
        };
        self.start_undo_step(EditKind::Other);
        self.edit_page(|page| page.turn_blocks_into(group, new_kind));
        cx.notify();
        true
    }

    /// Cmd+D: duplicates the selected blocks, or the cursor's block, right
    /// below them, and selects the copies.
    pub(super) fn duplicate_blocks(&mut self, cx: &mut Context<Self>) {
        if self.has_focused_field() {
            return;
        }
        let group = match self.selected_group() {
            Some(group) => group,
            None => self
                .page()
                .group_between(self.pane.caret.block, self.pane.caret.block),
        };
        self.start_undo_step(EditKind::Other);
        // A link to a sub-page is duplicated by copying the sub-page (with
        // its own sub-pages): the copy's link lands right after it.
        let sub_pages: Vec<DocumentId> = self.page().blocks[group.clone()]
            .iter()
            .filter_map(|block| block.kind.linked_page())
            .collect();
        let page_copies: Vec<DocumentId> = sub_pages
            .iter()
            .filter_map(|&sub_page| {
                self.workspace
                    .copy_page(sub_page, PagePlace::After(sub_page))
            })
            .collect();
        // The group now holds the copies' links too; its text blocks are
        // duplicated after it (the core leaves page links out).
        let group = group.start..group.end + page_copies.len();
        if let Some(copies) = self.edit_page(|page| page.duplicate_blocks(group)) {
            return self.select_blocks(copies.start, copies.end - 1, cx);
        }
        let copied_links: Vec<usize> = self
            .page()
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, block)| {
                block
                    .kind
                    .linked_page()
                    .is_some_and(|page| page_copies.contains(&page))
            })
            .map(|(block_index, _)| block_index)
            .collect();
        if let (Some(&first), Some(&last)) = (copied_links.first(), copied_links.last()) {
            self.select_blocks(first, last, cx);
        }
        cx.notify();
    }

    /// Cmd+Shift+Up or Cmd+Shift+Down: moves the selected blocks, or the
    /// cursor's block, above the previous sibling or below the next one,
    /// with their children (rules in the core: `Page::move_blocks_up`). The
    /// selection or the cursor follows the blocks.
    pub(super) fn move_blocks_vertically(&mut self, moving_down: bool, cx: &mut Context<Self>) {
        if self.has_focused_field() {
            return;
        }
        let selected_group = self.selected_group();
        let caret = self.pane.caret;
        let group = match &selected_group {
            Some(group) => group.clone(),
            None => self.page().group_between(caret.block, caret.block),
        };
        self.start_undo_step(EditKind::Other);
        let moved = self.edit_page(|page| {
            if moving_down {
                page.move_blocks_down(group.clone())
            } else {
                page.move_blocks_up(group.clone())
            }
        });
        let Some(moved) = moved else {
            return;
        };
        match selected_group {
            Some(_) => self.select_blocks(moved.start, moved.end - 1, cx),
            // The cursor's block leads its group: it is the group's first.
            None => self.set_caret(Caret::new(moved.start, caret.offset), cx),
        }
    }

    /// Cmd+A: the first press selects the block's text (see `select_all`),
    /// the next one every block of the page. Returns `true` if it selected
    /// every block.
    pub(super) fn select_all_blocks(&mut self, cx: &mut Context<Self>) -> bool {
        let text_all_selected = self.selected_range() == (0..self.caret_block_text().len());
        let last_block = self.page().blocks.len() - 1;
        if (self.pane.block_selection.is_none() && !text_all_selected) || last_block == 0 {
            return false;
        }
        self.select_blocks(1, last_block, cx);
        true
    }

    /// Cmd+C while blocks are selected: the clipboard gets them as Markdown
    /// (for other apps) and, beside it, as blocks (a paste in Atelier gives
    /// them back exactly). An image selected on its own is copied as the
    /// picture itself (see `image_copy`). Returns `false` when no block is
    /// selected.
    pub(super) fn copy_selected_blocks(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(group) = self.selected_group() else {
            return false;
        };
        let blocks = &self.page().blocks[group.clone()];
        if let [block] = blocks {
            let image = match block.kind {
                BlockKind::Image { image } => Some(image),
                BlockKind::LinkedImage { preview, full } => full.or(preview),
                _ => None,
            };
            let content = encode_blocks(blocks);
            if let Some(image) = image
                && self.copy_image(image, content, cx)
            {
                return true;
            }
        }
        let blocks = &self.page().blocks[group];
        cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(
            blocks_to_markdown_with_titles(blocks, &|page| self.mention_title(page)),
            encode_blocks(blocks),
        ));
        true
    }

    /// While dragging the mouse with the button held: once the mouse leaves
    /// the block where the drag started, the drag selects blocks instead of
    /// text; back in that block, it selects text again. Returns `true` when
    /// blocks are selected.
    ///
    /// A drag that started in the title stays in its text, as in a field:
    /// the title is never a selected block, so leaving it used to jump to
    /// the first block at once. Blocks are selected with the rectangle
    /// instead, from the margin or any empty part of the page.
    pub(super) fn drag_across_blocks(&mut self, mouse_y: Pixels, cx: &mut Context<Self>) -> bool {
        let start_block = self.pane.caret.block;
        if start_block == 0 {
            return false;
        }
        let Some(hovered_block) = self.block_at_y(mouse_y) else {
            return self.pane.block_selection.is_some();
        };
        if hovered_block == start_block {
            if self.pane.block_selection.take().is_some() {
                cx.notify();
            }
            return false;
        }
        let new_selection = BlockSelection {
            anchor: start_block,
            focus: hovered_block,
        };
        if self.pane.block_selection != Some(new_selection) {
            self.select_blocks(start_block, hovered_block, cx);
        }
        true
    }

    /// Mouse press in the page's margin (beside the text column): leaves
    /// the selection and starts a selection rectangle.
    pub(super) fn start_marquee(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        self.pane.block_selection = None;
        self.pane.marquee = Some(Marquee {
            start: self.list_point(event.position),
            end: event.position,
        });
        cx.notify();
    }

    /// A press in the text column, after what's under it has handled it:
    /// if it landed outside any text or control, it may become a rectangle.
    pub(super) fn on_column_mouse_down(
        &mut self,
        item_index: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        self.pane.press_became_marquee = false;
        if self.pane.pending_marquee.is_some() || self.pane.block_drag.is_some() {
            return;
        }
        if event.click_count == 1
            && !event.modifiers.shift
            && !event.modifiers.secondary(cx)
            && self.press_is_outside_content(item_index, event.position)
        {
            window.focus(&self.focus_handle, cx);
            self.pane.pending_marquee = Some(PendingMarquee {
                start: event.position,
                is_page_tail: false,
            });
        }
    }

    /// A press under the last block: nothing happens until the button is
    /// released (a click) or the mouse moves (a rectangle).
    pub(super) fn press_page_tail(&mut self, position: Point<Pixels>) {
        self.pane.press_became_marquee = false;
        self.pane.pending_marquee = Some(PendingMarquee {
            start: position,
            is_page_tail: true,
        });
    }

    /// Whether a press on this row of the page missed its text. Tables and a
    /// page's properties have their own controls and never start a rectangle.
    fn press_is_outside_content(&self, item_index: usize, position: Point<Pixels>) -> bool {
        let Some(block) = self.page().blocks.get(item_index) else {
            return false;
        };
        if item_index == 0
            && self
                .block_layout(0)
                .is_some_and(|title| position.y > title.bounds().bottom())
        {
            return false;
        }
        // A table's own controls take its presses.
        if matches!(
            block.kind,
            BlockKind::DatabaseView { .. } | BlockKind::Table
        ) {
            return false;
        }
        if matches!(block.kind, BlockKind::Page { .. }) {
            return self
                .pane
                .page_link_smudges
                .borrow()
                .get(&item_index)
                .is_some_and(|[_, title]| position.x > title.right());
        }
        self.block_layout(item_index).is_none_or(|layout| {
            !layout.bounds().contains(&position) || layout.index_for_position(position).is_err()
        })
    }

    /// The mouse moved after a press on an empty part of the page: far
    /// enough, the press becomes a rectangle. Returns `true` while it is
    /// still only a press, so that the move does nothing else.
    pub(super) fn follow_pending_marquee(
        &mut self,
        position: Point<Pixels>,
        button_is_held: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(pending) = self.pane.pending_marquee else {
            return false;
        };
        if !button_is_held {
            self.pane.pending_marquee = None;
            return false;
        }
        let moved_x = f32::from(position.x - pending.start.x);
        let moved_y = f32::from(position.y - pending.start.y);
        if moved_x.hypot(moved_y) < MARQUEE_DRAG_DISTANCE {
            return true;
        }
        self.pane.pending_marquee = None;
        self.pane.press_became_marquee = true;
        self.pane.is_selecting = false;
        // The press put the cursor in the block: no text gets selected.
        self.set_caret(self.pane.caret, cx);
        self.pane.block_selection = None;
        self.pane.marquee = Some(Marquee {
            start: self.list_point(pending.start),
            end: pending.start,
        });
        false
    }

    /// The point of the page's content now under a point of the screen: in
    /// the last drawn row that starts above it.
    fn list_point(&self, position: Point<Pixels>) -> ListPoint {
        let first_shown = self.pane.block_list.logical_scroll_top().item_ix;
        let mut found = ListPoint {
            x: position.x,
            item: first_shown,
            offset_y: px(0.),
        };
        for item in first_shown..self.pane.block_list.item_count() {
            let Some(row) = self.pane.block_list.bounds_for_item(item) else {
                break;
            };
            if item > first_shown && row.top() >= position.y {
                break;
            }
            found.item = item;
            found.offset_y = position.y - row.top();
        }
        found
    }

    /// The mouse moved, or the page scrolled, while drawing the rectangle:
    /// selects the visible blocks whose rows it crosses (never the title),
    /// or none.
    pub(super) fn update_marquee(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let end = self.list_point(position);
        let Some(marquee) = &mut self.pane.marquee else {
            return;
        };
        marquee.end = position;
        let start = marquee.start;
        // Rows are compared by their place in the page, not on screen: the
        // first one may have scrolled out of view.
        let (top, bottom) =
            if (start.item, f32::from(start.offset_y)) <= (end.item, f32::from(end.offset_y)) {
                (start, end)
            } else {
                (end, start)
            };
        let is_shown = |index: &usize| {
            !self
                .pane
                .hidden_blocks
                .get(*index)
                .copied()
                .unwrap_or(false)
        };
        let mut rows =
            (top.item.max(1)..=bottom.item.min(self.page().blocks.len() - 1)).filter(is_shown);
        let crossed = rows
            .next()
            .map(|first| (first, rows.next_back().unwrap_or(first)));
        match crossed {
            Some((first, last)) => {
                let selection = BlockSelection {
                    anchor: first,
                    focus: last,
                };
                if self.pane.block_selection != Some(selection) {
                    self.select_blocks(first, last, cx);
                }
            }
            None => self.pane.block_selection = None,
        }
        cx.notify();
    }

    /// The button was released or Escape pressed: the rectangle goes away,
    /// the blocks stay selected. Returns `false` when no rectangle was
    /// drawn.
    pub(super) fn finish_marquee(&mut self, cx: &mut Context<Self>) -> bool {
        if self.pane.marquee.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// Where a point of the page's content is on screen, held to the page's
    /// edges once it scrolled out of view.
    fn screen_y(&self, list_point: ListPoint) -> Pixels {
        let viewport = self.pane.block_list.viewport_bounds();
        match self.pane.block_list.bounds_for_item(list_point.item) {
            Some(row) => (row.top() + list_point.offset_y)
                .max(viewport.top())
                .min(viewport.bottom()),
            None if list_point.item < self.pane.block_list.logical_scroll_top().item_ix => {
                viewport.top()
            }
            None => viewport.bottom(),
        }
    }

    /// The selection rectangle, drawn over everything while the mouse drags
    /// it.
    pub(super) fn render_marquee(&self, cx: &gpui::App) -> Option<AnyElement> {
        let marquee = self.pane.marquee?;
        let start = point(marquee.start.x, self.screen_y(marquee.start));
        let left = start.x.min(marquee.end.x);
        let top = start.y.min(marquee.end.y);
        Some(
            div()
                .absolute()
                .left(left)
                .top(top)
                .w((start.x - marquee.end.x).abs())
                .h((start.y - marquee.end.y).abs())
                .bg(theme::palette(cx).block_selection())
                .border_1()
                .border_color(theme::palette(cx).accent)
                .rounded(px(2.))
                .into_any_element(),
        )
    }

    /// The block drawn at a height on screen: the last laid-out block whose
    /// text starts above `y`. Only blocks with text are laid out, so the
    /// mouse over a divider points at the block above it.
    fn block_at_y(&self, y: Pixels) -> Option<usize> {
        let layouts = self.pane.block_layouts.borrow();
        let mut found = None;
        for (index, layout) in layouts.iter().enumerate() {
            let Some(layout) = layout else { continue };
            if layout.bounds().top() <= y || found.is_none() {
                found = Some(index);
            } else {
                break;
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{BlockKind, Caret};
    use gpui::{ClipboardItem, Modifiers, MouseButton, TestAppContext};

    use super::BlockSelection;
    use crate::editor::test_support::{margin_point, open_editor, outline, point_in_block};

    const TITLE: BlockKind = BlockKind::Title;
    const TEXT: BlockKind = BlockKind::Paragraph;

    /// T / a / a1 (in a) / b / c
    const PAGE: &[(BlockKind, &str, usize)] = &[
        (TITLE, "T", 0),
        (TEXT, "a", 0),
        (TEXT, "a1", 1),
        (TEXT, "b", 0),
        (TEXT, "c", 0),
    ];

    fn texts(outline: Vec<(String, usize)>) -> Vec<String> {
        outline.into_iter().map(|(text, _)| text).collect()
    }

    #[gpui::test]
    fn escape_selects_the_cursor_block_and_a_second_escape_leaves_it(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 1));
        cx.simulate_keystrokes("escape");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(3..4));
        });
        cx.simulate_keystrokes("escape");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.block_selection, None)
        });
    }

    #[gpui::test]
    fn escape_in_the_title_selects_nothing(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(0, 1));
        cx.simulate_keystrokes("escape");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.block_selection, None)
        });
    }

    #[gpui::test]
    fn shift_down_selects_the_block_and_the_next_one_past_its_children(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("shift-down");
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.selected_group(),
                Some(1..4),
                "\"a\" with its child, and \"b\""
            );
        });
        cx.simulate_keystrokes("shift-up");
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.selected_group(),
                Some(1..3),
                "back towards where it started"
            );
        });
    }

    #[gpui::test]
    fn shift_up_never_selects_the_title(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("shift-up shift-up shift-up");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(1..3))
        });
    }

    #[gpui::test]
    fn up_and_down_move_the_selection_one_block(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        cx.simulate_keystrokes("escape down");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(4..5))
        });
        cx.simulate_keystrokes("up up");
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.selected_group(),
                Some(2..3),
                "the visible block above"
            );
        });
    }

    #[gpui::test]
    fn duplicating_a_link_to_a_sub_page_copies_the_sub_page(cx: &mut TestAppContext) {
        let mut workspace = atelier_core::Workspace::new();
        let parent = workspace.create_page("Parent");
        let child = workspace.create_sub_page(parent, 1, "Child").unwrap();
        let (editor, cx) =
            crate::editor::test_support::open_editor_on(cx, workspace, parent, Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.select_blocks(1, 1, cx));
        cx.simulate_keystrokes("secondary-d");
        let children = editor.read_with(cx, |editor, _| {
            editor.workspace.info(parent).unwrap().children.clone()
        });
        assert_eq!(children.len(), 2);
        assert_eq!(children[0], child);
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.workspace.info(children[1]).unwrap().title,
                "Child (copy)"
            );
            assert_eq!(
                editor.selected_group(),
                Some(2..3),
                "the copy's link is selected"
            );
        });
        cx.simulate_keystrokes("secondary-z");
        let children = editor.read_with(cx, |editor, _| {
            editor.workspace.info(parent).unwrap().children.clone()
        });
        assert_eq!(children, [child], "one undo step");
    }

    #[gpui::test]
    fn backspace_deletes_the_selected_blocks_and_one_undo_brings_them_back(
        cx: &mut TestAppContext,
    ) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        let before = outline(&editor, cx);
        cx.simulate_keystrokes("escape backspace");
        assert_eq!(texts(outline(&editor, cx)), ["T", "b", "c"]);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.block_selection, None);
            assert_eq!(
                editor.pane.caret,
                Caret::new(0, 1),
                "end of the block above"
            );
        });
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(outline(&editor, cx), before);
    }

    #[gpui::test]
    fn tab_nests_every_selected_list_item_and_keeps_them_selected(cx: &mut TestAppContext) {
        let bullets = &[
            (TITLE, "T", 0),
            (BlockKind::Bulleted, "a", 0),
            (BlockKind::Bulleted, "a1", 1),
            (BlockKind::Bulleted, "b", 0),
            (BlockKind::Bulleted, "c", 0),
        ];
        let (editor, cx) = open_editor(cx, bullets, Caret::new(3, 0));
        cx.simulate_keystrokes("shift-down tab");
        let depths: Vec<usize> = outline(&editor, cx)
            .into_iter()
            .map(|(_, depth)| depth)
            .collect();
        assert_eq!(depths, [0, 0, 1, 1, 1]);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(3..5))
        });
        cx.simulate_keystrokes("shift-tab");
        let depths: Vec<usize> = outline(&editor, cx)
            .into_iter()
            .map(|(_, depth)| depth)
            .collect();
        assert_eq!(depths, [0, 0, 1, 0, 0]);
    }

    #[gpui::test]
    fn tab_leaves_a_paragraph_where_it_is(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 1));
        cx.simulate_keystrokes("tab");
        assert_eq!(outline(&editor, cx)[3], ("b".to_string(), 0));
        cx.simulate_keystrokes("escape tab");
        assert_eq!(
            outline(&editor, cx)[3],
            ("b".to_string(), 0),
            "selected, too"
        );
    }

    #[gpui::test]
    fn cmd_d_duplicates_and_selects_the_copies(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("escape secondary-d");
        assert_eq!(
            texts(outline(&editor, cx)),
            ["T", "a", "a1", "a", "a1", "b", "c"]
        );
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(3..5))
        });
    }

    #[gpui::test]
    fn cmd_d_without_a_selection_duplicates_the_cursor_block(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        cx.simulate_keystrokes("secondary-d");
        assert_eq!(texts(outline(&editor, cx)), ["T", "a", "a1", "b", "b", "c"]);
    }

    #[gpui::test]
    fn turn_into_changes_every_selected_block(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        cx.simulate_keystrokes("shift-down secondary-alt-5");
        editor.read_with(cx, |editor, _| {
            let kinds: Vec<BlockKind> = editor
                .page()
                .blocks
                .iter()
                .map(|block| block.kind)
                .collect();
            assert_eq!(kinds[3..], [BlockKind::Bulleted, BlockKind::Bulleted]);
            assert_eq!(kinds[1], TEXT);
        });
    }

    #[gpui::test]
    fn typing_does_nothing_while_blocks_are_selected(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 1));
        cx.simulate_keystrokes("escape");
        cx.simulate_input("x");
        assert_eq!(texts(outline(&editor, cx)), ["T", "a", "a1", "b", "c"]);
    }

    #[gpui::test]
    fn shift_arrows_select_no_text_while_blocks_are_selected(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 1));
        cx.simulate_keystrokes("escape");
        for keys in [
            "shift-left",
            "shift-right",
            "alt-shift-left",
            "alt-shift-right",
            "secondary-shift-left",
            "secondary-shift-right",
            "shift-home",
            "shift-end",
        ] {
            cx.simulate_keystrokes(keys);
            editor.read_with(cx, |editor, _| {
                assert!(editor.selected_range().is_empty(), "{keys} selected text");
                assert_eq!(
                    editor.selected_group(),
                    Some(3..4),
                    "{keys} left the blocks"
                );
            });
        }
    }

    #[gpui::test]
    fn enter_goes_back_to_editing_at_the_end_of_the_selection(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("escape enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.block_selection, None);
            assert_eq!(
                editor.pane.caret,
                Caret::new(2, 2),
                "end of \"a1\", inside \"a\""
            );
        });
        assert_eq!(outline(&editor, cx).len(), 5, "Enter added no block");
    }

    #[gpui::test]
    fn cmd_shift_up_moves_the_cursor_block_and_the_cursor_follows(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 1));
        cx.simulate_keystrokes("secondary-shift-up");
        assert_eq!(texts(outline(&editor, cx)), ["T", "b", "a", "a1", "c"]);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.caret, Caret::new(1, 1));
            assert_eq!(editor.pane.block_selection, None);
        });
    }

    #[gpui::test]
    fn cmd_shift_down_moves_the_selected_blocks_and_keeps_them_selected(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        let before = outline(&editor, cx);
        cx.simulate_keystrokes("escape secondary-shift-down");
        assert_eq!(texts(outline(&editor, cx)), ["T", "b", "a", "a1", "c"]);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(2..4), "\"a\" and its child");
        });
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(outline(&editor, cx), before, "one undo step");
    }

    #[gpui::test]
    fn cmd_shift_up_on_the_first_block_does_nothing(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        let before = outline(&editor, cx);
        cx.simulate_keystrokes("secondary-shift-up");
        assert_eq!(outline(&editor, cx), before);
    }

    #[gpui::test]
    fn a_second_cmd_a_selects_every_block(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        cx.simulate_keystrokes("secondary-a");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.block_selection, None);
            assert_eq!(editor.selected_range(), 0..1, "first the block's text");
        });
        cx.simulate_keystrokes("secondary-a");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(1..5))
        });
    }

    #[gpui::test]
    fn cmd_c_copies_the_selected_blocks_one_line_each_with_their_indentation(
        cx: &mut TestAppContext,
    ) {
        let (_editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("shift-down secondary-c");
        let copied = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .expect("the blocks' text is in the clipboard");
        assert_eq!(copied, "a\n  a1\nb", "as Markdown, for other apps");
    }

    #[gpui::test]
    fn dragging_into_another_block_selects_blocks_and_back_selects_text(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(0, 0));
        let start = point_in_block(&editor, 1, 0., cx);
        let in_b = point_in_block(&editor, 3, 2., cx);
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(in_b, MouseButton::Left, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(1..4))
        });
        cx.simulate_mouse_move(start, MouseButton::Left, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.block_selection, None)
        });
        cx.simulate_mouse_up(start, MouseButton::Left, Modifiers::none());
    }

    #[gpui::test]
    fn shift_click_selects_the_blocks_up_to_the_clicked_one(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        let in_c = point_in_block(&editor, 4, 0., cx);
        cx.simulate_click(in_c, Modifiers::shift());
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.pane.block_selection,
                Some(BlockSelection {
                    anchor: 3,
                    focus: 4
                })
            );
        });
    }

    #[gpui::test]
    fn a_drag_from_the_title_selects_its_text_and_never_jumps_to_blocks(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        let in_title = point_in_block(&editor, 0, 0., cx);
        cx.simulate_mouse_down(in_title, MouseButton::Left, Modifiers::none());
        for step in 1..12 {
            let lower = gpui::point(in_title.x, in_title.y + gpui::px(step as f32 * 10.));
            cx.simulate_mouse_move(lower, MouseButton::Left, Modifiers::none());
            editor.read_with(cx, |editor, _| {
                assert_eq!(editor.selected_group(), None, "no block, {step} steps down");
            });
        }
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.caret.block, 0, "still in the title");
            assert_eq!(
                editor.selected_range(),
                0..1,
                "the title's text, to its end"
            );
        });
    }

    #[gpui::test]
    fn dragging_from_the_margin_selects_the_blocks_the_rectangle_crosses(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        let beside_a = margin_point(&editor, 1, 0.3, cx);
        let beside_b = margin_point(&editor, 3, 0.5, cx);
        cx.simulate_mouse_down(beside_a, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(beside_b, MouseButton::Left, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert!(editor.pane.marquee.is_some(), "the rectangle is drawn");
            assert_eq!(editor.selected_group(), Some(1..4));
        });
        cx.simulate_mouse_move(beside_a, MouseButton::Left, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(1..3), "it shrinks back");
        });
        cx.simulate_mouse_up(beside_a, MouseButton::Left, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.marquee, None);
            assert_eq!(
                editor.selected_group(),
                Some(1..3),
                "the blocks stay selected"
            );
        });
        cx.simulate_keystrokes("backspace");
        assert_eq!(
            texts(outline(&editor, cx)),
            ["T", "b", "c"],
            "and keys act on them"
        );
    }

    #[gpui::test]
    fn a_click_in_the_margin_leaves_the_block_selection(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        cx.simulate_keystrokes("escape");
        let beside_c = margin_point(&editor, 4, 0.5, cx);
        cx.simulate_click(beside_c, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.block_selection, None);
            assert_eq!(editor.pane.marquee, None);
        });
    }

    #[gpui::test]
    fn a_press_on_the_text_starts_no_rectangle(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(0, 0));
        let in_a = point_in_block(&editor, 1, 0., cx);
        cx.simulate_mouse_down(in_a, MouseButton::Left, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.marquee, None);
            assert_eq!(
                editor.pane.caret.block, 1,
                "it places the cursor, as before"
            );
        });
        cx.simulate_mouse_up(in_a, MouseButton::Left, Modifiers::none());
    }

    #[gpui::test]
    fn dragging_from_beside_short_text_selects_blocks(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        let beside_a = point_in_block(&editor, 1, 300., cx);
        let beside_b = point_in_block(&editor, 3, 300., cx);
        cx.simulate_mouse_down(beside_a, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(beside_b, MouseButton::Left, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert!(editor.pane.marquee.is_some());
            assert_eq!(editor.selected_group(), Some(1..4));
            assert_eq!(editor.selected_range().len(), 0, "no text is selected");
        });
        cx.simulate_mouse_up(beside_b, MouseButton::Left, Modifiers::none());
    }

    #[gpui::test]
    fn a_click_beside_the_text_still_puts_the_cursor_at_its_end(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        let beside_a1 = point_in_block(&editor, 2, 300., cx);
        cx.simulate_click(beside_a1, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.marquee, None);
            assert_eq!(editor.pane.block_selection, None);
            assert_eq!(editor.pane.caret, Caret::new(2, 2));
        });
    }

    #[gpui::test]
    fn a_tiny_move_during_a_click_is_not_a_rectangle(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 0));
        let beside_a = point_in_block(&editor, 1, 300., cx);
        let nearby = beside_a + gpui::point(gpui::px(2.), gpui::px(1.));
        cx.simulate_mouse_down(beside_a, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(nearby, MouseButton::Left, Modifiers::none());
        editor.read_with(cx, |editor, _| assert_eq!(editor.pane.marquee, None));
        cx.simulate_mouse_up(nearby, MouseButton::Left, Modifiers::none());
        editor.read_with(cx, |editor, _| assert_eq!(editor.pane.caret.block, 1));
    }

    #[gpui::test]
    fn dragging_from_the_text_still_selects_text(cx: &mut TestAppContext) {
        const WORDS: &[(BlockKind, &str, usize)] = &[(TITLE, "T", 0), (TEXT, "some words", 0)];
        let (editor, cx) = open_editor(cx, WORDS, Caret::new(0, 0));
        let on_text = point_in_block(&editor, 1, 2., cx);
        let further = point_in_block(&editor, 1, 30., cx);
        cx.simulate_mouse_down(on_text, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(further, MouseButton::Left, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.marquee, None);
            assert!(!editor.selected_range().is_empty());
        });
        cx.simulate_mouse_up(further, MouseButton::Left, Modifiers::none());
    }

    #[gpui::test]
    fn the_area_under_the_page_drags_a_rectangle_and_adds_nothing(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.run_until_parked();
        let under_the_page = editor.read_with(cx, |editor, _| {
            let tail = editor.pane.block_list.bounds_for_item(PAGE.len()).unwrap();
            tail.origin + gpui::point(tail.size.width / 2., gpui::px(20.))
        });
        let beside_b = point_in_block(&editor, 3, 300., cx);
        cx.simulate_mouse_down(under_the_page, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(beside_b, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(beside_b, MouseButton::Left, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.selected_group(), Some(3..5));
            assert_eq!(editor.page().blocks.len(), PAGE.len(), "no block was added");
        });
    }

    #[gpui::test]
    fn a_click_under_the_page_still_adds_a_paragraph(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.run_until_parked();
        let under_the_page = editor.read_with(cx, |editor, _| {
            let tail = editor.pane.block_list.bounds_for_item(PAGE.len()).unwrap();
            tail.origin + gpui::point(tail.size.width / 2., gpui::px(20.))
        });
        cx.simulate_click(under_the_page, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks.len(), PAGE.len() + 1);
            assert_eq!(editor.pane.caret, Caret::new(PAGE.len(), 0));
        });
    }

    #[gpui::test]
    fn selected_blocks_keep_a_gap_between_their_highlights(cx: &mut TestAppContext) {
        let (_editor, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        cx.simulate_keystrokes("escape shift-down");
        cx.run_until_parked();
        let upper = cx.debug_bounds("block-highlight-3").unwrap();
        let lower = cx.debug_bounds("block-highlight-4").unwrap();
        assert!(
            lower.top() - upper.bottom() >= gpui::px(crate::theme::BLOCK_SELECTION_MIN_GAP),
            "{upper:?} and {lower:?}"
        );
    }

    /// Bullets: a / a1 (in a) / b / c, under the title T.
    const BULLETS: &[(BlockKind, &str, usize)] = &[
        (BlockKind::Title, "T", 0),
        (BlockKind::Bulleted, "a", 0),
        (BlockKind::Todo { checked: true }, "a1", 1),
        (BlockKind::Bulleted, "b", 0),
        (BlockKind::Bulleted, "c", 0),
    ];

    #[gpui::test]
    fn blocks_copied_in_atelier_paste_back_with_their_types_and_nesting(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, BULLETS, Caret::new(1, 0));
        cx.simulate_keystrokes("escape secondary-c");
        editor.update(cx, |editor, cx| editor.set_caret(Caret::new(4, 1), cx));
        cx.simulate_keystrokes("secondary-v");
        editor.read_with(cx, |editor, _| {
            let pasted: Vec<(BlockKind, &str, usize)> = editor.page().blocks[5..]
                .iter()
                .map(|block| (block.kind, block.text.as_str(), block.depth))
                .collect();
            assert_eq!(
                pasted,
                [
                    (BlockKind::Bulleted, "a", 0),
                    (BlockKind::Todo { checked: true }, "a1", 1),
                ],
                "after \"c\", the ticked to-do still ticked"
            );
            assert_eq!(
                editor.pane.caret,
                Caret::new(6, 2),
                "at the end of the pasted blocks"
            );
        });
    }

    #[gpui::test]
    fn markdown_from_another_app_becomes_blocks(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(4, 1));
        cx.update(|_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(
                "# Plan\n- one\n  - [ ] two".into(),
            ));
        });
        cx.simulate_keystrokes("secondary-v");
        editor.read_with(cx, |editor, _| {
            let pasted: Vec<(BlockKind, &str, usize)> = editor.page().blocks[5..]
                .iter()
                .map(|block| (block.kind, block.text.as_str(), block.depth))
                .collect();
            assert_eq!(
                pasted,
                [
                    (BlockKind::Heading1, "Plan", 0),
                    (BlockKind::Bulleted, "one", 0),
                    (BlockKind::Todo { checked: false }, "two", 1),
                ]
            );
        });
    }

    #[gpui::test]
    fn one_line_of_text_is_pasted_inside_the_block(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 1));
        cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("- xyz".into())));
        cx.simulate_keystrokes("secondary-v");
        assert_eq!(texts(outline(&editor, cx)), ["T", "a", "a1", "b- xyz", "c"]);
    }

    #[gpui::test]
    fn a_paste_over_selected_blocks_goes_after_them(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("x\ny".into())));
        cx.simulate_keystrokes("escape secondary-v");
        assert_eq!(
            texts(outline(&editor, cx)),
            ["T", "a", "a1", "x", "y", "b", "c"]
        );
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.block_selection, None)
        });
    }

    #[gpui::test]
    fn cut_then_paste_moves_blocks_and_each_is_one_undo_step(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        cx.simulate_keystrokes("escape secondary-x");
        assert_eq!(texts(outline(&editor, cx)), ["T", "a", "a1", "c"]);
        editor.update(cx, |editor, cx| editor.set_caret(Caret::new(3, 1), cx));
        cx.simulate_keystrokes("secondary-v");
        assert_eq!(texts(outline(&editor, cx)), ["T", "a", "a1", "c", "b"]);
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(
            texts(outline(&editor, cx)),
            ["T", "a", "a1", "c"],
            "the paste undone"
        );
    }

    #[gpui::test]
    fn a_click_leaves_the_block_selection(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(3, 0));
        cx.simulate_keystrokes("escape");
        let in_a = point_in_block(&editor, 1, 0., cx);
        cx.simulate_click(in_a, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.block_selection, None);
            assert_eq!(editor.pane.caret.block, 1);
        });
    }
}
