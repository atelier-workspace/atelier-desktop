//! The menu on the workspace's name, at the bottom of the sidebar: the
//! workspaces of this computer, and "Add a workspace…" (ADR 0104).
//!
//! Another workspace opens by restarting the app on it, which closes this
//! one the way quitting does.

use std::path::{Path, PathBuf};

use atelier_core::WorkspaceSummary;
use gpui::{Context, IntoElement, MouseButton, MouseDownEvent, deferred, div, prelude::*, px};

use super::Editor;
use super::menu::{self, Shortcut};
use super::sidebar::sidebar_icon;
use super::workspace_name::DEFAULT_WORKSPACE_NAME;
use crate::key_screens::button;
use crate::theme;
use crate::workspaces::Workspaces;

/// Restarts the app, which closes the workspace the way quitting does.
// The app restarts for real, using neither; the tests only note the request.
#[allow(unused_variables)]
fn restart(switcher: &mut Switcher, cx: &mut Context<Editor>) {
    #[cfg(not(test))]
    cx.restart();
    #[cfg(test)]
    {
        switcher.restarted = true;
    }
}

/// The workspaces the switcher offers.
pub(super) struct Switcher {
    workspaces: Workspaces,
    /// The folder of the one open.
    current: PathBuf,
    /// Those held, read as the menu opens.
    listed: Vec<WorkspaceSummary>,
    pub(super) open: bool,
    /// "Remove" was clicked once in Settings, and waits for the second.
    confirming_removal: bool,
    /// The app was asked to restart: the tests don't restart it.
    #[cfg(test)]
    restarted: bool,
}

impl Editor {
    /// Offers the other workspaces of `workspaces` from the sidebar; the one
    /// in `folder` is open. Without it (tests, `--workspace`), the sidebar
    /// only shows the name.
    pub fn use_workspaces(&mut self, workspaces: Workspaces, folder: PathBuf) {
        if let Err(error) = workspaces.remember(&folder) {
            log::warn!("the open workspace couldn't be remembered: {error}");
        }
        self.switcher = Some(Switcher {
            workspaces,
            current: folder,
            listed: Vec::new(),
            open: false,
            confirming_removal: false,
            #[cfg(test)]
            restarted: false,
        });
    }

    fn toggle_workspace_menu(&mut self, cx: &mut Context<Self>) {
        let mut vault = crate::startup::this_device_vault();
        let Some(switcher) = &mut self.switcher else {
            return;
        };
        switcher.open = !switcher.open;
        if switcher.open {
            switcher.listed = switcher.workspaces.list(vault.as_mut());
        }
        cx.notify();
    }

    /// Escape or a click outside closes the menu. Returns `false` when it
    /// wasn't open.
    pub(super) fn close_workspace_menu(&mut self, cx: &mut Context<Self>) -> bool {
        match &mut self.switcher {
            Some(switcher) if switcher.open => {
                switcher.open = false;
                cx.notify();
                true
            }
            _ => false,
        }
    }

    /// Restarts on the workspace in `folder`, or on a new one to make.
    fn restart_on(&mut self, folder: Option<&Path>, cx: &mut Context<Self>) {
        self.close_workspace_menu(cx);
        let Some(switcher) = &mut self.switcher else {
            return;
        };
        let folder = folder.map_or_else(|| switcher.workspaces.new_folder(), Path::to_path_buf);
        if folder == switcher.current {
            return;
        }
        if let Err(error) = switcher.workspaces.open_next(&folder) {
            log::error!("the workspace couldn't be chosen: {error}");
            return;
        }
        restart(switcher, cx);
    }

    /// Forgets a first click on "Remove", as Settings closes.
    pub(super) fn forget_workspace_removal(&mut self) {
        if let Some(switcher) = &mut self.switcher {
            switcher.confirming_removal = false;
        }
    }

    /// "Remove" in Settings: the second click takes the open workspace off
    /// this computer, by restarting.
    fn remove_this_workspace(&mut self, cx: &mut Context<Self>) {
        let Some(switcher) = &mut self.switcher else {
            return;
        };
        cx.notify();
        if !switcher.confirming_removal {
            switcher.confirming_removal = true;
            return;
        }
        if let Err(error) = switcher.workspaces.remove_at_next_launch(&switcher.current) {
            log::error!("the workspace couldn't be removed: {error}");
            return;
        }
        restart(switcher, cx);
    }

    /// The row of Settings that takes this workspace off the computer, with
    /// what would be lost.
    pub(super) fn render_remove_workspace_row(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let switcher = self.switcher.as_ref()?;
        let has_other_devices = self
            .sync
            .listed
            .iter()
            .any(|device| Some(device.id) != self.sync.this_device && !device.removed);
        let warning = if has_other_devices {
            "Deletes its pages from this computer. The other devices keep theirs; the backups \
             made here stay."
        } else {
            "This may be the only copy: only a backup made here, with the 24 words, brings it \
             back."
        };
        let label = if switcher.confirming_removal {
            "Click again to remove"
        } else {
            "Remove from this computer"
        };
        let colour = theme::palette(cx).danger;
        Some(
            div()
                .mt(px(12.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::palette(cx).text_muted)
                        .child(warning),
                )
                .child(
                    div().flex().child(
                        button("settings-remove-workspace", label, false, cx)
                            .text_color(colour)
                            .on_click(
                                cx.listener(|editor, _, _, cx| editor.remove_this_workspace(cx)),
                            ),
                    ),
                ),
        )
    }

    /// The button right of the workspace's name, with its menu above it.
    pub(super) fn render_workspace_switcher(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let switcher = self.switcher.as_ref()?;
        Some(
            div()
                .id("workspace-switcher")
                .debug_selector(|| "workspace-switcher".to_string())
                .relative()
                .flex_none()
                .size(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|style| style.bg(theme::palette(cx).hover))
                .child(sidebar_icon(
                    "icons/chevron-up.svg",
                    14.,
                    theme::palette(cx).icon,
                ))
                // On the press, before the menu hears it as a press outside
                // it, and before the name starts to be renamed.
                .capture_any_mouse_down(cx.listener(
                    |editor, event: &MouseDownEvent, window, cx| {
                        if event.button != MouseButton::Left {
                            return;
                        }
                        cx.stop_propagation();
                        window.focus(&editor.focus_handle, cx);
                        editor.toggle_workspace_menu(cx);
                    },
                ))
                .on_click(|_, _, cx| cx.stop_propagation())
                .when(switcher.open, |button| {
                    button.child(
                        div().absolute().bottom(px(24.)).right_0().child(
                            deferred(self.render_workspace_menu(switcher, cx)).with_priority(1),
                        ),
                    )
                }),
        )
    }

    fn render_workspace_menu(
        &self,
        switcher: &Switcher,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let workspaces = switcher.listed.iter().enumerate().map(|(index, summary)| {
            let is_current = summary.folder == switcher.current;
            let name = match &summary.contents {
                Some(contents) if !contents.name.is_empty() => contents.name.clone(),
                _ => DEFAULT_WORKSPACE_NAME.to_string(),
            };
            let mark = div()
                .size(px(theme::MENU_ICON_SIZE))
                .when(is_current, |mark| {
                    mark.child(sidebar_icon(
                        "icons/check.svg",
                        theme::MENU_ICON_SIZE,
                        theme::palette(cx).icon,
                    ))
                });
            let folder = summary.folder.clone();
            self.with_menu_hover(
                menu::button_with_icon(("workspace", index), mark, name, Shortcut::None, cx)
                    .debug_selector(move || format!("workspace-{index}"))
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        cx.stop_propagation();
                        editor.restart_on(Some(&folder), cx);
                    })),
                ("workspace-menu", index),
                cx,
            )
        });
        let workspaces: Vec<_> = workspaces.collect();
        let add = self.with_menu_hover(
            menu::button(
                "workspace-add",
                "icons/plus.svg",
                "Add a workspace…",
                Shortcut::None,
                cx,
            )
            .debug_selector(|| "workspace-add".to_string())
            .on_click(cx.listener(|editor, _, _, cx| {
                cx.stop_propagation();
                editor.restart_on(None, cx);
            })),
            ("workspace-menu", switcher.listed.len()),
            cx,
        );
        let panel = menu::panel("workspace-menu", cx)
            .debug_selector(|| "workspace-menu".to_string())
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                editor.close_workspace_menu(cx);
            }))
            .child(self.popover_layers(cx))
            .child(menu::group().children(workspaces))
            .child(menu::separator(cx))
            .child(menu::group().child(add));
        menu::fade_in("workspace-menu-fade", panel)
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, Workspace};
    use gpui::TestAppContext;

    use crate::editor::test_support::{click, is_drawn, open_editor_on};
    use crate::workspaces::Workspaces;

    #[gpui::test]
    fn removing_the_workspace_takes_a_second_click(cx: &mut TestAppContext) {
        let data = tempfile::tempdir().unwrap();
        let workspaces = Workspaces::in_data_folder(data.path());
        let open = workspaces.new_folder();
        std::fs::create_dir_all(&open).unwrap();
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Today");
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.use_workspaces(workspaces.clone(), open.clone());
            editor.remove_this_workspace(cx);
        });
        editor.read_with(cx, |editor, _| {
            assert!(!editor.switcher.as_ref().unwrap().restarted);
        });

        editor.update(cx, |editor, cx| editor.remove_this_workspace(cx));

        editor.read_with(cx, |editor, _| {
            assert!(editor.switcher.as_ref().unwrap().restarted);
        });
        assert!(data.path().join("remove-workspace.txt").exists());
    }

    #[gpui::test]
    fn the_menu_adds_a_workspace_by_restarting_on_a_new_folder(cx: &mut TestAppContext) {
        let data = tempfile::tempdir().unwrap();
        let workspaces = Workspaces::in_data_folder(data.path());
        let open = workspaces.new_folder();
        std::fs::create_dir_all(&open).unwrap();
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Today");
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.use_workspaces(workspaces.clone(), open.clone());
            cx.notify();
        });
        cx.run_until_parked();

        click("workspace-switcher", cx);
        assert!(is_drawn("workspace-menu", cx));
        click("workspace-add", cx);

        editor.read_with(cx, |editor, _| {
            assert!(editor.switcher.as_ref().unwrap().restarted);
        });
        assert_ne!(workspaces.folder_to_open(), open);
        assert_eq!(workspaces.folder_to_open(), open);
    }
}
