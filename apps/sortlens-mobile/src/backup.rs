//! The phone's own backup and restore, kept out of the shared settings dialog.
//!
//! The shared row asks the host to choose a file and a destination; a phone has no file dialog
//! and cannot open a second library. This module makes the phone's answer explicit: a backup is
//! written into the app's visible Documents folder (or its private Backups folder off iOS), and a
//! restore always unpacks into a fresh sibling folder, never into the open catalog. A verified
//! restore is then adopted as the phone's library — the folder it unpacked is the one the next
//! launch opens — and the library that was open stays where it is, recorded as the rollback
//! folder; nothing this module does writes the open catalog. The file is the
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

/// The order a backup's name records: the second it was taken, then which of that second's
/// archives it is (the bare name is the first, `-1-` the second). `None` for a name the scheme does
/// not know, which sorts with the oldest rather than spoiling the order for the rest.
fn taken_by(name: &str) -> Option<(u64, u32)> {
    let rest = name.strip_suffix(FILE_NAME)?.strip_suffix('-')?;
    let (stamp, attempt) = match rest.split_once('-') {
        Some((stamp, attempt)) => (stamp, attempt.parse().ok()?),
        None => (rest, 0),
    };
    Some((stamp.parse().ok()?, attempt))
}

/// The newest backup the folder holds that verifies, or why the newest one does not.
///
/// A restore reads this rather than the newest name on disk: an archive that fails the catalog
/// format's own CRC32 check is not a backup, and an older archive that verifies is worth more than
/// a newer one that cannot be read. A folder whose newest archive is damaged and whose older ones
/// are not restores the older one; a folder whose every archive is damaged names the newest damage
/// instead of unpacking a byte. A folder that is absent or holds no archive is `Ok(None)`.
pub fn latest(folder: &Path) -> Result<Option<PathBuf>, String> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Ok(None);
    };
    let mut candidates: Vec<std::fs::DirEntry> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.ends_with(FILE_NAME) && !name.ends_with(".tmp"))
        })
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .collect();
    // Newest first: the modification time, then the order the name records. A folder's clock can be
    // coarser than the names it holds — the Windows runner dated both archives of one second alike —
    // and a plain name compare puts the bare `S` above the later `S-1`, restoring the archive the
    // second export moved past. The name's own numbers keep the second one second.
    candidates.sort_by(|a, b| {
        let key = |entry: &std::fs::DirEntry| {
            let modified = entry.metadata().and_then(|meta| meta.modified()).ok();
            let name = entry.file_name();
            (modified, name.to_str().and_then(taken_by), name)
        };
        key(b).cmp(&key(a))
    });
    let mut damaged = None;
    for entry in candidates {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(bytes) = std::fs::read(&path) else {
            damaged.get_or_insert_with(|| format!("{name}: the backup could not be read"));
            continue;
        };
        match sortlens_catalog::backup::read(&bytes) {
            Ok(_) => return Ok(Some(path)),
            Err(error) => {
                damaged.get_or_insert_with(|| format!("{name}: {error}"));
            }
        }
    }
    match damaged {
        Some(message) => Err(message),
        None => Ok(None),
    }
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

/// The file the phone records the library it opens in, beside the settings and never inside a
/// library.
const OPEN_FILE: &str = "open_library";

/// The name a save writes first, renamed over the choice once the whole path is on disk.
const OPEN_TEMP: &str = "open_library.tmp";

/// The file naming the folder a restore replaced: the person's previous library, kept in place.
const ROLLBACK_FILE: &str = "rollback_library";

/// The name a save writes first, renamed over the rollback once the whole path is on disk.
const ROLLBACK_TEMP: &str = "rollback_library.tmp";

/// A library a verified restore adopted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdoptReport {
    /// The folder this phone opens from now on.
    pub library: PathBuf,
    /// The folder the previous library stays in, untouched.
    pub rollback: PathBuf,
}

/// The library this phone opens: the folder a verified restore adopted, or the app's own catalog
/// directory when nothing was adopted or the adopted folder is gone.
///
/// A recorded folder that no longer exists is no library to open: one the person deleted in Files
/// falls back to the app's own folder rather than refusing to launch.
#[must_use]
pub fn open_library(data_dir: &Path) -> PathBuf {
    read_path(data_dir, OPEN_FILE).unwrap_or_else(|| crate::places::library_dir(data_dir))
}

/// The folder the open library replaced, kept as its own rollback, or `None` when no restore has
/// adopted one.
#[must_use]
pub fn rollback(data_dir: &Path) -> Option<PathBuf> {
    read_path(data_dir, ROLLBACK_FILE)
}

/// Adopt a restored folder as this phone's library, recording the one it replaces as the rollback.
///
/// A verified restore unpacks beside the archive; this is what makes that folder the one the next
/// launch opens, measured after `Engine::open` has proved it reads. The previous library is never
/// written or moved: its path is recorded, so the person can be offered it back as the rollback
/// without a second copy of anyone's catalog. Both paths are kept relative to the app container
/// when they live under it, so an install that moves the container still finds them.
pub fn adopt(data_dir: &Path, restored: &Path) -> Result<AdoptReport, String> {
    if !restored.is_dir() {
        return Err(format!("{}: the restored library is gone", restored.display()));
    }
    let previous = open_library(data_dir);
    // The rollback is written first: a choice that landed without one would open a library the
    // person cannot leave, and a rollback without the choice still names the library in hand.
    write_path(data_dir, ROLLBACK_FILE, ROLLBACK_TEMP, &previous)
        .map_err(|error| format!("{}: {error}", data_dir.join(ROLLBACK_FILE).display()))?;
    write_path(data_dir, OPEN_FILE, OPEN_TEMP, restored).map_err(|error| format!("{}: {error}", data_dir.join(OPEN_FILE).display()))?;
    Ok(AdoptReport {
        library: restored.to_path_buf(),
        rollback: previous,
    })
}

/// Reopen the recorded rollback folder as the library again and record the folder being left as the
/// next rollback: the other direction of `restore` + `adopt`, and neither folder is written.
///
/// The record is re-read here rather than handed in, so a folder deleted in Files since the last
/// frame answers `None` instead of opening nothing; the folder is opened before the record is
/// rewritten, the rule `adopt` keeps. `Ok(None)` is no record to reopen; `Err` is a recorded folder
/// this app cannot open, which leaves both the record and the open library alone.
pub fn reopen(data_dir: &Path) -> Result<Option<ReopenReport>, String> {
    let Some(folder) = rollback(data_dir) else {
        return Ok(None);
    };
    let engine = Engine::open(&folder).map_err(|error| error.to_string())?;
    let adopted = adopt(data_dir, &folder)?;
    Ok(Some(ReopenReport { engine, adopted }))
}

/// A library reopened from the rollback record, with the folder being left as the new rollback.
pub struct ReopenReport {
    /// The engine on the reopened library: the host swaps its own for this one, so the folder is
    /// opened before the record is rewritten.
    pub engine: Engine,
    /// The reopened folder and the folder it replaced, the same report `adopt` answers.
    pub adopted: AdoptReport,
}

/// The engine holds live image state that prints nothing a test reads; the folders do.
impl std::fmt::Debug for ReopenReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReopenReport")
            .field("adopted", &self.adopted)
            .finish_non_exhaustive()
    }
}

/// A path as it is written into the phone's own directory: relative to the app container when it
/// lives under it, so the container the OS moves takes the record with it.
fn stored_path(data_dir: &Path, path: &Path) -> String {
    if let Some(container) = crate::places::app_container(data_dir)
        && let Ok(relative) = path.strip_prefix(&container)
    {
        return relative.to_string_lossy().into_owned();
    }
    path.to_string_lossy().into_owned()
}

/// The path a record holds, resolved against the container when it is relative, and only when the
/// folder it names still exists: a restored library deleted in Files is not opened.
fn read_path(data_dir: &Path, file: &str) -> Option<PathBuf> {
    let text = std::fs::read_to_string(data_dir.join(file)).ok()?;
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let path = PathBuf::from(text);
    let path = if path.is_absolute() {
        path
    } else {
        crate::places::app_container(data_dir)?.join(path)
    };
    path.is_dir().then_some(path)
}

/// Write one record atomically: a write that fails or is cut short leaves the previous one in
/// place rather than half a path.
fn write_path(data_dir: &Path, file: &str, temporary: &str, path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let temporary = data_dir.join(temporary);
    std::fs::write(&temporary, format!("{}\n", stored_path(data_dir, path)))?;
    match std::fs::rename(&temporary, data_dir.join(file)) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = std::fs::remove_file(&temporary);
            Err(error)
        }
    }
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
        assert_eq!(latest(&documents).expect("read"), Some(second.path));
    }

    /// A folder's clock can be coarser than a tap. The Windows runner dated both archives of one
    /// second identically, and the tie-break then called the bare name newer than the `-1-` one, so
    /// a restore would open the archive the second export had already moved past. The name records
    /// the order, so a tie on the clock still restores the later backup.
    #[test]
    fn a_filesystem_clock_tie_still_restores_the_later_backup() {
        let fixture = Fixture::new("phone-backup-clock-tie");
        fixture.jpeg("photos/trip.jpg", [20, 90, 150], 48, 48);
        let documents = fixture.root().join("Documents");
        let mut engine = Engine::open(fixture.root().join("library")).expect("library opens");
        scan(&mut engine, &fixture.root().join("photos"));

        // Two archives of one second, as a folder that dates them alike leaves them, so only the
        // name can tell a restore which one came second.
        let bare = export(&mut engine, &documents).expect("first backup").path;
        let stamp = bare.file_name().expect("a name").to_string_lossy().into_owned();
        let stamp = stamp.strip_suffix(FILE_NAME).expect("the backup name").trim_end_matches('-');
        let later = documents.join(format!("{stamp}-1-{FILE_NAME}"));
        std::fs::copy(&bare, &later).expect("the second archive");
        let taken = std::time::SystemTime::now();
        for path in [&bare, &later] {
            std::fs::File::options()
                .write(true)
                .open(path)
                .expect("the archive opens")
                .set_modified(taken)
                .expect("the clock is set");
        }

        assert_eq!(latest(&documents).expect("read"), Some(later), "the later name restores");
    }

    /// Rewrite one archive's first carried file so its CRC32 no longer matches, as a truncated
    /// copy or a hand-edited file would.
    fn damage(path: &Path) {
        let bytes = std::fs::read(path).expect("an archive to damage");
        let mut value: serde_json::Value = serde_json::from_slice(&bytes).expect("the archive is json");
        let text = value["files"][0]["text"].as_str().expect("one carried file").to_string();
        value["files"][0]["text"] = serde_json::Value::String(format!("{text} "));
        std::fs::write(path, serde_json::to_vec_pretty(&value).expect("encode")).expect("write");
    }

    #[test]
    fn a_damaged_newest_backup_does_not_hide_the_older_verified_one() {
        let fixture = Fixture::new("phone-latest-verified");
        fixture.jpeg("photos/trip.jpg", [20, 90, 150], 48, 48);
        let documents = fixture.root().join("Documents");
        let mut engine = Engine::open(fixture.root().join("library")).expect("library opens");
        scan(&mut engine, &fixture.root().join("photos"));
        let first = export(&mut engine, &documents).expect("first backup");
        let second = export(&mut engine, &documents).expect("second backup");
        assert_ne!(first.path, second.path, "two backups");
        damage(&second.path);

        // The newest archive cannot be read, so the restore takes the older one that verifies
        // rather than refusing a person the backup the folder still holds.
        let source = latest(&documents).expect("the folder is read").expect("a backup to restore");
        assert_eq!(source, first.path, "the newest archive that verifies, not the newest on disk");
        let restored = restore(&source, &documents).expect("the verified backup restores");
        let opened = Engine::open(&restored.directory).expect("the restored library opens");
        assert_eq!(opened.count(&Filter::default()), 1, "the older backup's library came back");
        assert!(second.path.exists(), "a damaged archive is left where the person put it");
    }

    #[test]
    fn a_folder_whose_only_backup_is_damaged_names_it_and_unpacks_nothing() {
        let fixture = Fixture::new("phone-damaged-only");
        fixture.jpeg("photos/trip.jpg", [20, 90, 150], 48, 48);
        let documents = fixture.root().join("Documents");
        let mut engine = Engine::open(fixture.root().join("library")).expect("library opens");
        scan(&mut engine, &fixture.root().join("photos"));
        let only = export(&mut engine, &documents).expect("backup");
        damage(&only.path);

        let error = latest(&documents).expect_err("no backup verifies");
        assert!(
            error.to_string().contains("checksum") || error.to_string().contains("Sortlens backup"),
            "the sentence names why: {error}"
        );
        let restored: Vec<String> = std::fs::read_dir(&documents)
            .expect("the folder lists")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with("Restored "))
            .collect();
        assert!(restored.is_empty(), "nothing was unpacked: {restored:?}");
    }

    #[test]
    fn a_folder_with_no_backup_at_all_is_not_an_error() {
        let fixture = Fixture::new("phone-no-backup");
        let documents = fixture.root().join("Documents");
        assert_eq!(latest(&documents).expect("an absent folder is quiet"), None);
        std::fs::create_dir_all(&documents).expect("the folder exists");
        assert_eq!(latest(&documents).expect("an empty folder is quiet"), None);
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
        let source = latest(&documents).expect("read").expect("a backup to restore");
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

    #[test]
    fn a_verified_restore_opens_as_the_library_and_keeps_the_previous_as_its_rollback() {
        let fixture = Fixture::new("phone-adopt-restore");
        fixture.jpeg("photos/trip.jpg", [190, 70, 30], 48, 48);
        let data_dir = fixture.root().join("data");
        let library = crate::places::library_dir(&data_dir);
        let backups = folder(&data_dir);
        let mut engine = Engine::open(&library).expect("library opens");
        scan(&mut engine, &fixture.root().join("photos"));
        let id = photo(&engine).id;
        engine.rate(&[id], 4).expect("rate the backed-up state");
        export(&mut engine, &backups).expect("backup");
        engine.rate(&[id], 1).expect("change after the backup");

        assert_eq!(open_library(&data_dir), library, "nothing is adopted yet");
        let source = latest(&backups).expect("read").expect("a backup to restore");
        let restored = restore(&source, &backups).expect("restore");
        let adopted = adopt(&data_dir, &restored.directory).expect("the restored folder is adopted");

        assert_eq!(adopted.library, restored.directory);
        assert_eq!(adopted.rollback, library, "the library that was open is the rollback");
        assert_eq!(
            open_library(&data_dir),
            restored.directory,
            "the next launch opens the restored folder"
        );
        assert_eq!(
            rollback(&data_dir).as_ref(),
            Some(&library),
            "the previous folder stays the rollback"
        );
        let opened = Engine::open(open_library(&data_dir)).expect("the adopted library opens");
        assert_eq!(photo(&opened).rating, 4, "the backup's decision came back");
        let kept = Engine::open(rollback(&data_dir).expect("a rollback folder")).expect("the rollback opens");
        assert_eq!(photo(&kept).rating, 1, "the previous library was not written");
    }

    /// The Backup page's way back: reopening the rollback folder makes the folder just left the next
    /// rollback, and a second tap walks back to the restored library, writing neither folder.
    ///
    /// A restore keeps the library it replaced as the rollback; without a way back, a restore that
    /// opened the wrong backup would leave the person in a folder they did not choose. The record is
    /// re-read on each tap, so the swap is the same calls in the other direction rather than a second
    /// record, and neither library is written: the reopened engine answers the other folder's state.
    #[test]
    fn reopening_the_rollback_folder_walks_both_libraries_without_writing_either() {
        let fixture = Fixture::new("phone-reopen-both");
        fixture.jpeg("photos/trip.jpg", [190, 70, 30], 48, 48);
        let data_dir = fixture.root().join("data");
        let library = crate::places::library_dir(&data_dir);
        let backups = folder(&data_dir);
        let mut engine = Engine::open(&library).expect("library opens");
        scan(&mut engine, &fixture.root().join("photos"));
        let id = photo(&engine).id;
        engine.rate(&[id], 4).expect("rate the backed-up state");
        export(&mut engine, &backups).expect("backup");
        engine.rate(&[id], 1).expect("change after the backup");

        let source = latest(&backups).expect("read").expect("a backup to restore");
        let restored = restore(&source, &backups).expect("restore into a separate folder");
        adopt(&data_dir, &restored.directory).expect("the restored folder is adopted");
        assert_eq!(open_library(&data_dir), restored.directory);
        assert_eq!(rollback(&data_dir), Some(library.clone()));

        let first = reopen(&data_dir).expect("read").expect("a rollback folder to reopen");
        assert_eq!(first.adopted.library, library, "the rollback folder is the library again");
        assert_eq!(
            first.adopted.rollback, restored.directory,
            "the folder just left is the next rollback"
        );
        assert_eq!(
            photo(&first.engine).rating,
            1,
            "the reopened library kept the change made after the backup"
        );
        assert_eq!(open_library(&data_dir), library, "the next launch opens the reopened folder");
        assert_eq!(rollback(&data_dir), Some(restored.directory.clone()));

        let second = reopen(&data_dir).expect("read").expect("a rollback folder to reopen");
        assert_eq!(
            second.adopted.library, restored.directory,
            "a second tap walks back to the restored folder"
        );
        assert_eq!(
            photo(&second.engine).rating,
            4,
            "the restored library still holds the backup's decision"
        );
        assert_eq!(open_library(&data_dir), restored.directory);
        assert_eq!(rollback(&data_dir), Some(library.clone()));

        // Neither folder was written by the two swaps: each still answers its own decision.
        let left = Engine::open(&library).expect("the folder just left opens");
        assert_eq!(photo(&left).rating, 1, "reopening wrote neither folder");
        let kept = Engine::open(&restored.directory).expect("the restored folder opens");
        assert_eq!(photo(&kept).rating, 4, "the restored folder kept its own decision");
    }

    #[test]
    fn reopening_without_a_record_is_nothing_and_records_nothing() {
        let fixture = Fixture::new("phone-reopen-none");
        let data_dir = fixture.root().join("data");
        assert!(reopen(&data_dir).expect("read").is_none(), "no record is nothing to reopen");
        assert_eq!(open_library(&data_dir), crate::places::library_dir(&data_dir), "no choice was made");
        assert_eq!(rollback(&data_dir), None, "no rollback was recorded");
    }

    #[test]
    fn a_recorded_library_survives_the_app_container_moving() {
        let fixture = Fixture::new("phone-adopt-container");
        let container = fixture.root().join("Containers/Data/Application/AAAA");
        let data_dir = container.join("Library/Application Support/Sortlens");
        std::fs::create_dir_all(&data_dir).expect("the container exists");
        // The app opened its own library before the restore, so the folder exists to be recorded.
        std::fs::create_dir_all(crate::places::library_dir(&data_dir)).expect("the previous library exists");
        let restored = folder(&data_dir).join("Restored 1796349664");
        std::fs::create_dir_all(&restored).expect("the restored folder exists");
        adopt(&data_dir, &restored).expect("adopt");

        let moved = fixture.root().join("Containers/Data/Application/BBBB");
        std::fs::rename(&container, &moved).expect("the container moves");
        let moved_data = moved.join("Library/Application Support/Sortlens");

        assert_eq!(
            open_library(&moved_data),
            folder(&moved_data).join("Restored 1796349664"),
            "the record followed the container it was written in"
        );
        let record = std::fs::read_to_string(moved_data.join(OPEN_FILE)).expect("the record reads");
        assert!(!record.contains("AAAA"), "no path from the old container is kept: {record:?}");
        assert_eq!(
            rollback(&moved_data),
            Some(crate::places::library_dir(&moved_data)),
            "the previous library followed too"
        );
    }

    #[test]
    fn a_recorded_library_deleted_in_files_falls_back_to_the_apps_own_folder() {
        let fixture = Fixture::new("phone-adopt-deleted");
        let data_dir = fixture.root().join("data");
        // The app opened its own library before the restore, so the rollback folder is real.
        std::fs::create_dir_all(crate::places::library_dir(&data_dir)).expect("the previous library exists");
        let restored = folder(&data_dir).join("Restored 7");
        std::fs::create_dir_all(&restored).expect("the restored folder exists");
        adopt(&data_dir, &restored).expect("adopt");
        assert_eq!(open_library(&data_dir), restored);
        let record = std::fs::read_to_string(data_dir.join(OPEN_FILE)).expect("the record reads");
        assert!(
            Path::new(record.trim()).is_absolute(),
            "outside a container the record keeps the absolute path: {record:?}"
        );

        std::fs::remove_dir_all(&restored).expect("the person deletes it in Files");
        assert_eq!(
            open_library(&data_dir),
            crate::places::library_dir(&data_dir),
            "a vanished folder is not the library, and the app's own folder still opens"
        );
        assert!(rollback(&data_dir).is_some(), "the rollback stays recorded");
    }

    #[test]
    fn adopting_a_folder_that_is_gone_is_a_sentence_and_records_nothing() {
        let fixture = Fixture::new("phone-adopt-missing");
        let data_dir = fixture.root().join("data");
        let error = adopt(&data_dir, &fixture.root().join("gone")).expect_err("nothing to adopt");
        assert!(error.contains("gone"), "the sentence names the folder: {error}");
        assert_eq!(
            open_library(&data_dir),
            crate::places::library_dir(&data_dir),
            "no choice was recorded"
        );
        assert_eq!(rollback(&data_dir), None, "no rollback was recorded");
    }
}
