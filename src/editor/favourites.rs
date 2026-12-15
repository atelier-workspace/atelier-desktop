//! Favourite documents in the app (ADR 0061): the "Favourites" list of the
//! sidebar, above "Documents", and the star of the top bar.
//!
//! - The star, at the top left of the open document, marks it as a
//!   favourite or not. Filled, the document is a favourite.
//! - The "Favourites" list shows the favourites in the user's order. A
//!   click opens one (with the secondary modifier, in a new tab); a
//!   right-click opens the page menu, which can take it out of the list.
//!   Its heading folds and unfolds it, like "Documents"; with no
//!   favourite, the heading has no chevron.
//! - Any document dragged from "Documents", page blocks dragged from a page
//!   and cards dragged from a whiteboard become favourites where they are
//!   dropped on the list: they stay where they are. A favourite dragged
//!   within the list moves among the others (see `sidebar_drag`).
//!
//! The list and its order are the core's (`Workspace::favourites`): this
//! module only draws them and passes the user's actions on.

use atelier_core::DocumentId;
use gpui::{
    AnyElement, Bounds, Context, CursorStyle, MouseButton, Pixels, Point, canvas, div, prelude::*,
    px, svg,
};

use super::sidebar::sidebar_icon;
use super::sidebar_drag::SidebarRowBounds;
use super::sidebar_folds::{FoldAmount, FoldTarget};
use super::{Editor, displayed_icon, displayed_title, tooltip};
use crate::theme;

/// What the user sees for the star of the top bar.
const ADD_TO_FAVOURITES: &str = "Add to favourites";
const REMOVE_FROM_FAVOURITES: &str = "Remove from favourites";

impl Editor {
    /// Marks `document` as a favourite, at the end of the list, or takes it
    /// out of the list. Nothing happens in a read-only workspace.
    pub(super) fn toggle_favourite(&mut self, document: DocumentId, cx: &mut Context<Self>) {
        if self.workspace.is_favourite(document) {
            self.workspace.remove_from_favourites(document);
        } else if self.workspace.add_to_favourites(document) {
            self.show_favourites();
        }
        cx.notify();
    }

    /// Makes `documents` favourites, side by side in this order, before the
    /// favourite now at `index` (at the end past the last one): what a drop
    /// on the list does. Favourites already in the list move there. The
    /// documents themselves stay where they are.
    pub(super) fn add_to_favourites_at(
        &mut self,
        documents: &[DocumentId],
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let next_favourite = self.workspace.favourites().get(index).copied();
        let mut changed = false;
        for &document in documents {
            // Each one goes right before the same next favourite, so they
            // keep their order.
            let favourites = self.workspace.favourites();
            let at = next_favourite
                .and_then(|next| favourites.iter().position(|&each| each == next))
                .unwrap_or(favourites.len());
            changed |= self.workspace.add_to_favourites_at(document, at);
        }
        if changed {
            self.show_favourites();
        }
        cx.notify();
    }

    /// Unfolds the "Favourites" list, so a new favourite shows there.
    fn show_favourites(&mut self) {
        if !self.favourites_section_open {
            self.favourites_section_open = true;
            self.sidebar_folds
                .start(FoldTarget::FavouritesSection, true);
        }
    }

    /// Folds or unfolds the "Favourites" list, with the same two-beat
    /// animation as "Documents". An empty list has nothing to fold.
    pub(super) fn toggle_favourites_section(&mut self, cx: &mut Context<Self>) {
        if self.workspace.favourites().is_empty() {
            return;
        }
        self.favourites_section_open = !self.favourites_section_open;
        self.sidebar_folds
            .start(FoldTarget::FavouritesSection, self.favourites_section_open);
        cx.notify();
    }

    /// The favourites shown in the list, with how far each is shown: none
    /// while the list is folded, all of them, fading, while it folds.
    fn favourite_rows(&self) -> Vec<(DocumentId, FoldAmount)> {
        let shows_rows = self.favourites_section_open
            || self.sidebar_folds.is_moving(FoldTarget::FavouritesSection);
        if !shows_rows {
            return Vec::new();
        }
        let fold = self.sidebar_folds.amount(FoldTarget::FavouritesSection);
        self.workspace
            .favourites()
            .into_iter()
            .map(|document| (document, fold))
            .collect()
    }

    /// Where documents dropped with the mouse at `position` would land
    /// among the favourites: before the favourite at the returned index (at
    /// the end past the last one). `None` away from the list, and in a
    /// read-only workspace. Over the heading of a folded or empty list,
    /// they go at the end.
    pub(super) fn favourites_drop_at(&self, position: Point<Pixels>) -> Option<usize> {
        if self.is_read_only() {
            return None;
        }
        let section = self.favourites_section_bounds.get()?;
        if !section.contains(&position) {
            return None;
        }
        let rows = self.favourite_row_bounds.borrow();
        if rows.is_empty() {
            return Some(self.workspace.favourites().len());
        }
        let index = rows
            .iter()
            .position(|row| position.y < row.bounds.center().y)
            .unwrap_or(rows.len());
        Some(index)
    }

    // --- Drawing ------------------------------------------------------------

    /// The "Favourites" list: its heading, then its rows. It records where
    /// it is drawn, to take the documents dropped on it.
    pub(super) fn render_favourites_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.favourite_rows();
        let row_count = rows.len();
        let row_elements: Vec<AnyElement> = rows
            .into_iter()
            .enumerate()
            .map(|(index, (document, fold))| {
                self.render_favourite_row(index, row_count, document, fold, cx)
            })
            .collect();
        let section_bounds = self.favourites_section_bounds.clone();
        div()
            .id("favourites-section")
            .debug_selector(|| "favourites-section".to_string())
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(theme::SIDEBAR_HEADING_TO_ROWS_GAP))
            .child(self.render_favourites_heading(row_count, cx))
            .when(!row_elements.is_empty(), |section| {
                section.child(div().flex().flex_col().children(row_elements))
            })
            .child(
                canvas(
                    move |bounds: Bounds<Pixels>, _, _| section_bounds.set(Some(bounds)),
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .into_any_element()
    }

    /// The "Favourites" heading: a click folds or unfolds the list. With no
    /// favourite, it has no chevron and does nothing. It lights up when
    /// carried documents would land at the end of a folded or empty list.
    fn render_favourites_heading(
        &self,
        row_count: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let has_favourites = !self.workspace.favourites().is_empty();
        let chevron = if self.favourites_section_open {
            "icons/chevron-down.svg"
        } else {
            "icons/chevron-right.svg"
        };
        let takes_the_drop = row_count == 0 && self.favourites_drop_index().is_some();
        div()
            .id("favourites-heading")
            .debug_selector(|| "favourites-heading".to_string())
            .h(px(theme::SIDEBAR_HEADING_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(self.sidebar_text_inset()))
            .rounded(px(self.sidebar_row_radius(4.)))
            .text_size(px(theme::SIDEBAR_HEADING_TEXT_SIZE))
            .line_height(px(theme::SIDEBAR_HEADING_HEIGHT))
            .text_color(theme::palette(cx).text_muted)
            .when(takes_the_drop, |heading| {
                heading.bg(theme::palette(cx).drop_target())
            })
            .child("Favourites")
            .when(has_favourites, |heading| {
                heading
                    .cursor(CursorStyle::PointingHand)
                    .hover(|style| style.bg(theme::palette(cx).hover))
                    .child(sidebar_icon(
                        chevron,
                        theme::SIDEBAR_ICON_SIZE,
                        theme::palette(cx).text_muted,
                    ))
                    .on_click(cx.listener(|editor, _, _, cx| editor.toggle_favourites_section(cx)))
            })
    }

    /// One row of the "Favourites" list: the document's icon and title. A
    /// click opens it, a right-click opens the page menu, a press and a
    /// move drag it among the favourites. A line above it, or below the
    /// last one, shows where carried documents would land.
    fn render_favourite_row(
        &self,
        index: usize,
        row_count: usize,
        document: DocumentId,
        fold: FoldAmount,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let info = self.workspace.info(document);
        let title = displayed_title(info.map_or("", |info| info.title.as_str())).to_string();
        let is_open_document = !self.on_new_tab && document == self.history.current_document();
        let row_element = div()
            .id(("favourite-row", index))
            .debug_selector(move || format!("favourite-row-{index}"))
            .h(px(theme::SIDEBAR_ROW_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .pl(px(self.sidebar_text_inset()))
            .pr(px(4.))
            .font_weight(theme::UI_MEDIUM_WEIGHT)
            .rounded(px(self.sidebar_row_radius(theme::HOVER_ROW_RADIUS)))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .when(is_open_document, |row| {
                row.bg(theme::palette(cx).selected_row)
            })
            .when(self.is_dragged_in_sidebar(document), |row| row.opacity(0.4))
            .child(
                div()
                    .size(px(18.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(displayed_icon(info)),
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
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |editor, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&editor.focus_handle, cx);
                    editor.open_page_menu(document, event.position, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |editor, event, _, cx| {
                    editor.start_favourite_drag(document, event, cx);
                }),
            )
            .on_click(cx.listener(move |editor, _, window, cx| {
                // The end of a drag isn't a click.
                if editor.press_became_sidebar_drag() {
                    return;
                }
                window.focus(&editor.focus_handle, cx);
                let in_new_tab = window.modifiers().secondary(cx);
                editor.follow_link(document, in_new_tab, cx);
            }));

        let drop_index = self.favourites_drop_index();
        let line_above = drop_index == Some(index);
        let line_below = index + 1 == row_count && drop_index == Some(row_count);
        let row_bounds = self.favourite_row_bounds.clone();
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
                                page: document,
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
            .when(line_above || line_below, |slot| {
                let line = div()
                    .absolute()
                    .left(px(self.sidebar_text_inset()))
                    .right_0()
                    .h(px(theme::SIDEBAR_DROP_LINE))
                    .rounded(px(1.))
                    .bg(theme::palette(cx).accent);
                slot.child(if line_above {
                    line.top_0()
                } else {
                    line.bottom_0()
                })
            })
            .into_any_element()
    }

    /// The star at the top left of the open document: filled when it is a
    /// favourite. A click adds it to the favourites or takes it out. A
    /// read-only workspace shows a filled star only, which does nothing.
    pub(super) fn render_favourite_star(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.on_new_tab {
            return None;
        }
        let document = self.history.current_document();
        self.workspace.info(document)?;
        let is_favourite = self.workspace.is_favourite(document);
        let read_only = self.is_read_only();
        if read_only && !is_favourite {
            return None;
        }
        let palette = theme::palette(cx);
        let (icon, colour, tooltip_text) = if is_favourite {
            (
                "icons/star-filled.svg",
                palette.text,
                REMOVE_FROM_FAVOURITES,
            )
        } else {
            ("icons/star.svg", palette.text_muted, ADD_TO_FAVOURITES)
        };
        let star = div()
            .id("favourite-star")
            .debug_selector(|| "favourite-star".to_string())
            .size(px(28.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            // The bar behind moves the window.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(svg().path(icon).size(px(16.)).text_color(colour))
            .when(!read_only, |star| {
                star.tooltip(tooltip::plain(tooltip_text))
                    .cursor(CursorStyle::PointingHand)
                    .hover(|style| style.bg(theme::palette(cx).hover))
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        editor.toggle_favourite(document, cx);
                    }))
            });
        Some(star.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use atelier_core::{Caret, Workspace};
    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point};

    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};

    /// How many frames of 16 ms the tests let a fold play: longer than
    /// any fold.
    const FOLD_PLAYED_FRAMES: u64 = 60;

    /// Pages "Home", "Notes" and "Ideas", opened on "Home".
    fn three_pages(
        cx: &mut TestAppContext,
    ) -> (Entity<Editor>, &mut VisualTestContext, [DocumentId; 3]) {
        let mut workspace = Workspace::new();
        let home = workspace.create_page("Home");
        let notes = workspace.create_page("Notes");
        let ideas = workspace.create_page("Ideas");
        let (editor, cx) = open_editor_on(cx, workspace, home, Caret::new(0, 0));
        (editor, cx, [home, notes, ideas])
    }

    fn favourites(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<DocumentId> {
        editor.read_with(cx, |editor, _| editor.workspace.favourites())
    }

    /// Plays every fold to its end, one frame after the other.
    fn settle_folds(editor: &Entity<Editor>, cx: &mut VisualTestContext) {
        editor.update(cx, |editor, cx| {
            let start = Instant::now();
            for frame in 0..=FOLD_PLAYED_FRAMES {
                editor
                    .sidebar_folds
                    .advance(start + Duration::from_millis(16 * frame));
            }
            cx.notify();
        });
        cx.run_until_parked();
    }

    fn center_of_favourite(
        editor: &Entity<Editor>,
        document: DocumentId,
        cx: &mut VisualTestContext,
    ) -> Point<Pixels> {
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            editor
                .favourite_row_bounds
                .borrow()
                .iter()
                .find(|row| row.page == document)
                .expect("the favourite is drawn")
                .bounds
                .center()
        })
    }

    fn center_of_tree_row(
        editor: &Entity<Editor>,
        document: DocumentId,
        cx: &mut VisualTestContext,
    ) -> Point<Pixels> {
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            editor
                .sidebar_row_bounds
                .borrow()
                .iter()
                .find(|row| row.page == document)
                .expect("the row is drawn")
                .bounds
                .center()
        })
    }

    fn drag(from: Point<Pixels>, to: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_star_marks_the_open_document_as_a_favourite_and_back(cx: &mut TestAppContext) {
        let (editor, cx, [home, ..]) = three_pages(cx);
        assert!(favourites(&editor, cx).is_empty());
        assert!(!is_drawn("favourite-row-0", cx));

        click("favourite-star", cx);
        assert_eq!(favourites(&editor, cx), vec![home]);
        settle_folds(&editor, cx);
        assert!(is_drawn("favourite-row-0", cx), "listed in the sidebar");

        click("favourite-star", cx);
        assert!(favourites(&editor, cx).is_empty());
    }

    #[gpui::test]
    fn the_heading_has_a_chevron_only_with_favourites(cx: &mut TestAppContext) {
        let (editor, cx, [home, ..]) = three_pages(cx);
        // Empty: a click on the heading folds nothing.
        click("favourites-heading", cx);
        editor.read_with(cx, |editor, _| assert!(editor.favourites_section_open));

        editor.update(cx, |editor, cx| editor.toggle_favourite(home, cx));
        click("favourites-heading", cx);
        settle_folds(&editor, cx);
        editor.read_with(cx, |editor, _| {
            assert!(!editor.favourites_section_open);
            assert!(editor.favourite_rows().is_empty(), "folded");
        });
    }

    #[gpui::test]
    fn a_click_on_a_favourite_opens_it(cx: &mut TestAppContext) {
        let (editor, cx, [_, notes, _]) = three_pages(cx);
        editor.update(cx, |editor, cx| editor.toggle_favourite(notes, cx));
        settle_folds(&editor, cx);
        click("favourite-row-0", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), notes);
        });
    }

    #[gpui::test]
    fn a_document_dragged_from_the_tree_becomes_a_favourite_and_stays(cx: &mut TestAppContext) {
        let (editor, cx, [home, notes, ideas]) = three_pages(cx);
        // Onto the empty list's heading: at the end.
        let heading = cx
            .debug_bounds("favourites-heading")
            .expect("the heading is drawn")
            .center();
        drag(center_of_tree_row(&editor, ideas, cx), heading, cx);
        assert_eq!(favourites(&editor, cx), vec![ideas]);
        settle_folds(&editor, cx);

        // Onto the top half of "Ideas": before it.
        let ideas_row = center_of_favourite(&editor, ideas, cx);
        let above_ideas = point(ideas_row.x, ideas_row.y - px(4.));
        drag(center_of_tree_row(&editor, notes, cx), above_ideas, cx);
        assert_eq!(favourites(&editor, cx), vec![notes, ideas]);

        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.workspace.root_documents(),
                [home, notes, ideas],
                "the tree didn't change"
            );
        });
    }

    #[gpui::test]
    fn a_favourite_dragged_in_the_list_moves_among_the_others(cx: &mut TestAppContext) {
        let (editor, cx, [home, notes, ideas]) = three_pages(cx);
        editor.update(cx, |editor, cx| {
            for document in [home, notes, ideas] {
                editor.toggle_favourite(document, cx);
            }
        });
        settle_folds(&editor, cx);
        let under_ideas = {
            let ideas_row = center_of_favourite(&editor, ideas, cx);
            point(ideas_row.x, ideas_row.y + px(8.))
        };
        drag(center_of_favourite(&editor, home, cx), under_ideas, cx);
        assert_eq!(favourites(&editor, cx), vec![notes, ideas, home]);
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.history.current_document(),
                home,
                "a drag isn't a click"
            );
        });
    }

    #[gpui::test]
    fn a_favourite_dropped_on_the_tree_stays_where_it_is(cx: &mut TestAppContext) {
        let (editor, cx, [home, notes, ideas]) = three_pages(cx);
        editor.update(cx, |editor, cx| editor.toggle_favourite(ideas, cx));
        settle_folds(&editor, cx);
        drag(
            center_of_favourite(&editor, ideas, cx),
            center_of_tree_row(&editor, home, cx),
            cx,
        );
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.root_documents(), [home, notes, ideas]);
            assert_eq!(editor.workspace.favourites(), vec![ideas]);
        });
    }

    #[gpui::test]
    fn a_favourite_in_the_bin_leaves_the_list_until_restored(cx: &mut TestAppContext) {
        let (editor, cx, [_, notes, _]) = three_pages(cx);
        editor.update(cx, |editor, cx| editor.toggle_favourite(notes, cx));
        settle_folds(&editor, cx);
        assert!(is_drawn("favourite-row-0", cx));
        editor.update(cx, |editor, cx| editor.move_page_to_trash(notes, cx));
        cx.run_until_parked();
        assert!(!is_drawn("favourite-row-0", cx));
        editor.update(cx, |editor, _| {
            editor.workspace.restore(notes);
        });
        editor.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert!(is_drawn("favourite-row-0", cx), "back at its place");
    }

    #[gpui::test]
    fn the_page_menu_adds_and_removes_a_favourite(cx: &mut TestAppContext) {
        let (editor, cx, [_, notes, _]) = three_pages(cx);
        editor.update(cx, |editor, cx| {
            editor.open_page_menu(notes, point(px(100.), px(100.)), cx);
        });
        click("page-menu-favourite", cx);
        assert_eq!(favourites(&editor, cx), vec![notes]);
        editor.update(cx, |editor, cx| {
            editor.open_page_menu(notes, point(px(100.), px(100.)), cx);
        });
        click("page-menu-favourite", cx);
        assert!(favourites(&editor, cx).is_empty());
    }

    #[gpui::test]
    fn a_read_only_workspace_shows_no_empty_star(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let home = workspace.create_page("Home");
        let notes = workspace.create_page("Notes");
        workspace.add_to_favourites(notes);
        let workspace = workspace.into_read_only().unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, home, Caret::new(0, 0));
        assert!(!is_drawn("favourite-star", cx), "not a favourite");
        editor.update(cx, |editor, cx| editor.open_document(notes, cx));
        cx.run_until_parked();
        assert!(is_drawn("favourite-star", cx), "filled, for the favourite");
        click("favourite-star", cx);
        assert_eq!(favourites(&editor, cx), vec![notes], "unchanged");
    }
}
