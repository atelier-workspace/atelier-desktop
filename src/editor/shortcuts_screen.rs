//! The list of keyboard shortcuts (ADR 0033): a window over the editor
//! with every command of the registry that has a shortcut on this system,
//! by group, as the user types them on their keyboard.
//!
//! It opens from the Settings panel ("Keyboard shortcuts") or from the
//! Cmd+K palette's commands, and closes with Escape, "Done" or a click
//! outside. It only shows the shortcuts for now: changing them comes
//! later, from the same list.

use gpui::{AnyElement, Context, CursorStyle, FontWeight, SharedString, div, prelude::*, px};

use super::Editor;
use super::text_field::TextField;
use crate::commands::{self, COMMANDS, CommandGroup, words_match};
use crate::theme;

/// A section of the list: a group of commands, or one of the shortcuts
/// that aren't commands (typed text, the pointer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ShortcutSection {
    /// The commands of a group, with their keys.
    Group(CommandGroup),
    /// What is typed in the page to make blocks and styles.
    Typing,
    /// The mouse and the trackpad.
    Pointer,
}

impl ShortcutSection {
    /// The heading of the section.
    fn name(self) -> &'static str {
        match self {
            ShortcutSection::Group(group) => group.name(),
            ShortcutSection::Typing => "Typing shortcuts",
            ShortcutSection::Pointer => "Mouse and trackpad",
        }
    }

    /// A line under the heading, when the section needs one.
    fn hint(self) -> Option<&'static str> {
        match self {
            ShortcutSection::Typing => {
                Some("Type them at the start of a line, then Space (or around the text)")
            }
            ShortcutSection::Group(_) | ShortcutSection::Pointer => None,
        }
    }
}

/// What is typed to make blocks, styles and menus: name, what to type.
/// These are not commands, so the registry doesn't know them.
const TYPING_SHORTCUTS: &[(&str, &[&str])] = &[
    ("Heading 1", &["#"]),
    ("Heading 2", &["##"]),
    ("Heading 3", &["###"]),
    ("Heading 4", &["####"]),
    ("Bulleted list", &["-", "*"]),
    ("Numbered list", &["1."]),
    ("To-do", &["[]"]),
    ("Quote", &["\""]),
    ("Toggle list", &[">"]),
    ("Callout", &["|"]),
    ("Divider", &["---"]),
    ("Code block", &["```"]),
    ("Block menu", &["/"]),
    ("Mention a page or add a date", &["@"]),
    ("Bold", &["**text**"]),
    ("Italic", &["*text*", "_text_"]),
    ("Strikethrough", &["~~text~~"]),
    ("Inline code", &["`text`"]),
    ("Inline equation", &["$$x^2$$"]),
];

/// The mouse and the trackpad: name, gesture.
const POINTER_SHORTCUTS: &[(&str, &[&str])] = &[
    (
        "Go back",
        &["Swipe right with two fingers", "Mouse back button"],
    ),
    (
        "Go forward",
        &["Swipe left with two fingers", "Mouse forward button"],
    ),
    (
        "Move around a whiteboard",
        &[
            "Scroll with two fingers",
            "Space + drag",
            "Drag with the middle button",
        ],
    ),
    (
        "Zoom a whiteboard",
        &["Pinch", "Mouse wheel", "Cmd or Ctrl + scroll"],
    ),
    ("Move a whiteboard sideways", &["Shift + mouse wheel"]),
    (
        "Move a whiteboard up and down",
        &["Option or Alt + mouse wheel"],
    ),
];

/// The list of shortcuts, while open.
pub(super) struct ShortcutsList {
    /// What is typed in "Search shortcuts".
    pub(super) search_field: TextField,
}

/// One line of the list: a command's name and its shortcuts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ShortcutLine {
    pub(super) name: &'static str,
    /// Its shortcuts as typed, the main one first (Cmd+S and Cmd+\ both
    /// show or hide the sidebar).
    pub(super) keys: Vec<SharedString>,
}

/// The sections of the list, in order, without the commands that have no
/// shortcut on this system, nor the empty groups. Only the lines matching
/// `query` stay (every typed word starts a word of the command's name or
/// of its group's name).
pub(super) fn shortcut_sections(
    query: &str,
    cx: &gpui::App,
) -> Vec<(ShortcutSection, Vec<ShortcutLine>)> {
    let commands = CommandGroup::ALL.into_iter().map(|group| {
        let lines: Vec<ShortcutLine> = COMMANDS
            .iter()
            .filter(|command| command.group == group)
            .filter(|command| words_match(&format!("{} {}", command.name, group.name()), query))
            .filter_map(|command| {
                let keys = commands::shortcut_labels((command.action)().as_ref(), cx);
                (!keys.is_empty()).then_some(ShortcutLine {
                    name: command.name,
                    keys,
                })
            })
            .collect();
        (ShortcutSection::Group(group), lines)
    });
    let fixed = |section: ShortcutSection,
                 shortcuts: &'static [(&'static str, &'static [&'static str])]| {
        let lines: Vec<ShortcutLine> = shortcuts
            .iter()
            .filter(|(name, _)| words_match(&format!("{name} {}", section.name()), query))
            .map(|(name, keys)| ShortcutLine {
                name,
                keys: keys.iter().map(|key| SharedString::from(*key)).collect(),
            })
            .collect();
        (section, lines)
    };
    commands
        .chain([
            fixed(ShortcutSection::Typing, TYPING_SHORTCUTS),
            fixed(ShortcutSection::Pointer, POINTER_SHORTCUTS),
        ])
        .filter(|(_, lines)| !lines.is_empty())
        .collect()
}

impl Editor {
    /// Opens the list of shortcuts, closing the Settings panel.
    pub(super) fn open_shortcuts_list(&mut self, cx: &mut Context<Self>) {
        self.close_settings(cx);
        self.shortcuts_list = Some(ShortcutsList {
            search_field: TextField::new(""),
        });
        cx.notify();
    }

    /// Whether a screen covers the page: the list of shortcuts, the
    /// history window or the export window (later the Settings page too). The page then takes no
    /// typing and no shortcut; Escape closes the screen.
    pub(super) fn screen_covers_the_page(&self) -> bool {
        self.shortcuts_list.is_some()
            || self.export_dialog.is_some()
            // While a version is being named, its field takes the keys
            // like any field (Backspace, Enter, Escape).
            || (self.page_history.is_some() && self.page_history_name_field().is_none())
    }

    /// Escape on a screen covering the page: closes it.
    pub(super) fn close_covering_screen(&mut self, cx: &mut Context<Self>) {
        if !self.close_shortcuts_list(cx) && !self.close_page_history(cx) {
            self.close_export_dialog(cx);
        }
    }

    /// Closes the list. Returns `false` when it wasn't open.
    pub(super) fn close_shortcuts_list(&mut self, cx: &mut Context<Self>) -> bool {
        if self.shortcuts_list.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    // --- Drawing ------------------------------------------------------------

    /// The list, over everything, when open.
    pub(super) fn render_shortcuts_list(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shortcuts_list = self.shortcuts_list.as_ref()?;
        let layout_name = commands::layout_name(cx);
        let sections = shortcut_sections(shortcuts_list.search_field.text(), cx);
        let search_field = div()
            .flex_none()
            .mt(px(10.))
            .child(shortcuts_list.search_field.render(
                super::menu::search_box(cx).debug_selector(|| "shortcuts-search".to_string()),
                "Search shortcuts",
                cx,
            ));
        let nothing_found = sections.is_empty();
        let section = |(section, lines): (ShortcutSection, Vec<ShortcutLine>)| {
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .pt(px(theme::SHORTCUTS_SECTION_GAP))
                        .pb(px(4.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::palette(cx).text_muted)
                        .child(section.name()),
                )
                .children(section.hint().map(|hint| {
                    div()
                        .pb(px(4.))
                        .text_size(px(12.))
                        .text_color(theme::palette(cx).text_muted)
                        .child(hint)
                }))
                .children(lines.into_iter().map(|line| {
                    div()
                        .h(px(theme::SHORTCUTS_LINE_HEIGHT))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .border_b_1()
                        .border_color(theme::palette(cx).stroke)
                        .child(line.name)
                        .child(
                            div()
                                .text_color(theme::palette(cx).text_muted)
                                .child(line.keys.join("  or  ")),
                        )
                }))
        };
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme::palette(cx).backdrop)
                .child(
                    div()
                        .id("shortcuts-list")
                        .debug_selector(|| "shortcuts-list".to_string())
                        .occlude()
                        .w(px(theme::SHORTCUTS_LIST_WIDTH))
                        .max_h(px(theme::SHORTCUTS_LIST_MAX_HEIGHT))
                        .p(px(20.))
                        .flex()
                        .flex_col()
                        .bg(theme::palette(cx).surface)
                        .rounded(px(10.))
                        .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
                        .text_size(px(14.))
                        .text_color(theme::palette(cx).text)
                        .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                            editor.close_shortcuts_list(cx);
                        }))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(16.))
                                .child("Keyboard shortcuts"),
                        )
                        .when(!layout_name.is_empty(), |list| {
                            list.child(
                                div()
                                    .debug_selector(|| "shortcuts-layout".to_string())
                                    .text_size(px(12.))
                                    .text_color(theme::palette(cx).text_muted)
                                    .child(format!("For your keyboard: {layout_name}")),
                            )
                        })
                        .child(search_field)
                        .when(nothing_found, |list| {
                            list.child(
                                div()
                                    .debug_selector(|| "shortcuts-no-results".to_string())
                                    .pt(px(12.))
                                    .text_color(theme::palette(cx).text_muted)
                                    .child("No results"),
                            )
                        })
                        .child(
                            div()
                                .id("shortcuts-list-sections")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .children(sections.into_iter().map(section)),
                        )
                        .child(
                            div().pt(px(12.)).flex().justify_end().child(
                                div()
                                    .id("shortcuts-list-done")
                                    .debug_selector(|| "shortcuts-list-done".to_string())
                                    .px(px(12.))
                                    .py(px(6.))
                                    .rounded(px(6.))
                                    .cursor(CursorStyle::PointingHand)
                                    .bg(theme::palette(cx).hover)
                                    .child("Done")
                                    .on_click(cx.listener(|editor, _, _, cx| {
                                        editor.close_shortcuts_list(cx);
                                    })),
                            ),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{BlockKind, Caret};
    use gpui::TestAppContext;

    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor};

    const PAGE: &[(BlockKind, &str, usize)] = &[
        (BlockKind::Title, "T", 0),
        (BlockKind::Paragraph, "text", 0),
    ];

    #[gpui::test]
    fn the_palette_opens_the_list_and_escape_closes_it(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("cmd");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("keyboard");
        cx.simulate_keystrokes("enter");
        assert!(is_drawn("shortcuts-list", cx));
        cx.simulate_keystrokes("escape");
        assert!(!is_drawn("shortcuts-list", cx));
        editor.read_with(cx, |editor, _| assert!(editor.shortcuts_list.is_none()));
    }

    #[gpui::test]
    fn settings_opens_the_list(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("secondary-,");
        click("settings-shortcuts", cx);
        assert!(is_drawn("shortcuts-list", cx));
        editor.read_with(cx, |editor, _| assert!(editor.settings_panel.is_none()));
    }

    #[gpui::test]
    fn the_page_takes_no_typing_and_no_shortcut_under_the_list(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 4));
        editor.update(cx, |editor, cx| editor.open_shortcuts_list(cx));
        cx.run_until_parked();
        cx.simulate_input("abc");
        cx.simulate_keystrokes("backspace enter secondary-alt-1 secondary-v tab");
        editor.read_with(cx, |editor, _| {
            let blocks = &editor.page().blocks;
            assert_eq!(blocks.len(), 2);
            assert_eq!(blocks[1].text, "text");
            assert_eq!(blocks[1].kind, BlockKind::Paragraph);
            assert_eq!(blocks[1].depth, 0);
            assert!(editor.shortcuts_list.is_some(), "still open");
        });
        cx.simulate_keystrokes("escape");
        assert!(!is_drawn("shortcuts-list", cx));
        cx.simulate_input("!");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[1].text, "text!", "typing works again");
        });
    }

    #[gpui::test]
    fn the_search_can_be_edited_and_emptied(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        editor.update(cx, |editor, cx| editor.open_shortcuts_list(cx));
        cx.run_until_parked();
        cx.simulate_input("abc");
        cx.simulate_keystrokes("backspace");
        editor.read_with(cx, |editor, _| {
            let query = editor.shortcuts_list.as_ref().unwrap().search_field.text();
            assert_eq!(query, "ab");
        });
        cx.simulate_keystrokes("backspace backspace backspace");
        editor.read_with(cx, |editor, _| {
            let query = editor.shortcuts_list.as_ref().unwrap().search_field.text();
            assert_eq!(query, "");
        });
    }

    #[gpui::test]
    fn done_closes_the_list(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        editor.update(cx, |editor, cx| editor.open_shortcuts_list(cx));
        click("shortcuts-list-done", cx);
        assert!(!is_drawn("shortcuts-list", cx));
    }

    #[gpui::test]
    fn the_list_shows_the_shortcuts_typed_on_the_keyboard(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let layout = commands::french_azerty(cx.platform_info().os);
            commands::bind_keys_for(&layout, cx);
            let sections = shortcut_sections("", cx);
            let blocks = &sections
                .iter()
                .find(|(section, _)| *section == ShortcutSection::Group(CommandGroup::Blocks))
                .unwrap()
                .1;
            let menu = blocks
                .iter()
                .find(|line| line.name == "Open the block menu")
                .unwrap();
            let expected = if cx.platform_info().os == gpui::OperatingSystem::Mac {
                "⌘:"
            } else {
                "Ctrl+:"
            };
            assert_eq!(menu.keys, [expected]);
            let app = &sections
                .iter()
                .find(|(section, _)| *section == ShortcutSection::Group(CommandGroup::App))
                .unwrap()
                .1;
            let sidebar = app
                .iter()
                .find(|line| line.name == "Show or hide the sidebar")
                .unwrap();
            assert_eq!(sidebar.keys.len(), 2, "both of its shortcuts");
            assert!(
                app.iter().all(|line| line.name != "Keyboard shortcuts"),
                "a command without a shortcut isn't listed"
            );
        });
    }

    #[gpui::test]
    fn the_search_bar_has_the_height_of_the_menus_search_bars(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        editor.update(cx, |editor, cx| editor.open_shortcuts_list(cx));
        cx.run_until_parked();
        let search = cx.debug_bounds("shortcuts-search").expect("drawn");
        assert_eq!(search.size.height, px(theme::MENU_SEARCH_HEIGHT));
    }

    #[gpui::test]
    fn typing_in_the_search_keeps_the_matching_shortcuts(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        editor.update(cx, |editor, cx| editor.open_shortcuts_list(cx));
        cx.run_until_parked();
        cx.simulate_input("sidebar");
        editor.read_with(cx, |editor, _| {
            let query = editor.shortcuts_list.as_ref().unwrap().search_field.text();
            assert_eq!(query, "sidebar");
        });
        cx.update(|_, cx| {
            let sections = shortcut_sections("sidebar", cx);
            assert_eq!(sections.len(), 1, "one group");
            assert_eq!(sections[0].1.len(), 1, "one line");
            assert_eq!(sections[0].1[0].name, "Show or hide the sidebar");
            let by_group = shortcut_sections("navigation back", cx);
            assert_eq!(by_group[0].1[0].name, "Go back");
        });
        assert!(!is_drawn("shortcuts-no-results", cx));
        cx.simulate_input("zzz");
        assert!(is_drawn("shortcuts-no-results", cx));
        assert_eq!(
            editor.read_with(cx, |editor, _| editor.page().blocks[1].text.clone()),
            "text",
            "the page took nothing"
        );
    }

    #[test]
    fn the_typing_shortcuts_list_every_markdown_shortcut_of_the_core() {
        use atelier_core::BlockKind;
        let listed = |typed: &str| {
            TYPING_SHORTCUTS
                .iter()
                .any(|(_, shortcuts)| shortcuts.contains(&typed))
        };
        for kind in [
            BlockKind::Heading1,
            BlockKind::Heading2,
            BlockKind::Heading3,
            BlockKind::Heading4,
            BlockKind::Bulleted,
            BlockKind::Numbered,
            BlockKind::Todo { checked: false },
            BlockKind::Quote,
            BlockKind::Divider,
            BlockKind::Toggle { open: true },
            BlockKind::Callout,
            BlockKind::Code,
        ] {
            let typed = kind.markdown_shortcut().unwrap();
            assert!(listed(typed), "{typed} is not in the typing shortcuts");
        }
    }

    #[gpui::test]
    fn the_list_has_typing_and_pointer_sections_and_splits_writing(cx: &mut TestAppContext) {
        let (_editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.update(|_, cx| {
            let sections = shortcut_sections("", cx);
            let names: Vec<&str> = sections.iter().map(|(section, _)| section.name()).collect();
            for expected in [
                "Moving",
                "Selecting",
                "Deleting",
                "Typing shortcuts",
                "Mouse and trackpad",
            ] {
                assert!(names.contains(&expected), "{expected} in {names:?}");
            }
            let typing = shortcut_sections("heading", cx);
            assert!(
                typing
                    .iter()
                    .any(|(section, lines)| *section == ShortcutSection::Typing
                        && lines.len() == 4)
            );
            assert!(
                shortcut_sections("swipe", cx).is_empty(),
                "only names and groups are searched"
            );
            let trackpad = shortcut_sections("trackpad", cx);
            assert_eq!(trackpad.len(), 1);
        });
    }
}
