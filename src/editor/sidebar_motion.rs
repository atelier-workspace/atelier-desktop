//! How the sidebar moves (ADR 0015): hidden, floating over the page while the
//! pointer is at the left edge, or pinned with Cmd+S.
//!
//! Over a whiteboard, which fills the window, a pinned sidebar is *lifted*:
//! it takes the shape of the floating one, opaque, and stays (ADR 0070).
//!
//! This module holds no drawing. It keeps the state and the springs, and
//! gives the editor a [`SidebarLayout`] for each frame, so every rule of the
//! motion can be tested without a window. A spring keeps its velocity when
//! its target changes, so a transition can reverse midway.

use std::time::{Duration, Instant};

use super::motion::Spring;
use crate::theme;

/// The zone at the left of the window that reveals the hidden sidebar.
const HOVER_ZONE_WIDTH: f32 = 28.;
/// After unpinning with the pointer on the edge, the pointer must go this far
/// before a hover can reveal the sidebar again.
const REARM_DISTANCE: f32 = 56.;
/// The pointer keeps the floating sidebar open up to here.
const KEEP_OPEN_WIDTH: f32 = theme::FLOATING_SIDEBAR_INSET + theme::FLOATING_SIDEBAR_WIDTH + 16.;
/// How long the pointer stays in the zone before the sidebar opens.
const OPEN_DELAY: Duration = Duration::from_millis(30);
/// How long the pointer stays away before the floating sidebar closes.
const CLOSE_DELAY: Duration = Duration::from_millis(250);
/// Far enough to the left to hide the floating sidebar and its shadow.
const HIDDEN_DISTANCE: f32 = theme::FLOATING_SIDEBAR_INSET + theme::FLOATING_SIDEBAR_WIDTH + 24.;
const SPRING_STIFFNESS: f32 = 350.;
/// Slightly under critical damping (37.4): a small, visible settle.
const SPRING_DAMPING: f32 = 30.;
/// Closing is firmer than opening, and doesn't bounce.
const EXIT_STIFFNESS_RATIO: f32 = 1.5;
const EXIT_DAMPING_RATIO: f32 = 1.4;
/// The longest step of the animation, after a frame that came late.
const LONGEST_STEP_SECONDS: f32 = 0.05;
const STEPS_PER_SECOND: f32 = 240.;
/// The window buttons never touch the page that pushes them.
const WINDOW_BUTTONS_TO_PAGE_GAP: f32 = 12.;

/// Where the sidebar is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SidebarMode {
    /// Out of the window, until the pointer reaches the left edge.
    Hidden,
    /// Floating over the page, without moving it.
    Peek,
    /// Part of the layout: the page makes room for it.
    Pinned,
}

/// Who carries the window buttons while the sidebar moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WindowButtonsOwner {
    Sidebar,
    /// Left behind when unpinning: the growing page pushes them away.
    Background,
}

/// Where everything goes in this frame, in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SidebarLayout {
    /// The left edge of the sidebar's panel.
    pub(super) panel_left: f32,
    /// The space above and below the panel.
    pub(super) panel_inset: f32,
    pub(super) panel_width: f32,
    /// The space between the panel's edges and its content.
    pub(super) panel_padding: f32,
    /// 1 when floating (frosted, with a shadow), 0 when pinned beside a
    /// page.
    pub(super) floating_amount: f32,
    /// The left edge of the page's container.
    pub(super) page_left: f32,
    /// The macOS window buttons (red, yellow, green).
    pub(super) window_buttons: (f32, f32),
}

/// The state of the sidebar and its animation.
#[derive(Debug)]
pub(super) struct SidebarMotion {
    mode: SidebarMode,
    window_buttons_owner: WindowButtonsOwner,
    /// 0 out of the window, 1 in place.
    reveal: Spring,
    /// 0 floating, 1 pinned.
    pin: Spring,
    /// 0 beside a page, 1 lifted over a whiteboard.
    lift: Spring,
    /// Whether a first frame said what is beside the sidebar: until then,
    /// nothing moves.
    is_placed: bool,
    /// Whether the capsule over a whiteboard keeps the window buttons when
    /// the sidebar is away.
    capsule_holds_buttons: bool,
    pointer_x: f32,
    /// A button is held for something else than carrying a document: the
    /// sidebar must not open.
    pointer_is_pressed: bool,
    hover_is_armed: bool,
    held_open: bool,
    open_at: Option<Instant>,
    close_at: Option<Instant>,
    last_step: Option<Instant>,
}

impl SidebarMotion {
    /// A sidebar pinned and at rest, as the app opens.
    pub(super) fn new() -> Self {
        Self {
            mode: SidebarMode::Pinned,
            window_buttons_owner: WindowButtonsOwner::Background,
            reveal: Spring::at(1.),
            pin: Spring::at(1.),
            lift: Spring::at(0.),
            is_placed: false,
            capsule_holds_buttons: false,
            pointer_x: f32::INFINITY,
            pointer_is_pressed: false,
            hover_is_armed: true,
            held_open: false,
            open_at: None,
            close_at: None,
            last_step: None,
        }
    }

    /// A sidebar floating over the page and at rest, the pointer on it: what
    /// the UI tests start from (the animation follows the real clock).
    #[cfg(test)]
    pub(super) fn floating_at_rest() -> Self {
        Self {
            mode: SidebarMode::Peek,
            window_buttons_owner: WindowButtonsOwner::Sidebar,
            pin: Spring::at(0.),
            pointer_x: 0.,
            ..Self::new()
        }
    }

    /// Everything in its place at once: the UI tests don't wait for the
    /// real clock.
    #[cfg(test)]
    pub(super) fn finish(&mut self) {
        self.reveal.settle();
        self.pin.settle();
        self.lift.settle();
    }

    /// Whether the pointer is over the sidebar, as it shows now.
    pub(super) fn pointer_is_over(&self) -> bool {
        let layout = self.layout();
        self.mode != SidebarMode::Hidden && self.pointer_x <= layout.panel_left + layout.panel_width
    }

    /// Where the sidebar is, or is going.
    pub(super) fn mode(&self) -> SidebarMode {
        self.mode
    }

    /// Cmd+S: pins the sidebar, or hides it when it is pinned.
    pub(super) fn toggle_pinned(&mut self) {
        if self.mode == SidebarMode::Pinned {
            // A pointer still on the edge must not reopen it at once.
            self.hover_is_armed = self.pointer_x > HOVER_ZONE_WIDTH;
            self.set_mode(SidebarMode::Hidden);
        } else {
            self.set_mode(SidebarMode::Pinned);
        }
    }

    /// The pointer moved. Returns whether a frame is needed to follow it.
    /// A pressed button never opens the sidebar: the user is selecting or
    /// dragging something in the page. Unless it carries a document
    /// (`carries_document`), which the sidebar's tree can take (ADR 0029).
    pub(super) fn pointer_moved(
        &mut self,
        pointer_x: f32,
        is_pressed: bool,
        carries_document: bool,
        now: Instant,
    ) -> bool {
        self.pointer_x = pointer_x;
        self.pointer_is_pressed = is_pressed && !carries_document;
        let was_waiting = self.open_at.is_some() || self.close_at.is_some();
        self.update_timers(now);
        was_waiting != (self.open_at.is_some() || self.close_at.is_some())
    }

    /// While a menu or panel of the sidebar is open, it stays where it is.
    pub(super) fn hold_open(&mut self, held_open: bool, now: Instant) {
        if self.held_open != held_open {
            self.held_open = held_open;
            self.update_timers(now);
        }
    }

    /// Before each frame: whether a whiteboard fills the window, and
    /// whether the capsule over it has room for the window buttons.
    pub(super) fn follow_board(&mut self, is_over_board: bool, capsule_holds_buttons: bool) {
        self.capsule_holds_buttons = capsule_holds_buttons;
        self.lift.target = if is_over_board { 1. } else { 0. };
        if !self.is_placed {
            self.is_placed = true;
            self.lift.settle();
        }
    }

    /// Where the free part of a whiteboard starts once the sidebar is at
    /// rest.
    pub(super) fn board_free_left(&self) -> f32 {
        theme::BOARD_LEFT_BESIDE_SIDEBAR * self.pin.target
    }

    /// Moves the animation to `now`.
    pub(super) fn advance(&mut self, now: Instant) {
        if self.open_at.is_some_and(|open_at| now >= open_at) {
            self.set_mode(SidebarMode::Peek);
        }
        if self.close_at.is_some_and(|close_at| now >= close_at) {
            self.set_mode(SidebarMode::Hidden);
        }
        if self.springs_are_at_rest() {
            self.last_step = None;
            return;
        }
        let elapsed = self.last_step.map_or(1. / 120., |last_step| {
            now.saturating_duration_since(last_step)
                .as_secs_f32()
                .min(LONGEST_STEP_SECONDS)
        });
        self.last_step = Some(now);
        let is_closing = self.reveal.target == 0.;
        let stiffness = SPRING_STIFFNESS * if is_closing { EXIT_STIFFNESS_RATIO } else { 1. };
        let damping = SPRING_DAMPING * if is_closing { EXIT_DAMPING_RATIO } else { 1. };
        let step_count = (elapsed * STEPS_PER_SECOND).ceil().max(1.);
        for _ in 0..step_count as usize {
            self.reveal.step(elapsed / step_count, stiffness, damping);
            self.pin.step(elapsed / step_count, stiffness, damping);
            self.lift.step(elapsed / step_count, stiffness, damping);
        }
        if self.springs_are_at_rest() {
            self.reveal.settle();
            self.pin.settle();
            self.lift.settle();
            self.last_step = None;
            self.window_buttons_owner = if self.mode == SidebarMode::Pinned {
                WindowButtonsOwner::Background
            } else {
                WindowButtonsOwner::Sidebar
            };
        }
    }

    /// Whether another frame is needed.
    pub(super) fn is_animating(&self) -> bool {
        !self.springs_are_at_rest() || self.open_at.is_some() || self.close_at.is_some()
    }

    /// Where everything goes in this frame.
    pub(super) fn layout(&self) -> SidebarLayout {
        let between = |from: f32, to: f32, amount: f32| from + (to - from) * amount;
        let pin_amount = self.pin.value.clamp(0., 1.);
        let lift_amount = self.lift.value.clamp(0., 1.);
        // Laid flat only when pinned beside a page.
        let flat_amount = pin_amount * (1. - lift_amount);
        let floating_amount = 1. - flat_amount;
        let panel_inset = between(
            theme::FLOATING_SIDEBAR_INSET,
            theme::PAGE_INSET,
            flat_amount,
        );
        let panel_padding = theme::FLOATING_SIDEBAR_PADDING * floating_amount;
        let panel_width = between(
            theme::FLOATING_SIDEBAR_WIDTH,
            theme::SIDEBAR_WIDTH,
            flat_amount,
        );
        // Only the floating sidebar settles past its place: the pinned one
        // stays on the window's edge.
        let overshoot = (self.reveal.value - 1.).max(0.) * floating_amount;
        let sidebar_offset = (self.reveal.value.min(1.) - 1. + overshoot) * HIDDEN_DISTANCE;
        let pinned_page_left = between(
            theme::PINNED_PAGE_LEFT,
            theme::BOARD_LEFT_BESIDE_SIDEBAR + theme::PAGE_INSET,
            lift_amount,
        );
        let page_left = between(theme::PAGE_INSET, pinned_page_left, pin_amount);
        let (pinned_x, pinned_y) = theme::WINDOW_BUTTONS_PINNED;
        let (floating_x, floating_y) = theme::WINDOW_BUTTONS_FLOATING;
        // In the sidebar, when it is in place.
        let buttons_in_panel = (
            between(floating_x, pinned_x, flat_amount),
            between(floating_y, pinned_y, flat_amount),
        );
        let (buttons_x, buttons_y) = match self.window_buttons_owner {
            WindowButtonsOwner::Sidebar => {
                (buttons_in_panel.0 + sidebar_offset, buttons_in_panel.1)
            }
            WindowButtonsOwner::Background => (
                buttons_in_panel
                    .0
                    .min(page_left - theme::WINDOW_BUTTONS_WIDTH - WINDOW_BUTTONS_TO_PAGE_GAP),
                buttons_in_panel.1,
            ),
        };
        // Over a board, they stay in the window: from the sidebar to the
        // capsule, a few pixels away.
        let window_buttons = if self.capsule_holds_buttons {
            let (capsule_x, capsule_y) = theme::WINDOW_BUTTONS_CAPSULE;
            let away_amount = 1. - self.reveal.value.clamp(0., 1.);
            let over_board = (
                between(buttons_in_panel.0, capsule_x, away_amount),
                between(buttons_in_panel.1, capsule_y, away_amount),
            );
            (
                between(buttons_x, over_board.0, lift_amount),
                between(buttons_y, over_board.1, lift_amount),
            )
        } else {
            (buttons_x, buttons_y)
        };
        SidebarLayout {
            panel_left: panel_inset + sidebar_offset,
            panel_inset,
            panel_width,
            panel_padding,
            floating_amount,
            page_left,
            window_buttons,
        }
    }

    fn springs_are_at_rest(&self) -> bool {
        self.reveal.is_at_rest() && self.pin.is_at_rest() && self.lift.is_at_rest()
    }

    fn set_mode(&mut self, next_mode: SidebarMode) {
        self.window_buttons_owner =
            if self.mode == SidebarMode::Pinned && next_mode == SidebarMode::Hidden {
                WindowButtonsOwner::Background
            } else {
                WindowButtonsOwner::Sidebar
            };
        self.mode = next_mode;
        self.reveal.target = if next_mode == SidebarMode::Hidden {
            0.
        } else {
            1.
        };
        self.pin.target = if next_mode == SidebarMode::Pinned {
            1.
        } else {
            0.
        };
        self.open_at = None;
        self.close_at = None;
    }

    fn update_timers(&mut self, now: Instant) {
        if self.pointer_x > REARM_DISTANCE {
            self.hover_is_armed = true;
        }
        match self.mode {
            SidebarMode::Hidden
                if self.pointer_x <= HOVER_ZONE_WIDTH
                    && self.hover_is_armed
                    && !self.pointer_is_pressed =>
            {
                self.open_at.get_or_insert(now + OPEN_DELAY);
            }
            SidebarMode::Hidden => self.open_at = None,
            SidebarMode::Peek if self.pointer_x > KEEP_OPEN_WIDTH && !self.held_open => {
                self.close_at.get_or_insert(now + CLOSE_DELAY);
            }
            SidebarMode::Peek => self.close_at = None,
            SidebarMode::Pinned => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(16);

    /// Plays frames until the sidebar rests, and returns the time reached.
    fn settle(motion: &mut SidebarMotion, mut now: Instant) -> Instant {
        for _ in 0..600 {
            now += FRAME;
            motion.advance(now);
            if !motion.is_animating() {
                return now;
            }
        }
        panic!("the sidebar never came to rest");
    }

    fn hidden_motion(now: Instant) -> (SidebarMotion, Instant) {
        let mut motion = SidebarMotion::new();
        motion.toggle_pinned();
        let now = settle(&mut motion, now);
        (motion, now)
    }

    #[test]
    fn the_sidebar_opens_pinned_and_cmd_s_hides_it() {
        let now = Instant::now();
        let mut motion = SidebarMotion::new();
        assert_eq!(motion.mode(), SidebarMode::Pinned);
        assert_eq!(motion.layout().page_left, theme::PINNED_PAGE_LEFT);
        motion.toggle_pinned();
        settle(&mut motion, now);
        assert_eq!(motion.mode(), SidebarMode::Hidden);
        assert_eq!(motion.layout().page_left, theme::PAGE_INSET);
        assert!(motion.layout().panel_left + motion.layout().panel_width < 0.);
    }

    #[test]
    fn over_a_board_a_pinned_sidebar_floats_and_the_capsule_keeps_the_buttons() {
        let now = Instant::now();
        let mut motion = SidebarMotion::new();
        motion.follow_board(false, true);
        motion.follow_board(true, true);
        assert_eq!(motion.layout().panel_inset, theme::PAGE_INSET, "not yet");
        let now = settle(&mut motion, now);
        let layout = motion.layout();
        assert_eq!(layout.panel_left, theme::FLOATING_SIDEBAR_INSET);
        assert_eq!(layout.floating_amount, 1.);
        assert_eq!(
            layout.page_left - theme::PAGE_INSET,
            motion.board_free_left()
        );
        assert_eq!(layout.window_buttons, theme::WINDOW_BUTTONS_FLOATING);

        motion.toggle_pinned();
        assert_eq!(motion.board_free_left(), 0.);
        let now = settle(&mut motion, now);
        assert_eq!(
            motion.layout().window_buttons,
            theme::WINDOW_BUTTONS_CAPSULE
        );
        // Back on a page, they leave with the hidden sidebar.
        motion.follow_board(false, true);
        settle(&mut motion, now);
        assert!(motion.layout().window_buttons.0 < 0.);
    }

    #[test]
    fn the_left_edge_reveals_the_sidebar_without_moving_the_page() {
        let (mut motion, now) = hidden_motion(Instant::now());
        assert!(motion.pointer_moved(HOVER_ZONE_WIDTH, false, false, now));
        let now = settle(&mut motion, now);
        assert_eq!(motion.mode(), SidebarMode::Peek);
        let layout = motion.layout();
        assert_eq!(layout.panel_left, theme::FLOATING_SIDEBAR_INSET);
        assert_eq!(layout.page_left, theme::PAGE_INSET);
        motion.pointer_moved(KEEP_OPEN_WIDTH + 1., false, false, now);
        settle(&mut motion, now);
        assert_eq!(motion.mode(), SidebarMode::Hidden);
    }

    #[test]
    fn a_pressed_button_never_reveals_the_sidebar() {
        let (mut motion, now) = hidden_motion(Instant::now());
        assert!(!motion.pointer_moved(2., true, false, now));
        settle(&mut motion, now);
        assert_eq!(motion.mode(), SidebarMode::Hidden);
    }

    #[test]
    fn a_carried_document_reveals_the_sidebar_at_the_edge() {
        let (mut motion, now) = hidden_motion(Instant::now());
        assert!(motion.pointer_moved(2., true, true, now));
        settle(&mut motion, now + OPEN_DELAY);
        assert_eq!(motion.mode(), SidebarMode::Peek);
    }

    #[test]
    fn unpinning_on_the_edge_waits_for_the_pointer_to_leave() {
        let now = Instant::now();
        let mut motion = SidebarMotion::new();
        motion.pointer_moved(3., false, false, now);
        motion.toggle_pinned();
        let now = settle(&mut motion, now);
        motion.pointer_moved(4., false, false, now);
        let now = settle(&mut motion, now);
        assert_eq!(motion.mode(), SidebarMode::Hidden);
        motion.pointer_moved(REARM_DISTANCE + 1., false, false, now);
        motion.pointer_moved(4., false, false, now);
        settle(&mut motion, now);
        assert_eq!(motion.mode(), SidebarMode::Peek);
    }

    #[test]
    fn an_open_menu_keeps_the_floating_sidebar_open() {
        let (mut motion, now) = hidden_motion(Instant::now());
        motion.pointer_moved(2., false, false, now);
        let now = settle(&mut motion, now);
        motion.hold_open(true, now);
        motion.pointer_moved(KEEP_OPEN_WIDTH + 40., false, false, now);
        let now = settle(&mut motion, now);
        assert_eq!(motion.mode(), SidebarMode::Peek);
        motion.hold_open(false, now);
        settle(&mut motion, now);
        assert_eq!(motion.mode(), SidebarMode::Hidden);
    }

    #[test]
    fn the_floating_sidebar_settles_slightly_past_its_place() {
        let (mut motion, mut now) = hidden_motion(Instant::now());
        motion.pointer_moved(2., false, false, now);
        let mut furthest_left = f32::NEG_INFINITY;
        for _ in 0..200 {
            now += FRAME;
            motion.advance(now);
            furthest_left = furthest_left.max(motion.layout().panel_left);
        }
        let overshoot = furthest_left - theme::FLOATING_SIDEBAR_INSET;
        assert!(overshoot > 1., "a visible settle: {overshoot}");
        assert!(overshoot < 8., "but a light one: {overshoot}");
    }

    #[test]
    fn the_pinned_sidebar_never_leaves_its_place_by_the_windows_edge() {
        let (mut motion, mut now) = hidden_motion(Instant::now());
        motion.toggle_pinned();
        for _ in 0..200 {
            now += FRAME;
            motion.advance(now);
            let layout = motion.layout();
            assert!(layout.page_left <= theme::PINNED_PAGE_LEFT);
        }
        assert_eq!(motion.layout().panel_left, theme::PAGE_INSET);
    }

    #[test]
    fn a_transition_can_reverse_midway() {
        let (mut motion, mut now) = hidden_motion(Instant::now());
        motion.pointer_moved(2., false, false, now);
        for _ in 0..8 {
            now += FRAME;
            motion.advance(now);
        }
        assert_eq!(motion.mode(), SidebarMode::Peek);
        motion.toggle_pinned();
        motion.toggle_pinned();
        settle(&mut motion, now);
        assert_eq!(motion.mode(), SidebarMode::Hidden);
    }

    #[test]
    fn unpinning_lets_the_page_push_the_window_buttons_away() {
        let now = Instant::now();
        let mut motion = SidebarMotion::new();
        motion.toggle_pinned();
        settle(&mut motion, now);
        assert!(motion.layout().window_buttons.0 < 0.);
    }
}
