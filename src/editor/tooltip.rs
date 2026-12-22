//! Hover tooltips: a small dark label under a button, with what the
//! button does and, for a command of the registry, its shortcut as the
//! user types it ("Go back  ⌘^" on a French AZERTY Mac).
//!
//! GPUI shows the tooltip after the mouse rests on the element for a
//! moment, and hides it when the mouse leaves.

use gpui::{Action, AnyView, App, IntoElement, Render, SharedString, Window, div, prelude::*, px};

use crate::{commands, theme};

/// What a tooltip shows.
struct Tooltip {
    /// What the button does.
    name: SharedString,
    /// Its shortcut, when it has one.
    shortcut: Option<SharedString>,
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .debug_selector(|| "tooltip".to_string())
            .flex()
            .items_center()
            .gap(px(theme::TOOLTIP_SHORTCUT_GAP))
            .px(px(theme::TOOLTIP_PADDING_X))
            .py(px(theme::TOOLTIP_PADDING_Y))
            .rounded(px(theme::TOOLTIP_RADIUS))
            .bg(theme::palette(cx).tooltip_background)
            .text_size(px(theme::TOOLTIP_TEXT_SIZE))
            .text_color(theme::palette(cx).tooltip_text)
            .child(self.name.clone())
            .children(self.shortcut.clone().map(|shortcut| {
                div()
                    .text_color(theme::palette(cx).tooltip_shortcut())
                    .child(shortcut)
            }))
    }
}

/// The text of the tooltip of `action`: the command's name, and its
/// shortcut on the user's keyboard. `None` for an action the registry
/// doesn't have.
pub(super) fn command_tooltip_text(
    action: &dyn Action,
    cx: &App,
) -> Option<(SharedString, Option<SharedString>)> {
    let command = commands::command_for(action)?;
    Some((command.name.into(), commands::shortcut_label(action, cx)))
}

/// A tooltip builder for a button that runs `action`: give it to
/// `.tooltip(…)`.
pub(super) fn for_command(
    action: Box<dyn Action>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_, cx| {
        let (name, shortcut) = command_tooltip_text(action.as_ref(), cx)
            .unwrap_or_else(|| (action.name().into(), None));
        cx.new(|_| Tooltip { name, shortcut }).into()
    }
}

/// A tooltip builder for a text only known at run time (a cropped line
/// read in full).
pub(super) fn text(text: String) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_, cx| {
        cx.new(|_| Tooltip {
            name: text.clone().into(),
            shortcut: None,
        })
        .into()
    }
}

/// A tooltip builder for a button that says more, or less, than the command
/// it runs: `name`, and the shortcut of `action` when it has one.
pub(super) fn with_shortcut(
    name: &'static str,
    action: Option<Box<dyn Action>>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_, cx| {
        let shortcut = action
            .as_ref()
            .and_then(|action| commands::shortcut_label(action.as_ref(), cx));
        cx.new(|_| Tooltip {
            name: name.into(),
            shortcut,
        })
        .into()
    }
}

/// A tooltip builder for a button without a shortcut: only its name.
pub(super) fn plain(name: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_, cx| {
        cx.new(|_| Tooltip {
            name: name.into(),
            shortcut: None,
        })
        .into()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use atelier_core::{BlockKind, Caret};
    use gpui::{Modifiers, TestAppContext};

    use super::*;
    use crate::editor::test_support::{is_drawn, open_editor};
    use crate::editor::{GoBack, ToggleSidebar};

    #[gpui::test]
    fn resting_on_the_sidebar_button_shows_its_tooltip(cx: &mut TestAppContext) {
        let (_, cx) = open_editor(cx, &[(BlockKind::Title, "T", 0)], Caret::new(0, 0));
        let button = cx
            .debug_bounds("sidebar-toggle")
            .expect("the sidebar's button is drawn");
        assert!(!is_drawn("tooltip", cx));
        cx.simulate_mouse_move(button.center(), None, Modifiers::none());
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert!(is_drawn("tooltip", cx));
    }

    #[gpui::test]
    fn a_command_tooltip_shows_its_name_and_the_typed_shortcut(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let layout = commands::french_azerty(cx.platform_info().os);
            commands::bind_keys_for(&layout, cx);
            let (name, shortcut) = command_tooltip_text(&GoBack, cx).unwrap();
            assert_eq!(name.as_ref(), "Go back");
            let expected = if cx.platform_info().os == gpui::OperatingSystem::Mac {
                "⌘^"
            } else {
                "Ctrl+^"
            };
            assert_eq!(shortcut.as_deref(), Some(expected));
            let (name, _) = command_tooltip_text(&ToggleSidebar, cx).unwrap();
            assert_eq!(name.as_ref(), "Show or hide the sidebar");
        });
    }
}
