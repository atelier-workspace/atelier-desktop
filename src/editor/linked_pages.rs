//! "Linked pages" under a page (ADR 0067): the documents that an arrow of a
//! whiteboard joins to it.
//!
//! - Each line says which way the arrow goes, the other document, the
//!   arrow's label, and the whiteboard it is on.
//! - A click opens that whiteboard, the arrow selected and framed with what
//!   it joins: the place where the link was drawn explains it best.

use atelier_core::{ConnectorEnd, DocumentId, ElementId, LinkDirection};
use gpui::{AnyElement, Context, CursorStyle, div, prelude::*, px, svg};

use super::{Editor, displayed_icon, displayed_title};
use crate::theme;

impl Editor {
    /// The "Linked pages" of the open page, `None` without any.
    pub(super) fn render_linked_pages(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let linked_pages = self.workspace.linked_pages(self.pane.shown_page);
        if linked_pages.is_empty() {
            return None;
        }
        let heading = match linked_pages.len() {
            1 => "1 linked page".to_string(),
            count => format!("{count} linked pages"),
        };
        let lines = linked_pages.into_iter().enumerate().map(|(index, link)| {
            let info = self.workspace.info(link.document);
            let title = displayed_title(info.map_or("", |info| info.title.as_str())).to_string();
            let board_title = self
                .workspace
                .info(link.whiteboard)
                .map_or("", |info| info.title.as_str());
            let place = format!("in {}", displayed_title(board_title));
            let arrow = match link.direction {
                LinkDirection::To => "icons/arrow-right.svg",
                LinkDirection::From => "icons/arrow-left.svg",
                LinkDirection::Both => "icons/arrow-left-right.svg",
            };
            div()
                .id(("linked-page", index))
                .debug_selector(move || format!("linked-page-{index}"))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(4.))
                .rounded(px(4.))
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(theme::palette(cx).hover))
                .child(
                    svg()
                        .path(arrow)
                        .flex_none()
                        .size(px(14.))
                        .text_color(theme::palette(cx).text_muted),
                )
                .child(div().flex_none().child(displayed_icon(info)))
                .child(div().min_w_0().truncate().child(title))
                .when(!link.label.is_empty(), |line| {
                    line.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .px(px(6.))
                            .rounded(px(4.))
                            .bg(theme::palette(cx).hover)
                            .child(link.label.clone()),
                    )
                })
                .child(
                    div()
                        .flex_none()
                        .max_w(px(240.))
                        .truncate()
                        .text_color(theme::palette(cx).text_muted)
                        .child(place),
                )
                .on_click(cx.listener(move |editor, _, window, cx| {
                    window.focus(&editor.focus_handle, cx);
                    editor.show_board_arrow(link.whiteboard, link.connector, cx);
                }))
        });
        Some(
            div()
                .id("linked-pages")
                .mt(px(32.))
                .pt(px(12.))
                .border_t_1()
                .border_color(theme::palette(cx).stroke)
                .text_size(px(14.))
                .line_height(px(24.))
                .child(
                    div()
                        .pb(px(4.))
                        .text_color(theme::palette(cx).text_muted)
                        .font_weight(theme::UI_MEDIUM_WEIGHT)
                        .child(heading),
                )
                .children(lines.collect::<Vec<_>>())
                .into_any_element(),
        )
    }

    /// Opens `board` with `connector` selected, and glides to it and to what
    /// it joins.
    fn show_board_arrow(
        &mut self,
        board: DocumentId,
        connector: ElementId,
        cx: &mut Context<Self>,
    ) {
        self.open_document(board, cx);
        // A link in a tab of its own (Cmd+click) leaves this page shown.
        if self.pane.whiteboard.as_ref().map(|view| view.id) != Some(board) {
            return;
        }
        let bounds = self.workspace.whiteboard(board).and_then(|board| {
            let arrow = board.element(connector)?.connector()?;
            let shown: Vec<ElementId> = [arrow.start, arrow.end]
                .into_iter()
                .filter_map(ConnectorEnd::element)
                .chain([connector])
                .collect();
            board.bounds_of_all(&shown)
        });
        if let Some(view) = &mut self.pane.whiteboard {
            view.selected = vec![connector];
        }
        if let Some(bounds) = bounds {
            self.glide_to_frame(bounds, cx);
        }
    }
}
