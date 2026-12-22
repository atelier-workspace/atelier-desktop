//! A single-line text field: what is typed in a database cell, in an
//! options menu's filter, or in a property's name.
//!
//! The page's blocks have their own, richer editing (`Page` in the core);
//! a field only needs the keys of every macOS text field: moving by
//! character or word, selecting with Shift, deleting a word (Option+Delete)
//! or everything before the cursor (Cmd+Delete). Word and character limits
//! come from the core (`next_word_end`, `previous_boundary`…), so a field
//! agrees with the page on what a word is.

use std::ops::Range;

use atelier_core::{next_boundary, next_word_end, previous_boundary, previous_word_start};
use gpui::{AnyElement, Div, div, prelude::*, px};

use crate::theme;

/// One editing key of a text field (see [`TextField::apply`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FieldKey {
    Left,
    Right,
    WordLeft,
    WordRight,
    SelectLeft,
    SelectRight,
    SelectWordLeft,
    SelectWordRight,
    Start,
    End,
    SelectToStart,
    SelectToEnd,
    SelectAll,
    Backspace,
    Delete,
    DeleteWordBackward,
    DeleteWordForward,
    DeleteToStart,
}

/// The editing key a keystroke is for a text field, if it is one: the
/// arrows, Home and End, Backspace and Delete (with Option for words and
/// Cmd for the line), and select all. Used where the editor's own shortcuts
/// are off, under a screen with a search field.
pub(super) fn field_key_of(keystroke: &gpui::Keystroke) -> Option<FieldKey> {
    let modifiers = &keystroke.modifiers;
    if modifiers.control && !modifiers.platform && !modifiers.alt {
        return None;
    }
    let (word, line, shift) = (modifiers.alt, modifiers.platform, modifiers.shift);
    Some(match keystroke.key.as_str() {
        "a" if line && !word && !shift => FieldKey::SelectAll,
        "backspace" if line => FieldKey::DeleteToStart,
        "backspace" if word => FieldKey::DeleteWordBackward,
        "backspace" => FieldKey::Backspace,
        "delete" if word => FieldKey::DeleteWordForward,
        "delete" => FieldKey::Delete,
        "left" if line && shift => FieldKey::SelectToStart,
        "left" if line => FieldKey::Start,
        "left" if word && shift => FieldKey::SelectWordLeft,
        "left" if word => FieldKey::WordLeft,
        "left" if shift => FieldKey::SelectLeft,
        "left" => FieldKey::Left,
        "right" if line && shift => FieldKey::SelectToEnd,
        "right" if line => FieldKey::End,
        "right" if word && shift => FieldKey::SelectWordRight,
        "right" if word => FieldKey::WordRight,
        "right" if shift => FieldKey::SelectRight,
        "right" => FieldKey::Right,
        "home" => FieldKey::Start,
        "end" => FieldKey::End,
        _ => return None,
    })
}

/// The text of a field, its cursor and its selection.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct TextField {
    text: String,
    /// The cursor, as a byte offset in `text`.
    caret: usize,
    /// The other end of the selection; equal to `caret` when nothing is
    /// selected.
    anchor: usize,
    /// Text being composed by the IME (accents with dead keys…).
    marked_range: Option<Range<usize>>,
    /// Whether it holds several lines (a text on a whiteboard): what is
    /// typed or pasted keeps its line breaks.
    keeps_lines: bool,
    /// How faded its cursor is, from 0 (solid) to 1, as it blinks (see
    /// `caret_motion`).
    caret_fade: f32,
}

impl TextField {
    /// Draws the cursor with this opacity from now on.
    pub(super) fn set_caret_opacity(&mut self, opacity: f32) {
        self.caret_fade = 1. - opacity;
    }

    /// How opaque the cursor is, as it blinks.
    pub(super) fn caret_opacity(&self) -> f32 {
        1. - self.caret_fade
    }

    /// The same field, holding several lines.
    pub(super) fn of_several_lines(mut self) -> Self {
        self.keeps_lines = true;
        self
    }

    /// Puts the cursor at `offset`; `extends` keeps the other end of the
    /// selection where it is (a drag, Shift+click).
    pub(super) fn place_caret(&mut self, offset: usize, extends: bool) {
        self.caret = offset.min(self.text.len());
        if !extends {
            self.anchor = self.caret;
        }
        self.marked_range = None;
    }

    /// The cursor, as a byte offset in the text.
    pub(super) fn caret(&self) -> usize {
        self.caret
    }

    /// A field holding `text`, with the cursor at its end.
    pub(super) fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let end = text.len();
        Self {
            text,
            caret: end,
            anchor: end,
            marked_range: None,
            keeps_lines: false,
            caret_fade: 0.,
        }
    }

    /// A field holding `text`, all selected: typing replaces it.
    pub(super) fn all_selected(text: impl Into<String>) -> Self {
        let mut field = Self::new(text);
        field.anchor = 0;
        field
    }

    /// A field holding `text`, with the cursor at its start.
    pub(super) fn with_caret_at_start(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    /// Whether the cursor is at the start, with nothing selected: Left
    /// can't move it any further.
    pub(super) fn caret_is_at_start(&self) -> bool {
        self.caret == 0 && self.anchor == 0
    }

    /// Whether the cursor is at the end, with nothing selected: Right
    /// can't move it any further.
    pub(super) fn caret_is_at_end(&self) -> bool {
        self.caret == self.text.len() && self.anchor == self.caret
    }

    /// The text typed so far.
    pub(super) fn text(&self) -> &str {
        &self.text
    }

    /// The selected bytes (empty at the cursor when nothing is selected).
    pub(super) fn selected_range(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    /// Whether the selection runs backwards (the cursor before the anchor).
    pub(super) fn is_selection_reversed(&self) -> bool {
        self.caret < self.anchor
    }

    /// The text being composed by the IME.
    pub(super) fn marked_range(&self) -> Option<Range<usize>> {
        self.marked_range.clone()
    }

    /// The IME confirmed its text.
    pub(super) fn unmark(&mut self) {
        self.marked_range = None;
    }

    /// Empties the field.
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Replaces `range` (the composed text or the selection when `None`)
    /// with `new_text`, on a single line unless the field keeps several.
    /// `marked` keeps it marked, for the IME.
    pub(super) fn replace(&mut self, range: Option<Range<usize>>, new_text: &str, marked: bool) {
        let typed_text = if self.keeps_lines {
            new_text.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            new_text.replace(['\n', '\r'], " ")
        };
        let range = range
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range());
        let range = range.start.min(self.text.len())..range.end.min(self.text.len());
        self.text.replace_range(range.clone(), &typed_text);
        self.caret = range.start + typed_text.len();
        self.anchor = self.caret;
        self.marked_range = (marked && !typed_text.is_empty()).then_some(range.start..self.caret);
    }

    /// Applies an editing key.
    pub(super) fn apply(&mut self, key: FieldKey) {
        let text = &self.text;
        let selection = self.selected_range();
        match key {
            FieldKey::Left => self.collapse_to(if selection.is_empty() {
                previous_boundary(text, self.caret)
            } else {
                selection.start
            }),
            FieldKey::Right => self.collapse_to(if selection.is_empty() {
                next_boundary(text, self.caret)
            } else {
                selection.end
            }),
            FieldKey::WordLeft => self.collapse_to(previous_word_start(text, self.caret)),
            FieldKey::WordRight => self.collapse_to(next_word_end(text, self.caret)),
            FieldKey::SelectLeft => self.caret = previous_boundary(text, self.caret),
            FieldKey::SelectRight => self.caret = next_boundary(text, self.caret),
            FieldKey::SelectWordLeft => self.caret = previous_word_start(text, self.caret),
            FieldKey::SelectWordRight => self.caret = next_word_end(text, self.caret),
            FieldKey::Start => self.collapse_to(0),
            FieldKey::End => self.collapse_to(text.len()),
            FieldKey::SelectToStart => self.caret = 0,
            FieldKey::SelectToEnd => self.caret = text.len(),
            FieldKey::SelectAll => {
                self.anchor = 0;
                self.caret = text.len();
            }
            FieldKey::Backspace => self.delete_or(previous_boundary(text, self.caret)),
            FieldKey::Delete => self.delete_or(next_boundary(text, self.caret)),
            FieldKey::DeleteWordBackward => self.delete_or(previous_word_start(text, self.caret)),
            FieldKey::DeleteWordForward => self.delete_or(next_word_end(text, self.caret)),
            FieldKey::DeleteToStart => self.delete_or(0),
        }
        self.marked_range = None;
    }

    /// Puts the cursor at `offset`, with nothing selected.
    fn collapse_to(&mut self, offset: usize) {
        self.caret = offset;
        self.anchor = offset;
    }

    /// Deletes the selection, or, if nothing is selected, the text between
    /// the cursor and `other_end`.
    fn delete_or(&mut self, other_end: usize) {
        let range = if self.caret == self.anchor {
            self.caret.min(other_end)..self.caret.max(other_end)
        } else {
            self.selected_range()
        };
        self.text.replace_range(range.clone(), "");
        self.collapse_to(range.start);
    }

    /// Draws the text with its selection and cursor inside `container`, or
    /// `placeholder` in grey when the field is empty.
    pub(super) fn render(&self, container: Div, placeholder: &str, cx: &gpui::App) -> AnyElement {
        let caret_bar = || {
            div()
                .debug_selector(|| "field-caret".to_string())
                .w(px(theme::CARET_WIDTH))
                .h(px(18.))
                .flex_none()
                .opacity(self.caret_opacity())
                .bg(theme::palette(cx).text)
        };
        if self.text.is_empty() {
            return container
                .child(caret_bar())
                .child(
                    div()
                        .text_color(theme::palette(cx).placeholder)
                        .child(placeholder.to_string()),
                )
                .into_any_element();
        }
        let selection = self.selected_range();
        let caret_first = self.caret <= selection.start;
        container
            .whitespace_nowrap()
            .child(self.text[..selection.start].to_string())
            .when(caret_first, |container| container.child(caret_bar()))
            .child(
                div()
                    .bg(theme::palette(cx).selection)
                    .child(self.text[selection.clone()].to_string()),
            )
            .when(!caret_first, |container| container.child(caret_bar()))
            .child(self.text[selection.end..].to_string())
            .into_any_element()
    }

    /// Like [`render`](Self::render), in a `container` of a fixed width: a
    /// text longer than it is cut at its edges, and the cursor always
    /// stays in sight.
    pub(super) fn render_in_line(
        &self,
        container: Div,
        placeholder: &str,
        cx: &gpui::App,
    ) -> AnyElement {
        let container = container.overflow_hidden();
        if self.text.is_empty() {
            return self.render(container, placeholder, cx);
        }
        let selection = self.selected_range();
        let caret = self.caret;
        // The text before the cursor takes the room it needs and shows its
        // end when there isn't enough; the text after takes what is left.
        let piece = |range: Range<usize>| {
            let is_selected = !selection.is_empty()
                && range.start >= selection.start
                && range.end <= selection.end;
            div()
                .flex_none()
                .when(is_selected, |piece| piece.bg(theme::palette(cx).selection))
                .child(self.text[range].to_string())
        };
        let before = [
            0..selection.start.min(caret),
            selection.start.min(caret)..caret,
        ];
        let after = [
            caret..selection.end.max(caret),
            selection.end.max(caret)..self.text.len(),
        ];
        let side = || div().flex().min_w_0().overflow_hidden();
        container
            .whitespace_nowrap()
            .child(side().justify_end().children(before.map(piece)))
            .child(
                div()
                    .debug_selector(|| "field-caret".to_string())
                    .w(px(theme::CARET_WIDTH))
                    .h(px(18.))
                    .flex_none()
                    .opacity(self.caret_opacity())
                    .bg(theme::palette(cx).text),
            )
            .child(side().flex_1().children(after.map(piece)))
            .into_any_element()
    }

    // --- Text input (IME) -----------------------------------------------------

    /// Converts a byte range to UTF-16 units, as the operating system
    /// counts.
    pub(super) fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let utf16_length =
            |end: usize| self.text[..end.min(self.text.len())].encode_utf16().count();
        utf16_length(range.start)..utf16_length(range.end)
    }

    /// Converts a UTF-16 range to bytes.
    pub(super) fn range_from_utf16(&self, utf16_range: &Range<usize>) -> Range<usize> {
        let byte_offset = |utf16_offset: usize| {
            let mut utf16_count = 0;
            for (byte_offset, character) in self.text.char_indices() {
                if utf16_count >= utf16_offset {
                    return byte_offset;
                }
                utf16_count += character.len_utf16();
            }
            self.text.len()
        };
        byte_offset(utf16_range.start)..byte_offset(utf16_range.end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn option_delete_removes_the_previous_word() {
        let mut field = TextField::new("Jane Austen");
        field.apply(FieldKey::DeleteWordBackward);
        assert_eq!(field.text(), "Jane ");
    }

    #[test]
    fn shift_option_arrows_select_words() {
        let mut field = TextField::new("Jane Austen");
        field.apply(FieldKey::SelectWordLeft);
        assert_eq!(field.selected_range(), 5..11);
        field.replace(None, "Eyre", false);
        assert_eq!(field.text(), "Jane Eyre");
    }

    #[test]
    fn cmd_delete_removes_everything_before_the_cursor() {
        // "12.50" would be a single word, as on macOS: two words here.
        let mut field = TextField::new("Jane Austen");
        field.apply(FieldKey::WordLeft);
        field.apply(FieldKey::DeleteToStart);
        assert_eq!(field.text(), "Austen");
    }

    #[test]
    fn typing_replaces_an_all_selected_field_and_stays_one_line() {
        let mut field = TextField::all_selected("Number");
        field.replace(None, "Price\nin euros", false);
        assert_eq!(field.text(), "Price in euros");
    }

    #[test]
    fn a_field_of_several_lines_keeps_the_pasted_lines() {
        let mut field = TextField::new("").of_several_lines();
        field.replace(None, "Kyoto\r\nOsaka\rNara", false);
        assert_eq!(field.text(), "Kyoto\nOsaka\nNara");
    }

    #[test]
    fn a_drag_keeps_the_start_of_the_selection() {
        let mut field = TextField::new("Jane Austen");
        field.place_caret(5, false);
        field.place_caret(40, true);
        assert_eq!(field.selected_range(), 5..11);
    }

    #[test]
    fn left_with_a_selection_goes_to_its_start() {
        let mut field = TextField::new("abc");
        field.apply(FieldKey::SelectAll);
        field.apply(FieldKey::Left);
        assert_eq!(field.selected_range(), 0..0);
    }

    #[test]
    fn utf16_ranges_count_emoji_as_two_units() {
        let field = TextField::new("a👍b");
        assert_eq!(field.range_to_utf16(&(0..5)), 0..3);
        assert_eq!(field.range_from_utf16(&(0..3)), 0..5);
    }
}
