//! Which of the atelier's workspaces opens at launch (ADR 0106).
//!
//! `current-workspace.txt`, in the app's data folder, holds the folder's name
//! of the one open last. Switching writes another name there and restarts the
//! app. Without it (a first launch), the oldest opens.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use atelier_core::{Atelier, WorkspaceId, WorkspacePlace};

const CURRENT_FILE_NAME: &str = "current-workspace.txt";

/// Opens the workspace in `folder` at the next launches of `atelier`.
pub fn remember(atelier: &Atelier, folder: &Path) -> io::Result<()> {
    let Some(name) = folder.file_name() else {
        return Err(io::Error::other("a workspace folder has a name"));
    };
    fs::write(current_file(atelier), name.as_encoded_bytes())
}

/// The workspace of `atelier` to open, with its folder: the one open last if
/// it is still on this computer, or the oldest that is. `None` if this
/// computer has none ready.
pub fn to_open(atelier: &Atelier) -> Option<(WorkspaceId, PathBuf)> {
    let listed = atelier.workspaces().unwrap_or_else(|error| {
        log::error!("the workspaces couldn't be listed: {error}");
        Vec::new()
    });
    let mut here: Vec<(WorkspaceId, PathBuf)> = listed
        .iter()
        .filter(|workspace| atelier.place_of(workspace) == WorkspacePlace::Here)
        .filter_map(|workspace| Some((workspace.id, atelier.folder_of(workspace.id)?)))
        .collect();
    let current = fs::read_to_string(current_file(atelier)).unwrap_or_default();
    let place = here
        .iter()
        .position(|(_, folder)| {
            folder
                .file_name()
                .is_some_and(|name| name == current.trim())
        })
        .unwrap_or(0);
    (place < here.len()).then(|| here.swap_remove(place))
}

fn current_file(atelier: &Atelier) -> PathBuf {
    atelier.data_folder().join(CURRENT_FILE_NAME)
}

#[cfg(test)]
mod tests {
    use atelier_core::{MemoryKeyVault, OpenedAtelier, open_atelier};

    use super::*;

    #[test]
    fn the_workspace_open_last_opens_again_and_else_the_oldest() {
        let data = tempfile::tempdir().unwrap();
        let mut vault = MemoryKeyVault::default();
        let Ok(OpenedAtelier::New(mut new)) = open_atelier(data.path(), &mut vault) else {
            panic!("an empty folder has no atelier");
        };
        let mut atelier = new.create(&mut vault).unwrap();
        assert_eq!(to_open(&atelier), None);
        let id_of = |workspace: atelier_core::Workspace| {
            workspace.backup_source().unwrap().unwrap().workspace_id()
        };
        let home = id_of(atelier.create_workspace("Home").unwrap());
        let work = id_of(atelier.create_workspace("Work").unwrap());
        assert_eq!(to_open(&atelier).unwrap().0, home);

        remember(&atelier, &atelier.folder_of(work).unwrap()).unwrap();
        assert_eq!(to_open(&atelier).unwrap().0, work);

        // Deleted since, by another device.
        atelier
            .delete_workspace(work, std::time::SystemTime::now())
            .unwrap();
        assert_eq!(to_open(&atelier).unwrap().0, home);
    }
}
