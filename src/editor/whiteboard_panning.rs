//! Moving around a whiteboard with the mouse: Space held with a drag, or a
//! drag with the middle button. The board follows the hand, as with two
//! fingers on a trackpad.
//!
//! While Space is held over a board that takes the keyboard (nothing is
//! typed: see `Editor::board_has_keys`), the pointer becomes an open hand,
//! and a press takes the board instead of what is under it. During the
//! drag, the hand closes over the whole window. In a field or an element
//! being typed in, Space types a space as usual.

use gpui::{
    Context, CursorStyle, KeyDownEvent, KeyUpEvent, MouseButton, Pixels, Point, Window, point,
};

use super::Editor;
use super::whiteboard_gestures::BoardGesture;

/// A drag moving the board: the button held, and where the pointer was at
/// the last move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BoardPan {
    /// The button that holds the board: left (with Space) or middle.
    pub(super) button: MouseButton,
    /// Where the pointer was seen last, on screen.
    last_position: Point<Pixels>,
}

/// The key that, held, turns the pointer into a hand.
const HAND_KEY: &str = "space";

impl Editor {
    /// Space is pressed: over a board that takes the keyboard, the hand is
    /// ready. Space goes nowhere else then.
    pub(super) fn board_key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.key != HAND_KEY || keystroke.modifiers.modified() || !self.board_has_keys() {
            return;
        }
        if let Some(view) = &mut self.pane.whiteboard
            && !view.space_held
        {
            view.space_held = true;
            cx.notify();
        }
        cx.stop_propagation();
    }

    /// Space is released: the hand goes, unless it holds the board.
    pub(super) fn board_key_up(&mut self, event: &KeyUpEvent, cx: &mut Context<Self>) {
        if event.keystroke.key == HAND_KEY {
            self.release_space_on_board(cx);
        }
    }

    /// Forgets that Space is held: when it is released, and when the window
    /// goes to the back, as its release would then never be heard.
    pub(super) fn release_space_on_board(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.pane.whiteboard
            && view.space_held
        {
            view.space_held = false;
            cx.notify();
        }
    }

    /// Forgets Space when the window has just gone to the back. Called at
    /// each drawing: GPUI draws the window again when it does.
    pub(super) fn follow_window_activation(&mut self, window: &Window, cx: &mut Context<Self>) {
        let is_active = window.is_window_active();
        if self.window_was_active && !is_active {
            self.release_space_on_board(cx);
        }
        self.window_was_active = is_active;
    }

    /// Whether a press with the left button now takes the board: Space is
    /// held.
    pub(super) fn space_holds_board(&self) -> bool {
        self.pane
            .whiteboard
            .as_ref()
            .is_some_and(|view| view.space_held)
    }

    /// Starts moving the board with `button`, pressed at `position`.
    pub(super) fn start_board_pan(
        &mut self,
        button: MouseButton,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        // A drag of the other button keeps going.
        if view.gesture.is_some() {
            return;
        }
        view.zoom_menu.stop_glide();
        view.gesture = Some(BoardGesture::Pan(BoardPan {
            button,
            last_position: position,
        }));
        cx.notify();
    }

    /// The board follows the pointer, now at `position`.
    pub(super) fn follow_board_pan(&mut self, position: Point<Pixels>) {
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        let Some(BoardGesture::Pan(pan)) = &mut view.gesture else {
            return;
        };
        let moved = position - pan.last_position;
        pan.last_position = position;
        view.camera
            .pan(point(f32::from(moved.x), f32::from(moved.y)));
    }

    /// `button` is released: the board stays where it was moved.
    pub(super) fn finish_board_pan(&mut self, button: MouseButton, cx: &mut Context<Self>) {
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        if matches!(view.gesture, Some(BoardGesture::Pan(pan)) if pan.button == button) {
            view.gesture = None;
            cx.notify();
        }
    }

    /// The hand over the whole window, if any: closed while something of
    /// the board is dragged (the board itself, or what is on it), open
    /// while Space is held.
    pub(super) fn board_hand_cursor(&self) -> Option<CursorStyle> {
        if self.drags_on_board() {
            Some(CursorStyle::ClosedHand)
        } else if self.space_holds_board() {
            Some(CursorStyle::OpenHand)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, px};

    use super::*;
    use crate::editor::whiteboard_view::Camera;
    use crate::editor::whiteboard_view::tests::{center_of_card, open_cities};

    fn camera(editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext) -> Camera {
        editor.read_with(cx, |editor, _| editor.board_in_any_pane().unwrap().camera)
    }

    fn hand(editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext) -> Option<CursorStyle> {
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| editor.board_hand_cursor())
    }

    fn press_space(cx: &mut VisualTestContext) {
        cx.simulate_event(KeyDownEvent {
            keystroke: gpui::Keystroke::parse("space").unwrap(),
            is_held: false,
            prefer_character_input: false,
        });
    }

    fn release_space(cx: &mut VisualTestContext) {
        cx.simulate_event(KeyUpEvent {
            keystroke: gpui::Keystroke::parse("space").unwrap(),
        });
    }

    fn selected(editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext) -> usize {
        editor.read_with(cx, |editor, _| {
            editor.board_in_any_pane().unwrap().selected.len()
        })
    }

    #[gpui::test]
    fn space_with_a_drag_moves_the_board_and_not_the_card_under_it(cx: &mut TestAppContext) {
        let (editor, cx, [board, ..]) = open_cities(cx);
        let cards_before = editor.read_with(cx, |editor, _| {
            editor.workspace.whiteboard(board).unwrap().elements.clone()
        });
        let before = camera(&editor, cx);
        assert_eq!(hand(&editor, cx), None);

        press_space(cx);
        assert_eq!(hand(&editor, cx), Some(CursorStyle::OpenHand));
        let start = center_of_card(0, cx);
        let end = start + point(px(60.), px(-40.));
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
        assert_eq!(hand(&editor, cx), Some(CursorStyle::ClosedHand));
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        assert_eq!(hand(&editor, cx), Some(CursorStyle::OpenHand), "still held");
        release_space(cx);
        assert_eq!(hand(&editor, cx), None);

        let after = camera(&editor, cx);
        assert_eq!(after.zoom, before.zoom);
        assert_eq!(after.origin.x, before.origin.x - 60.);
        assert_eq!(after.origin.y, before.origin.y + 40.);
        let cards_after = editor.read_with(cx, |editor, _| {
            editor.workspace.whiteboard(board).unwrap().elements.clone()
        });
        assert_eq!(cards_after, cards_before, "the card stayed in place");
        assert_eq!(selected(&editor, cx), 0, "nor was it selected");
    }

    #[gpui::test]
    fn space_types_a_space_in_a_text_being_typed(cx: &mut TestAppContext) {
        let (editor, cx, _) = open_cities(cx);
        editor.update(cx, |editor, cx| editor.start_renaming_whiteboard(cx));
        cx.simulate_input("Two");
        press_space(cx);
        cx.simulate_input(" ");
        cx.simulate_input("words");
        assert_eq!(hand(&editor, cx), None);
        let title = editor.read_with(cx, |editor, _| {
            editor.whiteboard_field().unwrap().text().to_string()
        });
        assert!(title.ends_with("Two words"), "{title}");
    }

    #[gpui::test]
    fn the_hand_goes_when_the_window_goes_to_the_back(cx: &mut TestAppContext) {
        let (editor, cx, _) = open_cities(cx);
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        press_space(cx);
        assert_eq!(hand(&editor, cx), Some(CursorStyle::OpenHand));
        // Its release happens in another app: never heard.
        cx.deactivate_window();
        assert_eq!(hand(&editor, cx), None);
    }

    #[gpui::test]
    fn a_drag_with_the_middle_button_moves_the_board(cx: &mut TestAppContext) {
        let (editor, cx, _) = open_cities(cx);
        let before = camera(&editor, cx);
        let start = center_of_card(1, cx);
        let end = start + point(px(-30.), px(25.));
        cx.simulate_mouse_down(start, MouseButton::Middle, Modifiers::none());
        cx.simulate_mouse_move(end, MouseButton::Middle, Modifiers::none());
        assert_eq!(hand(&editor, cx), Some(CursorStyle::ClosedHand));
        cx.simulate_mouse_up(end, MouseButton::Middle, Modifiers::none());
        assert_eq!(hand(&editor, cx), None);
        let after = camera(&editor, cx);
        assert_eq!(after.origin.x, before.origin.x + 30.);
        assert_eq!(after.origin.y, before.origin.y - 25.);
        assert_eq!(selected(&editor, cx), 0, "the card under it isn't taken");
    }
}
