//! Carrying a document between the sidebar's tree and the open document
//! (ADR 0029).
//!
//! Three drags carry a document:
//!
//! - page blocks (sub-pages, sub-databases or sub-whiteboards) dragged by
//!   their ⋮⋮ handle, one or several, without other blocks (`block_drag`);
//! - cards dragged on a whiteboard, one or the whole selection
//!   (`whiteboard_view`);
//! - a row of the sidebar's tree (`sidebar_drag`).
//!
//! Several documents carried together land side by side, in their order,
//! only where every one of them can go (`Workspace::move_pages`).
//!
//! Over the sidebar, the first two leave the page or the board: the tree
//! shows where the document would land (before, after or inside a row),
//! as when the tree itself is reorganised. The third one can leave the
//! sidebar: over an open page, a blue line shows where its page block
//! would go; over an open whiteboard, an outline shows where its card would
//! land; over an open database, the database lights up, as the page would
//! become its last row.
//!
//! While a document is carried, the hidden sidebar opens at the window's
//! left edge, as it does on hover (otherwise a pressed button never opens
//! it). Where nothing is drawn, the core refuses the move (see
//! `Workspace::can_move_page` and the `placing` module of the core): a
//! document inside itself or its sub-documents, a database row, a database
//! or a whiteboard made a row. Releasing there changes nothing. Each drop
//! is one undo step; Escape cancels.

use std::time::Duration;

use atelier_core::{BlockPlace, CanvasPoint, DocumentId, PagePlace};
use gpui::{AnyElement, Context, Pixels, Point, Task, div, prelude::*, px};

use super::drag_label::drag_label;
use super::sidebar_drag::SidebarPlace;
use super::{Editor, displayed_icon, displayed_title};
use crate::theme;

/// How long the mouse stays on a folded row of the tree before it unfolds.
pub(super) const UNFOLD_DELAY: Duration = Duration::from_millis(600);

/// Where a carried document would land if released now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum DocumentDrop {
    /// In the sidebar's tree.
    Tree(PagePlace),
    /// Among the sidebar's favourites, before the one at this index: the
    /// document stays where it is.
    Favourites(usize),
    /// In the open page, its page block at this place.
    Page(BlockPlace),
    /// On the open whiteboard, its card's corner at this point.
    Whiteboard(CanvasPoint),
    /// In the open database, as its last row.
    Database,
}

impl From<SidebarPlace> for DocumentDrop {
    fn from(place: SidebarPlace) -> Self {
        match place {
            SidebarPlace::Tree(place) => Self::Tree(place),
            SidebarPlace::Favourites(index) => Self::Favourites(index),
        }
    }
}

impl DocumentDrop {
    /// The drop as the haptic feedback follows it: on a whiteboard, the
    /// card goes anywhere under the pointer, so only reaching the
    /// whiteboard counts, not each new corner.
    pub(super) fn feedback_target(self) -> Self {
        match self {
            Self::Whiteboard(_) => Self::Whiteboard(CanvasPoint::default()),
            other => other,
        }
    }
}

/// The tree's row waiting to unfold under a carried document.
pub(super) struct PendingUnfold {
    /// The row that will unfold.
    page: DocumentId,
    /// The wait; dropping it cancels the unfolding.
    _timer: Task<()>,
}

impl Editor {
    /// Whether the window point `position` is over the sidebar, as it shows
    /// now (pinned, or floating and open).
    pub(super) fn pointer_is_on_sidebar(&self, position: Point<Pixels>) -> bool {
        let layout = self.sidebar_motion.layout();
        let pointer_x = f32::from(position.x);
        pointer_x >= layout.panel_left && pointer_x <= layout.panel_left + layout.panel_width
    }

    /// Whether a drag carries a document now: what lets the hidden sidebar
    /// open while the button is held.
    pub(super) fn carries_document(&self) -> bool {
        !self.carried_documents().is_empty()
    }

    /// The documents being carried, once the mouse moved: a row of the
    /// tree, page blocks or a whiteboard's cards. Empty when none is.
    pub(super) fn carried_documents(&self) -> Vec<DocumentId> {
        if let Some(document) = self.sidebar_carried_document() {
            return vec![document];
        }
        let from_page = self.block_drag_documents();
        if !from_page.is_empty() {
            return from_page;
        }
        self.card_press_documents()
    }

    /// Where the carried document would land in the tree, whatever drag
    /// carries it.
    pub(super) fn tree_drop_place(&self) -> Option<PagePlace> {
        self.sidebar_drag_tree_place()
            .or_else(|| self.block_drag_tree_place())
            .or_else(|| self.card_press_tree_place())
    }

    /// Where the carried documents would land among the favourites,
    /// whatever drag carries them: before the favourite at this index.
    pub(super) fn favourites_drop_index(&self) -> Option<usize> {
        match self.sidebar_drag_drop() {
            Some(DocumentDrop::Favourites(index)) => Some(index),
            _ => self
                .block_drag_favourites_index()
                .or_else(|| self.card_press_favourites_index()),
        }
    }

    /// Where `document`, dragged from the tree, would land in the open
    /// document with the mouse at `position`. `None` where the core refuses
    /// it.
    pub(super) fn open_document_drop_at(
        &self,
        document: DocumentId,
        position: Point<Pixels>,
    ) -> Option<DocumentDrop> {
        if let Some(view) = &self.pane.whiteboard {
            if !self
                .workspace
                .can_move_page_onto_whiteboard(document, view.id)
            {
                return None;
            }
            let canvas = view.canvas_bounds()?;
            let under_pointer = view.camera.to_canvas(position, canvas);
            // The card is centred on the pointer, its corner on the grid.
            let corner = CanvasPoint::new(
                under_pointer.x - theme::WHITEBOARD_CARD_WIDTH / 2.,
                under_pointer.y - theme::WHITEBOARD_CARD_HEIGHT / 2.,
            )
            .on_grid();
            return Some(DocumentDrop::Whiteboard(corner));
        }
        let open_document = self.pane.shown_page;
        if self.page().is_database() {
            return self
                .workspace
                .can_move_page_into_database(document, open_document)
                .then_some(DocumentDrop::Database);
        }
        if !self
            .workspace
            .can_move_page_into_page(document, open_document)
        {
            return None;
        }
        let before = self.drop_index_at(position)?;
        // The page block takes the level of the block under the line.
        let depth = self
            .page()
            .blocks
            .get(before)
            .map_or(0, |below| below.depth);
        Some(DocumentDrop::Page(BlockPlace { before, depth }))
    }

    /// Drops `document` at `drop`, as one undo step. A document that lands
    /// in the open document unfolds it in the tree, so it shows there.
    pub(super) fn drop_document(
        &mut self,
        document: DocumentId,
        drop: DocumentDrop,
        cx: &mut Context<Self>,
    ) {
        match drop {
            DocumentDrop::Tree(place) => return self.move_page_in_tree(document, place, cx),
            DocumentDrop::Favourites(index) => {
                return self.add_to_favourites_at(&[document], index, cx);
            }
            _ => {}
        }
        if self.refuses_for_import(document) {
            return cx.notify();
        }
        let open_document = self
            .pane
            .whiteboard
            .as_ref()
            .map_or(self.pane.shown_page, |view| view.id);
        let moved = self.change_page_tree(
            |workspace| match drop {
                DocumentDrop::Page(place) => {
                    workspace.move_page_into_page(document, open_document, place)
                }
                DocumentDrop::Whiteboard(corner) => {
                    workspace.move_page_onto_whiteboard(document, open_document, corner)
                }
                DocumentDrop::Database => {
                    workspace.move_page_into_database(document, open_document)
                }
                DocumentDrop::Tree(_) | DocumentDrop::Favourites(_) => false,
            },
            cx,
        );
        if moved && !self.expanded_in_sidebar.contains(&open_document) {
            self.toggle_in_sidebar(open_document, cx);
        }
        cx.notify();
    }

    /// Follows the place the carried document would take in the tree: a
    /// folded row it would go inside unfolds after a moment.
    pub(super) fn follow_tree_place(&mut self, place: Option<PagePlace>, cx: &mut Context<Self>) {
        let Some(PagePlace::Inside(target)) = place else {
            self.pending_unfold = None;
            return;
        };
        if self
            .pending_unfold
            .as_ref()
            .is_some_and(|pending| pending.page == target)
        {
            return;
        }
        let has_hidden_children = !self.expanded_in_sidebar.contains(&target)
            && self
                .workspace
                .info(target)
                .is_some_and(|info| !info.children.is_empty());
        if !has_hidden_children {
            self.pending_unfold = None;
            return;
        }
        let timer = cx.spawn(async move |editor, cx| {
            cx.background_executor().timer(UNFOLD_DELAY).await;
            editor
                .update(cx, |editor, cx| {
                    let still_there = editor.tree_drop_place() == Some(PagePlace::Inside(target));
                    if still_there && !editor.expanded_in_sidebar.contains(&target) {
                        editor.toggle_in_sidebar(target, cx);
                    }
                })
                .ok();
        });
        self.pending_unfold = Some(PendingUnfold {
            page: target,
            _timer: timer,
        });
    }

    // --- Drawing ------------------------------------------------------------

    /// The carried document's icon and title, following the pointer: always
    /// for a row of the tree, over the sidebar for a page block or a card
    /// (elsewhere, the block or the card itself shows the drag).
    pub(super) fn render_document_drag_label(&self, cx: &gpui::App) -> Option<AnyElement> {
        let (documents, position) = self
            .sidebar_drag_label_place()
            .or_else(|| self.block_drag_label_place())
            .or_else(|| self.card_press_label_place())?;
        let info = self.workspace.info(*documents.first()?);
        let first_title = displayed_title(info.map_or("", |info| info.title.as_str()));
        // Several documents: the first one's title, and how many others.
        let title = match documents.len() {
            1 => first_title.to_string(),
            count => format!("{first_title} + {}", count - 1),
        };
        Some(drag_label(
            Some(displayed_icon(info).into_any_element()),
            title,
            position,
            cx,
        ))
    }

    /// Over an open database, while a page from the tree would become its
    /// row: an outline around the database.
    pub(super) fn render_database_drop_outline(&self, cx: &gpui::App) -> Option<AnyElement> {
        (self.sidebar_drag_drop() == Some(DocumentDrop::Database)).then(|| {
            div()
                .debug_selector(|| "database-drop-outline".to_string())
                .absolute()
                .inset_0()
                .rounded(px(theme::PAGE_CORNER_RADIUS))
                .border_2()
                .border_color(theme::palette(cx).accent)
                .into_any_element()
        })
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Block, BlockKind, Caret, DocumentKind, Workspace};
    use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, point};

    use super::*;
    use crate::editor::sidebar_motion::SidebarMotion;
    use crate::editor::test_support::{handle_of_block, is_drawn, open_editor_on, point_in_row};
    use crate::haptics::{HapticFeedback, HapticRecorder};

    const IN_THE_TOP: f32 = 0.1;
    const IN_THE_MIDDLE: f32 = 0.5;
    const UPPER_HALF: f32 = 0.25;

    /// The documents of [`home_and_archive`].
    struct Documents {
        home: DocumentId,
        archive: DocumentId,
        kyoto: DocumentId,
        cities: DocumentId,
        board: DocumentId,
    }

    /// Top-level pages "Home" and "Archive". Home, open, holds "a", the
    /// sub-page "Kyoto", the sub-database "Cities", the sub-whiteboard
    /// "Board", then "b" (blocks 1 to 5).
    fn home_and_archive(
        cx: &mut TestAppContext,
    ) -> (Entity<Editor>, &mut VisualTestContext, Documents) {
        let mut workspace = Workspace::new();
        let home = workspace.create_page("Home");
        let archive = workspace.create_page("Archive");
        workspace.edit_page(home, |page| page.blocks[1].text = "a".into());
        let kyoto = workspace.create_sub_page(home, 1, "Kyoto").unwrap();
        let cities = workspace.create_sub_database(home, 2, "Cities").unwrap();
        let board = workspace.create_sub_whiteboard(home, 3, "Board").unwrap();
        workspace.edit_page(home, |page| {
            page.blocks.push(Block::new(BlockKind::Paragraph, "b"));
        });
        let (editor, cx) = open_editor_on(cx, workspace, home, Caret::new(1, 0));
        let documents = Documents {
            home,
            archive,
            kyoto,
            cities,
            board,
        };
        (editor, cx, documents)
    }

    fn point_on_row(
        editor: &Entity<Editor>,
        page: DocumentId,
        share_down: f32,
        cx: &mut VisualTestContext,
    ) -> Point<Pixels> {
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let rows = editor.sidebar_row_bounds.borrow();
            let row = rows
                .iter()
                .find(|row| row.page == page)
                .expect("the row is drawn");
            point(
                row.bounds.center().x,
                row.bounds.top() + row.bounds.size.height * share_down,
            )
        })
    }

    fn press(at: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    }

    fn move_to(at: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    }

    fn release(at: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    }

    /// Presses the handle of the block at `block_index` and moves the mouse
    /// to `share_down` of the row of `target` in the tree.
    fn drag_block_to_row(
        editor: &Entity<Editor>,
        block_index: usize,
        target: DocumentId,
        share_down: f32,
        cx: &mut VisualTestContext,
    ) -> Point<Pixels> {
        let handle = handle_of_block(editor, block_index, cx);
        press(handle, cx);
        // Through the page first, as a real drag does.
        move_to(handle + point(px(0.), px(20.)), cx);
        let on_row = point_on_row(editor, target, share_down, cx);
        move_to(on_row, cx);
        on_row
    }

    fn roots(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<DocumentId> {
        editor.read_with(cx, |editor, _| editor.workspace.root_documents().to_vec())
    }

    fn children(
        editor: &Entity<Editor>,
        page: DocumentId,
        cx: &mut VisualTestContext,
    ) -> Vec<DocumentId> {
        editor.read_with(cx, |editor, _| {
            editor.workspace.info(page).unwrap().children.clone()
        })
    }

    fn unfold(editor: &Entity<Editor>, page: DocumentId, cx: &mut VisualTestContext) {
        editor.update(cx, |editor, cx| {
            editor.expanded_in_sidebar.insert(page);
            cx.notify();
        });
        cx.run_until_parked();
    }

    fn make_sidebar_float(editor: &Entity<Editor>, cx: &mut VisualTestContext) {
        editor.update(cx, |editor, cx| {
            editor.sidebar_motion = SidebarMotion::floating_at_rest();
            cx.notify();
        });
        cx.run_until_parked();
    }

    // --- From the page to the tree ------------------------------------------

    #[gpui::test]
    fn a_sub_page_dragged_onto_a_row_goes_inside_it(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        let end = drag_block_to_row(&editor, 2, documents.archive, IN_THE_MIDDLE, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.sidebar_drop_mark(documents.archive),
                Some(super::super::sidebar_drag::RowDropMark::Inside),
                "the row lights up"
            );
            assert_eq!(editor.drop_line_depth(2), None, "no line in the page");
        });
        assert!(is_drawn("drag-label", cx), "the label follows the pointer");
        release(end, cx);
        assert_eq!(children(&editor, documents.archive, cx), [documents.kyoto]);
        assert_eq!(
            children(&editor, documents.home, cx),
            [documents.cities, documents.board],
            "its page block left the page"
        );
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.validate(), Ok(()));
            assert!(editor.expanded_in_sidebar.contains(&documents.archive));
        });
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(
            children(&editor, documents.home, cx),
            [documents.kyoto, documents.cities, documents.board],
            "one undo puts it back"
        );
        assert_eq!(children(&editor, documents.archive, cx), []);
    }

    #[gpui::test]
    fn a_sub_database_and_a_sub_whiteboard_go_next_to_a_row(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        let end = drag_block_to_row(&editor, 3, documents.archive, IN_THE_TOP, cx);
        release(end, cx);
        assert_eq!(
            roots(&editor, cx),
            [documents.home, documents.cities, documents.archive]
        );
        let end = drag_block_to_row(&editor, 3, documents.home, IN_THE_TOP, cx);
        release(end, cx);
        assert_eq!(
            roots(&editor, cx),
            [
                documents.board,
                documents.home,
                documents.cities,
                documents.archive
            ]
        );
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.validate(), Ok(()));
        });
    }

    #[gpui::test]
    fn the_floating_sidebar_takes_a_dragged_sub_page(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        make_sidebar_float(&editor, cx);
        let end = drag_block_to_row(&editor, 2, documents.archive, IN_THE_MIDDLE, cx);
        release(end, cx);
        assert_eq!(children(&editor, documents.archive, cx), [documents.kyoto]);
    }

    #[gpui::test]
    fn a_sub_page_never_goes_into_itself(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        unfold(&editor, documents.home, cx);
        let end = drag_block_to_row(&editor, 2, documents.kyoto, IN_THE_MIDDLE, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.tree_drop_place(), None, "no mark");
            assert_eq!(editor.drop_line_depth(2), None);
        });
        release(end, cx);
        assert_eq!(
            children(&editor, documents.home, cx),
            [documents.kyoto, documents.cities, documents.board],
            "nothing moved, in the page either"
        );
    }

    #[gpui::test]
    fn a_page_block_dragged_with_other_blocks_stays_in_the_page(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        editor.update(cx, |editor, cx| editor.select_blocks(1, 2, cx));
        let end = drag_block_to_row(&editor, 2, documents.archive, IN_THE_MIDDLE, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.tree_drop_place(), None, "the tree takes no blocks");
        });
        release(end, cx);
        assert_eq!(children(&editor, documents.archive, cx), []);
        assert_eq!(roots(&editor, cx), [documents.home, documents.archive]);
    }

    #[gpui::test]
    fn escape_cancels_a_drag_to_the_tree(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        let end = drag_block_to_row(&editor, 2, documents.archive, IN_THE_MIDDLE, cx);
        cx.simulate_keystrokes("escape");
        release(end, cx);
        assert_eq!(children(&editor, documents.archive, cx), []);
        assert_eq!(
            children(&editor, documents.home, cx),
            [documents.kyoto, documents.cities, documents.board]
        );
    }

    #[gpui::test]
    fn back_in_the_page_the_block_drag_goes_on(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        drag_block_to_row(&editor, 2, documents.archive, IN_THE_MIDDLE, cx);
        let from = handle_of_block(&editor, 2, cx);
        let above_b = point_in_row(&editor, 5, UPPER_HALF, from, 0., cx);
        move_to(above_b, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.tree_drop_place(), None);
            assert_eq!(editor.drop_line_depth(5), Some(0), "the line is back");
        });
        release(above_b, cx);
        editor.read_with(cx, |editor, _| {
            let blocks = &editor.page().blocks;
            assert_eq!(blocks[4].kind.linked_page(), Some(documents.kyoto));
            assert_eq!(blocks[5].text, "b");
        });
        assert_eq!(children(&editor, documents.archive, cx), []);
    }

    // --- From a whiteboard to the tree --------------------------------------

    /// Opens "Board" (holding a card "Paris" at the origin) from "Home".
    fn open_board(
        editor: &Entity<Editor>,
        documents: &Documents,
        cx: &mut VisualTestContext,
    ) -> DocumentId {
        let paris = editor.update(cx, |editor, cx| {
            let paris = editor
                .workspace
                .create_on_whiteboard(
                    documents.board,
                    DocumentKind::Page,
                    "Paris",
                    CanvasPoint::new(400., 200.),
                )
                .unwrap();
            editor.open_document(documents.board, cx);
            paris
        });
        cx.run_until_parked();
        paris
    }

    #[gpui::test]
    fn a_card_dragged_onto_a_row_leaves_the_board(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        let paris = open_board(&editor, &documents, cx);
        let card = cx.debug_bounds("whiteboard-card-0").unwrap().center();
        press(card, cx);
        move_to(card + point(px(30.), px(0.)), cx);
        let on_archive = point_on_row(&editor, documents.archive, IN_THE_MIDDLE, cx);
        move_to(on_archive, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.tree_drop_place(),
                Some(PagePlace::Inside(documents.archive))
            );
        });
        release(on_archive, cx);
        assert_eq!(children(&editor, documents.archive, cx), [paris]);
        assert_eq!(children(&editor, documents.board, cx), []);
        editor.read_with(cx, |editor, _| {
            assert!(editor.shows_whiteboard(), "the board stays open");
        });
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(children(&editor, documents.board, cx), [paris]);
        editor.read_with(cx, |editor, _| {
            let board = editor.workspace.whiteboard(documents.board).unwrap();
            assert_eq!(
                board.elements[0].frame.origin,
                CanvasPoint::new(400., 200.),
                "back at its place"
            );
            assert!(editor.shows_whiteboard());
        });
    }

    /// The middle of the "Favourites" heading, where carried documents
    /// become favourites at the end of the list.
    fn favourites_heading(cx: &mut VisualTestContext) -> Point<Pixels> {
        cx.run_until_parked();
        cx.debug_bounds("favourites-heading")
            .expect("the heading is drawn")
            .center()
    }

    #[gpui::test]
    fn a_page_block_dropped_on_the_favourites_becomes_one_and_stays(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        let handle = handle_of_block(&editor, 2, cx);
        press(handle, cx);
        move_to(handle + point(px(0.), px(20.)), cx);
        let heading = favourites_heading(cx);
        move_to(heading, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.favourites_drop_index(), Some(0));
            assert_eq!(editor.tree_drop_place(), None);
        });
        release(heading, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.favourites(), vec![documents.kyoto]);
            assert_eq!(
                editor.page().blocks[2].kind.linked_page(),
                Some(documents.kyoto),
                "still in its page"
            );
        });
    }

    #[gpui::test]
    fn a_card_dropped_on_the_favourites_becomes_one_and_stays(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        let paris = open_board(&editor, &documents, cx);
        let card = cx.debug_bounds("whiteboard-card-0").unwrap().center();
        press(card, cx);
        move_to(card + point(px(30.), px(0.)), cx);
        let heading = favourites_heading(cx);
        move_to(heading, cx);
        release(heading, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.favourites(), vec![paris]);
            let board = editor.workspace.whiteboard(documents.board).unwrap();
            assert_eq!(
                board.elements[0].frame.origin,
                CanvasPoint::new(400., 200.),
                "still on the board, at its place"
            );
        });
        assert_eq!(children(&editor, documents.board, cx), [paris]);
    }

    #[gpui::test]
    fn escape_puts_a_dragged_card_back(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        let paris = open_board(&editor, &documents, cx);
        let card = cx.debug_bounds("whiteboard-card-0").unwrap().center();
        press(card, cx);
        move_to(card + point(px(30.), px(0.)), cx);
        let on_archive = point_on_row(&editor, documents.archive, IN_THE_MIDDLE, cx);
        move_to(on_archive, cx);
        cx.simulate_keystrokes("escape");
        release(on_archive, cx);
        assert_eq!(children(&editor, documents.board, cx), [paris]);
        assert_eq!(children(&editor, documents.archive, cx), []);
    }

    // --- From the tree to the open document ---------------------------------

    /// Presses the row of `page` and moves the mouse to `target`.
    fn drag_row_to(
        editor: &Entity<Editor>,
        page: DocumentId,
        target: Point<Pixels>,
        cx: &mut VisualTestContext,
    ) {
        let on_row = point_on_row(editor, page, IN_THE_MIDDLE, cx);
        press(on_row, cx);
        move_to(on_row + point(px(10.), px(0.)), cx);
        move_to(target, cx);
    }

    #[gpui::test]
    fn a_row_dropped_in_the_page_becomes_a_page_block_there(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        let from = handle_of_block(&editor, 5, cx);
        let above_b = point_in_row(&editor, 5, UPPER_HALF, from, 100., cx);
        drag_row_to(&editor, documents.archive, above_b, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.drop_line_depth(5), Some(0), "a line above \"b\"");
        });
        release(above_b, cx);
        editor.read_with(cx, |editor, _| {
            let blocks = &editor.page().blocks;
            assert_eq!(blocks[5].kind.linked_page(), Some(documents.archive));
            assert_eq!(blocks[6].text, "b");
            assert_eq!(editor.workspace.validate(), Ok(()));
        });
        assert_eq!(roots(&editor, cx), [documents.home]);
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(roots(&editor, cx), [documents.home, documents.archive]);
    }

    #[gpui::test]
    fn the_open_page_never_goes_into_itself(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        let from = handle_of_block(&editor, 5, cx);
        let above_b = point_in_row(&editor, 5, UPPER_HALF, from, 100., cx);
        drag_row_to(&editor, documents.home, above_b, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.sidebar_drag_drop(), None);
            assert_eq!(editor.drop_line_depth(5), None);
        });
        release(above_b, cx);
        assert_eq!(roots(&editor, cx), [documents.home, documents.archive]);
    }

    #[gpui::test]
    fn a_row_dropped_on_the_board_lands_where_it_is_dropped(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        open_board(&editor, &documents, cx);
        let canvas = cx.debug_bounds("whiteboard-canvas").unwrap();
        let target = canvas.center();
        drag_row_to(&editor, documents.archive, target, cx);
        assert!(is_drawn("whiteboard-drop-outline", cx));
        release(target, cx);
        editor.read_with(cx, |editor, _| {
            let view = editor.pane.whiteboard.as_ref().unwrap();
            let under_pointer = view.camera.to_canvas(target, canvas);
            let board = editor.workspace.whiteboard(documents.board).unwrap();
            let card = board
                .elements
                .iter()
                .find(|card| card.document() == Some(documents.archive))
                .expect("a card for Archive");
            assert_eq!(
                card.frame.origin,
                CanvasPoint::new(
                    under_pointer.x - theme::WHITEBOARD_CARD_WIDTH / 2.,
                    under_pointer.y - theme::WHITEBOARD_CARD_HEIGHT / 2.,
                )
                .on_grid(),
                "centred on the pointer, on the grid"
            );
            assert_eq!(editor.workspace.validate(), Ok(()));
        });
        assert!(!is_drawn("whiteboard-drop-outline", cx));
    }

    #[gpui::test]
    fn moving_a_row_around_the_board_ticks_only_on_reaching_it(cx: &mut TestAppContext) {
        let haptics = HapticRecorder::install(cx);
        let (editor, cx, documents) = home_and_archive(cx);
        open_board(&editor, &documents, cx);
        let canvas = cx.debug_bounds("whiteboard-canvas").unwrap();
        drag_row_to(&editor, documents.archive, canvas.center(), cx);
        assert_eq!(
            haptics.played().last(),
            Some(&HapticFeedback::Alignment),
            "reaching the board ticks"
        );
        haptics.clear();
        move_to(canvas.center() + point(px(40.), px(30.)), cx);
        move_to(canvas.center() - point(px(40.), px(30.)), cx);
        assert_eq!(haptics.played(), [], "the card follows the pointer freely");
        release(canvas.center(), cx);
    }

    #[gpui::test]
    fn a_page_dropped_on_an_open_database_becomes_its_row(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        editor.update(cx, |editor, cx| editor.open_document(documents.cities, cx));
        cx.run_until_parked();
        let page_area = point(px(700.), px(300.));
        drag_row_to(&editor, documents.archive, page_area, cx);
        assert!(is_drawn("database-drop-outline", cx));
        release(page_area, cx);
        assert_eq!(children(&editor, documents.cities, cx), [documents.archive]);
        assert_eq!(roots(&editor, cx), [documents.home]);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.validate(), Ok(()));
        });
    }

    #[gpui::test]
    fn a_database_or_a_whiteboard_never_becomes_a_row(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        unfold(&editor, documents.home, cx);
        editor.update(cx, |editor, cx| editor.open_document(documents.cities, cx));
        cx.run_until_parked();
        let page_area = point(px(700.), px(300.));
        drag_row_to(&editor, documents.board, page_area, cx);
        assert!(!is_drawn("database-drop-outline", cx));
        release(page_area, cx);
        assert_eq!(children(&editor, documents.cities, cx), []);
        assert_eq!(
            children(&editor, documents.home, cx),
            [documents.kyoto, documents.cities, documents.board]
        );
    }

    // --- Several documents at once ------------------------------------------

    #[gpui::test]
    fn several_page_blocks_dragged_onto_a_row_go_inside_it_in_one_undo_step(
        cx: &mut TestAppContext,
    ) {
        let (editor, cx, documents) = home_and_archive(cx);
        editor.update(cx, |editor, cx| editor.select_blocks(2, 4, cx));
        let end = drag_block_to_row(&editor, 3, documents.archive, IN_THE_MIDDLE, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.tree_drop_place(),
                Some(PagePlace::Inside(documents.archive))
            );
        });
        assert!(is_drawn("drag-label", cx));
        release(end, cx);
        assert_eq!(
            children(&editor, documents.archive, cx),
            [documents.kyoto, documents.cities, documents.board],
            "side by side, in the page's order"
        );
        assert_eq!(children(&editor, documents.home, cx), []);

        cx.simulate_keystrokes("secondary-z");
        assert_eq!(
            children(&editor, documents.home, cx),
            [documents.kyoto, documents.cities, documents.board]
        );
        assert_eq!(children(&editor, documents.archive, cx), []);
    }

    #[gpui::test]
    fn several_page_blocks_go_nowhere_one_of_them_cannot_go(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        unfold(&editor, documents.home, cx);
        editor.update(cx, |editor, cx| editor.select_blocks(2, 4, cx));
        // Cities can't go inside itself, so none of them goes.
        let end = drag_block_to_row(&editor, 2, documents.cities, IN_THE_MIDDLE, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.tree_drop_place(), None);
        });
        release(end, cx);
        assert_eq!(
            children(&editor, documents.home, cx),
            [documents.kyoto, documents.cities, documents.board]
        );
    }

    #[gpui::test]
    fn the_selected_cards_dragged_onto_a_row_all_leave_the_board(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        let paris = open_board(&editor, &documents, cx);
        let rome = editor.update(cx, |editor, cx| {
            let rome = editor
                .workspace
                .create_on_whiteboard(
                    documents.board,
                    DocumentKind::Page,
                    "Rome",
                    CanvasPoint::new(400., 400.),
                )
                .unwrap();
            cx.notify();
            rome
        });
        cx.run_until_parked();
        for card_index in ["whiteboard-card-0", "whiteboard-card-1"] {
            let center = cx.debug_bounds(card_index).unwrap().center();
            cx.simulate_click(center, Modifiers::shift());
        }
        let card = cx.debug_bounds("whiteboard-card-1").unwrap().center();
        press(card, cx);
        move_to(card + point(px(30.), px(0.)), cx);
        let on_archive = point_on_row(&editor, documents.archive, IN_THE_MIDDLE, cx);
        move_to(on_archive, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.tree_drop_place(),
                Some(PagePlace::Inside(documents.archive))
            );
        });
        release(on_archive, cx);
        assert_eq!(children(&editor, documents.archive, cx), [paris, rome]);
        assert_eq!(children(&editor, documents.board, cx), []);

        cx.simulate_keystrokes("secondary-z");
        assert_eq!(children(&editor, documents.board, cx), [paris, rome]);
    }

    // --- A page block into another page block -------------------------------

    #[gpui::test]
    fn a_page_block_dropped_on_the_middle_of_another_goes_inside_it(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        let handle = handle_of_block(&editor, 2, cx);
        press(handle, cx);
        move_to(handle + point(px(0.), px(20.)), cx);
        let on_board = point_in_row(&editor, 4, IN_THE_MIDDLE, handle, 0., cx);
        move_to(on_board, cx);
        assert!(
            is_drawn("block-drop-target-4", cx),
            "the board's block lights up"
        );
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.drop_line_depth(4), None, "no line between blocks");
            assert_eq!(editor.drop_line_depth(5), None);
        });
        release(on_board, cx);
        assert_eq!(children(&editor, documents.board, cx), [documents.kyoto]);
        assert_eq!(
            children(&editor, documents.home, cx),
            [documents.cities, documents.board]
        );

        cx.simulate_keystrokes("secondary-z");
        assert_eq!(
            children(&editor, documents.home, cx),
            [documents.kyoto, documents.cities, documents.board]
        );
    }

    #[gpui::test]
    fn the_top_of_a_page_block_still_drops_above_it(cx: &mut TestAppContext) {
        let (editor, cx, documents) = home_and_archive(cx);
        let handle = handle_of_block(&editor, 2, cx);
        press(handle, cx);
        move_to(handle + point(px(0.), px(20.)), cx);
        let top_of_board = point_in_row(&editor, 4, IN_THE_TOP, handle, 0., cx);
        move_to(top_of_board, cx);
        assert!(!is_drawn("block-drop-target-4", cx));
        release(top_of_board, cx);
        assert_eq!(
            children(&editor, documents.home, cx),
            [documents.cities, documents.kyoto, documents.board],
            "moved between the blocks"
        );
        assert_eq!(children(&editor, documents.board, cx), []);
    }
}
