//! The whiteboards' behaviours driven as the user does, with the mouse and
//! the keyboard: each test goes through several of the board's modules
//! (tools, gestures, texts, menu, clipboard…), so they are here rather than
//! in one of them.

use std::time::Duration;

use atelier_core::{
    CanvasOffset, CanvasPoint, CanvasSize, Caret, ConnectorEnd, CoverPattern, DocumentDisplay,
    DocumentId, DocumentKind, ElementId, ElementKind, GRID_STEP, OptionColor, PageCover, ShapeForm,
    StrokeTool, TABLE_CELL_SIZE, Whiteboard, WhiteboardElement, Workspace,
};
use gpui::{
    ClipboardItem, Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext, point, px,
};

use super::Editor;
use super::cell_editing::OPTION_COLORS;
use super::page_palette::{PaletteChoice, PalettePurpose};
use super::test_support::{click, is_drawn, open_editor_on};
use super::whiteboard_clipboard::tests::small_image;
use super::whiteboard_pens::HandTool;
use super::whiteboard_tools::BoardTool;
use super::whiteboard_view::tests::{
    center_of_card, double_click, drag, open_board, open_cities, shift_click_card,
};
use crate::tablet_input::{PenState, PenTip};

/// The board shown, as saved.
fn saved(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Whiteboard {
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        let view = editor.pane.whiteboard.as_ref().expect("a board is shown");
        editor.workspace.whiteboard(view.id).unwrap().clone()
    })
}

/// The last element placed on the board shown.
fn last_element(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> WhiteboardElement {
    saved(editor, cx)
        .elements
        .last()
        .expect("an element")
        .clone()
}

fn selection(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<ElementId> {
    editor.read_with(cx, |editor, _| {
        editor.pane.whiteboard.as_ref().unwrap().selected.clone()
    })
}

fn tool_in_hand(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> BoardTool {
    editor.read_with(cx, |editor, _| {
        editor.pane.whiteboard.as_ref().unwrap().tool
    })
}

/// Where a point of the canvas is in the window.
fn on_screen(
    editor: &Entity<Editor>,
    place: CanvasPoint,
    cx: &mut VisualTestContext,
) -> Point<Pixels> {
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        let view = editor.board_in_any_pane().unwrap();
        view.canvas_bounds().unwrap().origin + view.camera.to_view(place)
    })
}

/// A click at a point of the canvas.
fn click_canvas(
    editor: &Entity<Editor>,
    place: CanvasPoint,
    modifiers: Modifiers,
    cx: &mut VisualTestContext,
) {
    let place = on_screen(editor, place, cx);
    cx.simulate_mouse_move(place, None, modifiers);
    cx.simulate_click(place, modifiers);
    cx.run_until_parked();
}

fn drag_canvas(
    editor: &Entity<Editor>,
    from: CanvasPoint,
    to: CanvasPoint,
    modifiers: Modifiers,
    cx: &mut VisualTestContext,
) {
    let from = on_screen(editor, from, cx);
    let to = on_screen(editor, to, cx);
    drag(from, to, modifiers, cx);
    cx.run_until_parked();
}

/// A free place of "Cities", under its cards.
const FREE: CanvasPoint = CanvasPoint { x: 180., y: 270. };

/// Puts a square at [`FREE`] (its centre), selected.
fn place_square(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> WhiteboardElement {
    cx.simulate_keystrokes("r");
    click_canvas(editor, FREE, Modifiers::none(), cx);
    last_element(editor, cx)
}

/// Points at the button of the documents, then clicks `line` of its list.
fn take_document_tool(line: &'static str, cx: &mut VisualTestContext) {
    point_at("whiteboard-documents", cx);
    point_at(line, cx);
    click(line, cx);
    cx.run_until_parked();
}

/// Moves the pointer to the middle of what `selector` names.
fn point_at(selector: &'static str, cx: &mut VisualTestContext) {
    cx.run_until_parked();
    let place = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
        .center();
    cx.simulate_mouse_move(place, None, Modifiers::none());
    cx.run_until_parked();
}

// --- Tools -----------------------------------------------------------------------

#[gpui::test]
fn a_letter_takes_a_shape_and_a_click_places_it(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    cx.simulate_keystrokes("r");
    assert_eq!(
        tool_in_hand(&editor, cx),
        BoardTool::Shape(ShapeForm::Rectangle)
    );
    let square = place_square(&editor, cx);
    assert!(
        matches!(&square.kind, ElementKind::Shape(shape) if shape.form == ShapeForm::Rectangle)
    );
    let centre = square.frame.centre();
    assert!((centre.x - FREE.x).abs() <= GRID_STEP && (centre.y - FREE.y).abs() <= GRID_STEP);
    assert_eq!(square.frame.origin, square.frame.origin.on_grid());
    assert_eq!(selection(&editor, cx), [square.id]);
    assert_eq!(tool_in_hand(&editor, cx), BoardTool::Select, "placed once");

    cx.simulate_keystrokes("secondary-z");
    assert_eq!(saved(&editor, cx).elements.len(), 3, "one undo step");
}

#[gpui::test]
fn a_shape_is_dragged_from_the_toolbar_onto_the_board(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    click("whiteboard-shapes", cx);
    cx.run_until_parked();
    let diamond = cx
        .debug_bounds("whiteboard-shape-2")
        .expect("the list is open")
        .center();
    let to = on_screen(&editor, FREE, cx);
    drag(diamond, to, Modifiers::none(), cx);
    let placed = last_element(&editor, cx);
    assert!(matches!(&placed.kind, ElementKind::Shape(shape) if shape.form == ShapeForm::Diamond));
    assert!(placed.frame.contains(FREE));
    assert!(!is_drawn("whiteboard-shape-2", cx), "the list closes");
}

#[gpui::test]
fn the_shapes_used_most_are_one_click_away(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    for (button, tool) in [
        (
            "whiteboard-quick-square",
            BoardTool::Shape(ShapeForm::Rectangle),
        ),
        (
            "whiteboard-quick-circle",
            BoardTool::Shape(ShapeForm::Ellipse),
        ),
        (
            "whiteboard-quick-shape",
            BoardTool::Shape(ShapeForm::Diamond),
        ),
    ] {
        click(button, cx);
        assert_eq!(tool_in_hand(&editor, cx), tool);
    }
    click("whiteboard-quick-arrow", cx);
    assert!(matches!(
        tool_in_hand(&editor, cx),
        BoardTool::Arrow { has_head: true, .. }
    ));
    click("whiteboard-quick-square", cx);
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    assert!(matches!(
        &last_element(&editor, cx).kind,
        ElementKind::Shape(shape) if shape.form == ShapeForm::Rectangle
    ));
}

#[gpui::test]
fn the_last_small_tool_is_the_last_shape_taken_from_the_list(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    click("whiteboard-shapes", cx);
    cx.run_until_parked();
    assert!(
        is_drawn("whiteboard-arrow-elbow", cx),
        "arrows are there too"
    );
    // The cylinder.
    click("whiteboard-shape-6", cx);
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    // A square has its own small tool: the last one doesn't change.
    cx.simulate_keystrokes("r escape");
    click("whiteboard-quick-shape", cx);
    assert_eq!(
        tool_in_hand(&editor, cx),
        BoardTool::Shape(ShapeForm::Cylinder)
    );
}

#[gpui::test]
fn a_sticky_note_is_placed_yellow_and_written_in_at_once(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    click("whiteboard-sticky-note", cx);
    assert_eq!(
        tool_in_hand(&editor, cx),
        BoardTool::Shape(ShapeForm::StickyNote)
    );
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    cx.simulate_input("Buy bread");
    cx.simulate_keystrokes("escape");
    let note = last_element(&editor, cx);
    let ElementKind::Shape(shape) = &note.kind else {
        panic!("a note is a shape: {note:?}");
    };
    assert_eq!(shape.form, ShapeForm::StickyNote);
    assert_eq!(shape.color, OptionColor::Yellow);
    assert_eq!(shape.text, "Buy bread");
    assert_eq!(note.frame.size, ShapeForm::StickyNote.default_size());

    cx.simulate_keystrokes("secondary-z");
    assert_eq!(saved(&editor, cx).elements.len(), 3, "one undo step");
}

#[gpui::test]
fn the_letter_s_takes_a_sticky_note_even_an_empty_one_stays(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    cx.simulate_keystrokes("s");
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    cx.simulate_keystrokes("escape");
    let note = last_element(&editor, cx);
    assert!(matches!(&note.kind, ElementKind::Shape(shape) if shape.form == ShapeForm::StickyNote));
    assert_eq!(selection(&editor, cx), [note.id]);
}

#[gpui::test]
fn each_tool_of_the_toolbar_has_its_key(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let arrow = editor.read_with(cx, |editor, _| BoardTool::Arrow {
        route: editor.board_options.arrow_route,
        has_head: true,
    });
    for (keys, label, tool) in [
        ("r", "R", BoardTool::Shape(ShapeForm::Rectangle)),
        ("o", "O", BoardTool::Shape(ShapeForm::Ellipse)),
        ("x", "X", arrow),
        ("t", "T", BoardTool::Text),
        ("shift-s", "⇧S", BoardTool::Section),
        ("p", "P", BoardTool::Write(HandTool::Pen)),
        ("shift-p", "⇧P", BoardTool::Write(HandTool::Pencil)),
        ("shift-t", "⇧T", BoardTool::Table),
        ("s", "S", BoardTool::Shape(ShapeForm::StickyNote)),
    ] {
        cx.simulate_keystrokes(keys);
        assert_eq!(tool_in_hand(&editor, cx), tool, "{keys}");
        let shown = editor.update(cx, |editor, cx| {
            let action = editor.action_taking(tool).expect("a key");
            crate::commands::shortcut_label(action.as_ref(), cx)
        });
        let label = label.replace(
            '⇧',
            if cfg!(target_os = "macos") {
                "⇧"
            } else {
                "Shift+"
            },
        );
        assert_eq!(shown.as_deref(), Some(label.as_str()));
        cx.simulate_keystrokes("escape");
    }
}

/// Opens the board of [`open_cities`] with a click on its row of the
/// sidebar, which leaves the keyboard on the tree.
fn open_board_from_the_sidebar(editor: &Entity<Editor>, cx: &mut VisualTestContext) {
    let row = editor.read_with(cx, |editor, _| {
        let board = editor.pane.whiteboard.as_ref().unwrap().id;
        let listed = editor.visible_sidebar_pages();
        listed.iter().position(|&page| page == board).unwrap()
    });
    let row = cx
        .debug_bounds(format!("sidebar-row-{row}").leak())
        .expect("the row is drawn");
    cx.simulate_click(row.center(), Modifiers::none());
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        assert!(editor.shows_whiteboard());
        assert!(editor.sidebar_keyboard_target().is_some());
    });
}

#[gpui::test]
fn the_tools_have_their_keys_on_a_board_opened_from_the_sidebar(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    open_board_from_the_sidebar(&editor, cx);
    cx.simulate_keystrokes("s");
    let sticky_note = BoardTool::Shape(ShapeForm::StickyNote);
    assert_eq!(tool_in_hand(&editor, cx), sticky_note);
}

#[gpui::test]
fn a_press_on_the_canvas_takes_the_keyboard_from_the_sidebar(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    open_board_from_the_sidebar(&editor, cx);
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    editor.read_with(cx, |editor, _| {
        assert_eq!(editor.sidebar_keyboard_target(), None);
    });
}

#[gpui::test]
fn dragging_with_a_shape_in_hand_draws_its_size(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    cx.simulate_keystrokes("o");
    let to = CanvasPoint::new(FREE.x + 216., FREE.y + 90.);
    drag_canvas(&editor, FREE, to, Modifiers::none(), cx);
    let circle = last_element(&editor, cx);
    assert_eq!(circle.frame.origin, FREE);
    assert_eq!(circle.frame.size, CanvasSize::new(216., 90.));
}

#[gpui::test]
fn pointing_at_the_documents_lists_the_three_kinds(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    assert!(!is_drawn("whiteboard-document-list", cx));
    point_at("whiteboard-documents", cx);
    for line in [
        "whiteboard-new-page",
        "whiteboard-new-database",
        "whiteboard-new-whiteboard",
    ] {
        assert!(is_drawn(line, cx), "{line}");
    }

    // On the way from the button to the list, nothing closes it.
    let button = cx.debug_bounds("whiteboard-documents").unwrap();
    let list = cx.debug_bounds("whiteboard-document-list").unwrap();
    let mut height = button.center().y;
    while height > list.bottom() - px(4.) {
        let on_the_way = point(button.center().x, height);
        cx.simulate_mouse_move(on_the_way, None, Modifiers::none());
        assert!(is_drawn("whiteboard-document-list", cx), "at {height}");
        height -= px(1.);
    }

    let away = on_screen(&editor, FREE, cx);
    cx.simulate_mouse_move(away, None, Modifiers::none());
    assert!(!is_drawn("whiteboard-document-list", cx));
}

#[gpui::test]
fn a_click_keeps_the_documents_open_until_the_next_one(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    point_at("whiteboard-documents", cx);
    click("whiteboard-documents", cx);
    let away = on_screen(&editor, FREE, cx);
    cx.simulate_mouse_move(away, None, Modifiers::none());
    assert!(is_drawn("whiteboard-document-list", cx), "kept open");
    click("whiteboard-documents", cx);
    assert!(!is_drawn("whiteboard-document-list", cx));
}

#[gpui::test]
fn a_document_is_dragged_from_its_list_onto_the_board(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    point_at("whiteboard-documents", cx);
    point_at("whiteboard-new-whiteboard", cx);
    let line = cx.debug_bounds("whiteboard-new-whiteboard").unwrap();
    let to = on_screen(&editor, FREE, cx);
    drag(line.center(), to, Modifiers::none(), cx);
    cx.run_until_parked();
    assert!(matches!(
        last_element(&editor, cx).kind,
        ElementKind::Document(_)
    ));
    assert_eq!(saved(&editor, cx).elements.len(), 4);
    assert!(!is_drawn("whiteboard-document-list", cx));
}

#[gpui::test]
fn the_toolbar_adds_a_page_on_the_board_and_opens_it_beside(cx: &mut TestAppContext) {
    let (editor, cx, [board, ..]) = open_cities(cx);
    take_document_tool("whiteboard-new-page", cx);
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    cx.simulate_input("Kobe");
    cx.run_until_parked();
    assert!(is_drawn("side-panel", cx), "beside the board");
    assert!(is_drawn("whiteboard-card-3", cx));
    editor.read_with(cx, |editor, _| {
        let children = &editor.workspace.info(board).unwrap().children;
        assert_eq!(
            editor.workspace.info(children[3]).unwrap().title,
            "Kobe",
            "the title is typed in the panel"
        );
        assert_eq!(editor.history.current_document(), board);
    });
    // A press on the board gives it the keys back.
    click_canvas(&editor, CanvasPoint::new(20., 400.), Modifiers::none(), cx);
    cx.simulate_keystrokes("r");
    assert_eq!(
        tool_in_hand(&editor, cx),
        BoardTool::Shape(ShapeForm::Rectangle)
    );
}

#[gpui::test]
fn the_toolbar_adds_a_database_and_a_board_named_on_the_board(cx: &mut TestAppContext) {
    let (editor, cx, [_, board, _]) = open_board(cx);
    take_document_tool("whiteboard-new-database", cx);
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    cx.simulate_input("Books");
    cx.simulate_keystrokes("enter");
    assert!(matches!(
        &last_element(&editor, cx).kind,
        ElementKind::Document(card) if card.display == DocumentDisplay::Content
    ));
    cx.simulate_keystrokes("secondary-z");
    cx.simulate_keystrokes("secondary-shift-z");
    take_document_tool("whiteboard-new-whiteboard", cx);
    click_canvas(&editor, CanvasPoint::new(-30., 150.), Modifiers::none(), cx);
    cx.simulate_input("Ideas");
    cx.simulate_keystrokes("enter");
    editor.read_with(cx, |editor, _| {
        let children: Vec<(DocumentKind, &str)> = editor
            .workspace
            .info(board)
            .unwrap()
            .children
            .iter()
            .map(|&child| {
                let info = editor.workspace.info(child).unwrap();
                (info.kind, info.title.as_str())
            })
            .collect();
        assert_eq!(
            children,
            [
                (DocumentKind::Page, "Kyoto"),
                (DocumentKind::Database, "Books"),
                (DocumentKind::Whiteboard, "Ideas"),
            ]
        );
        assert_eq!(editor.history.current_document(), board, "still here");
        assert_eq!(editor.workspace.validate(), Ok(()));
    });
}

#[gpui::test]
fn the_link_tool_places_an_existing_document(cx: &mut TestAppContext) {
    let (editor, cx, [board, ..]) = open_cities(cx);
    let notes = editor.read_with(cx, |editor, _| editor.workspace.root_documents()[0]);
    click("whiteboard-link", cx);
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    cx.simulate_input("Notes");
    cx.simulate_keystrokes("enter");
    let link = last_element(&editor, cx);
    assert!(matches!(&link.kind, ElementKind::Link(card) if card.document == notes));
    // Removing a link keeps the document.
    cx.simulate_keystrokes("backspace");
    editor.read_with(cx, |editor, _| {
        assert_eq!(
            editor.workspace.whiteboard(board).unwrap().elements.len(),
            3
        );
        assert!(!editor.workspace.is_in_trash(notes));
    });
}

// --- Texts ------------------------------------------------------------------------

#[gpui::test]
fn the_text_tool_types_at_once_and_letters_take_no_tool(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    cx.simulate_keystrokes("t");
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    cx.simulate_input("rope");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("two");
    let one_line = last_element(&editor, cx).frame.size.height;
    cx.simulate_keystrokes("escape");
    let text = last_element(&editor, cx);
    assert_eq!(text.text(), Some("rope\ntwo"));
    assert!(text.frame.size.height >= one_line);
    assert_eq!(tool_in_hand(&editor, cx), BoardTool::Select);
}

#[gpui::test]
fn a_text_left_empty_goes_away(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    cx.simulate_keystrokes("t");
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    click_canvas(&editor, CanvasPoint::new(0., 420.), Modifiers::none(), cx);
    assert_eq!(saved(&editor, cx).elements.len(), 3);
}

#[gpui::test]
fn a_shape_is_written_in_with_a_double_click_or_enter(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    place_square(&editor, cx);
    cx.simulate_keystrokes("enter");
    cx.simulate_input("Plan");
    click_canvas(&editor, CanvasPoint::new(0., 420.), Modifiers::none(), cx);
    assert_eq!(last_element(&editor, cx).text(), Some("Plan"));

    let inside = on_screen(&editor, FREE, cx);
    double_click(inside, cx);
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("Trip");
    cx.simulate_keystrokes("escape");
    assert_eq!(last_element(&editor, cx).text(), Some("Trip"));
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(last_element(&editor, cx).text(), Some("Plan"));
}

#[gpui::test]
fn tab_goes_from_cell_to_cell_of_a_table(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    click("whiteboard-table", cx);
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    cx.simulate_keystrokes("enter");
    cx.simulate_input("City");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("Days");
    cx.simulate_keystrokes("escape");
    let placed = last_element(&editor, cx);
    let ElementKind::Table(table) = &placed.kind else {
        panic!("a table");
    };
    assert_eq!(table.cell(0, 0), Some("City"));
    assert_eq!(table.cell(0, 1), Some("Days"));

    click("board-style-add-row", cx);
    let taller = last_element(&editor, cx);
    assert_eq!(
        taller.frame.size.height - placed.frame.size.height,
        TABLE_CELL_SIZE.height
    );
}

// --- Moving -------------------------------------------------------------------------

#[gpui::test]
fn the_arrow_keys_move_the_selection_a_little(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let square = place_square(&editor, cx);
    cx.simulate_keystrokes("right right down");
    let moved = last_element(&editor, cx).frame.origin;
    assert_eq!(
        moved.x - square.frame.origin.x,
        2. * crate::theme::BOARD_NUDGE
    );
    assert_eq!(moved.y - square.frame.origin.y, crate::theme::BOARD_NUDGE);
    cx.simulate_keystrokes("shift-up");
    assert_eq!(
        last_element(&editor, cx).frame.origin.y,
        moved.y - GRID_STEP
    );
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(
        last_element(&editor, cx).frame,
        square.frame,
        "presses in a row are undone together"
    );
}

#[gpui::test]
fn option_held_while_dragging_moves_a_copy(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let square = place_square(&editor, cx);
    let to = CanvasPoint::new(FREE.x + 216., FREE.y);
    drag_canvas(&editor, FREE, to, Modifiers::alt(), cx);
    let board = saved(&editor, cx);
    assert_eq!(board.elements.len(), 5);
    assert_eq!(
        board.element(square.id).unwrap().frame,
        square.frame,
        "the first one stays"
    );
    let copy = board.elements.last().unwrap();
    assert_eq!(copy.frame.origin.x, square.frame.origin.x + 216.);
    assert_eq!(selection(&editor, cx), [copy.id]);
}

#[gpui::test]
fn a_handle_resizes_the_selected_element(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let square = place_square(&editor, cx);
    cx.run_until_parked();
    // The last handle is the bottom right corner.
    let handles = [
        "whiteboard-resize-0",
        "whiteboard-resize-1",
        "whiteboard-resize-2",
        "whiteboard-resize-3",
        "whiteboard-resize-4",
        "whiteboard-resize-5",
        "whiteboard-resize-6",
        "whiteboard-resize-7",
    ];
    let corner = handles
        .into_iter()
        .map(|handle| cx.debug_bounds(handle).expect("drawn").center())
        .max_by(|a, b| (a.x + a.y).partial_cmp(&(b.x + b.y)).unwrap())
        .unwrap();
    drag(
        corner,
        corner + point(px(36.), px(54.)),
        Modifiers::none(),
        cx,
    );
    let resized = last_element(&editor, cx).frame;
    assert_eq!(resized.origin, square.frame.origin);
    assert_eq!(resized.size.width, square.frame.size.width + 36.);
    assert_eq!(resized.size.height, square.frame.size.height + 54.);
}

#[gpui::test]
fn a_section_carries_what_is_inside(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let square = place_square(&editor, cx);
    cx.simulate_keystrokes("shift-s");
    let from = CanvasPoint::new(54., 144.);
    drag_canvas(
        &editor,
        from,
        CanvasPoint::new(324., 396.),
        Modifiers::none(),
        cx,
    );
    cx.simulate_input("Ideas");
    cx.simulate_keystrokes("enter");
    let section = last_element(&editor, cx);
    assert_eq!(section.text(), Some("Ideas"));
    // Held by its title, above its frame.
    let title = CanvasPoint::new(from.x + 20., section.frame.origin.y - 15.);
    let to = CanvasPoint::new(title.x + 90., title.y + 36.);
    drag_canvas(&editor, title, to, Modifiers::none(), cx);
    let moved = saved(&editor, cx);
    assert_eq!(
        moved.element(square.id).unwrap().frame.origin,
        CanvasPoint::new(square.frame.origin.x + 90., square.frame.origin.y + 36.)
    );
}

// --- Copies, layers, scenes -----------------------------------------------------------

#[gpui::test]
fn duplicate_copy_paste_and_cut_work_on_the_selection(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    place_square(&editor, cx);
    cx.simulate_keystrokes("secondary-d");
    assert_eq!(saved(&editor, cx).elements.len(), 5);
    cx.simulate_keystrokes("secondary-c secondary-v secondary-v");
    let board = saved(&editor, cx);
    assert_eq!(board.elements.len(), 7);
    let frames: Vec<CanvasPoint> = board
        .elements
        .iter()
        .map(|element| element.frame.origin)
        .collect();
    for (index, frame) in frames.iter().enumerate() {
        assert!(!frames[index + 1..].contains(frame), "none hides another");
    }
    cx.simulate_keystrokes("secondary-x");
    assert_eq!(saved(&editor, cx).elements.len(), 6);
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(saved(&editor, cx).elements.len(), 7);
}

#[gpui::test]
fn a_pasted_text_becomes_a_free_text(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    cx.write_to_clipboard(ClipboardItem::new_string("Two\nlines".to_string()));
    cx.simulate_keystrokes("secondary-v");
    assert_eq!(last_element(&editor, cx).text(), Some("Two\nlines"));
}

#[gpui::test]
fn a_file_placed_on_the_board_shows_an_image_or_a_name(cx: &mut TestAppContext) {
    use super::image_blocks::ReadFile;
    let (editor, cx, [board, ..]) = open_cities(cx);
    editor.update(cx, |editor, cx| {
        let files = vec![
            Ok(ReadFile::image(small_image())),
            Ok(ReadFile::Other {
                name: "plan.txt".to_string(),
                bytes: b"hello".to_vec(),
            }),
        ];
        editor.place_board_files(board, FREE, files, cx);
    });
    let board = saved(&editor, cx);
    assert!(matches!(board.elements[3].kind, ElementKind::Image { .. }));
    assert!(matches!(
        &board.elements[4].kind,
        ElementKind::File { name, size: 5, .. } if name == "plan.txt"
    ));
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(saved(&editor, cx).elements.len(), 3, "one undo step");
}

#[gpui::test]
fn the_selection_goes_to_the_back_and_to_the_front(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let square = place_square(&editor, cx);
    cx.simulate_keystrokes("secondary-shift-down");
    let order = |board: &Whiteboard| -> Vec<ElementId> {
        board
            .drawing_order()
            .iter()
            .map(atelier_core::Drawn::id)
            .collect()
    };
    assert_eq!(order(&saved(&editor, cx)).first(), Some(&square.id));
    cx.simulate_keystrokes("secondary-shift-up");
    assert_eq!(order(&saved(&editor, cx)).last(), Some(&square.id));
}

#[gpui::test]
fn a_scene_is_created_named_and_found_again(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    shift_click_card(1, cx);
    shift_click_card(2, cx);
    let on_nara = center_of_card(2, cx);
    cx.simulate_mouse_down(on_nara, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(on_nara, MouseButton::Right, Modifiers::none());
    click("card-menu-create-scene", cx);
    cx.simulate_input("Kansai");
    cx.simulate_keystrokes("enter");
    let board = saved(&editor, cx);
    assert_eq!(board.scenes.len(), 1);
    assert_eq!(board.scenes[0].name, "Kansai");
    assert_eq!(board.scenes[0].elements.len(), 2);

    click("whiteboard-scene-0", cx);
    editor.update(cx, |editor, _| {
        editor.pane.whiteboard.as_mut().unwrap().finish_glide();
        let view = editor.pane.whiteboard.as_ref().unwrap();
        let board = editor.workspace.whiteboard(view.id).unwrap();
        let bounds = board.bounds_of_all(&board.scenes[0].elements).unwrap();
        assert!(
            view.seen_rect().contains_rect(bounds),
            "the scene is framed"
        );
    });
    click("scene-remove-0", cx);
    let board = saved(&editor, cx);
    assert!(board.scenes.is_empty());
    assert_eq!(board.elements.len(), 3, "its elements stay");
}

#[gpui::test]
fn a_colour_goes_to_the_whole_selection(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    place_square(&editor, cx);
    cx.simulate_keystrokes("secondary-d");
    cx.simulate_keystrokes("secondary-a");
    click("board-color-5", cx);
    let board = saved(&editor, cx);
    let color = super::cell_editing::OPTION_COLORS[5];
    assert_ne!(color, OptionColor::Default);
    assert_eq!(board.elements[3].color(), Some(color));
    assert_eq!(board.elements[4].color(), Some(color));
}

// --- Arrows ---------------------------------------------------------------------------

#[gpui::test]
fn an_arrow_between_two_pages_links_them_and_shows_itself(cx: &mut TestAppContext) {
    let (editor, cx, [board, kyoto, osaka, _]) = open_cities(cx);
    cx.simulate_keystrokes("a");
    let from = center_of_card(0, cx);
    let to = center_of_card(1, cx);
    drag(from, to, Modifiers::none(), cx);
    let arrow = last_element(&editor, cx);
    let ends = arrow_ends(&arrow);
    let shown = saved(&editor, cx);
    let joined: Vec<Option<DocumentId>> = ends
        .iter()
        .map(|end| shown.element(end.element()?)?.document())
        .collect();
    assert_eq!(joined, [Some(kyoto), Some(osaka)]);

    editor.update(cx, |editor, cx| editor.open_document(osaka, cx));
    cx.run_until_parked();
    assert!(is_drawn("linked-page-0", cx));
    click("linked-page-0", cx);
    editor.read_with(cx, |editor, _| {
        assert_eq!(editor.history.current_document(), board);
    });
    assert_eq!(selection(&editor, cx), [arrow.id], "the arrow is shown");
}

/// The two ends of an arrow.
fn arrow_ends(arrow: &WhiteboardElement) -> [ConnectorEnd; 2] {
    let connector = arrow.connector().expect("an arrow");
    [connector.start, connector.end]
}

#[gpui::test]
fn an_arrow_is_named_on_its_line(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    cx.simulate_keystrokes("l");
    let to = CanvasPoint::new(FREE.x + 216., FREE.y);
    drag_canvas(&editor, FREE, to, Modifiers::none(), cx);
    let middle = on_screen(&editor, CanvasPoint::new(FREE.x + 108., FREE.y), cx);
    double_click(middle, cx);
    cx.simulate_input("then");
    cx.simulate_keystrokes("enter");
    assert_eq!(last_element(&editor, cx).text(), Some("then"));
}

#[gpui::test]
fn the_font_of_an_arrow_s_text_is_offered_once_it_has_some(cx: &mut TestAppContext) {
    use atelier_core::BlockFont;
    let (editor, cx, _) = open_cities(cx);
    cx.simulate_keystrokes("l");
    let to = CanvasPoint::new(FREE.x + 216., FREE.y);
    drag_canvas(&editor, FREE, to, Modifiers::none(), cx);
    assert!(is_drawn("board-style-elbow", cx));
    assert!(!is_drawn("board-style-mono", cx), "nothing to write yet");

    let middle = on_screen(&editor, CanvasPoint::new(FREE.x + 108., FREE.y), cx);
    double_click(middle, cx);
    cx.simulate_input("then");
    // Offered while the text is typed, which goes on.
    click("board-style-mono", cx);
    assert_eq!(typed_text(&editor, cx).as_deref(), Some("then"));
    cx.simulate_keystrokes("enter");
    let arrow = last_element(&editor, cx);
    assert_eq!(arrow.text(), Some("then"));
    assert_eq!(arrow.font(), Some(BlockFont::Mono));

    click("board-style-serif", cx);
    assert_eq!(last_element(&editor, cx).font(), Some(BlockFont::Serif));
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(last_element(&editor, cx).font(), Some(BlockFont::Mono));
}

// --- Writing by hand ------------------------------------------------------------------

#[gpui::test]
fn the_pen_writes_until_escape_and_the_eraser_removes(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    cx.simulate_keystrokes("p");
    let to = CanvasPoint::new(FREE.x + 100., FREE.y + 40.);
    drag_canvas(&editor, FREE, to, Modifiers::none(), cx);
    let below = CanvasPoint::new(FREE.x, FREE.y + 60.);
    drag_canvas(
        &editor,
        below,
        CanvasPoint::new(to.x, to.y + 60.),
        Modifiers::none(),
        cx,
    );
    let board = saved(&editor, cx);
    assert_eq!(board.strokes.len(), 2, "the pen stays in hand");
    let first = board.strokes.iter().next().unwrap();
    assert!(first.points.len() >= 2);

    cx.simulate_keystrokes("escape");
    assert_eq!(tool_in_hand(&editor, cx), BoardTool::Select);

    cx.simulate_keystrokes("e");
    drag_canvas(
        &editor,
        CanvasPoint::new(FREE.x - 5., FREE.y + 10.),
        CanvasPoint::new(FREE.x + 5., FREE.y - 10.),
        Modifiers::none(),
        cx,
    );
    assert_eq!(saved(&editor, cx).strokes.len(), 1);
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(saved(&editor, cx).strokes.len(), 2, "one undo step");
}

// --- Documents shown by their content --------------------------------------------------

#[gpui::test]
fn a_page_shown_by_its_content_opens_beside_the_board(cx: &mut TestAppContext) {
    let (editor, cx, [notes, board, kyoto]) = open_board(cx);
    let _ = notes;
    shift_click_card(0, cx);
    click("board-style-content", cx);
    let shown = last_element(&editor, cx);
    assert!(shown.frame.size.height > 200., "room for the page");
    let inside = center_of_card(0, cx);
    double_click(inside, cx);
    assert!(is_drawn("side-panel", cx));
    cx.simulate_input(" in spring");
    editor.read_with(cx, |editor, _| {
        assert_eq!(editor.history.current_document(), board);
        assert_eq!(
            editor.workspace.page(kyoto).unwrap().title(),
            "Kyoto in spring"
        );
    });
    // In full page, the page takes the board's place, and back returns.
    cx.simulate_keystrokes("secondary-o");
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        assert_eq!(editor.history.current_document(), kyoto);
        assert!(!editor.shows_whiteboard());
    });
    cx.simulate_keystrokes("secondary-[");
    editor.read_with(cx, |editor, _| {
        assert_eq!(editor.history.current_document(), board);
        assert!(editor.shows_whiteboard());
    });
}

#[gpui::test]
fn a_page_shown_by_its_content_shows_its_cover_scrolling_with_it(cx: &mut TestAppContext) {
    let (editor, cx, [_, _, kyoto]) = open_board(cx);
    shift_click_card(0, cx);
    click("board-style-content", cx);
    assert!(!is_drawn("whiteboard-page-cover", cx), "no cover yet");
    editor.update(cx, |editor, cx| {
        let image = editor.workspace.add_image(small_image()).unwrap();
        editor.workspace.edit_page(kyoto, |page| {
            page.cover = Some(PageCover::centered(image));
        });
        cx.notify();
    });
    cx.run_until_parked();
    let frame = last_element(&editor, cx).frame;
    let cover = cx.debug_bounds("whiteboard-page-cover").expect("a cover");
    let corner = on_screen(&editor, frame.origin, cx);
    assert!((cover.top() - corner.y).abs() < px(2.), "at the top");
    assert!((f32::from(cover.size.width) - frame.size.width).abs() < 3.);
    assert!(cover.size.height < cover.size.width / 2.);

    editor.update(cx, |editor, cx| {
        let pattern = PageCover::Pattern(CoverPattern::DotGrid);
        editor
            .workspace
            .edit_page(kyoto, |page| page.cover = Some(pattern));
        cx.notify();
    });
    assert!(is_drawn("whiteboard-page-cover", cx));
}

#[gpui::test]
fn a_row_of_a_database_on_the_board_opens_beside_it(cx: &mut TestAppContext) {
    let mut workspace = Workspace::new();
    let notes = workspace.create_page("Notes");
    let board = workspace.create_whiteboard("Board");
    let books = workspace
        .create_on_whiteboard(
            board,
            DocumentKind::Database,
            "Books",
            CanvasPoint::default(),
        )
        .unwrap();
    let dune = workspace.add_database_row(books, "Dune").unwrap();
    let element = workspace.whiteboard(board).unwrap().elements[0].id;
    workspace.show_on_whiteboard(board, element, DocumentDisplay::Content);
    let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
    editor.update(cx, |editor, cx| editor.open_document(board, cx));
    cx.run_until_parked();
    let row = cx
        .debug_bounds("board-database-row-0")
        .expect("the database's rows show")
        .center();
    double_click(row, cx);
    cx.run_until_parked();
    assert!(is_drawn("side-panel", cx));
    editor.read_with(cx, |editor, _| assert_eq!(editor.panel_page(), Some(dune)));
}

#[gpui::test]
fn a_read_only_board_changes_with_no_key(cx: &mut TestAppContext) {
    let mut workspace = Workspace::new();
    let notes = workspace.create_page("Notes");
    let board = workspace.create_whiteboard("Board");
    workspace
        .create_on_whiteboard(board, DocumentKind::Page, "Kyoto", CanvasPoint::default())
        .unwrap();
    let workspace = workspace.into_read_only().unwrap();
    let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
    editor.update(cx, |editor, cx| editor.open_document(board, cx));
    let before = saved(&editor, cx);
    shift_click_card(0, cx);
    cx.simulate_keystrokes(
        "right shift-down secondary-d secondary-c secondary-v secondary-x backspace alt-right r",
    );
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    assert_eq!(saved(&editor, cx), before);
}

#[gpui::test]
fn a_text_being_typed_is_kept_when_another_document_opens(cx: &mut TestAppContext) {
    let (editor, cx, [board, kyoto, ..]) = open_cities(cx);
    cx.simulate_keystrokes("t");
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    cx.simulate_input("Half a thought");
    editor.update(cx, |editor, cx| editor.open_document(kyoto, cx));
    editor.read_with(cx, |editor, _| {
        let board = editor.workspace.whiteboard(board).unwrap();
        assert_eq!(
            board.elements.last().unwrap().text(),
            Some("Half a thought")
        );
        assert_eq!(editor.history.current_document(), kyoto);
    });
}

#[gpui::test]
fn undo_while_typing_a_text_goes_back_to_before_it(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    cx.simulate_keystrokes("t");
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    cx.simulate_input("Wrong");
    cx.simulate_keystrokes("secondary-z");
    let board = saved(&editor, cx);
    assert!(
        board.elements.len() == 3 || board.elements[3].text() == Some(""),
        "nothing typed is left"
    );
}

#[gpui::test]
fn a_text_being_typed_is_kept_when_the_side_panel_takes_the_keys(cx: &mut TestAppContext) {
    let (editor, cx, [_, kyoto, ..]) = open_cities(cx);
    place_square(&editor, cx);
    cx.simulate_keystrokes("enter");
    cx.simulate_input("Plan");
    editor.update(cx, |editor, cx| editor.open_page_of_board(kyoto, None, cx));
    cx.run_until_parked();
    editor.update(cx, |editor, cx| {
        editor.close_panel(cx);
    });
    assert_eq!(last_element(&editor, cx).text(), Some("Plan"));
}

#[gpui::test]
fn typing_in_a_page_beside_the_board_works_nothing_out_again_on_it(cx: &mut TestAppContext) {
    let (editor, cx, [_, kyoto, ..]) = open_cities(cx);
    let version = |editor: &Entity<Editor>, cx: &mut VisualTestContext| {
        editor.read_with(cx, |editor, _| {
            let view = editor.board_in_any_pane().unwrap();
            let board = editor.workspace.whiteboard(view.id).unwrap();
            view.board_version(board, editor.workspace.revision())
        })
    };
    let before = version(&editor, cx);
    editor.update(cx, |editor, cx| editor.open_page_of_board(kyoto, None, cx));
    cx.run_until_parked();
    cx.simulate_input("Temples");
    assert_eq!(version(&editor, cx), before, "the board is the same");
    editor.update(cx, |editor, _| {
        let board = editor.board_in_any_pane().unwrap().id;
        editor.workspace.edit_whiteboard(board, |board| {
            board.move_by(&[board.elements[0].id], CanvasOffset::new(18., 0.));
        });
    });
    assert_ne!(version(&editor, cx), before, "a card moved");
}

// --- Frames that follow their text, proportions, hitboxes ---------------------------------

/// The frame an element is drawn with, changes not saved yet included.
fn drawn_frame_of(
    editor: &Entity<Editor>,
    element: ElementId,
    cx: &mut VisualTestContext,
) -> atelier_core::CanvasRect {
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        let view = editor.pane.whiteboard.as_ref().unwrap();
        let board = view
            .preview()
            .or_else(|| editor.workspace.whiteboard(view.id))
            .unwrap();
        board.element(element).unwrap().frame
    })
}

#[gpui::test]
fn the_box_of_a_text_follows_what_is_typed(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    cx.simulate_keystrokes("t");
    // Drawn as a tall box: it shrinks to the text.
    let to = CanvasPoint::new(FREE.x + 180., FREE.y + 180.);
    drag_canvas(&editor, FREE, to, Modifiers::none(), cx);
    let text = last_element(&editor, cx).id;
    cx.simulate_input("one");
    let one_line = drawn_frame_of(&editor, text, cx);
    assert!(one_line.size.height < 60., "{one_line:?}");
    assert!(one_line.size.width < 60., "{one_line:?}");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("two");
    cx.simulate_keystrokes("shift-enter");
    let three_lines = drawn_frame_of(&editor, text, cx);
    assert_eq!(three_lines.size.height, 3. * one_line.size.height);
    assert_eq!(three_lines.origin, one_line.origin);
    cx.simulate_keystrokes("escape");
    assert_eq!(last_element(&editor, cx).frame, three_lines, "and is saved");
}

#[gpui::test]
fn a_shape_drawn_with_shift_keeps_its_proportions(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    cx.simulate_keystrokes("o");
    let to = CanvasPoint::new(FREE.x + 216., FREE.y + 90.);
    drag_canvas(&editor, FREE, to, Modifiers::shift(), cx);
    let circle = last_element(&editor, cx);
    assert_eq!(circle.frame.origin, FREE);
    assert_eq!(circle.frame.size, CanvasSize::new(216., 216.));
}

#[gpui::test]
fn a_selected_line_drawn_by_hand_is_dragged_from_beside_it(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    cx.simulate_keystrokes("p");
    let to = CanvasPoint::new(FREE.x + 120., FREE.y + 120.);
    drag_canvas(&editor, FREE, to, Modifiers::none(), cx);
    cx.simulate_keystrokes("escape");
    let place = |editor: &Entity<Editor>, cx: &mut VisualTestContext| {
        let board = saved(editor, cx);
        let stroke = board.strokes.iter().next().unwrap();
        stroke.bounds().origin
    };
    let before = place(&editor, cx);
    // Ten units away from the line: near enough to take it.
    let beside = CanvasPoint::new(FREE.x + 60. + 7., FREE.y + 60. - 7.);
    click_canvas(&editor, beside, Modifiers::none(), cx);
    assert_eq!(selection(&editor, cx).len(), 1);
    // Once selected, anywhere in its box.
    let in_its_box = CanvasPoint::new(FREE.x + 110., FREE.y + 12.);
    let moved = CanvasPoint::new(in_its_box.x + 50., in_its_box.y);
    drag_canvas(&editor, in_its_box, moved, Modifiers::none(), cx);
    assert_eq!(place(&editor, cx).x, before.x + 50.);
}

#[gpui::test]
fn a_shape_takes_what_is_written_on_it_along(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let square = place_square(&editor, cx);
    let centre = square.frame.centre();
    cx.simulate_keystrokes("escape p");
    let end = CanvasPoint::new(centre.x + 30., centre.y + 10.);
    drag_canvas(&editor, centre, end, Modifiers::none(), cx);
    cx.simulate_keystrokes("escape escape");
    let written_at = |cx: &mut VisualTestContext| {
        let board = saved(&editor, cx);
        let line = board.strokes.iter().next().unwrap().clone();
        let frame = board.element(square.id).unwrap().frame;
        let first = line.drawn_place(line.points[0]);
        (first.x - frame.origin.x, first.y - frame.origin.y, frame)
    };
    let before = written_at(cx);
    // Away from the line, or it is the one dragged.
    let from = CanvasPoint::new(square.frame.origin.x + 8., square.frame.origin.y + 8.);
    let to = CanvasPoint::new(from.x + 72., from.y + 36.);
    drag_canvas(&editor, from, to, Modifiers::none(), cx);
    let dragged = written_at(cx);
    assert_ne!(dragged.2, before.2, "the square moved");
    assert_eq!((dragged.0, dragged.1), (before.0, before.1));
    cx.simulate_keystrokes("right");
    let nudged = written_at(cx);
    assert_ne!(nudged.2, dragged.2, "the square moved again");
    assert_eq!((nudged.0, nudged.1), (before.0, before.1));
}

#[gpui::test]
fn a_long_address_stays_in_its_field(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    click("whiteboard-files", cx);
    cx.run_until_parked();
    click("whiteboard-image-from-address", cx);
    cx.run_until_parked();
    let empty = cx.debug_bounds("whiteboard-image-address").unwrap();
    cx.simulate_input(&format!("https://images.example/{}", "long".repeat(40)));
    cx.run_until_parked();
    let filled = cx.debug_bounds("whiteboard-image-address").unwrap();
    assert_eq!(filled.size, empty.size);
    let caret = cx.debug_bounds("field-caret").unwrap();
    assert!(filled.contains(&caret.center()), "{caret:?} in {filled:?}");
    let _ = editor;
}

#[gpui::test]
fn a_linked_page_shows_its_arrow_on_a_board_never_drawn(cx: &mut TestAppContext) {
    use atelier_core::{Connector, ConnectorRoute};
    let mut workspace = Workspace::new();
    let board = workspace.create_whiteboard("Map");
    let cards = [(0., "Kyoto"), (3000., "Osaka")].map(|(x, title)| {
        workspace
            .create_on_whiteboard(board, DocumentKind::Page, title, CanvasPoint::new(x, 2500.))
            .unwrap()
    });
    workspace.edit_whiteboard(board, |board| {
        let held = |index: usize| ConnectorEnd::Attached {
            element: board.elements[index].id,
            side: None,
        };
        let arrow = Connector::new(held(0), held(1), ConnectorRoute::Curved, true);
        board.add_element(WhiteboardElement::new(
            ElementKind::Connector(arrow),
            Default::default(),
        ))
    });
    let (editor, cx) = open_editor_on(cx, workspace, cards[0], Caret::new(0, 0));
    cx.run_until_parked();
    click("linked-page-0", cx);
    cx.run_until_parked();
    // The frame after the first one: the size of the view is known.
    editor.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    editor.update(cx, |editor, _| {
        let view = editor.pane.whiteboard.as_mut().unwrap();
        view.finish_glide();
        let seen = view.seen_rect();
        let arrow = editor
            .workspace
            .whiteboard(board)
            .unwrap()
            .bounds_of(view.selected[0])
            .unwrap();
        assert!(seen.contains_rect(arrow), "{seen:?} shows {arrow:?}");
    });
}

// --- Dots, outlines and scenes ----------------------------------------------------------------

/// How many dots and passing outlines the board shows.
fn marks_shown(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> (usize, usize) {
    editor.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        let marks = &editor.pane.whiteboard.as_ref().unwrap().marks;
        (marks.dot_count(), marks.outline_count())
    })
}

#[gpui::test]
fn an_arrow_released_near_a_dot_holds_on_it_unless_auto_snap_is_off(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let square = place_square(&editor, cx);
    cx.simulate_keystrokes("escape");
    // 30 units right of the middle of the square's right side.
    let right = square.anchor(atelier_core::ElementSide::Right);
    let near = CanvasPoint::new(right.x + 30., right.y + 4.);
    let far = CanvasPoint::new(right.x + 260., right.y + 110.);

    cx.simulate_keystrokes("a");
    let start = on_screen(&editor, far, cx);
    cx.simulate_mouse_move(start, None, Modifiers::none());
    assert_eq!(marks_shown(&editor, cx).0, 0, "nothing near");
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    let end = on_screen(&editor, near, cx);
    for step in 1..=3 {
        let place = start + (end - start) * (step as f32 / 3.);
        cx.simulate_mouse_move(place, Some(MouseButton::Left), Modifiers::none());
    }
    assert_eq!(marks_shown(&editor, cx).0, 1, "the dot grew");
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let held = ConnectorEnd::Attached {
        element: square.id,
        side: Some(atelier_core::ElementSide::Right),
    };
    let arrow = last_element(&editor, cx);
    assert_eq!(arrow_ends(&arrow)[1], held);
    assert_eq!(
        arrow.connector().unwrap().route,
        atelier_core::ConnectorRoute::Curved,
        "curved by default"
    );

    cx.simulate_keystrokes("escape");
    click("whiteboard-shapes", cx);
    cx.run_until_parked();
    click("whiteboard-auto-snap", cx);
    cx.simulate_keystrokes("escape escape a");
    drag_canvas(&editor, far, near, Modifiers::none(), cx);
    assert_eq!(
        arrow_ends(&last_element(&editor, cx))[1],
        ConnectorEnd::Free(near.on_grid())
    );
}

#[gpui::test]
fn an_arrow_clicks_under_the_finger_once_for_each_dot_it_snaps_to(cx: &mut TestAppContext) {
    let haptics = crate::haptics::HapticRecorder::install(cx);
    let (editor, cx, _) = open_cities(cx);
    let square = place_square(&editor, cx);
    cx.simulate_keystrokes("escape a");
    let right = square.anchor(atelier_core::ElementSide::Right);
    let bottom = square.anchor(atelier_core::ElementSide::Bottom);
    let far = on_screen(
        &editor,
        CanvasPoint::new(right.x + 260., right.y + 110.),
        cx,
    );
    let clicks_after = |place: CanvasPoint, cx: &mut VisualTestContext| {
        let place = on_screen(&editor, place, cx);
        cx.simulate_mouse_move(place, Some(MouseButton::Left), Modifiers::none());
        haptics.played().len()
    };
    cx.simulate_mouse_down(far, MouseButton::Left, Modifiers::none());
    haptics.clear();
    assert_eq!(
        clicks_after(CanvasPoint::new(right.x + 200., right.y), cx),
        0
    );
    assert_eq!(
        clicks_after(CanvasPoint::new(right.x + 30., right.y), cx),
        1
    );
    // Still the same dot.
    assert_eq!(
        clicks_after(CanvasPoint::new(right.x + 20., right.y), cx),
        1
    );
    assert_eq!(
        clicks_after(CanvasPoint::new(bottom.x, bottom.y + 20.), cx),
        2
    );
    // Letting go of it is silent.
    let away = CanvasPoint::new(right.x + 260., right.y + 110.);
    assert_eq!(clicks_after(away, cx), 2);
    assert_eq!(
        haptics.played(),
        [crate::haptics::HapticFeedback::Alignment; 2]
    );
}

#[gpui::test]
fn resizing_a_section_outlines_what_it_holds(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let square = place_square(&editor, cx);
    cx.simulate_keystrokes("escape shift-s");
    let corner = CanvasPoint::new(square.frame.origin.x - 36., square.frame.origin.y - 18.);
    let end = CanvasPoint::new(corner.x + 90., corner.y + 90.);
    drag_canvas(&editor, corner, end, Modifiers::none(), cx);
    cx.simulate_keystrokes("escape");
    let section = last_element(&editor, cx);
    let section = if matches!(section.kind, ElementKind::Section { .. }) {
        section
    } else {
        saved(&editor, cx)
            .elements
            .into_iter()
            .find(|element| matches!(element.kind, ElementKind::Section { .. }))
            .expect("a section")
    };
    click_canvas(
        &editor,
        CanvasPoint::new(section.frame.origin.x + 4., section.frame.origin.y + 4.),
        Modifiers::none(),
        cx,
    );
    assert_eq!(selection(&editor, cx), [section.id]);
    let bottom_right = CanvasPoint::new(
        section.frame.origin.x + section.frame.size.width,
        section.frame.origin.y + section.frame.size.height,
    );
    let from = on_screen(&editor, bottom_right, cx);
    let to = from + point(px(200.), px(200.));
    cx.simulate_mouse_move(from, None, Modifiers::none());
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        from + (to - from) / 2.,
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    assert_eq!(marks_shown(&editor, cx).1, 1, "the square");
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
}

#[gpui::test]
fn pointing_at_the_scenes_lists_them_and_outlines_one(cx: &mut TestAppContext) {
    let (editor, cx, [board, ..]) = open_cities(cx);
    editor.update(cx, |editor, cx| {
        editor.workspace.edit_whiteboard(board, |board| {
            let first = board.elements[0].id;
            board.create_scene(&[first])
        });
        cx.notify();
    });
    cx.run_until_parked();
    let button = cx.debug_bounds("whiteboard-scenes").unwrap().center();
    cx.simulate_mouse_move(button, None, Modifiers::none());
    cx.run_until_parked();
    let line = cx
        .debug_bounds("whiteboard-scene-0")
        .expect("the list shows on hover")
        .center();
    assert_eq!(marks_shown(&editor, cx).1, 0);
    cx.simulate_mouse_move(line, None, Modifiers::none());
    assert_eq!(marks_shown(&editor, cx).1, 1);
    assert!(is_drawn("whiteboard-scene-0", cx), "still open on the list");
    let away = on_screen(&editor, FREE, cx);
    cx.simulate_mouse_move(away, None, Modifiers::none());
    cx.run_until_parked();
    assert!(!is_drawn("whiteboard-scene-0", cx));
}

#[gpui::test]
fn a_page_links_to_a_scene_and_a_click_glides_to_it(cx: &mut TestAppContext) {
    let mut workspace = Workspace::new();
    let board = workspace.create_whiteboard("Trip");
    workspace
        .create_on_whiteboard(
            board,
            DocumentKind::Page,
            "Osaka",
            CanvasPoint::new(4000., 3000.),
        )
        .unwrap();
    workspace.edit_whiteboard(board, |board| {
        let card = board.elements[0].id;
        let scene = board.create_scene(&[card]).unwrap();
        board.rename_scene(scene, "Last day");
    });
    let page = workspace.create_page("Notes");
    let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(0, 5));
    cx.simulate_keystrokes("enter");
    // `/scene` is gone: scenes are in the `@` menu, which `@page` filters
    // them out of.
    let menu_has_scene = |editor: &Entity<Editor>, cx: &mut VisualTestContext| {
        editor.read_with(cx, |editor, _| {
            editor
                .mention_menu_items()
                .iter()
                .any(|item| matches!(item, super::mentions::MentionMenuItem::Scene(..)))
        })
    };
    cx.simulate_input("@page");
    assert!(!menu_has_scene(&editor, cx));
    cx.simulate_keystrokes("escape");
    editor.update(cx, |editor, cx| {
        editor.edit_page(|page| page.blocks[1].text.clear());
        editor.set_caret(Caret::new(1, 0), cx);
    });
    cx.simulate_input("@whiteboard");
    assert!(menu_has_scene(&editor, cx));
    cx.simulate_keystrokes("escape");
    editor.update(cx, |editor, cx| {
        editor.edit_page(|page| page.blocks[1].text.clear());
        editor.set_caret(Caret::new(1, 0), cx);
    });
    // The scene is found by its board's title and its name.
    cx.simulate_input("@trip last");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let label = editor.read_with(cx, |editor, _| editor.displayed_text(1).text);
    assert!(label.ends_with("Trip - Last day"), "{label:?}");

    editor.update(cx, |editor, _| {
        let block = &editor.page().blocks[1];
        assert_eq!(block.marks.len(), 1);
    });
    let place = editor.read_with(cx, |editor, _| {
        editor.position_of_offset(1, 0).unwrap() + point(px(40.), px(8.))
    });
    cx.simulate_click(place, Modifiers::none());
    cx.run_until_parked();
    editor.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    editor.update(cx, |editor, _| {
        let view = editor.pane.whiteboard.as_mut().expect("its board opens");
        assert_eq!(view.id, board);
        view.finish_glide();
        assert!(view.seen_rect().contains(CanvasPoint::new(4010., 3010.)));
    });
}

#[gpui::test]
fn the_font_of_a_text_is_chosen_in_the_style_bar(cx: &mut TestAppContext) {
    use atelier_core::BlockFont;
    let (editor, cx, _) = open_cities(cx);
    place_square(&editor, cx);
    click("board-style-serif", cx);
    assert_eq!(last_element(&editor, cx).font(), Some(BlockFont::Serif));
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(last_element(&editor, cx).font(), Some(BlockFont::Sans));
}

/// The text being typed on the board, `None` while none is.
fn typed_text(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<String> {
    editor.read_with(cx, |editor, _| {
        let editing = editor.pane.whiteboard.as_ref()?.text_editing.as_ref()?;
        Some(editing.field.text().to_string())
    })
}

#[gpui::test]
fn the_style_of_a_text_can_be_chosen_before_writing_it(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let count = saved(&editor, cx).elements.len();
    cx.simulate_keystrokes("t");
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    for button in ["board-style-huge", "board-style-mono", "board-color-3"] {
        click(button, cx);
        assert_eq!(typed_text(&editor, cx).as_deref(), Some(""), "{button}");
        assert!(is_drawn("whiteboard-style-bar", cx), "{button}");
    }
    cx.simulate_input("Kyoto");
    cx.simulate_keystrokes("escape");
    let text = last_element(&editor, cx);
    let ElementKind::Text(written) = &text.kind else {
        panic!("a text");
    };
    assert_eq!(written.text, "Kyoto");
    assert_eq!(written.size, atelier_core::BoardTextSize::Huge);
    assert_eq!(written.font, atelier_core::BlockFont::Mono);
    assert_eq!(text.color(), Some(OPTION_COLORS[3]));
    // Placing, styling and writing it are one thing to undo.
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(saved(&editor, cx).elements.len(), count);
}

#[gpui::test]
fn a_text_never_written_still_goes_away_after_its_style_was_chosen(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let count = saved(&editor, cx).elements.len();
    cx.simulate_keystrokes("t");
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    click("board-style-large", cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(saved(&editor, cx).elements.len(), count);
}

#[gpui::test]
fn the_style_of_a_text_changes_while_it_is_typed(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    cx.simulate_keystrokes("t");
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    cx.simulate_input("Kyo");
    click("board-style-huge", cx);
    cx.simulate_input("to");
    assert_eq!(typed_text(&editor, cx).as_deref(), Some("Kyoto"));
}

#[gpui::test]
fn a_line_parts_the_sizes_of_a_text_from_its_fonts(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    cx.simulate_keystrokes("t");
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    cx.simulate_input("Kyoto");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    let left_of = |selector: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(selector).expect(selector).left()
    };
    let line = left_of("board-style-font-separator", cx);
    assert!(left_of("board-style-huge", cx) < line);
    assert!(line < left_of("board-style-sans", cx));
}

#[gpui::test]
fn the_last_line_of_the_text_being_typed_can_be_clicked(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    cx.simulate_keystrokes("t");
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    cx.simulate_input("one");
    cx.simulate_keystrokes("shift-enter shift-enter shift-enter");
    cx.simulate_input("four");
    let text = last_element(&editor, cx).id;
    let frame = drawn_frame_of(&editor, text, cx);
    let last_line = CanvasPoint::new(frame.origin.x + 4., frame.origin.y + frame.size.height - 8.);
    click_canvas(&editor, last_line, Modifiers::none(), cx);
    cx.simulate_input("X");
    cx.simulate_keystrokes("escape");
    let typed = last_element(&editor, cx);
    assert!(
        typed.text().unwrap().ends_with("Xfour"),
        "{:?}",
        typed.text()
    );
}

// --- What surrounds the board ---------------------------------------------------------------

#[gpui::test]
fn a_page_placed_on_the_board_goes_between_the_sidebar_and_the_panel(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    // The sidebar in its place: the panel takes half of what it leaves.
    editor.update(cx, |editor, cx| {
        editor.sidebar_motion.finish();
        cx.notify();
    });
    cx.run_until_parked();
    take_document_tool("whiteboard-new-page", cx);
    // Near the right edge: the panel would cover it.
    click_canvas(
        &editor,
        CanvasPoint::new(1100., 600.),
        Modifiers::none(),
        cx,
    );
    cx.run_until_parked();
    assert_centred_beside(&editor, 3, cx);
}

/// The view glides until the element at `index` is in the middle of what
/// the sidebar and the side panel leave free.
fn assert_centred_beside(editor: &Entity<Editor>, index: usize, cx: &mut VisualTestContext) {
    // Everything in its place: the panel's width follows the room the
    // sidebar leaves, one frame later.
    for _ in 0..2 {
        editor.update(cx, |editor, cx| {
            editor.sidebar_motion.finish();
            cx.notify();
        });
        cx.run_until_parked();
    }
    let panel_width = cx.debug_bounds("side-panel").expect("open").size.width;
    let view_right = cx.debug_bounds("whiteboard-canvas").unwrap().right();
    let (card, free_left) = editor.update(cx, |editor, _| {
        editor.with_pane(false, |editor| {
            let free_left = editor.sidebar_motion.board_free_left();
            let view = editor.pane.whiteboard.as_mut().unwrap();
            view.finish_glide();
            let board = editor.workspace.whiteboard(view.id).unwrap();
            let centre = board.elements[index].frame.centre();
            (view.camera.to_view(centre), free_left)
        })
    });
    // The panel slides in: its width is known, not yet its place.
    let panel_left = view_right - px(crate::theme::FLOATING_SIDEBAR_INSET) - panel_width;
    let middle = (px(free_left) + panel_left) / 2.;
    assert!(
        (card.x - middle).abs() < px(1.5),
        "{card:?}, not {middle:?}"
    );
}

#[gpui::test]
fn a_double_click_opens_a_page_in_a_floating_panel_and_centres_its_card(cx: &mut TestAppContext) {
    let (editor, cx, [board, kyoto, ..]) = open_cities(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    double_click(center_of_card(0, cx), cx);
    cx.run_until_parked();
    let window = cx.debug_bounds("whiteboard-canvas").unwrap();
    let panel = cx.debug_bounds("side-panel").expect("beside the board");
    editor.read_with(cx, |editor, _| {
        assert_eq!(editor.panel_page(), Some(kyoto));
        assert_eq!(editor.history.current_document(), board);
    });
    let margin = px(crate::theme::FLOATING_SIDEBAR_INSET);
    assert_eq!(panel.top(), margin);
    assert_eq!(window.right() - panel.right(), margin);
    assert_eq!(window.bottom() - panel.bottom(), margin);
    assert_centred_beside(&editor, 0, cx);
}

#[gpui::test]
fn the_options_say_where_the_pages_of_a_board_open(cx: &mut TestAppContext) {
    let (editor, cx, [board, kyoto, ..]) = open_cities(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    click("whiteboard-options", cx);
    click("board-option-pages-1", cx);
    cx.simulate_keystrokes("escape");
    assert!(!is_drawn("whiteboard-option-list", cx), "Escape closes it");
    double_click(center_of_card(0, cx), cx);
    assert!(is_drawn("centred-panel-veil", cx), "over the centre");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        assert_eq!(editor.history.current_document(), board);
        assert!(!editor.is_panel_open());
    });
    click("whiteboard-options", cx);
    click("board-option-pages-2", cx);
    cx.simulate_keystrokes("escape");
    double_click(center_of_card(0, cx), cx);
    editor.read_with(cx, |editor, _| {
        assert_eq!(editor.history.current_document(), kyoto);
        assert!(!editor.shows_whiteboard());
    });
}

#[gpui::test]
fn the_options_say_how_new_arrows_go_and_whether_they_snap(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    click("whiteboard-options", cx);
    click("board-option-arrows-2", cx);
    click("board-option-snap-1", cx);
    assert!(!editor.read_with(cx, |editor, _| editor.board_options.arrows_snap));
    cx.simulate_keystrokes("escape a");
    assert_eq!(
        tool_in_hand(&editor, cx),
        BoardTool::Arrow {
            route: atelier_core::ConnectorRoute::Straight,
            has_head: true,
        }
    );
}

#[gpui::test]
fn the_capsule_shows_the_path_and_stays_beside_the_sidebar(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let left = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        editor.update(cx, |editor, cx| {
            editor.sidebar_motion.finish();
            cx.notify();
        });
        cx.run_until_parked();
        cx.debug_bounds("whiteboard-capsule").expect("drawn").left()
    };
    // Where the tabs start, with or without the sidebar.
    let margin = px(crate::theme::PAGE_INSET);
    let beside = px(crate::theme::BOARD_LEFT_BESIDE_SIDEBAR + crate::theme::PAGE_INSET);
    assert_eq!(left(cx), beside);
    cx.simulate_keystrokes("secondary-s");
    assert_eq!(left(cx), margin, "in the corner without the sidebar");
    cx.simulate_keystrokes("secondary-s");
    assert_eq!(left(cx), beside);
    assert!(is_drawn("whiteboard-title", cx));
    // A press on it isn't one on the board.
    let square = place_square(&editor, cx);
    let capsule = cx.debug_bounds("whiteboard-capsule").unwrap();
    cx.simulate_click(
        point(capsule.left() + px(4.), capsule.center().y),
        Modifiers::none(),
    );
    assert_eq!(selection(&editor, cx), [square.id]);
}

#[gpui::test]
fn a_page_shown_whole_is_made_to_fit_beside_the_panel(cx: &mut TestAppContext) {
    let (editor, cx, [_, kyoto, ..]) = open_cities(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    editor.update(cx, |editor, cx| {
        let board = editor.pane.whiteboard.as_ref().unwrap().id;
        editor.workspace.edit_whiteboard(board, |board| {
            let first = board.elements[0].id;
            let tall = CanvasSize::new(720., 2000.);
            board.set_frame(
                first,
                atelier_core::CanvasRect::new(CanvasPoint::default(), tall),
            );
        });
        // While the sidebar leaves: the card goes where it will be centred.
        editor.sidebar_motion.toggle_pinned();
        let card = editor.element_showing(board, kyoto);
        editor.open_page_of_board(kyoto, card, cx);
        editor.sidebar_motion.finish();
    });
    cx.run_until_parked();
    let window = cx.debug_bounds("whiteboard-canvas").unwrap();
    assert_centred_beside(&editor, 0, cx);
    editor.read_with(cx, |editor, _| {
        let zoom = editor.board_in_any_pane().unwrap().camera.zoom;
        assert!(zoom * 2000. < f32::from(window.size.height), "{zoom}");
    });
}

#[gpui::test]
fn enter_ends_a_text_and_shift_enter_goes_to_the_next_line(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    cx.simulate_keystrokes("t");
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    cx.simulate_input("rope");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("two");
    cx.simulate_keystrokes("enter");
    // The typing is over: a letter takes a tool.
    cx.simulate_keystrokes("r");
    assert_eq!(last_element(&editor, cx).text(), Some("rope\ntwo"));
    assert_eq!(
        tool_in_hand(&editor, cx),
        BoardTool::Shape(ShapeForm::Rectangle)
    );
}

#[gpui::test]
fn deleting_the_card_of_the_page_beside_closes_the_panel(cx: &mut TestAppContext) {
    let (editor, cx, [_, kyoto, osaka, _]) = open_cities(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    editor.update(cx, |editor, cx| {
        editor.open_page_of_board(kyoto, None, cx);
    });
    cx.run_until_parked();
    let delete = |card: usize, cx: &mut VisualTestContext| {
        shift_click_card(card, cx);
        cx.simulate_keystrokes("backspace");
        cx.run_until_parked();
    };
    // Another page's card: the panel stays.
    delete(1, cx);
    editor.read_with(cx, |editor, _| {
        assert!(editor.workspace.is_in_trash(osaka));
        assert_eq!(editor.panel_page(), Some(kyoto));
    });
    delete(0, cx);
    editor.read_with(cx, |editor, _| {
        assert!(editor.workspace.is_in_trash(kyoto));
        assert!(!editor.is_panel_open());
    });
    assert!(!is_drawn("side-panel", cx));
    cx.simulate_keystrokes("secondary-z");
    editor.read_with(cx, |editor, _| {
        assert!(!editor.workspace.is_in_trash(kyoto));
    });
}

#[gpui::test]
fn an_arrow_starts_from_the_dots_of_an_element_under_the_pointer(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    let kyoto = saved(&editor, cx).elements[0].id;
    assert!(!is_drawn("whiteboard-hover-arrow-0", cx));
    let centre = center_of_card(0, cx);
    cx.simulate_mouse_move(centre, None, Modifiers::none());
    cx.run_until_parked();
    let dot = cx
        .debug_bounds("whiteboard-hover-arrow-2")
        .expect("around the card")
        .center();
    // On its way to the dot, out of the card.
    cx.simulate_mouse_move(dot, None, Modifiers::none());
    cx.run_until_parked();
    assert!(is_drawn("whiteboard-hover-arrow-2", cx), "still there");
    cx.simulate_mouse_down(dot, MouseButton::Left, Modifiers::none());
    let end = on_screen(&editor, FREE, cx);
    cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    let arrow = last_element(&editor, cx);
    assert_eq!(arrow.connector().unwrap().start.element(), Some(kyoto));

    cx.simulate_keystrokes("escape");
    let away = on_screen(&editor, CanvasPoint::new(20., 500.), cx);
    cx.simulate_mouse_move(away, None, Modifiers::none());
    cx.run_until_parked();
    assert!(!is_drawn("whiteboard-hover-arrow-2", cx), "gone");
}

#[gpui::test]
fn the_hand_is_closed_only_while_something_is_dragged(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let drags = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| editor.drags_on_board())
    };
    let start = center_of_card(0, cx);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    assert!(!drags(cx), "only pressed");
    let end = start + point(px(60.), px(80.));
    cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
    assert!(drags(cx));
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    assert!(!drags(cx));
}

#[gpui::test]
fn over_a_board_the_sidebar_lifts_pills_without_moving_and_the_capsule_lines_up(
    cx: &mut TestAppContext,
) {
    let parts = [
        "sidebar-search",
        "favourites-heading",
        "sidebar-row-0",
        "new-page",
    ];
    let (editor, cx, [board, ..]) = open_cities(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    let pills = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            editor.sidebar_pills.amount(std::time::Instant::now())
        })
    };
    // Where each part's text or icon starts, and how high it is: over a
    // board, the rows' highlights keep off the pill's sides, not their text.
    let places = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        let text_inset = editor.read_with(cx, |editor, _| editor.sidebar_text_inset());
        parts.map(|part| {
            let bounds = cx.debug_bounds(part).expect(part);
            let in_tree = part != "sidebar-search" && part != "new-page";
            let text_left = if in_tree {
                bounds.left() + px(text_inset)
            } else {
                bounds.left()
            };
            (text_left, bounds.top(), bounds.size.height)
        })
    };
    assert_eq!(pills(cx), 1., "lifted over a board");
    let over_the_board = places(cx);
    // Without tabs, the capsule takes their place, sidebar pinned or not.
    let tab_top = px(crate::theme::TAB_BAR_TOP);
    let toggle_sidebar = |cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("secondary-s");
        editor.update(cx, |editor, cx| {
            editor.sidebar_motion.finish();
            cx.notify();
        });
    };
    let capsule_top = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.debug_bounds("whiteboard-capsule").unwrap().top()
    };
    assert_eq!(capsule_top(cx), tab_top);
    toggle_sidebar(cx);
    assert_eq!(capsule_top(cx), tab_top, "sidebar hidden");
    toggle_sidebar(cx);

    // Over a page, flat, with everything exactly where it was.
    editor.update(cx, |editor, cx| {
        let notes = editor.workspace.root_documents()[0];
        editor.open_document(notes, cx);
    });
    assert_eq!(pills(cx), 0.);
    assert_eq!(places(cx), over_the_board);

    // With tabs, the capsule starts where they do, level with the search.
    editor.update(cx, |editor, cx| editor.open_in_new_tab(board, cx));
    assert_eq!(pills(cx), 1.);
    let tab = cx.debug_bounds("tab-0").expect("two tabs");
    let capsule = cx.debug_bounds("whiteboard-capsule").unwrap();
    let search = cx.debug_bounds("sidebar-search").unwrap();
    assert_eq!(capsule.left(), tab.left());
    assert_eq!(capsule.top(), search.top());
    assert_eq!(capsule.size.height, search.size.height);
    toggle_sidebar(cx);
    assert_eq!(
        capsule_top(cx),
        search.top(),
        "under the tabs, sidebar hidden"
    );
    let tab = cx.debug_bounds("tab-0").unwrap();
    let hidden_capsule = cx.debug_bounds("whiteboard-capsule").unwrap();
    assert_eq!(
        hidden_capsule.left(),
        tab.left(),
        "on the tabs, sidebar hidden"
    );
    toggle_sidebar(cx);

    // Scrolling the tabs sideways leaves the board where it is.
    let camera = |cx: &mut VisualTestContext| {
        editor.read_with(cx, |editor, _| {
            editor.pane.whiteboard.as_ref().unwrap().camera.origin
        })
    };
    let before = camera(cx);
    let tab = cx.debug_bounds("tab-0").unwrap();
    cx.simulate_event(gpui::ScrollEvent {
        position: tab.center(),
        delta: gpui::ScrollDelta::Pixels(point(px(-60.), px(0.))),
        ..Default::default()
    });
    cx.run_until_parked();
    assert_eq!(camera(cx), before);
    assert!(search.right() < capsule.left(), "a gap, not touching");
}

#[gpui::test]
fn a_text_is_as_wide_as_its_lines_until_it_is_made_narrower(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    cx.simulate_keystrokes("t");
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    let text = last_element(&editor, cx).id;
    cx.simulate_input("two words");
    let short = drawn_frame_of(&editor, text, cx);
    cx.simulate_input(" and many more");
    let long = drawn_frame_of(&editor, text, cx);
    assert!(
        long.size.width > 1.5 * short.size.width,
        "{short:?} {long:?}"
    );
    assert_eq!(long.size.height, short.size.height, "on one line");
    assert_eq!(long.origin, short.origin);
    cx.simulate_keystrokes("enter");
    assert_eq!(last_element(&editor, cx).frame, long, "and is saved");

    // Its right side dragged to the left: it wraps, and keeps that width.
    let side = last_element(&editor, cx).anchor(atelier_core::ElementSide::Right);
    let to = CanvasPoint::new(long.origin.x + 108., side.y);
    drag_canvas(&editor, side, to, Modifiers::none(), cx);
    let narrow = last_element(&editor, cx).frame;
    assert!(narrow.size.width < 120., "{narrow:?}");
    assert!(narrow.size.height > long.size.height);
    cx.simulate_keystrokes("enter");
    cx.simulate_input(" still");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        last_element(&editor, cx).frame.size.width,
        narrow.size.width
    );
}

/// Draws an arrow from a dot of the first card to `end`.
fn arrow_from_first_card(
    editor: &Entity<Editor>,
    end: CanvasPoint,
    cx: &mut VisualTestContext,
) -> ElementId {
    cx.update(|_, cx| cx.set_reduce_motion(true));
    let centre = center_of_card(0, cx);
    cx.simulate_mouse_move(centre, None, Modifiers::none());
    cx.run_until_parked();
    let dot = cx
        .debug_bounds("whiteboard-hover-arrow-2")
        .unwrap()
        .center();
    cx.simulate_mouse_down(dot, MouseButton::Left, Modifiers::none());
    let end = on_screen(editor, end, cx);
    cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let arrow = last_element(editor, cx);
    assert!(arrow.connector().is_some());
    arrow.id
}

#[gpui::test]
fn an_arrow_released_over_nothing_asks_what_goes_there(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let arrow = arrow_from_first_card(&editor, FREE, cx);
    assert!(is_drawn("page-palette", cx));
    cx.simulate_input("diam");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(!is_drawn("page-palette", cx));
    let shape = last_element(&editor, cx);
    assert!(matches!(&shape.kind, ElementKind::Shape(shape) if shape.form == ShapeForm::Diamond));
    let end_of_arrow = |cx: &mut VisualTestContext| {
        let board = saved(&editor, cx);
        board.element(arrow).unwrap().connector().unwrap().end
    };
    assert_eq!(end_of_arrow(cx).element(), Some(shape.id));
    // Both the shape and the arrow's hold on it are one step.
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(end_of_arrow(cx).element(), None);
    assert!(saved(&editor, cx).element(shape.id).is_none());
}

#[gpui::test]
fn what_goes_at_the_end_of_an_arrow_is_listed_by_group(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    arrow_from_first_card(&editor, FREE, cx);
    for group in [
        "palette-group-Documents",
        "palette-group-Text and notes",
        "palette-group-Shapes",
    ] {
        assert!(is_drawn(group, cx), "{group}");
    }
    assert!(!is_drawn("palette-group-Existing documents", cx));
    // More than a palette usually lists: none is cut.
    let choices = editor.read_with(cx, |editor, _| editor.page_palette_choices());
    for tool in [BoardTool::Table, BoardTool::Shape(ShapeForm::TriangleDown)] {
        assert!(choices.contains(&PaletteChoice::Element(tool)), "{tool:?}");
    }
    // Only the groups with a result keep their title.
    cx.simulate_input("osak");
    assert!(is_drawn("palette-group-Existing documents", cx));
    assert!(!is_drawn("palette-group-Shapes", cx));
}

#[gpui::test]
fn the_end_of_an_arrow_can_take_a_link_to_a_document(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let arrow = arrow_from_first_card(&editor, FREE, cx);
    cx.simulate_input("link");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        let purpose = editor.page_palette.as_ref().map(|palette| palette.purpose);
        assert_eq!(purpose, Some(PalettePurpose::LinkAtArrow(arrow)));
    });
    cx.simulate_input("notes");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let link = last_element(&editor, cx);
    assert!(matches!(link.kind, ElementKind::Link(_)));
    let board = saved(&editor, cx);
    let connector = board.element(arrow).unwrap().connector().unwrap();
    assert_eq!(connector.end.element(), Some(link.id));
}

#[gpui::test]
fn the_end_of_an_arrow_can_take_a_document_or_stay_free(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let arrow = arrow_from_first_card(&editor, FREE, cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!is_drawn("page-palette", cx));
    assert_eq!(last_element(&editor, cx).id, arrow, "the arrow stays");

    let notes = editor.read_with(cx, |editor, _| editor.workspace.root_documents()[0]);
    cx.simulate_keystrokes("secondary-z");
    let arrow = arrow_from_first_card(&editor, FREE, cx);
    cx.simulate_input("notes");
    editor.read_with(cx, |editor, _| {
        let found = editor.page_palette_choices();
        assert!(found.contains(&PaletteChoice::Page(notes)), "{found:?}");
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let link = last_element(&editor, cx);
    assert!(matches!(&link.kind, ElementKind::Link(card) if card.document == notes));
    let board = saved(&editor, cx);
    let end = board.element(arrow).unwrap().connector().unwrap().end;
    assert_eq!(end.element(), Some(link.id));
}

// --- Siblings -------------------------------------------------------------------

/// The dot on the right of the element selected alone.
const RIGHT_DOT: &str = "whiteboard-arrow-from-1";

#[gpui::test]
fn a_click_on_a_dot_adds_the_same_shape_joined_by_an_arrow(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let square = place_square(&editor, cx);
    let count = saved(&editor, cx).elements.len();
    click(RIGHT_DOT, cx);
    let board = saved(&editor, cx);
    assert_eq!(board.elements.len(), count + 2, "a shape and its arrow");
    let sibling = &board.elements[count];
    assert!(
        matches!(&sibling.kind, ElementKind::Shape(shape) if shape.form == ShapeForm::Rectangle)
    );
    assert_eq!(sibling.frame.size, square.frame.size);
    assert_eq!(sibling.frame.origin.y, square.frame.origin.y);
    assert!(sibling.frame.origin.x > square.frame.right());
    let arrow = &board.elements[count + 1];
    assert_eq!(
        arrow_ends(arrow).map(ConnectorEnd::element),
        [Some(square.id), Some(sibling.id)]
    );
    assert_eq!(selection(&editor, cx), [sibling.id]);

    // The next click goes on from it.
    click(RIGHT_DOT, cx);
    assert_eq!(saved(&editor, cx).elements.len(), count + 4);
    cx.simulate_keystrokes("secondary-z secondary-z");
    assert_eq!(saved(&editor, cx).elements.len(), count, "one step each");
}

#[gpui::test]
fn option_and_an_arrow_key_add_a_sibling_on_that_side(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let square = place_square(&editor, cx);
    let count = saved(&editor, cx).elements.len();
    for (key, is_there) in [
        (
            "alt-right",
            (|new, old| new.x > old.x) as fn(CanvasPoint, CanvasPoint) -> bool,
        ),
        ("alt-left", |new, old| new.x < old.x),
        ("alt-up", |new, old| new.y < old.y),
        ("alt-down", |new, old| new.y > old.y),
    ] {
        cx.simulate_keystrokes(key);
        let board = saved(&editor, cx);
        assert_eq!(board.elements.len(), count + 2, "{key}: a shape, an arrow");
        let &[sibling] = selection(&editor, cx).as_slice() else {
            panic!("{key}: the sibling alone is selected");
        };
        let sibling = board.element(sibling).unwrap();
        assert!(
            is_there(sibling.frame.centre(), square.frame.centre()),
            "{key}"
        );
        assert_eq!(sibling.frame.size, square.frame.size);
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(saved(&editor, cx).elements.len(), count, "one undo step");
        editor.update(cx, |editor, _| {
            editor.pane.whiteboard.as_mut().unwrap().selected = vec![square.id];
        });
    }
}

#[gpui::test]
fn option_and_an_arrow_key_do_nothing_without_one_element(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let before = saved(&editor, cx);
    cx.simulate_keystrokes("alt-right");
    cx.simulate_keystrokes("secondary-a alt-right");
    assert_eq!(saved(&editor, cx), before);
}

#[gpui::test]
fn option_and_an_arrow_key_ask_what_goes_after_a_document(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    shift_click_card(0, cx);
    cx.simulate_keystrokes("alt-down");
    assert!(is_drawn("page-palette", cx));
    let arrow = last_element(&editor, cx);
    assert!(arrow.connector().is_some());
}

#[gpui::test]
fn the_sibling_of_a_sticky_note_is_written_in_at_once(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    cx.simulate_keystrokes("s");
    click_canvas(&editor, FREE, Modifiers::none(), cx);
    cx.simulate_input("First");
    cx.simulate_keystrokes("escape");
    click(RIGHT_DOT, cx);
    cx.simulate_input("Second");
    cx.simulate_keystrokes("escape");
    let board = saved(&editor, cx);
    let notes: Vec<&str> = board
        .elements
        .iter()
        .filter(|element| matches!(element.kind, ElementKind::Shape(_)))
        .filter_map(WhiteboardElement::text)
        .collect();
    assert_eq!(notes, ["First", "Second"]);
}

#[gpui::test]
fn a_sibling_out_of_view_is_glided_to(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    place_square(&editor, cx);
    for _ in 0..8 {
        click(RIGHT_DOT, cx);
        cx.run_until_parked();
        editor.update(cx, |editor, cx| {
            editor.pane.whiteboard.as_mut().unwrap().finish_glide();
            cx.notify();
        });
        cx.run_until_parked();
    }
    let sibling = selection(&editor, cx)[0];
    let frame = saved(&editor, cx).element(sibling).unwrap().frame;
    let centre = on_screen(&editor, frame.centre(), cx);
    assert_eq!(saved(&editor, cx).elements.len(), 3 + 1 + 2 * 8);
    let bounds = editor.read_with(cx, |editor, _| {
        editor.pane.whiteboard.as_ref().unwrap().canvas_bounds()
    });
    assert!(bounds.unwrap().contains(&centre));
}

#[gpui::test]
fn a_click_on_the_dot_of_a_document_asks_what_goes_there(cx: &mut TestAppContext) {
    let (editor, cx, _) = open_cities(cx);
    let kyoto = saved(&editor, cx).elements[0].id;
    let centre = center_of_card(0, cx);
    cx.simulate_mouse_move(centre, None, Modifiers::none());
    cx.run_until_parked();
    click("whiteboard-hover-arrow-2", cx);
    assert!(is_drawn("page-palette", cx));
    cx.simulate_input("sticky");
    cx.simulate_keystrokes("enter");
    let board = saved(&editor, cx);
    let arrow = board
        .elements
        .iter()
        .find(|element| element.connector().is_some())
        .expect("an arrow");
    let [start, end] = arrow_ends(arrow).map(ConnectorEnd::element);
    assert_eq!(start, Some(kyoto));
    let note = board.element(end.expect("held")).unwrap();
    assert!(matches!(&note.kind, ElementKind::Shape(shape) if shape.form == ShapeForm::StickyNote));
}

// --- The tablet mode --------------------------------------------------------------

/// "Cities" in the tablet mode.
fn open_tablet_board(cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext) {
    let (editor, cx, _) = open_cities(cx);
    click("whiteboard-tablet-mode", cx);
    cx.run_until_parked();
    (editor, cx)
}

/// Draws through `places` with the tool in hand, without lifting it.
fn press_through(editor: &Entity<Editor>, places: &[CanvasPoint], cx: &mut VisualTestContext) {
    let start = on_screen(editor, places[0], cx);
    cx.simulate_mouse_move(start, None, Modifiers::none());
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    for &place in &places[1..] {
        let place = on_screen(editor, place, cx);
        cx.simulate_mouse_move(place, MouseButton::Left, Modifiers::none());
    }
}

/// Lifts the tool at `place`.
fn lift_at(editor: &Entity<Editor>, place: CanvasPoint, cx: &mut VisualTestContext) {
    let place = on_screen(editor, place, cx);
    cx.simulate_mouse_up(place, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

/// The outline of a square of `side` whose corner is `corner`, closed.
fn square_outline(corner: CanvasPoint, side: f32) -> Vec<CanvasPoint> {
    let steps = 12;
    let along = |step: usize| side * step as f32 / steps as f32;
    let at = |x: f32, y: f32| corner.moved_by(CanvasOffset::new(x, y));
    let mut outline = Vec::new();
    outline.extend((0..steps).map(|step| at(along(step), 0.)));
    outline.extend((0..steps).map(|step| at(side, along(step))));
    outline.extend((0..steps).map(|step| at(side - along(step), side)));
    outline.extend((0..=steps).map(|step| at(0., side - along(step))));
    outline
}

#[gpui::test]
fn the_tablet_mode_moves_the_pens_to_their_own_bar(cx: &mut TestAppContext) {
    let (editor, cx) = open_tablet_board(cx);
    assert!(is_drawn("whiteboard-ink-bar", cx));
    assert!(!is_drawn("whiteboard-pen", cx));
    click("whiteboard-ink-pencil", cx);
    assert!(is_drawn("board-size-4", cx), "its sizes");
    assert!(is_drawn("board-color-0", cx), "and its colours");

    // Off again, a tool of the mode alone doesn't stay in hand.
    click("whiteboard-ink-fine-liner", cx);
    click("whiteboard-tablet-mode", cx);
    assert!(!is_drawn("whiteboard-ink-bar", cx));
    assert!(is_drawn("whiteboard-pen", cx));
    assert_eq!(tool_in_hand(&editor, cx), BoardTool::Select);
}

#[gpui::test]
fn a_line_has_the_size_and_the_ink_of_its_pen(cx: &mut TestAppContext) {
    let (editor, cx) = open_tablet_board(cx);
    let line = [FREE, CanvasPoint::new(FREE.x + 60., FREE.y + 20.)];
    click("whiteboard-ink-fine-liner", cx);
    click("board-size-4", cx);
    press_through(&editor, &line, cx);
    lift_at(&editor, line[1], cx);
    let board = saved(&editor, cx);
    let stroke = board.strokes.iter().next().expect("a line");
    assert_eq!(stroke.tool, StrokeTool::Monoline);
    assert_eq!(
        stroke.canvas_width(),
        crate::theme::BOARD_FINE_LINER_WIDTHS.1
    );
    assert!(stroke.points.iter().all(|point| point.brush.is_none()));
}

#[gpui::test]
fn the_pressure_of_the_pen_is_kept_and_its_other_end_erases(cx: &mut TestAppContext) {
    let (editor, cx) = open_tablet_board(cx);
    let hold_pen = |pressure: f32, erases: bool, cx: &mut VisualTestContext| {
        editor.update(cx, |editor, _| {
            editor.pen.set(PenState {
                tip: PenTip {
                    pressure: Some(pressure),
                    tilt: None,
                },
                erases,
                is_finger: false,
            });
        });
    };
    let line = [FREE, CanvasPoint::new(FREE.x + 60., FREE.y + 20.)];
    click("whiteboard-ink-pen", cx);
    hold_pen(0.5, false, cx);
    press_through(&editor, &line, cx);
    lift_at(&editor, line[1], cx);
    let board = saved(&editor, cx);
    let stroke = board.strokes.iter().next().expect("a line");
    assert!(
        stroke
            .points
            .iter()
            .all(|point| point.force.is_some() && point.brush.is_some())
    );

    hold_pen(0.5, true, cx);
    press_through(&editor, &line, cx);
    lift_at(&editor, line[1], cx);
    assert_eq!(saved(&editor, cx).strokes.iter().count(), 0, "erased");
    assert_eq!(
        tool_in_hand(&editor, cx),
        BoardTool::Write(HandTool::Pen),
        "the pen stays in hand"
    );
}

#[gpui::test]
fn a_square_drawn_and_held_becomes_a_shape(cx: &mut TestAppContext) {
    let (editor, cx) = open_tablet_board(cx);
    click("whiteboard-ink-pen", cx);
    let outline = square_outline(FREE, 120.);
    let count = saved(&editor, cx).elements.len();

    // Lifted at once, it stays a line.
    press_through(&editor, &outline, cx);
    lift_at(&editor, FREE, cx);
    assert_eq!(saved(&editor, cx).strokes.iter().count(), 1);
    cx.simulate_keystrokes("secondary-z");

    press_through(&editor, &outline, cx);
    cx.executor().advance_clock(Duration::from_millis(600));
    cx.run_until_parked();
    lift_at(&editor, FREE, cx);
    let board = saved(&editor, cx);
    assert_eq!(board.strokes.iter().count(), 0);
    assert_eq!(board.elements.len(), count + 1);
    assert!(
        matches!(&last_element(&editor, cx).kind, ElementKind::Shape(shape) if shape.form == ShapeForm::Rectangle)
    );
}

#[gpui::test]
fn the_lasso_takes_what_is_inside_then_moves_it(cx: &mut TestAppContext) {
    let (editor, cx) = open_tablet_board(cx);
    click("whiteboard-ink-fine-liner", cx);
    let inside = [
        CanvasPoint::new(FREE.x + 40., FREE.y + 40.),
        CanvasPoint::new(FREE.x + 80., FREE.y + 60.),
    ];
    press_through(&editor, &inside, cx);
    lift_at(&editor, inside[1], cx);
    let stroke = saved(&editor, cx).strokes.iter().next().unwrap().id;

    click("whiteboard-ink-lasso", cx);
    press_through(&editor, &square_outline(FREE, 120.), cx);
    lift_at(&editor, FREE, cx);
    assert_eq!(selection(&editor, cx), [stroke]);

    let left_of = |cx: &mut VisualTestContext| {
        let board = saved(&editor, cx);
        board.strokes.get(stroke).unwrap().bounds().origin.x
    };
    let before = left_of(cx);
    let from = CanvasPoint::new(FREE.x + 60., FREE.y + 50.);
    let to = CanvasPoint::new(from.x + 90., from.y);
    press_through(&editor, &[from, to], cx);
    lift_at(&editor, to, cx);
    assert!((left_of(cx) - before - 90.).abs() < 1.);
    assert_eq!(selection(&editor, cx), [stroke], "still selected");

    click("whiteboard-ink-delete", cx);
    assert_eq!(saved(&editor, cx).strokes.iter().count(), 0);
    click("whiteboard-ink-undo", cx);
    assert_eq!(saved(&editor, cx).strokes.iter().count(), 1);
}

#[gpui::test]
fn a_finger_never_writes_with_the_pen_in_hand(cx: &mut TestAppContext) {
    let (editor, cx) = open_tablet_board(cx);
    let square = place_square(&editor, cx).id;
    click("whiteboard-ink-pen", cx);
    editor.update(cx, |editor, _| {
        editor.pen.set(PenState {
            is_finger: true,
            ..PenState::default()
        });
    });
    press_through(&editor, &[FREE], cx);
    lift_at(&editor, FREE, cx);
    assert_eq!(saved(&editor, cx).strokes.iter().count(), 0);
    assert_eq!(selection(&editor, cx), [square], "it selects");
}
