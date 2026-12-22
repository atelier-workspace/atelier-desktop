//! From what a pen and fingers do on a tablet to the events of the window.
//!
//! Nothing here knows the system or the whiteboard, so the rules are tested
//! as they are:
//!
//! - **The pen** is a precise mouse: hovering, pressing, moving. Its eraser
//!   end, or its first button held, erases; its second button is a right
//!   click.
//! - **One finger** taps, or moves what is under it (it scrolls), never
//!   writes. On what can be grabbed (a selected element), it drags it. Held still, it is a right click.
//! - **Two fingers** move and zoom. Tapped together they undo, three redo.
//! - **The palm**: while the pen is near the screen, and a moment after, the
//!   fingers do nothing. A finger's gesture going on stops when the pen
//!   comes.

use std::collections::BTreeMap;
use std::time::Duration;

use gpui::{
    Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, Pixels,
    PlatformInput, Point, ScrollDelta, ScrollEvent, ScrollSource, point, px,
};

use super::{PenState, PenTip};

/// How far a finger moves, in pixels, before it is no longer a tap.
const FINGER_SLOP: f32 = 10.;

/// The longest tap of two or three fingers.
const LONGEST_TAP: Duration = Duration::from_millis(300);

/// How long a finger is held still to be a right click.
const LONG_PRESS: Duration = Duration::from_millis(500);

/// How long the fingers do nothing once the pen has left the screen: the
/// palm leaves after it.
const PALM_TIME: Duration = Duration::from_millis(400);

/// Two presses closer than this, in time and in pixels, are a double click.
const DOUBLE_CLICK_TIME: Duration = Duration::from_millis(400);
const DOUBLE_CLICK_DISTANCE: f32 = 12.;

/// The pen, as the system says it is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct PenReport {
    pub(super) position: Point<Pixels>,
    pub(super) tip: PenTip,
    /// Whether it touches the screen.
    pub(super) is_down: bool,
    /// Whether its eraser end is turned to the screen.
    pub(super) is_eraser: bool,
    /// Whether its buttons are held.
    pub(super) first_button: bool,
    pub(super) second_button: bool,
}

/// What the system says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum TabletReport {
    /// The pen is near the screen, or on it.
    Pen(PenReport),
    /// The pen left.
    PenLeft,
    FingerDown {
        id: i32,
        position: Point<Pixels>,
        /// Whether there is something there that a finger drags.
        is_grabbed: bool,
    },
    FingerMoved {
        id: i32,
        position: Point<Pixels>,
    },
    FingerUp {
        id: i32,
    },
    /// The system takes the fingers for itself.
    FingersCancelled,
}

/// What the window is given.
#[derive(Clone, Debug)]
pub(super) enum RoutedInput {
    /// An event, and the pen (or the finger) it comes from.
    Event(PenState, PlatformInput),
    Undo,
    Redo,
}

/// What the fingers are doing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum FingerGesture {
    /// No finger, or fingers that do nothing until they are all lifted.
    #[default]
    None,
    /// One finger just landed: a tap, unless it moves.
    Tap {
        start: Point<Pixels>,
        landed: Duration,
        is_grabbed: bool,
    },
    /// One finger drags, as a mouse with its button held.
    Drag,
    /// One finger scrolls what was under it at `start`.
    Scroll {
        start: Point<Pixels>,
        last: Point<Pixels>,
    },
    /// Several fingers. `count` is the most there were.
    Several {
        landed: Duration,
        count: usize,
        /// The middle of the first two, and how far apart they are.
        middle: Point<Pixels>,
        spread: f32,
        /// Whether they moved: no longer a tap.
        has_moved: bool,
    },
}

/// Turns reports into events, one after the other.
#[derive(Debug, Default)]
pub(super) struct TabletRouter {
    pen: Option<PenReport>,
    /// The button the pen holds down for the window.
    pen_button: Option<MouseButton>,
    pen_left_at: Option<Duration>,
    fingers: BTreeMap<i32, Point<Pixels>>,
    gesture: FingerGesture,
    /// The last press, and how many followed each other there.
    last_press: Option<(Duration, Point<Pixels>, usize)>,
    /// The keys held, for the events.
    modifiers: Modifiers,
}

fn distance(from: Point<Pixels>, to: Point<Pixels>) -> f32 {
    (to - from).magnitude() as f32
}

/// The events of a finger say so: it never writes.
const FINGER: PenState = PenState {
    tip: PenTip {
        pressure: None,
        tilt: None,
    },
    erases: false,
    is_finger: true,
};

impl TabletRouter {
    /// What `report`, received at `now`, gives the window. `modifiers` are
    /// the keys held.
    pub(super) fn route(
        &mut self,
        report: TabletReport,
        now: Duration,
        modifiers: Modifiers,
    ) -> Vec<RoutedInput> {
        self.modifiers = modifiers;
        match report {
            TabletReport::Pen(pen) => self.route_pen(pen, now),
            TabletReport::PenLeft => self.lift_pen(now),
            TabletReport::FingerDown {
                id,
                position,
                is_grabbed,
            } => self.finger_down(id, position, is_grabbed, now),
            TabletReport::FingerMoved { id, position } => self.finger_moved(id, position, now),
            TabletReport::FingerUp { id } => self.finger_up(id, now),
            TabletReport::FingersCancelled => {
                self.fingers.clear();
                self.stop_fingers()
            }
        }
    }

    /// What time alone brings: a finger held still becomes a right click.
    pub(super) fn wait(&mut self, now: Duration) -> Vec<RoutedInput> {
        match self.gesture {
            FingerGesture::Tap { start, landed, .. } if now >= landed + LONG_PRESS => {
                self.gesture = FingerGesture::None;
                self.click(FINGER, MouseButton::Right, start, 1)
            }
            _ => Vec::new(),
        }
    }

    // --- The pen --------------------------------------------------------------------

    fn route_pen(&mut self, pen: PenReport, now: Duration) -> Vec<RoutedInput> {
        // The palm may have landed first.
        let mut routed = if self.pen.is_none() {
            self.stop_fingers()
        } else {
            Vec::new()
        };
        let state = PenState {
            tip: pen.tip,
            erases: pen.is_eraser || pen.first_button,
            is_finger: false,
        };
        let has_moved = self
            .pen
            .is_none_or(|before| before.position != pen.position);
        let was_down = self.pen_button.is_some();
        // A press goes where the pen is: the window learns it first. The
        // place of a release is in the release.
        if has_moved {
            routed.push(self.move_to(state, pen.position, self.pen_button));
        }
        if pen.is_down && !was_down {
            let button = if pen.second_button {
                MouseButton::Right
            } else {
                MouseButton::Left
            };
            self.pen_button = Some(button);
            let click_count = self.count_press(pen.position, now);
            routed.push(self.press(state, button, pen.position, click_count));
        } else if !pen.is_down
            && let Some(button) = self.pen_button.take()
        {
            routed.push(self.release(state, button, pen.position));
        }
        self.pen = Some(pen);
        routed
    }

    fn lift_pen(&mut self, now: Duration) -> Vec<RoutedInput> {
        self.pen_left_at = Some(now);
        let Some(pen) = self.pen.take() else {
            return Vec::new();
        };
        let released = self
            .pen_button
            .take()
            .map(|button| self.release(PenState::default(), button, pen.position));
        released.into_iter().collect()
    }

    /// Whether the fingers are taken for the hand holding the pen.
    fn rejects_palm(&self, now: Duration) -> bool {
        self.pen.is_some() || self.pen_left_at.is_some_and(|left| now < left + PALM_TIME)
    }

    // --- The fingers ----------------------------------------------------------------

    fn finger_down(
        &mut self,
        id: i32,
        position: Point<Pixels>,
        is_grabbed: bool,
        now: Duration,
    ) -> Vec<RoutedInput> {
        if self.rejects_palm(now) {
            return Vec::new();
        }
        let is_first = self.fingers.is_empty();
        self.fingers.insert(id, position);
        if is_first {
            self.gesture = FingerGesture::Tap {
                start: position,
                landed: now,
                is_grabbed,
            };
            return Vec::new();
        }
        let (middle, spread) = self.middle_and_spread();
        let count = self.fingers.len();
        self.gesture = match self.gesture {
            FingerGesture::Tap { landed, .. } => FingerGesture::Several {
                landed,
                count,
                middle,
                spread,
                has_moved: false,
            },
            // A second finger lands while the first one scrolls.
            FingerGesture::Scroll { .. } => FingerGesture::Several {
                landed: now,
                count,
                middle,
                spread,
                has_moved: true,
            },
            FingerGesture::Several {
                landed, has_moved, ..
            } => FingerGesture::Several {
                landed,
                count,
                middle,
                spread,
                has_moved,
            },
            // One finger already drags something, or they do nothing.
            gesture @ (FingerGesture::Drag | FingerGesture::None) => gesture,
        };
        Vec::new()
    }

    fn finger_moved(
        &mut self,
        id: i32,
        position: Point<Pixels>,
        now: Duration,
    ) -> Vec<RoutedInput> {
        let Some(place) = self.fingers.get_mut(&id) else {
            return Vec::new();
        };
        *place = position;
        let is_first = self.fingers.keys().next() == Some(&id);
        match self.gesture {
            FingerGesture::Tap {
                start, is_grabbed, ..
            } => {
                if distance(start, position) < FINGER_SLOP {
                    return Vec::new();
                }
                if is_grabbed {
                    self.gesture = FingerGesture::Drag;
                    let click_count = self.count_press(start, now);
                    return vec![
                        self.move_to(FINGER, start, None),
                        self.press(FINGER, MouseButton::Left, start, click_count),
                        self.move_to(FINGER, position, Some(MouseButton::Left)),
                    ];
                }
                self.gesture = FingerGesture::Scroll {
                    start,
                    last: position,
                };
                vec![self.scroll(start, position - start)]
            }
            FingerGesture::Drag if is_first => {
                vec![self.move_to(FINGER, position, Some(MouseButton::Left))]
            }
            FingerGesture::Scroll { start, last } => {
                self.gesture = FingerGesture::Scroll {
                    start,
                    last: position,
                };
                vec![self.scroll(start, position - last)]
            }
            FingerGesture::Several {
                landed,
                count,
                middle,
                spread,
                has_moved,
            } => {
                let (new_middle, new_spread) = self.middle_and_spread();
                let moves = has_moved
                    || distance(middle, new_middle) >= FINGER_SLOP
                    || (new_spread - spread).abs() >= FINGER_SLOP;
                if !moves {
                    return Vec::new();
                }
                self.gesture = FingerGesture::Several {
                    landed,
                    count,
                    middle: new_middle,
                    spread: new_spread,
                    has_moved: true,
                };
                self.move_and_zoom(middle, new_middle, new_spread / spread)
            }
            FingerGesture::Drag | FingerGesture::None => Vec::new(),
        }
    }

    fn finger_up(&mut self, id: i32, now: Duration) -> Vec<RoutedInput> {
        let was_first = self.fingers.keys().next() == Some(&id);
        let Some(place) = self.fingers.remove(&id) else {
            return Vec::new();
        };
        match self.gesture {
            FingerGesture::Tap { start, .. } => {
                self.gesture = FingerGesture::None;
                let click_count = self.count_press(start, now);
                self.click(FINGER, MouseButton::Left, start, click_count)
            }
            FingerGesture::Drag if was_first => {
                self.gesture = FingerGesture::None;
                vec![self.release(FINGER, MouseButton::Left, place)]
            }
            FingerGesture::Several {
                landed,
                count,
                has_moved,
                ..
            } => {
                if let Some(&left) = self.fingers.values().next() {
                    if has_moved {
                        // The gesture goes on with those that stay.
                        let (middle, spread) = self.middle_and_spread();
                        self.gesture = if self.fingers.len() == 1 {
                            FingerGesture::Scroll {
                                start: left,
                                last: left,
                            }
                        } else {
                            FingerGesture::Several {
                                landed,
                                count,
                                middle,
                                spread,
                                has_moved,
                            }
                        };
                    }
                    return Vec::new();
                }
                self.gesture = FingerGesture::None;
                match count {
                    _ if has_moved || now > landed + LONGEST_TAP => Vec::new(),
                    2 => vec![RoutedInput::Undo],
                    3 => vec![RoutedInput::Redo],
                    _ => Vec::new(),
                }
            }
            FingerGesture::Scroll { .. } => {
                self.gesture = FingerGesture::None;
                Vec::new()
            }
            FingerGesture::Drag | FingerGesture::None => Vec::new(),
        }
    }

    /// The fingers do nothing more until they are lifted. What one dragged
    /// is dropped where it is.
    fn stop_fingers(&mut self) -> Vec<RoutedInput> {
        let place = self.fingers.values().next().copied();
        self.fingers.clear();
        match (std::mem::take(&mut self.gesture), place) {
            (FingerGesture::Drag, Some(place)) => {
                vec![self.release(FINGER, MouseButton::Left, place)]
            }
            _ => Vec::new(),
        }
    }

    /// The middle of the first two fingers, and how far apart they are
    /// (never nothing).
    fn middle_and_spread(&self) -> (Point<Pixels>, f32) {
        let mut places = self.fingers.values().copied();
        let first = places.next().unwrap_or_default();
        let second = places.next().unwrap_or(first);
        let middle = point((first.x + second.x) / 2., (first.y + second.y) / 2.);
        (middle, distance(first, second).max(1.))
    }

    // --- The events -----------------------------------------------------------------

    /// How many presses follow each other at `position`, this one included.
    fn count_press(&mut self, position: Point<Pixels>, now: Duration) -> usize {
        let count = match self.last_press {
            Some((pressed_at, place, count))
                if now < pressed_at + DOUBLE_CLICK_TIME
                    && distance(place, position) < DOUBLE_CLICK_DISTANCE =>
            {
                count + 1
            }
            _ => 1,
        };
        self.last_press = Some((now, position, count));
        count
    }

    fn move_to(
        &self,
        state: PenState,
        position: Point<Pixels>,
        pressed_button: Option<MouseButton>,
    ) -> RoutedInput {
        RoutedInput::Event(
            state,
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button,
                modifiers: self.modifiers,
            }),
        )
    }

    fn press(
        &self,
        state: PenState,
        button: MouseButton,
        position: Point<Pixels>,
        click_count: usize,
    ) -> RoutedInput {
        RoutedInput::Event(
            state,
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position,
                modifiers: self.modifiers,
                click_count,
                first_mouse: false,
            }),
        )
    }

    fn release(
        &self,
        state: PenState,
        button: MouseButton,
        position: Point<Pixels>,
    ) -> RoutedInput {
        let click_count = self.last_press.map_or(1, |(_, _, count)| count);
        RoutedInput::Event(
            state,
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                position,
                modifiers: self.modifiers,
                click_count,
            }),
        )
    }

    fn click(
        &self,
        state: PenState,
        button: MouseButton,
        position: Point<Pixels>,
        click_count: usize,
    ) -> Vec<RoutedInput> {
        vec![
            self.move_to(state, position, None),
            self.press(state, button, position, click_count),
            self.release(state, button, position),
        ]
    }

    /// Scrolls what is at `position`. Without a phase, so that a page never
    /// takes it for the trackpad's swipe between documents.
    fn scroll(&self, position: Point<Pixels>, delta: Point<Pixels>) -> RoutedInput {
        RoutedInput::Event(
            FINGER,
            PlatformInput::Scroll(ScrollEvent {
                position,
                delta: ScrollDelta::Pixels(delta),
                source: ScrollSource::Touch,
                ..ScrollEvent::default()
            }),
        )
    }

    /// Two fingers went from `middle` to `new_middle`, `growth` times as far
    /// from each other.
    fn move_and_zoom(
        &self,
        middle: Point<Pixels>,
        new_middle: Point<Pixels>,
        growth: f32,
    ) -> Vec<RoutedInput> {
        let mut routed = Vec::new();
        let delta = new_middle - middle;
        if delta != point(px(0.), px(0.)) {
            routed.push(self.scroll(new_middle, delta));
        }
        if growth != 1. {
            routed.push(RoutedInput::Event(
                FINGER,
                PlatformInput::Pinch(PinchEvent {
                    position: new_middle,
                    delta: growth - 1.,
                    ..PinchEvent::default()
                }),
            ));
        }
        routed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    fn millis(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    /// Routes `reports`, each at its time, and says what came out in words.
    fn routed(router: &mut TabletRouter, reports: &[(u64, TabletReport)]) -> Vec<String> {
        reports
            .iter()
            .flat_map(|(time, report)| router.route(*report, millis(*time), Modifiers::default()))
            .map(|routed| in_words(&routed))
            .collect()
    }

    fn in_words(routed: &RoutedInput) -> String {
        let (state, event) = match routed {
            RoutedInput::Undo => return "undo".to_string(),
            RoutedInput::Redo => return "redo".to_string(),
            RoutedInput::Event(state, event) => (state, event),
        };
        let who = match state {
            PenState {
                is_finger: true, ..
            } => "finger",
            PenState { erases: true, .. } => "eraser",
            _ => "pen",
        };
        match event {
            PlatformInput::MouseMove(moved) if moved.pressed_button.is_some() => {
                format!("{who} drags")
            }
            PlatformInput::MouseMove(_) => format!("{who} hovers"),
            PlatformInput::MouseDown(down) => {
                format!("{who} presses {:?} x{}", down.button, down.click_count)
            }
            PlatformInput::MouseUp(up) => format!("{who} releases {:?}", up.button),
            PlatformInput::Scroll(scroll) => match scroll.delta {
                ScrollDelta::Pixels(delta) => {
                    format!("scrolls {},{}", f32::from(delta.x), f32::from(delta.y))
                }
                ScrollDelta::Lines(_) => "scrolls lines".to_string(),
            },
            PlatformInput::Pinch(pinch) => format!("zooms {:+.2}", pinch.delta),
            _ => "something else".to_string(),
        }
    }

    fn pen(x: f32, is_down: bool) -> TabletReport {
        TabletReport::Pen(PenReport {
            position: at(x, 10.),
            is_down,
            ..PenReport::default()
        })
    }

    fn down(id: i32, x: f32, y: f32) -> TabletReport {
        TabletReport::FingerDown {
            id,
            position: at(x, y),
            is_grabbed: false,
        }
    }

    fn moved(id: i32, x: f32, y: f32) -> TabletReport {
        TabletReport::FingerMoved {
            id,
            position: at(x, y),
        }
    }

    fn up(id: i32) -> TabletReport {
        TabletReport::FingerUp { id }
    }

    #[test]
    fn the_pen_is_a_mouse() {
        let mut router = TabletRouter::default();
        let events = routed(
            &mut router,
            &[
                (0, pen(10., false)),
                (10, pen(10., true)),
                (20, pen(20., true)),
                (30, pen(20., false)),
            ],
        );
        assert_eq!(
            events,
            [
                "pen hovers",
                "pen presses Left x1",
                "pen drags",
                "pen releases Left"
            ]
        );
    }

    #[test]
    fn two_quick_presses_at_the_same_place_are_a_double_click() {
        let mut router = TabletRouter::default();
        let events = routed(
            &mut router,
            &[
                (0, pen(10., true)),
                (50, pen(10., false)),
                (150, pen(12., true)),
                (200, pen(12., false)),
                (900, pen(12., true)),
            ],
        );
        let presses: Vec<&String> = events
            .iter()
            .filter(|event| event.contains("presses"))
            .collect();
        assert_eq!(
            presses,
            [
                "pen presses Left x1",
                "pen presses Left x2",
                "pen presses Left x1"
            ]
        );
    }

    #[test]
    fn the_other_end_and_the_first_button_erase_and_the_second_right_clicks() {
        let report = |change: fn(&mut PenReport)| {
            let mut report = PenReport {
                is_down: true,
                ..PenReport::default()
            };
            change(&mut report);
            let mut router = TabletRouter::default();
            routed(&mut router, &[(0, TabletReport::Pen(report))])
        };
        assert_eq!(
            report(|pen| pen.is_eraser = true)[1],
            "eraser presses Left x1"
        );
        assert_eq!(
            report(|pen| pen.first_button = true)[1],
            "eraser presses Left x1"
        );
        assert_eq!(
            report(|pen| pen.second_button = true)[1],
            "pen presses Right x1"
        );
    }

    #[test]
    fn a_pen_leaving_while_down_releases() {
        let mut router = TabletRouter::default();
        let events = routed(
            &mut router,
            &[(0, pen(10., true)), (10, TabletReport::PenLeft)],
        );
        assert_eq!(events.last().unwrap(), "pen releases Left");
    }

    #[test]
    fn a_finger_taps_or_scrolls_but_never_drags_the_empty_board() {
        let mut router = TabletRouter::default();
        let tap = routed(&mut router, &[(0, down(1, 10., 10.)), (80, up(1))]);
        assert_eq!(
            tap,
            [
                "finger hovers",
                "finger presses Left x1",
                "finger releases Left"
            ]
        );
        let pan = routed(
            &mut router,
            &[
                (1000, down(1, 10., 10.)),
                (1010, moved(1, 12., 10.)),
                (1020, moved(1, 30., 10.)),
                (1030, moved(1, 35., 14.)),
                (1040, up(1)),
            ],
        );
        assert_eq!(pan, ["scrolls 20,0", "scrolls 5,4"]);
    }

    #[test]
    fn a_finger_drags_what_can_be_grabbed() {
        let mut router = TabletRouter::default();
        let grabbed = TabletReport::FingerDown {
            id: 1,
            position: at(10., 10.),
            is_grabbed: true,
        };
        let events = routed(
            &mut router,
            &[
                (0, grabbed),
                (10, moved(1, 40., 10.)),
                (20, moved(1, 60., 10.)),
                (30, up(1)),
            ],
        );
        assert_eq!(
            events,
            [
                "finger hovers",
                "finger presses Left x1",
                "finger drags",
                "finger drags",
                "finger releases Left"
            ]
        );
    }

    #[test]
    fn fingers_taken_by_the_system_do_nothing_more() {
        let mut router = TabletRouter::default();
        let events = routed(
            &mut router,
            &[
                (0, down(1, 10., 10.)),
                (10, TabletReport::FingersCancelled),
                (20, moved(1, 60., 10.)),
                (30, up(1)),
            ],
        );
        assert!(events.is_empty());
    }

    #[test]
    fn a_finger_held_still_right_clicks_once() {
        let mut router = TabletRouter::default();
        routed(&mut router, &[(0, down(1, 10., 10.))]);
        assert!(router.wait(millis(300)).is_empty());
        let events: Vec<String> = router.wait(millis(520)).iter().map(in_words).collect();
        assert_eq!(events[1], "finger presses Right x1");
        assert!(router.wait(millis(900)).is_empty());
        assert!(routed(&mut router, &[(1000, up(1))]).is_empty());
    }

    #[test]
    fn two_fingers_move_and_zoom_together() {
        let mut router = TabletRouter::default();
        let events = routed(
            &mut router,
            &[
                (0, down(1, 100., 100.)),
                (5, down(2, 200., 100.)),
                (20, moved(2, 220., 100.)),
                (30, up(2)),
                (40, moved(1, 105., 100.)),
                (50, up(1)),
            ],
        );
        assert_eq!(events, ["scrolls 10,0", "zooms +0.20", "scrolls 5,0"]);
    }

    #[test]
    fn two_fingers_tapped_undo_and_three_redo() {
        let mut router = TabletRouter::default();
        let two = [
            (0, down(1, 100., 100.)),
            (5, down(2, 200., 100.)),
            (90, up(1)),
            (95, up(2)),
        ];
        assert_eq!(routed(&mut router, &two), ["undo"]);
        let three = [
            (1000, down(1, 100., 100.)),
            (1005, down(2, 200., 100.)),
            (1010, down(3, 300., 100.)),
            (1090, up(3)),
            (1095, up(2)),
            (1096, up(1)),
        ];
        assert_eq!(routed(&mut router, &three), ["redo"]);
        let slow = [
            (2000, down(1, 100., 100.)),
            (2005, down(2, 200., 100.)),
            (2900, up(1)),
            (2905, up(2)),
        ];
        assert!(
            routed(&mut router, &slow).is_empty(),
            "resting, not tapping"
        );
    }

    #[test]
    fn the_palm_does_nothing_while_the_pen_is_near_and_just_after() {
        let mut router = TabletRouter::default();
        routed(&mut router, &[(0, pen(10., true))]);
        let palm = routed(
            &mut router,
            &[
                (10, down(1, 300., 300.)),
                (20, moved(1, 340., 300.)),
                (30, up(1)),
                (40, TabletReport::PenLeft),
                (100, down(1, 300., 300.)),
                (120, up(1)),
            ],
        );
        assert_eq!(palm, ["pen releases Left"]);
        let finger = routed(&mut router, &[(600, down(1, 9., 9.)), (650, up(1))]);
        assert_eq!(finger.len(), 3, "a tap again: {finger:?}");
    }

    #[test]
    fn the_pen_coming_stops_what_a_finger_does() {
        let mut router = TabletRouter::default();
        let grabbed = TabletReport::FingerDown {
            id: 1,
            position: at(10., 10.),
            is_grabbed: true,
        };
        let events = routed(
            &mut router,
            &[
                (0, grabbed),
                (10, moved(1, 60., 10.)),
                (20, pen(200., false)),
                (30, moved(1, 90., 10.)),
                (40, up(1)),
            ],
        );
        assert_eq!(events[3..], ["finger releases Left", "pen hovers"]);
    }
}
