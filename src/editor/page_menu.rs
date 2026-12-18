//! The page menu (Figma "Page Menu"): what can be done to a page, opened by
//! a right-click on its row in the sidebar or by the row's "…" button.
//!
//! - "Copy" puts the whole page in the clipboard: as a page (a paste in the
//!   sidebar's tree gives back a copy of it, with its sub-pages) and as
//!   Markdown, for other apps.
//! - "Add to favourites" / "Remove from favourites" puts the document in
//!   the sidebar's "Favourites" list or takes it out (see `favourites`).
//! - "Duplicate" puts a copy right after the page.
//! - "Rename" opens the page with its whole title selected: typing
//!   replaces it.
//! - "Move to" opens the page palette, to choose the page it goes into
//!   (see `page_palette`).
//! - "Import" turns the menu into the list of services to import from
//!   (Notion for now), in the same panel: the list slides in from the
//!   right, and its back line brings the first page back from the left.
//! - "Page history" opens the window of the page's versions (see
//!   `page_history`, ADR 0079).
//! - "Move to Bin" moves it to the trash (ADR 0011); it turns red under
//!   the mouse.
//!
//! The look is the shared one of `menu`.

use atelier_core::{Caret, DocumentId, DocumentKind, ImportDestination};
use gpui::{AnyElement, Context, Pixels, Point, prelude::*};

use super::Editor;
use super::import_screen::ImportSource;
use super::menu::{self, Shortcut};
use super::page_palette::PalettePurpose;

/// The pages of the page menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PageMenuPage {
    /// What can be done to the page.
    Main,
    /// The services to import from.
    Import,
}

/// The page menu while it is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PageMenu {
    /// The page it acts on.
    pub(super) page: DocumentId,
    /// Where it opens, in the window: the right-click, or the "…" button.
    position: Point<Pixels>,
    /// The page of the menu shown.
    shown: PageMenuPage,
    /// The side the shown page slides in from; `None` when the menu has
    /// just opened, it fades in then.
    pub(super) slide: Option<menu::SlideFrom>,
}

impl Editor {
    /// Opens the page menu of `page` at `position`, closing any other one.
    pub(super) fn open_page_menu(
        &mut self,
        page: DocumentId,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.page_menu = Some(PageMenu {
            page,
            position,
            shown: PageMenuPage::Main,
            slide: None,
        });
        cx.notify();
    }

    /// Shows another page of the open page menu: going to the import list
    /// slides it in from the right, going back from the left.
    fn show_page_menu_page(&mut self, shown: PageMenuPage, cx: &mut Context<Self>) {
        if let Some(menu) = &mut self.page_menu {
            menu.shown = shown;
            menu.slide = Some(match shown {
                PageMenuPage::Main => menu::SlideFrom::Left,
                PageMenuPage::Import => menu::SlideFrom::Right,
            });
        }
        cx.notify();
    }

    /// Closes the page menu. Returns `false` when it wasn't open.
    pub(super) fn close_page_menu(&mut self, cx: &mut Context<Self>) -> bool {
        if self.page_menu.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// Delete or Backspace while the page menu is open: its page goes to
    /// the trash, wherever the cursor is (in the page's text, say). Returns
    /// `false` when the menu isn't open.
    pub(super) fn trash_page_of_open_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(menu) = self.page_menu else {
            return false;
        };
        // The menu shows no "Move to Bin" then: Delete only closes it.
        if self.is_read_only() {
            return self.close_page_menu(cx);
        }
        self.move_page_to_trash(menu.page, cx);
        true
    }

    /// "Rename": opens `page` (if it isn't open) and selects its whole
    /// title, so typing replaces it. The title is the page's first block:
    /// renaming is ordinary typing, with its undo. A whiteboard's title
    /// field opens, its text selected.
    pub(super) fn rename_page(&mut self, page: DocumentId, cx: &mut Context<Self>) {
        if self.history.current_document() != page {
            self.open_document(page, cx);
        }
        // The page may not open (unreadable): the notice says so.
        if self.history.current_document() != page {
            return;
        }
        // A whiteboard's title is a field of its own, at its top left.
        if self.shows_whiteboard() {
            return self.start_renaming_whiteboard(cx);
        }
        let title_length = self.page().blocks[0].text.len();
        self.set_caret(Caret::new(0, 0), cx);
        self.select_to(title_length, cx);
    }

    /// Whether the page menu of `page` is open.
    pub(super) fn has_page_menu_open_on(&self, page: DocumentId) -> bool {
        self.page_menu.is_some_and(|menu| menu.page == page)
    }

    // --- Drawing ------------------------------------------------------------

    /// The page menu, when open, above everything else.
    pub(super) fn render_page_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let PageMenu {
            page,
            position,
            shown,
            slide,
        } = self.page_menu?;
        let kind = self.workspace.info(page)?.kind;
        let title = match kind {
            DocumentKind::Page => "Page",
            DocumentKind::Database => "Database",
            DocumentKind::Whiteboard => "Whiteboard",
        };

        let copy = menu::button(
            "page-menu-copy",
            "icons/copy.svg",
            "Copy",
            Shortcut::of(&super::Copy, cx),
            cx,
        )
        .debug_selector(|| "page-menu-copy".to_string())
        .on_click(cx.listener(move |editor, _, _, cx| {
            editor.copy_page_to_clipboard(page, cx);
            editor.close_page_menu(cx);
        }));
        let duplicate = menu::button(
            "page-menu-duplicate",
            "icons/copy-plus.svg",
            "Duplicate",
            Shortcut::of(&super::DuplicateBlocks, cx),
            cx,
        )
        .debug_selector(|| "page-menu-duplicate".to_string())
        .on_click(cx.listener(move |editor, _, _, cx| {
            editor.close_page_menu(cx);
            editor.copy_page_after(page, page, cx);
        }));
        let new_tab = menu::button(
            "page-menu-new-tab",
            "icons/square-plus.svg",
            "Open in new tab",
            Shortcut::None,
            cx,
        )
        .debug_selector(|| "page-menu-new-tab".to_string())
        .on_click(cx.listener(move |editor, _, window, cx| {
            window.focus(&editor.focus_handle, cx);
            editor.close_page_menu(cx);
            editor.open_in_new_tab(page, cx);
        }));
        let is_favourite = self.workspace.is_favourite(page);
        let favourite = menu::button(
            "page-menu-favourite",
            "icons/star.svg",
            if is_favourite {
                "Remove from favourites"
            } else {
                "Add to favourites"
            },
            Shortcut::None,
            cx,
        )
        .debug_selector(|| "page-menu-favourite".to_string())
        .on_click(cx.listener(move |editor, _, _, cx| {
            editor.close_page_menu(cx);
            editor.toggle_favourite(page, cx);
        }));
        let rename = menu::button(
            "page-menu-rename",
            "icons/pencil-line.svg",
            "Rename",
            Shortcut::None,
            cx,
        )
        .debug_selector(|| "page-menu-rename".to_string())
        .on_click(cx.listener(move |editor, _, window, cx| {
            window.focus(&editor.focus_handle, cx);
            editor.close_page_menu(cx);
            editor.rename_page(page, cx);
        }));
        let move_to = menu::button(
            "page-menu-move-to",
            "icons/folder-input.svg",
            "Move to",
            Shortcut::None,
            cx,
        )
        .debug_selector(|| "page-menu-move-to".to_string())
        .on_click(cx.listener(move |editor, _, window, cx| {
            window.focus(&editor.focus_handle, cx);
            editor.open_page_palette(PalettePurpose::MovePage(page), Some(position), cx);
        }));
        let move_to_bin = menu::destructive_button(
            "move-to-trash",
            "icons/trash-2.svg",
            "Move to Bin",
            Shortcut::Delete,
            self.menu_hover_amount(("page-menu", 4)) >= 1.,
            cx,
        )
        .debug_selector(|| "move-to-trash".to_string())
        .on_click(cx.listener(move |editor, _, _, cx| {
            editor.move_page_to_trash(page, cx);
        }));

        let import_here = menu::button(
            "page-menu-import",
            "icons/import.svg",
            "Import",
            Shortcut::Submenu,
            cx,
        )
        .debug_selector(|| "page-menu-import".to_string())
        .on_click(cx.listener(|editor, _, _, cx| {
            editor.show_page_menu_page(PageMenuPage::Import, cx);
        }));
        let export = menu::button(
            "page-menu-export",
            "icons/folder-output.svg",
            "Export…",
            Shortcut::None,
            cx,
        )
        .debug_selector(|| "page-menu-export".to_string())
        .on_click(cx.listener(move |editor, _, _, cx| {
            editor.close_page_menu(cx);
            editor.open_export_dialog_for_document(page, cx);
        }));
        let page_history = menu::button(
            "page-menu-history",
            "icons/history.svg",
            "Page history",
            Shortcut::None,
            cx,
        )
        .debug_selector(|| "page-menu-history".to_string())
        .on_click(cx.listener(move |editor, _, window, cx| {
            window.focus(&editor.focus_handle, cx);
            editor.close_page_menu(cx);
            editor.open_page_history_of(page, cx);
        }));
        let back_line = self.with_menu_hover(
            menu::button(
                "page-menu-back",
                "icons/chevron-left.svg",
                "Import",
                Shortcut::None,
                cx,
            )
            .debug_selector(|| "page-menu-back".to_string())
            .on_click(cx.listener(|editor, _, _, cx| {
                editor.show_page_menu_page(PageMenuPage::Main, cx);
            })),
            ("page-menu", 7),
            cx,
        );
        let from_notion = self.with_menu_hover(
            menu::button_with_icon(
                "page-menu-import-notion",
                ImportSource::HtmlExport.logo_image(),
                "Notion Import",
                Shortcut::None,
                cx,
            )
            .debug_selector(|| "page-menu-import-notion".to_string())
            .on_click(cx.listener(move |editor, _, _, cx| {
                editor.close_page_menu(cx);
                let source = ImportSource::HtmlExport;
                editor.choose_import_files(source, ImportDestination::Under(page), cx);
            })),
            ("page-menu", 8),
            cx,
        );
        let from_obsidian = self.with_menu_hover(
            menu::button_with_icon(
                "page-menu-import-obsidian",
                ImportSource::MarkdownFolder.logo_image(),
                "Obsidian Import",
                Shortcut::None,
                cx,
            )
            .debug_selector(|| "page-menu-import-obsidian".to_string())
            .on_click(cx.listener(move |editor, _, _, cx| {
                editor.close_page_menu(cx);
                let source = ImportSource::MarkdownFolder;
                editor.choose_import_files(source, ImportDestination::Under(page), cx);
            })),
            ("page-menu", 9),
            cx,
        );
        let from_appflowy = self.with_menu_hover(
            menu::button_with_icon(
                "page-menu-import-appflowy",
                ImportSource::WorkspaceBackup.logo_image(),
                "AppFlowy Import",
                Shortcut::None,
                cx,
            )
            .debug_selector(|| "page-menu-import-appflowy".to_string())
            .on_click(cx.listener(move |editor, _, _, cx| {
                editor.close_page_menu(cx);
                let source = ImportSource::WorkspaceBackup;
                editor.choose_import_files(source, ImportDestination::Under(page), cx);
            })),
            ("page-menu", 10),
            cx,
        );
        let from_anytype = self.with_menu_hover(
            menu::button_with_icon(
                "page-menu-import-anytype",
                ImportSource::ObjectBundle.logo_image(),
                "Anytype Import",
                Shortcut::None,
                cx,
            )
            .debug_selector(|| "page-menu-import-anytype".to_string())
            .on_click(cx.listener(move |editor, _, _, cx| {
                editor.close_page_menu(cx);
                let source = ImportSource::ObjectBundle;
                editor.choose_import_files(source, ImportDestination::Under(page), cx);
            })),
            ("page-menu", 11),
            cx,
        );
        let from_atelier = self.with_menu_hover(
            menu::button_with_icon(
                "page-menu-import-atelier",
                ImportSource::AtelierFile.logo_image(),
                "Atelier Import",
                Shortcut::None,
                cx,
            )
            .debug_selector(|| "page-menu-import-atelier".to_string())
            .on_click(cx.listener(move |editor, _, _, cx| {
                editor.close_page_menu(cx);
                let source = ImportSource::AtelierFile;
                editor.choose_import_files(source, ImportDestination::Under(page), cx);
            })),
            ("page-menu", 13),
            cx,
        );
        let export = self.with_menu_hover(export, ("page-menu", 6), cx);
        let page_history = self.with_menu_hover(page_history, ("page-menu", 12), cx);
        let copy = self.with_menu_hover(copy, ("page-menu", 0), cx);
        let new_tab = self.with_menu_hover(new_tab, ("page-menu", 9), cx);
        let import_here = self.with_menu_hover(import_here, ("page-menu", 5), cx);
        let duplicate = self.with_menu_hover(duplicate, ("page-menu", 1), cx);
        let rename = self.with_menu_hover(rename, ("page-menu", 2), cx);
        let favourite = self.with_menu_hover(favourite, ("page-menu", 11), cx);
        let move_to = self.with_menu_hover(move_to, ("page-menu", 3), cx);
        let move_to_bin = self.with_menu_hover(move_to_bin, ("page-menu", 4), cx);

        let read_only = self.is_read_only();
        let content = match shown {
            PageMenuPage::Main => menu::sections()
                .child(menu::title(title, cx))
                .child(
                    menu::group()
                        .child(new_tab)
                        .child(copy)
                        .when(!read_only, |group| {
                            group
                                .child(favourite)
                                .child(duplicate)
                                .child(rename)
                                .child(move_to)
                                // A database holds rows only: nothing to import under it.
                                .when(kind != DocumentKind::Database, |group| {
                                    group.child(import_here)
                                })
                        })
                        // Only ordinary pages have a history for now (ADR 0079).
                        .when(kind == DocumentKind::Page, |group| {
                            group.child(page_history)
                        })
                        .child(export),
                )
                .when(!read_only, |sections| {
                    sections
                        .child(menu::separator(cx))
                        .child(menu::group().child(move_to_bin))
                }),
            PageMenuPage::Import => menu::sections()
                .child(menu::group().child(back_line))
                .child(menu::separator(cx))
                .child(
                    menu::group()
                        .child(from_notion)
                        .child(from_obsidian)
                        .child(from_appflowy)
                        .child(from_anytype)
                        .child(from_atelier),
                ),
        };
        // Each page slides in on its own, whatever it replaces.
        let content = match slide {
            Some(from) => menu::slide_in(("page-menu-slide", shown as usize), from, content)
                .into_any_element(),
            None => content.into_any_element(),
        };
        let panel = menu::panel("page-menu", cx)
            .debug_selector(|| "page-menu".to_string())
            .child(self.popover_layers(cx))
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                editor.close_page_menu(cx);
            }))
            .child(content);
        Some(menu::at_position(position, menu::fade_in("page-menu-fade", panel)).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{BlockKind, Workspace};
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};

    /// Two top-level pages: "Today", then "Ideas" holding one paragraph.
    fn two_pages() -> (Workspace, DocumentId, DocumentId) {
        let mut workspace = Workspace::new();
        let today = workspace.create_page("Today");
        let ideas = workspace.create_page("Ideas");
        workspace.edit_page(ideas, |page| {
            page.blocks.push(atelier_core::Block::new(
                BlockKind::Paragraph,
                "Plant trees",
            ));
        });
        (workspace, today, ideas)
    }

    #[gpui::test]
    fn a_right_click_on_a_sidebar_row_opens_the_page_menu(cx: &mut TestAppContext) {
        let (workspace, today, ideas) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        cx.run_until_parked();
        let row = cx.debug_bounds("sidebar-row-1").expect("the row is drawn");
        cx.simulate_mouse_down(row.center(), MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(row.center(), MouseButton::Right, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert!(editor.has_page_menu_open_on(ideas));
            assert_eq!(
                editor.history.current_document(),
                today,
                "the page stays open"
            );
        });
        assert!(is_drawn("page-menu", cx));
    }

    #[gpui::test]
    fn delete_trashes_the_menus_page_even_with_the_cursor_in_the_text(cx: &mut TestAppContext) {
        let (workspace, today, ideas) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 5));
        cx.run_until_parked();
        let row = cx.debug_bounds("sidebar-row-1").expect("the row is drawn");
        cx.simulate_mouse_down(row.center(), MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(row.center(), MouseButton::Right, Modifiers::none());
        cx.simulate_keystrokes("backspace");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.trash(), [ideas]);
            assert_eq!(
                editor.page().blocks[0].text,
                "Today",
                "the title is untouched"
            );
            assert!(editor.page_menu.is_none(), "the menu closes");
        });
    }

    #[gpui::test]
    fn copy_puts_the_page_and_its_text_in_the_clipboard(cx: &mut TestAppContext) {
        let (workspace, today, _) = two_pages();
        let (_, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        click("sidebar-more-1", cx);
        click("page-menu-copy", cx);
        let clipboard = cx.update(|_, cx| cx.read_from_clipboard()).unwrap();
        let text = clipboard.text().unwrap();
        assert!(
            text.contains("Ideas") && text.contains("Plant trees"),
            "{text}"
        );
        assert!(clipboard.metadata().is_some(), "Atelier knows it is a page");
        assert!(!is_drawn("page-menu", cx), "the menu closes");
    }

    #[gpui::test]
    fn duplicating_many_rows_asks_whether_to_copy_them(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        for number in 0..=atelier_core::MANY_ROWS_TO_COPY {
            workspace
                .add_database_row(books, format!("Book {number}"))
                .unwrap();
        }
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("sidebar-more-0", cx);
        click("page-menu-duplicate", cx);
        // Nothing is copied before the answer.
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.root_documents().len(), 1);
        });
        click("duplicate-without-rows", cx);
        editor.update(cx, |editor, _| {
            let copy = editor.workspace.root_documents()[1];
            editor.workspace.open_database(copy);
            assert!(
                editor
                    .workspace
                    .database(copy)
                    .unwrap()
                    .source()
                    .rows()
                    .is_empty()
            );
        });
    }

    #[gpui::test]
    fn duplicate_puts_a_copy_after_the_page(cx: &mut TestAppContext) {
        let (workspace, today, ideas) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        click("sidebar-more-1", cx);
        click("page-menu-duplicate", cx);
        editor.read_with(cx, |editor, _| {
            let roots = editor.workspace.root_documents();
            assert_eq!(roots.len(), 3);
            assert_eq!(roots[1], ideas);
            let copy = editor.workspace.info(roots[2]).unwrap();
            assert_eq!(copy.title, "Ideas (copy)");
        });
    }

    #[gpui::test]
    fn a_button_lights_up_under_the_mouse_then_fades(cx: &mut TestAppContext) {
        let (workspace, today, _) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        click("sidebar-more-1", cx);
        let copy = cx.debug_bounds("page-menu-copy").unwrap().center();
        cx.simulate_mouse_move(copy, None, Modifiers::none());
        let lit = |editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| editor.menu_hover_amount(("page-menu", 0)))
        };
        assert_eq!(lit(&editor, cx), 1.);
        let duplicate = cx.debug_bounds("page-menu-duplicate").unwrap().center();
        cx.simulate_mouse_move(duplicate, None, Modifiers::none());
        let fading = lit(&editor, cx);
        assert!(
            fading > 0. && fading < 1.,
            "fading, not gone at once: {fading}"
        );
    }

    #[gpui::test]
    fn move_to_bin_is_lit_red_only_under_the_mouse(cx: &mut TestAppContext) {
        let (workspace, today, _) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        click("sidebar-more-1", cx);
        let bin_is_lit = |editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| {
                editor.menu_hover_amount(("page-menu", 4)) >= 1.
            })
        };
        let copy = cx.debug_bounds("page-menu-copy").unwrap().center();
        cx.simulate_mouse_move(copy, None, Modifiers::none());
        assert!(!bin_is_lit(&editor, cx));
        let bin = cx.debug_bounds("move-to-trash").unwrap().center();
        cx.simulate_mouse_move(bin, None, Modifiers::none());
        assert!(bin_is_lit(&editor, cx));
    }

    #[gpui::test]
    fn rename_opens_the_page_with_its_title_selected(cx: &mut TestAppContext) {
        let (workspace, today, ideas) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        click("sidebar-more-1", cx);
        click("page-menu-rename", cx);
        cx.simulate_input("Projects");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), ideas);
            assert_eq!(editor.workspace.info(ideas).unwrap().title, "Projects");
            assert!(editor.page_menu.is_none());
        });
    }

    #[gpui::test]
    fn move_to_opens_the_palette_for_the_menus_page(cx: &mut TestAppContext) {
        let (workspace, today, ideas) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        click("sidebar-more-1", cx);
        click("page-menu-move-to", cx);
        editor.read_with(cx, |editor, _| {
            assert!(
                editor.page_menu.is_none(),
                "the menu gives way to the palette"
            );
            assert!(editor.is_moving_a_page_with_the_palette());
        });
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.info(today).unwrap().children, [ideas]);
        });
    }

    /// Waits for a page of the menu to finish sliding in: until then it is
    /// shifted aside, out of the panel, where a click would miss it.
    fn wait_for_the_slide(editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(
                crate::theme::MENU_SLIDE_MS + 50,
            ));
        editor.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn import_turns_the_menu_into_the_list_of_services(cx: &mut TestAppContext) {
        let (workspace, today, ideas) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        click("sidebar-more-1", cx);
        assert!(!is_drawn("page-menu-import-notion", cx));
        click("page-menu-import", cx);
        assert!(is_drawn("page-menu", cx), "still the same menu");
        assert!(is_drawn("page-menu-import-notion", cx));
        assert!(is_drawn("page-menu-import-obsidian", cx));
        assert!(is_drawn("page-menu-import-appflowy", cx));
        assert!(is_drawn("page-menu-import-anytype", cx));
        assert!(is_drawn("page-menu-import-atelier", cx));
        assert!(!is_drawn("page-menu-copy", cx), "the first page gave way");
        editor.read_with(cx, |editor, _| {
            assert!(editor.has_page_menu_open_on(ideas));
        });
    }

    #[gpui::test]
    fn a_databases_menu_offers_no_import(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let today = workspace.create_page("Today");
        let books = workspace.create_database("Books");
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        click("sidebar-more-1", cx);
        editor.read_with(cx, |editor, _| {
            assert!(editor.has_page_menu_open_on(books));
        });
        assert!(!is_drawn("page-menu-import", cx));
    }

    #[gpui::test]
    fn the_back_line_brings_the_first_page_back(cx: &mut TestAppContext) {
        let (workspace, today, _) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        click("sidebar-more-1", cx);
        click("page-menu-import", cx);
        wait_for_the_slide(&editor, cx);
        click("page-menu-back", cx);
        assert!(is_drawn("page-menu-copy", cx));
        assert!(!is_drawn("page-menu-import-notion", cx));
    }

    #[gpui::test]
    fn the_pages_slide_in_from_the_side_they_come_from(cx: &mut TestAppContext) {
        let (workspace, today, _) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        let slide = |editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| editor.page_menu.unwrap().slide)
        };
        click("sidebar-more-1", cx);
        assert_eq!(slide(&editor, cx), None, "opening doesn't slide");
        click("page-menu-import", cx);
        assert_eq!(slide(&editor, cx), Some(menu::SlideFrom::Right));
        wait_for_the_slide(&editor, cx);
        click("page-menu-back", cx);
        assert_eq!(slide(&editor, cx), Some(menu::SlideFrom::Left));
    }

    #[gpui::test]
    fn a_menu_opened_again_starts_on_its_first_page(cx: &mut TestAppContext) {
        let (workspace, today, _) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        click("sidebar-more-1", cx);
        click("page-menu-import", cx);
        editor.update(cx, |editor, cx| {
            editor.close_page_menu(cx);
        });
        click("sidebar-more-1", cx);
        assert!(is_drawn("page-menu-copy", cx));
        assert!(!is_drawn("page-menu-import-notion", cx));
    }

    #[gpui::test]
    fn choosing_notion_closes_the_menu(cx: &mut TestAppContext) {
        let (workspace, today, _) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        click("sidebar-more-1", cx);
        click("page-menu-import", cx);
        wait_for_the_slide(&editor, cx);
        click("page-menu-import-notion", cx);
        editor.read_with(cx, |editor, _| assert!(editor.page_menu.is_none()));
    }
}
