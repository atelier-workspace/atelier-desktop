//! The side panel (ADR 0048): a database's row opens on the right, over
//! half of the page, as editable as the page itself, while the view it
//! came from stays in place.
//!
//! The editor has two panes, the page and the panel, each a [`Pane`]. The
//! one in place is in `Editor::pane`, where all of the editor's code reads
//! it; the other waits in `Editor::parked_pane`. Swapping them is cheap
//! (two structs trade places):
//!
//! - **drawing** puts the page in place, draws it, then draws the panel
//!   with the panel in place ([`Editor::with_pane`]); the block list of
//!   each pane draws its lines later, and puts its pane back in place for
//!   that too;
//! - **the keyboard** goes to the pane that has the focus: the one last
//!   pressed. A press in a pane gives it the focus first, in the capture
//!   phase, before any handler inside it runs;
//! - the pane without the focus shows no caret and takes no typing.
//!
//! The panel covers the page under it (`occlude`): presses there don't
//! reach the page. The editor's own mouse moves and releases (selecting
//! text, dragging) are listened to on the panel too.
//!
//! A row opened from a view (its title in a table, a card, "New") opens
//! here; any other page opens in full page and closes the panel, as do
//! back and forward. Escape closes it when nothing else is left to close;
//! ⌘O opens its page in full page.
//!
//! A view may open its rows "in the centre" instead (ADR 0051): the same
//! panel, drawn in the middle of the page over a veil, fading in and
//! rising a little. A press on the veil closes it; on ⌘O it grows from
//! the centre until it fills the page. It can't be resized.
//!
//! Over a whiteboard, the panel floats (ADR 0071): detached from the
//! window's edges, outlined and rounded like the sidebar there.
//!
//! The panel slides in from the page's right edge and out again; on ⌘O
//! it grows over the page until it becomes the page (see
//! `panel_motion`). The state changes at once: a closing panel is closed,
//! and only stays drawn while it leaves, out of reach of the pointer.

use std::time::Instant;

use atelier_core::{Caret, DocumentId, PageOpening, ViewsOwner};
use gpui::{AnyElement, Context, CursorStyle, MouseButton, Window, div, list, prelude::*, px, svg};

use super::Editor;
use super::pane::Pane;
use super::panel_motion::PanelMotion;
use crate::theme;

/// What the parked pane is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ParkedRole {
    /// The open side panel.
    Panel,
    /// A side panel just closed, sliding out of the page.
    ClosingPanel,
    /// The page a side panel is growing over, after ⌘O: the panel's pane
    /// is already the page's.
    LeftPage,
}

impl Editor {
    // --- The two panes ------------------------------------------------------------

    /// Whether the side panel is open.
    pub(super) fn is_panel_open(&self) -> bool {
        self.parked_pane.is_some() && self.parked_role == ParkedRole::Panel
    }

    /// Whether the pane in place is the side panel's (open or sliding
    /// out), not the page's.
    pub(super) fn draws_the_panel(&self) -> bool {
        self.panel_in_place && self.parked_role != ParkedRole::LeftPage
    }

    /// The page the side panel shows, when it is open.
    pub(super) fn panel_page(&self) -> Option<DocumentId> {
        if !self.is_panel_open() {
            None
        } else if self.panel_in_place {
            Some(self.pane.shown_page)
        } else {
            self.parked_pane.as_ref().map(|pane| pane.shown_page)
        }
    }

    /// Puts the panel's pane (`panel`) or the page's in `Editor::pane`.
    /// Nothing to do when it is there already, or when the panel is
    /// closed.
    pub(super) fn put_in_place(&mut self, panel: bool) {
        if panel == self.panel_in_place {
            return;
        }
        if let Some(parked) = &mut self.parked_pane {
            std::mem::swap(&mut self.pane, parked);
            self.panel_in_place = panel;
        }
    }

    /// Runs `work` with the panel's pane (`panel`) or the page's in place,
    /// then puts back the one that was there. Drawing uses it to draw each
    /// pane.
    pub(super) fn with_pane<Output>(
        &mut self,
        panel: bool,
        work: impl FnOnce(&mut Self) -> Output,
    ) -> Output {
        let previous = self.panel_in_place;
        self.put_in_place(panel);
        let output = work(self);
        self.put_in_place(previous);
        output
    }

    /// Whether the pane being drawn is the one without the focus: it shows
    /// no caret and takes no typing.
    pub(super) fn draws_unfocused_pane(&self) -> bool {
        self.panel_in_place != self.panel_has_focus
    }

    /// A press in the panel (`panel`) or in the page: that pane takes the
    /// keyboard, and stays in place for the handlers of the press.
    pub(super) fn focus_pane(&mut self, panel: bool, cx: &mut Context<Self>) {
        if !self.is_panel_open() || self.panel_has_focus == panel {
            return;
        }
        // A text typed on a board is saved when the panel takes the keys.
        self.finish_board_text(cx);
        self.finish_table_cell(cx);
        self.put_in_place(panel);
        self.panel_has_focus = panel;
        cx.notify();
    }

    // --- Opening and closing ------------------------------------------------------

    /// Opens a row clicked in `owner`'s view where the view says
    /// (ADR 0051): in the side panel, or in full page as a link would,
    /// the history then leading back to the view. Without a view (a row's
    /// own page), in the side panel.
    pub(super) fn open_row_from(
        &mut self,
        owner: Option<ViewsOwner>,
        row: DocumentId,
        cx: &mut Context<Self>,
    ) {
        let page_opening = owner
            .and_then(|owner| {
                let database = self.workspace.database(owner.database())?;
                Some(self.shown_view(owner, database).page_opening)
            })
            .unwrap_or_default();
        if std::mem::take(&mut self.press_wants_new_tab) {
            return self.open_in_new_tab(row, cx);
        }
        match page_opening {
            PageOpening::FullPage => self.open_document(row, cx),
            PageOpening::SidePanel => self.open_row_in_panel(row, false, cx),
            PageOpening::Centre => self.open_row_in_panel(row, true, cx),
        }
    }

    /// Opens a database's row in the side panel (on the right, or
    /// `centred`), its caret at the end of
    /// its title, and gives the panel the keyboard. It replaces the
    /// panel's page if the panel is open. The history doesn't change. A row
    /// that can't be read is reported.
    pub(super) fn open_row_in_panel(
        &mut self,
        row: DocumentId,
        centred: bool,
        cx: &mut Context<Self>,
    ) {
        if self.workspace.open_page(row).is_none() {
            return self.report_unreadable_page(row, cx);
        }
        self.panel_centred = centred;
        // A ⌘O fading the panel's content out gives way to the new row.
        self.panel_motion.cancel_fade_out();
        self.close_fields(cx);
        // Leaving the panel's page saves it at once, as leaving a page does.
        self.save_now();
        let title_end = self
            .workspace
            .page(row)
            .map_or(0, |page| page.title().len());
        let mut row_pane = Pane::new(row, Caret::new(0, title_end));
        if self.is_panel_open() {
            self.put_in_place(true);
            // The same frame shows another row: its cover fades in over
            // the one left, already at the frame's width.
            row_pane.last_cover = self.pane.last_cover.take();
            row_pane
                .cover_frame_width
                .set(self.pane.cover_frame_width.get());
            self.pane = row_pane;
        } else {
            // A panel sliding out turns back; one that grew into the page
            // is gone, and the new one comes from the edge.
            if self.parked_role != ParkedRole::ClosingPanel {
                self.panel_motion = PanelMotion::new();
            }
            self.drop_parked_pane();
            self.parked_pane = Some(std::mem::replace(&mut self.pane, row_pane));
            self.parked_role = ParkedRole::Panel;
            self.panel_in_place = true;
            self.panel_motion.slide_in();
            if cx.reduce_motion() {
                self.panel_motion.finish();
            }
        }
        self.panel_has_focus = true;
        cx.notify();
    }

    /// Forgets the parked pane: the panel's, or the page a panel grew
    /// over. The page's pane stays in place.
    pub(super) fn drop_parked_pane(&mut self) {
        self.put_in_place(false);
        self.parked_pane = None;
        self.parked_role = ParkedRole::Panel;
        self.panel_has_focus = false;
    }

    /// Closes the side panel; the page takes the keyboard back. Returns
    /// `false` when it wasn't open.
    pub(super) fn close_panel(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.is_panel_open() {
            return false;
        }
        self.close_fields(cx);
        self.put_in_place(false);
        self.panel_has_focus = false;
        self.panel_motion.cancel_fade_out();
        // Closed now; drawn while it slides out.
        self.parked_role = ParkedRole::ClosingPanel;
        self.panel_motion.slide_out();
        if cx.reduce_motion() {
            self.drop_parked_pane();
        }
        cx.notify();
        true
    }

    /// ⌘O, or the panel's button: opens the panel's page in full page (in
    /// the history), closing the panel. The panel's pane becomes the
    /// page's, with its caret, selection and scroll; it grows over the
    /// page it leaves. A centred panel first lets its content fade out
    /// (see `panel_motion`): the page opens when it has.
    pub(super) fn open_panel_in_full_page(&mut self, cx: &mut Context<Self>) {
        if self.panel_page().is_none() || self.panel_motion.is_fading_out() {
            return;
        }
        // Over a board, the page takes its place at once: there is no page
        // to grow over.
        let is_over_board = self
            .parked_pane
            .iter()
            .chain([&self.pane])
            .any(|pane| pane.whiteboard.is_some());
        if self.panel_centred && !cx.reduce_motion() && !is_over_board {
            self.panel_motion.start_content_fade_out(Instant::now());
            cx.notify();
            return;
        }
        self.switch_panel_to_full_page(cx);
    }

    /// [`Editor::open_panel_in_full_page`], once the panel is ready to
    /// grow.
    fn switch_panel_to_full_page(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.panel_page() else {
            return;
        };
        self.close_fields(cx);
        self.put_in_place(false);
        let place_left = self.scroll_place();
        let is_over_board = self.shows_whiteboard();
        self.leave_whiteboard();
        if let Some(parked) = &mut self.parked_pane {
            std::mem::swap(&mut self.pane, parked);
        }
        self.panel_has_focus = false;
        self.parked_role = ParkedRole::LeftPage;
        self.history.visit(page, place_left);
        self.show_page_kept_in_place(page);
        if self.panel_centred {
            self.panel_motion.start_centred_growth(Instant::now());
        } else {
            self.panel_motion.start_growth(Instant::now());
        }
        if cx.reduce_motion() || is_over_board {
            self.panel_motion.finish();
            self.drop_parked_pane();
        }
        cx.notify();
    }

    /// Before drawing: moves the panel to this frame, opens a centred
    /// panel's page in full page once its content has faded out, and
    /// forgets the parked pane once a closing panel has left the page or a
    /// panel has grown into it. Returns whether a frame must follow.
    pub(super) fn advance_panel_motion(&mut self, now: Instant, cx: &mut Context<Self>) -> bool {
        self.panel_motion.advance(now);
        if self.panel_motion.take_finished_fade_out() && self.is_panel_open() {
            self.switch_panel_to_full_page(cx);
            // The growth starts at this frame.
            self.panel_motion.advance(now);
        }
        let is_over = match self.parked_role {
            ParkedRole::Panel => false,
            ParkedRole::ClosingPanel => self.panel_motion.has_slid_out(),
            ParkedRole::LeftPage => self.panel_motion.growth().is_none(),
        };
        if is_over && self.parked_pane.is_some() {
            self.drop_parked_pane();
        }
        self.panel_motion.is_animating()
    }

    /// Before drawing: a panel whose page was deleted (or can't be read
    /// any more) closes; a parked page that is gone is forgotten.
    pub(super) fn keep_panel_valid(&mut self, cx: &mut Context<Self>) {
        let parked_page = if self.panel_in_place {
            Some(self.pane.shown_page)
        } else {
            self.parked_pane.as_ref().map(|pane| pane.shown_page)
        };
        let Some(page) = parked_page else {
            return;
        };
        if self.workspace.page(page).is_some() || self.workspace.open_page(page).is_some() {
            // In the Bin (its card was deleted, its board, its database…):
            // the panel leaves as when it is closed.
            if self.workspace.is_in_trash(page) && self.panel_page() == Some(page) {
                self.close_panel(cx);
            }
            return;
        }
        // Gone at once, without sliding out: its page can't be drawn.
        self.close_fields(cx);
        self.drop_parked_pane();
        cx.notify();
    }

    // --- Drawing ------------------------------------------------------------------

    /// The side panel over the right of the page, when it is open: its
    /// buttons, then its page's blocks. Drawn with the panel's pane in
    /// place.
    pub(super) fn render_side_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.parked_pane.as_ref()?;
        Some(match self.parked_role {
            ParkedRole::Panel | ParkedRole::ClosingPanel => {
                self.with_pane(true, |editor| editor.render_panel_pane(window, cx))
            }
            ParkedRole::LeftPage if self.panel_centred => {
                self.with_pane(true, |editor| editor.render_centred_growth(window, cx))
            }
            ParkedRole::LeftPage => {
                self.with_pane(true, |editor| editor.render_left_page(window, cx))
            }
        })
    }

    /// The panel itself, its pane in place.
    fn render_panel_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.prepare_pane_for_frame(window, cx);
        let (page_colour, edge_colour, shadow) = {
            let palette = theme::palette(cx);
            (palette.page, palette.stroke, palette.overlay_shadow(1.))
        };
        let takes_typing = !self.draws_unfocused_pane();
        let button = |id: &'static str, icon: &'static str, cx: &mut Context<Self>| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .size(px(theme::PANEL_BUTTON_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(theme::MENU_BUTTON_RADIUS))
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(theme::palette(cx).hover))
                .child(
                    svg()
                        .path(icon)
                        .size(px(theme::PANEL_BUTTON_ICON_SIZE))
                        .text_color(theme::palette(cx).icon),
                )
        };
        // The buttons on the left, next to the page beside the panel:
        // close first, at the edge, then full page.
        let bar = div()
            .h(px(theme::PANEL_BAR_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(8.))
            .child(
                button("side-panel-close", "icons/x.svg", cx).on_click(cx.listener(
                    |editor, _, _, cx| {
                        editor.close_panel(cx);
                    },
                )),
            )
            .child(
                button(
                    "side-panel-full-page",
                    "icons/square-arrow-out-up-right.svg",
                    cx,
                )
                .tooltip(super::tooltip::for_command(Box::new(super::OpenInFullPage)))
                .on_click(cx.listener(|editor, _, _, cx| editor.open_panel_in_full_page(cx))),
            );
        let blocks = div()
            .flex_1()
            .min_h_0()
            .relative()
            .on_scroll(cx.listener(Self::scroll_table_sideways))
            .child(
                // The list clips what it draws at its own edges.
                div()
                    .debug_selector(|| "side-panel-blocks".to_string())
                    .size_full()
                    .child(
                        list(
                            self.pane.block_list.clone(),
                            cx.processor(|editor, item_index, window, cx| {
                                editor.with_pane(true, |editor| {
                                    editor.render_list_item(item_index, window, cx)
                                })
                            }),
                        )
                        .size_full(),
                    ),
            )
            .when(takes_typing, |blocks| {
                blocks.child(self.render_input_fallback(cx))
            });
        let is_closing = self.parked_role == ParkedRole::ClosingPanel;
        let floats = self.board_in_any_pane().is_some();
        let panel = div()
            .id("side-panel")
            .debug_selector(|| "side-panel".to_string())
            .absolute()
            .occlude()
            .flex()
            .flex_col()
            .bg(page_colour)
            .border_color(edge_colour)
            .shadow(vec![shadow])
            .when(!is_closing, |panel| {
                panel
                    // A press here gives the panel the keyboard before
                    // anything inside handles it.
                    .capture_any_mouse_down(
                        cx.listener(|editor, _, _, cx| editor.focus_pane(true, cx)),
                    )
                    // The page under the panel can't hear the pointer: the
                    // editor's moves and releases are heard here too.
                    .on_mouse_move(cx.listener(Self::on_mouse_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            })
            .child(bar.opacity(self.panel_motion.panel_content_opacity()))
            .child(blocks.opacity(self.panel_motion.panel_content_opacity()));
        let panel = if self.panel_centred {
            self.place_centred_panel(panel, is_closing, cx)
        } else {
            // Out of the page by the part of its width not slid in yet;
            // the page's area clips it, so it comes from the page's own
            // edge.
            // Over a board, it comes from the window's edge, its margin
            // further.
            let panel_width = self.panel_width_now();
            let margin = px(if floats {
                theme::FLOATING_SIDEBAR_INSET
            } else {
                0.
            });
            let slid_out_width = (panel_width + margin) * (1. - self.panel_motion.slide_amount());
            panel
                .top_0()
                .right(-slid_out_width)
                .bottom_0()
                .w(panel_width)
                .map(|panel| {
                    if floats {
                        panel.border_1().rounded(px(theme::BOARD_CAPSULE_RADIUS))
                    } else {
                        panel.border_l_1()
                    }
                })
                .when(!is_closing, |panel| {
                    panel.child(self.render_panel_edge(floats, cx))
                })
                .into_any_element()
        };
        // A closing panel is closed: nothing in it can be pressed while it
        // leaves.
        if is_closing {
            div()
                .absolute()
                .size_full()
                .child(panel)
                .child(div().absolute().size_full().occlude())
                .into_any_element()
        } else {
            panel
        }
    }

    /// The panel in the centre of the page, over a veil: as wide as a page
    /// (at most [`theme::CENTRED_PANEL_MAX_WIDTH`]), as tall as the page
    /// area but its margins. It fades in as it slides in, rising a little;
    /// a press on the veil closes it.
    fn place_centred_panel(
        &self,
        panel: gpui::Stateful<gpui::Div>,
        is_closing: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let appeared = self.panel_motion.slide_amount();
        let area = self.page_area_bounds.get().size;
        let width = (area.width - px(2. * theme::CENTRED_PANEL_MARGIN))
            .min(px(theme::CENTRED_PANEL_MAX_WIDTH))
            .max(px(0.));
        let rise = px(theme::CENTRED_PANEL_RISE * (1. - appeared));
        // Over a board, the veil covers the whole window, under the sidebar.
        let veil_bounds = self.page_area_bounds.get();
        let floats = self.board_in_any_pane().is_some();
        let veil = div()
            .id("centred-panel-veil")
            .debug_selector(|| "centred-panel-veil".to_string())
            .absolute()
            .size_full()
            .when(floats, |veil| {
                veil.left(-veil_bounds.left()).w(veil_bounds.right())
            })
            .occlude()
            .bg(theme::palette(cx).backdrop)
            .opacity(appeared)
            .when(!is_closing, |veil| {
                veil.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|editor, _, _, cx| {
                        cx.stop_propagation();
                        editor.close_panel(cx);
                    }),
                )
            });
        let panel = panel
            .top(px(theme::CENTRED_PANEL_MARGIN) + rise)
            .bottom(px(theme::CENTRED_PANEL_MARGIN) - rise)
            .left((area.width - width) / 2.)
            .w(width)
            .rounded(px(theme::CENTRED_PANEL_RADIUS))
            .overflow_hidden()
            .border_1()
            .opacity(appeared);
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(veil)
            .child(panel)
            .into_any_element()
    }

    /// After ⌘O on the centred panel, the page it leaves (its pane in
    /// place) and the panel growing from the centre into the whole page:
    /// a card of the page's colour, its corners less and less round, over
    /// the page and its veil fading away. The new page's content fades in
    /// under the card as the card fades out (see
    /// `PanelMotion::page_content_opacity`). Below the top bar, which
    /// already shows the new page.
    fn render_centred_growth(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.prepare_pane_for_frame(window, cx);
        let (page_colour, edge_colour, shadow, backdrop) = {
            let palette = theme::palette(cx);
            (
                palette.page,
                palette.stroke,
                palette.overlay_shadow(1.),
                palette.backdrop,
            )
        };
        let growth = self.panel_motion.growth().unwrap_or(1.);
        let left_behind = 1. - growth;
        let area = self.page_area_bounds.get().size;
        let below_bar = area.height - px(theme::TOP_BAR_HEIGHT);
        // Where the centred panel was, from under the top bar.
        let start_width = (area.width - px(2. * theme::CENTRED_PANEL_MARGIN))
            .min(px(theme::CENTRED_PANEL_MAX_WIDTH))
            .max(px(0.));
        let start_left = (area.width - start_width) / 2.;
        let start_top = px(theme::CENTRED_PANEL_MARGIN - theme::TOP_BAR_HEIGHT);
        let start_height = area.height - px(2. * theme::CENTRED_PANEL_MARGIN);
        let between = |start: gpui::Pixels, end: gpui::Pixels| start + (end - start) * growth;
        let card = div()
            .debug_selector(|| "centred-growth-card".to_string())
            .absolute()
            .left(between(start_left, px(0.)))
            .top(between(start_top, px(0.)))
            .w(between(start_width, area.width))
            .h(between(start_height, below_bar))
            .rounded(px(theme::CENTRED_PANEL_RADIUS * left_behind))
            .bg(page_colour)
            .border_1()
            .border_color(edge_colour)
            .shadow(vec![shadow])
            .opacity(1. - self.panel_motion.page_content_opacity());
        div()
            .debug_selector(|| "centred-growth".to_string())
            .absolute()
            .top(px(theme::TOP_BAR_HEIGHT))
            .left_0()
            .right_0()
            .bottom_0()
            .occlude()
            .child(
                // The page left, fading with its veil.
                div()
                    .absolute()
                    .size_full()
                    .bg(page_colour)
                    .opacity(left_behind)
                    .child(
                        list(
                            self.pane.block_list.clone(),
                            cx.processor(|editor, item_index, window, cx| {
                                editor.with_pane(true, |editor| {
                                    editor.render_list_item(item_index, window, cx)
                                })
                            }),
                        )
                        .size_full(),
                    )
                    .child(div().absolute().size_full().bg(backdrop)),
            )
            .child(card)
            .into_any_element()
    }

    /// After ⌘O, the page the side panel grows over (its pane in place):
    /// still laid out for the whole page, covered from the right as the
    /// panel's edge moves left, its content fading under it. Below the top
    /// bar, which already shows the new page.
    fn render_left_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.prepare_pane_for_frame(window, cx);
        let (page_colour, edge_colour) = {
            let palette = theme::palette(cx);
            (palette.page, palette.stroke)
        };
        let growth = self.panel_motion.growth().unwrap_or(1.);
        let page_width = self.page_area_bounds.get().size.width;
        let uncovered_width = (page_width - self.panel_width_now()) * (1. - growth);
        div()
            .debug_selector(|| "left-page".to_string())
            .absolute()
            .top(px(theme::TOP_BAR_HEIGHT))
            .left_0()
            .bottom_0()
            .w(uncovered_width)
            .overflow_hidden()
            .occlude()
            .bg(page_colour)
            .border_r_1()
            .border_color(edge_colour)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .bottom_0()
                    .w(page_width)
                    .opacity(1. - growth)
                    .child(
                        list(
                            self.pane.block_list.clone(),
                            cx.processor(|editor, item_index, window, cx| {
                                editor.with_pane(true, |editor| {
                                    editor.render_list_item(item_index, window, cx)
                                })
                            }),
                        )
                        .size_full(),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::Workspace;
    use gpui::{Entity, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};

    /// A "Books" database with Dune and Emma, open in full page as a
    /// table, Dune open in the side panel, without motion: the tests of
    /// the panel's motion are at the end.
    fn dune_in_the_panel(
        cx: &mut TestAppContext,
    ) -> (
        Entity<Editor>,
        &mut VisualTestContext,
        DocumentId,
        DocumentId,
    ) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        let dune = workspace.add_database_row(books, "Dune").unwrap();
        workspace.add_database_row(books, "Emma").unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.update(|_, cx| cx.set_reduce_motion(true));
        click("cell-0", cx);
        (editor, cx, books, dune)
    }

    fn title(editor: &Entity<Editor>, page: DocumentId, cx: &mut VisualTestContext) -> String {
        editor.read_with(cx, |editor, _| {
            editor.workspace.info(page).unwrap().title.clone()
        })
    }

    #[gpui::test]
    fn a_row_opens_in_the_panel_and_takes_the_typing(cx: &mut TestAppContext) {
        let (editor, cx, books, dune) = dune_in_the_panel(cx);
        assert!(is_drawn("side-panel", cx));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.panel_page(), Some(dune));
            assert_eq!(editor.history.current_document(), books, "the table stays");
        });
        cx.simulate_input(" Messiah");
        assert_eq!(title(&editor, dune, cx), "Dune Messiah");
        assert_eq!(title(&editor, books, cx), "Books", "the page is untouched");
    }

    #[gpui::test]
    fn a_press_on_the_page_gives_it_the_keyboard_back(cx: &mut TestAppContext) {
        let (editor, cx, books, dune) = dune_in_the_panel(cx);
        // The table's title, above the rows.
        let page_title = cx.debug_bounds("cell-0").unwrap().origin - gpui::point(px(0.), px(80.));
        cx.simulate_click(page_title, gpui::Modifiers::none());
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert!(editor.is_panel_open(), "the panel stays open");
            assert!(!editor.panel_has_focus);
            assert_eq!(editor.pane.shown_page, books, "the page is in place");
        });
        // A press in the panel takes the keyboard again.
        let in_panel = cx.debug_bounds("side-panel").unwrap().center();
        cx.simulate_click(in_panel, gpui::Modifiers::none());
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert!(editor.panel_has_focus);
            assert_eq!(editor.pane.shown_page, dune);
        });
    }

    #[gpui::test]
    fn escape_closes_the_panel_when_nothing_else_is_open(cx: &mut TestAppContext) {
        let (editor, cx, books, _) = dune_in_the_panel(cx);
        cx.simulate_keystrokes("escape");
        assert!(!is_drawn("side-panel", cx));
        editor.read_with(cx, |editor, _| {
            assert!(!editor.is_panel_open());
            assert_eq!(editor.pane.shown_page, books);
        });
    }

    #[gpui::test]
    fn the_close_button_closes_the_panel(cx: &mut TestAppContext) {
        let (editor, cx, _, _) = dune_in_the_panel(cx);
        click("side-panel-close", cx);
        editor.read_with(cx, |editor, _| assert!(!editor.is_panel_open()));
    }

    #[gpui::test]
    fn secondary_o_opens_the_panels_page_in_full_page(cx: &mut TestAppContext) {
        let (editor, cx, books, dune) = dune_in_the_panel(cx);
        cx.simulate_keystrokes("secondary-o");
        editor.read_with(cx, |editor, _| {
            assert!(!editor.is_panel_open());
            assert_eq!(editor.history.current_document(), dune);
            assert_eq!(editor.pane.shown_page, dune);
        });
        // Back returns to the table.
        cx.simulate_keystrokes("secondary-[");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), books);
        });
    }

    #[gpui::test]
    fn opening_another_page_closes_the_panel(cx: &mut TestAppContext) {
        let (editor, cx, _, _) = dune_in_the_panel(cx);
        let other = editor.update(cx, |editor, cx| {
            let other = editor.workspace.create_page("Notes");
            editor.open_document(other, cx);
            other
        });
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert!(!editor.is_panel_open());
            assert_eq!(editor.pane.shown_page, other);
        });
    }

    #[gpui::test]
    fn undo_of_a_change_in_the_panel_stays_in_the_panel(cx: &mut TestAppContext) {
        let (editor, cx, books, dune) = dune_in_the_panel(cx);
        cx.simulate_input("!");
        // The page takes the keyboard, then undo brings back Dune's title.
        let page_title = cx.debug_bounds("cell-0").unwrap().origin - gpui::point(px(0.), px(80.));
        cx.simulate_click(page_title, gpui::Modifiers::none());
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(title(&editor, dune, cx), "Dune");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.panel_page(), Some(dune));
            assert!(editor.panel_has_focus, "the panel shows the undone change");
            assert_eq!(editor.history.current_document(), books, "no navigation");
        });
    }

    #[gpui::test]
    fn a_cell_edited_in_the_page_opens_its_menu_there_only(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        let status = workspace
            .add_property(
                books,
                "Status",
                atelier_core::PropertyType::status_with_default_options(),
            )
            .unwrap();
        let dune = workspace.add_database_row(books, "Dune").unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1600.), px(900.)));
        click("cell-0", cx);
        // Dune's status, in the table, while Dune is open in the panel.
        click("cell-1", cx);
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert!(editor.is_editing(dune, status));
            assert!(!editor.panel_has_focus);
        });
        let cell = cx.debug_bounds("cell-1").unwrap();
        let menu = cx.debug_bounds("options-menu").unwrap();
        let panel = cx.debug_bounds("side-panel").unwrap();
        assert!(menu.top() >= cell.bottom(), "{menu:?} is under {cell:?}");
        assert!(menu.left() < panel.left(), "{menu:?} is not in the panel");
    }

    #[gpui::test]
    fn a_narrow_panel_keeps_the_block_handles_inside(cx: &mut TestAppContext) {
        let (_, cx, _, _) = dune_in_the_panel(cx);
        // Half of the window is narrower than the page's column.
        cx.simulate_resize(gpui::size(px(1000.), px(800.)));
        cx.simulate_keystrokes("enter");
        cx.simulate_input("Arrakis");
        cx.run_until_parked();
        // The list clips what it draws at its edges: the handle must be
        // inside it to be seen whole.
        let blocks = cx.debug_bounds("side-panel-blocks").unwrap();
        let handle = cx.debug_bounds("drag-handle-1").unwrap();
        assert!(handle.left() > blocks.left(), "{handle:?} is in {blocks:?}");
    }

    #[gpui::test]
    fn a_panel_whose_row_was_deleted_closes(cx: &mut TestAppContext) {
        let (editor, cx, books, dune) = dune_in_the_panel(cx);
        editor.update(cx, |editor, cx| {
            editor.workspace.delete_page(dune);
            cx.notify();
        });
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert!(!editor.is_panel_open());
            assert_eq!(editor.pane.shown_page, books);
        });
    }

    // --- Motion ---------------------------------------------------------------------

    /// Dune opened in the side panel with motion on, as in the app: the
    /// panel starts sliding in.
    fn dune_sliding_in(
        cx: &mut TestAppContext,
    ) -> (
        Entity<Editor>,
        &mut VisualTestContext,
        DocumentId,
        DocumentId,
    ) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        let dune = workspace.add_database_row(books, "Dune").unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        click("cell-0", cx);
        (editor, cx, books, dune)
    }

    /// Ends the panel's motion, as the frames to come would.
    fn finish_motion(editor: &Entity<Editor>, cx: &mut VisualTestContext) {
        editor.update(cx, |editor, cx| {
            editor.panel_motion.finish();
            cx.notify();
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_panel_slides_in_from_the_page_edge(cx: &mut TestAppContext) {
        let (editor, cx, _, dune) = dune_sliding_in(cx);
        // Open at once, with the keyboard, while it slides in.
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.panel_page(), Some(dune));
            assert!(editor.panel_has_focus);
            assert!(editor.panel_motion.is_animating());
        });
        let sliding = cx.debug_bounds("side-panel").unwrap();
        finish_motion(&editor, cx);
        let in_place = cx.debug_bounds("side-panel").unwrap();
        assert!(
            sliding.left() > in_place.left(),
            "{sliding:?} comes from the right"
        );
    }

    #[gpui::test]
    fn a_closed_panel_slides_out_out_of_reach(cx: &mut TestAppContext) {
        let (editor, cx, books, _) = dune_sliding_in(cx);
        finish_motion(&editor, cx);
        cx.simulate_keystrokes("escape");
        assert!(is_drawn("side-panel", cx), "drawn while it slides out");
        editor.read_with(cx, |editor, _| {
            assert!(!editor.is_panel_open(), "closed at once");
            assert_eq!(editor.pane.shown_page, books);
        });
        // A press on it while it leaves doesn't bring it back.
        let on_panel = cx.debug_bounds("side-panel").unwrap().center();
        cx.simulate_click(on_panel, gpui::Modifiers::none());
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert!(!editor.panel_has_focus);
            assert_eq!(editor.pane.shown_page, books);
        });
        finish_motion(&editor, cx);
        assert!(!is_drawn("side-panel", cx));
        editor.read_with(cx, |editor, _| assert!(editor.parked_pane.is_none()));
    }

    #[gpui::test]
    fn secondary_o_grows_the_panel_into_the_page_with_its_caret(cx: &mut TestAppContext) {
        let (editor, cx, books, dune) = dune_sliding_in(cx);
        finish_motion(&editor, cx);
        cx.simulate_input(" Messiah");
        cx.simulate_keystrokes("secondary-o");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), dune);
            assert_eq!(
                editor.pane.shown_page, dune,
                "the panel's pane is the page's"
            );
            assert_eq!(editor.pane.caret, Caret::new(0, "Dune Messiah".len()));
            assert!(!editor.is_panel_open());
            assert!(editor.panel_motion.page_content_opacity() < 1.);
        });
        assert!(is_drawn("left-page", cx), "the table, being covered");
        // The caret still types in the page.
        cx.simulate_input("!");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.info(dune).unwrap().title, "Dune Messiah!");
        });
        finish_motion(&editor, cx);
        assert!(!is_drawn("left-page", cx));
        editor.read_with(cx, |editor, _| assert!(editor.parked_pane.is_none()));
        cx.simulate_keystrokes("secondary-[");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), books);
        });
    }

    #[gpui::test]
    fn another_row_in_the_panel_fades_its_cover_in(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        let dune = workspace.add_database_row(books, "Dune").unwrap();
        let emma = workspace.add_database_row(books, "Emma").unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        // Two covers the core accepts (a PNG header of 1000 × 1000).
        let png = |last_byte: u8| {
            let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
            png.extend_from_slice(&1000u32.to_be_bytes());
            png.extend_from_slice(&1000u32.to_be_bytes());
            png.push(last_byte);
            png
        };
        editor.update(cx, |editor, cx| {
            editor.set_cover_image(dune, png(1), cx);
            editor.set_cover_image(emma, png(2), cx);
            editor.open_row_from(None, dune, cx);
            editor.panel_motion.finish();
        });
        cx.run_until_parked();
        editor.update(cx, |editor, cx| editor.open_row_from(None, emma, cx));
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("previous-cover").is_some(),
            "Dune's cover, under Emma's"
        );
    }
}
