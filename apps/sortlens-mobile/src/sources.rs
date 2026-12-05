//! Which catalog the phone's shell reads, and the swap between its two libraries (SL-J11).
//!
//! The shell's grid, search, albums, collections, keywords, cull and viewer all read one
//! [`Engine`], so the source question is answered here rather than in `crates/ui`: a swap replaces
//! the engine the shell is handed, and no screen learns which library it is looking at.

use std::path::{Path, PathBuf};

use craft_settings::SettingsStore;
use sortlens_engine::Engine;

use crate::prefs::{ActiveSource, LibrarySource, PhonePrefs};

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

/// Why a Settings choice did not move the open catalog (SL-J11).
///
/// The two refusals are different sentences because they ask for different things: one for a
/// pairing, the other for a folder this app can read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChoiceError {
    /// The mode names a computer this phone has not paired with.
    Unpaired,
    /// The catalog the choice names could not be opened, as the engine's own sentence.
    Open(String),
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

    /// Apply a choice made in Settings (SL-J11): open the catalog the mode and open-source name,
    /// and only once it opened, write the choice.
    ///
    /// A mode that names the computer asks for a pairing first: an unpaired phone's file says its
    /// own library and stays there, whatever ids a later build left behind. The order matters the
    /// same way it does in [`Self::switch`] — the file never names a catalog that would not open,
    /// so a refusal leaves the engine and the recorded choice together, and a tap that failed is
    /// not replayed as a broken launch after a restart.
    pub fn choose(
        &mut self,
        store: &mut SettingsStore<PhonePrefs>,
        mode: LibrarySource,
        active: ActiveSource,
    ) -> Result<SwitchReport, ChoiceError> {
        if mode.reads_server() && !store.get().desktop.paired() {
            return Err(ChoiceError::Unpaired);
        }
        // A mode that reads only one catalog opens that one, whatever the row under it said; `Both`
        // keeps the requested source.
        let target = match mode {
            LibrarySource::Phone => ActiveSource::Phone,
            LibrarySource::Server => ActiveSource::Server,
            LibrarySource::Both => active,
        };
        let report = self.switch(target).map_err(ChoiceError::Open)?;
        let stored = store.get().sources.clone();
        if stored.library != mode.id() || stored.active != target.id() {
            store.update(|prefs| {
                prefs.sources.library = mode.id().to_owned();
                prefs.sources.active = target.id().to_owned();
            });
            // A write that fails is not the choice's failure: the catalog is open and the settings
            // store retries on its own tick, so the person's tap stands either way.
            let _ = store.flush();
        }
        Ok(report)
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
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use sortlens_engine::{Engine, Filter, Sort};
    use sortlens_testkit::Fixture;

    use super::{ChoiceError, SourceManager};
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

    /// A Settings choice opens the catalog it names before the file records it (SL-J11): a folder
    /// this app cannot open is a refusal that leaves the engine, the mode and the recorded active
    /// source where they were, and a phone with no paired desktop cannot choose one at all.
    #[test]
    fn a_settings_choice_opens_the_target_before_the_file_records_it() {
        use crate::prefs;

        let fixture = Fixture::new("phone-source-choice");
        let data_dir = fixture.root().join("data");
        std::fs::create_dir_all(&data_dir).expect("data dir");
        let (mut store, _) = prefs::open(&data_dir);
        store.update(|prefs| {
            prefs.desktop.host = "192.0.2.10".into();
            prefs.desktop.port = 7123;
            prefs.sources.library = LibrarySource::Both.id().into();
            prefs.sources.active = ActiveSource::Phone.id().into();
        });
        store.flush().expect("the settings file is writable");
        let (mut sources, failure) = SourceManager::open(&data_dir, ActiveSource::Phone);
        assert_eq!(failure, None, "this phone's own catalog opens");

        let report = sources
            .choose(&mut store, LibrarySource::Both, ActiveSource::Server)
            .expect("the desktop's mirror opens");
        assert!(report.reopened, "the swap opened the catalog it was asked for");
        assert_eq!(sources.active(), ActiveSource::Server);
        assert_eq!(store.get().library_source(), LibrarySource::Both);
        assert_eq!(store.get().active_source(), ActiveSource::Server);
        let (reopened, report) = prefs::open(&data_dir);
        assert!(!report.has_problems());
        assert_eq!(
            reopened.get().library_source(),
            LibrarySource::Both,
            "the file is what the next launch reads"
        );
        assert_eq!(reopened.get().active_source(), ActiveSource::Server);
        drop(reopened);

        // A folder this app cannot open is a refusal before anything is written: the file still
        // names the catalog that is open.
        let server = crate::places::active_library_dir(&data_dir, ActiveSource::Server);
        sources
            .choose(&mut store, LibrarySource::Both, ActiveSource::Phone)
            .expect("this phone's catalog opens again");
        std::fs::remove_dir_all(&server).expect("the mirror folder is disposable");
        std::fs::write(&server, b"not a folder").expect("a file where the catalog was");
        let refused = sources
            .choose(&mut store, LibrarySource::Both, ActiveSource::Server)
            .expect_err("no catalog opens at a file");
        assert!(matches!(refused, ChoiceError::Open(_)), "the engine's own refusal: {refused:?}");
        assert_eq!(sources.active(), ActiveSource::Phone);
        assert_eq!(
            store.get().active_source(),
            ActiveSource::Phone,
            "a refused open never moves the recorded source"
        );
        std::fs::remove_file(&server).expect("the file is removed");
        std::fs::create_dir_all(&server).expect("the folder returns");

        // The desktop is forgotten: a choice that names it is refused before any folder is touched.
        store.update(|prefs| prefs.desktop = crate::prefs::DesktopPrefs::default());
        let refused = sources
            .choose(&mut store, LibrarySource::Server, ActiveSource::Server)
            .expect_err("this phone has no computer");
        assert_eq!(refused, ChoiceError::Unpaired);
        assert_eq!(sources.active(), ActiveSource::Phone);
        assert_eq!(
            store.get().library_source(),
            LibrarySource::Phone,
            "an unpaired file reads as this phone's library, whatever the ids say"
        );
    }
}
