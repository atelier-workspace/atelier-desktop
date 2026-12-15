//! The pills of a sidebar pinned over a whiteboard (ADR 0076).
//!
//! Over a board, the parts of the sidebar stand on three pills: search;
//! the favourites and the documents; the footer. The pills are only a
//! layer painted under the sidebar: its text, icons and rows stay exactly
//! where they are over a page.
//!
//! Going from a page to a board, each pill is cut out of the board's paper
//! (its outline shows first), then lifts: it turns opaque and its shadow
//! grows. Going back, it flattens onto the board the other way round.
//!
//! The sidebar measures its parts as it is laid out (see [`SidebarPills::probe`]);
//! the layer paints from those places in the same frame.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, BorderStyle, Bounds, Corners, Pixels, Styled, canvas, point, prelude::*, px,
    quad,
};

use super::motion::{ease_in_out, ease_out};
use crate::theme;

/// Where a part of the sidebar was laid out in this frame, in window
/// pixels; `None` before it is.
type Place = Rc<Cell<Option<Bounds<Pixels>>>>;

/// The pills, and how lifted they are.
#[derive(Debug, Default)]
pub(super) struct SidebarPills {
    lift: Lift,
    /// The search field.
    search: Place,
    /// The favourites and the documents, all their rows.
    tree: Place,
    /// The part of the sidebar where the tree scrolls.
    tree_area: Place,
    /// The footer: its icons and the workspace.
    footer: Place,
}

/// Which part of the sidebar a probe measures.
#[derive(Clone, Copy, Debug)]
pub(super) enum PillPart {
    Search,
    Tree,
    TreeArea,
    Footer,
}

impl SidebarPills {
    /// From `now` on, the pills should be lifted, or flat.
    pub(super) fn follow(&mut self, lifted: bool, now: Instant) {
        self.lift.follow(lifted, now);
    }

    /// Jumps to the end of the animation (reduced motion, tests).
    pub(super) fn settle(&mut self) {
        self.lift.settle();
    }

    /// Whether the pills are on their way up or down: another frame is
    /// needed.
    pub(super) fn is_moving(&self, now: Instant) -> bool {
        self.lift.is_moving(now)
    }

    /// How far the pills are, from 0 (flat) to 1 (lifted).
    pub(super) fn amount(&self, now: Instant) -> f32 {
        self.lift.amount(now)
    }

    /// How opaque the pills are, from 0 to 1: the second part of the
    /// lift, once they are cut out.
    pub(super) fn opacity(&self, now: Instant) -> f32 {
        lifted_part(self.amount(now))
    }

    /// How far the rows' highlights stay from a pill's sides, so that they
    /// never touch its outline. The text doesn't move: the rows give that
    /// room back on their inside.
    pub(super) fn row_inset(&self, now: Instant) -> f32 {
        theme::SIDEBAR_PILL_ROW_INSET * self.opacity(now)
    }

    /// An invisible element that records where its parent is laid out.
    /// The parent must be `relative`.
    pub(super) fn probe(&self, part: PillPart) -> impl IntoElement {
        let place = match part {
            PillPart::Search => &self.search,
            PillPart::Tree => &self.tree,
            PillPart::TreeArea => &self.tree_area,
            PillPart::Footer => &self.footer,
        }
        .clone();
        canvas(move |bounds, _, _| place.set(Some(bounds)), |_, _, _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .size_full()
    }

    /// The layer of the pills, painted under the sidebar's content. Nothing
    /// while they are flat.
    pub(super) fn render_layer(&self, cx: &App) -> Option<AnyElement> {
        let amount = self.amount(Instant::now());
        if amount <= 0. {
            return None;
        }
        let palette = theme::palette(cx);
        let cut = cut_part(amount);
        let lift = lifted_part(amount);
        let pills = self.pill_bounds();
        let fill = palette.surface.opacity(lift);
        let outline = palette.stroke.opacity(cut);
        let shadow = palette.overlay_shadow(lift);
        // It rises as it comes off the board, then settles back in line
        // with what is beside it (the capsule, at rest).
        let rise = theme::SIDEBAR_PILL_RISE * (lift * std::f32::consts::PI).sin();
        Some(
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    for (bounds, radius) in &pills {
                        let lifted = Bounds {
                            origin: bounds.origin - point(px(0.), px(rise)),
                            size: bounds.size,
                        };
                        let corners = Corners::all(px(*radius));
                        if lift > 0. {
                            window.paint_drop_shadows(
                                lifted,
                                corners,
                                std::slice::from_ref(&shadow),
                            );
                        }
                        window.paint_quad(quad(
                            lifted,
                            corners,
                            fill,
                            px(1.),
                            outline,
                            BorderStyle::Solid,
                        ));
                    }
                },
            )
            .absolute()
            .size_full()
            .into_any_element(),
        )
    }

    /// Each pill, with its corner radius, from where the parts were laid
    /// out.
    fn pill_bounds(&self) -> Vec<(Bounds<Pixels>, f32)> {
        let mut pills = Vec::new();
        if let Some(search) = self.search.get() {
            // Rounded like the field it was over a page.
            pills.push((search, theme::SIDEBAR_SEARCH_RADIUS));
        }
        if let (Some(tree), Some(area)) = (self.tree.get(), self.tree_area.get()) {
            // Some room above and below the rows, the pill reaching up
            // towards the search: scrolled, the pill fills the tree's room
            // and that space above it.
            let top = (tree.top() - px(theme::SIDEBAR_PILL_TOP_ROOM))
                .max(area.top() - px(theme::SIDEBAR_PILL_TOP_ROOM));
            let bottom = (tree.bottom() + px(theme::SIDEBAR_PILL_BOTTOM_ROOM)).min(area.bottom());
            if bottom > top {
                let bounds =
                    Bounds::from_corners(point(area.left(), top), point(area.right(), bottom));
                pills.push((bounds, theme::BOARD_CAPSULE_RADIUS));
            }
        }
        if let Some(footer) = self.footer.get() {
            pills.push((footer, theme::BOARD_CAPSULE_RADIUS));
        }
        pills
    }
}

/// The first part of the lift: the outline is cut, from 0 to 1.
fn cut_part(amount: f32) -> f32 {
    ease_out((amount / theme::SIDEBAR_PILL_CUT_SHARE).clamp(0., 1.))
}

/// The second part: the cut piece lifts, from 0 to 1. It starts a little
/// before the outline is complete, so the two run into each other.
fn lifted_part(amount: f32) -> f32 {
    let start = theme::SIDEBAR_PILL_CUT_SHARE * 0.6;
    ease_in_out(((amount - start) / (1. - start)).clamp(0., 1.))
}

/// The lift, in time: 0 flat, 1 lifted, with no overshoot (paper doesn't
/// bounce).
#[derive(Clone, Copy, Debug)]
struct Lift {
    /// Where it was when it last changed its mind.
    from: f32,
    is_lifted: bool,
    started: Option<Instant>,
}

impl Default for Lift {
    fn default() -> Self {
        Self {
            from: 0.,
            is_lifted: false,
            started: None,
        }
    }
}

impl Lift {
    fn follow(&mut self, lifted: bool, now: Instant) {
        if lifted != self.is_lifted {
            self.from = self.amount(now);
            self.is_lifted = lifted;
            self.started = Some(now);
        }
    }

    fn settle(&mut self) {
        self.from = if self.is_lifted { 1. } else { 0. };
        self.started = None;
    }

    fn duration(&self) -> Duration {
        Duration::from_millis(if self.is_lifted {
            theme::SIDEBAR_PILL_LIFT_MILLIS
        } else {
            theme::SIDEBAR_PILL_FLATTEN_MILLIS
        })
    }

    /// How far along its way it is, from 0 to 1.
    fn progress(&self, now: Instant) -> f32 {
        match self.started {
            None => 1.,
            Some(started) => {
                let elapsed = now.saturating_duration_since(started).as_secs_f32();
                (elapsed / self.duration().as_secs_f32()).min(1.)
            }
        }
    }

    fn amount(&self, now: Instant) -> f32 {
        let target = if self.is_lifted { 1. } else { 0. };
        match self.started {
            None => self.from,
            Some(_) => self.from + (target - self.from) * self.progress(now),
        }
    }

    fn is_moving(&self, now: Instant) -> bool {
        self.started.is_some() && self.progress(now) < 1.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pills_lift_over_time_then_flatten_from_where_they_were() {
        let start = Instant::now();
        let mut pills = SidebarPills::default();
        assert_eq!(pills.amount(start), 0.);
        pills.follow(true, start);
        let lift = Duration::from_millis(theme::SIDEBAR_PILL_LIFT_MILLIS);
        let halfway = start + lift / 2;
        let amount = pills.amount(halfway);
        assert!(amount > 0.4 && amount < 0.6, "{amount}");
        assert!(pills.is_moving(halfway));
        // Back to a page halfway: it flattens from there, never jumps.
        pills.follow(false, halfway);
        assert_eq!(pills.amount(halfway), amount);
        let later = halfway + Duration::from_millis(theme::SIDEBAR_PILL_FLATTEN_MILLIS);
        assert_eq!(pills.amount(later), 0.);
        assert!(!pills.is_moving(later));
    }

    #[test]
    fn the_outline_is_cut_before_the_pill_lifts() {
        assert_eq!(lifted_part(0.1), 0.);
        assert!(cut_part(0.1) > 0.);
        assert_eq!(cut_part(theme::SIDEBAR_PILL_CUT_SHARE), 1.);
        assert!(lifted_part(theme::SIDEBAR_PILL_CUT_SHARE) < 0.5);
        assert_eq!(lifted_part(1.), 1.);
    }
}
