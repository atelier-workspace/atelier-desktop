//! Sync with the workspace's other devices on the local network (ADR
//! 0083): the editor starts `atelier-sync`'s service when the window
//! opens, answers what it asks between two frames, tells it after each
//! save, and shows the devices in Settings › Sync.
//!
//! The service runs on a thread of its own; it never touches the
//! workspace. Its events are read every [`EVENTS_EVERY`], on the
//! interface's thread: merging a few changes takes milliseconds there.

use std::time::Duration;

use atelier_core::{ReceivedChanges, SyncPacketError};
use atelier_sync::{Answered, DeviceId, Refusal, SyncConfig, SyncEvent, SyncService};
use gpui::{Context, IntoElement, Task, div, prelude::*, px};

use super::Editor;
use super::updates_settings::choice_row;
use crate::startup;
use crate::theme;

/// How often the service's events are read.
const EVENTS_EVERY: Duration = Duration::from_millis(100);

/// The sync of the open workspace on this device.
pub(super) struct DeviceSync {
    /// The device's preference: sync on this network.
    pub(super) on: bool,
    /// The service, while it runs.
    service: Option<SyncService>,
    /// Reads the service's events, while it runs.
    events: Option<Task<()>>,
    /// The devices connected now.
    devices: Vec<DeviceId>,
    /// The last device refused, and why: Settings › Sync says it.
    refused: Option<(DeviceId, Refusal)>,
    /// Why the service couldn't start, if it couldn't.
    problem: Option<String>,
}

impl Default for DeviceSync {
    fn default() -> Self {
        DeviceSync {
            on: true,
            service: None,
            events: None,
            devices: Vec::new(),
            refused: None,
            problem: None,
        }
    }
}

impl DeviceSync {
    /// Tells the connected devices this one saved changes.
    pub(super) fn changes_saved(&self) {
        if let Some(service) = &self.service {
            service.changes_saved();
        }
    }
}

impl Editor {
    /// Starts the sync, if this device's preference allows it and the
    /// workspace syncs (an encrypted workspace on disk, not read-only).
    /// What fails is logged and shown in Settings › Sync: the app works
    /// the same without sync.
    pub fn start_sync(&mut self, cx: &mut Context<Self>) {
        if !self.sync.on || self.sync.service.is_some() {
            return;
        }
        self.sync.problem = None;
        let mut vault = startup::this_device_vault();
        let config = match SyncConfig::for_workspace(&self.workspace, vault.as_mut(), true) {
            Ok(Some(config)) => config,
            Ok(None) => {
                log::info!("sync: this workspace doesn't sync (in memory or read-only)");
                return;
            }
            Err(error) => {
                log::warn!("sync: this device's identity couldn't be read ({error})");
                self.sync.problem = Some(error.to_string());
                return;
            }
        };
        match SyncService::start(config) {
            Ok(service) => {
                log::info!("sync: started, this device is {}", service.device());
                self.sync.service = Some(service);
                self.sync.events = Some(cx.spawn(async move |editor, cx| {
                    loop {
                        cx.background_executor().timer(EVENTS_EVERY).await;
                        if editor
                            .update(cx, |editor, cx| editor.read_sync_events(cx))
                            .is_err()
                        {
                            return;
                        }
                    }
                }));
            }
            Err(error) => {
                log::warn!("sync: {error}");
                self.sync.problem = Some(error.to_string());
            }
        }
    }

    /// Stops the sync: before closing the workspace, or when turned off.
    pub(super) fn stop_sync(&mut self) {
        let on = self.sync.on;
        // Dropping the service stops its thread.
        self.sync = DeviceSync {
            on,
            ..DeviceSync::default()
        };
    }

    /// Reads and answers the service's events.
    fn read_sync_events(&mut self, cx: &mut Context<Self>) {
        let mut events = Vec::new();
        if let Some(service) = &self.sync.service {
            while let Some(event) = service.try_event() {
                events.push(event);
            }
        }
        for event in events {
            match event {
                SyncEvent::Request(request) => match request.answer(&mut self.workspace) {
                    Ok(Answered::Changes(received)) if !received.is_empty() => {
                        self.after_changes_received(&received, cx);
                    }
                    Ok(Answered::Asset(asset_id)) => {
                        // Drawn empty while it was missing: read it again.
                        self.decoded_images.forget_image(asset_id);
                        cx.notify();
                    }
                    Ok(_) => {}
                    Err(error) => log::error!("sync: the workspace couldn't answer: {error}"),
                },
                SyncEvent::Connected(device) => {
                    log::info!("sync: connected to {device}");
                    self.sync.devices.push(device);
                    cx.notify();
                }
                SyncEvent::Disconnected(device) => {
                    log::info!("sync: disconnected from {device}");
                    self.sync.devices.retain(|connected| *connected != device);
                    cx.notify();
                }
                SyncEvent::Refused { device, refusal } => {
                    log::warn!("sync: {device} refused: {refusal:?}");
                    self.sync.refused = Some((device, refusal));
                    cx.notify();
                }
                // Only a device joining is told which workspace it is.
                SyncEvent::WorkspaceFound { .. } => {}
            }
        }
    }

    /// After changes from another device were merged: the open document
    /// may be gone, or shorter than where the cursor was.
    fn after_changes_received(&mut self, received: &ReceivedChanges, cx: &mut Context<Self>) {
        log::info!(
            "sync: received changes of {} documents ({} removed)",
            received.saved_documents.len(),
            received.removed_documents.len()
        );
        self.forget_deleted_pages();
        let open_documents = [self.history.current_document(), self.pane.shown_page];
        if open_documents
            .iter()
            .any(|document| self.workspace.info(*document).is_none())
        {
            self.go_to_a_page_outside_the_trash(None, cx);
            return cx.notify();
        }
        if self.pane.whiteboard.is_none()
            && let Some(page) = self.workspace.page(self.pane.shown_page)
        {
            let caret = page.caret_within(self.pane.caret);
            let block_length = page.blocks[caret.block].text.len();
            if caret != self.pane.caret {
                self.set_caret(caret, cx);
            }
            self.pane.selection_anchor = self.pane.selection_anchor.min(block_length);
        }
        cx.notify();
    }

    /// Settings › Sync: on or off on this device, and what it does now.
    pub(super) fn render_sync_rows(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let editor = cx.entity();
        let status = self.sync_status();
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
                div()
                    .text_size(px(12.))
                    .text_color(theme::palette(cx).text_muted)
                    .child(line)
            }))
    }

    /// The lines Settings › Sync shows under the switch.
    fn sync_status(&self) -> Vec<String> {
        if !self.sync.on {
            return Vec::new();
        }
        if let Some(problem) = &self.sync.problem {
            return vec![format!("Sync couldn't start: {problem}")];
        }
        let Some(service) = &self.sync.service else {
            return vec!["This workspace doesn't sync.".to_string()];
        };
        let mut lines = vec![format!("This device: {}", service.device())];
        if self.sync.devices.is_empty() {
            lines.push("No other device of this workspace found on this network yet.".to_string());
        } else {
            let devices: Vec<String> = self.sync.devices.iter().map(ToString::to_string).collect();
            lines.push(format!("Syncing with {}.", devices.join(", ")));
        }
        if let Some((device, refusal)) = &self.sync.refused {
            lines.push(refusal_line(*device, refusal));
        }
        lines
    }

    /// The switch of Settings › Sync: remembered on this device, and
    /// applied at once.
    fn set_sync_on(&mut self, on: bool, cx: &mut Context<Self>) {
        self.sync.on = on;
        if on {
            self.start_sync(cx);
        } else {
            self.stop_sync();
        }
        if let Some(preferences_file) = &self.preferences_file {
            let preferences = crate::preferences::DevicePreferences {
                sync_on_local_network: on,
                ..preferences_file.load()
            };
            if let Err(error) = preferences_file.save(preferences) {
                log::warn!("the device's preferences weren't saved: {error}");
            }
        }
        cx.notify();
    }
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::test_support::*;
    use atelier_core::{BlockKind, Caret};
    use gpui::TestAppContext;

    fn open_garden(
        cx: &mut TestAppContext,
    ) -> (gpui::Entity<Editor>, &mut gpui::VisualTestContext) {
        open_editor(
            cx,
            &[
                (BlockKind::Title, "Garden", 0),
                (BlockKind::Paragraph, "", 0),
            ],
            Caret::new(1, 0),
        )
    }

    #[gpui::test]
    fn a_workspace_in_memory_doesnt_start_the_sync(cx: &mut TestAppContext) {
        let (editor, cx) = open_garden(cx);
        editor.update(cx, |editor, cx| {
            editor.start_sync(cx);
            assert!(editor.sync.service.is_none());
            assert_eq!(editor.sync_status(), vec!["This workspace doesn't sync."]);
        });
    }

    #[gpui::test]
    fn turned_off_sync_says_nothing(cx: &mut TestAppContext) {
        let (editor, cx) = open_garden(cx);
        editor.update(cx, |editor, cx| {
            editor.set_sync_on(false, cx);
            assert!(editor.sync_status().is_empty());
        });
    }
}
