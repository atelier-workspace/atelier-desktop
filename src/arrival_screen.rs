//! The window of an atelier with no workspace ready on this computer
//! (ADR 0110): it just joined, and they are on their way; or all were
//! offloaded or deleted. It syncs, shows where each is, and opens the first
//! that arrives. A workspace can be made or downloaded from here.

use std::time::Duration;

use atelier_core::{Atelier, KEPT_AFTER_DELETION, KeyringWorkspace, WorkspaceId, WorkspacePlace};
use atelier_sync::{AtelierEvent, AtelierSync};
use gpui::{
    AnyElement, Context, IntoElement, Render, SharedString, Task, Window, div, prelude::*, px,
};

use crate::editor::{computer_name, seconds_since_1970};
use crate::key_screens::{button, screen_frame, sentence, title};
use crate::{startup, theme, window_frame, workspaces};

/// How often the sync's events are read.
const EVENTS_EVERY: Duration = Duration::from_millis(100);

/// The name of a workspace made without choosing one.
pub const NEW_WORKSPACE_NAME: &str = "My workspace";

/// The content of the window.
pub struct ArrivalScreen {
    /// `None` once a workspace opens.
    atelier: Option<Atelier>,
    /// `None` if it couldn't start.
    sync: Option<AtelierSync>,
    error: Option<SharedString>,
    _events: Task<()>,
}

/// Starts syncing `atelier`, or says why it can't.
fn start_sync(atelier: &mut Atelier) -> (Option<AtelierSync>, Option<SharedString>) {
    let started = AtelierSync::start(
        atelier,
        None,
        &computer_name(),
        startup::this_device_vault().as_mut(),
        // The tests never touch the network.
        cfg!(not(test)),
        || {},
    );
    match started {
        Ok(sync) => (Some(sync), None),
        Err(error) => {
            log::warn!("sync: {error}");
            (None, Some(sentence(&error.to_string()).into()))
        }
    }
}

impl ArrivalScreen {
    /// A window that syncs `atelier` at once.
    pub fn new(mut atelier: Atelier, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (sync, error) = start_sync(&mut atelier);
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
            atelier: Some(atelier),
            sync,
            error,
            _events: events,
        }
    }

    fn read_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(atelier), Some(sync)) = (&mut self.atelier, &mut self.sync) else {
            return;
        };
        while let Some(event) = sync.next_event(atelier, None) {
            cx.notify();
            match event {
                AtelierEvent::NewKey(new_key) => {
                    let mut vault = startup::this_device_vault();
                    match atelier.take_new_key(&new_key, vault.as_mut()) {
                        Ok(()) => log::info!("sync: the recovery phrase was changed"),
                        Err(error) => {
                            log::error!("sync: the new key couldn't be kept: {error}");
                            // Given again at the next connection.
                            continue;
                        }
                    }
                    // It still has the former key.
                    self.sync = None;
                    let (sync, error) = start_sync(atelier);
                    (self.sync, self.error) = (sync, error);
                    return;
                }
                AtelierEvent::Failed(error) => log::error!("sync: {error}"),
                _ => {}
            }
        }
        if workspaces::to_open(atelier).is_some() {
            self.open(window, cx);
        }
    }

    /// Opens a workspace that is here, in the editor.
    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(atelier) = self.atelier.take() else {
            return;
        };
        // It lets go of every workspace first.
        self.sync = None;
        let (startup, atelier) =
            startup::open_last_workspace(atelier, startup::this_device_vault());
        crate::show_startup(startup, atelier, cx);
        window.remove_window();
    }

    fn make_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(atelier) = &mut self.atelier else {
            return;
        };
        match atelier.create_workspace(NEW_WORKSPACE_NAME) {
            Ok(workspace) => {
                drop(workspace);
                self.open(window, cx);
            }
            Err(error) => {
                self.error = Some(sentence(&error.to_string()).into());
                cx.notify();
            }
        }
    }

    fn download(&mut self, id: WorkspaceId, cx: &mut Context<Self>) {
        if let (Some(atelier), Some(sync)) = (&mut self.atelier, &mut self.sync)
            && let Err(error) = sync.download(atelier, id)
        {
            self.error = Some(sentence(&error.to_string()).into());
        }
        cx.notify();
    }

    fn restore(&mut self, id: WorkspaceId, cx: &mut Context<Self>) {
        let Some(atelier) = &mut self.atelier else {
            return;
        };
        let restored = atelier
            .restore_workspace(id)
            .and_then(|()| match &mut self.sync {
                Some(sync) => sync.atelier_changed(atelier),
                None => Ok(()),
            });
        if let Err(error) = restored {
            self.error = Some(sentence(&error.to_string()).into());
        }
        cx.notify();
    }

    /// The workspaces of the atelier, those deleted too long ago to be put
    /// back left out.
    fn listed(&self) -> Vec<(KeyringWorkspace, WorkspacePlace)> {
        let Some(atelier) = &self.atelier else {
            return Vec::new();
        };
        let now = seconds_since_1970();
        let workspaces = atelier.workspaces().unwrap_or_default().into_iter();
        workspaces
            .map(|workspace| {
                let place = atelier.place_of(&workspace);
                (workspace, place)
            })
            .filter(|(_, place)| match place {
                WorkspacePlace::Deleted(deleted_at) => {
                    now.saturating_sub(*deleted_at) <= KEPT_AFTER_DELETION.as_secs()
                }
                _ => true,
            })
            .collect()
    }

    /// One workspace: its name, and where it is or what brings it here.
    fn render_workspace(
        &self,
        workspace: KeyringWorkspace,
        place: WorkspacePlace,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = workspace.id;
        let link = |name: &'static str, label: &'static str| {
            div()
                .id(SharedString::from(format!("{name}-{}", id.0)))
                .debug_selector(move || name.to_string())
                .text_color(theme::palette(cx).accent)
                .cursor_pointer()
                .child(label)
        };
        let action = match place {
            WorkspacePlace::Elsewhere => link("arrival-download", "Download")
                .on_click(cx.listener(move |screen, _, _, cx| screen.download(id, cx)))
                .into_any_element(),
            WorkspacePlace::Deleted(_) => link("arrival-restore", "Deleted: restore it")
                .on_click(cx.listener(move |screen, _, _, cx| screen.restore(id, cx)))
                .into_any_element(),
            WorkspacePlace::Here | WorkspacePlace::Downloading => div()
                .text_color(theme::palette(cx).text_muted)
                .child("Downloading…")
                .into_any_element(),
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(div().truncate().child(workspace.name))
            .child(action)
            .into_any_element()
    }
}

/// What the window says when none is on its way: all are elsewhere, or
/// deleted.
const NONE_HERE_TEXT: &str = "Your atelier has no workspace on this computer. Download one from \
    your other devices, or make a new one.";

/// What the window says of the workspaces to come.
const WAITING_TEXT: &str = "Your workspaces come from your other devices: open Atelier on one of \
    them, on the same network. The first to arrive opens here.";

impl Render for ArrivalScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = theme::palette(cx).text_muted;
        let listed = self.listed();
        // An empty list hasn't been received yet, if the atelier was joined.
        let is_waiting = listed.is_empty()
            || listed
                .iter()
                .any(|(_, place)| *place == WorkspacePlace::Downloading);
        let (heading, text) = if is_waiting {
            ("Bringing your workspaces…", WAITING_TEXT)
        } else {
            ("No workspace here", NONE_HERE_TEXT)
        };
        let rows: Vec<AnyElement> = listed
            .into_iter()
            .map(|(workspace, place)| self.render_workspace(workspace, place, cx))
            .collect();
        let screen = screen_frame(window, cx)
            .debug_selector(|| "arrival-screen".to_string())
            .child(title(heading))
            .child(div().text_color(muted).child(text))
            .children(rows)
            .when_some(self.error.clone(), |screen, error| {
                screen.child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme::palette(cx).danger)
                        .child(error),
                )
            })
            .child(div().flex().child(
                button("arrival-new", "Make a new workspace", false, cx).on_click(
                    cx.listener(|screen, _, window, cx| screen.make_workspace(window, cx)),
                ),
            ));
        window_frame::frame(screen, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use atelier_core::{InsecureFileKeyVault, OpenedAtelier, open_atelier};
    use gpui::{Modifiers, TestAppContext};

    use super::*;

    #[gpui::test]
    fn it_lists_where_each_workspace_is_and_puts_a_deleted_one_back(cx: &mut TestAppContext) {
        let data = tempfile::tempdir().unwrap();
        let mut vault = InsecureFileKeyVault::new(data.path().join("keys"));
        let Ok(OpenedAtelier::New(mut new)) = open_atelier(data.path(), &mut vault) else {
            panic!("an empty folder has no atelier");
        };
        let mut atelier = new.create(&mut vault).unwrap();
        let home = atelier.create_workspace("Home").unwrap();
        let id = home.backup_source().unwrap().unwrap().workspace_id();
        drop(home);
        atelier.delete_workspace(id, SystemTime::now()).unwrap();

        let (screen, cx) = cx.add_window_view(|window, cx| ArrivalScreen::new(atelier, window, cx));
        cx.run_until_parked();
        let restore = cx.debug_bounds("arrival-restore").expect("drawn");
        cx.simulate_click(restore.center(), Modifiers::none());

        screen.read_with(cx, |screen, _| {
            let atelier = screen.atelier.as_ref().unwrap();
            assert_eq!(workspaces::to_open(atelier).unwrap().0, id);
        });
    }
}
