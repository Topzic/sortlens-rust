//! Copying the computer's photographs into this phone's own library (SL-J11.7).
//!
//! The read path opened the computer's library to the whole shell; this is the way back. One
//! run names rows the mirror holds, the paired wire answers each with the file's own bytes at
//! `/original`, and the bytes are written into a folder of this phone's own and scanned into
//! its catalog. Nothing about the shell is different for the copied rows: once they are in the
//! phone's library, the Phone source paints the same cells, viewer and writes it always did.
//!
//! The copy is idempotent on content, not on names. A destination file whose cheap key already
//! equals the computer's is the same bytes and is left alone; a different file that happens to
//! carry the same name is refused instead of overwritten. One name holds one photograph, which
//! is what lets a move remove exactly the rows this phone wrote rather than a run it only
//! half-proved (SL-J11.7).

use std::path::Path;
use std::time::{Duration, Instant};

use sortlens_core::PhotoId;
use sortlens_engine::Engine;
use sortlens_remote::client::{Abort, part_path};

/// One photograph the phone asks the computer for: the id the wire names, the file name the
/// computer lists, and the content key over the bytes (SL-J11.6's key, the same scan's).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The id `/original` answers.
    pub id: PhotoId,
    /// The file's name on the computer, which the copy keeps where the folder allows it.
    pub name: String,
    /// The content key the computer recorded for the file; `0` is a page that predates it.
    pub key: u64,
}

/// One photograph that landed, as the phone can name it afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copied {
    /// The name the file was written under.
    pub name: String,
    /// How many bytes were written.
    pub bytes: u64,
}

/// What one run of the copy did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CopyReport {
    /// The photographs written into the destination folder this run.
    pub copied: Vec<Copied>,
    /// How many already had the same bytes under the name the computer lists.
    pub already_here: usize,
    /// How many the wire refused, or whose bytes did not match the computer's key.
    pub failed: usize,
    /// The rows whose bytes this phone holds when the run ends — written now or verified here
    /// already. A move off the computer removes exactly these (SL-J11.7), never a row the run
    /// could not prove.
    pub landed: Vec<PhotoId>,
}

impl CopyReport {
    /// How many photographs the run named.
    #[must_use]
    pub fn total(&self) -> usize {
        self.copied.len() + self.already_here + self.failed
    }
}

/// The staging folder inside the destination: bytes are written and hashed here before a name
/// is claimed, so a half-written file never appears as a photograph.
const STAGING: &str = ".copy";

/// How long [`ingest`] waits for the scan of the copied folder before calling it a refusal.
const INGEST_WAIT: Duration = Duration::from_secs(60);

/// A file name the destination folder can hold.
///
/// The computer lists the leaf of its own path, which may carry characters a Windows folder
/// cannot (`<`, `>`, `:` and friends) or end in a dot; the phone's folder is not the computer's.
/// An empty answer falls back to a name that names the row rather than the bytes.
#[must_use]
pub fn safe_name(raw: &str, fallback: &str) -> String {
    let leaf = raw.rsplit(['\\', '/']).next().unwrap_or("");
    let cleaned: String = leaf
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
        .collect();
    let trimmed = cleaned.trim_end_matches(['.', ' ']).trim_start_matches('.');
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        fallback.to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Write every item's bytes into `dir`, asking `fetch` for each file, and answer what landed.
///
/// `fetch` is the paired wire: the caller holds the token and the pinned transport, so this
/// function has no idea whether the answer came over TLS or from a test's closure.
pub fn copy_all<F>(dir: &Path, items: &[Item], mut fetch: F) -> Result<CopyReport, String>
where
    F: FnMut(PhotoId) -> Result<Vec<u8>, String>,
{
    let staging = dir.join(STAGING);
    std::fs::create_dir_all(&staging).map_err(|error| format!("{}: {error}", staging.display()))?;
    let mut report = CopyReport::default();
    for (index, item) in items.iter().enumerate() {
        let bytes = match fetch(item.id) {
            Ok(bytes) => bytes,
            Err(_) => {
                report.failed += 1;
                continue;
            }
        };
        let temp = staging.join(format!("{}-{index}.part", item.id.0));
        let Some(key) = hash_temp(&temp, &bytes, &mut report) else {
            continue;
        };
        if item.key != 0 && key != item.key {
            // The computer promised a key and answered other bytes: refusing is the only honest
            // answer, because the copy's contract is the content, not the name it answered for.
            let _ = std::fs::remove_file(&temp);
            report.failed += 1;
            continue;
        }
        let leaf = safe_name(&item.name, &format!("photo-{}.bin", item.id.0));
        if already_here(dir, &leaf, key) {
            let _ = std::fs::remove_file(&temp);
            report.already_here += 1;
            report.landed.push(item.id);
            continue;
        }
        let target = dir.join(&leaf);
        // Two files of one name with one computer on the other side is a wiring mistake, not a
        // photograph: the run answers rather than renaming this one over honest bytes it would
        // then call its own (SL-J11.7's move removes exactly what landed).
        if target.exists() {
            let _ = std::fs::remove_file(&temp);
            report.failed += 1;
            continue;
        }
        std::fs::rename(&temp, &target).map_err(|error| format!("{}: {error}", target.display()))?;
        report.copied.push(Copied {
            name: leaf,
            bytes: bytes.len() as u64,
        });
        report.landed.push(item.id);
    }
    let _ = std::fs::remove_dir(&staging);
    Ok(report)
}

/// Write one answer to the staging file and hash it there; `None` means the write failed and the
/// run counted it.
fn hash_temp(temp: &Path, bytes: &[u8], report: &mut CopyReport) -> Option<u64> {
    if let Err(_error) = std::fs::write(temp, bytes) {
        report.failed += 1;
        return None;
    }
    match sortlens_scan::content_key(temp, bytes.len() as u64) {
        Ok(key) => Some(key),
        Err(_) => {
            let _ = std::fs::remove_file(temp);
            report.failed += 1;
            None
        }
    }
}

/// Whether the folder already holds `key` under `leaf`.
fn already_here(dir: &Path, leaf: &str, key: u64) -> bool {
    let path = dir.join(leaf);
    if !path.is_file() {
        return false;
    }
    let Ok(size) = std::fs::metadata(&path).map(|meta| meta.len()) else {
        return false;
    };
    sortlens_scan::content_key(&path, size).is_ok_and(|held| held == key)
}

/// Outcome of verifying and committing one downloaded temporary file into the Downloads folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitOutcome {
    /// Verified bytes were moved into the folder under this file name.
    Copied(Copied),
    /// An identical file (by content key) was already in the folder; the temp file was removed.
    AlreadyHere,
}

/// Summary of clearing the phone's dedicated Downloads folder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RemovedDownloads {
    /// How many downloaded original files were removed.
    pub removed: usize,
    /// Total bytes freed.
    pub freed: u64,
}

/// Verify a downloaded temp file against `item.key` (when non-zero) and publish it into `dir`.
///
/// If the computed content key does not match `item.key`, the temp file (and any sibling `.part`
/// file) is deleted immediately and `Err` is returned — bad bytes are never published or kept
/// (SL-J12 S7a).
pub fn verify_and_commit(dir: &Path, temp: &Path, item: &Item) -> Result<CommitOutcome, String> {
    let cleanup = |p: &Path| {
        let _ = std::fs::remove_file(p);
        let _ = std::fs::remove_file(part_path(p));
    };
    let len = match std::fs::metadata(temp).map(|meta| meta.len()) {
        Ok(len) => len,
        Err(error) => {
            cleanup(temp);
            return Err(format!("{}: {error}", temp.display()));
        }
    };
    let key = match sortlens_scan::content_key(temp, len) {
        Ok(key) => key,
        Err(error) => {
            cleanup(temp);
            return Err(format!("could not hash downloaded file: {error}"));
        }
    };
    if item.key != 0 && key != item.key {
        cleanup(temp);
        return Err("downloaded file failed content-key verification".to_owned());
    }
    std::fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let leaf = safe_name(&item.name, &format!("photo-{}.bin", item.id.0));
    if already_here(dir, &leaf, key) {
        cleanup(temp);
        return Ok(CommitOutcome::AlreadyHere);
    }
    let target = dir.join(&leaf);
    // A different file already carrying this name is not this photograph: answer rather than
    // overwrite the bytes here under a name that would then claim them.
    if target.exists() {
        cleanup(temp);
        return Err(format!("{} already holds another file", target.display()));
    }
    if let Err(error) = std::fs::rename(temp, &target) {
        cleanup(temp);
        return Err(format!("{}: {error}", target.display()));
    }
    let _ = std::fs::remove_file(part_path(temp));
    Ok(CommitOutcome::Copied(Copied { name: leaf, bytes: len }))
}

/// Verify one downloaded temp file against `item.key`, publish it into `downloads_dir`, and
/// index `downloads_dir` into `library_dir`. If verification fails, the temp file is deleted and
/// nothing is added to `downloads_dir` or `library_dir` (SL-J12 S7a).
pub fn ingest_downloaded(library_dir: &Path, downloads_dir: &Path, temp: &Path, item: &Item) -> Result<CommitOutcome, String> {
    let outcome = verify_and_commit(downloads_dir, temp, item)?;
    if matches!(outcome, CommitOutcome::Copied(_)) {
        let _ = ingest(library_dir, downloads_dir)?;
    }
    Ok(outcome)
}

/// Stream every item into a staging file inside `dir` via `fetch_to(item, index, total, dest)`,
/// verify each file's content key before publishing into `dir`, delete any mismatched/failed
/// staging file immediately, and return the [`CopyReport`] (SL-J12 S7a).
pub fn copy_all_streaming<F>(dir: &Path, items: &[Item], cancel: &Abort, mut fetch_to: F) -> Result<CopyReport, String>
where
    F: FnMut(&Item, usize, usize, &Path) -> Result<u64, String>,
{
    let staging = dir.join(STAGING);
    std::fs::create_dir_all(&staging).map_err(|error| format!("{}: {error}", staging.display()))?;
    let mut report = CopyReport::default();
    let total = items.len();
    for (index, item) in items.iter().enumerate() {
        if cancel.is_tripped() {
            break;
        }
        let leaf = safe_name(&item.name, &format!("photo-{}.bin", item.id.0));
        // Skip hitting the wire when the verified bytes are already on disk.
        if item.key != 0 && already_here(dir, &leaf, item.key) {
            report.already_here += 1;
            report.landed.push(item.id);
            continue;
        }
        let temp = staging.join(format!("{}-{index}.tmp", item.id.0));
        match fetch_to(item, index, total, &temp) {
            Ok(_) => match verify_and_commit(dir, &temp, item) {
                Ok(CommitOutcome::Copied(copied)) => {
                    report.copied.push(copied);
                    report.landed.push(item.id);
                }
                Ok(CommitOutcome::AlreadyHere) => {
                    report.already_here += 1;
                    report.landed.push(item.id);
                }
                Err(_) => report.failed += 1,
            },
            Err(_) => {
                if cancel.is_tripped() {
                    // Clean up partial temp files on explicit cancel.
                    let _ = std::fs::remove_file(&temp);
                    let _ = std::fs::remove_file(part_path(&temp));
                    break;
                }
                // Keep `.part` only if a resumable retry will target the same staging path; remove
                // any stray completed temp file that wasn't verified.
                let _ = std::fs::remove_file(&temp);
                report.failed += 1;
            }
        }
    }
    let _ = std::fs::remove_dir(&staging);
    Ok(report)
}

/// What moving a run off the computer came to (SL-J11.7's owner opt-in): the copy that landed
/// here, and the computer's answer to the removal that follows it.
///
/// A move is a copy and then a removal, in that order and never the other way round: the
/// computer's files leave only after this phone holds bytes that hash to the key it recorded,
/// so an interrupted run leaves the originals where they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShiftReport {
    /// The copy into this phone's library.
    pub copy: CopyReport,
    /// Why the copy could not even start, when it could not.
    pub start_error: Option<String>,
    /// The computer's answer to the removal, once it was asked: files it moved, files its disk
    /// refused, and the batch it filed for its own bin. `None` when nothing had confirmed bytes
    /// to remove, so the computer was never asked; `Err` when it would not answer, which leaves
    /// the bytes here and the originals where they are.
    pub removed: Option<Result<Removal, String>>,
}

/// The computer's answer to removing a batch this phone now holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removal {
    /// How many files the computer moved.
    pub applied: u64,
    /// How many the computer's disk refused.
    pub failed: u64,
    /// The batch the computer filed, which is what its bin restores (`None` from a build that
    /// answers the delete without a batch).
    pub batch: Option<u64>,
}

impl ShiftReport {
    /// The copy that landed here, written or verified already.
    #[must_use]
    pub fn landed(&self) -> usize {
        self.copy.landed.len()
    }

    /// Whether this run removed anything from the computer. Only a removal is a move; a copy that
    /// landed and a removal that did not is still a copy, and it is said as one.
    #[must_use]
    pub fn moved(&self) -> bool {
        self.removed
            .as_ref()
            .is_some_and(|removed| removed.as_ref().is_ok_and(|removed| removed.applied > 0))
    }
}

/// Copy `items` here and then ask the computer to remove exactly the rows this phone now holds
/// (SL-J11.7).
///
/// `fetch` answers each file's own bytes, the way [`copy_all`] is given them, and `remove` asks
/// the computer for one removal of the landed ids: it runs only when at least one row landed, and
/// it is given the ids rather than the run, so a row whose bytes did not land stays on the
/// computer. This is the whole move; the caller owns the wire and the library.
pub fn shift_all<F, R>(dir: &Path, items: &[Item], mut fetch: F, remove: R) -> ShiftReport
where
    F: FnMut(PhotoId) -> Result<Vec<u8>, String>,
    R: FnOnce(&[PhotoId]) -> Result<Removal, String>,
{
    let copy = match copy_all(dir, items, &mut fetch) {
        Ok(report) => report,
        Err(error) => {
            return ShiftReport {
                copy: CopyReport::default(),
                start_error: Some(error),
                removed: None,
            };
        }
    };
    let removed = if copy.landed.is_empty() {
        None
    } else {
        // The computer's refusal is carried, not thrown: the bytes are here either way, and the
        // answer has to say that the move happened and the removal did not.
        Some(remove(&copy.landed))
    };
    ShiftReport {
        copy,
        start_error: None,
        removed,
    }
}

/// Total size in bytes of downloaded copies stored in `dir` (excluding internal staging files).
#[must_use]
pub fn downloaded_bytes(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            if name.to_str() == Some(STAGING) {
                return None;
            }
            let meta = entry.metadata().ok()?;
            meta.is_file().then_some(meta.len())
        })
        .sum()
}

/// Number of downloaded original files stored in `dir`.
#[must_use]
pub fn downloaded_count(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| entry.file_name().to_str() != Some(STAGING) && entry.metadata().is_ok_and(|m| m.is_file()))
        .count()
}

/// Remove every downloaded original in `dir` (the explicit "Remove downloaded copies" action).
pub fn remove_downloaded_copies(dir: &Path) -> std::io::Result<RemovedDownloads> {
    let mut result = RemovedDownloads::default();
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(result),
        Err(error) => return Err(error),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_name().to_str() == Some(STAGING) {
            let _ = std::fs::remove_dir_all(&path);
            continue;
        }
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
            && std::fs::remove_file(&path).is_ok()
        {
            result.removed += 1;
            result.freed = result.freed.saturating_add(meta.len());
        }
    }
    Ok(result)
}

/// Read `folder` into the phone's own library and answer how many photographs it added.
///
/// The phone's catalog is opened here rather than through the shell's open engine: a copy starts
/// while the computer's mirror is the source, so this phone's own catalog is the one not open.
pub fn ingest(library_dir: &Path, folder: &Path) -> Result<usize, String> {
    let mut engine = Engine::open(library_dir).map_err(|error| error.to_string())?;
    engine
        .begin_scan(folder.to_string_lossy().to_string())
        .map_err(|error| error.to_string())?;
    let started = Instant::now();
    while started.elapsed() < INGEST_WAIT {
        if let Some(finished) = engine.poll() {
            let added = finished.added;
            let _ = engine.close();
            return Ok(added);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    engine.cancel_scan();
    Err(format!(
        "the library did not finish reading {} in {}s",
        folder.display(),
        INGEST_WAIT.as_secs()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sortlens_engine::{Filter, Sort};

    fn jpeg(fixture: &sortlens_testkit::Fixture, name: &str, tint: [u8; 3]) -> Vec<u8> {
        std::fs::read(fixture.jpeg(name, tint, 64, 48)).expect("the fixture's jpeg")
    }

    fn key_of(bytes: &[u8]) -> u64 {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "sortlens-copy-key-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::write(&path, bytes).expect("the fixture writes");
        let key = sortlens_scan::content_key(&path, bytes.len() as u64).expect("the key reads");
        let _ = std::fs::remove_file(&path);
        key
    }

    /// A first copy writes the computer's bytes under its name; a second copy of the same rows
    /// asks the wire again but writes nothing, because the same key is already in the folder.
    #[test]
    fn a_second_copy_of_the_same_bytes_writes_nothing() {
        let fixture = sortlens_testkit::Fixture::new("copy-idempotent");
        let dir = fixture.root().join("From computer");
        let bytes = jpeg(&fixture, "IMG_0001.jpg", [20, 70, 130]);
        let items = vec![Item {
            id: PhotoId(1),
            name: "IMG_0001.jpg".to_owned(),
            key: key_of(&bytes),
        }];
        let mut asked = 0;
        let first = copy_all(&dir, &items, |_| {
            asked += 1;
            Ok(bytes.clone())
        })
        .expect("the copy runs");
        assert_eq!(
            first.copied,
            vec![Copied {
                name: "IMG_0001.jpg".to_owned(),
                bytes: bytes.len() as u64
            }]
        );
        assert_eq!(first.already_here, 0);
        assert_eq!(first.failed, 0);
        assert_eq!(std::fs::read(dir.join("IMG_0001.jpg")).expect("the file lands"), bytes);

        let again = copy_all(&dir, &items, |_| {
            asked += 1;
            Ok(bytes.clone())
        })
        .expect("the copy runs again");
        assert!(again.copied.is_empty(), "the same key writes nothing: {again:?}");
        assert_eq!(again.already_here, 1);
        assert_eq!(asked, 2, "each run asks the computer for the bytes, which is how it compares them");
    }

    /// Two different photographs can carry one name on two computers, or in two folders of one.
    /// The copy never overwrites the first; it answers that the second could not land, and a move
    /// therefore never removes a row it did not write.
    #[test]
    fn two_different_files_with_one_name_do_not_overwrite_each_other() {
        let fixture = sortlens_testkit::Fixture::new("copy-collision");
        let dir = fixture.root().join("From computer");
        let shade = jpeg(&fixture, "IMG_0002.jpg", [10, 20, 30]);
        let sun = jpeg(&fixture, "IMG_0003.jpg", [200, 180, 120]);
        let items = vec![
            Item {
                id: PhotoId(1),
                name: "holiday.jpg".to_owned(),
                key: key_of(&shade),
            },
            Item {
                id: PhotoId(2),
                name: "holiday.jpg".to_owned(),
                key: key_of(&sun),
            },
        ];
        let report = copy_all(&dir, &items, |id| Ok(if id == PhotoId(1) { shade.clone() } else { sun.clone() })).expect("the copy runs");
        assert_eq!(report.copied.len(), 1, "one name holds one photograph: {report:?}");
        assert_eq!(report.failed, 1, "the other answers rather than overwriting");
        assert_eq!(report.landed, vec![PhotoId(1)], "and only the first is proved here");
        assert_eq!(std::fs::read(dir.join("holiday.jpg")).expect("the first lands"), shade);
        assert!(!dir.join("holiday-1.jpg").exists(), "no second name is invented for one file");
    }

    /// SL-J11.7's move: the bytes land here first and the computer removes exactly the rows that
    /// did. A row whose bytes did not match the key stays on the computer, and a run that lands
    /// nothing asks the computer to remove nothing.
    #[test]
    fn a_move_removes_from_the_computer_only_what_landed_here() {
        let fixture = sortlens_testkit::Fixture::new("copy-move");
        let dir = fixture.root().join("From computer");
        let good = jpeg(&fixture, "IMG_0005.jpg", [90, 40, 10]);
        let other = jpeg(&fixture, "IMG_0006.jpg", [10, 40, 90]);
        let items = vec![
            Item {
                id: PhotoId(4),
                name: "IMG_0005.jpg".to_owned(),
                key: key_of(&good),
            },
            Item {
                id: PhotoId(5),
                name: "IMG_0006.jpg".to_owned(),
                key: key_of(&other),
            },
        ];
        let mut asked: Vec<PhotoId> = Vec::new();
        let report = shift_all(
            &dir,
            &items,
            |id| {
                asked.push(id);
                // Both rows are answered with the first row's bytes, so the second cannot match
                // the key the computer recorded for it.
                Ok(good.clone())
            },
            |landed| {
                assert_eq!(landed, [PhotoId(4)], "the computer hears of the row that landed, only");
                Ok(Removal {
                    applied: 1,
                    failed: 0,
                    batch: Some(21),
                })
            },
        );
        assert_eq!(report.start_error, None);
        assert_eq!(report.copy.landed, vec![PhotoId(4)]);
        assert_eq!(report.copy.failed, 1, "the mismatched row is refused");
        assert_eq!(asked, vec![PhotoId(4), PhotoId(5)], "both rows were asked for");
        assert_eq!(
            report.removed,
            Some(Ok(Removal {
                applied: 1,
                failed: 0,
                batch: Some(21)
            }))
        );
        assert!(report.moved());
        assert_eq!(report.landed(), 1);
        assert_eq!(std::fs::read(dir.join("IMG_0005.jpg")).expect("the one good file lands"), good);
        assert!(!dir.join("IMG_0006.jpg").exists());
    }

    /// A move whose copy landed nothing asks the computer nothing, and a computer that will not
    /// remove still leaves the bytes here: the answer says both rather than losing either.
    #[test]
    fn a_move_asks_the_computer_only_when_something_landed() {
        let fixture = sortlens_testkit::Fixture::new("copy-move-refused");
        let dir = fixture.root().join("From computer");
        let bytes = jpeg(&fixture, "IMG_0007.jpg", [12, 34, 56]);
        let items = vec![Item {
            id: PhotoId(7),
            name: "IMG_0007.jpg".to_owned(),
            key: key_of(&bytes),
        }];
        let mut asked = false;
        let refused = shift_all(
            &dir,
            &items,
            |_| Ok(bytes.clone()),
            |landed| {
                asked = true;
                assert_eq!(landed, [PhotoId(7)]);
                Err("the computer's bin is read-only".to_owned())
            },
        );
        assert!(asked, "the landing row is what the removal names");
        assert_eq!(refused.copy.copied.len(), 1);
        assert_eq!(refused.removed, Some(Err("the computer's bin is read-only".to_owned())));
        assert!(!refused.moved(), "nothing left the computer, so nothing moved");
        assert_eq!(std::fs::read(dir.join("IMG_0007.jpg")).expect("the copy still landed"), bytes);

        let mut asked = false;
        let nothing = shift_all(
            &dir,
            &[Item {
                id: PhotoId(9),
                name: "IMG_9999.jpg".to_owned(),
                key: 7,
            }],
            |_| Err("the wire is away".to_owned()),
            |_| {
                asked = true;
                Ok(Removal {
                    applied: 1,
                    failed: 0,
                    batch: None,
                })
            },
        );
        assert!(!asked, "no landed row means no removal to ask for");
        assert_eq!(nothing.removed, None);
        assert_eq!(nothing.copy.failed, 1);
        assert!(!nothing.moved());
    }

    /// A file name is the leaf, with what a foreign folder cannot hold removed and the ends
    /// trimmed, so a name is never a path and never ends in the dot a folder hides.
    #[test]
    fn a_name_is_a_leaf_a_folder_can_hold() {
        assert_eq!(safe_name("/photos/2019/IMG_0001.JPG", "photo.jpg"), "IMG_0001.JPG");
        assert_eq!(safe_name("a:b|c?.jpg  ", "photo.jpg"), "abc.jpg");
        assert_eq!(safe_name("", "photo-7.jpg"), "photo-7.jpg");
        assert_eq!(safe_name("..", "photo-7.jpg"), "photo-7.jpg");
    }

    /// A wire that answers different bytes than the key names is refused rather than written:
    /// the copy's contract is the content the computer recorded, not a name it answered for.
    #[test]
    fn bytes_that_do_not_match_the_computers_key_are_refused() {
        let fixture = sortlens_testkit::Fixture::new("copy-key-mismatch");
        let dir = fixture.root().join("From computer");
        let asked = jpeg(&fixture, "IMG_0004.jpg", [40, 50, 60]);
        let other = jpeg(&fixture, "IMG_0005.jpg", [90, 100, 110]);
        let items = vec![Item {
            id: PhotoId(1),
            name: "IMG_0004.jpg".to_owned(),
            key: key_of(&asked),
        }];
        let report = copy_all(&dir, &items, |_| Ok(other.clone())).expect("the copy runs");
        assert_eq!(report.copied.len(), 0, "the wrong bytes never land: {report:?}");
        assert_eq!(report.failed, 1);
        assert!(!dir.join("IMG_0004.jpg").exists());
    }

    /// The copied files are read into the phone's own catalog, which is the point of the copy.
    #[test]
    fn copied_photos_land_in_the_phones_library() {
        let fixture = sortlens_testkit::Fixture::new("copy-ingest");
        let dir = fixture.root().join("From computer");
        let library = fixture.root().join("Library");
        let one = jpeg(&fixture, "IMG_0006.jpg", [70, 80, 90]);
        let two = jpeg(&fixture, "IMG_0007.jpg", [100, 110, 120]);
        let items = vec![
            Item {
                id: PhotoId(1),
                name: "IMG_0006.jpg".to_owned(),
                key: key_of(&one),
            },
            Item {
                id: PhotoId(2),
                name: "IMG_0007.jpg".to_owned(),
                key: key_of(&two),
            },
        ];
        copy_all(&dir, &items, |id| Ok(if id == PhotoId(1) { one.clone() } else { two.clone() })).expect("the copy runs");
        let added = ingest(&library, &dir).expect("the library reads the folder");
        assert_eq!(added, 2, "both files are new rows");
        let engine = Engine::open(&library).expect("the phone's library opens");
        let page = engine.page(&Filter::default(), Sort::Natural, 0, 10);
        assert_eq!(page.photos.len(), 2, "the copied photographs are the library's: {page:?}");
        assert!(page.photos.iter().all(|photo| photo.key != 0));
    }

    /// A streamed download whose bytes fail the expected content-key check is deleted immediately
    /// — neither the staging/temp file, nor any `.part` file, nor a destination copy is kept
    /// (SL-J12 S7a).
    #[test]
    fn a_download_that_fails_its_key_is_deleted_not_kept() {
        let fixture = sortlens_testkit::Fixture::new("copy-bad-key-deleted");
        let downloads = fixture.root().join("Downloads");
        let library = fixture.root().join("Library");
        let expected_bytes = jpeg(&fixture, "IMG_0010.jpg", [15, 45, 95]);
        let wrong_bytes = jpeg(&fixture, "IMG_0011.jpg", [210, 170, 40]);

        let item = Item {
            id: PhotoId(10),
            name: "IMG_0010.jpg".to_owned(),
            key: key_of(&expected_bytes),
        };
        let cancel = Abort::new();
        let report = copy_all_streaming(&downloads, std::slice::from_ref(&item), &cancel, |_item, _idx, _total, dest| {
            std::fs::write(dest, &wrong_bytes).map_err(|e| e.to_string())?;
            Ok(wrong_bytes.len() as u64)
        })
        .expect("streaming copy finishes reporting failure");

        assert!(report.copied.is_empty(), "mismatched download must not be reported as copied");
        assert_eq!(report.failed, 1, "mismatched download counts as failed");
        assert!(
            !downloads.join("IMG_0010.jpg").exists(),
            "mismatched file must not land in Downloads"
        );
        assert!(
            downloaded_bytes(&downloads) == 0,
            "no leftover bytes (temp or part) remain in Downloads"
        );

        // Also test single-file verify + ingest directly: the bad temp file is deleted.
        let staging_temp = fixture.root().join("bad-download.tmp");
        std::fs::write(&staging_temp, &wrong_bytes).expect("write bad temp");
        let err = ingest_downloaded(&library, &downloads, &staging_temp, &item).expect_err("bad key must be refused");
        assert!(err.contains("key"), "refusal explains the key mismatch: {err}");
        assert!(!staging_temp.exists(), "bad temp file must be deleted, not kept");
        assert!(!downloads.join("IMG_0010.jpg").exists(), "nothing published to Downloads");
    }

    /// Downloaded originals live in their own Downloads folder with NO automatic eviction by the
    /// thumbnail cache budget (`cache_dir`, `mirror_cache_dir`, or `photos_cache`), and are freed
    /// only when the person explicitly removes downloaded copies (SL-J12 S7b).
    #[test]
    fn downloaded_copies_are_not_evicted_by_the_thumbnail_budget() {
        let fixture = sortlens_testkit::Fixture::new("downloads-survive-budget");
        let data_dir = fixture.root();
        let downloads = crate::places::downloads_dir(data_dir);
        let original = jpeg(&fixture, "IMG_0077.jpg", [40, 120, 200]);
        let item = Item {
            id: PhotoId(77),
            name: "IMG_0077.jpg".to_owned(),
            key: key_of(&original),
        };
        let cancel = Abort::new();
        let report = copy_all_streaming(&downloads, &[item], &cancel, |_item, _i, _n, dest| {
            std::fs::write(dest, &original).map_err(|e| e.to_string())?;
            Ok(original.len() as u64)
        })
        .expect("download lands");
        assert_eq!(report.copied.len(), 1);
        let expected_bytes = original.len() as u64;
        assert_eq!(downloaded_bytes(&downloads), expected_bytes);

        // Fill phone thumbnail cache, remote mirror thumbnail cache, and Photos import cache well
        // over tiny budgets and enforce eviction on all three.
        let phone_thumbs = sortlens_thumbs::Cache::new(crate::places::cache_dir(data_dir));
        let mirror_thumbs = sortlens_thumbs::Cache::new(crate::places::mirror_cache_dir(data_dir));
        let thumb = sortlens_thumbs::Thumbnail {
            width: 32,
            height: 32,
            rgba: vec![0x55; 32 * 32 * 4],
        };
        for key in 1..=6_u64 {
            phone_thumbs.put(key, 320, &thumb).expect("phone thumb");
            mirror_thumbs.put(key, 320, &thumb).expect("mirror thumb");
        }
        let pruned_phone = phone_thumbs.enforce_budget(1024).expect("phone enforce");
        let pruned_mirror = mirror_thumbs.enforce_budget(1024).expect("mirror enforce");
        assert!(pruned_phone.removed > 0, "phone thumbnail budget actually evicted");
        assert!(pruned_mirror.removed > 0, "mirror thumbnail budget actually evicted");

        let import_dir = crate::places::photo_import_dir(data_dir);
        std::fs::create_dir_all(&import_dir).expect("import dir");
        for day in 1..=4 {
            std::fs::write(import_dir.join(format!("2025-01-0{day} 10-00-00 id{day}.jpg")), vec![0xFF; 4096]).expect("import preview");
        }
        let evicted = crate::photos_cache::evict(&import_dir, 4096).expect("photos_cache evict");
        assert!(evicted.removed > 0, "photos_cache actually evicted old previews");

        // Downloaded original must be completely untouched.
        assert_eq!(
            std::fs::read(downloads.join("IMG_0077.jpg")).expect("downloaded copy survives"),
            original
        );
        assert_eq!(downloaded_bytes(&downloads), expected_bytes);
        assert_eq!(downloaded_count(&downloads), 1);

        // Only explicit removal clears downloaded copies.
        let removed = remove_downloaded_copies(&downloads).expect("explicit remove");
        assert_eq!(removed.removed, 1);
        assert_eq!(removed.freed, expected_bytes);
        assert_eq!(downloaded_bytes(&downloads), 0);
        assert!(!downloads.join("IMG_0077.jpg").exists());
    }
}
