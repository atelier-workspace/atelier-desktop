//! A click on a dot around an element: one more like it, on that side,
//! joined by an arrow (ADR 0102).
//!
//! - The dots draw an arrow when dragged (see `whiteboard_gestures`). Only
//!   clicked, they add a sibling: the core says what it is and where it goes
//!   (`Whiteboard::add_sibling`).
//! - The sibling is selected, so its own dots show and the next click goes
//!   on from it. A sticky note and a free text are written in at once, as
//!   when they are placed with their tool.
//! - Option and an arrow key do the same from the element selected alone, on
//!   the side of the arrow ([`Editor::add_sibling_of_selection`]).
//! - What has no sibling (a document, an image, a file) gets an arrow and
//!   the question of what goes at its end (see `whiteboard_spawn`).

use atelier_core::{
    CanvasOffset, Connector, ConnectorEnd, DocumentId, ElementId, ElementKind, ElementSide,
    SIBLING_GAP, ShapeForm,
};
use gpui::{Action, Context};

use super::Editor;
use super::whiteboard_text::BoardTextPlace;
use super::whiteboard_tools::BoardTool;

/// Where the end of an arrow clicked out of `side` goes, from its start.
fn away_from(side: ElementSide) -> CanvasOffset {
    match side {
        ElementSide::Top => CanvasOffset::new(0., -SIBLING_GAP),
        ElementSide::Right => CanvasOffset::new(SIBLING_GAP, 0.),
        ElementSide::Bottom => CanvasOffset::new(0., SIBLING_GAP),
        ElementSide::Left => CanvasOffset::new(-SIBLING_GAP, 0.),
    }
}

/// The action that adds a sibling on `side` of the selected element.
pub(super) fn action_adding_sibling(side: ElementSide) -> Box<dyn Action> {
    match side {
        ElementSide::Top => Box::new(super::AddSiblingAbove),
        ElementSide::Right => Box::new(super::AddSiblingRight),
        ElementSide::Bottom => Box::new(super::AddSiblingBelow),
        ElementSide::Left => Box::new(super::AddSiblingLeft),
    }
}

/// Whether an element is written in as soon as it is there.
fn is_typed_at_once(kind: &ElementKind) -> bool {
    match kind {
        ElementKind::Shape(shape) => shape.form == ShapeForm::StickyNote,
        ElementKind::Text(_) => true,
        _ => false,
    }
}

impl Editor {
    /// Adds a sibling of the element selected alone, on its `side`, as a
    /// click on its dot there. Nothing for what has no dots (an arrow, a
    /// line drawn by hand), nor while the mouse is doing something.
    pub(super) fn add_sibling_of_selection(&mut self, side: ElementSide, cx: &mut Context<Self>) {
        if self.is_read_only() {
            return;
        }
        let Some(view) = &self.pane.whiteboard else {
            return;
        };
        let (board, &[source]) = (view.id, view.selected.as_slice()) else {
            return;
        };
        let has_dots = view.gesture.is_none()
            && self
                .workspace
                .whiteboard(board)
                .and_then(|board| board.element(source))
                .is_some_and(|element| element.connector().is_none() && !element.is_section());
        if has_dots {
            self.click_arrow_dot(board, source, side, cx);
        }
    }

    /// The dot on `side` of `source` was clicked.
    pub(super) fn click_arrow_dot(
        &mut self,
        board: DocumentId,
        source: ElementId,
        side: ElementSide,
        cx: &mut Context<Self>,
    ) {
        let has_sibling = self
            .workspace
            .whiteboard(board)
            .is_some_and(|board| board.can_have_sibling(source));
        if has_sibling {
            self.add_board_sibling(board, source, side, cx);
        } else {
            self.spawn_beside(board, source, side, cx);
        }
    }

    /// Adds a sibling of `source`, in one undo step.
    fn add_board_sibling(
        &mut self,
        board: DocumentId,
        source: ElementId,
        side: ElementSide,
        cx: &mut Context<Self>,
    ) {
        let route = self.board_options.arrow_route;
        self.start_whiteboard_undo_step(board);
        let added = self
            .workspace
            .edit_whiteboard(board, |board| board.add_sibling(source, side, route))
            .flatten();
        let Some((sibling, _)) = added else {
            return cx.notify();
        };
        if let Some(view) = &mut self.pane.whiteboard {
            view.tool = BoardTool::Select;
            view.selected = vec![sibling];
        }
        self.glide_to_hidden_element(sibling, cx);
        let is_typed = self
            .workspace
            .whiteboard(board)
            .and_then(|board| board.element(sibling))
            .is_some_and(|element| is_typed_at_once(&element.kind));
        if is_typed {
            self.edit_board_text(sibling, BoardTextPlace::Element, false, true, cx);
        }
        cx.notify();
    }

    /// Draws a short arrow out of `source` and asks what goes at its end.
    fn spawn_beside(
        &mut self,
        board: DocumentId,
        source: ElementId,
        side: ElementSide,
        cx: &mut Context<Self>,
    ) {
        let Some(start) = self
            .workspace
            .whiteboard(board)
            .and_then(|board| board.anchor_of(source, side))
        else {
            return;
        };
        let arrow = Connector::new(
            ConnectorEnd::Attached {
                element: source,
                side: Some(side),
            },
            ConnectorEnd::Free(start.moved_by(away_from(side))),
            self.board_options.arrow_route,
            true,
        );
        self.start_whiteboard_undo_step(board);
        let placed = self
            .workspace
            .edit_whiteboard(board, |board| board.add_connector(arrow))
            .flatten();
        let Some(placed) = placed else {
            return cx.notify();
        };
        if let Some(view) = &mut self.pane.whiteboard {
            view.tool = BoardTool::Select;
            view.selected = vec![placed];
        }
        self.ask_what_to_spawn_at_end(placed, cx);
    }
}
