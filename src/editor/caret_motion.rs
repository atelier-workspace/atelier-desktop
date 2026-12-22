//! How the cursor moves and blinks.
//!
//! - **Blink**: the cursor stays solid while the user types or moves it,
//!   then blinks with soft fades rather than switching on and off. Frames
//!   are only drawn during the fades and the glide; between them, a timer
//!   wakes the editor when the next fade starts, so a still cursor costs
//!   nothing.
//! - **Glide**: when it goes to another block, the cursor slides from
//!   where it was drawn to its new place instead of jumping, as in some
//!   code editors. Moves inside a block (typing, Left, Right) stay
//!   instant: a glide there would lag behind the typing.
//! - **In a field** (a search, a cell, a text on a whiteboard), the cursor
//!   blinks the same way, without gliding ([`FieldCaretMotion`]). One
//!   [`CaretBlink`] sets the pace of them all.
//! - **Look**: inside inline code (see `code_edges`), the cursor takes the
//!   code's color and is a little wider, so the user sees where typing
//!   goes.
//!
//! The timing rules are plain functions of time ([`blink_opacity`],
//! [`glide_progress`]), tested on their own.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use atelier_core::Caret;
use gpui::{Bounds, Context, Pixels, Point, Task, Window};

use super::Editor;
use super::text_field::TextField;
use crate::theme;

/// The cursor as it was last painted: its block and where, in the window.
/// Written while painting, read by the next frame to start a glide.
pub(super) type PaintedCaret = Rc<Cell<Option<(usize, Bounds<Pixels>)>>>;

/// What the cursor does between frames.
#[derive(Default)]
pub(super) struct CaretMotion {
    /// The cursor seen in the last frame: a change restarts the blink, and
    /// a change of block starts a glide.
    seen_caret: Option<Caret>,
    blink: CaretBlink,
    /// The glide in progress: where it started, and when.
    glide: Option<(Point<Pixels>, Instant)>,
    /// Where the cursor was painted last.
    pub(super) painted: PaintedCaret,
}

/// How the cursor is drawn in one frame.
#[derive(Clone, Copy, Debug)]
pub(super) struct CaretLook {
    /// 1 fully drawn, 0 hidden.
    pub(super) opacity: f32,
    /// Where it comes from, and how far along the glide is (0 to 1).
    pub(super) glide: Option<(Point<Pixels>, f32)>,
    /// Inside inline code: drawn in the code's color, wider.
    pub(super) is_in_code: bool,
}

/// How visible the cursor is `since_activity` after it last moved: solid
/// at first, then a cycle of on, fade out, off, fade in.
fn blink_opacity(since_activity: Duration) -> f32 {
    let solid = Duration::from_millis(theme::CARET_SOLID_AFTER_ACTIVITY_MS);
    let Some(in_blink) = since_activity.checked_sub(solid) else {
        return 1.;
    };
    let on = theme::CARET_BLINK_ON_MS as f32;
    let fade = theme::CARET_BLINK_FADE_MS as f32;
    let off = theme::CARET_BLINK_OFF_MS as f32;
    let period = on + fade + off + fade;
    let phase = in_blink.as_millis() as f32 % period;
    if phase < on {
        1.
    } else if phase < on + fade {
        1. - smooth((phase - on) / fade)
    } else if phase < on + fade + off {
        0.
    } else {
        smooth((phase - on - fade - off) / fade)
    }
}

/// How long until the cursor's look changes again, `since_activity` after
/// it last moved: zero while it fades (a frame is needed now), otherwise
/// the time until the next fade starts.
fn until_next_fade(since_activity: Duration) -> Duration {
    let solid = Duration::from_millis(theme::CARET_SOLID_AFTER_ACTIVITY_MS);
    let Some(in_blink) = since_activity.checked_sub(solid) else {
        return solid - since_activity + Duration::from_millis(theme::CARET_BLINK_ON_MS);
    };
    let on = theme::CARET_BLINK_ON_MS;
    let fade = theme::CARET_BLINK_FADE_MS;
    let off = theme::CARET_BLINK_OFF_MS;
    let period = on + fade + off + fade;
    let phase = in_blink.as_millis() as u64 % period;
    let fade_out_start = on;
    let fade_in_start = on + fade + off;
    let is_fading = (fade_out_start..fade_out_start + fade).contains(&phase)
        || (fade_in_start..period).contains(&phase);
    let wait = if is_fading {
        0
    } else if phase < fade_out_start {
        fade_out_start - phase
    } else {
        fade_in_start - phase
    };
    Duration::from_millis(wait)
}

/// How far a glide is, `elapsed` after it started: 0 to 1, easing out (fast
/// at first, gentle on arrival). `None` once it is over.
pub(super) fn glide_progress(elapsed: Duration) -> Option<f32> {
    let duration = Duration::from_millis(theme::CARET_GLIDE_MS);
    if elapsed >= duration {
        return None;
    }
    let linear = elapsed.as_secs_f32() / duration.as_secs_f32();
    Some(1. - (1. - linear).powi(3))
}

/// An S-shaped ease, for fades that start and end softly.
fn smooth(linear: f32) -> f32 {
    let linear = linear.clamp(0., 1.);
    linear * linear * (3. - 2. * linear)
}

/// The blink of one cursor, wherever it is: in a page, in a field, on a
/// whiteboard, in the onboarding. They all go at the same pace.
#[derive(Default)]
pub(crate) struct CaretBlink {
    /// When the cursor last moved, or text was typed: it starts over from
    /// solid.
    last_activity: Option<Instant>,
    /// Wakes the window when the next fade starts.
    timer: Option<Task<()>>,
}

impl CaretBlink {
    /// Shows the cursor solid again, as after any move.
    pub(crate) fn restart(&mut self, now: Instant) {
        self.last_activity = Some(now);
    }

    fn since_activity(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.last_activity.unwrap_or(now))
    }

    /// Called once per frame drawing the cursor: how opaque it is at `now`.
    /// Asks for what the next change of its look needs: a frame while it
    /// fades (or `is_moving`), a timer otherwise. `find` gives this blink
    /// back from the view `V` that draws it.
    pub(crate) fn advance<V: 'static>(
        &mut self,
        now: Instant,
        is_moving: bool,
        find: fn(&mut V) -> &mut CaretBlink,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> f32 {
        let since_activity = self.since_activity(now);
        let wait = until_next_fade(since_activity);
        if is_moving || wait.is_zero() {
            window.request_animation_frame();
            self.timer = None;
        } else if self.timer.is_none() {
            self.timer = Some(cx.spawn(async move |view, cx| {
                cx.background_executor().timer(wait).await;
                view.update(cx, |view, cx| {
                    find(view).timer = None;
                    cx.notify();
                })
                .ok();
            }));
        }
        blink_opacity(since_activity)
    }
}

/// The cursor of the field that has the keyboard.
#[derive(Default)]
pub(super) struct FieldCaretMotion {
    /// The field as it was in the last frame: a change (typing, a move)
    /// restarts the blink.
    seen_field: Option<TextField>,
    blink: CaretBlink,
}

impl FieldCaretMotion {
    /// Restarts the blink when `field` changed since the last frame.
    fn notice(&mut self, field: &TextField, now: Instant) {
        let mut seen = field.clone();
        seen.set_caret_opacity(1.);
        if self.seen_field.as_ref() != Some(&seen) {
            self.seen_field = Some(seen);
            self.blink.restart(now);
        }
    }
}

impl Editor {
    /// Called once per frame, before the fields are drawn: blinks the cursor
    /// of the one that has the keyboard. Without a field, nothing is kept
    /// running.
    pub(super) fn advance_field_caret(
        &mut self,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut motion = std::mem::take(&mut self.field_caret_motion);
        if let Some(field) = self.focused_field_mut() {
            motion.notice(field, now);
            let find: fn(&mut Self) -> &mut CaretBlink =
                |editor| &mut editor.field_caret_motion.blink;
            let opacity = motion.blink.advance(now, false, find, window, cx);
            field.set_caret_opacity(opacity);
            self.field_caret_motion = motion;
        }
    }

    /// Called once per frame, before the blocks are drawn: notices a moved
    /// cursor, starts a glide when it changed block, and asks for the
    /// frames (or the timer) the blink and the glide need. Returns how the
    /// cursor is drawn in this frame.
    pub(super) fn advance_caret_motion(
        &mut self,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> CaretLook {
        let caret = self.pane.caret;
        let motion = &mut self.pane.caret_motion;
        if motion.seen_caret != Some(caret) {
            let changed_block = motion
                .seen_caret
                .is_some_and(|seen| seen.block != caret.block);
            if changed_block && let Some((_, painted_at)) = motion.painted.get() {
                motion.glide = Some((painted_at.origin, now));
            }
            motion.seen_caret = Some(caret);
            motion.blink.restart(now);
        }
        let glide = motion.glide.and_then(|(from, started)| {
            glide_progress(now.saturating_duration_since(started)).map(|progress| (from, progress))
        });
        if glide.is_none() {
            motion.glide = None;
        }

        let find: fn(&mut Self) -> &mut CaretBlink = |editor| &mut editor.pane.caret_motion.blink;
        let opacity = motion.blink.advance(now, glide.is_some(), find, window, cx);

        CaretLook {
            opacity,
            glide,
            is_in_code: self.caret_is_in_code(),
        }
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::BlockKind;
    use gpui::TestAppContext;

    use super::*;
    use crate::editor::test_support::open_editor;

    fn millis(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    #[test]
    fn the_cursor_stays_solid_right_after_moving() {
        assert_eq!(blink_opacity(millis(0)), 1.);
        assert_eq!(
            blink_opacity(millis(theme::CARET_SOLID_AFTER_ACTIVITY_MS - 1)),
            1.
        );
    }

    #[test]
    fn the_cursor_of_a_field_blinks_until_something_is_typed() {
        let mut motion = FieldCaretMotion::default();
        let start = Instant::now();
        let off_middle = millis(
            theme::CARET_SOLID_AFTER_ACTIVITY_MS
                + theme::CARET_BLINK_ON_MS
                + theme::CARET_BLINK_FADE_MS
                + theme::CARET_BLINK_OFF_MS / 2,
        );
        let mut field = TextField::new("Kyoto");
        let mut opacity_at = |field: &TextField, now: Instant| {
            motion.notice(field, now);
            blink_opacity(motion.blink.since_activity(now))
        };
        assert_eq!(opacity_at(&field, start), 1.);
        assert_eq!(opacity_at(&field, start + off_middle), 0.);
        field.set_caret_opacity(0.);
        assert_eq!(opacity_at(&field, start + off_middle), 0., "still off");
        field.replace(None, "s", false);
        assert_eq!(opacity_at(&field, start + off_middle), 1.);
    }

    #[test]
    fn then_it_fades_out_and_back_in() {
        let blink_start = theme::CARET_SOLID_AFTER_ACTIVITY_MS;
        let fade_out_middle =
            blink_start + theme::CARET_BLINK_ON_MS + theme::CARET_BLINK_FADE_MS / 2;
        let off_middle = blink_start
            + theme::CARET_BLINK_ON_MS
            + theme::CARET_BLINK_FADE_MS
            + theme::CARET_BLINK_OFF_MS / 2;
        let half_visible = blink_opacity(millis(fade_out_middle));
        assert!(half_visible > 0.1 && half_visible < 0.9, "{half_visible}");
        assert_eq!(blink_opacity(millis(off_middle)), 0.);
    }

    #[test]
    fn frames_are_only_needed_during_fades() {
        assert!(!until_next_fade(millis(0)).is_zero(), "a timer waits");
        let blink_start = theme::CARET_SOLID_AFTER_ACTIVITY_MS;
        let in_fade = blink_start + theme::CARET_BLINK_ON_MS + 1;
        assert!(until_next_fade(millis(in_fade)).is_zero());
    }

    #[test]
    fn a_glide_eases_out_and_ends() {
        let start = glide_progress(millis(0)).unwrap();
        let middle = glide_progress(millis(theme::CARET_GLIDE_MS / 2)).unwrap();
        assert_eq!(start, 0.);
        assert!(middle > 0.5, "fast at first: {middle}");
        assert_eq!(glide_progress(millis(theme::CARET_GLIDE_MS)), None);
    }

    #[gpui::test]
    fn going_to_another_block_glides_but_typing_does_not(cx: &mut TestAppContext) {
        let page = [
            (BlockKind::Title, "T", 0),
            (BlockKind::Paragraph, "one", 0),
            (BlockKind::Paragraph, "two", 0),
        ];
        let (editor, cx) = open_editor(cx, &page, Caret::new(1, 3));
        cx.run_until_parked();
        // Opening the page put the cursor in block 1: let that glide end.
        editor.update(cx, |editor, _| editor.pane.caret_motion.glide = None);
        cx.simulate_input("s");
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert!(editor.pane.caret_look.glide.is_none())
        });
        cx.simulate_keystrokes("down");
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert!(editor.pane.caret_look.glide.is_some(), "gliding");
            let (block, _) = editor.pane.caret_motion.painted.get().unwrap();
            assert_eq!(block, 2, "drawn in its new block");
        });
    }
}
