//! Performance measurements printed in the terminal, to compare with the
//! budget of `architecture/desktop-interface.md` (docs repository).
//!
//! Off by default. `--timings` (or `--stress`, `--stress-databases`,
//! `--stress-whiteboard`) turns them on, and each
//! measurement is printed as one line:
//!
//! ```text
//! [timing] page opened: 12.4 ms
//! ```
//!
//! Durations that end "on the next frame" are measured until GPUI starts
//! the frame after the one that shows the change: what the user waits for.
//!
//! `--scroll-test` scrolls the open page (or whiteboard) by itself, one step per frame, and
//! prints how regular the frames were ([`FrameIntervals`]). `--typing-test`
//! types 250 keys by itself and prints how long each key took to handle and
//! to show, and how long each save took ([`duration_summary`]).

use std::cell::Cell;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// When the program started, for the startup time.
static PROCESS_START: OnceLock<Instant> = OnceLock::new();

/// Whether measurements are printed (read once from the arguments).
static TIMINGS_ENABLED: OnceLock<bool> = OnceLock::new();

/// Records the start of the program and reads the arguments. Called first
/// thing in `main`.
pub fn start() {
    PROCESS_START.get_or_init(Instant::now);
    TIMINGS_ENABLED.get_or_init(|| {
        std::env::args().any(|arg| {
            matches!(
                arg.as_str(),
                "--timings"
                    | "--stress"
                    | "--stress-databases"
                    | "--stress-whiteboard"
                    | "--stress-previews"
            )
        })
    });
}

/// Whether measurements are printed.
pub fn enabled() -> bool {
    TIMINGS_ENABLED.get().copied().unwrap_or(false)
}

/// When the program started (or now, if [`start`] was never called).
pub fn process_start() -> Instant {
    *PROCESS_START.get_or_init(Instant::now)
}

/// Prints one measurement, if measurements are enabled.
pub fn report(measured: &str, duration: Duration) {
    if enabled() {
        log::info!(
            "timing: {measured}: {:.1} ms",
            duration.as_secs_f64() * 1000.
        );
    }
}

/// Count, average, median, 95th percentile and worst of a list of
/// durations, in milliseconds: `"250 × avg 0.12 ms, median 0.10, p95 0.30, worst 1.40"`.
pub fn duration_summary(durations: &[Duration]) -> String {
    if durations.is_empty() {
        return "none".to_string();
    }
    let mut milliseconds: Vec<f64> = durations
        .iter()
        .map(|duration| duration.as_secs_f64() * 1000.)
        .collect();
    milliseconds.sort_by(f64::total_cmp);
    let at =
        |fraction: f64| milliseconds[((milliseconds.len() - 1) as f64 * fraction).round() as usize];
    let average = milliseconds.iter().sum::<f64>() / milliseconds.len() as f64;
    format!(
        "{} × avg {average:.2} ms, median {:.2}, p95 {:.2}, worst {:.2}",
        milliseconds.len(),
        at(0.5),
        at(0.95),
        at(1.)
    )
}

/// Time spent in one kind of work, and how many times it ran, since it was
/// last read: how much a frame spends computing the views of databases
/// (`--scroll-test` reads it at every frame).
#[derive(Debug, Default)]
pub struct WorkMeter {
    spent: Cell<Duration>,
    runs: Cell<u32>,
}

impl WorkMeter {
    /// Runs `work`, adding its time to the meter.
    pub fn measure<Output>(&self, work: impl FnOnce() -> Output) -> Output {
        let started = Instant::now();
        let output = work();
        self.spent.set(self.spent.get() + started.elapsed());
        self.runs.set(self.runs.get() + 1);
        output
    }

    /// The time spent and the runs since the last call, and starts again
    /// from zero.
    pub fn take(&self) -> (Duration, u32) {
        (self.spent.take(), self.runs.take())
    }
}

/// The time between consecutive frames during an animation or a scroll.
///
/// When every frame is ready in time, the interval is the screen's refresh
/// interval (16.7 ms at 60 Hz, 8.3 ms at 120 Hz, 6.1 ms at 165 Hz). A frame
/// that took more than one and a half refreshes is "late": the eye sees a
/// stutter.
#[derive(Debug, Default)]
pub struct FrameIntervals {
    last_frame: Option<Instant>,
    intervals: Vec<Duration>,
}

impl FrameIntervals {
    /// Records that a frame starts now.
    pub fn record_frame(&mut self) {
        let now = Instant::now();
        if let Some(last_frame) = self.last_frame {
            self.intervals.push(now - last_frame);
        }
        self.last_frame = Some(now);
    }

    /// A one-line summary: the screen's refresh rate (estimated from the
    /// median interval), the average and worst intervals, and late frames.
    pub fn summary(&self) -> String {
        if self.intervals.is_empty() {
            return "no frames".to_string();
        }
        let mut milliseconds: Vec<f64> = self
            .intervals
            .iter()
            .map(|interval| interval.as_secs_f64() * 1000.)
            .collect();
        milliseconds.sort_by(f64::total_cmp);
        let refresh = milliseconds[milliseconds.len() / 2];
        let average = milliseconds.iter().sum::<f64>() / milliseconds.len() as f64;
        let worst = milliseconds.last().copied().unwrap_or_default();
        let late_frames: Vec<String> = self
            .intervals
            .iter()
            .enumerate()
            .filter(|(_, interval)| interval.as_secs_f64() * 1000. > refresh * 1.5)
            .map(|(frame_number, interval)| {
                format!("#{frame_number} {:.0} ms", interval.as_secs_f64() * 1000.)
            })
            .collect();
        // The first few late frames are enough to see where it happened.
        const LATE_FRAMES_SHOWN: usize = 5;
        let late_details = match late_frames.len() {
            0 => String::new(),
            count if count <= LATE_FRAMES_SHOWN => format!(" ({})", late_frames.join(", ")),
            count => format!(
                " ({}, and {} more)",
                late_frames[..LATE_FRAMES_SHOWN].join(", "),
                count - LATE_FRAMES_SHOWN
            ),
        };
        format!(
            "{} frames at about {:.0} Hz: average {average:.1} ms, worst {worst:.1} ms, {} late{late_details}",
            milliseconds.len(),
            1000. / refresh,
            late_frames.len(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_work_meter_counts_runs_until_it_is_read() {
        let meter = WorkMeter::default();
        assert_eq!(meter.measure(|| 2 + 2), 4);
        meter.measure(|| ());
        assert_eq!(meter.take().1, 2);
        assert_eq!(meter.take(), (Duration::ZERO, 0));
    }

    #[test]
    fn regular_frames_are_never_late() {
        let frames = FrameIntervals {
            last_frame: None,
            intervals: vec![Duration::from_micros(16_667); 10],
        };
        assert!(frames.summary().ends_with("0 late"), "{}", frames.summary());
    }

    #[test]
    fn a_frame_twice_as_long_is_late() {
        let mut intervals = vec![Duration::from_micros(8_333); 9];
        intervals.push(Duration::from_micros(16_667));
        let frames = FrameIntervals {
            last_frame: None,
            intervals,
        };
        assert!(frames.summary().contains("120 Hz"), "{}", frames.summary());
        assert!(
            frames.summary().contains("1 late (#9 17 ms)"),
            "{}",
            frames.summary()
        );
    }
}
