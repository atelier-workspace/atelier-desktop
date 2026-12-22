//! The app's log: a text file where the app writes what happens (errors,
//! refusals, timings), and, when the app crashes, why and where.
//!
//! - **Where**: `~/Library/Logs/Atelier/atelier.log` on macOS (where the
//!   Console app finds it), `$XDG_STATE_HOME/atelier/atelier.log` (or
//!   `~/.local/state/atelier/atelier.log`) elsewhere; "Atelier Dev" and
//!   `atelier-dev` for a build that isn't official.
//! - **How much**: past [`MAX_LOG_BYTES`] at launch, the file becomes
//!   `atelier.old.log` (replacing the older one) and a new one starts: at
//!   most two files.
//! - **What**: one line per message, with the time (UTC), its level and
//!   where it comes from: `2026-11-27 20:41:05Z WARN atelier::editor: …`.
//!   Messages are also written to the terminal, as before.
//! - **Never** the content of the pages: the workspace is encrypted, the log
//!   isn't. Only events and errors are logged.
//! - **Crashes**: a panic writes its message and the backtrace to the log,
//!   then leaves a mark next to it; the next launch finds the mark, removes
//!   it, and the editor says the app closed unexpectedly (see
//!   [`take_crash_mark`]).
//!
//! The app writes with the `log` crate's macros (`log::warn!`…), like most
//! Rust programs; this module is where those messages go.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use log::{Level, LevelFilter, Log, Metadata, Record};

/// The log file's name.
pub const LOG_FILE_NAME: &str = "atelier.log";
/// The previous log file's name, after a rotation.
const OLD_LOG_FILE_NAME: &str = "atelier.old.log";
/// The mark a crash leaves next to the log.
const CRASH_MARK_NAME: &str = "crashed";
/// Past this size at launch, the log file is set aside.
pub const MAX_LOG_BYTES: u64 = 1024 * 1024;

/// The log file, once the log is started.
static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();
/// Whether the app crashed last time, until the editor says so.
static CRASHED_LAST_TIME: AtomicBool = AtomicBool::new(false);

/// The folder of the log on this system, `None` without a home folder.
/// Like the data folder, a development build logs apart ("Atelier Dev"),
/// so its crashes never make the installed app say it crashed.
pub fn log_folder() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let official = crate::build_kind::BUILD_KIND.is_installed_app();
    if cfg!(target_os = "macos") {
        let name = if official { "Atelier" } else { "Atelier Dev" };
        return home.map(|home| home.join("Library/Logs").join(name));
    }
    let name = if official { "atelier" } else { "atelier-dev" };
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|state| state.is_absolute())
        .or_else(|| home.map(|home| home.join(".local/state")))
        .map(|state| state.join(name))
}

/// Starts the log in `folder`: sets the file aside if it is too large,
/// sends the `log` crate's messages there, and writes crashes there too.
/// Fails if the folder or the file can't be made (the app then logs to the
/// terminal only).
pub fn start(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    set_aside_if_large(folder)?;
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(folder.join(LOG_FILE_NAME))?;
    let logger = FileLogger {
        file: Mutex::new(file),
    };
    // Only one logger per program: a second start keeps the first.
    if log::set_boxed_logger(Box::new(logger)).is_ok() {
        log::set_max_level(if cfg!(debug_assertions) {
            LevelFilter::Debug
        } else {
            LevelFilter::Info
        });
    }
    write_crashes_to(folder.to_path_buf());
    let _ = LOG_PATH.set(folder.join(LOG_FILE_NAME));
    if take_crash_mark(folder) {
        CRASHED_LAST_TIME.store(true, Ordering::Relaxed);
        log::warn!("the previous run of Atelier crashed (see above)");
    }
    Ok(())
}

/// The log file, `None` when the log isn't started.
pub fn log_path() -> Option<&'static Path> {
    LOG_PATH.get().map(PathBuf::as_path)
}

/// Whether the app crashed last time it ran: `true` once, for `main`.
pub fn crashed_last_time() -> bool {
    CRASHED_LAST_TIME.swap(false, Ordering::Relaxed)
}

/// Whether the app crashed last time it ran: removes the mark the crash
/// left, so it is reported once.
pub fn take_crash_mark(folder: &Path) -> bool {
    fs::remove_file(folder.join(CRASH_MARK_NAME)).is_ok()
}

/// Renames the log to the old log's name when it is past
/// [`MAX_LOG_BYTES`], replacing the older one.
fn set_aside_if_large(folder: &Path) -> io::Result<()> {
    let log_path = folder.join(LOG_FILE_NAME);
    match fs::metadata(&log_path) {
        Ok(metadata) if metadata.len() > MAX_LOG_BYTES => {
            fs::rename(&log_path, folder.join(OLD_LOG_FILE_NAME))
        }
        _ => Ok(()),
    }
}

/// Makes panics write their message and backtrace to the log, and leave
/// the crash mark, before the usual report on the terminal.
fn write_crashes_to(folder: PathBuf) {
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        // Written directly, not through the logger: the panic may come
        // from inside it.
        let backtrace = std::backtrace::Backtrace::force_capture();
        let report = format!(
            "{} CRASH {panic}\n{backtrace}\n",
            timestamp(SystemTime::now())
        );
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(folder.join(LOG_FILE_NAME))
        {
            let _ = file.write_all(report.as_bytes());
        }
        let _ = File::create(folder.join(CRASH_MARK_NAME));
        previous_hook(panic);
    }));
}

/// Writes the `log` crate's messages to the log file and the terminal.
struct FileLogger {
    file: Mutex<File>,
}

impl Log for FileLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let message = record.args().to_string();
        if is_closed_window_noise(record.target(), &message)
            || is_sync_chatter(record.target(), record.level())
        {
            return;
        }
        let line = log_line(SystemTime::now(), record.level(), record.target(), &message);
        eprint!("{line}");
        if let Ok(mut file) = self.file.lock() {
            let _ = file.write_all(line.as_bytes());
        }
    }

    fn flush(&self) {
        if let Ok(mut file) = self.file.lock() {
            let _ = file.flush();
        }
    }
}

/// Whether a message is GPUI's `window not found` (`gpui::window`): on
/// macOS, closing a window tells it it is no longer active, but GPUI does
/// so in a task that runs after it has removed the window, and logs the
/// window missing as an error. Nothing is lost: the window is gone, and
/// what closing it does has run. Only that message of that module is left
/// out, so other errors of GPUI's windows are still written.
fn is_closed_window_noise(target: &str, message: &str) -> bool {
    target == "gpui::window" && message == "window not found"
}

/// The libraries sync runs on (ADR 0083): they describe every packet,
/// every mDNS answer and every merge, hundreds of lines a minute. Only
/// their warnings and errors are kept; what sync does is logged by the app
/// (`sync: …`).
const CHATTY_LIBRARIES: [&str; 14] = [
    "loro",
    "loro_internal",
    "iroh",
    "mdns_sd",
    "swarm_discovery",
    "noq",
    "acto",
    "igd_next",
    "hyper_util",
    "portmapper",
    "netwatch",
    "hickory",
    "rustls",
    "tracing",
];

/// Whether a record is a sync library's chatter (see
/// [`CHATTY_LIBRARIES`]).
fn is_sync_chatter(target: &str, level: Level) -> bool {
    level > Level::Warn
        && CHATTY_LIBRARIES.iter().any(|library| {
            target == *library
                || target
                    .strip_prefix(library)
                    .is_some_and(|rest| rest.starts_with("::") || rest.starts_with('_'))
        })
}

/// One line of the log: the time, the level, where it comes from, the
/// message (its line breaks kept on one line).
fn log_line(now: SystemTime, level: Level, target: &str, message: &str) -> String {
    format!(
        "{} {level} {target}: {}\n",
        timestamp(now),
        message.replace('\n', " ⏎ ")
    )
}

/// A time as `2026-11-27 20:41:05Z` (UTC): readable, and sorted as text.
fn timestamp(now: SystemTime) -> String {
    let seconds = now
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let (year, month, day) = date_of_day(seconds / 86_400);
    let in_day = seconds % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}Z",
        in_day / 3600,
        in_day % 3600 / 60,
        in_day % 60
    )
}

/// The year, month and day of a day counted from 1970-01-01, in the
/// Gregorian calendar (Howard Hinnant's `civil_from_days`).
fn date_of_day(days: u64) -> (u64, u64, u64) {
    let days = days + 719_468;
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_sync_libraries_keep_only_their_warnings() {
        assert!(is_sync_chatter("loro_internal::txn", Level::Debug));
        assert!(is_sync_chatter("iroh::socket", Level::Debug));
        assert!(is_sync_chatter("mdns_sd::service_daemon", Level::Debug));
        assert!(is_sync_chatter("swarm_discovery::sender", Level::Debug));
        assert!(!is_sync_chatter("iroh::socket", Level::Warn));
        assert!(!is_sync_chatter("atelier::editor::sync", Level::Info));
        // Only whole names: a library whose name starts the same is kept.
        assert!(!is_sync_chatter("irohmatic", Level::Info));
    }

    #[test]
    fn a_window_told_it_is_inactive_after_closing_is_not_logged() {
        // No logger is installed in the tests: errors must be let through.
        log::set_max_level(log::LevelFilter::Error.max(log::max_level()));
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("atelier.log");
        let logger = FileLogger {
            file: Mutex::new(File::create(&path).unwrap()),
        };
        let log = |target: &str, message: &str| {
            logger.log(
                &Record::builder()
                    .level(Level::Error)
                    .target(target)
                    .args(format_args!("{message}"))
                    .build(),
            );
        };
        log("gpui::window", "window not found");
        log("gpui::window", "the window broke");
        log("atelier::editor", "window not found");
        let written = fs::read_to_string(&path).unwrap();
        assert!(!written.contains("gpui::window: window not found"));
        assert!(written.contains("gpui::window: the window broke"));
        assert!(written.contains("atelier::editor: window not found"));
    }

    #[test]
    fn times_are_written_in_utc_as_sortable_text() {
        assert_eq!(timestamp(UNIX_EPOCH), "1970-01-01 00:00:00Z");
        // 2026-11-27 20:41:05 UTC.
        let moment = UNIX_EPOCH + Duration::from_secs(1_795_812_065);
        assert_eq!(timestamp(moment), "2026-11-27 20:41:05Z");
        // A leap day.
        let leap_day = UNIX_EPOCH + Duration::from_secs(951_782_400);
        assert_eq!(timestamp(leap_day), "2000-02-29 00:00:00Z");
    }

    #[test]
    fn a_line_has_the_time_level_target_and_a_one_line_message() {
        let line = log_line(
            UNIX_EPOCH,
            Level::Warn,
            "atelier::editor",
            "too big\nreally",
        );
        assert_eq!(
            line,
            "1970-01-01 00:00:00Z WARN atelier::editor: too big ⏎ really\n"
        );
    }

    #[test]
    fn a_large_log_is_set_aside_and_a_small_one_kept() {
        let folder = tempfile::tempdir().unwrap();
        let log_path = folder.path().join(LOG_FILE_NAME);
        fs::write(&log_path, "short").unwrap();
        set_aside_if_large(folder.path()).unwrap();
        assert!(log_path.exists());

        fs::write(&log_path, vec![b'x'; MAX_LOG_BYTES as usize + 1]).unwrap();
        set_aside_if_large(folder.path()).unwrap();
        assert!(!log_path.exists());
        assert!(folder.path().join(OLD_LOG_FILE_NAME).exists());
    }

    #[test]
    fn a_crash_mark_is_reported_once() {
        let folder = tempfile::tempdir().unwrap();
        assert!(!take_crash_mark(folder.path()));
        File::create(folder.path().join(CRASH_MARK_NAME)).unwrap();
        assert!(take_crash_mark(folder.path()));
        assert!(!take_crash_mark(folder.path()));
    }
}
