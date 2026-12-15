//! Haptic feedback: the small "clicks" a Force Touch trackpad plays under
//! the finger (ADR 0034 in the docs repository).
//!
//! The app plays one when something snaps into place under the pointer:
//!
//! - [`HapticFeedback::Alignment`]: while dragging (blocks, pages of the
//!   sidebar, a board's cards, a table's rows), each time the blue drop line
//!   or the lit-up drop target moves to a new place, and each time the end
//!   of a whiteboard's arrow snaps to another dot;
//! - [`HapticFeedback::Navigation`]: when a trackpad swipe is armed, so
//!   that lifting the fingers goes back or forward (see
//!   `editor::navigation_gestures`);
//! - [`HapticFeedback::GridStep`]: when zooming a whiteboard changes how
//!   far apart its dots are, the lightest of the three.
//!
//! Only macOS plays them, and only on a Force Touch trackpad, while a finger
//! touches it, with "Force Click and haptic feedback" on in the system
//! settings: macOS decides, and does nothing otherwise. Linux has no such
//! feedback, so there the calls do nothing.
//!
//! The code asks for feedback through [`perform`]; what plays it is a
//! [`HapticPerformer`] kept in GPUI's globals ([`Haptics`]). The app installs
//! the system's one at launch ([`install_system_haptics`]); the UI tests
//! install a [`HapticRecorder`] instead, which writes the requests down so a
//! test can check them. Without any, nothing plays.

use std::rc::Rc;

use gpui::{App, Global};

/// A kind of haptic feedback the app asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HapticFeedback {
    /// Something lined up under the pointer: a drop line or drop target
    /// moved to a new place during a drag.
    Alignment,
    /// A swipe is armed: lifting the fingers now goes back or forward to
    /// another document.
    Navigation,
    /// Zooming a whiteboard changed the spacing of its dots: a step of
    /// the zoom, felt lightly so that a long pinch doesn't rattle.
    GridStep,
}

/// What plays haptic feedback: the system's trackpad in the app, a
/// recorder in the tests.
pub trait HapticPerformer {
    /// Plays `feedback` now, or does nothing when the device can't.
    fn perform(&self, feedback: HapticFeedback);
}

/// The [`HapticPerformer`] of the app, kept in GPUI's globals.
pub struct Haptics(Rc<dyn HapticPerformer>);

impl Global for Haptics {}

/// Asks for `feedback`. Does nothing when no performer is installed (in
/// most UI tests).
pub fn perform(feedback: HapticFeedback, cx: &App) {
    if let Some(haptics) = cx.try_global::<Haptics>() {
        haptics.0.perform(feedback);
    }
}

/// Plays [`HapticFeedback::Alignment`] when a drag's drop target moved to a
/// new place: `after` is a target and differs from `before`. Nothing when
/// the target stays where it was, or when there is no target any more
/// (the line disappears silently).
pub fn tick_on_new_drop_target<Target: PartialEq>(
    before: &Option<Target>,
    after: &Option<Target>,
    cx: &App,
) {
    if after.is_some() && after != before {
        perform(HapticFeedback::Alignment, cx);
    }
}

/// Installs `performer` as the one that plays the app's feedback.
pub fn install(performer: Rc<dyn HapticPerformer>, cx: &mut App) {
    cx.set_global(Haptics(performer));
}

/// Installs the system's haptic feedback: the trackpad's on macOS,
/// nothing elsewhere.
pub fn install_system_haptics(cx: &mut App) {
    install(Rc::new(SystemHaptics), cx);
}

/// The system's haptic feedback.
struct SystemHaptics;

#[cfg(target_os = "macos")]
impl HapticPerformer for SystemHaptics {
    fn perform(&self, feedback: HapticFeedback) {
        use objc2_app_kit::{
            NSHapticFeedbackManager, NSHapticFeedbackPattern, NSHapticFeedbackPerformanceTime,
            NSHapticFeedbackPerformer,
        };
        // "Alignment" is the pattern macOS plays when an object snaps to a
        // guide; "level change" the one for a step, such as a new page.
        let pattern = match feedback {
            HapticFeedback::Alignment => NSHapticFeedbackPattern::Alignment,
            HapticFeedback::Navigation => NSHapticFeedbackPattern::LevelChange,
            // "Generic", the softest pattern.
            HapticFeedback::GridStep => NSHapticFeedbackPattern::Generic,
        };
        NSHapticFeedbackManager::defaultPerformer()
            .performFeedbackPattern_performanceTime(pattern, NSHapticFeedbackPerformanceTime::Now);
    }
}

#[cfg(not(target_os = "macos"))]
impl HapticPerformer for SystemHaptics {
    fn perform(&self, _: HapticFeedback) {}
}

/// Writes down the feedback the app asks for, for the UI tests.
#[cfg(test)]
#[derive(Default)]
pub struct HapticRecorder {
    played: std::cell::RefCell<Vec<HapticFeedback>>,
}

#[cfg(test)]
impl HapticRecorder {
    /// Installs a new recorder in `cx` and returns it, to read later.
    pub fn install(cx: &mut gpui::TestAppContext) -> Rc<Self> {
        let recorder = Rc::new(Self::default());
        let performer: Rc<dyn HapticPerformer> = recorder.clone();
        cx.update(|cx| install(performer, cx));
        recorder
    }

    /// The feedback asked for so far, oldest first.
    pub fn played(&self) -> Vec<HapticFeedback> {
        self.played.borrow().clone()
    }

    /// Forgets the feedback asked for so far.
    pub fn clear(&self) {
        self.played.borrow_mut().clear();
    }
}

#[cfg(test)]
impl HapticPerformer for HapticRecorder {
    fn perform(&self, feedback: HapticFeedback) {
        self.played.borrow_mut().push(feedback);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn asking_for_feedback_without_a_performer_does_nothing(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| perform(HapticFeedback::Alignment, cx));
    }

    #[gpui::test]
    fn the_recorder_writes_down_each_request_in_order(cx: &mut gpui::TestAppContext) {
        let recorder = HapticRecorder::install(cx);
        cx.update(|cx| {
            perform(HapticFeedback::Alignment, cx);
            perform(HapticFeedback::Navigation, cx);
        });
        assert_eq!(
            recorder.played(),
            [HapticFeedback::Alignment, HapticFeedback::Navigation]
        );
    }
}
