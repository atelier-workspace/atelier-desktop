//! Settings › Sync (ADR 0087): the switch, this device's name, the
//! atelier's other devices with "Remove", and joining another atelier. The sync itself is in
//! `sync`; its icon and panel in `sync_panel`.

use crate::joining::JoinInto;
use crate::key_screens::button;
use atelier_core::{SyncDevice, SyncDeviceId, SyncPacketError};
use atelier_sync::{DeviceId, Refusal};
use gpui::{AnyElement, Context, CursorStyle, Hsla, IntoElement, div, prelude::*, px};

use super::Editor;
use super::settings::SettingsFocus;
use super::text_field::TextField;
use super::updates_settings::choice_row;
use crate::theme;

impl Editor {
    /// Opens the Settings panel on its Sync section.
    pub(super) fn open_sync_settings(&mut self, cx: &mut Context<Self>) {
        self.open_settings_on("Sync", cx);
    }

    /// Opens the Settings panel on the section called `section`.
    pub(super) fn open_settings_on(&mut self, section: &str, cx: &mut Context<Self>) {
        if self.settings_panel.is_none() {
            self.toggle_settings(cx);
        }
        if let Some(panel) = &mut self.settings_panel {
            panel.search_field = TextField::all_selected(section);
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
    /// name and the atelier's other devices.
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
                "Find your other devices on this network and keep your workspaces the same on all of them",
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
            .when(self.sync.on && self.sync.removed_here, |rows| {
                rows.child(div().flex().child(
                    button("settings-sync-rejoin", "Ask to sync again", false, cx)
                        .on_click(cx.listener(|editor, _, _, cx| editor.open_pairing(cx))),
                ))
            })
            .when(shows_devices && !self.sync.removed_here, |rows| {
                rows.children(self.render_this_device_row(cx))
                    .children(self.render_other_device_rows(cx))
                    .child(self.render_join_row(cx))
            })
    }

    /// Opens the window that asks a device of an atelier to join it.
    fn open_pairing(&mut self, cx: &mut Context<Self>) {
        self.atelier_state.confirming_join = false;
        let into = JoinInto::Open(cx.entity().downgrade());
        crate::open_pairing_window(into, crate::startup::this_device_vault(), cx);
    }

    /// "Join another atelier": a second click confirms, once what it changes
    /// was said.
    fn render_join_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let confirming = self.atelier_state.confirming_join;
        let has_other_devices = self
            .sync
            .listed
            .iter()
            .any(|device| Some(device.id) != self.sync.this_device && !device.removed);
        let detail = match (confirming, has_other_devices) {
            (false, _) => "For devices that each started on their own",
            (true, false) => {
                "The workspaces of this computer go to the other atelier's devices, and theirs \
                 come here. Its recovery phrase replaces yours. Atelier then restarts."
            }
            (true, true) => {
                "The workspaces of this computer go to the other atelier's devices, and theirs \
                 come here. Its recovery phrase replaces yours. The devices above stay in this \
                 atelier, without this computer, until they join the other one too. Atelier then \
                 restarts."
            }
        };
        let label = if confirming {
            "Continue"
        } else {
            "Join another atelier…"
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div().flex_1().min_w_0().child("Other atelier").child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::palette(cx).text_muted)
                        .child(detail),
                ),
            )
            .child(
                super::settings::settings_button("settings-join-atelier", label, cx)
                    .debug_selector(|| "settings-join-atelier".to_string())
                    .on_click(cx.listener(|editor, _, _, cx| {
                        if editor.atelier_state.confirming_join {
                            editor.open_pairing(cx);
                        } else {
                            editor.atelier_state.confirming_join = true;
                        }
                        cx.notify();
                    })),
            )
            .into_any_element()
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

    /// The atelier's other devices, each with "Remove"; the removed ones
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
            "It will stop syncing with your other devices. It keeps what it has."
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
                "This device was removed from this atelier: it keeps what it has, \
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
            lines.push("None of your other devices found on this network yet.".to_string());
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

/// Whether a refusal is worth telling the user: one that asks them to
/// do something (update Atelier) or explains a device left out. A device
/// of another atelier is not: one nearby (a neighbour's) is the usual case, and nothing to fix.
pub(super) fn needs_the_user(refusal: &Refusal) -> bool {
    !matches!(
        refusal,
        Refusal::NotThisWorkspace | Refusal::Packet(SyncPacketError::NotThisWorkspace)
    )
}

/// What Settings › Sync says of a refused device.
fn refusal_line(device: DeviceId, refusal: &Refusal) -> String {
    match refusal {
        Refusal::NotThisWorkspace | Refusal::Packet(SyncPacketError::NotThisWorkspace) => {
            format!("{device} belongs to another atelier: it isn't synced with.")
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
            format!("{device} was removed from this atelier: it isn't synced with.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::test_support::*;
    use atelier_core::{BlockKind, Caret};
    use gpui::TestAppContext;

    #[test]
    fn a_device_of_another_atelier_is_not_worth_telling() {
        assert!(!needs_the_user(&Refusal::NotThisWorkspace));
        assert!(!needs_the_user(&Refusal::Packet(
            SyncPacketError::NotThisWorkspace
        )));
        assert!(needs_the_user(&Refusal::OtherProtocol));
        assert!(needs_the_user(&Refusal::Removed));
    }

    #[gpui::test]
    fn the_off_choice_stays_inside_the_settings(cx: &mut TestAppContext) {
        let (_editor, cx) = open_editor(
            cx,
            &[
                (BlockKind::Title, "Garden", 0),
                (BlockKind::Paragraph, "", 0),
            ],
            Caret::new(1, 0),
        );
        cx.simulate_keystrokes("secondary-,");
        cx.run_until_parked();
        let panel = cx.debug_bounds("settings-panel").expect("drawn");
        let off = cx.debug_bounds("settings-sync-on-1").expect("drawn");
        assert!(
            off.right() <= panel.right(),
            "Off ends at {:?}, the panel at {:?}",
            off.right(),
            panel.right()
        );
    }

    #[test]
    fn an_unnamed_device_is_called_so() {
        let device = SyncDevice {
            id: SyncDeviceId([1; 32]),
            name: String::new(),
            removed: false,
            last_seen: None,
        };
        assert_eq!(device_name(&device), "Unnamed device");
    }
}
