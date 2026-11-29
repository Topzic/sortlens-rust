//! Where the phone's Photos paging stopped (SL-J10, M3).
//!
//! The bridge exports the library one bounded page at a time. The page's place used to be an
//! offset held only in memory, and then an offset saved beside the settings `config.toml`; an
//! offset is a place in the library as it was, so a photo added or deleted between two pages moved
//! everything after it. This module keeps a *key* instead — the capture time and local identifier
//! of the last asset a page attempted — so the next page starts after the same photo no matter how
//! the library changed in between.
//!
//! The key is saved whole: a temporary file is renamed over the old one, so a process the OS ends
//! mid-write leaves the previous cursor rather than half a key. A file this build cannot read or
//! understand is no cursor at all, including an older build's two-number offset file, whose numbers
//! are not a key and must never be read as one. The key only *offers* another page: the page itself
//! asks the library whether a photo follows, so a cursor left over from a changed library is a row
//! that disappears once the library answers.

use std::path::{Path, PathBuf};

/// The file's name in the app's private data directory, beside `config.toml`.
pub const FILE: &str = "photo_page";

/// The name a save writes first, renamed over [`FILE`] once the whole cursor is on disk.
const TEMP: &str = "photo_page.tmp";

/// The first line of a cursor this build understands. The version is in the file so that a cursor
/// written by an earlier format — the offset pair this module replaced — reads as no cursor rather
/// than as a key at the top of the library.
const HEADER: &str = "sortlens-photo-page/2";

/// Where the next page starts: one photo's place in the library's order, and whether the page that
/// wrote it left anything after it.
#[derive(Clone, Debug, PartialEq)]
pub struct Cursor {
    /// The last attempted asset's capture time, in seconds since 1970.
    pub time: f64,
    /// The last attempted asset's local identifier; the library's own unique name for it.
    pub id: String,
    /// Whether the library held an asset after that one when the page finished, so there is a
    /// page worth offering at all.
    pub more: bool,
}

impl Cursor {
    /// Whether this names a place at all: an empty identifier is no cursor, and a time that is not
    /// a real second is not one either.
    #[must_use]
    pub fn is_whole(&self) -> bool {
        !self.id.is_empty() && self.time.is_finite()
    }
}

/// The cursor's path under the app's data directory.
#[must_use]
pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE)
}

/// Read the saved cursor, if there is one this build understands.
#[must_use]
pub fn read(data_dir: &Path) -> Option<Cursor> {
    parse(&std::fs::read_to_string(path(data_dir)).ok()?)
}

/// The file's four lines: the format's name, the capture time, whether a page follows, and the
/// asset's identifier. Anything else — a half-written file, the previous build's offset pair, an
/// identifier that is empty, a time that is not a number of seconds, a fifth line — is no cursor at
/// all, because paging from a wrong key would skip photos in someone's library.
fn parse(text: &str) -> Option<Cursor> {
    let mut lines = text.lines();
    if lines.next()? != HEADER {
        return None;
    }
    let time: f64 = lines.next()?.parse().ok()?;
    let more = match lines.next()? {
        "1" => true,
        "0" => false,
        _ => return None,
    };
    let id = lines.next()?.trim().to_owned();
    let cursor = Cursor { time, id, more };
    if lines.next().is_some() || !cursor.is_whole() {
        return None;
    }
    Some(cursor)
}

/// Save `cursor` for the next launch, atomically: a write that fails or is cut short leaves the
/// previous cursor in place rather than a truncated one. A cursor that left no page behind is not
/// worth saving, so it clears the file instead.
pub fn write(data_dir: &Path, cursor: &Cursor) -> std::io::Result<()> {
    if !cursor.more || !cursor.is_whole() {
        return clear(data_dir);
    }
    std::fs::create_dir_all(data_dir)?;
    let temporary = data_dir.join(TEMP);
    std::fs::write(
        &temporary,
        format!("{HEADER}\n{}\n{}\n{}\n", cursor.time, u8::from(cursor.more), cursor.id),
    )?;
    match std::fs::rename(&temporary, path(data_dir)) {
        Ok(()) => Ok(()),
        Err(error) => {
            // A rename that failed must not leave a second file behind for the next save to
            // meet; the old cursor is still the whole one, so there is nothing else to undo.
            let _ = std::fs::remove_file(&temporary);
            Err(error)
        }
    }
}

/// Forget the cursor: the next page starts from the newest photo, so there is nothing to resume.
/// A cursor that is already absent is not an error.
pub fn clear(data_dir: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path(data_dir)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Whether a restored cursor still offers `Load more photos`: only when Photos may be read and the
/// page that wrote it left a photo after it.
#[must_use]
pub fn offers_more(saved: Option<&Cursor>, may_read: bool) -> bool {
    may_read && saved.is_some_and(|cursor| cursor.more && cursor.is_whole())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use sortlens_testkit::Fixture;

    use super::{Cursor, FILE, clear, offers_more, path, read, write};

    fn cursor(time: f64, id: &str, more: bool) -> Cursor {
        Cursor {
            time,
            id: id.to_owned(),
            more,
        }
    }

    /// A cursor with a fractional capture time and an identifier that looks like PhotoKit's own,
    /// because that is what the bridge hands over.
    fn saved() -> Cursor {
        cursor(1_791_000_000.25, "B84E8479-8D73-4A9B-9D8B-1B0B0E2C6D4F/L0/001", true)
    }

    /// The whole point: the page a person stopped on is the page the next launch offers, with the
    /// exact key the bridge gave — a fractional second is not rounded, because the identifier only
    /// breaks ties inside one whole second.
    #[test]
    fn a_saved_cursor_survives_a_relaunch_and_still_offers_the_next_page() {
        let fixture = Fixture::new("photo-page-saved");
        assert_eq!(read(fixture.root()), None, "a fresh launch has no page to resume");
        write(fixture.root(), &saved()).unwrap();
        assert_eq!(read(fixture.root()), Some(saved()));
        assert!(offers_more(read(fixture.root()).as_ref(), true));
    }

    /// A page that left nothing after it is not a page to resume: the row is gone even though the
    /// launch may read the library.
    #[test]
    fn a_cursor_that_left_nothing_behind_offers_no_next_page() {
        let fixture = Fixture::new("photo-page-end");
        write(fixture.root(), &cursor(1_791_000_000.0, "last-one", false)).unwrap();
        assert_eq!(read(fixture.root()), None, "a page with nothing after it is not saved at all");
        assert!(!offers_more(Some(&cursor(1_791_000_000.0, "last-one", false)), true));
        assert!(!offers_more(None, true), "no cursor is no page");
    }

    /// Photos permission is asked once and can be revoked in Settings. A cursor left from a granted
    /// launch must not put a row on a launch that may not read the library.
    #[test]
    fn a_cursor_never_offers_a_page_while_photo_access_is_off() {
        let fixture = Fixture::new("photo-page-denied");
        write(fixture.root(), &saved()).unwrap();
        assert!(!offers_more(read(fixture.root()).as_ref(), false));
    }

    /// A file this build cannot parse is no cursor, not a guessed key. The previous build's
    /// two-number offset file is the important case: `120 139` is a place in an old ordering, not
    /// a capture time, and reading it as one would page from 1970.
    #[test]
    fn a_cursor_file_this_build_cannot_understand_is_no_cursor() {
        let fixture = Fixture::new("photo-page-garbage");
        let file = path(fixture.root());
        for text in [
            "",
            " ",
            "120 139\n",
            "0 139",
            "sortlens-photo-page/2",
            "sortlens-photo-page/2\n1\n",
            "sortlens-photo-page/2\n1\n1",
            "sortlens-photo-page/2\nnope\n1\nB84E8479",
            "sortlens-photo-page/2\n1\n2\nB84E8479",
            "sortlens-photo-page/2\n1\ntrue\nB84E8479",
            "sortlens-photo-page/2\n1\n1\n",
            "sortlens-photo-page/1\n1\n1\nB84E8479",
            "sortlens-photo-page/2\nNaN\n1\nB84E8479",
            "sortlens-photo-page/2\ninf\n1\nB84E8479",
            "sortlens-photo-page/2\n1\n1\nB84E8479\nextra",
        ] {
            std::fs::write(&file, text).unwrap();
            assert_eq!(read(fixture.root()), None, "the file {text:?} must not become a cursor");
        }
        std::fs::write(&file, "sortlens-photo-page/2\n1.5\n1\n  B84E8479/001  \n").unwrap();
        assert_eq!(
            read(fixture.root()),
            Some(cursor(1.5, "B84E8479/001", true)),
            "a trailing newline and padded identifier are the same key"
        );
    }

    /// The save is a rename, so the old cursor is what a process the OS ends mid-write reads back;
    /// and no temporary file is left for the next save to trip over.
    #[test]
    fn a_save_replaces_the_old_cursor_and_leaves_no_temporary_file() {
        let fixture = Fixture::new("photo-page-atomic");
        write(fixture.root(), &saved()).unwrap();
        let later = cursor(1_792_000_000.5, "A0B1C2D3/L0/001", true);
        write(fixture.root(), &later).unwrap();
        assert_eq!(read(fixture.root()), Some(later));
        let names: Vec<String> = std::fs::read_dir(fixture.root())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec![FILE.to_string()], "only the cursor is left: {names:?}");
    }

    /// Reaching the end of the library forgets the cursor, so the newest page is where the next tap
    /// starts; clearing a cursor that is not there is not a failure, and a cursor with a hole in it
    /// clears rather than being saved as a page.
    #[test]
    fn clearing_forgets_the_cursor_and_a_missing_cursor_clears_quietly() {
        let fixture = Fixture::new("photo-page-clear");
        clear(fixture.root()).expect("a missing cursor clears quietly");
        write(fixture.root(), &saved()).unwrap();
        clear(fixture.root()).unwrap();
        assert_eq!(read(fixture.root()), None);
        assert!(!path(fixture.root()).exists(), "the file is gone, not emptied");
        write(fixture.root(), &saved()).unwrap();
        write(fixture.root(), &cursor(1.0, "", true)).unwrap();
        assert_eq!(read(fixture.root()), None, "an empty identifier is no key at all");
        write(fixture.root(), &saved()).unwrap();
        write(fixture.root(), &cursor(f64::NAN, "B84E8479", true)).unwrap();
        assert_eq!(read(fixture.root()), None, "a time that is not a second is no key");
    }
}
