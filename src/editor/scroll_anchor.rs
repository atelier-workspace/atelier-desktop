//! Places in a page (ADR 0049): which item is at the top of the page's
//! list, named by what it shows rather than by its index, so the place
//! survives edits. Back and forward keep one per step of the history; a
//! table of contents will scroll to the anchor of a heading.

use atelier_core::ViewsOwner;
use gpui::ListOffset;

use super::{Editor, ListItem};
use crate::navigation::{AnchorTarget, ScrollAnchor, ScrollPlace};

impl Editor {
    /// The place at the top of the page in place, named by what is there.
    pub(super) fn scroll_anchor(&self) -> ScrollAnchor {
        let top = self.pane.block_list.logical_scroll_top();
        ScrollAnchor {
            target: self.anchor_target(top.item_ix),
            item_index: top.item_ix,
            offset_in_item: top.offset_in_item,
        }
    }

    /// Scrolls the page in place so that `anchor` is at its top: its
    /// target wherever it now is, or its old index when the target is
    /// gone (clamped to the list).
    pub(super) fn scroll_to_anchor(&mut self, anchor: ScrollAnchor) {
        let Some(last_item) = self.pane.listed_items.len().checked_sub(1) else {
            return;
        };
        let item_index = anchor
            .target
            .and_then(|target| self.item_of_target(target))
            .unwrap_or(anchor.item_index.min(last_item));
        self.pane.block_list.scroll_to(ListOffset {
            item_ix: item_index,
            offset_in_item: anchor.offset_in_item,
        });
        // The place wins over showing the caret, at the title.
        self.pane.reveal_caret = false;
    }

    /// Where the page in place is, to come back to it: `None` while it is a
    /// whiteboard, which keeps its own framing.
    pub(super) fn scroll_place(&self) -> Option<ScrollPlace> {
        if self.shows_whiteboard() {
            return None;
        }
        Some(ScrollPlace {
            anchor: self.scroll_anchor(),
            tables_scroll_x: self
                .pane
                .table_scroll_x
                .iter()
                .map(|(&owner, &scroll_x)| (owner, scroll_x))
                .collect(),
        })
    }

    /// Shows the page in place from `place`, once its list holds the
    /// page's items (see `sync_block_list`).
    pub(super) fn restore_scroll_place(&mut self, place: ScrollPlace) {
        self.pane.table_scroll_x = place.tables_scroll_x.into_iter().collect();
        self.scroll_to_anchor(place.anchor);
    }

    /// Coming back to the page that stayed in place under a whiteboard:
    /// its list is not rebuilt, so the place waiting is restored at once,
    /// not when the list is built. Otherwise the caret put at the title
    /// would bring the page back to its top.
    pub(super) fn restore_place_of_page_kept(&mut self) {
        if self.pane.listed_page != self.pane.shown_page || self.shows_whiteboard() {
            return;
        }
        if let Some(place) = self.pane.pending_scroll_place.take() {
            self.restore_scroll_place(place);
        }
    }

    /// What the list's item at `item_index` shows, if it can be named.
    fn anchor_target(&self, item_index: usize) -> Option<AnchorTarget> {
        match *self.pane.listed_items.get(item_index)? {
            ListItem::Block(block_id) => Some(AnchorTarget::Block(block_id)),
            ListItem::TableRow { row, .. } => Some(AnchorTarget::Row(row)),
            ListItem::GalleryLine {
                database,
                first_card,
                ..
            } => self
                .shown_rows(ViewsOwner::Database(database))
                .get(first_card)
                .map(|&row| AnchorTarget::Row(row)),
            _ => None,
        }
    }

    /// The index of the list's item showing `target`, if it is shown.
    fn item_of_target(&self, target: AnchorTarget) -> Option<usize> {
        let items = &self.pane.listed_items;
        match target {
            AnchorTarget::Block(block_id) => items
                .iter()
                .position(|item| *item == ListItem::Block(block_id)),
            AnchorTarget::Row(row) => items.iter().position(|item| match *item {
                ListItem::TableRow { row: item_row, .. } => item_row == row,
                ListItem::GalleryLine {
                    database,
                    first_card,
                    card_count,
                    ..
                } => self
                    .shown_rows(ViewsOwner::Database(database))
                    .iter()
                    .position(|&shown_row| shown_row == row)
                    .is_some_and(|card| (first_card..first_card + card_count).contains(&card)),
                _ => false,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, Workspace};
    use gpui::{ListOffset, TestAppContext, px};

    use crate::editor::test_support::open_editor_on;

    #[gpui::test]
    fn back_returns_to_the_row_opened_low_in_a_table(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        let rows: Vec<_> = (0..100)
            .map(|number| {
                workspace
                    .add_database_row(books, format!("Book {number}"))
                    .unwrap()
            })
            .collect();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        // Scrolled down to the 40th row, a little into it.
        let row_item = editor.update(cx, |editor, cx| {
            let row_item = editor
                .pane
                .listed_items
                .iter()
                .position(|item| matches!(item, super::super::ListItem::TableRow { row, .. } if *row == rows[40]))
                .unwrap();
            editor.pane.block_list.scroll_to(ListOffset {
                item_ix: row_item,
                offset_in_item: px(10.),
            });
            cx.notify();
            row_item
        });
        cx.run_until_parked();
        let left_at = editor.read_with(cx, |editor, _| editor.pane.block_list.logical_scroll_top());
        assert_eq!(
            (left_at.item_ix, left_at.offset_in_item),
            (row_item, px(10.))
        );
        editor.update(cx, |editor, cx| editor.open_document(rows[40], cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("secondary-[");
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), books);
            let top = editor.pane.block_list.logical_scroll_top();
            assert_eq!((top.item_ix, top.offset_in_item), (row_item, px(10.)));
        });
    }

    #[gpui::test]
    fn back_follows_a_row_that_moved_up(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        let rows: Vec<_> = (0..100)
            .map(|number| {
                workspace
                    .add_database_row(books, format!("Book {number}"))
                    .unwrap()
            })
            .collect();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        let is_row_40 = |item: &super::super::ListItem| matches!(item, super::super::ListItem::TableRow { row, .. } if *row == rows[40]);
        editor.update(cx, |editor, cx| {
            let row_item = editor.pane.listed_items.iter().position(is_row_40).unwrap();
            editor.pane.block_list.scroll_to(ListOffset {
                item_ix: row_item,
                offset_in_item: px(0.),
            });
            cx.notify();
        });
        cx.run_until_parked();
        editor.update(cx, |editor, cx| {
            editor.open_document(rows[40], cx);
            // Five rows above it leave the table meanwhile.
            for &row in &rows[..5] {
                editor.workspace.move_to_trash(row);
            }
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("secondary-[");
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let top = editor.pane.block_list.logical_scroll_top().item_ix;
            assert!(
                is_row_40(&editor.pane.listed_items[top]),
                "row 40 is at the top"
            );
        });
    }

    /// A page of 80 paragraphs, scrolled to its 50th block, left for
    /// another page.
    fn long_page_left_at_block_50(
        cx: &mut TestAppContext,
    ) -> (
        gpui::Entity<super::Editor>,
        &mut gpui::VisualTestContext,
        atelier_core::DocumentId,
        atelier_core::BlockId,
    ) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let other = workspace.create_page("Other");
        workspace.edit_page(notes, |page| {
            for number in 0..80 {
                page.blocks.push(atelier_core::Block::new(
                    atelier_core::BlockKind::Paragraph,
                    format!("Paragraph {number}"),
                ));
            }
        });
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.run_until_parked();
        let block_50 = editor.update(cx, |editor, cx| {
            editor.pane.block_list.scroll_to(ListOffset {
                item_ix: 50,
                offset_in_item: px(4.),
            });
            cx.notify();
            editor.page().blocks[50].id
        });
        cx.run_until_parked();
        editor.update(cx, |editor, cx| editor.open_document(other, cx));
        cx.run_until_parked();
        (editor, cx, notes, block_50)
    }

    #[gpui::test]
    fn back_follows_a_block_moved_by_blocks_added_above(cx: &mut TestAppContext) {
        let (editor, cx, notes, block_50) = long_page_left_at_block_50(cx);
        editor.update(cx, |editor, _| {
            editor.workspace.edit_page(notes, |page| {
                page.blocks.insert(
                    1,
                    atelier_core::Block::new(atelier_core::BlockKind::Paragraph, "New"),
                );
            });
        });
        cx.simulate_keystrokes("secondary-[");
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let top = editor.pane.block_list.logical_scroll_top();
            assert_eq!(top.item_ix, 51, "one block was added above");
            assert_eq!(editor.page().blocks[top.item_ix].id, block_50);
            assert_eq!(top.offset_in_item, px(4.));
        });
    }

    #[gpui::test]
    fn back_to_a_deleted_block_returns_to_its_old_place(cx: &mut TestAppContext) {
        let (editor, cx, notes, _) = long_page_left_at_block_50(cx);
        editor.update(cx, |editor, _| {
            editor.workspace.edit_page(notes, |page| {
                page.blocks.remove(50);
            });
        });
        cx.simulate_keystrokes("secondary-[");
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.block_list.logical_scroll_top().item_ix, 50);
        });
    }
}
