//! The history of a page (ADR 0079): a window listing the versions the
//! core kept (newest first, with when and who), a read-only preview of the
//! one chosen, "Restore this version" and "Save a version…", which names
//! the page as it is now.
//!
//! The rules (when versions are made, the limits, what restoring does to
//! sub-pages) are the core's (`Workspace::page_versions` and friends); this
//! module only asks and draws. It reads nothing but that API, so a change
//! log from the sync can replace the storage without touching it.
//!
//! [`Editor::open_page_history`] is the entry point: the page menu's "Page
//! history" button and the command palette both call it.

use atelier_core::{
    Actor, Block, BlockKind, Caret, DocumentId, DocumentKind, HistoryError, Page, VersionId,
    VersionSummary,
};
use gpui::{
    AnyElement, Context, CursorStyle, FontWeight, MouseButton, SharedString, div, prelude::*, px,
    svg,
};

use super::text_field::TextField;
use super::trash::{seconds_since_1970, time_ago};
use super::{Editor, displayed_title};
use crate::theme;

/// The room kept between the top bar's page menu and the window's right
/// edge.
const MENU_GAP_TO_EDGE: f32 = 24.;

/// What the history window shows.
pub(super) struct PageHistory {
    /// The page whose history it is.
    page: DocumentId,
    /// Its versions, newest first, as saved when the window opened (and
    /// after each change made here).
    versions: Vec<VersionSummary>,
    /// The version being previewed, `None` for none yet.
    selected: Option<VersionId>,
    /// The selected version's page, read-only.
    preview: Option<Page>,
    /// The name being typed for "Save a version…", `None` when not naming.
    name_field: Option<TextField>,
}

impl PageHistory {
    /// The name being typed, if the window is asking for one.
    pub(super) fn name_field(&self) -> Option<&TextField> {
        self.name_field.as_ref()
    }

    /// The name being typed, to edit it.
    pub(super) fn name_field_mut(&mut self) -> Option<&mut TextField> {
        self.name_field.as_mut()
    }
}

/// Who made a version, as the window says it.
fn actor_label(actor: &Actor) -> String {
    match actor {
        Actor::User => "You".to_string(),
        Actor::Import => "An import".to_string(),
        Actor::Agent { name } => name.clone(),
    }
}

impl Editor {
    /// The name being typed in the history window, if it asks for one.
    pub(super) fn page_history_name_field(&self) -> Option<&TextField> {
        self.page_history.as_ref()?.name_field()
    }

    /// "Page history" in the page menu: shows `page` if it isn't the page
    /// being shown (the menu may come from the sidebar), then opens its
    /// history.
    pub(super) fn open_page_history_of(&mut self, page: DocumentId, cx: &mut Context<Self>) {
        if self.pane.shown_page != page || self.shows_whiteboard() {
            self.open_document(page, cx);
        }
        self.open_page_history(cx);
    }

    /// The "…" at the right of the top bar: opens the page menu of the page
    /// being shown, where "Page history" is.
    pub(super) fn render_page_menu_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = self.history.current_document();
        div()
            .id("page-menu-button")
            .debug_selector(|| "page-menu-button".to_string())
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .when(
                self.page_menu.is_some_and(|menu| menu.page == page),
                |button| button.bg(theme::palette(cx).selected_row),
            )
            // The bar behind moves the window.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                svg()
                    .path("icons/ellipsis.svg")
                    .size(px(16.))
                    .text_color(theme::palette(cx).text_muted),
            )
            .on_click(
                cx.listener(move |editor, event: &gpui::ClickEvent, window, cx| {
                    window.focus(&editor.focus_handle, cx);
                    // Opens a little left of the window's edge instead of
                    // being pressed against it.
                    let mut position = event.position();
                    let furthest_right =
                        window.viewport_size().width - px(theme::MENU_WIDTH + MENU_GAP_TO_EDGE);
                    position.x = position.x.min(furthest_right);
                    editor.open_page_menu(page, position, cx);
                }),
            )
            .into_any_element()
    }

    /// Opens the history window of the page being shown: what the page
    /// menu's "Page history" button runs. Saves first, so the versions
    /// include the latest changes. Says so, and opens nothing, for a
    /// database or a whiteboard (not covered yet, ADR 0079).
    pub(super) fn open_page_history(&mut self, cx: &mut Context<Self>) {
        let page = self.pane.shown_page;
        let is_a_page = !self.shows_whiteboard()
            && self
                .workspace
                .info(page)
                .is_some_and(|info| info.kind == DocumentKind::Page);
        if !is_a_page {
            self.show_notice("The history of databases and whiteboards isn't available yet");
            return cx.notify();
        }
        self.close_fields(cx);
        self.save_now();
        let versions = match self.workspace.page_versions(page) {
            Ok(versions) => versions,
            Err(error) => {
                self.show_notice(format!("the history couldn't be read ({error})"));
                return cx.notify();
            }
        };
        self.page_history = Some(PageHistory {
            page,
            versions,
            selected: None,
            preview: None,
            name_field: None,
        });
        cx.notify();
    }

    /// Closes the history window. Returns `false` if it wasn't open.
    pub(super) fn close_page_history(&mut self, cx: &mut Context<Self>) -> bool {
        let was_open = self.page_history.take().is_some();
        if was_open {
            cx.notify();
        }
        was_open
    }

    /// Reads the versions again, after one was made or deleted.
    fn refresh_page_history(&mut self) {
        let Some(history) = &mut self.page_history else {
            return;
        };
        history.versions = self
            .workspace
            .page_versions(history.page)
            .unwrap_or_default();
        let selected_is_still_there = history
            .selected
            .is_some_and(|selected| history.versions.iter().any(|v| v.id == selected));
        if !selected_is_still_there {
            history.selected = None;
            history.preview = None;
        }
    }

    /// A click on a version: previews it.
    pub(super) fn select_page_version(&mut self, version: VersionId, cx: &mut Context<Self>) {
        let Some(history) = &mut self.page_history else {
            return;
        };
        match self.workspace.page_version(history.page, version) {
            Ok(Some(page)) => {
                history.selected = Some(version);
                history.preview = Some(page);
            }
            Ok(None) => {
                history.selected = None;
                history.preview = None;
                self.show_notice("this version no longer exists");
            }
            Err(error) => self.show_notice(format!("this version can't be read ({error})")),
        }
        cx.notify();
    }

    /// "Restore this version": the page takes the chosen version's content
    /// (as an undo step, after the core keeps what it replaces) and the
    /// window closes.
    pub(super) fn restore_selected_page_version(&mut self, cx: &mut Context<Self>) {
        let Some((page, version)) = self
            .page_history
            .as_ref()
            .and_then(|history| Some((history.page, history.selected?)))
        else {
            return;
        };
        if self.is_read_only() {
            return;
        }
        let caret = self.page_caret();
        match self.workspace.restore_page_version(page, version, caret) {
            Ok(()) => {
                self.page_history = None;
                // The old cursor may be past the end of the restored page.
                let title_length = self.page().blocks[0].text.len();
                self.set_caret(Caret::new(0, title_length), cx);
            }
            Err(HistoryError::NoSuchVersion) => {
                self.show_notice("this version no longer exists");
                self.refresh_page_history();
            }
            Err(error) => self.show_notice(format!("the page couldn't be restored ({error})")),
        }
        cx.notify();
    }

    /// "Save a version…": asks for a name.
    pub(super) fn start_naming_page_version(&mut self, cx: &mut Context<Self>) {
        if self.is_read_only() {
            return;
        }
        if let Some(history) = &mut self.page_history {
            history.name_field = Some(TextField::new(""));
        }
        cx.notify();
    }

    /// Enter while naming: saves the version under the typed name (an empty
    /// name gets a default one from the core). Returns `false` when no name
    /// was being typed.
    pub(super) fn finish_naming_page_version(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(history) = &mut self.page_history else {
            return false;
        };
        let Some(field) = history.name_field.take() else {
            return false;
        };
        let page = history.page;
        match self.workspace.name_page_version(page, field.text()) {
            Ok(_) => self.refresh_page_history(),
            Err(error) => self.show_notice(format!("the version couldn't be saved ({error})")),
        }
        cx.notify();
        true
    }

    /// Escape while naming: gives the name up, the window stays. Returns
    /// `false` when no name was being typed.
    pub(super) fn cancel_naming_page_version(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(history) = &mut self.page_history else {
            return false;
        };
        let was_naming = history.name_field.take().is_some();
        if was_naming {
            cx.notify();
        }
        was_naming
    }

    /// The window, over the page, with its veil.
    pub(super) fn render_page_history(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let history = self.page_history.as_ref()?;
        let now = seconds_since_1970();
        let palette = theme::palette(cx);
        let title: SharedString = displayed_title(
            self.workspace
                .info(history.page)
                .map_or("", |info| info.title.as_str()),
        )
        .to_string()
        .into();

        let rows: Vec<AnyElement> = history
            .versions
            .iter()
            .enumerate()
            .map(|(row_index, version)| {
                let version_id = version.id;
                let is_selected = history.selected == Some(version_id);
                let (first_line, second_line) = match &version.name {
                    Some(name) => (
                        name.clone(),
                        format!(
                            "{} · {}",
                            time_ago(version.taken_at, now),
                            actor_label(&version.actor)
                        ),
                    ),
                    None => (time_ago(version.taken_at, now), actor_label(&version.actor)),
                };
                div()
                    .id(("page-version", row_index))
                    .debug_selector(move || format!("page-version-{row_index}"))
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .cursor(CursorStyle::PointingHand)
                    .hover(|style| style.bg(palette.hover))
                    .when(is_selected, |row| row.bg(palette.selected_row))
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .when(version.name.is_some(), |line| {
                                line.font_weight(FontWeight::SEMIBOLD)
                            })
                            .child(first_line),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(palette.text_muted)
                            .child(second_line),
                    )
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        editor.select_page_version(version_id, cx);
                    }))
                    .into_any_element()
            })
            .collect();

        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .px(px(12.))
                .py(px(6.))
                .rounded(px(6.))
                .border_1()
                .border_color(palette.stroke)
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(palette.hover))
                .child(label)
        };

        let preview: AnyElement = match &history.preview {
            Some(page) => div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .children(page.blocks.iter().map(|block| preview_line(block, cx)))
                .into_any_element(),
            None => div()
                .text_color(palette.text_muted)
                .child(if history.versions.is_empty() {
                    "No earlier version yet. Versions appear as you work, or when you save one."
                } else {
                    "Choose a version to look at it."
                })
                .into_any_element(),
        };

        let naming = match &history.name_field {
            Some(field) => field.render(
                div()
                    .debug_selector(|| "page-version-name".to_string())
                    .flex_1()
                    .min_w_0()
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(palette.accent)
                    .flex()
                    .items_center()
                    .overflow_hidden(),
                "Name this version, then press Enter",
                cx,
            ),
            None => div().flex_1().into_any_element(),
        };

        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(palette.backdrop)
                .child(
                    div()
                        .id("page-history")
                        .debug_selector(|| "page-history".to_string())
                        .occlude()
                        .w(px(780.))
                        .h(px(520.))
                        .p(px(16.))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .bg(palette.surface)
                        .rounded(px(10.))
                        .shadow(vec![palette.overlay_shadow(1.)])
                        .text_size(px(14.))
                        .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                            // The window stays while a name is typed.
                            if !editor.cancel_naming_page_version(cx) {
                                editor.close_page_history(cx);
                            }
                        }))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(16.))
                                .child(format!("History of “{title}”")),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .flex()
                                .gap(px(12.))
                                .child(
                                    div()
                                        .id("page-versions")
                                        .w(px(250.))
                                        .flex_none()
                                        .overflow_y_scroll()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .children(rows),
                                )
                                .child(
                                    div()
                                        .id("page-version-preview")
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_y_scroll()
                                        .p(px(12.))
                                        .rounded(px(6.))
                                        .border_1()
                                        .border_color(palette.stroke)
                                        .child(preview),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .when(history.name_field.is_none(), |footer| {
                                    footer.when(!self.is_read_only(), |footer| {
                                        footer.child(
                                            button("save-a-version", "Save a version…").on_click(
                                                cx.listener(|editor, _, _, cx| {
                                                    editor.start_naming_page_version(cx);
                                                }),
                                            ),
                                        )
                                    })
                                })
                                .child(naming)
                                .when(
                                    history.selected.is_some() && !self.is_read_only(),
                                    |footer| {
                                        footer.child(
                                            button("restore-version", "Restore this version")
                                                .bg(palette.cta)
                                                .text_color(palette.cta_text)
                                                .on_click(cx.listener(|editor, _, _, cx| {
                                                    editor.restore_selected_page_version(cx);
                                                })),
                                        )
                                    },
                                )
                                .child(button("close-history", "Close").on_click(cx.listener(
                                    |editor, _, _, cx| {
                                        editor.close_page_history(cx);
                                    },
                                ))),
                        ),
                )
                .into_any_element(),
        )
    }
}

/// One block of a previewed page, drawn plainly: its text with a marker
/// for the kinds that have one. A preview is for recognising the page, not
/// for editing it.
fn preview_line(block: &Block, cx: &gpui::App) -> AnyElement {
    let palette = theme::palette(cx);
    let (marker, size, weight) = match &block.kind {
        BlockKind::Title => ("", 22., FontWeight::BOLD),
        BlockKind::Heading1 | BlockKind::ToggleHeading1 { .. } => ("", 20., FontWeight::BOLD),
        BlockKind::Heading2 | BlockKind::ToggleHeading2 { .. } => ("", 17., FontWeight::BOLD),
        BlockKind::Heading3
        | BlockKind::Heading4
        | BlockKind::ToggleHeading3 { .. }
        | BlockKind::ToggleHeading4 { .. } => ("", 15., FontWeight::SEMIBOLD),
        BlockKind::Bulleted => ("• ", 14., FontWeight::NORMAL),
        BlockKind::Numbered => ("1. ", 14., FontWeight::NORMAL),
        BlockKind::Todo { .. } => ("☐ ", 14., FontWeight::NORMAL),
        BlockKind::Quote => ("“ ", 14., FontWeight::NORMAL),
        BlockKind::Divider => ("———", 14., FontWeight::NORMAL),
        BlockKind::Page { .. } => ("▸ A sub-page", 14., FontWeight::NORMAL),
        BlockKind::Image { .. } => ("[An image] ", 14., FontWeight::NORMAL),
        BlockKind::File { .. } => ("[A file] ", 14., FontWeight::NORMAL),
        BlockKind::DatabaseView { .. } => ("[A database view] ", 14., FontWeight::NORMAL),
        BlockKind::WhiteboardEmbed { .. } => ("[A whiteboard] ", 14., FontWeight::NORMAL),
        BlockKind::Table => ("[A table] ", 14., FontWeight::NORMAL),
        _ => ("", 14., FontWeight::NORMAL),
    };
    div()
        .ml(px(block.depth as f32 * 18.))
        .text_size(px(size))
        .font_weight(weight)
        .text_color(palette.text)
        .child(format!("{marker}{}", block.text))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, DocumentId, EditKind, PageCaret, Workspace};
    use gpui::TestAppContext;

    use crate::editor::test_support::{click, is_drawn, open_editor_on};

    /// A page whose body said "first", with a version named "Draft", then
    /// said "second".
    fn page_with_a_named_version() -> (Workspace, DocumentId) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Plan");
        let caret = PageCaret {
            page,
            caret: Caret::new(1, 0),
        };
        workspace.start_undo_step(caret, EditKind::Other);
        workspace.edit_page(page, |page| page.blocks[1].text = "first".to_string());
        workspace
            .name_page_version_at(page, "Draft", 1_900_000_000)
            .unwrap();
        workspace.start_undo_step(caret, EditKind::Other);
        workspace.edit_page(page, |page| page.blocks[1].text = "second".to_string());
        (workspace, page)
    }

    #[gpui::test]
    fn the_window_lists_versions_previews_one_and_restores_it(cx: &mut TestAppContext) {
        let (workspace, page) = page_with_a_named_version();
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(1, 0));
        editor.update(cx, |editor, cx| editor.open_page_history(cx));
        cx.run_until_parked();
        assert!(is_drawn("page-history", cx));
        assert!(is_drawn("page-version-0", cx));

        click("page-version-0", cx);
        editor.read_with(cx, |editor, _| {
            let preview = editor.page_history.as_ref().unwrap().preview.as_ref();
            assert_eq!(preview.unwrap().blocks[1].text, "first");
        });
        click("restore-version", cx);

        editor.read_with(cx, |editor, _| {
            assert!(editor.page_history.is_none(), "the window closed");
            assert_eq!(editor.page().blocks[1].text, "first");
        });
    }

    #[gpui::test]
    fn naming_a_version_adds_it_to_the_list(cx: &mut TestAppContext) {
        let (workspace, page) = page_with_a_named_version();
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(1, 0));
        editor.update(cx, |editor, cx| editor.open_page_history(cx));
        cx.run_until_parked();
        click("save-a-version", cx);
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let history = editor.page_history.as_ref().expect("open");
            assert!(history.name_field().is_some(), "naming started");
            assert!(editor.has_focused_field(), "keys go to the field");
        });
        cx.simulate_input("Before the rewrite");
        editor.read_with(cx, |editor, _| {
            let history = editor.page_history.as_ref().expect("open");
            assert_eq!(history.name_field().unwrap().text(), "Before the rewrite");
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");

        editor.read_with(cx, |editor, _| {
            let history = editor.page_history.as_ref().expect("still open");
            assert!(history.name_field().is_none());
            let mut names: Vec<_> = history
                .versions
                .iter()
                .filter_map(|version| version.name.as_deref())
                .collect();
            names.sort_unstable();
            assert_eq!(names, vec!["Before the rewrite", "Draft"]);
        });
    }

    #[gpui::test]
    fn escape_gives_up_the_name_first_then_closes_nothing_else(cx: &mut TestAppContext) {
        let (workspace, page) = page_with_a_named_version();
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(1, 0));
        editor.update(cx, |editor, cx| editor.open_page_history(cx));
        cx.run_until_parked();
        click("save-a-version", cx);
        cx.run_until_parked();
        cx.simulate_input("Never mind");
        cx.run_until_parked();
        cx.simulate_keystrokes("escape");

        editor.read_with(cx, |editor, _| {
            let history = editor.page_history.as_ref().expect("the window stays");
            assert!(history.name_field().is_none());
            assert_eq!(history.versions.len(), 1, "nothing was saved");
        });
    }

    #[gpui::test]
    fn the_top_bar_menu_opens_the_history_of_the_page(cx: &mut TestAppContext) {
        let (workspace, page) = page_with_a_named_version();
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(1, 0));
        cx.run_until_parked();
        click("page-menu-button", cx);
        cx.run_until_parked();
        assert!(is_drawn("page-menu-history", cx));
        click("page-menu-history", cx);
        cx.run_until_parked();

        assert!(is_drawn("page-history", cx));
        editor.read_with(cx, |editor, _| {
            assert!(editor.page_menu.is_none(), "the menu closed");
            assert_eq!(editor.page_history.as_ref().unwrap().page, page);
        });
    }

    #[gpui::test]
    fn the_palette_command_opens_the_history_of_the_page(cx: &mut TestAppContext) {
        let (workspace, page) = page_with_a_named_version();
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("cmd");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("history");
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();

        editor.read_with(cx, |editor, _| {
            assert!(editor.page_palette.is_none(), "the palette closed");
            assert!(editor.page_history.is_some(), "the history opened");
        });
    }

    #[gpui::test]
    fn cmd_k_finds_the_history_command_by_its_name(cx: &mut TestAppContext) {
        let (workspace, page) = page_with_a_named_version();
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("history");
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();

        editor.read_with(cx, |editor, _| {
            assert!(editor.page_history.is_some(), "the history opened");
        });
    }

    #[gpui::test]
    fn a_database_has_no_history_window_yet(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let database = workspace.create_database("Tasks");
        let (editor, cx) = open_editor_on(cx, workspace, database, Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.open_page_history(cx));
        editor.read_with(cx, |editor, _| {
            assert!(editor.page_history.is_none());
            assert!(editor.notice.is_some());
        });
    }
}
