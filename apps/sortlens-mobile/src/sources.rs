//! Which catalog the phone's shell reads, and the swap between its two libraries (SL-J11).
//!
//! The shell's grid, search, albums, collections, keywords, cull and viewer all read one
//! [`Engine`], so the source question is answered here rather than in `crates/ui`: a swap replaces
//! the engine the shell is handed, and no screen learns which library it is looking at.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use craft_settings::SettingsStore;
use sortlens_core::PhotoId;
use sortlens_engine::Engine;

use crate::prefs::{self, ActiveSource, LibrarySource, PhonePrefs};

/// The folder one library source's catalog lives in.
///
/// This phone's library is the folder a verified restore adopted when one is recorded — the same
/// folder every build opened before the choice existed — so asking `places` alone would open an
/// empty catalog beside a restored one. The desktop's mirror has its own folder, and it is never
/// inside this phone's library.
fn catalog_dir(data_dir: &Path, source: ActiveSource) -> PathBuf {
    match source {
        ActiveSource::Phone => crate::backup::open_library(data_dir),
        ActiveSource::Server => crate::places::active_library_dir(data_dir, ActiveSource::Server),
    }
}

/// What one swap did: the catalog it left and the one it opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchReport {
    /// The source the shell read before the call.
    pub from: ActiveSource,
    /// The folder that catalog lives in; the swap does not write it.
    pub from_library: PathBuf,
    /// The source the shell reads after the call.
    pub to: ActiveSource,
    /// The folder the opened catalog lives in.
    pub library: PathBuf,
    /// Whether a catalog was opened; switching to the source already open answers `false`.
    pub reopened: bool,
}

/// The one catalog the shell reads, and the way the choice changes it.
///
/// A launch opens the catalog the settings' active source names, with the answer every build has
/// given when it cannot be read: an empty engine and the reason. A swap opens the target before
/// adopting it, the rule `backup::reopen` keeps, and never writes the catalog being left.
pub struct SourceManager {
    engine: Engine,
    active: ActiveSource,
    /// The folder the open catalog lives in, so a swap can name the one it leaves.
    library: PathBuf,
    /// The app's private directory, kept so `switch` needs no path from its caller.
    data_dir: PathBuf,
}

impl SourceManager {
    /// Open the catalog the active source names, with the reason when it could not be read.
    ///
    /// A folder this app cannot open is a sentence and an empty engine: the app still launches and
    /// Settings can say what went wrong, rather than the host refusing to start at all.
    #[must_use]
    pub fn open(data_dir: &Path, active: ActiveSource) -> (Self, Option<String>) {
        let library = catalog_dir(data_dir, active);
        let (engine, failure) = match Engine::open(&library) {
            Ok(engine) => (engine, None),
            Err(error) => (Engine::new(), Some(format!("{}: {error}", library.display()))),
        };
        (
            Self {
                engine,
                active,
                library,
                data_dir: data_dir.to_path_buf(),
            },
            failure,
        )
    }

    /// The engine on the open catalog: what the shell paints and every action is applied to.
    #[must_use]
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// The engine on the open catalog, for the writes the host itself makes.
    pub fn engine_mut(&mut self) -> &mut Engine {
        &mut self.engine
    }

    /// Which source the open catalog belongs to.
    #[must_use]
    pub fn active(&self) -> ActiveSource {
        self.active
    }

    /// The folder the open catalog lives in.
    #[must_use]
    pub fn library(&self) -> &Path {
        &self.library
    }

    /// Read the other library instead.
    ///
    /// The target is opened *before* it is adopted: a folder this app cannot read answers `Err`
    /// and leaves the engine, the active source and the recorded folder exactly as they were.
    /// Opening the target is the only write a swap makes — the catalog being left is never
    /// written — so its cursors, culls and held edits are the ones the person left there.
    pub fn switch(&mut self, active: ActiveSource) -> Result<SwitchReport, String> {
        let from = self.active;
        let from_library = self.library.clone();
        if active == from {
            return Ok(SwitchReport {
                from,
                from_library: from_library.clone(),
                to: active,
                library: from_library,
                reopened: false,
            });
        }
        let library = catalog_dir(&self.data_dir, active);
        let engine = Engine::open(&library).map_err(|error| format!("{}: {error}", library.display()))?;
        self.engine = engine;
        self.active = active;
        self.library = library.clone();
        Ok(SwitchReport {
            from,
            from_library,
            to: active,
            library,
            reopened: true,
        })
    }

    /// Replace the computer's mirror with a snapshot from the paired wire (SL-J11.4).
    ///
    /// The mirror is written while its engine is not open. When the shell is reading the computer,
    /// the open engine is dropped first — closing a catalog is a flush, not a release of the
    /// library's one writer — and the new mirror is opened before this call returns, so the shell
    /// reads the rows the snapshot carried on the next frame. On a refusal the previous mirror is
    /// opened again: the person keeps the rows they had rather than an empty catalog, and the
    /// active source and the mirror's folder never move.
    ///
    /// # Errors
    /// The snapshot is not a catalog this build can open, or the mirror holds changes that have
    /// not gone to the computer. Both leave the previous mirror readable; a later I/O failure
    /// names its step and the last readable mirror is opened again when it can be.
    pub fn replace_mirror(&mut self, snapshot: &str) -> Result<crate::mirror::Synced, String> {
        if self.active != ActiveSource::Server {
            // The engine in hand is this phone's; the mirror's folder is not open anywhere, so the
            // store's own temporary-file swap is the whole operation.
            return crate::mirror::write(&self.data_dir, snapshot);
        }
        // The mirror is the open catalog. Its writer handle must be released before the file is
        // replaced, and a refusal must not leave the shell holding an empty engine.
        let previous = std::mem::replace(&mut self.engine, Engine::new());
        drop(previous);
        let written = crate::mirror::write(&self.data_dir, snapshot);
        match Engine::open(&self.library) {
            Ok(engine) => {
                self.engine = engine;
                written
            }
            Err(error) => {
                let failure = format!("{}: {error}", self.library.display());
                Err(match written {
                    Ok(_) => failure,
                    Err(write) => format!("{write}; {failure}"),
                })
            }
        }
    }

    /// Make a library a verified restore just opened the one the shell reads.
    ///
    /// A restore is this phone's own library page: it replaces the phone's catalog with the folder
    /// it unpacked, so the engine the restore opened becomes the open one and the folder is re-read
    /// from the record `adopt` wrote — the same folder the next launch opens. How a setup whose
    /// active source is the desktop presents that page is phase 3's switcher's decision.
    pub fn adopt_phone_library(&mut self, engine: Engine) {
        self.engine = engine;
        self.active = ActiveSource::Phone;
        self.library = catalog_dir(&self.data_dir, ActiveSource::Phone);
    }

    /// Both libraries as the merged page paints them (SL-J11.7).
    ///
    /// The page is the one surface that needs the library the shell is *not* reading. It is
    /// opened for this read and dropped after it, so the open catalog, its cursors and its held
    /// edits stay exactly where the shell left them; the other library is never written, and a
    /// folder this app cannot open is a sentence rather than an empty page.
    ///
    /// # Errors
    /// The other library's folder is not a catalog this build can open.
    pub fn merged_cards(&self) -> Result<Vec<sortlens_ui::shell::MergeRow>, String> {
        let other = match self.active {
            ActiveSource::Phone => ActiveSource::Server,
            ActiveSource::Server => ActiveSource::Phone,
        };
        let folder = catalog_dir(&self.data_dir, other);
        let other_engine = Engine::open(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
        let (phone, server) = match self.active {
            ActiveSource::Phone => (&self.engine, &other_engine),
            ActiveSource::Server => (&other_engine, &self.engine),
        };
        let timeline = MergedTimeline::of(phone, server);
        Ok(timeline.cards(phone, server))
    }
}

/// The merged timeline's one row: one photograph, found in one or both libraries.
///
/// Identity is the scan's content key, never either library's `PhotoId`: a copy of an original and
/// the original are one photograph carrying one key, and each library numbers its own rows. Two
/// books, one row, and the row says which books hold it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MergedRow {
    /// The photograph's content key, the identity merge is by.
    pub key: u64,
    /// How many copies this phone's library holds under that key.
    pub in_phone: usize,
    /// How many copies the computer's mirror holds under that key.
    pub in_server: usize,
}

impl MergedRow {
    /// Every library that holds the photograph.
    #[must_use]
    pub fn sources(&self) -> Vec<ActiveSource> {
        let mut sources = Vec::new();
        if self.in_phone > 0 {
            sources.push(ActiveSource::Phone);
        }
        if self.in_server > 0 {
            sources.push(ActiveSource::Server);
        }
        sources
    }

    /// The library the row's picture is shown from: this phone's own copy when it has one, because
    /// the phone's file is read locally and needs no wire, and the computer's otherwise.
    #[must_use]
    pub fn shown_from(&self) -> ActiveSource {
        if self.in_phone > 0 {
            ActiveSource::Phone
        } else {
            ActiveSource::Server
        }
    }

    /// Whether the photograph is in both libraries, which is what the badge draws.
    #[must_use]
    pub fn in_both(&self) -> bool {
        self.in_phone > 0 && self.in_server > 0
    }
}

/// A library's row as the merge reads it: the content key it was found under and the id the
/// library paints it by, so a row can name the copy its own library shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Keyed {
    key: u64,
    id: PhotoId,
}

/// Both libraries' rows as one list, the merged timeline (SL-J11.7).
///
/// The phase is the owner's opt-in, and no surface opens a timeline yet: this is the merge its
/// opt-in would draw. It is a pure read of two engines, so drawing it cannot write either library.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MergedTimeline {
    rows: Vec<MergedRow>,
    /// Steady id order per library, so `at` answers one library's own `PhotoId` for a row.
    ids: BTreeMap<u64, Vec<(PhotoId, ActiveSource)>>,
}

impl MergedTimeline {
    /// Read both libraries into one list.
    ///
    /// Every keyed row is read, whatever a filter, sort or search would narrow it to: a merged list
    /// narrowed twice, by two libraries' own rules, is not the timeline the phase describes. The
    /// rows sort by `key`, which is the scan's identity for a photograph's bytes and not its
    /// date: the timeline's order is stable across both libraries and needs no date on either
    /// side to be decided. A side whose library holds no content key (`0` is no identity, a row
    /// cached before the field existed) is not merged onto another, so two anonymous rows stay
    /// two rows rather than becoming one.
    #[must_use]
    pub fn of(phone: &Engine, server: &Engine) -> Self {
        let mut timeline = Self::default();
        timeline.refresh(phone, server);
        timeline
    }

    /// Read both libraries again, in place, for the frame that paints after a copy or a sync.
    ///
    /// No per-frame caller: both libraries' whole row sets are walked, so a paint that called this
    /// on every frame would read the catalog more often than it changes.
    pub fn refresh(&mut self, phone: &Engine, server: &Engine) {
        let phone_rows = keyed(phone);
        let server_rows = keyed(server);
        let mut rows: BTreeMap<u64, MergedRow> = BTreeMap::new();
        let mut ids: BTreeMap<u64, Vec<(PhotoId, ActiveSource)>> = BTreeMap::new();
        for (row, source) in phone_rows
            .iter()
            .map(|row| (row, ActiveSource::Phone))
            .chain(server_rows.iter().map(|row| (row, ActiveSource::Server)))
        {
            let entry = rows.entry(row.key).or_insert(MergedRow {
                key: row.key,
                in_phone: 0,
                in_server: 0,
            });
            match source {
                ActiveSource::Phone => entry.in_phone += 1,
                ActiveSource::Server => entry.in_server += 1,
            }
            ids.entry(row.key).or_default().push((row.id, source));
        }
        for copies in ids.values_mut() {
            copies.sort_unstable_by_key(|(id, source)| (id.value(), usize::from(*source == ActiveSource::Server)));
        }
        self.rows = rows.into_values().collect();
        self.ids = ids;
    }

    /// The rows, each photograph once, ordered by content key.
    #[must_use]
    pub fn list(&self) -> &[MergedRow] {
        &self.rows
    }

    /// How many photographs, not copies, the two libraries hold together.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether neither library holds anything.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// `source`'s own `PhotoId` for the photograph with this key, so a row opens in the right
    /// library. A key that library does not hold answers `None`.
    #[must_use]
    pub fn at(&self, source: ActiveSource, key: u64) -> Option<PhotoId> {
        self.ids.get(&key)?.iter().find(|(_, from)| *from == source).map(|(id, _)| *id)
    }

    /// The rows as the merged page paints them (SL-J11.7): the name and 8×8 hint of the copy the
    /// row is shown from, so the list paints a photograph rather than a content key.
    ///
    /// A row whose shown copy the engine no longer answers is left out rather than painted by its
    /// key: the timeline and the engine were read at different moments, and the page is a list of
    /// photographs, not of numbers.
    #[must_use]
    pub fn cards(&self, phone: &Engine, server: &Engine) -> Vec<sortlens_ui::shell::MergeRow> {
        let mut cards = Vec::with_capacity(self.rows.len());
        for row in &self.rows {
            let shown = row.shown_from();
            let (Some(id), engine) = (self.at(shown, row.key), if shown == ActiveSource::Phone { phone } else { server }) else {
                continue;
            };
            let Some(photo) = engine.photo(id) else {
                continue;
            };
            cards.push(sortlens_ui::shell::MergeRow {
                key: row.key,
                name: photo.name.clone(),
                hint: photo.hint.clone(),
                in_phone: row.in_phone,
                in_server: row.in_server,
            });
        }
        cards
    }
}

/// Every content-keyed row of one library. `key` 0 is no identity, so a row without one is left
/// out of the merge rather than merged onto every other anonymous row.
fn keyed(engine: &Engine) -> Vec<Keyed> {
    let mut rows: Vec<Keyed> = engine
        .all_photos()
        .into_iter()
        .filter(|photo| photo.key != 0)
        .map(|photo| Keyed {
            key: photo.key,
            id: photo.id,
        })
        .collect();
    rows.sort_unstable_by_key(|row| (row.key, row.id));
    rows
}
/// Apply a library-source choice from Settings (SL-J11.3): open the catalog it names, then write
/// the choice down.
///
/// The order is the whole point. A catalog this app cannot open answers `Err` before anything is
/// recorded, so the old mode and the library this shell is still reading stay the file's answer
/// and the next launch opens what the person can actually see. Opening the target is the only
/// write a swap makes; neither catalog's contents change.
pub(crate) fn choose_source(
    sources: &mut SourceManager,
    store: &mut SettingsStore<PhonePrefs>,
    mode: LibrarySource,
    active: ActiveSource,
) -> Result<SwitchReport, String> {
    let report = sources.switch(active)?;
    if prefs::remember_sources(store, mode, active) {
        let _ = store.flush();
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use sortlens_engine::{Engine, Filter, Sort};
    use sortlens_testkit::Fixture;

    use super::{MergedTimeline, SourceManager, choose_source};
    use crate::prefs::{ActiveSource, LibrarySource};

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

    /// Every content file under `dir` as its relative name and bytes, so a swap can say whether it
    /// wrote.
    ///
    /// The live lock file is left out: it is the handle an open library holds, not library content,
    /// and Windows refuses to read a file whose lock another handle holds — so its bytes are
    /// unreadable on one side of the swap and empty on the other without anything being written.
    /// The log and the snapshot, which are the catalog, stay in.
    fn fingerprint(dir: &Path) -> Vec<(String, Vec<u8>)> {
        let mut files = Vec::new();
        let mut stack: Vec<PathBuf> = vec![dir.to_path_buf()];
        while let Some(next) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&next) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if entry.file_name() != std::ffi::OsStr::new(sortlens_catalog::store::LOCK_NAME)
                    && let Ok(bytes) = std::fs::read(&path)
                {
                    let name = path.strip_prefix(dir).unwrap_or(&path).to_string_lossy().into_owned();
                    files.push((name, bytes));
                }
            }
        }
        files.sort();
        files
    }

    /// The live lock file is not the library's content, so it never counts as a write.
    ///
    /// Every open library holds `library.lock`, and Windows refuses to read a file whose lock
    /// another handle holds: a fingerprint that took its bytes saw nothing while the library was
    /// open and an empty file a moment later, when the swap had closed it — an unchanged library
    /// reported as written. The gate is about content, and the lock is the handle, not content.
    #[test]
    fn the_live_lock_file_is_not_part_of_what_a_fingerprint_compares() {
        let fixture = Fixture::new("phone-source-lock");
        let dir = fixture.root().join("data").join("Library");
        std::fs::create_dir_all(&dir).expect("folder");
        std::fs::write(dir.join(sortlens_catalog::store::LOG_NAME), b"a record").expect("log");
        let without = fingerprint(&dir);
        std::fs::write(dir.join(sortlens_catalog::store::LOCK_NAME), b"").expect("lock");
        assert_eq!(
            fingerprint(&dir),
            without,
            "the lock file is not content, whatever a reader can make of it"
        );
    }

    /// A fresh install has two empty catalogs of its own, and the desktop's mirror is never inside
    /// this phone's library: clearing or rebuilding one cannot take the other.
    #[test]
    fn the_launch_opens_the_catalog_the_active_source_names() {
        let fixture = Fixture::new("phone-source-launch");
        let data_dir = fixture.root().join("data");

        let (phone, failure) = SourceManager::open(&data_dir, ActiveSource::Phone);
        assert_eq!(failure, None, "this phone's catalog opens on a fresh install");
        assert_eq!(phone.active(), ActiveSource::Phone);
        assert_eq!(phone.library(), crate::places::library_dir(&data_dir));

        let (server, failure) = SourceManager::open(&data_dir, ActiveSource::Server);
        assert_eq!(failure, None, "the desktop's own catalog opens");
        assert_eq!(server.active(), ActiveSource::Server);
        assert_eq!(server.library(), crate::places::active_library_dir(&data_dir, ActiveSource::Server));
        assert!(
            !server.library().starts_with(phone.library()),
            "the desktop's mirror is never inside this phone's library"
        );
    }

    /// A verified restore adopts the folder it unpacked; the next launch reads that folder, not an
    /// empty catalog beside it.
    #[test]
    fn a_launch_after_a_restore_opens_the_folder_the_restore_adopted() {
        let fixture = Fixture::new("phone-source-adopted");
        fixture.jpeg("photos/trip.jpg", [190, 70, 30], 48, 48);
        let data_dir = fixture.root().join("data");
        let backups = crate::backup::folder(&data_dir);
        let mut engine = Engine::open(crate::places::library_dir(&data_dir)).expect("library opens");
        scan(&mut engine, &fixture.root().join("photos"));
        engine.rate(&[photo(&engine).id], 4).expect("rate");
        crate::backup::export(&mut engine, &backups).expect("backup");
        let source = crate::backup::latest(&backups).expect("read").expect("a backup to restore");
        let restored = crate::backup::restore(&source, &backups).expect("restore");
        crate::backup::adopt(&data_dir, &restored.directory).expect("the restored folder is adopted");

        let (sources, failure) = SourceManager::open(&data_dir, ActiveSource::Phone);
        assert_eq!(failure, None);
        assert_eq!(
            sources.library(),
            restored.directory,
            "the launch reads the restored folder rather than an empty one beside it"
        );
        assert_eq!(
            photo(sources.engine()).rating,
            4,
            "the adopted library's state is what the shell reads"
        );
    }

    /// The swap opens the other catalog before it is adopted, and the catalog being left is never
    /// written: its cursors, culls and held edits are the ones the person left there.
    #[test]
    fn a_switch_opens_the_other_library_and_leaves_the_one_it_left_unwritten() {
        let fixture = Fixture::new("phone-source-swap");
        fixture.jpeg("photos/trip.jpg", [190, 70, 30], 48, 48);
        let data_dir = fixture.root().join("data");
        let (mut sources, failure) = SourceManager::open(&data_dir, ActiveSource::Phone);
        assert_eq!(failure, None);
        scan(sources.engine_mut(), &fixture.root().join("photos"));
        let id = photo(sources.engine()).id;
        sources.engine_mut().rate(&[id], 5).expect("rate");
        let phone = fingerprint(&crate::places::library_dir(&data_dir));

        let swap = sources.switch(ActiveSource::Server).expect("the desktop's catalog opens");
        assert!(swap.reopened, "a swap to the other source reopens a catalog");
        assert_eq!(swap.from, ActiveSource::Phone);
        assert_eq!(swap.to, ActiveSource::Server);
        assert_eq!(sources.active(), ActiveSource::Server);
        assert_eq!(
            fingerprint(&crate::places::library_dir(&data_dir)),
            phone,
            "the library being left is not written by the swap"
        );
        assert_eq!(
            sources.engine().count(&Filter::default()),
            0,
            "the desktop's mirror is a catalog of its own"
        );

        let mirror = fingerprint(&crate::places::active_library_dir(&data_dir, ActiveSource::Server));
        let back = sources.switch(ActiveSource::Phone).expect("this phone's catalog opens again");
        assert_eq!(back.from, ActiveSource::Server);
        assert_eq!(back.to, ActiveSource::Phone);
        assert_eq!(
            fingerprint(&crate::places::active_library_dir(&data_dir, ActiveSource::Server)),
            mirror,
            "the mirror being left is not written by the swap"
        );
        assert_eq!(
            photo(sources.engine()).rating,
            5,
            "this phone's catalog kept the decision made before the swap"
        );
    }

    /// A tap on the source already open is not a second open and writes nothing.
    #[test]
    fn a_switch_to_the_library_already_open_opens_nothing_and_writes_nothing() {
        let fixture = Fixture::new("phone-source-same");
        let data_dir = fixture.root().join("data");
        let (mut sources, failure) = SourceManager::open(&data_dir, ActiveSource::Phone);
        assert_eq!(failure, None);
        let before = fingerprint(&crate::places::library_dir(&data_dir));

        let keep = sources.switch(ActiveSource::Phone).expect("the open library is already read");
        assert!(!keep.reopened, "no catalog was opened a second time");
        assert_eq!(keep.from, ActiveSource::Phone);
        assert_eq!(keep.to, ActiveSource::Phone);
        assert_eq!(sources.library(), crate::places::library_dir(&data_dir));
        assert_eq!(fingerprint(&crate::places::library_dir(&data_dir)), before);
    }

    /// A mirror folder this app cannot open is a sentence and no change: the engine in hand, the
    /// active source and the recorded folder stay exactly as they were.
    #[test]
    fn a_folder_that_cannot_be_opened_leaves_the_open_library_and_its_engine_in_place() {
        let fixture = Fixture::new("phone-source-refused");
        fixture.jpeg("photos/trip.jpg", [190, 70, 30], 48, 48);
        let data_dir = fixture.root().join("data");
        let (mut sources, failure) = SourceManager::open(&data_dir, ActiveSource::Phone);
        assert_eq!(failure, None);
        scan(sources.engine_mut(), &fixture.root().join("photos"));
        let id = photo(sources.engine()).id;
        sources.engine_mut().rate(&[id], 5).expect("rate");
        // `Server` is a file here, so the folder the mirror would live in cannot be created.
        std::fs::write(data_dir.join("Server"), b"not a folder").expect("a file where the mirror goes");

        let refused = sources.switch(ActiveSource::Server).expect_err("no catalog can open there");
        assert!(refused.contains("Server"), "the sentence names the folder: {refused}");
        assert_eq!(sources.active(), ActiveSource::Phone, "a refused swap changes nothing");
        assert_eq!(sources.library(), crate::places::library_dir(&data_dir));
        assert_eq!(photo(sources.engine()).rating, 5, "the engine in hand is still this phone's");
    }

    /// A restore of this phone's library is the frame the shell reads the restored folder: the
    /// engine the restore opened becomes the open one, and the record is what names the folder.
    #[test]
    fn a_restore_repoints_the_shell_at_the_folder_it_adopted() {
        let fixture = Fixture::new("phone-source-restore");
        fixture.jpeg("photos/trip.jpg", [190, 70, 30], 48, 48);
        let data_dir = fixture.root().join("data");
        let backups = crate::backup::folder(&data_dir);
        let (mut sources, failure) = SourceManager::open(&data_dir, ActiveSource::Phone);
        assert_eq!(failure, None);
        scan(sources.engine_mut(), &fixture.root().join("photos"));
        let id = photo(sources.engine()).id;
        sources.engine_mut().rate(&[id], 4).expect("rate before the backup");
        crate::backup::export(sources.engine_mut(), &backups).expect("backup");
        sources.engine_mut().rate(&[id], 1).expect("change after the backup");
        let source = crate::backup::latest(&backups).expect("read").expect("a backup to restore");
        let restored = crate::backup::restore(&source, &backups).expect("restore");
        let engine = Engine::open(&restored.directory).expect("the restored folder opens");
        crate::backup::adopt(&data_dir, &restored.directory).expect("the restored folder is adopted");

        sources.adopt_phone_library(engine);
        assert_eq!(sources.active(), ActiveSource::Phone);
        assert_eq!(
            sources.library(),
            restored.directory,
            "the folder the record names is the one the shell reads"
        );
        assert_eq!(photo(sources.engine()).rating, 4, "the restored state is on screen");
        assert_eq!(crate::backup::open_library(&data_dir), restored.directory);
    }

    /// A choice made in Settings opens the catalog it names and is written down only once that
    /// catalog opened (SL-J11.3). A mirror folder this app cannot open leaves the file's mode and
    /// the open library exactly as they were, so the next launch opens what the person can see.
    #[test]
    fn a_library_source_choice_opens_its_catalog_and_is_written_down_only_then() {
        let fixture = Fixture::new("phone-source-choice");
        let data_dir = fixture.root().join("data");
        let (mut store, _) = crate::prefs::open(&data_dir);
        store.update(|prefs| {
            prefs.desktop.host = "192.0.2.10".into();
            prefs.desktop.port = 4711;
            prefs.desktop.device = "Studio Mac".into();
        });
        store.flush().expect("the pairing is written");
        let (mut sources, failure) = SourceManager::open(&data_dir, ActiveSource::Phone);
        assert_eq!(failure, None);

        let report =
            choose_source(&mut sources, &mut store, LibrarySource::Both, ActiveSource::Server).expect("the computer's mirror opens");
        assert_eq!(report.from, ActiveSource::Phone);
        assert_eq!(report.to, ActiveSource::Server);
        assert_eq!(sources.active(), ActiveSource::Server);
        assert_eq!(
            sources.library(),
            crate::places::active_library_dir(&data_dir, ActiveSource::Server)
        );
        let (reopened, _) = crate::prefs::open(&data_dir);
        assert_eq!(reopened.get().library_source(), LibrarySource::Both, "the mode is kept");
        assert_eq!(
            reopened.get().active_source(),
            ActiveSource::Server,
            "and so is the library it opened"
        );
        assert_eq!(
            reopened.get().desktop.host,
            "192.0.2.10",
            "a mode is a choice, not a connection: the pairing is not touched"
        );

        // A mirror that cannot be opened is refused before anything is written down.
        sources.switch(ActiveSource::Phone).expect("this phone's catalog opens again");
        drop(sources);
        let mirror = crate::places::active_library_dir(&data_dir, ActiveSource::Server);
        std::fs::remove_dir_all(&mirror).expect("the empty mirror is removable");
        std::fs::write(&mirror, b"not a folder").expect("a file where the mirror goes");
        let (mut sources, failure) = SourceManager::open(&data_dir, ActiveSource::Phone);
        assert_eq!(failure, None);
        assert!(
            choose_source(&mut sources, &mut store, LibrarySource::Server, ActiveSource::Server).is_err(),
            "a folder this app cannot read is a sentence, not a mode"
        );
        assert_eq!(sources.active(), ActiveSource::Phone, "a refused choice changes no catalog");
        let (unchanged, _) = crate::prefs::open(&data_dir);
        assert_eq!(
            unchanged.get().library_source(),
            LibrarySource::Both,
            "the refused mode is not written down"
        );
        assert_eq!(
            unchanged.get().active_source(),
            ActiveSource::Server,
            "and neither is the library it would have opened"
        );
    }

    /// The snapshot a background read brought lands in the mirror without touching the catalog the
    /// shell has open: this phone's library keeps its rows and its bytes, and the next swap or
    /// launch reads the computer's rows from the folder the mirror lives in.
    #[test]
    fn a_snapshot_fills_the_mirror_while_this_phones_library_is_open() {
        let fixture = Fixture::new("phone-source-sync-phone");
        fixture.jpeg("phone/one.jpg", [190, 70, 30], 48, 48);
        fixture.jpeg("photos/trip.jpg", [30, 70, 190], 48, 48);
        fixture.jpeg("photos/sea.jpg", [30, 190, 70], 48, 48);
        let data_dir = fixture.root().join("data");
        let mut desktop = Engine::open(fixture.root().join("desktop")).expect("the desktop's library");
        scan(&mut desktop, &fixture.root().join("photos"));
        desktop.rate(&[photo(&desktop).id], 4).expect("rate");
        let snapshot = desktop.snapshot_json().expect("snapshot");
        desktop.close().expect("close");
        drop(desktop);

        let (mut sources, failure) = SourceManager::open(&data_dir, ActiveSource::Phone);
        assert_eq!(failure, None);
        scan(sources.engine_mut(), &fixture.root().join("phone"));
        assert_eq!(sources.engine().count(&Filter::default()), 1);
        let phone = fingerprint(&crate::places::library_dir(&data_dir));

        let synced = sources.replace_mirror(&snapshot).expect("the snapshot lands in the mirror");
        assert_eq!(synced.photos, 2, "the computer's rows are what the mirror holds");
        assert_eq!(sources.active(), ActiveSource::Phone, "a background sync does not switch the shell");
        assert_eq!(sources.engine().count(&Filter::default()), 1, "the phone's catalog is still open");
        assert_eq!(
            fingerprint(&crate::places::library_dir(&data_dir)),
            phone,
            "the phone's own catalog is not written by a mirror sync"
        );

        let (server, failure) = SourceManager::open(&data_dir, ActiveSource::Server);
        assert_eq!(failure, None);
        assert_eq!(server.engine().count(&Filter::default()), 2, "the computer's rows are the mirror");
        assert!(
            server
                .engine()
                .page(&Filter::default(), Sort::Natural, 0, 2)
                .photos
                .iter()
                .any(|photo| photo.rating == 4),
            "the stars the desktop showed are the stars the mirror shows"
        );
    }

    /// A sync while the computer's mirror is the open catalog swaps the engine: the new rows are
    /// what the shell reads, rather than a snapshot written under a live library handle.
    #[test]
    fn a_snapshot_swaps_the_open_server_engine_to_the_new_rows() {
        let fixture = Fixture::new("phone-source-sync-swap");
        fixture.jpeg("photos/trip.jpg", [190, 70, 30], 48, 48);
        fixture.jpeg("photos/sea.jpg", [30, 70, 190], 48, 48);
        let data_dir = fixture.root().join("data");
        let mut desktop = Engine::open(fixture.root().join("desktop")).expect("the desktop's library");
        scan(&mut desktop, &fixture.root().join("photos"));
        desktop.rate(&[photo(&desktop).id], 4).expect("rate");
        let first = desktop.snapshot_json().expect("snapshot");
        desktop.close().expect("close");
        drop(desktop);
        crate::mirror::write(&data_dir, &first).expect("the first mirror lands");

        let (mut sources, failure) = SourceManager::open(&data_dir, ActiveSource::Server);
        assert_eq!(failure, None);
        assert_eq!(sources.engine().count(&Filter::default()), 2);
        let library = sources.library().to_path_buf();

        let mut desktop = Engine::open(fixture.root().join("desktop")).expect("the desktop reopens");
        for row in desktop.page(&Filter::default(), Sort::Natural, 0, 2).photos {
            desktop.rate(&[row.id], 2).expect("the desktop changes");
        }
        let later = desktop.snapshot_json().expect("the later snapshot");
        desktop.close().expect("close");
        drop(desktop);

        let synced = sources.replace_mirror(&later).expect("the fresh snapshot swaps in");
        assert_eq!(synced.photos, 2);
        assert_eq!(sources.active(), ActiveSource::Server, "the sync does not change the chosen source");
        assert_eq!(sources.library(), library, "the mirror keeps its folder");
        let rows = sources.engine().page(&Filter::default(), Sort::Natural, 0, 2).photos;
        assert_eq!(rows.len(), 2);
        assert!(
            rows.iter().all(|photo| photo.rating == 2),
            "the reopened engine reads the new snapshot, not the rows it had in memory"
        );
    }

    /// A refused snapshot — torn JSON, or a valid one that would drop changes the mirror still
    /// holds — opens the previous mirror again, so the shell keeps reading the rows it had.
    #[test]
    fn a_refused_snapshot_leaves_the_open_server_engine_reading_the_last_mirror() {
        let fixture = Fixture::new("phone-source-sync-refused");
        fixture.jpeg("photos/trip.jpg", [190, 70, 30], 48, 48);
        fixture.jpeg("photos/sea.jpg", [30, 70, 190], 48, 48);
        let data_dir = fixture.root().join("data");
        let mut desktop = Engine::open(fixture.root().join("desktop")).expect("the desktop's library");
        scan(&mut desktop, &fixture.root().join("photos"));
        desktop.rate(&[photo(&desktop).id], 4).expect("rate");
        let first = desktop.snapshot_json().expect("snapshot");
        desktop.close().expect("close");
        drop(desktop);
        crate::mirror::write(&data_dir, &first).expect("the first mirror lands");

        let (mut sources, failure) = SourceManager::open(&data_dir, ActiveSource::Server);
        assert_eq!(failure, None);
        let refused = sources.replace_mirror("{ not a catalogue }").expect_err("torn JSON is refused");
        assert!(refused.contains("unreadable"), "the sentence names the reason: {refused}");
        assert_eq!(sources.active(), ActiveSource::Server);
        assert_eq!(sources.engine().count(&Filter::default()), 2, "the last mirror is open again");
        assert!(
            sources
                .engine()
                .page(&Filter::default(), Sort::Natural, 0, 2)
                .photos
                .iter()
                .any(|photo| photo.rating == 4),
            "the rows the refusal left are the rows the person had"
        );

        // A change made while the mirror is open sits in the mirror's log. Replacing the snapshot
        // would drop it before the computer has it, so the store refuses and the engine is opened
        // again with the change still its own.
        let id = photo(sources.engine()).id;
        sources.engine_mut().rate(&[id], 5).expect("a held change");
        let refused = sources.replace_mirror(&first).expect_err("a held change is not dropped");
        assert!(refused.contains("changes"), "the sentence names the held change: {refused}");
        assert_eq!(photo(sources.engine()).rating, 5, "the change is still the mirror's");
    }

    /// SL-J11.7's last open piece: both libraries' rows as one list, each row naming the library it
    /// came from and identifying its photograph by content key rather than by either library's id.
    /// A copy and its original carry one key, so they are one row and it says which libraries hold it.
    #[test]
    fn the_merged_timeline_holds_both_libraries_by_content_key() {
        let fixture = Fixture::new("phone-source-merge");
        fixture.jpeg("phone/copy.jpg", [190, 70, 30], 48, 48);
        fixture.jpeg("desktop/original.jpg", [190, 70, 30], 48, 48);
        fixture.jpeg("phone/only-phone.jpg", [30, 190, 70], 48, 48);
        fixture.jpeg("desktop/only-computer.jpg", [30, 70, 190], 48, 48);
        let mut phone = Engine::open(fixture.root().join("phone-library")).expect("the phone's library");
        scan(&mut phone, &fixture.root().join("phone"));
        let mut server = Engine::open(fixture.root().join("server-library")).expect("the computer's mirror");
        scan(&mut server, &fixture.root().join("desktop"));

        let mut timeline = MergedTimeline::of(&phone, &server);
        assert_eq!(timeline.len(), 3, "two libraries and one shared photograph are three rows");
        let shared = timeline
            .list()
            .iter()
            .find(|row| row.in_phone == 1 && row.in_server == 1)
            .copied()
            .expect("the copy and its original are one row");
        assert_eq!(
            (shared.in_phone, shared.in_server),
            (1, 1),
            "one copy in each library is one row saying it is in both"
        );
        assert!(shared.in_both());
        assert_eq!(shared.shown_from(), ActiveSource::Phone, "the phone's own copy needs no wire");
        assert_eq!(shared.sources(), vec![ActiveSource::Phone, ActiveSource::Server]);
        assert!(
            timeline.at(ActiveSource::Phone, shared.key).is_some(),
            "the row names this phone's own id for the photograph"
        );
        assert!(
            timeline.at(ActiveSource::Server, shared.key).is_some(),
            "and the computer's, so the row opens in either library"
        );

        // The original leaves the computer: the copy is still a row, and it is this phone's alone.
        std::fs::remove_file(fixture.root().join("desktop/original.jpg")).expect("removed");
        scan(&mut server, &fixture.root().join("desktop"));
        timeline.refresh(&phone, &server);
        assert_eq!(
            timeline.at(ActiveSource::Server, shared.key),
            None,
            "the computer no longer holds it"
        );
        assert!(timeline.at(ActiveSource::Phone, shared.key).is_some(), "the phone still does");
        let row = timeline.list().iter().find(|row| row.key == shared.key).copied().expect("the row");
        assert_eq!((row.in_phone, row.in_server), (1, 0), "one row, in one library");
        assert_eq!(
            timeline.len(),
            3,
            "the other three photographs are three rows, each in the library that holds it"
        );
    }

    /// SL-J11.7's list: each merged row carries the name and the 8×8 hint of the library it is
    /// shown from, so the page paints a photograph rather than a key. The other library is read
    /// from its folder — the page opens both catalogs without moving the one the shell reads.
    #[test]
    fn the_merged_cards_carry_the_name_and_library_a_row_is_shown_from() {
        let fixture = Fixture::new("phone-source-merge-cards");
        fixture.jpeg("phone/copy.jpg", [190, 70, 30], 48, 48);
        fixture.jpeg("desktop/original.jpg", [190, 70, 30], 48, 48);
        fixture.jpeg("phone/only-phone.jpg", [30, 190, 70], 48, 48);
        fixture.jpeg("desktop/only-computer.jpg", [30, 70, 190], 48, 48);
        let data_dir = fixture.root().join("data");
        let mut desktop = Engine::open(fixture.root().join("desktop-library")).expect("the computer's library");
        scan(&mut desktop, &fixture.root().join("desktop"));
        let snapshot = desktop.snapshot_json().expect("snapshot");
        desktop.close().expect("close");
        crate::mirror::write(&data_dir, &snapshot).expect("the mirror lands");
        let phone_dir = crate::backup::open_library(&data_dir);
        let mut phone = Engine::open(&phone_dir).expect("the phone's library");
        scan(&mut phone, &fixture.root().join("phone"));
        phone.close().expect("close");
        drop(phone);

        let (sources, failure) = SourceManager::open(&data_dir, ActiveSource::Phone);
        assert_eq!(failure, None);
        let cards = sources.merged_cards().expect("both libraries open");
        assert_eq!(cards.len(), 3, "two libraries and one shared photograph are three rows");
        let shared = cards
            .iter()
            .find(|card| card.in_phone == 1 && card.in_server == 1)
            .expect("the copy and its original are one row");
        assert_eq!(
            shared.name, "copy.jpg",
            "the phone's own copy names the row, because it is the one shown"
        );
        let computer = cards
            .iter()
            .find(|card| card.in_phone == 0 && card.in_server == 1)
            .expect("the computer's own photograph is a row");
        assert_eq!(computer.name, "only-computer.jpg", "the row is named by the library that holds it");
        assert_eq!(
            sources.active(),
            ActiveSource::Phone,
            "reading the other library for the page does not move the shell"
        );
    }
}
