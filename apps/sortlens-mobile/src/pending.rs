//! The changes the phone asked its paired desktop for that the desktop has not confirmed yet.
//!
//! A phone loses the desktop in a lift, a tunnel or a sleeping Mac, and a rating or a keyword
//! tapped in that minute must not simply vanish: the reference app stages its unsent work and
//! offers it again, and M9 names offline/queued edits as part of the remote write surface. This
//! module is the queue's file: one small JSON document beside the page cache, keyed by the
//! desktop's address and port so a later pairing never spends an edit on a different library.
//!
//! It holds no credential, no path and no photograph — an edit names a `PhotoId` and the fact
//! the person asked for. The file is safe to delete, and a damaged one reads as no queue rather
//! than as a refusal, because a cache that cannot be read must never stand between a person and
//! their library.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sortlens_core::{ColorLabel, Flag, PhotoId};

/// The file's name inside the app's cache folder.
pub const NAME: &str = "remote-edits.json";

/// The most edits one queue holds. A phone offline for a week cannot grow an unbounded file;
/// the bound is generous because a person culling on a train taps many frames in one sitting.
pub const MAX_EDITS: usize = 32;

/// The fact one remote write asked the desktop to store (M9's remote write surface).
///
/// It is the queue's unit as well as the worker's request, so a held edit and a fresh one are
/// the same value and the file needs no second vocabulary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnnotationWrite {
    /// These stars, 0–5 the way the bar names them.
    Rated(u8),
    /// This pick/reject mark, `Flag::None` to clear it.
    Flagged(Flag),
    /// This colour label, `None` to clear it.
    Labelled(Option<ColorLabel>),
    /// This keyword, added or removed.
    Keyword(String, bool),
}

impl AnnotationWrite {
    /// Whether two writes name the same fact on one photograph, so a held one can be replaced
    /// rather than queued twice: a person who taps five stars three times means five stars.
    #[must_use]
    pub fn same_fact(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Rated(_), Self::Rated(_)) | (Self::Flagged(_), Self::Flagged(_)) | (Self::Labelled(_), Self::Labelled(_)) => true,
            (Self::Keyword(word, add), Self::Keyword(other, other_add)) => word == other && add == other_add,
            _ => false,
        }
    }
}

/// One held change: the photograph it names and the fact it asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edit {
    /// The desktop's row.
    pub id: PhotoId,
    /// What the person asked the desktop to store.
    pub kind: AnnotationWrite,
}

/// The queue as the next launch reads it, and the desktop it belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    /// The desktop's address as the pairing typed it.
    pub host: String,
    /// The port it answered on.
    pub port: u16,
    /// The held changes, oldest first.
    pub edits: Vec<Edit>,
}

impl Snapshot {
    /// Whether this queue belongs to the desktop the link is paired with now.
    #[must_use]
    pub fn answers(&self, host: &str, port: u16) -> bool {
        self.host == host && self.port == port
    }

    /// The same queue bounded to what the cache is willing to keep, dropping the oldest first.
    #[must_use]
    pub fn bounded(mut self) -> Self {
        if self.edits.len() > MAX_EDITS {
            self.edits.drain(..self.edits.len() - MAX_EDITS);
        }
        self
    }
}

/// Where the queue lives: the app's own cache folder, never beside the library.
#[must_use]
pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("Cache").join(NAME)
}

/// Keep `snapshot` for the next launch. A failure is returned, never fatal: a queue that cannot
/// be written must never stop the change from being tried now.
pub fn save(path: &Path, snapshot: &Snapshot) -> Result<(), String> {
    let bytes = serde_json::to_vec(&snapshot.clone().bounded()).map_err(|error| error.to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    }
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, &bytes).map_err(|error| error.to_string())?;
    std::fs::rename(&temp, path).map_err(|error| error.to_string())
}

/// The queue a previous run kept, if it is still readable and in the shape this build writes.
#[must_use]
pub fn load(path: &Path) -> Option<Snapshot> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice::<Snapshot>(&bytes).ok().map(Snapshot::bounded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(id: u64, kind: AnnotationWrite) -> Edit {
        Edit { id: PhotoId(id), kind }
    }

    fn scratch(name: &str) -> PathBuf {
        std::env::temp_dir()
            .join(format!("sortlens-pending-{name}-{}", std::process::id()))
            .join(NAME)
    }

    #[test]
    fn a_held_queue_round_trips_through_the_file() {
        let path = scratch("round-trip");
        let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
        let snapshot = Snapshot {
            host: "192.168.1.20".to_string(),
            port: 8787,
            edits: vec![
                edit(7, AnnotationWrite::Rated(5)),
                edit(7, AnnotationWrite::Flagged(Flag::Reject)),
                edit(8, AnnotationWrite::Labelled(Some(ColorLabel::Green))),
                edit(8, AnnotationWrite::Keyword("shore".to_string(), true)),
            ],
        };
        save(&path, &snapshot).expect("the queue writes");
        let back = load(&path).expect("the queue reads");
        assert_eq!(back, snapshot, "every fact survives the file unchanged");
        assert!(back.answers("192.168.1.20", 8787), "it belongs to the desktop that answered");
        assert!(!back.answers("192.168.1.20", 8786), "a different port is a different desktop");
        assert!(!back.answers("192.168.1.21", 8787));
        let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
    }

    #[test]
    fn a_torn_queue_reads_as_none() {
        let path = scratch("torn");
        let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
        std::fs::write(&path, b"{\"host\": \"192.168.1.20\",").expect("a torn file");
        assert!(load(&path).is_none(), "a damaged queue is no queue, never a refusal");
        assert!(load(&path.with_file_name("absent.json")).is_none());
        let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
    }

    #[test]
    fn the_queue_keeps_the_newest_edits_and_no_more() {
        let edits: Vec<Edit> = (0..MAX_EDITS as u64 + 8).map(|id| edit(id, AnnotationWrite::Rated(3))).collect();
        let bounded = Snapshot {
            host: String::new(),
            port: 0,
            edits,
        }
        .bounded();
        assert_eq!(bounded.edits.len(), MAX_EDITS);
        assert_eq!(bounded.edits[0].id, PhotoId(8), "the oldest are what a bound drops");
        assert_eq!(bounded.edits[MAX_EDITS - 1].id, PhotoId(MAX_EDITS as u64 + 7));
    }

    #[test]
    fn a_fact_is_replaced_rather_than_queued_twice() {
        assert!(AnnotationWrite::Rated(5).same_fact(&AnnotationWrite::Rated(0)));
        assert!(AnnotationWrite::Flagged(Flag::Pick).same_fact(&AnnotationWrite::Flagged(Flag::Reject)));
        assert!(AnnotationWrite::Keyword("shore".to_string(), true).same_fact(&AnnotationWrite::Keyword("shore".to_string(), true)));
        assert!(
            !AnnotationWrite::Keyword("shore".to_string(), true).same_fact(&AnnotationWrite::Keyword("shore".to_string(), false)),
            "adding and removing the same word are different asks"
        );
        assert!(!AnnotationWrite::Rated(5).same_fact(&AnnotationWrite::Flagged(Flag::Pick)));
        assert!(!AnnotationWrite::Labelled(None).same_fact(&AnnotationWrite::Rated(0)));
    }
}
