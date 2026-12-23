//! Sync with the atelier's other devices on the local network (ADR 0083,
//! 0110): the editor starts `atelier-sync`'s [`AtelierSync`] when the window
//! opens, answers what it asks between two frames, tells it after each
//! save, and shows the atelier's list of devices (ADR 0087): this device
//! names itself there, and stops syncing once removed from it. Settings ›
//! Sync and the sidebar's line are drawn in `sync_settings`.
//!
//! The network runs on threads of its own, and so do the workspaces that
//! aren't open; neither touches the open one. The events are read every
//! [`EVENTS_EVERY`], on the interface's thread: merging a few changes takes
//! milliseconds there.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use atelier_core::{AssetId, DocumentId, ReceivedChanges, SyncDevice, SyncDeviceId};
use atelier_sync::{
    AtelierEvent, AtelierSync, DeviceId, Direction, PairingRequest, Refusal, SyncEvent, Transfer,
    Transferred,
};
use gpui::{Context, Pixels, Point, Task};

use super::Editor;
use crate::startup;

/// How often the service's events are read.
const EVENTS_EVERY: Duration = Duration::from_millis(100);

/// How long the sync shows as busy after a transfer ends: on the local
/// network most take a few milliseconds, too short to be seen.
const BUSY_AT_LEAST: Duration = Duration::from_millis(800);

/// How many transfers the sync's panel lists.
const RECENT_TRANSFERS: usize = 12;

/// Something that went between this device and another, as the sync's
/// panel lists it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct RecentTransfer {
    pub(super) device: DeviceId,
    pub(super) direction: Direction,
    pub(super) item: TransferredItem,
    /// Whether it went through (else it is on its way).
    pub(super) done: bool,
}

/// One document, or one image or file, of a transfer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum TransferredItem {
    Document(DocumentId),
    Asset { asset_id: AssetId, bytes: usize },
}

impl TransferredItem {
    /// The items of a transfer: one per document.
    fn of(transferred: &Transferred) -> Vec<TransferredItem> {
        match transferred {
            Transferred::Changes { documents, .. } => documents
                .iter()
                .map(|document| TransferredItem::Document(*document))
                .collect(),
            Transferred::Asset { asset_id, bytes } => vec![TransferredItem::Asset {
                asset_id: *asset_id,
                bytes: *bytes,
            }],
        }
    }
}

/// The sync of the atelier on this device.
pub(super) struct DeviceSync {
    /// The device's preference: sync on this network.
    pub(super) on: bool,
    /// The sync, while it runs.
    pub(super) service: Option<AtelierSync>,
    /// Reads its events, while it runs.
    events: Option<Task<()>>,
    /// The devices connected now.
    pub(super) devices: Vec<DeviceId>,
    /// The last device refused, and why: Settings › Sync says it.
    pub(super) refused: Option<(DeviceId, Refusal)>,
    /// Why the service couldn't start, if it couldn't.
    pub(super) problem: Option<String>,
    /// This device, as the atelier's list knows it, once sync started
    /// once.
    pub(super) this_device: Option<SyncDeviceId>,
    /// The atelier's devices, read again whenever the list may have
    /// changed.
    pub(super) listed: Vec<SyncDevice>,
    /// Whether this device was removed from the atelier: it doesn't
    /// sync any more.
    pub(super) removed_here: bool,
    /// The device whose "Remove" was clicked, waiting for the second
    /// click that confirms it.
    pub(super) confirming_removal: Option<SyncDeviceId>,
    /// How many transfers are on their way with each device.
    pub(super) transferring: HashMap<DeviceId, usize>,
    /// Until when the sync shows as busy, at least.
    pub(super) busy_until: Option<Instant>,
    /// The last transfers, newest first.
    pub(super) recent: VecDeque<RecentTransfer>,
    /// The device asking to join the atelier, until the user answers.
    pub(super) pairing: Option<PairingRequest>,
    /// Where the sync's panel is open (the click on its icon).
    pub(super) panel: Option<Point<Pixels>>,
    /// The state the sidebar's icon shows, to redraw when it changes.
    pub(super) shown_state: Option<super::sync_panel::SyncState>,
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
            this_device: None,
            listed: Vec::new(),
            removed_here: false,
            confirming_removal: None,
            transferring: HashMap::new(),
            busy_until: None,
            recent: VecDeque::new(),
            pairing: None,
            panel: None,
            shown_state: None,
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
    /// workspace has an atelier (and isn't read-only). What fails is logged
    /// and shown in Settings › Sync: the app works the same without sync.
    pub fn start_sync(&mut self, cx: &mut Context<Self>) {
        if !self.sync.on || self.sync.service.is_some() {
            return;
        }
        self.sync.problem = None;
        let is_read_only = self.is_read_only();
        let Some(atelier) = self
            .atelier_state
            .atelier
            .as_mut()
            .filter(|_| !is_read_only)
        else {
            log::info!("sync: this workspace doesn't sync (without an atelier, or read-only)");
            return;
        };
        let started = AtelierSync::start(
            atelier,
            Some(&self.workspace),
            &computer_name(),
            startup::this_device_vault().as_mut(),
            // The tests never touch the network.
            cfg!(not(test)),
            || {},
        );
        let sync = match started {
            Ok(sync) => sync,
            Err(error) => {
                log::warn!("sync: {error}");
                self.sync.problem = Some(error.to_string());
                return;
            }
        };
        self.sync.this_device = Some(sync.this_device());
        self.sync.removed_here = sync.is_removed();
        self.read_sync_devices();
        if self.sync.removed_here {
            log::info!("sync: this device was removed from the atelier");
            return;
        }
        log::info!("sync: started");
        self.sync.service = Some(sync);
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

    /// Stops the sync: before closing the workspace, or when turned off.
    /// What the device knows of the list of devices stays.
    pub(super) fn stop_sync(&mut self) {
        let on = self.sync.on;
        let this_device = self.sync.this_device;
        let listed = std::mem::take(&mut self.sync.listed);
        let recent = std::mem::take(&mut self.sync.recent);
        let removed_here = self.sync.removed_here;
        let panel = self.sync.panel;
        // Dropping the service stops its thread.
        self.sync = DeviceSync {
            on,
            this_device,
            listed,
            recent,
            removed_here,
            panel,
            ..DeviceSync::default()
        };
    }

    /// Reads the atelier's list of devices again.
    pub(super) fn read_sync_devices(&mut self) {
        let Some(atelier) = &self.atelier_state.atelier else {
            return;
        };
        match atelier.keyring().sync_devices() {
            Ok(listed) => self.sync.listed = listed,
            Err(error) => log::warn!("sync: the list of devices couldn't be read: {error}"),
        }
    }

    /// The name of this device in the list, the computer's name until it
    /// has one.
    pub(super) fn this_device_name(&self) -> String {
        self.sync
            .listed
            .iter()
            .find(|device| Some(device.id) == self.sync.this_device)
            .map(|device| device.name.clone())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(computer_name)
    }

    /// The name given to this device in Settings › Sync: saved in the
    /// atelier, so the other devices show it too.
    pub(super) fn rename_this_device(&mut self, typed: &str, cx: &mut Context<Self>) {
        let (Some(this_device), Some(atelier)) =
            (self.sync.this_device, &mut self.atelier_state.atelier)
        else {
            return;
        };
        match atelier.keyring_mut().name_sync_device(this_device, typed) {
            Ok(true) => self.share_atelier(),
            Ok(false) => {}
            Err(error) => log::warn!("sync: this device couldn't be renamed: {error}"),
        }
        cx.notify();
    }

    /// "Remove" in Settings › Sync, clicked a second time: the device is
    /// removed from the atelier, for every device, and let go at once.
    pub(super) fn remove_device(&mut self, device: SyncDeviceId, cx: &mut Context<Self>) {
        self.sync.confirming_removal = None;
        let Some(atelier) = &mut self.atelier_state.atelier else {
            return;
        };
        match atelier.keyring_mut().remove_sync_device(device) {
            Ok(_) => {
                log::info!("sync: a device was removed from the atelier");
                self.share_atelier();
            }
            Err(error) => log::warn!("sync: the device couldn't be removed: {error}"),
        }
        cx.notify();
    }

    /// Reads and answers the service's events.
    pub(super) fn read_sync_events(&mut self, cx: &mut Context<Self>) {
        let state = self.sync_state().map(|(state, _)| state);
        if state != self.sync.shown_state {
            self.sync.shown_state = state;
            cx.notify();
        }
        while let (Some(atelier), Some(sync)) =
            (&mut self.atelier_state.atelier, &mut self.sync.service)
        {
            let Some(event) = sync.next_event(atelier, Some(&mut self.workspace)) else {
                return;
            };
            self.take_atelier_event(event, cx);
        }
    }

    fn take_atelier_event(&mut self, event: AtelierEvent, cx: &mut Context<Self>) {
        match event {
            AtelierEvent::Changes(received) => {
                self.after_changes_received(&received, cx);
                // Its name may be one of them.
                self.share_workspace_name();
            }
            AtelierEvent::Asset(asset_id) => {
                // Drawn empty while it was missing: read it again.
                self.decoded_images.forget_image(asset_id);
            }
            AtelierEvent::AtelierChanged => self.atelier_received(),
            AtelierEvent::BackgroundChanged(_) => {}
            AtelierEvent::Offloaded(id) => self.offload_ended(id, true),
            AtelierEvent::OffloadStopped(id) => self.offload_ended(id, false),
            AtelierEvent::KeptAsNew(_, name) => self.show_notice(format!(
                "A workspace deleted on another device had changes made here: they are in “{name}”"
            )),
            AtelierEvent::Removed => {
                log::info!("sync: this device was removed from the atelier");
                self.stop_sync();
                self.sync.removed_here = true;
                self.read_sync_devices();
            }
            AtelierEvent::NewKey(new_key) => self.take_new_key(&new_key, cx),
            AtelierEvent::Failed(error) => log::error!("sync: {error}"),
            AtelierEvent::Service(event) => return self.take_service_event(event, cx),
        }
        cx.notify();
    }

    /// What the network tells of devices, transfers and pairing.
    fn take_service_event(&mut self, event: SyncEvent, cx: &mut Context<Self>) {
        match event {
            SyncEvent::Connected(device) => {
                log::info!("sync: connected to {device}");
                self.sync.devices.push(device);
                self.read_sync_devices();
                cx.notify();
            }
            SyncEvent::Disconnected(device) => {
                log::info!("sync: disconnected from {device}");
                self.sync.devices.retain(|connected| *connected != device);
                self.sync.transferring.remove(&device);
                // What was on its way with it didn't arrive.
                self.sync
                    .recent
                    .retain(|transfer| transfer.device != device || transfer.done);
                self.read_sync_devices();
                cx.notify();
            }
            SyncEvent::Transferring { device, transfer } => {
                self.transfer_started(device, &transfer);
                cx.notify();
            }
            SyncEvent::Transferred { device, transfer } => {
                self.transfer_ended(device, &transfer);
                cx.notify();
            }
            SyncEvent::Refused { device, refusal } => {
                if super::sync_settings::needs_the_user(&refusal) {
                    log::warn!("sync: {device} refused: {refusal:?}");
                    self.sync.refused = Some((device, refusal));
                    cx.notify();
                } else {
                    log::info!("sync: {device} refused: {refusal:?}");
                }
            }
            SyncEvent::PairingRequest(request) => {
                self.sync.pairing = Some(request);
                cx.notify();
            }
            SyncEvent::PairingEnded(device) => {
                if self
                    .sync
                    .pairing
                    .as_ref()
                    .is_some_and(|request| request.device == device)
                {
                    self.sync.pairing = None;
                    cx.notify();
                }
            }
            // Answered by the atelier's sync, or for a device joining.
            SyncEvent::Request { .. }
            | SyncEvent::ThisDeviceRemoved
            | SyncEvent::KeptElsewhere { .. }
            | SyncEvent::NewKey { .. }
            | SyncEvent::WorkspaceFound { .. } => {}
        }
    }

    /// A transfer starts: the sync is busy, and its items are listed first
    /// in the panel, on their way.
    pub(super) fn transfer_started(&mut self, device: DeviceId, transfer: &Transfer) {
        *self.sync.transferring.entry(device).or_default() += 1;
        for item in TransferredItem::of(&transfer.what) {
            // Listed once, as it last went (sent or received).
            self.sync.recent.retain(|recent| recent.item != item);
            self.sync.recent.push_front(RecentTransfer {
                device,
                direction: transfer.direction,
                item,
                done: false,
            });
        }
        self.sync.recent.truncate(RECENT_TRANSFERS);
    }

    /// A transfer went through: its items are ticked, and the sync shows
    /// as busy a little longer.
    pub(super) fn transfer_ended(&mut self, device: DeviceId, transfer: &Transfer) {
        if let Some(count) = self.sync.transferring.get_mut(&device) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.sync.transferring.remove(&device);
            }
        }
        let items = TransferredItem::of(&transfer.what);
        for recent in &mut self.sync.recent {
            if recent.device == device
                && recent.direction == transfer.direction
                && items.contains(&recent.item)
            {
                recent.done = true;
            }
        }
        self.sync.busy_until = Some(Instant::now() + BUSY_AT_LEAST);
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

    /// The switch of Settings › Sync: remembered on this device, and
    /// applied at once.
    pub(super) fn set_sync_on(&mut self, on: bool, cx: &mut Context<Self>) {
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

/// The computer's name, as its system shows it ("MacBook Pro"), or
/// "This computer" if it can't be read.
pub(crate) fn computer_name() -> String {
    let name = system_computer_name().unwrap_or_default();
    let name = name.trim();
    if name.is_empty() {
        "This computer".to_string()
    } else {
        name.to_string()
    }
}

#[cfg(target_os = "macos")]
fn system_computer_name() -> Option<String> {
    let output = std::process::Command::new("/usr/sbin/scutil")
        .args(["--get", "ComputerName"])
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(target_os = "linux")]
fn system_computer_name() -> Option<String> {
    std::fs::read_to_string("/proc/sys/kernel/hostname").ok()
}

#[cfg(target_os = "windows")]
fn system_computer_name() -> Option<String> {
    std::env::var("COMPUTERNAME").ok()
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn system_computer_name() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::test_support::*;
    use atelier_core::{
        BlockKind, CanvasPoint, CanvasRect, Caret, ElementKind, Shape, ShapeForm, SqlitePageStore,
        WhiteboardElement, Workspace,
    };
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
            assert_eq!(editor.sync_state(), None);
        });
    }

    #[gpui::test]
    fn what_another_device_adds_to_the_open_whiteboard_is_drawn(cx: &mut TestAppContext) {
        let in_memory = || Workspace::open(SqlitePageStore::open_in_memory().unwrap()).unwrap();
        let mut computer = in_memory();
        let notes = computer.create_page("Notes");
        let board = computer.create_whiteboard("Garden");
        computer.save_changes().unwrap();
        let mut tablet = in_memory();
        let everything = computer.changes_for(&tablet.sync_versions().unwrap());
        tablet.receive_changes(&everything.unwrap()).unwrap();

        let (editor, cx) = open_editor_on(cx, computer, notes, Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.open_document(board, cx));
        cx.run_until_parked();
        assert!(!is_drawn("whiteboard-element-0", cx));

        tablet.open_whiteboard(board).unwrap();
        tablet.edit_whiteboard(board, |board| {
            let note = ElementKind::Shape(Shape::new(ShapeForm::StickyNote));
            let frame = CanvasRect::new(
                CanvasPoint::new(40., 40.),
                ShapeForm::StickyNote.default_size(),
            );
            board.add_element(WhiteboardElement::new(note, frame));
        });
        tablet.save_changes().unwrap();
        editor.update(cx, |editor, cx| {
            let known = editor.workspace.sync_versions().unwrap();
            let changes = tablet.changes_for(&known).unwrap();
            let received = editor.workspace.receive_changes(&changes).unwrap();
            editor.after_changes_received(&received, cx);
        });
        cx.run_until_parked();
        assert!(is_drawn("whiteboard-element-0", cx));
    }

    #[gpui::test]
    fn turned_off_sync_says_nothing(cx: &mut TestAppContext) {
        let (editor, cx) = open_garden(cx);
        editor.update(cx, |editor, cx| {
            editor.set_sync_on(false, cx);
            assert!(editor.sync_status().is_empty());
            assert_eq!(editor.sync_state(), None);
        });
    }
}

#[cfg(test)]
mod name_tests {
    use super::computer_name;

    #[test]
    fn this_computer_always_has_a_name() {
        let name = computer_name();
        assert!(!name.is_empty());
        assert_eq!(name, name.trim());
    }
}
