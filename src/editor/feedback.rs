//! "Report a bug" and "Suggest an idea": a button at the bottom of the
//! sidebar opening a small menu, and the same two commands in the Cmd+K
//! palette.
//!
//! Each opens the browser on a new issue of the app's public repository,
//! with a text already written for the user to fill in. The app sends
//! nothing itself: the user reads all of it before publishing. A bug report
//! also says which Atelier and which system it is about, and nothing else.

use gpui::{Context, CursorStyle, MouseButton, MouseDownEvent, deferred, div, prelude::*, px};

use super::Editor;
use super::menu::{self, Shortcut};
use super::sidebar::sidebar_icon;
use super::tooltip;
use crate::build_kind::APP_VERSION;
use crate::theme;

/// The room between the menu and the button it opens above.
const FEEDBACK_MENU_GAP: f32 = 6.;

/// Where a new issue is written; its title and text go in the address.
const NEW_ISSUE_ADDRESS: &str = "https://github.com/atelier-workspace/atelier-desktop/issues/new";

/// Said at the top of every text: what publishing it means.
const PUBLIC_NOTICE: &str = "<!-- This issue will be public: leave out anything private. -->";

/// What the user wants to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FeedbackKind {
    /// Something doesn't work as it should.
    Bug,
    /// Something they would like.
    Idea,
}

/// The address of a new issue of `kind`, its text filled in for Atelier
/// `version` running on `system`.
fn issue_address(kind: FeedbackKind, version: &str, system: &str) -> String {
    let body = match kind {
        FeedbackKind::Bug => format!(
            "{PUBLIC_NOTICE}\n\n## What happened\n\n\n## What you expected\n\n\n\
             ## Steps to reproduce\n\n1. \n\n---\nAtelier {version}, {system}\n"
        ),
        FeedbackKind::Idea => {
            format!("{PUBLIC_NOTICE}\n\n## What you would like\n\n\n## Why\n\n")
        }
    };
    let label = match kind {
        FeedbackKind::Bug => "bug",
        FeedbackKind::Idea => "enhancement",
    };
    format!("{NEW_ISSUE_ADDRESS}?labels={label}&body={}", encoded(&body))
}

/// `text` as a value in a web address: every byte but letters, digits and
/// `-_.~` written as `%XX` (RFC 3986).
fn encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// The system, as a bug report names it.
fn system_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Linux"
    }
}

impl Editor {
    /// Opens the browser on a new issue of `kind`.
    pub(super) fn open_feedback(&mut self, kind: FeedbackKind, cx: &mut Context<Self>) {
        self.close_feedback_menu(cx);
        cx.open_url(&issue_address(kind, APP_VERSION, system_name()));
    }

    /// The sidebar's button opens or closes the menu.
    fn toggle_feedback_menu(&mut self, cx: &mut Context<Self>) {
        self.feedback_menu_open = !self.feedback_menu_open;
        cx.notify();
    }

    /// Escape or a click outside closes the menu. Returns `false` when it
    /// wasn't open.
    pub(super) fn close_feedback_menu(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.feedback_menu_open {
            return false;
        }
        self.feedback_menu_open = false;
        cx.notify();
        true
    }

    /// The feedback button at the bottom of the sidebar, with its menu next
    /// to it when open.
    pub(super) fn render_feedback_entry(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("feedback-entry")
            .relative()
            .w(px(18.))
            .justify_center()
            .debug_selector(|| "feedback-entry".to_string())
            .flex()
            .items_center()
            .h(px(18.))
            .rounded(px(4.))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .when(self.feedback_menu_open, |entry| {
                entry.bg(theme::palette(cx).selected_row)
            })
            .when(!self.feedback_menu_open, |entry| {
                entry.tooltip(tooltip::plain("Feedback"))
            })
            .child(sidebar_icon(
                "icons/message-square-text.svg",
                18.,
                theme::palette(cx).icon,
            ))
            // On the press, before the menu hears it as a press outside it:
            // the menu would close, and this same click open it again.
            .capture_any_mouse_down(cx.listener(|editor, event: &MouseDownEvent, window, cx| {
                if event.button != MouseButton::Left {
                    return;
                }
                cx.stop_propagation();
                window.focus(&editor.focus_handle, cx);
                editor.toggle_feedback_menu(cx);
            }))
            .when(self.feedback_menu_open, |entry| {
                // Held by its bottom left corner, above the button: the
                // menu's height doesn't have to be known.
                entry.child(
                    div()
                        .absolute()
                        .bottom(px(18. + FEEDBACK_MENU_GAP))
                        .left_0()
                        .child(deferred(self.render_feedback_menu(cx)).with_priority(1)),
                )
            })
    }

    /// The two buttons of the menu, above the sidebar's button.
    fn render_feedback_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let report = self.with_menu_hover(
            menu::button(
                "feedback-bug",
                "icons/triangle-alert.svg",
                "Report a bug",
                Shortcut::None,
                cx,
            )
            .debug_selector(|| "feedback-bug".to_string())
            .on_click(cx.listener(|editor, _, _, cx| {
                cx.stop_propagation();
                editor.open_feedback(FeedbackKind::Bug, cx);
            })),
            ("feedback-menu", 0),
            cx,
        );
        let suggest = self.with_menu_hover(
            menu::button(
                "feedback-idea",
                "icons/lightbulb.svg",
                "Suggest an idea",
                Shortcut::None,
                cx,
            )
            .debug_selector(|| "feedback-idea".to_string())
            .on_click(cx.listener(|editor, _, _, cx| {
                cx.stop_propagation();
                editor.open_feedback(FeedbackKind::Idea, cx);
            })),
            ("feedback-menu", 1),
            cx,
        );
        let panel = menu::panel("feedback-menu", cx)
            .debug_selector(|| "feedback-menu".to_string())
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                editor.close_feedback_menu(cx);
            }))
            .child(self.popover_layers(cx))
            .child(menu::group().child(report).child(suggest));
        menu::fade_in("feedback-menu-fade", panel)
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{BlockKind, Caret};
    use gpui::TestAppContext;

    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor};

    #[test]
    fn a_text_is_encoded_for_a_web_address() {
        assert_eq!(encoded("a b&c=#\né"), "a%20b%26c%3D%23%0A%C3%A9");
        assert_eq!(encoded("A-z_0.9~"), "A-z_0.9~");
    }

    #[test]
    fn a_bug_report_names_the_version_and_the_system() {
        let address = issue_address(FeedbackKind::Bug, "1.2.3", "macOS");
        assert!(address.starts_with(NEW_ISSUE_ADDRESS));
        assert!(address.contains("labels=bug"));
        assert!(address.ends_with(&encoded("Atelier 1.2.3, macOS\n")));
    }

    #[test]
    fn an_idea_says_nothing_about_the_computer() {
        let address = issue_address(FeedbackKind::Idea, "1.2.3", "macOS");
        assert!(address.contains("labels=enhancement"));
        assert!(!address.contains("1.2.3"));
        assert!(!address.contains("macOS"));
    }

    #[gpui::test]
    fn the_button_opens_the_menu_and_a_choice_opens_the_issue(cx: &mut TestAppContext) {
        let (_editor, cx) = open_editor(cx, &[(BlockKind::Paragraph, "Page", 0)], Caret::new(0, 0));
        click("feedback-entry", cx);
        assert!(is_drawn("feedback-idea", cx));

        click("feedback-idea", cx);
        assert!(!is_drawn("feedback-idea", cx));
        let opened = cx.opened_url().expect("an address is opened");
        assert!(opened.contains("labels=enhancement"));
    }

    #[gpui::test]
    fn the_menu_sits_just_above_its_button_without_empty_space(cx: &mut TestAppContext) {
        let (_editor, cx) = open_editor(cx, &[(BlockKind::Paragraph, "Page", 0)], Caret::new(0, 0));
        click("feedback-entry", cx);
        cx.run_until_parked();
        let button = cx.debug_bounds("feedback-entry").expect("drawn");
        let menu = cx.debug_bounds("feedback-menu").expect("drawn");
        let last_line = cx.debug_bounds("feedback-idea").expect("drawn");

        assert_eq!(menu.left(), button.left());
        assert_eq!(button.top() - menu.bottom(), px(FEEDBACK_MENU_GAP));
        assert_eq!(
            menu.bottom() - last_line.bottom(),
            px(theme::MENU_PADDING_Y)
        );
    }

    #[gpui::test]
    fn a_second_click_on_the_button_closes_the_menu(cx: &mut TestAppContext) {
        let (_editor, cx) = open_editor(cx, &[(BlockKind::Paragraph, "Page", 0)], Caret::new(0, 0));
        click("feedback-entry", cx);
        click("feedback-entry", cx);
        assert!(!is_drawn("feedback-bug", cx));
    }
}
