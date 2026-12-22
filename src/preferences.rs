//! The preferences of this device (ADR 0016): how the app looks here,
//! whichever workspace is open.
//!
//! Unlike the workspace's settings (ADR 0014), they are not part of the
//! user's data: they live in a small text file of the app's data folder,
//! unencrypted, one `name = value` per line. Losing this file only brings
//! the default look back, so a missing or damaged file is never an error.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use atelier_core::{ConnectorRoute, PageOpening};

use crate::startup::app_data_folder;
#[cfg(test)]
use crate::theme::Tint;
use crate::theme::{Appearance, TintChoice};
use crate::window_frame::WindowButtonsSide;

const PREFERENCES_FILE_NAME: &str = "preferences.txt";
const TINT_NAME: &str = "tint";
const APPEARANCE_NAME: &str = "appearance";
const WINDOW_BUTTONS_SIDE_NAME: &str = "window_buttons_side";
const AUTOMATIC_UPDATES_NAME: &str = "automatic_updates";
const ARROWS_SNAP_NAME: &str = "whiteboard_auto_snap";
const TABLET_MODE_NAME: &str = "whiteboard_tablet_mode";
const BOARD_PAGES_OPEN_NAME: &str = "whiteboard_pages_open";
const BOARD_ARROW_ROUTE_NAME: &str = "whiteboard_new_arrows";
const SIDE_PANEL_WIDTH_NAME: &str = "side_panel_width";
const LINKED_IMAGES_FROM_WEB_NAME: &str = "linked_images_from_web";
const KEEP_FULL_SIZE_IMAGES_NAME: &str = "keep_full_size_images";
const SYNC_ON_LOCAL_NETWORK_NAME: &str = "sync_on_local_network";

/// What the user chose for this device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DevicePreferences {
    /// The app's tint (ADR 0044), or the system's accent (ADR 0046).
    pub tint: TintChoice,
    /// Light, dark, or as the system shows.
    pub appearance: Appearance,
    /// Where the window buttons go (only used on Linux).
    pub window_buttons_side: WindowButtonsSide,
    /// Whether the app checks for, downloads and installs updates by
    /// itself ("Update automatically", on by default, ADR 0038). Off, it
    /// sends no request unless asked ("Check now").
    pub automatic_updates: bool,
    /// The side panel's width in pixels, as it was last dragged to (ADR
    /// 0048); `None` until then, when it covers half of the page.
    pub side_panel_width: Option<u32>,
    /// What every whiteboard does unless told otherwise.
    pub board_options: BoardOptions,
    /// Whether a linked image is loaded from the web when its page is
    /// shown (on by default, ADR 0080). Off, only the saved copies show,
    /// and no request is made.
    pub linked_images_from_web: bool,
    /// Whether a linked image keeps its full-size copy as soon as it is
    /// loaded (off by default, ADR 0080).
    pub keep_full_size_images: bool,
    /// Whether the workspace syncs with its other devices on this network
    /// (on by default, ADR 0083 §8).
    pub sync_on_local_network: bool,
}

/// The options of the whiteboards (ADR 0071).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardOptions {
    /// Where a page of a board opens: in the side panel by default.
    pub pages_open: PageOpening,
    /// The shape of an arrow drawn with A or from a dot of an element.
    pub arrow_route: ConnectorRoute,
    /// Whether an arrow released near a dot of an element holds on it
    /// ("Auto snap", on by default, ADR 0069).
    pub arrows_snap: bool,
    /// Whether the boards are made for a pen and a touch screen (off by
    /// default, ADR 0103).
    pub tablet_mode: bool,
}

impl Default for BoardOptions {
    fn default() -> Self {
        Self {
            pages_open: PageOpening::SidePanel,
            arrow_route: ConnectorRoute::Curved,
            arrows_snap: true,
            tablet_mode: false,
        }
    }
}

/// The words of the file for where pages open.
const PAGE_OPENING_KEYS: [(PageOpening, &str); 3] = [
    (PageOpening::SidePanel, "side_panel"),
    (PageOpening::Centre, "centre"),
    (PageOpening::FullPage, "full_page"),
];

/// The words of the file for the shape of new arrows.
const ARROW_ROUTE_KEYS: [(ConnectorRoute, &str); 3] = [
    (ConnectorRoute::Curved, "curved"),
    (ConnectorRoute::Elbow, "elbow"),
    (ConnectorRoute::Straight, "straight"),
];

/// The word standing for `choice` in `keys`, which has them all.
fn key_of<Choice: Copy + PartialEq>(
    keys: &[(Choice, &'static str)],
    choice: Choice,
) -> &'static str {
    keys.iter()
        .find(|(listed, _)| *listed == choice)
        .map_or("", |(_, key)| key)
}

/// The choice `key` stands for in `keys`, if any.
fn choice_of<Choice: Copy>(keys: &[(Choice, &'static str)], key: &str) -> Option<Choice> {
    keys.iter()
        .find(|(_, listed)| *listed == key)
        .map(|(choice, _)| *choice)
}

impl Default for DevicePreferences {
    fn default() -> Self {
        Self {
            tint: TintChoice::default(),
            appearance: Appearance::default(),
            window_buttons_side: WindowButtonsSide::default(),
            automatic_updates: true,
            side_panel_width: None,
            board_options: BoardOptions::default(),
            linked_images_from_web: true,
            keep_full_size_images: false,
            sync_on_local_network: true,
        }
    }
}

impl DevicePreferences {
    /// Reads the file's text. Lines it doesn't understand are skipped, and
    /// what they should have set keeps its default.
    fn from_text(text: &str) -> Self {
        let mut preferences = Self::default();
        for line in text.lines() {
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            match name.trim() {
                TINT_NAME => {
                    if let Some(tint) = TintChoice::from_storage_key(value.trim()) {
                        preferences.tint = tint;
                    }
                }
                APPEARANCE_NAME => {
                    if let Some(appearance) = Appearance::from_storage_key(value.trim()) {
                        preferences.appearance = appearance;
                    }
                }
                WINDOW_BUTTONS_SIDE_NAME => {
                    if let Some(side) = WindowButtonsSide::from_storage_key(value.trim()) {
                        preferences.window_buttons_side = side;
                    }
                }
                AUTOMATIC_UPDATES_NAME => match value.trim() {
                    "on" => preferences.automatic_updates = true,
                    "off" => preferences.automatic_updates = false,
                    _ => {}
                },
                ARROWS_SNAP_NAME => match value.trim() {
                    "on" => preferences.board_options.arrows_snap = true,
                    "off" => preferences.board_options.arrows_snap = false,
                    _ => {}
                },
                TABLET_MODE_NAME => match value.trim() {
                    "on" => preferences.board_options.tablet_mode = true,
                    "off" => preferences.board_options.tablet_mode = false,
                    _ => {}
                },
                BOARD_PAGES_OPEN_NAME => {
                    if let Some(choice) = choice_of(&PAGE_OPENING_KEYS, value.trim()) {
                        preferences.board_options.pages_open = choice;
                    }
                }
                BOARD_ARROW_ROUTE_NAME => {
                    if let Some(choice) = choice_of(&ARROW_ROUTE_KEYS, value.trim()) {
                        preferences.board_options.arrow_route = choice;
                    }
                }
                LINKED_IMAGES_FROM_WEB_NAME => match value.trim() {
                    "on" => preferences.linked_images_from_web = true,
                    "off" => preferences.linked_images_from_web = false,
                    _ => {}
                },
                KEEP_FULL_SIZE_IMAGES_NAME => match value.trim() {
                    "on" => preferences.keep_full_size_images = true,
                    "off" => preferences.keep_full_size_images = false,
                    _ => {}
                },
                SYNC_ON_LOCAL_NETWORK_NAME => match value.trim() {
                    "on" => preferences.sync_on_local_network = true,
                    "off" => preferences.sync_on_local_network = false,
                    _ => {}
                },
                SIDE_PANEL_WIDTH_NAME => {
                    if let Ok(width) = value.trim().parse() {
                        preferences.side_panel_width = Some(width);
                    }
                }
                _ => {}
            }
        }
        preferences
    }

    fn to_text(self) -> String {
        let mut text = format!(
            "{TINT_NAME} = {}\n{APPEARANCE_NAME} = {}\n{WINDOW_BUTTONS_SIDE_NAME} = {}\n\
             {AUTOMATIC_UPDATES_NAME} = {}\n{ARROWS_SNAP_NAME} = {}\n\
             {TABLET_MODE_NAME} = {}\n\
             {BOARD_PAGES_OPEN_NAME} = {}\n{BOARD_ARROW_ROUTE_NAME} = {}\n\
             {LINKED_IMAGES_FROM_WEB_NAME} = {}\n{KEEP_FULL_SIZE_IMAGES_NAME} = {}\n\
             {SYNC_ON_LOCAL_NETWORK_NAME} = {}\n",
            self.tint.storage_key(),
            self.appearance.storage_key(),
            self.window_buttons_side.storage_key(),
            if self.automatic_updates { "on" } else { "off" },
            if self.board_options.arrows_snap {
                "on"
            } else {
                "off"
            },
            if self.board_options.tablet_mode {
                "on"
            } else {
                "off"
            },
            key_of(&PAGE_OPENING_KEYS, self.board_options.pages_open),
            key_of(&ARROW_ROUTE_KEYS, self.board_options.arrow_route),
            if self.linked_images_from_web {
                "on"
            } else {
                "off"
            },
            if self.keep_full_size_images {
                "on"
            } else {
                "off"
            },
            if self.sync_on_local_network {
                "on"
            } else {
                "off"
            },
        );
        if let Some(width) = self.side_panel_width {
            text.push_str(&format!("{SIDE_PANEL_WIDTH_NAME} = {width}\n"));
        }
        text
    }
}

/// The file holding this device's preferences.
#[derive(Clone, Debug)]
pub struct PreferencesFile {
    path: PathBuf,
}

impl PreferencesFile {
    /// The file at `path`, which may not exist yet.
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// The file in the app's data folder.
    ///
    /// Fails when the OS gives no home folder.
    pub fn in_app_data_folder() -> Result<Self, String> {
        Ok(Self::at(app_data_folder()?.join(PREFERENCES_FILE_NAME)))
    }

    /// The saved preferences, or the defaults when the file can't be read.
    pub fn load(&self) -> DevicePreferences {
        fs::read_to_string(&self.path)
            .map(|text| DevicePreferences::from_text(&text))
            .unwrap_or_default()
    }

    /// Saves the preferences. The new content replaces the old one in a
    /// single step, so a crash can't leave a half-written file.
    pub fn save(&self, preferences: DevicePreferences) -> io::Result<()> {
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        let unfinished_path: &Path = &self.path.with_extension("txt.tmp");
        fs::write(unfinished_path, preferences.to_text())?;
        fs::rename(unfinished_path, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sage() -> DevicePreferences {
        DevicePreferences {
            tint: TintChoice::Chosen(Tint::Sage),
            appearance: Appearance::Dark,
            ..DevicePreferences::default()
        }
    }

    #[test]
    fn saved_preferences_come_back() {
        let folder = tempfile::tempdir().unwrap();
        let file = PreferencesFile::at(folder.path().join("nested/preferences.txt"));
        file.save(sage()).unwrap();
        assert_eq!(file.load(), sage());
    }

    #[test]
    fn the_options_of_the_whiteboards_survive_a_save() {
        let defaults = DevicePreferences::from_text("whiteboard_pages_open = elsewhere");
        assert_eq!(defaults.board_options, BoardOptions::default());
        for (pages_open, _) in PAGE_OPENING_KEYS {
            for (arrow_route, _) in ARROW_ROUTE_KEYS {
                let chosen = DevicePreferences {
                    board_options: BoardOptions {
                        pages_open,
                        arrow_route,
                        arrows_snap: false,
                        tablet_mode: true,
                    },
                    ..DevicePreferences::default()
                };
                assert_eq!(DevicePreferences::from_text(&chosen.to_text()), chosen);
            }
        }
    }

    #[test]
    fn every_tint_and_appearance_survives_a_save() {
        let tints = std::iter::once(TintChoice::System).chain(Tint::ALL.map(TintChoice::Chosen));
        for tint in tints {
            for appearance in Appearance::ALL {
                let preferences = DevicePreferences {
                    tint,
                    appearance,
                    ..DevicePreferences::default()
                };
                assert_eq!(
                    DevicePreferences::from_text(&preferences.to_text()),
                    preferences
                );
            }
        }
    }

    #[test]
    fn a_paper_colour_of_an_earlier_version_falls_back_to_the_system_tint() {
        // Before ADR 0044, the line was `paper_color`, with other colours.
        for old_text in [
            "paper_color = ice\n",
            "paper_color = sage\n",
            "tint = slate\n",
        ] {
            assert_eq!(
                DevicePreferences::from_text(old_text).tint,
                TintChoice::System
            );
        }
    }

    #[test]
    fn a_missing_file_gives_the_defaults() {
        let folder = tempfile::tempdir().unwrap();
        let file = PreferencesFile::at(folder.path().join("preferences.txt"));
        assert_eq!(file.load(), DevicePreferences::default());
    }

    #[test]
    fn a_damaged_file_gives_the_defaults() {
        for damaged_text in [
            "",
            "nonsense",
            "tint = plaid",
            "appearance = sepia",
            "= sage",
            "window_buttons_side = middle",
        ] {
            assert_eq!(
                DevicePreferences::from_text(damaged_text),
                DevicePreferences::default()
            );
        }
    }

    #[test]
    fn every_window_buttons_side_survives_a_save() {
        for window_buttons_side in WindowButtonsSide::ALL {
            let preferences = DevicePreferences {
                tint: TintChoice::Chosen(Tint::Lilac),
                window_buttons_side,
                ..DevicePreferences::default()
            };
            assert_eq!(
                DevicePreferences::from_text(&preferences.to_text()),
                preferences
            );
        }
    }

    #[test]
    fn the_update_choice_survives_a_save() {
        let preferences = DevicePreferences {
            automatic_updates: false,
            ..DevicePreferences::default()
        };
        assert_eq!(
            DevicePreferences::from_text(&preferences.to_text()),
            preferences
        );
    }

    #[test]
    fn updates_are_automatic_by_default() {
        let preferences = DevicePreferences::from_text("tint = sage\n");
        assert!(preferences.automatic_updates);
        assert!(DevicePreferences::from_text("automatic_updates = maybe").automatic_updates);
    }

    #[test]
    fn an_old_update_channel_is_ignored_and_not_written_again() {
        // Versions before ADR 0043 had two channels; there is one now.
        let preferences =
            DevicePreferences::from_text("update_channel = candidates\nautomatic_updates = off\n");
        assert_eq!(
            preferences,
            DevicePreferences {
                automatic_updates: false,
                ..DevicePreferences::default()
            }
        );
        assert!(!preferences.to_text().contains("update_channel"));
    }

    #[test]
    fn the_tint_follows_the_system_by_default() {
        assert_eq!(DevicePreferences::default().tint, TintChoice::System);
        assert_eq!(
            DevicePreferences::from_text("tint = system\n").tint,
            TintChoice::System
        );
    }

    #[test]
    fn window_buttons_go_left_by_default() {
        assert_eq!(
            DevicePreferences::default().window_buttons_side,
            WindowButtonsSide::Left
        );
    }

    #[test]
    fn the_side_panel_width_is_kept_once_dragged() {
        assert_eq!(DevicePreferences::default().side_panel_width, None);
        let folder = tempfile::tempdir().unwrap();
        let file = PreferencesFile::at(folder.path().join("preferences.txt"));
        let dragged = DevicePreferences {
            side_panel_width: Some(612),
            ..sage()
        };
        file.save(dragged).unwrap();
        assert_eq!(file.load(), dragged);
    }

    #[test]
    fn unknown_lines_do_not_hide_a_known_one() {
        let text = "future_option = 3\ntint = sage\nappearance = dark\n";
        assert_eq!(DevicePreferences::from_text(text), sage());
    }

    #[test]
    fn saving_leaves_no_unfinished_file() {
        let folder = tempfile::tempdir().unwrap();
        let file = PreferencesFile::at(folder.path().join("preferences.txt"));
        file.save(sage()).unwrap();
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn linked_images_load_from_the_web_and_keep_light_copies_by_default() {
        let preferences = DevicePreferences::default();
        assert!(preferences.linked_images_from_web);
        assert!(!preferences.keep_full_size_images);
    }

    #[test]
    fn the_choices_about_linked_images_are_saved_and_read_back() {
        let preferences = DevicePreferences {
            linked_images_from_web: false,
            keep_full_size_images: true,
            ..DevicePreferences::default()
        };
        assert_eq!(
            DevicePreferences::from_text(&preferences.to_text()),
            preferences
        );
        let unreadable = DevicePreferences::from_text("linked_images_from_web = maybe\n");
        assert!(
            unreadable.linked_images_from_web,
            "an unknown word keeps the default"
        );
    }

    #[test]
    fn sync_is_on_by_default_and_turning_it_off_is_remembered() {
        assert!(DevicePreferences::default().sync_on_local_network);
        let preferences = DevicePreferences {
            sync_on_local_network: false,
            ..DevicePreferences::default()
        };
        assert_eq!(
            DevicePreferences::from_text(&preferences.to_text()),
            preferences
        );
    }
}
