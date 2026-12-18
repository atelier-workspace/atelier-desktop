//! The sidebar (the tree of pages) and the top bar (back, forward and the
//! breadcrumb).
//!
//! Both only read the workspace index (titles, icons, sub-pages), never page
//! contents, so they stay cheap with thousands of pages: only the rows that
//! are visible are built.

use std::time::Instant;

use atelier_core::{DocumentId, DocumentKind, ViewBlock};
use gpui::{
    AnyElement, Context, CursorStyle, Div, FontWeight, Hsla, IntoElement, MouseButton, Pixels,
    SharedString, Stateful, Svg, Window, canvas, div, point, prelude::*, px, svg,
};

use super::material::{PaperCorners, ScrollFade};
use super::page_palette::PalettePurpose;
use super::sidebar_drag::{RowDropMark, SidebarRowBounds};
use super::sidebar_folds::{FoldAmount, FoldTarget};
use super::sidebar_motion::SidebarMode;
use super::sidebar_pills::PillPart;
use super::tooltip;
use super::{
    EditLink, Editor, GoBack, GoForward, ToggleSidebar, displayed_icon, displayed_title, material,
};
use crate::{commands, theme, window_frame};

/// One visible row of the sidebar's tree.
struct SidebarRow {
    /// The page or database of the row; for a view block's row, the page
    /// holding the block.
    page_id: DocumentId,
    /// The view block this row stands for ("*database* – *view*", ADR
    /// 0023), `None` for a page or a database.
    view_block: Option<ViewBlock>,
    /// 0 for a top-level page, 1 for its sub-pages, and so on.
    depth: usize,
    /// How far this row is shown, while a page above it unfolds or folds.
    fold: FoldAmount,
}

/// How far the list's fades die out into the gaps above and below it.
const SIDEBAR_FADE_OUTER_REACH: f32 = 10.;

/// An icon of `assets/icons/`, tinted with `color`.
pub(super) fn sidebar_icon(icon_path: &'static str, icon_size: f32, color: Hsla) -> Svg {
    svg()
        .path(icon_path)
        .size(px(icon_size))
        .flex_none()
        .text_color(color)
}

/// A clickable icon of the sidebar, ready for its `on_click`.
fn sidebar_icon_button(
    element_id: &'static str,
    icon_path: &'static str,
    icon_size: f32,
    cx: &gpui::App,
) -> Stateful<Div> {
    div()
        .id(element_id)
        .debug_selector(move || element_id.to_string())
        .size(px(icon_size))
        .rounded(px(4.))
        .cursor(CursorStyle::PointingHand)
        .hover(|style| style.bg(theme::palette(cx).hover))
        .child(sidebar_icon(icon_path, icon_size, theme::palette(cx).icon))
}

/// The action of a back or forward button, for its tooltip.
fn history_action(element_id: &str) -> Box<dyn gpui::Action> {
    if element_id.ends_with("back") {
        Box::new(GoBack)
    } else {
        Box::new(GoForward)
    }
}

impl Editor {
    /// Visible rows of the sidebar, top to bottom: the top-level pages, and
    /// the sub-pages of unfolded pages right under their parent, then the
    /// databases their view blocks show ("*database* – *view*", ADR 0023).
    /// The rows of a database are never listed (there may be thousands):
    /// its table shows them. A database made by a view block is listed only
    /// through the pages that show it, as long as one does. None while the
    /// "Documents" section is folded; all of them, fading, while it folds.
    fn sidebar_rows(&self) -> Vec<SidebarRow> {
        let mut rows = Vec::new();
        let private_section_shows_pages = self.documents_section_open
            || self.sidebar_folds.is_moving(FoldTarget::DocumentsSection);
        if !private_section_shows_pages {
            return rows;
        }
        let section_fold = self.sidebar_folds.amount(FoldTarget::DocumentsSection);
        // Rows still to place, the next one last: popping from the end walks
        // the tree depth first, which is the order of the sidebar.
        let mut pending_rows: Vec<SidebarRow> = self
            .workspace
            .top_level_in_sidebar()
            .into_iter()
            .rev()
            .map(|page_id| SidebarRow {
                page_id,
                view_block: None,
                depth: 0,
                fold: section_fold,
            })
            .collect();
        while let Some(row) = pending_rows.pop() {
            let shows_children = row.view_block.is_none()
                && (self.expanded_in_sidebar.contains(&row.page_id)
                    || self.sidebar_folds.is_moving(FoldTarget::Page(row.page_id)));
            if shows_children
                && let Some(info) = self.workspace.info(row.page_id)
                && info.kind != DocumentKind::Database
            {
                let own_fold = self.sidebar_folds.amount(FoldTarget::Page(row.page_id));
                let child_fold = FoldAmount {
                    push: row.fold.push * own_fold.push,
                    reveal: row.fold.reveal * own_fold.reveal,
                };
                // The view blocks' rows come after the sub-pages.
                pending_rows.extend(info.view_blocks.iter().rev().map(|view_block| SidebarRow {
                    page_id: row.page_id,
                    view_block: Some(view_block.clone()),
                    depth: row.depth + 1,
                    fold: child_fold,
                }));
                pending_rows.extend(info.children.iter().rev().map(|&child_id| SidebarRow {
                    page_id: child_id,
                    view_block: None,
                    depth: row.depth + 1,
                    fold: child_fold,
                }));
            }
            rows.push(row);
        }
        rows
    }

    /// The pages of the visible rows, top to bottom: what the keyboard
    /// walks through.
    pub(super) fn visible_sidebar_pages(&self) -> Vec<DocumentId> {
        if !self.documents_section_open {
            return Vec::new();
        }
        self.sidebar_rows()
            .into_iter()
            .filter(|row| row.view_block.is_none())
            .map(|row| row.page_id)
            .collect()
    }

    /// A click on a view block's row: opens its page and scrolls to the
    /// block.
    fn open_view_block(
        &mut self,
        page_id: DocumentId,
        block: atelier_core::BlockId,
        cx: &mut Context<Self>,
    ) {
        self.open_document(page_id, cx);
        if self.history.current_document() != page_id {
            return;
        }
        if let Some(block_index) = self.page().blocks.iter().position(|each| each.id == block) {
            self.pane.block_list.scroll_to_reveal_item(block_index);
        }
        cx.notify();
    }

    /// Folds or unfolds the sub-pages of a page in the sidebar.
    pub(super) fn toggle_in_sidebar(&mut self, page_id: DocumentId, cx: &mut Context<Self>) {
        let is_opening = !self.expanded_in_sidebar.remove(&page_id);
        if is_opening {
            self.expanded_in_sidebar.insert(page_id);
        }
        self.sidebar_folds
            .start(FoldTarget::Page(page_id), is_opening);
        cx.notify();
    }

    /// Folds or unfolds the "Documents" section's pages, with the same
    /// two-beat animation as a page's sub-pages.
    pub(super) fn toggle_documents_section(&mut self, cx: &mut Context<Self>) {
        self.documents_section_open = !self.documents_section_open;
        self.sidebar_folds
            .start(FoldTarget::DocumentsSection, self.documents_section_open);
        cx.notify();
    }

    /// The Paper (ADR 0044), the floating sidebar's material, filling its
    /// parent, under its content. From the back: the page's colour, then,
    /// when it floats over the page (`shows_the_page`), the page's softened
    /// cover and text; the Paper's tint, the glow of emoji, a light from
    /// the top left, the grain, the stroke and a 1 px highlight along the
    /// top.
    pub(super) fn paper_layers(
        &self,
        corner_radius: f32,
        shows_the_page: bool,
        cx: &gpui::App,
    ) -> gpui::Div {
        let palette = theme::palette(cx);
        let corners = PaperCorners::Rounded(corner_radius);
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .rounded(px(corner_radius))
            .bg(palette.page)
            .when_some(
                self.cover_under_paper().filter(|_| shows_the_page),
                |paper, cover| paper.child(material::blurred_cover(cover, corners)),
            )
            .when(shows_the_page, |paper| {
                paper.child(material::blurred_page_content(
                    self.pane.block_layouts.clone(),
                    self.pane.page_link_smudges.clone(),
                    corners,
                ))
            })
            .child(
                div()
                    .absolute()
                    .size_full()
                    .rounded(px(corner_radius))
                    .bg(palette.paper_tint()),
            )
            .when(shows_the_page, |paper| {
                paper.child(material::emoji_glow(
                    self.pane.block_layouts.clone(),
                    self.pane.page_link_smudges.clone(),
                    corners,
                ))
            })
            .child(material::paper_sheen(corner_radius, palette.sheen))
            .child(material::paper_grain(corners, theme::PAPER_GRAIN))
            .child(material::paper_edge(corner_radius, palette))
    }

    /// The sidebar, as designed in Figma ("Paper Mac"): the window controls,
    /// search, the "Favourites" list, the "Documents" pages, and the workspace
    /// footer. Pinned, every part starts on a line of the dot grid: the
    /// rows are one or two grid steps tall (see `theme::DOT_PITCH`).
    /// Pinned, it sits on the app's background; over a whiteboard, its parts
    /// stand on three pills painted under them, which don't move them (see
    /// `sidebar_pills`). Floating, it is a frosted panel over the page (see
    /// `sidebar_motion`).
    pub(super) fn render_sidebar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let rows: Vec<AnyElement> = self
            .sidebar_rows()
            .into_iter()
            .enumerate()
            .map(|(row_index, row)| match row.view_block.clone() {
                Some(view_block) => self.render_view_block_row(row_index, &row, view_block, cx),
                None => self.render_sidebar_row(row_index, row, cx),
            })
            .collect();
        let layout = self.sidebar_motion.layout();
        let is_floating = layout.floating_amount > 0.01;
        // Over a board, rounded like the capsule beside it.
        let corner_radius = if self.shows_whiteboard() {
            theme::BOARD_CAPSULE_RADIUS
        } else {
            theme::FLOATING_SIDEBAR_RADIUS
        };
        let in_pills = self.sidebar_is_in_pills();
        let row_inset = self.sidebar_pills.row_inset(Instant::now());
        let sidebar_scroll = self.sidebar_scroll.clone();
        let frost = self
            .paper_layers(corner_radius, is_floating, cx)
            .opacity(layout.floating_amount);

        div()
            .absolute()
            // Fingers moving sideways over the sidebar never go back or
            // forward: the sidebar is a place to pick a page, not the page.
            .on_scroll(cx.listener(|editor, _, _, _| {
                editor.keep_gesture_from_the_swipe();
            }))
            .left(px(layout.panel_left))
            .top(px(layout.panel_inset))
            .bottom(px(layout.panel_inset))
            .w(px(layout.panel_width))
            .p(px(layout.panel_padding))
            .flex()
            .flex_col()
            .rounded(px(corner_radius))
            .when(is_floating, |sidebar| {
                let strength = layout.floating_amount;
                // Floating, the sidebar hides the window under it from the
                // mouse, so the window no longer hears the moves: the
                // sidebar passes them on, or a drag of its pages would
                // never move. Pinned, the window hears them itself.
                sidebar
                    .occlude()
                    .on_mouse_move(cx.listener(Self::on_mouse_move))
                    .shadow(vec![theme::palette(cx).overlay_shadow(strength)])
            })
            .text_size(px(theme::SIDEBAR_TEXT_SIZE))
            .line_height(px(theme::SIDEBAR_LINE_HEIGHT))
            .text_color(theme::palette(cx).text)
            .child(frost)
            .children(self.sidebar_pills.render_layer(cx))
            .child(self.render_sidebar_controls(window, cx))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .mt(px(theme::SIDEBAR_SEARCH_TOP_GAP))
                    .child(self.render_search_field(layout.floating_amount, cx))
                    .child(self.sidebar_pills.probe(PillPart::Search)),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .mt(px(theme::SIDEBAR_SECTION_GAP))
                    .child(self.sidebar_pills.probe(PillPart::TreeArea))
                    .child(
                        div()
                            .id("sidebar-tree")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.sidebar_scroll)
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .relative()
                                    .flex_none()
                                    .flex()
                                    .flex_col()
                                    .gap(px(theme::SIDEBAR_SECTION_GAP))
                                    // Over a board, the rows' highlights
                                    // keep off the pill's sides.
                                    .px(px(row_inset))
                                    .when(in_pills, |rows| self.blocks_the_board(rows, cx))
                                    .child(self.render_favourites_section(cx))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(theme::SIDEBAR_HEADING_TO_ROWS_GAP))
                                            .child(self.render_documents_heading(cx))
                                            .child(div().flex().flex_col().children(rows)),
                                    )
                                    .child(self.sidebar_pills.probe(PillPart::Tree)),
                            )
                            // The empty space under the pages moves the
                            // window. It shrinks to nothing once the pages
                            // fill the sidebar. Under the pills, the board
                            // shows and takes the presses.
                            .when(!in_pills, |tree| {
                                tree.child(
                                    window_frame::drag_area("sidebar-empty-space", window, cx)
                                        .flex_1()
                                        .w_full(),
                                )
                            }),
                    )
                    .when(!in_pills, |area| {
                        area.child(material::scroll_fades(
                            ScrollFade {
                                color: theme::palette(cx)
                                    .sidebar_scroll_fade(layout.floating_amount),
                                side_reach: (layout.panel_padding - 1.).max(0.),
                                outer_reach: SIDEBAR_FADE_OUTER_REACH,
                            },
                            move || {
                                let offset = sidebar_scroll.offset().y;
                                let max_offset = sidebar_scroll.max_offset().y;
                                ((-offset).max(px(0.)), (max_offset + offset).max(px(0.)))
                            },
                        ))
                    }),
            )
            .child(
                div()
                    .relative()
                    .flex_none()
                    .when(in_pills, |footer| self.blocks_the_board(footer, cx))
                    .child(self.render_sidebar_footer(cx))
                    .child(self.sidebar_pills.probe(PillPart::Footer)),
            )
    }

    /// Over a board, a part of the sidebar on a pill takes the presses
    /// the board would otherwise get. Like the floating sidebar, it hides
    /// the window under it from the mouse, so it passes the moves on: a
    /// card dragged from the board onto a page still moves.
    fn blocks_the_board<E: InteractiveElement>(&self, part: E, cx: &mut Context<Self>) -> E {
        part.occlude()
            .on_mouse_move(cx.listener(Self::on_mouse_move))
    }

    /// Where the text of the tree's rows starts, inside a row: the rows
    /// give back the room their highlights keep off a pill's sides, so the
    /// text stays in place over a page and over a board.
    pub(super) fn sidebar_text_inset(&self) -> f32 {
        theme::SIDEBAR_CONTENT_INSET - self.sidebar_pills.row_inset(Instant::now())
    }

    /// The rounding of a row's highlight, `flat` over a page. On a pill, it
    /// grows to follow the pill's corner: the pill's radius less the room
    /// between them, so the two curves run side by side.
    pub(super) fn sidebar_row_radius(&self, flat: f32) -> f32 {
        let on_pill = theme::BOARD_CAPSULE_RADIUS - theme::SIDEBAR_PILL_ROW_INSET;
        flat + (on_pill - flat) * self.sidebar_pills.opacity(Instant::now())
    }

    /// Whether the sidebar stands in pills: pinned over a whiteboard.
    pub(super) fn sidebar_is_in_pills(&self) -> bool {
        self.shows_whiteboard() && self.sidebar_motion.mode() == SidebarMode::Pinned
    }

    /// The top row: room for the window buttons (the system's on macOS,
    /// ours on Linux when they go left), an area that moves the window,
    /// then hide/pin, back and forward.
    fn render_sidebar_controls(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .relative()
            .h(px(theme::SIDEBAR_CONTROLS_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .children(window_frame::window_buttons(
                window_frame::TitleBarEnd::Left,
                window,
                cx,
            ))
            .child(
                window_frame::drag_area("sidebar-drag-area", window, cx)
                    .flex_1()
                    .h_full(),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::SIDEBAR_ICON_GAP))
                    .child(
                        sidebar_icon_button(
                            "sidebar-toggle",
                            "icons/panel-left-close.svg",
                            theme::SIDEBAR_ICON_SIZE,
                            cx,
                        )
                        .tooltip(tooltip::for_command(Box::new(ToggleSidebar)))
                        .on_click(cx.listener(|editor, _, window, cx| {
                            window.focus(&editor.focus_handle, cx);
                            editor.sidebar_motion.toggle_pinned();
                            cx.notify();
                        })),
                    )
                    .child(self.render_sidebar_history_button(
                        "sidebar-back",
                        "icons/chevron-left.svg",
                        self.history.can_go_back(),
                        |editor, window, cx| editor.go_back(&GoBack, window, cx),
                        cx,
                    ))
                    .child(self.render_sidebar_history_button(
                        "sidebar-forward",
                        "icons/chevron-right.svg",
                        self.history.can_go_forward(),
                        |editor, window, cx| editor.go_forward(&GoForward, window, cx),
                        cx,
                    )),
            )
    }

    /// A back or forward icon, greyed out when there is nowhere to go.
    fn render_sidebar_history_button(
        &self,
        element_id: &'static str,
        icon_path: &'static str,
        enabled: bool,
        on_press: impl Fn(&mut Editor, &mut Window, &mut Context<Editor>) + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let icon_color = if enabled {
            theme::palette(cx).icon
        } else {
            theme::palette(cx).icon_disabled()
        };
        div()
            .id(SharedString::from(element_id))
            .tooltip(tooltip::for_command(history_action(element_id)))
            .size(px(theme::SIDEBAR_ICON_SIZE))
            .rounded(px(4.))
            .when(enabled, |button| {
                button
                    .cursor(CursorStyle::PointingHand)
                    .hover(|style| style.bg(theme::palette(cx).hover))
                    .on_click(
                        cx.listener(move |editor, _, window, cx| on_press(editor, window, cx)),
                    )
            })
            .child(sidebar_icon(
                icon_path,
                theme::SIDEBAR_ICON_SIZE,
                icon_color,
            ))
    }

    /// The search field: a click opens the search of pages, as Cmd+K
    /// does (see `page_palette`). `floating_amount` says how far the
    /// sidebar floats, which sets the field's fill.
    fn render_search_field(
        &self,
        floating_amount: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let palette = theme::palette(cx);
        let fill = palette.sidebar_field(floating_amount);
        let hover_fill = palette.sidebar_field_hover(floating_amount);
        div()
            .id("sidebar-search")
            .debug_selector(|| "sidebar-search".to_string())
            .h(px(theme::SIDEBAR_SEARCH_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .px(px(theme::SIDEBAR_CONTENT_INSET))
            .rounded(px(theme::SIDEBAR_SEARCH_RADIUS))
            // Over a board, its pill takes the place of the fill.
            .bg(fill.opacity(1. - self.sidebar_pills.opacity(Instant::now())))
            .when(self.sidebar_is_in_pills(), |field| {
                self.blocks_the_board(field, cx)
            })
            .font_weight(theme::UI_MEDIUM_WEIGHT)
            .cursor(CursorStyle::PointingHand)
            .hover(move |style| style.bg(hover_fill))
            .text_color(theme::palette(cx).text_muted)
            .child("Search")
            .children(commands::shortcut_label(&EditLink, cx).map(|keys| div().child(keys)))
            .on_click(cx.listener(|editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.open_page_palette(PalettePurpose::Search, None, cx);
            }))
    }

    /// The "Documents" heading: a click folds or unfolds its pages.
    fn render_documents_heading(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let chevron = if self.documents_section_open {
            "icons/chevron-down.svg"
        } else {
            "icons/chevron-right.svg"
        };
        div()
            .id("documents-section")
            .h(px(theme::SIDEBAR_HEADING_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(self.sidebar_text_inset()))
            .rounded(px(self.sidebar_row_radius(4.)))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .text_size(px(theme::SIDEBAR_HEADING_TEXT_SIZE))
            .line_height(px(theme::SIDEBAR_HEADING_HEIGHT))
            .text_color(theme::palette(cx).text_muted)
            .child("Documents")
            .child(sidebar_icon(
                chevron,
                theme::SIDEBAR_ICON_SIZE,
                theme::palette(cx).text_muted,
            ))
            .on_click(cx.listener(|editor, _, _, cx| editor.toggle_documents_section(cx)))
    }

    /// The footer: a new page, the settings, a new database and the trash,
    /// then the workspace.
    fn render_sidebar_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_none()
            .flex()
            .flex_col()
            .children(self.render_import_status(cx))
            .children(self.render_export_status(cx))
            .child(
                div()
                    .h(px(theme::SIDEBAR_FOOTER_ICONS_HEIGHT))
                    .flex()
                    .items_center()
                    // Spread with the same inset on both sides, so that they
                    // fit on their pill over a board, a count on the Bin
                    // included.
                    .justify_between()
                    .px(px(theme::SIDEBAR_CONTENT_INSET))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(self.render_settings_entry(cx))
                            .children(self.render_sync_icon(cx)),
                    )
                    .when(!self.is_read_only(), |footer| {
                        footer
                            .child(
                                sidebar_icon_button(
                                    "new-page",
                                    "icons/square-pen.svg",
                                    theme::SIDEBAR_ICON_SIZE,
                                    cx,
                                )
                                .tooltip(tooltip::plain("New page"))
                                .on_click(cx.listener(
                                    |editor, _, window, cx| {
                                        window.focus(&editor.focus_handle, cx);
                                        editor.create_top_level_page(cx);
                                    },
                                )),
                            )
                            .child(
                                sidebar_icon_button(
                                    "new-database",
                                    "icons/database.svg",
                                    theme::SIDEBAR_ICON_SIZE,
                                    cx,
                                )
                                .tooltip(tooltip::plain("New database"))
                                .on_click(cx.listener(
                                    |editor, _, window, cx| {
                                        window.focus(&editor.focus_handle, cx);
                                        editor.create_top_level_database(cx);
                                    },
                                )),
                            )
                            .child(
                                sidebar_icon_button(
                                    "new-whiteboard",
                                    "icons/presentation.svg",
                                    theme::SIDEBAR_ICON_SIZE,
                                    cx,
                                )
                                .tooltip(tooltip::plain("New whiteboard"))
                                .on_click(cx.listener(
                                    |editor, _, window, cx| {
                                        window.focus(&editor.focus_handle, cx);
                                        editor.create_top_level_whiteboard(cx);
                                    },
                                )),
                            )
                    })
                    .child(self.render_feedback_entry(cx))
                    .child(self.render_trash_entry(cx)),
            )
            .child(self.render_workspace_name(cx))
    }

    /// One page in the sidebar: a fold arrow (if it has sub-pages), its icon
    /// and its title. The open page is highlighted.
    fn render_sidebar_row(
        &self,
        row_index: usize,
        row: SidebarRow,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page_id = row.page_id;
        let info = self.workspace.info(page_id);
        let has_sub_pages = info.is_some_and(|info| {
            info.kind != DocumentKind::Database
                && !(info.children.is_empty() && info.view_blocks.is_empty())
        });
        let is_expanded = self.expanded_in_sidebar.contains(&page_id);
        let is_open_page = !self.on_new_tab && page_id == self.history.current_document();
        let is_selected = self.sidebar_selection.contains(&page_id);
        let title = displayed_title(info.map_or("", |info| info.title.as_str())).to_string();

        // On a page with sub-pages, the arrow takes the icon's place while
        // the mouse is over the row.
        let fold_arrow = div()
            .id(("sidebar-fold", row_index))
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .opacity(0.)
            .group_hover("sidebar-row", |style| style.opacity(1.))
            .hover(|style| style.bg(theme::palette(cx).stroke))
            .child(sidebar_icon(
                if is_expanded {
                    "icons/chevron-down.svg"
                } else {
                    "icons/chevron-right.svg"
                },
                14.,
                theme::palette(cx).icon,
            ))
            .on_click(cx.listener(move |editor, _, _, cx| {
                // Folding must not also open the page.
                cx.stop_propagation();
                if !editor.press_became_sidebar_drag() {
                    editor.toggle_in_sidebar(page_id, cx);
                }
            }));

        let has_open_menu = self.has_page_menu_open_on(page_id);
        // "…" shows when the mouse is over the row, and stays while its menu
        // is open.
        let more_button = div()
            .id(("sidebar-more", row_index))
            .size(px(22.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .text_size(px(16.))
            .font_weight(FontWeight::BOLD)
            .text_color(if has_open_menu {
                theme::palette(cx).text
            } else {
                theme::palette(cx).text.opacity(0.)
            })
            .when(has_open_menu, |more_button| {
                more_button.bg(theme::palette(cx).stroke)
            })
            .group_hover("sidebar-row", |style| {
                style.text_color(theme::palette(cx).text)
            })
            .hover(|style| style.bg(theme::palette(cx).stroke))
            .debug_selector(move || format!("sidebar-more-{row_index}"))
            .child("⋯")
            .on_click(cx.listener(move |editor, _, window, cx| {
                // Opening the menu must not also open the page.
                cx.stop_propagation();
                if editor.press_became_sidebar_drag() {
                    return;
                }
                window.focus(&editor.focus_handle, cx);
                if has_open_menu {
                    editor.close_page_menu(cx);
                } else {
                    editor.open_page_menu(page_id, window.mouse_position(), cx);
                }
            }));

        let fold = row.fold;
        let drop_mark = self.sidebar_drop_mark(page_id);
        let hover_amount = self.sidebar_hover_trail.amount(page_id, Instant::now());
        let row_element = div()
            .id(("sidebar-row", row_index))
            .debug_selector(move || format!("sidebar-row-{row_index}"))
            .group("sidebar-row")
            .h(px(theme::SIDEBAR_ROW_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .pl(px(self.sidebar_text_inset() + 16. * row.depth as f32))
            .pr(px(4.))
            .font_weight(theme::UI_MEDIUM_WEIGHT)
            .rounded(px(self.sidebar_row_radius(theme::HOVER_ROW_RADIUS)))
            .cursor(CursorStyle::PointingHand)
            .when(hover_amount > 0., |row_element| {
                row_element.bg(theme::palette(cx).hover.opacity(hover_amount))
            })
            .on_hover(cx.listener(move |editor, is_hovered: &bool, _, cx| {
                editor
                    .sidebar_hover_trail
                    .hover(page_id, *is_hovered, Instant::now());
                cx.notify();
            }))
            .when(is_selected || is_open_page, |row_element| {
                row_element.bg(theme::palette(cx).selected_row)
            })
            .when(drop_mark == Some(RowDropMark::Inside), |row_element| {
                row_element.bg(theme::palette(cx).drop_target())
            })
            .when(self.is_dragged_in_sidebar(page_id), |row_element| {
                row_element.opacity(0.4)
            })
            .child(
                div()
                    .relative()
                    .size(px(18.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .when(has_sub_pages, |emoji| {
                                emoji.group_hover("sidebar-row", |style| style.opacity(0.))
                            })
                            .child(displayed_icon(info)),
                    )
                    .when(has_sub_pages, |icon_box| icon_box.child(fold_arrow)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(title),
            )
            .child(more_button)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |editor, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&editor.focus_handle, cx);
                    editor.open_page_menu(page_id, event.position, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |editor, event, _, cx| {
                    editor.start_sidebar_drag(page_id, event, cx);
                }),
            )
            .on_click(cx.listener(move |editor, _, window, cx| {
                // The end of a drag isn't a click.
                if editor.press_became_sidebar_drag() {
                    return;
                }
                window.focus(&editor.focus_handle, cx);
                let in_new_tab = window.modifiers().secondary(cx);
                if window.modifiers().shift {
                    return editor.select_sidebar_range(page_id, cx);
                }
                editor.sidebar_selection.clear();
                editor.follow_link(page_id, in_new_tab, cx);
                editor.activate_sidebar_row(page_id, cx);
            }));

        let is_keyboard_row = self.sidebar_keyboard_target() == Some(page_id);
        let row_bounds = self.sidebar_row_bounds.clone();
        let line_left = self.sidebar_text_inset() + 16. * row.depth as f32;
        // The slot opens first, pushing the rows below; the row then fades in.
        div()
            .h(px(
                (theme::SIDEBAR_ROW_HEIGHT + theme::SIDEBAR_ROW_GAP) * fold.push
            ))
            .flex_none()
            .overflow_hidden()
            .opacity(fold.reveal)
            .relative()
            .child(row_element)
            .child(
                canvas(
                    move |bounds, _, _| {
                        // A row still folded has no room to drop on.
                        if bounds.size.height > px(1.) {
                            row_bounds.borrow_mut().push(SidebarRowBounds {
                                page: page_id,
                                bounds,
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .when(is_keyboard_row, |slot| {
                slot.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(theme::SIDEBAR_ROW_HEIGHT))
                        .rounded(px(self.sidebar_row_radius(theme::HOVER_ROW_RADIUS)))
                        .border_1()
                        .border_color(theme::palette(cx).keyboard_outline()),
                )
            })
            .when_some(
                drop_mark.filter(|mark| *mark != RowDropMark::Inside),
                |slot, mark| {
                    let line = div()
                        .absolute()
                        .left(px(line_left))
                        .right_0()
                        .h(px(theme::SIDEBAR_DROP_LINE))
                        .rounded(px(1.))
                        .bg(theme::palette(cx).accent);
                    slot.child(if mark == RowDropMark::LineAbove {
                        line.top_0()
                    } else {
                        line.bottom_0()
                    })
                },
            )
            .into_any_element()
    }

    /// The row of a view block: its database's icon and "*database* –
    /// *view*". A click opens the page holding the block and scrolls to it.
    /// It has no menu and can't be dragged: the block is moved in its page.
    fn render_view_block_row(
        &self,
        row_index: usize,
        row: &SidebarRow,
        view_block: ViewBlock,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page_id = row.page_id;
        let database_info = self.workspace.info(view_block.database);
        let database_title = displayed_title(database_info.map_or("", |info| info.title.as_str()));
        let label = format!("{database_title} – {}", view_block.view_name);
        let block = view_block.block;
        let row_element = div()
            .id(("sidebar-view-row", row_index))
            .debug_selector(move || format!("sidebar-view-row-{row_index}"))
            .h(px(theme::SIDEBAR_ROW_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .pl(px(self.sidebar_text_inset() + 16. * row.depth as f32))
            .pr(px(4.))
            .font_weight(theme::UI_MEDIUM_WEIGHT)
            .rounded(px(self.sidebar_row_radius(theme::HOVER_ROW_RADIUS)))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .child(
                div()
                    .size(px(18.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(displayed_icon(database_info)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(label),
            )
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.open_view_block(page_id, block, cx);
            }));
        div()
            .h(px(
                (theme::SIDEBAR_ROW_HEIGHT + theme::SIDEBAR_ROW_GAP) * row.fold.push
            ))
            .flex_none()
            .overflow_hidden()
            .opacity(row.fold.reveal)
            .child(row_element)
            .into_any_element()
    }

    /// The top bar: back and forward buttons, then the breadcrumb of the open
    /// page (its ancestors, then itself), each part clickable. On Linux, its
    /// empty part moves the window and it ends with the window buttons (see
    /// `window_frame`).
    pub(super) fn render_top_bar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let open_page = self.history.current_document();
        let mut breadcrumb_pages = self.workspace.ancestors(open_page);
        breadcrumb_pages.push(open_page);
        let breadcrumb = self.render_crumbs(breadcrumb_pages, cx);
        self.show_the_end_of_the_path(open_page);

        // The whole bar moves the window, like a title bar; its crumbs and
        // arrows stop their own presses.
        window_frame::drag_area("top-bar-drag-area", window, cx)
            .h(px(theme::TOP_BAR_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(2.))
            .px(px(10.))
            .text_size(px(14.))
            .line_height(px(20.))
            .when(
                self.sidebar_motion.mode() != SidebarMode::Pinned,
                |top_bar| {
                    // Without the pinned sidebar, the window buttons that go
                    // left are at the start of this bar (a floating sidebar
                    // covers them with its own).
                    top_bar
                        // The tab bar, when it is out, holds them.
                        .children(
                            (!self.tab_bar_is_wanted())
                                .then(|| {
                                    window_frame::window_buttons(
                                        window_frame::TitleBarEnd::Left,
                                        window,
                                        cx,
                                    )
                                })
                                .flatten(),
                        )
                        .child(self.render_history_button(
                            "go-back",
                            "←",
                            self.history.can_go_back(),
                            |editor, window, cx| editor.go_back(&GoBack, window, cx),
                            cx,
                        ))
                        .child(self.render_history_button(
                            "go-forward",
                            "→",
                            self.history.can_go_forward(),
                            |editor, window, cx| editor.go_forward(&GoForward, window, cx),
                            cx,
                        ))
                        .child(div().w(px(8.)))
                },
            )
            .children(self.render_favourite_star(cx))
            .child(self.render_breadcrumb(breadcrumb, cx))
            .child(div().flex_1().h_full())
            .children(self.render_lock_button(cx))
            .child(self.render_page_menu_button(cx))
            .children(
                (!self.tab_bar_is_wanted())
                    .then(|| {
                        window_frame::window_buttons(window_frame::TitleBarEnd::Right, window, cx)
                    })
                    .flatten(),
            )
    }

    /// The path of the board `board`, up to its parent, for the capsule
    /// over it; `None` at the top level.
    pub(super) fn render_path_of(
        &self,
        board: DocumentId,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let ancestors = self.workspace.ancestors(board);
        if ancestors.is_empty() {
            return None;
        }
        let mut crumbs = self.render_crumbs(ancestors, cx);
        crumbs.push(crumb_separator(cx));
        self.show_the_end_of_the_path(board);
        Some(self.render_breadcrumb(crumbs, cx).into_any_element())
    }

    /// The crumbs of `pages`, a slash between them: a click opens one.
    fn render_crumbs(&self, pages: Vec<DocumentId>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut breadcrumb: Vec<AnyElement> = Vec::new();
        for (crumb_index, page_id) in pages.into_iter().enumerate() {
            if crumb_index > 0 {
                breadcrumb.push(crumb_separator(cx));
            }
            let info = self.workspace.info(page_id);
            let title = displayed_title(info.map_or("", |info| info.title.as_str())).to_string();
            breadcrumb.push(
                div()
                    .id(("breadcrumb", crumb_index))
                    .h(px(26.))
                    .flex_none()
                    .whitespace_nowrap()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(6.))
                    .rounded(px(4.))
                    .cursor(CursorStyle::PointingHand)
                    .hover(|style| style.bg(theme::palette(cx).hover))
                    // The bar behind moves the window.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(displayed_icon(info))
                    .child(title)
                    .on_click(cx.listener(move |editor, _, window, cx| {
                        window.focus(&editor.focus_handle, cx);
                        let in_new_tab = window.modifiers().secondary(cx);
                        editor.follow_link(page_id, in_new_tab, cx);
                    }))
                    .into_any_element(),
            );
        }
        breadcrumb
    }

    /// Opening another document shows the end of its path, where its own
    /// crumb is; afterwards the scroll stays where the user leaves it.
    fn show_the_end_of_the_path(&self, open_page: DocumentId) {
        if self.breadcrumb_scrolled_for.get() != Some(open_page) {
            self.breadcrumb_scrolled_for.set(Some(open_page));
            // As far right as can be: the bar clamps it to the path's real
            // end when it lays out, the very first frame included.
            self.breadcrumb_scroll
                .set_offset(point(-Pixels::MAX, px(0.)));
        }
    }

    /// A long path scrolls sideways (a vertical wheel scrolls it too)
    /// instead of pushing what follows it out.
    fn render_breadcrumb(
        &self,
        crumbs: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id("breadcrumb")
            .debug_selector(|| "breadcrumb".to_string())
            .min_w_0()
            .overflow_x_scroll()
            .track_scroll(&self.breadcrumb_scroll)
            .on_scroll(cx.listener(|editor, _, _, _| {
                editor.keep_gesture_from_the_swipe();
            }))
            .flex()
            .items_center()
            .gap(px(2.))
            .children(crumbs)
    }

    /// A back or forward arrow, greyed out when there is nowhere to go.
    pub(super) fn render_history_button(
        &self,
        element_id: &'static str,
        arrow: &'static str,
        enabled: bool,
        on_press: impl Fn(&mut Editor, &mut Window, &mut Context<Editor>) + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(SharedString::from(element_id))
            .tooltip(tooltip::for_command(history_action(element_id)))
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .text_size(px(16.))
            .map(|button| {
                if enabled {
                    button
                        .text_color(theme::palette(cx).text)
                        .cursor(CursorStyle::PointingHand)
                        .hover(|style| style.bg(theme::palette(cx).hover))
                        // The bar behind moves the window.
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(
                            cx.listener(move |editor, _, window, cx| on_press(editor, window, cx)),
                        )
                } else {
                    button.text_color(theme::palette(cx).text_disabled())
                }
            })
            .child(arrow)
    }
}

/// The slash between two crumbs of the path.
fn crumb_separator(cx: &gpui::App) -> AnyElement {
    div()
        .flex_none()
        .text_color(theme::palette(cx).text_muted)
        .child("/")
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use atelier_core::{Block, BlockKind, Caret, ViewSource, Workspace};
    use gpui::TestAppContext;

    use crate::editor::test_support::open_editor_on;

    #[gpui::test]
    fn a_long_breadcrumb_scrolls_to_the_open_page_inside_the_top_bar(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let mut open_page = workspace.create_page("A page with a rather long title");
        for depth in 1..10 {
            open_page = workspace
                .create_sub_page(open_page, 1, format!("Sub-page number {depth} of the path"))
                .unwrap();
        }
        let (editor, cx) = open_editor_on(cx, workspace, open_page, Caret::new(0, 0));
        cx.run_until_parked();
        let window_width = cx.update(|window, _| window.viewport_size().width);
        let breadcrumb = cx.debug_bounds("breadcrumb").expect("drawn");
        assert!(
            breadcrumb.right() <= window_width,
            "the path stays inside the window"
        );
        editor.read_with(cx, |editor, _| {
            let hidden_width = editor.breadcrumb_scroll.max_offset().x;
            assert!(
                hidden_width > gpui::px(0.),
                "the path is wider than its room"
            );
            assert_eq!(
                editor.breadcrumb_scroll.offset().x,
                -hidden_width,
                "the open page's crumb, at the end, is shown"
            );
        });
        // Scrolled back by the user, it stays there while the page is open.
        editor.update(cx, |editor, cx| {
            editor
                .breadcrumb_scroll
                .set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
            cx.notify();
        });
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.breadcrumb_scroll.offset().x, gpui::px(0.));
        });
    }

    #[gpui::test]
    fn a_database_made_in_a_page_shows_under_it_with_its_view(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (books, block) = workspace
            .create_database_view(
                notes,
                1,
                ViewSource::New {
                    title: "Books".into(),
                },
            )
            .unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            // At the top level, only "Notes": "Books" is shown through it.
            let top_rows = editor.sidebar_rows();
            assert_eq!(top_rows.len(), 1);
            assert_eq!(top_rows[0].page_id, notes);
            editor.toggle_in_sidebar(notes, cx);
            let rows = editor.sidebar_rows();
            let view_block = rows[1].view_block.as_ref().unwrap();
            assert_eq!((view_block.block, view_block.database), (block, books));
            assert_eq!(view_block.view_name, "Table");
            // The keyboard walks pages only.
            assert_eq!(editor.visible_sidebar_pages(), [notes]);
        });
    }

    #[gpui::test]
    fn the_documents_section_folds_and_unfolds_like_a_page(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Today");
        workspace.create_page("Tomorrow");
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            let play_to_the_end = |editor: &mut super::Editor, start: Instant| {
                editor.sidebar_folds.advance(start);
                for step in 1..40 {
                    editor
                        .sidebar_folds
                        .advance(start + Duration::from_millis(16 * step));
                }
            };

            editor.toggle_documents_section(cx);
            assert_eq!(editor.sidebar_rows().len(), 2, "still drawn while folding");
            assert!(
                editor.visible_sidebar_pages().is_empty(),
                "the keyboard skips the pages at once"
            );
            let later = Instant::now() + Duration::from_secs(1);
            play_to_the_end(editor, later);
            assert!(editor.sidebar_rows().is_empty(), "gone once folded");

            editor.toggle_documents_section(cx);
            let rows = editor.sidebar_rows();
            assert_eq!(rows.len(), 2, "unfolding shows the pages");
            assert_eq!(rows[0].fold.push, 0., "room not open yet");
            play_to_the_end(editor, later + Duration::from_secs(2));
            assert_eq!(editor.sidebar_rows()[1].fold.reveal, 1., "fully shown");
        });
    }

    #[gpui::test]
    fn a_folding_page_keeps_its_sub_pages_until_the_end(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Parent");
        workspace.edit_page(page, |edited| {
            edited.blocks = vec![
                Block::new(BlockKind::Title, "Parent"),
                Block::new(BlockKind::Paragraph, ""),
            ];
        });
        workspace.create_sub_page(page, 1, "Child").unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.toggle_in_sidebar(page, cx);
            assert_eq!(editor.sidebar_rows().len(), 2, "unfolding shows the child");
            assert_eq!(editor.sidebar_rows()[1].fold.push, 0., "room not open yet");

            let later = Instant::now() + Duration::from_secs(1);
            editor.sidebar_folds.advance(later);
            for step in 1..40 {
                editor
                    .sidebar_folds
                    .advance(later + Duration::from_millis(16 * step));
            }
            assert_eq!(editor.sidebar_rows()[1].fold.reveal, 1., "fully shown");

            editor.toggle_in_sidebar(page, cx);
            assert_eq!(editor.sidebar_rows().len(), 2, "still drawn while folding");
            let end = later + Duration::from_secs(2);
            editor.sidebar_folds.advance(end);
            for step in 1..40 {
                editor
                    .sidebar_folds
                    .advance(end + Duration::from_millis(16 * step));
            }
            assert_eq!(editor.sidebar_rows().len(), 1, "gone once folded");
        });
    }
}
