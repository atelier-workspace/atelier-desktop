//! Showing a block just placed in the page (an image or a file dropped or
//! pasted): when it isn't wholly in view, the page scrolls so that it sits
//! a little below the top of the view, a few lines of what is above it
//! still showing. A block already in view leaves the page where it is.
//!
//! An image only takes its height once decoded, so the reveal follows the
//! block for a short while after it was placed.

use std::time::{Duration, Instant};

use atelier_core::BlockId;
use gpui::{Pixels, Window, px};

use super::Editor;

/// The room left above a revealed block, so the text before it shows.
const ROOM_ABOVE: f32 = 96.;

/// How long the reveal follows the block while it takes its height.
const FOLLOW_FOR: Duration = Duration::from_millis(600);

/// A block to bring into view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PlacedReveal {
    block: BlockId,
    /// When it was asked; the reveal ends [`FOLLOW_FOR`] later.
    asked: Instant,
    /// Whether the block was out of view when first drawn: only then does
    /// the page scroll. `None` until it is first drawn.
    scrolls: Option<bool>,
}

impl Editor {
    /// Asks the page to show `block` once it is drawn.
    pub(super) fn reveal_placed_block(&mut self, block: BlockId) {
        self.pane.reveal_caret = false;
        self.pane.placed_reveal = Some(PlacedReveal {
            block,
            asked: Instant::now(),
            scrolls: None,
        });
    }

    /// One frame of the reveal: scrolls the page so the block's top sits
    /// [`ROOM_ABOVE`] below the view's top, while it is followed.
    pub(super) fn advance_placed_block_reveal(&mut self, window: &mut Window) {
        let Some(mut reveal) = self.pane.placed_reveal else {
            return;
        };
        let Some(block_index) = self
            .page()
            .blocks
            .iter()
            .position(|block| block.id == reveal.block)
        else {
            self.pane.placed_reveal = None;
            return;
        };
        if reveal.asked.elapsed() > FOLLOW_FOR {
            self.pane.placed_reveal = None;
            return;
        }
        window.request_animation_frame();
        let visible = self.pane.block_list.viewport_bounds();
        let Some(bounds) = self.pane.block_list.bounds_for_item(block_index) else {
            // Not drawn yet (far below): bring it in first.
            if reveal.scrolls != Some(false) {
                self.pane.block_list.scroll_to_reveal_item(block_index);
                reveal.scrolls = Some(true);
            }
            self.pane.placed_reveal = Some(reveal);
            return;
        };
        let scrolls = *reveal.scrolls.get_or_insert_with(|| {
            bounds.top() < visible.top() || bounds.bottom() > visible.bottom()
        });
        if scrolls {
            let wished_top: Pixels = visible.top() + px(ROOM_ABOVE);
            let distance = bounds.top() - wished_top;
            if distance.abs() > px(1.) {
                self.pane.block_list.scroll_by(distance);
            }
        }
        self.pane.placed_reveal = Some(reveal);
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{BlockKind, Caret};
    use gpui::{TestAppContext, px};

    use super::ROOM_ABOVE;
    use crate::editor::test_support::open_editor;

    /// Draws a few frames, as the app does while the reveal follows the
    /// block (the test window doesn't run animation frames by itself).
    fn draw_frames(editor: &gpui::Entity<crate::editor::Editor>, cx: &mut gpui::VisualTestContext) {
        for _ in 0..4 {
            editor.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
        }
    }

    fn long_page() -> Vec<(BlockKind, &'static str, usize)> {
        let mut blocks = vec![(BlockKind::Title, "T", 0)];
        blocks.extend((0..80).map(|_| (BlockKind::Paragraph, "a line of text", 0)));
        blocks
    }

    #[gpui::test]
    fn a_block_placed_out_of_view_sits_a_little_below_the_top(cx: &mut TestAppContext) {
        let blocks = long_page();
        let (editor, cx) = open_editor(cx, &blocks, Caret::new(1, 0));
        cx.run_until_parked();
        editor.update(cx, |editor, _| {
            let block = editor.page().blocks[40].id;
            editor.reveal_placed_block(block);
        });
        draw_frames(&editor, cx);
        editor.read_with(cx, |editor, _| {
            let visible = editor.pane.block_list.viewport_bounds();
            let placed = editor.pane.block_list.bounds_for_item(40).expect("drawn");
            let room = placed.top() - visible.top();
            assert!(
                (room - px(ROOM_ABOVE)).abs() <= px(2.),
                "room above: {room:?}"
            );
        });
    }

    #[gpui::test]
    fn a_block_placed_in_view_leaves_the_page_where_it_is(cx: &mut TestAppContext) {
        let blocks = long_page();
        let (editor, cx) = open_editor(cx, &blocks, Caret::new(1, 0));
        cx.run_until_parked();
        let scroll_top =
            editor.read_with(cx, |editor, _| editor.pane.block_list.logical_scroll_top());
        editor.update(cx, |editor, _| {
            let block = editor.page().blocks[3].id;
            editor.reveal_placed_block(block);
        });
        draw_frames(&editor, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.block_list.logical_scroll_top(), scroll_top);
        });
    }
}
