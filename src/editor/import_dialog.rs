//! The import window: what "Import…" (Settings) and `/import` open. A tab
//! per app the notes can come from, each with an area to drop the export
//! on, or to click to choose it.
//!
//! The tabs are the [`ImportSource`]s; the import itself, its progress and
//! its report are in `import_screen`. Escape, a click outside or a started
//! import closes the window.

use atelier_core::ImportDestination;
use gpui::{
    AnyElement, Context, CursorStyle, ExternalPaths, FontWeight, Img, MouseButton, div, img,
    prelude::*, px, svg,
};

use super::import_screen::ImportSource;
use super::{Editor, displayed_title};
use crate::theme;

/// The width of the window, and the height of its drop area.
const DIALOG_WIDTH: f32 = 560.;
const DROP_AREA_HEIGHT: f32 = 220.;

/// The open import window.
pub(super) struct ImportDialog {
    /// The app whose tab is shown.
    pub(super) source: ImportSource,
    /// Where the import will go.
    pub(super) destination: ImportDestination,
}

impl ImportSource {
    /// The id tests find the tab by.
    fn tab_id(self) -> &'static str {
        match self {
            Self::HtmlExport => "import-tab-notion",
            Self::MarkdownFolder => "import-tab-obsidian",
            Self::WorkspaceBackup => "import-tab-appflowy",
            Self::ObjectBundle => "import-tab-anytype",
            Self::AtelierFile => "import-tab-atelier",
        }
    }

    /// The id of its card on the onboarding's import screen.
    pub(crate) fn onboarding_card_id(self) -> &'static str {
        match self {
            Self::HtmlExport => "onboarding-source-notion",
            Self::MarkdownFolder => "onboarding-source-obsidian",
            Self::WorkspaceBackup => "onboarding-source-appflowy",
            Self::ObjectBundle => "onboarding-source-anytype",
            Self::AtelierFile => "onboarding-source-atelier",
        }
    }

    /// The path of the app's logo, shown with its name.
    pub(crate) fn logo(self) -> &'static str {
        match self {
            Self::HtmlExport => "import-logos/html-export.png",
            Self::MarkdownFolder => "import-logos/markdown-folder.svg",
            Self::WorkspaceBackup => "import-logos/workspace-backup.svg",
            Self::ObjectBundle => "import-logos/object-bundle.svg",
            Self::AtelierFile => "import-logos/atelier-file.png",
        }
    }

    /// The path of the logo at twice the size, for the onboarding's cards.
    pub(crate) fn large_logo(self) -> &'static str {
        match self {
            Self::HtmlExport => "import-logos/large/html-export.png",
            Self::MarkdownFolder => "import-logos/large/markdown-folder.png",
            Self::WorkspaceBackup => "import-logos/large/workspace-backup.png",
            Self::ObjectBundle => "import-logos/large/object-bundle.png",
            Self::AtelierFile => "import-logos/large/atelier-file.png",
        }
    }

    /// The logo, at the size of a menu's icons.
    pub(super) fn logo_image(self) -> Img {
        img(self.logo()).size(px(theme::MENU_ICON_SIZE)).flex_none()
    }

    /// The name on its tab.
    pub(crate) fn app_name(self) -> &'static str {
        match self {
            Self::HtmlExport => "Notion",
            Self::MarkdownFolder => "Obsidian",
            Self::WorkspaceBackup => "AppFlowy",
            Self::ObjectBundle => "Anytype",
            Self::AtelierFile => "Atelier",
        }
    }

    /// How to get what the tab takes.
    pub(crate) fn instructions(self) -> &'static str {
        match self {
            Self::HtmlExport => {
                "In Notion, export your workspace or a page as HTML, with sub-pages and files."
            }
            Self::MarkdownFolder => {
                "Take your vault folder as it is, or compress it. Notes, links, files, \
                 boards and canvases are brought over."
            }
            Self::WorkspaceBackup => {
                "In AppFlowy, go to Settings, Manage data, then Backup, and take the .zip \
                 you get."
            }
            Self::ObjectBundle => {
                "In Anytype, export your space as Any-Block v2, with files, and take the \
                 .zip you get."
            }
            Self::AtelierFile => {
                "In Atelier, export a page or a whiteboard in the Atelier format, and take \
                 the .atelier file you get. Everything comes back as it was."
            }
        }
    }

    /// What the drop area asks for.
    fn drop_hint(self) -> &'static str {
        match self {
            Self::HtmlExport => "Drop the exported .zip files here",
            Self::MarkdownFolder => "Drop your vault folder or its .zip here",
            Self::WorkspaceBackup => "Drop the backup .zip here",
            Self::ObjectBundle => "Drop the exported .zip here",
            Self::AtelierFile => "Drop the .atelier file here",
        }
    }
}

impl Editor {
    /// Opens the import window, for an import going to `destination`.
    pub(super) fn open_import_dialog(
        &mut self,
        destination: ImportDestination,
        cx: &mut Context<Self>,
    ) {
        if self.is_read_only() {
            return;
        }
        if self.import.is_some() {
            self.show_notice("An import is already running");
            return;
        }
        self.close_fields(cx);
        self.import_dialog = Some(ImportDialog {
            source: ImportSource::HtmlExport,
            destination,
        });
        cx.notify();
    }

    /// Escape, or a click outside. Returns `false` when it wasn't open.
    pub(super) fn close_import_dialog(&mut self, cx: &mut Context<Self>) -> bool {
        if self.import_dialog.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    fn select_import_tab(&mut self, source: ImportSource, cx: &mut Context<Self>) {
        if let Some(dialog) = &mut self.import_dialog {
            dialog.source = source;
            cx.notify();
        }
    }

    /// The drop area was clicked: the system's file dialog takes over.
    fn choose_import_in_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(dialog) = self.import_dialog.take() {
            self.choose_import_files(dialog.source, dialog.destination, cx);
            cx.notify();
        }
    }

    /// Files dropped on the drop area. The window stays open when they are
    /// refused, to try others.
    pub(super) fn drop_on_import_dialog(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        let Some(dialog) = &self.import_dialog else {
            return;
        };
        let (source, destination) = (dialog.source, dialog.destination);
        self.start_import(source, paths.paths().to_vec(), destination, cx);
        if self.import.is_some() {
            self.import_dialog = None;
        }
        cx.notify();
    }

    /// The import window, when open.
    pub(super) fn render_import_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.import_dialog.as_ref()?;
        let source = dialog.source;
        let destination = match dialog.destination {
            ImportDestination::TopLevel => {
                "Everything is added at the top of your workspace.".to_string()
            }
            ImportDestination::Under(page) => {
                let title = self
                    .workspace
                    .info(page)
                    .map_or("", |info| info.title.as_str());
                format!("Everything is added under “{}”.", displayed_title(title))
            }
        };
        let muted = theme::palette(cx).text_muted;
        let tabs = div()
            .flex()
            .gap(px(20.))
            .border_b_1()
            .border_color(theme::palette(cx).stroke)
            .children(
                ImportSource::ALL
                    .into_iter()
                    .map(|tab| self.render_import_tab(tab, tab == source, cx)),
            );
        let drop_target = theme::palette(cx).drop_target();
        let drop_area = div()
            .id("import-drop-area")
            .debug_selector(|| "import-drop-area".to_string())
            .h(px(DROP_AREA_HEIGHT))
            .rounded(px(8.))
            .border_1()
            .border_dashed()
            .border_color(theme::palette(cx).stroke_strong)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(drop_target))
            .child(
                svg()
                    .path("icons/import.svg")
                    .size(px(24.))
                    .text_color(muted),
            )
            .child(div().text_size(px(15.)).child(source.drop_hint()))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(muted)
                    .child("or click to choose"),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|editor, _, _, cx| editor.choose_import_in_dialog(cx)))
            .on_drop(cx.listener(|editor, paths: &ExternalPaths, _, cx| {
                editor.drop_on_import_dialog(paths, cx);
            }));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                // Nothing under the window takes a click or a dropped file.
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme::palette(cx).backdrop)
                .child(
                    div()
                        .id("import-dialog")
                        .debug_selector(|| "import-dialog".to_string())
                        .occlude()
                        .w(px(DIALOG_WIDTH))
                        .p(px(20.))
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .bg(theme::palette(cx).surface)
                        .rounded(px(10.))
                        .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
                        .text_size(px(14.))
                        .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                            editor.close_import_dialog(cx);
                        }))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(16.))
                                .child("Import"),
                        )
                        .child(tabs)
                        .child(div().text_color(muted).child(source.instructions()))
                        .child(drop_area)
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(muted)
                                .child(destination),
                        ),
                )
                .into_any_element(),
        )
    }

    /// One tab: the app's logo and name, underlined when selected.
    fn render_import_tab(
        &self,
        source: ImportSource,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = source.tab_id();
        div()
            .id(id)
            .debug_selector(move || id.to_string())
            .flex()
            .items_center()
            .gap(px(6.))
            // The underline sits on the row's bottom border.
            .mb(px(-1.))
            .pb(px(6.))
            .border_b_2()
            .border_color(if is_selected {
                theme::palette(cx).text
            } else {
                gpui::transparent_black()
            })
            .text_color(if is_selected {
                theme::palette(cx).text
            } else {
                theme::palette(cx).text_muted
            })
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.text_color(theme::palette(cx).text))
            .child(source.logo_image())
            .child(source.app_name())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |editor, _, _, cx| editor.select_import_tab(source, cx)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};
    use atelier_core::{Caret, DocumentId, Workspace};
    use gpui::{AssetSource, Entity, TestAppContext, VisualTestContext};

    fn open(cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext, DocumentId) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(1, 0));
        (editor, cx, notes)
    }

    #[test]
    fn every_import_source_has_its_logo_in_the_app() {
        for source in ImportSource::ALL {
            let logo = crate::assets::Assets.load(source.logo()).unwrap();
            assert!(logo.is_some(), "{} is not shipped", source.logo());
            let large = crate::assets::Assets.load(source.large_logo()).unwrap();
            assert!(large.is_some(), "{} is not shipped", source.large_logo());
        }
    }

    #[gpui::test]
    fn slash_import_opens_the_window_for_the_open_page(cx: &mut TestAppContext) {
        let (editor, cx, notes) = open(cx);
        cx.simulate_input("/import");
        cx.simulate_keystrokes("enter");
        assert!(is_drawn("import-dialog", cx));
        editor.read_with(cx, |editor, _| {
            let dialog = editor.import_dialog.as_ref().unwrap();
            assert_eq!(dialog.destination, ImportDestination::Under(notes));
            assert_eq!(editor.page().blocks[1].text, "", "the query is gone");
        });
        click("import-tab-obsidian", cx);
        editor.read_with(cx, |editor, _| {
            let source = editor.import_dialog.as_ref().unwrap().source;
            assert_eq!(source, ImportSource::MarkdownFolder);
        });
        cx.simulate_keystrokes("escape");
        assert!(!is_drawn("import-dialog", cx));
    }

    #[gpui::test]
    fn a_folder_dropped_on_the_window_is_imported(cx: &mut TestAppContext) {
        let (editor, cx, _) = open(cx);
        let folder = std::env::temp_dir().join(format!("atelier-drop-{:?}", DocumentId::new()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("A.md"), "a").unwrap();
        editor.update(cx, |editor, cx| {
            editor.open_import_dialog(ImportDestination::TopLevel, cx);
            // Dropped on the wrong tab: refused, the window stays.
            let paths = ExternalPaths(vec![folder.clone()].into());
            editor.drop_on_import_dialog(&paths, cx);
            assert!(editor.import_dialog.is_some());
            assert!(editor.notice.is_some());
            editor.select_import_tab(ImportSource::MarkdownFolder, cx);
            editor.drop_on_import_dialog(&paths, cx);
            assert!(editor.import_dialog.is_none());
            assert!(editor.import.is_some());
            while !editor.work_on_import(cx) {}
        });
        std::fs::remove_dir_all(&folder).unwrap();
        editor.read_with(cx, |editor, _| {
            // The page that was there, the note, then the report.
            assert_eq!(editor.workspace.root_documents().len(), 3);
        });
    }
}
