//! The phone's own photo library, behind the smallest bridge that can ask and read it (SL-J10, M3).
//!
//! PhotoKit is the only way an iOS app may see the Photos library, and the shared engine reads
//! files. This module asks for read access on the person's tap, reports the exact answer, and
//! exports one bounded page of the library at a time as JPEG derivatives into a cache folder the
//! engine scans, and reports the library's size so the next page is offered rather than guessed.
//! Originals are never copied, moved or deleted; the bridge itself lives in `ios/photos.m`, and
//! the host hands its functions in at launch so this library has no platform symbols of its own
//! to resolve.
#![allow(unsafe_code)]

use std::path::Path;

/// How many photos one page reads. A bounded page keeps a 50k-photo library from filling the phone
/// on the first tap; the person asks for the next page when they reach the end of what is here.
pub const IMPORT_LIMIT: u32 = 120;

/// The answer PhotoKit gives for read access. The values are `PHAuthorizationStatus`'s; anything
/// this build does not know is [`Access::Unavailable`] rather than a guess that permits reading.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Access {
    /// The person has not been asked yet: only a tap may raise the system prompt.
    NotDetermined,
    /// iOS or a device policy forbids access and the person cannot grant it here.
    Restricted,
    /// The person declined, or a later Settings change revoked it.
    Denied,
    /// The person chose a subset: the library is readable, but only those assets.
    Limited,
    /// The whole library is readable.
    Authorized,
    /// No answer, or one this build does not understand.
    Unavailable,
}

impl Access {
    /// Map `PHAuthorizationStatus`'s integer without trusting a value it did not define.
    #[must_use]
    pub fn from_raw(raw: i32) -> Self {
        match raw {
            0 => Self::NotDetermined,
            1 => Self::Restricted,
            2 => Self::Denied,
            3 => Self::Authorized,
            4 => Self::Limited,
            _ => Self::Unavailable,
        }
    }

    /// Whether assets may be read. Restricted, denied and unknown all say no.
    #[must_use]
    pub fn can_read(self) -> bool {
        matches!(self, Self::Authorized | Self::Limited)
    }

    /// Whether the one system prompt may be raised. Asking again after a denial is not allowed.
    #[must_use]
    pub fn needs_request(self) -> bool {
        matches!(self, Self::NotDetermined)
    }
}

/// What the host's export thread is doing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Export {
    /// No run has started, or the last one was collected.
    Idle,
    /// Reading and writing derivatives; the shell polls until this changes.
    Running,
    /// The run stopped, whether it wrote every asset or skipped unreadable ones.
    Finished,
    /// The person stopped the run. The page is not a page: no cursor follows it, so the photos it
    /// did not reach are read by the next tap instead of being skipped.
    Cancelled,
}

impl Export {
    /// Map the bridge's state integer; an unknown value is idle rather than "done", so a frame
    /// never announces a run this build cannot see.
    #[must_use]
    pub fn from_raw(raw: i32) -> Self {
        match raw {
            1 => Self::Running,
            2 => Self::Finished,
            3 => Self::Cancelled,
            _ => Self::Idle,
        }
    }
}

/// PhotoKit's change count as the host has read it (SL-J10, M3).
///
/// PhotoKit tells this process when the photos library changes — a photo taken in another app, an
/// iCloud import, a limited selection edited — but its notification is a set of change details the
/// phone does not need. What the phone needs is "the library is not the one you paged", so the
/// bridge keeps a count and this keeps the last number the host answered: one change is one offer of
/// a reload, not a row that appears on every frame, and nothing is reset that a later frame needs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    seen: u32,
}

impl Changes {
    /// A watcher that has answered no change yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Take the bridge's count and say whether it is news. The bridge's counter never resets while
    /// the process lives, so any count other than the one already answered is a change the host has
    /// not acted on — including one heard while a page was being read or the phone was busy.
    pub fn accept(&mut self, count: u32) -> bool {
        if count == self.seen {
            return false;
        }
        self.seen = count;
        true
    }
}

/// Where a page stopped: one photo's place in the library's total order, as the bridge defines it
/// — capture time in seconds since 1970, and the asset's local identifier breaking a tie between
/// photos taken in the same second. A page that stops here can be resumed after the same photo
/// even when the library gained or lost assets in between.
#[derive(Clone, Debug, PartialEq)]
pub struct Cursor {
    /// When the photo was taken, in seconds since 1970; an asset with no date sorts last.
    pub time: f64,
    /// The asset's own local identifier, which is unique within the library.
    pub id: String,
}

impl Cursor {
    /// Whether this names a place at all: an empty identifier is no cursor, because a page that
    /// starts past the end of the library has nothing to resume from.
    #[must_use]
    pub fn is_whole(&self) -> bool {
        !self.id.is_empty() && self.time.is_finite()
    }
}

/// The functions the iOS host hands in at launch. None of them exists off iOS, where the app reads
/// its own folders and never offers a library permission.
#[cfg(target_os = "ios")]
mod bridge {
    use std::os::raw::{c_char, c_int};
    use std::sync::OnceLock;

    pub type Status = unsafe extern "C" fn() -> c_int;
    pub type Request = unsafe extern "C" fn();
    pub type ExportPage = unsafe extern "C" fn(*const c_char, f64, *const c_char, c_int) -> c_int;
    pub type ExportState = unsafe extern "C" fn() -> c_int;
    pub type ExportProgress = unsafe extern "C" fn(*mut c_int, *mut c_int);
    pub type LibraryTotal = unsafe extern "C" fn() -> c_int;
    pub type LibraryVideos = unsafe extern "C" fn() -> c_int;
    pub type ExportCursor = unsafe extern "C" fn(*mut c_char, c_int, *mut f64) -> c_int;
    pub type HasMore = unsafe extern "C" fn() -> c_int;
    pub type CancelExport = unsafe extern "C" fn();
    pub type ExportWritten = unsafe extern "C" fn() -> c_int;
    pub type LibraryChanges = unsafe extern "C" fn() -> c_int;
    pub type LibraryNames = unsafe extern "C" fn(*mut c_char, c_int) -> c_int;

    pub struct Bridge {
        pub status: Status,
        pub request: Request,
        pub export_page: ExportPage,
        pub export_state: ExportState,
        pub export_progress: ExportProgress,
        pub library_total: LibraryTotal,
        pub library_videos: LibraryVideos,
        pub export_cursor: ExportCursor,
        pub has_more: HasMore,
        pub cancel_export: CancelExport,
        pub export_written: ExportWritten,
        pub library_changes: LibraryChanges,
        pub library_names: LibraryNames,
    }

    static BRIDGE: OnceLock<Bridge> = OnceLock::new();

    /// Called once from `ios/main.m` through `sortlens_photos_install`, before the app runs. A
    /// second call is ignored instead of swapping the bridge under a running export.
    #[unsafe(no_mangle)]
    pub extern "C" fn sortlens_mobile_register_photos(
        status: Status,
        request: Request,
        export_page: ExportPage,
        export_state: ExportState,
        export_progress: ExportProgress,
        library_total: LibraryTotal,
        library_videos: LibraryVideos,
        export_cursor: ExportCursor,
        has_more: HasMore,
        cancel_export: CancelExport,
        export_written: ExportWritten,
        library_changes: LibraryChanges,
        library_names: LibraryNames,
    ) {
        let _ = BRIDGE.set(Bridge {
            status,
            request,
            export_page,
            export_state,
            export_progress,
            library_total,
            library_videos,
            export_cursor,
            has_more,
            cancel_export,
            export_written,
            library_changes,
            library_names,
        });
    }

    pub fn get() -> Option<&'static Bridge> {
        BRIDGE.get()
    }
}

/// The library's access answer on this device.
#[must_use]
pub fn access() -> Access {
    #[cfg(target_os = "ios")]
    {
        match bridge::get() {
            // SAFETY: the pointer was handed in by `ios/photos.m` and returns a plain
            // `PHAuthorizationStatus` integer.
            Some(bridge) => unsafe { Access::from_raw((bridge.status)()) },
            None => Access::Unavailable,
        }
    }
    #[cfg(not(target_os = "ios"))]
    {
        Access::Unavailable
    }
}

/// Raise the one system prompt for read access. Does nothing off iOS, where the prompt does not
/// exist and the shared folder source is what the app reads.
pub fn request() {
    #[cfg(target_os = "ios")]
    {
        if let Some(bridge) = bridge::get() {
            // SAFETY: the pointer was handed in by `ios/photos.m`; it starts an asynchronous
            // system prompt and reads nothing itself.
            unsafe { (bridge.request)() };
        }
    }
}

/// Start exporting one page of the library into `directory`: up to `limit` photos that follow
/// `after` in the library's order, or the newest photos when it is `None`. Returns whether a run
/// started; a second call while one is running is refused rather than overlapping two exports.
#[must_use]
pub fn export_page(directory: &Path, after: Option<&Cursor>, limit: u32) -> bool {
    #[cfg(target_os = "ios")]
    {
        let Some(bridge) = bridge::get() else {
            return false;
        };
        let Ok(directory) = std::ffi::CString::new(directory.to_string_lossy().as_bytes()) else {
            return false;
        };
        // A cursor whose identifier the C string cannot carry, or a time that is not a finite
        // second, is refused here where a wrong page is still a bug rather than a silent read of
        // the first one.
        let (time, identifier) = match after {
            Some(cursor) if cursor.is_whole() => {
                let Ok(identifier) = std::ffi::CString::new(cursor.id.as_bytes()) else {
                    return false;
                };
                (cursor.time, Some(identifier))
            }
            Some(_) => return false,
            None => (0.0, None),
        };
        let limit = i32::try_from(limit).unwrap_or(i32::MAX);
        // SAFETY: both C strings live for the call, the pointers were handed in by
        // `ios/photos.m`, and the bridge copies the path and the identifier into NSStrings
        // before returning. A null identifier is the documented "start at the newest photo".
        unsafe {
            (bridge.export_page)(
                directory.as_ptr(),
                time,
                identifier.as_ref().map_or(std::ptr::null(), |id| id.as_ptr()),
                limit,
            ) == 1
        }
    }
    #[cfg(not(target_os = "ios"))]
    {
        let _ = (directory, after, limit);
        false
    }
}

/// Stop the running page: the host cancels the PhotoKit requests in flight, stops issuing new
/// ones and skips writes that have not started. Photos already written stay, and a cancelled page
/// reports no cursor, so the next tap reads the same photos from the beginning of the page rather
/// than after the last asset it happened to reach. Nothing happens off iOS, and nothing happens
/// when no page runs: the next page clears the request before it starts.
pub fn cancel() {
    #[cfg(target_os = "ios")]
    {
        if let Some(bridge) = bridge::get() {
            // SAFETY: the pointer was handed in by `ios/photos.m`; it only stores an atomic flag.
            unsafe { (bridge.cancel_export)() };
        }
    }
}

/// The finished page's cursor, or `None` when the page read no asset (it started past the end of
/// the library, so there is nothing to resume from).
#[must_use]
pub fn export_cursor() -> Option<Cursor> {
    #[cfg(target_os = "ios")]
    {
        let bridge = bridge::get()?;
        // 256 bytes is the bridge's own identifier buffer; a longer one is truncated there rather
        // than here, so the two halves cannot disagree about where a page stopped.
        let mut buffer = [0 as std::os::raw::c_char; 256];
        let mut time = 0.0f64;
        // SAFETY: the buffer and the time pointer outlive the call, and the bridge copies at most
        // `buffer.len()` bytes and a `double` before returning.
        let whole = unsafe { (bridge.export_cursor)(buffer.as_mut_ptr(), buffer.len() as i32, &mut time) };
        if whole != 1 {
            return None;
        }
        // SAFETY: the bridge wrote a NUL-terminated UTF-8 identifier into the buffer.
        let bytes: Vec<u8> = buffer.iter().take_while(|byte| **byte != 0).map(|byte| *byte as u8).collect();
        let cursor = Cursor {
            time,
            id: String::from_utf8_lossy(&bytes).into_owned(),
        };
        cursor.is_whole().then_some(cursor)
    }
    #[cfg(not(target_os = "ios"))]
    {
        None
    }
}

/// Whether the finished page left photos after its cursor: the library's own answer, not a count
/// saved earlier that the library may already have changed.
#[must_use]
pub fn has_more() -> bool {
    #[cfg(target_os = "ios")]
    {
        bridge::get().is_some_and(|bridge| {
            // SAFETY: a plain atomic read behind the registered function.
            unsafe { (bridge.has_more)() == 1 }
        })
    }
    #[cfg(not(target_os = "ios"))]
    {
        false
    }
}

/// How many image assets the library held when the last page was fetched, or 0 before any page and
/// off iOS. It is the bridge's own count, never the engine's, so the offer of another page comes
/// from the library the pages are read from.
#[must_use]
pub fn library_total() -> u32 {
    #[cfg(target_os = "ios")]
    {
        match bridge::get() {
            // SAFETY: a plain atomic read behind the registered function.
            Some(bridge) => unsafe { (bridge.library_total)() }.max(0).unsigned_abs(),
            None => 0,
        }
    }
    #[cfg(not(target_os = "ios"))]
    {
        0
    }
}

/// How many video assets the library held when the last first page was fetched, or 0 before any
/// page and off iOS. A page reads images only: this is how many assets a person's Photos library
/// holds that the grid cannot show, so the import's notice can say the gap out loud instead of
/// quietly presenting a video library as a short photo library.
#[must_use]
pub fn library_videos() -> u32 {
    #[cfg(target_os = "ios")]
    {
        match bridge::get() {
            // SAFETY: a plain atomic read behind the registered function.
            Some(bridge) => unsafe { (bridge.library_videos)() }.max(0).unsigned_abs(),
            None => 0,
        }
    }
    #[cfg(not(target_os = "ios"))]
    {
        0
    }
}

/// The running export's state.
#[must_use]
pub fn export_state() -> Export {
    #[cfg(target_os = "ios")]
    {
        match bridge::get() {
            // SAFETY: a plain atomic read behind the registered function.
            Some(bridge) => unsafe { Export::from_raw((bridge.export_state)()) },
            None => Export::Idle,
        }
    }
    #[cfg(not(target_os = "ios"))]
    {
        Export::Idle
    }
}

/// How many assets the last export attempted and how many it has finished, readable until the
/// next run starts.
#[must_use]
pub fn export_progress() -> (u32, u32) {
    #[cfg(target_os = "ios")]
    {
        let Some(bridge) = bridge::get() else {
            return (0, 0);
        };
        let mut done = 0i32;
        let mut total = 0i32;
        // SAFETY: the registered bridge writes two `int`s through these pointers and returns
        // immediately; both outlive the call.
        unsafe { (bridge.export_progress)(&mut done, &mut total) };
        (done.max(0).unsigned_abs(), total.max(0).unsigned_abs())
    }
    #[cfg(not(target_os = "ios"))]
    {
        (0, 0)
    }
}

/// How many derivatives the last export wrote. A cancelled page reports only the photos it saved,
/// because cancellation makes the remaining requests answer without reading an image.
#[must_use]
pub fn written() -> u32 {
    #[cfg(target_os = "ios")]
    {
        let Some(bridge) = bridge::get() else {
            return 0;
        };
        // SAFETY: the registered bridge returns its own counter and borrows nothing.
        let written = unsafe { (bridge.export_written)() };
        written.max(0).unsigned_abs()
    }
    #[cfg(not(target_os = "ios"))]
    {
        0
    }
}

/// How many times PhotoKit has told this process the library changed since the first page was
/// read, or 0 off iOS and before any page. A change heard while a page is being read is still
/// counted, so the host can report it once its page is done rather than losing it.
#[must_use]
pub fn library_changes() -> u32 {
    #[cfg(target_os = "ios")]
    {
        match bridge::get() {
            // SAFETY: a plain atomic read behind the registered function.
            Some(bridge) => unsafe { (bridge.library_changes)() }.max(0).unsigned_abs(),
            None => 0,
        }
    }
    #[cfg(not(target_os = "ios"))]
    {
        0
    }
}

/// The file names the library itself would give every photo it currently holds, computed by the
/// same naming the bridge writes a derivative under, so the phone can tell a preview it still has
/// a photo for from one it does not. `None` is "no trustworthy answer" — no bridge, no read
/// access, no newest page read this process, a list this build cannot parse, or a library with no
/// photos — and the caller then removes nothing.
///
/// The bridge answers with the size the whole list needs; a list too big for the first buffer is
/// asked for again at its own size, which is what keeps a 50k-photo library from needing a guessed
/// ceiling here.
#[must_use]
pub fn library_names() -> Option<std::collections::BTreeSet<String>> {
    #[cfg(target_os = "ios")]
    {
        const FIRST: usize = 64 * 1024;
        let bridge = bridge::get()?;
        let mut buffer = vec![0u8; FIRST];
        let mut needed = {
            let capacity = i32::try_from(buffer.len()).ok()?;
            // SAFETY: the buffer is writable for `capacity` bytes and the pointer was handed in by
            // `ios/photos.m`; the bridge copies at most `capacity` bytes and starts no work.
            unsafe { (bridge.library_names)(buffer.as_mut_ptr().cast(), capacity) }
        };
        if needed <= 0 {
            return None;
        }
        if usize::try_from(needed).ok()? > buffer.len() {
            buffer.resize(usize::try_from(needed).ok()?, 0);
            let capacity = i32::try_from(buffer.len()).ok()?;
            // SAFETY: the same call with a buffer the bridge just said is big enough for the list.
            needed = unsafe { (bridge.library_names)(buffer.as_mut_ptr().cast(), capacity) };
            if needed <= 0 || usize::try_from(needed).ok()? > buffer.len() {
                return None;
            }
        }
        let used = &buffer[..usize::try_from(needed).ok()?];
        if used.last() != Some(&0) {
            return None;
        }
        let mut names = std::collections::BTreeSet::new();
        for name in used.split(|byte| *byte == 0) {
            // The split ends on the final NUL with an empty tail, which is not a name.
            if name.is_empty() {
                continue;
            }
            names.insert(std::str::from_utf8(name).ok()?.to_string());
        }
        if names.is_empty() { None } else { Some(names) }
    }
    #[cfg(not(target_os = "ios"))]
    {
        None
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::{Access, Changes, Cursor, Export};

    /// A status this build has never seen must not read as permission. This is the one mapping a
    /// future iOS can change under us, so it fails closed instead of guessing.
    #[test]
    fn an_unknown_access_status_never_permits_reading() {
        for raw in [-1, 5, 99, i32::MAX] {
            let access = Access::from_raw(raw);
            assert_eq!(access, Access::Unavailable, "status {raw}");
            assert!(!access.can_read(), "status {raw} must not read");
        }
    }

    /// Only the two granting answers read, and only "not asked" raises the prompt.
    #[test]
    fn only_granted_or_limited_access_may_read_the_library() {
        let states = [
            (0, Access::NotDetermined, false, true),
            (1, Access::Restricted, false, false),
            (2, Access::Denied, false, false),
            (3, Access::Authorized, true, false),
            (4, Access::Limited, true, false),
        ];
        for (raw, expected, can_read, needs_request) in states {
            let access = Access::from_raw(raw);
            assert_eq!(access, expected, "status {raw}");
            assert_eq!(access.can_read(), can_read, "reading under status {raw}");
            assert_eq!(access.needs_request(), needs_request, "asking under status {raw}");
        }
    }

    /// The bridge's export state has four values; an unknown one is idle, never "finished", so a
    /// frame cannot announce an import the host is not doing. A stopped page is its own answer,
    /// not "finished": the host must not save a cursor past photos the person asked it to stop
    /// reading.
    #[test]
    fn the_export_state_maps_the_bridges_four_answers_and_fails_closed() {
        assert_eq!(Export::from_raw(0), Export::Idle);
        assert_eq!(Export::from_raw(1), Export::Running);
        assert_eq!(Export::from_raw(2), Export::Finished);
        assert_eq!(Export::from_raw(3), Export::Cancelled);
        assert_eq!(Export::from_raw(-1), Export::Idle);
        assert_eq!(Export::from_raw(4), Export::Idle);
        assert_eq!(Export::from_raw(i32::MAX), Export::Idle);
    }

    /// A cursor names a place only when it has an identifier and a real second. An empty
    /// identifier is a page that read nothing (or one that started past the end of the library),
    /// and a NaN or infinite time is not a second any photo was taken in; neither is a key the
    /// bridge could match, so both must not become a page.
    #[test]
    fn a_cursor_names_a_place_only_with_a_whole_key() {
        let whole = Cursor {
            time: 1_791_000_000.25,
            id: "B84E8479-8D73-4A9B-9D8B-1B0B0E2C6D4F/L0/001".into(),
        };
        assert!(whole.is_whole());
        assert!(
            !Cursor {
                time: 0.0,
                id: String::new()
            }
            .is_whole(),
            "no identifier is no place"
        );
        for time in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(!Cursor { time, id: "a".into() }.is_whole(), "the time {time} is no second");
        }
    }

    /// The change count is news exactly once per change, and a change heard between two reads is
    /// still news: the watcher may not skip a count, and may not raise the same one twice.
    #[test]
    fn a_library_change_is_news_once_and_a_change_between_reads_is_not_lost() {
        let mut changes = Changes::new();
        assert!(!changes.accept(0), "a process that has heard nothing has no news");
        assert!(changes.accept(1), "the first change is news");
        assert!(!changes.accept(1), "the same change is not a second row");
        assert!(
            changes.accept(3),
            "two changes between frames are still a change the host has not answered"
        );
        assert!(!changes.accept(3));
        assert!(changes.accept(4), "and the count keeps moving forward");
    }

    /// Off iOS there is no library, no page and no cursor: every reader says "nothing", so a
    /// desktop build cannot offer or resume an import it cannot perform.
    #[cfg(not(target_os = "ios"))]
    #[test]
    fn a_host_without_photokit_has_no_library_no_cursor_and_no_next_page() {
        assert_eq!(super::library_changes(), 0);
        assert_eq!(super::library_names(), None, "no PhotoKit is no list of the library's names");
        assert_eq!(super::library_total(), 0);
        assert_eq!(super::library_videos(), 0);
        assert_eq!(super::export_cursor(), None);
        assert!(!super::has_more());
        let cursor = Cursor { time: 1.0, id: "a".into() };
        let folder = std::path::Path::new("/tmp/sortlens-no-library");
        assert!(!super::export_page(folder, Some(&cursor), 120));
        assert!(!super::export_page(folder, None, 120));
    }
}
