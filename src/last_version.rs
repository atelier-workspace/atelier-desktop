//! Which version of Atelier last ran on this device, to say "Atelier was
//! updated from 0.1.0 to 0.2.0" once after an update (ADR 0038 in the docs
//! repository).
//!
//! The version is kept in `last-version.txt`, in the app's data folder,
//! apart from the preferences (which are rewritten whole each time the
//! look changes). Knowing about an update this way doesn't depend on how
//! it happened: the built-in updater, a disk image downloaded by hand,
//! Homebrew or Flathub all give the same notification card.
//!
//! Like the preferences, this file isn't the user's data: missing or
//! damaged, it only means no card this time.

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};

use crate::startup::app_data_folder;

const LAST_VERSION_FILE_NAME: &str = "last-version.txt";

/// Where the release notes of each version are read, until the website has
/// its own page: the GitHub Release of its tag.
const RELEASE_NOTES_ADDRESS: &str =
    "https://github.com/atelier-workspace/atelier-desktop/releases/tag/v";

/// Where the newest version of Atelier is downloaded: what "Update
/// Atelier" opens when the updater can't get it.
pub const LATEST_RELEASE_ADDRESS: &str =
    "https://github.com/atelier-workspace/atelier-desktop/releases/latest";

/// The website's page of release notes, every version on it.
pub const RELEASE_NOTES_PAGE_ADDRESS: &str =
    "https://atelier-workspace.github.io/atelier-website/release-notes.html";

/// The address of the release notes of `version` ("What's new").
pub fn release_notes_address(version: &str) -> String {
    format!("{RELEASE_NOTES_ADDRESS}{version}")
}

/// The file that keeps the last version run on this device.
#[derive(Clone, Debug)]
pub struct LastVersionFile {
    path: PathBuf,
}

impl LastVersionFile {
    /// The file at `path`, which may not exist yet.
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// The file in the app's data folder. Fails when the OS gives no home
    /// folder.
    pub fn in_app_data_folder() -> Result<Self, String> {
        Ok(Self::at(app_data_folder()?.join(LAST_VERSION_FILE_NAME)))
    }

    /// The version that last ran on this device, without noting anything:
    /// `None` if none was noted, or the file can't be read.
    pub fn last_run(&self) -> Option<String> {
        let text = fs::read_to_string(&self.path).ok()?;
        let version = text.trim();
        (!version.is_empty()).then(|| version.to_string())
    }

    /// Notes that `running` runs now, and says which older version ran
    /// before it, if this is the first launch after an update.
    ///
    /// `None` on the very first launch (nothing was noted), with the same
    /// version, after going back to an older one, or when either version
    /// can't be read. Failing to write the file is only logged: the card
    /// may then come again at the next launch, nothing worse.
    pub fn record_launch(&self, running: &str) -> Option<String> {
        let previous = fs::read_to_string(&self.path)
            .ok()
            .map(|text| text.trim().to_string());
        if previous.as_deref() != Some(running)
            && let Err(error) = write_whole(&self.path, running)
        {
            log::warn!("the last version run can't be noted: {error}");
        }
        let previous = previous?;
        match compare_versions(&previous, running)? {
            Ordering::Less => Some(previous),
            Ordering::Equal => None,
            Ordering::Greater => {
                log::info!("Atelier {running} runs after {previous}, a newer version");
                None
            }
        }
    }
}

/// Writes `text` in place of the file's content in one step (a crash
/// can't leave half of it).
fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let unfinished_path = path.with_extension("txt.tmp");
    fs::write(&unfinished_path, format!("{text}\n"))?;
    fs::rename(&unfinished_path, path)
}

/// Compares two versions of Atelier the way releases are ordered
/// (`0.1.0` < `0.2.0-rc.1` < `0.2.0-rc.2` < `0.2.0` < `0.10.0`), following
/// semantic versioning. `None` if either isn't a version.
pub fn compare_versions(left: &str, right: &str) -> Option<Ordering> {
    let left = ReleaseVersion::parse(left)?;
    let right = ReleaseVersion::parse(right)?;
    Some(left.compare(&right))
}

/// A version number: `major.minor.patch`, maybe followed by
/// `-pre.release` (`-rc.1`, `-alpha`).
struct ReleaseVersion<'text> {
    numbers: [u64; 3],
    /// The parts after `-`, split on dots; empty for a release.
    pre_release: Vec<&'text str>,
}

impl<'text> ReleaseVersion<'text> {
    fn parse(text: &'text str) -> Option<Self> {
        let (numbers_text, pre_release_text) = match text.split_once('-') {
            Some((numbers, pre_release)) => (numbers, Some(pre_release)),
            None => (text, None),
        };
        let mut numbers = [0; 3];
        let mut parts = numbers_text.split('.');
        for number in &mut numbers {
            *number = parts.next()?.parse().ok()?;
        }
        if parts.next().is_some() {
            return None;
        }
        let pre_release = match pre_release_text {
            Some(text) => {
                let parts: Vec<&str> = text.split('.').collect();
                if parts.iter().any(|part| part.is_empty()) {
                    return None;
                }
                parts
            }
            None => Vec::new(),
        };
        Some(Self {
            numbers,
            pre_release,
        })
    }

    fn compare(&self, other: &Self) -> Ordering {
        self.numbers.cmp(&other.numbers).then_with(|| {
            match (self.pre_release.is_empty(), other.pre_release.is_empty()) {
                (true, true) => Ordering::Equal,
                // A release comes after its candidates.
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => compare_pre_releases(&self.pre_release, &other.pre_release),
            }
        })
    }
}

/// Pre-release parts compared one by one: numbers as numbers, below words;
/// words alphabetically; fewer parts first when all shared ones are equal.
fn compare_pre_releases(left: &[&str], right: &[&str]) -> Ordering {
    for (left_part, right_part) in left.iter().zip(right) {
        let order = match (left_part.parse::<u64>(), right_part.parse::<u64>()) {
            (Ok(left_number), Ok(right_number)) => left_number.cmp(&right_number),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => left_part.cmp(right_part),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    left.len().cmp(&right.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_version_run_is_read_without_being_changed() {
        let folder = tempfile::tempdir().unwrap();
        let file = LastVersionFile::at(folder.path().join(LAST_VERSION_FILE_NAME));
        assert_eq!(file.last_run(), None, "nothing noted yet");
        file.record_launch("0.0.4");
        assert_eq!(file.last_run().as_deref(), Some("0.0.4"));
        assert_eq!(file.last_run().as_deref(), Some("0.0.4"), "still the same");
    }

    #[test]
    fn versions_are_ordered_like_releases() {
        let in_order = [
            "0.0.1-alpha",
            "0.1.0-rc.1",
            "0.1.0-rc.2",
            "0.1.0-rc.10",
            "0.1.0",
            "0.1.1",
            "0.2.0",
            "0.10.0",
            "1.0.0",
        ];
        for (index, earlier) in in_order.iter().enumerate() {
            for later in &in_order[index + 1..] {
                assert_eq!(
                    compare_versions(earlier, later),
                    Some(Ordering::Less),
                    "{earlier} < {later}"
                );
                assert_eq!(compare_versions(later, earlier), Some(Ordering::Greater));
            }
            assert_eq!(compare_versions(earlier, earlier), Some(Ordering::Equal));
        }
    }

    #[test]
    fn what_isnt_a_version_compares_to_nothing() {
        for not_a_version in [
            "",
            "1.2",
            "1.2.3.4",
            "one.two.three",
            "1.2.3-",
            "1.2.3-rc..1",
        ] {
            assert_eq!(
                compare_versions(not_a_version, "1.2.3"),
                None,
                "{not_a_version:?}"
            );
        }
    }

    #[test]
    fn this_build_has_a_version() {
        assert!(ReleaseVersion::parse(crate::build_kind::APP_VERSION).is_some());
    }

    #[test]
    fn the_first_launch_says_nothing_and_notes_the_version() {
        let folder = tempfile::tempdir().unwrap();
        let file = LastVersionFile::at(folder.path().join("nested/last-version.txt"));
        assert_eq!(file.record_launch("0.1.0"), None);
        assert_eq!(file.record_launch("0.1.0"), None, "the same version again");
    }

    #[test]
    fn the_first_launch_after_an_update_names_the_older_version_once() {
        let folder = tempfile::tempdir().unwrap();
        let file = LastVersionFile::at(folder.path().join("last-version.txt"));
        file.record_launch("0.1.0");
        assert_eq!(file.record_launch("0.2.0"), Some("0.1.0".to_string()));
        assert_eq!(file.record_launch("0.2.0"), None, "only once");
    }

    #[test]
    fn going_back_to_an_older_version_says_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let file = LastVersionFile::at(folder.path().join("last-version.txt"));
        file.record_launch("0.2.0");
        assert_eq!(file.record_launch("0.1.0"), None);
        assert_eq!(
            file.record_launch("0.2.0"),
            Some("0.1.0".to_string()),
            "updated again"
        );
    }

    #[test]
    fn a_damaged_file_says_nothing_and_is_written_again() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("last-version.txt");
        fs::write(&path, "garbage").unwrap();
        let file = LastVersionFile::at(&path);
        assert_eq!(file.record_launch("0.2.0"), None);
        assert_eq!(fs::read_to_string(&path).unwrap(), "0.2.0\n");
    }

    #[test]
    fn the_release_notes_are_those_of_the_version_tag() {
        assert!(release_notes_address("0.2.0").ends_with("/releases/tag/v0.2.0"));
    }
}
