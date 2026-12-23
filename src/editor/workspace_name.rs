//! The workspace's name, at the bottom of the sidebar. A click turns it
//! into a text field with the whole name selected; Enter, Escape or a
//! click elsewhere saves it (an empty name keeps the old one). The rules
//! (trimming, never empty, saving) are in the core
//! (`Workspace::rename_workspace`).

use gpui::{Context, CursorStyle, div, prelude::*, px};

use super::Editor;
use super::text_field::TextField;
use crate::theme;

/// Shown while the workspace has no name of its own.
pub(super) const DEFAULT_WORKSPACE_NAME: &str = "Workspace";

impl Editor {
    /// The workspace's name as shown: its own, or the default.
    pub(super) fn displayed_workspace_name(&self) -> &str {
        match self.workspace.name() {
            "" => DEFAULT_WORKSPACE_NAME,
            name => name,
        }
    }

    /// Turns the name into a text field, its whole text selected.
    pub(super) fn start_renaming_workspace(&mut self, cx: &mut Context<Self>) {
        if self.is_read_only() {
            return;
        }
        self.close_fields(cx);
        let current_name = self.displayed_workspace_name().to_string();
        self.workspace_name_field = Some(TextField::all_selected(current_name));
        cx.notify();
    }

    /// Saves the typed name and closes the field. Returns `false` when the
    /// field wasn't open.
    pub(super) fn finish_renaming_workspace(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(field) = self.workspace_name_field.take() else {
            return false;
        };
        self.workspace.rename_workspace(field.text());
        self.share_workspace_name();
        cx.notify();
        true
    }

    /// The bottom of the sidebar: a dot, then the name or its field.
    pub(super) fn render_workspace_name(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let name = match &self.workspace_name_field {
            Some(field) => field.render(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .overflow_hidden(),
                DEFAULT_WORKSPACE_NAME,
                cx,
            ),
            None => div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(self.displayed_workspace_name().to_string())
                .into_any_element(),
        };
        div()
            .id("workspace-name")
            .debug_selector(|| "workspace-name".to_string())
            .h(px(theme::SIDEBAR_SWITCHER_HEIGHT))
            .flex()
            .items_center()
            .gap(px(8.))
            // The avatar's centre on a column of dots, like the icons above.
            .pl(px(theme::SIDEBAR_CONTENT_INSET + 1.))
            .pr(px(8.))
            .text_size(px(15.))
            .line_height(px(17.))
            .cursor(CursorStyle::IBeam)
            .child(
                div()
                    .size(px(16.))
                    .flex_none()
                    .rounded_full()
                    .bg(theme::palette(cx).cta),
            )
            .child(name)
            .children(self.render_workspace_switcher(cx))
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                editor.finish_renaming_workspace(cx);
            }))
            .on_click(cx.listener(|editor, _, window, cx| {
                if editor.workspace_name_field.is_none() {
                    window.focus(&editor.focus_handle, cx);
                    editor.start_renaming_workspace(cx);
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, Workspace};
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    use crate::editor::test_support::open_editor_on;

    fn click_name(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let name = cx.debug_bounds("workspace-name").expect("drawn");
        cx.simulate_click(name.center(), Modifiers::none());
    }

    fn workspace_with_a_page() -> (Workspace, atelier_core::DocumentId) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Today");
        (workspace, page)
    }

    #[gpui::test]
    fn an_unnamed_workspace_shows_the_default_name(cx: &mut TestAppContext) {
        let (workspace, page) = workspace_with_a_page();
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(0, 0));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.displayed_workspace_name(), "Workspace");
        });
    }

    #[gpui::test]
    fn a_click_then_typing_and_enter_renames_the_workspace(cx: &mut TestAppContext) {
        let (workspace, page) = workspace_with_a_page();
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(0, 5));
        click_name(cx);
        cx.simulate_input("Home");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.name(), "Home", "typing replaced it all");
            assert!(editor.workspace_name_field.is_none());
            assert_eq!(
                editor.page().blocks[0].text,
                "Today",
                "the page is untouched"
            );
        });
    }

    #[gpui::test]
    fn an_emptied_name_keeps_the_old_one(cx: &mut TestAppContext) {
        let (mut workspace, page) = workspace_with_a_page();
        workspace.rename_workspace("Home");
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(0, 0));
        click_name(cx);
        cx.simulate_keystrokes("backspace escape");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.name(), "Home");
            assert!(editor.workspace_name_field.is_none());
        });
    }
}
