//! The "Updates" section of Settings (ADR 0038): "Update automatically".
//! What the updater is doing, and its buttons, are at the top of the panel
//! (`settings_header`), which words the status with [`update_status_lines`].
//!
//! The section only reads the [`Updater`]'s state and asks it to act: it
//! never touches the network.

use gpui::{Context, CursorStyle, Entity, IntoElement, ParentElement, Styled, div, prelude::*, px};

use super::Editor;
use crate::theme;
use crate::updates::{Updater, UpdaterState};

impl Editor {
    /// The "Updates" section; nothing when the app has no updater (the
    /// UI tests) or updates are off.
    pub(super) fn render_updates_rows(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let updater: Entity<Updater> = Updater::global(cx)?;
        let (automatic, is_on) = {
            let updater = updater.read(cx);
            (updater.automatic(), updater.is_on())
        };
        if !is_on {
            return None;
        }
        Some(
            div()
                .id("settings-updates")
                .debug_selector(|| "settings-updates".to_string())
                .mt(px(12.))
                .pt(px(12.))
                .border_t_1()
                .border_color(theme::palette(cx).stroke)
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(div().child("Updates"))
                .child(choice_row(
                    "Update automatically",
                    "Check, download, and install when you quit",
                    [("On", true), ("Off", false)],
                    automatic,
                    "settings-update-automatic",
                    move |automatic, cx: &mut gpui::App| {
                        updater.update(cx, |updater, cx| updater.set_automatic(automatic, cx));
                    },
                    cx,
                )),
        )
    }
}

/// A setting with a few choices side by side, the current one marked.
pub(super) fn choice_row<Value: Copy + PartialEq + 'static>(
    title: &'static str,
    description: &'static str,
    choices: [(&'static str, Value); 2],
    current: Value,
    id: &'static str,
    choose: impl Fn(Value, &mut gpui::App) + Clone + 'static,
    cx: &gpui::App,
) -> impl IntoElement {
    let buttons = choices
        .into_iter()
        .enumerate()
        .map(|(index, (label, value))| {
            let choose = choose.clone();
            div()
                .id((id, index))
                .debug_selector(move || format!("{id}-{index}"))
                .px(px(8.))
                .py(px(2.))
                .rounded(px(4.))
                .cursor(CursorStyle::PointingHand)
                .map(|choice| {
                    if value == current {
                        choice.bg(theme::palette(cx).selected_row)
                    } else {
                        choice.hover(|style| style.bg(theme::palette(cx).hover))
                    }
                })
                .child(label)
                .on_click(move |_, _, cx| choose(value, cx))
        });
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        // The text wraps, so that a long description never pushes the
        // choices out of the panel.
        .child(
            div().flex_1().min_w_0().child(title).child(
                div()
                    .text_size(px(12.))
                    .text_color(theme::palette(cx).text_muted)
                    .child(description),
            ),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(2.))
                .children(buttons),
        )
}

/// The lines saying what the updater does or knows, for the version
/// `running`.
pub(super) fn update_status_lines(
    state: &UpdaterState,
    running: &str,
    automatic: bool,
) -> Vec<String> {
    let mut lines = match state {
        UpdaterState::Off(reason) => vec![reason.clone()],
        UpdaterState::Idle if automatic => {
            vec!["Atelier checks for updates by itself.".to_string()]
        }
        UpdaterState::Idle => vec!["Atelier doesn't check for updates by itself.".to_string()],
        UpdaterState::Checking => vec!["Checking for updates…".to_string()],
        UpdaterState::UpToDate => vec![format!("Atelier {running} is up to date.")],
        UpdaterState::Downloading {
            version,
            received,
            size,
        } => {
            let percent = (*received * 100).checked_div(*size).unwrap_or(0).min(100);
            vec![format!("Downloading Atelier {version}… {percent}%")]
        }
        UpdaterState::Ready(update) => {
            let mut lines = vec![format!(
                "Atelier {} is ready. It is installed when you quit.",
                update.version
            )];
            if update.readies_workspace {
                lines.push(
                    "It will get your workspace ready for it: older versions of Atelier \
                     won't be able to change it any more."
                        .to_string(),
                );
            }
            lines
        }
        UpdaterState::CannotInstallHere { version, reason } => {
            vec![format!("Atelier {version} is available. {reason}")]
        }
        UpdaterState::Failed(message) => vec![message.clone()],
    };
    // A release candidate (ADR 0043) is replaced by the official release
    // it leads to, never by an older one: say how long it stays.
    if let Some((release, _)) = running.split_once('-')
        && !matches!(state, UpdaterState::Off(_))
    {
        lines.push(format!(
            "You keep Atelier {running} until {release} or newer comes out."
        ));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::feed::AvailableUpdate;
    use crate::updates::install::CannotUpdateHere;

    fn ready(readies_workspace: bool) -> UpdaterState {
        UpdaterState::Ready(AvailableUpdate {
            version: "0.2.0".into(),
            notes: "https://example.org/notes".into(),
            readies_workspace,
            address: "https://example.org/update.zip".into(),
            size: 10,
            signature: String::new(),
            signed_as: String::new(),
        })
    }

    #[test]
    fn a_ready_update_says_when_it_installs() {
        let lines = update_status_lines(&ready(false), "0.1.0", true);
        assert_eq!(
            lines,
            ["Atelier 0.2.0 is ready. It is installed when you quit."]
        );
    }

    #[test]
    fn an_update_that_readies_the_workspace_says_so_before_installing() {
        let lines = update_status_lines(&ready(true), "0.1.0", true);
        assert_eq!(lines.len(), 2);
        assert!(lines[1].contains("older versions of Atelier"));
    }

    #[test]
    fn the_download_shows_its_progress() {
        let state = UpdaterState::Downloading {
            version: "0.2.0".into(),
            received: 25,
            size: 100,
        };
        assert_eq!(
            update_status_lines(&state, "0.1.0", true),
            ["Downloading Atelier 0.2.0… 25%"]
        );
        let empty = UpdaterState::Downloading {
            version: "0.2.0".into(),
            received: 0,
            size: 0,
        };
        assert_eq!(
            update_status_lines(&empty, "0.1.0", true),
            ["Downloading Atelier 0.2.0… 0%"]
        );
    }

    #[test]
    fn a_copy_that_cannot_install_says_why() {
        let state = UpdaterState::CannotInstallHere {
            version: "0.2.0".into(),
            reason: CannotUpdateHere::Translocated,
        };
        assert_eq!(
            update_status_lines(&state, "0.1.0", true),
            [
                "Atelier 0.2.0 is available. Move Atelier to your Applications folder, then open it again."
            ]
        );
    }

    #[test]
    fn a_release_candidate_says_until_when_it_stays() {
        let lines = update_status_lines(&UpdaterState::UpToDate, "0.2.0-rc.3", true);
        assert_eq!(
            lines,
            [
                "Atelier 0.2.0-rc.3 is up to date.",
                "You keep Atelier 0.2.0-rc.3 until 0.2.0 or newer comes out."
            ]
        );
        assert_eq!(
            update_status_lines(&UpdaterState::UpToDate, "0.2.0", true).len(),
            1
        );
    }

    #[gpui::test]
    fn the_settings_show_the_updater_at_the_top(cx: &mut gpui::TestAppContext) {
        use crate::editor::test_support::open_editor;
        use crate::updates::UpdaterSetup;
        use atelier_core::{BlockKind, Caret};

        let folder = tempfile::tempdir().unwrap();
        cx.update(|cx| {
            Updater::start(
                UpdaterSetup {
                    source: Err("Updates are off in development builds.".into()),
                    target: Err(CannotUpdateHere::NotInstalled),
                    downloads_folder: folder.path().join("updates"),
                    preferences_file: None,
                    running_version: "0.1.0".into(),
                    running_format: 11,
                    platform: "macos-aarch64".into(),
                },
                cx,
            )
        });
        let (_, cx) = open_editor(cx, &[(BlockKind::Title, "T", 0)], Caret::new(0, 0));
        cx.simulate_keystrokes("secondary-,");
        cx.run_until_parked();
        let card = cx.debug_bounds("settings-header-card").expect("drawn");
        let search = cx.debug_bounds("settings-search").expect("drawn");
        assert!(
            card.bottom() <= search.top(),
            "the card is above the search"
        );
        assert!(cx.debug_bounds("settings-whats-new").is_some());
        // With updates off, there is nothing to choose.
        assert!(cx.debug_bounds("settings-updates").is_none());
    }

    #[test]
    fn idle_says_whether_updates_are_automatic() {
        assert_eq!(
            update_status_lines(&UpdaterState::Idle, "0.1.0", false),
            ["Atelier doesn't check for updates by itself."]
        );
    }
}
