//! The text menu (Figma "Text Edit Menu"): when some text of a block is
//! selected, a small menu floats above it.
//!
//! - At the top, the block's type: a click lists the types to turn the
//!   whole block into.
//! - Under it, a grid of buttons acting on the selected text only: color
//!   (faded until colors exist), bold, italic, underline, clear formatting,
//!   link, strikethrough, inline code, equation, and "···", which offers
//!   "Date" (the selected text becomes a date).
//!
//! The menu shows once the mouse is released (or after Shift+arrows) and
//! goes as soon as the selection does: typing, a click elsewhere, Escape.
//! A button lit up means all of the selected text has its style. The
//! actions are the same as the keyboard shortcuts', so they share their
//! rules (`toggle_text_style`, `open_link_editor`, `toggle_equation`).

use std::{cell::RefCell, ops::Range, rc::Rc};

use atelier_core::{EditKind, TextStyle};
use gpui::{
    AnyElement, Context, CursorStyle, FontWeight, MouseButton, Pixels, Point, Window, anchored,
    canvas, deferred, div, point, prelude::*, px, svg,
};

use super::Editor;
use super::block_menu::{kind_icon, turn_into_kinds};
use super::menu::{self, Shortcut};
use crate::theme;

/// Where the selected text was drawn in the last frame. The text's layout
/// only exists once the page is drawn, after the menu is built: the menu
/// measures the selection while drawing, and shows (or moves) at the next
/// frame. It so follows the text when the page scrolls.
pub(super) type TextMenuPlace = Rc<RefCell<Option<SelectionPlace>>>;

/// Where some selected text was drawn, in the window.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SelectionPlace {
    /// The selection measured, as a block and a range.
    selection: (usize, Range<usize>),
    /// The top-left corner of its first character.
    start: Point<Pixels>,
    /// The bottom of its last line.
    bottom: Pixels,
}

/// A small menu opened from the text menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TextMenuPopup {
    kind: TextMenuPopupKind,
    /// The selection it was opened on, as a block and a range: it only shows
    /// while that same text is selected.
    selection: (usize, Range<usize>),
}

/// The small menus of the text menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextMenuPopupKind {
    /// The block types, from the button at the top.
    TurnInto,
    /// What "···" offers: "Date".
    More,
}

/// One button of the text menu's grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextTool {
    /// Not available yet: colors come later.
    Color,
    Bold,
    Italic,
    Underline,
    ClearFormatting,
    Link,
    Strikethrough,
    Code,
    Equation,
    /// "···": opens a small menu with "Date".
    More,
}

impl TextTool {
    /// The grid, row by row, as in the Figma file.
    const GRID: [TextTool; 10] = [
        TextTool::Color,
        TextTool::Bold,
        TextTool::Italic,
        TextTool::Underline,
        TextTool::ClearFormatting,
        TextTool::Link,
        TextTool::Strikethrough,
        TextTool::Code,
        TextTool::Equation,
        TextTool::More,
    ];

    fn icon(self) -> &'static str {
        match self {
            TextTool::Color => "icons/baseline.svg",
            TextTool::Bold => "icons/bold.svg",
            TextTool::Italic => "icons/italic.svg",
            TextTool::Underline => "icons/underline.svg",
            TextTool::ClearFormatting => "icons/remove-formatting.svg",
            TextTool::Link => "icons/link.svg",
            TextTool::Strikethrough => "icons/strikethrough.svg",
            TextTool::Code => "icons/code.svg",
            TextTool::Equation => "icons/radical.svg",
            TextTool::More => "icons/ellipsis.svg",
        }
    }

    /// The style it puts on or takes off, for the style buttons.
    fn style(self) -> Option<TextStyle> {
        match self {
            TextTool::Bold => Some(TextStyle::Bold),
            TextTool::Italic => Some(TextStyle::Italic),
            TextTool::Underline => Some(TextStyle::Underline),
            TextTool::Strikethrough => Some(TextStyle::Strikethrough),
            TextTool::Code => Some(TextStyle::Code),
            _ => None,
        }
    }

    /// The name tests and the UI inspector find the button by.
    fn selector(self) -> &'static str {
        match self {
            TextTool::Color => "text-menu-color",
            TextTool::Bold => "text-menu-bold",
            TextTool::Italic => "text-menu-italic",
            TextTool::Underline => "text-menu-underline",
            TextTool::ClearFormatting => "text-menu-clear-formatting",
            TextTool::Link => "text-menu-link",
            TextTool::Strikethrough => "text-menu-strikethrough",
            TextTool::Code => "text-menu-code",
            TextTool::Equation => "text-menu-equation",
            TextTool::More => "text-menu-more",
        }
    }
}

/// Where the text menu's top-left corner goes, in the window: above the
/// selected text (`selection_start` is the top-left of its first
/// character), a padding left of it so its content lines up with the text.
/// With no room above, it goes under the text (`selection_bottom`). It
/// never passes the window's left and right edges.
fn text_menu_origin(
    selection_start: Point<Pixels>,
    selection_bottom: Pixels,
    window_width: Pixels,
) -> Point<Pixels> {
    let margin = px(theme::MENU_WINDOW_MARGIN);
    let above = selection_start.y - px(theme::TEXT_MENU_OFFSET + theme::TEXT_MENU_HEIGHT);
    let top = if above >= margin {
        above
    } else {
        selection_bottom + px(theme::TEXT_MENU_OFFSET)
    };
    let rightmost = (window_width - px(theme::TEXT_MENU_WIDTH) - margin).max(margin);
    let left = (selection_start.x - px(theme::TEXT_MENU_PADDING)).clamp(margin, rightmost);
    point(left, top)
}

impl Editor {
    /// The selected text the menu acts on, as a block and a range: some text
    /// of one block that can have styles, while nothing else is going on (a
    /// drag still selecting, selected blocks, another menu or field).
    pub(super) fn text_menu_target(&self) -> Option<(usize, Range<usize>)> {
        let selected_range = self.selected_range();
        let something_else_is_open = self.pane.is_selecting
            || self.pane.block_selection.is_some()
            || self.has_focused_field()
            || self.slash_menu.is_some()
            || self.mention_menu.is_some()
            || self.page_menu.is_some()
            || self.confirmation.is_some();
        if selected_range.is_empty() || something_else_is_open {
            return None;
        }
        let block_index = self.pane.caret.block;
        self.page().blocks[block_index]
            .kind
            .holds_styles()
            .then_some((block_index, selected_range))
    }

    /// The small menu open on the current selection, if any.
    fn open_text_menu_popup(&self) -> Option<TextMenuPopupKind> {
        let popup = self.text_menu_popup.as_ref()?;
        (Some(popup.selection.clone()) == self.text_menu_target()).then_some(popup.kind)
    }

    /// Opens a small menu of the text menu, or closes it when it is open.
    fn toggle_text_menu_popup(
        &mut self,
        kind: TextMenuPopupKind,
        was_open: bool,
        cx: &mut Context<Self>,
    ) {
        self.text_menu_popup = match (was_open, self.text_menu_target()) {
            (false, Some(selection)) => Some(TextMenuPopup { kind, selection }),
            _ => None,
        };
        cx.notify();
    }

    /// Closes the small menu of the text menu (Escape, a click outside).
    /// Returns `false` when none was open.
    pub(super) fn close_text_menu_popup(&mut self, cx: &mut Context<Self>) -> bool {
        if self.text_menu_popup.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// A click on a button of the grid.
    fn run_text_tool(&mut self, tool: TextTool, was_open: bool, cx: &mut Context<Self>) {
        let Some((block_index, selected_range)) = self.text_menu_target() else {
            return;
        };
        if let Some(style) = tool.style() {
            return self.toggle_text_style(style, cx);
        }
        match tool {
            TextTool::ClearFormatting => {
                self.start_undo_step(EditKind::Other);
                self.edit_page(|page| page.clear_styles_in(block_index, selected_range));
                cx.notify();
            }
            TextTool::Link => {
                self.open_link_editor(cx);
            }
            TextTool::Equation => self.toggle_equation(cx),
            TextTool::More => self.toggle_text_menu_popup(TextMenuPopupKind::More, was_open, cx),
            _ => {}
        }
    }

    /// "Date" in the "···" menu: the selected text will become a date.
    fn put_date_over_selection(&mut self, cx: &mut Context<Self>) {
        let Some((block_index, selected_range)) = self.text_menu_target() else {
            return;
        };
        self.close_text_menu_popup(cx);
        self.open_new_date_editor(block_index, selected_range, cx);
    }

    // --- Drawing ------------------------------------------------------------

    /// The text menu over the selected text, and its small menu, when some
    /// text is selected.
    pub(super) fn render_text_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // Every button formats the text: none applies to a read-only
        // workspace.
        if self.is_read_only() {
            return None;
        }
        let (block_index, selected_range) = self.text_menu_target()?;
        let selection = (block_index, selected_range.clone());
        let measure = self.measure_selection(selection.clone());
        let last_place = self.text_menu_place.borrow().clone();
        let Some(place) = last_place.filter(|place| place.selection == selection) else {
            // Not measured yet: only the measure is drawn this frame.
            return Some(measure);
        };
        let window_size = window.viewport_size();
        let origin = text_menu_origin(place.start, place.bottom, window_size.width);
        let open_popup = self.open_text_menu_popup();
        let kind = self.page().blocks[block_index].kind;

        let turn_into_is_open = open_popup == Some(TextMenuPopupKind::TurnInto);
        let turn_into_button = menu::button(
            "text-menu-turn-into",
            kind_icon(kind),
            kind.label(),
            Shortcut::None,
            cx,
        )
        .debug_selector(|| "text-menu-turn-into".to_string())
        .on_click(cx.listener(move |editor, _, window, cx| {
            window.focus(&editor.focus_handle, cx);
            editor.toggle_text_menu_popup(TextMenuPopupKind::TurnInto, turn_into_is_open, cx);
        }));
        let turn_into_button = self
            .with_menu_hover(turn_into_button, ("text-menu", 0), cx)
            .when(turn_into_is_open, |button| {
                button.bg(theme::palette(cx).hover)
            });

        let rows: Vec<AnyElement> = TextTool::GRID
            .chunks(theme::TEXT_MENU_GRID_COLUMNS)
            .map(|row| {
                div()
                    .w_full()
                    .flex()
                    .children(row.iter().map(|&tool| {
                        self.text_tool_button(tool, block_index, &selected_range, open_popup, cx)
                    }))
                    .into_any_element()
            })
            .collect();

        let panel = menu::panel("text-menu", cx)
            .debug_selector(|| "text-menu".to_string())
            .child(self.popover_layers(cx))
            .w(px(theme::TEXT_MENU_WIDTH))
            .p(px(theme::TEXT_MENU_PADDING))
            .gap(px(theme::TEXT_MENU_GAP))
            .items_start()
            .child(turn_into_button)
            .child(div().w_full().h(px(1.)).bg(theme::palette(cx).stroke))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(theme::TEXT_MENU_GRID_ROW_GAP))
                    .children(rows),
            );

        let popup = open_popup.map(|popup| self.render_text_menu_popup(popup, origin, window, cx));
        Some(
            div()
                .child(measure)
                .child(
                    deferred(
                        anchored()
                            .position(origin)
                            .child(menu::fade_in("text-menu-fade", panel)),
                    )
                    .with_priority(1),
                )
                .children(popup)
                .into_any_element(),
        )
    }

    /// An invisible element drawn after the page: it reads where the
    /// selected text was laid out, keeps it for the menu, and asks for
    /// another frame when it moved.
    fn measure_selection(&self, selection: (usize, Range<usize>)) -> AnyElement {
        let (block_index, selected_range) = selection.clone();
        let displayed_text = self.displayed_text(block_index);
        let start_offset = displayed_text.displayed_offset(selected_range.start);
        let end_offset = displayed_text.displayed_offset(selected_range.end);
        let block_layouts = self.pane.block_layouts.clone();
        let text_menu_place = self.text_menu_place.clone();
        deferred(
            canvas(
                move |_, window, _| {
                    let layout = block_layouts.borrow().get(block_index).cloned().flatten();
                    let Some(layout) = layout else {
                        return;
                    };
                    let (Some(start), Some(end)) = (
                        layout.position_for_index(start_offset),
                        layout.position_for_index(end_offset),
                    ) else {
                        return;
                    };
                    let measured = SelectionPlace {
                        selection: selection.clone(),
                        start,
                        bottom: end.y + layout.line_height(),
                    };
                    let mut last_place = text_menu_place.borrow_mut();
                    if last_place.as_ref() != Some(&measured) {
                        *last_place = Some(measured);
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .size_0(),
        )
        .into_any_element()
    }

    /// Whether all the selected text has the style of `tool`: its button
    /// is then lit up.
    fn text_tool_is_on(
        &self,
        tool: TextTool,
        block_index: usize,
        selected_range: &Range<usize>,
    ) -> bool {
        match tool {
            // A link holds an address, so it has no one style to compare:
            // on when one link covers all the selected text.
            TextTool::Link => self
                .page()
                .link_at(block_index, selected_range.start)
                .is_some_and(|(link_range, _)| {
                    link_range.start <= selected_range.start && selected_range.end <= link_range.end
                }),
            _ => tool
                .style()
                .is_some_and(|style| self.page().has_style(block_index, selected_range, &style)),
        }
    }

    /// One button of the grid. Lit up when all the selected text has its
    /// style, or while its small menu is open.
    fn text_tool_button(
        &self,
        tool: TextTool,
        block_index: usize,
        selected_range: &Range<usize>,
        open_popup: Option<TextMenuPopupKind>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let has_style = self.text_tool_is_on(tool, block_index, selected_range);
        let is_open = tool == TextTool::More && open_popup == Some(TextMenuPopupKind::More);
        let icon_color = if has_style {
            theme::palette(cx).accent
        } else {
            theme::palette(cx).text
        };
        let content = if tool == TextTool::Color {
            div()
                .size(px(theme::TEXT_MENU_COLOR_BOX_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(theme::TEXT_MENU_COLOR_BOX_RADIUS))
                .border_1()
                .border_color(theme::palette(cx).stroke)
                .text_size(px(theme::MENU_SEARCH_TEXT_SIZE))
                .font_weight(FontWeight::SEMIBOLD)
                .child("A")
                .into_any_element()
        } else {
            svg()
                .path(tool.icon())
                .size(px(theme::TEXT_MENU_GRID_ICON_SIZE))
                .text_color(icon_color)
                .into_any_element()
        };
        let cell = div()
            .flex_1()
            .h(px(theme::TEXT_MENU_GRID_ROW_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(theme::TEXT_MENU_GRID_BUTTON_RADIUS))
            .child(content);
        if tool == TextTool::Color {
            return cell
                .opacity(theme::MENU_DISABLED_OPACITY)
                .into_any_element();
        }
        let button = cell
            .id(tool.selector())
            .debug_selector(move || tool.selector().to_string())
            .cursor(CursorStyle::PointingHand)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.run_text_tool(tool, is_open, cx);
            }));
        let grid_index = TextTool::GRID
            .iter()
            .position(|&each| each == tool)
            .unwrap_or_default();
        self.with_menu_hover(button, ("text-menu-grid", grid_index), cx)
            .when(has_style || is_open, |cell| {
                cell.bg(theme::palette(cx).hover)
            })
            .into_any_element()
    }

    /// The small menu under the text menu: the block types, under the top
    /// button, or "Date", under "···". It stays inside the window.
    fn render_text_menu_popup(
        &self,
        popup: TextMenuPopupKind,
        menu_origin: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let gap = theme::SUBMENU_GAP;
        let (lines, wanted_origin): (Vec<AnyElement>, Point<Pixels>) = match popup {
            TextMenuPopupKind::TurnInto => {
                let lines = turn_into_kinds(false)
                    .into_iter()
                    .enumerate()
                    .map(|(line_index, kind)| {
                        let selector = format!("text-menu-kind-{line_index}");
                        let button = menu::button(
                            ("text-menu-kind", line_index),
                            kind_icon(kind),
                            kind.label(),
                            kind.markdown_shortcut()
                                .map_or(Shortcut::None, Shortcut::Hint),
                            cx,
                        )
                        .debug_selector(move || selector.clone())
                        .on_click(cx.listener(
                            move |editor, _, window, cx| {
                                window.focus(&editor.focus_handle, cx);
                                editor.close_text_menu_popup(cx);
                                editor.turn_into(kind, cx);
                            },
                        ));
                        self.with_menu_hover(button, ("text-menu-kind", line_index), cx)
                            .into_any_element()
                    })
                    .collect();
                let below_button = theme::TEXT_MENU_PADDING + theme::MENU_BUTTON_HEIGHT + gap;
                (
                    lines,
                    point(menu_origin.x, menu_origin.y + px(below_button)),
                )
            }
            TextMenuPopupKind::More => {
                let date = menu::button(
                    "text-menu-date",
                    "icons/calendar.svg",
                    "Date",
                    Shortcut::None,
                    cx,
                )
                .debug_selector(|| "text-menu-date".to_string())
                .on_click(cx.listener(|editor, _, window, cx| {
                    window.focus(&editor.focus_handle, cx);
                    editor.put_date_over_selection(cx);
                }));
                let date = self
                    .with_menu_hover(date, ("text-menu-date", 0), cx)
                    .into_any_element();
                let left = menu_origin.x + px(theme::TEXT_MENU_WIDTH - theme::MENU_WIDTH);
                let top = menu_origin.y + px(theme::TEXT_MENU_HEIGHT + gap);
                (vec![date], point(left, top))
            }
        };
        let height = px(2. * theme::MENU_PADDING_Y + menu::lines_height(lines.len()));
        let (top, cut_height) =
            menu::fit_in_window_height(wanted_origin.y, height, window.viewport_size().height);
        let panel = menu::panel("text-menu-popup", cx)
            .debug_selector(|| "text-menu-popup".to_string())
            .child(self.popover_layers(cx))
            .when_some(cut_height, |panel, height| {
                panel.max_h(height).overflow_y_scroll()
            })
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                editor.close_text_menu_popup(cx);
            }))
            .child(menu::group().children(lines));
        deferred(
            anchored()
                .position(point(wanted_origin.x, top))
                .snap_to_window_with_margin(px(theme::MENU_WINDOW_MARGIN))
                .child(menu::fade_in(
                    ("text-menu-popup-fade", popup as usize),
                    panel,
                )),
        )
        .with_priority(2)
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{BlockKind, Caret};
    use gpui::{TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor};

    const PAGE: &[(BlockKind, &str, usize)] = &[
        (BlockKind::Title, "T", 0),
        (BlockKind::Paragraph, "hello world", 0),
    ];

    /// A page whose paragraph "hello world" has "hello" selected.
    fn hello_selected(cx: &mut TestAppContext) -> (gpui::Entity<Editor>, &mut VisualTestContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("shift-right shift-right shift-right shift-right shift-right");
        // The menu shows at the frame after the selection is measured: the
        // app draws it at once, the test window only when asked.
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        (editor, cx)
    }

    fn hello_has(
        style: TextStyle,
        editor: &gpui::Entity<Editor>,
        cx: &mut VisualTestContext,
    ) -> bool {
        editor.read_with(cx, |editor, _| editor.page().has_style(1, &(0..5), &style))
    }

    #[gpui::test]
    fn selected_text_shows_the_menu_and_a_cursor_hides_it(cx: &mut TestAppContext) {
        let (_, cx) = hello_selected(cx);
        assert!(is_drawn("text-menu", cx));
        cx.simulate_keystrokes("right");
        assert!(!is_drawn("text-menu", cx));
    }

    #[gpui::test]
    fn the_menu_waits_for_the_end_of_a_mouse_selection(cx: &mut TestAppContext) {
        let (editor, cx) = hello_selected(cx);
        editor.update(cx, |editor, cx| {
            editor.pane.is_selecting = true;
            cx.notify();
        });
        assert!(!is_drawn("text-menu", cx));
    }

    #[gpui::test]
    fn selected_blocks_show_no_text_menu(cx: &mut TestAppContext) {
        let (editor, cx) = hello_selected(cx);
        editor.update(cx, |editor, cx| editor.select_blocks(1, 1, cx));
        assert!(!is_drawn("text-menu", cx));
    }

    #[gpui::test]
    fn bold_styles_the_selected_text_and_lights_up(cx: &mut TestAppContext) {
        let (editor, cx) = hello_selected(cx);
        click("text-menu-bold", cx);
        assert!(hello_has(TextStyle::Bold, &editor, cx));
        assert!(is_drawn("text-menu", cx), "the menu stays for more styles");
        click("text-menu-bold", cx);
        assert!(
            !hello_has(TextStyle::Bold, &editor, cx),
            "a second click takes it off"
        );
    }

    #[gpui::test]
    fn the_link_button_lights_up_on_linked_text(cx: &mut TestAppContext) {
        let (editor, cx) = hello_selected(cx);
        editor.update(cx, |editor, _| {
            assert!(!editor.text_tool_is_on(TextTool::Link, 1, &(0..5)));
            editor.edit_page(|page| page.set_link(1, 0..11, Some("https://a.test/".into())));
            assert!(
                editor.text_tool_is_on(TextTool::Link, 1, &(0..5)),
                "inside the link"
            );
            editor.edit_page(|page| page.set_link(1, 0..3, Some("https://a.test/".into())));
            editor.edit_page(|page| page.set_link(1, 3..11, None));
            assert!(
                !editor.text_tool_is_on(TextTool::Link, 1, &(0..5)),
                "only part of it linked"
            );
        });
    }

    #[gpui::test]
    fn clear_formatting_takes_every_style_off(cx: &mut TestAppContext) {
        let (editor, cx) = hello_selected(cx);
        cx.simulate_keystrokes("secondary-b secondary-i");
        click("text-menu-clear-formatting", cx);
        assert!(!hello_has(TextStyle::Bold, &editor, cx));
        assert!(!hello_has(TextStyle::Italic, &editor, cx));
        cx.simulate_keystrokes("secondary-z");
        assert!(hello_has(TextStyle::Bold, &editor, cx), "one undo step");
    }

    #[gpui::test]
    fn the_top_button_turns_the_whole_block_into_another_type(cx: &mut TestAppContext) {
        let (editor, cx) = hello_selected(cx);
        click("text-menu-turn-into", cx);
        assert!(is_drawn("text-menu-popup", cx));
        click("text-menu-kind-1", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[1].kind, turn_into_kinds(false)[1]);
            assert_eq!(editor.page().blocks[1].text, "hello world");
        });
    }

    #[gpui::test]
    fn date_turns_the_selected_text_into_a_date(cx: &mut TestAppContext) {
        let (editor, cx) = hello_selected(cx);
        click("text-menu-more", cx);
        click("text-menu-date", cx);
        cx.simulate_input("dec 25");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            let page = editor.page();
            assert!(page.date_at(1, 0).is_some(), "a date where \"hello\" was");
            assert!(page.blocks[1].text.ends_with(" world"));
        });
    }

    #[test]
    fn the_menu_sits_above_the_selection_or_under_it_at_the_top() {
        let start = point(px(400.), px(300.));
        let above = text_menu_origin(start, px(324.), px(1200.));
        assert_eq!(
            above.y + px(theme::TEXT_MENU_HEIGHT + theme::TEXT_MENU_OFFSET),
            start.y
        );
        let near_the_top = point(px(400.), px(40.));
        let under = text_menu_origin(near_the_top, px(64.), px(1200.));
        assert_eq!(under.y, px(64. + theme::TEXT_MENU_OFFSET));
    }

    #[test]
    fn the_menu_never_passes_the_window_sides() {
        let near_the_right = point(px(1190.), px(300.));
        let origin = text_menu_origin(near_the_right, px(324.), px(1200.));
        assert_eq!(
            origin.x + px(theme::TEXT_MENU_WIDTH + theme::MENU_WINDOW_MARGIN),
            px(1200.)
        );
    }
}
