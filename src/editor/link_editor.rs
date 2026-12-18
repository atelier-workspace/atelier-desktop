//! Web links in the text (ADR 0013): Cmd+K (Ctrl+K outside macOS) on
//! selected text opens a small field to paste an address; Cmd+K inside a
//! link edits its address, and emptying the field takes the link off.
//! Pasting an address over selected text makes it a link at once, and
//! Cmd+click (Ctrl+click) on a link opens it in the browser.
//!
//! Only `http`, `https` and `mailto` addresses ever open outside
//! (`is_openable_address` in the core): a link to a file or a script, typed
//! or pasted from elsewhere, stays text that does nothing. `atelier://`
//! addresses (ADR 0062) show a document of the workspace instead, and make
//! the block they name flash.
//!
//! The field takes the keyboard like a database cell does (see
//! `cell_editing`): typing, Enter (apply), Escape (cancel).

use std::ops::Range;

use atelier_core::{
    BlockKind, Caret, EditKind, is_internal_address, is_openable_address, linked_block,
    linked_document,
};
use gpui::{AnyElement, Context, Pixels, Point, anchored, deferred, div, point, prelude::*, px};

use super::Editor;
use super::text_field::TextField;
use crate::theme;

/// The link being edited by Cmd+K.
pub(super) struct LinkEditor {
    /// The block holding the text that becomes a link.
    block_index: usize,
    /// The linked bytes of its text.
    range: Range<usize>,
    /// The address being typed.
    pub(super) field: TextField,
    /// Where the field opens, under the text, in the window.
    position: Point<Pixels>,
}

impl Editor {
    /// Cmd+K: opens the link field for the selected text, or for the link
    /// around the cursor. Returns `false`, and does nothing, elsewhere (no
    /// text selected, or a block whose text can't have styles): Cmd+K then
    /// opens the search (see `page_palette`).
    pub(super) fn open_link_editor(&mut self, cx: &mut Context<Self>) -> bool {
        if self.has_focused_field() || self.pane.block_selection.is_some() {
            return false;
        }
        let block_index = self.pane.caret.block;
        if !self.page().blocks[block_index].kind.holds_styles() {
            return false;
        }
        let selected_range = self.selected_range();
        let (range, current_address) = if selected_range.is_empty() {
            match self.page().link_at(block_index, self.pane.caret.offset) {
                Some((range, url)) => (range, url),
                None => return false,
            }
        } else {
            let address = self
                .page()
                .link_at(block_index, selected_range.start)
                .map(|(_, url)| url)
                .unwrap_or_default();
            (selected_range, address)
        };
        self.edit_link(block_index, range, current_address, cx);
        true
    }

    /// Opens the link field for the bytes `range` of a block, holding its
    /// `current_address` (empty for a new link).
    pub(super) fn edit_link(
        &mut self,
        block_index: usize,
        range: Range<usize>,
        current_address: String,
        cx: &mut Context<Self>,
    ) {
        self.close_fields(cx);
        let position = self.field_position_below(block_index, range.start);
        self.link_editor = Some(LinkEditor {
            block_index,
            range,
            field: TextField::all_selected(current_address),
            position,
        });
        cx.notify();
    }

    /// Enter in the link field: the text becomes a link to the typed
    /// address (`https://` is added to a bare `example.org`), or stops
    /// being one if the field is empty.
    pub(super) fn apply_link(&mut self, cx: &mut Context<Self>) {
        let Some(link_editor) = self.link_editor.take() else {
            return;
        };
        let typed = link_editor.field.text().trim();
        let url = (!typed.is_empty()).then(|| with_scheme(typed));
        let (block_index, range) = (link_editor.block_index, link_editor.range);
        // A URL block's address is its text: it is replaced (an empty
        // field changes nothing).
        if self.page().blocks.get(block_index).map(|block| block.kind) == Some(BlockKind::Url) {
            if let Some(url) = url {
                self.start_undo_step(EditKind::Other);
                self.edit_page(|page| page.blocks[block_index].text = url);
            }
            return cx.notify();
        }
        self.start_undo_step(EditKind::Other);
        self.edit_page(|page| page.set_link(block_index, range.clone(), url));
        // Back to the text, the linked words still selected.
        self.set_caret(Caret::new(block_index, range.end), cx);
        self.pane.selection_anchor = range.start;
    }

    /// Escape, or the cursor going elsewhere: the link field closes without
    /// changing anything. Returns `false` when it wasn't open.
    pub(super) fn close_link_editor(&mut self, cx: &mut Context<Self>) -> bool {
        if self.link_editor.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// Pasting over selected text: if the clipboard holds a web address,
    /// the text becomes a link to it. Returns `false` (and
    /// changes nothing) otherwise.
    pub(super) fn paste_link_over_selection(
        &mut self,
        pasted_text: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let address = pasted_text.trim();
        let selected_range = self.selected_range();
        let block_index = self.pane.caret.block;
        if selected_range.is_empty()
            || !is_openable_address(address)
            || !self.page().blocks[block_index].kind.holds_styles()
        {
            return false;
        }
        self.start_undo_step(EditKind::Other);
        self.edit_page(|page| {
            page.set_link(block_index, selected_range, Some(address.to_string()))
        });
        cx.notify();
        true
    }

    /// A web or mail address pasted with nothing selected: it goes in as
    /// text, linked to itself. A bare `www.example.org` is linked to
    /// `https://www.example.org`. Returns `false` for other text, or in a
    /// block that holds no styles (code, a URL block).
    pub(super) fn paste_address_as_link(
        &mut self,
        pasted_text: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let typed = pasted_text.trim();
        let address = if typed.to_ascii_lowercase().starts_with("www.") {
            with_scheme(typed)
        } else {
            typed.to_string()
        };
        let block_index = self.pane.caret.block;
        if !self.selected_range().is_empty()
            || self.pane.block_selection.is_some()
            || !is_openable_address(&address)
            || !self.page().blocks[block_index].kind.holds_styles()
        {
            return false;
        }
        self.start_undo_step(EditKind::Other);
        self.insert_text(None, typed, cx);
        let end = self.pane.caret.offset;
        let linked = end - typed.len()..end;
        self.edit_page(|page| page.set_link(block_index, linked, Some(address)));
        cx.notify();
        true
    }

    /// Cmd+click on a block: opens the link under the mouse, if it is an
    /// address the app may open. Returns `false` when there is none.
    pub(super) fn open_link_at(
        &mut self,
        block_index: usize,
        offset: usize,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((_, url)) = self.page().link_at(block_index, offset) else {
            return false;
        };
        self.open_link(&url, cx);
        // A link that may not open does nothing, rather than moving the
        // cursor: the click was meant for the link.
        true
    }

    /// The selected block when it is the only one and a URL block holding an
    /// address the app may open.
    pub(super) fn selected_url_block(&self) -> Option<usize> {
        let group = self.selected_group()?;
        (group.len() == 1 && self.url_block_address(group.start).is_some()).then_some(group.start)
    }

    /// Cmd+click on a URL block: opens its address, if the app may open it.
    /// Returns `false` when the block is not a URL, or holds something else.
    pub(super) fn open_url_block(&mut self, block_index: usize, cx: &mut Context<Self>) -> bool {
        let Some(address) = self.url_block_address(block_index) else {
            return false;
        };
        self.open_link(&address, cx);
        true
    }

    /// The address a URL block leads to: its text, with `https://` before
    /// a bare `example.org` (as typed in the link field). `None` for
    /// another kind of block, or text that is no web or mail address.
    pub(super) fn url_block_address(&self, block_index: usize) -> Option<String> {
        let block = self.page().blocks.get(block_index)?;
        if block.kind != BlockKind::Url {
            return None;
        }
        let typed = block.text.trim();
        let looks_like_a_site = typed.contains('.') && !typed.starts_with('.');
        let address = if is_openable_address(typed) || !looks_like_a_site {
            typed.to_string()
        } else {
            with_scheme(typed)
        };
        is_openable_address(&address).then_some(address)
    }

    /// Opens `url`: an address inside Atelier shows its document (in a new
    /// tab with Cmd, Ctrl elsewhere); a web or mail address opens outside;
    /// any other (a file, a script) does nothing.
    pub(super) fn open_link(&mut self, url: &str, cx: &mut Context<Self>) {
        if is_internal_address(url) {
            self.open_internal_link(url, cx);
        } else if is_openable_address(url) {
            cx.open_url(url);
        }
    }

    /// Shows the document an `atelier://` address leads to, or says why it
    /// can't.
    fn open_internal_link(&mut self, url: &str, cx: &mut Context<Self>) {
        let in_new_tab = std::mem::take(&mut self.press_wants_new_tab);
        let Some(document) = linked_document(url) else {
            return;
        };
        if self.workspace.info(document).is_none() {
            self.show_notice("This page has been deleted");
        } else if self.workspace.is_in_trash(document) {
            self.show_notice("This page is in the Bin");
        } else {
            self.follow_link(document, in_new_tab, cx);
            let shown = self.history.current_document() == document;
            if shown && let Some(block) = linked_block(url) {
                self.go_to_block(block, cx);
            }
        }
    }

    /// Where a field about some text opens (a link's address, an
    /// equation's source): under the line of `offset` in the block.
    pub(super) fn field_position_below(&self, block_index: usize, offset: usize) -> Point<Pixels> {
        self.block_layout(block_index)
            .and_then(|layout| {
                let position = self.position_of_offset(block_index, offset)?;
                Some(point(position.x, position.y + layout.line_height()))
            })
            .unwrap_or_default()
    }

    /// The link field, when open.
    pub(super) fn render_link_editor(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let link_editor = self.link_editor.as_ref()?;
        let field = link_editor.field.render(
            div()
                .flex()
                .items_center()
                .h(px(30.))
                .px(px(8.))
                .mx(px(4.))
                .rounded(px(4.))
                .bg(theme::palette(cx).hover)
                .overflow_hidden(),
            "Paste a link…",
            cx,
        );
        Some(
            deferred(
                anchored()
                    .position(link_editor.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        self.menu_panel("link-editor", cx)
                            .w(px(320.))
                            .pt(px(4.))
                            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                                editor.close_link_editor(cx);
                            }))
                            .child(field)
                            .child(
                                div()
                                    .px(px(10.))
                                    .pt(px(4.))
                                    .text_size(px(12.))
                                    .text_color(theme::palette(cx).text_muted)
                                    .child("Enter to link · empty to remove · Esc to cancel"),
                            ),
                    ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

/// The address as typed, with `https://` in front if it has no scheme
/// (`example.org`), as browsers do.
fn with_scheme(typed: &str) -> String {
    let lowercase = typed.to_ascii_lowercase();
    if lowercase.contains("://") || lowercase.starts_with("mailto:") {
        typed.to_string()
    } else {
        format!("https://{typed}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atelier_core::{BlockKind, TextMark, TextStyle};
    use gpui::{ClipboardItem, Entity, Modifiers, TestAppContext, VisualTestContext};

    use crate::editor::test_support::{open_editor, point_in_block};

    const PAGE: &[(BlockKind, &str, usize)] = &[
        (BlockKind::Title, "T", 0),
        (BlockKind::Paragraph, "see the docs", 0),
    ];

    fn link(url: &str) -> TextStyle {
        TextStyle::Link {
            url: url.to_string(),
        }
    }

    fn marks(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<TextMark> {
        editor.read_with(cx, |editor, _| editor.page().blocks[1].marks.clone())
    }

    /// The page with "docs" linked to `url`.
    fn linked_page<'test>(
        cx: &'test mut TestAppContext,
        url: &str,
    ) -> (Entity<Editor>, &'test mut VisualTestContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 8));
        let url = url.to_string();
        editor.update(cx, |editor, _| {
            editor.edit_page(|page| page.set_link(1, 8..12, Some(url)));
        });
        (editor, cx)
    }

    #[gpui::test]
    fn cmd_k_on_selected_text_links_it_to_the_typed_address(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 8));
        cx.simulate_keystrokes("shift-right shift-right shift-right shift-right secondary-k");
        editor.read_with(cx, |editor, _| assert!(editor.link_editor.is_some()));
        cx.simulate_input("example.org");
        cx.simulate_keystrokes("enter");
        assert_eq!(
            marks(&editor, cx),
            [TextMark::new(8..12, link("https://example.org"))]
        );
        editor.read_with(cx, |editor, _| {
            assert!(editor.link_editor.is_none());
            assert_eq!(editor.selected_range(), 8..12, "the words stay selected");
            assert_eq!(
                editor.page().blocks[1].text,
                "see the docs",
                "typing went to the field"
            );
        });
    }

    #[gpui::test]
    fn cmd_k_in_a_link_edits_it_and_an_empty_address_removes_it(cx: &mut TestAppContext) {
        let (editor, cx) = linked_page(cx, "https://a.org");
        editor.update(cx, |editor, cx| editor.set_caret(Caret::new(1, 10), cx));
        cx.simulate_keystrokes("secondary-k");
        editor.read_with(cx, |editor, _| {
            let field = &editor.link_editor.as_ref().unwrap().field;
            assert_eq!(field.text(), "https://a.org", "the current address");
        });
        cx.simulate_keystrokes("backspace enter");
        assert!(marks(&editor, cx).is_empty());
    }

    #[gpui::test]
    fn escape_closes_the_field_without_a_link(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.simulate_keystrokes("shift-right secondary-k");
        cx.simulate_input("a.org");
        cx.simulate_keystrokes("escape");
        assert!(marks(&editor, cx).is_empty());
        editor.read_with(cx, |editor, _| assert!(editor.link_editor.is_none()));
    }

    #[gpui::test]
    fn cmd_k_without_selected_text_opens_the_search_instead(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 2));
        cx.simulate_keystrokes("secondary-k");
        editor.read_with(cx, |editor, _| {
            assert!(editor.link_editor.is_none());
            assert!(editor.page_palette.is_some());
        });
    }

    #[gpui::test]
    fn an_address_pasted_over_selected_text_makes_it_a_link(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 8));
        cx.update(|_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(" https://a.org ".into()))
        });
        cx.simulate_keystrokes("shift-right shift-right shift-right shift-right secondary-v");
        assert_eq!(
            marks(&editor, cx),
            [TextMark::new(8..12, link("https://a.org"))]
        );
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.page().blocks[1].text,
                "see the docs",
                "the words stay"
            );
        });
    }

    #[gpui::test]
    fn an_address_pasted_without_a_selection_goes_in_as_a_link(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 4));
        cx.update(|_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(" https://a.org/x ".into()))
        });
        cx.simulate_keystrokes("secondary-v");
        assert_eq!(
            marks(&editor, cx),
            [TextMark::new(4..19, link("https://a.org/x"))]
        );
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[1].text, "see https://a.org/xthe docs");
        });
    }

    #[gpui::test]
    fn a_pasted_www_address_is_linked_with_https(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("www.a.org".into())));
        cx.simulate_keystrokes("secondary-v");
        assert_eq!(
            marks(&editor, cx),
            [TextMark::new(0..9, link("https://www.a.org"))]
        );
    }

    #[gpui::test]
    fn pasted_text_that_is_no_address_stays_plain(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("notes.txt".into())));
        cx.simulate_keystrokes("secondary-v");
        assert!(marks(&editor, cx).is_empty());
    }

    #[gpui::test]
    fn other_text_pasted_over_a_selection_replaces_it(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 8));
        cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("notes".into())));
        cx.simulate_keystrokes("shift-right shift-right shift-right shift-right secondary-v");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[1].text, "see the notes");
        });
    }

    #[gpui::test]
    fn a_click_or_cmd_click_opens_a_web_link(cx: &mut TestAppContext) {
        let (editor, cx) = linked_page(cx, "https://a.org");
        let on_the_link = point_in_block(&editor, 1, 2., cx);
        // The link starts at byte 8: aim inside "docs", whatever the font.
        let on_the_link = editor.read_with(cx, |editor, _| {
            let layout = editor.block_layout(1).unwrap();
            let position = layout.position_for_index(9).unwrap();
            gpui::point(position.x + gpui::px(1.), on_the_link.y)
        });
        cx.simulate_click(on_the_link, Modifiers::none());
        assert_eq!(
            cx.opened_url().as_deref(),
            Some("https://a.org"),
            "a plain click"
        );
        let secondary = cx.update(|_, cx| Modifiers::secondary_key(cx));
        cx.simulate_click(on_the_link, secondary);
        assert_eq!(cx.opened_url().as_deref(), Some("https://a.org"));
    }

    #[gpui::test]
    fn a_link_to_a_file_never_opens(cx: &mut TestAppContext) {
        let (editor, cx) = linked_page(cx, "file:///etc/passwd");
        let on_the_link = editor.read_with(cx, |editor, _| {
            let layout = editor.block_layout(1).unwrap();
            let position = layout.position_for_index(9).unwrap();
            gpui::point(
                position.x + gpui::px(1.),
                position.y + layout.line_height() / 2.,
            )
        });
        let secondary = cx.update(|_, cx| Modifiers::secondary_key(cx));
        cx.simulate_click(on_the_link, secondary);
        assert_eq!(cx.opened_url(), None);
    }

    #[gpui::test]
    fn markdown_markers_typed_become_styles(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 12));
        cx.simulate_input(" **now**");
        editor.read_with(cx, |editor, _| {
            let block = &editor.page().blocks[1];
            assert_eq!(block.text, "see the docs now");
            assert_eq!(block.marks, [TextMark::new(13..16, TextStyle::Bold)]);
        });
    }

    #[test]
    fn a_bare_address_gets_https() {
        assert_eq!(with_scheme("example.org"), "https://example.org");
        assert_eq!(with_scheme("http://a.org"), "http://a.org");
        assert_eq!(with_scheme("mailto:me@a.org"), "mailto:me@a.org");
    }
}
