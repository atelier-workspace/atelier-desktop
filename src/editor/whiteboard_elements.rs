//! How a whiteboard's elements, its arrows and its selection are drawn
//! (ADR 0067).
//!
//! - The core says where things are: the outline of a shape, the path of an
//!   arrow, the order from back to front. This file only turns it into
//!   pixels at the board's zoom.
//! - Elements hear no press themselves: the canvas under them asks the core
//!   what was pressed (see `whiteboard_gestures`). Only the handles drawn
//!   over the selection do.
//! - What is off screen isn't drawn.
//! - A single selected element shows its eight resizing handles and, out of
//!   its sides, four dots that start an arrow. A selected arrow shows a knob
//!   at each end, to take it elsewhere.

use atelier_core::{
    BlockFont, BlockKind, CanvasPoint, CanvasRect, Connector, DocumentDisplay, ElementId,
    ElementKind, ElementSide, OptionColor, ResizeHandle, SECTION_TITLE_HEIGHT, Shape, ShapeForm,
    TextTable, Whiteboard, WhiteboardElement, arrowhead, path_middle,
};
use gpui::{
    AnyElement, App, Bounds, Context, CursorStyle, FontWeight, Hsla, MouseButton, MouseDownEvent,
    ObjectFit, PathBuilder, Pixels, Point, Window, canvas, div, img, outline, point, prelude::*,
    px, size, svg,
};

use super::Editor;
use super::decoded_images::ImageUse;
use super::file_blocks::readable_size;
use super::tooltip;
use super::whiteboard_gestures::BoardGesture;
use super::whiteboard_ink::round_line;
use super::whiteboard_siblings::action_adding_sibling;
use super::whiteboard_strokes::render_stroke_in_hand;
use super::whiteboard_strokes::{BoardPart, render_strokes};
use super::whiteboard_text::{
    BoardTextPlace, BoardTextStyle, FreeTextBox, TypedTextLook, board_text, text_color,
};
use super::whiteboard_view::{Camera, WhiteboardView};
use crate::theme;

/// Draws the closed line through `points` (pixels of the window), filled
/// with `inside` and edged with `edge`.
fn paint_closed_shape(
    points: &[Point<Pixels>],
    inside: Option<Hsla>,
    edge: Hsla,
    edge_width: f32,
    window: &mut Window,
) {
    if let Some(inside) = inside {
        paint_line(points, true, PathBuilder::fill(), inside, window);
    }
    paint_line(
        points,
        true,
        PathBuilder::stroke(px(edge_width)),
        edge,
        window,
    );
}

/// Draws the line through `points`, closed or open, as `builder` makes it.
fn paint_line(
    points: &[Point<Pixels>],
    is_closed: bool,
    mut builder: PathBuilder,
    color: Hsla,
    window: &mut Window,
) {
    let Some((first, rest)) = points.split_first() else {
        return;
    };
    builder.move_to(*first);
    for next in rest {
        builder.line_to(*next);
    }
    if is_closed {
        builder.close();
    }
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

/// `points` of the canvas, in the window where the canvas fills `bounds`.
fn on_screen(points: &[CanvasPoint], camera: Camera, bounds: Bounds<Pixels>) -> Vec<Point<Pixels>> {
    points
        .iter()
        .map(|&point| bounds.origin + camera.to_view(point))
        .collect()
}

/// A layer over the whole board.
fn over_the_board(layer: impl IntoElement + Styled) -> AnyElement {
    layer
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
}

/// An element's box on the board, at `frame`.
fn element_box(frame: CanvasRect, camera: Camera) -> gpui::Div {
    let corner = camera.to_view(frame.origin);
    div()
        .absolute()
        .left(corner.x)
        .top(corner.y)
        .w(px(frame.size.width * camera.zoom))
        .h(px(frame.size.height * camera.zoom))
}

impl WhiteboardView {
    /// How the text at `place` of `element` is being typed, if it is, with
    /// what was typed so far.
    fn typed_text(
        &self,
        element: ElementId,
        place: BoardTextPlace,
    ) -> Option<(String, TypedTextLook)> {
        let editing = self.text_editing.as_ref()?;
        (editing.element == element && editing.place == place)
            .then(|| (editing.field.text().to_string(), editing.look()))
    }
}

impl Editor {
    /// Everything the board holds that is on screen, back to front, then the
    /// line being drawn by hand.
    pub(super) fn render_board_parts(
        &self,
        board: &Whiteboard,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let seen = view.seen_rect();
        let erased: Vec<ElementId> = match &view.gesture {
            Some(BoardGesture::Erase(erased)) => erased.clone(),
            _ => Vec::new(),
        };
        let mut drawn: Vec<AnyElement> = view
            .drawn
            .borrow()
            .parts_in(seen)
            .into_iter()
            .filter_map(|part| match part {
                BoardPart::Element(index) => self.render_element(board, view, index, seen, cx),
                BoardPart::Strokes(run) => Some(render_strokes(run, view.camera, erased.clone())),
            })
            .collect();
        if let Some(BoardGesture::Write(line)) = &view.gesture {
            drawn.extend(render_stroke_in_hand(line, view.camera));
        }
        drawn
    }

    /// The element at `index` of `board`; `None` off screen.
    fn render_element(
        &self,
        board: &Whiteboard,
        view: &WhiteboardView,
        index: usize,
        seen: CanvasRect,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let element = board.elements.get(index)?;
        if let Some(connector) = element.connector() {
            let path = board.drawn_connector_path(element.id)?;
            if !CanvasRect::around(path.iter().copied())?
                .grown_by(theme::BOARD_LABEL_MAX_WIDTH)
                .touches(seen)
            {
                return None;
            }
            return Some(self.render_connector(element.id, connector, path, view, cx));
        }
        // A section's title is above its frame.
        if !element.frame.grown_by(SECTION_TITLE_HEIGHT).touches(seen) {
            return None;
        }
        let leaves_for_tree = self.elements_leaving_for_the_tree().contains(&element.id);
        let is_document = element.shown_document().is_some();
        Some(
            element_box(element.frame, view.camera)
                .id(("whiteboard-element", index))
                .debug_selector(move || {
                    if is_document {
                        format!("whiteboard-card-{index}")
                    } else {
                        format!("whiteboard-element-{index}")
                    }
                })
                .when(leaves_for_tree, |card| card.opacity(0.4))
                .child(self.render_element_body(element, view, cx))
                .into_any_element(),
        )
    }

    /// The faded element that a tool in hand would place, drawn from the top
    /// left of its parent.
    pub(super) fn render_ghost_element(
        &self,
        element: &WhiteboardElement,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let ElementKind::Text(_) = element.kind {
            let size = theme::BOARD_PAGE_TITLE_SIZE * view.camera.zoom;
            return div()
                .text_size(px(size))
                .line_height(px(size * theme::BOARD_LINE_HEIGHT))
                .text_color(theme::palette(cx).text_muted)
                .child("Text")
                .into_any_element();
        }
        if let Some(connector) = element.connector() {
            // Its two ends are free: a board of its own draws its path.
            let mut board = Whiteboard::new("");
            let id = board.add_element(element.clone());
            let path = board.connector_path(id).unwrap_or_default();
            let camera = Camera {
                origin: element.frame.origin,
                zoom: view.camera.zoom,
            };
            return arrow_layer(connector, path, camera, cx);
        }
        div()
            .size_full()
            .relative()
            .child(self.render_element_body(element, view, cx))
            .into_any_element()
    }

    /// What an element shows, filling its frame.
    fn render_element_body(
        &self,
        element: &WhiteboardElement,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let zoom = view.camera.zoom;
        let id = element.id;
        match &element.kind {
            ElementKind::Document(card) | ElementKind::Link(card) => {
                let background = match card.display {
                    DocumentDisplay::Card => theme::palette(cx).surface,
                    DocumentDisplay::Content => theme::palette(cx).page,
                };
                div()
                    .size_full()
                    .rounded(px(theme::WHITEBOARD_CARD_RADIUS * zoom))
                    .bg(background)
                    .border_1()
                    .border_color(theme::palette(cx).stroke)
                    .overflow_hidden()
                    .children(self.render_document_element(element, view, cx))
                    .into_any_element()
            }
            ElementKind::Shape(shape) => self.render_shape(id, shape, element.frame, view, cx),
            ElementKind::Text(text) => {
                let style = BoardTextStyle {
                    font_size: text.size.in_canvas_units() * zoom,
                    color: text_color(text.color, cx),
                    weight: FontWeight::NORMAL,
                    is_centred: false,
                    font: text.font,
                    free_box: Some(FreeTextBox {
                        font_size: text.size.in_canvas_units(),
                        width: element.frame.size.width,
                    }),
                };
                let typed = view.typed_text(id, BoardTextPlace::Element);
                let is_empty = typed.as_ref().is_some_and(|(typed, _)| typed.is_empty());
                let hint = is_empty.then(|| {
                    div()
                        .text_size(px(style.font_size))
                        .line_height(px(style.font_size * theme::BOARD_LINE_HEIGHT))
                        .text_color(theme::palette(cx).placeholder)
                        .child("Type something")
                });
                let (shown, look) = match typed {
                    Some((typed, look)) => (typed, Some(look)),
                    None => (text.text.clone(), None),
                };
                div()
                    .size_full()
                    .children(hint)
                    .child(board_text(shown, style, look))
                    .into_any_element()
            }
            ElementKind::Section { title, color } => {
                self.render_section(id, title, *color, view, cx)
            }
            ElementKind::Table(table) => self.render_board_table(id, table, view, cx),
            ElementKind::Image { image } => {
                let frame = div()
                    .size_full()
                    .rounded(px(theme::BOARD_SHAPE_RADIUS * zoom))
                    .overflow_hidden();
                match self.decoded_images.copy(*image, ImageUse::Block) {
                    Some(copy) => frame
                        .child(img(copy).size_full().object_fit(ObjectFit::Fill))
                        .into_any_element(),
                    None => frame.bg(theme::palette(cx).hover).into_any_element(),
                }
            }
            ElementKind::File { name, size, .. } => {
                let text_size = theme::WHITEBOARD_CARD_TEXT_SIZE * zoom;
                div()
                    .size_full()
                    .px(px(theme::WHITEBOARD_CARD_PADDING * zoom))
                    .flex()
                    .items_center()
                    .gap(px(8. * zoom))
                    .rounded(px(theme::WHITEBOARD_CARD_RADIUS * zoom))
                    .bg(theme::palette(cx).surface)
                    .border_1()
                    .border_color(theme::palette(cx).stroke)
                    .overflow_hidden()
                    .text_size(px(text_size))
                    .line_height(px(text_size * 1.3))
                    .child(
                        svg()
                            .path("icons/paperclip.svg")
                            .flex_none()
                            .size(px(text_size))
                            .text_color(theme::palette(cx).text_muted),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                    .child(
                        div()
                            .flex_none()
                            .text_color(theme::palette(cx).text_muted)
                            .child(readable_size(*size)),
                    )
                    .into_any_element()
            }
            // Drawn by `render_connector`: its path goes past its frame.
            ElementKind::Connector(_) => div().into_any_element(),
        }
    }

    /// A shape: its inside, its edge, then its text in the part of it where
    /// a text fits.
    fn render_shape(
        &self,
        id: ElementId,
        shape: &Shape,
        frame: CanvasRect,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let zoom = view.camera.zoom;
        let outline = shape.form.outline(frame);
        let palette = theme::palette(cx);
        // A sticky note is paper stuck on the board: a richer colour, a
        // shadow, and no line around it.
        let is_note = shape.form == ShapeForm::StickyNote;
        let edge_color = palette.board_ink(shape.color);
        let inside = shape.filled.then(|| palette.board_fill(shape.color));
        let camera = Camera {
            origin: frame.origin,
            zoom,
        };
        let drawing = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let width = (theme::BOARD_OUTLINE_WIDTH * zoom).max(1.);
                let edge = on_screen(&outline.edge, camera, bounds);
                paint_closed_shape(&edge, inside, edge_color, width, window);
                if let Some(inner_line) = &outline.inner_line {
                    let inner_line = on_screen(inner_line, camera, bounds);
                    let builder = PathBuilder::stroke(px(width));
                    paint_line(&inner_line, false, builder, edge_color, window);
                }
            },
        );
        let text_area = shape.form.text_area(frame);
        let corner = camera.to_view(text_area.origin);
        let (shown, look) = match view.typed_text(id, BoardTextPlace::Element) {
            Some((typed, look)) => (typed, Some(look)),
            None => (shape.text.clone(), None),
        };
        let style = BoardTextStyle {
            font_size: theme::BOARD_SHAPE_TEXT_SIZE * zoom,
            color: theme::palette(cx).text,
            weight: FontWeight::NORMAL,
            is_centred: true,
            font: shape.font,
            free_box: None,
        };
        div()
            .size_full()
            .when(is_note, |note| {
                note.rounded(px(theme::BOARD_NOTE_RADIUS * zoom))
                    .bg(palette.board_note(shape.color))
                    .shadow(vec![palette.overlay_shadow(zoom.min(1.))])
            })
            .when(!is_note, |shape| shape.child(over_the_board(drawing)))
            .when(!shown.is_empty() || look.is_some(), |shape| {
                shape.child(
                    div()
                        .absolute()
                        .left(corner.x)
                        .top(corner.y)
                        .w(px(text_area.size.width * zoom))
                        .h(px(text_area.size.height * zoom))
                        .overflow_hidden()
                        .child(board_text(shown, style, look)),
                )
            })
            .into_any_element()
    }

    /// A section: a tinted frame, its title above it.
    fn render_section(
        &self,
        id: ElementId,
        title: &str,
        color: OptionColor,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let zoom = view.camera.zoom;
        let (shown, look) = match view.typed_text(id, BoardTextPlace::Element) {
            Some((typed, look)) => (typed, Some(look)),
            None => (title.to_string(), None),
        };
        let style = BoardTextStyle {
            font_size: theme::BOARD_SECTION_TITLE_SIZE * zoom,
            color: theme::palette(cx).text,
            weight: FontWeight::SEMIBOLD,
            is_centred: false,
            font: BlockFont::Sans,
            free_box: None,
        };
        div()
            .size_full()
            .rounded(px(theme::BOARD_SECTION_RADIUS * zoom))
            .bg(theme::palette(cx).board_section(color))
            .border_1()
            .border_color(theme::palette(cx).stroke_strong)
            .child(
                div()
                    .absolute()
                    .left(px(4. * zoom))
                    .top(px((6. - SECTION_TITLE_HEIGHT) * zoom))
                    .w_full()
                    .h(px((SECTION_TITLE_HEIGHT - 6.) * zoom))
                    .overflow_hidden()
                    .child(board_text(shown, style, look)),
            )
            .into_any_element()
    }

    /// A simple table: cells of the same size, the first row in bold when it
    /// is a header.
    fn render_board_table(
        &self,
        id: ElementId,
        table: &TextTable,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let zoom = view.camera.zoom;
        let stroke = theme::palette(cx).stroke_strong;
        let header_background = theme::palette(cx).hover;
        let text = theme::palette(cx).text;
        let rows = table.rows().iter().enumerate().map(|(row, cells)| {
            let is_header = table.has_header && row == 0;
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .when(row > 0, |line| line.border_t_1().border_color(stroke))
                .when(is_header, |line| line.bg(header_background))
                .children(cells.iter().enumerate().map(|(column, cell)| {
                    let place = BoardTextPlace::Cell { row, column };
                    let (shown, look) = match view.typed_text(id, place) {
                        Some((typed, look)) => (typed, Some(look)),
                        None => (cell.clone(), None),
                    };
                    let is_typed = look.is_some();
                    let style = BoardTextStyle {
                        font_size: theme::BOARD_CELL_TEXT_SIZE * zoom,
                        color: text,
                        weight: if is_header {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        },
                        is_centred: false,
                        font: BlockFont::Sans,
                        free_box: None,
                    };
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .p(px(theme::BOARD_CELL_PADDING * zoom))
                        .when(column > 0, |cell| cell.border_l_1().border_color(stroke))
                        .when(is_typed, |cell| {
                            cell.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .border_2()
                                    .border_color(theme::palette(cx).accent),
                            )
                        })
                        .when(is_typed || !shown.is_empty(), |cell| {
                            cell.child(
                                div()
                                    .relative()
                                    .size_full()
                                    .overflow_hidden()
                                    .child(board_text(shown, style, look)),
                            )
                        })
                }))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .rounded(px(theme::BOARD_SHAPE_RADIUS * zoom))
            .overflow_hidden()
            .bg(theme::palette(cx).surface)
            .border_1()
            .border_color(stroke)
            .children(rows.collect::<Vec<_>>())
            .into_any_element()
    }

    /// An arrow and its label, over the whole board: its path goes past any
    /// frame.
    fn render_connector(
        &self,
        id: ElementId,
        connector: &Connector,
        path: Vec<CanvasPoint>,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let zoom = view.camera.zoom;
        let middle = path_middle(&path);
        let arrow = arrow_layer(connector, path, view.camera, cx);
        let typed = view.typed_text(id, BoardTextPlace::Element);
        let label = middle
            .filter(|_| typed.is_some() || !connector.label.is_empty())
            .map(|middle| {
                let centre = view.camera.to_view(middle);
                let font_size = theme::BOARD_LABEL_TEXT_SIZE * zoom;
                let line_height = font_size * theme::BOARD_LINE_HEIGHT;
                let width = theme::BOARD_LABEL_MAX_WIDTH * zoom;
                let shown = typed
                    .as_ref()
                    .map_or(connector.label.clone(), |(typed, _)| typed.clone());
                // Tall enough for any label: what is around it is empty.
                let height = line_height * 6.;
                let place = div()
                    .absolute()
                    .left(centre.x - px(width / 2.))
                    .top(centre.y - px(height / 2.))
                    .w(px(width))
                    .h(px(height))
                    .flex()
                    .items_center()
                    .justify_center();
                let Some((_, look)) = typed else {
                    return place.child(
                        div()
                            .px(px(6. * zoom))
                            .rounded(px(4. * zoom))
                            .bg(theme::palette(cx).app_background)
                            .font_family(theme::block_font_family(
                                BlockKind::Paragraph,
                                connector.font,
                            ))
                            .text_size(px(font_size))
                            .line_height(px(line_height))
                            .text_center()
                            .child(shown),
                    );
                };
                let style = BoardTextStyle {
                    font_size,
                    color: theme::palette(cx).text,
                    weight: FontWeight::NORMAL,
                    is_centred: true,
                    font: connector.font,
                    free_box: None,
                };
                place
                    .child(
                        div()
                            .w(px(width))
                            .h(px(line_height * 1.4))
                            .rounded(px(4. * zoom))
                            .bg(theme::palette(cx).app_background)
                            .border_1()
                            .border_color(theme::palette(cx).accent),
                    )
                    .child(board_text(shown, style, Some(look)))
            });
        over_the_board(div().child(arrow).children(label))
    }

    // --- The selection ------------------------------------------------------------

    /// The outlines of what is selected (or held by the arrow being drawn),
    /// then the handles of a single element.
    pub(super) fn render_selection(
        &self,
        board: &Whiteboard,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let camera = view.camera;
        let seen = view.seen_rect();
        let accent = theme::palette(cx).accent;
        let held_by_arrow = match &view.gesture {
            Some(BoardGesture::Connect(arrow)) => arrow.held_elements(),
            _ => Vec::new(),
        };
        let mut frames: Vec<CanvasRect> = Vec::new();
        let mut arrows: Vec<Vec<CanvasPoint>> = Vec::new();
        for &id in view.selected.iter().chain(&held_by_arrow) {
            let is_arrow = board
                .element(id)
                .is_some_and(|element| element.connector().is_some());
            if is_arrow {
                arrows.extend(board.drawn_connector_path(id));
            } else if let Some(bounds) = board.bounds_of(id).filter(|bounds| bounds.touches(seen)) {
                frames.push(bounds);
            }
        }
        let outlines = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                for path in &arrows {
                    let width = theme::BOARD_ARROW_WIDTH * camera.zoom + 6.;
                    let builder = PathBuilder::stroke(px(width));
                    let path = on_screen(path, camera, bounds);
                    paint_line(&path, false, builder, accent.opacity(0.3), window);
                }
                for frame in &frames {
                    let corner = bounds.origin + camera.to_view(frame.origin);
                    let frame_bounds = Bounds::new(
                        corner,
                        size(
                            px(frame.size.width * camera.zoom),
                            px(frame.size.height * camera.zoom),
                        ),
                    )
                    .dilate(px(1.));
                    window.paint_quad(
                        outline(frame_bounds, accent, gpui::BorderStyle::Solid)
                            .border_widths(px(theme::BOARD_SELECTION_WIDTH)),
                    );
                }
            },
        );
        let handles = self.render_selection_handles(board, view, cx);
        div()
            .debug_selector(|| "whiteboard-selection".to_string())
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(over_the_board(outlines))
            .children(handles)
            .into_any_element()
    }

    /// The dots arrows can start from, around the element under the pointer.
    pub(super) fn render_hovered_arrow_dots(
        &self,
        board: &Whiteboard,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut dots = Vec::new();
        for (id, shown) in view.marks.arrow_sources() {
            let Some(element) = board.element(id) else {
                continue;
            };
            for (side, name) in ElementSide::ALL.into_iter().zip([
                "whiteboard-hover-arrow-0",
                "whiteboard-hover-arrow-1",
                "whiteboard-hover-arrow-2",
                "whiteboard-hover-arrow-3",
            ]) {
                let place = arrow_dot_place(element, side, view.camera);
                // Those of the element just left only fade away.
                if view.hovered_element == Some(id) {
                    dots.push(arrow_dot(name, place, id, side, shown, cx));
                } else {
                    let name = "whiteboard-leaving-arrow";
                    dots.push(
                        round_knob(name, place, cx)
                            .opacity(0.65 * shown)
                            .into_any_element(),
                    );
                }
            }
        }
        dots
    }

    /// The handles over the element selected alone; none while something
    /// else goes on.
    fn render_selection_handles(
        &self,
        board: &Whiteboard,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let &[selected] = view.selected.as_slice() else {
            return Vec::new();
        };
        if self.is_read_only() || view.gesture.is_some() || view.text_editing.is_some() {
            return Vec::new();
        }
        let Some(element) = board.element(selected) else {
            return Vec::new();
        };
        if element.connector().is_some() {
            let path = board.connector_path(selected).unwrap_or_default();
            let (Some(&start), Some(&end)) = (path.first(), path.last()) else {
                return Vec::new();
            };
            return [
                ("whiteboard-arrow-start", start, true),
                ("whiteboard-arrow-end", end, false),
            ]
            .into_iter()
            .map(|(id, place, moves_start)| {
                round_knob(id, view.camera.to_view(place), cx)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |editor, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            editor.start_moving_arrow_end(
                                selected,
                                moves_start,
                                event.position,
                                cx,
                            );
                        }),
                    )
                    .into_any_element()
            })
            .collect();
        }
        let frame = element.frame;
        let mut handles: Vec<AnyElement> = Vec::new();
        if !element.is_section() {
            for (side, id) in ElementSide::ALL.into_iter().zip([
                "whiteboard-arrow-from-0",
                "whiteboard-arrow-from-1",
                "whiteboard-arrow-from-2",
                "whiteboard-arrow-from-3",
            ]) {
                let place = arrow_dot_place(element, side, view.camera);
                handles.push(arrow_dot(id, place, selected, side, 1., cx));
            }
        }
        for (index, handle) in ResizeHandle::ALL.into_iter().enumerate() {
            let (pulls_x, pulls_y) = handle.pulls();
            let place = view.camera.to_view(CanvasPoint::new(
                frame.centre().x + f32::from(pulls_x) * frame.size.width / 2.,
                frame.centre().y + f32::from(pulls_y) * frame.size.height / 2.,
            ));
            let cursor = match (pulls_x, pulls_y) {
                (0, _) => CursorStyle::ResizeUpDown,
                (_, 0) => CursorStyle::ResizeLeftRight,
                (x, y) if x == y => CursorStyle::ResizeUpLeftDownRight,
                _ => CursorStyle::ResizeUpRightDownLeft,
            };
            let side = theme::BOARD_HANDLE_SIZE;
            handles.push(
                div()
                    .id(("whiteboard-resize", index))
                    .debug_selector(move || format!("whiteboard-resize-{index}"))
                    .absolute()
                    .left(place.x - px(side / 2.))
                    .top(place.y - px(side / 2.))
                    .size(px(side))
                    .rounded(px(2.))
                    .bg(theme::palette(cx).surface)
                    .border_1()
                    .border_color(theme::palette(cx).accent)
                    .cursor(cursor)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |editor, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            editor.start_resizing(selected, handle, cx);
                        }),
                    )
                    .into_any_element(),
            );
        }
        handles
    }
}

/// Where the dot starting an arrow from `side` of `element` is, from the
/// board's corner: a little out of the side.
pub(super) fn arrow_dot_place(
    element: &WhiteboardElement,
    side: ElementSide,
    camera: Camera,
) -> Point<Pixels> {
    let anchor = element.anchor(side);
    let centre = element.frame.centre();
    // Straight out of the side.
    let out = |from: f32, middle: f32| {
        let distance = from - middle;
        if distance.abs() < 0.01 {
            0.
        } else {
            distance.signum() * theme::BOARD_ARROW_DOT_DISTANCE
        }
    };
    camera.to_view(anchor) + point(px(out(anchor.x, centre.x)), px(out(anchor.y, centre.y)))
}

/// A dot starting an arrow from `side` of `element`, or adding a sibling
/// there when it is only clicked; `shown` goes from 0 to
/// 1 as it appears.
fn arrow_dot(
    id: &'static str,
    place: Point<Pixels>,
    element: ElementId,
    side: ElementSide,
    shown: f32,
    cx: &mut Context<Editor>,
) -> AnyElement {
    round_knob(id, place, cx)
        .opacity(0.65 * shown)
        .hover(|style| style.opacity(1.))
        .tooltip(tooltip::with_shortcut(
            "Click to add another, drag to draw an arrow",
            Some(action_adding_sibling(side)),
        ))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |editor, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                editor.start_arrow(
                    editor.board_options.arrow_route,
                    true,
                    event.position,
                    Some((element, side)),
                    cx,
                );
            }),
        )
        .into_any_element()
}

/// A round handle centred on `place`.
fn round_knob(id: &'static str, place: Point<Pixels>, cx: &App) -> gpui::Stateful<gpui::Div> {
    let side = theme::BOARD_KNOB_SIZE;
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .absolute()
        .left(place.x - px(side / 2.))
        .top(place.y - px(side / 2.))
        .size(px(side))
        .rounded_full()
        .bg(theme::palette(cx).accent)
        .border_2()
        .border_color(theme::palette(cx).surface)
        .cursor(CursorStyle::Crosshair)
}

/// An arrow's line and its heads, along `path`, with round ends and turns.
fn arrow_layer(
    connector: &Connector,
    path: Vec<CanvasPoint>,
    camera: Camera,
    cx: &App,
) -> AnyElement {
    let color = theme::palette(cx).board_ink(connector.color);
    let end_head = connector.end_arrow.then(|| arrowhead(&path)).flatten();
    let start_head = connector
        .start_arrow
        .then(|| {
            let backwards: Vec<CanvasPoint> = path.iter().rev().copied().collect();
            arrowhead(&backwards)
        })
        .flatten();
    over_the_board(canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let width = (theme::BOARD_ARROW_WIDTH * camera.zoom).max(1.);
            let heads = [&start_head, &end_head].into_iter().flatten();
            let lines = heads
                .map(|head| head.as_slice())
                .chain([path.as_slice()])
                .map(|line| on_screen(line, camera, bounds));
            if let Some(drawn) = round_line(lines, width) {
                window.paint_path(drawn, color);
            }
        },
    ))
}
