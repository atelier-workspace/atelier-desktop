//! What is done to a whiteboard's selection, by its right-click menu or by
//! the keyboard (ADR 0067).
//!
//! - A right-click on an element selects it (or keeps the selection it
//!   belongs to) and opens the menu. Its first lines are for the documents
//!   among the selection: "Collapse to page" (ADR 0028), "Move to" and
//!   "Export…". The next ones are for everything: a scene, a copy, the
//!   front and the back. The last one removes.
//! - Cmd+/ (Cmd+: on a French keyboard) opens it under the last selected
//!   element, its first line highlighted: Up and Down move the highlight,
//!   Enter picks it, Escape closes the menu and keeps the selection.
//! - Delete or Backspace removes the selection, in one undo step: the
//!   documents placed on the board go to the Bin, everything else goes
//!   away.
//! - The arrow keys move the selection a little; with Shift, by a step of
//!   the grid. Holding a key is one undo step.
//! - F frames the selection, or goes back to the board's centre when
//!   nothing is selected.

use atelier_core::{
    CanvasOffset, Caret, DocumentId, EditKind, ElementId, GRID_STEP, LayerMove, PageCaret,
    PagePlace,
};
use gpui::{AnyElement, Context, Pixels, Point, point, prelude::*, px};

use super::Editor;
use super::menu::{self, Shortcut};
use super::page_palette::PalettePurpose;
use super::whiteboard_view::WhiteboardView;
use crate::theme;

/// The menu of the selection, while it is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SelectionMenu {
    /// Where its top-left corner is, in the window.
    position: Point<Pixels>,
    /// Its highlighted line, which Enter picks: the first one from the
    /// start when the keyboard opened the menu, none until Up or Down when
    /// the mouse did.
    highlighted_line: Option<SelectionMenuLine>,
}

/// A line of the selection's menu, in its order from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelectionMenuLine {
    CollapseToPage,
    MoveTo,
    Export,
    CreateScene,
    Duplicate,
    BringToFront,
    SendToBack,
    Remove,
}

impl SelectionMenuLine {
    /// The lines for the documents of the selection.
    const FOR_DOCUMENTS: [Self; 3] = [Self::CollapseToPage, Self::MoveTo, Self::Export];
    /// The lines for any selection.
    const FOR_ALL: [Self; 4] = [
        Self::CreateScene,
        Self::Duplicate,
        Self::BringToFront,
        Self::SendToBack,
    ];

    /// Its name for the tests and the hover, its icon and its text.
    fn look(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::CollapseToPage => (
                "card-menu-collapse-to-page",
                "icons/folder-input.svg",
                "Collapse to page",
            ),
            Self::MoveTo => ("card-menu-move-to", "icons/folder-input.svg", "Move to"),
            Self::Export => ("card-menu-export", "icons/folder-output.svg", "Export…"),
            Self::CreateScene => (
                "card-menu-create-scene",
                "icons/scenes.svg",
                "Create a scene",
            ),
            Self::Duplicate => ("card-menu-duplicate", "icons/copy-plus.svg", "Duplicate"),
            Self::BringToFront => (
                "card-menu-bring-to-front",
                "icons/bring-to-front.svg",
                "Bring to front",
            ),
            Self::SendToBack => (
                "card-menu-send-to-back",
                "icons/send-to-back.svg",
                "Send to back",
            ),
            Self::Remove => ("card-menu-move-to-bin", "icons/trash-2.svg", "Delete"),
        }
    }
}

impl WhiteboardView {
    /// The menu's lines for a selection that holds documents or not.
    fn menu_lines(holds_documents: bool) -> Vec<SelectionMenuLine> {
        let for_documents: &[SelectionMenuLine] = if holds_documents {
            &SelectionMenuLine::FOR_DOCUMENTS
        } else {
            &[]
        };
        for_documents
            .iter()
            .chain(&SelectionMenuLine::FOR_ALL)
            .copied()
            .chain([SelectionMenuLine::Remove])
            .collect()
    }
}

impl Editor {
    /// The board and what is selected on it, when the keys go there: not
    /// while a field or the sidebar's tree has the keyboard, nor from the
    /// side panel.
    pub(super) fn board_selection(&self) -> Option<(DocumentId, Vec<ElementId>)> {
        if self.keys_go_to_page() {
            return None;
        }
        let view = self.pane.whiteboard.as_ref()?;
        Some((view.id, view.selected.clone()))
    }

    /// The same, when there is something to change: `None` without a
    /// selection or in a read-only workspace.
    pub(super) fn editable_board_selection(&self) -> Option<(DocumentId, Vec<ElementId>)> {
        self.board_selection()
            .filter(|(_, selected)| !selected.is_empty() && !self.is_read_only())
    }

    // --- The menu ----------------------------------------------------------------

    /// Opens the selection's menu at `position`.
    pub(super) fn open_selection_menu(&mut self, position: Point<Pixels>) {
        if let Some(view) = &mut self.pane.whiteboard {
            view.menu = Some(SelectionMenu {
                position,
                highlighted_line: None,
            });
        }
    }

    /// Cmd+/ on a board: opens the selection's menu under the last selected
    /// element, its first line highlighted, or closes it when open. Does
    /// nothing without a selection.
    pub(super) fn toggle_card_menu_from_keyboard(&mut self, cx: &mut Context<Self>) {
        let first_line = self.selection_menu_lines().first().copied();
        let position = self.menu_position_under_selection();
        let read_only = self.is_read_only();
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        if view.menu.take().is_some() {
            return cx.notify();
        }
        let Some(position) = position.filter(|_| !read_only) else {
            return;
        };
        view.menu = Some(SelectionMenu {
            position,
            highlighted_line: first_line,
        });
        cx.notify();
    }

    /// The lines of the menu for what is selected now.
    fn selection_menu_lines(&self) -> Vec<SelectionMenuLine> {
        WhiteboardView::menu_lines(!self.selected_cards_in_card_order().is_empty())
    }

    /// Where the keyboard opens the menu: under the last selected element,
    /// at its left edge. `None` without a selection on the board, or before
    /// the canvas was drawn.
    fn menu_position_under_selection(&self) -> Option<Point<Pixels>> {
        let view = self.pane.whiteboard.as_ref()?;
        let last_selected = *view.selected.last()?;
        let bounds = self
            .workspace
            .whiteboard(view.id)?
            .bounds_of(last_selected)?;
        let canvas = view.canvas_bounds()?;
        let corner = canvas.origin + view.camera.to_view(bounds.origin);
        let height = px(bounds.size.height * view.camera.zoom);
        Some(point(corner.x, corner.y + height + px(theme::SUBMENU_GAP)))
    }

    /// Up or Down while the menu is open: highlights the line below
    /// (`moving_down`) or above, the first or the last one when none was.
    /// Returns `false` when the menu isn't open (or a field has the
    /// keyboard).
    pub(super) fn move_card_menu_highlight(
        &mut self,
        moving_down: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.has_focused_field() {
            return false;
        }
        let lines = self.selection_menu_lines();
        let Some(menu) = self
            .pane
            .whiteboard
            .as_mut()
            .and_then(|view| view.menu.as_mut())
        else {
            return false;
        };
        let highlighted = menu
            .highlighted_line
            .and_then(|line| lines.iter().position(|&each| each == line));
        let next = match (highlighted, moving_down) {
            (Some(index), true) => (index + 1) % lines.len(),
            (Some(index), false) => (index + lines.len() - 1) % lines.len(),
            (None, true) => 0,
            (None, false) => lines.len() - 1,
        };
        menu.highlighted_line = lines.get(next).copied();
        cx.notify();
        true
    }

    /// Enter while the menu is open: picks its highlighted line. Returns
    /// `false` when the menu isn't open (or a field has the keyboard).
    pub(super) fn pick_highlighted_card_menu_line(&mut self, cx: &mut Context<Self>) -> bool {
        if self.has_focused_field() {
            return false;
        }
        let Some(menu) = self.pane.whiteboard.as_ref().and_then(|view| view.menu) else {
            return false;
        };
        if let Some(line) = menu.highlighted_line {
            self.pick_selection_menu_line(line, menu.position, cx);
        }
        true
    }

    /// Does what `line` of the menu opened at `position` says.
    fn pick_selection_menu_line(
        &mut self,
        line: SelectionMenuLine,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = &mut self.pane.whiteboard {
            view.menu = None;
        }
        cx.notify();
        match line {
            SelectionMenuLine::CollapseToPage => self.collapse_selected_cards_to_page(cx),
            SelectionMenuLine::MoveTo => {
                self.open_page_palette(PalettePurpose::MoveSelectedCards, Some(position), cx);
            }
            SelectionMenuLine::Export => {
                let documents = self.selected_cards_in_card_order();
                self.open_export_dialog_for_documents(documents, cx);
            }
            SelectionMenuLine::CreateScene => self.create_board_scene(cx),
            SelectionMenuLine::Duplicate => {
                self.duplicate_on_board(cx);
            }
            SelectionMenuLine::BringToFront => {
                self.reorder_on_board(LayerMove::ToFront, cx);
            }
            SelectionMenuLine::SendToBack => {
                self.reorder_on_board(LayerMove::ToBack, cx);
            }
            SelectionMenuLine::Remove => {
                self.trash_selected_cards(cx);
            }
        }
    }

    // --- The documents of the selection ---------------------------------------------

    /// The selected cards' documents in the order of the cards (the
    /// sidebar's order), which is the order they keep when moved together.
    pub(super) fn selected_cards_in_card_order(&self) -> Vec<DocumentId> {
        match &self.pane.whiteboard {
            Some(view) => self.sub_documents_among(&view.selected),
            None => Vec::new(),
        }
    }

    /// "Collapse to page" on the selected cards (ADR 0028): their documents
    /// go into a new page, whose card takes the first card's place, and the
    /// new page opens, ready for its title. One undo step puts everything
    /// back.
    fn collapse_selected_cards_to_page(&mut self, cx: &mut Context<Self>) {
        let documents = self.selected_cards_in_card_order();
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        let board = view.id;
        if documents.is_empty() {
            return cx.notify();
        }
        view.selected.clear();
        self.start_whiteboard_undo_step(board);
        match self.workspace.collapse_cards_to_page(board, &documents) {
            Some(new_page) => self.open_document(new_page, cx),
            None => cx.notify(),
        }
    }

    /// Moves the selected cards' documents to `place`, in one undo step
    /// that brings the window back to the board: they leave the board and
    /// the selection.
    pub(super) fn move_selected_cards_to(&mut self, place: PagePlace, cx: &mut Context<Self>) {
        let Some(board) = self.pane.whiteboard.as_ref().map(|view| view.id) else {
            return;
        };
        let documents = self.selected_cards_in_card_order();
        if documents.is_empty() || documents.iter().any(|&page| self.refuses_for_import(page)) {
            return cx.notify();
        }
        self.start_whiteboard_undo_step(board);
        if self.workspace.move_pages(&documents, place) {
            if let Some(view) = &mut self.pane.whiteboard {
                view.selected.clear();
            }
            if let PagePlace::Inside(new_parent) = place
                && !self.expanded_in_sidebar.contains(&new_parent)
            {
                self.toggle_in_sidebar(new_parent, cx);
            }
        }
        cx.notify();
    }

    // --- The selection --------------------------------------------------------------

    /// Delete or Backspace on a board, or the last line of the menu: removes
    /// the selection, in one undo step that brings the window back to the
    /// board. Its documents go to the Bin. Returns `false`, doing nothing,
    /// without a selection or when a field or the sidebar's tree has the
    /// keyboard.
    pub(super) fn trash_selected_cards(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((board, selected)) = self.editable_board_selection() else {
            return false;
        };
        if let Some(view) = &mut self.pane.whiteboard {
            view.menu = None;
        }
        cx.notify();
        let documents = self.sub_documents_among(&selected);
        if documents.iter().any(|&page| self.refuses_for_import(page)) {
            return true;
        }
        self.start_whiteboard_undo_step(board);
        self.workspace.remove_from_whiteboard(board, &selected);
        self.forget_deleted_pages();
        if let Some(view) = &mut self.pane.whiteboard {
            view.selected.clear();
        }
        true
    }

    /// Escape on a board: leaves what is open or in hand, one thing at a
    /// time: the gesture, the menu or the list, the tool, then the
    /// selection. Returns `false` when there was nothing to leave.
    pub(super) fn escape_board(&mut self, cx: &mut Context<Self>) -> bool {
        if self.cancel_board_gesture(cx) {
            return true;
        }
        if self.close_board_popovers() {
            cx.notify();
            return true;
        }
        let Some(view) = &mut self.pane.whiteboard else {
            return false;
        };
        if view.tool != super::whiteboard_tools::BoardTool::Select {
            view.tool = super::whiteboard_tools::BoardTool::Select;
            cx.notify();
            return true;
        }
        if view.selected.is_empty() {
            return false;
        }
        view.selected.clear();
        cx.notify();
        true
    }

    /// Cmd+A on a board: selects everything on it. Returns `false` when the
    /// keys don't go to a board.
    pub(super) fn select_all_on_board(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((board, _)) = self.board_selection() else {
            return false;
        };
        let everything: Vec<ElementId> = self
            .workspace
            .whiteboard(board)
            .map(|board| {
                board
                    .drawing_order()
                    .iter()
                    .map(atelier_core::Drawn::id)
                    .collect()
            })
            .unwrap_or_default();
        if let Some(view) = &mut self.pane.whiteboard {
            view.selected = everything;
        }
        cx.notify();
        true
    }

    /// An arrow key on a board: moves the selection by a few units, or by a
    /// step of the grid with Shift, `across` to the right and `down`
    /// downwards (1, 0 or -1). Returns `false` without a selection.
    pub(super) fn nudge_on_board(
        &mut self,
        across: f32,
        down: f32,
        by_grid_step: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((board, selected)) = self.editable_board_selection() else {
            return false;
        };
        let distance = if by_grid_step {
            GRID_STEP
        } else {
            theme::BOARD_NUDGE
        };
        // Like typing: repeated presses are undone together.
        self.workspace.start_undo_step(
            PageCaret {
                page: board,
                caret: Caret::new(0, 0),
            },
            EditKind::Typing,
        );
        let offset = CanvasOffset::new(across * distance, down * distance);
        self.workspace
            .edit_whiteboard(board, |board| board.move_carrying_ink(&selected, offset));
        cx.notify();
        true
    }

    /// Brings the selection in front of everything, or sends it behind.
    /// Returns `false` without a selection.
    pub(super) fn reorder_on_board(
        &mut self,
        layer_move: LayerMove,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((board, selected)) = self.editable_board_selection() else {
            return false;
        };
        self.start_whiteboard_undo_step(board);
        self.workspace
            .edit_whiteboard(board, |board| board.reorder(&selected, layer_move));
        cx.notify();
        true
    }

    /// Enter on a board: types in the element selected alone (or opens its
    /// document). Returns `false` when there isn't one.
    pub(super) fn enter_on_board(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((board, selected)) = self.board_selection() else {
            return false;
        };
        let &[element] = selected.as_slice() else {
            return false;
        };
        let Some(corner) = self
            .workspace
            .whiteboard(board)
            .and_then(|board| board.element(element))
            .map(|element| element.frame.origin)
        else {
            return false;
        };
        self.open_board_element(element, corner, None, cx);
        true
    }

    /// F on a board: the view glides to the selection, whole; without one,
    /// to the board's centre.
    pub(super) fn focus_board_selection(&mut self, cx: &mut Context<Self>) {
        let Some((board, selected)) = self.board_selection() else {
            return;
        };
        let bounds = self
            .workspace
            .whiteboard(board)
            .and_then(|board| board.bounds_of_all(&selected));
        match bounds {
            Some(bounds) => self.glide_to_frame(bounds, cx),
            None => self.glide_to_board_centre(cx),
        }
    }

    // --- Drawing ------------------------------------------------------------------

    /// The selection's menu, at the pointer, while it is open.
    pub(super) fn render_card_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.pane.whiteboard.as_ref()?;
        let open_menu = view.menu?;
        let position = open_menu.position;
        let documents = self.selected_cards_in_card_order();
        let only_documents = documents.len() == view.selected.len();
        let noun = if only_documents { "card" } else { "element" };
        let title = match view.selected.len() {
            1 => format!("1 {noun}"),
            count => format!("{count} {noun}s"),
        };
        let mut groups: [gpui::Div; 3] = [menu::group(), menu::group(), menu::group()];
        for (index, line) in self.selection_menu_lines().into_iter().enumerate() {
            let is_highlighted = open_menu.highlighted_line == Some(line);
            let key = ("card-menu", index);
            let (id, icon, label) = line.look();
            let button = match line {
                SelectionMenuLine::Remove => {
                    let is_lit = is_highlighted || self.menu_hover_amount(key) >= 1.;
                    // Only documents go to the Bin: the rest goes away.
                    let label = if only_documents { "Move to Bin" } else { label };
                    menu::destructive_button(id, icon, label, Shortcut::Delete, is_lit, cx)
                }
                _ => {
                    let shortcut = match line {
                        SelectionMenuLine::Duplicate => Shortcut::of(&super::DuplicateBlocks, cx),
                        SelectionMenuLine::BringToFront => Shortcut::of(&super::MoveBlocksUp, cx),
                        SelectionMenuLine::SendToBack => Shortcut::of(&super::MoveBlocksDown, cx),
                        _ => Shortcut::None,
                    };
                    menu::button(id, icon, label, shortcut, cx)
                }
            };
            let button = button
                .debug_selector(move || id.to_string())
                .on_click(cx.listener(move |editor, _, window, cx| {
                    window.focus(&editor.focus_handle, cx);
                    editor.pick_selection_menu_line(line, position, cx);
                }))
                .when(is_highlighted, |button| button.bg(theme::palette(cx).hover));
            let button = self.with_menu_hover(button, key, cx);
            let group = match line {
                SelectionMenuLine::CollapseToPage
                | SelectionMenuLine::MoveTo
                | SelectionMenuLine::Export => 0,
                SelectionMenuLine::Remove => 2,
                _ => 1,
            };
            let filled = std::mem::replace(&mut groups[group], gpui::div());
            groups[group] = filled.child(button);
        }
        let [for_documents, for_all, removal] = groups;
        let panel = menu::panel("card-menu", cx)
            .debug_selector(|| "card-menu".to_string())
            .child(self.popover_layers(cx))
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                if let Some(view) = &mut editor.pane.whiteboard
                    && view.menu.take().is_some()
                {
                    cx.notify();
                }
            }))
            .child(menu::title(title, cx))
            .when(!documents.is_empty(), |panel| {
                panel.child(for_documents).child(menu::separator(cx))
            })
            .child(for_all)
            .child(menu::separator(cx))
            .child(removal);
        Some(menu::at_position(position, menu::fade_in("card-menu-fade", panel)).into_any_element())
    }
}
