//! Which of this computer's workspaces opens (ADR 0104).
//!
//! Each workspace has its folder under `workspaces/` in the app's data
//! folder. Two one-line files next to it say which to open, both holding a
//! folder's name:
//!
//! - `current-workspace.txt`: the one open last;
//! - `next-workspace.txt`: the one to open at the next launch only, written
//!   to switch or to add a workspace. It is read once: quitting before a new
//!   workspace is made brings the previous one back.
//!
//! Without them (an earlier version, a first launch), the oldest opens.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use atelier_core::{
    DocumentId, KeyVault, RecoveryPhrase, WorkspaceSummary, folder_with_phrase, workspaces_in,
};

const WORKSPACES_FOLDER_NAME: &str = "workspaces";
const CURRENT_FILE_NAME: &str = "current-workspace.txt";
const NEXT_FILE_NAME: &str = "next-workspace.txt";

/// The workspaces kept in the app's data folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspaces {
    data_folder: PathBuf,
}

impl Workspaces {
    /// Those of `data_folder`, which may not exist yet.
    pub fn in_data_folder(data_folder: impl Into<PathBuf>) -> Self {
        Self {
            data_folder: data_folder.into(),
        }
    }

    fn root(&self) -> PathBuf {
        self.data_folder.join(WORKSPACES_FOLDER_NAME)
    }

    /// The folder to open at this launch.
    pub fn folder_to_open(&self) -> PathBuf {
        if let Some(next) = self.named_in(NEXT_FILE_NAME) {
            // Read once. If it can't be removed, it opens again next time.
            if let Err(error) = fs::remove_file(self.data_folder.join(NEXT_FILE_NAME)) {
                log::warn!("the next workspace couldn't be forgotten: {error}");
            }
            return next;
        }
        if let Some(current) = self.named_in(CURRENT_FILE_NAME)
            && current.is_dir()
        {
            return current;
        }
        self.existing_folders()
            .into_iter()
            .next()
            .unwrap_or_else(|| self.new_folder())
    }

    /// A folder for a workspace about to be made or joined.
    pub fn new_folder(&self) -> PathBuf {
        self.root().join(DocumentId::new().0.to_string())
    }

    /// The workspace to go back to from `folder`, when `folder` is one
    /// being added: the one open before.
    pub fn open_before(&self, folder: &Path) -> Option<PathBuf> {
        self.named_in(CURRENT_FILE_NAME)
            .filter(|current| current != folder && current.is_dir())
    }

    /// The folder of the workspace `phrase` opens, if this computer has it
    /// somewhere else than in `folder`.
    pub fn already_holding(&self, phrase: &RecoveryPhrase, folder: &Path) -> Option<PathBuf> {
        let folders = self.existing_folders();
        let others = folders
            .iter()
            .map(PathBuf::as_path)
            .filter(|held| *held != folder);
        match folder_with_phrase(others, phrase) {
            Ok(found) => found.map(Path::to_path_buf),
            Err(error) => {
                log::warn!("the workspaces held couldn't be checked: {error}");
                None
            }
        }
    }

    /// Opens `folder` at the next launch.
    pub fn open_next(&self, folder: &Path) -> io::Result<()> {
        self.write_name(NEXT_FILE_NAME, folder)
    }

    /// Keeps that `folder` is the workspace open.
    pub fn remember(&self, folder: &Path) -> io::Result<()> {
        self.write_name(CURRENT_FILE_NAME, folder)
    }

    /// The workspaces held, oldest first.
    pub fn list(&self, vault: &dyn KeyVault) -> Vec<WorkspaceSummary> {
        workspaces_in(&self.root(), vault).unwrap_or_else(|error| {
            log::warn!("the workspaces couldn't be listed: {error}");
            Vec::new()
        })
    }

    fn existing_folders(&self) -> Vec<PathBuf> {
        let Ok(entries) = fs::read_dir(self.root()) else {
            return Vec::new();
        };
        let mut folders: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.is_dir())
            .collect();
        // Ids sort by creation time.
        folders.sort();
        folders
    }

    /// The folder whose name the file `file_name` holds.
    fn named_in(&self, file_name: &str) -> Option<PathBuf> {
        let text = fs::read_to_string(self.data_folder.join(file_name)).ok()?;
        let name = text.trim();
        // A name, never a path leading elsewhere.
        let is_name = Path::new(name).file_name().is_some_and(|last| last == name);
        is_name.then(|| self.root().join(name))
    }

    fn write_name(&self, file_name: &str, folder: &Path) -> io::Result<()> {
        let Some(name) = folder.file_name() else {
            return Err(io::Error::other("a workspace folder has a name"));
        };
        fs::create_dir_all(&self.data_folder)?;
        fs::write(self.data_folder.join(file_name), name.as_encoded_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A data folder holding the workspace folders `names`.
    fn holding(names: &[&str]) -> (tempfile::TempDir, Workspaces) {
        let data = tempfile::tempdir().unwrap();
        for name in names {
            fs::create_dir_all(data.path().join("workspaces").join(name)).unwrap();
        }
        let workspaces = Workspaces::in_data_folder(data.path());
        (data, workspaces)
    }

    #[test]
    fn the_oldest_workspace_opens_until_another_was_open() {
        let (_data, workspaces) = holding(&["b", "a"]);
        assert!(workspaces.folder_to_open().ends_with("a"));

        workspaces.remember(&workspaces.root().join("b")).unwrap();

        assert!(workspaces.folder_to_open().ends_with("b"));
    }

    #[test]
    fn the_next_workspace_opens_once() {
        let (_data, workspaces) = holding(&["a"]);
        workspaces.remember(&workspaces.root().join("a")).unwrap();
        let added = workspaces.new_folder();
        workspaces.open_next(&added).unwrap();

        assert_eq!(workspaces.folder_to_open(), added);
        // Quit before it was made: back to the one open.
        assert!(workspaces.folder_to_open().ends_with("a"));
    }

    #[test]
    fn a_current_workspace_that_is_gone_is_left_alone() {
        let (_data, workspaces) = holding(&["b"]);
        workspaces.remember(&workspaces.root().join("a")).unwrap();

        assert!(workspaces.folder_to_open().ends_with("b"));
    }

    #[test]
    fn only_a_workspace_being_added_has_one_to_go_back_to() {
        let (_data, workspaces) = holding(&["a"]);
        let open = workspaces.root().join("a");
        let added = workspaces.new_folder();
        assert_eq!(workspaces.open_before(&added), None, "a first launch");

        workspaces.remember(&open).unwrap();

        assert_eq!(workspaces.open_before(&added), Some(open.clone()));
        assert_eq!(workspaces.open_before(&open), None);
    }

    #[test]
    fn a_first_launch_gets_a_new_folder() {
        let (_data, workspaces) = holding(&[]);
        assert!(workspaces.folder_to_open().starts_with(workspaces.root()));
    }

    #[test]
    fn a_file_that_names_a_path_is_not_followed() {
        let (data, workspaces) = holding(&["a"]);
        fs::write(data.path().join(NEXT_FILE_NAME), "../../elsewhere").unwrap();

        assert!(workspaces.folder_to_open().ends_with("a"));
    }
}
