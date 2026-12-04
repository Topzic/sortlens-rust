//! Which catalog the shell reads, and the swap between the phone's two libraries (SL-J11).

use std::path::{Path, PathBuf};

use sortlens_engine::Engine;

use crate::prefs::ActiveSource;

/// The folder one library source's catalog lives in.
#[must_use]
pub fn catalog_dir(data_dir: &Path, source: ActiveSource) -> PathBuf {
    match source {
        // This phone's library is the folder a verified restore adopted when one is recorded, which
        // is the folder the build opened before the choice existed: asking `places` alone would open
        // an empty catalog beside a restored one.
        ActiveSource::Phone => crate::backup::open_library(data_dir),
        ActiveSource::Server => crate::places::active_library_dir(data_dir, ActiveSource::Server),
    }
}

/// The one catalog the shell reads, and the way the choice changes it.
///
/// The shell's grid, search, albums, cull and viewer all read this engine, so the source question
/// is answered here rather than in `crates/ui`: a swap replaces the engine the shell hands every
/// frame, and nothing above it learns which library it is looking at.
pub struct SourceManager {
    engine: Engine,
    active: ActiveSource,
    /// The folder the open catalog lives in, so a swap can name the one it leaves.
    library: PathBuf,
    /// The app's private directory, kept so `switch` needs no path from its caller.
    data_dir: PathBuf,
}

/// What one swap did: the catalog left, and the one opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchReport {
    /// The source the shell read before the call.
    pub from: ActiveSource,
    /// The folder that catalog lives in; it is not written by the swap.
    pub from_library: PathBuf,
    /// The source the shell reads after the call.
    pub to: ActiveSource,
    /// The folder the opened catalog lives in.
    pub library: PathBuf,
    /// Whether a catalog was opened: switching to the source already open answers `false`.
    pub reopened: bool,
}

impl SourceManager {
    /// Open the catalog the active source names, with the reason when it could not be read.
    ///
    /// A folder this app cannot open is a sentence and an empty engine, the answer a launch has
    /// always given: the app still opens, and Settings can say what went wrong.
    pub fn open(data_dir: &Path, active: ActiveSource) -> (Self, Option<String>) {
        let library = catalog_dir(data_dir, active);
        let (engine, failure) = match Engine::open(&library) {
            Ok(engine) => (engine, None),
            Err(error) => (Engine::new(), Some(error.to_string())),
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
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// The engine on the open catalog, for the writes the host itself makes.
    pub fn engine_mut(&mut self) -> &mut Engine {
        &mut self.engine
    }

    /// Which source the open catalog belongs to.
    pub fn active(&self) -> ActiveSource {
        self.active
    }

    /// The folder the open catalog lives in.
    pub fn library(&self) -> &Path {
        &self.library
    }

    /// Read the other library instead.
    ///
    /// The target catalog is opened *before* it is adopted, the rule `backup::reopen` keeps: a
    /// folder this app cannot read answers `Err` and leaves the open engine, the active source and
    /// the recorded folder exactly as they were. Opening the target is the only write a swap makes —
    /// the catalog being left is never written — so its cursors, culls and held edits are the ones
    /// the person left there.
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

    /// Make a library a restore just opened the one the shell reads.
    ///
    /// A verified restore replaces this phone's catalog with an unpacked folder; the shell has to
    /// read that folder on the frame it is adopted, so the engine the restore opened becomes the
    /// open one and this phone's source is the one the shell reads. The restored folder is re-read
    /// from the record `adopt` wrote, so the path is the one the next launch opens.
    pub fn adopt_phone_library(&mut self, engine: Engine) {
        self.engine = engine;
        self.active = ActiveSource::Phone;
        self.library = catalog_dir(&self.data_dir, ActiveSource::Phone);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sortlens_engine::{Engine, Filter};
    use sortlens_testkit::Fixture;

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
            .page(&Filter::default(), sortlens_engine::Sort::Natural, 0, 1)
            .photos
            .into_iter()
            .next()
            .expect("one photo")
    }

    #[test]
    fn the_launch_opens_the_catalog_the_active_source_names() {
        let fixture = Fixture::new("phone-source-launch");
        let data_dir = fixture.root().join("data");

        let (phone, failure) = SourceManager::open(&data_dir, ActiveSource::Phone);
        assert_eq!(failure, None, "this phone's catalog opens on a fresh install");
        assert_eq!(phone.active(), ActiveSource::Phone);
        assert_eq!(phone.library(), catalog_dir(&data_dir, ActiveSource::Phone));

        let (server, failure) = SourceManager::open(&data_dir, ActiveSource::Server);
        assert_eq!(failure, None, "the desktop's own catalog opens");
        assert_eq!(server.active(), ActiveSource::Server);
        assert_eq!(server.library(), crate::places::active_library_dir(&data_dir, ActiveSource::Server));
        assert!(
            !server.library().starts_with(phone.library()),
            "the desktop's mirror is never inside this phone's library"
        );
    }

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

        let to_server = sources.switch(ActiveSource::Server).expect("the desktop's catalog opens");
        assert!(to_server.reopened, "a swap to the other source reopens a catalog");
        assert_eq!(to_server.from, ActiveSource::Phone);
        assert_eq!(to_server.to, ActiveSource::Server);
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
        // `Server` is a file here, so the catalog a mirror would live in cannot be created.
        std::fs::write(data_dir.join("Server"), b"not a folder").expect("write");

        let refused = sources.switch(ActiveSource::Server).expect_err("no catalog can open there");
        assert!(refused.contains("Library"), "the sentence names the folder: {refused}");
        assert_eq!(sources.active(), ActiveSource::Phone, "a refused swap changes nothing");
        assert_eq!(sources.library(), crate::places::library_dir(&data_dir));
        assert_eq!(photo(sources.engine()).rating, 5, "the engine in hand is still this phone's");
    }

    /// Every file under `dir` as its relative name and bytes, so a swap can say whether it wrote.
    fn fingerprint(dir: &Path) -> Vec<(String, Vec<u8>)> {
        let mut files = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(next) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&next) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if let Ok(bytes) = std::fs::read(&path) {
                    let name = path.strip_prefix(dir).unwrap_or(&path).to_string_lossy().into_owned();
                    files.push((name, bytes));
                }
            }
        }
        files.sort();
        files
    }
}
