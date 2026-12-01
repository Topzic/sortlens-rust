//! The crash report: what a window that vanished leaves behind.
//!
//! A release build opened from Explorer has no console, so a panic's message is discarded and the
//! window simply disappears; Windows files no dump for an unwound Rust panic either. The phone app
//! keeps a launch report for the same reason (`apps/sortlens-mobile/src/launch.rs`); this is the
//! desktop's: one line per launch, close or panic, beside the library so it outlives the binary.
//!
//! The report is diagnostic, never interface: nothing reads it back, and a failed write is ignored
//! like every other diagnostic.

use std::fs;
use std::path::{Path, PathBuf};

/// The report's name, in the library's parent directory.
pub const FILE: &str = "crash.log";

/// How much history the report keeps.
///
/// A panic loop (one file the decoder cannot survive, one folder the scan cannot finish) can add a
/// line a second, so the report is bounded instead of growing without one.
const KEEP: usize = 32 * 1024;

/// The panic hook: record what happened, then let the default hook print it as usual.
///
/// Installed before the window exists, because a panic during startup is the case with the fewest
/// other traces. The directory is captured rather than looked up inside the hook, which may run on
/// any thread, including one the event loop has already shut down.
pub fn install(dir: &Path) {
    let previous = std::panic::take_hook();
    let directory = dir.to_path_buf();
    std::panic::set_hook(Box::new(move |info| {
        let _ = record(&directory, &describe(info));
        previous(info);
    }));
}

/// One line in the report: seconds since the epoch, the version and build, then the note.
///
/// The timestamp is machine-sortable rather than pretty: the file's own modification time is the
/// readable clock, and this is what pairs a line with a log kept elsewhere.
pub fn record(dir: &Path, note: &str) -> std::io::Result<()> {
    let path = dir.join(FILE);
    let mut text = fs::read_to_string(&path).unwrap_or_default();
    text.push_str(&format!("{} {} {note}\n", stamp(), build()));
    if text.len() > KEEP {
        text = tail(&text, KEEP).to_string();
    }
    fs::create_dir_all(dir)?;
    // Written whole and renamed over the old report, so a reader never sees half a line.
    let temporary = dir.join("crash.log.tmp");
    fs::write(&temporary, text)?;
    fs::rename(&temporary, &path)
}

/// The panic as one line: the message and the source location, which is the part a bare message
/// often leaves out.
fn describe(info: &std::panic::PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    let message = payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "non-string panic payload".to_string());
    match info.location() {
        Some(location) => format!("panic at {}:{}:{}: {message}", location.file(), location.line(), location.column()),
        None => format!("panic: {message}"),
    }
}

/// Seconds since the Unix epoch, or zero if the clock is before it.
fn stamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0)
}

/// The version and the profile, so a report says which binary produced it: a debug build is slow
/// enough to look like a hang, and that difference is worth having in the line.
fn build() -> String {
    let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
    format!("{} {profile}", env!("CARGO_PKG_VERSION"))
}

/// The directory beside the library that the report and the settings both live in.
#[must_use]
pub fn directory(library: &Path) -> PathBuf {
    // `parent` answers Some("") for a bare name, which is no directory at all: the library's own
    // directory is the honest answer there.
    library
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map_or_else(|| library.to_path_buf(), Path::to_path_buf)
}

/// The newest `keep` bytes of `text`, moved forward to a line boundary so the first line of a
/// trimmed report is a whole record rather than the end of one.
fn tail(text: &str, keep: usize) -> &str {
    if text.len() <= keep {
        return text;
    }
    let mut start = text.len() - keep;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    match text[start..].find('\n') {
        Some(offset) => &text[start + offset + 1..],
        None => &text[start..],
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!("sortlens-crash-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        directory
    }

    /// A second record follows the first and the newest is the last line: the history is the point.
    #[test]
    fn records_are_appended_and_the_newest_is_last() {
        let dir = fixture("append");
        record(&dir, "launch").expect("the first line is written");
        record(&dir, "panic at a.rs:1:1: boom").expect("the second is written");
        let report = fs::read_to_string(dir.join(FILE)).expect("a report exists");
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(lines.len(), 2, "two records, no blank lines: {report:?}");
        assert!(lines[0].ends_with(" launch"), "the launch is the older record: {report:?}");
        assert!(lines[1].ends_with("panic at a.rs:1:1: boom"), "the panic is the newest: {report:?}");
        assert!(lines[1].contains(build().as_str()), "every line says which build wrote it");
        let _ = fs::remove_dir_all(&dir);
    }

    /// A report over the cap keeps its newest records and starts on a whole line.
    #[test]
    fn a_long_report_keeps_its_newest_records_on_a_line_boundary() {
        let dir = fixture("trim");
        for index in 0..400 {
            record(&dir, &format!("record {index}")).expect("each line is written");
        }
        let report = fs::read_to_string(dir.join(FILE)).expect("a report exists");
        assert!(report.len() <= KEEP, "the report stays under the cap ({} bytes)", report.len());
        assert!(report.ends_with("record 399\n"), "the newest record survives");
        assert!(
            report.starts_with(|first: char| first.is_ascii_digit()),
            "and it starts on a whole line: {report:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// Trimming never splits a character, and a report with no newline still yields its tail.
    #[test]
    fn trimming_respects_character_boundaries() {
        let text = "1234\nabc\ncaf\u{e9}\n";
        assert_eq!(tail(text, text.len()), text, "a report at the cap is untouched");
        assert_eq!(tail(text, 8), "caf\u{e9}\n", "the newest line survives whole");
        assert_eq!(tail(text, 2), "", "a mid-character start moves forward to the next line");
        assert_eq!(tail("only-one-line", 4), "line", "no newline: the tail is what there is");
    }

    /// The report lives beside the library, where the settings and the cache already are.
    #[test]
    fn the_report_sits_beside_the_library() {
        assert_eq!(directory(Path::new("/data/Sortlens/Library")), PathBuf::from("/data/Sortlens"));
        assert_eq!(
            directory(Path::new("Library")),
            PathBuf::from("Library"),
            "a bare name has no parent to use"
        );
    }
}
