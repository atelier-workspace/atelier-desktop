//! Sync with the workspace's other devices on the local network (ADR
//! 0083): the editor starts `atelier-sync`'s service when the window
//! opens, answers what it asks between two frames, tells it after each
//! save, and keeps the workspace's list of devices (ADR 0087): this
//! device names itself there, and stops syncing once removed from it.
//! Settings › Sync and the sidebar's line are drawn in `sync_settings`.
//!
//! The service runs on a thread of its own; it never touches the
//! workspace. Its events are read every [`EVENTS_EVERY`], on the
//! interface's thread: merging a few changes takes milliseconds there.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use atelier_core::{
    AssetId, DocumentId, KeyVault, ReceivedChanges, SyncDevice, SyncDeviceId, WorkspaceId,
};
use atelier_sync::{
    Answered, DeviceId, Direction, PairingRequest, Refusal, SyncConfig, SyncEvent, SyncService,
    Transfer, Transferred,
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

/// The sync of the open workspace on this device.
pub(super) struct DeviceSync {
    /// The device's preference: sync on this network.
    pub(super) on: bool,
    /// The service, while it runs.
    pub(super) service: Option<SyncService>,
    /// Reads the service's events, while it runs.
    events: Option<Task<()>>,
    /// The devices connected now.
    pub(super) devices: Vec<DeviceId>,
    /// The last device refused, and why: Settings › Sync says it.
    pub(super) refused: Option<(DeviceId, Refusal)>,
    /// Why the service couldn't start, if it couldn't.
    pub(super) problem: Option<String>,
    /// This device, as the workspace's list knows it, once sync started
    /// once.
    pub(super) this_device: Option<SyncDeviceId>,
    /// The workspace's devices, read again whenever the list may have
    /// changed.
    pub(super) listed: Vec<SyncDevice>,
    /// Whether this device was removed from the workspace: it doesn't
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
    /// The device asking for the workspace, until the user answers.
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
        let this_device = config.this_device();
        self.sync.this_device = Some(this_device);
        self.read_sync_devices();
        if self.sync.removed_here {
            log::info!("sync: this device was removed from the workspace");
            return;
        }
        self.name_this_device_once(this_device);
        match SyncService::start(config) {
            Ok(service) => {
                log::info!("sync: started, this device is {}", service.device());
                self.sync.service = Some(service);
                self.accept_pairing();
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

    /// Gives this device the computer's name in the list of devices, the
    /// first time it syncs: a name given since (here or on another
    /// device) stays.
    fn name_this_device_once(&mut self, this_device: SyncDeviceId) {
        let named = self
            .sync
            .listed
            .iter()
            .any(|device| device.id == this_device && !device.name.is_empty());
        if named {
            return;
        }
        match self
            .workspace
            .name_sync_device(this_device, &computer_name())
        {
            Ok(_) => self.read_sync_devices(),
            Err(error) => log::warn!("sync: this device couldn't be named: {error}"),
        }
    }

    /// Reads the workspace's list of devices again, and whether this
    /// device is removed from it.
    fn read_sync_devices(&mut self) {
        match self.workspace.sync_devices() {
            Ok(listed) => self.sync.listed = listed,
            Err(error) => log::warn!("sync: the list of devices couldn't be read: {error}"),
        }
        let this_device = self.sync.this_device;
        self.sync.removed_here = self
            .sync
            .listed
            .iter()
            .any(|device| Some(device.id) == this_device && device.removed);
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
    /// workspace, so the other devices show it too.
    pub(super) fn rename_this_device(&mut self, typed: &str, cx: &mut Context<Self>) {
        let Some(this_device) = self.sync.this_device else {
            return;
        };
        match self.workspace.name_sync_device(this_device, typed) {
            Ok(true) => {
                self.read_sync_devices();
                self.accept_pairing();
                self.sync.changes_saved();
            }
            Ok(false) => {}
            Err(error) => log::warn!("sync: this device couldn't be renamed: {error}"),
        }
        cx.notify();
    }

    /// "Ask to sync again" went through: another device gave the workspace
    /// `granted` to this one, removed earlier, which syncs again as a new
    /// device.
    pub(crate) fn rejoin_sync(
        &mut self,
        granted: WorkspaceId,
        vault: &mut dyn KeyVault,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        match self.workspace.rejoin_sync(granted, vault) {
            Ok(true) => {}
            Ok(false) => return Err("that device gave another workspace".to_string()),
            Err(error) => return Err(error.to_string()),
        }
        self.stop_sync();
        self.sync.removed_here = false;
        self.start_sync(cx);
        cx.notify();
        Ok(())
    }

    /// Lets devices without the workspace ask for it, shown this device's
    /// name.
    fn accept_pairing(&self) {
        let Some(service) = &self.sync.service else {
            return;
        };
        let name = self
            .sync
            .listed
            .iter()
            .find(|device| Some(device.id) == self.sync.this_device)
            .map_or_else(computer_name, |device| device.name.clone());
        service.accept_pairing(Some(&name));
    }

    /// "Remove" in Settings › Sync, clicked a second time: the device is
    /// removed from the workspace, for every device, and let go at once.
    pub(super) fn remove_device(&mut self, device: SyncDeviceId, cx: &mut Context<Self>) {
        self.sync.confirming_removal = None;
        if let Err(error) = self.workspace.remove_sync_device(device) {
            log::warn!("sync: the device couldn't be removed: {error}");
            return cx.notify();
        }
        log::info!("sync: a device was removed from the workspace");
        self.read_sync_devices();
        if let Some(service) = &self.sync.service {
            service.remove(device);
            service.changes_saved();
        }
        cx.notify();
    }

    /// Lets go of the connected devices the list now says are removed
    /// (removed on another device), and stops syncing if this one is.
    fn apply_removals(&mut self) {
        if self.sync.removed_here {
            log::info!("sync: this device was removed from the workspace");
            return self.stop_sync();
        }
        let Some(service) = &self.sync.service else {
            return;
        };
        for connected in &self.sync.devices {
            let removed = self
                .sync
                .listed
                .iter()
                .any(|device| device.id == connected.sync_id() && device.removed);
            if removed {
                service.remove(connected.sync_id());
            }
        }
    }

    /// Reads and answers the service's events.
    pub(super) fn read_sync_events(&mut self, cx: &mut Context<Self>) {
        let state = self.sync_state().map(|(state, _)| state);
        if state != self.sync.shown_state {
            self.sync.shown_state = state;
            cx.notify();
        }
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
                        // The list of devices is in the workspace's own
                        // document: it may have changed too.
                        self.read_sync_devices();
                        self.apply_removals();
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
                    self.device_seen(device);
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
                    self.device_seen(device);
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
                SyncEvent::ThisDeviceRemoved => {
                    if let Some(this_device) = self.sync.this_device
                        && let Err(error) = self.workspace.remove_sync_device(this_device)
                    {
                        log::warn!("sync: the removal couldn't be kept: {error}");
                    }
                    self.read_sync_devices();
                    self.sync.removed_here = true;
                    self.apply_removals();
                    cx.notify();
                    // The service is stopped: its other events don't count.
                    return;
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
                // Only a device joining is told which workspace it is.
                SyncEvent::WorkspaceFound { .. } => {}
            }
        }
    }

    /// Keeps when `device` was last connected, on this device only.
    fn device_seen(&mut self, device: DeviceId) {
        let now = super::trash::seconds_since_1970();
        match self.workspace.sync_device_seen(device.sync_id(), now) {
            Ok(()) => self.read_sync_devices(),
            Err(error) => log::warn!("sync: when a device was seen couldn't be kept: {error}"),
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
