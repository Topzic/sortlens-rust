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
//! carry the same name is given a suffix instead of being overwritten.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sortlens_core::PhotoId;
use sortlens_engine::Engine;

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
            continue;
        }
        let target = free_name(dir, &leaf, key);
        std::fs::rename(&temp, &target).map_err(|error| format!("{}: {error}", target.display()))?;
        let name = target.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or(leaf);
        report.copied.push(Copied {
            name,
            bytes: bytes.len() as u64,
        });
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

/// A path under `dir` for a file whose bytes are `key`: `leaf` when it is free or holds the same
/// bytes, and `stem-1`, `stem-2`… when another photograph already carries that name.
fn free_name(dir: &Path, leaf: &str, key: u64) -> PathBuf {
    let first = dir.join(leaf);
    if !first.exists() || already_here(dir, leaf, key) {
        return first;
    }
    let (stem, extension) = match leaf.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (leaf, String::new()),
    };
    for n in 1..=9999 {
        let candidate = dir.join(format!("{stem}-{n}{extension}"));
        if !candidate.exists() || already_here(dir, &format!("{stem}-{n}{extension}"), key) {
            return candidate;
        }
    }
    first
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
    /// The copy keeps both rather than letting the second overwrite the first.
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
        assert_eq!(report.copied.len(), 2);
        assert_eq!(std::fs::read(dir.join("holiday.jpg")).expect("the first lands"), shade);
        assert_eq!(std::fs::read(dir.join("holiday-1.jpg")).expect("the second lands"), sun);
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
}
