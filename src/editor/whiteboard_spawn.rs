//! What goes at the end of an arrow released over nothing (ADR 0073).
//!
//! An arrow drawn from an element of a whiteboard asks for what it leads
//! to: the palette opens at its end (`PalettePurpose::SpawnAtArrow`) with
//! the elements a board can hold, and, once something is typed, the
//! documents of the workspace, each kind under its title. The chosen one is placed there, its side
//! turned to the arrow, which holds on it. Without a choice, the arrow
//! keeps its free end.

use atelier_core::{
    CanvasOffset, CanvasPoint, CanvasRect, CanvasSize, ConnectorEnd, DOCUMENT_CARD_SIZE,
    DocumentKind, ElementId, ElementKind, ElementSide, ShapeForm,
};
use gpui::{Context, Pixels, Point};

use super::Editor;
use super::page_palette::{PALETTE_LENGTH, PaletteChoice, PalettePurpose};
use super::whiteboard_tools::BoardTool;

/// The elements an arrow can lead to, with other words that find them. Those
/// of one group ([`group_of`]) follow each other.
const SPAWNED_ELEMENTS: [(BoardTool, &str); 14] = [
    (
        BoardTool::Document(DocumentKind::Page),
        "page note document",
    ),
    (
        BoardTool::Document(DocumentKind::Database),
        "db database table document",
    ),
    (
        BoardTool::Document(DocumentKind::Whiteboard),
        "whiteboard board canvas document",
    ),
    (BoardTool::Link, "link @ mention existing page document"),
    (BoardTool::Text, "text"),
    (
        BoardTool::Shape(ShapeForm::StickyNote),
        "shape sticky note paper",
    ),
    (BoardTool::Table, "simple grid"),
    (
        BoardTool::Shape(ShapeForm::Rectangle),
        "shape rectangle box",
    ),
    (BoardTool::Shape(ShapeForm::Ellipse), "shape ellipse round"),
    (BoardTool::Shape(ShapeForm::Diamond), "shape decision"),
    (BoardTool::Shape(ShapeForm::Pill), "shape start end"),
    (BoardTool::Shape(ShapeForm::Cylinder), "shape storage"),
    (BoardTool::Shape(ShapeForm::TriangleUp), "shape"),
    (BoardTool::Shape(ShapeForm::TriangleDown), "shape"),
];

/// The title of the shapes in the menu.
pub(super) const SHAPES_GROUP: &str = "Shapes";

/// The title `choice` is listed under in the menu.
pub(super) fn group_of(choice: PaletteChoice) -> &'static str {
    match choice {
        PaletteChoice::Element(BoardTool::Document(_) | BoardTool::Link) => "Documents",
        PaletteChoice::Element(BoardTool::Shape(form)) if form != ShapeForm::StickyNote => {
            SHAPES_GROUP
        }
        PaletteChoice::Element(_) => "Text and notes",
        _ => "Existing documents",
    }
}

/// Where an element of `size` goes to be held at `end` by an arrow coming
/// from `start`, and the side that holds it: the one the arrow arrives on.
fn place_at_end(
    start: CanvasPoint,
    end: CanvasPoint,
    size: CanvasSize,
) -> (CanvasRect, ElementSide) {
    let (across, down) = (end.x - start.x, end.y - start.y);
    let (side, to_corner) = if across.abs() >= down.abs() {
        let middle = -size.height / 2.;
        if across >= 0. {
            (ElementSide::Left, CanvasOffset::new(0., middle))
        } else {
            (ElementSide::Right, CanvasOffset::new(-size.width, middle))
        }
    } else {
        let middle = -size.width / 2.;
        if down >= 0. {
            (ElementSide::Top, CanvasOffset::new(middle, 0.))
        } else {
            (ElementSide::Bottom, CanvasOffset::new(middle, -size.height))
        }
    };
    let corner = end.moved_by(to_corner).on_grid();
    (CanvasRect::new(corner, size), side)
}

impl Editor {
    /// Opens the menu at the free end of `arrow`, where the pointer is.
    pub(super) fn ask_what_to_spawn(&mut self, arrow: ElementId, cx: &mut Context<Self>) {
        let pointer = self.pane.whiteboard.as_ref().and_then(|view| view.pointer);
        self.open_page_palette(PalettePurpose::SpawnAtArrow(arrow), pointer, cx);
    }

    /// Where the end of `arrow` is, in the window.
    fn end_on_screen(&self, arrow: ElementId) -> Option<Point<Pixels>> {
        let view = self.pane.whiteboard.as_ref()?;
        let path = self.workspace.whiteboard(view.id)?.connector_path(arrow)?;
        let corner = view.canvas_bounds()?.origin;
        Some(corner + view.camera.to_view(*path.last()?))
    }

    /// Opens the list of the documents a link at the free end of `arrow` can
    /// show.
    fn ask_what_to_link_at_end(&mut self, arrow: ElementId, cx: &mut Context<Self>) {
        let end = self.end_on_screen(arrow);
        self.open_page_palette(PalettePurpose::LinkAtArrow(arrow), end, cx);
    }

    /// Opens the menu at the free end of `arrow`, wherever the pointer is:
    /// the arrow was not drawn with it.
    pub(super) fn ask_what_to_spawn_at_end(&mut self, arrow: ElementId, cx: &mut Context<Self>) {
        let end = self.end_on_screen(arrow);
        self.open_page_palette(PalettePurpose::SpawnAtArrow(arrow), end, cx);
    }

    /// The lines of the menu for `query`: the elements, then the documents
    /// it finds once something is typed.
    pub(super) fn spawn_choices(&self, query: &str) -> Vec<PaletteChoice> {
        let words = query.to_lowercase();
        let elements = SPAWNED_ELEMENTS.iter().filter_map(|&(tool, other_words)| {
            let (_, name) = tool.look();
            let matches = name.to_lowercase().contains(&words) || other_words.contains(&words);
            matches.then_some(PaletteChoice::Element(tool))
        });
        let board = self.pane.whiteboard.as_ref().map(|view| view.id);
        let found = if words.is_empty() {
            Vec::new()
        } else {
            self.workspace.documents_matching(query)
        };
        let documents = found
            .into_iter()
            .filter(|&document| Some(document) != board)
            .map(PaletteChoice::Page);
        // Every element fits in the list, whatever its usual length.
        let length = PALETTE_LENGTH.max(SPAWNED_ELEMENTS.len());
        elements.chain(documents).take(length).collect()
    }

    /// Places `choice` at the free end of `arrow`, which then holds on it.
    pub(super) fn spawn_at_arrow(
        &mut self,
        arrow: ElementId,
        choice: PaletteChoice,
        cx: &mut Context<Self>,
    ) {
        if choice == PaletteChoice::Element(BoardTool::Link) {
            // Which document is asked next, at the same place.
            return self.ask_what_to_link_at_end(arrow, cx);
        }
        let Some(view) = &self.pane.whiteboard else {
            return;
        };
        let board_id = view.id;
        let Some(path) = self
            .workspace
            .whiteboard(board_id)
            .and_then(|board| board.connector_path(arrow))
        else {
            return;
        };
        let (Some(&start), Some(&end)) = (path.first(), path.last()) else {
            return;
        };
        let size = match choice {
            PaletteChoice::Element(tool) => tool.usual_size(),
            _ => DOCUMENT_CARD_SIZE,
        };
        let (frame, side) = place_at_end(start, end, size);
        match choice {
            PaletteChoice::Element(tool) => self.place_board_tool(tool, frame, cx),
            PaletteChoice::Page(document) => {
                if let Some(view) = &mut self.pane.whiteboard {
                    view.link_place = Some(frame.origin);
                }
                self.place_board_link(document, cx);
            }
            _ => return,
        }
        // What was just placed is selected. In the same undo step.
        let placed = self
            .pane
            .whiteboard
            .as_ref()
            .and_then(|view| view.selected.first().copied())
            .filter(|&placed| placed != arrow);
        if let Some(placed) = placed {
            self.workspace.edit_whiteboard(board_id, |board| {
                board.change_element(arrow, |element| {
                    if let ElementKind::Connector(connector) = &mut element.kind {
                        connector.end = ConnectorEnd::Attached {
                            element: placed,
                            side: Some(side),
                        };
                    }
                })
            });
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_group_of_the_menu_is_in_one_piece() {
        let mut groups: Vec<&str> = SPAWNED_ELEMENTS
            .iter()
            .map(|&(tool, _)| group_of(PaletteChoice::Element(tool)))
            .collect();
        groups.dedup();
        assert_eq!(groups, ["Documents", "Text and notes", "Shapes"]);
    }

    #[test]
    fn the_side_turned_to_the_arrow_is_at_its_end() {
        let size = CanvasSize::new(144., 72.);
        let start = CanvasPoint::default();
        for (end, expected) in [
            (CanvasPoint::new(360., 36.), ElementSide::Left),
            (CanvasPoint::new(-360., 36.), ElementSide::Right),
            (CanvasPoint::new(36., 360.), ElementSide::Top),
            (CanvasPoint::new(36., -360.), ElementSide::Bottom),
        ] {
            let (frame, side) = place_at_end(start, end, size);
            assert_eq!(side, expected);
            let centre = frame.centre();
            let held = match side {
                ElementSide::Left => CanvasPoint::new(frame.origin.x, centre.y),
                ElementSide::Right => CanvasPoint::new(frame.right(), centre.y),
                ElementSide::Top => CanvasPoint::new(centre.x, frame.origin.y),
                ElementSide::Bottom => CanvasPoint::new(centre.x, frame.bottom()),
            };
            assert!(held.distance_to(end) < 1., "{side:?}: {held:?}");
        }
    }
}
