//! The pen of a graphics tablet on macOS.
//!
//! The system moves the mouse with the pen: its events already reach the
//! window. This reads what they say besides, just before the window handles
//! them, and changes nothing to them.

use std::cell::Cell;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventSubtype, NSEventType, NSPointingDeviceType};

use super::{PenState, PenTip, SharedPen, tilt_from_degrees};

/// How far a pen leans when the system says 1, in degrees: the most that
/// tablets measure.
const FULL_TILT: f32 = 60.;

/// Reads the app's events of the mouse until it is dropped.
pub(super) struct PenMonitor {
    monitor: Retained<AnyObject>,
    /// Whether the system merged the moves of the mouse before.
    merged_moves: bool,
}

impl PenMonitor {
    /// Starts reading. `None` when the system refuses.
    pub(super) fn start(pen: SharedPen) -> Option<Self> {
        // Said when the pen comes near, not with each of its points.
        let is_eraser = Cell::new(false);
        let read = RcBlock::new(move |event: NonNull<NSEvent>| {
            // SAFETY: the system gives a valid event for the time of the call.
            read_event(unsafe { event.as_ref() }, &is_eraser, &pen);
            event.as_ptr()
        });
        let events = NSEventMask::LeftMouseDown
            | NSEventMask::LeftMouseDragged
            | NSEventMask::LeftMouseUp
            | NSEventMask::MouseMoved
            | NSEventMask::TabletProximity;
        // SAFETY: the block returns the event it was given.
        let monitor =
            unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(events, &read) }?;
        // Every point of the pen counts for a smooth line, not only the last
        // one of each frame.
        let merged_moves = NSEvent::isMouseCoalescingEnabled();
        NSEvent::setMouseCoalescingEnabled(false);
        Some(Self {
            monitor,
            merged_moves,
        })
    }
}

impl Drop for PenMonitor {
    fn drop(&mut self) {
        NSEvent::setMouseCoalescingEnabled(self.merged_moves);
        // SAFETY: it is what `addLocalMonitor…` returned, removed once.
        unsafe { NSEvent::removeMonitor(&self.monitor) };
    }
}

/// Puts in `pen` what `event` says of it: nothing for a real mouse.
fn read_event(event: &NSEvent, is_eraser: &Cell<bool>, pen: &SharedPen) {
    // An event may only be asked what its type has.
    let is_proximity = event.r#type() == NSEventType::TabletProximity;
    if is_proximity || event.subtype() == NSEventSubtype::TabletProximity {
        is_eraser.set(
            event.isEnteringProximity()
                && event.pointingDeviceType() == NSPointingDeviceType::Eraser,
        );
    }
    if is_proximity {
        return;
    }
    if event.subtype() != NSEventSubtype::TabletPoint {
        return pen.set(PenState::default());
    }
    let tilt = event.tilt();
    pen.set(PenState {
        tip: PenTip {
            pressure: Some(event.pressure()),
            // The system counts upwards.
            tilt: Some(tilt_from_degrees(
                tilt.x as f32 * FULL_TILT,
                -tilt.y as f32 * FULL_TILT,
            )),
        },
        erases: is_eraser.get(),
        is_finger: false,
    });
}
