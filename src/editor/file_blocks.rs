//! Files attached to a page (`BlockKind::File`): a paperclip, the file's
//! name and size, then "Open" and "Save a copy…".
//!
//! The file itself is kept encrypted in the workspace (`Workspace::add_file`).
//! - "Open" writes a decrypted copy in a folder of the system's temporary
//!   folder and opens it with the system's app for its kind. That folder is
//!   emptied when the app quits, so decrypted copies don't stay around
//!   between sessions; launching empties it too, in case the app crashed.
//! - "Save a copy…" asks where to save it, then writes it there.
//!
//! `/file` asks for a file; files dropped on a block go below it (see
//! `image_blocks`, which places images and files alike).

use std::path::{Path, PathBuf};

use atelier_core::{AssetId, DocumentId, PendingAsset};
use gpui::{AnyElement, Context, CursorStyle, FontWeight, div, prelude::*, px};

use super::Editor;
use super::table::ui_icon;
use crate::theme;

/// The folder, inside the system's temporary folder, where opened files
/// are written.
fn opened_files_folder() -> PathBuf {
    let folder = std::env::temp_dir().join("atelier-opened-files");
    // Tests run side by side and each editor empties the folder as it starts
    // and quits: one folder per test thread keeps them apart.
    #[cfg(test)]
    let folder = folder.with_file_name(format!(
        "atelier-opened-files-test-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    folder
}

/// Empties the folder of opened files: when the app quits, and when it
/// starts, for copies a crash left behind (otherwise the folder is already
/// gone, and checking costs nothing).
pub(super) fn forget_opened_files() {
    let _ = std::fs::remove_dir_all(opened_files_folder());
}

/// Reads `pending` and writes it at `path` (creating its folder): what
/// "Open" and "Save a copy…" do off the interface's thread, since a large
/// file takes a moment to read from the encrypted workspace.
pub(super) fn write_file_copy(pending: PendingAsset, path: &Path) -> Result<(), String> {
    let bytes = pending
        .read()
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "the file can't be read".to_string())?;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    std::fs::write(path, &bytes).map_err(|error| error.to_string())
}

/// A size in bytes, as people read it: `512 B`, `12 KB`, `3.4 MB`.
pub(super) fn readable_size(size: u64) -> String {
    const KILOBYTE: f64 = 1024.;
    let size = size as f64;
    if size < KILOBYTE {
        format!("{size} B")
    } else if size < KILOBYTE * KILOBYTE {
        format!("{:.0} KB", size / KILOBYTE)
    } else {
        format!("{:.1} MB", size / (KILOBYTE * KILOBYTE))
    }
}

/// A file name safe to write: no folder separators, never empty.
pub(super) fn safe_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' => '_',
            other => other,
        })
        .collect();
    let trimmed = cleaned.trim().trim_start_matches('.');
    if trimmed.is_empty() {
        "File".to_string()
    } else {
        trimmed.to_string()
    }
}

impl Editor {
    /// "Open": writes a decrypted copy of the file in the folder of opened
    /// files (read and written off the interface's thread), and opens it
    /// with the system's app.
    pub(super) fn open_block_file(&mut self, file: AssetId, name: String, cx: &mut Context<Self>) {
        let pending = self.workspace.pending_asset(file);
        let path = opened_files_folder()
            .join(file.0.to_string())
            .join(safe_file_name(&name));
        let written = cx.background_executor().spawn({
            let path = path.clone();
            async move { write_file_copy(pending, &path) }
        });
        cx.spawn(async move |editor, cx| {
            let result = written.await;
            editor
                .update(cx, |editor, cx| match result {
                    Ok(()) => cx.open_with_system(&path),
                    Err(error) => {
                        editor.show_notice(format!("The file wasn't opened: {error}"));
                        cx.notify();
                    }
                })
                .ok();
        })
        .detach();
    }

    /// "Save a copy…": asks where, then reads the file and writes it there,
    /// off the interface's thread.
    pub(super) fn save_block_file_copy(
        &mut self,
        file: AssetId,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let pending = self.workspace.pending_asset(file);
        let downloads = std::env::var_os("HOME")
            .map(|home| Path::new(&home).join("Downloads"))
            .unwrap_or_else(std::env::temp_dir);
        let chosen = cx.prompt_for_new_path(&downloads, Some(&safe_file_name(&name)));
        let saved_name = name;
        cx.spawn(async move |editor, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return;
            };
            let transfer = super::media_pill::begin_saving(&editor, &saved_name, cx);
            let result = cx
                .background_executor()
                .spawn(async move { write_file_copy(pending, &path) })
                .await;
            editor
                .update(cx, |editor, cx| {
                    editor.end_transfer(transfer);
                    match result {
                        Ok(()) => editor.show_toast(format!("Saved {saved_name}"), None, cx),
                        Err(error) => editor.show_notice(format!("The copy wasn't saved: {error}")),
                    }
                    cx.notify();
                })
                .ok();
        })
        .detach();
    }

    /// A file block: a paperclip, the file's name and size, then "Open" and
    /// "Save a copy…".
    pub(super) fn render_file_block(
        &self,
        block_index: usize,
        file: AssetId,
        size: u64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = self.page().blocks[block_index].text.clone();
        let page: DocumentId = self.pane.shown_page;
        let action = |id: &'static str, label: &'static str| {
            div()
                .id((id, block_index))
                .debug_selector(move || format!("{id}-{block_index}"))
                .px(px(8.))
                .py(px(2.))
                .rounded(px(4.))
                .text_size(px(13.))
                .text_color(theme::palette(cx).text_muted)
                .cursor(CursorStyle::PointingHand)
                .hover(|style| {
                    style
                        .bg(theme::palette(cx).hover)
                        .text_color(theme::palette(cx).text)
                })
                .child(label)
        };
        let open_name = name.clone();
        let save_name = name.clone();
        let layout = self.media_layout(block_index, None);
        let row = div()
            .id(("file-block", block_index))
            .debug_selector(move || format!("file-block-{block_index}"))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(8.))
            .rounded(px(6.))
            .border_1()
            .border_color(theme::palette(cx).stroke)
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(ui_icon("icons/paperclip.svg", 16.).text_color(theme::palette(cx).text_muted))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .font_weight(FontWeight::MEDIUM)
                    .child(name),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(13.))
                    .text_color(theme::palette(cx).text_muted)
                    .child(readable_size(size)),
            )
            .child(
                action("file-open", "Open").on_click(cx.listener(move |editor, _, _, cx| {
                    if editor.history.current_document() == page {
                        editor.open_block_file(file, open_name.clone(), cx);
                    }
                })),
            )
            .child(action("file-save", "Save a copy…").on_click(cx.listener(
                move |editor, _, _, cx| {
                    editor.save_block_file_copy(file, save_name.clone(), cx);
                },
            )));
        self.media_row(block_index, row, layout, true, cx)
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{BlockKind, Caret, Workspace};
    use gpui::TestAppContext;

    use super::*;
    use crate::editor::image_blocks::ReadFile;
    use crate::editor::test_support::open_editor_on;

    #[test]
    fn sizes_read_like_people_say_them() {
        assert_eq!(readable_size(512), "512 B");
        assert_eq!(readable_size(12 * 1024), "12 KB");
        assert_eq!(readable_size(3_565_158), "3.4 MB");
    }

    #[gpui::test]
    fn quitting_erases_the_decrypted_copies_of_opened_files(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Trip");
        let (_editor, cx) = open_editor_on(cx, workspace, page, Caret::new(0, 0));
        // A copy written by "Open" during the session.
        let opened = opened_files_folder().join("a-file");
        std::fs::create_dir_all(&opened).unwrap();
        std::fs::write(opened.join("Ticket.pdf"), b"%PDF ticket").unwrap();
        let app: &mut TestAppContext = cx;
        app.update(|cx| cx.shutdown());
        assert!(!opened_files_folder().exists());
    }

    #[gpui::test]
    fn closing_the_last_window_erases_the_decrypted_copies_of_opened_files(
        cx: &mut TestAppContext,
    ) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Trip");
        // Only the window holds the editor, as in the app.
        let (_, cx) = open_editor_on(cx, workspace, page, Caret::new(0, 0));
        let opened = opened_files_folder().join("a-file");
        std::fs::create_dir_all(&opened).unwrap();
        std::fs::write(opened.join("Ticket.pdf"), b"%PDF ticket").unwrap();
        cx.update(|window, _| window.remove_window());
        let app: &mut TestAppContext = cx;
        app.update(|cx| cx.shutdown());
        assert!(!opened_files_folder().exists());
    }

    #[gpui::test]
    fn closing_the_window_then_quitting_runs_the_closing_steps_once(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Trip");
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(0, 0));
        // What closing the window does.
        editor.update(cx, |editor, cx| editor.run_closing_steps(cx));
        // A copy the second run would erase.
        let opened = opened_files_folder().join("a-file");
        std::fs::create_dir_all(&opened).unwrap();
        let app: &mut TestAppContext = cx;
        app.update(|cx| cx.shutdown());
        assert!(opened.exists(), "quitting didn't run the steps again");
        forget_opened_files();
    }

    #[test]
    fn a_test_running_beside_leaves_this_ones_copies() {
        let opened = opened_files_folder();
        std::fs::create_dir_all(&opened).unwrap();
        // What an editor starting or quitting in another test does.
        std::thread::spawn(forget_opened_files).join().unwrap();
        assert!(opened.exists());
        forget_opened_files();
    }

    #[test]
    fn a_saved_file_is_copied_on_another_thread_into_a_new_folder() {
        let mut workspace = Workspace::new();
        let ticket = workspace.add_file(b"%PDF ticket".to_vec()).unwrap();
        workspace.save_changes().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("opened").join("Ticket.pdf");
        let pending = workspace.pending_asset(ticket);
        let copy_path = path.clone();
        let written = std::thread::spawn(move || write_file_copy(pending, &copy_path))
            .join()
            .unwrap();
        assert_eq!(written, Ok(()));
        assert_eq!(std::fs::read(&path).unwrap(), b"%PDF ticket");

        let unknown = workspace.pending_asset(AssetId::new());
        assert!(write_file_copy(unknown, &path).is_err());
    }

    #[test]
    fn file_names_never_leave_their_folder() {
        assert_eq!(safe_file_name("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(safe_file_name("Ticket.pdf"), "Ticket.pdf");
        assert_eq!(safe_file_name("  "), "File");
    }

    #[gpui::test]
    fn a_file_that_is_not_an_image_becomes_a_file_block(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Trip");
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(1, 0));
        editor.update(cx, |editor, cx| {
            editor.place_media(
                1,
                vec![Ok(ReadFile::Other {
                    name: "Ticket.pdf".to_string(),
                    bytes: b"%PDF-1.7".to_vec(),
                })],
                cx,
            );
        });
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let block = &editor.page().blocks[1];
            assert!(matches!(block.kind, BlockKind::File { size: 8, .. }));
            assert_eq!(block.text, "Ticket.pdf");
            assert_eq!(editor.pane.caret, Caret::new(2, 0));
        });
        assert!(cx.debug_bounds("file-block-1").is_some());
        assert!(cx.debug_bounds("file-open-1").is_some());
        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert!(editor.page().block_assets().is_empty());
        });
    }

    #[gpui::test]
    fn typing_after_choosing_slash_file_types_at_the_slash(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Trip");
        // The cursor at the end of the title: Enter opens a paragraph.
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(0, "Trip".len()));
        cx.simulate_keystrokes("enter");
        cx.simulate_input("/");
        cx.simulate_input("file");
        cx.simulate_keystrokes("enter");
        // The file dialog is open; the user types in the page meanwhile.
        cx.simulate_input("x");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[1].text, "x");
            assert_eq!(editor.pane.caret, Caret::new(1, 1));
        });
    }
}
