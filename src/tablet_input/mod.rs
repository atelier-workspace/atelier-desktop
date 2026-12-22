//! What a tablet's pen and fingers say, that the window's events leave out:
//! how hard the pen presses, how it is held, which of its ends touches, and
//! the fingers on a touch screen (ADR 0103).
//!
//! The whiteboards' tablet mode turns it on ([`TabletInput::start`]) and
//! off (by dropping it). Meanwhile, each press or move of the pen reaches
//! the app as one of the mouse, and what it says besides is in a
//! [`SharedPen`], which the whiteboard reads when it draws.
//!
//! - **macOS**: the system already makes a mouse of a graphics tablet's pen.
//!   `macos` only reads the pressure, the tilt and the eraser of its events.
//! - **Linux, with Wayland**: `wayland` listens to the pen and to the touch
//!   screen itself; `router` makes the window's events from them, with the
//!   gestures of the fingers and the rejection of the palm.
//! - **Elsewhere** (X11, Windows): the pen stays the mouse the system makes
//!   of it, without pressure; the lines follow the speed of the hand.

#[cfg(target_os = "macos")]
mod macos;
// Its rules are tested on every system.
#[cfg(any(target_os = "linux", test))]
mod router;
#[cfg(target_os = "linux")]
mod wayland;

use std::cell::Cell;
use std::rc::Rc;

use atelier_core::PenTilt;
use gpui::{App, Pixels, Point, Window};

/// What a pen says of itself at a point of a line. Nothing for a mouse.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PenTip {
    /// How hard it presses, from 0 to 1. `None` when the device doesn't say.
    pub pressure: Option<f32>,
    /// How it is held. `None` when the device doesn't say.
    pub tilt: Option<PenTilt>,
}

/// What makes the window's event being handled: a mouse by default.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PenState {
    pub tip: PenTip,
    /// Whether it is a pen that erases: turned on its eraser, or with its
    /// button held.
    pub erases: bool,
    /// Whether it is a finger: it never writes.
    pub is_finger: bool,
}

/// The pen as it is now, written by the system's side and read by the
/// whiteboard's.
pub type SharedPen = Rc<Cell<PenState>>;

/// Listens to the pen and the fingers for a window, until it is dropped.
pub struct TabletInput {
    #[cfg(target_os = "macos")]
    _monitor: Option<macos::PenMonitor>,
    #[cfg(target_os = "linux")]
    _listening: Option<gpui::Task<()>>,
}

impl TabletInput {
    /// Starts listening for `window`, writing in `pen`. `finger_grabs` says
    /// whether a finger moving from a place drags what is there, instead of
    /// scrolling.
    #[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
    pub fn start(
        pen: SharedPen,
        finger_grabs: impl Fn(Point<Pixels>, &App) -> bool + 'static,
        window: &Window,
        cx: &App,
    ) -> Self {
        Self {
            // The tests have no window of the system.
            #[cfg(target_os = "macos")]
            _monitor: if cfg!(test) {
                None
            } else {
                macos::PenMonitor::start(pen)
            },
            #[cfg(target_os = "linux")]
            _listening: wayland::listen(pen, finger_grabs, window, cx),
        }
    }
}

/// How a pen leaning by `right` and `down` degrees, away from upright, is
/// held.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn tilt_from_degrees(right: f32, down: f32) -> PenTilt {
    use std::f32::consts::{FRAC_PI_2, PI, TAU};
    let lean = |degrees: f32| degrees.clamp(-89., 89.).to_radians().tan();
    let (right, down) = (lean(right), lean(down));
    let altitude = FRAC_PI_2 - right.hypot(down).atan();
    let azimuth = (down.atan2(right) + PI) / TAU;
    PenTilt {
        altitude: (altitude / FRAC_PI_2 * 65535.).round() as u16,
        azimuth: (azimuth * 65535.).round() as u16,
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use super::*;

    #[test]
    fn a_pen_upright_has_the_greatest_altitude() {
        assert_eq!(tilt_from_degrees(0., 0.).altitude, 65535);
        let leaning = tilt_from_degrees(45., 0.);
        assert!((i32::from(leaning.altitude) - 32768).abs() <= 1);
    }

    #[test]
    fn the_azimuth_turns_clockwise_from_the_left() {
        let quarter_turns =
            |right: f32, down: f32| f32::from(tilt_from_degrees(right, down).azimuth) / 65535. * 4.;
        assert!((quarter_turns(0., -30.) - 1.).abs() < 0.01, "up");
        assert!((quarter_turns(30., 0.) - 2.).abs() < 0.01, "right");
        assert!((quarter_turns(0., 30.) - 3.).abs() < 0.01, "down");
    }
}
