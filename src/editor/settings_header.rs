//! The top of the Settings panel: Atelier's logo and version, what the
//! updater is doing, and the buttons to look for a newer version and to read
//! what's new.

use gpui::{Context, Entity, IntoElement, ParentElement, Styled, div, img, prelude::*, px};

use super::Editor;
use super::settings::settings_button;
use super::updates_settings::update_status_lines;
use crate::last_version::{LATEST_RELEASE_ADDRESS, RELEASE_NOTES_PAGE_ADDRESS};
use crate::theme;
use crate::updates::{Updater, UpdaterState};

impl Editor {
    /// Logo, version, update status and the two buttons. Always shown, even
    /// while the settings are searched.
    pub(super) fn render_settings_header_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *theme::palette(cx);
        let version = crate::build_kind::APP_VERSION;
        // The UI tests have no updater.
        let updater: Option<Entity<Updater>> = Updater::global(cx);
        let mut status = Vec::new();
        let mut update_action = None;
        // "What's new" reads about the version waiting to be installed, when
        // there is one.
        let mut notes = RELEASE_NOTES_PAGE_ADDRESS.to_string();
        if let Some(updater) = updater {
            let (state, automatic, is_on) = {
                let updater = updater.read(cx);
                (
                    updater.state().clone(),
                    updater.automatic(),
                    updater.is_on(),
                )
            };
            status = update_status_lines(&state, version, automatic);
            if is_on {
                update_action = match state {
                    UpdaterState::Ready(update) => {
                        notes = update.notes;
                        Some(
                            settings_button("settings-restart-to-update", "Restart to update", cx)
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    updater.update(cx, |updater, cx| updater.restart_to_update(cx));
                                })),
                        )
                    }
                    UpdaterState::CannotInstallHere { .. } => Some(
                        settings_button("settings-update-download", "Download…", cx)
                            .on_click(|_, _, cx| cx.open_url(LATEST_RELEASE_ADDRESS)),
                    ),
                    UpdaterState::Checking | UpdaterState::Downloading { .. } => None,
                    _ => Some(
                        settings_button("settings-update-check", "Check for updates", cx).on_click(
                            cx.listener(move |_, _, _, cx| {
                                updater.update(cx, |updater, cx| updater.check(true, cx));
                            }),
                        ),
                    ),
                };
            }
        }
        let whats_new = settings_button("settings-whats-new", "What's new", cx)
            .debug_selector(|| "settings-whats-new".to_string())
            .on_click(move |_, _, cx| cx.open_url(&notes));

        div()
            .debug_selector(|| "settings-header-card".to_string())
            .flex_none()
            .flex()
            .items_center()
            .gap(px(18.))
            .mx(px(theme::SETTINGS_PADDING))
            .mb(px(12.))
            .p(px(16.))
            .rounded(px(10.))
            .border_1()
            .border_color(palette.stroke)
            .child(
                img("app-icon/atelier.svg")
                    .size(px(theme::SETTINGS_LOGO_SIZE))
                    .flex_none(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(22.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Atelier"),
                    )
                    .child(
                        div()
                            .text_color(palette.text_muted)
                            .child(format!("Version {version}")),
                    )
                    .children(status.into_iter().map(|line| {
                        div()
                            .text_size(px(12.))
                            .text_color(palette.text_muted)
                            .child(line)
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.))
                            .pt(px(6.))
                            .children(update_action)
                            .child(whats_new),
                    ),
            )
    }
}
