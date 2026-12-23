//! `--stress-whiteboard`: a generated whiteboard, to measure how smoothly a
//! big board moves and to see every kind of element at once. It lives in
//! memory only, so it never mixes with real notes.
//!
//! - Around its origin: one of everything a board holds.
//! - Under it: a sheet of `n` strokes (`--stress-whiteboard <n>`, 20,000 by
//!   default, about 40 pages of handwriting) and a hundred shapes joined by
//!   arrows.
//!
//! ```text
//! cargo run --release -- --stress-whiteboard 20000 --scroll-test
//! ```

use atelier_core::{
    Block, BlockFont, BlockKind, BoardText, BoardTextSize, CanvasPoint, CanvasRect, CanvasSize,
    Connector, ConnectorEnd, ConnectorRoute, DocumentDisplay, DocumentId, DocumentKind, ElementId,
    ElementKind, OptionColor, Shape, ShapeForm, Stroke, StrokeColor, StrokePoint, StrokeTool,
    TextTable, Whiteboard, WhiteboardElement, Workspace,
};

use crate::sample::StressRandom;

/// Strokes when `--stress-whiteboard` has no number.
pub(crate) const DEFAULT_STROKE_COUNT: usize = 20_000;

/// Strokes on a line of the generated handwriting, and points in each.
const STROKES_PER_LINE: usize = 100;
const POINTS_PER_STROKE: usize = 24;

/// The number of strokes asked on the command line, `None` without
/// `--stress-whiteboard`.
pub fn stroke_count_from_args(args: &[String]) -> Option<usize> {
    let position = args.iter().position(|arg| arg == "--stress-whiteboard")?;
    Some(
        args.get(position + 1)
            .and_then(|count| count.parse().ok())
            .unwrap_or(DEFAULT_STROKE_COUNT),
    )
}

/// Builds the workspace, and returns it with its only page (the editor
/// starts on a page, then opens the whiteboard).
pub fn build(stroke_count: usize) -> (Workspace, DocumentId) {
    let mut workspace = Workspace::new();
    let start_page = workspace.create_page("Start");
    let board = workspace.create_whiteboard("Big whiteboard");
    add_documents(&mut workspace, board);
    workspace.edit_whiteboard(board, |board| {
        add_one_of_everything(board);
        add_joined_shapes(board);
        add_handwriting(board, stroke_count);
    });
    (workspace, start_page)
}

/// A page and a database shown by their content, and a card joined to them.
fn add_documents(workspace: &mut Workspace, board: DocumentId) {
    let place = |workspace: &mut Workspace, kind, title: &str, x: f32, y: f32| {
        workspace
            .create_on_whiteboard(board, kind, title, CanvasPoint::new(x, y))
            .expect("the board was just created")
    };
    let trip = place(workspace, DocumentKind::Page, "Spring trip", 0., 0.);
    workspace.edit_page(trip, |page| {
        page.blocks.truncate(1);
        page.blocks.extend([
            Block::new(BlockKind::Heading2, "Before leaving"),
            Block::new(BlockKind::Todo { checked: true }, "Book the train"),
            Block::new(BlockKind::Todo { checked: false }, "Choose a hotel"),
            Block::new(BlockKind::Heading2, "Ideas"),
        ]);
        for day in 1..=30 {
            page.blocks.push(Block::new(
                BlockKind::Bulleted,
                format!("Day {day}: a walk, a garden and something good to eat."),
            ));
        }
    });
    let books = place(workspace, DocumentKind::Database, "Books", 540., 0.);
    for title in ["The long river", "Maps of the sky", "A quiet kitchen"] {
        workspace
            .add_database_row(books, title)
            .expect("the database was just created");
    }
    place(workspace, DocumentKind::Whiteboard, "Sketches", 0., -144.);
    let shown: Vec<ElementId> = workspace
        .whiteboard(board)
        .expect("the board was just created")
        .elements
        .iter()
        .take(2)
        .map(|element| element.id)
        .collect();
    for &element in &shown {
        workspace.show_on_whiteboard(board, element, DocumentDisplay::Content);
    }
    workspace.edit_whiteboard(board, |board| {
        let mut arrow = connector(shown[0], shown[1], ConnectorRoute::Curved);
        arrow.label = "to read there".to_string();
        arrow.color = OptionColor::Blue;
        board.add_element(element(
            ElementKind::Connector(arrow),
            CanvasRect::default(),
        ));
    });
}

fn element(kind: ElementKind, frame: CanvasRect) -> WhiteboardElement {
    WhiteboardElement::new(kind, frame)
}

fn connector(from: ElementId, to: ElementId, route: ConnectorRoute) -> Connector {
    let end = |element| ConnectorEnd::Attached {
        element,
        side: None,
    };
    Connector {
        start: end(from),
        end: end(to),
        route,
        start_arrow: false,
        end_arrow: true,
        color: OptionColor::Default,
        label: String::new(),
        font: BlockFont::Sans,
    }
}

fn shape(form: ShapeForm, text: &str, color: OptionColor, filled: bool) -> ElementKind {
    ElementKind::Shape(Shape {
        form,
        color,
        filled,
        text: text.to_string(),
        font: BlockFont::Sans,
    })
}

/// The seven shapes in a section, a free text and a table.
fn add_one_of_everything(board: &mut Whiteboard) {
    board.add_element(element(
        ElementKind::Section {
            title: "Shapes".to_string(),
            color: OptionColor::Purple,
        },
        CanvasRect::new(CanvasPoint::new(1350., 0.), CanvasSize::new(720., 396.)),
    ));
    let colors = [
        OptionColor::Default,
        OptionColor::Blue,
        OptionColor::Green,
        OptionColor::Yellow,
        OptionColor::Red,
        OptionColor::Pink,
        OptionColor::Brown,
    ];
    for (index, (form, color)) in ShapeForm::ALL.into_iter().zip(colors).enumerate() {
        let place = CanvasPoint::new(
            1386. + (index % 4) as f32 * 162.,
            36. + (index / 4) as f32 * 180.,
        );
        board.add_element(element(
            shape(form, "Idea", color, index % 2 == 1),
            CanvasRect::new(place, CanvasSize::new(144., 144.)),
        ));
    }
    board.add_element(element(
        ElementKind::Text(BoardText {
            text: "A free text,\non two lines".to_string(),
            size: BoardTextSize::Large,
            color: OptionColor::Orange,
            font: BlockFont::Serif,
        }),
        CanvasRect::new(CanvasPoint::new(1350., 432.), CanvasSize::new(360., 90.)),
    ));
    let mut table = TextTable::new(3, 3);
    for (column, name) in ["City", "Days", "With"].into_iter().enumerate() {
        table.set_cell(0, column, name);
    }
    table.set_cell(1, 0, "Kyoto");
    table.set_cell(1, 1, "4");
    table.has_header = true;
    board.add_element(element(
        ElementKind::Table(table),
        CanvasRect::new(CanvasPoint::new(1746., 432.), CanvasSize::new(432., 108.)),
    ));
}

/// A hundred shapes, each joined to the next one.
pub(crate) fn add_joined_shapes(board: &mut Whiteboard) {
    let mut previous = None;
    for index in 0..100_usize {
        let place = CanvasPoint::new(
            (index % 20) as f32 * 216.,
            720. + (index / 20) as f32 * 180.,
        );
        let placed = board.add_element(element(
            shape(
                ShapeForm::ALL[index % 7],
                &format!("Step {index}"),
                OptionColor::Default,
                false,
            ),
            CanvasRect::new(place, CanvasSize::new(144., 108.)),
        ));
        if let Some(previous) = previous {
            let route = [
                ConnectorRoute::Elbow,
                ConnectorRoute::Curved,
                ConnectorRoute::Straight,
            ][index % 3];
            board.add_element(element(
                ElementKind::Connector(connector(previous, placed, route)),
                CanvasRect::default(),
            ));
        }
        previous = Some(placed);
    }
}

/// Lines of waves the size of handwriting.
pub(crate) fn add_handwriting(board: &mut Whiteboard, stroke_count: usize) {
    let mut random = StressRandom(7);
    for index in 0..stroke_count {
        let line = index / STROKES_PER_LINE;
        let left = (index % STROKES_PER_LINE) as f32 * 30.;
        let top = 1700. + line as f32 * 36.;
        let height = 8. + random.below(10) as f32;
        let points = (0..POINTS_PER_STROKE)
            .map(|step| {
                let along = step as f32 / POINTS_PER_STROKE as f32;
                let place = CanvasPoint::new(
                    left + along * 24.,
                    top + (along * 9.).sin() * height / 2. + height / 2.,
                );
                StrokePoint::new(place, step as u32 * 8)
            })
            .collect();
        board.add_stroke(Stroke {
            id: ElementId::new(),
            layer: 0,
            tool: StrokeTool::Pen,
            color: StrokeColor::Named(OptionColor::Default),
            width: 48,
            started_at: index as f64 * 0.3,
            points,
            transform: None,
            mask: None,
            random_seed: 0,
            engine: None,
        });
    }
}
