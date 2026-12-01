//! What the last frame asked for, remembered until the catalog changes.
//!
//! Every view asks whole-library questions: the order of the grid, the position under a photograph,
//! the keyword list, the library's totals, the memories cards, the map's pins. Each of those walks
//! every photo, and most of them also sort and clone the whole library — once per frame, because a
//! frame is where a view draws. On a library of a thousand that is a handful of milliseconds a frame
//! in a release build and ten times that in a development one; on the detail view, whose position and
//! four lookahead thumbnails all ask for the same order, it was six sorts and six thousand
//! allocations per frame.
//!
//! The answers all follow one number, the catalog's
//! [`revision`](sortlens_catalog::Catalog::revision), which every applied operation moves — including
//! an undo, which applies an inverse through the same funnel. One struct remembers them against that
//! number, and one bump empties it, so a stale answer cannot outlive the change that made it stale.
//!
//! Nothing here is unbounded: one order per filter and sort actually asked for (a frame asks for one,
//! the timeline for two), one answer each for the totals, the keyword list, the memories cards and the
//! pins, the folder being browsed and the folder it sits in, one set of map dots per zoom actually
//! zoomed to, the packs as the folder last looked, and the change log as deep as one window shows it.

use crate::{HistoryEntry, PackSummary};
use sortlens_catalog::{Filter, Photo, Sort, TagOrder};
use sortlens_core::PhotoId;
use sortlens_insights::Insights;
use sortlens_memories::Memories;
use std::sync::Arc;

/// How many different view orders to keep.
///
/// The detail view asks for one, the grid for one, and the timeline for its first and its last date.
/// Four is comfortably more than any view needs and small enough that a filter typed one character
/// at a time cannot grow it.
const ORDERS: usize = 4;

/// How many folder scopes to keep: the subfolders of the folder being browsed, and of the one before.
const SCOPES: usize = 4;

/// How many zoom levels' worth of map dots to keep, for a wheel that is scrolled back and forth.
const ZOOMS: usize = 8;

/// A keyword list: every word in use, with how many photos carry it.
pub type KeywordList = Arc<Vec<(String, usize)>>;

/// The subfolders of one scope: the root and the relative prefix asked about, and what was under it.
pub type FolderScope = (String, String, Arc<Vec<(String, usize)>>);

/// What the packs folder looked like when it was read: how many pack files there are, their total
/// size, and the newest modification.
///
/// A pack is a file a person drops into the library, so a list remembered against the catalog's
/// revision alone would not notice one arriving — no operation was applied. The stamp is what can
/// change without the revision moving, and it costs one directory read and one stat per pack.
pub type PackStamp = (usize, u64, Option<std::time::SystemTime>);

/// A file or folder as it looked when the basemap was last read: its length and modified time.
pub type FileStamp = Option<(u64, Option<std::time::SystemTime>)>;

/// What the basemap looked like when it was last opened: the tile folder, the archive and the
/// folder's attribution file, each as a length and a modified time.
///
/// The basemap is not part of the catalog's revision — a credit written or an archive dropped in is
/// not an operation — so it needs a stamp of its own, and the tile folder is not walked here: the
/// folder's own modification moves when a zoom level is added, which is the shape change that
/// matters. Tiles inside a zoom that already exists are read from disk as they are drawn.
pub type TileStamp = (FileStamp, FileStamp, FileStamp);

/// Answers derived from every photo, held until the catalog's revision moves.
#[derive(Default)]
pub struct Memos {
    /// The revision these answers were computed from; zero with no library open.
    pub revision: u64,
    /// Filtered, sorted orders, most recently asked for last.
    pub orders: Vec<(Filter, Sort, Arc<Vec<Photo>>)>,
    /// The photographs that carry a location, and where they were taken.
    pub located: Option<Arc<Vec<(PhotoId, sortlens_geo::LatLon)>>>,
    /// The library's totals and breakdowns.
    pub insights: Option<Arc<Insights>>,
    /// The memories cards, with the day of the year they were built for.
    pub memories: Option<(i64, Arc<Memories>)>,
    /// The keyword list in each order it has been asked for.
    pub vocabulary: Vec<(TagOrder, KeywordList)>,
    /// Photo counts per root, as the sidebar asks for them on every frame.
    pub roots: Option<Arc<Vec<(String, usize)>>>,
    /// The immediate subfolders of each scope that has been browsed.
    pub folders: Vec<FolderScope>,
    /// The map's dots at each zoom that has been drawn.
    pub places: Vec<(u8, Arc<Vec<sortlens_geo::Cluster>>)>,
    /// The packs folder as it looked, and the packs that were in it.
    pub packs: Option<(PackStamp, Arc<Vec<PackSummary>>)>,
    /// The change log, read as deep as the one window that shows it.
    pub history: Option<(usize, Arc<Vec<HistoryEntry>>)>,
    /// How many photos are queued for a metadata retry, as the Health panel asks every frame.
    pub retry: Option<usize>,
    /// How many photos have no camera and no date, asked for on the same frame.
    pub exifless: Option<usize>,
    /// The basemap as it looked, and the answer it gave.
    pub tileset: Option<(
        TileStamp,
        Option<Result<sortlens_geo::tiles::TileSet, sortlens_geo::tiles::TileError>>,
    )>,
}

impl Memos {
    /// Empty every answer that belongs to another revision.
    ///
    /// Called with the catalog's revision on every read through [`crate::Engine::memos`], so a write
    /// needs to remember nothing: the next frame sees the new number and the struct starts over.
    pub fn adopt(&mut self, revision: u64) {
        if self.revision != revision {
            *self = Self {
                revision,
                ..Self::default()
            };
        }
    }

    /// The order remembered for this filter and sort, if one is.
    pub fn order(&self, filter: &Filter, sort: Sort) -> Option<Arc<Vec<Photo>>> {
        self.orders
            .iter()
            .find(|(kept_filter, kept_sort, _)| *kept_sort == sort && kept_filter == filter)
            .map(|(_, _, order)| Arc::clone(order))
    }

    /// Remember an order, keeping the list short.
    pub fn remember_order(&mut self, filter: Filter, sort: Sort, order: Arc<Vec<Photo>>) {
        self.orders
            .retain(|(kept_filter, kept_sort, _)| !(*kept_sort == sort && *kept_filter == filter));
        if self.orders.len() == ORDERS {
            self.orders.remove(0);
        }
        self.orders.push((filter, sort, order));
    }

    /// The keyword list in this order, if it is remembered.
    pub fn keyword_list(&self, order: TagOrder) -> Option<KeywordList> {
        self.vocabulary
            .iter()
            .find(|(kept, _)| *kept == order)
            .map(|(_, list)| Arc::clone(list))
    }

    /// Remember the keyword list in one order.
    pub fn remember_keyword_list(&mut self, order: TagOrder, list: KeywordList) {
        self.vocabulary.push((order, list));
    }

    /// The subfolders remembered for this scope, if they are.
    pub fn folders_of(&self, root: &str, prefix: &str) -> Option<Arc<Vec<(String, usize)>>> {
        self.folders
            .iter()
            .find(|(kept_root, kept_prefix, _)| kept_root == root && kept_prefix == prefix)
            .map(|(_, _, folders)| Arc::clone(folders))
    }

    /// Remember the subfolders of one scope, keeping the list short.
    pub fn remember_folders(&mut self, root: &str, prefix: &str, folders: Arc<Vec<(String, usize)>>) {
        self.folders
            .retain(|(kept_root, kept_prefix, _)| !(kept_root == root && kept_prefix == prefix));
        if self.folders.len() == SCOPES {
            self.folders.remove(0);
        }
        self.folders.push((root.to_string(), prefix.to_string(), folders));
    }

    /// The map's dots at this zoom, if that zoom has been clustered.
    pub fn places_at(&self, zoom: u8) -> Option<Arc<Vec<sortlens_geo::Cluster>>> {
        self.places
            .iter()
            .find(|(kept, _)| *kept == zoom)
            .map(|(_, clusters)| Arc::clone(clusters))
    }

    /// Remember the dots at one zoom, keeping the list short.
    pub fn remember_places(&mut self, zoom: u8, clusters: Arc<Vec<sortlens_geo::Cluster>>) {
        self.places.retain(|(kept, _)| *kept != zoom);
        if self.places.len() == ZOOMS {
            self.places.remove(0);
        }
        self.places.push((zoom, clusters));
    }
}
