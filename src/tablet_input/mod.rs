//! What a tablet's pen says, that the window's events leave out: how hard
//! it presses, how it is held, which of its ends touches (ADR 0103).
//!
//! A press of the pen reaches the app as a press of the mouse, whatever the
//! system. What it says besides is put aside here just before, in a
//! [`SharedPen`]; the whiteboard reads it when it draws.

use std::cell::Cell;
use std::rc::Rc;

use atelier_core::PenTilt;

/// What a pen says of itself at a point of a line. Nothing for a mouse.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PenTip {
    /// How hard it presses, from 0 to 1. `None` when the device doesn't say.
    pub pressure: Option<f32>,
    /// How it is held. `None` when the device doesn't say.
    pub tilt: Option<PenTilt>,
}

/// The pen as it is now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PenState {
    pub tip: PenTip,
    /// Whether it is turned on its eraser.
    pub erases: bool,
}

/// The pen as it is now, written by the system's side and read by the
/// whiteboard's.
pub type SharedPen = Rc<Cell<PenState>>;
