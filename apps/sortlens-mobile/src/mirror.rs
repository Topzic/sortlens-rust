//! The phone-side mirror of the paired computer's catalogue (SL-J11.4).
//!
//! The mirror is a catalogue, not a second data provider: the desktop's `library.snapshot` is
//! written as the snapshot of a catalog in [`crate::places::active_library_dir`]'s Server folder,
//! which is the folder [`crate::sources::SourceManager`] already opens when the person reads the
//! computer's library. The wire's own snapshot is the whole state, so this module only has to
//! make its arrival safe: a snapshot the engine cannot open must never replace the last mirror
//! the phone could read.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use sortlens_engine::{Engine, Filter};

use crate::prefs::ActiveSource;

/// How long a launch waits before asking an asleep computer again (SL-J11.8).
///
/// A launch asks the paired computer for its catalogue once. When that read is refused because
/// the computer is asleep or off the network, this holder schedules another, doubling the wait
/// after each refusal up to `Reconnect::LAST`, and starts over after a read that lands. The
/// phone therefore finds a computer that comes back by itself, without asking every frame, and
/// a run that is working never schedules a second read.
#[derive(Clone, Debug)]
pub struct Reconnect {
    next: Option<Instant>,
    wait: Duration,
}

impl Reconnect {
    /// The wait after the first refused read.
    pub const FIRST: Duration = Duration::from_secs(5);
    /// The longest wait between asks: a computer that is away stays away for a while.
    pub const LAST: Duration = Duration::from_secs(60);

    /// Nothing pending: a launch has not yet found the computer away.
    #[must_use]
    pub fn new() -> Self {
        Self {
            next: None,
            wait: Self::FIRST,
        }
    }

    /// A read was refused: ask again after the current wait, doubling it up to the cap.
    pub fn failed(&mut self, now: Instant) {
        self.next = Some(now + self.wait);
        self.wait = (self.wait * 2).min(Self::LAST);
    }

    /// A read landed: a later refusal starts the wait over.
    pub fn succeeded(&mut self) {
        self.next = None;
        self.wait = Self::FIRST;
    }

    /// The pending ask was started: nothing is due until its answer.
    pub fn taken(&mut self) {
        self.next = None;
    }

    /// No ask is pending.
    #[must_use]
    pub fn idle(&self) -> bool {
        self.next.is_none()
    }

    /// The pending ask's time has come.
    #[must_use]
    pub fn due(&self, now: Instant) -> bool {
        self.next.is_some_and(|at| now >= at)
    }

    /// How long until the pending ask, for the frame clock; `None` when nothing is pending.
    #[must_use]
    pub fn wait_from(&self, now: Instant) -> Option<Duration> {
        self.next.map(|at| at.saturating_duration_since(now))
    }
}

impl Default for Reconnect {
    fn default() -> Self {
        Self::new()
    }
}

/// How often a mirror that landed is read again while the app runs (SL-J11.4).
///
/// The launch and the switch were the mirror's only two reads, so a phone left open on the
/// computer's library kept the catalogue it opened with however long the person stayed. This holder
/// schedules the next read after one lands: a due ask is consumed once, the frame clock is asked
/// for that moment rather than every frame, and a source that stops reading the computer has
/// nothing pending. It is a whole snapshot, not a delta, because the wire still has no change feed
/// — which is why the interval is minutes rather than seconds.
#[derive(Clone, Debug)]
pub struct Refresh {
    next: Option<Instant>,
}

impl Refresh {
    /// How long a mirror that landed stays the copy the phone reads.
    pub const EVERY: Duration = Duration::from_secs(300);

    /// Nothing scheduled: this launch has not landed a read yet.
    #[must_use]
    pub fn new() -> Self {
        Self { next: None }
    }

    /// A read landed: another is due after `EVERY`.
    pub fn succeeded(&mut self, now: Instant) {
        self.next = Some(now + Self::EVERY);
    }

    /// Nothing is scheduled: no pairing, or the source no longer reads the computer.
    pub fn stop(&mut self) {
        self.next = None;
    }

    /// The due read was started: the next one is scheduled by its answer.
    pub fn taken(&mut self) {
        self.next = None;
    }

    /// No refresh is pending.
    #[must_use]
    pub fn idle(&self) -> bool {
        self.next.is_none()
    }

    /// The next refresh's time has come.
    #[must_use]
    pub fn due(&self, now: Instant) -> bool {
        self.next.is_some_and(|at| now >= at)
    }

    /// How long until the next refresh, for the frame clock; `None` when nothing is pending.
    #[must_use]
    pub fn wait_from(&self, now: Instant) -> Option<Duration> {
        self.next.map(|at| at.saturating_duration_since(now))
    }
}

impl Default for Refresh {
    fn default() -> Self {
        Self::new()
    }
}

/// What the computer's pictures may take on this phone (SL-J11.4).
///
/// In bytes, not files: a grid tier is about 65 KiB and the viewer's about four Megabytes, so the
/// same number of files can cost hundreds of times more. Past the budget the oldest pictures go,
/// and a folder inside it is left exactly as it is. Nothing here is a picture the phone cannot get
/// again, so a trim only costs a read of the wire the next time one is painted.
pub const THUMB_BUDGET: u64 = 128 * 1024 * 1024;

/// Where the mirror's snapshot lives: the Server source's own folder, in the name and shape the
/// catalog opens. It is never the phone's library, so clearing one cannot take the other.
#[must_use]
pub fn snapshot_path(data_dir: &Path) -> PathBuf {
    crate::places::active_library_dir(data_dir, ActiveSource::Server).join(sortlens_catalog::store::SNAPSHOT_NAME)
}

/// What one mirror write holds, for the sentence the next slice paints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Synced {
    /// Photographs in the snapshot.
    pub photos: usize,
    /// Collections the snapshot carries.
    pub collections: usize,
    /// Bytes of snapshot JSON written.
    pub bytes: usize,
}

/// When the mirror was last written, if it exists. This is the file's own date, not a second
/// record the write could forget to update.
#[must_use]
pub fn last_synced(data_dir: &Path) -> Option<SystemTime> {
    std::fs::metadata(snapshot_path(data_dir)).ok()?.modified().ok()
}

/// When the mirror was last written, in the clock's own unit: seconds since the Unix epoch.
///
/// The shell paints an age, not a filesystem time, so the host reads this rather than formatting
/// `last_synced` twice. A clock set before 1970 has no epoch answer and reads as no mirror yet,
/// which is the same sentence a phone with no copy sees.
#[must_use]
pub fn synced_at(data_dir: &Path) -> Option<i64> {
    let since = last_synced(data_dir)?.duration_since(std::time::UNIX_EPOCH).ok()?;
    i64::try_from(since.as_secs()).ok()
}

/// Which of `keys` the computer's last mirror says it holds (SL-J11.6), with no wire.
///
/// This is the badge's offline answer. A run's outcome lives only in the session that ran it, so
/// a relaunch behind a sleeping computer would otherwise badge nothing the computer already has.
/// The mirror is the computer's own catalog from the last sync, so the question is answered from
/// disk. A phone with no copy, or one this build cannot read, answers nothing rather than claiming
/// the computer holds everything — the same rule `held_keys` keeps for a key it never saw.
#[must_use]
pub fn held_by_mirror(data_dir: &Path, keys: &[u64]) -> Vec<u64> {
    if keys.is_empty() {
        return Vec::new();
    }
    let Ok(snapshot) = std::fs::read_to_string(snapshot_path(data_dir)) else {
        return Vec::new();
    };
    let Ok(computer) = Engine::open_memory(Some(&snapshot)) else {
        return Vec::new();
    };
    computer.held_keys(keys)
}

/// Replace the mirror with the computer's `snapshot`.
///
/// The snapshot is opened in memory before anything on disk is touched: a torn read or a schema
/// newer than this build leaves the phone's last mirror exactly where it was. The write itself
/// is a temporary file beside the target and a rename over it, so a process that ends mid-write
/// leaves the old snapshot rather than half of the new one on the platforms this app ships.
///
/// A mirror with operations in its own log is refused rather than replaced. Those operations are
/// the person's changes, and the computer has not answered for them yet; the driver that syncs
/// must reconcile them first, or a snapshot from the computer would silently drop them. Until
/// that driver lands, a mirror this app has only read is the one a sync may replace.
///
/// The caller must not replace a mirror the running engine has open: the sync runs while the
/// phone's library is the active source, or closes the Server engine before it writes. The file
/// swap itself cannot close an engine's handle on every platform.
///
/// # Errors
/// The snapshot is not a catalogue this build can open, or the mirror holds changes that have not
/// gone to the computer. Both are refused before the folder is touched, so the previous mirror
/// stays the one a launch opens. A later I/O failure names its step; after the rename the new
/// file is what a launch would read, so the caller must treat the mirror as unproven rather than
/// as the old one.
pub fn write(data_dir: &Path, snapshot: &str) -> Result<Synced, String> {
    let path = snapshot_path(data_dir);
    let dir = path
        .parent()
        .ok_or_else(|| format!("the mirror path {} has no folder", path.display()))?;
    let log = dir.join(sortlens_catalog::store::LOG_NAME);
    if std::fs::metadata(&log).is_ok_and(|metadata| metadata.len() > 0) {
        return Err("the mirror has changes that have not gone to the computer; sync them before replacing it".to_owned());
    }

    // The engine's memory open parses the same snapshot the disk open will read, so a snapshot it
    // refuses is refused before the mirror folder is touched at all.
    let desktop = Engine::open_memory(Some(snapshot)).map_err(|error| format!("the computer’s snapshot is unreadable ({error})"))?;
    let photos = desktop.count(&Filter::default());
    let collections = desktop.collections().len();
    drop(desktop);

    std::fs::create_dir_all(dir).map_err(|error| format!("the mirror folder could not be made: {error}"))?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, snapshot).map_err(|error| {
        let _ = std::fs::remove_file(&temp);
        format!("the mirror snapshot could not be written: {error}")
    })?;
    if let Err(error) = replace(&temp, &path) {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("the mirror snapshot could not replace the last one: {error}"));
    }

    // The snapshot is the whole state the computer sent. An empty log is removed so nothing can
    // replay beside it; a non-empty one was refused above, before the snapshot was replaced.
    match std::fs::remove_file(&log) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!("the mirror's old log could not be cleared: {error}"));
        }
    }

    // Open the exact folder the next launch opens, so a file that is on disk but not a catalogue
    // is reported as a failed sync rather than painted as an empty library.
    let mirror = Engine::open(dir).map_err(|error| format!("the mirror could not be reopened: {error}"))?;
    let held = mirror.count(&Filter::default());
    if held != photos {
        return Err(format!(
            "the mirror reopened with {held} photos, not the {photos} the snapshot held"
        ));
    }
    Ok(Synced {
        photos,
        collections,
        bytes: snapshot.len(),
    })
}

/// Replace `path` with `temp`.
///
/// Unix renames over an existing file, so a reader sees the old snapshot or the new one, never
/// half of either. Windows refuses to rename over an existing file, so the old file is removed and
/// the rename retried; that retry is not atomic, and it is the platform's rule rather than a
/// choice this module makes.
fn replace(temp: &Path, path: &Path) -> std::io::Result<()> {
    match std::fs::rename(temp, path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists || error.kind() == std::io::ErrorKind::PermissionDenied => {
            std::fs::remove_file(path)?;
            std::fs::rename(temp, path)
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use sortlens_engine::{Engine, Filter, Sort};
    use sortlens_testkit::Fixture;

    use super::{Reconnect, Refresh, held_by_mirror, last_synced, snapshot_path, synced_at, write};
    use crate::prefs::ActiveSource;
    use crate::sources::SourceManager;

    /// Scan `folder` through the engine's own command and wait for the worker, the way the host's
    /// scan queue does.
    fn scan(engine: &mut Engine, folder: &Path) {
        engine
            .run("library.addFolder", &serde_json::json!({ "path": folder.to_string_lossy() }))
            .expect("scan starts");
        loop {
            if engine.poll().is_some() {
                continue;
            }
            if engine.scan_progress().is_some() {
                std::thread::sleep(std::time::Duration::from_millis(5));
                continue;
            }
            break;
        }
    }

    fn photo(engine: &Engine) -> sortlens_catalog::Photo {
        engine
            .page(&Filter::default(), Sort::Natural, 0, 1)
            .photos
            .into_iter()
            .next()
            .expect("one photo")
    }

    /// The desktop's snapshot becomes the catalog the Server source opens: the same rows, the
    /// same stars, in the folder of its own that a swap already reads.
    #[test]
    fn the_mirror_is_the_desktops_snapshot_where_the_server_source_opens() {
        let fixture = Fixture::new("phone-mirror-write");
        fixture.jpeg("photos/trip.jpg", [190, 70, 30], 48, 48);
        fixture.jpeg("photos/sea.jpg", [30, 70, 190], 48, 48);
        let data_dir = fixture.root().join("data");
        let mut desktop = Engine::open(fixture.root().join("desktop")).expect("the desktop's library");
        scan(&mut desktop, &fixture.root().join("photos"));
        desktop.rate(&[photo(&desktop).id], 4).expect("rate");
        let snapshot = desktop.snapshot_json().expect("the snapshot the wire carries");
        desktop.close().expect("close");
        drop(desktop);

        assert_eq!(last_synced(&data_dir), None, "a fresh phone has no mirror to date");
        let synced = write(&data_dir, &snapshot).expect("the snapshot becomes the mirror");
        assert_eq!(synced.photos, 2, "both photographs crossed the snapshot");
        assert_eq!(synced.collections, 0);
        assert_eq!(synced.bytes, snapshot.len());
        assert_eq!(
            snapshot_path(&data_dir),
            crate::places::active_library_dir(&data_dir, ActiveSource::Server).join("snapshot.json")
        );
        assert!(snapshot_path(&data_dir).is_file(), "the catalog's own file is on disk");
        assert!(last_synced(&data_dir).is_some(), "the write dates the mirror");

        let (sources, failure) = SourceManager::open(&data_dir, ActiveSource::Server);
        assert_eq!(failure, None, "the next launch opens the mirror");
        assert_eq!(sources.active(), ActiveSource::Server);
        assert_eq!(sources.engine().count(&Filter::default()), 2);
        assert!(
            sources
                .engine()
                .page(&Filter::default(), Sort::Natural, 0, 2)
                .photos
                .iter()
                .any(|photo| photo.rating == 4),
            "the stars the desktop showed are the stars the mirror shows"
        );
        drop(sources);

        // A mirror the app has only read carries no held changes, so the next snapshot replaces
        // it: the phone reads the computer's current stars, not the first sync's stars forever.
        let mut desktop = Engine::open(fixture.root().join("desktop")).expect("the desktop reopens");
        desktop.rate(&[photo(&desktop).id], 2).expect("the desktop changes");
        let later = desktop.snapshot_json().expect("the next snapshot");
        desktop.close().expect("close");
        write(&data_dir, &later).expect("a read-only mirror is replaced");
        let (sources, failure) = SourceManager::open(&data_dir, ActiveSource::Server);
        assert_eq!(failure, None);
        assert_eq!(photo(sources.engine()).rating, 2, "the second sync's state is what the phone reads");
    }

    /// The host paints an age, so the mirror answers with the clock's own unit: epoch seconds from the
    /// file it just wrote. A phone with no mirror has no date to paint, and a second sync moves it on.
    #[test]
    fn the_mirror_dates_itself_in_epoch_seconds() {
        let fixture = Fixture::new("phone-mirror-dated");
        fixture.jpeg("photos/trip.jpg", [190, 70, 30], 48, 48);
        let data_dir = fixture.root().join("data");
        let mut desktop = Engine::open(fixture.root().join("desktop")).expect("the desktop's library");
        scan(&mut desktop, &fixture.root().join("photos"));
        let snapshot = desktop.snapshot_json().expect("snapshot");
        desktop.close().expect("close");

        assert_eq!(synced_at(&data_dir), None, "a phone with no mirror has no date to paint");
        write(&data_dir, &snapshot).expect("the snapshot becomes the mirror");
        let at = synced_at(&data_dir).expect("the write dates the mirror");
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|since| since.as_secs() as i64)
            .expect("the test runs after 1970");
        assert!((now - at).abs() <= 5, "the date is the clock's own: wrote at {at}, now {now}");
    }

    /// A snapshot this build cannot open is refused before the folder is touched: the last
    /// mirror a person could read stays readable, byte for byte.
    #[test]
    fn a_snapshot_the_engine_refuses_never_replaces_the_mirror() {
        let fixture = Fixture::new("phone-mirror-refused");
        fixture.jpeg("photos/trip.jpg", [190, 70, 30], 48, 48);
        let data_dir = fixture.root().join("data");
        let mut desktop = Engine::open(fixture.root().join("desktop")).expect("the desktop's library");
        scan(&mut desktop, &fixture.root().join("photos"));
        let snapshot = desktop.snapshot_json().expect("snapshot");
        desktop.close().expect("close");
        write(&data_dir, &snapshot).expect("the first mirror lands");
        let held = std::fs::read(snapshot_path(&data_dir)).expect("the mirror is readable");

        let refused = write(&data_dir, "{ this is not a catalogue }").expect_err("torn JSON is refused");
        assert!(refused.contains("unreadable"), "the sentence names the reason: {refused}");
        assert_eq!(
            std::fs::read(snapshot_path(&data_dir)).expect("the mirror is still readable"),
            held,
            "the refused write did not touch the snapshot"
        );

        // A newer schema is valid JSON and still not a catalogue this build may replace a
        // readable mirror with; `Engine::open_memory` refuses it, so the write never starts.
        write(&data_dir, "{\"schema\": 999}").expect_err("a newer schema is refused");
        assert_eq!(std::fs::read(snapshot_path(&data_dir)).expect("still readable"), held);
        let (sources, failure) = SourceManager::open(&data_dir, ActiveSource::Server);
        assert_eq!(failure, None);
        assert_eq!(sources.engine().count(&Filter::default()), 1, "the old mirror still opens");
    }

    /// A mirror the person has written to holds their changes in its log. Replacing the snapshot
    /// would drop them before the computer has them, so the store refuses and leaves both the
    /// snapshot and the log alone.
    #[test]
    fn a_mirror_with_local_changes_is_not_replaced() {
        let fixture = Fixture::new("phone-mirror-changed");
        fixture.jpeg("photos/trip.jpg", [190, 70, 30], 48, 48);
        let data_dir = fixture.root().join("data");
        let mut desktop = Engine::open(fixture.root().join("desktop")).expect("the desktop's library");
        scan(&mut desktop, &fixture.root().join("photos"));
        let snapshot = desktop.snapshot_json().expect("snapshot");
        desktop.close().expect("close");
        write(&data_dir, &snapshot).expect("the first mirror lands");

        let mut mirror = Engine::open(crate::places::active_library_dir(&data_dir, ActiveSource::Server)).expect("the mirror opens");
        mirror
            .rate(&[photo(&mirror).id], 5)
            .expect("a local change is held in the mirror's log");
        mirror.close().expect("close");
        let log = crate::places::active_library_dir(&data_dir, ActiveSource::Server).join(sortlens_catalog::store::LOG_NAME);
        assert!(
            std::fs::metadata(&log).expect("the log exists").len() > 0,
            "the change was recorded"
        );

        let refused = write(&data_dir, &snapshot).expect_err("the held change is not silently dropped");
        assert!(refused.contains("changes"), "the sentence names the held change: {refused}");
        let (sources, failure) = SourceManager::open(&data_dir, ActiveSource::Server);
        assert_eq!(failure, None);
        assert_eq!(photo(sources.engine()).rating, 5, "the change is still the mirror's");
    }

    /// The badge's offline answer (SL-J11.6): after a relaunch with the computer asleep, the
    /// mirror still says which of this phone's photographs the computer holds — and a key the
    /// last sync did not carry is not claimed.
    #[test]
    fn the_mirror_answers_which_phone_keys_the_computer_holds() {
        let fixture = Fixture::new("phone-mirror-held");
        fixture.jpeg("photos/trip.jpg", [190, 70, 30], 48, 48);
        fixture.jpeg("photos/sea.jpg", [30, 70, 190], 48, 48);
        let data_dir = fixture.root().join("data");
        let mut desktop = Engine::open(fixture.root().join("desktop")).expect("the desktop's library");
        scan(&mut desktop, &fixture.root().join("photos"));
        let keys: Vec<u64> = desktop.all_photos().iter().map(|photo| photo.key).collect();
        assert_eq!(keys.len(), 2, "both photographs are asked about");
        let snapshot = desktop.snapshot_json().expect("the snapshot");
        desktop.close().expect("close");

        assert!(
            held_by_mirror(&data_dir, &keys).is_empty(),
            "a phone with no copy yet claims nothing the computer holds"
        );
        write(&data_dir, &snapshot).expect("the snapshot becomes the mirror");
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        assert_eq!(
            held_by_mirror(&data_dir, &keys),
            sorted,
            "the mirror is the computer's answer with no wire"
        );
        let absent = keys
            .iter()
            .map(|key| key.wrapping_add(1))
            .find(|key| !keys.contains(key))
            .expect("a key the desktop does not hold");
        assert_eq!(
            held_by_mirror(&data_dir, &[0, absent]),
            Vec::<u64>::new(),
            "0 is no identity, and a key the mirror does not carry is not held"
        );
    }

    /// A mirror that landed is read again on its own clock (SL-J11.4). The launch and the switch
    /// were the only two reads, so a phone left open on the computer's library kept the
    /// catalogue it opened with for ever. A read that lands now schedules the next one, the ask
    /// is consumed once so no frame starts a second, and a source that stops reading the
    /// computer has nothing pending.
    #[test]
    fn a_mirror_that_landed_is_asked_for_again_on_its_own_clock() {
        let now = Instant::now();
        let mut refresh = Refresh::new();
        assert!(refresh.idle(), "a launch has not synced yet");
        assert!(!refresh.due(now), "and nothing is due before a read has landed");
        assert_eq!(refresh.wait_from(now), None, "and it has no wait to paint");

        refresh.succeeded(now);
        assert!(!refresh.idle(), "a landed read schedules the next one");
        assert_eq!(refresh.wait_from(now), Some(Refresh::EVERY));
        assert!(
            !refresh.due(now + Refresh::EVERY - Duration::from_secs(1)),
            "the refresh is not a busy loop"
        );
        assert!(refresh.due(now + Refresh::EVERY), "the mirror is read again after its interval");

        // The ask is in flight: consume the pending time so no frame asks a second time.
        refresh.taken();
        assert!(refresh.idle(), "the read in flight has nothing else scheduled");

        refresh.succeeded(now + Refresh::EVERY);
        assert!(refresh.due(now + Refresh::EVERY * 2), "each landed read schedules the next");
        refresh.stop();
        assert!(refresh.idle(), "a source that stopped reading the computer has nothing to ask");
        assert_eq!(refresh.wait_from(now + Refresh::EVERY * 2), None);
    }

    /// A launch behind a sleeping computer used to ask the wire once and stay away until the
    /// person switched sources (SL-J11.8). A refused read now schedules another ask: five
    /// seconds, then twice as long, never more than a minute apart, and a read that lands starts
    /// the wait over, so a computer that comes back is found without the phone asking every frame.
    #[test]
    fn a_launch_that_found_the_computer_asleep_asks_again_with_backoff() {
        let now = Instant::now();
        let mut reconnect = Reconnect::new();
        assert!(reconnect.idle(), "a fresh launch has nothing pending");
        assert!(!reconnect.due(now), "and nothing is due yet");
        assert_eq!(reconnect.wait_from(now), None, "and it has no wait to paint");

        reconnect.failed(now);
        assert_eq!(reconnect.wait_from(now), Some(Duration::from_secs(5)));
        assert!(!reconnect.due(now + Duration::from_secs(4)), "the first retry is not a busy loop");
        assert!(reconnect.due(now + Duration::from_secs(5)), "the first ask is five seconds later");

        // The ask is in flight: consume the pending time so no frame asks a second time.
        let asked = now + Duration::from_secs(5);
        reconnect.taken();
        assert!(reconnect.idle(), "the ask is in flight and nothing else is scheduled");

        reconnect.failed(asked);
        assert_eq!(
            reconnect.wait_from(asked),
            Some(Duration::from_secs(10)),
            "each refusal doubles the wait"
        );
        let asked = asked + Duration::from_secs(10);
        reconnect.failed(asked);
        assert_eq!(reconnect.wait_from(asked), Some(Duration::from_secs(20)));
        let asked = asked + Duration::from_secs(20);
        reconnect.failed(asked);
        assert_eq!(reconnect.wait_from(asked), Some(Duration::from_secs(40)));
        let asked = asked + Duration::from_secs(40);
        reconnect.failed(asked);
        assert_eq!(
            reconnect.wait_from(asked),
            Some(Duration::from_secs(60)),
            "the wait is capped at a minute"
        );
        let asked = asked + Duration::from_secs(60);
        reconnect.failed(asked);
        assert_eq!(reconnect.wait_from(asked), Some(Duration::from_secs(60)), "and stays there");

        reconnect.succeeded();
        assert!(reconnect.idle(), "a read that landed has nothing left to ask");
        reconnect.failed(asked);
        assert_eq!(
            reconnect.wait_from(asked),
            Some(Duration::from_secs(5)),
            "a read that landed starts the wait over"
        );
    }

    /// SL-J12 S5: a mirror written with 8×8 RGB hints persists them on disk so an offline launch
    /// reopens the Server source with every row's hint intact.
    #[test]
    fn the_mirror_persists_hints_for_offline_launch() {
        let fixture = Fixture::new("mirror-hints");
        fixture.jpeg("photos/trip.jpg", [210, 60, 40], 48, 48);
        let data_dir = fixture.root().join("data");
        let desktop_dir = fixture.root().join("desktop");
        let mut desktop = Engine::open(&desktop_dir).expect("the desktop's library");
        scan(&mut desktop, &fixture.root().join("photos"));
        let key = photo(&desktop).key;
        let cache = sortlens_thumbs::derived::DerivativeCache::new(desktop_dir.join("derivatives"), 16 * 1024 * 1024);
        let thumb = sortlens_thumbs::Thumbnail {
            width: 32,
            height: 32,
            rgba: [210_u8, 60, 40, 255].repeat(32 * 32),
        };
        let encoded = sortlens_thumbs::derived::encode(sortlens_thumbs::derived::Tier::Grid, &thumb).expect("encode webp");
        cache
            .put(
                key,
                sortlens_thumbs::derived::Tier::Grid,
                sortlens_thumbs::derived::EncodedFormat::WebP,
                &encoded,
            )
            .expect("write cached grid tier");

        let answer = desktop.run("library.snapshot", &serde_json::json!({})).expect("snapshot");
        let snapshot = answer["snapshot"].as_str().expect("snapshot json").to_owned();
        desktop.close().expect("close");
        drop(desktop);

        let synced = write(&data_dir, &snapshot).expect("write mirror with hint");
        assert_eq!(synced.photos, 1);

        let (sources, error) = SourceManager::open(&data_dir, ActiveSource::Server);
        assert!(error.is_none(), "offline mirror opens cleanly: {error:?}");
        let photos = sources.engine().all_photos();
        assert_eq!(photos.len(), 1);
        let hint = photos[0].hint.as_deref().expect("offline mirror kept the 8×8 hint");
        assert_eq!(hint.len(), sortlens_thumbs::hint::HINT_BASE64_LEN);
        let decoded = sortlens_thumbs::hint::decode_to_rgba(hint).expect("hint decodes");
        assert!(
            decoded.rgba[0] > decoded.rgba[1] && decoded.rgba[0] > decoded.rgba[2],
            "red pixel preserved"
        );
    }
}
