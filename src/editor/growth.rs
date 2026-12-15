//! Small things that grow into view and shrink away: the dots arrows hold
//! on, the outlines a whiteboard shows for a moment.
//!
//! A thing pops up quickly, a little too large, then settles; it shrinks
//! away faster. Only times are kept here: each frame says what is wanted
//! ([`Growths::follow`]), and the drawing reads how grown each thing is.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::time::{Duration, Instant};

use super::motion::ease_in;
use crate::theme;

/// Something growing, or shrinking.
#[derive(Clone, Copy, Debug)]
struct Growth {
    /// How grown it was when it last changed its mind.
    from: f32,
    is_wanted: bool,
    started: Instant,
}

impl Growth {
    /// How far it is, from 0 to 1, at `now`.
    fn progress(self, now: Instant) -> f32 {
        let milliseconds = if self.is_wanted {
            theme::GROWTH_MILLIS
        } else {
            theme::SHRINK_MILLIS
        };
        let elapsed = now.saturating_duration_since(self.started);
        (elapsed.as_secs_f32() / Duration::from_millis(milliseconds).as_secs_f32()).min(1.)
    }

    fn amount(self, now: Instant) -> f32 {
        let progress = self.progress(now);
        if self.is_wanted {
            self.from + (1. - self.from) * pop(progress)
        } else {
            self.from * (1. - ease_in(progress))
        }
    }
}

/// From 0 to 1, going a little past 1 on the way.
fn pop(progress: f32) -> f32 {
    /// How far past 1 it goes.
    const OVERSHOOT: f32 = 1.7;
    let left = progress - 1.;
    1. + (OVERSHOOT + 1.) * left.powi(3) + OVERSHOOT * left.powi(2)
}

/// The things of one kind on screen, each known by its `Key`.
#[derive(Debug)]
pub(super) struct Growths<Key> {
    things: HashMap<Key, Growth>,
}

impl<Key> Default for Growths<Key> {
    fn default() -> Self {
        Self {
            things: HashMap::new(),
        }
    }
}

impl<Key: Copy + Eq + Hash> Growths<Key> {
    /// Only `wanted` should be there from `now` on: the new ones start
    /// growing, the others start to shrink, and those gone are forgotten.
    pub(super) fn follow(&mut self, wanted: impl IntoIterator<Item = Key>, now: Instant) {
        let wanted: HashSet<Key> = wanted.into_iter().collect();
        self.things
            .retain(|_, growth| growth.is_wanted || growth.progress(now) < 1.);
        for (key, growth) in &mut self.things {
            let is_wanted = wanted.contains(key);
            if growth.is_wanted != is_wanted {
                *growth = Growth {
                    from: growth.amount(now),
                    is_wanted,
                    started: now,
                };
            }
        }
        for key in wanted {
            self.things.entry(key).or_insert(Growth {
                from: 0.,
                is_wanted: true,
                started: now,
            });
        }
    }

    /// Everything at its end at once, for those who asked for less motion.
    pub(super) fn settle(&mut self) {
        self.things.retain(|_, growth| growth.is_wanted);
        for growth in self.things.values_mut() {
            growth.from = 1.;
        }
    }

    /// Whether something still grows or shrinks: another frame is needed.
    pub(super) fn is_moving(&self, now: Instant) -> bool {
        self.things
            .values()
            .any(|growth| growth.progress(now) < 1. && (growth.from < 1. || !growth.is_wanted))
    }

    /// How grown `key` is, 0 when it isn't there.
    pub(super) fn amount(&self, key: Key, now: Instant) -> f32 {
        self.things
            .get(&key)
            .map_or(0., |growth| growth.amount(now))
    }

    /// Everything there, with how grown it is.
    pub(super) fn amounts(&self, now: Instant) -> impl Iterator<Item = (Key, f32)> + '_ {
        self.things
            .iter()
            .map(move |(key, growth)| (*key, growth.amount(now)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(start: Instant, milliseconds: u64) -> Instant {
        start + Duration::from_millis(milliseconds)
    }

    #[test]
    fn a_thing_grows_past_its_size_then_settles_and_shrinks_away() {
        let start = Instant::now();
        let mut growths = Growths::default();
        growths.follow([1], start);
        assert_eq!(growths.amount(1, start), 0.);
        assert!(growths.is_moving(start));
        let largest = (0..=theme::GROWTH_MILLIS)
            .map(|elapsed| growths.amount(1, after(start, elapsed)))
            .fold(0., f32::max);
        assert!(largest > 1. && largest < 1.2, "{largest}");
        let grown = after(start, theme::GROWTH_MILLIS);
        assert_eq!(growths.amount(1, grown), 1.);
        assert!(!growths.is_moving(grown));

        growths.follow([], grown);
        let half = after(grown, theme::SHRINK_MILLIS / 2);
        assert!((0.1..1.).contains(&growths.amount(1, half)));
        growths.follow([], after(grown, theme::SHRINK_MILLIS));
        assert_eq!(growths.amounts(grown).count(), 0, "forgotten");
    }

    #[test]
    fn a_thing_wanted_again_grows_from_where_it_was() {
        let start = Instant::now();
        let mut growths = Growths::default();
        growths.follow([1], start);
        let grown = after(start, theme::GROWTH_MILLIS);
        growths.follow([], grown);
        let half = after(grown, theme::SHRINK_MILLIS / 2);
        let before = growths.amount(1, half);
        growths.follow([1], half);
        assert_eq!(growths.amount(1, half), before);
    }

    #[test]
    fn with_less_motion_everything_is_there_at_once() {
        let start = Instant::now();
        let mut growths = Growths::default();
        growths.follow([1], start);
        growths.settle();
        assert_eq!(growths.amount(1, start), 1.);
        assert!(!growths.is_moving(start));
        growths.follow([], start);
        growths.settle();
        assert_eq!(growths.amount(1, start), 0.);
    }
}
