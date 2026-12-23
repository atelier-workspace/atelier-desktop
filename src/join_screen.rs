//! Joining the atelier of a recovery phrase (ADR 0086, 0106), once the
//! phrase was typed (`key_screens`): a sync service with only the phrase's
//! key looks for a device of the atelier on this network. The first that
//! proves the key tells which atelier it is, and `joining` takes it from
//! there.

use std::time::Duration;

use atelier_core::{KeyVault, WorkspaceId, WorkspaceKey};
use atelier_sync::{SyncConfig, SyncEvent, SyncService};
use gpui::{Context, Render, SharedString, Task, Window, div, prelude::*, px};

use crate::joining::JoinInto;
use crate::key_screens::{button, screen_frame, sentence, title};
use crate::{startup, theme, window_frame};

/// How often the service's events are read.
const EVENTS_EVERY: Duration = Duration::from_millis(100);

/// The window of a computer looking for an atelier.
pub struct JoinScreen {
    into: JoinInto,
    key: WorkspaceKey,
    /// Where the atelier's key goes.
    vault: Box<dyn KeyVault>,
    /// `None` once the atelier was found, or if the search couldn't start.
    service: Option<SyncService>,
    /// What went wrong last, said under the explanation.
    error: Option<SharedString>,
    _events: Task<()>,
}

impl JoinScreen {
    /// A window that starts looking at once for the atelier of `key`.
    pub fn new(
        into: JoinInto,
        key: WorkspaceKey,
        vault: Box<dyn KeyVault>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let started = SyncConfig::for_joining(&key, true)
            .map_err(|error| error.to_string())
            .and_then(|config| SyncService::start(config).map_err(|error| error.to_string()));
        let (service, error) = match started {
            Ok(service) => (Some(service), None),
            Err(error) => {
                log::warn!("join: {error}");
                (None, Some(sentence(&error).into()))
            }
        };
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
            into,
            key,
            vault,
            service,
            error,
            _events: events,
        }
    }

    fn read_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut found = None;
        while let Some(event) = self.service.as_ref().and_then(SyncService::try_event) {
            match event {
                SyncEvent::WorkspaceFound {
                    device,
                    workspace_id,
                } => {
                    log::info!("join: {device} has the atelier");
                    found = Some(workspace_id);
                }
                SyncEvent::Refused { device, refusal } => {
                    log::warn!("join: {device} refused: {refusal:?}");
                }
                _ => {}
            }
        }
        if let Some(id) = found {
            self.join(id, window, cx);
        }
    }

    fn join(&mut self, id: WorkspaceId, window: &mut Window, cx: &mut Context<Self>) {
        // The search stops here: the atelier's own sync takes over.
        self.service = None;
        let vault = std::mem::replace(&mut self.vault, startup::this_device_vault());
        match self.into.join(id, self.key.clone(), vault, cx) {
            Ok(()) => window.remove_window(),
            Err(error) => {
                log::error!("join: the atelier couldn't be joined: {error}");
                self.error = Some(sentence(&error).into());
                cx.notify();
            }
        }
    }

    /// "Back": gives up joining.
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.into.back_to_onboarding(false, cx) {
            window.remove_window();
        }
    }
}

/// What the window says while searching: where the other device must be.
const SEARCHING_TEXT: &str = "Open Atelier on a device that already has this atelier, on the \
    same network, with Settings › Sync on. Your workspaces come from it, encrypted, and never \
    leave the network.";

/// What it adds when nothing answers: a phrase that isn't this atelier's
/// finds no device.
const SEARCHING_HINT: &str = "Nothing found after a while? Check the 24 words: another phrase \
    finds no device. On Linux, the firewall must let mDNS through (UDP port 5353).";

impl Render for JoinScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = theme::palette(cx).text_muted;
        let screen = screen_frame(window, cx)
            .debug_selector(|| "join-screen".to_string())
            .child(title("Looking for your other devices…"))
            .child(div().text_color(muted).child(SEARCHING_TEXT))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(muted)
                    .child(SEARCHING_HINT),
            )
            .when_some(self.error.clone(), |screen, error| {
                screen.child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme::palette(cx).danger)
                        .child(error),
                )
            })
            .child(
                div().flex().child(
                    button("join-back", "Back", false, cx)
                        .on_click(cx.listener(|screen, _, window, cx| screen.back(window, cx))),
                ),
            );
        window_frame::frame(screen, window, cx)
    }
}
