//! The bound on the phone's cache of Photos derivatives (SL-J10, M3).
//!
//! The iOS bridge writes one JPEG derivative per library page into `Cache/photos`, and the engine
//! scans that folder as an ordinary library. A 50k-photo library paged 120 at a time would grow the
//! cache without limit on a phone, so this module keeps it inside a byte budget by removing the
//! derivatives whose capture dates are oldest first: the bridge names each file
//! `YYYY-MM-DD HH-MM-SS <id>`, which sorts like the clock. The newest dated derivative always
//! survives, so even a budget smaller than one photo leaves the library's newest preview readable.
//!
//! Only regular files directly inside that cache folder are candidates. Directories, symbolic
//! links, the catalog and the library are never touched, and everything removed can be rebuilt by
//! importing the page again.

use std::path::{Path, PathBuf};

/// The most derivative bytes the cache may keep after a pass. One page is at most
/// [`crate::photos::IMPORT_LIMIT`] derivatives of roughly 300 KB, so this is about six pages
/// (roughly 700 photos) on a phone; the oldest capture dates go first.
pub const BUDGET_BYTES: u64 = 256 * 1024 * 1024;

/// One derivative the cache holds: the name the bridge gave it and its size in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    /// The file's name, as the bridge wrote it.
    pub name: String,
    /// The file's length in bytes.
    pub bytes: u64,
}

/// One eviction pass's result.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Evicted {
    /// How many derivatives were removed.
    pub removed: u32,
    /// How many bytes they held.
    pub bytes: u64,
    /// What the cache held after the pass.
    pub remaining: u64,
    /// Files the pass wanted to remove but could not.
    pub failed: u32,
}

/// One prune pass's result.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pruned {
    /// How many previews of photos the library no longer holds were removed.
    pub removed: u32,
    /// Previews the pass wanted to remove but could not.
    pub failed: u32,
}

/// Remove the previews in `directory` whose file name the library's own answer does not carry.
///
/// The bridge names every derivative from the asset itself — its capture time and the unique
/// leading characters of its local identifier — so the library can hand back the exact set of names
/// it still holds. Anything else in the folder is a preview of a photo the person deleted. Only
/// `.jpg` regular files directly inside the folder are candidates, and an empty answer removes
/// nothing: a library that could not be read, or one this build cannot enumerate, must never be
/// mistaken for a library with no photos.
pub fn prune(directory: &Path, library: &std::collections::BTreeSet<String>) -> std::io::Result<Pruned> {
    if library.is_empty() {
        return Ok(Pruned::default());
    }
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Pruned::default()),
        Err(error) => return Err(error),
    };
    let mut pruned = Pruned::default();
    for entry in entries {
        let Ok(entry) = entry else { continue };
        // A symbolic link is not a preview: following one could remove a file outside the cache,
        // and a directory is never a derivative however it is named.
        let Ok(metadata) = entry.metadata() else { continue };
        if !metadata.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".jpg") || library.contains(&name) {
            continue;
        }
        match std::fs::remove_file(entry.path()) {
            Ok(()) => pruned.removed = pruned.removed.saturating_add(1),
            Err(_) => pruned.failed = pruned.failed.saturating_add(1),
        }
    }
    Ok(pruned)
}

/// The names `files` must lose, oldest first, for the cache to fit `budget`.
///
/// The newest dated derivative is never named, and a name this build cannot date is kept until
/// every dated derivative has gone; ties fall back to the name so a pass is repeatable.
#[must_use]
pub fn plan(files: &[Held], budget: u64) -> Vec<String> {
    let total: u64 = files.iter().map(|file| file.bytes).sum();
    if total <= budget {
        return Vec::new();
    }
    let mut dated: Vec<&Held> = files.iter().filter(|file| has_date_prefix(&file.name)).collect();
    let mut undated: Vec<&Held> = files.iter().filter(|file| !has_date_prefix(&file.name)).collect();
    dated.sort_by(|left, right| left.name.cmp(&right.name));
    undated.sort_by(|left, right| left.name.cmp(&right.name));
    // The newest derivative with a capture date, or the last name when the bridge's format changed:
    // one preview always survives, even a budget of zero.
    let protected = dated.last().or_else(|| undated.last()).map(|file| file.name.clone());
    let mut candidates = dated;
    candidates.extend(undated);
    let mut left = total;
    let mut doomed = Vec::new();
    for candidate in candidates {
        if left <= budget {
            break;
        }
        if protected.as_deref() == Some(candidate.name.as_str()) {
            continue;
        }
        left = left.saturating_sub(candidate.bytes);
        doomed.push(candidate.name.clone());
    }
    doomed
}

/// Whether a name begins with the bridge's `YYYY-MM-DD HH-MM-SS` stamp, the only thing this module
/// uses to order derivatives. Anything else is kept until the dated files have paid the budget.
fn has_date_prefix(name: &str) -> bool {
    const DIGITS: [usize; 14] = [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18];
    let bytes = name.as_bytes();
    bytes.len() >= 19
        && DIGITS.iter().all(|&index| bytes[index].is_ascii_digit())
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b' '
        && bytes[13] == b'-'
        && bytes[16] == b'-'
}

/// Remove the oldest derivatives in `directory` until it fits `budget`. A missing directory is an
/// empty cache, not an error: the first import creates it.
///
/// A file that cannot be removed is counted in [`Evicted::failed`] and the pass carries on, because
/// a cache that will not tidy must not stop a person's import.
pub fn evict(directory: &Path, budget: u64) -> std::io::Result<Evicted> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Evicted::default()),
        Err(error) => return Err(error),
    };
    let mut held: Vec<(PathBuf, Held)> = Vec::new();
    for entry in entries {
        let Ok(entry) = entry else { continue };
        // `DirEntry::metadata` does not follow a symbolic link and does not descend into a
        // directory, so neither is ever counted or named as a derivative.
        let Ok(metadata) = entry.metadata() else { continue };
        if !metadata.is_file() {
            continue;
        }
        held.push((
            entry.path(),
            Held {
                name: entry.file_name().to_string_lossy().into_owned(),
                bytes: metadata.len(),
            },
        ));
    }
    let total: u64 = held.iter().map(|(_, file)| file.bytes).sum();
    let files: Vec<Held> = held.iter().map(|(_, file)| file.clone()).collect();
    let mut evicted = Evicted {
        remaining: total,
        ..Evicted::default()
    };
    for name in plan(&files, budget) {
        let Some((path, file)) = held.iter().find(|(_, file)| file.name == name) else {
            continue;
        };
        match std::fs::remove_file(path) {
            Ok(()) => {
                evicted.removed = evicted.removed.saturating_add(1);
                evicted.bytes = evicted.bytes.saturating_add(file.bytes);
                evicted.remaining = evicted.remaining.saturating_sub(file.bytes);
            }
            Err(_) => evicted.failed = evicted.failed.saturating_add(1),
        }
    }
    Ok(evicted)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Evicted, Held, Pruned, evict, plan, prune};

    fn held(name: &str, bytes: u64) -> Held {
        Held {
            name: name.to_string(),
            bytes,
        }
    }

    /// A unique directory under the system's temp folder, so a test never meets another test's
    /// files and never touches a real cache.
    fn scratch(label: &str) -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("sortlens-photos-cache-{}-{unique}-{label}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    /// The names the bridge says the library still holds, as the set the prune compares with.
    fn library(names: &[&str]) -> std::collections::BTreeSet<String> {
        names.iter().map(|name| (*name).to_string()).collect()
    }

    fn file(directory: &Path, name: &str, bytes: usize) -> PathBuf {
        let path = directory.join(name);
        std::fs::write(&path, vec![0x5a; bytes]).unwrap();
        path
    }

    /// A cache that already fits is not touched, whatever its budget says.
    #[test]
    fn a_cache_inside_its_budget_is_left_alone() {
        let files = [held("2026-01-01 10-00-00 a", 10), held("2026-01-02 10-00-00 b", 10)];
        assert!(plan(&files, 20).is_empty());
        assert!(plan(&files, u64::MAX).is_empty());
        assert!(plan(&[], 0).is_empty());
    }

    /// The oldest capture dates go first, and the pass stops as soon as the cache fits: one photo
    /// over budget costs one file, not the whole cache.
    #[test]
    fn the_oldest_capture_dates_go_first_until_the_cache_fits() {
        let files = [
            held("2026-01-01 10-00-00 a", 10),
            held("2026-01-02 10-00-00 b", 10),
            held("2026-01-03 10-00-00 c", 10),
        ];
        assert_eq!(plan(&files, 25), vec!["2026-01-01 10-00-00 a".to_string()]);
        assert_eq!(
            plan(&files, 15),
            vec!["2026-01-01 10-00-00 a".to_string(), "2026-01-02 10-00-00 b".to_string()]
        );
        assert!(plan(&files, 30).is_empty());
    }

    /// A budget below one photo still leaves the newest derivative: the cache is a preview store,
    /// and emptying it would make the library blank until the next import.
    #[test]
    fn the_newest_derivative_survives_a_budget_below_one_photo() {
        let files = [held("2026-01-01 10-00-00 a", 10), held("2026-01-02 10-00-00 b", 10)];
        assert_eq!(plan(&files, 0), vec!["2026-01-01 10-00-00 a".to_string()]);
        assert_eq!(plan(&files, 5), vec!["2026-01-01 10-00-00 a".to_string()]);
    }

    /// A file this build cannot date is kept while a dated derivative can still pay for it, so an
    /// odd name never evicts a photograph's preview.
    #[test]
    fn undated_files_are_kept_while_a_dated_derivative_can_go() {
        let files = [
            held("2026-01-01 10-00-00 a", 10),
            held("2026-03-01 10-00-00 c", 10),
            held("zz-stray.jpg", 10),
        ];
        assert_eq!(plan(&files, 20), vec!["2026-01-01 10-00-00 a".to_string()]);
        assert_eq!(
            plan(&files, 0),
            vec!["2026-01-01 10-00-00 a".to_string(), "zz-stray.jpg".to_string()]
        );
    }

    /// The pass removes only the files the plan names, counts the bytes it freed, and leaves a
    /// directory alone even when its name looks like a derivative's.
    #[test]
    fn an_eviction_pass_removes_the_oldest_files_and_no_directory() {
        let directory = scratch("pass");
        let oldest = file(&directory, "2026-01-01 10-00-00 a", 40);
        let middle = file(&directory, "2026-02-01 10-00-00 b", 40);
        let newest = file(&directory, "2026-03-01 10-00-00 c", 40);
        let nested = directory.join("2026-01-01 10-00-00 not-a-file");
        std::fs::create_dir_all(&nested).unwrap();
        file(&nested, "2026-01-01 10-00-00 kept", 40);

        let evicted = evict(&directory, 100).unwrap();

        assert_eq!(
            evicted,
            Evicted {
                removed: 1,
                bytes: 40,
                remaining: 80,
                failed: 0
            }
        );
        assert!(!oldest.exists(), "the oldest derivative is the one that goes");
        assert!(middle.exists(), "the pass stops as soon as the cache fits");
        assert!(newest.exists());
        assert!(nested.is_dir(), "a directory is never a derivative to delete");
        std::fs::remove_dir_all(&directory).unwrap();
    }

    /// A cache that does not exist yet is empty, not an error: the first import creates it.
    #[test]
    fn a_missing_cache_directory_evicts_nothing() {
        let path = std::env::temp_dir().join(format!("sortlens-photos-cache-absent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        assert_eq!(evict(&path, 0).unwrap(), Evicted::default());
    }

    /// A preview whose photo the person deleted in Photos is removed; every preview the library
    /// still names is kept, including an older page's.
    #[test]
    fn a_preview_of_a_photo_the_library_no_longer_holds_goes() {
        let directory = scratch("library-prune");
        let kept = file(&directory, "2026-01-01 10-00-00 a.jpg", 20);
        let older = file(&directory, "2025-05-02 09-30-00 b.jpg", 20);
        let gone = file(&directory, "2026-02-03 11-45-00 c.jpg", 20);
        let library = library(&["2026-01-01 10-00-00 a.jpg", "2025-05-02 09-30-00 b.jpg"]);

        let pruned = prune(&directory, &library).unwrap();

        assert_eq!(pruned, Pruned { removed: 1, failed: 0 });
        assert!(!gone.exists(), "the deleted photo's preview is what goes");
        assert!(kept.exists(), "a photo the library still names keeps its preview");
        assert!(older.exists(), "an older page's preview is not the newest page's casualty");
        std::fs::remove_dir_all(&directory).unwrap();
    }

    /// An answer with no names is an answer this build cannot trust, not a library with no photos:
    /// a permission revoked between the page and the pass must not empty the cache.
    #[test]
    fn an_empty_library_answer_removes_nothing() {
        let directory = scratch("library-empty");
        let preview = file(&directory, "2026-01-01 10-00-00 a.jpg", 20);

        assert_eq!(prune(&directory, &library(&[])).unwrap(), Pruned::default());
        assert!(preview.exists(), "an empty answer never wipes a person's previews");
        std::fs::remove_dir_all(&directory).unwrap();
    }

    /// Only JPEG previews directly inside the cache are candidates: the catalog is elsewhere, a
    /// directory is never a preview, and a symbolic link's target is never removed.
    #[test]
    fn only_jpeg_previews_directly_in_the_cache_are_candidates() {
        let directory = scratch("library-kind");
        let stray = file(&directory, "notes.txt", 5);
        let directory_entry = directory.join("2026-01-01 10-00-00 trick.jpg");
        std::fs::create_dir_all(&directory_entry).unwrap();
        let inside = file(&directory_entry, "2026-01-01 10-00-00 inner.jpg", 5);

        let pruned = prune(&directory, &library(&["2026-01-01 10-00-00 a.jpg"])).unwrap();

        assert_eq!(pruned, Pruned::default());
        assert!(stray.exists(), "a file this build did not name is not a preview");
        assert!(inside.exists(), "a directory is not descended into");
        std::fs::remove_dir_all(&directory).unwrap();
    }

    /// The first import creates the folder, so a missing cache is nothing to prune.
    #[test]
    fn a_missing_cache_directory_prunes_nothing() {
        let path = std::env::temp_dir().join(format!("sortlens-photos-prune-absent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        assert_eq!(prune(&path, &library(&["2026-01-01 10-00-00 a.jpg"])).unwrap(), Pruned::default());
        assert_eq!(prune(&path, &library(&[])).unwrap(), Pruned::default());
    }

    /// A symbolic link is not a derivative: following one could delete a file outside the cache.
    #[cfg(unix)]
    #[test]
    fn a_symbolic_link_is_not_a_derivative_and_its_target_survives() {
        let directory = scratch("link-cache");
        let outside = scratch("link-target").join("original.jpg");
        std::fs::write(&outside, vec![0x5a; 10]).unwrap();
        let link = directory.join("2026-01-01 10-00-00 link.jpg");
        std::os::unix::fs::symlink(&outside, &link).unwrap();

        let evicted = evict(&directory, 0).unwrap();

        assert_eq!(evicted, Evicted::default());
        assert!(link.symlink_metadata().is_ok(), "the link stays where it is");
        assert!(outside.exists(), "the link's target is never removed");
        std::fs::remove_dir_all(&directory).unwrap();
        std::fs::remove_dir_all(outside.parent().unwrap()).unwrap();
    }
}
