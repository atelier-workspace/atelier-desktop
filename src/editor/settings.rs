//! The Settings panel (ADR 0014): the workspace's settings, opened by the
//! "Settings" entry of the sidebar or Cmd+, (Ctrl+, outside macOS), as a
//! screen over the whole window whose rows scroll.
//!
//! The settings belong to the workspace (the core's `WorkspaceSettings`),
//! saved with its pages. For now there is one: the default reminder time,
//! when a reminder on a date without a time rings. Its field takes the
//! keyboard like the other fields: anything that reads as a time (`8am`,
//! `7:30 pm`, `17:45`), Enter to apply, Escape to close without changing
//! it.

use atelier_core::{ImportDestination, TimeOfDay, WorkspaceSettings, WorkspaceVersions};
use gpui::{
    AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, MouseButton, div, prelude::*,
    px, relative,
};

use super::Editor;
use super::sidebar::sidebar_icon;
use super::text_field::TextField;
use crate::build_kind::BuildKind;
use crate::preferences::{DevicePreferences, PreferencesFile};
use crate::theme::{self, Appearance, Tint, TintChoice};
use crate::window_frame::WindowButtonsSide;

/// The Settings panel, while open.
pub(super) struct SettingsPanel {
    /// What is typed in "Search settings": it has the keyboard when the
    /// panel opens.
    pub(super) search_field: TextField,
    /// The default reminder time, as typed.
    pub(super) reminder_time_field: TextField,
    /// This device's name, as typed (Settings › Sync).
    pub(super) device_name_field: TextField,
    /// The field that has the keyboard: the search, until a click on
    /// another gives it.
    pub(super) focus: SettingsFocus,
}

/// The field of the Settings panel that has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SettingsFocus {
    Search,
    ReminderTime,
    DeviceName,
}

/// The sections of the Settings panel, each found by its name and the
/// words people may look it up by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingsSection {
    Tint,
    Appearance,
    WindowButtons,
    ReminderTime,
    Import,
    Shortcuts,
    Export,
    Backups,
    LinkedImages,
    Workspaces,
    Sync,
    Encryption,
    Updates,
    About,
}

impl SettingsSection {
    /// What the search matches: the section's name, then other words for
    /// it.
    fn search_words(self) -> &'static str {
        match self {
            SettingsSection::Tint => "Tint accent colour color theme swatch",
            SettingsSection::Appearance => "Appearance light dark mode theme system",
            SettingsSection::WindowButtons => "Window buttons minimise maximise close side",
            SettingsSection::ReminderTime => "Default reminder time notification remind date alarm",
            SettingsSection::Import => "Import Notion workspace HTML zip",
            SettingsSection::Shortcuts => "Keyboard shortcuts keys hotkeys commands",
            SettingsSection::Export => "Export workspace Markdown HTML",
            SettingsSection::Backups => "Backups backup restore encrypted folder",
            SettingsSection::LinkedImages => {
                "Linked images web load keep full size copies original"
            }
            SettingsSection::Workspaces => {
                "Workspaces workspace offload download delete restore remove space atelier"
            }
            SettingsSection::Sync => "Sync devices network computer other share join atelier",
            SettingsSection::Encryption => {
                "Encryption recovery phrase words key password check atelier"
            }
            SettingsSection::Updates => "Updates update version automatic release",
            SettingsSection::About => "About version Atelier workspace format",
        }
    }
}

impl Editor {
    /// The "Settings" entry or Cmd+,: opens the panel, or closes it.
    pub(super) fn toggle_settings(&mut self, cx: &mut Context<Self>) {
        if self.close_settings(cx) {
            return;
        }
        // Leaves any other field first.
        self.close_fields(cx);
        let reminder_time = self.workspace.settings().default_reminder_time;
        self.settings_panel = Some(SettingsPanel {
            search_field: TextField::new(""),
            reminder_time_field: TextField::all_selected(reminder_time.label()),
            device_name_field: TextField::all_selected(self.this_device_name()),
            focus: SettingsFocus::Search,
        });
        cx.notify();
    }

    /// Whether the search leaves `section` in the list: every typed word
    /// starts a word of the section's name or of its other words.
    fn settings_show(&self, section: SettingsSection) -> bool {
        self.settings_panel.as_ref().is_some_and(|panel| {
            crate::commands::words_match(section.search_words(), panel.search_field.text())
        })
    }

    /// A click on the reminder time field: it takes the keyboard, with its
    /// time selected.
    fn focus_reminder_time(&mut self, cx: &mut Context<Self>) {
        if let Some(panel) = &mut self.settings_panel {
            let text = panel.reminder_time_field.text().to_string();
            panel.reminder_time_field = TextField::all_selected(text);
            panel.focus = SettingsFocus::ReminderTime;
            cx.notify();
        }
    }

    /// The time typed in the default reminder time field, `None` when it
    /// isn't one.
    fn typed_reminder_time(&self) -> Option<TimeOfDay> {
        let panel = self.settings_panel.as_ref()?;
        TimeOfDay::parse(panel.reminder_time_field.text())
    }

    /// Saves the next changes of this device's preferences to
    /// `preferences_file`. The app applied the saved ones at launch (see
    /// `theme::install`); the side panel takes its width from it here,
    /// and the whiteboards their options.
    pub fn use_preferences_file(&mut self, preferences_file: PreferencesFile) {
        let preferences = preferences_file.load();
        self.use_saved_panel_width(&preferences);
        self.use_saved_board_options(&preferences);
        self.linked_images_from_web = preferences.linked_images_from_web;
        self.keep_full_size_images = preferences.keep_full_size_images;
        self.sync.on = preferences.sync_on_local_network;
        self.preferences_file = Some(preferences_file);
    }

    /// A tint swatch, or "System": tints the whole app at once, panel
    /// still open, so that tints can be compared, and remembers it on this
    /// device.
    pub(super) fn select_tint(&mut self, tint: TintChoice, cx: &mut Context<Self>) {
        theme::set_tint(tint, cx);
        self.save_preferences(cx);
    }

    /// An "Appearance" choice: turns the app light or dark at once, panel
    /// still open, and remembers it on this device.
    pub(super) fn select_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        theme::set_appearance(appearance, cx);
        self.save_preferences(cx);
    }

    /// A "Window buttons" choice (Linux): moves the buttons of every window
    /// at once, panel still open, and remembers it on this device.
    pub(super) fn select_window_buttons_side(
        &mut self,
        window_buttons_side: WindowButtonsSide,
        cx: &mut Context<Self>,
    ) {
        cx.set_global(window_buttons_side);
        self.save_preferences(cx);
        // The small windows draw their buttons too.
        cx.refresh_windows();
    }

    /// Saves this device's preferences, when there is a file for them. A
    /// failed save is only logged: the choice still applies until the app
    /// closes.
    fn save_preferences(&self, cx: &Context<Self>) {
        let Some(preferences_file) = &self.preferences_file else {
            return;
        };
        // Read first: the file also holds choices made elsewhere (the
        // updater's), which this panel must keep.
        let preferences = DevicePreferences {
            tint: theme::tint_choice(cx),
            appearance: theme::appearance(cx),
            window_buttons_side: WindowButtonsSide::current(cx),
            ..preferences_file.load()
        };
        if let Err(error) = preferences_file.save(preferences) {
            log::warn!("the device's preferences weren't saved: {error}");
        }
    }

    /// Enter in the settings: applies the typed time (or device name) and
    /// closes the panel. Text that isn't a time keeps the panel open.
    pub(super) fn apply_settings(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = &self.settings_panel else {
            return;
        };
        match panel.focus {
            // Enter in the search applies nothing.
            SettingsFocus::Search => return,
            SettingsFocus::DeviceName => {
                let typed = panel.device_name_field.text().to_string();
                self.rename_this_device(&typed, cx);
                self.close_settings(cx);
                return;
            }
            SettingsFocus::ReminderTime => {}
        }
        let Some(default_reminder_time) = self.typed_reminder_time() else {
            return;
        };
        self.workspace.set_settings(WorkspaceSettings {
            default_reminder_time,
        });
        self.close_settings(cx);
    }

    /// Escape, a click outside, or the entry again: the panel closes,
    /// keeping what was applied. Returns `false` when it wasn't open.
    pub(super) fn close_settings(&mut self, cx: &mut Context<Self>) -> bool {
        if self.settings_panel.take().is_none() {
            return false;
        }
        self.forget_atelier_settings();
        cx.notify();
        true
    }

    // --- Drawing ------------------------------------------------------------

    /// The "Settings" entry at the bottom of the sidebar.
    pub(super) fn render_settings_entry(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let is_open = self.settings_panel.is_some();
        div()
            .id("settings-entry")
            .tooltip(super::tooltip::for_command(Box::new(super::ToggleSettings)))
            .flex()
            .items_center()
            .justify_center()
            .size(px(18.))
            .rounded(px(4.))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .when(is_open, |entry| entry.bg(theme::palette(cx).selected_row))
            .child(sidebar_icon(
                "icons/sliders-horizontal.svg",
                15.,
                theme::palette(cx).icon,
            ))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.toggle_settings(cx);
            }))
    }

    /// The Settings screen, over the whole window when open: a dimmed
    /// backdrop and a centred panel whose rows scroll when the window is
    /// too short for them.
    pub(super) fn render_settings_screen(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let panel = self.settings_panel.as_ref()?;
        let field_container = div()
            .flex()
            .items_center()
            .w(px(120.))
            .h(px(30.))
            .px(px(8.))
            .rounded(px(4.))
            .bg(theme::palette(cx).hover)
            .overflow_hidden();
        // Only the field that has the keyboard shows a cursor.
        let field = if panel.focus == SettingsFocus::ReminderTime {
            panel
                .reminder_time_field
                .render(field_container, "8:00 AM", cx)
        } else {
            field_container
                .cursor(CursorStyle::IBeam)
                .child(panel.reminder_time_field.text().to_string())
                .into_any_element()
        };
        let field = div()
            .id("settings-reminder-time")
            .debug_selector(|| "settings-reminder-time".to_string())
            .child(field)
            .on_click(cx.listener(|editor, _, _, cx| editor.focus_reminder_time(cx)));
        let hint = match self.typed_reminder_time() {
            _ if panel.focus != SettingsFocus::ReminderTime => "Click the time to change it",
            Some(_) => "Enter to apply · Esc to close",
            None => "Not a time: try 8am or 7:30 pm",
        };
        let search_field = div()
            .flex_none()
            .px(px(theme::SETTINGS_PADDING))
            .pb(px(8.))
            .child(panel.search_field.render(
                super::menu::search_box(cx).debug_selector(|| "settings-search".to_string()),
                "Search settings",
                cx,
            ));
        let show = |section| self.settings_show(section);
        let nothing_found = [
            SettingsSection::Tint,
            SettingsSection::Appearance,
            SettingsSection::WindowButtons,
            SettingsSection::ReminderTime,
            SettingsSection::Import,
            SettingsSection::Shortcuts,
            SettingsSection::Export,
            SettingsSection::Backups,
            SettingsSection::LinkedImages,
            SettingsSection::Workspaces,
            SettingsSection::Sync,
            SettingsSection::Encryption,
            SettingsSection::Updates,
            SettingsSection::About,
        ]
        .into_iter()
        .all(|section| !show(section));
        let rows = div()
            .id("settings-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(theme::SETTINGS_PADDING))
            .pb(px(theme::SETTINGS_PADDING))
            .when(nothing_found, |rows| {
                rows.child(
                    div()
                        .debug_selector(|| "settings-no-results".to_string())
                        .text_color(theme::palette(cx).text_muted)
                        .child("No results"),
                )
            })
            .when(show(SettingsSection::Tint), |rows| {
                rows.child(self.render_tint_row(cx))
            })
            .when(show(SettingsSection::Appearance), |rows| {
                rows.child(self.render_appearance_row(cx))
            })
            // Elsewhere, the system draws the window buttons.
            .when(
                cfg!(target_os = "linux") && show(SettingsSection::WindowButtons),
                |rows| rows.child(self.render_window_buttons_row(cx)),
            )
            .when(show(SettingsSection::ReminderTime), |rows| {
                rows.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child("Default reminder time")
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme::palette(cx).text_muted)
                                        .child("For reminders on a date without a time"),
                                ),
                        )
                        .child(field),
                )
                .child(
                    div()
                        .pt(px(8.))
                        .text_size(px(12.))
                        .text_color(theme::palette(cx).text_muted)
                        .child(hint),
                )
            })
            .when(show(SettingsSection::Import), |rows| {
                rows.child(self.render_import_row(cx))
            })
            .when(show(SettingsSection::Shortcuts), |rows| {
                rows.child(self.render_shortcuts_row(cx))
            })
            .when(show(SettingsSection::Export), |rows| {
                rows.child(self.render_export_row(cx))
            })
            .when(show(SettingsSection::Backups), |rows| {
                rows.children(self.render_backups_rows(cx))
            })
            .when(show(SettingsSection::LinkedImages), |rows| {
                rows.child(self.render_linked_image_rows(cx))
            })
            .when(show(SettingsSection::Workspaces), |rows| {
                rows.children(self.render_workspaces_rows(cx))
            })
            .when(show(SettingsSection::Sync), |rows| {
                rows.child(self.render_sync_rows(cx))
            })
            .when(show(SettingsSection::Encryption), |rows| {
                rows.children(self.render_encryption_rows(cx))
            })
            .when(show(SettingsSection::Updates), |rows| {
                rows.children(self.render_updates_rows(cx))
            })
            .when(show(SettingsSection::About), |rows| {
                rows.child(self.render_about_row(cx))
            });
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .p(px(theme::SETTINGS_PADDING))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(16.))
                    .child("Settings"),
            )
            .child(
                settings_button("settings-done", "Done", cx)
                    .debug_selector(|| "settings-done".to_string())
                    .on_click(cx.listener(|editor, _, _, cx| {
                        editor.close_settings(cx);
                    })),
            );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .p(px(theme::SETTINGS_SCREEN_MARGIN))
                .flex()
                .items_center()
                .justify_center()
                .bg(theme::palette(cx).backdrop)
                .child(
                    div()
                        .id("settings-panel")
                        .debug_selector(|| "settings-panel".to_string())
                        .occlude()
                        .w(px(theme::SETTINGS_WIDTH))
                        .max_h(relative(1.))
                        .flex()
                        .flex_col()
                        .bg(theme::palette(cx).surface)
                        .rounded(px(10.))
                        .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
                        .text_size(px(14.))
                        .text_color(theme::palette(cx).text)
                        .font_weight(FontWeight::NORMAL)
                        .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                            editor.close_settings(cx);
                        }))
                        .child(header)
                        .child(self.render_settings_header_card(cx))
                        .child(search_field)
                        .child(rows),
                )
                .into_any_element(),
        )
    }

    /// The "About" section: this version of Atelier, and the versions
    /// behind the workspace (ADR 0039): its format, and which version
    /// created it or last updated it, when and from which.
    fn render_about_row(&self, cx: &gpui::App) -> impl IntoElement {
        let (app_line, workspace_lines) = about_lines(
            crate::build_kind::APP_VERSION,
            crate::build_kind::BUILD_KIND,
            self.workspace.versions(),
        );
        div()
            .id("settings-about")
            .debug_selector(|| "settings-about".to_string())
            .mt(px(12.))
            .pt(px(12.))
            .border_t_1()
            .border_color(theme::palette(cx).stroke)
            .child(div().child("About"))
            .child(div().child(app_line))
            .children(workspace_lines.into_iter().map(|line| {
                div()
                    .text_size(px(12.))
                    .text_color(theme::palette(cx).text_muted)
                    .child(line)
            }))
    }

    /// The "Import" section: a whole workspace of another app, imported to
    /// the top level.
    fn render_import_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .mt(px(12.))
            .pt(px(12.))
            .border_t_1()
            .border_color(theme::palette(cx).stroke)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div().flex_1().min_w_0().child("Import").child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::palette(cx).text_muted)
                        .child(
                            "Bring your notes from another app: drop its export, and \
                             edit them here. One undo takes an import back.",
                        ),
                ),
            )
            .when(!self.is_read_only(), |section| {
                section.child(
                    div()
                        .id("settings-import")
                        .debug_selector(|| "settings-import".to_string())
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(4.))
                        .bg(theme::palette(cx).hover)
                        .cursor(CursorStyle::PointingHand)
                        .hover(|style| style.bg(theme::palette(cx).stroke))
                        .flex_none()
                        .child("Import…")
                        .on_click(cx.listener(|editor, _, _, cx| {
                            editor.close_settings(cx);
                            editor.open_import_dialog(ImportDestination::TopLevel, cx);
                        })),
                )
            })
    }

    /// The "Export" section: the whole workspace, as Markdown or HTML.
    /// The "Keyboard shortcuts" row: opens the list of shortcuts.
    fn render_shortcuts_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .mt(px(12.))
            .pt(px(12.))
            .border_t_1()
            .border_color(theme::palette(cx).stroke)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div().flex_1().min_w_0().child("Keyboard shortcuts").child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::palette(cx).text_muted)
                        .child("As you type them on your keyboard"),
                ),
            )
            .child(
                settings_button("settings-shortcuts", "Show…", cx)
                    .debug_selector(|| "settings-shortcuts".to_string())
                    .on_click(cx.listener(|editor, _, _, cx| {
                        editor.open_shortcuts_list(cx);
                    })),
            )
    }

    fn render_export_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .mt(px(12.))
            .pt(px(12.))
            .border_t_1()
            .border_color(theme::palette(cx).stroke)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div().flex_1().min_w_0().child("Export").child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::palette(cx).text_muted)
                        .child("Every page as Markdown or HTML, readable without Atelier"),
                ),
            )
            .child(
                settings_button("settings-export-workspace", "Export workspace…", cx).on_click(
                    cx.listener(|editor, _, _, cx| {
                        editor.close_settings(cx);
                        editor.open_export_dialog_for_workspace(cx);
                    }),
                ),
            )
    }

    /// The "Backups" section: when the last backup was made, "Back up
    /// now", the latest backups with "Restore", a backup kept elsewhere,
    /// and the folder. Nothing for a workspace that isn't saved in a file.
    fn render_backups_rows(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let backups = self.backups.as_ref()?;
        let summary = match backups.list.first() {
            Some(newest) => format!(
                "Encrypted, made every day and kept for 6 months. Latest: {}",
                newest.made_at_text()
            ),
            None => "Encrypted, made every day and kept for 6 months. None yet".to_string(),
        };
        let latest = backups
            .list
            .iter()
            .take(5)
            .enumerate()
            .map(|(index, backup)| {
                let path = backup.path().to_path_buf();
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .text_size(px(12.))
                    .child(
                        div()
                            .text_color(theme::palette(cx).text_muted)
                            .child(super::backups::backup_label(backup)),
                    )
                    .child(
                        settings_button(("settings-restore-backup", index), "Restore…", cx)
                            .on_click(cx.listener(move |editor, _, _, cx| {
                                editor.ask_to_restore(path.clone(), cx);
                            })),
                    )
            });
        let back_up_label = if self.is_backing_up() {
            "Backing up…"
        } else {
            "Back up now"
        };
        Some(
            div()
                .mt(px(12.))
                .pt(px(12.))
                .border_t_1()
                .border_color(theme::palette(cx).stroke)
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(
                            div().flex_1().min_w_0().child("Backups").child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme::palette(cx).text_muted)
                                    .child(summary),
                            ),
                        )
                        .child(
                            settings_button("settings-back-up-now", back_up_label, cx)
                                .on_click(cx.listener(|editor, _, _, cx| editor.back_up_now(cx))),
                        ),
                )
                .children(latest)
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            settings_button("settings-restore-file", "Restore from a file…", cx)
                                .on_click(cx.listener(|editor, _, _, cx| {
                                    editor.choose_backup_file(cx);
                                })),
                        )
                        .child(
                            settings_button("settings-show-backups", "Show in Finder", cx)
                                .on_click(
                                    cx.listener(|editor, _, _, cx| editor.show_backups_folder(cx)),
                                ),
                        ),
                ),
        )
    }

    /// The "Window buttons" setting (Linux): one choice per side.
    fn render_window_buttons_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let choices = render_choices(
            "window-buttons-side",
            &WindowButtonsSide::ALL,
            WindowButtonsSide::current(cx),
            WindowButtonsSide::name,
            Editor::select_window_buttons_side,
            cx,
        );
        setting_row(
            "Window buttons",
            "Minimise, maximise and close",
            choices,
            cx,
        )
    }

    /// The "Appearance" setting: light, dark, or as the system shows.
    fn render_appearance_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let choices = render_choices(
            "appearance",
            &Appearance::ALL,
            theme::appearance(cx),
            Appearance::name,
            Editor::select_appearance,
            cx,
        );
        setting_row(
            "Appearance",
            "Light, dark, or as the system shows",
            choices,
            cx,
        )
    }

    /// The "Tint" setting: the current tint's name, a "System" choice
    /// (with a dot in the tint the system's accent gives), and one swatch
    /// per tint, each in its own accent.
    fn render_tint_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *theme::palette(cx);
        let tint_choice = theme::tint_choice(cx);
        let follows_the_system = tint_choice == TintChoice::System;
        let system_accent = theme::Palette::new(theme::system_tint(cx), palette.mode).accent;
        let system_choice = div()
            .id("tint-system")
            .debug_selector(|| "tint-system".to_string())
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .py(px(2.))
            .rounded(px(4.))
            .cursor(CursorStyle::PointingHand)
            .map(|button| {
                if follows_the_system {
                    button.bg(palette.selected_row)
                } else {
                    button.hover(|style| style.bg(palette.hover))
                }
            })
            .child(
                div()
                    .size(px(theme::TINT_SWATCH_SIZE / 2.))
                    .rounded_full()
                    .bg(system_accent),
            )
            .child("System")
            .on_click(cx.listener(|editor, _, _, cx| {
                editor.select_tint(TintChoice::System, cx);
            }));
        let current_name = if follows_the_system {
            format!("System · {}", palette.tint.name())
        } else {
            palette.tint.name().to_string()
        };
        let swatches = Tint::ALL.iter().enumerate().map(|(index, &tint)| {
            let is_selected = tint_choice == TintChoice::Chosen(tint);
            div()
                .id(("tint", index))
                .size(px(theme::TINT_SWATCH_SIZE))
                .rounded_full()
                .bg(theme::Palette::new(tint, palette.mode).accent)
                .border_2()
                .border_color(if is_selected {
                    palette.text
                } else {
                    palette.stroke
                })
                .cursor(CursorStyle::PointingHand)
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.select_tint(TintChoice::Chosen(tint), cx);
                }))
        });
        div()
            .pb(px(12.))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .pb(px(6.))
                    .child("Tint")
                    .child(div().text_color(palette.text_muted).child(current_name)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::TINT_SWATCH_GAP))
                    .child(system_choice)
                    .children(swatches),
            )
    }
}

/// A setting's row: its name and a short description on the left, its
/// `control` on the right.
fn setting_row(
    name: &'static str,
    description: &'static str,
    control: impl IntoElement,
    cx: &gpui::App,
) -> Div {
    div()
        .pb(px(12.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(
            div().flex_1().min_w_0().child(name).child(
                div()
                    .text_size(px(12.))
                    .text_color(theme::palette(cx).text_muted)
                    .child(description),
            ),
        )
        .child(control)
}

/// A row of small buttons, one per choice, the `current` one shaded; a
/// click calls `choose`.
pub(super) fn render_choices<Choice: Copy + PartialEq + 'static>(
    id: &'static str,
    choices: &[Choice],
    current: Choice,
    name: fn(Choice) -> &'static str,
    choose: fn(&mut Editor, Choice, &mut Context<Editor>),
    cx: &mut Context<Editor>,
) -> Div {
    let palette = *theme::palette(cx);
    let buttons = choices.iter().enumerate().map(|(index, &choice)| {
        div()
            .id((id, index))
            .debug_selector(move || format!("{id}-{index}"))
            .px(px(8.))
            .py(px(2.))
            .rounded(px(4.))
            .cursor(CursorStyle::PointingHand)
            .map(|button| {
                if choice == current {
                    button.bg(palette.selected_row)
                } else {
                    button.hover(|style| style.bg(palette.hover))
                }
            })
            .child(name(choice))
            .on_click(cx.listener(move |editor, _, _, cx| choose(editor, choice, cx)))
    });
    div().flex().items_center().gap(px(2.)).children(buttons)
}

/// A small button of the Settings panel.
/// The lines of the "About" section: "Atelier 0.2.0" (and whether this is
/// a release candidate or a development build), then the workspace's format and where it comes
/// from. The user's word for a new format is "updated".
fn about_lines(
    app_version: &str,
    build_kind: BuildKind,
    versions: &WorkspaceVersions,
) -> (String, Vec<String>) {
    let app_line = match build_kind {
        BuildKind::Official => format!("Atelier {app_version}"),
        BuildKind::ReleaseCandidate => format!("Atelier {app_version} · release candidate"),
        BuildKind::Development => format!("Atelier {app_version} · development build"),
    };
    let mut workspace_lines = vec![format!("Workspace format {}", versions.format)];
    if let Some(upgrade) = &versions.last_upgrade {
        let mut line = format!("Updated by Atelier {}", upgrade.by);
        if let Some(date) = upgrade.date_text() {
            line.push_str(&format!(" on {date}"));
        }
        if let Some(from) = &upgrade.from {
            line.push_str(&format!(", from {from}"));
        }
        workspace_lines.push(line);
    }
    if let Some(created_by) = &versions.created_by {
        workspace_lines.push(format!("Created by Atelier {created_by}"));
    }
    (app_line, workspace_lines)
}

pub(super) fn settings_button(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    cx: &gpui::App,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px(px(8.))
        .py(px(4.))
        .rounded(px(4.))
        .bg(theme::palette(cx).hover)
        .cursor(CursorStyle::PointingHand)
        .hover(|style| style.bg(theme::palette(cx).stroke))
        .flex_none()
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use atelier_core::{BlockKind, Caret};
    use gpui::{Entity, TestAppContext, VisualTestContext};

    use crate::editor::test_support::{click, is_drawn, open_editor};

    const PAGE: &[(BlockKind, &str, usize)] = &[
        (BlockKind::Title, "T", 0),
        (BlockKind::Paragraph, "text", 0),
    ];

    fn reminder_time(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> TimeOfDay {
        editor.read_with(cx, |editor, _| {
            editor.workspace.settings().default_reminder_time
        })
    }

    #[test]
    fn about_says_which_versions_made_and_updated_the_workspace() {
        let versions = atelier_core::WorkspaceVersions {
            format: 11,
            created_by: Some("0.1.0".to_string()),
            last_upgrade: Some(atelier_core::WorkspaceUpgrade {
                by: "0.2.0".to_string(),
                from: Some("0.1.0".to_string()),
                at: None,
            }),
        };
        let (app_line, workspace_lines) = about_lines("0.2.0", BuildKind::Official, &versions);
        assert_eq!(app_line, "Atelier 0.2.0");
        assert_eq!(
            workspace_lines,
            [
                "Workspace format 11",
                "Updated by Atelier 0.2.0, from 0.1.0",
                "Created by Atelier 0.1.0",
            ]
        );
    }

    #[test]
    fn about_tells_a_development_build_and_a_workspace_without_history() {
        let (app_line, workspace_lines) = about_lines(
            "0.2.0",
            BuildKind::Development,
            &atelier_core::WorkspaceVersions::default(),
        );
        assert_eq!(app_line, "Atelier 0.2.0 · development build");
        assert_eq!(workspace_lines.len(), 1, "only its format");
        for line in workspace_lines.iter().chain([&app_line]) {
            let lowercase = line.to_lowercase();
            assert!(!lowercase.contains("upgrade") && !lowercase.contains("layout"));
        }
    }

    #[test]
    fn about_shows_a_release_candidate_with_its_full_version() {
        let (app_line, _) = about_lines(
            "0.0.5-rc.1",
            BuildKind::ReleaseCandidate,
            &atelier_core::WorkspaceVersions::default(),
        );
        assert_eq!(app_line, "Atelier 0.0.5-rc.1 · release candidate");
    }

    #[gpui::test]
    fn the_settings_show_the_about_section(cx: &mut TestAppContext) {
        let (_, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        cx.run_until_parked();
        assert!(cx.debug_bounds("settings-about").is_some());
    }

    #[gpui::test]
    fn the_search_bar_has_the_height_of_the_menus_search_bars(cx: &mut TestAppContext) {
        let (_editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        cx.run_until_parked();
        let search = cx.debug_bounds("settings-search").expect("drawn");
        assert_eq!(search.size.height, px(theme::MENU_SEARCH_HEIGHT));
    }

    #[gpui::test]
    fn the_settings_cover_the_window_and_stay_inside_it(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        cx.run_until_parked();
        let panel = cx
            .debug_bounds("settings-panel")
            .expect("the panel is drawn");
        let window = cx.update(|window, _| window.viewport_size());
        assert!(panel.origin.y >= px(0.) && panel.bottom() <= window.height);
        assert!(panel.origin.x >= px(0.) && panel.right() <= window.width);
        // Every row is there, the last ones reached by scrolling.
        assert!(cx.debug_bounds("settings-about").is_some());

        let done = cx.debug_bounds("settings-done").unwrap().center();
        cx.simulate_click(done, gpui::Modifiers::none());
        editor.read_with(cx, |editor, _| assert!(editor.settings_panel.is_none()));
    }

    #[gpui::test]
    fn the_settings_open_on_the_current_reminder_time(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        editor.read_with(cx, |editor, _| {
            let panel = editor.settings_panel.as_ref().unwrap();
            assert_eq!(panel.reminder_time_field.text(), "8:00 AM");
        });
        cx.simulate_keystrokes("secondary-,");
        editor.read_with(cx, |editor, _| assert!(editor.settings_panel.is_none()));
    }

    #[gpui::test]
    fn choosing_a_tint_tints_the_app_and_keeps_the_settings_open(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        editor.update(cx, |editor, cx| {
            assert_eq!(theme::palette(cx).tint, Tint::Blue);
            editor.select_tint(TintChoice::Chosen(Tint::Sage), cx);
        });
        editor.read_with(cx, |editor, cx| {
            assert_eq!(theme::palette(cx).tint, Tint::Sage);
            assert!(editor.settings_panel.is_some());
        });
    }

    #[gpui::test]
    fn choosing_dark_turns_the_app_dark(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        editor.update(cx, |editor, cx| {
            editor.select_appearance(Appearance::Dark, cx);
            assert_eq!(theme::appearance(cx), Appearance::Dark);
            assert!(theme::palette(cx).page.l < 0.5, "the page turned dark");
            assert!(editor.settings_panel.is_some());
        });
    }

    #[gpui::test]
    fn a_chosen_tint_and_appearance_are_saved_for_the_next_launch(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let preferences_path = folder.path().join("preferences.txt");
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        editor.update(cx, |editor, cx| {
            editor.use_preferences_file(PreferencesFile::at(&preferences_path));
            editor.select_tint(TintChoice::Chosen(Tint::Lilac), cx);
            editor.select_appearance(Appearance::Dark, cx);
        });
        let saved = PreferencesFile::at(&preferences_path).load();
        assert_eq!(saved.tint, TintChoice::Chosen(Tint::Lilac));
        assert_eq!(saved.appearance, Appearance::Dark);
    }

    #[gpui::test]
    fn the_system_tint_follows_the_accent_and_is_saved(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let preferences_path = folder.path().join("preferences.txt");
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        let green_accent = gpui::Rgba {
            r: 0.38,
            g: 0.73,
            b: 0.27,
            a: 1.,
        };
        editor.update(cx, |editor, cx| {
            editor.use_preferences_file(PreferencesFile::at(&preferences_path));
            editor.select_tint(TintChoice::Chosen(Tint::Ink), cx);
            theme::set_system_accent(Some(green_accent), cx);
        });
        cx.simulate_keystrokes("secondary-,");
        click("tint-system", cx);
        editor.update(cx, |_, cx| {
            assert_eq!(theme::tint_choice(cx), TintChoice::System);
            assert_eq!(theme::palette(cx).tint, Tint::Sage);
        });
        let saved = PreferencesFile::at(&preferences_path).load();
        assert_eq!(saved.tint, TintChoice::System);
    }

    #[gpui::test]
    fn a_chosen_window_buttons_side_applies_and_is_saved(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let preferences_path = folder.path().join("preferences.txt");
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        editor.update(cx, |editor, cx| {
            assert_eq!(WindowButtonsSide::current(cx), WindowButtonsSide::Left);
            editor.use_preferences_file(PreferencesFile::at(&preferences_path));
            editor.select_tint(TintChoice::Chosen(Tint::Lilac), cx);
            editor.select_window_buttons_side(WindowButtonsSide::System, cx);
            assert_eq!(WindowButtonsSide::current(cx), WindowButtonsSide::System);
            assert!(editor.settings_panel.is_some());
        });
        let saved = PreferencesFile::at(&preferences_path).load();
        assert_eq!(saved.window_buttons_side, WindowButtonsSide::System);
        // Choosing a side keeps the tint chosen before.
        assert_eq!(saved.tint, TintChoice::Chosen(Tint::Lilac));
    }

    #[gpui::test]
    fn typing_a_time_then_enter_changes_the_default_reminder_time(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        click("settings-reminder-time", cx);
        cx.simulate_input("7:30 pm");
        cx.simulate_keystrokes("enter");
        assert_eq!(reminder_time(&editor, cx), TimeOfDay::new(19, 30).unwrap());
        editor.read_with(cx, |editor, _| {
            assert!(editor.settings_panel.is_none());
            assert_eq!(
                editor.page().blocks[1].text,
                "text",
                "the page is untouched"
            );
        });
    }

    #[gpui::test]
    fn text_that_is_not_a_time_changes_nothing(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        click("settings-reminder-time", cx);
        cx.simulate_input("early");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| assert!(editor.settings_panel.is_some()));
        cx.simulate_keystrokes("escape");
        editor.read_with(cx, |editor, _| assert!(editor.settings_panel.is_none()));
        assert_eq!(reminder_time(&editor, cx), TimeOfDay::new(8, 0).unwrap());
    }

    #[gpui::test]
    fn the_search_has_the_keyboard_when_the_settings_open(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        cx.simulate_input("dark");
        editor.read_with(cx, |editor, _| {
            let panel = editor.settings_panel.as_ref().unwrap();
            assert_eq!(panel.search_field.text(), "dark");
            assert_eq!(panel.reminder_time_field.text(), "8:00 AM", "untouched");
            assert_eq!(editor.page().blocks[1].text, "text");
        });
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert!(
                editor.settings_panel.is_some(),
                "Enter in the search keeps it open"
            );
        });
    }

    #[gpui::test]
    fn the_search_keeps_the_sections_it_matches(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        assert!(is_drawn("settings-about", cx));
        assert!(is_drawn("tint-system", cx));
        cx.simulate_input("remind");
        assert!(is_drawn("settings-reminder-time", cx));
        assert!(!is_drawn("settings-about", cx));
        assert!(!is_drawn("tint-system", cx));
        assert!(!is_drawn("settings-no-results", cx));
        cx.simulate_input("zzz");
        assert!(is_drawn("settings-no-results", cx));
        assert!(!is_drawn("settings-reminder-time", cx));
        editor.read_with(cx, |editor, _| {
            assert!(!editor.settings_show(SettingsSection::ReminderTime));
        });
    }

    #[gpui::test]
    fn other_words_find_a_section(cx: &mut TestAppContext) {
        let (_editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        cx.simulate_input("notion");
        assert!(is_drawn("settings-import", cx), "Import");
        assert!(!is_drawn("settings-shortcuts", cx));
    }
}
