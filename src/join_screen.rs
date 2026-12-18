//! Joining a workspace another device holds, with its recovery phrase
//! (ADR 0086), once the phrase was typed (`key_screens`):
//!
//! 1. **Searching**: a sync service with only the phrase's keys looks for
//!    a device of the workspace on this network; the first that proves
//!    the key tells the workspace's id.
//! 2. **Receiving**: the workspace is made, empty and waiting for its
//!    pages; a sync service of the workspace receives them from the other
//!    devices.
//! 3. Once the first pages are here, the editor opens (its own sync
//!    service takes over).
//!
//! The app restarted before the pages came opens here, at step 2: an empty
//! joined workspace never gets the welcome pages, which would go to every
//! device.

use std::time::Duration;

use atelier_core::{JoiningWorkspace, KeyVault, Workspace};
use atelier_sync::{DeviceId, SyncConfig, SyncEvent, SyncService};
use gpui::{Context, Render, SharedString, Task, Window, div, prelude::*, px};

use crate::key_screens::{button, open_workspace_and_close, screen_frame, sentence, title};
use crate::{startup, theme, window_frame};

/// How often the service's events are read.
const EVENTS_EVERY: Duration = Duration::from_millis(100);

/// Where joining stands.
pub(crate) enum JoinState {
    /// Looking for a device of the workspace.
    Searching {
        joining: Box<JoiningWorkspace>,
        service: SyncService,
    },
    /// The workspace is made: its pages are on their way.
    Receiving {
        workspace: Box<Workspace>,
        service: SyncService,
        /// The device the pages come from, once connected.
        from: Option<DeviceId>,
    },
    /// Over: the editor or the onboarding took the workspace.
    Done,
}

/// The window of a device joining a workspace.
pub struct JoinScreen {
    state: JoinState,
    /// Where the workspace's key goes.
    vault: Box<dyn KeyVault>,
    /// What went wrong last, said under the explanation.
    error: Option<SharedString>,
    /// Reads the service's events while the window is open.
    _events: Task<()>,
}

/// What a join window starts from.
pub enum JoinStart {
    /// The phrase was just typed: look for a device of the workspace.
    Search(Box<JoiningWorkspace>),
    /// A workspace joined before the app last quit, still empty.
    Receive(Box<Workspace>),
}

impl JoinStart {
    /// Starts the sync service this step needs.
    ///
    /// # Errors
    ///
    /// When the service can't start (no network, a socket refused). The
    /// workspace, or the empty folder, is dropped with the error: the next
    /// launch finds them as they were.
    pub(crate) fn start(self, vault: &mut dyn KeyVault) -> Result<JoinState, String> {
        match self {
            JoinStart::Search(joining) => {
                let config =
                    SyncConfig::for_joining(&joining, true).map_err(|error| error.to_string())?;
                let service = SyncService::start(config).map_err(|error| error.to_string())?;
                log::info!("join: looking for a device of the workspace");
                Ok(JoinState::Searching { joining, service })
            }
            JoinStart::Receive(workspace) => {
                let service = start_workspace_sync(&workspace, vault)?;
                log::info!("join: waiting for the workspace's pages");
                Ok(JoinState::Receiving {
                    workspace,
                    service,
                    from: None,
                })
            }
        }
    }
}

impl JoinScreen {
    /// The window, at `state` (see [`JoinStart::start`]).
    pub(crate) fn new(
        state: JoinState,
        vault: Box<dyn KeyVault>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let events = cx.spawn_in(window, async move |screen, cx| {
            loop {
                cx.background_executor().timer(EVENTS_EVERY).await;
                if screen
                    .update_in(cx, |screen, window, cx| screen.read_events(window, cx))
                    .is_err()
                {
                    return;
                }
            }
        });
        Self {
            state,
            vault,
            error: None,
            _events: events,
        }
    }

    /// Reads the service's events and answers them.
    fn read_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut found = None;
        let mut ready = false;
        match &mut self.state {
            JoinState::Searching { service, .. } => {
                while let Some(event) = service.try_event() {
                    match event {
                        SyncEvent::WorkspaceFound {
                            device,
                            workspace_id,
                        } => {
                            log::info!("join: {device} holds the workspace");
                            found = Some(workspace_id);
                        }
                        SyncEvent::Refused { device, refusal } => {
                            log::warn!("join: {device} refused: {refusal:?}");
                        }
                        _ => {}
                    }
                }
            }
            JoinState::Receiving {
                workspace,
                service,
                from,
            } => {
                while let Some(event) = service.try_event() {
                    match event {
                        SyncEvent::Request(request) => {
                            if let Err(error) = request.answer(workspace) {
                                log::error!("join: the workspace couldn't answer: {error}");
                                self.error = Some(sentence(&error.to_string()).into());
                            }
                        }
                        SyncEvent::Connected(device) => {
                            log::info!("join: receiving from {device}");
                            *from = Some(device);
                            cx.notify();
                        }
                        SyncEvent::Disconnected(device) if *from == Some(device) => {
                            *from = None;
                            cx.notify();
                        }
                        SyncEvent::Refused { device, refusal } => {
                            log::warn!("join: {device} refused: {refusal:?}");
                        }
                        _ => {}
                    }
                }
                ready = !workspace.is_waiting_for_its_pages().unwrap_or(true);
            }
            JoinState::Done => {}
        }
        if let Some(workspace_id) = found {
            self.make_workspace(workspace_id, cx);
        }
        if ready {
            self.open_editor(window, cx);
        }
    }

    /// Makes the workspace the other device told of, and starts its sync.
    fn make_workspace(&mut self, workspace_id: atelier_core::WorkspaceId, cx: &mut Context<Self>) {
        let JoinState::Searching { mut joining, .. } =
            std::mem::replace(&mut self.state, JoinState::Done)
        else {
            return;
        };
        // The search's service stops here: the workspace's own takes over.
        let made = joining
            .create(workspace_id, self.vault.as_mut())
            .map_err(|error| error.to_string())
            .and_then(|workspace| {
                let service = start_workspace_sync(&workspace, self.vault.as_mut())?;
                Ok((workspace, service))
            });
        match made {
            Ok((workspace, service)) => {
                log::info!("join: workspace made, waiting for its pages");
                self.state = JoinState::Receiving {
                    workspace: Box::new(workspace),
                    service,
                    from: None,
                };
            }
            Err(error) => {
                log::error!("join: the workspace couldn't be made: {error}");
                self.error = Some(sentence(&error).into());
                // The folder is still empty: search again.
                match SyncConfig::for_joining(&joining, true)
                    .map_err(|error| error.to_string())
                    .and_then(|config| {
                        SyncService::start(config).map_err(|error| error.to_string())
                    }) {
                    Ok(service) => self.state = JoinState::Searching { joining, service },
                    Err(error) => self.error = Some(sentence(&error).into()),
                }
            }
        }
        cx.notify();
    }

    /// The pages are here: opens the editor, and closes this window. The
    /// editor starts the workspace's sync again.
    fn open_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let JoinState::Receiving {
            workspace, service, ..
        } = std::mem::replace(&mut self.state, JoinState::Done)
        else {
            return;
        };
        drop(service);
        log::info!("join: the pages are here, opening the workspace");
        open_workspace_and_close(*workspace, window, cx);
    }

    /// "Back": gives up joining, and shows the onboarding of a new
    /// workspace again.
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let JoinState::Searching { joining, service } =
            std::mem::replace(&mut self.state, JoinState::Done)
        else {
            return;
        };
        drop(service);
        match joining.give_up() {
            Ok(new_workspace) => {
                let vault = std::mem::replace(&mut self.vault, startup::this_device_vault());
                crate::open_onboarding_window(Box::new(new_workspace), vault, cx);
                window.remove_window();
            }
            Err(error) => {
                self.error = Some(sentence(&error.to_string()).into());
                cx.notify();
            }
        }
    }
}

/// Starts the sync of the joined `workspace`, with this device's secret
/// for it (kept in `vault`).
fn start_workspace_sync(
    workspace: &Workspace,
    vault: &mut dyn KeyVault,
) -> Result<SyncService, String> {
    let config = SyncConfig::for_workspace(workspace, vault, true)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "this workspace can't sync".to_string())?;
    SyncService::start(config).map_err(|error| error.to_string())
}

/// What the window says while searching: where the other device must be.
const SEARCHING_TEXT: &str = "Open Atelier on a computer that already has this workspace, on the \
    same network, with Settings › Sync on. Your pages come from it, encrypted, and never leave \
    the network.";

/// What it adds when nothing answers: a phrase that isn't this workspace's
/// finds no device.
const SEARCHING_HINT: &str = "Nothing found after a while? Check the 24 words: another phrase \
    finds no device. On Linux, the firewall must let mDNS through (UDP port 5353).";

impl Render for JoinScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (heading, text): (&'static str, SharedString) = match &self.state {
            JoinState::Searching { .. } => {
                ("Looking for your other devices…", SEARCHING_TEXT.into())
            }
            JoinState::Receiving { from: Some(device), .. } => (
                "Receiving your pages…",
                format!("From {device}. The workspace opens as soon as they are here.").into(),
            ),
            JoinState::Receiving { from: None, .. } => (
                "Waiting for your pages…",
                "This computer joined the workspace. Open Atelier on one of your other devices, on \
                 the same network: the pages come from it."
                    .into(),
            ),
            JoinState::Done => ("Opening your workspace…", SharedString::default()),
        };
        let searching = matches!(self.state, JoinState::Searching { .. });
        let screen = screen_frame(window, cx)
            .debug_selector(|| "join-screen".to_string())
            .child(title(heading))
            .child(div().text_color(theme::palette(cx).text_muted).child(text))
            .when(searching, |screen| {
                screen.child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::palette(cx).text_muted)
                        .child(SEARCHING_HINT),
                )
            })
            .when_some(self.error.clone(), |screen, error| {
                screen.child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme::palette(cx).danger)
                        .child(error),
                )
            })
            .when(searching, |screen| {
                screen.child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .child(button("join-back", "Back", false, cx).on_click(
                            cx.listener(|screen, _, window, cx| screen.back(window, cx)),
                        )),
                )
            });
        window_frame::frame(screen, window, cx)
    }
}
