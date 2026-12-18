//! Importing from another app (ADR 0024, step 5): choosing what to import
//! (exported `.zip` files, or a folder of notes), the progress at the bottom
//! of the sidebar, cancelling, and the way to the report.
//!
//! A whole workspace is imported from the Settings panel, to the top level;
//! a page and its sub-pages from a page's menu, under that page. The core's
//! `ImportJob` does the work a few milliseconds per frame, so the user
//! keeps working meanwhile; nothing reaches the tree until it ends, as one
//! undo step. While it runs, the page receiving it and that page's
//! ancestors can't be moved or deleted (`ImportJob::protects`).
//!
//! The report itself is a page the core writes (ADR 0062): once the import
//! ends, the bottom of the sidebar offers to open it in a new tab.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use atelier_core::{Actor, DocumentId, EditKind, ExportFiles, ImportDestination, ImportJob};
use gpui::{AnyElement, Context, CursorStyle, PathPromptOptions, Task, div, prelude::*, px};

use super::trash::Confirmation;
use super::{Editor, displayed_title};
use crate::theme;

/// How long the import works on each frame: the rest of the frame stays
/// for the interface.
const WORK_PER_FRAME: Duration = Duration::from_millis(8);

/// How often the import gets a slice of work.
const FRAME: Duration = Duration::from_millis(16);

/// What is being imported, which says what the user picks and how the core
/// reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ImportSource {
    /// The `.zip` files of an HTML export.
    HtmlExport,
    /// A folder of Markdown notes linked to each other, or a `.zip` of one.
    MarkdownFolder,
    /// A workspace backup: its `.zip`, or the folder it was unpacked into.
    WorkspaceBackup,
    /// A bundle of objects: its `.zip`, or the folder it was unpacked into.
    ObjectBundle,
    /// An Atelier file (`.atelier`), exported by Atelier itself.
    AtelierFile,
}

impl ImportSource {
    /// Every source, in the order of the import window's tabs.
    pub(crate) const ALL: [ImportSource; 5] = [
        Self::HtmlExport,
        Self::MarkdownFolder,
        Self::WorkspaceBackup,
        Self::ObjectBundle,
        Self::AtelierFile,
    ];

    /// Whether a folder can be picked, besides archives.
    pub(crate) fn takes_a_folder(self) -> bool {
        !matches!(self, Self::HtmlExport | Self::AtelierFile)
    }

    /// What the system's file dialog asks for.
    pub(crate) fn path_prompt(self) -> PathPromptOptions {
        PathPromptOptions {
            files: true,
            // A folder of notes or an unpacked backup is picked as it is;
            // an export is one or several archives.
            directories: self.takes_a_folder(),
            multiple: self == Self::HtmlExport,
            prompt: Some("Import".into()),
        }
    }
}

/// An import chosen but not started yet.
pub(crate) struct PendingImport {
    pub(crate) source: ImportSource,
    /// The `.zip` files or the folder chosen.
    pub(crate) paths: Vec<PathBuf>,
}

impl PendingImport {
    /// Opens what was chosen, ready to be imported to `destination`. Fails,
    /// saying why, when it isn't an export of the source.
    pub(crate) fn job(&self, destination: ImportDestination) -> Result<ImportJob, String> {
        let mut export = match self.source {
            ImportSource::HtmlExport | ImportSource::AtelierFile => ExportFiles::new(),
            // Archives among the files are attachments.
            ImportSource::MarkdownFolder
            | ImportSource::WorkspaceBackup
            | ImportSource::ObjectBundle => ExportFiles::keeping_inner_archives(),
        };
        for path in &self.paths {
            let added = if self.source.takes_a_folder() && path.is_dir() {
                export.add_folder(path)
            } else {
                export.add_zip_file(path)
            };
            added.map_err(|error| error.to_string())?;
        }
        let job = match self.source {
            ImportSource::HtmlExport => ImportJob::new(export, destination),
            ImportSource::MarkdownFolder => ImportJob::markdown_folder(export, destination),
            ImportSource::WorkspaceBackup => ImportJob::workspace_backup(export, destination),
            ImportSource::ObjectBundle => ImportJob::object_bundle(export, destination),
            ImportSource::AtelierFile => ImportJob::atelier_file(export, destination),
        };
        job.map_err(|error| error.to_string())
    }
}

/// An import running.
pub(super) struct ImportRun {
    job: ImportJob,
    /// Gives the job its slices of work; dropping it stops them.
    _ticks: Task<()>,
}

impl Editor {
    // --- Starting -------------------------------------------------------------

    /// The import window and a page's menu: asks for the
    /// `.zip` files or the folder of `source`, then starts.
    pub(super) fn choose_import_files(
        &mut self,
        source: ImportSource,
        destination: ImportDestination,
        cx: &mut Context<Self>,
    ) {
        if self.import.is_some() {
            self.show_notice("An import is already running");
            return;
        }
        let chosen_paths = cx.prompt_for_paths(source.path_prompt());
        cx.spawn(async move |editor, cx| {
            let Ok(Ok(Some(paths))) = chosen_paths.await else {
                return;
            };
            editor
                .update(cx, |editor, cx| {
                    editor.start_import(source, paths, destination, cx)
                })
                .ok();
        })
        .detach();
    }

    /// The import chosen during the onboarding, to the top level.
    pub(crate) fn import_on_opening(&mut self, chosen: PendingImport, cx: &mut Context<Self>) {
        self.start_import(chosen.source, chosen.paths, ImportDestination::TopLevel, cx);
    }

    /// Opens what was chosen and starts importing it.
    pub(super) fn start_import(
        &mut self,
        source: ImportSource,
        paths: Vec<PathBuf>,
        destination: ImportDestination,
        cx: &mut Context<Self>,
    ) {
        let job = match (PendingImport { source, paths }).job(destination) {
            Ok(job) => job,
            Err(error) => return self.show_notice(error),
        };
        self.import_report = None;
        let ticks = cx.spawn(async move |editor, cx| {
            loop {
                cx.background_executor().timer(FRAME).await;
                let finished = editor
                    .update(cx, |editor, cx| editor.work_on_import(cx))
                    .unwrap_or(true);
                if finished {
                    break;
                }
            }
        });
        self.import = Some(ImportRun { job, _ticks: ticks });
        cx.notify();
    }

    /// One slice of work; at the end, adds the import to the workspace as
    /// one undo step and keeps its report. Returns whether the import is
    /// over (finished or cancelled).
    pub(super) fn work_on_import(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(run) = &mut self.import else {
            return true;
        };
        let built = run
            .job
            .work(&mut self.workspace, Instant::now() + WORK_PER_FRAME);
        cx.notify();
        if !built {
            return false;
        }
        let Some(run) = self.import.take() else {
            return true;
        };
        // The import's own step: its changes are the import's, not the user's.
        let caret = self.page_caret();
        self.workspace
            .start_undo_step_as(Actor::Import, caret, EditKind::Other);
        let report = run.job.finish(&mut self.workspace);
        let web_covers = report.web_covers.clone();
        self.import_report = Some(report);
        self.fetch_imported_covers(web_covers, cx);
        true
    }

    // --- Cancelling and protecting --------------------------------------------

    /// The progress's "×": asks before stopping.
    fn ask_to_cancel_import(&mut self, cx: &mut Context<Self>) {
        self.ask_to_confirm(Confirmation::CancelImport, cx);
    }

    /// Stops the import: nothing of it reaches the workspace.
    pub(super) fn cancel_import(&mut self, cx: &mut Context<Self>) {
        self.import = None;
        cx.notify();
    }

    /// Whether `page` must stay where it is while an import runs: the page
    /// receiving it, or one of its ancestors. Says so in a notice.
    pub(super) fn refuses_for_import(&mut self, page: DocumentId) -> bool {
        let protected = self
            .import
            .as_ref()
            .is_some_and(|run| run.job.protects(&self.workspace, page));
        if protected {
            let title = self
                .workspace
                .info(page)
                .map_or("", |info| info.title.as_str());
            self.show_notice(format!(
                "“{}” is receiving an import: it can't be moved or deleted until the import ends",
                displayed_title(title)
            ));
        }
        protected
    }

    // --- The report ---------------------------------------------------------------

    /// "View report": opens the report's page in a new tab.
    fn open_import_report(&mut self, cx: &mut Context<Self>) {
        if let Some(page) = self
            .import_report
            .take()
            .and_then(|report| report.report_page)
        {
            self.open_in_new_tab(page, cx);
        }
    }

    /// The "×" of a finished import: forgets it. The report's page stays.
    fn dismiss_import_status(&mut self, cx: &mut Context<Self>) {
        self.import_report = None;
        cx.notify();
    }

    // --- Drawing ------------------------------------------------------------------

    /// At the bottom of the sidebar: the import's progress, or its end with
    /// a link to the report.
    pub(super) fn render_import_status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(run) = &self.import {
            let progress = run.job.progress();
            let share = if progress.total == 0 {
                0.
            } else {
                progress.done as f32 / progress.total as f32
            };
            return Some(
                div()
                    .id("import-progress")
                    .debug_selector(|| "import-progress".to_string())
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .text_size(px(12.))
                    .text_color(theme::palette(cx).text_muted)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(format!("Importing… {} / {}", progress.done, progress.total))
                            .child(
                                div()
                                    .id("import-cancel")
                                    .debug_selector(|| "import-cancel".to_string())
                                    .px(px(4.))
                                    .rounded(px(4.))
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(|style| style.bg(theme::palette(cx).hover))
                                    .child("×")
                                    .on_click(cx.listener(|editor, _, _, cx| {
                                        editor.ask_to_cancel_import(cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .h(px(3.))
                            .w_full()
                            .rounded(px(2.))
                            .bg(theme::palette(cx).stroke)
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative(share))
                                    .rounded(px(2.))
                                    .bg(theme::palette(cx).accent),
                            ),
                    )
                    .into_any_element(),
            );
        }
        let report = self.import_report.as_ref()?;
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .px(px(4.))
                .rounded(px(4.))
                .text_color(theme::palette(cx).text)
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(theme::palette(cx).hover))
                .child(label)
        };
        Some(
            div()
                .id("import-finished")
                .debug_selector(|| "import-finished".to_string())
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(12.))
                .text_color(theme::palette(cx).text_muted)
                .child(format!(
                    "Import finished: {} imported",
                    count_label(report.created.len(), "document")
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .children(report.report_page.map(|_| {
                            button("import-view-report", "View report").on_click(
                                cx.listener(|editor, _, _, cx| editor.open_import_report(cx)),
                            )
                        }))
                        .child(button("import-dismiss", "×").on_click(
                            cx.listener(|editor, _, _, cx| editor.dismiss_import_status(cx)),
                        )),
                )
                .into_any_element(),
        )
    }
}

/// "1 document", "16 documents".
fn count_label(count: usize, thing: &str) -> String {
    if count == 1 {
        format!("1 {thing}")
    } else {
        format!("{count} {thing}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};
    use atelier_core::{
        Block, BlockId, BlockKind, Caret, TextStyle, Workspace, block_address, document_address,
        linked_document,
    };
    use gpui::TestAppContext;

    /// A test export of the core repository, cloned next to this one.
    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../atelier-core/tests/fixtures/notion")
            .join(name)
    }

    /// Gives the import every slice of work it needs.
    fn work_to_the_end(editor: &mut Editor, cx: &mut Context<Editor>) {
        while !editor.work_on_import(cx) {}
    }

    #[gpui::test]
    fn a_workspace_import_shows_its_progress_then_its_report(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.start_import(
                ImportSource::HtmlExport,
                vec![fixture("workspace.zip")],
                ImportDestination::TopLevel,
                cx,
            );
        });
        cx.run_until_parked();
        assert!(is_drawn("import-progress", cx));
        editor.update(cx, work_to_the_end);
        cx.run_until_parked();
        assert!(is_drawn("import-finished", cx));
        editor.read_with(cx, |editor, _| {
            // The page that was there, eight imported, then the report.
            assert_eq!(editor.workspace.root_documents().len(), 10);
            assert_eq!(editor.workspace.validate(), Ok(()));
        });
        let report_page = editor.read_with(cx, |editor, _| {
            editor.import_report.as_ref().unwrap().report_page.unwrap()
        });
        click("import-view-report", cx);
        assert!(!is_drawn("import-finished", cx));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.tabs.count(), 2, "the report has its own tab");
            assert_eq!(editor.pane.shown_page, report_page);
        });
    }

    #[gpui::test]
    fn a_finished_import_can_be_dismissed_and_keeps_its_report(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.start_import(
                ImportSource::HtmlExport,
                vec![fixture("workspace.zip")],
                ImportDestination::TopLevel,
                cx,
            );
            work_to_the_end(editor, cx);
        });
        cx.run_until_parked();
        let report_page = editor.read_with(cx, |editor, _| {
            editor.import_report.as_ref().unwrap().report_page.unwrap()
        });
        click("import-dismiss", cx);
        assert!(!is_drawn("import-finished", cx));
        editor.read_with(cx, |editor, _| {
            assert!(editor.workspace.info(report_page).is_some());
        });
    }

    #[gpui::test]
    fn a_page_link_of_the_report_opens_the_page(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.start_import(
                ImportSource::HtmlExport,
                vec![fixture("workspace.zip")],
                ImportDestination::TopLevel,
                cx,
            );
            work_to_the_end(editor, cx);
            editor.open_import_report(cx);
            let (url, page) = editor
                .page()
                .blocks
                .iter()
                .flat_map(|block| &block.marks)
                .find_map(|mark| match &mark.style {
                    TextStyle::Link { url } => Some((url.clone(), linked_document(url)?)),
                    _ => None,
                })
                .expect("the report links to a page");
            editor.open_link(&url, cx);
            assert_eq!(editor.pane.shown_page, page);
        });
        assert_eq!(cx.opened_url(), None, "the browser is left alone");
    }

    /// A page whose second block hides in a closed toggle.
    fn page_with_a_hidden_block(workspace: &mut Workspace) -> (DocumentId, BlockId) {
        let page = workspace.create_page("Trip");
        let blocks = [
            Block::new(BlockKind::Toggle { open: false }, "Plans"),
            Block::new(BlockKind::Paragraph, "Day 1").at_depth(1),
        ];
        let hidden = blocks[1].id;
        workspace.edit_page(page, |page| page.blocks.extend(blocks));
        (page, hidden)
    }

    #[gpui::test]
    fn a_link_to_a_block_opens_its_toggle_and_flashes_it(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (page, block) = page_with_a_hidden_block(&mut workspace);
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.open_link(&block_address(page, block), cx);
            assert_eq!(editor.pane.shown_page, page);
            let index = editor
                .page()
                .blocks
                .iter()
                .position(|kept| kept.id == block)
                .unwrap();
            assert!(!editor.page().is_hidden(index), "the toggle opened");
            assert_eq!(editor.pane.caret, Caret::new(index, 0));
            assert_eq!(editor.flashed_block(), Some(block));
        });
    }

    #[gpui::test]
    fn a_link_to_a_block_opens_in_a_new_tab_with_the_modifier(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (page, block) = page_with_a_hidden_block(&mut workspace);
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.press_wants_new_tab = true;
            editor.open_link(&block_address(page, block), cx);
            assert_eq!(editor.tabs.count(), 2);
            assert_eq!(editor.flashed_block(), Some(block));
        });
    }

    #[gpui::test]
    fn a_link_to_a_block_that_is_gone_opens_the_page_and_says_so(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let page = workspace.create_page("Trip");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.open_link(&block_address(page, BlockId::new()), cx);
            assert_eq!(editor.pane.shown_page, page);
            assert!(editor.notice.is_some());
        });
    }

    #[gpui::test]
    fn a_link_to_a_page_in_the_bin_says_so(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let gone = workspace.create_page("Gone");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.move_page_to_trash(gone, cx);
            editor.notice = None;
            editor.open_link(&document_address(gone), cx);
            assert_eq!(editor.pane.shown_page, notes);
            assert!(editor.notice.is_some());
        });
    }

    #[gpui::test]
    fn one_undo_takes_the_whole_import_back(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.start_import(
                ImportSource::HtmlExport,
                vec![fixture("sample-page.zip")],
                ImportDestination::TopLevel,
                cx,
            );
            work_to_the_end(editor, cx);
        });
        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.root_documents(), [notes]);
        });
    }

    #[gpui::test]
    fn the_page_receiving_an_import_cant_be_moved_to_the_bin(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.start_import(
                ImportSource::HtmlExport,
                vec![fixture("sample-page.zip")],
                ImportDestination::Under(notes),
                cx,
            );
            editor.move_page_to_trash(notes, cx);
            assert!(!editor.workspace.is_in_trash(notes));
            assert!(editor.notice.is_some());
            work_to_the_end(editor, cx);
            // The import landed under it; once over, the page is free again.
            // What was imported, then the report.
            assert_eq!(editor.workspace.info(notes).unwrap().children.len(), 2);
            editor.move_page_to_trash(notes, cx);
            assert!(editor.workspace.is_in_trash(notes));
        });
    }

    #[gpui::test]
    fn stopping_an_import_asks_first_and_adds_nothing(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.start_import(
                ImportSource::HtmlExport,
                vec![fixture("workspace.zip")],
                ImportDestination::TopLevel,
                cx,
            );
        });
        cx.run_until_parked();
        click("import-cancel", cx);
        assert!(is_drawn("confirm-cancel-import", cx));
        click("confirm-cancel-import", cx);
        assert!(!is_drawn("import-progress", cx));
        editor.read_with(cx, |editor, _| {
            assert!(editor.import.is_none());
            assert_eq!(editor.workspace.root_documents(), [notes]);
        });
    }

    #[gpui::test]
    fn a_file_that_is_not_an_export_is_refused_with_a_notice(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            let not_an_archive = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
            editor.start_import(
                ImportSource::HtmlExport,
                vec![not_an_archive],
                ImportDestination::TopLevel,
                cx,
            );
            assert!(editor.import.is_none());
            assert!(editor.notice.is_some());
        });
    }

    #[gpui::test]
    fn a_folder_of_notes_is_imported(cx: &mut TestAppContext) {
        let folder = std::env::temp_dir().join(format!("atelier-notes-{:?}", DocumentId::new()));
        std::fs::create_dir_all(folder.join("Trips")).unwrap();
        std::fs::write(folder.join("Trips/Kyoto.md"), "See [[Packing]]").unwrap();
        std::fs::write(folder.join("Packing.md"), "- socks").unwrap();
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.start_import(
                ImportSource::MarkdownFolder,
                vec![folder.clone()],
                ImportDestination::Under(notes),
                cx,
            );
            work_to_the_end(editor, cx);
        });
        std::fs::remove_dir_all(&folder).unwrap();
        editor.read_with(cx, |editor, _| {
            // "Packing", the folder "Trips" and the report, under the page
            // chosen.
            assert_eq!(editor.workspace.info(notes).unwrap().children.len(), 3);
            assert_eq!(editor.workspace.validate(), Ok(()));
        });
    }

    #[gpui::test]
    fn the_import_chosen_at_first_launch_runs_at_the_top_level(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let welcome = workspace.create_page("Welcome");
        let top_level = workspace.root_documents().len();
        let (editor, cx) = open_editor_on(cx, workspace, welcome, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            let chosen = PendingImport {
                source: ImportSource::HtmlExport,
                paths: vec![fixture("sample-page.zip")],
            };
            editor.import_on_opening(chosen, cx);
            work_to_the_end(editor, cx);
        });
        editor.read_with(cx, |editor, _| {
            assert!(editor.workspace.root_documents().len() > top_level);
            assert_eq!(editor.workspace.validate(), Ok(()));
        });
    }

    #[gpui::test]
    fn a_workspace_backup_is_imported(cx: &mut TestAppContext) {
        let folder = std::env::temp_dir().join(format!("atelier-backup-{:?}", DocumentId::new()));
        std::fs::create_dir_all(&folder).unwrap();
        let index = r#"{"workspace_id": "w", "views": {"a": {"name": "Trips",
            "parent_id": "w", "collab_object_id": "a"}}}"#;
        std::fs::write(folder.join("relation_map.json"), index).unwrap();
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.start_import(
                ImportSource::WorkspaceBackup,
                vec![folder.clone()],
                ImportDestination::Under(notes),
                cx,
            );
            work_to_the_end(editor, cx);
        });
        std::fs::remove_dir_all(&folder).unwrap();
        editor.read_with(cx, |editor, _| {
            // "Trips" and the report.
            assert_eq!(editor.workspace.info(notes).unwrap().children.len(), 2);
            assert_eq!(editor.workspace.validate(), Ok(()));
        });
    }

    #[gpui::test]
    fn an_object_bundle_is_imported(cx: &mut TestAppContext) {
        let folder = std::env::temp_dir().join(format!("atelier-bundle-{:?}", DocumentId::new()));
        std::fs::create_dir_all(folder.join("objects")).unwrap();
        std::fs::write(folder.join("index.json"), r#"{"formatVersion": "2.0"}"#).unwrap();
        let object = r#"{"id": "a", "type": "Page", "properties": {"Name": "Trips"}}"#;
        std::fs::write(folder.join("objects/a.json"), object).unwrap();
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.start_import(
                ImportSource::ObjectBundle,
                vec![folder.clone()],
                ImportDestination::Under(notes),
                cx,
            );
            work_to_the_end(editor, cx);
        });
        std::fs::remove_dir_all(&folder).unwrap();
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.info(notes).unwrap().children.len(), 1);
            assert_eq!(editor.workspace.validate(), Ok(()));
        });
    }
}
