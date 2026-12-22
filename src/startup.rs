//! Which workspace the app opens at launch, and where it lives on disk
//! (ADR 0007 in the docs repository).
//!
//! - By default, the user's workspace, in the app's data folder:
//!   `~/Library/Application Support/Atelier/workspaces/<id>/` on macOS. The
//!   first launch creates it with the welcome pages; the next ones open it
//!   again, with everything written since. Only an official build uses
//!   that folder (and a local release candidate); every other build uses
//!   "Atelier Dev" (`build_kind`).
//! - `--workspace <folder>`: the workspace in that folder (created if
//!   needed). Useful to try things without touching one's real notes.
//! - `--stress`, `--bench <n>`, `--stress-databases [n]` (see
//!   `stress_databases`), `--stress-whiteboard [n]` (see
//!   `stress_whiteboard`) and `--stress-previews [n]` (see
//!   `stress_previews`): generated workspaces, in memory only, so they
//!   never mix with real notes.
//! - `--simulate-update` and `--simulate-failed-update` (development
//!   builds only): the workspace opens as if a newer version
//!   were making it ready, to see the short screen, then the card of an
//!   update (or the failure screen). Nothing is changed on disk.
//! - `--simulate-newer-workspace` (development builds only): the
//!   screen of a workspace a newer Atelier updated; "Restore" opens the
//!   workspace as it is. Nothing is changed on disk.
//! - `--simulate-read-only-workspace` (development builds only):
//!   the workspace opens read-only, as when a newer Atelier updated it in
//!   a way this version can still read (ADR 0039). Nothing is written.
//!
//! A workspace a newer Atelier updated opens read-only when this version
//! can still read it, with a bar saying so; otherwise its own screen
//! explains (`newer_workspace_screen`).
//!
//! Workspaces on disk are encrypted. Their key is kept in the OS keychain,
//! or, with `--insecure-dev-keys`, in a plain file of the workspace folder:
//! **for scripts and automated tests only**, never for real notes.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use atelier_core::{
    DevicePeerId, DocumentId, InsecureFileKeyVault, KeyVault, LockedFolder, MissingDatabase,
    NewWorkspace, NewerWorkspace, OpenedFolder, PAGE_FORMAT_VERSION, PageFormatError,
    PendingUpgrade, StoreError, SystemKeyVault, Workspace, open_workspace_folder,
};

use crate::build_kind::BUILD_KIND;
use crate::sample;
use crate::stress_databases::StressDatabases;
use crate::stress_previews;
use crate::stress_whiteboard;

/// What the app opens at launch.
pub enum Startup {
    /// A workspace, and the page to show first.
    Ready(Box<Workspace>, DocumentId),
    /// No workspace yet: the onboarding shows its recovery phrase, then
    /// creates it.
    Onboarding(Box<NewWorkspace>, Box<dyn KeyVault>),
    /// No workspace yet, and `--join` (development builds): asks for the
    /// recovery phrase of a workspace to join (ADR 0086).
    Join(Box<NewWorkspace>, Box<dyn KeyVault>),
    /// A workspace joined from another device, whose pages didn't come
    /// yet: the join window waits for them.
    WaitingForPages(Box<Workspace>, Box<dyn KeyVault>),
    /// The recovery phrase is needed: the key isn't on this computer, or
    /// the keys file is missing.
    AskPhrase(Box<LockedFolder>, Box<dyn KeyVault>),
    /// The keys file is here but not the pages (`workspace.db`): put them
    /// back, or start over.
    DatabaseMissing(Box<MissingDatabase>, Box<dyn KeyVault>),
    /// The folder holds another workspace's pages.
    WrongDatabase(PathBuf),
    /// The workspace was saved by an older release: it is made ready for
    /// this one (`upgrade_screen`) before the editor opens.
    NeedsUpgrade(Box<PendingUpgrade>),
    /// A workspace ready to show, opened as if Atelier had just been
    /// updated (`--simulate-update`, `--simulate-failed-update`).
    SimulatedUpdate(Box<Workspace>, DocumentId, UpdateSimulation),
    /// The workspace was updated by a newer Atelier: this version can't
    /// open it (`newer_workspace_screen`).
    Newer(Box<NewerWorkspace>),
    /// A workspace ready to show, shown as if a newer Atelier had updated
    /// it (`--simulate-newer-workspace`).
    SimulatedNewer(Box<Workspace>, DocumentId),
    /// The workspace is already open in another copy of the app.
    AlreadyOpen,
    /// The workspace could not be opened: what went wrong, for the user.
    Failed(OpenFailure),
}

/// Why a workspace can't be opened, as its message window shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenFailure {
    /// What went wrong, in a sentence for the user.
    pub message: String,
    /// Facts that help understand it, label then value, shown in a fixed
    /// width font: the saved format, the versions of Atelier behind the
    /// workspace.
    pub details: Vec<(&'static str, String)>,
    /// The workspace's folder, when known: its window offers to open it.
    pub folder: Option<PathBuf>,
}

impl From<String> for OpenFailure {
    fn from(message: String) -> Self {
        Self {
            message,
            ..Self::default()
        }
    }
}

/// Reads the command line and opens the workspace to show.
pub fn open_from_args() -> Startup {
    let all_args: Vec<String> = std::env::args().collect();
    if let Some(stress) = StressDatabases::from_args(&all_args) {
        let (workspace, start_page) = stress.build();
        return Startup::Ready(Box::new(workspace), start_page);
    }
    if let Some(preview_count) = stress_previews::preview_count_from_args(&all_args) {
        let (workspace, start_page) = stress_previews::build(preview_count);
        return Startup::Ready(Box::new(workspace), start_page);
    }
    if let Some(stroke_count) = stress_whiteboard::stroke_count_from_args(&all_args) {
        let (workspace, start_page) = stress_whiteboard::build(stroke_count);
        return Startup::Ready(Box::new(workspace), start_page);
    }
    let mut args = std::env::args().skip(1);
    let mut workspace_folder = None;
    let mut insecure_dev_keys = false;
    let mut new_folder_start = NewFolderStart::Editor;
    let mut simulation = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--stress" => {
                let (workspace, start_page) = sample::stress();
                return Startup::Ready(Box::new(workspace), start_page);
            }
            "--bench" => {
                let block_count = args
                    .next()
                    .and_then(|count| count.parse().ok())
                    .unwrap_or(10_000);
                let (workspace, start_page) = sample::bench(block_count);
                return Startup::Ready(Box::new(workspace), start_page);
            }
            "--workspace" => workspace_folder = args.next().map(PathBuf::from),
            "--insecure-dev-keys" => insecure_dev_keys = true,
            "--join" => new_folder_start = NewFolderStart::Join,
            "--onboarding" => new_folder_start = NewFolderStart::Onboarding,
            "--simulate-update" => {
                simulation = Some(Simulation::Update(UpdateSimulation::Succeeds));
            }
            "--simulate-failed-update" => {
                simulation = Some(Simulation::Update(UpdateSimulation::Fails));
            }
            "--simulate-newer-workspace" => simulation = Some(Simulation::NewerWorkspace),
            "--simulate-read-only-workspace" => {
                simulation = Some(Simulation::ReadOnlyWorkspace);
            }
            _ => {}
        }
    }
    let chosen_folder = workspace_folder.is_some();
    let folder = match workspace_folder {
        Some(folder) => folder,
        None => match default_workspace_folder() {
            Ok(folder) => folder,
            Err(message) => return Startup::Failed(message.into()),
        },
    };
    if insecure_dev_keys {
        // Set once, at launch: the editor window reads it later.
        let _ = INSECURE_KEYS_FOLDER.set(folder.join("insecure-dev-keys"));
    }
    let startup = open_folder(&folder, this_device_vault());
    let startup = if BUILD_KIND.is_installed_app() {
        startup
    } else {
        development_start(startup, new_folder_start, chosen_folder, &folder)
    };
    match (startup, simulation) {
        (Startup::Ready(workspace, start_page), Some(simulation))
            if !BUILD_KIND.is_installed_app() =>
        {
            match simulation {
                Simulation::Update(update) => {
                    Startup::SimulatedUpdate(workspace, start_page, update)
                }
                Simulation::NewerWorkspace => Startup::SimulatedNewer(workspace, start_page),
                Simulation::ReadOnlyWorkspace => match workspace.into_read_only() {
                    Ok(workspace) => Startup::Ready(Box::new(workspace), start_page),
                    Err(error) => Startup::Failed(error.to_string().into()),
                },
            }
        }
        (startup, _) => startup,
    }
}

/// The folder of the plain key files `--insecure-dev-keys` asked for;
/// unset, this device's keys are in the system keychain.
static INSECURE_KEYS_FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// Where this device keeps its keys: the system keychain, or the plain
/// files of `--insecure-dev-keys`.
pub fn this_device_vault() -> Box<dyn KeyVault> {
    match INSECURE_KEYS_FOLDER.get() {
        Some(folder) => Box::new(InsecureFileKeyVault::new(folder)),
        None => Box::new(SystemKeyVault),
    }
}

/// Makes `workspace` write its sync copies with this device's peer id,
/// kept in `vault` (ADR 0083 §3). Called as the editor opens, before the
/// first change is saved.
///
/// If the vault doesn't answer (an unsigned build whose keychain access
/// was refused, a damaged entry), the workspace keeps the peer id drawn
/// for this opening, which is as safe: the error is only logged. Returns
/// the peer id used, `None` in that case or for a workspace in memory.
pub fn use_this_device_peer_id(
    workspace: &mut Workspace,
    vault: &mut dyn KeyVault,
) -> Option<DevicePeerId> {
    match workspace.use_this_device_peer_id(vault) {
        Ok(peer_id) => peer_id,
        Err(error) => {
            log::warn!(
                "this device's peer id couldn't be read or kept ({error}): \
                 the sync copies use one drawn for this opening"
            );
            None
        }
    }
}

/// What a `--simulate-…` flag asks to see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Simulation {
    /// `--simulate-update`, `--simulate-failed-update`.
    Update(UpdateSimulation),
    /// `--simulate-newer-workspace`.
    NewerWorkspace,
    /// `--simulate-read-only-workspace`.
    ReadOnlyWorkspace,
}

/// What `--simulate-update` (it succeeds) or `--simulate-failed-update`
/// (it fails, then succeeds on "Try again") shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateSimulation {
    /// The short screen, then the editor with the card of an update.
    Succeeds,
    /// The short screen, then the failure screen.
    Fails,
}

/// The version a simulated update comes from.
pub const SIMULATED_PREVIOUS_VERSION: &str = "0.0.0";

/// Opens the encrypted workspace in `folder` with the keys of `vault`.
fn open_folder(folder: &Path, mut vault: Box<dyn KeyVault>) -> Startup {
    let opened = match open_workspace_folder(folder, vault.as_mut()) {
        Ok(opened) => opened,
        Err(StoreError::AlreadyOpen(_)) => return Startup::AlreadyOpen,
        Err(StoreError::WrongDatabase) => return Startup::WrongDatabase(folder.to_path_buf()),
        Err(error) => return open_error(error, folder),
    };
    let failed_in_folder = |failure: OpenFailure| failure_in_folder(failure, folder);
    match opened {
        OpenedFolder::Unlocked(workspace)
            if workspace.is_waiting_for_its_pages().unwrap_or(false) =>
        {
            Startup::WaitingForPages(Box::new(workspace), vault)
        }
        OpenedFolder::Unlocked(workspace) => match ready_to_show(workspace) {
            Ok((workspace, start_page)) => Startup::Ready(Box::new(workspace), start_page),
            Err(failure) => failed_in_folder(failure),
        },
        OpenedFolder::New(new) => Startup::Onboarding(Box::new(new), vault),
        OpenedFolder::Locked(locked) => Startup::AskPhrase(Box::new(locked), vault),
        OpenedFolder::DatabaseMissing(missing) => {
            Startup::DatabaseMissing(Box::new(missing), vault)
        }
        OpenedFolder::NeedsUpgrade(pending) => Startup::NeedsUpgrade(Box::new(pending)),
        OpenedFolder::Newer(newer) => match open_newer(newer) {
            Startup::Failed(failure) => failed_in_folder(failure),
            other => other,
        },
    }
}

/// What a development build shows for a `--workspace` folder with no
/// workspace yet.
#[derive(Clone, Copy, PartialEq, Eq)]
enum NewFolderStart {
    /// Straight to the editor: the onboarding is for real workspaces.
    Editor,
    /// `--onboarding`: the onboarding, to get the recovery phrase another
    /// device joins with.
    Onboarding,
    /// `--join`: the phrase of a workspace to join (ADR 0086).
    Join,
}

/// `startup` as a development build shows it: `new_folder_start` decides
/// for a folder with no workspace yet. Without a `chosen_folder` on the
/// command line, only [`NewFolderStart::Join`] skips the onboarding.
fn development_start(
    startup: Startup,
    new_folder_start: NewFolderStart,
    chosen_folder: bool,
    folder: &Path,
) -> Startup {
    match (startup, new_folder_start) {
        (Startup::Onboarding(new, vault), NewFolderStart::Join) => Startup::Join(new, vault),
        (Startup::Onboarding(new, vault), NewFolderStart::Editor) if chosen_folder => {
            create_without_onboarding(*new, vault, folder)
        }
        (startup, _) => startup,
    }
}

/// Creates a new workspace (with its welcome pages) the way the
/// onboarding's last screen does, without showing it: for a development
/// build's `--workspace` folder. Its recovery phrase is never shown.
fn create_without_onboarding(
    mut new: NewWorkspace,
    mut vault: Box<dyn KeyVault>,
    folder: &Path,
) -> Startup {
    log::info!("development workspace: created without the onboarding");
    match new.create(vault.as_mut()) {
        Ok(workspace) => match ready_to_show(workspace) {
            Ok((workspace, start_page)) => Startup::Ready(Box::new(workspace), start_page),
            Err(failure) => failure_in_folder(failure, folder),
        },
        Err(error) => open_error(error, folder),
    }
}

/// The startup result for a workspace folder that can't be opened (a
/// layout this version refuses, a damaged database…), with its folder.
fn open_error(error: StoreError, folder: &Path) -> Startup {
    failure_in_folder(error.to_string().into(), folder)
}

/// `failure` as a startup result that knows the workspace's `folder`, so
/// its window can offer to open it.
fn failure_in_folder(failure: OpenFailure, folder: &Path) -> Startup {
    Startup::Failed(OpenFailure {
        folder: Some(folder.to_path_buf()),
        ..failure
    })
}

/// A workspace a newer Atelier updated: opened read-only when this
/// version can still read it, otherwise its screen.
fn open_newer(mut newer: NewerWorkspace) -> Startup {
    if !newer.can_be_read() {
        return Startup::Newer(Box::new(newer));
    }
    log::info!(
        "the workspace was updated by Atelier {}: opened read-only",
        newer.written_by().unwrap_or("?")
    );
    match newer
        .open_read_only()
        .map_err(|error| OpenFailure::from(error.to_string()))
        .and_then(ready_to_show)
    {
        Ok((workspace, start_page)) => Startup::Ready(Box::new(workspace), start_page),
        Err(failure) => Startup::Failed(failure),
    }
}

/// Gets an opened workspace ready to show: a new, empty one receives the
/// welcome pages (saved at once). Returns it with the page to show first,
/// the first top-level page.
pub fn ready_to_show(mut workspace: Workspace) -> Result<(Workspace, DocumentId), OpenFailure> {
    // A read-only workspace takes nothing, not even the welcome pages.
    if workspace.document_count() == 0 && !workspace.is_read_only() {
        sample::fill_welcome(&mut workspace);
        workspace
            .save_changes()
            .map_err(|error| OpenFailure::from(error.to_string()))?;
    }
    // Nothing to tidy up here: images no page uses any more go when the app
    // quits (`Workspace::close`, ADR 0022), so opening stays instant.
    // The first top-level page that can be read: pages saved by an older
    // prototype can't (ADR 0009), and the editor needs a page to show.
    let top_level_pages = workspace.root_documents().to_vec();
    if top_level_pages.is_empty() {
        return Err("the workspace has no top-level page".to_string().into());
    }
    let start_page = top_level_pages
        .into_iter()
        .find(|&page_id| workspace.open_page(page_id).is_some());
    match start_page {
        Some(start_page) => Ok((workspace, start_page)),
        None => Err(unreadable_workspace(&mut workspace)),
    }
}

/// Why none of the workspace's top-level pages can be opened, with what
/// helps understand it: the format its pages were saved in, and the
/// versions of Atelier behind it.
fn unreadable_workspace(workspace: &mut Workspace) -> OpenFailure {
    let load_errors = workspace.take_load_errors();
    let older_format = load_errors.iter().find_map(|error| match error {
        StoreError::DamagedPage(_, PageFormatError::OlderPrototype(version)) => Some(*version),
        _ => None,
    });
    let message = match (older_format, load_errors.first()) {
        (Some(_), _) => "the pages of this workspace were saved by an older prototype of \
                         Atelier, which this version no longer reads: create a new workspace"
            .to_string(),
        (None, Some(error)) => {
            format!("none of the top-level pages of this workspace can be opened: {error}")
        }
        (None, None) => "none of the top-level pages of this workspace can be opened".to_string(),
    };
    let mut details = Vec::new();
    if let Some(version) = older_format {
        details.push(("Pages saved in format", version.to_string()));
        details.push(("This version reads format", PAGE_FORMAT_VERSION.to_string()));
    }
    let versions = workspace.versions();
    if let Some(created_by) = &versions.created_by {
        details.push(("Workspace created by", format!("Atelier {created_by}")));
    }
    if let Some(upgrade) = &versions.last_upgrade {
        details.push(("Last upgraded by", format!("Atelier {}", upgrade.by)));
    }
    OpenFailure {
        message,
        details,
        folder: None,
    }
}

/// The folder of the user's workspace: the one already in the app's data
/// folder, or a new one (named after a fresh id) on first launch.
fn default_workspace_folder() -> Result<PathBuf, String> {
    let workspaces = app_data_folder()?.join("workspaces");
    if let Ok(entries) = std::fs::read_dir(&workspaces) {
        let mut existing: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.is_dir())
            .collect();
        // One workspace for now (choosing among several comes later): the
        // oldest, as ids sort by creation time.
        existing.sort();
        if let Some(folder) = existing.into_iter().next() {
            return Ok(folder);
        }
    }
    Ok(workspaces.join(DocumentId::new().0.to_string()))
}

/// Where this build keeps its data (workspaces, backups, preferences): the
/// folder each OS expects, named "Atelier" for the installed app (an
/// official build or a local release candidate) and "Atelier Dev" for a
/// development build, so that one can never change the installed app's
/// workspace (ADRs 0039 and 0043 in the docs repository).
pub(crate) fn app_data_folder() -> Result<PathBuf, String> {
    data_folder(BUILD_KIND.is_installed_app(), |name| {
        std::env::var_os(name).map(PathBuf::from)
    })
}

/// The data folder of the installed app or of a development build, read
/// from `environment` (the process's variables, or fake ones in the tests).
fn data_folder(
    installed_app: bool,
    environment: impl Fn(&str) -> Option<PathBuf>,
) -> Result<PathBuf, String> {
    let folder = if cfg!(target_os = "macos") {
        let name = if installed_app {
            "Atelier"
        } else {
            "Atelier Dev"
        };
        environment("HOME").map(|home| home.join("Library/Application Support").join(name))
    } else if cfg!(target_os = "windows") {
        let name = if installed_app {
            "Atelier"
        } else {
            "Atelier Dev"
        };
        environment("APPDATA").map(|app_data| app_data.join(name))
    } else {
        let name = if installed_app {
            "atelier"
        } else {
            "atelier-dev"
        };
        environment("XDG_DATA_HOME")
            .or_else(|| environment("HOME").map(|home| home.join(".local/share")))
            .map(|data| data.join(name))
    };
    folder.ok_or_else(|| "the home folder could not be found".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake environment where only `HOME` is set.
    fn home_only(name: &str) -> Option<PathBuf> {
        (name == "HOME").then(|| PathBuf::from("/home/someone"))
    }

    #[test]
    fn a_development_build_keeps_its_data_apart() {
        let folder = data_folder(false, home_only).unwrap();
        let name = folder.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name == "Atelier Dev" || name == "atelier-dev",
            "unexpected folder {folder:?}"
        );
        assert_eq!(
            folder.parent(),
            data_folder(true, home_only).unwrap().parent(),
            "both live where the OS expects app data"
        );
    }

    #[test]
    fn the_installed_app_uses_the_atelier_folder() {
        let folder = data_folder(true, home_only).unwrap();
        let name = folder.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name == "Atelier" || name == "atelier",
            "unexpected folder {folder:?}"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn on_macos_the_data_folder_is_in_application_support() {
        assert_eq!(
            data_folder(false, home_only).unwrap(),
            PathBuf::from("/home/someone/Library/Application Support/Atelier Dev")
        );
        assert_eq!(
            data_folder(true, home_only).unwrap(),
            PathBuf::from("/home/someone/Library/Application Support/Atelier")
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn on_linux_the_data_folder_follows_xdg_data_home() {
        let environment = |name: &str| match name {
            "XDG_DATA_HOME" => Some(PathBuf::from("/data")),
            "HOME" => Some(PathBuf::from("/home/someone")),
            _ => None,
        };
        assert_eq!(
            data_folder(false, environment).unwrap(),
            PathBuf::from("/data/atelier-dev")
        );
        assert_eq!(
            data_folder(true, home_only).unwrap(),
            PathBuf::from("/home/someone/.local/share/atelier")
        );
    }

    #[test]
    fn without_a_home_folder_there_is_no_data_folder() {
        assert!(data_folder(false, |_| None).is_err());
    }

    #[test]
    fn the_app_starts_on_the_first_page_that_can_be_read() {
        let (workspace, pages) =
            crate::editor::test_support::workspace_with_old_pages(&["Old", "Today"], &[0]);
        let (_, start_page) = ready_to_show(workspace).expect("one page can be read");
        assert_eq!(start_page, pages[1]);
    }

    #[test]
    fn a_workspace_whose_pages_all_come_from_an_older_prototype_says_so() {
        let (workspace, _) =
            crate::editor::test_support::workspace_with_old_pages(&["Old", "Older"], &[0, 1]);
        let Err(failure) = ready_to_show(workspace) else {
            panic!("no page can be read, so the workspace can't be shown");
        };
        assert!(
            failure.message.contains("older prototype"),
            "{}",
            failure.message
        );
        // The formats, apart, for the window's fixed width lines.
        let detail = |label: &str| {
            failure
                .details
                .iter()
                .find(|(detail_label, _)| *detail_label == label)
                .map(|(_, value)| value.clone())
        };
        assert!(detail("Pages saved in format").is_some_and(|format| {
            format
                .parse::<u16>()
                .is_ok_and(|format| format < PAGE_FORMAT_VERSION)
        }));
        assert_eq!(
            detail("This version reads format"),
            Some(PAGE_FORMAT_VERSION.to_string())
        );
    }

    #[test]
    fn a_failure_keeps_the_workspace_folder_so_the_window_can_open_it() {
        let folder = Path::new("/somewhere/workspace");
        let Startup::Failed(failure) =
            failure_in_folder(OpenFailure::from("broken".to_string()), folder)
        else {
            panic!("a failure stays a failure");
        };
        assert_eq!(failure.folder.as_deref(), Some(folder));
        assert_eq!(failure.message, "broken");
    }

    /// Keys kept in plain files of the test folder, so they survive between
    /// two openings like the keychain would.
    fn test_vault(root: &Path) -> Box<dyn KeyVault> {
        Box::new(InsecureFileKeyVault::new(root.join("keys")))
    }

    /// Ends the onboarding of a new folder the way its last screen does.
    fn create_workspace(folder: &Path, root: &Path) -> DocumentId {
        let Startup::Onboarding(mut new, mut vault) = open_folder(folder, test_vault(root)) else {
            panic!("a new folder starts with the onboarding");
        };
        let workspace = new.create(vault.as_mut()).expect("created");
        let Ok((workspace, start_page)) = ready_to_show(workspace) else {
            panic!("ready to show");
        };
        assert!(workspace.document_count() > 1, "welcome pages");
        assert!(!workspace.has_unsaved_changes(), "saved at once");
        start_page
    }

    #[test]
    fn a_new_folder_has_the_onboarding_once_then_opens_directly() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("workspace");
        let first_page = create_workspace(&folder, root.path());
        match open_folder(&folder, test_vault(root.path())) {
            Startup::Ready(workspace, start_page) => {
                assert_eq!(start_page, first_page, "same pages, not new ones");
                assert_eq!(workspace.validate(), Ok(()));
            }
            _ => panic!("this computer has the key now"),
        }
    }

    /// The workspace in `folder`, opened with the keys of the test folder.
    fn open_ready(folder: &Path, root: &Path) -> Workspace {
        match open_folder(folder, test_vault(root)) {
            Startup::Ready(workspace, _) => *workspace,
            _ => panic!("this computer has the key"),
        }
    }

    #[test]
    fn the_workspace_keeps_this_devices_peer_id_across_openings() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("workspace");
        create_workspace(&folder, root.path());
        let first = use_this_device_peer_id(
            &mut open_ready(&folder, root.path()),
            test_vault(root.path()).as_mut(),
        );
        assert!(first.is_some());
        let second = use_this_device_peer_id(
            &mut open_ready(&folder, root.path()),
            test_vault(root.path()).as_mut(),
        );
        assert_eq!(second, first);
    }

    #[test]
    fn without_a_keychain_the_workspace_opens_and_saves_all_the_same() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("workspace");
        create_workspace(&folder, root.path());
        let mut workspace = open_ready(&folder, root.path());
        // A vault that can't write: its folder is a file.
        let not_a_folder = root.path().join("not-a-folder");
        std::fs::write(&not_a_folder, b"").unwrap();
        let mut broken_vault = InsecureFileKeyVault::new(&not_a_folder);
        assert_eq!(
            use_this_device_peer_id(&mut workspace, &mut broken_vault),
            None
        );
        let page = workspace.create_page("Written all the same");
        workspace.save_changes().unwrap();
        drop(workspace);
        assert!(open_ready(&folder, root.path()).info(page).is_some());
    }

    #[test]
    fn leaving_before_the_phrase_is_confirmed_shows_a_phrase_again() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("workspace");
        // Closed during the onboarding: the first launch's result is dropped.
        drop(open_folder(&folder, test_vault(root.path())));
        assert!(matches!(
            open_folder(&folder, test_vault(root.path())),
            Startup::Onboarding(..)
        ));
    }

    #[test]
    fn a_workspace_refused_for_its_layout_keeps_its_folder_for_the_window() {
        let folder = Path::new("/somewhere/workspace");
        let refused = StoreError::OlderPrototypeDatabase {
            found: 10,
            supported: 11,
        };
        let Startup::Failed(failure) = open_error(refused, folder) else {
            panic!("a refused workspace is a failure");
        };
        assert_eq!(failure.folder.as_deref(), Some(folder));
        assert!(failure.message.contains("layout 10"), "{}", failure.message);
    }

    #[test]
    fn another_computer_asks_for_the_phrase() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("workspace");
        create_workspace(&folder, root.path());
        let other_computer = root.path().join("other computer");
        assert!(matches!(
            open_folder(&folder, test_vault(&other_computer)),
            Startup::AskPhrase(..)
        ));
    }

    #[test]
    fn a_workspace_open_elsewhere_is_reported() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("workspace");
        let first = open_folder(&folder, test_vault(root.path()));
        assert!(matches!(first, Startup::Onboarding(..)));
        assert!(matches!(
            open_folder(&folder, test_vault(root.path())),
            Startup::AlreadyOpen
        ));
    }

    #[test]
    fn a_development_folder_is_created_without_the_onboarding() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("workspace");
        let Startup::Onboarding(new, vault) = open_folder(&folder, test_vault(root.path())) else {
            panic!("a new folder");
        };
        let Startup::Ready(workspace, _) = create_without_onboarding(*new, vault, &folder) else {
            panic!("opened at once");
        };
        assert!(workspace.document_count() > 1, "welcome pages");
        drop(workspace);
        assert!(matches!(
            open_folder(&folder, test_vault(root.path())),
            Startup::Ready(..)
        ));
    }

    #[test]
    fn a_development_folder_shows_what_its_option_asks_for() {
        let start = |option, chosen_folder| {
            let root = tempfile::tempdir().unwrap();
            let folder = root.path().join("workspace");
            let new = open_folder(&folder, test_vault(root.path()));
            development_start(new, option, chosen_folder, &folder)
        };
        assert!(matches!(
            start(NewFolderStart::Editor, true),
            Startup::Ready(..)
        ));
        assert!(matches!(
            start(NewFolderStart::Editor, false),
            Startup::Onboarding(..)
        ));
        assert!(matches!(
            start(NewFolderStart::Onboarding, true),
            Startup::Onboarding(..)
        ));
        assert!(matches!(
            start(NewFolderStart::Join, true),
            Startup::Join(..)
        ));
    }
}
