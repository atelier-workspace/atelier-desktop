//! A database's board view (ADR 0008): cards in columns, one per option of
//! the select or status property the board groups by, after a column for
//! the rows without a value. The core makes the columns
//! (`Workspace::board_columns`); this module draws them.
//!
//! Each column sits on its option's colour, much lighter than the pill
//! (a grey for the rows without a value), and shows its option's pill (or
//! "No Status"), how many cards it
//! holds, its cards (the same as a gallery's, see `gallery`), then "+ New
//! page", which adds a page already in that column and opens it. A board
//! grouping by nothing says so, with a button to the view menu's "Group
//! by" page.
//!
//! A card is dragged to another column, or another place, by its body (see
//! `card_drag`); a press without a drag opens its page in the side panel.
//!
//! A board is drawn in one item of the page's list. It scrolls sideways
//! when its columns are wider than the window, like a table. So that a big
//! database stays quick to draw, each column shows its first
//! [`BOARD_CARDS_PER_LOAD`] cards, then "Load more" adds as many again.

use atelier_core::{
    BoardColumn, CalendarDate, DocumentId, EditKind, OptionColor, Property, PropertyType,
    SelectOptionId, ViewLayout, ViewsOwner,
};
use gpui::{
    AnyElement, Context, CursorStyle, MouseButton, MouseDownEvent, Pixels, canvas, div, prelude::*,
    px,
};

use super::Editor;
use super::card_drag::card_drop_line;
use super::gallery::{CardRole, hidden_cards_gap, load_more_button, new_page_card};
use super::table::{find_option, option_pill};
use crate::theme;

/// The width of a board column.
const COLUMN_WIDTH: f32 = 260.;
/// The space between two columns.
const COLUMN_GAP: f32 = 12.;
/// The space between a column's coloured background and its cards.
const COLUMN_PADDING: f32 = 8.;
/// Rounding of a column's coloured background.
const COLUMN_RADIUS: f32 = 12.;

/// Cards a board's column shows at first, and adds at each "Load more".
pub(super) const BOARD_CARDS_PER_LOAD: usize = 25;

impl Editor {
    /// Whether a database's shown view is a board.
    pub(super) fn shows_board(&self, owner: ViewsOwner) -> bool {
        let database_id = owner.database();
        self.workspace
            .database(database_id)
            .is_some_and(|database| {
                matches!(
                    self.shown_view(owner, database).layout,
                    ViewLayout::Board { .. }
                )
            })
    }

    /// The columns of a database's shown board; while a filter's text is
    /// being typed for it, as that text filters them. `None` when it isn't a
    /// board, or groups by nothing.
    /// Kept until the workspace, the view or the day changes (see
    /// `view_cache`).
    pub(super) fn shown_board_columns(&self, owner: ViewsOwner) -> Option<Vec<BoardColumn>> {
        let database_id = owner.database();
        let today = CalendarDate::today();
        let database = self.workspace.database(database_id)?;
        let view = self
            .filter_draft_view(owner)
            .unwrap_or_else(|| self.shown_view(owner, database).clone());
        self.board_columns_cache.get_or_compute(
            owner,
            self.workspace.revision(),
            today,
            &view,
            || {
                self.view_work
                    .measure(|| self.workspace.board_columns(database_id, &view, today))
            },
        )
    }

    /// A fingerprint of a board's shape: how many cards each column has,
    /// and how many it shows. It changes when a card comes, goes or changes
    /// column, and at each "Load more".
    pub(super) fn board_fingerprint(&self, owner: ViewsOwner) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for column in self.shown_board_columns(owner).unwrap_or_default() {
            column.rows.len().hash(&mut hasher);
            self.board_column_limit(owner, column.option)
                .hash(&mut hasher);
        }
        hasher.finish()
    }

    /// How many cards a board's column shows at first, and adds at each
    /// "Load more": [`BOARD_CARDS_PER_LOAD`] in full page, the view's
    /// "Rows shown" in a view block.
    fn board_cards_per_load(&self, owner: ViewsOwner) -> usize {
        match owner {
            ViewsOwner::Database(_) | ViewsOwner::Element { .. } => BOARD_CARDS_PER_LOAD,
            ViewsOwner::Block { .. } => self.view_block_rows_per_load(owner),
        }
    }

    /// The colour of a board column's background: its option's colour,
    /// or `None` (the plain background of the rows without a value) when
    /// the view's "Colour columns" is off.
    pub(super) fn board_column_colour(
        &self,
        owner: ViewsOwner,
        option_colour: Option<OptionColor>,
    ) -> Option<OptionColor> {
        let colours_columns = self
            .workspace
            .database(owner.database())
            .is_none_or(|database| self.shown_view(owner, database).colours_board_columns);
        option_colour.filter(|_| colours_columns)
    }

    /// How many cards a board's column shows, before its "Load more".
    fn board_column_limit(&self, owner: ViewsOwner, option: Option<SelectOptionId>) -> usize {
        self.pane
            .board_card_limits
            .get(&(owner, option))
            .copied()
            .unwrap_or_else(|| self.board_cards_per_load(owner))
    }

    /// "Load more" under a board's column: it shows
    /// [`Editor::board_cards_per_load`] more cards. Kept until the window
    /// closes, or in a view block until its "Rows shown" changes.
    fn load_more_cards(
        &mut self,
        owner: ViewsOwner,
        option: Option<SelectOptionId>,
        cx: &mut Context<Self>,
    ) {
        let limit = self.board_column_limit(owner, option);
        self.pane
            .board_card_limits
            .insert((owner, option), limit + self.board_cards_per_load(owner));
        cx.notify();
    }

    /// How wide a board's columns are, side by side.
    pub(super) fn board_width(&self, owner: ViewsOwner) -> Pixels {
        let column_count = self
            .shown_board_columns(owner)
            .map_or(0, |columns| columns.len());
        px(column_count as f32 * (COLUMN_WIDTH + COLUMN_GAP))
    }

    /// "+ New page" at the bottom of a column: adds a page already in the
    /// column (and with the values the view's filters ask for), and opens
    /// it. One undo step.
    fn add_card(
        &mut self,
        owner: ViewsOwner,
        option: Option<SelectOptionId>,
        cx: &mut Context<Self>,
    ) {
        let database_id = owner.database();
        let Some(group_by) = self.workspace.database(database_id).and_then(|database| {
            match self.shown_view(owner, database).layout {
                ViewLayout::Board { group_by } => group_by,
                _ => None,
            }
        }) else {
            return;
        };
        let Some(kind) = self
            .workspace
            .database(database_id)
            .and_then(|database| database.source().property(group_by))
            .map(|property| property.kind.clone())
        else {
            return;
        };
        self.close_fields(cx);
        self.start_undo_step(EditKind::Other);
        let Ok(row) = self.workspace.add_database_row(database_id, "") else {
            return;
        };
        self.give_new_row_its_filter_values(owner, row);
        self.keep_new_row_in_view_block(owner, row);
        let result = match option.and_then(|option| kind.option_value(option)) {
            Some(value) => self.workspace.set_property_value(row, group_by, value),
            None => self.workspace.clear_property_value(row, group_by),
        };
        if let Err(error) = result {
            self.show_notice(error.to_string());
        }
        self.open_row_from(Some(owner), row, cx);
    }

    /// A database's board: its columns side by side, each showing its
    /// first cards, then "Load more". When it groups by nothing, a line
    /// saying so instead.
    pub(super) fn render_board(&self, owner: ViewsOwner, cx: &mut Context<Self>) -> AnyElement {
        let database_id = owner.database();
        let Some(database) = self.workspace.database(database_id) else {
            return div().into_any_element();
        };
        let view = self.shown_view(owner, database);
        let group_by = match view.layout {
            ViewLayout::Board { group_by } => {
                group_by.and_then(|id| database.source().property(id))
            }
            _ => None,
        };
        let (Some(group_by), Some(columns)) = (group_by, self.shown_board_columns(owner)) else {
            return self.render_board_without_group(owner, cx);
        };
        let shown_properties: Vec<&Property> = database.source().shown_properties(view).collect();
        let drop_target = self.card_drop_target(owner);
        let kept_rows = self.kept_new_rows(owner);
        let column_elements: Vec<AnyElement> = columns
            .iter()
            .enumerate()
            .map(|(column_index, column)| {
                let option = column.option;
                let option_color = self.board_column_colour(
                    owner,
                    option
                        .and_then(|id| find_option(&group_by.kind, id))
                        .map(|(_, color)| color),
                );
                let header = match option.and_then(|id| find_option(&group_by.kind, id)) {
                    Some((name, color)) => {
                        let is_status = matches!(group_by.kind, PropertyType::Status { .. });
                        option_pill(name, color, is_status, cx)
                    }
                    None => div()
                        .text_color(theme::palette(cx).text_muted)
                        .child(format!("No {}", group_by.name))
                        .into_any_element(),
                };
                // The cards, with the line showing where a dragged card
                // would land above one of them.
                // The first cards up to the column's limit; then, after
                // "…" when cards are hidden in between, those just added
                // in a view block.
                let (listed_rows, kept_in_column): (Vec<DocumentId>, Vec<DocumentId>) =
                    column.rows.iter().partition(|row| !kept_rows.contains(row));
                let column_limit = self.board_column_limit(owner, option);
                let shown_count = listed_rows.len().min(column_limit);
                let loads_more = shown_count < listed_rows.len();
                let shows_gap = loads_more && !kept_in_column.is_empty();
                let drawn_rows = listed_rows[..shown_count]
                    .iter()
                    .chain(&kept_in_column)
                    .copied();
                let mut cards: Vec<AnyElement> = Vec::new();
                for (card_index, row) in drawn_rows.enumerate() {
                    if shows_gap && card_index == shown_count {
                        cards.push(
                            hidden_cards_gap(cx)
                                .debug_selector(move || format!("board-gap-{column_index}"))
                                .into_any_element(),
                        );
                    }
                    let lands_above = drop_target.is_some_and(|target| {
                        target.column == column_index && target.before == Some(row)
                    });
                    if lands_above {
                        cards.push(card_drop_line(cx));
                    }
                    let card_number = column_index * 10_000 + card_index;
                    let board_bounds = self.pane.board_bounds.clone();
                    cards.push(
                        self.render_row_card(
                            owner,
                            &shown_properties,
                            row,
                            ("board-card", card_number),
                            CardRole::Board,
                            cx,
                        )
                        .debug_selector(move || format!("board-card-{column_index}-{card_index}"))
                        .w_full()
                        .relative()
                        .when(self.is_card_dragged(row), |card| card.opacity(0.4))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |editor, event: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                window.focus(&editor.focus_handle, cx);
                                editor.start_card_drag(owner, row, event, cx);
                            }),
                        )
                        .child(
                            canvas(
                                move |bounds, _, _| {
                                    board_bounds.borrow_mut().record_card(
                                        owner,
                                        column_index,
                                        row,
                                        bounds,
                                    );
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .size_full(),
                        )
                        .into_any_element(),
                    );
                }
                let lands_at_end = drop_target
                    .is_some_and(|target| target.column == column_index && target.before.is_none());
                if lands_at_end {
                    cards.push(card_drop_line(cx));
                }
                if loads_more {
                    let hidden_count = listed_rows.len() - shown_count;
                    cards.push(
                        load_more_button(
                            ("board-load-more", column_index),
                            hidden_count.min(self.board_cards_per_load(owner)),
                            cx,
                        )
                        .debug_selector(move || format!("board-load-more-{column_index}"))
                        .w_full()
                        .on_click(cx.listener(move |editor, _, _, cx| {
                            editor.load_more_cards(owner, option, cx);
                        }))
                        .into_any_element(),
                    );
                }
                let column_bounds = self.pane.board_bounds.clone();
                let new_card = new_page_card(("board-new-card", column_index), cx)
                    .debug_selector(move || format!("board-new-card-{column_index}"))
                    .w_full()
                    .on_click(cx.listener(move |editor, _, window, cx| {
                        window.focus(&editor.focus_handle, cx);
                        editor.add_card(owner, option, cx);
                    }));
                div()
                    .debug_selector(move || format!("board-column-{column_index}"))
                    .w(px(COLUMN_WIDTH))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    // Each group on its option's colour (a grey for the
                    // rows without a value).
                    .p(px(COLUMN_PADDING))
                    .rounded(px(COLUMN_RADIUS))
                    .bg(theme::palette(cx).option_group_background(option_color))
                    .child(
                        div()
                            .h(px(28.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(14.))
                            .child(header)
                            .child(
                                div()
                                    .text_color(theme::palette(cx).text_muted)
                                    .child(column.rows.len().to_string()),
                            ),
                    )
                    .children(cards)
                    .when(!self.is_read_only(), |column| column.child(new_card))
                    .relative()
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                column_bounds.borrow_mut().record_column(
                                    owner,
                                    column_index,
                                    option,
                                    bounds,
                                );
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .debug_selector(move || format!("board-{database_id:?}"))
            .pt(px(12.))
            .pb(px(16.))
            .flex()
            .flex_row()
            .items_start()
            .gap(px(COLUMN_GAP))
            .children(column_elements)
            .into_any_element()
    }

    /// A board grouping by nothing: what to do, with a button opening the
    /// view menu's "Group by" page.
    fn render_board_without_group(&self, owner: ViewsOwner, cx: &mut Context<Self>) -> AnyElement {
        let database_id = owner.database();
        let has_groupable = self
            .workspace
            .database(database_id)
            .is_some_and(|database| {
                database
                    .source()
                    .properties()
                    .iter()
                    .any(|property| atelier_core::can_group_by(&property.kind))
            });
        let message = if has_groupable {
            "Choose the Select or Status property whose options make the columns."
        } else {
            "A board needs a Select or Status property: its options make the columns."
        };
        div()
            .debug_selector(|| "board-without-group".to_string())
            .py(px(24.))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(12.))
            .text_size(px(14.))
            .text_color(theme::palette(cx).text_muted)
            .child(message)
            .when(has_groupable, |line| {
                line.child(
                    div()
                        .id("board-choose-group")
                        .debug_selector(|| "board-choose-group".to_string())
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(theme::palette(cx).stroke)
                        .text_color(theme::palette(cx).text)
                        .cursor(CursorStyle::PointingHand)
                        .hover(|style| style.bg(theme::palette(cx).hover))
                        .child("Group by…")
                        .on_click(cx.listener(move |editor, _, window, cx| {
                            window.focus(&editor.focus_handle, cx);
                            editor.open_view_group_by_menu(owner, cx);
                        })),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, PropertyId, PropertyValue, Workspace};
    use gpui::TestAppContext;

    use super::*;
    use crate::editor::icon_picker::IconTarget;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};
    use atelier_core::DocumentId;

    /// A "Tasks" database with a status and rows Write (not started) and
    /// Ship (done), its first view a board when `as_board`.
    fn tasks(as_board: bool) -> (Workspace, DocumentId, PropertyId) {
        let mut workspace = Workspace::new();
        let tasks = workspace.create_database("Tasks");
        let status = workspace
            .add_property(tasks, "Status", PropertyType::status_with_default_options())
            .unwrap();
        let options = workspace
            .database(tasks)
            .unwrap()
            .source()
            .property(status)
            .unwrap()
            .kind
            .option_ids();
        for (title, option) in [("Write", options[0]), ("Ship", options[2])] {
            let row = workspace.add_database_row(tasks, title).unwrap();
            workspace
                .set_property_value(row, status, PropertyValue::Status(option))
                .unwrap();
        }
        if as_board {
            let view = workspace.database(tasks).unwrap().views()[0].id;
            workspace
                .edit_views(ViewsOwner::Database(tasks), |views| {
                    views.set_view_layout(view, ViewLayout::Board { group_by: None })
                })
                .unwrap();
        }
        (workspace, tasks, status)
    }

    #[gpui::test]
    fn a_long_column_shows_its_first_cards_then_load_more(cx: &mut TestAppContext) {
        let (mut workspace, tasks, status) = tasks(true);
        let not_started = workspace
            .database(tasks)
            .unwrap()
            .source()
            .property(status)
            .unwrap()
            .kind
            .option_ids()[0];
        for number in 0..BOARD_CARDS_PER_LOAD + 5 {
            let row = workspace
                .add_database_row(tasks, format!("Task {number}"))
                .unwrap();
            workspace
                .set_property_value(row, status, PropertyValue::Status(not_started))
                .unwrap();
        }
        let (_, cx) = open_editor_on(cx, workspace, tasks, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1600.), px(20000.)));
        // Column 1 is "Not started": Write, then the new tasks.
        let last_shown = BOARD_CARDS_PER_LOAD - 1;
        assert!(is_drawn(format!("board-card-1-{last_shown}").leak(), cx));
        assert!(!is_drawn(
            format!("board-card-1-{BOARD_CARDS_PER_LOAD}").leak(),
            cx
        ));
        click("board-load-more-1", cx);
        let last_card = BOARD_CARDS_PER_LOAD + 5;
        assert!(is_drawn(format!("board-card-1-{last_card}").leak(), cx));
        assert!(!is_drawn("board-load-more-1", cx), "every card is shown");
    }

    #[gpui::test]
    fn cards_sit_inside_their_coloured_column(cx: &mut TestAppContext) {
        let (workspace, tasks, _) = tasks(true);
        let (_, cx) = open_editor_on(cx, workspace, tasks, Caret::new(0, 0));
        cx.run_until_parked();
        let column = cx.debug_bounds("board-column-1").unwrap();
        let card = cx.debug_bounds("board-card-1-0").unwrap();
        assert_eq!(card.left() - column.left(), px(COLUMN_PADDING));
        assert_eq!(column.right() - card.right(), px(COLUMN_PADDING));
    }

    #[gpui::test]
    fn a_click_on_a_cards_icon_neither_opens_nor_drags_it(cx: &mut TestAppContext) {
        let (workspace, tasks, _) = tasks(true);
        let write = workspace.database(tasks).unwrap().source().rows()[0];
        let (editor, cx) = open_editor_on(cx, workspace, tasks, Caret::new(0, 0));
        click(format!("card-icon-{write:?}").leak(), cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.history.current_document(),
                tasks,
                "still on the board"
            );
            assert!(!editor.is_card_dragged(write));
            let picker = editor.icon_picker.as_ref().expect("the picker opens");
            assert_eq!(picker.target, IconTarget::Page(write));
        });
    }

    #[gpui::test]
    fn a_click_on_a_cards_status_opens_its_options_without_opening_the_page(
        cx: &mut TestAppContext,
    ) {
        let (workspace, tasks, status) = tasks(true);
        let write = workspace.database(tasks).unwrap().source().rows()[0];
        let (editor, cx) = open_editor_on(cx, workspace, tasks, Caret::new(0, 0));
        // The status is the second shown property, after the title.
        click(format!("card-value-{write:?}-1").leak(), cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.history.current_document(),
                tasks,
                "still on the board"
            );
            assert!(!editor.is_card_dragged(write));
            assert!(editor.is_editing(write, status), "its options are open");
        });
    }

    #[gpui::test]
    fn a_click_beside_a_cards_values_still_opens_its_page(cx: &mut TestAppContext) {
        let (workspace, tasks, _) = tasks(true);
        let write = workspace.database(tasks).unwrap().source().rows()[0];
        let (editor, cx) = open_editor_on(cx, workspace, tasks, Caret::new(0, 0));
        let card = cx.debug_bounds("board-card-1-0").unwrap();
        let beside = card.bottom_right() - gpui::point(px(6.), px(6.));
        cx.simulate_click(beside, gpui::Modifiers::none());
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.panel_page(), Some(write));
        });
    }

    #[gpui::test]
    fn a_dragged_card_stays_lifted(cx: &mut TestAppContext) {
        let (workspace, tasks, _) = tasks(true);
        let write = workspace.database(tasks).unwrap().source().rows()[0];
        let (editor, cx) = open_editor_on(cx, workspace, tasks, Caret::new(0, 0));
        cx.run_until_parked();
        let start = cx.debug_bounds("board-card-1-0").unwrap().center();
        cx.simulate_mouse_down(start, gpui::MouseButton::Left, gpui::Modifiers::none());
        cx.simulate_mouse_move(
            gpui::point(start.x + px(40.), start.y + px(40.)),
            gpui::MouseButton::Left,
            gpui::Modifiers::none(),
        );
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.card_lift((ViewsOwner::Database(tasks), write)), 1.);
        });
        cx.simulate_keystrokes("escape");
    }

    #[gpui::test]
    fn layout_type_shows_a_board_with_a_column_per_status(cx: &mut TestAppContext) {
        let (workspace, tasks, _) = tasks(false);
        let (_, cx) = open_editor_on(cx, workspace, tasks, Caret::new(0, 0));
        click("view-settings", cx);
        click("view-layout-type", cx);
        click("view-layout-board", cx);
        cx.simulate_keystrokes("escape");
        // "No Status", Not started, In progress, Done.
        assert!(is_drawn("board-column-3", cx));
        assert!(!is_drawn("board-column-4", cx));
        assert!(is_drawn("board-card-1-0", cx), "Write is not started");
        assert!(is_drawn("board-card-3-0", cx), "Ship is done");
        assert!(!is_drawn("board-card-0-0", cx), "no card without a status");
    }

    #[gpui::test]
    fn a_column_new_page_is_already_in_that_column(cx: &mut TestAppContext) {
        let (workspace, tasks, status) = tasks(true);
        let (editor, cx) = open_editor_on(cx, workspace, tasks, Caret::new(0, 0));
        click("board-new-card-2", cx);
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(tasks).unwrap();
            let new_row = *database.source().rows().last().unwrap();
            assert_eq!(editor.panel_page(), Some(new_row));
            let in_progress = database
                .source()
                .property(status)
                .unwrap()
                .kind
                .option_ids()[1];
            let values = editor.workspace.property_values(new_row).unwrap();
            assert_eq!(
                database.source().visible_value(values, status),
                Some(&PropertyValue::Status(in_progress))
            );
        });
    }

    #[gpui::test]
    fn group_by_makes_columns_from_another_property(cx: &mut TestAppContext) {
        let (mut workspace, tasks, _) = tasks(true);
        let kind = workspace
            .add_property(
                tasks,
                "Kind",
                PropertyType::Select {
                    options: Vec::new(),
                },
            )
            .unwrap();
        workspace
            .add_option(tasks, kind, "Bug", atelier_core::OptionColor::Red)
            .unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, tasks, Caret::new(0, 0));
        click("view-settings", cx);
        click("view-group-by", cx);
        click("view-group-by-2", cx);
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(tasks).unwrap();
            assert_eq!(
                database.views()[0].layout,
                ViewLayout::Board {
                    group_by: Some(kind)
                }
            );
        });
        cx.simulate_keystrokes("escape");
        // "No Kind" and Bug.
        assert!(is_drawn("board-column-1", cx));
        assert!(!is_drawn("board-column-2", cx));
        assert!(is_drawn("board-card-0-1", cx), "both tasks have no kind");
    }

    #[gpui::test]
    fn a_board_without_a_status_or_select_says_what_it_needs(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_database("Notes");
        let view = workspace.database(notes).unwrap().views()[0].id;
        workspace
            .edit_views(ViewsOwner::Database(notes), |views| {
                views.set_view_layout(view, ViewLayout::Board { group_by: None })
            })
            .unwrap();
        let (_, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        assert!(is_drawn("board-without-group", cx));
        assert!(!is_drawn("board-choose-group", cx));
    }

    #[gpui::test]
    fn a_board_shows_inside_a_page(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (tasks, block) = workspace
            .create_database_view(
                notes,
                1,
                atelier_core::ViewSource::New {
                    title: "Tasks".into(),
                },
            )
            .unwrap();
        // The block shows its own views (ADR 0023).
        let owner = ViewsOwner::Block {
            page: notes,
            block,
            database: tasks,
        };
        workspace
            .add_property(tasks, "Status", PropertyType::status_with_default_options())
            .unwrap();
        workspace.add_database_row(tasks, "Write").unwrap();
        let view = workspace.views(owner).unwrap()[0].id;
        workspace
            .edit_views(owner, |views| {
                views.set_view_layout(view, ViewLayout::Board { group_by: None })
            })
            .unwrap();
        let (_, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        assert!(is_drawn("inline-database-1", cx));
        assert!(is_drawn("board-card-0-0", cx), "Write has no status");
    }

    #[gpui::test]
    fn a_board_view_block_shows_its_rows_shown_in_each_column(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (tasks, block) = workspace
            .create_database_view(
                notes,
                1,
                atelier_core::ViewSource::New {
                    title: "Tasks".into(),
                },
            )
            .unwrap();
        let owner = ViewsOwner::Block {
            page: notes,
            block,
            database: tasks,
        };
        workspace
            .add_property(tasks, "Status", PropertyType::status_with_default_options())
            .unwrap();
        for number in 0..30 {
            workspace
                .add_database_row(tasks, format!("Task {number}"))
                .unwrap();
        }
        let view = workspace.views(owner).unwrap()[0].id;
        workspace
            .edit_views(owner, |views| {
                views.set_view_layout(view, ViewLayout::Board { group_by: None })?;
                views.set_row_limit(view, atelier_core::RowLimit::Ten)
            })
            .unwrap();
        let (_, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(8000.)));
        // Every task has no status: they are all in the first column.
        assert!(is_drawn("board-card-0-9", cx));
        assert!(!is_drawn("board-card-0-10", cx));
        click("board-load-more-0", cx);
        assert!(is_drawn("board-card-0-19", cx));
        assert!(
            !is_drawn("board-card-0-20", cx),
            "10 more, as the view says"
        );
    }

    #[gpui::test]
    fn a_card_added_in_a_board_view_block_shows_after_a_gap(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (tasks, block) = workspace
            .create_database_view(
                notes,
                1,
                atelier_core::ViewSource::New {
                    title: "Tasks".into(),
                },
            )
            .unwrap();
        let owner = ViewsOwner::Block {
            page: notes,
            block,
            database: tasks,
        };
        workspace
            .add_property(tasks, "Status", PropertyType::status_with_default_options())
            .unwrap();
        for number in 0..30 {
            workspace
                .add_database_row(tasks, format!("Task {number}"))
                .unwrap();
        }
        let view = workspace.views(owner).unwrap()[0].id;
        workspace
            .edit_views(owner, |views| {
                views.set_view_layout(view, ViewLayout::Board { group_by: None })?;
                views.set_row_limit(view, atelier_core::RowLimit::Ten)
            })
            .unwrap();
        let (_, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1200.), px(8000.)));
        click("board-new-card-0", cx);
        // The 10 cards shown, "…" for the 20 hidden, then the new one.
        assert!(is_drawn("board-gap-0", cx));
        assert!(is_drawn("board-card-0-10", cx));
        assert!(!is_drawn("board-card-0-11", cx));
        // "Load more" counts the hidden cards, not the new one.
        click("board-load-more-0", cx);
        assert!(
            is_drawn("board-card-0-20", cx),
            "20 cards, then the new one"
        );
        assert!(!is_drawn("board-card-0-21", cx));
    }

    #[gpui::test]
    fn colour_columns_can_be_turned_off_in_the_view_menu(cx: &mut TestAppContext) {
        let (workspace, tasks, _) = tasks(true);
        let owner = ViewsOwner::Database(tasks);
        let (editor, cx) = open_editor_on(cx, workspace, tasks, Caret::new(0, 0));
        let red = Some(atelier_core::OptionColor::Red);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.board_column_colour(owner, red), red);
        });
        editor.update(cx, |editor, cx| editor.toggle_view_menu(owner, cx));
        cx.run_until_parked();
        click("view-colour-columns", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.board_column_colour(owner, red),
                None,
                "every column on the plain background"
            );
        });
    }
}
