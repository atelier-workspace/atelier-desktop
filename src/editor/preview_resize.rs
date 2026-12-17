//! Resizing a whiteboard preview's frame by dragging its edges (ADR 0078).
//!
//! - On the pointer over the frame, the bottom edge changes its height, a
//!   side edge its width, and the corner below it both. A left-aligned (or
//!   full-width) frame has its right side, a right-aligned one its left side,
//!   and a centred one both sides, where the width changes twice as fast
//!   as the pointer moves so the frame stays in the middle.
//! - The frame follows the pointer, between the core's smallest and biggest
//!   frames, and never wider than the text. It is saved when the button is
//!   released (one undo step). Escape puts it back.
//! - Dragging a side of a full-width frame makes it a left-aligned frame of
//!   that width. A double click on an edge gives the frame back its default
//!   size, and keeps its alignment.

use atelier_core::{BlockId, EditKind, EmbedAlign, EmbedFrame};
use gpui::{
    AnyElement, Context, CursorStyle, MouseButton, MouseDownEvent, Pixels, Point, Window, canvas,
    div, prelude::*, px,
};

use super::Editor;
use crate::theme;

/// Thickness of an edge's strip, in pixels.
pub(super) const EDGE_THICKNESS: f32 = 8.;

/// Size of a corner's square, in pixels.
const CORNER_SIZE: f32 = 16.;

/// A side of the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    /// The frame's left edge.
    Left,
    /// The frame's right edge.
    Right,
}

/// What a press on the frame's edge drags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ResizeHandle {
    /// The bottom edge: the height.
    Bottom,
    /// A side edge: the width.
    Side(Side),
    /// The corner below a side: both.
    Corner(Side),
}

impl ResizeHandle {
    /// Its name in test selectors.
    fn name(self) -> &'static str {
        match self {
            Self::Bottom => "bottom",
            Self::Side(Side::Left) => "left",
            Self::Side(Side::Right) => "right",
            Self::Corner(Side::Left) => "corner-left",
            Self::Corner(Side::Right) => "corner-right",
        }
    }

    /// The side that changes the width, if this handle changes it.
    fn side(self) -> Option<Side> {
        match self {
            Self::Bottom => None,
            Self::Side(side) | Self::Corner(side) => Some(side),
        }
    }

    /// Whether it changes the height.
    fn changes_height(self) -> bool {
        !matches!(self, Self::Side(_))
    }

    /// The cursor over it.
    fn cursor(self) -> CursorStyle {
        match self {
            Self::Bottom => CursorStyle::ResizeUpDown,
            Self::Side(_) => CursorStyle::ResizeLeftRight,
            Self::Corner(Side::Right) => CursorStyle::ResizeUpLeftDownRight,
            Self::Corner(Side::Left) => CursorStyle::ResizeUpRightDownLeft,
        }
    }
}

/// The sides that get a handle, for a frame aligned as `align`.
pub(super) fn handle_sides(align: EmbedAlign) -> &'static [Side] {
    match align {
        EmbedAlign::Left | EmbedAlign::Full => &[Side::Right],
        EmbedAlign::Right => &[Side::Left],
        EmbedAlign::Centre => &[Side::Left, Side::Right],
    }
}

/// A frame's size when `handle` is dragged by `(moved_x, moved_y)` pixels
/// from `(start_width, start_height)`, within the core's limits and
/// `room` (the text's width).
fn dragged_size(
    handle: ResizeHandle,
    align: EmbedAlign,
    (start_width, start_height): (f32, f32),
    (moved_x, moved_y): (f32, f32),
    room: f32,
) -> (f32, f32) {
    let width = match handle.side() {
        Some(side) => {
            let direction = if side == Side::Right { 1. } else { -1. };
            let rate = if align == EmbedAlign::Centre { 2. } else { 1. };
            start_width + direction * rate * moved_x
        }
        None => start_width,
    };
    let height = if handle.changes_height() {
        start_height + moved_y
    } else {
        start_height
    };
    let smallest_width = f32::from(EmbedFrame::MIN_WIDTH);
    let biggest_width = room
        .min(f32::from(EmbedFrame::MAX_SIDE))
        .max(smallest_width);
    (
        width.clamp(smallest_width, biggest_width),
        height.clamp(
            f32::from(EmbedFrame::MIN_HEIGHT),
            f32::from(EmbedFrame::MAX_SIDE),
        ),
    )
}

/// A frame's edge being dragged.
#[derive(Clone, Copy, Debug)]
pub(super) struct PreviewResize {
    /// The preview block.
    block: BlockId,
    /// The edge held.
    handle: ResizeHandle,
    /// Where the mouse was pressed.
    start_mouse: Point<Pixels>,
    /// The frame saved when the drag started.
    start_frame: EmbedFrame,
    /// The frame's size as drawn when it started (a full-width frame is as
    /// wide as the text).
    start_size: (f32, f32),
    /// The widest it can be: the text's width.
    room: f32,
    /// Its size now.
    size: (f32, f32),
}

impl PreviewResize {
    /// The frame to show and save now. Dragging a side of a full-width
    /// frame makes it a left-aligned one, unless it is back to its width.
    fn frame(&self) -> EmbedFrame {
        let (width, height) = self.size;
        let width_changed = width != self.start_size.0;
        let align = if self.start_frame.align == EmbedAlign::Full
            && self.handle.side().is_some()
            && width_changed
        {
            EmbedAlign::Left
        } else {
            self.start_frame.align
        };
        let width = if self.start_frame.align == EmbedAlign::Full && !width_changed {
            self.start_frame.width
        } else {
            width.round() as u16
        };
        EmbedFrame {
            align,
            width,
            height: height.round() as u16,
        }
    }
}

impl Editor {
    /// The frame of the preview `block` as it is drawn: the one being
    /// dragged, or `saved`.
    pub(super) fn frame_being_drawn(&self, block: BlockId, saved: EmbedFrame) -> EmbedFrame {
        self.preview_resize
            .filter(|resize| resize.block == block)
            .map_or(saved, |resize| resize.frame())
    }

    /// The strips along the frame's edges and corners, to press and drag.
    /// Nothing in a read-only page.
    pub(super) fn render_resize_handles(
        &self,
        block: BlockId,
        block_index: usize,
        align: EmbedAlign,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if self.is_read_only() {
            return Vec::new();
        }
        let hover = theme::palette(cx).hover;
        let mut handles = vec![ResizeHandle::Bottom];
        handles.extend(
            handle_sides(align)
                .iter()
                .map(|&side| ResizeHandle::Side(side)),
        );
        handles.extend(
            handle_sides(align)
                .iter()
                .map(|&side| ResizeHandle::Corner(side)),
        );
        handles
            .into_iter()
            .map(|handle| {
                let name = handle.name();
                let strip = div()
                    .id((name, block_index))
                    .absolute()
                    .cursor(handle.cursor())
                    .hover(move |strip| strip.bg(hover))
                    .debug_selector(move || format!("preview-resize-{name}-{block_index}"));
                let strip = match handle {
                    ResizeHandle::Bottom => {
                        strip.left_0().right_0().bottom_0().h(px(EDGE_THICKNESS))
                    }
                    ResizeHandle::Side(Side::Left) => {
                        strip.left_0().top_0().bottom_0().w(px(EDGE_THICKNESS))
                    }
                    ResizeHandle::Side(Side::Right) => {
                        strip.right_0().top_0().bottom_0().w(px(EDGE_THICKNESS))
                    }
                    ResizeHandle::Corner(Side::Left) => {
                        strip.left_0().bottom_0().size(px(CORNER_SIZE))
                    }
                    ResizeHandle::Corner(Side::Right) => {
                        strip.right_0().bottom_0().size(px(CORNER_SIZE))
                    }
                };
                strip
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |editor, event: &MouseDownEvent, _, cx| {
                            // Not a click on the frame, which opens its board.
                            cx.stop_propagation();
                            editor.press_resize_handle(block, handle, event, cx);
                        }),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// A press on an edge: a double click gives the frame its default size,
    /// a single one starts a drag.
    fn press_resize_handle(
        &mut self,
        block: BlockId,
        handle: ResizeHandle,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let Some((block_index, _, _, saved)) = self.preview_block(block) else {
            return;
        };
        if event.click_count >= 2 {
            let default = EmbedFrame {
                align: saved.align,
                width: EmbedFrame::DEFAULT_WIDTH,
                height: EmbedFrame::DEFAULT_HEIGHT,
            };
            self.save_preview_frame(block, saved, default, cx);
            return;
        }
        let room = self.preview_room(block_index);
        let width = match saved.align {
            EmbedAlign::Full => room,
            _ => f32::from(saved.width).min(room),
        };
        let start_size = (width, f32::from(saved.height));
        self.close_fields(cx);
        self.preview_resize = Some(PreviewResize {
            block,
            handle,
            start_mouse: event.position,
            start_frame: saved,
            start_size,
            room,
            size: start_size,
        });
        cx.notify();
    }

    /// The mouse moved with the button held: the frame follows it.
    pub(super) fn update_preview_resize(&mut self, mouse: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(resize) = &mut self.preview_resize else {
            return;
        };
        let moved = (
            f32::from(mouse.x - resize.start_mouse.x),
            f32::from(mouse.y - resize.start_mouse.y),
        );
        resize.size = dragged_size(
            resize.handle,
            resize.start_frame.align,
            resize.start_size,
            moved,
            resize.room,
        );
        cx.notify();
    }

    /// The button was released: saves the frame as one undo step. Returns
    /// `false` when no frame was being dragged.
    pub(super) fn finish_preview_resize(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(resize) = self.preview_resize.take() else {
            return false;
        };
        cx.notify();
        self.save_preview_frame(resize.block, resize.start_frame, resize.frame(), cx);
        true
    }

    /// Escape: the frame goes back to its saved size.
    pub(super) fn cancel_preview_resize(&mut self, cx: &mut Context<Self>) -> bool {
        if self.preview_resize.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// Saves `frame` for the preview `block`, as one undo step, unless it is
    /// the frame it already has.
    fn save_preview_frame(
        &mut self,
        block: BlockId,
        saved: EmbedFrame,
        frame: EmbedFrame,
        cx: &mut Context<Self>,
    ) {
        if frame == saved {
            return;
        }
        self.start_undo_step(EditKind::Other);
        let page = self.pane.shown_page;
        self.workspace.set_embed_frame(page, block, frame);
        cx.notify();
    }

    /// While an edge is held: its resize cursor over the whole window, so it
    /// stays when the pointer leaves the strip.
    pub(super) fn render_preview_resize_cursor(&self) -> Option<impl IntoElement> {
        let cursor = self.preview_resize?.handle.cursor();
        Some(
            div()
                .debug_selector(|| "preview-resize-cursor".to_string())
                .absolute()
                .size_full()
                .child(
                    canvas(
                        |_, _, _| {},
                        move |_, _, window: &mut Window, _| {
                            window.set_window_cursor_style(cursor);
                        },
                    )
                    .size_full(),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: (f32, f32) = (560., 320.);

    #[test]
    fn the_bottom_edge_changes_only_the_height() {
        let (width, height) = dragged_size(
            ResizeHandle::Bottom,
            EmbedAlign::Full,
            START,
            (90., 40.),
            660.,
        );
        assert_eq!((width, height), (560., 360.));
    }

    #[test]
    fn a_right_edge_follows_the_pointer_and_a_left_edge_goes_the_other_way() {
        let right = ResizeHandle::Side(Side::Right);
        let left = ResizeHandle::Side(Side::Left);
        assert_eq!(
            dragged_size(right, EmbedAlign::Left, START, (-100., 0.), 660.).0,
            460.
        );
        assert_eq!(
            dragged_size(left, EmbedAlign::Right, START, (-80., 0.), 660.).0,
            640.
        );
    }

    #[test]
    fn a_centred_frame_changes_twice_as_fast_to_stay_in_the_middle() {
        let right = ResizeHandle::Side(Side::Right);
        assert_eq!(
            dragged_size(right, EmbedAlign::Centre, START, (-50., 0.), 660.).0,
            460.
        );
    }

    #[test]
    fn the_size_stays_between_the_cores_limits_and_the_texts_width() {
        let corner = ResizeHandle::Corner(Side::Right);
        let (width, height) = dragged_size(corner, EmbedAlign::Left, START, (-900., -900.), 660.);
        assert_eq!((width, height), (160., 120.));
        let (width, height) = dragged_size(corner, EmbedAlign::Left, START, (900., 9_000.), 660.);
        assert_eq!((width, height), (660., 4_000.));
    }

    #[test]
    fn a_text_narrower_than_the_smallest_frame_does_not_break_the_limits() {
        let right = ResizeHandle::Side(Side::Right);
        let (width, _) = dragged_size(right, EmbedAlign::Left, START, (50., 0.), 100.);
        assert_eq!(width, 160.);
    }

    #[test]
    fn a_full_width_frame_becomes_a_left_one_once_its_width_changes() {
        let mut resize = PreviewResize {
            block: BlockId::new(),
            handle: ResizeHandle::Side(Side::Right),
            start_mouse: Point::default(),
            start_frame: EmbedFrame::default(),
            start_size: (660., 320.),
            room: 660.,
            size: (660., 320.),
        };
        assert_eq!(resize.frame(), EmbedFrame::default());
        resize.size = (400., 320.);
        assert_eq!(
            resize.frame(),
            EmbedFrame {
                align: EmbedAlign::Left,
                width: 400,
                height: 320
            }
        );
        // Height only: it stays full width.
        resize.handle = ResizeHandle::Bottom;
        resize.size = (660., 500.);
        assert_eq!(resize.frame().align, EmbedAlign::Full);
        assert_eq!(resize.frame().height, 500);
    }
}
