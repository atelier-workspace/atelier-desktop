//! The trash in the window (ADR 0011): moving pages there, the "Bin"
//! panel opened from the bottom of the sidebar, the bar shown on a page that
//! is in the trash, and the confirmation asked before deleting for good.
//!
//! The rules (what moves, where a restored page goes) are the core's
//! (`Workspace::move_to_trash`, `restore`, `delete_page`, `empty_trash`);
//! this module only calls them and draws the result.

use atelier_core::{DocumentId, EditKind, MANY_ROWS_TO_COPY};
use gpui::{
    AnyElement, Context, Corners, CursorStyle, FontWeight, MouseButton, Pixels, SharedString,
    anchored, deferred, div, prelude::*, px,
};

use super::sidebar::sidebar_icon;
use super::{Editor, displayed_icon, displayed_title};
use crate::{theme, window_frame};

/// A deletion for good, waiting for the user to confirm it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Confirmation {
    /// "Delete forever" on one page of the trash (with its sub-pages).
    DeleteForever(DocumentId),
    /// "Empty Bin".
    EmptyTrash,
    /// "Duplicate" on a page whose databases hold many rows
    /// (`atelier_core::MANY_ROWS_TO_COPY`): copy them all, or the databases' properties
    /// and views only (ADR 0023).
    Duplicate {
        /// The page copied.
        source: DocumentId,
        /// The copy goes right after this page.
        target: DocumentId,
    },
    /// "Paste" or "Duplicate" on many database rows, or on rows whose own
    /// databases hold many rows: the same question as `Duplicate`, its
    /// "Properties and views only" in the latter case only. The rows wait
    /// in `Editor::asked_row_copy`.
    CopyRows,
    /// The "×" of an import's progress: stopping it leaves it all out.
    CancelImport,
    /// "Restore" on a backup: the app restarts on it (see `backups`).
    RestoreBackup,
}

impl Editor {
    // --- Actions ------------------------------------------------------------

    /// "Move to Bin" (the sidebar menu, a database row's delete button):
    /// the page and its sub-pages leave the tree. The open page stays open
    /// if it was trashed: its bar offers to restore it.
    pub(super) fn move_page_to_trash(&mut self, page_id: DocumentId, cx: &mut Context<Self>) {
        self.page_menu = None;
        if self.refuses_for_import(page_id) {
            return cx.notify();
        }
        self.start_undo_step(EditKind::Other);
        let Some(trashed) = self.workspace.move_to_trash(page_id) else {
            return cx.notify();
        };
        self.after_page_left_the_tree(&trashed, cx);
    }

    /// Delete on a selection of the sidebar: they all go to the Bin, in one
    /// undo step. A page under another selected one goes with it.
    pub(super) fn move_pages_to_trash(&mut self, pages: &[DocumentId], cx: &mut Context<Self>) {
        self.page_menu = None;
        if pages.iter().any(|&page| self.refuses_for_import(page)) {
            return cx.notify();
        }
        let topmost: Vec<DocumentId> = pages
            .iter()
            .copied()
            .filter(|&page| {
                let ancestors = self.workspace.ancestors(page);
                !ancestors.iter().any(|ancestor| pages.contains(ancestor))
            })
            .collect();
        self.start_undo_step(EditKind::Other);
        for page in topmost {
            if let Some(trashed) = self.workspace.move_to_trash(page) {
                self.after_page_left_the_tree(&trashed, cx);
            }
        }
        cx.notify();
    }

    /// "Restore", from the trash panel or the bar of a trashed page: the page
    /// goes back where it was (or at the top level), and the sidebar shows
    /// it there.
    pub(super) fn restore_page(&mut self, page_id: DocumentId, cx: &mut Context<Self>) {
        self.start_undo_step(EditKind::Other);
        if self.workspace.restore(page_id).is_some() {
            self.expanded_in_sidebar
                .extend(self.workspace.ancestors(page_id));
        }
        cx.notify();
    }

    /// Asks before deleting for good (see [`Confirmation`]).
    pub(super) fn ask_to_confirm(&mut self, confirmation: Confirmation, cx: &mut Context<Self>) {
        self.confirmation = Some(confirmation);
        cx.notify();
    }

    /// The confirmation's main button ("Delete forever", "Duplicate
    /// everything"), or Enter.
    pub(super) fn confirm(&mut self, cx: &mut Context<Self>) {
        let Some(confirmation) = self.confirmation.take() else {
            return;
        };
        match confirmation {
            Confirmation::DeleteForever(page_id) => self.delete_page(page_id, cx),
            Confirmation::Duplicate { source, target } => {
                self.copy_page_now(source, target, true, cx);
            }
            Confirmation::CopyRows => {
                if let Some(copy) = self.asked_row_copy.take() {
                    self.copy_rows_now(copy, true, cx);
                }
            }
            Confirmation::CancelImport => self.cancel_import(cx),
            Confirmation::RestoreBackup => self.restore_confirmed(cx),
            Confirmation::EmptyTrash => {
                // The open page may be about to disappear: leave it first.
                if self.workspace.is_in_trash(self.history.current_document()) {
                    self.go_to_a_page_outside_the_trash(None, cx);
                }
                self.start_undo_step(EditKind::Other);
                self.workspace.empty_trash();
                self.forget_deleted_pages();
                cx.notify();
            }
        }
    }

    /// The confirmation's second button, "Properties and views only":
    /// copies the page or the rows with their databases empty.
    fn confirm_without_rows(&mut self, cx: &mut Context<Self>) {
        match self.confirmation.take() {
            Some(Confirmation::Duplicate { source, target }) => {
                self.copy_page_now(source, target, false, cx);
            }
            Some(Confirmation::CopyRows) => {
                if let Some(copy) = self.asked_row_copy.take() {
                    self.copy_rows_now(copy, false, cx);
                }
            }
            _ => {}
        }
    }

    /// The confirmation's "Cancel" button, Escape, or a click outside it.
    /// Returns `false` when nothing was waiting for a confirmation.
    pub(super) fn cancel_confirmation(&mut self, cx: &mut Context<Self>) -> bool {
        if self.confirmation.take().is_none() {
            return false;
        }
        self.forget_asked_restore();
        self.asked_row_copy = None;
        cx.notify();
        true
    }

    /// The "Bin" entry of the sidebar opens or closes the trash panel.
    pub(super) fn toggle_trash_panel(&mut self, cx: &mut Context<Self>) {
        self.trash_panel_open = !self.trash_panel_open;
        cx.notify();
    }

    /// Escape or a click outside closes the trash panel. Returns `false` when
    /// it wasn't open.
    pub(super) fn close_trash_panel(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.trash_panel_open {
            return false;
        }
        self.trash_panel_open = false;
        cx.notify();
        true
    }

    /// Opens `destination` if it can be shown (it exists and isn't in the
    /// trash), otherwise the first top-level page, or a new one if there is
    /// none: where to go when the open page is deleted for good.
    pub(super) fn go_to_a_page_outside_the_trash(
        &mut self,
        destination: Option<DocumentId>,
        cx: &mut Context<Self>,
    ) {
        let shown = destination.filter(|&page_id| {
            self.workspace.info(page_id).is_some() && !self.workspace.is_in_trash(page_id)
        });
        let destination = match shown.or_else(|| self.workspace.root_documents().first().copied()) {
            Some(destination) => destination,
            None => self.workspace.create_page(""),
        };
        // The open page was deleted: no place to come back to.
        self.history.visit(destination, None);
        self.show_current_document(cx);
    }

    /// The page in the trash that holds the open page (the open page itself,
    /// or the trashed page it is inside), `None` when it isn't in the trash.
    fn trashed_page_of_open_page(&self) -> Option<DocumentId> {
        let open_page = self.history.current_document();
        let info = self.workspace.info(open_page)?;
        if info.trashed_at.is_some() {
            return Some(open_page);
        }
        // The ancestors of a page in the trash start at the trashed page.
        let top = self.workspace.ancestors(open_page).first().copied()?;
        self.workspace
            .info(top)
            .and_then(|top_info| top_info.trashed_at)
            .map(|_| top)
    }

    // --- Drawing ------------------------------------------------------------

    /// The "Bin" entry at the bottom of the sidebar, with the trash panel
    /// next to it when open.
    pub(super) fn render_trash_entry(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let trashed_count = self.workspace.trash().len();
        div()
            .id("trash-entry")
            .debug_selector(|| "trash-entry".to_string())
            .flex()
            .items_center()
            .gap(px(3.))
            .h(px(18.))
            .rounded(px(4.))
            .text_color(theme::palette(cx).icon)
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .when(self.trash_panel_open, |entry| {
                entry.bg(theme::palette(cx).selected_row)
            })
            .child(sidebar_icon(
                "icons/trash.svg",
                18.,
                theme::palette(cx).icon,
            ))
            .when(trashed_count > 0, |entry| {
                entry.child(div().text_size(px(11.)).child(trashed_count.to_string()))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.toggle_trash_panel(cx);
            }))
            .when(self.trash_panel_open, |entry| {
                entry.child(
                    deferred(
                        anchored()
                            .snap_to_window_with_margin(px(8.))
                            .child(self.render_trash_panel(cx)),
                    )
                    .with_priority(1),
                )
            })
    }

    /// The trash panel: every page of the trash, the most recent first, with
    /// "Restore" and "Delete forever", and "Empty Bin" at the bottom.
    fn render_trash_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let now = seconds_since_1970();
        let trashed = self.workspace.trash();
        let rows: Vec<AnyElement> = trashed
            .iter()
            .enumerate()
            .map(|(row_index, &page_id)| self.render_trash_row(row_index, page_id, now, cx))
            .collect();
        div()
            .id("trash-panel")
            .occlude()
            .ml(px(36.))
            .mt(px(-240.))
            .w(px(340.))
            .max_h(px(420.))
            .overflow_y_scroll()
            .p(px(6.))
            .bg(theme::palette(cx).surface)
            .rounded(px(8.))
            .border_1()
            .border_color(theme::palette(cx).stroke)
            .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
            .font_weight(FontWeight::NORMAL)
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                // The confirmation window is outside the panel: clicking it
                // keeps the panel.
                if editor.confirmation.is_none() {
                    editor.close_trash_panel(cx);
                }
            }))
            .child(
                div()
                    .px(px(8.))
                    .py(px(4.))
                    .text_size(px(12.))
                    .text_color(theme::palette(cx).text_muted)
                    .child("Bin"),
            )
            .when(rows.is_empty(), |panel| {
                panel.child(
                    div()
                        .px(px(8.))
                        .py(px(12.))
                        .text_color(theme::palette(cx).text_muted)
                        .child("The Bin is empty"),
                )
            })
            .children(rows)
            .when(!trashed.is_empty() && !self.is_read_only(), |panel| {
                panel.child(
                    div()
                        .id("empty-trash")
                        .debug_selector(|| "empty-trash".to_string())
                        .mt(px(4.))
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(4.))
                        .text_color(theme::palette(cx).danger)
                        .cursor(CursorStyle::PointingHand)
                        .hover(|style| style.bg(theme::palette(cx).hover))
                        .child("Empty Bin")
                        .on_click(cx.listener(|editor, _, _, cx| {
                            editor.ask_to_confirm(Confirmation::EmptyTrash, cx);
                        })),
                )
            })
    }

    /// One page of the trash panel: its icon, title and when it was trashed
    /// (a click opens it), then "Restore" and "Delete forever".
    fn render_trash_row(
        &self,
        row_index: usize,
        page_id: DocumentId,
        now: u64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let info = self.workspace.info(page_id);
        let title: SharedString = displayed_title(info.map_or("", |info| info.title.as_str()))
            .to_string()
            .into();
        let trashed_ago = info
            .and_then(|info| info.trashed_at)
            .map(|trashed_at| time_ago(trashed_at, now))
            .unwrap_or_default();
        let small_button = |id: &'static str, label: &'static str| {
            div()
                .id((id, row_index))
                .debug_selector(move || format!("{id}-{row_index}"))
                .px(px(6.))
                .rounded(px(4.))
                .text_size(px(12.))
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(theme::palette(cx).stroke))
                .child(label)
        };
        div()
            .id(("trash-row", row_index))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(6.))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .child(div().w(px(22.)).flex_none().child(displayed_icon(info)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme::palette(cx).text_muted)
                            .child(trashed_ago),
                    ),
            )
            .when(!self.is_read_only(), |row| {
                row.child(
                    small_button("trash-restore", "Restore").on_click(cx.listener(
                        move |editor, _, _, cx| {
                            cx.stop_propagation();
                            editor.restore_page(page_id, cx);
                        },
                    )),
                )
                .child(
                    small_button("trash-delete", "Delete forever")
                        .text_color(theme::palette(cx).danger)
                        .on_click(cx.listener(move |editor, _, _, cx| {
                            cx.stop_propagation();
                            editor.ask_to_confirm(Confirmation::DeleteForever(page_id), cx);
                        })),
                )
            })
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.trash_panel_open = false;
                editor.open_document(page_id, cx);
            }))
            .into_any_element()
    }

    /// The bar at the top of a page that is in the trash (or inside a page
    /// that is): "Restore" and "Delete forever" act on the trashed page.
    pub(super) fn render_trash_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let trashed_page = self.trashed_page_of_open_page()?;
        let message: SharedString = if trashed_page == self.history.current_document() {
            if self.shows_whiteboard() {
                "This whiteboard is in the Bin.".into()
            } else {
                "This page is in the Bin.".into()
            }
        } else {
            let title = self
                .workspace
                .info(trashed_page)
                .map_or("", |info| info.title.as_str());
            format!(
                "This page is inside “{}”, which is in the Bin.",
                displayed_title(title)
            )
            .into()
        };
        let bar_button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .px(px(8.))
                .py(px(2.))
                .rounded(px(4.))
                .border_1()
                .border_color(theme::palette(cx).bin_text)
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(theme::palette(cx).hover))
                .child(label)
        };
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(16.))
                .py(px(8.))
                .bg(theme::palette(cx).bin_background)
                .text_color(theme::palette(cx).bin_text)
                .text_size(px(14.))
                .child(div().flex_1().child(message))
                .when(!self.is_read_only(), |bar| {
                    bar.child(bar_button("restore-from-bar", "Restore").on_click(
                        cx.listener(move |editor, _, _, cx| editor.restore_page(trashed_page, cx)),
                    ))
                    .child(
                        bar_button("delete-from-bar", "Delete forever").on_click(cx.listener(
                            move |editor, _, _, cx| {
                                editor
                                    .ask_to_confirm(Confirmation::DeleteForever(trashed_page), cx);
                            },
                        )),
                    )
                })
                .into_any_element(),
        )
    }

    /// The confirmation window, over everything, when a deletion for good
    /// waits for a yes. Its veil covers the whole window, so it is rounded
    /// like the window's corners (`window_corners`, see `window_frame`).
    pub(super) fn render_confirmation(
        &self,
        window_corners: Corners<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let confirmation = self.confirmation?;
        let undo_keys = if cfg!(target_os = "macos") {
            "⌘Z"
        } else {
            "Ctrl+Z"
        };
        let (question, details) = match confirmation {
            Confirmation::DeleteForever(page_id) => {
                let title = self
                    .workspace
                    .info(page_id)
                    .map_or("", |info| info.title.as_str());
                (
                    format!("Delete “{}” forever?", displayed_title(title)),
                    format!(
                        "It is deleted with its sub-pages. {undo_keys} can still bring it back until you quit Atelier."
                    ),
                )
            }
            Confirmation::EmptyTrash => (
                "Empty the Bin?".to_string(),
                format!(
                    "Every page in the Bin is deleted with its sub-pages. {undo_keys} can still bring them back until you quit Atelier."
                ),
            ),
            Confirmation::RestoreBackup => (
                format!("Restore the backup of {}?", self.asked_restore_label().trim_start_matches("Atelier ")),
                "Atelier restarts on the workspace as it was then. The workspace as it is now is kept as a backup first, so you can come back to it.".to_string(),
            ),
            Confirmation::CancelImport => (
                "Stop the import?".to_string(),
                "Nothing of it is added to the workspace. You can import the files again later."
                    .to_string(),
            ),
            Confirmation::Duplicate { source, .. } => {
                let title = self
                    .workspace
                    .info(source)
                    .map_or("", |info| info.title.as_str());
                let row_count = self.workspace.rows_copied_with(source);
                (
                    format!("Duplicate “{}” with its {row_count} rows?", displayed_title(title)),
                    "Its databases can be copied with every row, or with their properties and views only.".to_string(),
                )
            }
            Confirmation::CopyRows => {
                let rows = self
                    .asked_row_copy
                    .as_ref()
                    .map_or(&[][..], |copy| copy.rows());
                let inner_row_count = self.inner_rows_copied_with(rows);
                let question = match rows {
                    [row] => {
                        let title = self
                            .workspace
                            .info(*row)
                            .map_or("", |info| info.title.as_str());
                        format!(
                            "Copy “{}” with its {inner_row_count} rows?",
                            displayed_title(title)
                        )
                    }
                    _ if inner_row_count > MANY_ROWS_TO_COPY => format!(
                        "Copy these {} rows with their {inner_row_count} rows?",
                        rows.len()
                    ),
                    _ => format!("Copy these {} rows?", rows.len()),
                };
                let details = if inner_row_count > MANY_ROWS_TO_COPY {
                    "Their databases can be copied with every row, or with their properties and views only."
                } else {
                    "Each copy comes with its values, content and sub-pages."
                };
                (question, details.to_string())
            }
        };
        // "Properties and views only" when there are databases to leave
        // empty.
        let offers_without_rows = match confirmation {
            Confirmation::Duplicate { .. } => true,
            Confirmation::CopyRows => self
                .asked_row_copy
                .as_ref()
                .is_some_and(|copy| self.inner_rows_copied_with(copy.rows()) > MANY_ROWS_TO_COPY),
            _ => false,
        };
        let is_duplicate = matches!(
            confirmation,
            Confirmation::Duplicate { .. } | Confirmation::CopyRows
        );
        let is_cancel_import = confirmation == Confirmation::CancelImport;
        let is_restore = confirmation == Confirmation::RestoreBackup;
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
                .map(|veil| window_frame::round_like_window(veil, window_corners))
                .bg(theme::palette(cx).backdrop)
                .child(
                    div()
                        .id("confirmation")
                        .occlude()
                        .w(px(380.))
                        .p(px(20.))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .bg(theme::palette(cx).surface)
                        .rounded(px(10.))
                        .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
                        .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                            editor.cancel_confirmation(cx);
                        }))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(16.))
                                .child(question),
                        )
                        .child(
                            div()
                                .text_size(px(14.))
                                .text_color(theme::palette(cx).text_muted)
                                .child(details),
                        )
                        .child(
                            div()
                                .mt(px(8.))
                                .flex()
                                .justify_end()
                                .gap(px(8.))
                                .child(
                                    button(
                                        "cancel-confirmation",
                                        if is_cancel_import {
                                            "Keep importing"
                                        } else {
                                            "Cancel"
                                        },
                                    )
                                    .hover(|style| style.bg(theme::palette(cx).hover))
                                    .on_click(cx.listener(
                                        |editor, _, _, cx| {
                                            editor.cancel_confirmation(cx);
                                        },
                                    )),
                                )
                                .when(offers_without_rows, |buttons| {
                                    buttons.child(
                                        button(
                                            "duplicate-without-rows",
                                            "Properties and views only",
                                        )
                                        .hover(|style| style.bg(theme::palette(cx).hover))
                                        .on_click(
                                            cx.listener(|editor, _, _, cx| {
                                                editor.confirm_without_rows(cx);
                                            }),
                                        ),
                                    )
                                })
                                .child(if is_duplicate {
                                    button(
                                        "duplicate-everything",
                                        if confirmation == Confirmation::CopyRows
                                            && offers_without_rows
                                        {
                                            "Copy everything"
                                        } else if confirmation == Confirmation::CopyRows {
                                            "Copy"
                                        } else {
                                            "Duplicate everything"
                                        },
                                    )
                                    .bg(theme::palette(cx).cta)
                                    .text_color(theme::palette(cx).cta_text)
                                    .on_click(cx.listener(
                                        |editor, _, _, cx| {
                                            editor.confirm(cx);
                                        },
                                    ))
                                } else if is_restore {
                                    button("confirm-restore", "Restore and restart")
                                        .bg(theme::palette(cx).cta)
                                        .text_color(theme::palette(cx).cta_text)
                                        .on_click(cx.listener(|editor, _, _, cx| {
                                            editor.confirm(cx);
                                        }))
                                } else if is_cancel_import {
                                    button("confirm-cancel-import", "Stop import")
                                        .bg(theme::palette(cx).danger)
                                        .text_color(theme::palette(cx).cta_text)
                                        .on_click(cx.listener(|editor, _, _, cx| {
                                            editor.confirm(cx);
                                        }))
                                } else {
                                    button("confirm-deletion", "Delete forever")
                                        .bg(theme::palette(cx).danger)
                                        .text_color(theme::palette(cx).cta_text)
                                        .on_click(cx.listener(|editor, _, _, cx| {
                                            editor.confirm(cx);
                                        }))
                                }),
                        ),
                )
                .into_any_element(),
        )
    }
}

/// How long ago a page was trashed, in words: "Just now", "5 minutes ago",
/// "3 hours ago", "2 days ago".
pub(super) fn time_ago(trashed_at: u64, now: u64) -> String {
    let elapsed = now.saturating_sub(trashed_at);
    let (count, unit) = match elapsed {
        0..60 => return "Just now".to_string(),
        60..3_600 => (elapsed / 60, "minute"),
        3_600..86_400 => (elapsed / 3_600, "hour"),
        _ => (elapsed / 86_400, "day"),
    };
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{plural} ago")
}

/// Now, in seconds since 1970 (as the core dates the trash).
pub(super) fn seconds_since_1970() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, DocumentId, Workspace};
    use gpui::TestAppContext;

    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};

    /// Clicks the middle of the element drawn with this debug selector.
    /// Two top-level pages, "Today" then "Ideas".
    fn two_pages() -> (Workspace, DocumentId, DocumentId) {
        let mut workspace = Workspace::new();
        let today = workspace.create_page("Today");
        let ideas = workspace.create_page("Ideas");
        (workspace, today, ideas)
    }

    #[test]
    fn trash_dates_read_as_how_long_ago() {
        assert_eq!(time_ago(1_000, 1_030), "Just now");
        assert_eq!(time_ago(1_000, 1_000 + 60), "1 minute ago");
        assert_eq!(time_ago(1_000, 1_000 + 5 * 3_600), "5 hours ago");
        assert_eq!(time_ago(1_000, 1_000 + 2 * 86_400), "2 days ago");
        assert_eq!(time_ago(2_000, 1_000), "Just now", "a clock set back");
    }

    #[gpui::test]
    fn the_sidebar_menu_moves_a_page_to_the_trash(cx: &mut TestAppContext) {
        let (workspace, today, ideas) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        click("sidebar-more-1", cx);
        click("move-to-trash", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.trash(), [ideas]);
            assert_eq!(editor.workspace.root_documents(), [today]);
        });
    }

    #[gpui::test]
    fn a_trashed_open_page_stays_open_with_a_bar_that_restores_it(cx: &mut TestAppContext) {
        let (workspace, today, ideas) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        click("sidebar-more-0", cx);
        click("move-to-trash", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), today, "still open");
        });
        assert!(is_drawn("restore-from-bar", cx), "the trash bar is shown");
        click("restore-from-bar", cx);
        editor.read_with(cx, |editor, _| {
            assert!(editor.workspace.trash().is_empty());
            assert_eq!(
                editor.workspace.root_documents(),
                [ideas, today],
                "back at the end"
            );
        });
        assert!(!is_drawn("restore-from-bar", cx), "the bar is gone");
    }

    #[gpui::test]
    fn the_trash_panel_lists_trashed_pages_and_restores_them(cx: &mut TestAppContext) {
        let (workspace, today, ideas) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.move_page_to_trash(ideas, cx));
        click("trash-entry", cx);
        assert!(is_drawn("trash-restore-0", cx), "one row");
        click("trash-restore-0", cx);
        editor.read_with(cx, |editor, _| {
            assert!(editor.workspace.trash().is_empty());
            assert_eq!(editor.workspace.root_documents(), [today, ideas]);
        });
    }

    #[gpui::test]
    fn deleting_forever_asks_first_and_escape_cancels(cx: &mut TestAppContext) {
        let (workspace, today, ideas) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.move_page_to_trash(ideas, cx));
        click("trash-entry", cx);
        click("trash-delete-0", cx);
        assert!(is_drawn("confirm-deletion", cx), "a confirmation is asked");
        cx.simulate_keystrokes("escape");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.confirmation, None);
            assert_eq!(editor.workspace.trash(), [ideas], "nothing deleted");
        });
        click("trash-delete-0", cx);
        click("confirm-deletion", cx);
        editor.read_with(cx, |editor, _| {
            assert!(editor.workspace.info(ideas).is_none(), "deleted for good");
        });
    }

    #[gpui::test]
    fn enter_confirms_a_deletion(cx: &mut TestAppContext) {
        let (workspace, today, ideas) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.move_page_to_trash(ideas, cx);
            editor.ask_to_confirm(Confirmation::DeleteForever(ideas), cx);
        });
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert!(editor.workspace.info(ideas).is_none());
            assert_eq!(editor.page().blocks.len(), 2, "Enter added no block");
        });
    }

    #[gpui::test]
    fn emptying_the_trash_leaves_a_trashed_open_page_first(cx: &mut TestAppContext) {
        let (workspace, today, ideas) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.move_page_to_trash(today, cx));
        click("trash-entry", cx);
        click("empty-trash", cx);
        click("confirm-deletion", cx);
        editor.read_with(cx, |editor, _| {
            assert!(editor.workspace.trash().is_empty());
            assert!(editor.workspace.info(today).is_none());
            assert_eq!(
                editor.history.current_document(),
                ideas,
                "another page opened"
            );
        });
    }

    #[gpui::test]
    fn a_page_inside_a_trashed_page_shows_the_bar_of_that_page(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let parent = workspace.create_page("Trip");
        let child = workspace.create_sub_page(parent, 1, "Kyoto").unwrap();
        workspace.move_to_trash(parent);
        let (editor, cx) = open_editor_on(cx, workspace, child, Caret::new(0, 0));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.trashed_page_of_open_page(), Some(parent));
        });
        click("restore-from-bar", cx);
        editor.read_with(cx, |editor, _| {
            assert!(
                !editor.workspace.is_in_trash(child),
                "its trashed parent came back"
            );
        });
    }

    #[gpui::test]
    fn a_deleted_database_row_goes_to_the_trash(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let database = workspace.create_database("Books");
        let row = workspace.add_database_row(database, "Dune").unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, database, Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.move_page_to_trash(row, cx));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.trash(), [row]);
        });
    }
}
