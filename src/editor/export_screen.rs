//! Exporting (ADR 0032 in the docs repository): the window choosing the
//! format, the folder, the progress at the bottom of the sidebar, and the
//! end.
//!
//! "Export…" comes from a document's menu (that document with everything
//! it holds), from the cards' menu on a whiteboard (the selected cards'
//! documents), and from the Settings panel (the whole workspace). The
//! window says, before anything is written, that **an export isn't
//! encrypted**. The core's `ExportJob` then writes a few documents per
//! frame, so the user keeps working; the folder gets its name only once
//! whole.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use atelier_core::{ATELIER_FILE_EXTENSION, DocumentId, ExportFormat, ExportJob};
use gpui::{AnyElement, Context, CursorStyle, FontWeight, Task, div, prelude::*, px};

use super::{Editor, displayed_title};
use crate::theme;

/// How long the export works on each frame: the rest stays for the
/// interface.
const WORK_PER_FRAME: Duration = Duration::from_millis(8);

/// How often the export gets a slice of work.
const FRAME: Duration = Duration::from_millis(16);

/// The window asking how to export, while open.
pub(super) struct ExportDialog {
    /// The documents exported, with everything they hold.
    roots: Vec<DocumentId>,
    /// What is exported, for the window's title and the folder's name.
    label: String,
    /// The format chosen.
    pub(super) format: ExportFormat,
}

/// An export running.
pub(super) struct ExportRun {
    job: ExportJob,
    /// Gives the job its slices of work; dropping it stops them.
    _ticks: Task<()>,
}

impl Editor {
    // --- The window -----------------------------------------------------------

    /// "Export…" in a document's menu: that document and what it holds.
    pub(super) fn open_export_dialog_for_document(
        &mut self,
        document: DocumentId,
        cx: &mut Context<Self>,
    ) {
        let title = self
            .workspace
            .info(document)
            .map_or("", |info| info.title.as_str());
        let label = displayed_title(title).to_string();
        self.open_export_dialog(vec![document], label, cx);
    }

    /// "Export…" in the cards' menu: the selected cards' documents.
    pub(super) fn open_export_dialog_for_documents(
        &mut self,
        documents: Vec<DocumentId>,
        cx: &mut Context<Self>,
    ) {
        if let [document] = documents.as_slice() {
            return self.open_export_dialog_for_document(*document, cx);
        }
        let label = format!("{} documents", documents.len());
        self.open_export_dialog(documents, label, cx);
    }

    /// "Export workspace…" in the Settings panel.
    pub(super) fn open_export_dialog_for_workspace(&mut self, cx: &mut Context<Self>) {
        let roots = self.workspace.root_documents().to_vec();
        let label = self.displayed_workspace_name().to_string();
        self.open_export_dialog(roots, label, cx);
    }

    fn open_export_dialog(
        &mut self,
        roots: Vec<DocumentId>,
        label: String,
        cx: &mut Context<Self>,
    ) {
        if self.export.is_some() {
            self.show_notice("An export is already running");
            return cx.notify();
        }
        self.close_fields(cx);
        self.export_dialog = Some(ExportDialog {
            roots,
            label,
            format: ExportFormat::Markdown,
        });
        cx.notify();
    }

    /// A format choice in the window.
    pub(super) fn choose_export_format(&mut self, format: ExportFormat, cx: &mut Context<Self>) {
        if let Some(dialog) = &mut self.export_dialog {
            dialog.format = format;
            cx.notify();
        }
    }

    /// "Cancel", Escape or a click outside the window.
    pub(super) fn close_export_dialog(&mut self, cx: &mut Context<Self>) -> bool {
        if self.export_dialog.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// "Export…" in the window: asks where, then starts.
    pub(super) fn choose_export_folder(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.export_dialog.take() else {
            return;
        };
        let suggested_name = suggested_name(&dialog.label, dialog.format);
        let starting_folder = default_export_folder();
        let chosen = cx.prompt_for_new_path(&starting_folder, Some(&suggested_name));
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return;
            };
            editor
                .update(cx, |editor, cx| editor.start_export(dialog, path, cx))
                .ok();
        })
        .detach();
    }

    // --- Running --------------------------------------------------------------

    /// Starts writing the export into the folder `destination`.
    pub(super) fn start_export(
        &mut self,
        dialog: ExportDialog,
        destination: PathBuf,
        cx: &mut Context<Self>,
    ) {
        // The export reads saved images and files: everything saved first.
        self.save_now();
        let job = match ExportJob::new(&self.workspace, &dialog.roots, dialog.format, &destination)
        {
            Ok(job) => job,
            Err(error) => {
                self.show_notice(format!("The export can't start: {error}"));
                return cx.notify();
            }
        };
        self.export_report = None;
        let ticks = cx.spawn(async move |editor, cx| {
            loop {
                cx.background_executor().timer(FRAME).await;
                let finished = editor
                    .update(cx, |editor, cx| editor.work_on_export(cx))
                    .unwrap_or(true);
                if finished {
                    break;
                }
            }
        });
        self.export = Some(ExportRun { job, _ticks: ticks });
        cx.notify();
    }

    /// One slice of work; at the end, names the folder and keeps the
    /// report. Returns whether the export is over.
    pub(super) fn work_on_export(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(run) = &mut self.export else {
            return true;
        };
        let worked = run
            .job
            .work(&mut self.workspace, Instant::now() + WORK_PER_FRAME);
        cx.notify();
        match worked {
            Ok(false) => false,
            Ok(true) => {
                let Some(run) = self.export.take() else {
                    return true;
                };
                match run.job.finish() {
                    Ok(report) => {
                        log::info!(
                            "exported {} documents to {}",
                            report.documents,
                            report.folder.display()
                        );
                        self.export_report = Some(report);
                    }
                    Err(error) => self.show_notice(format!("The export failed: {error}")),
                }
                true
            }
            Err(error) => {
                if let Some(run) = self.export.take() {
                    let _ = run.job.cancel();
                }
                self.show_notice(format!("The export failed: {error}"));
                true
            }
        }
    }

    /// The progress's "×": stops, and removes what was written.
    pub(super) fn cancel_export(&mut self, cx: &mut Context<Self>) {
        if let Some(run) = self.export.take()
            && let Err(error) = run.job.cancel()
        {
            log::warn!("cancelling the export: {error}");
        }
        cx.notify();
    }

    /// "Show in Finder" once finished.
    fn show_export(&mut self, cx: &mut Context<Self>) {
        if let Some(report) = &self.export_report {
            cx.reveal_path(&report.folder);
        }
    }

    /// The "×" once finished.
    fn dismiss_export_report(&mut self, cx: &mut Context<Self>) {
        self.export_report = None;
        cx.notify();
    }

    // --- Drawing --------------------------------------------------------------

    /// The window asking how to export, over everything.
    pub(super) fn render_export_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.export_dialog.as_ref()?;
        let format_choice = |format: ExportFormat, id: &'static str, details: &'static str| {
            let is_chosen = dialog.format == format;
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .p(px(10.))
                .rounded(px(6.))
                .border_1()
                .border_color(if is_chosen {
                    theme::palette(cx).accent
                } else {
                    theme::palette(cx).stroke
                })
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(theme::palette(cx).hover))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format_name(format)),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::palette(cx).text_muted)
                        .child(details),
                )
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.choose_export_format(format, cx);
                }))
        };
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .px(px(12.))
                .py(px(6.))
                .rounded(px(6.))
                .cursor(CursorStyle::PointingHand)
                .child(label)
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
                .bg(theme::palette(cx).backdrop)
                .child(
                    div()
                        .id("export-dialog")
                        .debug_selector(|| "export-dialog".to_string())
                        .occlude()
                        .w(px(420.))
                        .p(px(20.))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .bg(theme::palette(cx).surface)
                        .rounded(px(10.))
                        .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
                        .text_size(px(14.))
                        .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                            editor.close_export_dialog(cx);
                        }))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(16.))
                                .child(format!("Export “{}”", dialog.label)),
                        )
                        .child(
                            div()
                                .text_color(theme::palette(cx).text_muted)
                                .child("With everything it holds, and its images and files. Pages in the Bin are left out."),
                        )
                        .child(format_choice(
                            ExportFormat::Markdown,
                            "export-format-markdown",
                            "Text files for any editor, Obsidian included. Databases also as CSV, for spreadsheets.",
                        ))
                        .child(format_choice(
                            ExportFormat::Html,
                            "export-format-html",
                            "Web pages that open in any browser, offline.",
                        ))
                        .child(format_choice(
                            ExportFormat::Atelier,
                            "export-format-atelier",
                            "One file to import into Atelier, here or on another computer, with nothing lost.",
                        ))
                        .child(
                            div()
                                .id("export-not-encrypted")
                                .debug_selector(|| "export-not-encrypted".to_string())
                                .text_color(theme::palette(cx).danger)
                                .child("Exported files are not encrypted: anyone who can open this folder can read them."),
                        )
                        .child(
                            div()
                                .mt(px(4.))
                                .flex()
                                .justify_end()
                                .gap(px(8.))
                                .child(
                                    button("export-cancel", "Cancel")
                                        .hover(|style| style.bg(theme::palette(cx).hover))
                                        .on_click(cx.listener(|editor, _, _, cx| {
                                            editor.close_export_dialog(cx);
                                        })),
                                )
                                .child(
                                    button("export-choose-folder", "Export…")
                                        .bg(theme::palette(cx).cta)
                                        .text_color(theme::palette(cx).cta_text)
                                        .on_click(cx.listener(|editor, _, _, cx| {
                                            editor.choose_export_folder(cx);
                                        })),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// At the bottom of the sidebar: the export's progress, or its end.
    pub(super) fn render_export_status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let small_button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .px(px(4.))
                .rounded(px(4.))
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(theme::palette(cx).hover))
                .child(label)
        };
        let line = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(4.))
            .text_size(px(12.))
            .text_color(theme::palette(cx).text_muted);
        if let Some(run) = &self.export {
            let progress = run.job.progress();
            return Some(
                line.id("export-progress")
                    .debug_selector(|| "export-progress".to_string())
                    .child(format!("Exporting… {} / {}", progress.done, progress.total))
                    .child(
                        small_button("export-stop", "×")
                            .on_click(cx.listener(|editor, _, _, cx| editor.cancel_export(cx))),
                    )
                    .into_any_element(),
            );
        }
        let report = self.export_report.as_ref()?;
        Some(
            line.id("export-finished")
                .debug_selector(|| "export-finished".to_string())
                .child(format!(
                    "Exported: {} {}",
                    report.documents,
                    if report.documents == 1 {
                        "document"
                    } else {
                        "documents"
                    }
                ))
                .child(
                    div()
                        .flex()
                        .text_color(theme::palette(cx).text)
                        .child(
                            small_button("export-show", "Show in Finder")
                                .on_click(cx.listener(|editor, _, _, cx| editor.show_export(cx))),
                        )
                        .child(small_button("export-dismiss", "×").on_click(
                            cx.listener(|editor, _, _, cx| editor.dismiss_export_report(cx)),
                        )),
                )
                .into_any_element(),
        )
    }
}

/// The name of a format, as the window shows it.
fn format_name(format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::Markdown => "Markdown",
        ExportFormat::Html => "HTML",
        ExportFormat::Atelier => "Atelier",
    }
}

/// What the save dialog proposes: a folder named after the document and
/// the format, or for an Atelier file, the document's name and extension.
fn suggested_name(label: &str, format: ExportFormat) -> String {
    match format {
        ExportFormat::Atelier => format!("{}.{ATELIER_FILE_EXTENSION}", folder_name(label)),
        ExportFormat::Markdown | ExportFormat::Html => {
            format!("{} ({})", folder_name(label), format_name(format))
        }
    }
}

/// A title made into a folder name: no `/` nor `:` (the macOS Finder
/// shows `:` as `/`).
fn folder_name(label: &str) -> String {
    label.replace(['/', ':', '\\'], " ").trim().to_string()
}

/// Where the folder dialog starts: the Downloads folder, or the home
/// folder.
fn default_export_folder() -> PathBuf {
    let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from);
    let downloads = home.join("Downloads");
    if downloads.is_dir() { downloads } else { home }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Block, BlockKind, Caret, Workspace};
    use gpui::TestAppContext;

    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};

    #[gpui::test]
    fn the_page_takes_no_typing_under_the_export_window(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let trip = workspace.create_page("Trip");
        workspace.edit_page(trip, |page| {
            page.blocks[1] = Block::new(BlockKind::Paragraph, "text");
        });
        let (editor, cx) = open_editor_on(cx, workspace, trip, Caret::new(1, 4));
        editor.update(cx, |editor, cx| {
            editor.open_export_dialog_for_document(trip, cx)
        });
        cx.run_until_parked();
        cx.simulate_input("abc");
        cx.simulate_keystrokes("backspace enter secondary-alt-1");
        editor.read_with(cx, |editor, _| {
            let blocks = &editor.page().blocks;
            assert_eq!(blocks.len(), 2);
            assert_eq!(blocks[1].text, "text");
            assert_eq!(blocks[1].kind, BlockKind::Paragraph);
        });
        cx.simulate_keystrokes("escape");
        assert!(!is_drawn("export-dialog", cx), "Escape closes it");
        cx.simulate_input("!");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[1].text, "text!");
        });
    }

    #[gpui::test]
    fn the_export_window_says_the_files_are_not_encrypted(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let trip = workspace.create_page("Trip");
        let (editor, cx) = open_editor_on(cx, workspace, trip, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.open_export_dialog_for_document(trip, cx)
        });
        cx.run_until_parked();
        assert!(is_drawn("export-dialog", cx));
        assert!(is_drawn("export-not-encrypted", cx));
        click("export-format-html", cx);
        editor.update(cx, |editor, _| {
            assert_eq!(
                editor.export_dialog.as_ref().unwrap().format,
                ExportFormat::Html
            );
        });
        click("export-cancel", cx);
        assert!(!is_drawn("export-dialog", cx));
    }

    #[gpui::test]
    fn an_export_runs_a_slice_per_frame_and_tells_its_end(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let trip = workspace.create_page("Trip");
        workspace.create_sub_page(trip, 1, "Temples").unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, trip, Caret::new(0, 0));
        let folder = tempfile::tempdir().unwrap();
        let destination = folder.path().join("Trip (Markdown)");
        editor.update(cx, |editor, cx| {
            editor.open_export_dialog_for_document(trip, cx);
            let dialog = editor.export_dialog.take().unwrap();
            editor.start_export(dialog, destination.clone(), cx);
        });
        assert!(is_drawn("export-progress", cx));
        editor.update(cx, |editor, cx| while !editor.work_on_export(cx) {});
        cx.run_until_parked();
        assert!(is_drawn("export-finished", cx));
        assert!(destination.join("Trip.md").exists());
        assert!(destination.join("Trip/Temples.md").exists());
        click("export-dismiss", cx);
        assert!(!is_drawn("export-finished", cx));
    }

    #[test]
    fn an_atelier_file_is_proposed_under_the_document_s_name() {
        assert_eq!(
            suggested_name("Trip: Japan", ExportFormat::Atelier),
            "Trip  Japan.atelier"
        );
        assert_eq!(suggested_name("Trip", ExportFormat::Html), "Trip (HTML)");
    }

    #[gpui::test]
    fn an_atelier_file_export_writes_one_file_that_imports_back(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let trip = workspace.create_page("Trip");
        workspace.create_sub_page(trip, 1, "Temples").unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, trip, Caret::new(0, 0));
        let folder = tempfile::tempdir().unwrap();
        let destination = folder.path().join("Trip.atelier");
        editor.update(cx, |editor, cx| {
            editor.open_export_dialog_for_document(trip, cx);
        });
        cx.run_until_parked();
        click("export-format-atelier", cx);
        editor.update(cx, |editor, cx| {
            let dialog = editor.export_dialog.take().unwrap();
            assert_eq!(dialog.format, ExportFormat::Atelier);
            editor.start_export(dialog, destination.clone(), cx);
            while !editor.work_on_export(cx) {}
        });
        assert!(destination.is_file());

        let mut export = atelier_core::ExportFiles::new();
        export.add_zip_file(&destination).unwrap();
        let job = atelier_core::ImportJob::atelier_file(
            export,
            atelier_core::ImportDestination::TopLevel,
        )
        .unwrap();
        let mut other = Workspace::new();
        let report = job.finish(&mut other);
        assert_eq!(report.created.len(), 2);
    }

    #[gpui::test]
    fn a_stopped_export_leaves_nothing(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let trip = workspace.create_page("Trip");
        workspace.create_sub_page(trip, 1, "Temples").unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, trip, Caret::new(0, 0));
        let folder = tempfile::tempdir().unwrap();
        editor.update(cx, |editor, cx| {
            editor.open_export_dialog_for_document(trip, cx);
            let dialog = editor.export_dialog.take().unwrap();
            editor.start_export(dialog, folder.path().join("Export"), cx);
        });
        click("export-stop", cx);
        assert!(!is_drawn("export-progress", cx));
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    }
}
