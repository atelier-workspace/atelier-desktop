//! # Atelier desktop app
//!
//! Entry point of the desktop application. This file only does the setup:
//! keyboard shortcuts, the macOS menu bar, and the main window. Everything
//! else lives in modules:
//!
//! - [`editor`]: the window: sidebar, top bar and block editor;
//! - [`navigation`]: back and forward between pages;
//! - [`network`]: the app's only HTTP client;
//! - [`theme`]: colors and typography (design tokens);
//! - [`build_kind`]: official, release candidate or development build;
//! - [`startup`]: which workspace opens at launch, and where it is saved;
//! - [`key_screens`]: the recovery phrase to keep, or to type;
//! - [`onboarding`]: the first launch of a new workspace;
//! - [`last_version`]: which version last ran here, to tell about an update;
//! - [`updates`]: the updater: new versions checked, downloaded, installed;
//! - [`update_atelier_button`]: "Update Atelier", through the updater;
//! - [`upgrade_screen`]: a workspace saved by an older release made ready;
//! - [`sample`]: the welcome pages, and big generated workspaces;
//! - [`perf`]: timings printed with `--timings`;
//! - [`fonts`]: the fonts shipped with the app;
//! - [`haptics`]: the trackpad's haptic feedback;
//! - [`system_accent`]: the system's accent colour, for the "System" tint;
//! - [`window_frame`]: the window's shadow, edges and buttons on Linux.
//!
//! The editing rules themselves live in `atelier-core` (the core repository,
//! next to this one).

mod app_log;
mod assets;
mod build_kind;
mod commands;
mod editor;
mod fonts;
mod haptics;
mod icon_search;
mod join_screen;
mod key_screens;
mod last_version;
mod navigation;
mod network;
mod newer_workspace_screen;
mod onboarding;
mod page_icons;
mod pairing_join;
mod perf;
mod preferences;
mod reminders;
mod sample;
mod startup;
mod stress_databases;
mod stress_previews;
mod stress_whiteboard;
mod system_accent;
mod tablet_input;
mod tabs;
mod tabs_file;
mod theme;
mod update_atelier_button;
mod updates;
mod upgrade_screen;
mod window_frame;
mod workspaces;

use atelier_core::{DocumentId, Workspace};
use editor::Editor;
use gpui::{
    App, Bounds, Context, Focusable, FontWeight, Menu, MenuItem, QuitMode, Render, SharedString,
    TitlebarOptions, Window, WindowBounds, WindowOptions, actions, div, point, prelude::*, px,
    size,
};
use startup::Startup;

// App-level actions (see the note on `actions!` in editor.rs).
actions!(atelier, [Quit]);

/// Program entry point: opens the workspace, then starts GPUI's event loop.
fn main() {
    perf::start();
    // The log first, so that what follows (and a crash) is written there.
    match app_log::log_folder() {
        Some(folder) => {
            if let Err(error) = app_log::start(&folder) {
                eprintln!(
                    "the log file can't be written in {}: {error}",
                    folder.display()
                );
            }
        }
        None => eprintln!("no home folder: the log is only written to the terminal"),
    }
    log::info!("Atelier {} starts", crate::build_kind::APP_VERSION);
    let startup = startup::open_from_args();

    // Everything below runs once the app has launched. The program ends when
    // the user quits (Cmd+Q, or closing the last window).
    // Closing the last window quits the app (macOS apps usually keep
    // running; we will revisit this once there are several windows).
    gpui_platform::application()
        .with_assets(assets::Assets)
        // Restoring a backup restarts the app (ADR 0032): on the same
        // workspace, with the same options.
        .with_restart_arguments(std::env::args_os().skip(1).collect())
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            fonts::load_bundled_fonts(cx);
            // Every window draws its buttons on the side chosen in the
            // settings, the small windows too (see `window_frame`).
            // And in the tint and appearance chosen there (ADR 0044, 0046).
            let device_preferences = preferences::PreferencesFile::in_app_data_folder()
                .map(|preferences_file| preferences_file.load())
                .unwrap_or_default();
            cx.set_global(device_preferences.window_buttons_side);
            theme::install(
                device_preferences.tint,
                device_preferences.appearance,
                system_accent::initial(),
                cx,
            );
            // On Linux, the desktop portal answers later (ADR 0046).
            system_accent::refresh(cx);
            haptics::install_system_haptics(cx);
            // Before any window: Settings reads it (ADR 0038).
            updates::Updater::start(updates::UpdaterSetup::of_running_app(), cx);
            commands::bind_keys(cx);
            // Shortcuts depend on the keyboard layout (see `commands`):
            // switching from AZERTY to QWERTY, for example, registers them again.
            cx.on_keyboard_layout_change(|cx| {
                cx.clear_key_bindings();
                commands::bind_keys(cx);
            })
            .detach();
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.set_menus(vec![Menu {
                name: "Atelier".into(),
                items: vec![MenuItem::action("Quit Atelier", Quit)],
                disabled: false,
            }]);
            match startup {
                Startup::Ready(workspace, start_page) => {
                    open_editor_window(*workspace, start_page, cx);
                }
                Startup::Onboarding(new_workspace, vault) => {
                    open_onboarding_window(new_workspace, vault, cx);
                }
                Startup::Join(new_workspace, vault) => {
                    open_phrase_window(
                        key_screens::PhraseTarget::Join(Some(new_workspace)),
                        vault,
                        cx,
                    );
                }
                Startup::WaitingForPages(workspace, vault) => {
                    open_join_window(join_screen::JoinStart::Receive(workspace), vault, cx);
                }
                Startup::AskPhrase(locked, vault) => {
                    open_phrase_window(key_screens::PhraseTarget::Unlock(locked), vault, cx);
                }
                Startup::DatabaseMissing(missing, vault) => {
                    open_small_window(size(px(600.), px(320.)), cx, |_, cx| {
                        cx.new(|_| key_screens::MissingDatabaseScreen::new(missing, vault))
                    });
                }
                Startup::WrongDatabase(folder) => open_message_window(
                    "This folder holds another workspace's pages",
                    "The pages file (workspace.db) in this workspace folder belongs to another workspace than its keys file. Put this workspace's own pages back, or keep each pages file with its own keys file. Nothing was changed.",
                    Some(folder),
                    cx,
                ),
                Startup::NeedsUpgrade(pending) => open_upgrade_window(pending, cx),
                Startup::Newer(newer) => open_newer_workspace_window(newer, cx),
                Startup::SimulatedNewer(workspace, start_page) => {
                    open_small_window(NEWER_WORKSPACE_WINDOW_SIZE, cx, |_, cx| {
                        cx.new(|cx| {
                            newer_workspace_screen::NewerWorkspaceScreen::simulated(
                                workspace, start_page, cx,
                            )
                        })
                    });
                }
                Startup::SimulatedUpdate(workspace, start_page, simulation) => {
                    open_small_window(size(px(520.), px(300.)), cx, |window, cx| {
                        cx.new(|cx| {
                            upgrade_screen::UpgradeScreen::simulated(
                                workspace, start_page, simulation, window, cx,
                            )
                        })
                    });
                }
                Startup::AlreadyOpen => open_message_window(
                    "Atelier is already open",
                    "This workspace is already open in another window. Use that window, or quit it before opening Atelier again.",
                    None,
                    cx,
                ),
                Startup::Failed(failure) => open_failure_window(failure, cx),
            }
        });
}

/// Opens the main window, showing `start_page` of `workspace`, with the
/// card of an update if Atelier was updated since it last ran here.
fn open_editor_window(
    workspace: Workspace,
    start_page: DocumentId,
    cx: &mut App,
) -> gpui::WindowHandle<Editor> {
    open_editor_window_after_update(workspace, start_page, updated_from(), cx)
}

/// Opens the main window; `previous_version`, if any, is the version
/// Atelier was just updated from (the card says so).
fn open_editor_window_after_update(
    mut workspace: Workspace,
    start_page: DocumentId,
    previous_version: Option<String>,
    cx: &mut App,
) -> gpui::WindowHandle<Editor> {
    startup::use_this_device_peer_id(&mut workspace, startup::this_device_vault().as_mut());
    let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
    let window = cx
        .open_window(
            WindowOptions {
                // The app moves its windows itself (`window_frame::drag_area`).
                app_owns_titlebar_drag: true,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                // Transparent title bar: our content goes up to the top edge
                // of the window.
                titlebar: Some(TitlebarOptions {
                    title: Some("Atelier".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(
                        px(theme::WINDOW_BUTTONS_PINNED.0),
                        px(theme::WINDOW_BUTTONS_PINNED.1),
                    )),
                }),
                // On Linux, the app draws the window's frame (see
                // `window_frame`).
                window_decorations: window_frame::requested_decorations(),
                window_min_size: Some(size(px(720.), px(480.))),
                // Identifier used by Linux desktops (Wayland) to group
                // windows and find the app icon.
                app_id: Some("atelier".into()),
                ..Default::default()
            },
            |window, cx| {
                window_frame::follow_system_button_layout(window);
                theme::follow_system_appearance(window);
                cx.new(|cx| {
                    system_accent::follow(window, cx);
                    let mut editor = Editor::new(workspace, start_page, window, cx);
                    // Read once, here: only this window says it.
                    if app_log::crashed_last_time() {
                        editor.report_previous_crash();
                    }
                    if let Some(previous_version) = &previous_version {
                        editor.announce_update(previous_version, cx);
                    }
                    // Without a home folder, the app only keeps its default look.
                    if let Ok(preferences_file) = preferences::PreferencesFile::in_app_data_folder()
                    {
                        editor.use_preferences_file(preferences_file);
                    }
                    if let Ok(tabs_file) = tabs_file::TabsFile::in_app_data_folder() {
                        editor.use_tabs_file(tabs_file, cx);
                    }
                    if let Some((workspaces, folder)) = startup::chosen_workspace() {
                        editor.use_workspaces(workspaces, folder);
                    }
                    editor.start_backups(cx);
                    // After the preferences: they may turn it off.
                    editor.start_sync(cx);
                    editor.use_reminder_scheduler(std::rc::Rc::new(reminders::SystemReminders));
                    if std::env::args().any(|arg| arg == "--stress-whiteboard") {
                        editor.open_first_whiteboard(cx);
                    }
                    if std::env::args().any(|arg| arg == "--typing-test") {
                        editor.start_typing_test(cx);
                    }
                    editor
                })
            },
        )
        .expect("could not open the main window");

    window
        .update(cx, |editor, window, cx| {
            let focus_handle = editor.focus_handle(cx);
            window.focus(&focus_handle, cx);
            cx.activate(true);
        })
        .expect("the main window closed during startup");
    // A click on a reminder's notification opens its page.
    cx.on_system_notification_response(move |response, cx| {
        cx.activate(true);
        window
            .update(cx, |editor, _, cx| editor.open_reminder(&response.tag, cx))
            .ok();
    });
    window
}

/// The version that ran on this device before this one, if Atelier was
/// updated since (read once: the next launch says nothing).
fn updated_from() -> Option<String> {
    let file = last_version::LastVersionFile::in_app_data_folder().ok()?;
    file.record_launch(crate::build_kind::APP_VERSION)
}

/// Opens the onboarding of a new workspace (see `onboarding`), in a window
/// that stays above the others.
fn open_onboarding_window(
    new_workspace: Box<atelier_core::NewWorkspace>,
    vault: Box<dyn atelier_core::KeyVault>,
    cx: &mut App,
) {
    open_onboarding(new_workspace, vault, false, cx);
}

/// The onboarding after the devices around were offered: it goes on to the
/// screen after the welcome.
fn open_onboarding_past_nearby(
    new_workspace: Box<atelier_core::NewWorkspace>,
    vault: Box<dyn atelier_core::KeyVault>,
    cx: &mut App,
) {
    open_onboarding(new_workspace, vault, true, cx);
}

fn open_onboarding(
    new_workspace: Box<atelier_core::NewWorkspace>,
    vault: Box<dyn atelier_core::KeyVault>,
    past_nearby: bool,
    cx: &mut App,
) {
    let (width, height) = theme::ONBOARDING_WINDOW_SIZE;
    open_small_window(size(px(width), px(height)), cx, |window, cx| {
        cx.new(|cx| {
            // The "System" tint follows an accent changed meanwhile.
            system_accent::follow(window, cx);
            let mut onboarding = onboarding::Onboarding::new(new_workspace, vault, cx);
            if let Some((workspaces, folder)) = startup::chosen_workspace()
                && let Some(previous) = workspaces.open_before(&folder)
            {
                onboarding.add_to(workspaces, previous);
            }
            if past_nearby {
                onboarding.skip_nearby();
            }
            // Without a home folder, the look isn't remembered.
            if let Ok(preferences_file) = preferences::PreferencesFile::in_app_data_folder() {
                onboarding.use_preferences_file(preferences_file);
            }
            onboarding
        })
    });
    onboarding::float_until_used();
}

/// Opens the window that pairs this computer with another device (see
/// `pairing_join`).
fn open_pairing_window(
    purpose: pairing_join::PairingPurpose,
    vault: Box<dyn atelier_core::KeyVault>,
    cx: &mut App,
) {
    open_small_window(size(px(560.), px(440.)), cx, |_, cx| {
        cx.new(|cx| pairing_join::PairingScreen::new(purpose, vault, cx))
    });
}

/// Opens a small window (the onboarding, the key screens, messages): centred,
/// of a fixed size, with the app's transparent title bar, and brings the app
/// forward.
fn open_small_window<V: Render + 'static>(
    window_size: gpui::Size<gpui::Pixels>,
    cx: &mut App,
    build_view: impl FnOnce(&mut Window, &mut App) -> gpui::Entity<V>,
) -> gpui::WindowHandle<V> {
    let bounds = Bounds::centered(None, window_size, cx);
    let window = cx
        .open_window(
            WindowOptions {
                // The app moves its windows itself (`window_frame::drag_area`).
                app_owns_titlebar_drag: true,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                // Their content is laid out for this size.
                is_resizable: false,
                titlebar: Some(TitlebarOptions {
                    title: Some("Atelier".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(
                        px(theme::WINDOW_BUTTONS_SMALL_WINDOW.0),
                        px(theme::WINDOW_BUTTONS_SMALL_WINDOW.1),
                    )),
                }),
                window_decorations: window_frame::requested_decorations(),
                app_id: Some("atelier".into()),
                ..Default::default()
            },
            |window, cx| {
                window_frame::follow_system_button_layout(window);
                theme::follow_system_appearance(window);
                build_view(window, cx)
            },
        )
        .expect("could not open the window");
    cx.activate(true);
    window
}

/// Opens a small window that explains why the workspace didn't open, with a
/// Quit button.
fn open_message_window(
    title: &str,
    explanation: impl Into<SharedString>,
    folder: Option<std::path::PathBuf>,
    cx: &mut App,
) {
    let message = StartupMessage {
        title: SharedString::from(title.to_string()),
        explanation: explanation.into(),
        folder,
        details: Vec::new(),
        open_folder: None,
    };
    open_small_window(size(px(520.), px(260.)), cx, |_, cx| cx.new(|_| message));
}

/// Opens the window saying why the workspace can't be opened, with the
/// saved format and the versions of Atelier behind it, and a button that
/// opens its folder.
fn open_failure_window(failure: startup::OpenFailure, cx: &mut App) {
    let mut details = failure.details;
    if !details.is_empty() {
        details.push((
            "This version",
            format!("Atelier {}", build_kind::APP_VERSION),
        ));
        let last_run = last_version::LastVersionFile::in_app_data_folder()
            .ok()
            .and_then(|file| file.last_run());
        if let Some(last_run) = last_run {
            details.push(("Last opened here with", format!("Atelier {last_run}")));
        }
    }
    let height = 260. + DETAIL_LINE_HEIGHT * details.len() as f32;
    let message = StartupMessage {
        title: "Atelier can't open your workspace".into(),
        explanation: format!(
            "{} Nothing was changed.",
            key_screens::sentence(&failure.message)
        )
        .into(),
        folder: None,
        details,
        open_folder: failure.folder,
    };
    open_small_window(size(px(560.), px(height)), cx, |_, cx| cx.new(|_| message));
}

/// The height of one line of a message window's details.
const DETAIL_LINE_HEIGHT: f32 = 20.;

/// The button that opens a folder in the system's file manager, named
/// after it.
fn open_folder_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Open in Finder"
    } else if cfg!(target_os = "windows") {
        "Open in File Explorer"
    } else {
        "Open in file manager"
    }
}

/// Opens the short window that makes a workspace saved by an older release
/// ready (see `upgrade_screen`); it opens the editor when done.
fn open_upgrade_window(pending: Box<atelier_core::PendingUpgrade>, cx: &mut App) {
    open_small_window(size(px(520.), px(300.)), cx, |window, cx| {
        cx.new(|cx| upgrade_screen::UpgradeScreen::new(pending, window, cx))
    });
}

/// The size of the window of a workspace a newer Atelier updated.
const NEWER_WORKSPACE_WINDOW_SIZE: gpui::Size<gpui::Pixels> = size(px(600.), px(340.));

/// Opens the window of a workspace a newer Atelier updated (see
/// `newer_workspace_screen`); it opens the editor if a backup is restored.
fn open_newer_workspace_window(newer: Box<atelier_core::NewerWorkspace>, cx: &mut App) {
    open_small_window(NEWER_WORKSPACE_WINDOW_SIZE, cx, |_, cx| {
        cx.new(|cx| newer_workspace_screen::NewerWorkspaceScreen::new(newer, cx))
    });
}

/// Opens the window that asks for the recovery phrase, ready to type.
fn open_phrase_window(
    target: key_screens::PhraseTarget,
    vault: Box<dyn atelier_core::KeyVault>,
    cx: &mut App,
) {
    let window = open_small_window(size(px(560.), px(420.)), cx, |_, cx| {
        cx.new(|cx| key_screens::UnlockScreen::new(target, vault, cx))
    });
    window
        .update(cx, |screen, window, cx| {
            let focus_handle = screen.focus_handle(cx);
            window.focus(&focus_handle, cx);
        })
        .ok();
}

/// Opens the window of a device joining a workspace (see `join_screen`),
/// or says why it can't look for the other devices.
fn open_join_window(
    start: join_screen::JoinStart,
    mut vault: Box<dyn atelier_core::KeyVault>,
    cx: &mut App,
) {
    match start.start(vault.as_mut()) {
        Ok(state) => {
            open_small_window(size(px(560.), px(360.)), cx, |window, cx| {
                cx.new(|cx| join_screen::JoinScreen::new(state, vault, window, cx))
            });
        }
        Err(error) => open_message_window(
            "Atelier can't look for your other devices",
            format!(
                "{} Nothing was changed: open Atelier again to try once more.",
                key_screens::sentence(&error)
            ),
            None,
            cx,
        ),
    }
}

/// The content of the message window.
struct StartupMessage {
    title: SharedString,
    explanation: SharedString,
    /// The workspace folder, when showing it helps (a "Show the folder in
    /// Finder" button, its keys file selected).
    folder: Option<std::path::PathBuf>,
    /// Facts under the explanation, label then value, in a fixed width
    /// font (see `startup::OpenFailure`).
    details: Vec<(&'static str, String)>,
    /// A folder the "Open in Finder" button opens.
    open_folder: Option<std::path::PathBuf>,
}

impl Render for StartupMessage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let corners = window_frame::corner_radii(window);
        let message = window_frame::round_like_window(div(), corners)
            .relative()
            .children(window_frame::title_strip(window, cx))
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .px(px(28.))
            .pt(px(44.))
            .bg(theme::palette(cx).page)
            .text_color(theme::palette(cx).text)
            .font_family(theme::UI_FONT_FAMILY)
            .child(
                div()
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title.clone()),
            )
            .child(
                div()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(theme::palette(cx).text_muted)
                    .child(self.explanation.clone()),
            )
            .when(!self.details.is_empty(), |message| {
                message.child(
                    div()
                        .debug_selector(|| "failure-details".to_string())
                        .flex()
                        .flex_col()
                        .px(px(10.))
                        .py(px(8.))
                        .rounded(px(6.))
                        .bg(theme::palette(cx).field)
                        .font_family(theme::CODE_FONT_FAMILY)
                        .text_size(px(12.))
                        .line_height(px(DETAIL_LINE_HEIGHT))
                        .children(self.details.iter().map(|(label, value)| {
                            div()
                                .flex()
                                .gap(px(12.))
                                .child(
                                    div()
                                        .w(px(200.))
                                        .flex_none()
                                        .text_color(theme::palette(cx).text_muted)
                                        .child(*label),
                                )
                                .child(value.clone())
                        })),
                )
            })
            .child(
                div()
                    .pt(px(8.))
                    .flex()
                    .gap(px(10.))
                    .when_some(self.open_folder.clone(), |buttons, folder| {
                        buttons.child(
                            div()
                                .id("open-folder")
                                .debug_selector(|| "open-folder".to_string())
                                .px(px(14.))
                                .py(px(6.))
                                .rounded(px(6.))
                                .border_1()
                                .border_color(theme::palette(cx).stroke)
                                .text_size(px(14.))
                                .cursor_pointer()
                                .child(open_folder_label())
                                .on_click(move |_, _, cx| cx.open_with_system(&folder)),
                        )
                    })
                    .when_some(self.folder.clone(), |buttons, folder| {
                        buttons.child(
                            div()
                                .id("show-folder")
                                .px(px(14.))
                                .py(px(6.))
                                .rounded(px(6.))
                                .border_1()
                                .border_color(theme::palette(cx).stroke)
                                .text_size(px(14.))
                                .cursor_pointer()
                                .child(key_screens::show_folder_label())
                                .on_click(move |_, _, cx| {
                                    cx.reveal_path(&folder.join(atelier_core::KEYS_FILE_NAME))
                                }),
                        )
                    })
                    .child(
                        div()
                            .id("quit")
                            .px(px(14.))
                            .py(px(6.))
                            .rounded(px(6.))
                            .bg(theme::palette(cx).cta)
                            .text_color(theme::palette(cx).cta_text)
                            .text_size(px(14.))
                            .cursor_pointer()
                            .child("Quit")
                            .on_click(|_, _, cx| cx.quit()),
                    ),
            );
        window_frame::frame(message, window, cx)
    }
}
