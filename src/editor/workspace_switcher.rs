//! The menu on the workspace's name, at the bottom of the sidebar: the
//! workspaces of the atelier, and "New workspace" (ADR 0110). One that isn't
//! on this computer is downloaded by a click.
//!
//! Another workspace opens by restarting the app on it, which closes this
//! one the way quitting does. What the menu does is in `atelier`.

use atelier_core::WorkspacePlace;
use gpui::{Context, IntoElement, MouseButton, MouseDownEvent, deferred, div, prelude::*, px};

use super::Editor;
use super::menu::{self, Shortcut};
use super::sidebar::sidebar_icon;
use crate::theme;

impl Editor {
    /// Escape or a click outside closes the menu. Returns `false` when it
    /// wasn't open.
    pub(super) fn close_workspace_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let was_open = std::mem::take(&mut self.atelier_state.menu_open);
        if was_open {
            cx.notify();
        }
        was_open
    }

    /// The button right of the workspace's name, with its menu above it.
    pub(super) fn render_workspace_switcher(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        self.atelier_state.atelier.as_ref()?;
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
                        editor.atelier_state.menu_open = !editor.atelier_state.menu_open;
                        cx.notify();
                    },
                ))
                .on_click(|_, _, cx| cx.stop_propagation())
                .when(self.atelier_state.menu_open, |button| {
                    button.child(
                        div()
                            .absolute()
                            .bottom(px(24.))
                            .right_0()
                            .child(deferred(self.render_workspace_menu(cx)).with_priority(1)),
                    )
                }),
        )
    }

    fn render_workspace_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut shown = self.shown_workspaces();
        shown.retain(|workspace| !matches!(workspace.place, WorkspacePlace::Deleted(_)));
        let count = shown.len();
        let workspaces = shown.into_iter().enumerate().map(|(index, workspace)| {
            let icon = match workspace.place {
                _ if workspace.is_open => Some("icons/check.svg"),
                WorkspacePlace::Elsewhere => Some("icons/download.svg"),
                WorkspacePlace::Downloading => Some("icons/cloud-sync.svg"),
                WorkspacePlace::Here | WorkspacePlace::Deleted(_) => None,
            };
            let mark =
                div()
                    .size(px(theme::MENU_ICON_SIZE))
                    .children(icon.map(|icon| {
                        sidebar_icon(icon, theme::MENU_ICON_SIZE, theme::palette(cx).icon)
                    }));
            let hint = match workspace.place {
                WorkspacePlace::Elsewhere => Shortcut::Hint("Download"),
                WorkspacePlace::Downloading => Shortcut::Hint("Downloading…"),
                WorkspacePlace::Here | WorkspacePlace::Deleted(_) => Shortcut::None,
            };
            let id = workspace.id;
            self.with_menu_hover(
                menu::button_with_icon(("workspace", index), mark, workspace.name, hint, cx)
                    .debug_selector(move || format!("workspace-{index}"))
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        cx.stop_propagation();
                        editor.choose_workspace(id, cx);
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
                "New workspace",
                Shortcut::None,
                cx,
            )
            .debug_selector(|| "workspace-add".to_string())
            .on_click(cx.listener(|editor, _, _, cx| {
                cx.stop_propagation();
                editor.add_workspace(cx);
            })),
            ("workspace-menu", count),
            cx,
        );
        let manage = self.with_menu_hover(
            menu::button(
                "workspace-manage",
                "icons/sliders-horizontal.svg",
                "Manage workspaces…",
                Shortcut::None,
                cx,
            )
            .debug_selector(|| "workspace-manage".to_string())
            .on_click(cx.listener(|editor, _, _, cx| {
                cx.stop_propagation();
                editor.close_workspace_menu(cx);
                editor.open_settings_on("Workspaces", cx);
            })),
            ("workspace-menu", count + 1),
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
            .child(menu::group().child(add).child(manage));
        menu::fade_in("workspace-menu-fade", panel)
    }
}
