//! The last page the phone read from its paired desktop, kept for the next launch.
//!
//! A phone loses its network in a lift, a tunnel or a train, and the reference app does not go
//! blank when it does: `ios-app/src/hooks/useBrowse.ts` writes every answered browse window to
//! AsyncStorage (at most 180 rows and eight questions, with paths, GPS, camera facts and keywords
//! stripped) and paints that snapshot when the Mac does not answer. This module is the same
//! snapshot for this build: one small JSON file beside the app's caches, one question, the rows
//! the desktop listed, and the address that answered.
//!
//! It is a cache, never a library: nothing here is a photograph, a decision or a credential, the
//! file is safe to delete, and a damaged one reads as no snapshot rather than as a refusal. The
//! rows a snapshot holds are only painted under the sentence that says the desktop could not be
//! read, so a stale page is never mistaken for a live one.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sortlens_engine::{Filter, Sort};
use sortlens_remote::client::RemotePage;

/// The file's name inside the app's cache folder.
pub const NAME: &str = "remote-page.json";

/// The most rows one snapshot keeps. The reference caps a browse snapshot at 180 rows; a phone
/// page is 24, so the cap only matters when a build asks for far more.
pub const MAX_ROWS: usize = 180;

/// Where the snapshot lives: the app's own cache folder, never beside the library.
#[must_use]
pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("Cache").join(NAME)
}

/// One answered page, and the question it answered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// When the page landed, in seconds since the Unix epoch. Zero for a file without one.
    #[serde(default)]
    pub saved: u64,
    /// The desktop's address as the pairing typed it, so a snapshot is never painted over a
    /// different desktop's rows.
    pub host: String,
    /// The port that answered.
    pub port: u16,
    /// The question this page answers.
    pub filter: Filter,
    /// The order it was asked in, by [`sortlens_catalog::Sort::id`].
    pub sort: String,
    /// The rows it listed, and the counts that belong to them.
    pub page: RemotePage,
}

impl Snapshot {
    /// Whether this snapshot answers the same desktop's same question.
    #[must_use]
    pub fn answers(&self, host: &str, port: u16, filter: &Filter, sort: Sort) -> bool {
        self.host == host && self.port == port && self.filter == *filter && Sort::parse(&self.sort) == sort
    }

    /// The same snapshot with its rows bounded to what the cache is willing to keep.
    #[must_use]
    pub fn bounded(mut self) -> Self {
        self.page.photos.truncate(MAX_ROWS);
        self
    }
}

/// Keep `snapshot` for the next launch. A failure is returned, never fatal: a cache that cannot
/// be written must never stand between a person and their photographs.
pub fn save(path: &Path, snapshot: &Snapshot) -> Result<(), String> {
    let bytes = serde_json::to_vec(&snapshot.clone().bounded()).map_err(|error| error.to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    }
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, &bytes).map_err(|error| error.to_string())?;
    std::fs::rename(&temp, path).map_err(|error| error.to_string())
}

/// The snapshot a previous run kept, if it is still readable.
#[must_use]
pub fn load(path: &Path) -> Option<Snapshot> {
    let text = std::fs::read(path).ok()?;
    serde_json::from_slice::<Snapshot>(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sortlens_core::PhotoId;
    use sortlens_remote::client::RemotePhoto;

    fn photo(id: u64, name: &str) -> RemotePhoto {
        RemotePhoto {
            id: PhotoId(id),
            name: name.to_owned(),
            width: 4032,
            height: 3024,
            size: 4_800_000,
            key: id.wrapping_mul(7).wrapping_add(1),
            rating: 3,
            flag: "pick".to_owned(),
            label: Some(sortlens_core::ColorLabel::Green),
            tags: vec!["dunes".to_owned()],
        }
    }

    fn snapshot(photos: Vec<RemotePhoto>) -> Snapshot {
        Snapshot {
            saved: 1_767_000_000,
            host: "192.0.2.10".to_owned(),
            port: 47_831,
            filter: Filter {
                text: "beach".to_owned(),
                min_rating: 2,
                ..Filter::default()
            },
            sort: Sort::Rating.id().to_owned(),
            page: RemotePage {
                total: 412,
                offset: 0,
                photos,
                rev: 7,
            },
        }
    }

    /// The kept page round-trips through the file and answers exactly one question of one
    /// desktop: a filter, an order, a host and a port are all part of the identity.
    #[test]
    fn a_kept_page_answers_only_the_question_and_desktop_it_was_read_with() {
        let fixture = sortlens_testkit::Fixture::new("page-cache-roundtrip");
        let file = path(fixture.root());
        let kept = snapshot(vec![photo(1, "IMG_0001.jpg"), photo(2, "IMG_0002.heic")]);
        save(&file, &kept).expect("the cache writes");
        let back = load(&file).expect("the cache reads back");
        assert_eq!(back, kept, "the rows, the question and the address survive");
        assert!(back.answers("192.0.2.10", 47_831, &kept.filter, Sort::Rating));
        assert!(!back.answers("192.0.2.11", 47_831, &kept.filter, Sort::Rating), "another desktop");
        assert!(!back.answers("192.0.2.10", 47_832, &kept.filter, Sort::Rating), "another port");
        assert!(
            !back.answers("192.0.2.10", 47_831, &Filter::default(), Sort::Rating),
            "another filter"
        );
        assert!(!back.answers("192.0.2.10", 47_831, &kept.filter, Sort::Natural), "another order");
    }

    /// A cache written before the row carried the computer's content key still opens: the row
    /// reads 0, which matches no file, rather than failing the whole page.
    #[test]
    fn a_page_cached_before_the_key_still_opens() {
        let fixture = sortlens_testkit::Fixture::new("page-cache-old-key");
        let file = path(fixture.root());
        let mut old = serde_json::to_value(snapshot(vec![photo(1, "IMG_0001.jpg")])).expect("a page");
        for row in old["page"]["photos"].as_array_mut().expect("rows") {
            row.as_object_mut().expect("a row").remove("key");
        }
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("the cache folder");
        std::fs::write(&file, serde_json::to_vec(&old).expect("old bytes")).expect("the old cache");
        let back = load(&file).expect("an old cache still opens");
        assert_eq!(back.page.photos[0].key, 0, "a row with no key reads none, not a refusal");
        assert_eq!(back.page.photos[0].name, "IMG_0001.jpg", "the rest of the row survives");
    }
    /// A file that is missing, empty or torn is no snapshot: the phone shows nothing rather than
    /// a page it cannot vouch for.
    #[test]
    fn a_missing_or_damaged_file_is_no_snapshot() {
        let fixture = sortlens_testkit::Fixture::new("page-cache-damaged");
        let file = path(fixture.root());
        assert!(load(&file).is_none(), "nothing kept yet");
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("the cache folder");
        std::fs::write(&file, b"").expect("an empty file");
        assert!(load(&file).is_none(), "an empty file is not a page");
        std::fs::write(&file, b"{\"host\": \"192.0.2.10\", \"page\": {}").expect("a torn file");
        assert!(load(&file).is_none(), "a torn file is not a page");
        // And a fresh save repairs it rather than refusing to write over the damage.
        let kept = snapshot(vec![photo(1, "IMG_0001.jpg")]);
        save(&file, &kept).expect("a torn cache is replaced");
        assert_eq!(load(&file).expect("the fresh page"), kept);
    }

    /// The file is a cache of rows, never a credential and never a path: it names photographs the
    /// way the desktop's page names them and nothing about the phone or the person.
    #[test]
    fn the_kept_file_holds_rows_and_never_a_credential_or_a_path() {
        let fixture = sortlens_testkit::Fixture::new("page-cache-secret");
        let file = path(fixture.root());
        save(&file, &snapshot(vec![photo(1, "IMG_0001.jpg")])).expect("the cache writes");
        let text = std::fs::read_to_string(&file).expect("the cache reads");
        for absent in ["token", "Bearer", "/Users/", "Library/", "password"] {
            assert!(!text.contains(absent), "the kept page holds no {absent}: {text}");
        }
        assert!(text.contains("IMG_0001.jpg"), "the rows are what is kept");
    }

    /// The cache is bounded: a page far larger than a phone asks for is trimmed rather than
    /// growing the file without end.
    #[test]
    fn a_kept_page_is_bounded_to_what_the_cache_will_carry() {
        let fixture = sortlens_testkit::Fixture::new("page-cache-bounded");
        let file = path(fixture.root());
        let many: Vec<RemotePhoto> = (0..MAX_ROWS as u64 + 20).map(|id| photo(id, "row.jpg")).collect();
        save(&file, &snapshot(many)).expect("the cache writes");
        let back = load(&file).expect("the cache reads back");
        assert_eq!(back.page.photos.len(), MAX_ROWS);
        assert_eq!(
            back.page.photos[MAX_ROWS - 1].id,
            PhotoId(MAX_ROWS as u64 - 1),
            "the newest rows stay"
        );
    }
}
