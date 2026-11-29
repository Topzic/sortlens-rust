//! The phone host's launch report (SL-J10, M1).
//!
//! On iOS, `eprintln!` goes nowhere a person or a developer can read: a build that dies before the
//! first frame leaves a black screen and no reason. The host therefore writes the few events that
//! explain a launch — it reached Rust, `run` failed, or the process panicked — into one small file
//! in the app's private directory, and `cargo xtask ios sim` reads the newest one back after
//! launching.
//!
//! The file is a diagnostic, not the catalog: it is capped, it is replaced atomically, and nothing
//! in the app reads it. Recording never fails a launch by itself; every caller ignores the result.

use std::fs;
use std::path::Path;

/// The report's name inside the app's private directory.
pub const FILE: &str = "launch-report.log";

/// The most the report may occupy, so a crash loop cannot grow it without bound. The oldest lines
/// go first; the newest failure is the one that matters.
pub const LIMIT: usize = 8 * 1024;

/// The most of one message the report keeps, so one panic cannot push every earlier line out.
const MESSAGE_LIMIT: usize = 2 * 1024;

/// What a launch report line says happened.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    /// The Rust entry point was reached.
    Launch,
    /// `run` returned an error, so no frame is coming.
    Run,
    /// The process panicked; the default hook still prints it to the OS log.
    Panic,
    /// The app came to the front, carrying the host's activation count.
    Foreground,
    /// The app left the front, carrying the activation it last answered.
    Background,
}

impl Event {
    /// The word a report line carries.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Launch => "launch",
            Self::Run => "run",
            Self::Panic => "panic",
            Self::Foreground => "foreground",
            Self::Background => "background",
        }
    }

    /// The event a word names, or `None` for a line this build did not write.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "launch" => Some(Self::Launch),
            "run" => Some(Self::Run),
            "panic" => Some(Self::Panic),
            "foreground" => Some(Self::Foreground),
            "background" => Some(Self::Background),
            _ => None,
        }
    }

    /// Whether this event means no frame follows.
    #[must_use]
    pub fn is_failure(self) -> bool {
        matches!(self, Self::Run | Self::Panic)
    }
}

/// One line of the report.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Entry {
    /// Microseconds since the Unix epoch, so the host can tell this launch from an older one even
    /// when both fall in the same second.
    pub at: u64,
    /// What happened.
    pub event: Event,
    /// The one-line detail, already flattened.
    pub message: String,
}

impl Entry {
    fn line(&self) -> String {
        format!("{}\t{}\t{}\n", self.at, self.event.name(), one_line(&self.message))
    }

    fn parse(line: &str) -> Option<Self> {
        let mut parts = line.splitn(3, '\t');
        let at = parts.next()?.parse().ok()?;
        let event = Event::parse(parts.next()?)?;
        let message = parts.next().unwrap_or_default().to_string();
        Some(Self { at, event, message })
    }
}

/// A message the report can keep on one line: tabs and newlines become spaces, and a panic's long
/// payload is bounded before it is written.
fn one_line(message: &str) -> String {
    message
        .chars()
        .take(MESSAGE_LIMIT)
        .map(|character| match character {
            '\n' | '\r' | '\t' => ' ',
            other => other,
        })
        .collect()
}

/// Append one event to the report under `data_dir`, oldest lines falling off the front. The write
/// is a temporary file plus a rename, so a reader never sees half a line.
pub fn record(data_dir: &Path, entry: &Entry) -> std::io::Result<()> {
    let path = data_dir.join(FILE);
    fs::create_dir_all(data_dir)?;
    let mut report = fs::read(&path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default();
    report.push_str(&entry.line());
    while report.len() > LIMIT {
        let Some(end) = report.find('\n') else {
            report.clear();
            break;
        };
        report.drain(..=end);
    }
    let temporary = data_dir.join(format!("{FILE}.tmp"));
    fs::write(&temporary, report.as_bytes())?;
    fs::rename(&temporary, &path)
}

/// Record an event now, ignoring a failed write: a launch must not fail because its diagnostic
/// could not be kept.
pub fn record_now(data_dir: &Path, event: Event, message: &str) {
    let entry = Entry {
        at: unix_now(),
        event,
        message: message.to_string(),
    };
    let _ = record(data_dir, &entry);
}

/// Which side of the front a scene transition describes. The host's scene delegate counts each
/// activation already; writing the count here is what makes a resume visible in the report instead
/// of only in the app's own frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScenePhase {
    /// The app became active, with the host's activation count.
    Foreground,
    /// The app entered the background, with the activation it last counted.
    Background,
}

impl ScenePhase {
    fn event(self) -> Event {
        match self {
            Self::Foreground => Event::Foreground,
            Self::Background => Event::Background,
        }
    }

    fn message(self, generation: u64) -> String {
        match self {
            Self::Foreground => format!("activation {generation}"),
            Self::Background => format!("left the front at activation {generation}"),
        }
    }
}

/// Append one scene transition to the report, ignoring a failed write like every other diagnostic.
/// The report is capped and replaced atomically, so a resume cannot grow it without bound.
pub fn record_scene(data_dir: &Path, generation: u64, phase: ScenePhase) {
    record_now(data_dir, phase.event(), &phase.message(generation));
}

/// The directory the entry point chose, kept for the scene delegate's later calls.
#[cfg(target_os = "ios")]
static DATA_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Keep the directory the report lives in. The entry point calls this before the event loop owns
/// the thread; the scene delegate appends from UIKit's callbacks afterward.
#[cfg(target_os = "ios")]
pub fn remember_dir(data_dir: &Path) {
    let _ = DATA_DIR.set(data_dir.to_path_buf());
}

/// The kept directory, or None on a build that never called remember_dir.
#[cfg(target_os = "ios")]
#[must_use]
pub fn remembered_dir() -> Option<&'static Path> {
    DATA_DIR.get().map(std::path::PathBuf::as_path)
}

/// The report's newest parseable entry, or `None` when there is no report or no line this build
/// understands. A damaged tail never hides an earlier good line.
#[must_use]
pub fn newest(data_dir: &Path) -> Option<Entry> {
    let report = fs::read_to_string(data_dir.join(FILE)).ok()?;
    newest_in(&report)
}

/// [`newest`] over text the caller already read.
#[must_use]
pub fn newest_in(report: &str) -> Option<Entry> {
    report.lines().rev().find_map(Entry::parse)
}

/// Microseconds since the Unix epoch, or zero if the clock is before it. A launch and the host
/// reading it can fall in the same second, so seconds are too coarse to attribute a failure.
#[must_use]
pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_micros()).unwrap_or(u64::MAX))
}

/// Replace the process's panic hook with one that records the panic before the default hook still
/// prints it. The app's own directory is captured, because the hook can run on any thread.
#[cfg(target_os = "ios")]
pub fn install_panic_hook(data_dir: &Path) {
    let previous = std::panic::take_hook();
    let directory = data_dir.to_path_buf();
    std::panic::set_hook(Box::new(move |info| {
        record_now(&directory, Event::Panic, &info.to_string());
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!("sortlens-launch-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        directory
    }

    #[test]
    fn the_newest_entry_is_the_one_the_host_reads() {
        let directory = fixture("newest");
        record(
            &directory,
            &Entry {
                at: 10,
                event: Event::Launch,
                message: "starting".into(),
            },
        )
        .expect("the first line is written");
        record(
            &directory,
            &Entry {
                at: 11,
                event: Event::Run,
                message: "no Metal adapter".into(),
            },
        )
        .expect("the failure is written");
        let latest = newest(&directory).expect("a report exists");
        assert_eq!(latest.event, Event::Run);
        assert_eq!(latest.at, 11);
        assert_eq!(latest.message, "no Metal adapter");
        record(
            &directory,
            &Entry {
                at: 12,
                event: Event::Launch,
                message: "again".into(),
            },
        )
        .expect("the next launch is written");
        assert_eq!(newest(&directory).expect("a report exists").event, Event::Launch);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_long_message_stays_on_one_line() {
        let directory = fixture("one-line");
        record(
            &directory,
            &Entry {
                at: 20,
                event: Event::Panic,
                message: "line one\nline two\tand\rthree".into(),
            },
        )
        .expect("the panic is written");
        let text = fs::read_to_string(directory.join(FILE)).expect("the report is readable");
        assert_eq!(text.lines().count(), 1, "a panic is one report line");
        let newest = newest(&directory).expect("a report exists");
        assert_eq!(newest.message, "line one line two and three");
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_report_keeps_the_newest_lines_under_its_limit() {
        let directory = fixture("cap");
        for at in 0..200 {
            record(
                &directory,
                &Entry {
                    at,
                    event: Event::Launch,
                    message: "x".repeat(200),
                },
            )
            .expect("each line is written");
        }
        let bytes = fs::metadata(directory.join(FILE)).expect("a report exists").len();
        assert!(bytes <= LIMIT as u64, "a crash loop grew the report to {bytes} bytes");
        let text = fs::read_to_string(directory.join(FILE)).expect("the report is readable");
        let first = text.lines().next().and_then(Entry::parse).expect("the first kept line parses");
        assert!(first.at > 0, "the oldest lines go first");
        assert_eq!(newest(&directory).expect("a report exists").at, 199);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_damaged_line_does_not_hide_the_last_good_one() {
        let directory = fixture("damaged");
        fs::create_dir_all(&directory).expect("the fixture directory is created");
        fs::write(
            directory.join(FILE),
            "5\tlaunch\tstarted\nnot a report line\n7\tunknown\twhatever\n",
        )
        .expect("the fixture is written");
        let newest = newest(&directory).expect("the earlier good line survives");
        assert_eq!(newest.at, 5);
        assert_eq!(newest.event, Event::Launch);
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn no_report_is_no_entry_rather_than_a_guess() {
        let directory = fixture("missing");
        assert_eq!(newest(&directory), None);
        assert_eq!(newest_in(""), None);
        assert_eq!(newest_in("garbage\n"), None);
    }

    /// A launch report that only names the launch cannot tell a resume from the first frame. The
    /// scene count is written with each transition, and a return is not a failure, so the host's
    /// reader keeps showing the app as healthy.
    #[test]
    fn a_return_to_the_front_and_a_departure_are_report_lines_with_their_count() {
        let directory = fixture("scene");
        record_scene(&directory, 1, ScenePhase::Foreground);
        let arrived = newest(&directory).expect("the activation is written");
        assert_eq!(arrived.event, Event::Foreground);
        assert_eq!(arrived.message, "activation 1");
        assert!(!arrived.event.is_failure(), "coming to the front is not a failure");

        record_scene(&directory, 1, ScenePhase::Background);
        let left = newest(&directory).expect("the departure is written");
        assert_eq!(left.event, Event::Background);
        assert_eq!(left.message, "left the front at activation 1");
        assert!(!left.event.is_failure(), "leaving the front is not a failure");

        record_scene(&directory, 3, ScenePhase::Foreground);
        assert_eq!(
            newest(&directory).expect("the resume is written").message,
            "activation 3",
            "the count moves with the host's generation"
        );
        let text = fs::read_to_string(directory.join(FILE)).expect("the report is readable");
        assert_eq!(text.lines().count(), 3, "one line per transition");
        let _ = fs::remove_dir_all(&directory);
    }
}
