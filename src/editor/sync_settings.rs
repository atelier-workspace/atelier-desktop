//! What the app shows of the sync (ADR 0087): Settings › Sync (the
//! switch, this device's name, the workspace's other devices with
//! "Remove"), and a short line at the sidebar's foot that says whether
//! this device is synced. The sync itself is in `sync`.

use atelier_core::{SyncDevice, SyncDeviceId, SyncPacketError};
use atelier_sync::{DeviceId, Refusal};
use gpui::{AnyElement, Context, CursorStyle, Hsla, IntoElement, div, prelude::*, px};

use super::Editor;
use super::settings::SettingsFocus;
use super::text_field::TextField;
use super::updates_settings::choice_row;
use crate::theme;

/// How many devices the sidebar's line names before it only counts them.
const NAMED_IN_SUMMARY: usize = 2;

/// Where the sync stands, for the sidebar's line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SyncState {
    /// Connected to at least one other device: what is saved reaches it.
    Synced,
    /// Running, with no other device around.
    Alone,
    /// Not running although it should: a problem, or this device was
    /// removed.
    Stopped,
}

/// The sidebar's line: where the sync stands, and in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SyncSummary {
    pub(super) state: SyncState,
    pub(super) words: String,
}

impl Editor {
    /// What the sidebar's line says, `None` when it shows nothing: sync
    /// turned off, or a workspace that doesn't sync.
    pub(super) fn sync_summary(&self) -> Option<SyncSummary> {
        if !self.sync.on {
            return None;
        }
        let summary = |state, words: &str| {
            Some(SyncSummary {
                state,
                words: words.to_string(),
            })
        };
        if self.sync.removed_here {
            return summary(SyncState::Stopped, "Removed from this workspace");
        }
        if self.sync.problem.is_some() {
            return summary(SyncState::Stopped, "Sync stopped");
        }
        self.sync.service.as_ref()?;
        let connected = &self.sync.devices;
        if connected.is_empty() {
            return summary(SyncState::Alone, "No other device around");
        }
        if connected.len() > NAMED_IN_SUMMARY {
            let words = format!("Synced with {} devices", connected.len());
            return summary(SyncState::Synced, &words);
        }
        let names: Vec<String> = connected
            .iter()
            .map(|device| self.device_label(*device))
            .collect();
        summary(
            SyncState::Synced,
            &format!("Synced with {}", names.join(" and ")),
        )
    }

    /// A connected device's name in the list, or its short id until it
    /// named itself.
    fn device_label(&self, device: DeviceId) -> String {
        self.sync
            .listed
            .iter()
            .find(|listed| listed.id == device.sync_id() && !listed.name.is_empty())
            .map_or_else(|| device.to_string(), |listed| listed.name.clone())
    }

    /// The line at the sidebar's foot; a click opens Settings › Sync.
    pub(super) fn render_sync_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let summary = self.sync_summary()?;
        let palette = theme::palette(cx);
        let dot_colour: Hsla = match summary.state {
            SyncState::Synced => palette.accent,
            SyncState::Alone => palette.dot,
            SyncState::Stopped => palette.danger,
        };
        Some(
            div()
                .id("sync-line")
                .debug_selector(|| "sync-line".to_string())
                .mx(px(theme::SIDEBAR_CONTENT_INSET))
                .px(px(4.))
                .py(px(2.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(4.))
                .text_size(px(12.))
                .text_color(palette.text_muted)
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(palette.hover))
                .child(div().flex_none().size(px(6.)).rounded_full().bg(dot_colour))
                .child(div().truncate().child(summary.words))
                .on_click(cx.listener(|editor, _, window, cx| {
                    window.focus(&editor.focus_handle, cx);
                    editor.open_sync_settings(cx);
                }))
                .into_any_element(),
        )
    }

    /// Opens the Settings panel on its Sync section.
    pub(super) fn open_sync_settings(&mut self, cx: &mut Context<Self>) {
        if self.settings_panel.is_none() {
            self.toggle_settings(cx);
        }
        if let Some(panel) = &mut self.settings_panel {
            panel.search_field = TextField::all_selected("Sync");
            panel.focus = SettingsFocus::Search;
        }
        cx.notify();
    }

    /// A click on this device's name: it takes the keyboard, selected.
    fn focus_device_name(&mut self, cx: &mut Context<Self>) {
        if let Some(panel) = &mut self.settings_panel {
            let text = panel.device_name_field.text().to_string();
            panel.device_name_field = TextField::all_selected(text);
            panel.focus = SettingsFocus::DeviceName;
            cx.notify();
        }
    }

    /// Settings › Sync: on or off on this device, what it does now, its
    /// name and the workspace's other devices.
    pub(super) fn render_sync_rows(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let editor = cx.entity();
        let status = self.sync_status();
        let muted = theme::palette(cx).text_muted;
        let shows_devices = self.sync.on && self.sync.this_device.is_some();
        div()
            .id("settings-sync")
            .debug_selector(|| "settings-sync".to_string())
            .mt(px(12.))
            .pt(px(12.))
            .border_t_1()
            .border_color(theme::palette(cx).stroke)
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().child("Sync"))
            .child(choice_row(
                "Sync on this network",
                "Find this workspace's other devices on this network and exchange changes with them",
                [("On", true), ("Off", false)],
                self.sync.on,
                "settings-sync-on",
                move |on, cx: &mut gpui::App| {
                    editor.update(cx, |editor, cx| editor.set_sync_on(on, cx));
                },
                cx,
            ))
            .children(status.into_iter().map(|line| {
                div().text_size(px(12.)).text_color(muted).child(line)
            }))
            .when(shows_devices, |rows| {
                rows.children(self.render_this_device_row(cx))
                    .children(self.render_other_device_rows(cx))
            })
    }

    /// This device's name, changed by a click on it.
    fn render_this_device_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let panel = self.settings_panel.as_ref()?;
        let has_focus = panel.focus == SettingsFocus::DeviceName;
        let field_container = div()
            .flex()
            .items_center()
            .w(px(200.))
            .h(px(28.))
            .px(px(8.))
            .rounded(px(4.))
            .bg(theme::palette(cx).hover)
            .overflow_hidden();
        let field = if has_focus {
            panel
                .device_name_field
                .render(field_container, "This computer's name", cx)
        } else {
            field_container
                .cursor(CursorStyle::IBeam)
                .child(div().truncate().child(self.this_device_name()))
                .into_any_element()
        };
        let hint = if has_focus {
            "Enter to rename · Esc to close"
        } else {
            "How the other devices call this one: click to rename"
        };
        Some(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div().flex().flex_col().child("This device").child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme::palette(cx).text_muted)
                            .child(hint),
                    ),
                )
                .child(
                    div()
                        .id("settings-device-name")
                        .debug_selector(|| "settings-device-name".to_string())
                        .child(field)
                        .on_click(cx.listener(|editor, _, _, cx| editor.focus_device_name(cx))),
                )
                .into_any_element(),
        )
    }

    /// The workspace's other devices, each with "Remove"; the removed ones
    /// on one line.
    fn render_other_device_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let others: Vec<&SyncDevice> = self
            .sync
            .listed
            .iter()
            .filter(|device| Some(device.id) != self.sync.this_device)
            .collect();
        let mut rows: Vec<AnyElement> = others
            .iter()
            .filter(|device| !device.removed)
            .map(|device| self.render_device_row(device, cx))
            .collect();
        let removed: Vec<&str> = others
            .iter()
            .filter(|device| device.removed)
            .map(|device| device_name(device))
            .collect();
        if !removed.is_empty() {
            rows.push(
                div()
                    .text_size(px(12.))
                    .text_color(theme::palette(cx).text_muted)
                    .child(format!("Removed: {}.", removed.join(", ")))
                    .into_any_element(),
            );
        }
        rows
    }

    /// One other device: its name, whether it is connected, and "Remove",
    /// which asks to be clicked again.
    fn render_device_row(&self, device: &SyncDevice, cx: &mut Context<Self>) -> AnyElement {
        let palette = theme::palette(cx);
        let connected = self
            .sync
            .devices
            .iter()
            .any(|connected| connected.sync_id() == device.id);
        let confirming = self.sync.confirming_removal == Some(device.id);
        let device_id = device.id;
        let button = |id: &'static str, label: &'static str, colour: Hsla| {
            div()
                .id((id, device_index(device_id)))
                .debug_selector(move || id.to_string())
                .px(px(6.))
                .py(px(2.))
                .rounded(px(4.))
                .text_size(px(12.))
                .text_color(colour)
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(palette.hover))
                .child(label)
        };
        let actions = if confirming {
            div()
                .flex()
                .gap(px(4.))
                .child(
                    button("settings-device-keep", "Keep", palette.text).on_click(cx.listener(
                        |editor, _, _, cx| {
                            editor.sync.confirming_removal = None;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    button(
                        "settings-device-remove-for-good",
                        "Remove for good",
                        palette.danger,
                    )
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        editor.remove_device(device_id, cx);
                    })),
                )
        } else {
            div().child(
                button("settings-device-remove", "Remove", palette.text_muted).on_click(
                    cx.listener(move |editor, _, _, cx| {
                        editor.sync.confirming_removal = Some(device_id);
                        cx.notify();
                    }),
                ),
            )
        };
        let detail = if confirming {
            "It will stop syncing with this workspace. It keeps what it has."
        } else if connected {
            "Connected"
        } else {
            "Not around"
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(div().truncate().child(device_name(device).to_string()))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(palette.text_muted)
                            .child(detail),
                    ),
            )
            .child(actions)
            .into_any_element()
    }

    /// The lines Settings › Sync shows under the switch.
    pub(super) fn sync_status(&self) -> Vec<String> {
        if !self.sync.on {
            return Vec::new();
        }
        if self.sync.removed_here {
            return vec![
                "This device was removed from this workspace: it keeps what it has, \
                 but doesn't sync any more."
                    .to_string(),
            ];
        }
        if let Some(problem) = &self.sync.problem {
            return vec![format!("Sync couldn't start: {problem}")];
        }
        if self.sync.service.is_none() {
            return vec!["This workspace doesn't sync.".to_string()];
        }
        let mut lines = Vec::new();
        if self.sync.devices.is_empty() {
            lines.push("No other device of this workspace found on this network yet.".to_string());
        }
        if let Some((device, refusal)) = &self.sync.refused {
            lines.push(refusal_line(*device, refusal));
        }
        lines
    }
}

/// A device's name, "Unnamed device" until it gave itself one.
fn device_name(device: &SyncDevice) -> &str {
    if device.name.is_empty() {
        "Unnamed device"
    } else {
        &device.name
    }
}

/// A number for a device's buttons' element ids, from its id.
fn device_index(device: SyncDeviceId) -> usize {
    usize::from_le_bytes(device.0[..8].try_into().unwrap_or_default())
}

/// What Settings › Sync says of a refused device.
fn refusal_line(device: DeviceId, refusal: &Refusal) -> String {
    match refusal {
        Refusal::NotThisWorkspace | Refusal::Packet(SyncPacketError::NotThisWorkspace) => {
            format!("{device} belongs to another workspace: it isn't synced with.")
        }
        Refusal::OtherProtocol
        | Refusal::Packet(SyncPacketError::NewerFormat(_))
        | Refusal::Packet(SyncPacketError::NewerLayout(_)) => {
            format!("{device} has a newer Atelier: update Atelier to sync with it.")
        }
        Refusal::Packet(SyncPacketError::OlderLayout(_)) => {
            format!("{device} has an older Atelier: update it to sync with this device.")
        }
        Refusal::Packet(_) => format!("{device} sent changes that couldn't be read."),
        Refusal::Removed => {
            format!("{device} was removed from this workspace: it isn't synced with.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::test_support::*;
    use atelier_core::{BlockKind, Caret};
    use gpui::TestAppContext;

    #[gpui::test]
    fn a_removed_device_says_so_and_its_line_opens_the_sync_settings(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(
            cx,
            &[
                (BlockKind::Title, "Garden", 0),
                (BlockKind::Paragraph, "", 0),
            ],
            Caret::new(1, 0),
        );
        editor.update(cx, |editor, cx| {
            editor.sync.removed_here = true;
            cx.notify();
        });
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.sync_summary(),
                Some(SyncSummary {
                    state: SyncState::Stopped,
                    words: "Removed from this workspace".to_string(),
                })
            );
            assert!(editor.sync_status()[0].starts_with("This device was removed"));
        });
        cx.run_until_parked();
        let line = cx
            .debug_bounds("sync-line")
            .expect("the sidebar shows the line");
        cx.simulate_click(line.center(), gpui::Modifiers::none());
        editor.read_with(cx, |editor, _| {
            let panel = editor.settings_panel.as_ref().expect("Settings opened");
            assert_eq!(panel.search_field.text(), "Sync");
        });
    }

    #[test]
    fn an_unnamed_device_is_called_so() {
        let device = SyncDevice {
            id: SyncDeviceId([1; 32]),
            name: String::new(),
            removed: false,
        };
        assert_eq!(device_name(&device), "Unnamed device");
    }
}
