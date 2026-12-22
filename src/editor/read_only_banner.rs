//! The bar shown at the top of the page area when the workspace is
//! read-only (ADR 0039 in the docs repository): a newer Atelier updated it,
//! in a way this version can still read but must not write.
//!
//! It says which version updated the workspace and that this copy can
//! only read it, and offers "Update Atelier" (through the updater, see
//! `update_atelier_button`). It can't be closed: the
//! whole window stays read-only.
//!
//! Like the other screens about versions, the words never say "upgrade",
//! "layout" or "migration".

use gpui::{AnyElement, App, SharedString, div, prelude::*, px};

use super::Editor;
use crate::theme;
use crate::update_atelier_button::update_atelier_button;

/// What the bar says, for the version that updated the workspace (if the
/// workspace says) and the version running.
pub(super) fn read_only_message(updated_by: Option<&str>, running: &str) -> String {
    let updater = match updated_by {
        Some(version) => format!("Atelier {version}"),
        None => "a newer Atelier".to_string(),
    };
    format!(
        "This workspace was updated by {updater}. This copy of Atelier ({running}) can only read it."
    )
}

impl Editor {
    /// The bar, when the workspace is read-only.
    pub(super) fn render_read_only_banner(&self, cx: &App) -> Option<AnyElement> {
        if !self.workspace.is_read_only() {
            return None;
        }
        let updated_by = self
            .workspace
            .versions()
            .last_upgrade
            .as_ref()
            .map(|upgrade| upgrade.by.as_str());
        let message: SharedString =
            read_only_message(updated_by, crate::build_kind::APP_VERSION).into();
        Some(
            div()
                .debug_selector(|| "read-only-banner".to_string())
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(16.))
                .py(px(10.))
                .bg(theme::palette(cx).notice_background)
                .text_color(theme::palette(cx).notice_text)
                .text_size(px(14.))
                .child(div().flex_1().child(message))
                .child(update_atelier_button(updated_by, cx))
                .into_any_element(),
        )
    }

    /// Whether the workspace refuses every change: what the editor checks
    /// before an edit the keyboard shortcuts don't cover (typing, the
    /// mouse).
    pub(super) fn is_read_only(&self) -> bool {
        self.workspace.is_read_only()
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Block, BlockKind, CanvasPoint, Caret, DocumentId, DocumentKind, Workspace};
    use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};

    use super::*;
    use crate::commands::COMMANDS;
    use crate::editor::test_support::{click, is_drawn, open_editor_on, point_in_block};

    /// A read-only workspace with one page of a few blocks, and the page.
    fn read_only_workspace() -> (Workspace, atelier_core::DocumentId) {
        let mut workspace = Workspace::new();
        let page_id = workspace.create_page("Kept");
        workspace.edit_page(page_id, |page| {
            page.blocks = vec![
                Block::new(BlockKind::Title, "Kept"),
                Block::new(BlockKind::Paragraph, "First"),
                Block::new(BlockKind::Quote, "Second"),
                Block::new(BlockKind::Bulleted, "Third"),
            ];
        });
        (workspace.into_read_only().unwrap(), page_id)
    }

    #[gpui::test]
    fn a_read_only_workspace_shows_the_bar(cx: &mut TestAppContext) {
        let (workspace, page_id) = read_only_workspace();
        let (_, cx) = open_editor_on(cx, workspace, page_id, Caret::new(1, 0));

        assert!(is_drawn("read-only-banner", cx));
    }

    #[gpui::test]
    fn a_writable_workspace_has_no_bar(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page_id = workspace.create_page("Notes");
        let (_, cx) = open_editor_on(cx, workspace, page_id, Caret::new(1, 0));

        assert!(!is_drawn("read-only-banner", cx));
    }

    #[gpui::test]
    fn typing_and_every_command_that_edits_change_nothing(cx: &mut TestAppContext) {
        let (workspace, page_id) = read_only_workspace();
        let (editor, cx) = open_editor_on(cx, workspace, page_id, Caret::new(1, 2));
        let page_before = editor.read_with(cx, |editor, _| editor.page().clone());
        let revision_before = editor.read_with(cx, |editor, _| editor.workspace.revision());

        cx.simulate_input("typed");
        cx.simulate_keystrokes("backspace delete enter tab shift-tab secondary-b secondary-z");
        // The system's emoji panel can't open in a test window.
        let commands = COMMANDS
            .iter()
            .filter(|command| command.changes_workspace && command.name != "Emoji and symbols");
        for command in commands {
            // Straight to the action, as a menu or the palette would: the
            // editor must still change nothing, and never stop.
            cx.update(|window, cx| window.dispatch_action((command.action)(), cx));
            cx.run_until_parked();
            cx.simulate_keystrokes("escape");
        }

        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.page(page_id), Some(&page_before));
            assert_eq!(editor.workspace.revision(), revision_before);
            assert_eq!(editor.workspace.document_count(), 1);
        });
    }

    #[gpui::test]
    fn the_palette_lists_no_command_that_edits(cx: &mut TestAppContext) {
        let (workspace, page_id) = read_only_workspace();
        let (editor, cx) = open_editor_on(cx, workspace, page_id, Caret::new(1, 0));

        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("cmd");
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();

        editor.read_with(cx, |editor, _| {
            let choices = editor.page_palette_choices();
            assert!(
                !choices.is_empty(),
                "the commands that only read are listed"
            );
            for choice in choices {
                if let super::super::page_palette::PaletteChoice::Command(index) = choice {
                    assert!(
                        !COMMANDS[index].changes_workspace,
                        "{}",
                        COMMANDS[index].name
                    );
                }
            }
        });
    }

    /// The documents of [`sample_workspace`].
    #[derive(Clone, Copy)]
    struct Sample {
        notes: DocumentId,
        books: DocumentId,
        board: DocumentId,
    }

    /// "Notes" (a page of two paragraphs, with neither icon nor cover),
    /// "Books" (a database of one row), "Board" (a whiteboard of one card)
    /// and "Old" in the Bin: something for every control that edits.
    fn sample_workspace() -> (Workspace, Sample) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        workspace.edit_page(notes, |page| {
            page.blocks = vec![
                Block::new(BlockKind::Title, "Notes"),
                Block::new(BlockKind::Paragraph, "First"),
                Block::new(BlockKind::Paragraph, "Second"),
            ];
        });
        let books = workspace.create_database("Books");
        workspace.add_database_row(books, "Dune").unwrap();
        let board = workspace.create_whiteboard("Board");
        workspace
            .create_on_whiteboard(board, DocumentKind::Page, "Kyoto", CanvasPoint::default())
            .unwrap();
        let old = workspace.create_page("Old");
        workspace.move_to_trash(old).unwrap();
        (
            workspace,
            Sample {
                notes,
                books,
                board,
            },
        )
    }

    /// Opens the sample workspace (made read-only when `read_only`), lets
    /// `show` reach the controls, and returns which of `selectors` are
    /// drawn.
    fn drawn_controls(
        cx: &mut TestAppContext,
        read_only: bool,
        selectors: &[&'static str],
        show: impl Fn(&Entity<Editor>, &mut VisualTestContext, Sample),
    ) -> Vec<&'static str> {
        let (workspace, sample) = sample_workspace();
        let workspace = if read_only {
            workspace.into_read_only().unwrap()
        } else {
            workspace
        };
        let (editor, cx) = open_editor_on(cx, workspace, sample.notes, Caret::new(1, 0));
        show(&editor, cx, sample);
        selectors
            .iter()
            .copied()
            .filter(|selector| is_drawn(selector, cx))
            .collect()
    }

    /// Checks that every one of `selectors` is drawn in a workspace that
    /// can be changed (so the test looks at the right places), and none in
    /// a read-only one.
    fn assert_hidden_when_read_only(
        cx: &mut TestAppContext,
        selectors: &[&'static str],
        show: impl Fn(&Entity<Editor>, &mut VisualTestContext, Sample) + Copy,
    ) {
        assert_eq!(drawn_controls(cx, false, selectors, show), selectors);
        assert_eq!(
            drawn_controls(cx, true, selectors, show),
            Vec::<&str>::new()
        );
    }

    fn open_document(editor: &Entity<Editor>, cx: &mut VisualTestContext, document: DocumentId) {
        editor.update(cx, |editor, cx| editor.open_document(document, cx));
        cx.run_until_parked();
    }

    fn right_click(selector: &'static str, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let bounds = cx.debug_bounds(selector).expect("drawn");
        cx.simulate_mouse_down(bounds.center(), MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(bounds.center(), MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_read_only_page_has_no_handles_nor_icon_and_cover_buttons(cx: &mut TestAppContext) {
        assert_hidden_when_read_only(
            cx,
            &[
                "drag-handle-1",
                "add-page-icon",
                "add-page-cover",
                "new-page",
                "new-whiteboard",
                "new-database",
            ],
            |_, _, _| {},
        );
    }

    #[gpui::test]
    fn a_read_only_block_has_no_menu(cx: &mut TestAppContext) {
        assert_hidden_when_read_only(cx, &["block-menu"], |editor, cx, _| {
            let position = point_in_block(editor, 1, 2., cx);
            cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
            cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
        });
    }

    #[gpui::test]
    fn the_page_menu_of_a_read_only_workspace_only_copies_and_exports(cx: &mut TestAppContext) {
        let show = |_: &Entity<Editor>, cx: &mut VisualTestContext, _| {
            right_click("sidebar-row-0", cx);
        };
        assert_hidden_when_read_only(
            cx,
            &[
                "page-menu-duplicate",
                "page-menu-rename",
                "page-menu-move-to",
                "page-menu-import",
                "move-to-trash",
            ],
            show,
        );
        let kept = ["page-menu-copy", "page-menu-export"];
        assert_eq!(drawn_controls(cx, true, &kept, show), kept);
    }

    #[gpui::test]
    fn a_read_only_bin_offers_neither_restore_nor_delete(cx: &mut TestAppContext) {
        assert_hidden_when_read_only(
            cx,
            &["trash-restore-0", "trash-delete-0", "empty-trash"],
            |_, cx, _| click("trash-entry", cx),
        );
    }

    #[gpui::test]
    fn a_read_only_database_adds_nothing_and_keeps_its_views(cx: &mut TestAppContext) {
        assert_hidden_when_read_only(
            cx,
            &[
                "table-new-row",
                "new-row-button",
                "add-view",
                "view-settings",
                "row-handle-0",
                "column-resize-0",
            ],
            |editor, cx, sample| open_document(editor, cx, sample.books),
        );
    }

    #[gpui::test]
    fn a_read_only_whiteboard_has_no_tools(cx: &mut TestAppContext) {
        assert_hidden_when_read_only(cx, &["whiteboard-documents"], |editor, cx, sample| {
            open_document(editor, cx, sample.board)
        });
    }

    #[gpui::test]
    fn a_read_only_card_has_no_menu(cx: &mut TestAppContext) {
        assert_hidden_when_read_only(cx, &["card-menu"], |editor, cx, sample| {
            open_document(editor, cx, sample.board);
            right_click("whiteboard-card-0", cx);
        });
    }

    #[gpui::test]
    fn a_card_of_a_read_only_whiteboard_stays_put_when_dragged(cx: &mut TestAppContext) {
        let (workspace, sample) = sample_workspace();
        let (editor, cx) = open_editor_on(
            cx,
            workspace.into_read_only().unwrap(),
            sample.notes,
            Caret::new(1, 0),
        );
        open_document(&editor, cx, sample.board);
        let card = cx
            .debug_bounds("whiteboard-card-0")
            .expect("drawn")
            .center();
        let away = card + gpui::point(gpui::px(200.), gpui::px(120.));

        cx.simulate_mouse_down(card, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(away, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();

        editor.read_with(cx, |editor, _| {
            assert!(
                editor.card_press_documents().is_empty(),
                "no card follows the mouse"
            );
        });
        cx.simulate_mouse_up(away, MouseButton::Left, Modifiers::none());
    }

    #[gpui::test]
    fn a_click_under_a_read_only_page_puts_the_cursor_at_its_end(cx: &mut TestAppContext) {
        let (workspace, page_id) = read_only_workspace();
        let (editor, cx) = open_editor_on(cx, workspace, page_id, Caret::new(1, 0));

        editor.update(cx, |editor, cx| editor.put_cursor_at_page_end(cx));

        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks.len(), 4, "no paragraph is added");
            assert_eq!(editor.pane.caret, Caret::new(3, "Third".len()));
        });
    }

    #[gpui::test]
    fn a_read_only_page_opens_no_equation_nor_date_field(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page_id = workspace.create_page("Maths");
        workspace.edit_page(page_id, |page| {
            page.blocks.push(Block::new(BlockKind::Paragraph, "Area"));
            page.insert_equation(Caret::new(1, 0), "x^2").unwrap();
        });
        let workspace = workspace.into_read_only().unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, page_id, Caret::new(1, 0));

        editor.update(cx, |editor, cx| {
            assert!(editor.page().equation_at(1, 0).is_some(), "an equation");
            editor.open_equation_editor_on(1, 0, cx);
            assert!(editor.equation_editor.is_none());
            editor.open_new_date_editor(1, 0..2, cx);
            assert!(editor.date_editor.is_none());
        });
    }

    #[gpui::test]
    fn a_read_only_toggle_opens_and_closes_for_the_session_only(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page_id = workspace.create_page("Answers");
        workspace.edit_page(page_id, |page| {
            page.blocks = vec![
                Block::new(BlockKind::Title, "Answers"),
                Block::new(BlockKind::Toggle { open: false }, "Spoiler"),
                Block::new(BlockKind::Paragraph, "Hidden").at_depth(1),
            ];
        });
        let workspace = workspace.into_read_only().unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, page_id, Caret::new(1, 0));
        let saved_page = editor.read_with(cx, |editor, _| {
            editor.workspace.page(page_id).unwrap().clone()
        });

        editor.update(cx, |editor, cx| editor.toggle_open(1, cx));
        cx.run_until_parked();

        editor.read_with(cx, |editor, _| {
            assert!(
                !editor.page().is_hidden(2),
                "the toggle shows what it holds"
            );
            assert!(editor.block_layout(2).is_some(), "and it is drawn");
            assert_eq!(
                editor.workspace.page(page_id),
                Some(&saved_page),
                "the workspace keeps the toggle closed"
            );
        });

        editor.update(cx, |editor, cx| editor.toggle_open(1, cx));
        editor.read_with(cx, |editor, _| assert!(editor.page().is_hidden(2)));
    }

    #[test]
    fn the_bar_names_both_versions() {
        assert_eq!(
            read_only_message(Some("0.3.0"), "0.2.0"),
            "This workspace was updated by Atelier 0.3.0. This copy of Atelier (0.2.0) can only read it."
        );
    }

    #[test]
    fn the_bar_still_reads_well_without_the_newer_version() {
        assert!(
            read_only_message(None, "0.2.0")
                .starts_with("This workspace was updated by a newer Atelier.")
        );
    }
}
