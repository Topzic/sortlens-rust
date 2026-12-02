//! The phone's own backup and restore, kept out of the shared settings dialog.
//!
//! The shared row asks the host to choose a file and a destination; a phone has no file dialog
//! and cannot open a second library. This module makes the phone's answer explicit: a backup is
//! written into the app's visible Documents folder (or its private Backups folder off iOS), and a
//! restore always unpacks into a fresh sibling folder, never into the open catalog. The file is the
//! catalog crate's one format, read and checked before a byte is written, so the desktop and the
//! phone back each other up.

use std::path::{Path, PathBuf};

use sortlens_engine::Engine;

/// The name a backup is written under in its folder.
pub const FILE_NAME: &str = "sortlens-library.backup";

/// A backup this call wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupReport {
    /// The file on disk.
    pub path: PathBuf,
    /// How many catalog files it carries.
    pub files: usize,
}

/// A library this call unpacked from a backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreReport {
    /// The backup that was read.
    pub source: PathBuf,
    /// The separate folder it was unpacked into.
    pub directory: PathBuf,
    /// How many catalog files it wrote.
    pub files: usize,
}

/// The folder a phone writes backups into.
#[must_use]
pub fn folder(data_dir: &Path) -> PathBuf {
    #[cfg(target_os = "ios")]
    {
        let _ = data_dir;
        crate::places::documents_dir()
    }
    #[cfg(not(target_os = "ios"))]
    {
        data_dir.join("Backups")
    }
}

/// Seconds since the epoch, or zero when the clock cannot say.
fn now_stamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or_default()
}

/// The directory name a restore unpacks into: beside its backup, never over one.
fn restored_name(stamp: u64) -> String {
    format!("Restored {stamp}")
}

/// Write a fresh backup without replacing an earlier one.
///
/// The catalog is flushed by `Engine::export_backup` before the archive is read, so the file
/// matches the frame that asked for it. Each backup lands under a name of its own, so a second
/// one never overwrites the first: a backup a tap replaced would be no backup at all.
pub fn export(engine: &mut Engine, folder: &Path) -> Result<BackupReport, String> {
    std::fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let stamp = now_stamp();
    let mut path = folder.join(format!("{stamp}-{FILE_NAME}"));
    let mut attempt = 1;
    while path.exists() {
        path = folder.join(format!("{stamp}-{attempt}-{FILE_NAME}"));
        attempt += 1;
    }
    let files = engine.export_backup(&path).map_err(|error| error.to_string())?;
    Ok(BackupReport { path, files })
}

/// The newest backup the folder holds, if any.
#[must_use]
pub fn latest(folder: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(folder).ok()?;
    entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.ends_with(FILE_NAME) && !name.ends_with(".tmp"))
        })
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .max_by(|a, b| {
            // The modification time orders them; ties fall back to the whole name, so the
            // later `-1-` file of one second still beats the bare one.
            let key = |entry: &std::fs::DirEntry| {
                let modified = entry.metadata().and_then(|meta| meta.modified()).ok();
                (modified, entry.file_name())
            };
            key(a).cmp(&key(b))
        })
        .map(|entry| entry.path())
}

/// Unpack one backup into a new folder beside it.
///
/// The open library is never written: a backup older than the current state would quietly undo
/// work, which is why the desktop unpacks into a folder of the person's choosing and this keeps
/// the same rule without a picker by using a folder of its own beside the backup.
pub fn restore(source: &Path, folder: &Path) -> Result<RestoreReport, String> {
    std::fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let stamp = now_stamp();
    let mut directory = folder.join(restored_name(stamp));
    let mut attempt = 1;
    while directory.exists() {
        directory = folder.join(format!("{} ({attempt})", restored_name(stamp)));
        attempt += 1;
    }
    let files = Engine::import_backup(source, &directory).map_err(|error| error.to_string())?;
    Ok(RestoreReport {
        source: source.to_path_buf(),
        directory,
        files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sortlens_engine::{Filter, Sort};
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
            .page(&Filter::default(), Sort::Natural, 0, 1)
            .photos
            .into_iter()
            .next()
            .expect("one photo")
    }

    #[test]
    fn a_backup_is_a_new_file_each_time_in_the_phones_folder() {
        let fixture = Fixture::new("phone-backup-files");
        fixture.jpeg("photos/trip.jpg", [20, 90, 150], 48, 48);
        let documents = fixture.root().join("Documents");
        let mut engine = Engine::open(fixture.root().join("library")).expect("library opens");
        scan(&mut engine, &fixture.root().join("photos"));
        engine.rate(&[photo(&engine).id], 4).expect("rate");

        let first = export(&mut engine, &documents).expect("first backup");
        let first_bytes = std::fs::read(&first.path).expect("first backup reads");
        let second = export(&mut engine, &documents).expect("second backup");

        assert!(first.path.starts_with(&documents), "the phone's visible folder holds it");
        assert!(
            first
                .path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(FILE_NAME))
        );
        assert_ne!(first.path, second.path, "a second backup never replaces the first");
        assert_eq!(std::fs::read(&first.path).expect("first still reads"), first_bytes);
        assert!(first.files >= 1 && second.files >= 1);
        assert_eq!(latest(&documents), Some(second.path));
    }

    #[test]
    fn a_restore_unpacks_beside_the_library_and_leaves_the_open_catalog_alone() {
        let fixture = Fixture::new("phone-restore");
        fixture.jpeg("photos/trip.jpg", [190, 70, 30], 48, 48);
        let documents = fixture.root().join("Documents");
        let mut engine = Engine::open(fixture.root().join("library")).expect("library opens");
        scan(&mut engine, &fixture.root().join("photos"));
        let id = photo(&engine).id;
        engine.rate(&[id], 4).expect("rate the backed-up state");
        export(&mut engine, &documents).expect("backup");

        engine.rate(&[id], 1).expect("change after the backup");
        let source = latest(&documents).expect("a backup to restore");
        let restored = restore(&source, &documents).expect("restore");

        assert!(restored.directory.starts_with(&documents));
        assert_ne!(restored.directory, fixture.root().join("library"));
        assert_eq!(photo(&engine).rating, 1, "the open library was not rewritten");
        let opened = Engine::open(&restored.directory).expect("restored library opens");
        assert_eq!(photo(&opened).rating, 4, "the backup's decision came back");
        assert_eq!(opened.count(&Filter::default()), 1);

        let again = restore(&source, &documents).expect("a second restore");
        assert_ne!(again.directory, restored.directory, "each restore gets its own folder");
    }
}
