//! Settings › Workspaces and Settings › Encryption (ADR 0110): where each
//! workspace of the atelier is, with "Offload", "Download", "Delete" and
//! "Restore"; its recovery phrase, shown or checked. What they do is in
//! `atelier`.

use atelier_core::WorkspacePlace;
use gpui::{AnyElement, Context, Div, IntoElement, SharedString, div, prelude::*, px};

use super::Editor;
use super::atelier::ShownWorkspace;
use super::settings::settings_button;
use super::trash::{seconds_since_1970, time_ago};
use crate::key_screens::PhraseTarget;
use crate::onboarding::phrase::words_grid;
use crate::{system_authentication, theme};

impl Editor {
    /// The workspaces of the atelier, one row each; `None` without an
    /// atelier.
    pub(super) fn render_workspaces_rows(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.atelier_state.atelier.as_ref()?;
        let rows: Vec<AnyElement> = self
            .shown_workspaces()
            .into_iter()
            .enumerate()
            .map(|(index, workspace)| self.render_workspace_row(index, workspace, cx))
            .collect();
        Some(
            section("settings-workspaces", "Workspaces", cx)
                .children(rows)
                .into_any_element(),
        )
    }

    fn render_workspace_row(
        &self,
        index: usize,
        workspace: ShownWorkspace,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = workspace.id;
        let confirming = self.atelier_state.confirming_deletion == Some(id);
        let detail = match workspace.place {
            _ if confirming => {
                "Deletes it from every device of the atelier. It can be restored for 30 days."
                    .to_string()
            }
            WorkspacePlace::Here if workspace.is_open => "Open".to_string(),
            WorkspacePlace::Here => "On this computer".to_string(),
            WorkspacePlace::Downloading => "Downloading from your other devices…".to_string(),
            WorkspacePlace::Elsewhere => "On your other devices only".to_string(),
            WorkspacePlace::Deleted(deleted_at) => format!(
                "Deleted {}",
                time_ago(deleted_at, seconds_since_1970()).to_lowercase()
            ),
        };
        let button = |name: &'static str, label: &'static str, cx: &mut Context<Self>| {
            settings_button((name, index), label, cx)
                .debug_selector(move || format!("{name}-{index}"))
        };
        let is_deleted = matches!(workspace.place, WorkspacePlace::Deleted(_));
        let actions = div()
            .flex_none()
            .flex()
            .gap(px(6.))
            .when(workspace.can_offload, |actions| {
                actions.child(button("workspace-offload", "Offload", cx).on_click(
                    cx.listener(move |editor, _, _, cx| editor.offload_workspace(id, cx)),
                ))
            })
            .when(workspace.place == WorkspacePlace::Elsewhere, |actions| {
                actions.child(button("workspace-download", "Download", cx).on_click(
                    cx.listener(move |editor, _, _, cx| editor.download_workspace(id, cx)),
                ))
            })
            .when(is_deleted, |actions| {
                actions.child(button("workspace-restore", "Restore", cx).on_click(
                    cx.listener(move |editor, _, _, cx| editor.restore_workspace(id, cx)),
                ))
            })
            .when(!is_deleted, |actions| {
                let label = if confirming {
                    "Click again to delete"
                } else {
                    "Delete"
                };
                actions.child(
                    button("workspace-delete", label, cx)
                        .text_color(theme::palette(cx).danger)
                        .on_click(
                            cx.listener(move |editor, _, _, cx| editor.delete_workspace(id, cx)),
                        ),
                )
            });
        row(workspace.name.into(), detail.into(), cx)
            .child(actions)
            .into_any_element()
    }

    /// The recovery phrase: shown once the system recognised the person, or
    /// checked. `None` without an atelier.
    pub(super) fn render_encryption_rows(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.atelier_state.atelier.as_ref()?;
        let shown = self.atelier_state.shown_phrase.as_ref();
        let detail = if system_authentication::IS_AVAILABLE {
            "The 24 words that open your atelier on a new device"
        } else {
            "The 24 words that open your atelier. They can be shown on a Mac or an iPad"
        };
        let show = settings_button("settings-show-phrase", "Show…", cx)
            .debug_selector(|| "settings-show-phrase".to_string())
            .on_click(cx.listener(|editor, _, _, cx| editor.ask_for_recovery_phrase(cx)));
        let check = settings_button("settings-check-phrase", "Check…", cx)
            .debug_selector(|| "settings-check-phrase".to_string())
            .on_click(cx.listener(|_, _, _, cx| {
                let target = PhraseTarget::Check(cx.entity().downgrade());
                crate::open_phrase_window(target, crate::startup::this_device_vault(), cx);
            }));
        let change = settings_button("settings-new-phrase", "Change…", cx)
            .debug_selector(|| "settings-new-phrase".to_string())
            .on_click(cx.listener(|editor, _, _, cx| editor.ask_for_new_phrase(cx)));
        // A device removed would only change it for itself.
        let can_change = system_authentication::IS_AVAILABLE && !self.sync.removed_here;
        Some(
            section("settings-encryption", "Encryption", cx)
                .child(row("Recovery phrase".into(), detail.into(), cx).when(
                    system_authentication::IS_AVAILABLE && shown.is_none(),
                    |row| row.child(show),
                ))
                .children(shown.map(|words| words_grid(words, cx)))
                .child(
                    row(
                        "Check a phrase".into(),
                        "Whether the words you kept are the right ones".into(),
                        cx,
                    )
                    .child(check),
                )
                .when(can_change, |rows| {
                    rows.child(
                        row(
                            "New recovery phrase".into(),
                            "If someone may have seen the words, or after removing a lost device"
                                .into(),
                            cx,
                        )
                        .child(change),
                    )
                })
                .into_any_element(),
        )
    }
}

/// A section of Settings, under a line.
fn section(id: &'static str, name: &'static str, cx: &gpui::App) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .mt(px(12.))
        .pt(px(12.))
        .border_t_1()
        .border_color(theme::palette(cx).stroke)
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(div().child(name))
}

/// A line of a section: what it is, and more in small under it.
fn row(name: SharedString, detail: SharedString, cx: &gpui::App) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(name))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::palette(cx).text_muted)
                        .child(detail),
                ),
        )
}
