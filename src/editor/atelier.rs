//! The atelier in the editor (ADR 0110): its workspaces, made, offloaded,
//! downloaded, deleted and put back; joining another atelier; its recovery
//! phrase. Drawn by `workspace_switcher` (the sidebar's menu) and
//! `atelier_settings`.
//!
//! What needs the open workspace closed (another one opens, it is deleted,
//! this atelier joins another) is noted, then done as the app restarts.

use std::time::SystemTime;

use atelier_core::{
    Atelier, KeyVault, KeyringWorkspace, NewKey, OpenedAtelier, RecoveryPhrase, StoreError,
    WorkspaceId, WorkspaceKey, WorkspacePlace, open_atelier,
};
use gpui::Context;

use super::Editor;
use super::workspace_name::DEFAULT_WORKSPACE_NAME;
use crate::arrival_screen::NEW_WORKSPACE_NAME;
use crate::{startup, workspaces};

/// What waits for the open workspace to be closed.
enum AfterClosing {
    /// Joining the atelier of this id, with its key.
    Join(WorkspaceId, WorkspaceKey),
    /// Deleting this workspace from every device.
    Delete(WorkspaceId),
}

/// The atelier's side of the editor's state.
#[derive(Default)]
pub(super) struct AtelierState {
    /// `None` for a workspace opened alone (`--workspace`) and in most tests.
    pub(super) atelier: Option<Atelier>,
    /// The workspace open.
    pub(super) open: Option<WorkspaceId>,
    /// Whether the menu of the workspaces is open.
    pub(super) menu_open: bool,
    /// The workspace whose "Delete" was clicked, waiting for the second click.
    pub(super) confirming_deletion: Option<WorkspaceId>,
    /// Whether "Join another atelier" was clicked, waiting for the second.
    pub(super) confirming_join: bool,
    /// The words of the recovery phrase, while Settings shows them.
    pub(super) shown_phrase: Option<Vec<&'static str>>,
    /// Whether the user knows another device deleted the open workspace.
    told_deleted: bool,
    after_closing: Option<AfterClosing>,
    /// The app was asked to restart: the tests don't restart it.
    #[cfg(test)]
    pub(super) restarted: bool,
}

/// A workspace of the atelier, as the menu and Settings show it.
pub(super) struct ShownWorkspace {
    pub(super) id: WorkspaceId,
    pub(super) name: String,
    pub(super) place: WorkspacePlace,
    pub(super) is_open: bool,
    /// Whether it can leave this computer now.
    pub(super) can_offload: bool,
}

impl Editor {
    /// Gives the editor the atelier of its workspace. Without it (tests,
    /// `--workspace`), the sidebar only shows the name, and nothing syncs.
    pub fn use_atelier(&mut self, atelier: Atelier) {
        let source = self.workspace.backup_source();
        self.atelier_state.open = source.ok().flatten().map(|source| source.workspace_id());
        self.atelier_state.atelier = Some(atelier);
        if let Some(id) = self.atelier_state.open {
            self.open_at_next_launch(id);
        }
        self.share_workspace_name();
    }

    /// The workspaces of the atelier, oldest first; those deleted too long
    /// ago to be put back are left out.
    pub(super) fn shown_workspaces(&self) -> Vec<ShownWorkspace> {
        let Some(atelier) = &self.atelier_state.atelier else {
            return Vec::new();
        };
        let now = super::trash::seconds_since_1970();
        let shown = |workspace: KeyringWorkspace| {
            let place = atelier.place_of(&workspace);
            if let WorkspacePlace::Deleted(deleted_at) = place
                && now.saturating_sub(deleted_at) > atelier_core::KEPT_AFTER_DELETION.as_secs()
            {
                return None;
            }
            let can_offload = self
                .sync
                .service
                .as_ref()
                .is_some_and(|sync| sync.can_offload(atelier, workspace.id).unwrap_or(false));
            Some(ShownWorkspace {
                id: workspace.id,
                name: if workspace.name.is_empty() {
                    DEFAULT_WORKSPACE_NAME.to_string()
                } else {
                    workspace.name
                },
                place,
                is_open: self.atelier_state.open == Some(workspace.id),
                can_offload,
            })
        };
        match atelier.workspaces() {
            Ok(listed) => listed.into_iter().filter_map(shown).collect(),
            Err(error) => {
                log::error!("the workspaces couldn't be listed: {error}");
                Vec::new()
            }
        }
    }

    /// The name of the workspace `id`, for a message.
    fn name_of(&self, id: WorkspaceId) -> String {
        self.shown_workspaces()
            .into_iter()
            .find(|workspace| workspace.id == id)
            .map_or_else(|| DEFAULT_WORKSPACE_NAME.to_string(), |shown| shown.name)
    }

    /// Tells the atelier's devices the name of the open workspace, if it
    /// changed: they list it without opening it.
    pub(super) fn share_workspace_name(&mut self) {
        let state = &mut self.atelier_state;
        let (Some(atelier), Some(id)) = (&mut state.atelier, state.open) else {
            return;
        };
        let name = self.workspace.name();
        let known = atelier.workspace(id).ok().flatten();
        if name.is_empty() || known.is_none_or(|known| known.name == name) {
            return;
        }
        match atelier.name_workspace(id, name) {
            Ok(()) => self.share_atelier(),
            Err(error) => log::warn!("the workspace's name couldn't be shared: {error}"),
        }
    }

    /// The atelier changed here: its other devices ask for it.
    pub(super) fn share_atelier(&mut self) {
        if let (Some(atelier), Some(sync)) =
            (&mut self.atelier_state.atelier, &mut self.sync.service)
            && let Err(error) = sync.atelier_changed(atelier)
        {
            log::error!("sync: {error}");
        }
        self.read_sync_devices();
    }

    /// Another device changed the atelier.
    pub(super) fn atelier_received(&mut self) {
        self.read_sync_devices();
        let state = &self.atelier_state;
        let is_deleted = self.shown_workspaces().iter().any(|workspace| {
            workspace.is_open && matches!(workspace.place, WorkspacePlace::Deleted(_))
        });
        if is_deleted && !state.told_deleted {
            self.show_notice(
                "This workspace was deleted on another device. It stays open until you quit; \
                 what you change here meanwhile is kept, as a new workspace.",
            );
        }
        self.atelier_state.told_deleted = is_deleted;
    }

    /// Restarts the app, which closes the workspace the way quitting does.
    // The app restarts for real, using neither; the tests only note it.
    fn restart(&mut self, cx: &mut Context<Self>) {
        #[cfg(not(test))]
        cx.restart();
        #[cfg(test)]
        {
            self.atelier_state.restarted = true;
            cx.notify();
        }
    }

    /// Opens the workspace `id` at the next launches. Returns whether it is
    /// on this computer.
    fn open_at_next_launch(&self, id: WorkspaceId) -> bool {
        let Some(atelier) = &self.atelier_state.atelier else {
            return false;
        };
        let Some(folder) = atelier.folder_of(id) else {
            return false;
        };
        if let Err(error) = workspaces::remember(atelier, &folder) {
            log::warn!("the workspace to open couldn't be remembered: {error}");
        }
        true
    }

    /// A click on a workspace of the menu: opens it, by restarting the app;
    /// one that isn't on this computer is downloaded.
    pub(super) fn choose_workspace(&mut self, id: WorkspaceId, cx: &mut Context<Self>) {
        let shown = self.shown_workspaces().into_iter();
        let Some(chosen) = { shown }.find(|workspace| workspace.id == id) else {
            return;
        };
        match chosen.place {
            WorkspacePlace::Here if !chosen.is_open => {
                self.close_workspace_menu(cx);
                if self.open_at_next_launch(id) {
                    self.restart(cx);
                }
            }
            WorkspacePlace::Elsewhere => self.download_workspace(id, cx),
            _ => {}
        }
    }

    /// "New workspace": makes one, on every device, and opens it.
    pub(super) fn add_workspace(&mut self, cx: &mut Context<Self>) {
        self.close_workspace_menu(cx);
        let Some(atelier) = &mut self.atelier_state.atelier else {
            return;
        };
        let made = atelier
            .create_workspace(NEW_WORKSPACE_NAME)
            .and_then(|workspace| {
                let source = workspace.backup_source()?;
                Ok(source.map(|source| source.workspace_id()))
            });
        match made {
            Ok(Some(id)) => {
                self.open_at_next_launch(id);
                self.restart(cx);
            }
            Ok(None) => {}
            Err(error) => self.say_failed("The workspace couldn't be made", &error, cx),
        }
    }

    /// "Offload": the workspace leaves this computer once a connected device
    /// holds all of it.
    pub(super) fn offload_workspace(&mut self, id: WorkspaceId, cx: &mut Context<Self>) {
        let (Some(atelier), Some(sync)) = (&self.atelier_state.atelier, &mut self.sync.service)
        else {
            return;
        };
        match sync.offload(atelier, id) {
            Ok(true) => {}
            Ok(false) => self.show_notice(
                "Connect another device that has this workspace first: this may be the only copy",
            ),
            Err(error) => self.say_failed("The workspace couldn't be offloaded", &error, cx),
        }
        cx.notify();
    }

    /// "Download": brings an offloaded workspace back.
    pub(super) fn download_workspace(&mut self, id: WorkspaceId, cx: &mut Context<Self>) {
        let (Some(atelier), Some(sync)) = (&mut self.atelier_state.atelier, &mut self.sync.service)
        else {
            self.show_notice("Turn sync on in Settings to download this workspace");
            return cx.notify();
        };
        if let Err(error) = sync.download(atelier, id) {
            self.say_failed("The workspace couldn't be downloaded", &error, cx);
        }
        cx.notify();
    }

    /// "Delete" in Settings: the second click deletes the workspace from
    /// every device. The open one is closed first, by restarting.
    pub(super) fn delete_workspace(&mut self, id: WorkspaceId, cx: &mut Context<Self>) {
        cx.notify();
        if self.atelier_state.confirming_deletion.replace(id) != Some(id) {
            return;
        }
        self.atelier_state.confirming_deletion = None;
        if self.atelier_state.open == Some(id) {
            self.atelier_state.after_closing = Some(AfterClosing::Delete(id));
            return self.restart(cx);
        }
        let Some(atelier) = &mut self.atelier_state.atelier else {
            return;
        };
        let deleted = match &mut self.sync.service {
            Some(sync) => sync.delete(atelier, id),
            None => atelier.delete_workspace(id, SystemTime::now()),
        };
        if let Err(error) = deleted {
            self.say_failed("The workspace couldn't be deleted", &error, cx);
        }
    }

    /// "Restore": puts a deleted workspace back, on every device.
    pub(super) fn restore_workspace(&mut self, id: WorkspaceId, cx: &mut Context<Self>) {
        let Some(atelier) = &mut self.atelier_state.atelier else {
            return;
        };
        match atelier.restore_workspace(id) {
            Ok(()) => self.share_atelier(),
            Err(error) => self.say_failed("The workspace couldn't be restored", &error, cx),
        }
        cx.notify();
    }

    /// Joins the atelier another device gave: this one's workspaces go along,
    /// once the app restarted. Given this same atelier, this device, removed
    /// from it earlier, syncs again at once.
    pub fn join_atelier(
        &mut self,
        id: WorkspaceId,
        key: WorkspaceKey,
        vault: &mut dyn KeyVault,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(atelier) = self
            .atelier_state
            .atelier
            .take_if(|atelier| atelier.id() == id)
        else {
            if self.atelier_state.atelier.is_none() {
                return Err("this workspace has no atelier".to_string());
            }
            self.atelier_state.after_closing = Some(AfterClosing::Join(id, key));
            self.restart(cx);
            return Ok(());
        };
        self.stop_sync();
        let data_folder = atelier.data_folder().to_path_buf();
        let joined = atelier.join(id, key, vault);
        let (atelier, result) = match joined {
            Ok(atelier) => (Some(atelier), Ok(())),
            Err(error) => {
                // It was let go of: opened again as it was.
                let atelier = match open_atelier(&data_folder, vault) {
                    Ok(OpenedAtelier::Ready(atelier)) => Some(atelier),
                    _ => None,
                };
                (atelier, Err(error.to_string()))
            }
        };
        self.atelier_state.atelier = atelier;
        self.sync.removed_here = false;
        self.start_sync(cx);
        cx.notify();
        result
    }

    /// The workspace is closed, the sync stopped: does what waited for it.
    /// The next launch opens on the result.
    pub(super) fn finish_after_closing(&mut self) {
        let Some(waiting) = self.atelier_state.after_closing.take() else {
            return;
        };
        let Some(mut atelier) = self.atelier_state.atelier.take() else {
            return;
        };
        let done = match waiting {
            AfterClosing::Join(id, key) => atelier
                .join(id, key, startup::this_device_vault().as_mut())
                .map(drop),
            AfterClosing::Delete(id) => atelier.delete_workspace(id, SystemTime::now()),
        };
        if let Err(error) = done {
            log::error!("the atelier couldn't be changed as the app restarted: {error}");
        }
    }

    /// Whether `phrase` is the atelier's.
    pub fn is_recovery_phrase(&self, phrase: &RecoveryPhrase) -> Result<bool, String> {
        let atelier = self.atelier_state.atelier.as_ref();
        atelier
            .ok_or("this workspace has no atelier")?
            .is_phrase(phrase)
            .map_err(|error| error.to_string())
    }

    /// "Show the recovery phrase": the system asks for the person first.
    pub(super) fn ask_for_recovery_phrase(&mut self, cx: &mut Context<Self>) {
        let asked = crate::system_authentication::ask("show your recovery phrase", cx);
        cx.spawn(async move |editor, cx| {
            if asked.await {
                editor
                    .update(cx, |editor, cx| editor.show_recovery_phrase(cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Shows the 24 words in Settings, until it closes.
    pub(super) fn show_recovery_phrase(&mut self, cx: &mut Context<Self>) {
        // Settings was closed while the system asked.
        if self.settings_panel.is_none() {
            return;
        }
        let Some(atelier) = &self.atelier_state.atelier else {
            return;
        };
        match atelier.phrase() {
            Ok(Some(phrase)) => self.atelier_state.shown_phrase = Some(phrase.words()),
            Ok(None) => self.show_notice(
                "This computer hasn't received the phrase yet: open Atelier on another device",
            ),
            Err(error) => self.say_failed("The phrase couldn't be read", &error, cx),
        }
        cx.notify();
    }

    /// "New recovery phrase": the system asks for the person first, then a
    /// window shows the words.
    pub(super) fn ask_for_new_phrase(&mut self, cx: &mut Context<Self>) {
        let asked = crate::system_authentication::ask("change your recovery phrase", cx);
        cx.spawn(async move |editor, cx| {
            if !asked.await {
                return;
            }
            cx.update(|cx| match RecoveryPhrase::generate() {
                Ok(phrase) => crate::open_new_phrase_window(editor, phrase, cx),
                Err(error) => log::error!("a phrase couldn't be drawn: {error}"),
            });
        })
        .detach();
    }

    /// Makes `phrase`, kept and checked, the atelier's. The sync starts again
    /// with the new key, and gives it to the other devices.
    pub fn change_recovery_phrase(
        &mut self,
        phrase: &RecoveryPhrase,
        vault: &mut dyn KeyVault,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.stop_sync();
        let changed = match &mut self.atelier_state.atelier {
            Some(atelier) => atelier
                .change_phrase(phrase, vault)
                .map_err(|error| error.to_string()),
            None => Err("this workspace has no atelier".to_string()),
        };
        // The words shown may be the former ones.
        self.atelier_state.shown_phrase = None;
        self.start_sync(cx);
        cx.notify();
        changed
    }

    /// The phrase was changed on another device, which gave `new_key`.
    pub(super) fn take_new_key(&mut self, new_key: &NewKey, cx: &mut Context<Self>) {
        self.stop_sync();
        let mut vault = startup::this_device_vault();
        let taken = self
            .atelier_state
            .atelier
            .as_mut()
            .map(|atelier| atelier.take_new_key(new_key, vault.as_mut()));
        match taken {
            Some(Ok(())) => {
                self.atelier_state.shown_phrase = None;
                self.show_notice(
                    "Your recovery phrase was changed on another device: the words you kept \
                     before are of no use any more",
                );
            }
            // Given again at the next connection.
            Some(Err(error)) => log::error!("sync: the new key couldn't be kept: {error}"),
            None => {}
        }
        self.start_sync(cx);
    }

    /// Settings closes: the words go, and the first clicks are forgotten.
    pub(super) fn forget_atelier_settings(&mut self) {
        let state = &mut self.atelier_state;
        state.confirming_deletion = None;
        state.confirming_join = false;
        state.shown_phrase = None;
    }

    fn say_failed(&mut self, what: &str, error: &StoreError, cx: &mut Context<Self>) {
        self.show_notice(format!("{what}: {error}"));
        cx.notify();
    }

    /// A workspace left this computer, or couldn't.
    pub(super) fn offload_ended(&mut self, id: WorkspaceId, done: bool) {
        let name = self.name_of(id);
        self.show_notice(if done {
            format!("“{name}” is no longer on this computer. Download it again from the menu")
        } else {
            format!("“{name}” stays on this computer: the other device left before it had it all")
        });
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::Caret;
    use gpui::{Entity, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::{
        click, is_drawn, new_atelier, open_editor_on, reopen_atelier, test_vault,
    };

    /// An editor open on "Home", in an atelier that also has "Work".
    fn open_home(
        cx: &mut TestAppContext,
    ) -> (
        tempfile::TempDir,
        Entity<Editor>,
        WorkspaceId,
        &mut VisualTestContext,
    ) {
        let data = tempfile::tempdir().unwrap();
        let mut atelier = new_atelier(data.path());
        let mut home = atelier.create_workspace("Home").unwrap();
        let page = home.create_page("Today");
        home.save_changes().unwrap();
        let work = atelier.create_workspace("Work").unwrap();
        let work_id = work.backup_source().unwrap().unwrap().workspace_id();
        drop(work);
        let (editor, cx) = open_editor_on(cx, home, page, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.use_atelier(atelier);
            cx.notify();
        });
        cx.run_until_parked();
        (data, editor, work_id, cx)
    }

    fn names(editor: &Editor) -> Vec<String> {
        let shown = editor.shown_workspaces().into_iter();
        shown.map(|workspace| workspace.name).collect()
    }

    #[gpui::test]
    fn the_menu_opens_another_workspace_by_restarting(cx: &mut TestAppContext) {
        let (_data, editor, work, cx) = open_home(cx);
        click("workspace-switcher", cx);
        assert!(is_drawn("workspace-menu", cx));

        // The one already open does nothing.
        click("workspace-0", cx);
        editor.read_with(cx, |editor, _| assert!(!editor.atelier_state.restarted));
        click("workspace-1", cx);

        editor.read_with(cx, |editor, _| {
            assert!(editor.atelier_state.restarted);
            let atelier = editor.atelier_state.atelier.as_ref().unwrap();
            assert_eq!(workspaces::to_open(atelier).unwrap().0, work);
        });
    }

    #[gpui::test]
    fn a_new_workspace_is_listed_and_opens_next(cx: &mut TestAppContext) {
        let (_data, editor, _, cx) = open_home(cx);
        click("workspace-switcher", cx);
        click("workspace-add", cx);
        editor.read_with(cx, |editor, _| {
            assert!(editor.atelier_state.restarted);
            assert_eq!(names(editor), ["Home", "Work", NEW_WORKSPACE_NAME]);
        });
    }

    #[gpui::test]
    fn deleting_takes_a_second_click_and_can_be_undone(cx: &mut TestAppContext) {
        let (_data, editor, work, cx) = open_home(cx);
        let place = |editor: &Editor| {
            let shown = editor.shown_workspaces().into_iter();
            shown.map(|shown| shown.place).next_back().unwrap()
        };
        editor.update(cx, |editor, cx| {
            editor.delete_workspace(work, cx);
            assert_eq!(place(editor), WorkspacePlace::Here);
            editor.delete_workspace(work, cx);
            assert!(matches!(place(editor), WorkspacePlace::Deleted(_)));
            assert!(!editor.atelier_state.restarted, "only the open one closes");

            editor.restore_workspace(work, cx);
            assert_eq!(place(editor), WorkspacePlace::Here);
        });
    }

    #[gpui::test]
    fn the_open_workspace_is_deleted_once_closed(cx: &mut TestAppContext) {
        let (data, editor, work, cx) = open_home(cx);
        editor.update(cx, |editor, cx| {
            let home = editor.atelier_state.open.unwrap();
            editor.delete_workspace(home, cx);
            editor.delete_workspace(home, cx);
            assert!(editor.atelier_state.restarted);
            editor.run_closing_steps(cx);
        });
        let atelier = reopen_atelier(data.path());
        assert_eq!(workspaces::to_open(&atelier).unwrap().0, work);
    }

    #[gpui::test]
    fn renaming_the_workspace_renames_it_in_the_atelier(cx: &mut TestAppContext) {
        let (_data, editor, _, cx) = open_home(cx);
        editor.update(cx, |editor, cx| {
            editor.start_renaming_workspace(cx);
        });
        cx.simulate_input("Garden");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(names(editor), ["Garden", "Work"])
        });
    }

    #[gpui::test]
    fn the_phrase_shows_until_settings_closes(cx: &mut TestAppContext) {
        let (_data, editor, _, cx) = open_home(cx);
        cx.simulate_keystrokes("secondary-,");
        editor.update(cx, |editor, cx| editor.show_recovery_phrase(cx));
        cx.run_until_parked();
        editor.update(cx, |editor, cx| {
            let words = editor.atelier_state.shown_phrase.clone().unwrap();
            let phrase = RecoveryPhrase::parse(&words.join(" ")).unwrap();
            assert_eq!(editor.is_recovery_phrase(&phrase), Ok(true));
            editor.close_settings(cx);
            assert!(editor.atelier_state.shown_phrase.is_none());
        });
    }

    #[gpui::test]
    fn a_phrase_changed_elsewhere_is_taken_and_said(cx: &mut TestAppContext) {
        let (_data, editor, _, cx) = open_home(cx);
        // Another device of the same atelier, where the phrase was changed.
        let elsewhere = tempfile::tempdir().unwrap();
        let mut vault = test_vault(elsewhere.path());
        let given = editor.read_with(cx, |editor, _| {
            let atelier = editor.atelier_state.atelier.as_ref().unwrap();
            atelier.keyring().key_to_give().unwrap().unwrap()
        });
        let OpenedAtelier::New(new) = open_atelier(elsewhere.path(), &mut vault).unwrap() else {
            panic!("an empty folder has no atelier");
        };
        let mut other = new.join(given.0, given.1, &mut vault).unwrap();
        let phrase = RecoveryPhrase::generate().unwrap();
        other.change_phrase(&phrase, &mut vault).unwrap();
        let new_key = other.new_key().unwrap().unwrap();

        editor.update(cx, |editor, cx| {
            editor.take_new_key(&new_key, cx);
            assert_eq!(editor.is_recovery_phrase(&phrase), Ok(true));
            assert_eq!(names(editor), ["Home", "Work"]);
        });
    }

    #[gpui::test]
    fn joining_another_atelier_brings_the_workspaces_along(cx: &mut TestAppContext) {
        let (data, editor, _, cx) = open_home(cx);
        let elsewhere = tempfile::tempdir().unwrap();
        let other = new_atelier(elsewhere.path());
        let (id, key) = other.keyring().key_to_give().unwrap().unwrap();
        editor.update(cx, |editor, cx| {
            let mut vault = test_vault(data.path());
            editor.join_atelier(id, key, &mut vault, cx).unwrap();
            assert!(editor.atelier_state.restarted);
            assert_eq!(names(editor), ["Home", "Work"], "nothing moves before");
        });
    }

    #[gpui::test]
    fn joining_from_settings_says_first_who_stays(cx: &mut TestAppContext) {
        let (data, editor, _, cx) = open_home(cx);
        editor.update(cx, |editor, cx| {
            let atelier = editor.atelier_state.atelier.take().unwrap();
            crate::editor::test_support::sync_off_network(editor, atelier);
            editor.sync.this_device = editor.sync.service.as_ref().map(|sync| sync.this_device());
            editor.open_sync_settings(cx);
        });
        let windows = cx.windows().len();
        click("settings-join-atelier", cx);
        assert_eq!(cx.windows().len(), windows, "only explained");
        click("settings-join-atelier", cx);
        assert_eq!(cx.windows().len(), windows + 1);
        drop(data);
    }

    #[gpui::test]
    fn settings_show_each_workspace_with_its_actions(cx: &mut TestAppContext) {
        let (_data, _editor, _, cx) = open_home(cx);
        click("workspace-switcher", cx);
        click("workspace-manage", cx);
        assert!(is_drawn("workspace-delete-0", cx));
        assert!(!is_drawn("workspace-offload-1", cx), "no other device");
        click("workspace-delete-1", cx);
        click("workspace-delete-1", cx);
        assert!(is_drawn("workspace-restore-1", cx));
    }

    #[gpui::test]
    fn a_phrase_typed_is_told_right_or_wrong(cx: &mut TestAppContext) {
        use crate::key_screens::{PhraseTarget, UnlockScreen};

        let (_data, editor, _, cx) = open_home(cx);
        let words = editor.read_with(cx, |editor, _| {
            let atelier = editor.atelier_state.atelier.as_ref().unwrap();
            atelier.phrase().unwrap().unwrap().words().join(" ")
        });
        let target = PhraseTarget::Check(editor.downgrade());
        let (screen, cx) =
            cx.add_window_view(|_, cx| UnlockScreen::new(target, startup::this_device_vault(), cx));
        cx.update(|window, cx| {
            let focus_handle = gpui::Focusable::focus_handle(screen.read(cx), cx);
            window.focus(&focus_handle, cx);
        });
        let other = RecoveryPhrase::generate().unwrap().words().join(" ");

        cx.simulate_input(&other);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(cx.debug_bounds("phrase-is-right").is_none());
        for _ in 0..other.len() {
            cx.simulate_keystrokes("backspace");
        }
        cx.simulate_input(&words);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();

        assert!(cx.debug_bounds("phrase-is-right").is_some());
    }
}
