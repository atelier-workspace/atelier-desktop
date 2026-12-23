//! The atelier of this computer (ADR 0106) while no editor holds it: opened
//! before anything is shown, it stays locked for this app through the
//! windows of the launch, until the editor takes it.

use atelier_core::Atelier;
use gpui::{App, Global};

#[derive(Default)]
struct Held(Option<Atelier>);

impl Global for Held {}

/// Keeps `atelier` for the window that comes next.
pub fn hold(atelier: Atelier, cx: &mut App) {
    cx.set_global(Held(Some(atelier)));
}

/// The atelier kept, `None` if there is none (`--workspace`, the tests).
pub fn take(cx: &mut App) -> Option<Atelier> {
    cx.default_global::<Held>().0.take()
}
