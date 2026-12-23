//! The small bar above a whiteboard's selection: its colour, and what is
//! particular to the element selected alone (ADR 0067).
//!
//! - Any selection with a colour: the ten colours of the app's options.
//! - A shape: filled or only outlined, and the font of its text. A free
//!   text: its four sizes and its font (the three of the blocks). An
//!   arrow: its route, its two heads and, once it has text, its font. A table: its rows, its columns and
//!   its header. A page or a database: its card or its content.
//! - Each click is one undo step.

use atelier_core::{
    BlockFont, BlockKind, BoardTextSize, CanvasRect, CanvasSize, ConnectorRoute, DocumentDisplay,
    DocumentId, DocumentKind, ElementId, ElementKind, OptionColor, ShapeForm, StrokeColor,
    Whiteboard, WhiteboardElement,
};
use gpui::{AnyElement, Context, CursorStyle, MouseButton, div, prelude::*, px, svg};

use super::Editor;
use super::cell_editing::OPTION_COLORS;
use super::tooltip;
use super::whiteboard_text::{free_text_size, wrap_width_of};
use super::whiteboard_tools::BoardTool;
use super::whiteboard_view::WhiteboardView;
use crate::theme;

/// A change the bar makes to the element selected alone.
#[derive(Clone, Copy, Debug, PartialEq)]
enum StyleChange {
    Fill,
    TextSize(BoardTextSize),
    Font(BlockFont),
    Route(ConnectorRoute),
    StartArrow,
    EndArrow,
    Header,
    AddRow,
    RemoveRow,
    AddColumn,
    RemoveColumn,
}

/// A button of the bar.
struct StyleButton {
    id: &'static str,
    icon: StyleIcon,
    hint: &'static str,
    change: StyleChange,
    is_on: bool,
}

/// What a button of the bar shows.
enum StyleIcon {
    Svg(&'static str),
    Text(&'static str),
    /// Two letters in this font.
    Letters(BlockFont),
}

/// The buttons for `element` alone; `typed` is its text while it is being
/// typed, not saved yet.
fn buttons_for(element: &WhiteboardElement, typed: Option<&str>) -> Vec<StyleButton> {
    let button = |id, icon, hint, change, is_on| StyleButton {
        id,
        icon,
        hint,
        change,
        is_on,
    };
    let fonts = |chosen: BlockFont| {
        BlockFont::ALL
            .into_iter()
            .zip(["board-style-sans", "board-style-serif", "board-style-mono"])
            .map(move |(font, id)| {
                button(
                    id,
                    StyleIcon::Letters(font),
                    font.label(),
                    StyleChange::Font(font),
                    font == chosen,
                )
            })
    };
    match &element.kind {
        // A sticky note is always filled: it is a piece of paper.
        ElementKind::Shape(shape) if shape.form == ShapeForm::StickyNote => {
            fonts(shape.font).collect()
        }
        ElementKind::Shape(shape) => [button(
            "board-style-fill",
            StyleIcon::Svg("icons/paint-bucket.svg"),
            "Fill",
            StyleChange::Fill,
            shape.filled,
        )]
        .into_iter()
        .chain(fonts(shape.font))
        .collect(),
        ElementKind::Text(text) => [
            ("board-style-small", "S", "Small", BoardTextSize::Small),
            ("board-style-medium", "M", "Medium", BoardTextSize::Medium),
            ("board-style-large", "L", "Large", BoardTextSize::Large),
            ("board-style-huge", "XL", "Huge", BoardTextSize::Huge),
        ]
        .into_iter()
        .map(|(id, label, hint, size)| {
            button(
                id,
                StyleIcon::Text(label),
                hint,
                StyleChange::TextSize(size),
                text.size == size,
            )
        })
        .chain(fonts(text.font))
        .collect(),
        ElementKind::Connector(connector) => [
            button(
                "board-style-elbow",
                StyleIcon::Svg("icons/arrow-elbow.svg"),
                "Elbow",
                StyleChange::Route(ConnectorRoute::Elbow),
                connector.route == ConnectorRoute::Elbow,
            ),
            button(
                "board-style-curved",
                StyleIcon::Svg("icons/arrow-curved.svg"),
                "Curved",
                StyleChange::Route(ConnectorRoute::Curved),
                connector.route == ConnectorRoute::Curved,
            ),
            button(
                "board-style-straight",
                StyleIcon::Svg("icons/line.svg"),
                "Straight",
                StyleChange::Route(ConnectorRoute::Straight),
                connector.route == ConnectorRoute::Straight,
            ),
            button(
                "board-style-start-arrow",
                StyleIcon::Svg("icons/arrow-start.svg"),
                "Arrowhead at the start",
                StyleChange::StartArrow,
                connector.start_arrow,
            ),
            button(
                "board-style-end-arrow",
                StyleIcon::Svg("icons/arrow-end.svg"),
                "Arrowhead at the end",
                StyleChange::EndArrow,
                connector.end_arrow,
            ),
        ]
        .into_iter()
        // Without text, a font would change nothing in sight.
        .chain(
            (!typed.unwrap_or(&connector.label).is_empty())
                .then(|| fonts(connector.font))
                .into_iter()
                .flatten(),
        )
        .collect(),
        ElementKind::Table(table) => vec![
            button(
                "board-style-header",
                StyleIcon::Svg("icons/table-header.svg"),
                "Header row",
                StyleChange::Header,
                table.has_header,
            ),
            button(
                "board-style-add-row",
                StyleIcon::Svg("icons/row-add.svg"),
                "Add a row",
                StyleChange::AddRow,
                false,
            ),
            button(
                "board-style-remove-row",
                StyleIcon::Svg("icons/row-remove.svg"),
                "Remove the last row",
                StyleChange::RemoveRow,
                false,
            ),
            button(
                "board-style-add-column",
                StyleIcon::Svg("icons/column-add.svg"),
                "Add a column",
                StyleChange::AddColumn,
                false,
            ),
            button(
                "board-style-remove-column",
                StyleIcon::Svg("icons/column-remove.svg"),
                "Remove the last column",
                StyleChange::RemoveColumn,
                false,
            ),
        ],
        _ => Vec::new(),
    }
}

/// Makes `change` to `element`. A table grows and shrinks with its rows and
/// columns, so the others keep their size.
fn apply(element: &mut WhiteboardElement, change: StyleChange) {
    if let StyleChange::Font(font) = change {
        return element.set_font(font);
    }
    match &mut element.kind {
        ElementKind::Shape(shape) => {
            if change == StyleChange::Fill {
                shape.filled = !shape.filled;
            }
        }
        ElementKind::Text(text) => {
            if let StyleChange::TextSize(size) = change {
                text.size = size;
            }
        }
        ElementKind::Connector(connector) => match change {
            StyleChange::Route(route) => connector.route = route,
            StyleChange::StartArrow => connector.start_arrow = !connector.start_arrow,
            StyleChange::EndArrow => connector.end_arrow = !connector.end_arrow,
            _ => {}
        },
        ElementKind::Table(table) => {
            let row_height = element.frame.size.height / table.row_count().max(1) as f32;
            let column_width = element.frame.size.width / table.column_count().max(1) as f32;
            match change {
                StyleChange::Header => table.has_header = !table.has_header,
                StyleChange::AddRow => {
                    table.insert_row(table.row_count());
                }
                StyleChange::RemoveRow => {
                    table.remove_row(table.row_count().saturating_sub(1));
                }
                StyleChange::AddColumn => {
                    table.insert_column(table.column_count());
                }
                StyleChange::RemoveColumn => {
                    table.remove_column(table.column_count().saturating_sub(1));
                }
                _ => {}
            }
            element.frame.size = CanvasSize::new(
                column_width * table.column_count() as f32,
                row_height * table.row_count() as f32,
            );
        }
        _ => {}
    }
}

impl Editor {
    /// Makes `change` to `element`, in one undo step.
    fn change_board_style(
        &mut self,
        board: DocumentId,
        element: ElementId,
        change: StyleChange,
        cx: &mut Context<Self>,
    ) {
        self.start_board_style_step(board, cx);
        let typed = self.typed_board_text(element);
        self.workspace.edit_whiteboard(board, |board| {
            board.change_element(element, |element| {
                // The box of a free text follows its lines, which its size
                // and its font change.
                let width = element.frame.size.width;
                let (wrap_width, old_font_size) = match &element.kind {
                    ElementKind::Text(text) => {
                        (wrap_width_of(text, width, cx), text.size.in_canvas_units())
                    }
                    _ => (width, 1.),
                };
                apply(element, change);
                if let ElementKind::Text(text) = &element.kind {
                    let font_size = text.size.in_canvas_units();
                    let shown = typed.as_deref().unwrap_or(&text.text);
                    let mut size = free_text_size(shown, text.font, font_size, wrap_width, cx);
                    if shown.is_empty() {
                        // Room for what an empty text says.
                        size.width = width * font_size / old_font_size;
                    }
                    element.frame.size = size;
                }
            })
        });
        cx.notify();
    }

    /// Gives `color` to the whole selection; the pen's own colour when the
    /// pen or the highlighter is in hand.
    fn set_board_color(&mut self, color: OptionColor, cx: &mut Context<Self>) {
        match self.pane.whiteboard.as_ref().map(|view| view.tool) {
            Some(BoardTool::Write(pen)) => {
                self.finish_board_text(cx);
                self.board_pens.choice_mut(pen).color = color;
            }
            _ => {
                // Also while the text of the selected element is typed.
                let Some(view) = &self.pane.whiteboard else {
                    return;
                };
                let (board, selected) = (view.id, view.selected.clone());
                if selected.is_empty() || self.is_read_only() {
                    return;
                }
                self.start_board_style_step(board, cx);
                self.workspace
                    .edit_whiteboard(board, |board| board.set_color(&selected, color));
            }
        }
        cx.notify();
    }

    /// Shows a page or a database by its card or by its content.
    fn set_document_display(
        &mut self,
        board: DocumentId,
        element: ElementId,
        display: DocumentDisplay,
        cx: &mut Context<Self>,
    ) {
        self.finish_board_text(cx);
        self.start_whiteboard_undo_step(board);
        self.workspace.show_on_whiteboard(board, element, display);
        cx.notify();
    }

    // --- Drawing --------------------------------------------------------------------

    /// The bar above the selection; above the toolbar when the pen is in
    /// hand, for its colour and its size. Nothing while a gesture goes on.
    pub(super) fn render_style_bar(
        &self,
        board: &Whiteboard,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if view.gesture.is_some() || view.menu.is_some() {
            return None;
        }
        let pen_color = match view.tool {
            BoardTool::Write(pen) => Some(self.board_pens.choice(pen).color),
            _ => None,
        };
        let sizes = self.render_size_buttons(view.tool, cx);
        if pen_color.is_some() || !sizes.is_empty() {
            let has_both = pen_color.is_some() && !sizes.is_empty();
            let colors = pen_color.map(|color| self.render_color_buttons(Some(color), cx));
            let bar = bar("whiteboard-pen-bar", cx)
                .children(sizes)
                .children(has_both.then(|| style_separator(cx)))
                .children(colors.into_iter().flatten());
            return Some(
                div()
                    .absolute()
                    .bottom(px(78.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(bar)
                    .into_any_element(),
            );
        }
        let bounds = board.bounds_of_all(&view.selected)?;
        if !bounds.touches(view.seen_rect()) {
            return None;
        }
        let single = match view.selected.as_slice() {
            &[selected] => board.element(selected),
            _ => None,
        };
        let shown_color = single.and_then(WhiteboardElement::color).or_else(|| {
            view.selected
                .first()
                .and_then(|&first| board.strokes.get(first))
                .and_then(|stroke| match stroke.color {
                    StrokeColor::Named(color) => Some(color),
                    StrokeColor::Rgba { .. } => None,
                })
        });
        let has_color = view.selected.iter().any(|&selected| {
            board.element(selected).map_or_else(
                || board.strokes.get(selected).is_some(),
                |element| element.color().is_some(),
            )
        });
        let mut buttons: Vec<AnyElement> = Vec::new();
        if let Some(element) = single {
            buttons.extend(self.render_display_buttons(view.id, element, cx));
            let mut follows_a_font = false;
            let typed = self.typed_board_text(element.id);
            let is_arrow = element.connector().is_some();
            for button in buttons_for(element, typed.as_deref()) {
                // The fonts are a group of their own, after the sizes of a
                // text, the fill of a shape or what an arrow looks like.
                let is_font = matches!(button.change, StyleChange::Font(_));
                if is_font && !follows_a_font && is_arrow {
                    buttons.push(self.render_snap_button(cx));
                }
                if is_font && !follows_a_font && !buttons.is_empty() {
                    buttons.push(
                        div()
                            .debug_selector(|| "board-style-font-separator".to_string())
                            .child(style_separator(cx))
                            .into_any_element(),
                    );
                }
                follows_a_font = is_font;
                buttons.push(self.render_style_button(view.id, element.id, button, cx));
            }
            // Before the fonts when there are some: it is about the arrow.
            if is_arrow && !follows_a_font {
                buttons.push(self.render_snap_button(cx));
            }
        }
        if has_color {
            if !buttons.is_empty() {
                buttons.push(style_separator(cx));
            }
            buttons.extend(self.render_color_buttons(shown_color, cx));
        }
        buttons.extend(self.render_selection_buttons(cx));
        if buttons.is_empty() {
            return None;
        }
        let single_is_section = single.is_some_and(WhiteboardElement::is_section);
        Some(self.place_style_bar(
            bar("whiteboard-style-bar", cx).children(buttons),
            bounds,
            single_is_section,
            view,
        ))
    }

    /// Centres `bar` above `bounds`, or under it when there is no room
    /// above. It never leaves the canvas.
    fn place_style_bar(
        &self,
        bar: impl IntoElement,
        bounds: CanvasRect,
        is_under_a_title: bool,
        view: &WhiteboardView,
    ) -> AnyElement {
        let zoom = view.camera.zoom;
        let corner = view.camera.to_view(bounds.origin);
        let width = px(bounds.size.width * zoom);
        let height = theme::BOARD_STYLE_BUTTON_SIZE + 8.;
        let title = if is_under_a_title {
            atelier_core::SECTION_TITLE_HEIGHT * zoom
        } else {
            0.
        };
        let above = f32::from(corner.y) - title - theme::BOARD_STYLE_BAR_GAP - height;
        // Under the board's title and the top bar.
        let highest =
            theme::FLOATING_SIDEBAR_INSET + theme::BOARD_CAPSULE_HEIGHT + self.tab_bar_room() + 8.;
        let top = if above >= highest {
            above
        } else {
            f32::from(corner.y) + bounds.size.height * zoom + theme::BOARD_STYLE_BAR_GAP
        };
        let view_height = view
            .canvas_bounds()
            .map_or(f32::MAX, |bounds| f32::from(bounds.size.height));
        // A selection taller than the window: the bar stays in sight.
        let top = top.min(view_height - 2. * height - 72.).max(highest);
        // A strip as wide as any bar, centred on the selection: the bar
        // centres itself in it without its width being known.
        const STRIP_WIDTH: f32 = 900.;
        div()
            .absolute()
            .top(px(top))
            .left(corner.x + width / 2. - px(STRIP_WIDTH / 2.))
            .w(px(STRIP_WIDTH))
            .flex()
            .justify_center()
            .child(bar)
            .into_any_element()
    }

    /// A dot for each colour; a ring around the one shown.
    fn render_color_buttons(
        &self,
        shown: Option<OptionColor>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        OPTION_COLORS
            .into_iter()
            .enumerate()
            .map(|(index, color)| {
                let is_shown = shown == Some(color);
                div()
                    .id(("board-color", index))
                    .debug_selector(move || format!("board-color-{index}"))
                    .flex_none()
                    .size(px(theme::BOARD_SWATCH_SIZE + 6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .border_1()
                    .border_color(if is_shown {
                        theme::palette(cx).accent
                    } else {
                        gpui::transparent_black()
                    })
                    .cursor(CursorStyle::PointingHand)
                    .child(
                        div()
                            .size(px(theme::BOARD_SWATCH_SIZE - 4.))
                            .rounded_full()
                            .bg(theme::palette(cx).board_ink(color)),
                    )
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        editor.set_board_color(color, cx);
                    }))
                    .into_any_element()
            })
            .collect()
    }

    /// "Card" and "Content" for a page or a database; nothing for a
    /// whiteboard, always a card.
    fn render_display_buttons(
        &self,
        board: DocumentId,
        element: &WhiteboardElement,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(card) = element.document_card() else {
            return Vec::new();
        };
        let kind = self.workspace.info(card.document).map(|info| info.kind);
        if !matches!(kind, Some(DocumentKind::Page | DocumentKind::Database)) {
            return Vec::new();
        }
        let id = element.id;
        let button = |name: &'static str, label: &'static str, display: DocumentDisplay| {
            let is_shown = card.display == display;
            style_button(name, is_shown, cx)
                .w_auto()
                .px(px(8.))
                .text_size(px(13.))
                .child(label)
                .on_click(cx.listener(move |editor, _, _, cx| {
                    if !is_shown {
                        editor.set_document_display(board, id, display, cx);
                    }
                }))
                .into_any_element()
        };
        vec![
            button("board-style-card", "Card", DocumentDisplay::Card),
            button("board-style-content", "Content", DocumentDisplay::Content),
        ]
    }

    /// "Auto snap", for the ends of every arrow.
    fn render_snap_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let is_on = self.board_options.arrows_snap;
        style_button("board-style-auto-snap", is_on, cx)
            .tooltip(tooltip::plain(if is_on {
                "Auto snap: on"
            } else {
                "Auto snap: off"
            }))
            .child(
                svg()
                    .path("icons/magnet.svg")
                    .size(px(16.))
                    .text_color(if is_on {
                        theme::palette(cx).accent
                    } else {
                        theme::palette(cx).text
                    }),
            )
            .on_click(cx.listener(|editor, _, _, cx| editor.toggle_arrow_snap(cx)))
            .into_any_element()
    }

    fn render_style_button(
        &self,
        board: DocumentId,
        element: ElementId,
        button: StyleButton,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let change = button.change;
        let content = match button.icon {
            StyleIcon::Svg(path) => svg()
                .path(path)
                .size(px(16.))
                .text_color(if button.is_on {
                    theme::palette(cx).accent
                } else {
                    theme::palette(cx).text
                })
                .into_any_element(),
            StyleIcon::Text(label) => div().text_size(px(13.)).child(label).into_any_element(),
            StyleIcon::Letters(font) => div()
                .text_size(px(13.))
                .font_family(theme::block_font_family(BlockKind::Paragraph, font))
                .child("Aa")
                .into_any_element(),
        };
        style_button(button.id, button.is_on, cx)
            .tooltip(tooltip::plain(button.hint))
            .child(content)
            .on_click(cx.listener(move |editor, _, _, cx| {
                editor.change_board_style(board, element, change, cx);
            }))
            .into_any_element()
    }
}

/// The bar's panel.
fn bar(id: &'static str, cx: &gpui::App) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .occlude()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(2.))
        .p(px(3.))
        .rounded(px(10.))
        .bg(theme::palette(cx).surface)
        .border_1()
        .border_color(theme::palette(cx).stroke)
        .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// The thin line between two groups of buttons.
fn style_separator(cx: &gpui::App) -> AnyElement {
    div()
        .flex_none()
        .w(px(1.))
        .h(px(18.))
        .mx(px(3.))
        .bg(theme::palette(cx).stroke)
        .into_any_element()
}

/// A button of the bar.
fn style_button(id: &'static str, is_on: bool, cx: &gpui::App) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .flex_none()
        .size(px(theme::BOARD_STYLE_BUTTON_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .cursor(CursorStyle::PointingHand)
        .hover(|style| style.bg(theme::palette(cx).hover))
        .when(is_on, |button| button.bg(theme::palette(cx).hover))
}

#[cfg(test)]
mod tests {
    use atelier_core::{CanvasPoint, TABLE_CELL_SIZE, TextTable};

    use super::*;

    #[test]
    fn a_new_row_makes_the_table_taller_and_keeps_the_others() {
        let mut table = WhiteboardElement::new(
            ElementKind::Table(TextTable::new(3, 2)),
            CanvasRect::new(CanvasPoint::default(), CanvasSize::new(288., 108.)),
        );
        apply(&mut table, StyleChange::AddRow);
        assert_eq!(
            table.frame.size,
            CanvasSize::new(2. * TABLE_CELL_SIZE.width, 4. * TABLE_CELL_SIZE.height)
        );
        apply(&mut table, StyleChange::RemoveColumn);
        assert_eq!(table.frame.size.width, TABLE_CELL_SIZE.width);
    }

    #[test]
    fn a_sticky_note_offers_its_fonts_and_no_fill() {
        let hints = |form| {
            let shape = WhiteboardElement::new(
                ElementKind::Shape(atelier_core::Shape::new(form)),
                CanvasRect::new(CanvasPoint::default(), CanvasSize::new(180., 180.)),
            );
            let buttons = buttons_for(&shape, None);
            (
                buttons.len(),
                buttons.iter().any(|button| button.hint == "Fill"),
            )
        };
        assert_eq!(hints(ShapeForm::Rectangle), (4, true));
        assert_eq!(hints(ShapeForm::StickyNote), (3, false));
    }

    #[test]
    fn an_arrow_offers_its_fonts_only_once_it_has_text() {
        use atelier_core::{Connector, ConnectorEnd};
        let end = |x| ConnectorEnd::Free(CanvasPoint::new(x, 0.));
        let mut arrow = WhiteboardElement::new(
            ElementKind::Connector(Connector::new(
                end(0.),
                end(300.),
                ConnectorRoute::Straight,
                true,
            )),
            CanvasRect::default(),
        );
        let chosen_fonts = |arrow: &WhiteboardElement, typed: Option<&str>| -> Vec<bool> {
            buttons_for(arrow, typed)
                .iter()
                .filter(|button| matches!(button.change, StyleChange::Font(_)))
                .map(|button| button.is_on)
                .collect()
        };
        assert!(chosen_fonts(&arrow, None).is_empty());
        assert_eq!(chosen_fonts(&arrow, Some("the")), [true, false, false]);

        arrow.set_text("then");
        apply(&mut arrow, StyleChange::Font(BlockFont::Mono));
        assert_eq!(chosen_fonts(&arrow, None), [false, false, true]);
        assert!(chosen_fonts(&arrow, Some("")).is_empty(), "being erased");
    }
}
