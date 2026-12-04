//! Which library the shell reads, and the engine opened over it (SL-J11).
//!
//! The phone can run its whole shell on this phone's own catalog or on the paired desktop's,
//! mirrored into a folder of its own ([`crate::places::active_library_dir`]). Exactly one of them
//! is open at a time: opening the other is a swap, and the folder being left is never written by
//! it. This is the [`crate::backup::reopen`] rule — open the destination before adopting it —
//! applied to the source choice rather than to a restored library, so a switch that cannot open
//! the other library leaves the shell on the one it was reading.

use std::path::{Path, PathBuf};

use sortlens_engine::Engine;

use crate::prefs::ActiveSource;

/// The engine the shell paints, and which of the two libraries it was opened over.
///
/// The manager owns the one open catalog rather than the shell holding a bare [`Engine`], so the
/// place that decides which library is open is the place that can swap it. It opens the active
/// source's folder, never scans or writes the other, and a swap opens the destination first: a
/// folder that cannot be opened leaves the current engine and source exactly as they were.
pub struct SourceManager {
    data_dir: PathBuf,
    active: ActiveSource,
    engine: Engine,
}

impl SourceManager {
    /// Open the catalog `active` names under `data_dir`.
    ///
    /// This phone's library is the folder a verified restore adopted when one is recorded
    /// ([`crate::backup::open_library`]), so an upgrade keeps opening the restored catalog; the
    /// desktop's is the mirror's own folder, which this call creates empty when no mirror exists
    /// yet. Nothing here fills that mirror: the phase-4 sync writes it, and an empty one reads as
    /// an empty library rather than as this phone's photos.
    ///
    /// # Errors
    /// The catalog folder could not be opened; the host keeps an empty engine and says so.
    pub fn open(data_dir: &Path, active: ActiveSource) -> Result<Self, String> {
        let engine = open_engine(data_dir, active)?;
        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            active,
            engine,
        })
    }

    /// A manager whose catalog could not be opened: an empty engine, still naming the source the
    /// next launch will try again.
    #[must_use]
    pub fn empty(data_dir: &Path, active: ActiveSource) -> Self {
        Self {
            data_dir: data_dir.to_path_buf(),
            active,
            engine: Engine::new(),
        }
    }

    /// The source whose catalog is open.
    #[must_use]
    pub fn active(&self) -> ActiveSource {
        self.active
    }

    /// The folder the open source reads.
    #[must_use]
    pub fn directory(&self) -> PathBuf {
        Self::directory_of(&self.data_dir, self.active)
    }

    /// The folder `active` opens under `data_dir`: this phone's library (including a folder a
    /// verified restore adopted) or the desktop's mirror.
    #[must_use]
    pub fn directory_of(data_dir: &Path, active: ActiveSource) -> PathBuf {
        match active {
            ActiveSource::Phone => crate::backup::open_library(data_dir),
            ActiveSource::Server => crate::places::active_library_dir(data_dir, active),
        }
    }

    /// The engine the shell reads and writes.
    #[must_use]
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// The engine the shell reads and writes.
    #[must_use]
    pub fn engine_mut(&mut self) -> &mut Engine {
        &mut self.engine
    }

    /// Open `active`'s catalog and make it the one this manager owns, leaving the folder being
    /// left untouched; `Ok(false)` when that source is already open.
    ///
    /// The destination is opened before the old engine is dropped, so a folder this app cannot
    /// open is an `Err` and the shell stays on the library it was reading. A commit already
    /// flushed its records to the log, so dropping the old engine writes nothing; a clean exit
    /// still calls [`Engine::close`] on the engine that is open.
    ///
    /// # Errors
    /// `active`'s catalog could not be opened; nothing was swapped.
    pub fn swap(&mut self, active: ActiveSource) -> Result<bool, String> {
        if active == self.active {
            return Ok(false);
        }
        let engine = open_engine(&self.data_dir, active)?;
        self.engine = engine;
        self.active = active;
        Ok(true)
    }

    /// Adopt an engine the host opened itself, for the source that is active.
    ///
    /// The Backup page's verified restore and its rollback reopen a folder of this phone's, and
    /// they run on the phone's library; until phase 3's switcher gates that page by source, the
    /// engine they opened replaces the one on screen.
    pub fn replace_engine(&mut self, engine: Engine) {
        self.engine = engine;
    }
}

/// Open the catalog `active` names, as a sentence the host can show.
fn open_engine(data_dir: &Path, active: ActiveSource) -> Result<Engine, String> {
    Engine::open(SourceManager::directory_of(data_dir, active)).map_err(|error| error.to_string())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::path::{Path, PathBuf};

    use sortlens_engine::{Engine, Filter, Sort};
    use sortlens_testkit::Fixture;

    use crate::prefs::ActiveSource;

    use super::SourceManager;

    /// Scan `folder` through the engine's own command and wait for the worker.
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

    fn first_photo(engine: &Engine) -> sortlens_catalog::Photo {
        engine
            .page(&Filter::default(), Sort::Natural, 0, 1)
            .photos
            .into_iter()
            .next()
            .expect("one photo")
    }

    /// Every file under `dir`, with its bytes: the whole footprint a folder makes, so a test can
    /// say a folder was not written rather than guess from one file.
    fn footprint(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        fn walk(dir: &Path, root: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.filter_map(Result::ok) {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, root, out);
                } else if let Ok(bytes) = std::fs::read(&path) {
                    out.push((path.strip_prefix(root).expect("under the root").to_path_buf(), bytes));
                }
            }
        }
        let mut files = Vec::new();
        walk(dir, dir, &mut files);
        files.sort();
        files
    }

    /// The one rated photo of this phone's catalog, built where `SourceManager` looks for it.
    fn phone_library(data_dir: &Path, photos: &Path) {
        let mut engine = Engine::open(data_dir.join("Library")).expect("the phone's library opens");
        scan(&mut engine, photos);
        let id = first_photo(&engine).id;
        engine.rate(&[id], 5).expect("rate");
        engine.close().expect("flush");
    }

    /// Two photos in the folder the desktop's catalog is mirrored into.
    fn server_library(data_dir: &Path, photos: &Path) {
        let mut engine = Engine::open(data_dir.join("Server").join("Library")).expect("the desktop's catalog opens");
        scan(&mut engine, photos);
        engine.close().expect("flush");
    }

    #[test]
    fn the_manager_opens_the_catalog_the_active_source_names() {
        let fixture = Fixture::new("phone-sources-launch");
        fixture.jpeg("phone/one.jpg", [200, 80, 40], 32, 32);
        fixture.jpeg("desk/a.jpg", [10, 90, 150], 32, 32);
        fixture.jpeg("desk/b.jpg", [12, 100, 160], 32, 32);
        let data_dir = fixture.root();
        phone_library(data_dir, &data_dir.join("phone"));
        server_library(data_dir, &data_dir.join("desk"));

        let phone = SourceManager::open(data_dir, ActiveSource::Phone).expect("this phone's catalog");
        assert_eq!(phone.active(), ActiveSource::Phone);
        assert_eq!(phone.directory(), data_dir.join("Library"));
        assert_eq!(phone.engine().count(&Filter::default()), 1, "the phone's one photo");

        let server = SourceManager::open(data_dir, ActiveSource::Server).expect("the desktop's catalog");
        assert_eq!(server.active(), ActiveSource::Server);
        assert_eq!(server.directory(), data_dir.join("Server").join("Library"));
        assert_eq!(server.engine().count(&Filter::default()), 2, "the desktop's two photos");
    }

    #[test]
    fn swapping_sources_opens_the_other_catalog_and_leaves_the_folder_it_left_alone() {
        let fixture = Fixture::new("phone-sources-swap");
        fixture.jpeg("phone/one.jpg", [200, 80, 40], 32, 32);
        fixture.jpeg("desk/a.jpg", [10, 90, 150], 32, 32);
        fixture.jpeg("desk/b.jpg", [12, 100, 160], 32, 32);
        let data_dir = fixture.root();
        phone_library(data_dir, &data_dir.join("phone"));
        server_library(data_dir, &data_dir.join("desk"));
        let phone_before = footprint(&data_dir.join("Library"));
        let server_before = footprint(&data_dir.join("Server").join("Library"));

        let mut sources = SourceManager::open(data_dir, ActiveSource::Phone).expect("this phone's catalog");
        assert_eq!(footprint(&data_dir.join("Library")), phone_before, "opening writes nothing");
        assert!(
            sources.swap(ActiveSource::Server).expect("the desktop's catalog opens"),
            "a different source is a swap"
        );
        assert_eq!(sources.active(), ActiveSource::Server);
        assert_eq!(sources.engine().count(&Filter::default()), 2, "the desktop's two photos");
        assert_eq!(
            footprint(&data_dir.join("Library")),
            phone_before,
            "the folder the swap left is not written"
        );
        assert_eq!(
            footprint(&data_dir.join("Server").join("Library")),
            server_before,
            "reading the desktop's catalog writes nothing"
        );
        assert!(
            !sources.swap(ActiveSource::Server).expect("the same source is not reopened"),
            "the active source is already open"
        );
        assert!(sources.swap(ActiveSource::Phone).expect("this phone's catalog opens again"));
        assert_eq!(sources.engine().count(&Filter::default()), 1);
        assert_eq!(first_photo(sources.engine()).rating, 5, "the phone's own annotation came back");
        assert_eq!(
            footprint(&data_dir.join("Server").join("Library")),
            server_before,
            "the desktop's folder is untouched by the round trip"
        );
    }
}
