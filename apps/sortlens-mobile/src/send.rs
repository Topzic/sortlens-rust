//! The phone's link to a paired desktop (SL-J04/J05 from the app).
//!
//! One link, one pairing, one queue. The protocol is `sortlens_remote`'s — the same wire the
//! loopback harness proves against the real server — and this module is only the state around it:
//! the pairing a person typed a code into, the queue a send action fills, and the surface the
//! shell's Settings section paints every frame. The link never blocks a frame: pairing and
//! sending each run on their own thread and are polled, the way the engine's scan is.
//!
//! The keep-or-remove toggle (SL-J05) rides on every queued photograph and the ack answers with
//! the decision. This module carries the "remove" half out through the engine's audited delete
//! path ([remove_from_phone]), which re-checks each file before touching it and sends it to the
//! phone's trash; a file whose bytes moved since it was indexed is refused rather than destroyed.
//!
//! The one unsafe allowance is a test's: it keeps the discovery port under the platform's
//! SO_REUSEPORT group (`hold_reuse_port`) so a scan's bind cannot lose the port a probe just
//! closed. No shipping code in this module is unsafe.
#![allow(unsafe_code)]

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use sortlens_core::{CollectionId, PhotoId};
use sortlens_cull::trash::Mode;
use sortlens_engine::Engine;
use sortlens_remote::client::{
    Abort, Client, ClientError, DownloadProgress, RemotePage, RenditionChoice, RenditionSizes, SNAPSHOT_PAGE, SnapshotAnswer, Wire,
};
use sortlens_remote::discovery::{self, Finder, Found};
use sortlens_remote::send::{SendItem, SendOutcome, SendQueue};
use sortlens_remote::tls::Pin;
use sortlens_ui::{DownloadProgressState, LinkState, RemoteBrowse, RemoteRow, SendAttempt, SendCandidate, SendSurface, i18n};

use crate::copy::{self, CopyReport};
use crate::page_cache;
use crate::pending;
use crate::share;

/// The name this phone records itself under when it pairs.
pub const DEVICE: &str = "Sortlens phone";

/// The wire to `addr`, or the sentence a plain link off this machine earns (SL-J11.8).
///
/// The rule is `sortlens_remote`'s and is asked here before a worker spends a pairing code or a
/// token: off this machine a link must be pinned TLS, so every route — the page, the snapshot, a
/// picture, a write, a send — passes through this one door.
fn link_wire(addr: String, pin: Option<Pin>) -> Result<Wire, String> {
    Wire::new(addr, pin).map_err(|error| error.to_string())
}

/// Seconds since the Unix epoch, for a cache's stamp. A clock that cannot name the epoch reads
/// zero, which the page cache treats as "no stamp" rather than as a date in 1970.
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// What a pairing attempt reported, once it lands.
type PairResult = Result<(String, String), String>;

/// One pairing attempt in flight: the address it aimed at and the worker's answer slot.
///
/// The address is kept here, not applied when the tap lands: a failed pairing must not leave the
/// phone pointing at a desktop it never paired with, and a successful one must remember the
/// address the token belongs to (the settings file stores both or neither).
struct PairAttempt {
    host: String,
    port: u16,
    answer: Arc<Mutex<Option<PairResult>>>,
    /// The fingerprint the attempt's wire trusts, adopted only when the desktop answers with a
    /// token: a failed attempt must not leave the link pinned to a digest nothing vouched for.
    pin: Option<Pin>,
}

/// One connection test in flight (`GET /health`, no token, SL-J07): the address it asked and
/// the worker's answer slot. It exists so a person can learn that the address is wrong before
/// a pairing code is spent on it — the test stores nothing either way.
struct Check {
    host: String,
    port: u16,
    answer: Arc<Mutex<Option<Result<(), String>>>>,
}

/// One revocation in flight (SL-J11.8): the worker's answer slot. The token it hands back is
/// this phone's own, so the only fact worth keeping is whether the desktop said it is gone.
struct Revocation {
    answer: Arc<Mutex<Option<Result<(), String>>>>,
}

/// One discovery scan in flight: the socket the phone listens on and the worker's answer
/// slot. It exists so a person can fill the address and the fingerprint from what a desktop
/// announced instead of typing both — and nothing is stored until a pairing succeeds.
struct Discover {
    answer: Arc<Mutex<Option<Vec<Found>>>>,
}

/// One read of the paired desktop's library in flight (M8's remote library): the page it asked
/// for and the worker's answer slot. The read is the phone's first remote browse, and it takes
/// the wire the pairing made — the same address, token and pinned certificate — so a browse
/// cannot be a second, unpinned connection.
struct Shelf {
    /// The offset the request asked to start at, so the answer can be checked against it.
    offset: usize,
    /// The question this page answers, recorded on the answer so the link knows which rows it
    /// holds: a read with a different filter must not append to these.
    filter: sortlens_engine::Filter,
    /// The order the desktop answered in, for the same reason.
    sort: sortlens_engine::Sort,
    answer: Arc<Mutex<Option<Result<RemotePage, String>>>>,
}

/// One read of the paired desktop's whole catalogue in flight (SL-J11.4): the worker's answer
/// slot. The snapshot is the mirror's source; a read is one command on the same paired wire the
/// page uses, never a second, unpinned connection or a second API.
struct SnapshotRead {
    answer: Arc<Mutex<Option<Result<SnapshotAnswer, String>>>>,
}

/// What one copy from the computer answered (SL-J11.7): the files the folder proves, and the
/// library reader's refusal when the bytes landed but the phone's catalog did not index them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyAnswer {
    /// The bytes written and the files already holding the same content.
    pub report: CopyReport,
    /// Why the phone's library could not read the folder, if it could not.
    pub library_error: Option<String>,
    /// Whether the person cancelled the download run before completion.
    pub cancelled: bool,
    /// What a move then asked the computer for (SL-J11.7): the removal of exactly the rows this
    /// phone verified, or the computer's reason for not removing them. A copy run carries `None`,
    /// and so does a move that landed nothing.
    pub removed: Option<Result<copy::Removal, String>>,
}

/// One copy from the computer into this phone's own library in flight.
struct Copying {
    answer: Arc<Mutex<Option<Result<CopyAnswer, String>>>>,
    progress: Arc<Mutex<DownloadProgressState>>,
    cancel: Abort,
}

/// One in-flight `GET /rendition/<id>/sizes` fetch for the remote share sheet (SL-J12 S7b).
struct ShareSizesJob {
    photo_id: PhotoId,
    cancel: Abort,
    answer: Arc<Mutex<Option<Result<RenditionSizes, String>>>>,
}

/// One in-flight streaming download of a chosen share rendition to a temp file (SL-J12 S7b).
struct ShareDownloadJob {
    photo_id: PhotoId,
    cancel: Abort,
    progress: Arc<Mutex<DownloadProgress>>,
    answer: Arc<Mutex<Option<Result<PathBuf, String>>>>,
}

/// How many rows one page of the desktop's library asks for. A phone grid shows about a dozen
/// at once, so a window this size fills a screen and then keeps a scroll's worth in reserve.
pub const REMOTE_PAGE_LIMIT: usize = 24;

/// The edge the phone asks the desktop's thumbnail route for: a 2-column grid on a 402-point
/// screen is about 180 points per cell, so 320 is the next step the server's own ladder serves
/// without carrying a full-size frame over the wire.
pub const REMOTE_THUMB_EDGE: u32 = 320;

/// How many thumbnails the link keeps, in bytes or in count. The shell keeps a matching bounded
/// set of decoded textures; this bound is what stops a browse from holding a whole library's
/// pictures in the phone's memory as it pages.
pub const REMOTE_THUMB_CACHE: usize = 64;

/// The edge the phone reads a desktop photograph's preview at in the viewer: the host's detail
/// tier (1024 px). A viewer that asked for a full-size frame on open would waste bandwidth on a
/// 402-point screen.
pub const PREVIEW_EDGE: u32 = sortlens_thumbs::DETAIL;

/// The edge the phone reads when pinching or zooming past [`PREVIEW_EDGE`] (SL-J12 S6): 2048 px.
pub const FULL_EDGE: u32 = sortlens_thumbs::derived::Tier::Full.edge();

/// Maximum edge decoded onto the GPU when explicitly displaying an original file (SL-J12 S6).
pub const ORIGINAL_DECODE_CAP: u32 = 4096;

/// How many decoded viewer tiers (`Preview` / `Full`) stay warm in memory across swipes.
const VIEWER_CACHE_LIMIT: usize = 8;

/// Which derived viewer tier the phone requests over `/thumb/<id>/<edge>` (SL-J12 S6).
///
/// Plain viewing climbs `Preview` (1024 px) -> `Full` (2048 px) only on pinch/zoom and never
/// requests `/original`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViewerTier {
    /// Fits any phone screen at 1× (1024 px).
    Preview,
    /// Detail tier fetched once on pinch/zoom past preview resolution (2048 px).
    Full,
}

impl ViewerTier {
    /// Pixel edge sent to `/thumb/<id>/<edge>`.
    #[must_use]
    pub const fn edge(self) -> u32 {
        match self {
            Self::Preview => PREVIEW_EDGE,
            Self::Full => FULL_EDGE,
        }
    }

    /// Map a UI tier size to the viewer rung it asks for.
    #[must_use]
    pub const fn from_edge(edge: u32) -> Self {
        if edge >= FULL_EDGE { Self::Full } else { Self::Preview }
    }
}

/// Outcome of one viewer tier worker job (`Preview` or `Full`, decoded off the UI thread).
#[derive(Debug, Clone)]
pub enum ViewerOutcome {
    /// Decoded pixels ready for immediate GPU upload on the UI thread.
    Decoded(Arc<sortlens_thumbs::Thumbnail>),
    /// Server refusal or decode failure for this tier.
    Refused(String),
}

/// Completed viewer tier job delivered by [`DesktopLink::poll_viewer`].
#[derive(Debug, Clone)]
pub struct ViewerAnswer {
    /// Photograph id requested.
    pub id: PhotoId,
    /// Tier that landed (`Preview` or `Full`).
    pub tier: ViewerTier,
    /// `true` when this job came from idle neighbour prefetch rather than the active photo.
    pub prefetch: bool,
    /// Decoded image or refusal.
    pub outcome: ViewerOutcome,
}

/// Session counters for the viewer ladder (cache hits, active & neighbour cancellations, promotions).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ViewerStats {
    /// Viewer tier requests answered from the in-memory decoded cache without touching the wire.
    pub cache_hits: u64,
    /// Viewer tier decodes delivered to the host.
    pub completed: u64,
    /// Active viewer transfers cancelled by a swipe, zoom upgrade, or viewer close.
    pub focus_cancelled: u64,
    /// Idle neighbour preview prefetches started on the wire.
    pub prefetch_started: u64,
    /// In-flight neighbour preview prefetches cancelled on swipe or close.
    pub prefetch_cancelled: u64,
    /// In-flight neighbour preview prefetches promoted to the active photo on swipe.
    pub prefetch_promoted: u64,
}

/// Live byte progress of an explicit "View original" download (SL-J12 S6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OriginalProgress {
    /// Photograph being downloaded.
    pub id: PhotoId,
    /// Bytes written so far.
    pub done: u64,
    /// Expected total bytes (`0` if unknown).
    pub total: u64,
}

/// Completed outcome of an explicit "View original" request (SL-J12 S6).
#[derive(Debug)]
pub enum OriginalOutcome {
    /// Downloaded and decoded natively on a worker thread.
    Decoded {
        id: PhotoId,
        picture: Arc<sortlens_thumbs::Thumbnail>,
    },
    /// Downloaded, but this device cannot decode the original format (e.g. an unsupported RAW or
    /// video container); the host falls back to `ViewerTier::Full` with a clear status message.
    FallbackToFull { id: PhotoId, reason: String },
    /// Cancelled before completion.
    Cancelled { id: PhotoId },
    /// Transfer failed before the file arrived.
    Failed { id: PhotoId, reason: String },
}

/// Replaceable streaming-download seam for `/original/<id>` (SL-J12 S6 + S7a).
///
/// [`WireOriginalDownloader`] delegates directly to [`Client::download`], which streams chunks to
/// `dest.part`, resumes via HTTP `Range: bytes=` after a drop, reports live byte progress, honours
/// cooperative [`Abort`], and atomically renames `dest.part` onto `dest`.
pub(crate) trait OriginalDownloader: Send + Sync {
    /// Download `/original/<id>` to `dest`, reporting `(done_bytes, total_bytes)` as bytes arrive
    /// and honoring cooperative cancellation via `abort`.
    fn download(&self, id: PhotoId, dest: &Path, abort: &Abort, on_progress: &mut dyn FnMut(u64, u64)) -> Result<u64, String>;
}

/// Production `/original/<id>` downloader riding the paired pinned wire via S7a's streaming
/// [`Client::download`].
struct WireOriginalDownloader {
    addr: String,
    pin: Option<Pin>,
    token: String,
}

impl OriginalDownloader for WireOriginalDownloader {
    fn download(&self, id: PhotoId, dest: &Path, abort: &Abort, on_progress: &mut dyn FnMut(u64, u64)) -> Result<u64, String> {
        if abort.is_tripped() {
            return Err("cancelled".to_owned());
        }
        let wire = link_wire(self.addr.clone(), self.pin)?;
        let mut client = Client::paired(self.token.clone(), wire);
        let downloaded = client
            .download(
                id,
                dest,
                |progress| on_progress(progress.received, progress.total.unwrap_or(0)),
                abort,
            )
            .map_err(|error| error.to_string())?;
        Ok(downloaded.bytes)
    }
}

/// Build a safe unique temporary file path preserving an ASCII alphanumeric extension so
/// [`sortlens_thumbs::decode_file`] can recognize RAW/still containers reliably.
fn temp_original_path(temp_dir: &Path, id: PhotoId, seq: u64, file_name: &str) -> PathBuf {
    let ext = Path::new(file_name)
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .filter(|e| !e.is_empty() && e.len() <= 8 && e.bytes().all(|b| b.is_ascii_alphanumeric()))
        .unwrap_or("bin");
    temp_dir.join(format!("orig-{}-{seq}.{ext}", id.value()))
}

/// Worker body for an explicit "View original" request: downloads via the replaceable
/// [`OriginalDownloader`] seam, decodes natively off the UI thread if supported, falls back to
/// `ViewerTier::Full` on unsupported formats, and always deletes temporary files afterwards.
fn run_original_job(
    downloader: &dyn OriginalDownloader,
    id: PhotoId,
    dest: &Path,
    part: &Path,
    abort: &Abort,
    progress: (&AtomicU64, &AtomicU64),
) -> OriginalOutcome {
    let (done_counter, total_counter) = progress;
    let mut on_progress = |done: u64, total: u64| {
        done_counter.store(done, Ordering::Relaxed);
        if total > 0 {
            total_counter.store(total, Ordering::Relaxed);
        }
    };
    let downloaded = downloader.download(id, dest, abort, &mut on_progress);
    if abort.is_tripped() {
        let _ = std::fs::remove_file(dest);
        let _ = std::fs::remove_file(part);
        return OriginalOutcome::Cancelled { id };
    }
    if let Err(reason) = downloaded {
        let _ = std::fs::remove_file(dest);
        let _ = std::fs::remove_file(part);
        return OriginalOutcome::Failed { id, reason };
    }
    let decoded = sortlens_thumbs::decode_file(dest, ORIGINAL_DECODE_CAP);
    let _ = std::fs::remove_file(dest);
    let _ = std::fs::remove_file(part);
    if abort.is_tripped() {
        return OriginalOutcome::Cancelled { id };
    }
    match decoded {
        Ok(picture) => OriginalOutcome::Decoded {
            id,
            picture: Arc::new(picture),
        },
        Err(error) => OriginalOutcome::FallbackToFull {
            id,
            reason: error.to_string(),
        },
    }
}

/// Which of the wire's two picture routes a painted cell needs (SL-J11.4).
///
/// The thumbnail route carries grid tiers one at a time; the preview route carries the viewer's
/// large read. The boundary is the shell's own preview floor, so a cell the viewer would paint as a
/// preview is the one fetched as a preview — a smaller cell on the preview route would spend the
/// one big read the viewer is waiting for.
#[must_use]
pub fn wants_preview(size: u32) -> bool {
    size >= sortlens_ui::PREVIEW_TIER_FLOOR
}

/// How many thumbnails the phone keeps in flight at once (SL-J12 S3).
pub const THUMB_IN_FLIGHT: usize = 4;

/// How many queued thumbnail jobs the priority queue holds before evicting the lowest priority.
const THUMB_QUEUE_CAP: usize = REMOTE_THUMB_CACHE * 2;

/// Which way the grid is moving, used to rank prefetch cells ahead of the viewport before cells
/// left behind it (SL-J12 S3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScrollDirection {
    /// Scrolling down / forward through the grid (or idle).
    #[default]
    Forward,
    /// Scrolling up / backward through the grid.
    Backward,
}

/// Per-session counters for the phone's thumbnail pipeline (SL-J12 S3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ThumbnailStats {
    /// Requests satisfied from the in-memory decoded cache without touching the wire.
    pub cache_hits: u64,
    /// Requests that missed the in-memory cache and entered the wire pipeline.
    pub cache_misses: u64,
    /// Thumbnails decoded on a worker and handed to the UI thread.
    pub completed: u64,
    /// Thumbnails refused by the server or undecodable.
    pub refused: u64,
    /// Queued jobs dropped before starting because their cell scrolled away.
    pub cancelled_queued: u64,
    /// In-flight jobs aborted (socket closed) because their cell scrolled away.
    pub cancelled_in_flight: u64,
}

impl ThumbnailStats {
    /// Total cancelled thumbnail fetches (queued + in-flight).
    #[must_use]
    pub const fn cancelled(self) -> u64 {
        self.cancelled_queued + self.cancelled_in_flight
    }

    /// Fraction of thumbnail requests answered from cache, in `[0.0, 1.0]`.
    #[must_use]
    pub fn cache_hit_rate(self) -> f64 {
        let total = self.cache_hits + self.cache_misses;
        if total == 0 { 0.0 } else { self.cache_hits as f64 / total as f64 }
    }
}

/// Fetches raw image bytes for `(id, edge)` while honouring cooperative cancellation via `Abort`.
#[cfg(test)]
pub(crate) type ThumbFetch = Arc<dyn Fn(PhotoId, u32, &Abort) -> Result<Vec<u8>, String> + Send + Sync>;

/// Per-worker thumbnail client: one instance lives on each pipeline worker thread and reuses its
/// underlying keep-alive socket across consecutive thumbnails (SL-J12 S4).
trait ThumbWorkerClient: Send {
    fn thumbnail(&mut self, id: PhotoId, edge: u32, abort: &Abort) -> Result<Vec<u8>, String>;
}

/// Factory creating one [`ThumbWorkerClient`] per worker thread when the pipeline spawns.
type ThumbClientFactory = Arc<dyn Fn() -> Box<dyn ThumbWorkerClient> + Send + Sync>;

/// Decodes raw image bytes into a bounded RGBA thumbnail off the UI thread.
pub(crate) type ThumbDecode = Arc<dyn Fn(&[u8], u32) -> Result<sortlens_thumbs::Thumbnail, String> + Send + Sync>;

/// Priority ordering key for queued thumbnail jobs: smaller ranks run first.
///
/// Visible cells (`prefetch = false`) always preempt prefetch cells (`prefetch = true`).
/// Within prefetch cells, cells ahead in the scroll direction (`behind = false`) run before cells
/// behind (`behind = true`), ordered by distance from the viewport and then FIFO sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct JobRank {
    prefetch: bool,
    behind: bool,
    distance: usize,
    seq: u64,
}

struct QueuedJob {
    id: PhotoId,
    edge: u32,
    rank: JobRank,
    generation: u64,
}

struct InFlightJob {
    id: PhotoId,
    generation: u64,
    abort: Abort,
    cancelled: bool,
}

enum ThumbOutcome {
    Decoded(Arc<sortlens_thumbs::Thumbnail>),
    Refused(String),
    Cancelled,
}

struct CompletedJob {
    id: PhotoId,
    outcome: ThumbOutcome,
}

#[derive(Default)]
struct QueueState {
    queued: Vec<QueuedJob>,
    in_flight: HashMap<u64, InFlightJob>,
    done: VecDeque<CompletedJob>,
    generation: u64,
    next_seq: u64,
    closed: bool,
}

struct CancelSummary {
    ids: Vec<PhotoId>,
    queued: u64,
    in_flight: u64,
}

struct PipelineShared {
    state: Mutex<QueueState>,
    wake: Condvar,
}

/// Bounded worker pool keeping [`THUMB_IN_FLIGHT`] thumbnail transfers active at once, ranked by
/// visibility and scroll direction, decoding off the UI thread and aborting scrolled-away sockets
/// before their bytes arrive (SL-J12 S3).
struct Pipeline {
    shared: Arc<PipelineShared>,
    workers: Vec<std::thread::JoinHandle<()>>,
}

impl Pipeline {
    fn spawn(make_client: ThumbClientFactory, decode: ThumbDecode) -> Self {
        let shared = Arc::new(PipelineShared {
            state: Mutex::new(QueueState::default()),
            wake: Condvar::new(),
        });
        let mut workers = Vec::with_capacity(THUMB_IN_FLIGHT);
        for slot in 0..THUMB_IN_FLIGHT {
            let shared_w = Arc::clone(&shared);
            let factory_w = Arc::clone(&make_client);
            let decode_w = Arc::clone(&decode);
            if let Ok(handle) = std::thread::Builder::new()
                .name(format!("sortlens-thumb-{slot}"))
                .spawn(move || pipeline_worker(shared_w, factory_w, decode_w))
            {
                workers.push(handle);
            }
        }
        Self { shared, workers }
    }

    fn enqueue(&self, id: PhotoId, edge: u32, visible: bool, distance: usize, behind: bool) -> bool {
        let mut state = self.shared.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.in_flight.values().any(|job| job.id == id && !job.cancelled) {
            return false;
        }
        let seq = state.next_seq;
        state.next_seq = state.next_seq.wrapping_add(1);
        let rank = JobRank {
            prefetch: !visible,
            behind: !visible && behind,
            distance,
            seq,
        };
        let generation = state.generation;
        if let Some(existing) = state.queued.iter_mut().find(|job| job.id == id) {
            if rank < existing.rank {
                existing.rank = rank;
            }
            existing.generation = generation;
            return false;
        }
        if state.queued.len() >= THUMB_QUEUE_CAP
            && let Some(worst) = worst_queued_index(&state.queued)
        {
            if state.queued[worst].rank <= rank {
                return false;
            }
            state.queued.swap_remove(worst);
        }
        state.queued.push(QueuedJob {
            id,
            edge,
            rank,
            generation,
        });
        self.shared.wake.notify_one();
        true
    }

    fn sync_viewport(&self, visible: &[PhotoId], prefetch: &[PhotoId], direction: ScrollDirection) -> CancelSummary {
        let mut state = self.shared.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        state.generation = state.generation.wrapping_add(1);
        let generation = state.generation;
        let visible_pos: HashMap<PhotoId, usize> = visible.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        let prefetch_pos: HashMap<PhotoId, usize> = prefetch.iter().enumerate().map(|(i, id)| (*id, i)).collect();

        let mut cancelled_ids = Vec::new();
        let mut cancelled_queued = 0_u64;
        let mut kept = Vec::with_capacity(state.queued.len());
        for mut job in state.queued.drain(..) {
            if let Some(&pos) = visible_pos.get(&job.id) {
                let distance = match direction {
                    ScrollDirection::Forward => pos,
                    ScrollDirection::Backward => visible.len().saturating_sub(1).saturating_sub(pos),
                };
                job.rank.prefetch = false;
                job.rank.behind = false;
                job.rank.distance = distance;
                job.generation = generation;
                kept.push(job);
            } else if let Some(&pos) = prefetch_pos.get(&job.id) {
                job.rank.prefetch = true;
                job.rank.distance = pos;
                job.generation = generation;
                kept.push(job);
            } else {
                cancelled_ids.push(job.id);
                cancelled_queued += 1;
            }
        }
        state.queued = kept;

        let mut to_abort = Vec::new();
        let mut cancelled_in_flight = 0_u64;
        for job in state.in_flight.values_mut() {
            if job.cancelled {
                continue;
            }
            if visible_pos.contains_key(&job.id) || prefetch_pos.contains_key(&job.id) {
                job.generation = generation;
            } else {
                job.cancelled = true;
                to_abort.push(job.abort.clone());
                cancelled_ids.push(job.id);
                cancelled_in_flight += 1;
            }
        }
        drop(state);
        for abort in to_abort {
            abort.trip();
        }
        CancelSummary {
            ids: cancelled_ids,
            queued: cancelled_queued,
            in_flight: cancelled_in_flight,
        }
    }

    fn cancel_all(&self) -> CancelSummary {
        self.sync_viewport(&[], &[], ScrollDirection::Forward)
    }

    fn poll(&self) -> Option<CompletedJob> {
        let mut state = self.shared.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        state.done.pop_front()
    }

    fn busy(&self) -> bool {
        let state = self.shared.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        !state.queued.is_empty() || !state.in_flight.is_empty() || !state.done.is_empty()
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        let to_abort: Vec<Abort> = {
            let mut state = self.shared.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            state.closed = true;
            state.queued.clear();
            state
                .in_flight
                .values_mut()
                .map(|job| {
                    job.cancelled = true;
                    job.abort.clone()
                })
                .collect()
        };
        for abort in to_abort {
            abort.trip();
        }
        self.shared.wake.notify_all();
        for handle in self.workers.drain(..) {
            let _ = handle.join();
        }
    }
}

fn best_queued_index(queued: &[QueuedJob]) -> Option<usize> {
    queued.iter().enumerate().min_by_key(|(_, job)| job.rank).map(|(idx, _)| idx)
}

fn worst_queued_index(queued: &[QueuedJob]) -> Option<usize> {
    queued.iter().enumerate().max_by_key(|(_, job)| job.rank).map(|(idx, _)| idx)
}

fn pipeline_worker(shared: Arc<PipelineShared>, make_client: ThumbClientFactory, decode: ThumbDecode) {
    let mut client = make_client();
    loop {
        let (job_key, id, edge, abort) = {
            let mut state = shared.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            loop {
                if state.closed {
                    return;
                }
                if let Some(index) = best_queued_index(&state.queued) {
                    let job = state.queued.swap_remove(index);
                    let job_key = state.next_seq;
                    state.next_seq = state.next_seq.wrapping_add(1);
                    let abort = Abort::new();
                    state.in_flight.insert(
                        job_key,
                        InFlightJob {
                            id: job.id,
                            generation: job.generation,
                            abort: abort.clone(),
                            cancelled: false,
                        },
                    );
                    break (job_key, job.id, job.edge, abort);
                }
                state = shared.wake.wait(state).unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        };

        let outcome = run_thumbnail_job(client.as_mut(), &decode, id, edge, &abort);

        let mut state = shared.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let was_cancelled = state.in_flight.remove(&job_key).is_none_or(|entry| entry.cancelled);
        if !was_cancelled && !matches!(outcome, ThumbOutcome::Cancelled) {
            state.done.push_back(CompletedJob { id, outcome });
        }
    }
}

fn run_thumbnail_job(client: &mut dyn ThumbWorkerClient, decode: &ThumbDecode, id: PhotoId, edge: u32, abort: &Abort) -> ThumbOutcome {
    if abort.is_tripped() {
        return ThumbOutcome::Cancelled;
    }
    let bytes = match client.thumbnail(id, edge, abort) {
        Ok(_) if abort.is_tripped() => return ThumbOutcome::Cancelled,
        Ok(bytes) => bytes,
        Err(_) if abort.is_tripped() => return ThumbOutcome::Cancelled,
        Err(reason) => return ThumbOutcome::Refused(reason),
    };
    match decode(&bytes, edge) {
        Ok(_) if abort.is_tripped() => ThumbOutcome::Cancelled,
        Ok(thumb) => ThumbOutcome::Decoded(Arc::new(thumb)),
        Err(_) if abort.is_tripped() => ThumbOutcome::Cancelled,
        Err(reason) => ThumbOutcome::Refused(reason),
    }
}

/// Production per-worker client holding one persistent [`Client<Wire>`] whose underlying TCP or
/// TLS socket stays open across thumbnails (SL-J12 S4).
struct WireThumbClient {
    addr: String,
    pin: Option<Pin>,
    token: String,
    client: Option<Client<Wire>>,
}

impl ThumbWorkerClient for WireThumbClient {
    fn thumbnail(&mut self, id: PhotoId, edge: u32, abort: &Abort) -> Result<Vec<u8>, String> {
        if self.client.is_none() {
            let wire = link_wire(self.addr.clone(), self.pin)?;
            self.client = Some(Client::paired(self.token.clone(), wire));
        }
        let client = self
            .client
            .as_mut()
            .ok_or_else(|| "the thumbnail client could not start".to_string())?;
        client.transport_mut().set_abort(Some(abort.clone()));
        let answer = client.thumbnail(id, edge).map_err(|error| error.to_string());
        client.transport_mut().set_abort(None);
        if abort.is_tripped() {
            // An aborted request closed the socket; drop it so the worker opens a clean one next.
            self.client = None;
        }
        answer
    }
}

fn default_thumb_clients(addr: String, pin: Option<Pin>, token: String) -> ThumbClientFactory {
    Arc::new(move || {
        Box::new(WireThumbClient {
            addr: addr.clone(),
            pin,
            token: token.clone(),
            client: None,
        })
    })
}

#[cfg(test)]
struct ClosureThumbClient(ThumbFetch);

#[cfg(test)]
impl ThumbWorkerClient for ClosureThumbClient {
    fn thumbnail(&mut self, id: PhotoId, edge: u32, abort: &Abort) -> Result<Vec<u8>, String> {
        (self.0)(id, edge, abort)
    }
}

fn default_thumb_decode() -> ThumbDecode {
    Arc::new(|bytes, edge| sortlens_thumbs::decode_image(bytes, edge).map_err(|error| error.to_string()))
}

/// One row's bytes, or the row and the sentence a failed read leaves. The id travels inside the
/// error too, so a failure is forgotten for that row only rather than for the whole page.
type RowedAnswer = Result<(PhotoId, Vec<u8>), (PhotoId, String)>;

/// What one thumbnail worker answered: its row and its bytes, or its row and the sentence.
type Answer = Arc<Mutex<Option<RowedAnswer>>>;

/// One preview read in flight for the phone's viewer: the row it asked for and the worker's
/// answer slot. It rides the same paired wire as the page and the thumbnails, so opening a
/// desktop photograph cannot be a second, unpinned connection.
struct Focus {
    /// The photograph the worker is fetching.
    id: PhotoId,
    /// The bytes it answered, or the row and the sentence the viewer paints.
    answer: Answer,
}

/// One viewer tier transfer (`Preview` 1024 px or `Full` 2048 px) decoded on a worker thread
/// with cooperative cancellation (SL-J12 S6).
struct ViewerJob {
    id: PhotoId,
    tier: ViewerTier,
    prefetch: bool,
    abort: Abort,
    answer: Arc<Mutex<Option<ThumbOutcome>>>,
}

/// One explicit "View original" streaming download + worker decode in flight (SL-J12 S6).
struct OriginalJob {
    id: PhotoId,
    abort: Abort,
    done: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
    answer: Arc<Mutex<Option<OriginalOutcome>>>,
}

/// The fact one remote write asked the desktop to store, and the unit its queue holds. It is
/// re-exported from the queue's own module so a held edit and a fresh one are the same value.
pub use crate::pending::AnnotationWrite;

/// How one annotation write ended, for the host that started it and for the queued edit the
/// link retries. `Held` is a write the desktop never answered: the phone keeps it rather than
/// painting a change the desktop did not store (M9's pending writes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnnotationOutcome {
    /// The worker is asking the desktop now; the answer arrives through [`poll_annotation`].
    Started,
    /// The desktop stored the fact. The row the desktop holds is the one the viewer paints.
    Stored,
    /// The desktop could not be reached, so the phone holds the change for a later answer.
    Held,
    /// The desktop refused the write and said why — or the phone cannot hold another change.
    Refused(String),
}

/// One annotation write in flight: the row it names, the fact it asked the desktop to store,
/// whether it came from the queue, and the worker's answer slot. It rides the same paired wire
/// as the page, one at a time.
struct Annotation {
    id: PhotoId,
    kind: AnnotationWrite,
    /// The write was the head of the queue rather than a fresh tap, so a failure puts it back
    /// at the front and keeps the person's order.
    queued: bool,
    answer: Arc<Mutex<Option<Result<(), AnnotationFailure>>>>,
}

/// One add-to-collection write in flight (SL-J11.5): the rows the person selected, the
/// collection they chose, and the answer once the desktop gives one. A collection write names
/// many rows, so it is not a `pending::Edit`; a desktop it cannot reach holds it as a
/// `pending::CollectionWrite` beside the annotations and the queue asks it again.
struct Collecting {
    ids: Vec<PhotoId>,
    collection: CollectionId,
    answer: Arc<Mutex<Option<Result<(), AnnotationFailure>>>>,
}

/// One keyword-vocabulary write for the computer (SL-J11.5): a rename names both words, a
/// delete names the one. The value is what the host says in its notice, so the two sides of the
/// wire cannot word a different change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagWrite {
    /// Rename one keyword everywhere, the computer's `tag.rename`.
    Renamed { from: String, to: String },
    /// Remove one keyword from every photo that carries it, the computer's `tag.delete`.
    Deleted(String),
}

/// One keyword-vocabulary write in flight (SL-J11.5): the write and the worker's answer slot.
struct Tagging {
    write: TagWrite,
    answer: Arc<Mutex<Option<Result<(), AnnotationFailure>>>>,
}

/// The computer's answer to one staged cull: files moved, files the disk refused, and the batch
/// it filed (SL-J11.5's way back; `None` from a computer that predates the field).
type CullAnswer = Arc<Mutex<Option<Result<(u64, u64, Option<u64>), AnnotationFailure>>>>;

/// The computer's answer to putting one batch back: how many photographs came back.
type RestoreAnswer = Arc<Mutex<Option<Result<u64, AnnotationFailure>>>>;

/// One staged-cull request in flight (SL-J11.5): the computer's answer, and the mode it asked
/// for. A cull is a one-shot, so there is no queue: the page's own Apply already waited for the
/// person's answer, and two batches cannot be in flight from one screen.
struct Staging {
    mode: String,
    answer: CullAnswer,
}

/// One `library.restoreBatch` in flight (SL-J11.5): the batch it names and the worker's answer
/// slot. Like a staged cull it is one-shot, so two restores cannot be in flight from one screen.
struct Restoring {
    batch: u64,
    answer: RestoreAnswer,
}

/// What one staged cull came to, for the sentence the phone says.
pub struct StagedCull {
    /// `trash` or `tag`, the mode the person chose.
    pub mode: String,
    /// How many files left their place on the computer.
    pub applied: u64,
    /// How many the computer's disk refused.
    pub failed: u64,
    /// The batch the computer filed, which is the id its own bin and undo name (SL-J11.5).
    /// `None` from a computer that answers the delete but not the batch.
    pub batch: Option<u64>,
    /// The computer's own sentence, when it refused the batch.
    pub refusal: Option<String>,
}

/// What one batch put back on the computer came to, for the sentence the phone says.
pub struct RestoredCull {
    /// The batch the computer's bin held.
    pub batch: u64,
    /// How many photographs the computer put back.
    pub restored: u64,
    /// The computer's own sentence, when it would not put the batch back.
    pub refusal: Option<String>,
}
/// Why the desktop did not store a write, as the queue needs to know it: a transport failure is
/// held and retried, while a refusal is the desktop's own answer and is never retried.
#[derive(Debug, Clone, PartialEq, Eq)]
enum AnnotationFailure {
    /// The desktop could not be reached at all.
    Held(String),
    /// The desktop answered and would not store the change.
    Refused(String),
    /// The desktop has moved past the revision the write was made from (SL-J11.5). Its own
    /// sentence names both revisions; the page the rows came from is re-read rather than
    /// painted over, and a held intent from the same stale page is dropped instead of retried.
    Stale(String),
}
/// Read the pairing form's fingerprint field: empty is the plain link an unpaired desktop
/// serves, and anything else is the digest the wire will pin or the reason it is not one.
/// [`Pin::parse`] stays the authority the wire uses, so a value that passes here cannot fail
/// after a code is spent.
pub fn typed_pin(text: &str) -> Result<Option<Pin>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    Pin::parse(trimmed).map(Some)
}

/// The link: the paired desktop's address and token, the queue in flight, and the last run's
/// sentence. Built from the settings document at launch, so a pairing survives the OS ending
/// the process.
pub struct DesktopLink {
    host: String,
    port: u16,
    token: Option<String>,
    /// What the phone last learned about reaching the paired desktop (SL-J11.3's source chip): a
    /// stored token names a computer, and only an answer says it is there.
    link: LinkState,
    device: String,
    /// A random, non-secret id for this app installation, sent with a pairing so the server can
    /// revoke the token an earlier pairing from the same installation left behind.
    install: String,
    /// The desktop's pinned certificate fingerprint: with one, every request is TLS and a
    /// different certificate is refused mid-handshake. Without one the link is the plain HTTP
    /// wire an unpaired desktop serves.
    pin: Option<Pin>,
    /// The send run in flight, if there is one.
    queue: Option<SendQueue>,
    /// The pairing attempt in flight, if there is one.
    pairing: Option<PairAttempt>,
    /// The connection test in flight, if there is one.
    check: Option<Check>,
    /// The revocation of this phone's token in flight, if there is one (SL-J11.8).
    revoking: Option<Revocation>,
    /// The discovery scan in flight, if there is one.
    discovering: Option<Discover>,
    /// The desktops the last scan heard, in the order they answered.
    found: Vec<Found>,
    /// The read of the desktop's library in flight, if there is one.
    shelf: Option<Shelf>,
    /// The read of the desktop's whole catalogue in flight, if there is one (SL-J11.4's mirror).
    snapshot: Option<SnapshotRead>,
    /// The copy of the computer's photographs into this phone's own library, if one is running
    /// (SL-J11.7). One at a time: a second run would write the same names beside the first.
    copying: Option<Copying>,
    /// Active `/rendition/<id>/sizes` worker for the remote share sheet (SL-J12 S7b).
    share_sizes: Option<ShareSizesJob>,
    /// Active streaming download for a chosen share rendition (SL-J12 S7b).
    share_download: Option<ShareDownloadJob>,
    /// The query the page held above answers. Opening the desktop again after a filter or a
    /// sort change reads the new question instead of painting rows from the old one.
    page_query: Option<(sortlens_engine::Filter, sortlens_engine::Sort)>,
    /// The page of the desktop's library the last read landed: what the phone's browse screen
    /// will paint, and the proof it holds a page rather than a promise.
    page: Option<RemotePage>,
    /// Why the last read failed, as one sentence. A refusal is a state the screen says out loud,
    /// never an empty page that reads as "the desktop holds nothing".
    page_error: Option<String>,
    /// Where the last answered page is kept between launches. `None` keeps it in memory only, so a
    /// test or a host with no writable folder is never forced to have one.
    page_cache: Option<PathBuf>,
    /// A page has been asked for and answered at least once.
    page_read: bool,
    /// The decoded desktop thumbnails the phone holds in memory, oldest first. Bounded by
    /// [`REMOTE_THUMB_CACHE`]: workers decode off the UI thread at target size and the UI thread
    /// only uploads textures.
    thumbs: VecDeque<(PhotoId, Arc<sortlens_thumbs::Thumbnail>)>,
    /// Ids the desktop refused or that failed to decode, so a broken row is not asked for on
    /// every frame. A fresh page or a new pairing clears it; cancelled rows never land here.
    thumb_failed: HashSet<PhotoId>,
    /// Refusals waiting to be handed to the UI host so it marks the cell's stand-in badge.
    thumb_refused_events: VecDeque<PhotoId>,
    /// The four-worker priority pipeline for thumbnails (SL-J12 S3), started lazily on first ask.
    pipeline: Option<Pipeline>,
    /// Per-session thumbnail cache/cancel/completion counters.
    thumb_stats: ThumbnailStats,
    /// Optional test override for the thumbnail wire fetcher.
    #[cfg(test)]
    thumb_fetch_override: Option<ThumbFetch>,
    /// Optional test override for the thumbnail worker decoder.
    #[cfg(test)]
    thumb_decode_override: Option<ThumbDecode>,
    /// Optional test override for the `/original/<id>` downloader seam.
    #[cfg(test)]
    original_downloader_override: Option<Arc<dyn OriginalDownloader>>,
    /// The one legacy viewer preview read in flight (M8 remote shelf).
    focus: Option<Focus>,
    /// Active viewer tier read (`Preview` 1024 or `Full` 2048), cancellable on swipe/close (SL-J12 S6).
    viewer_focus: Option<ViewerJob>,
    /// Idle neighbour `Preview` prefetch, cancelled immediately on swipe away (SL-J12 S6).
    viewer_prefetch: Option<ViewerJob>,
    /// Neighbour id queued to prefetch once `viewer_focus` finishes and the wire goes idle.
    viewer_pending_prefetch: Option<PhotoId>,
    /// Bounded decoded viewer cache (`Preview` / `Full`) kept warm across swipes.
    viewer_cache: VecDeque<((PhotoId, ViewerTier), Arc<sortlens_thumbs::Thumbnail>)>,
    /// Viewer `(id, tier)` pairs refused by the server so a broken photo does not retry every frame.
    viewer_failed: HashSet<(PhotoId, ViewerTier)>,
    /// Session counters for viewer cache hits, promotions, and cancellations.
    viewer_stats: ViewerStats,
    /// Active explicit "View original" download & worker decode, if any.
    original_job: Option<OriginalJob>,
    /// Monotonic counter for unique temp filenames during explicit original downloads.
    original_seq: u64,
    /// The one annotation write in flight, if there is one (M9's first rung).
    annotation: Option<Annotation>,
    /// The collection writes in flight (SL-J11.5). They are not the annotation queue's: a
    /// collection edit names many rows, so each write carries its own answer and the frame loop
    /// collects whichever landed.
    collecting: Vec<Collecting>,
    /// The cull batches this phone asked the computer to carry out, waiting for their answer.
    culling: Vec<Staging>,
    /// The batches this phone asked the computer to put back (SL-J11.5), waiting for their answer.
    restoring: Vec<Restoring>,
    /// The keyword-vocabulary writes in flight (SL-J11.5). A rename or a delete names words the
    /// computer holds, so each carries its own answer and the frame loop collects whichever landed.
    tagging: Vec<Tagging>,
    /// The changes the desktop has not confirmed, oldest first (M9's pending writes). A write
    /// that cannot reach the desktop waits here and is retried, in order, when one answers.
    edits: VecDeque<pending::Edit>,
    /// The collection memberships the desktop has not confirmed, oldest first (SL-J11.5), held
    /// and asked again exactly as the annotations are.
    collections: VecDeque<pending::CollectionWrite>,
    /// Where the held edits are kept between launches: the page cache's folder, the same small
    /// JSON discipline. `None` keeps them in memory only, as a test link does.
    edits_path: Option<PathBuf>,
    /// A scan has finished, so the section may say that nothing answered.
    discovery_ran: bool,
    /// What the last connection test answered, as the one sentence the section paints.
    check_last: Option<String>,
    /// What the last finished run produced, as the one sentence the section paints.
    last: Option<String>,
}

impl DesktopLink {
    /// Open the link from the settings document: paired exactly when a token is stored.
    #[must_use]
    pub fn open(host: &str, port: u16, token: &str, device: &str) -> Self {
        Self {
            host: host.to_owned(),
            port,
            token: (!token.is_empty()).then(|| token.to_owned()),
            link: if token.is_empty() { LinkState::Unpaired } else { LinkState::Paired },
            device: device.to_owned(),
            install: String::new(),
            pin: None,
            queue: None,
            pairing: None,
            check: None,
            revoking: None,
            discovering: None,
            found: Vec::new(),
            shelf: None,
            snapshot: None,
            copying: None,
            share_sizes: None,
            share_download: None,
            page: None,
            page_query: None,
            page_error: None,
            page_cache: None,
            page_read: false,
            thumbs: VecDeque::new(),
            thumb_failed: HashSet::new(),
            thumb_refused_events: VecDeque::new(),
            pipeline: None,
            thumb_stats: ThumbnailStats::default(),
            #[cfg(test)]
            thumb_fetch_override: None,
            #[cfg(test)]
            thumb_decode_override: None,
            #[cfg(test)]
            original_downloader_override: None,
            focus: None,
            viewer_focus: None,
            viewer_prefetch: None,
            viewer_pending_prefetch: None,
            viewer_cache: VecDeque::new(),
            viewer_failed: HashSet::new(),
            viewer_stats: ViewerStats::default(),
            original_job: None,
            original_seq: 0,
            annotation: None,
            collecting: Vec::new(),
            culling: Vec::new(),
            restoring: Vec::new(),
            tagging: Vec::new(),
            edits: VecDeque::new(),
            collections: VecDeque::new(),
            edits_path: None,
            discovery_ran: false,
            check_last: None,
            last: None,
        }
    }

    /// Keep the desktop's pinned fingerprint. A link built without one in a later launch must
    /// not fall back to plaintext silently, so the host reads this back from the vault.
    #[must_use]
    pub fn with_pin(mut self, pin: Option<Pin>) -> Self {
        self.pin = pin;
        self.pipeline = None;
        self
    }

    /// Replace the thumbnail pipeline's wire transport in tests so concurrency, cancellation, and
    /// priority ordering can be asserted deterministically without real network sleeps.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_thumbnail_transport(mut self, fetch: ThumbFetch) -> Self {
        self.thumb_fetch_override = Some(fetch);
        self.pipeline = None;
        self
    }

    /// Replace the thumbnail pipeline's worker decoder in tests so worker-thread decoding can be
    /// observed directly.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_thumbnail_decoder(mut self, decode: ThumbDecode) -> Self {
        self.thumb_decode_override = Some(decode);
        self.pipeline = None;
        self
    }

    /// Replace the `/original/<id>` downloader seam in tests so progress, cancellation, and
    /// unsupported-format fallback can be asserted deterministically.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_original_downloader(mut self, downloader: Arc<dyn OriginalDownloader>) -> Self {
        self.original_downloader_override = Some(downloader);
        self
    }

    /// Keep the last answered page at `path`, so a phone that reopens with no network paints the
    /// rows it last read (under the sentence that says the desktop could not be read).
    ///
    /// The queue of unconfirmed edits lives beside it, in the same folder: a change held before
    /// the OS ended the process is still the person's change at the next launch.
    #[must_use]
    pub fn with_page_cache(mut self, path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let edits = path.with_file_name(pending::NAME);
        if let Some(snapshot) = pending::load(&edits)
            && snapshot.answers(&self.host, self.port)
        {
            self.edits = snapshot.edits.into();
            self.collections = snapshot.collections.into();
        }
        self.edits_path = Some(edits);
        self.page_cache = Some(path);
        self
    }

    /// Give the link this installation's id, so a pairing can replace the token an earlier
    /// pairing from the same installation left on the server.
    #[must_use]
    pub fn with_install(mut self, install: impl Into<String>) -> Self {
        self.install = install.into();
        self
    }

    /// The installation id this link pairs with, for the settings document and tests.
    #[must_use]
    pub fn install(&self) -> &str {
        &self.install
    }

    /// The fingerprint the link trusts, for the vault to keep beside the token.
    #[must_use]
    pub fn pin(&self) -> Option<Pin> {
        self.pin
    }

    /// The desktop's address, for the settings document to keep current.
    #[must_use]
    pub fn config(&self) -> (&str, u16, &str, &str) {
        (&self.host, self.port, self.token.as_deref().unwrap_or(""), &self.device)
    }

    /// Try to pair: trade the code the desktop printed for a scoped token, on the worker
    /// thread. `pin` is the fingerprint the form carried — `None` is the plain link, and
    /// `Some` makes the attempt TLS-only before the code is written. Poll
    /// [`DesktopLink::poll_pair`] until it answers.
    pub fn pair(&mut self, host: &str, port: u16, code: &str, pin: Option<Pin>) {
        if self.queue.as_ref().is_some_and(|queue| queue.report().running) || self.pairing.is_some() {
            return;
        }
        let answer: Arc<Mutex<Option<PairResult>>> = Arc::new(Mutex::new(None));
        let worker = answer.clone();
        let address = host.to_owned();
        let worker_host = address.clone();
        let code = code.to_owned();
        let install = self.install.clone();
        let spawned = std::thread::Builder::new().name("sortlens-pair".into()).spawn(move || {
            let mut client = match link_wire(format!("{worker_host}:{port}"), pin) {
                Ok(wire) => Client::new(wire),
                Err(sentence) => {
                    if let Ok(mut slot) = worker.lock() {
                        *slot = Some(Err(sentence));
                    }
                    return;
                }
            };
            let result = match client.pair_with_install(&code, DEVICE, &install) {
                Ok(()) => Ok((
                    client.token().unwrap_or_default().to_owned(),
                    client.device().unwrap_or(DEVICE).to_owned(),
                )),
                Err(error) => Err(error.to_string()),
            };
            if let Ok(mut slot) = worker.lock() {
                *slot = Some(result);
            }
        });
        if let Err(error) = spawned {
            // A thread that never starts still owes the caller an answer; say so where the next
            // poll reads it instead of leaving an attempt that never lands.
            let error = error.to_string();
            if let Ok(mut slot) = answer.lock() {
                *slot = Some(Err(i18n::fmt("the pairing thread could not start: {error}", &[("error", &error)])));
            }
        }
        self.pairing = Some(PairAttempt {
            host: address,
            port,
            answer,
            pin,
        });
    }

    /// Read the pairing attempt's answer, if it landed this frame. The caller persists the
    /// token (or shows the reason); the code is never kept past this call.
    ///
    /// The attempt is taken only once its answer is in hand: a frame that polls before the worker
    /// has written one must leave the attempt for the next frame, or the handle — and with it the
    /// answer — would be dropped by the first repaint after the tap.
    pub fn poll_pair(&mut self) -> Option<PairResult> {
        let attempt = self.pairing.as_ref()?;
        let answer = attempt.answer.lock().ok()?.take()?;
        let host = attempt.host.clone();
        let port = attempt.port;
        let pin = attempt.pin;
        self.pairing = None;
        if let Ok((token, device)) = &answer {
            // A queue held for another desktop is never spent on this one: the rows it names are
            // that desktop's catalogue, and its ids mean nothing here.
            if self.host != host || self.port != port {
                self.edits.clear();
                self.collections.clear();
                self.remember_edits();
                // The write in flight is the old desktop's, and its failure must not refill the
                // queue this pairing just emptied. A keyword write names that desktop's words too,
                // so its answer is not this desktop's notice.
                self.annotation = None;
                self.tagging.clear();
            }
            // The token and the address it belongs to land together: a settings file with one and
            // not the other would reopen paired against nothing.
            self.host = host;
            self.port = port;
            self.token = Some(token.clone());
            self.device = device.clone();
            // The wire that carried the token is the one the link keeps: a pairing without a
            // fingerprint clears an old pin, so an unpaired-then-paired link is never vouched
            // for by a digest the desktop just did not present.
            self.pin = pin;
            self.pipeline = None;
            self.last = None;
            // The pairing's own answer is the first thing this phone knows about the computer.
            self.link = LinkState::Reachable;
            // The pairing's own answer is now the truth about this address; the check's
            // sentence would only contradict it.
            self.check_last = None;
        }
        Some(answer)
    }

    /// A pairing attempt is still in flight.
    #[must_use]
    pub fn pairing(&self) -> bool {
        self.pairing.is_some()
    }

    /// Ask the desktop at `host:port` whether it is there: `GET /health`, no token, on the
    /// worker thread. Run before a code is spent, because a wrong address fails the pairing
    /// after it and says nothing better. Poll [`DesktopLink::poll_test`] for the sentence;
    /// nothing is stored either way, and a pairing, a send or another test in flight
    /// answers nothing rather than piling threads on the same server. `pin` is the typed
    /// fingerprint, so a `--tls` desktop is asked over the wire it actually serves.
    pub fn test(&mut self, host: &str, port: u16, pin: Option<Pin>) {
        if self.pairing.is_some() || self.queue.as_ref().is_some_and(|queue| queue.report().running) || self.check.is_some() {
            return;
        }
        let answer: Arc<Mutex<Option<Result<(), String>>>> = Arc::new(Mutex::new(None));
        let worker = answer.clone();
        let addr = format!("{host}:{port}");
        let spawned = std::thread::Builder::new().name("sortlens-check".into()).spawn(move || {
            let result = match link_wire(addr, pin) {
                Ok(wire) => Client::new(wire).health().map(|_| ()).map_err(|error| error.to_string()),
                Err(sentence) => Err(sentence),
            };
            if let Ok(mut slot) = worker.lock() {
                *slot = Some(result);
            }
        });
        if let Err(error) = spawned {
            // A thread that never starts still owes the caller an answer; the sentence the
            // next poll reads is the reason.
            let error = error.to_string();
            if let Ok(mut slot) = answer.lock() {
                *slot = Some(Err(i18n::fmt("the test thread could not start: {error}", &[("error", &error)])));
            }
        }
        self.check = Some(Check {
            host: host.to_owned(),
            port,
            answer,
        });
    }

    /// Read the connection test's sentence, if it landed this frame. The sentence names the
    /// address it tested — which need not be the paired one — and nothing is stored either
    /// way: the pairing's own answer will be the truth about that.
    pub fn poll_test(&mut self) -> Option<String> {
        let check = self.check.as_ref()?;
        let answer = check.answer.lock().ok()?.take()?;
        let host = check.host.clone();
        let port = check.port;
        self.check = None;
        // A test only speaks for the pairing when it asked the paired address: the section also
        // tests addresses a person is still typing, and those say nothing about the stored link.
        if self.token.is_some() && self.host == host && self.port == port {
            self.link = if answer.is_ok() { LinkState::Reachable } else { LinkState::Away };
        }
        // The address is a wire value, not a count: its digits stay the ones a person types,
        // whatever the interface's own digits are.
        let port = port.to_string();
        let sentence = match answer {
            Ok(()) => i18n::fmt("The desktop at {host}:{port} answered", &[("host", &host), ("port", &port)]),
            Err(reason) => i18n::fmt(
                "No answer from {host}:{port}: {reason}",
                &[("host", &host), ("port", &port), ("reason", &reason)],
            ),
        };
        self.check_last = Some(sentence.clone());
        Some(sentence)
    }

    /// A connection test is still in flight.
    #[must_use]
    pub fn checking(&self) -> bool {
        self.check.is_some()
    }

    /// Ask the desktop to forget this phone's token (SL-J11.8): `POST /revoke` on the paired
    /// wire, on a worker, so a desktop that is away cannot hold the frame. The token is this
    /// phone's own — the route removes exactly the row the bearer names — and it stays in the
    /// link until the answer says the desktop removed it. Poll [`DesktopLink::poll_revoke`].
    pub fn revoke(&mut self) {
        if self.revoking.is_some() {
            return;
        }
        let Some(token) = self.token.clone() else {
            return;
        };
        let answer: Arc<Mutex<Option<Result<(), String>>>> = Arc::new(Mutex::new(None));
        let worker = Arc::clone(&answer);
        let addr = format!("{}:{}", self.host, self.port);
        let pin = self.pin;
        let spawned = std::thread::Builder::new().name("sortlens-revoke".into()).spawn(move || {
            let result = match link_wire(addr, pin) {
                Ok(wire) => Client::paired(token, wire).revoke().map_err(|error| error.to_string()),
                Err(sentence) => Err(sentence),
            };
            if let Ok(mut slot) = worker.lock() {
                *slot = Some(result);
            }
        });
        if let Err(error) = spawned {
            // A thread that never starts still owes the caller an answer: the sentence the next
            // poll reads is the reason the desktop was not asked.
            let error = error.to_string();
            if let Ok(mut slot) = answer.lock() {
                *slot = Some(Err(i18n::fmt("the revoke thread could not start: {error}", &[("error", &error)])));
            }
        }
        self.revoking = Some(Revocation { answer });
    }

    /// Read the revocation's answer, if it landed this frame. `Ok` is the desktop saying the row
    /// is gone; the host forgets the pairing then. An `Err` leaves the token where it is, because
    /// the desktop still holds it.
    pub fn poll_revoke(&mut self) -> Option<Result<(), String>> {
        let attempt = self.revoking.as_ref()?;
        let answer = attempt.answer.lock().ok()?.take()?;
        self.revoking = None;
        Some(answer)
    }

    /// A revocation is still in flight.
    #[must_use]
    pub fn revoking(&self) -> bool {
        self.revoking.is_some()
    }

    /// Listen for the desktops announcing themselves on this network (M8's discovery), for
    /// [`discovery::PORT`] and `window`. The socket is bound here so the test of discovery is
    /// the same call the app makes. A screen reader or a person who knows the address never
    /// needs it; a scan already in flight answers nothing rather than piling sockets.
    ///
    /// The answer is a list of rows, not a decision: nothing is stored until a pairing
    /// succeeds, and a forged announcement can only offer an address the pairing then checks.
    pub fn discover(&mut self, window: std::time::Duration) -> Result<(), String> {
        if self.discovering.is_some() {
            return Ok(());
        }
        let finder = Finder::bind(discovery::PORT)
            .map_err(|error| i18n::fmt("No desktop could be heard: {reason}", &[("reason", &error.to_string())]))?;
        let listener = Arc::new(finder.into_socket());
        let answer: Arc<Mutex<Option<Vec<Found>>>> = Arc::new(Mutex::new(None));
        let worker = Arc::clone(&answer);
        let spawned = std::thread::Builder::new().name("sortlens-discover".into()).spawn(move || {
            let heard = Finder::read(&listener, window);
            if let Ok(mut slot) = worker.lock() {
                *slot = Some(heard);
            }
        });
        if let Err(error) = spawned {
            let error = error.to_string();
            return Err(i18n::fmt("No desktop could be heard: {reason}", &[("reason", &error)]));
        }
        self.discovering = Some(Discover { answer });
        Ok(())
    }

    /// Take the scan's answer, if it landed this frame. The listening socket is closed with
    /// the scan, so no later announcement reaches a phone that stopped listening.
    pub fn poll_discover(&mut self) -> Option<Vec<Found>> {
        let scan = self.discovering.as_ref()?;
        let heard = scan.answer.lock().ok()?.take()?;
        self.discovering = None;
        self.found.clone_from(&heard);
        self.discovery_ran = true;
        Some(heard)
    }

    /// A discovery scan is still listening.
    #[must_use]
    pub fn discovering(&self) -> bool {
        self.discovering.is_some()
    }

    /// Read one page of the paired desktop's library (M8's remote library, the paging rung).
    ///
    /// This is the first call that is not about pairing or sending: the wire is the one the
    /// pairing made — the token, the address and the pinned certificate — and the catalogue's
    /// own `library.page` answers it, so the phone reads the same library the desktop's grid
    /// paints. The read runs on its own thread and is polled, like every other worker here, and
    /// one read at a time keeps a screen that asks every frame from queueing threads.
    ///
    /// The filter and the sort are the grid's question, so a phone narrowed to four stars reads
    /// the desktop's four-star library and the count it prints is that library's (M8).
    pub fn read_page(&mut self, offset: usize, limit: usize, filter: &sortlens_engine::Filter, sort: sortlens_engine::Sort) {
        if self.shelf.is_some() {
            return;
        }
        let Some(token) = self.token.clone() else {
            return;
        };
        let addr = format!("{host}:{port}", host = self.host, port = self.port);
        let pin = self.pin;
        // A different question is a different library: the held rows belong to the old query and
        // must not stay under a count that now describes another one. A later page of the same
        // question keeps them, because that is what `Load more photos` grows.
        if self.page_query.as_ref() != Some(&(filter.clone(), sort)) {
            self.page = None;
            self.page_error = None;
            self.thumb_failed.clear();
        }
        let asked = filter.clone();
        let answer: Arc<Mutex<Option<Result<RemotePage, String>>>> = Arc::new(Mutex::new(None));
        let worker = Arc::clone(&answer);
        let spawned = std::thread::Builder::new().name("sortlens-page".into()).spawn(move || {
            let result = match link_wire(addr, pin) {
                Ok(wire) => {
                    let mut client = Client::paired(token, wire);
                    client.page_filtered(offset, limit, &asked, sort).map_err(|error| error.to_string())
                }
                Err(sentence) => Err(sentence),
            };
            if let Ok(mut slot) = worker.lock() {
                *slot = Some(result);
            }
        });
        if let Err(error) = spawned
            && let Ok(mut slot) = answer.lock()
        {
            *slot = Some(Err(error.to_string()));
        }
        self.shelf = Some(Shelf {
            offset,
            filter: filter.clone(),
            sort,
            answer,
        });
    }

    /// Ask again for the page the phone holds, after the desktop refused a write as stale
    /// (SL-J11.5). The rows on the glass were painted from a revision the desktop has left, so
    /// the next answer is the computer's state; a link with no page question yet has nothing to
    /// reconcile, and a read already in flight is not doubled.
    fn reread_page(&mut self) {
        let Some((filter, sort)) = self.page_query.clone() else {
            return;
        };
        self.read_page(0, REMOTE_PAGE_LIMIT, &filter, sort);
    }

    /// Take the page the last read produced, if it landed this frame. The offset the answer
    /// carries is checked against the one asked for: a desktop that answers a different window
    /// is a refusal, not a page that quietly moves under a finger.
    pub fn poll_page(&mut self) -> Option<Result<RemotePage, String>> {
        let shelf = self.shelf.as_ref()?;
        let answer = shelf.answer.lock().ok()?.take()?;
        let asked = shelf.offset;
        let query = (shelf.filter.clone(), shelf.sort);
        self.shelf = None;
        self.page_read = true;
        // A transport answer is the fact the chip wants, even when the window is refused below.
        let reached = answer.is_ok();
        let answer = match answer {
            Ok(page) if page.offset != asked => Err(format!("the desktop answered offset {} for a request at {asked}", page.offset)),
            other => other,
        };
        match &answer {
            Ok(page) if page.offset == 0 => {
                self.page = Some(page.clone());
                self.page_error = None;
                self.thumb_failed.clear();
                // The first page of a question is the one worth keeping: it is what a launch
                // with no network paints, and a later page grows it again once the desktop answers.
                self.remember_page(page, &query);
            }
            Ok(page) => {
                // A later page is appended to the rows the phone already holds, so `Load more
                // photos` grows the screen instead of replacing what a person was looking at.
                // Only a window that starts where the held rows end may append; anything else is
                // treated as a fresh page rather than splicing an unrelated window into the grid.
                let appended = self
                    .page
                    .as_ref()
                    .is_some_and(|held| page.offset == held.offset + held.photos.len());
                if appended {
                    let mut held = self.page.take().unwrap_or_else(|| page.clone());
                    held.photos.extend(page.photos.iter().cloned());
                    held.total = page.total;
                    self.page = Some(held);
                } else {
                    self.page = Some(page.clone());
                }
                self.page_error = None;
                self.thumb_failed.clear();
            }
            Err(reason) => {
                // The rows already on the glass stay: a failed next page is a sentence over the
                // library, not an empty desktop. Only a refusal with nothing held leaves no page.
                self.page_error = Some(reason.clone());
                // Nothing held and a page the last launch kept for this same question: paint it
                // under the refusal's sentence rather than an empty desktop that reads as a
                // library the phone cannot see. The sentence stays, so the rows are never
                // mistaken for this launch's answer.
                if self.page.is_none() {
                    self.restore_page(&query);
                }
            }
        }
        self.link = if reached { LinkState::Reachable } else { LinkState::Away };
        if answer.is_ok() {
            self.page_query = Some(query);
            // The desktop answered: a change the phone held while it was away may go now.
            self.flush_edits();
        }
        Some(answer)
    }

    /// Read the paired desktop's whole catalogue as the snapshot JSON the mirror stores
    /// (SL-J11.4). It is `library.snapshot` asked a page at a time on the same paired wire as
    /// the page, on its own worker, so a large library is read off the frame thread; poll
    /// [`DesktopLink::poll_snapshot`] for the answer.
    ///
    /// `since` is the sequence the copy on this phone carries. The desktop answers `unchanged`
    /// when its library is still that edition, so a refresh of a quiet computer costs one small
    /// answer instead of the catalogue; `None` (no copy yet, or a fresh pairing) always asks for
    /// the whole library, because an empty computer at sequence zero must not read as "nothing to
    /// send" to a phone that has never had a copy.
    ///
    /// The read is refused before a thread exists when the link is unpaired: a snapshot with no
    /// desktop behind it would be an empty mirror the phone could mistake for the computer's.
    pub fn read_snapshot(&mut self, since: Option<u64>) {
        if self.snapshot.is_some() {
            return;
        }
        let Some(token) = self.token.clone() else {
            return;
        };
        let addr = format!("{host}:{port}", host = self.host, port = self.port);
        let pin = self.pin;
        let answer: Arc<Mutex<Option<Result<SnapshotAnswer, String>>>> = Arc::new(Mutex::new(None));
        let worker = Arc::clone(&answer);
        let spawned = std::thread::Builder::new().name("sortlens-snapshot".into()).spawn(move || {
            let result = match link_wire(addr, pin) {
                Ok(wire) => {
                    let mut client = Client::paired(token, wire);
                    client.snapshot_pages(since, SNAPSHOT_PAGE).map_err(|error| error.to_string())
                }
                Err(sentence) => Err(sentence),
            };
            if let Ok(mut slot) = worker.lock() {
                *slot = Some(result);
            }
        });
        if let Err(error) = spawned
            && let Ok(mut slot) = answer.lock()
        {
            *slot = Some(Err(error.to_string()));
        }
        self.snapshot = Some(SnapshotRead { answer });
    }

    /// Take the snapshot the last read produced, if it landed this frame. A transport failure is
    /// the chip's fact too: the computer that did not answer is away, and the mirror the phone
    /// already holds stays the one it reads.
    pub fn poll_snapshot(&mut self) -> Option<Result<SnapshotAnswer, String>> {
        let read = self.snapshot.as_ref()?;
        let answer = read.answer.lock().ok()?.take()?;
        self.snapshot = None;
        self.link = if answer.is_ok() { LinkState::Reachable } else { LinkState::Away };
        Some(answer)
    }

    /// A snapshot read is in flight, for the host that paints progress rather than starting a
    /// second read of the same catalogue.
    #[must_use]
    pub fn reading_snapshot(&self) -> bool {
        self.snapshot.is_some()
    }

    /// Copy the named photographs from the paired computer into this phone's own library
    /// (SL-J11.7).
    ///
    /// The read is the same paired wire as every other call: `/original` answers each file's
    /// bytes, [`copy::copy_all`] writes them into `dir` by content, and [`copy::ingest`] reads that
    /// folder into the catalog at `library`. All of it runs on a worker, because a run of
    /// originals is not a frame's work; poll [`DesktopLink::poll_copy`] for the answer.
    ///
    /// A copy with no token behind it starts nothing: an unpaired phone has no computer to copy
    /// from, and the host says so rather than promising an empty run.
    pub fn copy(&mut self, items: Vec<copy::Item>, dir: PathBuf, library: PathBuf) {
        self.copy_run(items, dir, library, false);
    }

    /// Move the named photographs off the paired computer into this phone's own library
    /// (SL-J11.7's owner opt-in).
    ///
    /// This is [`DesktopLink::copy`] and then one `photo.delete` over exactly the rows the copy
    /// proved on this phone, in the computer's Trash mode the page named. The removal is asked
    /// only after the folder has been read into this phone's catalog, so an interrupted run
    /// leaves the computer's originals where they are; the answer carries both halves.
    pub fn move_photos(&mut self, items: Vec<copy::Item>, dir: PathBuf, library: PathBuf) {
        self.copy_run(items, dir, library, true);
    }

    fn copy_run(&mut self, items: Vec<copy::Item>, dir: PathBuf, library: PathBuf, remove: bool) {
        if self.copying.is_some() {
            return;
        }
        let Some(token) = self.token.clone() else {
            return;
        };
        let addr = format!("{host}:{port}", host = self.host, port = self.port);
        let pin = self.pin;
        let total = items.len();
        let first_name = items.first().map(|item| item.name.clone()).unwrap_or_default();
        let answer: Arc<Mutex<Option<Result<CopyAnswer, String>>>> = Arc::new(Mutex::new(None));
        let progress = Arc::new(Mutex::new(DownloadProgressState {
            done: 0,
            total,
            current_name: first_name,
            received: 0,
            expected: None,
        }));
        let cancel = Abort::new();
        let worker_answer = Arc::clone(&answer);
        let worker_progress = Arc::clone(&progress);
        let worker_cancel = cancel.clone();
        let spawned = std::thread::Builder::new().name("sortlens-copy".into()).spawn(move || {
            let result = match link_wire(addr, pin) {
                Ok(wire) => {
                    let mut client = Client::paired(token, wire);
                    match copy::copy_all_streaming(&dir, &items, &worker_cancel, |item, index, count, dest| {
                        if let Ok(mut p) = worker_progress.lock() {
                            p.done = index;
                            p.total = count;
                            p.current_name = item.name.clone();
                            p.received = 0;
                            p.expected = None;
                        }
                        let progress_ref = Arc::clone(&worker_progress);
                        let downloaded = client
                            .download(
                                item.id,
                                dest,
                                move |dp| {
                                    if let Ok(mut p) = progress_ref.lock() {
                                        p.received = dp.received;
                                        p.expected = dp.total;
                                    }
                                },
                                &worker_cancel,
                            )
                            .map_err(|error| error.to_string())?;
                        if let Ok(mut p) = worker_progress.lock() {
                            p.done = index + 1;
                            p.received = downloaded.bytes;
                            p.expected = Some(downloaded.bytes);
                        }
                        Ok(downloaded.bytes)
                    }) {
                        Ok(report) => {
                            let cancelled = worker_cancel.is_tripped();
                            // The bytes are on this phone even when the catalog cannot read them:
                            // the answer says both rather than throwing the copy away.
                            let library_error = if !report.copied.is_empty() {
                                copy::ingest(&library, &dir).err()
                            } else {
                                None
                            };
                            // A move removes only what this phone can prove: the landing rows,
                            // after the catalog read them, in the Trash mode the page named. A
                            // cancelled run or a folder the catalog could not read removes
                            // nothing — the computer keeps its originals until this phone is sure.
                            let removed = if remove && !cancelled && library_error.is_none() && !report.landed.is_empty() {
                                let ids: Vec<u64> = report.landed.iter().map(|id| id.0).collect();
                                let params = serde_json::json!({ "ids": ids, "mode": "trash" });
                                Some(
                                    client
                                        .call("photo.delete", &params)
                                        .map(|answer| copy::Removal {
                                            applied: answer.get("applied").and_then(serde_json::Value::as_u64).unwrap_or(0),
                                            failed: answer.get("failed").and_then(serde_json::Value::as_u64).unwrap_or(0),
                                            batch: answer.get("batch").and_then(serde_json::Value::as_u64),
                                        })
                                        .map_err(|error| error.to_string()),
                                )
                            } else {
                                None
                            };
                            Ok(CopyAnswer {
                                report,
                                library_error,
                                cancelled,
                                removed,
                            })
                        }
                        Err(error) => Err(error),
                    }
                }
                Err(sentence) => Err(sentence),
            };
            if let Ok(mut slot) = worker_answer.lock() {
                *slot = Some(result);
            }
        });
        if let Err(error) = spawned
            && let Ok(mut slot) = answer.lock()
        {
            *slot = Some(Err(error.to_string()));
        }
        self.copying = Some(Copying { answer, progress, cancel });
    }

    /// Take the copy the worker finished, if it landed this frame. Only a transport failure marks
    /// the computer away: a library that could not read the bytes is this phone's refusal, and
    /// the computer answered.
    pub fn poll_copy(&mut self) -> Option<Result<CopyAnswer, String>> {
        let read = self.copying.as_ref()?;
        let answer = read.answer.lock().ok()?.take()?;
        self.copying = None;
        if answer.is_err() {
            self.link = LinkState::Away;
        }
        Some(answer)
    }

    /// Live per-item progress of the running download batch, if any (SL-J12 S7b).
    #[must_use]
    pub fn copy_progress(&self) -> Option<DownloadProgressState> {
        let copying = self.copying.as_ref()?;
        copying.progress.lock().ok().map(|p| p.clone())
    }

    /// Cooperatively cancel the running original download batch (SL-J12 S7b).
    pub fn cancel_copy(&mut self) {
        if let Some(copying) = &self.copying {
            copying.cancel.trip();
        }
    }

    /// A copy is in flight, for the host that starts no second run over the same names.
    #[must_use]
    pub fn copying(&self) -> bool {
        self.copying.is_some()
    }

    /// Fetch `/rendition/<id>/sizes` on a worker thread for the remote share sheet (SL-J12 S7b).
    pub fn fetch_rendition_sizes(&mut self, photo_id: PhotoId) {
        self.cancel_share();
        let Some(token) = self.token.clone() else {
            return;
        };
        let addr = format!("{host}:{port}", host = self.host, port = self.port);
        let pin = self.pin;
        let cancel = Abort::new();
        let answer: Arc<Mutex<Option<Result<RenditionSizes, String>>>> = Arc::new(Mutex::new(None));
        let worker_cancel = cancel.clone();
        let worker_answer = Arc::clone(&answer);
        let spawned = std::thread::Builder::new().name("sortlens-share-sizes".into()).spawn(move || {
            let result = match link_wire(addr, pin) {
                Ok(wire) => {
                    let wire = wire.with_abort(worker_cancel);
                    let mut client = Client::paired(token, wire);
                    client.rendition_sizes(photo_id).map_err(|error| error.to_string())
                }
                Err(sentence) => Err(sentence),
            };
            if let Ok(mut slot) = worker_answer.lock() {
                *slot = Some(result);
            }
        });
        if let Err(error) = spawned
            && let Ok(mut slot) = answer.lock()
        {
            *slot = Some(Err(error.to_string()));
        }
        self.share_sizes = Some(ShareSizesJob { photo_id, cancel, answer });
    }

    /// Poll a finished `/rendition/<id>/sizes` fetch, returning `(photo_id, result)`.
    pub fn poll_rendition_sizes(&mut self) -> Option<(PhotoId, Result<RenditionSizes, String>)> {
        let job = self.share_sizes.as_ref()?;
        let answer = job.answer.lock().ok()?.take()?;
        let photo_id = job.photo_id;
        self.share_sizes = None;
        Some((photo_id, answer))
    }

    /// Download the chosen rendition or original into `temp_dir` for sharing (SL-J12 S7b).
    pub fn download_share_choice(&mut self, temp_dir: PathBuf, photo_id: PhotoId, photo_name: String, choice: RenditionChoice) {
        self.cancel_share();
        let Some(token) = self.token.clone() else {
            return;
        };
        let addr = format!("{host}:{port}", host = self.host, port = self.port);
        let pin = self.pin;
        let cancel = Abort::new();
        let progress = Arc::new(Mutex::new(DownloadProgress {
            received: 0,
            total: Some(choice.bytes),
        }));
        let answer: Arc<Mutex<Option<Result<PathBuf, String>>>> = Arc::new(Mutex::new(None));
        let worker_cancel = cancel.clone();
        let worker_progress = Arc::clone(&progress);
        let worker_answer = Arc::clone(&answer);
        let spawned = std::thread::Builder::new().name("sortlens-share-dl".into()).spawn(move || {
            let result = match link_wire(addr, pin) {
                Ok(wire) => {
                    let mut client = Client::paired(token, wire);
                    let progress_ref = Arc::clone(&worker_progress);
                    share::download_remote_share_temp(&mut client, &temp_dir, photo_id, &photo_name, &choice, &worker_cancel, move |dp| {
                        if let Ok(mut p) = progress_ref.lock() {
                            *p = dp;
                        }
                    })
                }
                Err(sentence) => Err(sentence),
            };
            if let Ok(mut slot) = worker_answer.lock() {
                *slot = Some(result);
            }
        });
        if let Err(error) = spawned
            && let Ok(mut slot) = answer.lock()
        {
            *slot = Some(Err(error.to_string()));
        }
        self.share_download = Some(ShareDownloadJob {
            photo_id,
            cancel,
            progress,
            answer,
        });
    }

    /// Live byte progress of the active remote share download, if any.
    #[must_use]
    pub fn share_download_progress(&self) -> Option<(PhotoId, DownloadProgress)> {
        let job = self.share_download.as_ref()?;
        let progress = *job.progress.lock().ok()?;
        Some((job.photo_id, progress))
    }

    /// Poll a finished remote share temp download.
    pub fn poll_share_download(&mut self) -> Option<(PhotoId, Result<PathBuf, String>)> {
        let job = self.share_download.as_ref()?;
        let answer = job.answer.lock().ok()?.take()?;
        let photo_id = job.photo_id;
        self.share_download = None;
        Some((photo_id, answer))
    }

    /// Cancel any in-flight share sizing or share temp download immediately.
    pub fn cancel_share(&mut self) {
        if let Some(job) = self.share_sizes.take() {
            job.cancel.trip();
        }
        if let Some(job) = self.share_download.take() {
            job.cancel.trip();
            // If the worker already wrote a ready temp file right before cancel, delete it too.
            if let Ok(mut slot) = job.answer.lock()
                && let Some(Ok(path)) = slot.take()
            {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    /// Keep an answered first page for the next launch.
    ///
    /// A cache that cannot be written is dropped without a word: it is a convenience, and it must
    /// never stand between a person and the page the desktop just answered.
    fn remember_page(&self, page: &RemotePage, query: &(sortlens_engine::Filter, sortlens_engine::Sort)) {
        let Some(path) = self.page_cache.as_ref() else {
            return;
        };
        let snapshot = page_cache::Snapshot {
            saved: unix_now(),
            host: self.host.clone(),
            port: self.port,
            filter: query.0.clone(),
            sort: query.1.id().to_string(),
            page: page.clone(),
        };
        let _ = page_cache::save(path, &snapshot);
    }

    /// Paint the page a previous launch kept, when it answers this exact desktop and question.
    ///
    /// Returns whether one was adopted, so the caller knows the rows on the glass are a kept copy
    /// rather than this launch's answer (the refusal's own sentence is what says so).
    fn restore_page(&mut self, query: &(sortlens_engine::Filter, sortlens_engine::Sort)) -> bool {
        let Some(path) = self.page_cache.as_ref() else {
            return false;
        };
        let Some(snapshot) = page_cache::load(path) else {
            return false;
        };
        if !snapshot.answers(&self.host, self.port, &query.0, query.1) {
            return false;
        }
        self.page = Some(snapshot.page);
        self.page_query = Some(query.clone());
        self.thumb_failed.clear();
        true
    }

    /// Whether the held page answers this filter and this sort. The host opens the desktop again
    /// after any query change and reads only when the answer on the glass belongs to another
    /// question; the same question keeps the page a person already scrolled.
    #[must_use]
    pub fn page_matches(&self, filter: &sortlens_engine::Filter, sort: sortlens_engine::Sort) -> bool {
        self.page_query
            .as_ref()
            .is_some_and(|(held, order)| held == filter && *order == sort)
    }

    /// The page of the desktop's library the last read landed, if any.
    #[must_use]
    pub fn page(&self) -> Option<&RemotePage> {
        self.page.as_ref()
    }

    /// Why the last read failed, as one sentence. `None` until a read has failed.
    #[must_use]
    pub fn page_error(&self) -> Option<&str> {
        self.page_error.as_deref()
    }

    /// Whether a token is held, so a read is this desktop's to answer. The surface's `paired` is
    /// the same fact for the shell; this is what the host asks before starting a read.
    #[must_use]
    pub fn token_held(&self) -> bool {
        self.token.is_some()
    }

    /// A page read is in flight.
    #[must_use]
    pub fn reading_page(&self) -> bool {
        self.shelf.is_some()
    }

    /// A page has been asked for and answered at least once, so a screen may report an empty
    /// answer instead of staying quiet before anyone asked.
    #[must_use]
    pub fn page_read(&self) -> bool {
        self.page_read
    }

    /// The desktops the last scan heard.
    #[must_use]
    pub fn found(&self) -> &[Found] {
        &self.found
    }

    /// Forget the paired desktop: token, address and recorded name are dropped. A run already in
    /// flight is stopped rather than left uploading under a token this phone no longer keeps.
    pub fn forget(&mut self) {
        if let Some(queue) = &self.queue {
            queue.cancel();
        }
        self.cancel_copy();
        self.cancel_share();
        self.pairing = None;
        self.check = None;
        // A revoke in flight names the token this forget is dropping; its answer is about a pair
        // that no longer exists, so it is forgotten with it.
        self.revoking = None;
        self.discovering = None;
        self.found.clear();
        // The page the old desktop answered describes that desktop's library. Forgetting the
        // token forgets what it read — and the pictures it carried back with it: a later pairing
        // must not paint a stranger's rows.
        self.clear_shelf();
        // The page kept for the next launch describes the desktop this phone is leaving. A later
        // pairing must not paint a stranger's rows, so the cache goes with the token.
        if let Some(path) = self.page_cache.as_ref() {
            // A cache that cannot be removed is a cache, not a state: the next read overwrites it.
            let _ = std::fs::remove_file(path);
        }
        // Held changes name this desktop's rows. A later pairing must not send them to another
        // library, and a change the desktop never received cannot be replayed against a stranger.
        self.edits.clear();
        self.collections.clear();
        if let Some(path) = self.edits_path.as_ref() {
            let _ = std::fs::remove_file(path);
        }
        // A write already on the wire belongs to the desktop being left. Dropping it means a
        // failure that arrives afterwards cannot put the change back into a queue this phone
        // just emptied.
        self.annotation = None;
        self.tagging.clear();
        self.discovery_ran = false;
        self.check_last = None;
        self.host.clear();
        self.port = 0;
        self.token = None;
        self.link = LinkState::Unpaired;
        self.device.clear();
        self.pin = None;
        self.pipeline = None;
        self.last = None;
    }

    /// Queue a run: every item is sent in order on the worker thread, the keep-or-remove
    /// choice riding on each. One run at a time; the person stops it explicitly.
    pub fn send(&mut self, items: Vec<SendItem>) {
        let Some(token) = self.token.clone() else { return };
        if self.queue.as_ref().is_some_and(|queue| queue.report().running) {
            return;
        }
        self.last = None;
        self.queue = Some(SendQueue::spawn_on(
            format!("{host}:{port}", host = self.host, port = self.port),
            token,
            self.pin,
            items,
        ));
    }

    /// Stop the in-flight run. The photograph it is on finishes or stays a server-side
    /// partial; the rest are never attempted.
    pub fn cancel(&self) {
        if let Some(queue) = &self.queue {
            queue.cancel();
        }
    }

    /// What the shell paints this frame: the link's state, the run's progress and the last
    /// finished run's sentence. Reading the surface never consumes the run's outcome; the host
    /// takes that through [`DesktopLink::take_outcome`] so it can carry the ack's decisions out.
    pub fn surface(&self) -> SendSurface {
        let report = self.queue.as_ref().map(SendQueue::report).unwrap_or_default();
        SendSurface {
            paired: self.token.is_some(),
            link: self.link,
            host: self.host.clone(),
            port: self.port,
            sending: report.running,
            revoking: self.revoking.is_some(),
            done: report.done,
            total: report.total,
            sent: report.sent,
            size: report.size,
            current: report.current,
            waiting: report.waiting.map(|attempt| SendAttempt {
                next: attempt.next,
                total: attempt.total,
            }),
            last: self.last.clone(),
            checking: self.check.is_some(),
            check: self.check_last.clone(),
            discovering: self.discovering.is_some(),
            discovered: self
                .found
                .iter()
                .map(|found| SendCandidate {
                    name: found.beacon.name().to_owned(),
                    host: found.host.to_string(),
                    port: found.beacon.port(),
                    fingerprint: found.beacon.pin().map(|pin| pin.to_string()).unwrap_or_default(),
                })
                .collect(),
            discovery_ran: self.discovery_ran,
            remote: self.remote(),
        }
    }

    /// The paired desktop's library as the browse screen paints it: the rows the last page made,
    /// the position they start at, and whether a next page is the desktop's to give. `None` while
    /// no page has ever landed, which is the screen's own "reading" before its first answer.
    #[must_use]
    pub fn remote(&self) -> Option<RemoteBrowse> {
        let page = self.page.as_ref()?;
        Some(RemoteBrowse {
            rows: page
                .photos
                .iter()
                .map(|photo| RemoteRow {
                    id: photo.id.value(),
                    name: photo.name.clone(),
                    width: photo.width,
                    height: photo.height,
                    key: photo.key,
                    rating: photo.rating,
                    flag: photo.flag.clone(),
                    label: photo.label,
                    tags: photo.tags.clone(),
                })
                .collect(),
            total: page.total,
            offset: page.offset,
            reading: self.shelf.is_some(),
            // A short window is the end of the desktop's library: it answered with fewer rows
            // than asked for, so there is nothing after it to ask for.
            may_read_more: page.next_offset().is_some() && page.photos.len() == REMOTE_PAGE_LIMIT,
            error: self.page_error.clone(),
        })
    }

    /// Ensure the four-worker thumbnail pipeline is running for the current paired desktop.
    fn ensure_pipeline(&mut self) -> Option<&Pipeline> {
        let token = self.token.clone()?;
        if self.pipeline.is_none() {
            let addr = format!("{host}:{port}", host = self.host, port = self.port);
            let pin = self.pin;
            #[cfg(test)]
            let clients: ThumbClientFactory = match self.thumb_fetch_override.clone() {
                Some(fetch) => Arc::new(move || Box::new(ClosureThumbClient(Arc::clone(&fetch)))),
                None => default_thumb_clients(addr, pin, token),
            };
            #[cfg(not(test))]
            let clients = default_thumb_clients(addr, pin, token);
            #[cfg(test)]
            let decode = self.thumb_decode_override.clone().unwrap_or_else(default_thumb_decode);
            #[cfg(not(test))]
            let decode = default_thumb_decode();
            self.pipeline = Some(Pipeline::spawn(clients, decode));
        }
        self.pipeline.as_ref()
    }

    /// Ask the desktop for one visible photograph's thumbnail, once per row.
    ///
    /// Returns whether the ask entered the wire pipeline: a row already decoded in memory counts
    /// as a cache hit and starts no transfer, and a refused or in-flight row is ignored.
    pub fn want_thumbnail(&mut self, id: PhotoId) -> bool {
        self.want_thumbnail_priority(id, true, 0, false)
    }

    /// Ask the desktop for one photograph's thumbnail with explicit visibility, distance, and
    /// scroll-direction priority (SL-J12 S3).
    pub fn want_thumbnail_priority(&mut self, id: PhotoId, visible: bool, distance: usize, behind: bool) -> bool {
        if self.token.is_none() || self.thumb_failed.contains(&id) {
            return false;
        }
        if self.thumbs.iter().any(|(held, _)| *held == id) {
            self.thumb_stats.cache_hits += 1;
            return false;
        }
        let Some(pipeline) = self.ensure_pipeline() else {
            return false;
        };
        let accepted = pipeline.enqueue(id, REMOTE_THUMB_EDGE, visible, distance, behind);
        if accepted {
            self.thumb_stats.cache_misses += 1;
        }
        accepted
    }

    /// Update the active grid viewport and scroll direction, re-ranking queued jobs and cancelling
    /// any queued or in-flight thumbnail outside `visible ∪ prefetch` (SL-J12 S3).
    ///
    /// Returns the ids cancelled so the host can drop its pending bookkeeping for those rows.
    pub fn set_thumbnail_viewport(&mut self, visible: &[PhotoId], prefetch: &[PhotoId], direction: ScrollDirection) -> Vec<PhotoId> {
        let Some(pipeline) = self.pipeline.as_ref() else {
            return Vec::new();
        };
        let summary = pipeline.sync_viewport(visible, prefetch, direction);
        self.thumb_stats.cancelled_queued += summary.queued;
        self.thumb_stats.cancelled_in_flight += summary.in_flight;
        summary.ids
    }

    /// Cancel every queued and in-flight thumbnail transfer (e.g. when leaving the computer's
    /// library). Cancelled rows are not recorded as refusals.
    pub fn cancel_all_thumbnails(&mut self) -> Vec<PhotoId> {
        let Some(pipeline) = self.pipeline.as_ref() else {
            return Vec::new();
        };
        let summary = pipeline.cancel_all();
        self.thumb_stats.cancelled_queued += summary.queued;
        self.thumb_stats.cancelled_in_flight += summary.in_flight;
        summary.ids
    }

    /// Whether the desktop refused this picture, so a host can drop what it held for it.
    #[must_use]
    pub fn thumbnail_refused(&self, id: PhotoId) -> bool {
        self.thumb_failed.contains(&id)
    }

    /// Whether any thumbnail transfer is currently queued, in flight, or waiting to be polled.
    #[must_use]
    pub fn thumbnails_busy(&self) -> bool {
        self.pipeline.as_ref().is_some_and(Pipeline::busy)
    }

    /// Session counters for thumbnail cache hits, misses, completions, refusals, and cancels.
    #[must_use]
    pub fn thumbnail_stats(&self) -> ThumbnailStats {
        self.thumb_stats
    }

    /// Record a cache hit satisfied directly from the link's in-memory decoded cache.
    pub fn record_thumbnail_cache_hit(&mut self) {
        self.thumb_stats.cache_hits += 1;
    }

    /// Take one decoded thumbnail that finished on a worker thread, if any.
    ///
    /// The decoded cache is bounded at [`REMOTE_THUMB_CACHE`]: the oldest decoded picture is
    /// evicted before a new one is kept. Refusals encountered while draining are recorded in
    /// `thumb_failed` and queued for [`DesktopLink::poll_thumbnail_refusal`].
    pub fn poll_thumbnail(&mut self) -> Option<(PhotoId, Arc<sortlens_thumbs::Thumbnail>)> {
        loop {
            let done = self.pipeline.as_ref()?.poll()?;
            match done.outcome {
                ThumbOutcome::Decoded(thumb) => {
                    self.thumb_stats.completed += 1;
                    self.thumbs.push_back((done.id, Arc::clone(&thumb)));
                    while self.thumbs.len() > REMOTE_THUMB_CACHE {
                        self.thumbs.pop_front();
                    }
                    return Some((done.id, thumb));
                }
                ThumbOutcome::Refused(_reason) => {
                    self.thumb_stats.refused += 1;
                    self.thumb_failed.insert(done.id);
                    self.thumb_refused_events.push_back(done.id);
                }
                ThumbOutcome::Cancelled => {}
            }
        }
    }

    /// Take one thumbnail id that the desktop refused or could not decode, so the host can mark
    /// its cell's stand-in badge without retrying every frame.
    pub fn poll_thumbnail_refusal(&mut self) -> Option<PhotoId> {
        self.thumb_refused_events.pop_front()
    }

    /// Ask the desktop for the photograph the viewer has open at [`PREVIEW_EDGE`]. One read at a
    /// time on the paired wire; a row already in flight asks for nothing, so a frame loop cannot
    /// become a request loop. A row the viewer has since left is replaced rather than queued: the
    /// picture on the glass is the only one the host needs.
    pub fn read_preview(&mut self, id: PhotoId) -> bool {
        if self.token.is_none() || self.focus.as_ref().is_some_and(|focus| focus.id == id) {
            return false;
        }
        let Some(token) = self.token.clone() else { return false };
        let addr = format!("{host}:{port}", host = self.host, port = self.port);
        let pin = self.pin;
        let answer: Answer = Arc::new(Mutex::new(None));
        let worker = Arc::clone(&answer);
        let spawned = std::thread::Builder::new().name("sortlens-preview".into()).spawn(move || {
            let result = match link_wire(addr, pin) {
                Ok(wire) => Client::paired(token, wire)
                    .thumbnail(id, PREVIEW_EDGE)
                    .map(|bytes| (id, bytes))
                    .map_err(|error| (id, error.to_string())),
                Err(sentence) => Err((id, sentence)),
            };
            if let Ok(mut slot) = worker.lock() {
                *slot = Some(result);
            }
        });
        if let Err(error) = spawned
            && let Ok(mut slot) = answer.lock()
        {
            *slot = Some(Err((id, error.to_string())));
        }
        // Only one preview worker at a time, like the thumbnails: a new open replaces the old
        // read, and the answer carries the row it belongs to, so the viewer can drop a late one.
        self.focus = Some(Focus { id, answer });
        true
    }

    /// Take a landed preview, if this frame had one. The answer keeps its row so the viewer can
    /// drop one that belongs to a photograph the person has left, and a refusal is a sentence the
    /// viewer paints rather than a blank field.
    pub fn poll_preview(&mut self) -> Option<RowedAnswer> {
        let focus = self.focus.as_ref()?;
        let answer = focus.answer.lock().ok()?.take()?;
        self.focus = None;
        if answer.is_ok() {
            // The desktop answered the viewer, so it is back: held changes may go now.
            self.flush_edits();
        }
        Some(answer)
    }

    /// Whether a viewer preview is in flight, so the shell can keep its loading sentence up.
    #[must_use]
    pub fn reading_preview(&self) -> bool {
        self.focus.is_some()
    }

    /// Build a one-shot thumbnail client + worker decoder for a viewer tier read (`Preview` or
    /// `Full`), honoring test overrides and always using `/thumb/<id>/<edge>` (never `/original`).
    fn viewer_worker_parts(&self) -> Option<(Box<dyn ThumbWorkerClient>, ThumbDecode)> {
        let token = self.token.clone()?;
        let addr = format!("{host}:{port}", host = self.host, port = self.port);
        let pin = self.pin;
        #[cfg(test)]
        let client: Box<dyn ThumbWorkerClient> = match self.thumb_fetch_override.clone() {
            Some(fetch) => Box::new(ClosureThumbClient(fetch)),
            None => Box::new(WireThumbClient {
                addr,
                pin,
                token,
                client: None,
            }),
        };
        #[cfg(not(test))]
        let client: Box<dyn ThumbWorkerClient> = Box::new(WireThumbClient {
            addr,
            pin,
            token,
            client: None,
        });
        #[cfg(test)]
        let decode = self.thumb_decode_override.clone().unwrap_or_else(default_thumb_decode);
        #[cfg(not(test))]
        let decode = default_thumb_decode();
        Some((client, decode))
    }

    /// Spawn one background worker that fetches `/thumb/<id>/<tier.edge()>` and decodes off the UI
    /// thread with cooperative [`Abort`] cancellation (SL-J12 S6).
    fn spawn_viewer_job(&self, id: PhotoId, tier: ViewerTier, prefetch: bool) -> Option<ViewerJob> {
        let (mut client, decode) = self.viewer_worker_parts()?;
        let abort = Abort::new();
        let worker_abort = abort.clone();
        let answer: Arc<Mutex<Option<ThumbOutcome>>> = Arc::new(Mutex::new(None));
        let worker_answer = Arc::clone(&answer);
        let name = if prefetch { "sortlens-viewer-pre" } else { "sortlens-viewer" };
        let spawned = std::thread::Builder::new().name(name.into()).spawn(move || {
            let outcome = run_thumbnail_job(client.as_mut(), &decode, id, tier.edge(), &worker_abort);
            if let Ok(mut slot) = worker_answer.lock() {
                *slot = Some(outcome);
            }
        });
        if let Err(error) = spawned
            && let Ok(mut slot) = answer.lock()
        {
            *slot = Some(ThumbOutcome::Refused(error.to_string()));
        }
        Some(ViewerJob {
            id,
            tier,
            prefetch,
            abort,
            answer,
        })
    }

    /// Look up a warm decoded viewer tier (`Preview` or `Full`) in the link's bounded memory cache.
    #[must_use]
    pub fn viewer_cached(&self, id: PhotoId, tier: ViewerTier) -> Option<&Arc<sortlens_thumbs::Thumbnail>> {
        self.viewer_cache
            .iter()
            .find_map(|((held_id, held_tier), thumb)| (*held_id == id && *held_tier == tier).then_some(thumb))
    }

    /// Ask the paired desktop for the active viewer photograph at `tier` (`Preview` 1024 px or
    /// `Full` 2048 px), decoded on a worker thread (SL-J12 S6).
    ///
    /// Returns `true` when a wire transfer is now active (or promoted from neighbour prefetch) and
    /// `false` when satisfied by cache, already in flight, refused, or unpaired.
    pub fn read_viewer_tier(&mut self, id: PhotoId, tier: ViewerTier) -> bool {
        if self.token.is_none() || self.viewer_failed.contains(&(id, tier)) {
            return false;
        }
        if self.viewer_cached(id, tier).is_some() {
            self.viewer_stats.cache_hits += 1;
            return false;
        }
        if self.viewer_focus.as_ref().is_some_and(|job| job.id == id && job.tier == tier) {
            return false;
        }
        // If we are upgrading or replacing an older active fetch, abort it cleanly first.
        if let Some(old) = self.viewer_focus.take() {
            old.abort.trip();
            self.viewer_stats.focus_cancelled += 1;
        }
        // If the requested Preview is already in flight as neighbour prefetch, promote it instead
        // of opening a second connection for the exact same photograph.
        if tier == ViewerTier::Preview
            && self.viewer_prefetch.as_ref().is_some_and(|job| job.id == id)
            && let Some(mut job) = self.viewer_prefetch.take()
        {
            job.prefetch = false;
            self.viewer_focus = Some(job);
            self.viewer_stats.prefetch_promoted += 1;
            return true;
        }
        let Some(job) = self.spawn_viewer_job(id, tier, false) else {
            return false;
        };
        self.viewer_focus = Some(job);
        true
    }

    /// Prefetch the next neighbour photograph's `Preview` (1024 px) once the active viewer wire
    /// transfer is idle (SL-J12 S6). Never prefetches `Full` and never touches `/original`.
    pub fn prefetch_viewer_preview(&mut self, id: PhotoId) -> bool {
        if self.token.is_none()
            || self.viewer_failed.contains(&(id, ViewerTier::Preview))
            || self.viewer_cached(id, ViewerTier::Preview).is_some()
        {
            return false;
        }
        if self.viewer_focus.as_ref().is_some_and(|job| job.id == id) {
            return false;
        }
        if self.viewer_prefetch.as_ref().is_some_and(|job| job.id == id) {
            return false;
        }
        // Idle-gated: while the active photograph is still fetching, remember the neighbour and
        // start it as soon as the active photograph finishes in `poll_viewer`.
        if self.viewer_focus.is_some() {
            self.viewer_pending_prefetch = Some(id);
            return true;
        }
        if let Some(old) = self.viewer_prefetch.take() {
            old.abort.trip();
            self.viewer_stats.prefetch_cancelled += 1;
        }
        self.viewer_pending_prefetch = None;
        let Some(job) = self.spawn_viewer_job(id, ViewerTier::Preview, true) else {
            return false;
        };
        self.viewer_prefetch = Some(job);
        self.viewer_stats.prefetch_started += 1;
        true
    }

    /// Notify the viewer ladder that the user swiped to `active` (SL-J12 S6).
    ///
    /// Cancels any stale active fetch, promotes an in-flight neighbour prefetch that matches
    /// `active`, and cancels any in-flight neighbour prefetch for a different photograph.
    pub fn swipe_viewer(&mut self, active: PhotoId) {
        self.viewer_pending_prefetch = None;
        if self.viewer_focus.as_ref().is_some_and(|job| job.id != active)
            && let Some(old) = self.viewer_focus.take()
        {
            old.abort.trip();
            self.viewer_stats.focus_cancelled += 1;
        }
        if let Some(job) = self.viewer_prefetch.take() {
            if job.id == active && self.viewer_focus.is_none() {
                let mut promoted = job;
                promoted.prefetch = false;
                self.viewer_focus = Some(promoted);
                self.viewer_stats.prefetch_promoted += 1;
            } else {
                job.abort.trip();
                self.viewer_stats.prefetch_cancelled += 1;
            }
        }
    }

    /// Cancel any queued or in-flight neighbour preview prefetch.
    pub fn cancel_viewer_prefetch(&mut self) {
        self.viewer_pending_prefetch = None;
        if let Some(old) = self.viewer_prefetch.take() {
            old.abort.trip();
            self.viewer_stats.prefetch_cancelled += 1;
        }
    }

    /// Cancel all active and prefetched viewer transfers (e.g. when returning to the grid).
    pub fn cancel_viewer(&mut self) {
        if let Some(old) = self.viewer_focus.take() {
            old.abort.trip();
            self.viewer_stats.focus_cancelled += 1;
        }
        self.cancel_viewer_prefetch();
    }

    /// Store one decoded viewer tier into the bounded in-memory viewer cache.
    fn cache_viewer_tier(&mut self, id: PhotoId, tier: ViewerTier, thumb: Arc<sortlens_thumbs::Thumbnail>) {
        self.viewer_cache
            .retain(|((held_id, held_tier), _)| !(*held_id == id && *held_tier == tier));
        self.viewer_cache.push_back(((id, tier), thumb));
        while self.viewer_cache.len() > VIEWER_CACHE_LIMIT {
            self.viewer_cache.pop_front();
        }
    }

    /// Poll one completed viewer tier transfer (`Preview` or `Full`, active before prefetch).
    ///
    /// When the active transfer finishes and a neighbour prefetch was waiting for idle wire time,
    /// that prefetch starts automatically here.
    pub fn poll_viewer(&mut self) -> Option<ViewerAnswer> {
        if let Some(outcome) = self
            .viewer_focus
            .as_ref()
            .and_then(|job| job.answer.lock().ok().and_then(|mut slot| slot.take()))
            && let Some(job) = self.viewer_focus.take()
        {
            if let Some(next_id) = self.viewer_pending_prefetch.take() {
                let _ = self.prefetch_viewer_preview(next_id);
            }
            if let Some(answer) = self.finish_viewer_job(job, outcome) {
                return Some(answer);
            }
        }
        if let Some(outcome) = self
            .viewer_prefetch
            .as_ref()
            .and_then(|job| job.answer.lock().ok().and_then(|mut slot| slot.take()))
            && let Some(job) = self.viewer_prefetch.take()
            && let Some(answer) = self.finish_viewer_job(job, outcome)
        {
            return Some(answer);
        }
        if self.viewer_focus.is_none()
            && self.viewer_prefetch.is_none()
            && let Some(next_id) = self.viewer_pending_prefetch.take()
        {
            let _ = self.prefetch_viewer_preview(next_id);
        }
        None
    }

    fn finish_viewer_job(&mut self, job: ViewerJob, outcome: ThumbOutcome) -> Option<ViewerAnswer> {
        if job.abort.is_tripped() {
            return None;
        }
        match outcome {
            ThumbOutcome::Decoded(thumb) => {
                self.link = LinkState::Reachable;
                self.viewer_stats.completed += 1;
                self.cache_viewer_tier(job.id, job.tier, Arc::clone(&thumb));
                if !job.prefetch {
                    self.flush_edits();
                }
                Some(ViewerAnswer {
                    id: job.id,
                    tier: job.tier,
                    prefetch: job.prefetch,
                    outcome: ViewerOutcome::Decoded(thumb),
                })
            }
            ThumbOutcome::Refused(reason) => {
                self.viewer_failed.insert((job.id, job.tier));
                Some(ViewerAnswer {
                    id: job.id,
                    tier: job.tier,
                    prefetch: job.prefetch,
                    outcome: ViewerOutcome::Refused(reason),
                })
            }
            ThumbOutcome::Cancelled => None,
        }
    }

    /// Whether an active or prefetched viewer transfer is currently running.
    #[must_use]
    pub fn viewer_busy(&self) -> bool {
        self.viewer_focus.is_some() || self.viewer_prefetch.is_some()
    }

    /// Session counters for viewer ladder hits, completions, promotions, and cancellations.
    #[must_use]
    pub fn viewer_stats(&self) -> ViewerStats {
        self.viewer_stats
    }

    /// Explicitly download `/original/<id>` to a temporary file under `temp_dir`, decode it on a
    /// worker thread if the format is supported on this phone, and delete the temporary file
    /// immediately afterwards (SL-J12 S6).
    ///
    /// Plain viewing NEVER calls this method; only an explicit user tap on "View original" does.
    pub fn view_original(&mut self, id: PhotoId, file_name: &str, expected_size: u64, temp_dir: &Path) -> bool {
        if self.original_job.as_ref().is_some_and(|job| job.id == id) {
            return false;
        }
        let Some(token) = self.token.clone() else {
            return false;
        };
        if let Some(old) = self.original_job.take() {
            old.abort.trip();
        }
        let addr = format!("{host}:{port}", host = self.host, port = self.port);
        let pin = self.pin;
        #[cfg(test)]
        let downloader: Arc<dyn OriginalDownloader> = match self.original_downloader_override.clone() {
            Some(override_dl) => override_dl,
            None => Arc::new(WireOriginalDownloader { addr, pin, token }),
        };
        #[cfg(not(test))]
        let downloader: Arc<dyn OriginalDownloader> = Arc::new(WireOriginalDownloader { addr, pin, token });

        self.original_seq = self.original_seq.wrapping_add(1);
        let dest = temp_original_path(temp_dir, id, self.original_seq, file_name);
        let part = sortlens_remote::client::part_path(&dest);
        let abort = Abort::new();
        let worker_abort = abort.clone();
        let done = Arc::new(AtomicU64::new(0));
        let total = Arc::new(AtomicU64::new(expected_size));
        let worker_done = Arc::clone(&done);
        let worker_total = Arc::clone(&total);
        let answer: Arc<Mutex<Option<OriginalOutcome>>> = Arc::new(Mutex::new(None));
        let worker_answer = Arc::clone(&answer);

        let spawned = std::thread::Builder::new().name("sortlens-original".into()).spawn(move || {
            let outcome = run_original_job(downloader.as_ref(), id, &dest, &part, &worker_abort, (&worker_done, &worker_total));
            if let Ok(mut slot) = worker_answer.lock() {
                *slot = Some(outcome);
            }
        });
        if let Err(error) = spawned
            && let Ok(mut slot) = answer.lock()
        {
            *slot = Some(OriginalOutcome::Failed {
                id,
                reason: error.to_string(),
            });
        }
        self.original_job = Some(OriginalJob {
            id,
            abort,
            done,
            total,
            answer,
        });
        true
    }

    /// Cancel an active explicit "View original" download, returning the cancelled photograph id.
    pub fn cancel_original(&mut self) -> Option<PhotoId> {
        let job = self.original_job.take()?;
        job.abort.trip();
        Some(job.id)
    }

    /// Live byte progress for an active "View original" download.
    #[must_use]
    pub fn original_progress(&self) -> Option<OriginalProgress> {
        let job = self.original_job.as_ref()?;
        Some(OriginalProgress {
            id: job.id,
            done: job.done.load(Ordering::Relaxed),
            total: job.total.load(Ordering::Relaxed),
        })
    }

    /// Whether an explicit "View original" download/decode is currently running.
    #[must_use]
    pub fn reading_original(&self) -> bool {
        self.original_job.is_some()
    }

    /// Take the finished outcome of an explicit "View original" request, if ready.
    pub fn poll_original(&mut self) -> Option<OriginalOutcome> {
        let outcome = self
            .original_job
            .as_ref()
            .and_then(|job| job.answer.lock().ok().and_then(|mut slot| slot.take()))?;
        self.original_job = None;
        if matches!(outcome, OriginalOutcome::Decoded { .. } | OriginalOutcome::FallbackToFull { .. }) {
            self.link = LinkState::Reachable;
            self.flush_edits();
        }
        Some(outcome)
    }
    /// Ask the desktop to store stars on one of its photographs (M9's first rung). The write is
    /// the registry's `photo.rate` under the paired token's `annotate` scope; it runs on its own
    /// worker and one write is in flight at a time, so a tapped bar cannot overtake itself. A
    /// desktop the write cannot reach holds it in the queue instead of losing it (M9's pending
    /// writes).
    pub fn write_rating(&mut self, id: PhotoId, stars: u8) -> AnnotationOutcome {
        // The bar never offers more than five, so a larger number is a caller's slip rather
        // than a person's ask: it is clamped rather than refused, the same way the client bounds it.
        let stars = stars.min(sortlens_remote::client::MAX_STARS);
        self.write_annotation(id, AnnotationWrite::Rated(stars))
    }

    /// Ask the desktop to store a pick/reject mark on one of its photographs, or `Flag::None` to
    /// clear it — the registry's `photo.flag`, the same scope and the same one-at-a-time rule.
    pub fn write_flag(&mut self, id: PhotoId, flag: sortlens_core::Flag) -> AnnotationOutcome {
        self.write_annotation(id, AnnotationWrite::Flagged(flag))
    }

    /// Ask the desktop to store a colour label on one of its photographs, or `None` to clear
    /// it — the registry's `photo.label`, the same paired scope and the same one-at-a-time rule
    /// (M9's label and keyword rung).
    pub fn write_label(&mut self, id: PhotoId, label: Option<sortlens_core::ColorLabel>) -> AnnotationOutcome {
        self.write_annotation(id, AnnotationWrite::Labelled(label))
    }

    /// Ask the desktop to add or remove one keyword on one of its photographs — the registry's
    /// `photo.keyword`, the same scope and the same one write in flight.
    pub fn write_keyword(&mut self, id: PhotoId, tag: String, add: bool) -> AnnotationOutcome {
        self.write_annotation(id, AnnotationWrite::Keyword(tag, add))
    }

    /// Add photographs to one of the desktop's collections — the registry's `collection.addTo`
    /// under the paired token's `annotate` scope (SL-J11.5). The shell adds the rows the person
    /// selected while the computer's mirror is on screen, so the write goes to the computer whose
    /// catalogue that mirror copies: a member written to the copy would leave the computer without
    /// it and would make the next sync refuse to replace the copy.
    ///
    /// The write names no revision: the mirror holds the computer's rows, not a page this launch
    /// read, so it makes no claim the desktop could refuse. A link with no pairing has no wire to
    /// ask, and an empty selection is not a write.
    pub fn add_to_collection(&mut self, ids: &[PhotoId], collection: CollectionId) -> AnnotationOutcome {
        let Some(token) = self.token.clone() else {
            return AnnotationOutcome::Refused(i18n::tr("Pair with the desktop first").to_owned());
        };
        if ids.is_empty() {
            return AnnotationOutcome::Refused(i18n::tr("No photographs are selected").to_owned());
        }
        let answer = self.spawn_collection(token, ids.to_vec(), collection);
        self.collecting.push(Collecting {
            ids: ids.to_vec(),
            collection,
            answer,
        });
        AnnotationOutcome::Started
    }

    /// Ask the paired desktop to store one collection membership on its own worker: the token
    /// and address are taken now, so a pairing that changes underneath the worker cannot send
    /// the write anywhere but where it was asked. The address is the one the link already uses,
    /// which needs a host to have been paired.
    fn spawn_collection(
        &self,
        token: String,
        rows: Vec<PhotoId>,
        collection: CollectionId,
    ) -> Arc<Mutex<Option<Result<(), AnnotationFailure>>>> {
        let addr = format!("{host}:{port}", host = self.host, port = self.port);
        let pin = self.pin;
        let answer: Arc<Mutex<Option<Result<(), AnnotationFailure>>>> = Arc::new(Mutex::new(None));
        let worker = Arc::clone(&answer);
        let spawned = std::thread::Builder::new().name("sortlens-collection".into()).spawn(move || {
            let result = match link_wire(addr, pin) {
                Ok(wire) => {
                    let mut client = Client::paired(token, wire);
                    // A count of zero is the desktop already holding every row: the membership the
                    // person asked for is the one it has, so the write is stored, not refused.
                    client
                        .add_to_collection(&rows, collection, None)
                        .map(|_| ())
                        .map_err(|error| match error {
                            ClientError::Connection(_) | ClientError::Address { .. } => AnnotationFailure::Held(error.to_string()),
                            ClientError::Server { status: 409, .. } => AnnotationFailure::Stale(error.to_string()),
                            other => AnnotationFailure::Refused(other.to_string()),
                        })
                }
                Err(sentence) => Err(AnnotationFailure::Refused(sentence)),
            };
            if let Ok(mut slot) = worker.lock() {
                *slot = Some(result);
            }
        });
        if let Err(error) = spawned
            && let Ok(mut slot) = answer.lock()
        {
            *slot = Some(Err(AnnotationFailure::Held(error.to_string())));
        }
        answer
    }

    /// Ask the computer to carry out the cull batch this phone staged (SL-J11.5).
    ///
    /// The phone's own engine holds the computer's mirror, so applying here would audit files
    /// that are not on this disk. The host sends the ids the page staged under the delete scope:
    /// the computer moves them itself, files its receipt and keeps the audit line, and the
    /// person's answer on the page is the confirmation the delete asks for.
    pub fn stage_cull(&mut self, ids: &[u64], mode: &str) -> AnnotationOutcome {
        let Some(token) = self.token.clone() else {
            return AnnotationOutcome::Refused(i18n::tr("Pair with the desktop first").to_owned());
        };
        let answer = self.spawn_cull(token, ids.to_vec(), mode.to_owned());
        self.culling.push(Staging {
            mode: mode.to_owned(),
            answer,
        });
        AnnotationOutcome::Started
    }

    /// The worker that asks one staged cull of the computer: the token and address are taken now,
    /// as a collection write's are, so a pairing that changes underneath cannot send it elsewhere.
    fn spawn_cull(&self, token: String, ids: Vec<u64>, mode: String) -> CullAnswer {
        let addr = format!("{host}:{port}", host = self.host, port = self.port);
        let pin = self.pin;
        let answer: CullAnswer = Arc::new(Mutex::new(None));
        let worker = Arc::clone(&answer);
        let spawned = std::thread::Builder::new().name("sortlens-cull".into()).spawn(move || {
            let result = match link_wire(addr, pin) {
                Ok(wire) => {
                    let mut client = Client::paired(token, wire);
                    let params = serde_json::json!({ "ids": ids, "mode": mode });
                    client
                        .call("photo.delete", &params)
                        .map(|answer| {
                            (
                                answer.get("applied").and_then(serde_json::Value::as_u64).unwrap_or(0),
                                answer.get("failed").and_then(serde_json::Value::as_u64).unwrap_or(0),
                                // The batch the computer filed, so the receipt can name the one
                                // undo that belongs to this page's Apply (SL-J11.5).
                                answer.get("batch").and_then(serde_json::Value::as_u64),
                            )
                        })
                        .map_err(|error| match error {
                            ClientError::Connection(_) | ClientError::Address { .. } => AnnotationFailure::Held(error.to_string()),
                            other => AnnotationFailure::Refused(other.to_string()),
                        })
                }
                Err(sentence) => Err(AnnotationFailure::Refused(sentence)),
            };
            if let Ok(mut slot) = worker.lock() {
                *slot = Some(result);
            }
        });
        if let Err(error) = spawned
            && let Ok(mut slot) = answer.lock()
        {
            *slot = Some(Err(AnnotationFailure::Held(error.to_string())));
        }
        answer
    }

    /// Whether a staged cull is still on the wire, so the host keeps repainting while it is.
    #[must_use]
    pub fn staging_cull(&self) -> bool {
        !self.culling.is_empty()
    }

    /// Take one answered staged cull, if this frame had one.
    pub fn poll_staged_cull(&mut self) -> Option<StagedCull> {
        let index = self
            .culling
            .iter()
            .position(|cull| cull.answer.lock().ok().is_some_and(|slot| slot.is_some()))?;
        let cull = self.culling.remove(index);
        let answer = {
            let mut slot = cull.answer.lock().ok()?;
            slot.take()?
        };
        Some(match answer {
            Ok((applied, failed, batch)) => {
                self.link = LinkState::Reachable;
                StagedCull {
                    mode: cull.mode,
                    applied,
                    failed,
                    batch,
                    refusal: None,
                }
            }
            Err(failure) => {
                // A refusal is the computer answering, so the link is up; only a transport failure
                // is the computer being away.
                self.link = if matches!(failure, AnnotationFailure::Held(_)) {
                    LinkState::Away
                } else {
                    LinkState::Reachable
                };
                let reason = match failure {
                    AnnotationFailure::Held(reason) | AnnotationFailure::Stale(reason) | AnnotationFailure::Refused(reason) => reason,
                };
                StagedCull {
                    mode: cull.mode,
                    applied: 0,
                    failed: 0,
                    batch: None,
                    refusal: Some(reason),
                }
            }
        })
    }
    /// Ask the computer to put one batch back (SL-J11.5's undo receipt).
    ///
    /// The batch id is the computer's own: it came back in the `photo.delete` answer, so this
    /// names the batch this phone's Apply filed and never a row of the computer's bin another
    /// device made. The write rides the delete scope the batch was applied under.
    pub fn restore_cull(&mut self, batch: u64) -> AnnotationOutcome {
        let Some(token) = self.token.clone() else {
            return AnnotationOutcome::Refused(i18n::tr("Pair with the desktop first").to_owned());
        };
        let answer = self.spawn_restore(token, batch);
        self.restoring.push(Restoring { batch, answer });
        AnnotationOutcome::Started
    }

    /// The worker that asks the computer to put one batch back: the token and the address are
    /// taken now, so a pairing that changes underneath cannot send it elsewhere.
    fn spawn_restore(&self, token: String, batch: u64) -> RestoreAnswer {
        let addr = format!("{host}:{port}", host = self.host, port = self.port);
        let pin = self.pin;
        let answer: RestoreAnswer = Arc::new(Mutex::new(None));
        let worker = Arc::clone(&answer);
        let spawned = std::thread::Builder::new().name("sortlens-restore".into()).spawn(move || {
            let result = match link_wire(addr, pin) {
                Ok(wire) => {
                    let mut client = Client::paired(token, wire);
                    let params = serde_json::json!({ "id": batch });
                    client
                        .call("library.restoreBatch", &params)
                        .map(|answer| answer.get("restored").and_then(serde_json::Value::as_u64).unwrap_or(0))
                        .map_err(|error| match error {
                            ClientError::Connection(_) | ClientError::Address { .. } => AnnotationFailure::Held(error.to_string()),
                            other => AnnotationFailure::Refused(other.to_string()),
                        })
                }
                Err(sentence) => Err(AnnotationFailure::Refused(sentence)),
            };
            if let Ok(mut slot) = worker.lock() {
                *slot = Some(result);
            }
        });
        if let Err(error) = spawned
            && let Ok(mut slot) = answer.lock()
        {
            *slot = Some(Err(AnnotationFailure::Held(error.to_string())));
        }
        answer
    }

    /// Whether a batch is still being put back, so the host keeps repainting while it is.
    #[must_use]
    pub fn restoring_cull(&self) -> bool {
        !self.restoring.is_empty()
    }

    /// Take one answered restore, if this frame had one. A refusal is the computer's own sentence:
    /// the batch may have been emptied from its bin, which no tap here can undo.
    pub fn poll_restored_cull(&mut self) -> Option<RestoredCull> {
        let index = self
            .restoring
            .iter()
            .position(|restore| restore.answer.lock().ok().is_some_and(|slot| slot.is_some()))?;
        let restore = self.restoring.remove(index);
        let answer = {
            let mut slot = restore.answer.lock().ok()?;
            slot.take()?
        };
        Some(match answer {
            Ok(restored) => {
                self.link = LinkState::Reachable;
                RestoredCull {
                    batch: restore.batch,
                    restored,
                    refusal: None,
                }
            }
            Err(failure) => {
                self.link = if matches!(failure, AnnotationFailure::Held(_)) {
                    LinkState::Away
                } else {
                    LinkState::Reachable
                };
                let reason = match failure {
                    AnnotationFailure::Held(reason) | AnnotationFailure::Stale(reason) | AnnotationFailure::Refused(reason) => reason,
                };
                RestoredCull {
                    batch: restore.batch,
                    restored: 0,
                    refusal: Some(reason),
                }
            }
        })
    }

    /// Whether a collection write is still on the wire, so the host keeps repainting while it is.
    #[must_use]
    pub fn writing_collection(&self) -> bool {
        !self.collecting.is_empty()
    }

    /// Take one landed collection write, if this frame had one. A desktop that could not be
    /// reached holds the membership in the queue rather than losing it, so the next answered
    /// frame asks again; a refusal is the desktop's own answer and is never retried.
    pub fn poll_collection(&mut self) -> Option<(Vec<PhotoId>, CollectionId, AnnotationOutcome)> {
        let index = self
            .collecting
            .iter()
            .position(|write| write.answer.lock().ok().is_some_and(|slot| slot.is_some()))?;
        let write = self.collecting.remove(index);
        let answer = {
            let mut slot = write.answer.lock().ok()?;
            slot.take()?
        };
        let outcome = match answer {
            Ok(()) => {
                self.link = LinkState::Reachable;
                self.spend_collection(write.collection, &write.ids);
                AnnotationOutcome::Stored
            }
            Err(AnnotationFailure::Held(_)) => {
                self.link = LinkState::Away;
                self.hold_collection(write.collection, &write.ids);
                AnnotationOutcome::Held
            }
            Err(AnnotationFailure::Stale(reason) | AnnotationFailure::Refused(reason)) => {
                self.link = LinkState::Reachable;
                AnnotationOutcome::Refused(reason)
            }
        };
        Some((write.ids, write.collection, outcome))
    }

    /// Ask the computer to rename one keyword everywhere (SL-J11.5). The computer's mirror is a
    /// copy, so the vocabulary write goes to the library that holds the words: a rename written
    /// here would leave the computer's catalogue with the old word and make the next sync refuse
    /// to replace the copy.
    pub fn rename_tag(&mut self, from: String, to: String) -> AnnotationOutcome {
        self.write_tag(TagWrite::Renamed { from, to })
    }

    /// Ask the computer to remove one keyword from every photo that carries it (SL-J11.5), the
    /// vocabulary's other write and the same rule about whose catalogue owns the word.
    pub fn delete_tag(&mut self, tag: String) -> AnnotationOutcome {
        self.write_tag(TagWrite::Deleted(tag))
    }

    /// Whether a keyword-vocabulary write is still on the wire, so the host keeps repainting.
    #[must_use]
    pub fn writing_tags(&self) -> bool {
        !self.tagging.is_empty()
    }

    /// The one door the two vocabulary writes share: a link with no pairing has no wire to ask,
    /// and a paired one sends on its own worker so a frame is never held by the desktop's answer.
    pub(crate) fn write_tag(&mut self, write: TagWrite) -> AnnotationOutcome {
        let Some(token) = self.token.clone() else {
            return AnnotationOutcome::Refused(i18n::tr("Pair with the desktop first").to_owned());
        };
        let answer = self.spawn_tag(token, write.clone());
        self.tagging.push(Tagging { write, answer });
        AnnotationOutcome::Started
    }

    /// Ask the paired desktop to store one vocabulary write on its own worker: the token and
    /// address are taken now, so a pairing that changes underneath the worker cannot send the
    /// write anywhere but where it was asked.
    fn spawn_tag(&self, token: String, write: TagWrite) -> Arc<Mutex<Option<Result<(), AnnotationFailure>>>> {
        let addr = format!("{host}:{port}", host = self.host, port = self.port);
        let pin = self.pin;
        let answer: Arc<Mutex<Option<Result<(), AnnotationFailure>>>> = Arc::new(Mutex::new(None));
        let worker = Arc::clone(&answer);
        let spawned = std::thread::Builder::new().name("sortlens-tag".into()).spawn(move || {
            let result = match link_wire(addr, pin) {
                Ok(wire) => {
                    let mut client = Client::paired(token, wire);
                    let call = match &write {
                        TagWrite::Renamed { from, to } => client.call("tag.rename", &serde_json::json!({ "from": from, "to": to })),
                        TagWrite::Deleted(tag) => client.call("tag.delete", &serde_json::json!({ "tag": tag })),
                    };
                    call.map(|_| ()).map_err(|error| match error {
                        ClientError::Connection(_) | ClientError::Address { .. } => AnnotationFailure::Held(error.to_string()),
                        ClientError::Server { status: 409, .. } => AnnotationFailure::Stale(error.to_string()),
                        other => AnnotationFailure::Refused(other.to_string()),
                    })
                }
                Err(sentence) => Err(AnnotationFailure::Refused(sentence)),
            };
            if let Ok(mut slot) = worker.lock() {
                *slot = Some(result);
            }
        });
        if let Err(error) = spawned
            && let Ok(mut slot) = answer.lock()
        {
            *slot = Some(Err(AnnotationFailure::Held(error.to_string())));
        }
        answer
    }

    /// Take one landed keyword-vocabulary write, if this frame had one (SL-J11.5).
    ///
    /// A rename or delete is a one-shot, not a held edit: it is not written into
    /// `pending.rs`, so a desktop this phone could not reach answers as a refusal with its own
    /// sentence rather than a change the host claims to keep. A refusal is the desktop's answer
    /// and is never retried.
    pub fn poll_tag_write(&mut self) -> Option<(TagWrite, AnnotationOutcome)> {
        let index = self
            .tagging
            .iter()
            .position(|write| write.answer.lock().ok().is_some_and(|slot| slot.is_some()))?;
        let write = self.tagging.remove(index);
        let answer = {
            let mut slot = write.answer.lock().ok()?;
            slot.take()?
        };
        let outcome = match answer {
            Ok(()) => {
                self.link = LinkState::Reachable;
                AnnotationOutcome::Stored
            }
            Err(AnnotationFailure::Held(reason)) => {
                self.link = LinkState::Away;
                AnnotationOutcome::Refused(reason)
            }
            Err(AnnotationFailure::Stale(reason) | AnnotationFailure::Refused(reason)) => {
                self.link = LinkState::Reachable;
                AnnotationOutcome::Refused(reason)
            }
        };
        Some((write.write, outcome))
    }

    /// Both halves of the remote bar's write, differing only in the registry call. A tap made
    /// while another write is in flight, or while the phone already holds an unconfirmed one,
    /// joins the queue instead of overtaking it: two edits to one row must reach the desktop in
    /// the order they were made.
    fn write_annotation(&mut self, id: PhotoId, kind: AnnotationWrite) -> AnnotationOutcome {
        if self.token.is_none() {
            return AnnotationOutcome::Refused(i18n::tr("Pair with the desktop first").to_owned());
        }
        if self.annotation.is_some() || !self.edits.is_empty() {
            return if self.hold(id, &kind) {
                AnnotationOutcome::Held
            } else {
                AnnotationOutcome::Refused(i18n::tr("This phone is holding too many changes for the desktop").to_owned())
            };
        }
        // A write made from the page on the glass carries that page's revision (SL-J11.5), so a
        // desktop that moved on while the person was looking refuses the stale intent instead of
        // overwriting an edit nobody saw. A page restored from an older cache is not a read this
        // launch made, so it makes no claim; a held write flushes with none either, because its
        // intent predates every answer the desktop has given since.
        let expect = self
            .page_read
            .then(|| self.page.as_ref().map(|page| page.rev))
            .flatten()
            .filter(|rev| *rev > 0);
        self.start_annotation(id, kind, false, expect)
    }

    /// Start the one annotation worker for this fact. `queued` says the write came from the head
    /// of the queue, so a transport failure puts it back where it was instead of behind newer
    /// taps.
    fn start_annotation(&mut self, id: PhotoId, kind: AnnotationWrite, queued: bool, expect: Option<u64>) -> AnnotationOutcome {
        let Some(token) = self.token.clone() else {
            return AnnotationOutcome::Refused(i18n::tr("Pair with the desktop first").to_owned());
        };
        let addr = format!("{host}:{port}", host = self.host, port = self.port);
        let pin = self.pin;
        let answer: Arc<Mutex<Option<Result<(), AnnotationFailure>>>> = Arc::new(Mutex::new(None));
        let worker = Arc::clone(&answer);
        let asked = kind.clone();
        let spawned = std::thread::Builder::new().name("sortlens-annotate".into()).spawn(move || {
            let result = match link_wire(addr, pin) {
                Ok(wire) => {
                    let mut client = Client::paired(token, wire);
                    let call = match asked {
                        AnnotationWrite::Rated(stars) => client.rate(id, stars, expect),
                        AnnotationWrite::Flagged(flag) => client.flag(id, flag, expect),
                        AnnotationWrite::Labelled(label) => client.label(id, label, expect),
                        AnnotationWrite::Keyword(tag, add) => client.keyword(id, &tag, add, expect),
                    };
                    // A count of zero is the desktop saying it changed nothing: the row it was told
                    // about is not the one it holds, so the phone must not paint a state the desktop
                    // never stored.
                    let result = call.and_then(|changed| {
                        if changed == 0 {
                            Err(ClientError::Server {
                                status: 200,
                                message: i18n::tr("The desktop did not change that photograph").to_owned(),
                            })
                        } else {
                            Ok(())
                        }
                    });
                    // A desktop that cannot be reached is not a refusal: its change is held and tried
                    // again when it answers. A refusal — a bad scope, a row it no longer holds, an
                    // identity this phone did not pin — is the desktop's own answer and is never queued.
                    result.map_err(|error| match error {
                        ClientError::Connection(_) | ClientError::Address { .. } => AnnotationFailure::Held(error.to_string()),
                        // A 409 is the desktop's optimistic-concurrency refusal: the row it holds is from a
                        // revision this phone has left, which is a reconcile rather than a lost write.
                        ClientError::Server { status: 409, .. } => AnnotationFailure::Stale(error.to_string()),
                        other => AnnotationFailure::Refused(other.to_string()),
                    })
                }
                Err(sentence) => Err(AnnotationFailure::Refused(sentence)),
            };
            if let Ok(mut slot) = worker.lock() {
                *slot = Some(result);
            }
        });
        if let Err(error) = spawned
            && let Ok(mut slot) = answer.lock()
        {
            *slot = Some(Err(AnnotationFailure::Held(error.to_string())));
        }
        self.annotation = Some(Annotation { id, kind, queued, answer });
        AnnotationOutcome::Started
    }

    /// Take a landed annotation write, if this frame had one. The answer carries the row and the
    /// fact that was asked for, so the viewer repaints only what the desktop stored — and the
    /// held page's row is updated in place, so the shelf shows the change on the way back. A
    /// write the desktop could not be reached for is held in the queue instead.
    pub fn poll_annotation(&mut self) -> Option<(PhotoId, AnnotationWrite, AnnotationOutcome)> {
        let annotation = self.annotation.as_ref()?;
        let answer = annotation.answer.lock().ok()?.take()?;
        let (id, kind, queued) = (annotation.id, annotation.kind.clone(), annotation.queued);
        self.annotation = None;
        let outcome = match answer {
            Ok(()) => {
                self.link = LinkState::Reachable;
                AnnotationOutcome::Stored
            }
            Err(AnnotationFailure::Held(_)) => {
                // The wire was asked and nothing answered, which is what the chip says.
                self.link = LinkState::Away;
                if queued {
                    self.restore_edit(id, kind.clone());
                } else {
                    let _ = self.hold(id, &kind);
                }
                AnnotationOutcome::Held
            }
            // A refusal is the computer answering: it is there, and it said no.
            Err(AnnotationFailure::Refused(reason)) => {
                self.link = LinkState::Reachable;
                AnnotationOutcome::Refused(reason)
            }
            // A stale refusal means the desktop is there and holds newer rows than the ones this
            // phone painted. A change held from the same stale page would be refused again, so it
            // is dropped; the page is asked again so the next frame paints the computer's state,
            // never the tap it refused (SL-J11.5's reconcile on `StaleRevision`).
            Err(AnnotationFailure::Stale(reason)) => {
                self.link = LinkState::Reachable;
                if queued && self.edits.front().is_some_and(|edit| edit.id == id && edit.kind == kind) {
                    self.edits.pop_front();
                    self.remember_edits();
                }
                self.reread_page();
                AnnotationOutcome::Refused(reason)
            }
        };
        if outcome == AnnotationOutcome::Stored {
            if queued && self.edits.front().is_some_and(|edit| edit.id == id && edit.kind == kind) {
                self.edits.pop_front();
                self.remember_edits();
            }
            if let Some(page) = self.page.as_mut()
                && let Some(row) = page.photos.iter_mut().find(|photo| photo.id == id)
            {
                match &kind {
                    AnnotationWrite::Rated(stars) => row.rating = *stars,
                    AnnotationWrite::Flagged(flag) => row.flag = flag.id().to_string(),
                    AnnotationWrite::Labelled(label) => row.label = *label,
                    AnnotationWrite::Keyword(tag, true) => {
                        if !row.tags.iter().any(|held| held == tag) {
                            row.tags.push(tag.clone());
                        }
                    }
                    AnnotationWrite::Keyword(tag, false) => row.tags.retain(|held| held != tag),
                }
            }
            if let Some(page) = self.page.as_mut() {
                // The desktop stored a change, so its catalogue is at a newer revision than the
                // one this page was read at. The rows are this phone's optimistic copy now, not
                // the desktop's state, so a following write makes no revision claim until the
                // page is read again.
                page.rev = 0;
            }
            // The desktop just answered: the next held change may go now.
            self.flush_edits();
        }
        Some((id, kind, outcome))
    }

    /// Hold one change for a desktop that cannot be reached. A second tap on the same fact
    /// replaces the held one rather than queueing twice — three taps on one star mean one star.
    /// `false` means the queue is full, which the caller says rather than hiding.
    fn hold(&mut self, id: PhotoId, kind: &AnnotationWrite) -> bool {
        if let Some(held) = self.edits.iter_mut().find(|edit| edit.id == id && edit.kind.same_fact(kind)) {
            held.kind = kind.clone();
        } else if self.edits.len() < pending::MAX_EDITS {
            self.edits.push_back(pending::Edit { id, kind: kind.clone() });
        } else {
            return false;
        }
        self.remember_edits();
        true
    }

    /// Put a change the worker could not deliver back at the head of the queue, in the place it
    /// was tried from, so an older edit is never overtaken by a newer one.
    fn restore_edit(&mut self, id: PhotoId, kind: AnnotationWrite) {
        if let Some(held) = self.edits.iter_mut().find(|edit| edit.id == id && edit.kind.same_fact(&kind)) {
            held.kind = kind;
        } else {
            if self.edits.len() >= pending::MAX_EDITS {
                self.edits.pop_back();
            }
            self.edits.push_front(pending::Edit { id, kind });
        }
        self.remember_edits();
    }

    /// Hold a collection membership the desktop could not be reached for. A later membership of
    /// the same collection joins the held one rather than queueing twice, so adding four rows in
    /// one go and two in the next is one write of six. Past `pending::MAX_COLLECTIONS` the
    /// oldest collection leaves, the same bound and the same rule the annotations follow.
    fn hold_collection(&mut self, collection: CollectionId, ids: &[PhotoId]) {
        let next = pending::CollectionWrite {
            collection,
            ids: ids.to_vec(),
        };
        if let Some(held) = self.collections.iter_mut().find(|held| held.collection == collection) {
            held.merge(&next);
        } else {
            while self.collections.len() >= pending::MAX_COLLECTIONS {
                self.collections.pop_front();
            }
            self.collections.push_back(next);
        }
        self.remember_edits();
    }

    /// The desktop stored a collection write: a held membership of the same collection that
    /// names no row this write did not wins nothing, so it leaves the queue. A held membership
    /// that names rows the stored write did not is another ask (the rows came from a later tap)
    /// and stays, minus the rows this write has just put in the collection.
    fn spend_collection(&mut self, collection: CollectionId, ids: &[PhotoId]) {
        let before = self.collections.len();
        self.collections = self
            .collections
            .iter()
            .filter_map(|held| {
                if held.collection != collection {
                    return Some(held.clone());
                }
                let rows: Vec<PhotoId> = held.ids.iter().copied().filter(|id| !ids.contains(id)).collect();
                (!rows.is_empty()).then_some(pending::CollectionWrite { collection, ids: rows })
            })
            .collect();
        if self.collections.len() != before {
            self.remember_edits();
        }
    }

    /// Keep the queue where the next launch reads it. A file that cannot be written is dropped
    /// without a word: it must never stand between a person and the change they asked for.
    fn remember_edits(&self) {
        let Some(path) = self.edits_path.as_ref() else {
            return;
        };
        let snapshot = pending::Snapshot {
            host: self.host.clone(),
            port: self.port,
            edits: self.edits.iter().cloned().collect(),
            collections: self.collections.iter().cloned().collect(),
        };
        let _ = pending::save(path, &snapshot);
    }

    /// Try the oldest held change again, once the desktop has answered something. The host calls
    /// this when a page or a preview lands, so a phone that wakes up with the desktop back sends
    /// what it held instead of waiting for a timer or for another tap.
    ///
    /// Annotations go first, one at a time, in the order they were made; the oldest held
    /// collection membership goes only when no annotation is waiting, because a collection write
    /// is one worker of its own and two of the link's writes in flight would let the bar's order
    /// and the collection's order reach the desktop out of turn.
    pub fn flush_edits(&mut self) {
        if self.token.is_none() {
            return;
        }
        if !self.edits.is_empty() {
            if self.annotation.is_some() {
                return;
            }
            if let Some(next) = self.edits.front().cloned() {
                let _ = self.start_annotation(next.id, next.kind, true, None);
            }
            return;
        }
        if !self.collecting.is_empty() {
            return;
        }
        let Some(next) = self.collections.front().cloned() else {
            return;
        };
        let Some(token) = self.token.clone() else {
            return;
        };
        let answer = self.spawn_collection(token, next.ids.clone(), next.collection);
        self.collecting.push(Collecting {
            ids: next.ids,
            collection: next.collection,
            answer,
        });
    }

    /// How many changes the phone is holding for the desktop, for the screen's own sentence.
    #[must_use]
    pub fn held_edits(&self) -> usize {
        self.edits.len()
    }

    /// How many collection memberships the phone is holding, for the test that proves a held
    /// one goes when the desktop answers.
    #[must_use]
    pub fn held_collections(&self) -> usize {
        self.collections.len()
    }

    /// Whether an annotation write is in flight, so the viewer keeps its sentence up.
    #[must_use]
    pub fn writing_annotation(&self) -> bool {
        self.annotation.is_some()
    }
    /// One held decoded thumbnail, for a host that uploads textures straight to the GPU.
    #[must_use]
    pub fn thumbnail(&self, id: PhotoId) -> Option<&Arc<sortlens_thumbs::Thumbnail>> {
        self.thumbs.iter().find(|(held, _)| *held == id).map(|(_, thumb)| thumb)
    }

    /// How many thumbnails the link holds, for the test that the cache is bounded.
    #[must_use]
    pub fn thumbs_held(&self) -> usize {
        self.thumbs.len()
    }

    /// Drop the page and its pictures. Called when the phone leaves the desktop's library, so a
    /// browse does not keep a stranger's rows alive in memory after the person has gone back.
    pub fn clear_shelf(&mut self) {
        self.shelf = None;
        self.page = None;
        self.page_error = None;
        self.page_read = false;
        self.page_query = None;
        self.thumbs.clear();
        self.thumb_failed.clear();
        self.thumb_refused_events.clear();
        self.pipeline = None;
        self.focus = None;
        self.cancel_viewer();
        self.cancel_original();
        self.viewer_cache.clear();
        self.viewer_failed.clear();
        self.annotation = None;
    }

    /// The finished run's result, once. The host carries [`SendOutcome::to_remove`] out through
    /// [`remove_from_phone`] and then records the whole story with [`DesktopLink::set_last`].
    pub fn take_outcome(&mut self) -> Option<SendOutcome> {
        self.queue.as_mut()?.take_outcome()
    }

    /// Record the sentence the Settings section paints for the last finished run. The host owns
    /// the wording because only it knows whether the ack's removals could be carried out.
    pub fn set_last(&mut self, text: String) {
        self.last = Some(text);
    }
}

/// The one sentence a finished run earns, failures named the way a notice would read them. The
/// ack's remove decisions are still decisions here — the host appends what it could carry out.
pub(crate) fn sentence(outcome: &SendOutcome) -> String {
    // Every clause is a catalogue row, the separators included: a language may join its clauses
    // with its own marks, and the counts keep the reader's digits. The engine's own error text is
    // a value here, not a sentence this module words.
    let mut text = if outcome.sent == 0 {
        i18n::tr("Nothing was sent").to_owned()
    } else {
        i18n::fmt(
            "Sent {n} photo(s): {kept} kept, {removed} to remove",
            &[
                ("n", &i18n::count(outcome.sent as u64)),
                ("kept", &i18n::count(outcome.kept as u64)),
                ("removed", &i18n::count(outcome.removed as u64)),
            ],
        )
    };
    if outcome.skipped > 0 {
        text.push_str(&i18n::fmt(
            "; {n} already on the computer",
            &[("n", &i18n::count(outcome.skipped as u64))],
        ));
    }
    if let Some((_, reason)) = outcome.failed.first() {
        text.push_str(&i18n::fmt(
            "; {n} failed: {reason}",
            &[("n", &i18n::count(outcome.failed.len() as u64)), ("reason", reason)],
        ));
    }
    if let Some(error) = &outcome.error {
        text.push_str(&i18n::fmt("; {error}", &[("error", error)]));
    }
    if outcome.cancelled {
        text.push_str(i18n::tr(" (stopped)"));
    }
    text
}

/// What carrying the ack's remove decisions out produced.
pub struct Removal {
    /// The coda for the run's sentence; empty when the run kept everything.
    pub coda: String,
    /// The notice to show when there was removal work, already phrased for the person.
    pub notice: Option<String>,
}

/// Carry out the ack's remove decisions through the engine's audited delete path.
///
/// The mode is the host's choice; the phone passes Trash, so a removal is recoverable outside
/// Sortlens and a file whose bytes moved since it was indexed is refused rather than destroyed.
pub fn remove_from_phone(engine: &mut Engine, outcome: &SendOutcome, mode: Mode) -> Removal {
    if outcome.to_remove.is_empty() {
        return Removal {
            coda: String::new(),
            notice: None,
        };
    }
    let ids: Vec<PhotoId> = outcome.to_remove.iter().copied().map(PhotoId).collect();
    let chosen = ids.len();
    match engine.delete_photos(&ids, mode) {
        Ok(report) => {
            let removed = report.applied.len();
            let failed = report.failed.len();
            let reason = report.failed.first().map(|(_, reason)| reason.clone());
            let mut coda = if removed == chosen {
                i18n::fmt("; removed {n} from this phone", &[("n", &i18n::count(removed as u64))])
            } else if removed == 0 {
                i18n::fmt(
                    "; none of the {n} were removed from this phone",
                    &[("n", &i18n::count(chosen as u64))],
                )
            } else {
                i18n::fmt(
                    "; removed {removed} of {chosen} from this phone",
                    &[("removed", &i18n::count(removed as u64)), ("chosen", &i18n::count(chosen as u64))],
                )
            };
            if let Some(reason) = &reason {
                coda.push_str(&i18n::fmt(
                    " ({n} could not be removed: {reason})",
                    &[("n", &i18n::count(failed as u64)), ("reason", reason)],
                ));
            }
            let notice = match &reason {
                Some(reason) => i18n::fmt(
                    "Could not remove {n} photo(s): {reason}",
                    &[("n", &i18n::count(failed as u64)), ("reason", reason)],
                ),
                None => i18n::fmt("Removed {n} photo(s) from this phone", &[("n", &i18n::count(removed as u64))]),
            };
            Removal {
                coda,
                notice: Some(notice),
            }
        }
        Err(error) => {
            let error = error.to_string();
            Removal {
                coda: i18n::fmt(
                    "; none of the {n} were removed from this phone: {error}",
                    &[("n", &i18n::count(chosen as u64)), ("error", &error)],
                ),
                notice: Some(i18n::fmt(
                    "Could not remove {n} photo(s): {error}",
                    &[("n", &i18n::count(chosen as u64)), ("error", &error)],
                )),
            }
        }
    }
}

/// Build the send items for the chosen photographs: name and path from the catalog, the
/// keep-or-remove choice the same for the whole batch. A photograph with no path — a file the
/// last scan found missing — is skipped here, and the queue's own read then cannot fail on it.
pub fn items_for(ids: &[PhotoId], engine: &Engine, remove: bool) -> Vec<SendItem> {
    ids.iter()
        .filter_map(|id| {
            let photo = engine.photo(*id)?;
            let path: PathBuf = engine.path_of(*id)?;
            Some(SendItem {
                id: id.0,
                name: photo.name.clone(),
                path,
                key: photo.key,
                remove_after_upload: remove,
            })
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::prefs::{DesktopPrefs, open as open_prefs};
    use sortlens_core::Flag;
    use sortlens_remote::client::RemotePhoto;
    use sortlens_testkit::Fixture;

    /// An unpaired link answers an honest surface and queues nothing.
    #[test]
    fn an_unpaired_link_queues_nothing() {
        let mut link = DesktopLink::open("", 0, "", "");
        let surface = link.surface();
        assert!(!surface.paired);
        assert!(!surface.sending);
        assert!(surface.waiting.is_none(), "an unpaired phone never says a run is waiting");
        assert!(surface.last.is_none());
        // The send is refused before any thread exists, and the surface stays the same.
        link.send(vec![SendItem {
            id: 1,
            name: "a.jpg".into(),
            path: PathBuf::from("nowhere.jpg"),
            key: 0,
            remove_after_upload: false,
        }]);
        assert!(!link.surface().sending, "an unpaired send never starts a run");
        assert_eq!(link.config(), ("", 0, "", ""));
    }

    /// A failed pairing leaves the link unpaired: the token that never arrived is not stored,
    /// and the reason is what the caller reads.
    #[test]
    fn a_failed_pairing_stores_nothing() {
        // A port that accepts and closes at once: no token ever comes back, deterministically
        // and without waiting out a connect timeout.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the refusing port binds");
        let addr = listener.local_addr().expect("local addr").to_string();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let worker_stop = stop.clone();
        std::thread::spawn(move || {
            while !worker_stop.load(std::sync::atomic::Ordering::SeqCst) {
                if let Ok((stream, _)) = listener.accept() {
                    drop(stream);
                } else {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            }
        });
        let (host, port) = addr.rsplit_once(':').expect("an address with a port");
        let port: u16 = port.parse().expect("a port number");
        let pin = Pin::parse("sha256:00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff").expect("a pin");
        let mut link = DesktopLink::open("", 0, "", "");
        link.pair(host, port, "111111", Some(pin));
        let mut answer = None;
        for _ in 0..20_000 {
            if let Some(result) = link.poll_pair() {
                answer = Some(result);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        let answer = answer.expect("the pairing attempt answers");
        assert!(answer.is_err(), "a closed connection pairs nothing");
        assert!(!link.surface().paired, "a failed pairing leaves the link unpaired");
        assert_eq!(link.pin(), None, "a digest nothing vouched for is not adopted");
        assert!(!link.pairing(), "an answer in hand ends the attempt, whatever it says");
        assert!(link.poll_pair().is_none(), "the answer is read once, not twice");
    }

    /// A socket on `port` in the platform's SO_REUSEPORT group (Darwin's `SO_REUSEPORT` is the
    /// scan's own `SO_REUSEPORT_LB` flag, 0x200), so the scans this test starts bind the port as
    /// members of one group instead of racing another bind for it while it is free. A host that
    /// refuses the ask answers `None` and the caller runs no scan rather than a flaky one. Unix
    /// only; every other platform answers `None`.
    fn hold_reuse_port(port: u16) -> Option<std::net::UdpSocket> {
        #[cfg(unix)]
        {
            use std::os::raw::{c_int, c_void};
            use std::os::unix::io::AsRawFd;
            unsafe extern "C" {
                fn setsockopt(fd: c_int, level: c_int, name: c_int, value: *const c_void, len: u32) -> c_int;
            }
            #[cfg(any(target_os = "ios", target_os = "macos"))]
            let (level, name) = (0xffff as c_int, 0x0200 as c_int);
            #[cfg(not(any(target_os = "ios", target_os = "macos")))]
            let (level, name) = (1 as c_int, 15 as c_int);
            let on: c_int = 1;
            let socket = std::net::UdpSocket::bind(("0.0.0.0", port)).ok()?;
            // SAFETY: the descriptor belongs to a live socket for the length of this call, and `on`
            // is an `int` whose size is what `setsockopt` is told; nothing outlives the borrow.
            let set = unsafe {
                setsockopt(
                    socket.as_raw_fd(),
                    level,
                    name,
                    std::ptr::addr_of!(on).cast::<c_void>(),
                    u32::try_from(std::mem::size_of_val(&on)).ok()?,
                )
            };
            (set == 0).then_some(socket)
        }
        #[cfg(not(unix))]
        {
            let _ = port;
            None
        }
    }

    /// The phone's discovery is the one tap that fills the form: a desktop announcing itself on
    /// this network becomes a row carrying its address, the port it serves and the fingerprint
    /// its beacon carried, so a person types neither. A scan in flight says so, a second scan
    /// does not stack a socket, and nothing is paired by listening.
    ///
    /// The scan binds the discovery port on the wildcard address, so the probe that picked the
    /// port hands it over instead of closing it: `hold_reuse_port` keeps it in this test's reuse
    /// group, so every scan here — the reading one and the later one that must start again — binds
    /// as a member of that group. A port that is free between one bind and the next is a port another
    /// bind may take, and a sibling test run or a launch of the app taking it made `discover` refuse
    /// ("Address already in use") a handful of times in the roughly three hundred tests one
    /// workspace run executes.
    #[test]
    fn an_announced_desktop_becomes_a_row_that_fills_the_form() {
        let pin = Pin::parse("sha256:00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff").expect("a pin");
        let finder = Finder::bind(sortlens_remote::discovery::PORT);
        let Ok(finder) = finder else {
            // A machine already listening on the discovery port (another Sortlens instance) is
            // the one honest reason this test cannot run; nothing else is skipped.
            eprintln!("the discovery port is taken on this host; the link's half is untested here");
            return;
        };
        // The probe's socket is closed before the scan binds, and a port that is free in between is
        // one another bind may take — a sibling test run or a launch of the app — so `discover`
        // refused with "Address already in use". A holder in the same reuse group is bound first and
        // stays bound for the whole test: the port is never free, and every scan, the reading one and
        // the later one that must start again, joins the group beside it.
        let port = finder.port().expect("the bound port");
        let Some(holder) = hold_reuse_port(port) else {
            eprintln!("this host cannot hold the discovery port under SO_REUSEPORT; the scan is untested here");
            return;
        };
        drop(finder);
        let beacon = sortlens_remote::discovery::Beacon::new("Studio Mac", 52_114, Some(pin)).expect("a beacon");
        let sender = std::net::UdpSocket::bind(("127.0.0.1", 0)).expect("a sender");
        let wire = beacon.wire();
        let announced = std::thread::spawn(move || {
            for _ in 0..40 {
                let _ = sender.send_to(wire.as_bytes(), ("127.0.0.1", port));
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        });

        let mut link = DesktopLink::open("", 0, "", "");
        link.discover(std::time::Duration::from_millis(400)).expect("the scan starts");
        assert!(link.surface().discovering, "the form says it is looking");
        assert!(link.found().is_empty(), "nothing is known before an answer");
        let mut answer = None;
        for _ in 0..2_000 {
            if let Some(heard) = link.poll_discover() {
                answer = Some(heard);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        announced.join().expect("the sender finishes");
        let heard = answer.expect("the scan answers");
        assert!(!heard.is_empty(), "the announced desktop is heard");

        let surface = link.surface();
        assert!(!surface.discovering, "a finished scan stops saying it is looking");
        assert!(surface.discovery_ran, "and the form may say what it found");
        let row = surface
            .discovered
            .first()
            .unwrap_or_else(|| panic!("an announced desktop is a row: {:?}", surface.discovered));
        assert_eq!(row.name, "Studio Mac");
        assert_eq!(row.host, "127.0.0.1");
        assert_eq!(row.port, 52_114);
        assert_eq!(row.fingerprint, pin.to_string(), "the beacon's digest fills the fingerprint field");
        assert!(!surface.paired, "listening pairs nothing");
        assert_eq!(link.config(), ("", 0, "", ""), "and stores no address");
        let again = link.discover(std::time::Duration::from_millis(10));
        assert!(again.is_ok(), "a later scan starts again: {again:?}");
        link.poll_discover();
        drop(holder);
    }

    /// A pin is part of the pairing: Forget drops it beside the token, so a later pairing to a
    /// different desktop cannot be vouched for by a fingerprint this phone chose for another.
    #[test]
    fn forgetting_the_desktop_drops_the_pinned_fingerprint() {
        let pin = Pin::parse("sha256:00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff").expect("a pin");
        let mut link = DesktopLink::open("192.168.1.10", 52_114, "tok-1", "phone").with_pin(Some(pin));
        assert_eq!(link.pin(), Some(pin));
        link.forget();
        assert_eq!(link.pin(), None);
    }

    /// The form's fingerprint is the wire's pin: an empty field is the plain link, the server's
    /// printed line and the bare hex are the same digest, and anything else is the reason the
    /// wire would refuse it — said before a pairing code is spent.
    #[test]
    fn the_typed_fingerprint_is_the_wire_pin_or_the_reason_it_is_not() {
        let printed = "sha256:00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
        let pin = Pin::parse(printed).expect("the printed digest parses");
        assert_eq!(typed_pin(""), Ok(None), "an empty field is the plain link");
        assert_eq!(typed_pin("   "), Ok(None), "whitespace alone is no fingerprint");
        assert_eq!(typed_pin(&format!(" {printed} ")), Ok(Some(pin)), "the printed line is the digest");
        let bare = printed.strip_prefix("sha256:").expect("the digest's digits").to_uppercase();
        assert_eq!(
            typed_pin(&bare),
            Ok(Some(pin)),
            "a digest copied without its prefix, in either case, is the same pin"
        );
        let short = typed_pin("sha256:0011").expect_err("a short digest is not a pin");
        assert!(short.contains("64"), "the reason names the length: {short}");
        let not_hex = typed_pin(&"z".repeat(64)).expect_err("non-hex digits are not a pin");
        assert!(not_hex.contains("hexadecimal"), "the reason names the digits: {not_hex}");
    }

    /// The typed fingerprint is not a decoration: with one, the attempt's first bytes are a TLS
    /// handshake; without one, the same attempt writes an HTTP request. A listener that records
    /// only the first byte tells the two wires apart, and closing the connection ends the
    /// attempt without a desktop to answer it.
    #[test]
    fn a_typed_fingerprint_puts_tls_on_the_wires_first_byte() {
        fn first_byte(pin: Option<Pin>) -> u8 {
            use std::io::Read as _;
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a listening port");
            let addr = listener.local_addr().expect("local addr");
            let seen = Arc::new(Mutex::new(None::<u8>));
            let worker = seen.clone();
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().expect("a pairing client connects");
                let mut byte = [0u8; 1];
                if stream.read(&mut byte).is_ok() {
                    *worker.lock().expect("the slot") = Some(byte[0]);
                }
            });
            let mut link = DesktopLink::open("", 0, "", "");
            link.pair(&addr.ip().to_string(), addr.port(), "448821", pin);
            server.join().expect("the listener finishes");
            for _ in 0..20_000 {
                if link.poll_pair().is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            seen.lock().expect("the slot").expect("the wire's first byte")
        }

        let pin = Pin::parse("sha256:00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff").expect("a pin");
        assert_eq!(
            first_byte(Some(pin)),
            0x16,
            "the typed fingerprint makes the first record a TLS handshake"
        );
        assert_eq!(
            first_byte(None),
            b'P',
            "an empty fingerprint leaves the plain POST the unpaired wire serves"
        );
    }

    /// The typed pin is kept only beside the token it carried: a pairing's answer adopts it, so
    /// the next launch reopens on the same wire.
    #[test]
    fn a_paired_fingerprint_lands_beside_the_token() {
        let pin = Pin::parse("sha256:00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff").expect("a pin");
        let mut link = DesktopLink::open("192.168.1.10", 52_114, "", "");
        link.pairing = Some(PairAttempt {
            host: "192.168.1.10".to_owned(),
            port: 52_114,
            answer: Arc::new(Mutex::new(Some(Ok(("tok-tls".to_owned(), "phone".to_owned()))))),
            pin: Some(pin),
        });
        let (token, device) = link.poll_pair().expect("the answer lands").expect("the answer pairs");
        assert_eq!((token.as_str(), device.as_str()), ("tok-tls", "phone"));
        assert_eq!(link.pin(), Some(pin), "the digest that carried the token is kept with the token");
        assert_eq!(link.config(), ("192.168.1.10", 52_114, "tok-tls", "phone"));
    }

    /// A server that pairs one client: it reads the request head and answers with a token and
    /// the name the desktop recorded. Returns the address to dial and the thread to join.
    fn fake_pair_server(token: &'static str, device: &'static str) -> (std::net::SocketAddr, std::thread::JoinHandle<()>) {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the pairing port binds");
        let addr = listener.local_addr().expect("local addr");
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("a pairing client connects");
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if stream.read(&mut byte).expect("the request head") == 0 {
                    return;
                }
                head.push(byte[0]);
            }
            // Drain the request body before closing: a socket closed with unread bytes resets
            // the connection on Windows, and the reset can discard the answer the client is
            // about to read.
            let length = String::from_utf8_lossy(&head)
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.trim()
                        .eq_ignore_ascii_case("Content-Length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            let mut body = vec![0u8; length];
            stream.read_exact(&mut body).expect("the request body");
            let answer = format!("{{\"ok\":true,\"token\":\"{token}\",\"device\":\"{device}\"}}");
            let response = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{answer}", answer.len());
            stream.write_all(response.as_bytes()).expect("the answer");
        });
        (addr, handle)
    }

    /// An answer that lands on the first poll is not lost, and the address the person typed
    /// lands with the token: a stored token always names the desktop it belongs to.
    #[test]
    fn a_pairing_answer_keeps_the_address_it_paired_with() {
        let (addr, server) = fake_pair_server("tok-9", "Ian's phone");
        let mut link = DesktopLink::open("", 0, "", "");
        link.pair(&addr.ip().to_string(), addr.port(), "448821", None);
        assert!(link.pairing(), "the attempt is in flight");
        let mut answer = None;
        for _ in 0..20_000 {
            if let Some(result) = link.poll_pair() {
                answer = Some(result);
                break;
            }
            // The first frame after the tap often polls before the worker has connected; the
            // attempt must survive that frame for the answer to arrive at all.
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let (token, device) = answer.expect("the pairing answers").expect("the server pairs it");
        server.join().expect("the fake server finishes");
        assert_eq!(token, "tok-9");
        assert_eq!(device, "Ian's phone");
        let host = addr.ip().to_string();
        assert_eq!(
            link.config(),
            (host.as_str(), addr.port(), "tok-9", "Ian's phone"),
            "the token and the address it belongs to land together"
        );
        assert!(link.surface().paired);
        assert!(!link.pairing(), "the answer ends the attempt");
        assert!(link.poll_pair().is_none(), "the answer is read once");
    }

    /// The pairing tap refuses a computer that no fingerprint pinned (SL-J11.8): the code is
    /// not spent on a plain wire, nothing is stored, and the sentence says what to do instead.
    /// The address is TEST-NET-1, which no local test serves, so the refusal is the wire rule's
    /// answer rather than a connection that happened to fail.
    #[test]
    fn a_pairing_to_another_computer_without_a_fingerprint_is_refused() {
        let mut link = DesktopLink::open("", 0, "", "");
        link.pair("192.0.2.10", 52_114, "448821", None);
        assert!(link.pairing(), "the attempt is in flight");
        let mut answer = None;
        for _ in 0..20_000 {
            if let Some(result) = link.poll_pair() {
                answer = Some(result);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let reason = answer.expect("the refusal lands").expect_err("a plain LAN pairing is refused");
        assert!(reason.contains("unencrypted"), "the sentence says why: {reason}");
        assert!(reason.contains("fingerprint"), "and what to do instead: {reason}");
        assert_eq!(link.config(), ("", 0, "", ""), "no token and no address are stored");
        assert!(!link.surface().paired, "the phone stays unpaired");
    }

    /// A server that pairs one client and keeps the request body, so a test can read what the
    /// phone actually sent.
    fn fake_pair_server_capturing_body() -> (
        std::net::SocketAddr,
        std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
        std::thread::JoinHandle<()>,
    ) {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the pairing port binds");
        let addr = listener.local_addr().expect("local addr");
        let captured = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let shared = captured.clone();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("a pairing client connects");
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if stream.read(&mut byte).expect("the request head") == 0 {
                    return;
                }
                head.push(byte[0]);
            }
            let length = String::from_utf8_lossy(&head)
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.trim()
                        .eq_ignore_ascii_case("Content-Length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            let mut body = vec![0u8; length];
            stream.read_exact(&mut body).expect("the request body");
            if let Ok(mut slot) = shared.lock() {
                *slot = body;
            }
            let answer = "{\"ok\":true,\"token\":\"tok-install\",\"device\":\"phone\"}";
            let response = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{answer}", answer.len());
            stream.write_all(response.as_bytes()).expect("the answer");
        });
        (addr, captured, handle)
    }

    /// Pairing from the phone names its installation on the wire, so the server can replace the
    /// token an earlier pairing from this installation left behind.
    #[test]
    fn a_pairing_request_carries_the_installation_id() {
        let install = "0123456789abcdef".repeat(2);
        let (addr, body, server) = fake_pair_server_capturing_body();
        let mut link = DesktopLink::open("", 0, "", "").with_install(install.clone());
        assert_eq!(link.install(), install, "the link keeps the id it was opened with");
        link.pair(&addr.ip().to_string(), addr.port(), "448821", None);
        let mut answer = None;
        for _ in 0..20_000 {
            if let Some(result) = link.poll_pair() {
                answer = Some(result);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        answer.expect("the pairing answers").expect("the fake server pairs it");
        server.join().expect("the fake server finishes");
        let body = body.lock().expect("the captured body").clone();
        let request: serde_json::Value = serde_json::from_slice(&body).expect("a JSON pairing body");
        assert_eq!(request["install"], install, "the phone tells the server which installation it is");
        assert_eq!(request["device"], DEVICE);
    }

    /// The link's config is what a settings document needs to reopen the pairing, and Forget
    /// empties it.
    #[test]
    fn the_config_round_trips_through_the_document_and_forget_empties_it() {
        let fixture = Fixture::new("phone-link-config");
        let (mut store, _) = open_prefs(fixture.root());
        store.update(|prefs: &mut crate::prefs::PhonePrefs| {
            prefs.desktop = DesktopPrefs {
                host: "192.168.1.10".into(),
                port: 52_114,
                token: "tok-1".into(),
                device: "Ian's phone".into(),
                tls: String::new(),
                wifi_only: false,
            };
        });
        store.flush().expect("the settings file is writable");
        let (store, report) = open_prefs(fixture.root());
        assert!(!report.has_problems());
        let d = &store.get().desktop;
        let mut link = DesktopLink::open(&d.host, d.port, &d.token, &d.device);
        assert!(link.surface().paired, "a stored token pairs the link");
        assert_eq!(link.config(), ("192.168.1.10", 52_114, "tok-1", "Ian's phone"));
        link.forget();
        let (host, port, token, device) = link.config();
        assert!(host.is_empty() && port == 0 && token.is_empty() && device.is_empty());
        assert!(!link.surface().paired);
    }

    /// A library with `photos` scanned JPEGs under its own fixture, and the fixture that holds
    /// them (kept alive by the caller so the files outlive the engine).
    fn scanned(name: &str, photos: usize) -> (Fixture, Engine) {
        let fixture = Fixture::new(name);
        for n in 0..photos {
            fixture.jpeg(&format!("Photos/{n}.jpg"), [30 + n as u8 * 20, 70, 150], 32, 32);
        }
        let mut engine = Engine::open(fixture.root().join("library")).expect("library opens");
        engine
            .run(
                "library.addFolder",
                &serde_json::json!({ "path": fixture.root().join("Photos").to_string_lossy() }),
            )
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
        (fixture, engine)
    }

    /// The phone reads the desktop's whole catalogue on the paired wire: one `library.snapshot`
    /// with the token, answered as the JSON the mirror stores. The snapshot the desktop answers
    /// is the snapshot the caller gets, and the chip learns the computer was reached.
    #[test]
    fn the_phone_reads_the_desktops_whole_catalogue_on_the_paired_wire() {
        use std::io::{Read as _, Write as _};
        let (_fixture, mut desktop) = scanned("phone-snapshot-wire", 2);
        let snapshot = desktop.snapshot_json().expect("the desktop's snapshot");
        desktop.close().expect("close");
        drop(desktop);

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the snapshot port binds");
        let addr = listener.local_addr().expect("local addr");
        let seen = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let captured = Arc::clone(&seen);
        let sent = snapshot.clone();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("the snapshot client connects");
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if stream.read(&mut byte).expect("the request head") == 0 {
                    return;
                }
                head.push(byte[0]);
            }
            let head = String::from_utf8_lossy(&head).into_owned();
            let length = head
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            let mut body = vec![0u8; length];
            stream.read_exact(&mut body).expect("the request body");
            if let Ok(mut slot) = captured.lock() {
                slot.push((head.clone(), String::from_utf8_lossy(&body).into_owned()));
            }
            let answer = serde_json::json!({ "ok": true, "result": { "snapshot": sent } }).to_string();
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                answer.len()
            );
            stream.write_all(head.as_bytes()).expect("the answer head");
            stream.write_all(answer.as_bytes()).expect("the answer body");
        });

        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-snapshot", DEVICE);
        assert!(!link.reading_snapshot(), "nothing is in flight before the tap");
        link.read_snapshot(None);
        assert!(link.reading_snapshot(), "the read says it is in flight");
        let mut got = None;
        for _ in 0..20_000 {
            if let Some(answer) = link.poll_snapshot() {
                got = Some(answer);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        server.join().expect("the fake desktop finishes");
        let got = got.expect("the snapshot read answers").expect("the snapshot is a catalogue");
        match got {
            SnapshotAnswer::Full { snapshot: got, .. } => {
                assert_eq!(got, snapshot, "the bytes the desktop answered are the mirror's source");
            }
            SnapshotAnswer::Same { .. } => panic!("a first ask with no sequence is the whole catalogue"),
        }
        assert_eq!(link.surface().link, LinkState::Reachable, "an answer is the chip's fact");
        assert!(!link.reading_snapshot(), "the answer ends the read");

        let seen = seen.lock().expect("the request was captured");
        let (head, body) = seen.first().expect("one request");
        assert_eq!(head.lines().next(), Some("POST /api HTTP/1.1"));
        assert!(
            head.lines()
                .any(|line| line.eq_ignore_ascii_case("authorization: Bearer tok-snapshot")),
            "the paired token rides the read"
        );
        assert!(
            body.contains("\"library.snapshot\""),
            "the registry command is the snapshot: {body}"
        );
    }

    /// A catalogue larger than one answer is read a page at a time, and the link hands the host
    /// one assembled snapshot with the edition's sequence (SL-J11.4's page size).
    #[test]
    fn the_phone_reads_a_snapshot_larger_than_one_answer_page_by_page() {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the paged port binds");
        let addr = listener.local_addr().expect("local addr");
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let captured = Arc::clone(&seen);
        let server = std::thread::spawn(move || {
            for (ids, next) in [(vec![1u64, 2], Some(2usize)), (vec![3u64], None)] {
                let (mut stream, _) = listener.accept().expect("the paged client connects");
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).expect("the request head") == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let length = head
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                let mut body = vec![0u8; length];
                stream.read_exact(&mut body).expect("the request body");
                if let Ok(mut slot) = captured.lock() {
                    slot.push(String::from_utf8_lossy(&body).into_owned());
                }
                let rows: Vec<serde_json::Value> = ids.iter().map(|id| serde_json::json!({ "id": id, "name": "a.jpg" })).collect();
                let document = serde_json::json!({ "schema": 3, "seq": 9, "roots": [], "photos": rows });
                let answer = serde_json::json!({
                    "ok": true,
                    "result": { "snapshot": document.to_string(), "seq": 9, "next": next, "total": 3 }
                })
                .to_string();
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    answer.len()
                );
                stream.write_all(head.as_bytes()).expect("the answer head");
                stream.write_all(answer.as_bytes()).expect("the answer body");
            }
        });

        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-pages", DEVICE);
        link.read_snapshot(None);
        let mut got = None;
        for _ in 0..20_000 {
            if let Some(answer) = link.poll_snapshot() {
                got = Some(answer);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        server.join().expect("the fake desktop finishes");
        let got = got.expect("the paged read answers").expect("the pages assemble");
        match got {
            SnapshotAnswer::Full { snapshot, seq } => {
                assert_eq!(seq, 9);
                let document: serde_json::Value = serde_json::from_str(&snapshot).expect("the assembled snapshot parses");
                let ids: Vec<u64> = document["photos"]
                    .as_array()
                    .expect("photos")
                    .iter()
                    .filter_map(|row| row["id"].as_u64())
                    .collect();
                assert_eq!(ids, vec![1, 2, 3], "the link hands the host the whole catalogue once");
            }
            SnapshotAnswer::Same { .. } => panic!("a first ask is the whole catalogue"),
        }

        let seen = seen.lock().expect("the requests were captured");
        assert_eq!(seen.len(), 2, "two pages, two requests");
        assert!(seen[0].contains("\"limit\":256"), "the page size is asked for: {}", seen[0]);
        assert!(seen[0].contains("\"offset\":0"), "{}", seen[0]);
        assert!(
            seen[1].contains("\"offset\":2"),
            "the walk follows the answer's next page: {}",
            seen[1]
        );
    }

    /// SL-J12 S5: a legacy snapshot or cached mirror whose rows carry no `hint` field must still
    /// page across the wire, write and reopen as a mirror, and render cleanly in the grid.
    #[test]
    fn a_snapshot_without_hints_still_pages_and_renders() {
        use std::io::{Read as _, Write as _};
        let (fixture, mut desktop) = scanned("phone-snapshot-no-hints", 3);
        let raw_snapshot = desktop.snapshot_json().expect("the desktop's snapshot");
        desktop.close().expect("close");
        drop(desktop);

        // Strip any `hint` field explicitly to model an older server / older cached mirror.
        let whole_doc: serde_json::Value = serde_json::from_str(&raw_snapshot).expect("parse snapshot");
        let all_rows = whole_doc["photos"].as_array().expect("photos").clone();
        assert_eq!(all_rows.len(), 3);
        let stripped: Vec<serde_json::Value> = all_rows
            .into_iter()
            .map(|mut row| {
                if let Some(obj) = row.as_object_mut() {
                    obj.remove("hint");
                }
                row
            })
            .collect();
        let mut page1_doc = whole_doc.clone();
        page1_doc["photos"] = serde_json::Value::Array(stripped[0..2].to_vec());
        let mut page2_doc = whole_doc.clone();
        page2_doc["photos"] = serde_json::Value::Array(stripped[2..3].to_vec());

        let pages_json = vec![(page1_doc.to_string(), Some(2usize)), (page2_doc.to_string(), None)];

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind legacy snapshot port");
        let addr = listener.local_addr().expect("local addr");
        let server = std::thread::spawn(move || {
            for (snap_text, next) in pages_json {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).expect("head") == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let length = head
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                let mut body = vec![0u8; length];
                stream.read_exact(&mut body).expect("body");
                let answer = serde_json::json!({
                    "ok": true,
                    "result": {
                        "snapshot": snap_text,
                        "seq": 5,
                        "next": next,
                        "total": 3,
                    }
                })
                .to_string();
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                );
                stream.write_all(response.as_bytes()).expect("write answer");
            }
        });

        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-legacy", DEVICE);
        link.read_snapshot(None);
        let mut got = None;
        for _ in 0..20_000 {
            if let Some(answer) = link.poll_snapshot() {
                got = Some(answer);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        server.join().expect("fake server finishes");

        let assembled = match got.expect("snapshot landed").expect("snapshot ok") {
            SnapshotAnswer::Full { snapshot, .. } => snapshot,
            SnapshotAnswer::Same { .. } => panic!("expected full snapshot"),
        };

        // Persist into the phone mirror and reopen offline — every row opens with `hint: None`
        // and the grid renders cleanly without panicking.
        let data_dir = fixture.root().join("phone-data");
        let synced = crate::mirror::write(&data_dir, &assembled).expect("legacy mirror writes");
        assert_eq!(synced.photos, 3);

        let (mut sources, failure) = crate::sources::SourceManager::open(&data_dir, crate::prefs::ActiveSource::Server);
        assert_eq!(failure, None, "legacy mirror opens offline");
        let page = sources
            .engine()
            .page(&sortlens_engine::Filter::default(), sortlens_engine::Sort::Natural, 0, 10);
        assert_eq!(page.total, 3);
        assert!(page.photos.iter().all(|photo| photo.hint.is_none()), "legacy rows have no hint");

        let ctx = egui::Context::default();
        let mut ui_state = sortlens_ui::UiState::new(sortlens_ui::ThemeKind::Charcoal, 0.0);
        let mut thumbs = sortlens_ui::Thumbnails::remote(data_dir.join("Server/Cache/thumbs"), PREVIEW_EDGE);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(390.0, 844.0))),
            ..egui::RawInput::default()
        };
        let mut output = ctx.run_ui(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = sortlens_ui::show(ui, &mut ui_state, sources.engine_mut(), &mut thumbs);
            });
        });
        output.textures_delta.clear();
        assert!(!output.shapes.is_empty(), "grid rendered legacy rows without hints");
        assert!(
            !thumbs.take_remote_wants(8).is_empty(),
            "legacy cells without hints still ask the wire for thumbnails"
        );
    }

    /// A refresh asks with the sequence the last copy carried, and an unchanged computer answers
    /// without a snapshot: the link says so rather than handing the host a catalogue to rewrite
    /// over an unchanged mirror (SL-J11.4's cheapest delta).
    #[test]
    fn a_refresh_asks_with_its_sequence_and_hears_that_nothing_changed() {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the refresh port binds");
        let addr = listener.local_addr().expect("local addr");
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let captured = Arc::clone(&seen);
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("the refresh client connects");
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if stream.read(&mut byte).expect("the request head") == 0 {
                    return;
                }
                head.push(byte[0]);
            }
            let head = String::from_utf8_lossy(&head).into_owned();
            let length = head
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            let mut body = vec![0u8; length];
            stream.read_exact(&mut body).expect("the request body");
            if let Ok(mut slot) = captured.lock() {
                slot.push(String::from_utf8_lossy(&body).into_owned());
            }
            let answer = serde_json::json!({ "ok": true, "result": { "unchanged": true, "seq": 7 } }).to_string();
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                answer.len()
            );
            stream.write_all(head.as_bytes()).expect("the answer head");
            stream.write_all(answer.as_bytes()).expect("the answer body");
        });

        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-refresh", DEVICE);
        link.read_snapshot(Some(7));
        let mut got = None;
        for _ in 0..20_000 {
            if let Some(answer) = link.poll_snapshot() {
                got = Some(answer);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        server.join().expect("the fake desktop finishes");
        let got = got.expect("the refresh answers").expect("the answer is readable");
        assert!(
            matches!(got, SnapshotAnswer::Same { seq: 7 }),
            "an unchanged computer names the sequence it compared"
        );

        let seen = seen.lock().expect("the request was captured");
        let body = seen.first().expect("one request");
        assert!(body.contains("\"library.snapshot\""), "{body}");
        assert!(body.contains("\"since\":7"), "the ask carries the sequence it holds: {body}");
    }

    /// The send items come from the engine's own catalog: name, path and the batch's one
    /// keep-or-remove choice, and a missing photograph is skipped rather than queued to fail.
    #[test]
    fn the_items_come_from_the_catalog() {
        let (_fixture, mut engine) = scanned("phone-link-items", 2);
        let all = engine.all_photos();
        assert_eq!(all.len(), 2);
        let ids: Vec<PhotoId> = all.iter().map(|photo| photo.id).collect();
        let items = items_for(&ids, &engine, true);
        assert_eq!(items.len(), 2);
        assert!(
            items.iter().all(|item| item.remove_after_upload),
            "the batch's choice rides on every item"
        );
        assert!(
            items.iter().all(|item| std::path::Path::new(&item.path).exists()),
            "every path is the file itself"
        );
        assert!(items.iter().all(|item| item.name.ends_with(".jpg")));
        assert!(
            items.iter().all(|item| item.key != 0),
            "each item carries the scan's content key, which the dedupe compares"
        );
        // A photograph the catalog holds but the disk lost: skipped, not queued to fail.
        std::fs::remove_file(&items[0].path).expect("removable");
        engine.refresh_changed().expect("refresh");
        let after = engine.all_photos();
        let after_ids: Vec<PhotoId> = after.iter().map(|photo| photo.id).collect();
        let items = items_for(&after_ids, &engine, false);
        assert!(items.iter().all(|item| item.path.exists()), "a missing file is not queued");
        engine.close().expect("library closes");
    }

    /// The ack's remove choice reaches the library's audited delete path, for exactly the ids
    /// the ack named; a keep-only run leaves every file alone.
    #[test]
    fn the_ack_s_remove_choice_is_carried_out_on_the_phone() {
        let (fixture, mut engine) = scanned("phone-link-remove", 2);
        let all = engine.all_photos();
        let ids: Vec<PhotoId> = all.iter().map(|photo| photo.id).collect();
        assert_eq!(ids.len(), 2);

        let kept = SendOutcome {
            sent: 2,
            kept: 2,
            ..SendOutcome::default()
        };
        let nothing = remove_from_phone(&mut engine, &kept, Mode::TagOnly);
        assert_eq!(nothing.coda, "", "keep asks for no removal");
        assert!(nothing.notice.is_none(), "and says nothing about one");
        assert_eq!(engine.all_photos().len(), 2, "keep leaves both files in the library");

        let chosen = ids[0];
        let original = engine.path_of(chosen).expect("the chosen photo has a path");
        let outcome = SendOutcome {
            sent: 1,
            removed: 1,
            to_remove: vec![chosen.0],
            ..SendOutcome::default()
        };
        let rejects = fixture.root().join("rejects");
        let removal = remove_from_phone(&mut engine, &outcome, Mode::Move(rejects));
        assert_eq!(removal.coda, "; removed 1 from this phone");
        assert_eq!(
            removal.notice.as_deref(),
            Some("Removed 1 photo(s) from this phone"),
            "the person hears the removal, not just the settings section"
        );
        assert!(!original.exists(), "the phone's copy moved out");
        assert_eq!(
            engine.photo(chosen).expect("a moved photo stays in the catalog").flag,
            Flag::Reject,
            "the library records the removal the way the desktop does"
        );
        assert_eq!(engine.all_photos().len(), 1, "the kept photo is untouched");
        engine.close().expect("library closes");
    }

    /// A server that answers `GET /health` with the ok shape, over real TCP. Returns the
    /// address to dial and the thread to join.
    fn fake_health_server() -> (std::net::SocketAddr, std::thread::JoinHandle<()>) {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the health port binds");
        let addr = listener.local_addr().expect("local addr");
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("a health client connects");
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if stream.read(&mut byte).expect("the request head") == 0 {
                    return;
                }
                head.push(byte[0]);
            }
            let answer = "{\"ok\":true}";
            let response = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{answer}", answer.len());
            stream.write_all(response.as_bytes()).expect("the answer");
        });
        (addr, handle)
    }

    /// A server that answers `POST /revoke` with `status`, over real TCP, and gives back the
    /// request head it read. The body is the shape the route answers with either way.
    fn fake_revoke_server(status: u16) -> (std::net::SocketAddr, std::thread::JoinHandle<String>) {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the revoke port binds");
        let addr = listener.local_addr().expect("local addr");
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("a revoke client connects");
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if stream.read(&mut byte).expect("the request head") == 0 {
                    return String::new();
                }
                head.push(byte[0]);
            }
            let answer = if status == 200 {
                "{\"ok\":true,\"revoked\":true}".to_string()
            } else {
                "{\"ok\":false,\"error\":\"unknown token\"}".to_string()
            };
            let response = format!("HTTP/1.1 {status} OK\r\nContent-Length: {}\r\n\r\n{answer}", answer.len());
            stream.write_all(response.as_bytes()).expect("the answer");
            String::from_utf8_lossy(&head).into_owned()
        });
        (addr, handle)
    }

    /// Poll until the revoke lands, then give back its answer.
    fn wait_revoke(link: &mut DesktopLink) -> Option<Result<(), String>> {
        for _ in 0..20_000 {
            if let Some(answer) = link.poll_revoke() {
                return Some(answer);
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        None
    }

    /// Poll until the connection test lands, then give back its sentence.
    fn wait_test(link: &mut DesktopLink) -> Option<String> {
        for _ in 0..20_000 {
            if let Some(sentence) = link.poll_test() {
                return Some(sentence);
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        None
    }

    /// The connection test answers before any code is typed, and stores nothing either way:
    /// the pairing's own answer stays the only truth about the address.
    #[test]
    fn a_connection_test_answers_before_any_code() {
        let (addr, server) = fake_health_server();
        let host = addr.ip().to_string();
        let mut link = DesktopLink::open("", 0, "", "");
        assert!(!link.surface().paired, "the test begins from an unpaired link");
        link.test(&host, addr.port(), None);
        assert!(link.checking(), "the test is in flight");
        let surface = link.surface();
        assert!(surface.checking, "the surface says the test is running");
        assert!(surface.check.is_none(), "nothing is painted before the answer");
        let sentence = wait_test(&mut link).expect("the test answers");
        server.join().expect("the fake server finishes");
        assert_eq!(sentence, format!("The desktop at {host}:{port} answered", port = addr.port()));
        assert!(link.surface().check.as_deref().is_some_and(|s| s.contains("answered")));
        assert!(!link.checking(), "the answer ends the test");
        assert!(!link.surface().paired, "the test pairs nothing");
        assert_eq!(link.config(), ("", 0, "", ""), "nothing is stored either way");
    }

    /// An address that answers nothing earns its own sentence, naming the address and the
    /// reason — the words a person reads before deciding to type a code at all.
    #[test]
    fn a_desktop_that_answers_nothing_says_so() {
        // Port 1 on loopback is refused; nothing else may be listening there.
        let mut link = DesktopLink::open("", 0, "", "");
        link.test("127.0.0.1", 1, None);
        let sentence = wait_test(&mut link).expect("the test answers");
        assert!(sentence.starts_with("No answer from 127.0.0.1:1: "), "{sentence}");
        assert!(link.surface().check.as_deref().is_some_and(|s| s.starts_with("No answer from")));
        assert_eq!(link.config(), ("", 0, "", ""), "a failed test stores nothing");
    }

    /// Revoking is the phone handing its own credential back, not the pair of address fields it
    /// typed: the request carries the paired token to `/revoke`, and the link keeps the token
    /// until the answer says the desktop forgot it (SL-J11.8's revocation UI).
    #[test]
    fn a_revoke_asks_the_desktop_with_the_paired_token() {
        let (addr, server) = fake_revoke_server(200);
        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-9", "Ian's phone");
        link.revoke();
        assert!(link.revoking(), "the revoke is in flight");
        let answer = wait_revoke(&mut link).expect("the revoke answers");
        let head = server.join().expect("the fake server finishes");
        assert_eq!(answer, Ok(()), "the desktop accepted the revocation");
        assert!(head.starts_with("POST /revoke HTTP/1.1"), "the route is the revoke's: {head}");
        assert!(
            head.contains("Authorization: Bearer tok-9"),
            "the request hands back this phone's own token: {head}"
        );
        assert!(!link.revoking(), "the answer ends the revoke");
        assert!(link.token_held(), "the link keeps its token until the host forgets the pair");
    }

    /// A refusal is the desktop's answer: the token stays where it is, because the desktop still
    /// holds it, and the sentence carries the reason the person reads.
    #[test]
    fn a_refused_revoke_keeps_the_pairing_and_names_the_reason() {
        let (addr, server) = fake_revoke_server(401);
        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-9", "Ian's phone");
        link.revoke();
        let answer = wait_revoke(&mut link).expect("the revoke answers");
        server.join().expect("the fake server finishes");
        let reason = answer.expect_err("a refusal is not a success");
        assert!(reason.contains("unknown token"), "the desktop's reason carries: {reason}");
        assert!(link.token_held(), "a refused revoke forgets nothing");
    }

    /// A pairing already in flight answers a second test with nothing: one thread talks to
    /// the server at a time, and the pairing's answer is the one that matters.
    #[test]
    fn a_test_does_not_pile_onto_a_pairing_in_flight() {
        let (addr, _server) = fake_pair_server("tok-9", "Ian's phone");
        let mut link = DesktopLink::open("", 0, "", "");
        link.pair(&addr.ip().to_string(), addr.port(), "448821", None);
        assert!(link.pairing(), "the pairing is in flight");
        link.test("127.0.0.1", 1, None);
        assert!(!link.checking(), "the test answers nothing while a pairing runs");
        // The pairing itself still lands and is taken, so the fake server's thread finishes.
        for _ in 0..20_000 {
            if link.poll_pair().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// A store opened fresh keeps an empty desktop section, and a file from a build that never
    /// heard of it opens unpaired rather than refusing.
    #[test]
    fn a_file_without_the_section_opens_unpaired() {
        let fixture = Fixture::new("phone-link-legacy");
        std::fs::write(
            crate::prefs::path(fixture.root()),
            "schema_version = 1\n\n[appearance]\ntheme = \"paper\"\n",
        )
        .expect("a writable fixture");
        let (store, report) = open_prefs(fixture.root());
        assert!(!report.has_problems(), "an older file is not damaged");
        let d = &store.get().desktop;
        let link = DesktopLink::open(&d.host, d.port, &d.token, &d.device);
        assert!(!link.surface().paired, "no token, no pairing");
    }

    /// The run's summary and the removal's coda speak the interface language, counts in the
    /// reader's own digits: these sentences are the Settings section's words, so a phone running
    /// an Arabic shell must not read this module's English.
    #[test]
    fn the_run_s_sentences_read_the_interface_language() {
        let english = i18n::from_code("en").expect("English");
        let arabic = i18n::from_code("ar").expect("Arabic");
        let outcome = SendOutcome {
            sent: 3,
            kept: 1,
            removed: 2,
            skipped: 1,
            ..SendOutcome::default()
        };
        i18n::set_current(english);
        assert_eq!(
            sentence(&outcome),
            "Sent 3 photo(s): 1 kept, 2 to remove; 1 already on the computer",
            "a skipped file is counted with the reason it did not move"
        );

        i18n::set_current(arabic);
        let translated = sentence(&outcome);
        i18n::set_current(english);
        assert!(!translated.contains("Sent"), "no English is left: {translated}");
        assert!(
            !translated.contains("already on the computer"),
            "the skip clause is Arabic: {translated}"
        );
        assert!(translated.contains('٣'), "the count is in Arabic-Indic digits: {translated}");
        assert!(translated.contains("أُرسلت"), "the summary is Arabic: {translated}");
        assert!(translated.contains("موجودة"), "the skip clause is Arabic: {translated}");
    }

    /// The removal's own words are the catalogue's too: the notice a person hears and the coda
    /// the Settings section appends are both translated, through the same audited delete path.
    #[test]
    fn the_removal_notice_reads_the_interface_language() {
        let (fixture, mut engine) = scanned("phone-link-remove-ar", 2);
        let chosen = engine.all_photos()[0].id;
        let outcome = SendOutcome {
            sent: 1,
            removed: 1,
            to_remove: vec![chosen.0],
            ..SendOutcome::default()
        };
        let english = i18n::from_code("en").expect("English");
        let arabic = i18n::from_code("ar").expect("Arabic");
        i18n::set_current(arabic);
        let removal = remove_from_phone(&mut engine, &outcome, Mode::Move(fixture.root().join("rejects")));
        i18n::set_current(english);
        let notice = removal.notice.expect("a removal is announced");
        assert!(notice.contains("أُزيلت"), "the notice is Arabic: {notice}");
        assert!(!notice.contains("Removed"), "no English is left: {notice}");
        assert!(
            removal.coda.contains('١'),
            "the coda's count is in Arabic-Indic digits: {}",
            removal.coda
        );
        engine.close().expect("library closes");
    }

    /// A server that answers one `POST /api` with `body` and keeps the request, so a test can
    /// read both what the phone asked and what it made of the answer.
    fn fake_api_server(
        body: serde_json::Value,
    ) -> (
        std::net::SocketAddr,
        std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
        std::thread::JoinHandle<()>,
    ) {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the api port binds");
        let addr = listener.local_addr().expect("local addr");
        let captured = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let shared = captured.clone();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("a client connects");
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if stream.read(&mut byte).expect("the request head") == 0 {
                    return;
                }
                head.push(byte[0]);
            }
            let length = String::from_utf8_lossy(&head)
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.trim()
                        .eq_ignore_ascii_case("Content-Length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            let mut request = vec![0u8; length];
            stream.read_exact(&mut request).expect("the request body");
            if let Ok(mut slot) = shared.lock() {
                *slot = request;
            }
            let answer = body.to_string();
            let response = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{answer}", answer.len());
            stream.write_all(response.as_bytes()).expect("the answer");
        });
        (addr, captured, handle)
    }

    /// The phone reads a page of the paired desktop's library over the wire the pairing made,
    /// and a refusal is a sentence rather than an empty page (M8's remote library).
    #[test]
    fn the_phone_reads_a_page_of_the_desktops_library() {
        let answer = serde_json::json!({
            "ok": true,
            "result": {
                "total": 412,
                "offset": 0,
                "sort": "natural",
                "photos": [
                    { "id": 1, "name": "IMG_0001.jpg", "width": 4032, "height": 3024, "size": 4_800_000, "key": 881_726_208_764_351_235_u64 },
                    { "id": 2, "name": "IMG_0002.heic" }
                ]
            }
        });
        let (addr, request, server) = fake_api_server(answer);
        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-browse", DEVICE);
        let filter = sortlens_engine::Filter {
            text: "beach".to_string(),
            min_rating: 3,
            ..sortlens_engine::Filter::default()
        };
        link.read_page(0, 2, &filter, sortlens_engine::Sort::Rating);
        let mut answer = None;
        for _ in 0..20_000 {
            if let Some(result) = link.poll_page() {
                answer = Some(result);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        answer.expect("the page answers").expect("the fake desktop serves it");
        server.join().expect("the fake server finishes");
        let page = link.page().expect("the page is held");
        assert_eq!(page.total, 412, "the whole library, so the screen can say 2 of 412");
        assert_eq!(page.photos.len(), 2);
        assert_eq!(page.photos[0].name, "IMG_0001.jpg");
        assert_eq!(page.photos[1].name, "IMG_0002.heic", "a sparse row is still a row");
        assert!(link.page_error().is_none());
        assert!(link.page_read(), "the screen may say the read happened");
        let browse = link.remote().expect("the page paints");
        assert_eq!(
            browse.rows[0].key, 881_726_208_764_351_235,
            "the row the screen paints carries the computer's content key (SL-J11.6)"
        );
        assert_eq!(browse.rows[1].key, 0, "a sparse row carries no key, and says so");

        let request = request.lock().expect("the captured request").clone();
        let request: serde_json::Value = serde_json::from_slice(&request).expect("a JSON body");
        assert_eq!(request["method"], "library.page", "the catalogue's own command, not a second API");
        assert_eq!(request["params"]["limit"], 2);
        assert_eq!(request["params"]["offset"], 0);
        assert_eq!(request["params"]["filter"]["text"], "beach", "the grid search reaches the desktop");
        assert_eq!(request["params"]["filter"]["min_rating"], 3);
        assert_eq!(request["params"]["sort"], "rating", "the grid order is the page order");
        assert!(link.page_matches(&filter, sortlens_engine::Sort::Rating));
        assert!(!link.page_matches(&sortlens_engine::Filter::default(), sortlens_engine::Sort::Natural));
        link.read_page(0, 2, &sortlens_engine::Filter::default(), sortlens_engine::Sort::Natural);
        assert!(link.page().is_none(), "a new question drops the rows of the old one");
    }

    /// A page the phone read survives the OS ending the process, and a launch whose desktop cannot
    /// be reached paints it under the refusal's sentence (the reference's offline snapshot).
    ///
    /// The reference app (`ios-app/src/hooks/useBrowse.ts`) writes each answered browse window to
    /// AsyncStorage and paints it when the Mac does not answer. This is that behaviour over this
    /// build's page: a first launch reads a page and keeps it; a second launch whose desktop refuses
    /// paints the kept rows with the refusal beside them; a kept page for another question, or
    /// another desktop, is never painted; and forgetting the pairing forgets the kept page too.
    #[test]
    fn a_page_the_phone_read_once_is_still_on_the_shelf_after_a_relaunch() {
        let answer = serde_json::json!({
            "ok": true,
            "result": {
                "total": 412,
                "offset": 0,
                "sort": "natural",
                "photos": [
                    { "id": 1, "name": "IMG_0001.jpg", "width": 4032, "height": 3024, "size": 4_800_000 },
                    { "id": 2, "name": "IMG_0002.heic" }
                ]
            }
        });
        let fixture = sortlens_testkit::Fixture::new("phone-page-cache");
        let cache = crate::page_cache::path(fixture.root());
        let filter = sortlens_engine::Filter::default();
        let sort = sortlens_engine::Sort::Natural;

        let (addr, _request, server) = fake_api_server(answer);
        let mut first = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-cache", DEVICE).with_page_cache(&cache);
        first.read_page(0, 24, &filter, sort);
        let mut landed = None;
        for _ in 0..20_000 {
            if let Some(result) = first.poll_page() {
                landed = Some(result);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        landed.expect("the first read answers").expect("the fake desktop serves it");
        server.join().expect("the fake server finishes");
        let kept = crate::page_cache::load(&cache).expect("the answered page is kept for the next launch");
        assert_eq!(kept.page.total, 412);
        assert_eq!(kept.page.photos.len(), 2);
        assert!(kept.saved > 0, "the kept page carries when it landed");
        drop(first);

        // The next launch of the same phone against the same desktop, which has now stopped
        // answering: the fake server held the only listener and has finished.
        let mut second = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-cache", DEVICE).with_page_cache(&cache);
        second.read_page(0, 24, &filter, sort);
        let mut refused = None;
        for _ in 0..20_000 {
            if let Some(result) = second.poll_page() {
                refused = Some(result);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(refused.expect("the read answers").is_err(), "a closed port is a refusal");
        assert!(second.page_error().is_some(), "the refusal is still said out loud");
        let painted = second.page().expect("the kept page is painted rather than an empty desktop");
        assert_eq!(painted.total, 412);
        assert_eq!(painted.photos[1].name, "IMG_0002.heic");
        assert!(second.page_matches(&filter, sort), "the held rows answer this question");

        // A question the kept page does not answer paints nothing: a kept page is not a wildcard.
        let mut other = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-cache", DEVICE).with_page_cache(&cache);
        let narrowed = sortlens_engine::Filter {
            text: "beach".to_string(),
            ..sortlens_engine::Filter::default()
        };
        other.read_page(0, 24, &narrowed, sort);
        for _ in 0..20_000 {
            if other.poll_page().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(other.page().is_none(), "a kept page answers one question, not every question");

        // Another desktop's address is another library's rows, even with the same port.
        let mut stranger = DesktopLink::open("localhost", addr.port(), "tok-cache", DEVICE).with_page_cache(&cache);
        stranger.read_page(0, 24, &filter, sort);
        for _ in 0..20_000 {
            if stranger.poll_page().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(stranger.page().is_none(), "a kept page is never painted over another address");

        // Forgetting the pairing forgets what it read, as `clear_shelf` already does in memory.
        second.forget();
        assert!(crate::page_cache::load(&cache).is_none(), "the kept page goes with the token");

        // The whole cache is optional: a phone whose cache folder cannot be written still reads.
        let mut without = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-cache", DEVICE);
        without.read_page(0, 24, &filter, sort);
        for _ in 0..20_000 {
            if without.poll_page().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(without.page().is_none(), "a link with no cache invents no rows");
    }

    /// A desktop that refuses the page leaves the phone a reason and no rows: a failed browse
    /// must not paint as an empty library.
    #[test]
    fn a_refused_page_is_a_sentence_not_an_empty_library() {
        let (addr, _request, server) = fake_api_server(serde_json::json!({
            "ok": false,
            "error": "the token lacks the read scope"
        }));
        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-weak", DEVICE);
        link.read_page(0, 12, &sortlens_engine::Filter::default(), sortlens_engine::Sort::Natural);
        let mut answer = None;
        for _ in 0..20_000 {
            if let Some(result) = link.poll_page() {
                answer = Some(result);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let error = answer.expect("the read answers").expect_err("a refusal is not a page");
        server.join().expect("the fake server finishes");
        assert!(error.contains("read scope"), "the desktop's own reason travels: {error}");
        assert!(link.page().is_none(), "no rows are invented");
        assert_eq!(link.page_error(), Some(error.as_str()));
        assert!(!link.reading_page(), "the read is over");
    }

    /// The source chip's connection state (SL-J11.3): a stored pairing is not an answer, the
    /// surface says reachable only after the desktop answered a page, and away after a read
    /// nothing answered. A health test aimed at another address does not speak for the pairing,
    /// and forgetting the computer is the unpaired state the chip's words follow.
    #[test]
    fn the_surface_says_reachable_only_after_the_computer_answered() {
        let answer = serde_json::json!({
            "ok": true,
            "result": { "total": 1, "offset": 0, "sort": "natural", "photos": [] }
        });
        let (addr, _request, server) = fake_api_server(answer);
        let filter = sortlens_engine::Filter::default();
        let sort = sortlens_engine::Sort::Natural;

        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-state", DEVICE);
        assert_eq!(link.surface().link, LinkState::Paired, "a stored token is not an answer");
        link.read_page(0, 2, &filter, sort);
        let mut landed = None;
        for _ in 0..20_000 {
            if let Some(result) = link.poll_page() {
                landed = Some(result);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(landed.expect("the read answers").is_ok(), "the fake desktop serves the page");
        server.join().expect("the fake server finishes");
        assert_eq!(link.surface().link, LinkState::Reachable, "an answered page is a verified answer");

        // The same address with the listener gone: the pairing is unchanged, the answer is away.
        let mut away = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-state", DEVICE);
        away.read_page(0, 2, &filter, sort);
        let mut refused = None;
        for _ in 0..20_000 {
            if let Some(result) = away.poll_page() {
                refused = Some(result);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(refused.expect("the read answers").is_err(), "a closed port is a refusal");
        assert_eq!(away.surface().link, LinkState::Away, "a read nothing answered is away");

        // A test of another address is no answer about the paired one.
        let mut stranger = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-state", DEVICE);
        stranger.test("127.0.0.1", 1, None);
        let mut answered = None;
        for _ in 0..20_000 {
            if let Some(sentence) = stranger.poll_test() {
                answered = Some(sentence);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(answered.expect("the test answers").contains("No answer"), "the closed port says so");
        assert_eq!(
            stranger.surface().link,
            LinkState::Paired,
            "another address says nothing about the paired one"
        );

        away.forget();
        assert_eq!(
            away.surface().link,
            LinkState::Unpaired,
            "forgetting the computer leaves nothing to name"
        );
    }

    /// Thumbnails ride the paired wire one at a time and the link's cache is bounded: a browse
    /// through a large desktop library drops the oldest picture rather than growing without end.
    #[test]
    fn the_phones_desktop_thumbnails_are_bounded() {
        use std::io::{Read as _, Write as _};
        let wanted = REMOTE_THUMB_CACHE + 2;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the thumb port binds");
        let addr = listener.local_addr().expect("local addr");
        let server = std::thread::spawn(move || {
            for _ in 0..wanted {
                let (mut stream, _) = listener.accept().expect("a thumb client connects");
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).expect("the request head") == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head);
                let path = head.split_whitespace().nth(1).unwrap_or("/").to_owned();
                let id = path.split('/').nth(2).and_then(|id| id.parse::<u64>().ok()).unwrap_or(0);
                let body = tiny_webp(id as u8);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/webp\r\nContent-Length: {}\r\n\r\n",
                    body.len()
                );
                stream.write_all(head.as_bytes()).expect("the answer head");
                stream.write_all(&body).expect("the answer body");
            }
        });
        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-thumbs", DEVICE);
        for round in 0..wanted {
            let id = PhotoId(round as u64);
            link.want_thumbnail(id);
            let mut got = None;
            for _ in 0..20_000 {
                if let Some((answered, thumb)) = link.poll_thumbnail() {
                    assert_eq!(answered, id, "the answer is the row that asked");
                    got = Some(thumb);
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            let thumb = got.expect("the worker decoded the thumbnail");
            assert!(thumb.is_consistent());
            assert_eq!((thumb.width, thumb.height), (4, 4));
        }
        server.join().expect("the fake desktop finishes");
        assert_eq!(link.thumbs_held(), REMOTE_THUMB_CACHE, "the cache drops the oldest");
        assert!(link.thumbnail(PhotoId(0)).is_none(), "the first picture went first");
        assert!(link.thumbnail(PhotoId(wanted as u64 - 1)).is_some(), "the newest is still here");
        // Asking again for a held picture starts no worker: the answer is already on the phone.
        assert!(!link.want_thumbnail(PhotoId(wanted as u64 - 1)));
        assert!(link.poll_thumbnail().is_none(), "a held row asks the desktop for nothing");
        assert_eq!(link.thumbnail_stats().cache_hits, 1, "the held hit is counted");
    }

    /// The phone reads a desktop photograph at the viewer's edge, not the grid's: one read on
    /// the paired wire, the edge the desktop's detail tier serves, a refusal kept as a sentence,
    /// and an answer for a row the viewer has left dropped rather than carried to the next one.
    #[test]
    fn the_phone_reads_a_desktop_photo_at_the_viewers_edge() {
        use std::io::{Read as _, Write as _};
        use std::sync::atomic::{AtomicBool, Ordering};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the preview port binds");
        let addr = listener.local_addr().expect("local addr");
        let seen = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let captured = seen.clone();
        let refused = Arc::new(AtomicBool::new(false));
        let refuse = refused.clone();
        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().expect("a preview client connects");
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).expect("the request head") == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head);
                let path = head.split_whitespace().nth(1).unwrap_or("/").to_owned();
                let authorised = head
                    .lines()
                    .any(|line| line.eq_ignore_ascii_case("authorization: bearer tok-preview"));
                if let Ok(mut slot) = captured.lock() {
                    slot.push(format!("{} {}", path, if authorised { "authorised" } else { "unauthenticated" }));
                }
                // The first read answers with PNG bytes; the second is the desktop's refusal,
                // so both the picture and the sentence it leaves behind are exercised.
                if refuse.swap(true, Ordering::SeqCst) {
                    let body = "no such photo";
                    let head = format!("HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\n\r\n", body.len());
                    stream.write_all(head.as_bytes()).expect("the refusal head");
                    stream.write_all(body.as_bytes()).expect("the refusal body");
                } else {
                    let body = b"\x89PNG\r\n\x1a\npreview".to_vec();
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\n\r\n",
                        body.len()
                    );
                    stream.write_all(head.as_bytes()).expect("the answer head");
                    stream.write_all(&body).expect("the answer body");
                }
            }
        });
        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-preview", DEVICE);
        link.read_preview(PhotoId(9));
        let mut landed = None;
        for _ in 0..20_000 {
            if let Some(answer) = link.poll_preview() {
                landed = Some(answer);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let (id, bytes) = landed.expect("the preview answers").expect("the desktop serves it");
        assert_eq!(id, PhotoId(9), "the answer is the row that asked");
        assert_eq!(bytes, b"\x89PNG\r\n\x1a\npreview".to_vec(), "the bytes travel untouched");
        assert!(!link.reading_preview(), "the read is over");

        link.read_preview(PhotoId(10));
        let mut refused = None;
        for _ in 0..20_000 {
            if let Some(answer) = link.poll_preview() {
                refused = Some(answer);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let (id, error) = refused
            .expect("the refusal answers")
            .expect_err("a desktop that cannot serve the picture says so");
        assert_eq!(id, PhotoId(10), "the refusal names its row");
        assert!(!error.is_empty(), "the sentence is the viewer's to paint");
        server.join().expect("the fake desktop finishes");
        let seen = seen.lock().expect("the requests").clone();
        assert_eq!(
            seen,
            vec![
                format!("/thumb/9/{} authorised", PREVIEW_EDGE),
                format!("/thumb/10/{} authorised", PREVIEW_EDGE),
            ],
            "each read asks the wire's own thumbnail route at the viewer's edge, under the paired token"
        );
        assert_eq!(
            PREVIEW_EDGE,
            sortlens_thumbs::DETAIL,
            "the desktop's detail tier is the largest edge it serves"
        );
    }

    /// M9's first rung on the wire: the phone's remote viewer writes a rating and a flag through
    /// the paired token's `annotate` scope, the desktop's changed count is what proves the write
    /// landed, and a count of zero is refused instead of painted as a success. A stored answer also
    /// moves the held page's row, so the shelf shows the photograph the desktop now holds.
    #[test]
    fn a_remote_rating_and_flag_are_writes_the_desktop_confirms() {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the annotate port binds");
        let addr = listener.local_addr().expect("local addr");
        let seen = Arc::new(std::sync::Mutex::new(Vec::<(String, serde_json::Value)>::new()));
        let captured = seen.clone();
        let server = std::thread::spawn(move || {
            for changed in [1u64, 1, 0] {
                let (mut stream, _) = listener.accept().expect("an annotation client connects");
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).expect("the request head") == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).to_string();
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: "))
                    .and_then(|value| value.parse::<usize>().ok())
                    .unwrap_or(0);
                let mut body = vec![0u8; length];
                stream.read_exact(&mut body).expect("the request body");
                let call: serde_json::Value = serde_json::from_slice(&body).expect("a JSON call");
                let authorised = head
                    .lines()
                    .any(|line| line.eq_ignore_ascii_case("authorization: bearer tok-annotate"));
                if let Ok(mut slot) = captured.lock() {
                    slot.push((call["method"].as_str().unwrap_or_default().to_string(), call["params"].clone()));
                }
                let answer = format!("{{\"ok\":true,\"result\":{{\"changed\":{changed}}}}}");
                let status = if authorised { "200 OK" } else { "401 Unauthorized" };
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n", answer.len());
                stream.write_all(head.as_bytes()).expect("the answer head");
                stream.write_all(answer.as_bytes()).expect("the answer body");
            }
        });
        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-annotate", DEVICE);
        link.page = Some(RemotePage {
            photos: vec![RemotePhoto {
                id: PhotoId(4),
                name: "DSC_0004.jpg".to_string(),
                width: 6000,
                height: 4000,
                size: 12_000_000,
                key: 0x5eed_0000_0000_0004,
                rating: 2,
                flag: "none".to_string(),
                label: Some(sortlens_core::ColorLabel::Red),
                tags: vec!["dunes".to_string()],
            }],
            total: 1,
            offset: 0,
            rev: 0,
        });

        link.write_rating(PhotoId(4), 5);
        assert!(link.writing_annotation(), "the viewer keeps its saving sentence up");
        let (id, wrote, answer) = poll(&mut link);
        assert_eq!(id, PhotoId(4));
        assert_eq!(wrote, AnnotationWrite::Rated(5));
        assert_eq!(answer, AnnotationOutcome::Stored, "the desktop confirmed the write");
        assert_eq!(link.page.as_ref().expect("the page").photos[0].rating, 5, "the shelf's row moved");

        link.write_flag(PhotoId(4), sortlens_core::Flag::Reject);
        let (id, wrote, answer) = poll(&mut link);
        assert_eq!(id, PhotoId(4));
        assert_eq!(wrote, AnnotationWrite::Flagged(sortlens_core::Flag::Reject));
        assert_eq!(answer, AnnotationOutcome::Stored);
        assert_eq!(link.page.as_ref().expect("the page").photos[0].flag, "reject");

        // A count of zero is the desktop saying it changed nothing: the row stays as it was.
        link.write_rating(PhotoId(4), 0);
        let (_, wrote, answer) = poll(&mut link);
        assert_eq!(wrote, AnnotationWrite::Rated(0));
        let AnnotationOutcome::Refused(reason) = answer else {
            panic!("a zero count is not a stored rating: {answer:?}");
        };
        assert!(reason.contains("did not change"), "the shell paints the reason: {reason}");
        assert_eq!(
            link.page.as_ref().expect("the page").photos[0].rating,
            5,
            "the failed write changed nothing"
        );
        assert!(!link.writing_annotation(), "the worker is done");
        server.join().expect("the fake desktop finishes");

        let seen = seen.lock().expect("the calls").clone();
        assert_eq!(
            seen.iter().map(|(method, _)| method.as_str()).collect::<Vec<_>>(),
            vec!["photo.rate", "photo.flag", "photo.rate"],
            "each control is the registry's own command, under the paired token"
        );
        assert_eq!(seen[0].1["ids"], serde_json::json!([4]));
        assert_eq!(seen[0].1["stars"], 5);
        assert_eq!(seen[1].1["flag"], "reject");
        assert_eq!(seen[2].1["stars"], 0, "the favorite toggle clears with a real zero");
    }

    /// A collection edit is the wire's own `collection.addTo` (SL-J11.5): the shell sends the rows
    /// the person selected from the computer's mirror, so the computer learns the membership rather
    /// than the copy, and the answer's changed count is the proof it landed. An unpaired link has no
    /// wire to ask and says so.
    #[test]
    fn a_remote_collection_add_is_a_write_the_desktop_confirms() {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the collection port binds");
        let addr = listener.local_addr().expect("local addr");
        let seen = Arc::new(std::sync::Mutex::new(Vec::<(String, serde_json::Value)>::new()));
        let captured = seen.clone();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("a collection client connects");
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if stream.read(&mut byte).expect("the request head") == 0 {
                    return;
                }
                head.push(byte[0]);
            }
            let head = String::from_utf8_lossy(&head).to_string();
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("Content-Length: "))
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(0);
            let mut body = vec![0u8; length];
            stream.read_exact(&mut body).expect("the request body");
            let call: serde_json::Value = serde_json::from_slice(&body).expect("a JSON call");
            if let Ok(mut slot) = captured.lock() {
                slot.push((call["method"].as_str().unwrap_or_default().to_string(), call["params"].clone()));
            }
            let answer = "{\"ok\":true,\"result\":{\"changed\":2}}";
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", answer.len());
            stream.write_all(head.as_bytes()).expect("the answer head");
            stream.write_all(answer.as_bytes()).expect("the answer body");
        });

        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-annotate", DEVICE);
        assert_eq!(
            link.add_to_collection(&[PhotoId(4), PhotoId(7)], sortlens_core::CollectionId(3)),
            AnnotationOutcome::Started
        );
        assert!(
            link.writing_collection(),
            "the host keeps its repaint coming while the write is out"
        );
        let (ids, collection, outcome) = poll_collection(&mut link);
        assert_eq!(ids, vec![PhotoId(4), PhotoId(7)]);
        assert_eq!(collection, sortlens_core::CollectionId(3));
        assert_eq!(outcome, AnnotationOutcome::Stored, "the desktop confirmed the membership");
        assert!(!link.writing_collection(), "the worker is done");
        server.join().expect("the fake desktop finishes");

        let seen = seen.lock().expect("the calls").clone();
        assert_eq!(seen.len(), 1, "one write for the whole selection: {seen:?}");
        assert_eq!(seen[0].0, "collection.addTo", "the registry's own command");
        assert_eq!(seen[0].1["ids"], serde_json::json!([4, 7]), "every row the person selected");
        assert_eq!(seen[0].1["id"], 3, "the collection by its id");

        // An unpaired link has no wire to ask.
        let mut unpaired = DesktopLink::open("127.0.0.1", 9, "", DEVICE);
        let refused = unpaired.add_to_collection(&[PhotoId(4)], sortlens_core::CollectionId(3));
        let AnnotationOutcome::Refused(reason) = refused else {
            panic!("an unpaired link refuses: {refused:?}");
        };
        assert!(reason.contains("Pair"), "the sentence names the door: {reason}");
    }

    /// A staged cull on the computer's library is the wire's `photo.delete` under the delete
    /// scope (SL-J11.5): the page's own rejects travel as ids, the computer moves those rows and
    /// answers with the counts the phone says, and a link without a pairing has no wire to ask.
    #[test]
    fn a_staged_cull_goes_out_as_photo_delete_with_the_pages_ids() {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the cull port binds");
        let addr = listener.local_addr().expect("local addr");
        let seen = Arc::new(std::sync::Mutex::new(Vec::<(String, serde_json::Value)>::new()));
        let captured = seen.clone();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("a cull client connects");
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if stream.read(&mut byte).expect("the request head") == 0 {
                    return;
                }
                head.push(byte[0]);
            }
            let head = String::from_utf8_lossy(&head).to_string();
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("Content-Length: "))
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(0);
            let mut body = vec![0u8; length];
            stream.read_exact(&mut body).expect("the request body");
            let call: serde_json::Value = serde_json::from_slice(&body).expect("a JSON call");
            if let Ok(mut slot) = captured.lock() {
                slot.push((call["method"].as_str().unwrap_or_default().to_string(), call["params"].clone()));
            }
            let answer = "{\"ok\":true,\"result\":{\"applied\":2,\"failed\":0}}";
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", answer.len());
            stream.write_all(head.as_bytes()).expect("the answer head");
            stream.write_all(answer.as_bytes()).expect("the answer body");
        });

        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-delete", DEVICE);
        assert_eq!(link.stage_cull(&[4, 7], "trash"), AnnotationOutcome::Started);
        assert!(link.staging_cull(), "the host keeps its repaint coming while the batch is out");
        let answer = {
            let mut found = None;
            for _ in 0..20_000 {
                if let Some(answer) = link.poll_staged_cull() {
                    found = Some(answer);
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            found.expect("the cull worker answered")
        };
        assert_eq!(answer.applied, 2, "the computer's own count");
        assert_eq!(answer.failed, 0);
        assert!(answer.refusal.is_none(), "the delete scope carried the batch");
        assert!(!link.staging_cull(), "the worker is done");
        server.join().expect("the fake desktop finishes");

        let seen = seen.lock().expect("the calls").clone();
        assert_eq!(seen.len(), 1, "one delete for the whole batch: {seen:?}");
        assert_eq!(seen[0].0, "photo.delete", "the registry's own command");
        assert_eq!(seen[0].1["ids"], serde_json::json!([4, 7]), "the rows this page staged");
        assert_eq!(seen[0].1["mode"], "trash", "the mode the person confirmed");

        // An unpaired link has no wire to ask.
        let mut unpaired = DesktopLink::open("127.0.0.1", 9, "", DEVICE);
        let refused = unpaired.stage_cull(&[4], "trash");
        assert!(
            matches!(refused, AnnotationOutcome::Refused(_)),
            "an unpaired link refuses: {refused:?}"
        );
    }

    /// The computer's answer to a delete names the batch it filed (SL-J11.5), so a device holding
    /// the delete scope can offer the way back with the computer's own `library.restoreBatch`
    /// instead of guessing which row of its bin is this phone's batch.
    #[test]
    fn the_batch_a_cull_filed_comes_back_with_the_way_to_undo_it() {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the restore port binds");
        let addr = listener.local_addr().expect("local addr");
        let seen = Arc::new(std::sync::Mutex::new(Vec::<(String, serde_json::Value)>::new()));
        let captured = seen.clone();
        let server = std::thread::spawn(move || {
            for answer in [
                "{\"ok\":true,\"result\":{\"applied\":2,\"failed\":0,\"batch\":9}}",
                "{\"ok\":true,\"result\":{\"restored\":2}}",
            ] {
                let (mut stream, _) = listener.accept().expect("a cull client connects");
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).expect("the request head") == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).to_string();
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: "))
                    .and_then(|value| value.parse::<usize>().ok())
                    .unwrap_or(0);
                let mut body = vec![0u8; length];
                stream.read_exact(&mut body).expect("the request body");
                let call: serde_json::Value = serde_json::from_slice(&body).expect("a JSON call");
                if let Ok(mut slot) = captured.lock() {
                    slot.push((call["method"].as_str().unwrap_or_default().to_string(), call["params"].clone()));
                }
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", answer.len());
                stream.write_all(head.as_bytes()).expect("the answer head");
                stream.write_all(answer.as_bytes()).expect("the answer body");
            }
        });

        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-delete", DEVICE);
        assert_eq!(link.stage_cull(&[4, 7], "tag"), AnnotationOutcome::Started);
        let answer = {
            let mut found = None;
            for _ in 0..20_000 {
                if let Some(answer) = link.poll_staged_cull() {
                    found = Some(answer);
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            found.expect("the cull worker answered")
        };
        assert_eq!(answer.applied, 2);
        assert_eq!(answer.batch, Some(9), "the computer filed batch 9 for this page");

        assert_eq!(link.restore_cull(9), AnnotationOutcome::Started);
        assert!(link.restoring_cull(), "the host keeps repainting while the way back is out");
        let restored = {
            let mut found = None;
            for _ in 0..20_000 {
                if let Some(answer) = link.poll_restored_cull() {
                    found = Some(answer);
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            found.expect("the restore worker answered")
        };
        assert_eq!(restored.batch, 9);
        assert_eq!(restored.restored, 2, "the computer's own count");
        assert!(restored.refusal.is_none());
        assert!(!link.restoring_cull(), "the worker is done");
        server.join().expect("the fake desktop finishes");

        let seen = seen.lock().expect("the calls").clone();
        assert_eq!(seen.len(), 2, "the delete and its way back: {seen:?}");
        assert_eq!(seen[0].0, "photo.delete", "the delete this page asked for");
        assert_eq!(seen[1].0, "library.restoreBatch", "the computer's own undo");
        assert_eq!(seen[1].1["id"], 9, "exactly the batch the computer filed");

        // An unpaired link has no wire to ask.
        let mut unpaired = DesktopLink::open("127.0.0.1", 9, "", DEVICE);
        assert!(
            matches!(unpaired.restore_cull(9), AnnotationOutcome::Refused(_)),
            "an unpaired link refuses the way back too"
        );
    }

    /// A keyword rename and a keyword delete made on the computer's library are the wire's
    /// `tag.rename` and `tag.delete` under the annotate scope (SL-J11.5): the mirror is a copy,
    /// so the vocabulary write goes to the computer that holds the words, and the answer is the
    /// computer's own. A link with no pairing has no wire to ask.
    #[test]
    fn a_keyword_rename_and_delete_go_out_as_tag_writes() {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the tag port binds");
        let addr = listener.local_addr().expect("local addr");
        let seen = Arc::new(std::sync::Mutex::new(Vec::<(String, serde_json::Value)>::new()));
        let captured = seen.clone();
        let server = std::thread::spawn(move || {
            for answer in [
                "{\"ok\":true,\"result\":{\"changed\":2}}",
                "{\"ok\":true,\"result\":{\"removed\":2}}",
            ] {
                let (mut stream, _) = listener.accept().expect("a tag client connects");
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).expect("the request head") == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).to_string();
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: "))
                    .and_then(|value| value.parse::<usize>().ok())
                    .unwrap_or(0);
                let mut body = vec![0u8; length];
                stream.read_exact(&mut body).expect("the request body");
                let call: serde_json::Value = serde_json::from_slice(&body).expect("a JSON call");
                if let Ok(mut slot) = captured.lock() {
                    slot.push((call["method"].as_str().unwrap_or_default().to_string(), call["params"].clone()));
                }
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", answer.len());
                stream.write_all(head.as_bytes()).expect("the answer head");
                stream.write_all(answer.as_bytes()).expect("the answer body");
            }
        });

        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-tag", DEVICE);
        assert_eq!(link.rename_tag("beach".to_owned(), "shore".to_owned()), AnnotationOutcome::Started);
        assert_eq!(link.delete_tag("beach".to_owned()), AnnotationOutcome::Started);
        assert!(link.writing_tags(), "the host keeps its repaint coming while the writes are out");
        let mut landed = Vec::new();
        for _ in 0..20_000 {
            while let Some(answer) = link.poll_tag_write() {
                landed.push(answer);
            }
            if landed.len() == 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(landed.len(), 2, "both vocabulary writes answered: {landed:?}");
        assert!(!link.writing_tags(), "the workers are done");
        for (write, outcome) in &landed {
            assert_eq!(outcome, &AnnotationOutcome::Stored, "the desktop confirmed {write:?}");
        }
        assert!(
            landed.contains(&(
                TagWrite::Renamed {
                    from: "beach".to_owned(),
                    to: "shore".to_owned()
                },
                AnnotationOutcome::Stored
            )),
            "the rename came back as the write it sent"
        );
        assert!(
            landed.contains(&(TagWrite::Deleted("beach".to_owned()), AnnotationOutcome::Stored)),
            "the delete came back as the write it sent"
        );
        server.join().expect("the fake desktop finishes");

        let seen = seen.lock().expect("the calls").clone();
        assert_eq!(seen.len(), 2, "one write each: {seen:?}");
        let renamed = seen
            .iter()
            .find(|(method, _)| method == "tag.rename")
            .expect("the rename's own command");
        assert_eq!(renamed.1["from"], "beach");
        assert_eq!(renamed.1["to"], "shore", "both words travel");
        let deleted = seen
            .iter()
            .find(|(method, _)| method == "tag.delete")
            .expect("the delete's own command");
        assert_eq!(deleted.1["tag"], "beach", "the word to remove travels");

        // An unpaired link has no wire to ask.
        let mut unpaired = DesktopLink::open("127.0.0.1", 9, "", DEVICE);
        let refused = unpaired.rename_tag("beach".to_owned(), "shore".to_owned());
        let AnnotationOutcome::Refused(reason) = refused else {
            panic!("an unpaired link refuses: {refused:?}");
        };
        assert!(reason.contains("Pair"), "the sentence names the door: {reason}");
    }

    /// M9's label and keyword rung on the wire: the phone's remote viewer writes `photo.label`
    /// and `photo.keyword` through the paired token's `annotate` scope, a stored answer moves the
    /// held page's row, and the same one-write-in-flight rule covers them.
    #[test]
    fn a_remote_label_and_keyword_are_writes_the_desktop_confirms() {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the annotate port binds");
        let addr = listener.local_addr().expect("local addr");
        let seen = Arc::new(std::sync::Mutex::new(Vec::<(String, serde_json::Value)>::new()));
        let captured = seen.clone();
        let server = std::thread::spawn(move || {
            for _ in 0..3 {
                let (mut stream, _) = listener.accept().expect("an annotation client connects");
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).expect("the request head") == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).to_string();
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: "))
                    .and_then(|value| value.parse::<usize>().ok())
                    .unwrap_or(0);
                let mut body = vec![0u8; length];
                stream.read_exact(&mut body).expect("the request body");
                let call: serde_json::Value = serde_json::from_slice(&body).expect("a JSON call");
                if let Ok(mut slot) = captured.lock() {
                    slot.push((call["method"].as_str().unwrap_or_default().to_string(), call["params"].clone()));
                }
                let answer = "{\"ok\":true,\"result\":{\"changed\":1}}";
                let status = "200 OK";
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n", answer.len());
                stream.write_all(head.as_bytes()).expect("the answer head");
                stream.write_all(answer.as_bytes()).expect("the answer body");
            }
        });
        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-annotate", DEVICE);
        link.page = Some(RemotePage {
            photos: vec![RemotePhoto {
                id: PhotoId(4),
                name: "DSC_0004.jpg".to_string(),
                width: 6000,
                height: 4000,
                size: 12_000_000,
                key: 0x5eed_0000_0000_0004,
                rating: 2,
                flag: "none".to_string(),
                label: Some(sortlens_core::ColorLabel::Red),
                tags: vec!["dunes".to_string()],
            }],
            total: 1,
            offset: 0,
            rev: 0,
        });

        link.write_label(PhotoId(4), Some(sortlens_core::ColorLabel::Green));
        let (id, wrote, answer) = poll(&mut link);
        assert_eq!(id, PhotoId(4));
        assert_eq!(wrote, AnnotationWrite::Labelled(Some(sortlens_core::ColorLabel::Green)));
        assert_eq!(answer, AnnotationOutcome::Stored, "the desktop confirmed the label");
        assert_eq!(
            link.page.as_ref().expect("the page").photos[0].label,
            Some(sortlens_core::ColorLabel::Green),
            "the shelf's row moved"
        );

        link.write_keyword(PhotoId(4), "shoreline".to_string(), true);
        let (_, wrote, answer) = poll(&mut link);
        assert_eq!(wrote, AnnotationWrite::Keyword("shoreline".to_string(), true));
        assert_eq!(answer, AnnotationOutcome::Stored);
        assert_eq!(
            link.page.as_ref().expect("the page").photos[0].tags,
            vec!["dunes".to_string(), "shoreline".to_string()],
            "the added word is on the row"
        );

        link.write_keyword(PhotoId(4), "dunes".to_string(), false);
        let (_, wrote, answer) = poll(&mut link);
        assert_eq!(wrote, AnnotationWrite::Keyword("dunes".to_string(), false));
        assert_eq!(answer, AnnotationOutcome::Stored);
        assert_eq!(
            link.page.as_ref().expect("the page").photos[0].tags,
            vec!["shoreline".to_string()],
            "the removed word left the row"
        );
        server.join().expect("the fake desktop finishes");

        let seen = seen.lock().expect("the calls").clone();
        assert_eq!(
            seen.iter().map(|(method, _)| method.as_str()).collect::<Vec<_>>(),
            vec!["photo.label", "photo.keyword", "photo.keyword"],
            "each control is the registry's own command, under the paired token"
        );
        assert_eq!(seen[0].1["ids"], serde_json::json!([4]));
        assert_eq!(seen[0].1["label"], "green");
        assert_eq!(seen[1].1["tag"], "shoreline");
        assert_eq!(seen[1].1["add"], true);
        assert_eq!(seen[2].1["tag"], "dunes");
        assert_eq!(seen[2].1["add"], false);
    }

    /// M9's pending writes: a change the phone cannot hand to the desktop is kept, survives the
    /// process ending, and goes when the desktop next answers — in the order it was made, and
    /// without the row pretending the desktop stored it.
    ///
    /// The reference iOS app keeps no annotation queue (its only pending list is deleted photos),
    /// so this is the plan's own M9 requirement rather than a port: a phone in a tunnel must not
    /// lose a tap, and must not show a change the desktop never took.
    #[test]
    fn a_change_the_desktop_cannot_take_is_held_and_goes_when_it_answers() {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the annotate port binds");
        let addr = listener.local_addr().expect("local addr");
        let seen = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let captured = seen.clone();
        let server = std::thread::spawn(move || {
            for attempt in 0..3 {
                let (mut stream, _) = listener.accept().expect("a client connects");
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).expect("the request head") == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).to_string();
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: "))
                    .and_then(|value| value.parse::<usize>().ok())
                    .unwrap_or(0);
                let mut body = vec![0u8; length];
                stream.read_exact(&mut body).expect("the request body");
                let call: serde_json::Value = serde_json::from_slice(&body).expect("a JSON call");
                if let Ok(mut slot) = captured.lock() {
                    slot.push(call["method"].as_str().unwrap_or_default().to_string());
                }
                // The first write meets a desktop that has gone away: the connection closes with
                // no answer at all, which is the transport failing rather than the desktop
                // refusing. The retry is answered with the one changed row it names.
                if attempt == 0 {
                    drop(stream);
                    continue;
                }
                let answer = if attempt == 1 {
                    r#"{"ok":true,"result":{"total":1,"offset":0,"sort":"natural","photos":[{"id":4,"name":"DSC_0004.jpg","width":6000,"height":4000,"size":12000000,"rating":2,"flag":"none","tags":["dunes"]}]}}"#
                } else {
                    r#"{"ok":true,"result":{"changed":1}}"#
                };
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", answer.len());
                stream.write_all(head.as_bytes()).expect("the answer head");
                stream.write_all(answer.as_bytes()).expect("the answer body");
            }
        });

        let fixture = sortlens_testkit::Fixture::new("phone-held-edits");
        let cache = crate::page_cache::path(fixture.root());
        let edits_path = cache.with_file_name(pending::NAME);
        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-annotate", DEVICE).with_page_cache(&cache);
        assert!(link.held_edits() == 0, "a fresh phone holds nothing");
        assert_eq!(
            link.write_rating(PhotoId(4), 5),
            AnnotationOutcome::Started,
            "the desktop looks reachable until the write tries it"
        );
        let (id, wrote, outcome) = poll(&mut link);
        assert_eq!((id, wrote), (PhotoId(4), AnnotationWrite::Rated(5)));
        assert_eq!(outcome, AnnotationOutcome::Held, "an unreachable desktop holds the change");
        assert_eq!(link.held_edits(), 1, "and the phone says it is holding one");
        assert!(link.page().is_none(), "nothing was painted: no row exists yet to move");

        let kept = pending::load(&edits_path).expect("the held change is written where a launch finds it");
        assert_eq!(kept.host, addr.ip().to_string());
        assert_eq!(kept.port, addr.port());
        assert_eq!(kept.edits.len(), 1);
        assert_eq!(kept.edits[0].id, PhotoId(4));
        assert!(
            matches!(kept.edits[0].kind, AnnotationWrite::Rated(5)),
            "the fact survives, not just its row"
        );

        // The OS ended the process; the phone comes back while the desktop is still away, reads
        // its shelf again, and this time the desktop answers the page — which is the phone's cue
        // to send what it held.
        drop(link);
        let mut again = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-annotate", DEVICE).with_page_cache(&cache);
        assert_eq!(again.held_edits(), 1, "the gained change is still held after the relaunch");
        again.read_page(0, 24, &sortlens_engine::Filter::default(), sortlens_engine::Sort::Natural);
        let mut landed = None;
        for _ in 0..20_000 {
            if let Some(answer) = again.poll_page() {
                landed = Some(answer);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        landed.expect("the page answers").expect("the desktop answers the shelf");
        assert_eq!(
            again.page().expect("the page").photos[0].rating,
            2,
            "the held change is not painted as stored: the row keeps the desktop's own state"
        );
        let (id, wrote, outcome) = poll(&mut again);
        assert_eq!((id, wrote), (PhotoId(4), AnnotationWrite::Rated(5)));
        assert_eq!(outcome, AnnotationOutcome::Stored, "the retry is the same fact, now taken");
        assert_eq!(
            again.page().expect("the page").photos[0].rating,
            5,
            "and only now does the row move"
        );
        assert_eq!(again.held_edits(), 0, "the queue is spent");
        assert_eq!(
            pending::load(&edits_path).map(|snapshot| snapshot.edits.len()),
            Some(0),
            "and the file says so, so a third launch holds nothing"
        );
        server.join().expect("the fake desktop finishes");

        let methods = seen.lock().expect("the calls").clone();
        assert_eq!(
            methods,
            vec!["photo.rate", "library.page", "photo.rate"],
            "the shelf's answer is the desktop being back, and the retry is the held fact rather than a new tap"
        );
        let _ = std::fs::remove_dir_all(fixture.root());
    }

    /// A write made from a page the phone read carries that page's revision (SL-J11.5). A desktop
    /// that has moved past it answers 409 instead of overwriting the newer state, the phone holds
    /// no change to retry, and it re-reads the page it held the question for so the glass paints
    /// the computer's row rather than the tap it refused.
    #[test]
    fn a_write_from_a_stale_page_is_refused_and_the_page_is_reread() {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the annotate port binds");
        let addr = listener.local_addr().expect("local addr");
        let seen = Arc::new(std::sync::Mutex::new(Vec::<(String, serde_json::Value)>::new()));
        let captured = seen.clone();
        let server = std::thread::spawn(move || {
            for call_index in 0..3 {
                let (mut stream, _) = listener.accept().expect("a client connects");
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).expect("the request head") == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).to_string();
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: "))
                    .and_then(|value| value.parse::<usize>().ok())
                    .unwrap_or(0);
                let mut body = vec![0u8; length];
                stream.read_exact(&mut body).expect("the request body");
                let call: serde_json::Value = serde_json::from_slice(&body).expect("a JSON call");
                if let Ok(mut slot) = captured.lock() {
                    slot.push((call["method"].as_str().unwrap_or_default().to_string(), call["params"].clone()));
                }
                let photo = |rating: u64, rev: u64| {
                    serde_json::json!({
                        "ok": true,
                        "result": {
                            "total": 1,
                            "offset": 0,
                            "rev": rev,
                            "sort": "natural",
                            "photos": [{
                                "id": 4,
                                "name": "DSC_0004.jpg",
                                "width": 6000,
                                "height": 4000,
                                "size": 12_000_000,
                                "rating": rating,
                                "flag": "none",
                                "label": null,
                                "tags": [],
                            }],
                        },
                    })
                };
                let (status, answer) = match call_index {
                    0 => ("200 OK", photo(3, 7)),
                    1 => (
                        "409 Conflict",
                        serde_json::json!({ "ok": false, "error": "stale revision: expected 7, current 9" }),
                    ),
                    _ => ("200 OK", photo(5, 9)),
                };
                let answer = answer.to_string();
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n", answer.len());
                stream.write_all(head.as_bytes()).expect("the answer head");
                stream.write_all(answer.as_bytes()).expect("the answer body");
            }
        });

        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-annotate", DEVICE);
        link.read_page(0, 24, &sortlens_engine::Filter::default(), sortlens_engine::Sort::Natural);
        let mut landed = None;
        for _ in 0..20_000 {
            if let Some(answer) = link.poll_page() {
                landed = Some(answer);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(landed.expect("the page answers").expect("the desktop answers").rev, 7);
        assert_eq!(link.remote().expect("rows").rows[0].rating, 3);

        assert_eq!(link.write_rating(PhotoId(4), 5), AnnotationOutcome::Started);
        let (id, wrote, outcome) = poll(&mut link);
        assert_eq!((id, wrote), (PhotoId(4), AnnotationWrite::Rated(5)));
        let AnnotationOutcome::Refused(reason) = outcome else {
            panic!("a stale write is refused, not painted: {outcome:?}");
        };
        assert!(reason.contains("stale revision"), "the desktop's own sentence: {reason}");
        assert_eq!(link.held_edits(), 0, "a refusal is not a change to retry");

        // The wire carried the revision the rows were painted from, and the phone has already asked
        // again for the page, so a later frame paints the computer's newer row.
        let asked = seen.lock().expect("the calls").clone();
        assert_eq!(asked[1].0, "photo.rate");
        assert_eq!(asked[1].1["expect"], 7, "the revision the page was read at");
        let mut reread = None;
        for _ in 0..20_000 {
            if let Some(answer) = link.poll_page() {
                reread = Some(answer);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(reread.expect("the page is asked again").expect("the desktop answers").rev, 9);
        assert_eq!(link.remote().expect("rows").rows[0].rating, 5, "the computer's newer stars");
        server.join().expect("the fake desktop finishes");
    }

    /// Wait for the one annotation worker to answer, the way the host's frame loop polls it.
    fn poll(link: &mut DesktopLink) -> (PhotoId, AnnotationWrite, AnnotationOutcome) {
        for _ in 0..20_000 {
            if let Some(answer) = link.poll_annotation() {
                return answer;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("the annotation worker answered");
    }

    /// Wait for one collection write to answer, the way the host's frame loop polls it.
    fn poll_collection(link: &mut DesktopLink) -> (Vec<PhotoId>, sortlens_core::CollectionId, AnnotationOutcome) {
        for _ in 0..20_000 {
            if let Some(answer) = link.poll_collection() {
                return answer;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("the collection worker answered");
    }

    /// Which of the wire's two picture routes a painted cell needs (SL-J11.4): a grid tier is the
    /// thumbnail route, and the viewer's tier is the preview route, which carries one read at a time.
    #[test]
    fn a_cell_at_or_above_the_preview_floor_is_a_preview_read() {
        assert!(!wants_preview(sortlens_thumbs::GRID));
        assert!(
            !wants_preview(sortlens_ui::PREVIEW_TIER_FLOOR - 1),
            "a tier below the floor is a cell, not a preview"
        );
        assert!(wants_preview(sortlens_ui::PREVIEW_TIER_FLOOR), "the floor itself is a preview");
        assert!(wants_preview(sortlens_thumbs::DETAIL));
        assert!(
            wants_preview(sortlens_thumbs::DETAIL * 2),
            "the viewer asks past the edge the route serves"
        );
    }

    /// A fake desktop for a test that needs more than one address. Each entry is one
    /// connection: the method the test expects and the answer body, or `("", None)` for a
    /// desktop that closes the connection with no answer at all (away). The captured calls are
    /// keyed by their own `method`, so the order the test asserts is the wire's own.
    fn serve_calls(calls: &[(&str, Option<&str>)], workers: usize) -> FakeDesktop {
        use std::io::Write as _;
        let mut addresses = Vec::new();
        let wire = Arc::new(Mutex::new(Vec::<(String, serde_json::Value)>::new()));
        let mut handles = Vec::new();
        let answers: Vec<(String, Option<String>)> = calls
            .iter()
            .map(|(method, answer)| ((*method).to_string(), answer.map(str::to_string)))
            .collect();
        for worker in 0..workers {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a test port binds");
            addresses.push(listener.local_addr().expect("local addr"));
            let wire = Arc::clone(&wire);
            let answers = answers.clone();
            handles.push(std::thread::spawn(move || {
                for (_, answer) in answers.iter().skip(worker).step_by(workers) {
                    let Ok((mut stream, _)) = listener.accept() else {
                        return;
                    };
                    let Some(answer) = answer else {
                        // An away desktop still receives the call; it just never answers it.
                        if let (Some(call), Ok(mut slot)) = (read_call(&mut stream), wire.lock()) {
                            slot.push((call["method"].as_str().unwrap_or_default().to_string(), call["params"].clone()));
                        }
                        drop(stream);
                        continue;
                    };
                    let Some(call) = read_call(&mut stream) else {
                        return;
                    };
                    if let Ok(mut slot) = wire.lock() {
                        slot.push((call["method"].as_str().unwrap_or_default().to_string(), call["params"].clone()));
                    }
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", answer.len());
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(answer.as_bytes());
                }
            }));
        }
        FakeDesktop {
            addresses,
            wire,
            workers: handles,
        }
    }

    /// What [`serve_calls`] left running: one address per worker, every call the fakes
    /// received (method and params), and the workers themselves.
    struct FakeDesktop {
        addresses: Vec<std::net::SocketAddr>,
        wire: Arc<Mutex<Vec<(String, serde_json::Value)>>>,
        workers: Vec<std::thread::JoinHandle<()>>,
    }

    /// The one registry call a connection carries.
    fn read_call(stream: &mut std::net::TcpStream) -> Option<serde_json::Value> {
        use std::io::Read as _;
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            if stream.read(&mut byte).ok()? == 0 {
                return None;
            }
            head.push(byte[0]);
        }
        let head = String::from_utf8_lossy(&head).to_string();
        let length = head
            .lines()
            .find_map(|line| line.strip_prefix("Content-Length: "))
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let mut body = vec![0u8; length];
        stream.read_exact(&mut body).ok()?;
        serde_json::from_slice(&body).ok()
    }

    /// Wait for one page read to answer, the way the host's frame loop polls it.
    fn poll_page(link: &mut DesktopLink) -> Option<Result<RemotePage, String>> {
        for _ in 0..20_000 {
            if let Some(answer) = link.poll_page() {
                return Some(answer);
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        None
    }

    /// SL-J11.5's held collection membership. A membership the desktop could not be reached for
    /// used to be said as a refusal and dropped; it is now kept like an annotation: it survives
    /// the relaunch, and the first page the desktop answers after that sends every row held for
    /// that collection as one write, which leaves the queue only once the desktop stored it.
    #[test]
    fn a_collection_the_desktop_cannot_take_is_held_and_goes_when_it_answers() {
        let FakeDesktop { addresses, wire, workers } = serve_calls(
            &[
                ("away", None),
                ("away", None),
                (
                    "library.page",
                    Some(r#"{"ok":true,"result":{"total":0,"offset":0,"sort":"natural","photos":[]}}"#),
                ),
                ("collection.addTo", Some(r#"{"ok":true,"result":{"changed":3}}"#)),
            ],
            1,
        );
        let fixture = sortlens_testkit::Fixture::new("phone-held-collection");
        let cache = crate::page_cache::path(fixture.root());
        let addr = addresses[0];
        let open = || DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-collection", DEVICE).with_page_cache(&cache);
        let mut link = open();
        assert_eq!(
            link.add_to_collection(&[PhotoId(4), PhotoId(7)], sortlens_core::CollectionId(3)),
            AnnotationOutcome::Started
        );
        let (rows, collection, outcome) = poll_collection(&mut link);
        assert_eq!((rows, collection), (vec![PhotoId(4), PhotoId(7)], sortlens_core::CollectionId(3)));
        assert_eq!(outcome, AnnotationOutcome::Held, "an unreachable desktop holds the membership");
        assert_eq!(link.held_collections(), 1, "and the phone says it is holding one");
        assert_eq!(link.held_edits(), 0, "the membership is not an annotation edit");
        // A second membership of the same collection, from a later tap while the first is held,
        // joins the held one: adding a row twice is adding it once.
        assert_eq!(
            link.add_to_collection(&[PhotoId(7), PhotoId(9)], sortlens_core::CollectionId(3)),
            AnnotationOutcome::Started
        );
        assert_eq!(poll_collection(&mut link).2, AnnotationOutcome::Held);
        assert_eq!(link.held_collections(), 1, "one held write for one collection");
        assert_eq!(open().held_collections(), 1, "the membership survives the relaunch");

        // The desktop answers a page: the first page a fresh launch reads sends every row held
        // for the collection as one write, and that write leaves the queue once it is stored.
        let mut back = open();
        back.read_page(0, 24, &sortlens_engine::Filter::default(), sortlens_engine::Sort::Natural);
        assert!(
            poll_page(&mut back).is_some_and(|answer| answer.is_ok()),
            "the desktop answers the page"
        );
        let (rows, collection, outcome) = poll_collection(&mut back);
        assert_eq!(
            (rows, collection),
            (vec![PhotoId(4), PhotoId(7), PhotoId(9)], sortlens_core::CollectionId(3))
        );
        assert_eq!(outcome, AnnotationOutcome::Stored);
        assert_eq!(back.held_collections(), 0, "a stored membership is no longer held");
        assert_eq!(open().held_collections(), 0, "and the file holds none either");
        for worker in workers {
            worker.join().expect("the fake desktop finishes");
        }
        let calls = wire.lock().expect("the calls").clone();
        let asked: Vec<&str> = calls.iter().map(|(method, _)| method.as_str()).collect();
        assert_eq!(
            asked,
            vec!["collection.addTo", "collection.addTo", "library.page", "collection.addTo"],
            "two taps met the away desktop, then the page, then the held membership"
        );
        assert_eq!(calls[3].1["id"], serde_json::json!(3), "the collection");
        assert_eq!(calls[3].1["ids"], serde_json::json!([4, 7, 9]), "every held row, once each");
        assert!(calls[3].1.get("expect").is_none(), "a held membership claims no revision");
    }

    /// SL-J11.7's way back: with the computer's library open, a run of its photographs is copied
    /// into this phone's own library over the paired wire, and the phone's catalog reads the
    /// bytes it now holds. The route is the file's own (`/original`), never a thumbnail's edge.
    #[test]
    fn the_phone_copies_the_computers_photograph_into_its_own_library() {
        use std::io::{Read as _, Write as _};
        let fixture = Fixture::new("phone-copy-wire");
        let photo = std::fs::read(fixture.jpeg("IMG_0100.jpg", [20, 60, 120], 64, 48)).expect("the fixture's jpeg");
        let key = {
            let path = fixture.root().join("key.jpg");
            std::fs::write(&path, &photo).expect("the key's file writes");
            sortlens_scan::content_key(&path, photo.len() as u64).expect("the key reads")
        };
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the copy port binds");
        let addr = listener.local_addr().expect("local addr");
        let answer = photo.clone();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("the copy client connects");
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if stream.read(&mut byte).expect("the request head") == 0 {
                    return;
                }
                head.push(byte[0]);
            }
            let head = String::from_utf8_lossy(&head).into_owned();
            assert!(head.starts_with("GET /original/1 "), "the file's own route: {head}");
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                answer.len()
            );
            stream.write_all(head.as_bytes()).expect("the answer head");
            stream.write_all(&answer).expect("the answer body");
        });
        let dir = fixture.root().join("From computer");
        let library = fixture.root().join("Library");
        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-copy", DEVICE);
        link.copy(
            vec![copy::Item {
                id: PhotoId(1),
                name: "IMG_0100.jpg".to_owned(),
                key,
            }],
            dir.clone(),
            library.clone(),
        );
        assert!(link.copying(), "the run says it is in flight");
        let mut got = None;
        for _ in 0..40_000 {
            if let Some(answer) = link.poll_copy() {
                got = Some(answer);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        server.join().expect("the fake desktop finishes");
        let answer = got.expect("the copy answers").expect("the copy lands");
        assert_eq!(answer.report.copied.len(), 1);
        assert_eq!(answer.report.failed, 0);
        assert!(
            answer.library_error.is_none(),
            "the phone's catalog reads the folder: {:?}",
            answer.library_error
        );
        assert_eq!(std::fs::read(dir.join("IMG_0100.jpg")).expect("the file lands"), photo);
        assert!(!link.copying(), "the answer ends the run");
        let engine = Engine::open(&library).expect("the phone's library opens");
        let page = engine.page(&sortlens_engine::Filter::default(), sortlens_engine::Sort::Natural, 0, 10);
        assert_eq!(page.photos.len(), 1, "the copied photograph is the library's: {page:?}");
    }

    /// SL-J11.7's move: the bytes land here first, then the computer is asked to remove exactly
    /// the rows this phone verified — one id, the run's own Trash mode — and the batch it files
    /// is the receipt's.
    #[test]
    fn the_phones_move_removes_the_rows_it_verified_on_the_computer() {
        use std::io::{Read as _, Write as _};
        fn read_head(stream: &mut std::net::TcpStream) -> String {
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if stream.read(&mut byte).expect("the request head") == 0 {
                    break;
                }
                head.push(byte[0]);
            }
            String::from_utf8_lossy(&head).into_owned()
        }
        let fixture = Fixture::new("phone-move-wire");
        let photo = std::fs::read(fixture.jpeg("IMG_0101.jpg", [30, 90, 150], 64, 48)).expect("the fixture's jpeg");
        let key = {
            let path = fixture.root().join("key.jpg");
            std::fs::write(&path, &photo).expect("the key's file writes");
            sortlens_scan::content_key(&path, photo.len() as u64).expect("the key reads")
        };
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the move port binds");
        let addr = listener.local_addr().expect("local addr");
        let answer = photo.clone();
        let heard = Arc::new(Mutex::new(None::<serde_json::Value>));
        let heard_worker = Arc::clone(&heard);
        let server = std::thread::spawn(move || {
            // The copy asks for the file's own route, once.
            let (mut stream, _) = listener.accept().expect("the copy client connects");
            let head = read_head(&mut stream);
            assert!(head.starts_with("GET /original/1 "), "the file's own route: {head}");
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                answer.len()
            );
            stream.write_all(head.as_bytes()).expect("the answer head");
            stream.write_all(&answer).expect("the answer body");
            drop(stream);

            // The move then asks the registry for one delete, naming the landing row only.
            let (mut stream, _) = listener.accept().expect("the move client connects");
            let head = read_head(&mut stream);
            assert!(head.starts_with("POST /api "), "the registry's one route: {head}");
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("Content-Length: "))
                .and_then(|length| length.trim().parse::<usize>().ok())
                .expect("the delete body's length");
            let mut body = vec![0u8; length];
            stream.read_exact(&mut body).expect("the delete body");
            *heard_worker.lock().expect("the heard slot") = Some(serde_json::from_slice(&body).expect("the delete is JSON"));
            let answer = br#"{"ok":true,"result":{"applied":1,"failed":0,"batch":31}}"#;
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                answer.len()
            );
            stream.write_all(head.as_bytes()).expect("the delete answer head");
            stream.write_all(answer).expect("the delete answer body");
        });
        let dir = fixture.root().join("From computer");
        let library = fixture.root().join("Library");
        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-move", DEVICE);
        link.move_photos(
            vec![copy::Item {
                id: PhotoId(1),
                name: "IMG_0101.jpg".to_owned(),
                key,
            }],
            dir.clone(),
            library.clone(),
        );
        assert!(link.copying(), "the move says it is in flight");
        let mut got = None;
        for _ in 0..40_000 {
            if let Some(answer) = link.poll_copy() {
                got = Some(answer);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let answer = got.expect("the move answers").expect("the move lands");
        server.join().expect("the fake desktop finishes");
        assert_eq!(answer.report.copied.len(), 1);
        assert_eq!(answer.report.landed, vec![PhotoId(1)], "only the row the phone proved");
        assert!(
            answer.library_error.is_none(),
            "the phone's catalog reads the folder: {:?}",
            answer.library_error
        );
        assert_eq!(
            answer.removed,
            Some(Ok(copy::Removal {
                applied: 1,
                failed: 0,
                batch: Some(31)
            })),
            "the computer's removal comes back with the move"
        );
        let heard = heard.lock().expect("the heard slot").take().expect("the computer heard the delete");
        assert_eq!(heard["method"], serde_json::json!("photo.delete"));
        assert_eq!(heard["params"]["ids"], serde_json::json!([1]), "exactly the row that landed here");
        assert_eq!(heard["params"]["mode"], serde_json::json!("trash"), "the Trash the page named");
        assert_eq!(std::fs::read(dir.join("IMG_0101.jpg")).expect("the file lands here"), photo);
        assert!(!link.copying(), "the answer ends the run");
        let engine = Engine::open(&library).expect("the phone's library opens");
        let page = engine.page(&sortlens_engine::Filter::default(), sortlens_engine::Sort::Natural, 0, 10);
        assert_eq!(page.photos.len(), 1, "the moved photograph is this phone's: {page:?}");
    }

    /// Encode a tiny valid 4x4 WebP thumbnail tagged by `seed` in the red channel so worker-side
    /// decoding succeeds cleanly and fast in pipeline tests.
    fn tiny_webp(seed: u8) -> Vec<u8> {
        let mut rgba = Vec::with_capacity(4 * 4 * 4);
        for _ in 0..16 {
            rgba.extend_from_slice(&[seed, 96, 180, 255]);
        }
        let thumb = sortlens_thumbs::Thumbnail { width: 4, height: 4, rgba };
        sortlens_thumbs::derived::encode(sortlens_thumbs::derived::Tier::Grid, &thumb).expect("encode 4x4 webp")
    }

    /// Four workers keep four thumbnails in flight at once: a blocking fake transport holds every
    /// answer until released, and four requests start before a single one lands.
    #[test]
    fn four_thumbnails_are_in_flight_at_once() {
        use std::sync::Condvar;
        use std::time::{Duration, Instant};

        #[derive(Default)]
        struct Gate {
            started: Vec<PhotoId>,
            in_flight: usize,
            max_in_flight: usize,
            released: bool,
        }

        let gate = Arc::new((Mutex::new(Gate::default()), Arc::new(Condvar::new())));
        let gate_worker = Arc::clone(&gate);
        let transport: ThumbFetch = Arc::new(move |id, _edge, abort| {
            abort.notify_on_trip(Arc::clone(&gate_worker.1));
            let mut state = gate_worker.0.lock().expect("gate lock");
            state.started.push(id);
            state.in_flight += 1;
            state.max_in_flight = state.max_in_flight.max(state.in_flight);
            gate_worker.1.notify_all();
            while !state.released && !abort.is_tripped() {
                state = gate_worker.1.wait(state).expect("gate wait");
            }
            state.in_flight -= 1;
            gate_worker.1.notify_all();
            if abort.is_tripped() {
                return Err("cancelled".to_owned());
            }
            Ok(tiny_webp(id.value() as u8))
        });

        let mut link = DesktopLink::open("127.0.0.1", 1, "tok-pipe", DEVICE).with_thumbnail_transport(transport);
        for i in 1..=6_u64 {
            assert!(link.want_thumbnail(PhotoId(i)), "each distinct cell enters the queue");
        }

        // Wait until all 4 worker slots are simultaneously occupied.
        let deadline = Instant::now() + Duration::from_secs(5);
        {
            let mut state = gate.0.lock().expect("gate lock");
            while state.in_flight < THUMB_IN_FLIGHT && Instant::now() < deadline {
                let (next, _) = gate.1.wait_timeout(state, Duration::from_millis(50)).expect("wait for 4 in flight");
                state = next;
            }
            assert_eq!(state.in_flight, THUMB_IN_FLIGHT, "four thumbnails are in flight at once");
            assert_eq!(state.started.len(), THUMB_IN_FLIGHT, "no fifth request starts while four are busy");
        }
        assert!(link.poll_thumbnail().is_none(), "none have landed while the gate is closed");

        // Release the gate and collect all six decoded thumbnails.
        {
            let mut state = gate.0.lock().expect("gate lock");
            state.released = true;
            gate.1.notify_all();
        }
        let mut landed = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while landed.len() < 6 && Instant::now() < deadline {
            if let Some((id, thumb)) = link.poll_thumbnail() {
                assert!(thumb.is_consistent());
                assert_eq!((thumb.width, thumb.height), (4, 4));
                landed.push(id);
            } else {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        assert_eq!(landed.len(), 6, "all six thumbnails land once released");
        assert_eq!(gate.0.lock().expect("gate").max_in_flight, THUMB_IN_FLIGHT);
    }

    /// A cell that scrolls out of the viewport is dropped before it starts (if queued) or has its
    /// in-flight transfer aborted/socket closed before bytes arrive — counted as cancelled, never
    /// recorded as a desktop refusal.
    #[test]
    fn a_cell_that_scrolls_away_is_cancelled_before_its_bytes_arrive() {
        use std::io::Read as _;
        use std::sync::Condvar;
        use std::time::{Duration, Instant};

        // Part 1: fake transport holding 4 in flight + 2 queued, then viewport scrolls away.
        #[derive(Default)]
        struct Gate {
            started: Vec<PhotoId>,
            aborted: Vec<PhotoId>,
            in_flight: usize,
            release_from: u64,
        }
        let gate = Arc::new((
            Mutex::new(Gate {
                release_from: 10,
                ..Gate::default()
            }),
            Arc::new(Condvar::new()),
        ));
        let gate_worker = Arc::clone(&gate);
        let transport: ThumbFetch = Arc::new(move |id, _edge, abort| {
            abort.notify_on_trip(Arc::clone(&gate_worker.1));
            let mut state = gate_worker.0.lock().expect("gate lock");
            state.started.push(id);
            state.in_flight += 1;
            gate_worker.1.notify_all();
            while id.value() < state.release_from && !abort.is_tripped() {
                state = gate_worker.1.wait(state).expect("gate wait");
            }
            let cancelled = abort.is_tripped();
            if cancelled {
                state.aborted.push(id);
            }
            state.in_flight -= 1;
            gate_worker.1.notify_all();
            if cancelled {
                return Err("cancelled".to_owned());
            }
            Ok(tiny_webp(id.value() as u8))
        });

        let mut link = DesktopLink::open("127.0.0.1", 1, "tok-cancel", DEVICE).with_thumbnail_transport(transport);
        for i in 1..=6_u64 {
            link.want_thumbnail(PhotoId(i));
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        {
            let mut state = gate.0.lock().expect("gate lock");
            while state.in_flight < THUMB_IN_FLIGHT && Instant::now() < deadline {
                let (next, _) = gate.1.wait_timeout(state, Duration::from_millis(50)).expect("wait");
                state = next;
            }
            assert_eq!(state.in_flight, THUMB_IN_FLIGHT);
        }

        // Scroll away to cells 10..=13 before any bytes for 1..=6 arrive.
        let new_visible = [PhotoId(10), PhotoId(11), PhotoId(12), PhotoId(13)];
        let cancelled = link.set_thumbnail_viewport(&new_visible, &[], ScrollDirection::Forward);
        assert_eq!(cancelled.len(), 6, "all 4 in-flight and 2 queued cells are cancelled");

        // Wait for the aborted workers to unwind without ever releasing bytes for 1..=6.
        let deadline = Instant::now() + Duration::from_secs(5);
        {
            let mut state = gate.0.lock().expect("gate lock");
            while state.aborted.len() < THUMB_IN_FLIGHT && Instant::now() < deadline {
                let (next, _) = gate.1.wait_timeout(state, Duration::from_millis(50)).expect("wait abort");
                state = next;
            }
            assert_eq!(
                state.aborted.len(),
                THUMB_IN_FLIGHT,
                "all 4 in-flight requests aborted before bytes arrived"
            );
            assert!(
                !state.started.contains(&PhotoId(5)) && !state.started.contains(&PhotoId(6)),
                "queued cells 5 and 6 were dropped before ever starting: {:?}",
                state.started
            );
        }

        let stats = link.thumbnail_stats();
        assert_eq!(stats.cancelled_queued, 2, "two queued jobs dropped");
        assert_eq!(stats.cancelled_in_flight, 4, "four in-flight jobs aborted");
        assert_eq!(stats.cancelled(), 6, "total cancel counter tracks both");
        for i in 1..=6_u64 {
            assert!(!link.thumbnail_refused(PhotoId(i)), "a cancelled cell is never cached as a refusal");
        }
        assert!(link.poll_thumbnail().is_none(), "cancelled jobs produce no landed thumbnails");
        assert!(link.poll_thumbnail_refusal().is_none(), "cancelled jobs produce no refusal events");

        // The new visible cells still flow smoothly through the same freed workers.
        for id in new_visible {
            assert!(link.want_thumbnail(id));
        }
        let mut landed = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while landed.len() < new_visible.len() && Instant::now() < deadline {
            if let Some((id, _)) = link.poll_thumbnail() {
                landed.push(id);
            } else {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        assert_eq!(landed.len(), 4, "visible cells land cleanly after cancellation");

        // Part 2: real TCP socket whose server stalls before sending any body is closed promptly.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind stall server");
        let addr = listener.local_addr().expect("local addr");
        let accepted = Arc::new((Mutex::new(false), Condvar::new()));
        let accepted_server = Arc::clone(&accepted);
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if stream.read(&mut byte).unwrap_or(0) == 0 {
                    break;
                }
                head.push(byte[0]);
            }
            {
                let mut flag = accepted_server.0.lock().expect("flag");
                *flag = true;
                accepted_server.1.notify_all();
            }
            // Wait for the client to close its socket (EOF) without sending any response body.
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut probe = [0u8; 16];
            let _ = stream.read(&mut probe);
        });

        let mut real_link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-stall", DEVICE);
        assert!(real_link.want_thumbnail(PhotoId(1)));
        {
            let mut flag = accepted.0.lock().expect("flag");
            let deadline = Instant::now() + Duration::from_secs(5);
            while !*flag && Instant::now() < deadline {
                let (next, _) = accepted.1.wait_timeout(flag, Duration::from_millis(50)).expect("wait accept");
                flag = next;
            }
            assert!(*flag, "real socket request reached the stalling server");
        }
        let started_cancel = Instant::now();
        let real_cancelled = real_link.set_thumbnail_viewport(&[PhotoId(99)], &[], ScrollDirection::Forward);
        assert_eq!(real_cancelled, vec![PhotoId(1)]);
        let deadline = Instant::now() + Duration::from_secs(2);
        while real_link.thumbnails_busy() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            !real_link.thumbnails_busy(),
            "closing the socket unblocks the worker promptly without waiting for a body (elapsed {:?})",
            started_cancel.elapsed()
        );
        assert!(real_link.poll_thumbnail().is_none());
        assert!(!real_link.thumbnail_refused(PhotoId(1)));
        server.join().expect("stall server exits once client closes socket");
    }

    /// Visible cells are pulled from the priority queue ahead of prefetch cells, and prefetch
    /// cells ahead in the scroll direction run before prefetch cells behind the viewport.
    #[test]
    fn the_visible_cells_are_asked_before_the_prefetch_window() {
        use std::sync::Condvar;
        use std::time::{Duration, Instant};

        #[derive(Default)]
        struct Gate {
            started: Vec<PhotoId>,
            in_flight: usize,
            released: HashSet<PhotoId>,
            release_all: bool,
        }
        let gate = Arc::new((Mutex::new(Gate::default()), Arc::new(Condvar::new())));
        let gate_worker = Arc::clone(&gate);
        let transport: ThumbFetch = Arc::new(move |id, _edge, abort| {
            abort.notify_on_trip(Arc::clone(&gate_worker.1));
            let mut state = gate_worker.0.lock().expect("gate lock");
            state.started.push(id);
            state.in_flight += 1;
            gate_worker.1.notify_all();
            while !state.release_all && !state.released.contains(&id) && !abort.is_tripped() {
                state = gate_worker.1.wait(state).expect("gate wait");
            }
            state.in_flight -= 1;
            gate_worker.1.notify_all();
            if abort.is_tripped() {
                return Err("cancelled".to_owned());
            }
            Ok(tiny_webp(id.value() as u8))
        });

        let mut link = DesktopLink::open("127.0.0.1", 1, "tok-prio", DEVICE).with_thumbnail_transport(transport);
        // Occupy all 4 workers with blocker jobs 1..=4.
        for i in 1..=4_u64 {
            assert!(link.want_thumbnail(PhotoId(i)));
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        {
            let mut state = gate.0.lock().expect("gate lock");
            while state.in_flight < THUMB_IN_FLIGHT && Instant::now() < deadline {
                let (next, _) = gate.1.wait_timeout(state, Duration::from_millis(50)).expect("wait");
                state = next;
            }
            assert_eq!(state.in_flight, THUMB_IN_FLIGHT);
        }

        // Queue prefetch cells FIRST (behind, then ahead), and visible cells LAST.
        assert!(link.want_thumbnail_priority(PhotoId(300), false, 1, true));
        assert!(link.want_thumbnail_priority(PhotoId(201), false, 2, false));
        assert!(link.want_thumbnail_priority(PhotoId(200), false, 1, false));
        assert!(link.want_thumbnail_priority(PhotoId(20), true, 0, false));
        assert!(link.want_thumbnail_priority(PhotoId(21), true, 1, false));
        assert!(link.want_thumbnail_priority(PhotoId(22), true, 2, false));
        assert!(link.want_thumbnail_priority(PhotoId(23), true, 3, false));

        // Release only the 4 blockers; the next 4 jobs that start MUST be the 4 visible cells.
        {
            let mut state = gate.0.lock().expect("gate lock");
            for i in 1..=4_u64 {
                state.released.insert(PhotoId(i));
            }
            gate.1.notify_all();
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        {
            let mut state = gate.0.lock().expect("gate lock");
            while state.started.len() < 8 && Instant::now() < deadline {
                let (next, _) = gate.1.wait_timeout(state, Duration::from_millis(50)).expect("wait visible");
                state = next;
            }
            let next_four: HashSet<PhotoId> = state.started[4..8].iter().copied().collect();
            let expected_visible: HashSet<PhotoId> = [PhotoId(20), PhotoId(21), PhotoId(22), PhotoId(23)].into_iter().collect();
            assert_eq!(
                next_four, expected_visible,
                "all four visible cells start strictly before any prefetch cell: {:?}",
                state.started
            );
        }

        // Free one worker slot at a time so the dequeue order of prefetch cells is observed
        // deterministically: ahead distance 1 (200), then ahead distance 2 (201), then behind (300).
        for (release_id, expected_next, expected_len, label) in [
            (PhotoId(20), PhotoId(200), 9, "closest prefetch ahead in scroll direction"),
            (PhotoId(21), PhotoId(201), 10, "farther prefetch ahead in scroll direction"),
            (PhotoId(22), PhotoId(300), 11, "prefetch behind the viewport runs last"),
        ] {
            let mut state = gate.0.lock().expect("gate lock");
            state.released.insert(release_id);
            gate.1.notify_all();
            let deadline = Instant::now() + Duration::from_secs(5);
            while state.started.len() < expected_len && Instant::now() < deadline {
                let (next, _) = gate.1.wait_timeout(state, Duration::from_millis(50)).expect("wait prefetch");
                state = next;
            }
            assert_eq!(
                state.started.get(expected_len - 1).copied(),
                Some(expected_next),
                "{label}: {:?}",
                state.started
            );
        }
        {
            let mut state = gate.0.lock().expect("gate lock");
            state.release_all = true;
            gate.1.notify_all();
        }
    }

    /// Decoding happens once on a worker thread (never on the UI thread), and the UI thread paints
    /// the returned `Thumbnail` straight through `Thumbnails::put_remote` without re-decoding.
    #[test]
    fn a_thumbnail_decoded_on_a_worker_is_painted_without_re_decoding_on_the_ui_thread() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::{Duration, Instant};

        let ui_thread = std::thread::current().id();
        let decode_calls = Arc::new(AtomicUsize::new(0));
        let decode_threads = Arc::new(Mutex::new(Vec::<std::thread::ThreadId>::new()));

        let transport: ThumbFetch = Arc::new(|id, _edge, _abort| Ok(tiny_webp(id.value() as u8)));
        let calls_hook = Arc::clone(&decode_calls);
        let threads_hook = Arc::clone(&decode_threads);
        let decoder: ThumbDecode = Arc::new(move |bytes, edge| {
            calls_hook.fetch_add(1, Ordering::SeqCst);
            threads_hook.lock().expect("threads").push(std::thread::current().id());
            sortlens_thumbs::decode_image(bytes, edge).map_err(|error| error.to_string())
        });

        let mut link = DesktopLink::open("127.0.0.1", 1, "tok-decode", DEVICE)
            .with_thumbnail_transport(transport)
            .with_thumbnail_decoder(decoder);
        assert!(link.want_thumbnail(PhotoId(7)));

        let mut landed = None;
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Some(pair) = link.poll_thumbnail() {
                landed = Some(pair);
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let (id, thumb) = landed.expect("the worker delivers a decoded thumbnail");
        assert_eq!(id, PhotoId(7));
        assert!(thumb.is_consistent());
        assert_eq!(decode_calls.load(Ordering::SeqCst), 1, "decoded exactly once");
        {
            let threads = decode_threads.lock().expect("threads");
            assert_eq!(threads.len(), 1);
            assert_ne!(threads[0], ui_thread, "decoding ran on a worker thread, never on the UI thread");
        }

        // Paint on the UI thread via `Thumbnails::put_remote`: zero decoding occurs on the UI thread.
        let dir = std::env::temp_dir().join(format!("sortlens-mobile-ui-nodecode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ctx = egui::Context::default();
        let mut mirror_thumbs = sortlens_ui::Thumbnails::remote(dir.join("cache"), PREVIEW_EDGE);
        let photo = sortlens_engine::Photo {
            id: PhotoId(7),
            root: "/nowhere/the-computer".to_owned(),
            rel: "IMG_0007.jpg".to_owned(),
            name: "IMG_0007.jpg".to_owned(),
            size: 1024,
            modified: None,
            kind: sortlens_engine::MediaKind::Image,
            key: 777,
            rating: 0,
            flag: sortlens_engine::Flag::None,
            label: None,
            missing: false,
            duration_ms: None,
            fps: None,
            video_codec: None,
            width: 4,
            height: 4,
            captured: None,
            camera: String::new(),
            lens: String::new(),
            iso: None,
            aperture: None,
            shutter: None,
            focal: None,
            tags: Vec::new(),
            tag_sources: std::collections::BTreeMap::new(),
            dismissed_suggestions: std::collections::BTreeSet::new(),
            edited: false,
            retry: false,
            sharpness: None,
            location: None,
            rev: 0,
            added: None,
            hint: None,
        };
        assert!(
            mirror_thumbs.put_remote(&ctx, photo.key, sortlens_ui::thumbs::GRID_SIZE, &thumb),
            "UI thread uploads the worker-decoded thumbnail directly"
        );
        assert!(
            mirror_thumbs.get(&ctx, &photo, sortlens_ui::thumbs::GRID_SIZE).is_some(),
            "the painted texture is resident on the UI thread"
        );
        assert_eq!(
            decode_calls.load(Ordering::SeqCst),
            1,
            "painting on the UI thread did not re-decode"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wire_thumb_worker_client_reuses_its_connection_across_thumbnails() {
        use std::io::{Read as _, Write as _};
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::Duration;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("addr").to_string();
        let accepts = Arc::new(AtomicUsize::new(0));
        let accepts_s = Arc::clone(&accepts);
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            accepts_s.fetch_add(1, Ordering::SeqCst);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let payloads: [&[u8]; 3] = [
                b"RIFF\x0c\x00\x00\x00WEBPVP8 1",
                b"RIFF\x0c\x00\x00\x00WEBPVP8 2",
                b"RIFF\x0c\x00\x00\x00WEBPVP8 3",
            ];
            for body in payloads {
                let mut req = Vec::new();
                let mut buf = [0_u8; 256];
                while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = stream.read(&mut buf).expect("read request");
                    if n == 0 {
                        return;
                    }
                    req.extend_from_slice(&buf[..n]);
                }
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/webp\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",
                    body.len()
                );
                stream.write_all(head.as_bytes()).expect("write head");
                stream.write_all(body).expect("write body");
                stream.flush().expect("flush");
            }
        });

        let mut worker = WireThumbClient {
            addr,
            pin: None,
            token: "tok".to_owned(),
            client: None,
        };
        let abort = Abort::new();
        assert_eq!(
            worker.thumbnail(PhotoId(1), 256, &abort).expect("1st"),
            b"RIFF\x0c\x00\x00\x00WEBPVP8 1"
        );
        assert_eq!(
            worker.thumbnail(PhotoId(2), 256, &abort).expect("2nd"),
            b"RIFF\x0c\x00\x00\x00WEBPVP8 2"
        );
        assert_eq!(
            worker.thumbnail(PhotoId(3), 256, &abort).expect("3rd"),
            b"RIFF\x0c\x00\x00\x00WEBPVP8 3"
        );
        assert_eq!(
            worker.client.as_ref().map(|c| c.transport().connect_count()),
            Some(1),
            "one pipeline worker reused one TCP socket across three thumbnails"
        );
        drop(worker);
        server.join().expect("server exits cleanly");
        assert_eq!(accepts.load(Ordering::SeqCst), 1);
    }

    /// SL-J12 S5: paged `library.snapshot` pulls preserve each row's 8×8 RGB `hint` across page
    /// boundaries, store them in the mirror, and paint them offline before any thumbnail arrives.
    #[test]
    fn paged_snapshots_preserve_row_hints() {
        use std::io::{Read as _, Write as _};
        use std::net::TcpListener;

        let (fixture, mut desktop) = scanned("mobile-paged-hints", 2);
        let raw_snapshot = desktop.snapshot_json().expect("desktop snapshot");
        desktop.close().expect("close");
        drop(desktop);

        let hint_a = sortlens_thumbs::hint::encode_base64(&[200_u8; sortlens_thumbs::hint::HINT_RGB_LEN]);
        let hint_b = sortlens_thumbs::hint::encode_base64(&[40_u8; sortlens_thumbs::hint::HINT_RGB_LEN]);
        let whole_doc: serde_json::Value = serde_json::from_str(&raw_snapshot).expect("parse snapshot");
        let rows = whole_doc["photos"].as_array().expect("photos");
        assert_eq!(rows.len(), 2);

        let mut row0 = rows[0].clone();
        row0.as_object_mut()
            .expect("obj")
            .insert("hint".into(), serde_json::Value::String(hint_a.clone()));
        let mut row1 = rows[1].clone();
        row1.as_object_mut()
            .expect("obj")
            .insert("hint".into(), serde_json::Value::String(hint_b.clone()));

        let mut page1_doc = whole_doc.clone();
        page1_doc["photos"] = serde_json::Value::Array(vec![row0]);
        let mut page2_doc = whole_doc;
        page2_doc["photos"] = serde_json::Value::Array(vec![row1]);
        let page1 = page1_doc.to_string();
        let page2 = page2_doc.to_string();

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("addr").port();
        let server = std::thread::spawn(move || {
            for (snapshot, next) in [(page1, Some(1_u64)), (page2, None)] {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut head = Vec::new();
                let mut byte = [0_u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).expect("read") == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head);
                let length = head
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                let mut req_body = vec![0_u8; length];
                stream.read_exact(&mut req_body).expect("read body");
                let body = serde_json::json!({
                    "ok": true,
                    "result": {
                        "snapshot": snapshot,
                        "seq": 11,
                        "next": next,
                        "total": 2
                    }
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                stream.write_all(resp.as_bytes()).expect("write");
            }
        });

        let mut link = DesktopLink::open("127.0.0.1", port, "tok", "phone");
        link.read_snapshot(None);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let answer = loop {
            if let Some(ans) = link.poll_snapshot() {
                break ans;
            }
            assert!(std::time::Instant::now() < deadline, "timed out waiting for paged snapshot");
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        server.join().expect("server finished");

        let SnapshotAnswer::Full { snapshot, seq } = answer.expect("paged snapshot succeeded") else {
            panic!("expected Full snapshot");
        };
        assert_eq!(seq, 11);

        let data_dir = fixture.root().join("data");
        crate::mirror::write(&data_dir, &snapshot).expect("write mirror");
        let (sources, error) = crate::sources::SourceManager::open(&data_dir, crate::prefs::ActiveSource::Server);
        assert!(error.is_none(), "offline mirror reopened: {error:?}");
        let photos = sources.engine().all_photos();
        assert_eq!(photos.len(), 2);
        assert_eq!(photos[0].hint.as_deref(), Some(hint_a.as_str()));
        assert_eq!(photos[1].hint.as_deref(), Some(hint_b.as_str()));
    }

    /// SL-J12 S6: the neighbour photograph's `Preview` (1024 px) is prefetched only once the
    /// active viewer read is idle, and a swipe away cancels an in-flight prefetch cleanly so its
    /// bytes never finish and never land as a refusal. A finished prefetch stays warm in cache so
    /// swiping onto that neighbour is instant with zero wire traffic.
    #[test]
    fn the_neighbours_preview_is_requested_and_cancelled_on_a_swipe() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Condvar, Mutex};
        use std::time::{Duration, Instant};

        #[derive(Default)]
        struct Gate {
            started: Vec<(PhotoId, u32)>,
            released: HashSet<PhotoId>,
            release_all: bool,
        }

        let gate = Arc::new((Mutex::new(Gate::default()), Condvar::new()));
        let neighbour_aborted = Arc::new(AtomicBool::new(false));
        let gate_fetch = Arc::clone(&gate);
        let aborted_fetch = Arc::clone(&neighbour_aborted);

        let transport: ThumbFetch = Arc::new(move |id, edge, abort| {
            let (lock, cv) = &*gate_fetch;
            {
                let mut state = lock.lock().expect("gate lock");
                state.started.push((id, edge));
                cv.notify_all();
            }
            loop {
                if abort.is_tripped() {
                    if id == PhotoId(2) {
                        aborted_fetch.store(true, Ordering::SeqCst);
                    }
                    return Err("cancelled".to_owned());
                }
                let state = lock.lock().expect("gate lock");
                if state.release_all || state.released.contains(&id) {
                    break;
                }
                let _ = cv.wait_timeout(state, Duration::from_millis(5)).expect("wait");
            }
            Ok(tiny_webp(id.value() as u8))
        });

        let mut link = DesktopLink::open("127.0.0.1", 1, "tok-viewer", DEVICE).with_thumbnail_transport(transport);

        // Open photo 1 at Preview (1024) and register neighbour 2 for idle prefetch.
        assert!(link.read_viewer_tier(PhotoId(1), ViewerTier::Preview));
        link.prefetch_viewer_preview(PhotoId(2));

        // Wait until photo 1 starts; photo 2 must wait while photo 1 is active.
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let state = gate.0.lock().expect("gate lock");
            if state.started.iter().any(|(id, _)| *id == PhotoId(1)) {
                break;
            }
            drop(state);
            std::thread::sleep(Duration::from_millis(2));
        }
        std::thread::sleep(Duration::from_millis(25));
        {
            let state = gate.0.lock().expect("gate lock");
            assert_eq!(
                state.started,
                vec![(PhotoId(1), PREVIEW_EDGE)],
                "neighbour prefetch waits until the active photo finishes"
            );
        }

        // Release photo 1 -> active Preview lands, then neighbour 2's prefetch starts automatically.
        {
            let mut state = gate.0.lock().expect("gate lock");
            state.released.insert(PhotoId(1));
            gate.1.notify_all();
        }
        let mut first_answer = None;
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Some(answer) = link.poll_viewer() {
                first_answer = Some(answer);
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let first_answer = first_answer.expect("photo 1 preview lands");
        assert_eq!(first_answer.id, PhotoId(1));
        assert_eq!(first_answer.tier, ViewerTier::Preview);
        assert!(!first_answer.prefetch);
        assert!(matches!(first_answer.outcome, ViewerOutcome::Decoded(_)));

        // Wait until neighbour 2's prefetch is in flight at PREVIEW_EDGE (1024).
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let state = gate.0.lock().expect("gate lock");
            if state.started.iter().any(|(id, edge)| *id == PhotoId(2) && *edge == PREVIEW_EDGE) {
                break;
            }
            drop(state);
            std::thread::sleep(Duration::from_millis(2));
        }
        {
            let state = gate.0.lock().expect("gate lock");
            assert!(
                state.started.contains(&(PhotoId(2), PREVIEW_EDGE)),
                "neighbour 2 preview prefetch started once active photo became idle: {:?}",
                state.started
            );
        }

        // Swipe away to photo 3 while neighbour 2 is still in flight: neighbour 2 is aborted immediately.
        link.swipe_viewer(PhotoId(3));
        assert_eq!(
            link.viewer_stats().prefetch_cancelled,
            1,
            "swiping away cancels the stale neighbour prefetch"
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && !neighbour_aborted.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(
            neighbour_aborted.load(Ordering::SeqCst),
            "neighbour 2's wire transfer observed its Abort handle tripped on swipe"
        );

        // Now load photo 3 and prefetch neighbour 4, releasing both so 4 finishes warm in cache.
        {
            let mut state = gate.0.lock().expect("gate lock");
            state.release_all = true;
            gate.1.notify_all();
        }
        assert!(link.read_viewer_tier(PhotoId(3), ViewerTier::Preview));
        link.prefetch_viewer_preview(PhotoId(4));

        let mut answers = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && answers.len() < 2 {
            while let Some(answer) = link.poll_viewer() {
                answers.push(answer);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(
            !answers.iter().any(|a| a.id == PhotoId(2)),
            "cancelled neighbour 2 never delivers an answer or refusal: {answers:?}"
        );
        assert!(
            answers.iter().any(|a| a.id == PhotoId(3) && !a.prefetch),
            "photo 3 active preview landed: {answers:?}"
        );
        assert!(
            answers.iter().any(|a| a.id == PhotoId(4) && a.prefetch),
            "neighbour 4 preview prefetch landed warm: {answers:?}"
        );
        assert!(
            link.viewer_cached(PhotoId(4), ViewerTier::Preview).is_some(),
            "warm neighbour 4 preview is immediately available in cache on swipe"
        );
    }

    /// SL-J12 S6: plain viewing (grid, open at Preview, neighbour prefetch, swipe, pinch to Full)
    /// NEVER requests `/original` on the wire. A fake desktop server fails the test immediately if
    /// `/original` is ever touched.
    #[test]
    fn plain_viewing_never_requests_an_original() {
        use std::io::{Read as _, Write as _};
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::{Duration, Instant};

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("addr");
        let _ = listener.set_nonblocking(true);

        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let saw_original = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));

        let seen_s = Arc::clone(&seen);
        let orig_s = Arc::clone(&saw_original);
        let stop_s = Arc::clone(&stop);

        let server = std::thread::spawn(move || {
            let mut conns = Vec::new();
            while !stop_s.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let seen_c = Arc::clone(&seen_s);
                        let orig_c = Arc::clone(&orig_s);
                        let stop_c = Arc::clone(&stop_s);
                        conns.push(std::thread::spawn(move || {
                            let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
                            while !stop_c.load(Ordering::SeqCst) {
                                let mut head = Vec::new();
                                let mut byte = [0_u8; 1];
                                loop {
                                    if stop_c.load(Ordering::SeqCst) {
                                        return;
                                    }
                                    match stream.read(&mut byte) {
                                        Ok(0) => return,
                                        Ok(_) => {
                                            head.push(byte[0]);
                                            if head.ends_with(b"\r\n\r\n") {
                                                break;
                                            }
                                        }
                                        Err(e)
                                            if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut =>
                                        {
                                            continue;
                                        }
                                        Err(_) => return,
                                    }
                                }
                                let text = String::from_utf8_lossy(&head);
                                let path = text
                                    .lines()
                                    .next()
                                    .and_then(|line| line.split_whitespace().nth(1))
                                    .unwrap_or("")
                                    .to_owned();
                                seen_c.lock().expect("seen").push(path.clone());
                                if path.starts_with("/original") {
                                    orig_c.store(true, Ordering::SeqCst);
                                    panic!("plain viewing must NEVER request /original, saw: {path}");
                                }
                                let body = tiny_webp(42);
                                let reply = format!(
                                    "HTTP/1.1 200 OK\r\nContent-Type: image/webp\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",
                                    body.len()
                                );
                                if stream.write_all(reply.as_bytes()).is_err() || stream.write_all(&body).is_err() {
                                    return;
                                }
                                let _ = stream.flush();
                            }
                        }));
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
            for handle in conns {
                let _ = handle.join();
            }
        });

        let mut link = DesktopLink::open(&addr.ip().to_string(), addr.port(), "tok-plain", DEVICE);

        // 1. Grid fetch for photos 1..=3
        for idx in 1..=3_u64 {
            assert!(link.want_thumbnail_priority(PhotoId(idx), true, idx as usize - 1, false));
        }
        let mut grid_done = 0_usize;
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && grid_done < 3 {
            while link.poll_thumbnail().is_some() {
                grid_done += 1;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(grid_done, 3, "grid thumbnails landed");

        // 2. Open photo 1 at Preview (1024) + idle prefetch neighbour 2 (1024)
        assert!(link.read_viewer_tier(PhotoId(1), ViewerTier::Preview));
        link.prefetch_viewer_preview(PhotoId(2));
        let mut got = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && got.len() < 2 {
            while let Some(answer) = link.poll_viewer() {
                got.push((answer.id, answer.tier));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(got.contains(&(PhotoId(1), ViewerTier::Preview)));
        assert!(got.contains(&(PhotoId(2), ViewerTier::Preview)));

        // 3. Pinch/zoom on photo 1 -> requests Full (2048), NEVER /original
        assert!(link.read_viewer_tier(PhotoId(1), ViewerTier::Full));
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut got_full = false;
        while Instant::now() < deadline && !got_full {
            while let Some(answer) = link.poll_viewer() {
                if answer.id == PhotoId(1) && answer.tier == ViewerTier::Full {
                    got_full = true;
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(got_full, "pinch fetched Full (2048)");

        // 4. Swipe to warm photo 2 (cache hit) then swipe to photo 3 (Preview -> Full)
        link.swipe_viewer(PhotoId(2));
        assert!(link.viewer_cached(PhotoId(2), ViewerTier::Preview).is_some());
        link.swipe_viewer(PhotoId(3));
        assert!(link.read_viewer_tier(PhotoId(3), ViewerTier::Preview));
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut got_three = false;
        while Instant::now() < deadline && !got_three {
            while let Some(answer) = link.poll_viewer() {
                if answer.id == PhotoId(3) && answer.tier == ViewerTier::Preview {
                    got_three = true;
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(got_three, "swiped photo 3 fetched Preview");
        link.cancel_viewer();

        stop.store(true, Ordering::SeqCst);
        server.join().expect("server exits cleanly without panicking on /original");

        assert!(!saw_original.load(Ordering::SeqCst), "plain viewing NEVER touched /original");
        let paths = seen.lock().expect("seen").clone();
        assert!(!paths.is_empty(), "real wire requests were made");
        assert!(
            paths.iter().all(|path| path.starts_with("/thumb/") && !path.contains("original")),
            "every plain-viewing request went to /thumb/<id>/<edge>, never /original: {paths:?}"
        );
        assert!(paths.contains(&format!("/thumb/1/{PREVIEW_EDGE}")));
        assert!(paths.contains(&format!("/thumb/2/{PREVIEW_EDGE}")));
        assert!(paths.contains(&format!("/thumb/1/{FULL_EDGE}")));
        assert!(paths.contains(&format!("/thumb/3/{PREVIEW_EDGE}")));
    }

    /// SL-J12 S6: the replaceable `OriginalDownloader` seam reports progress, honours mid-transfer
    /// cancellation, decodes supported originals on a worker thread, falls back to `Full` on
    /// unsupported formats, and never leaves temporary files behind.
    #[test]
    fn view_original_streams_progress_cancels_and_falls_back_to_full_on_unsupported_format() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::{Duration, Instant};

        enum Mode {
            BlockUntilCancel,
            WritePayload(Vec<u8>),
        }

        struct FakeDownloader {
            mode: Mode,
            started: Arc<AtomicBool>,
            aborted: Arc<AtomicBool>,
        }

        impl OriginalDownloader for FakeDownloader {
            fn download(&self, _id: PhotoId, dest: &Path, abort: &Abort, on_progress: &mut dyn FnMut(u64, u64)) -> Result<u64, String> {
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                self.started.store(true, Ordering::SeqCst);
                match &self.mode {
                    Mode::BlockUntilCancel => {
                        on_progress(512, 2048);
                        while !abort.is_tripped() {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        self.aborted.store(true, Ordering::SeqCst);
                        Err("cancelled".to_owned())
                    }
                    Mode::WritePayload(bytes) => {
                        let total = bytes.len() as u64;
                        on_progress(total / 2, total);
                        std::fs::write(dest, bytes).map_err(|e| e.to_string())?;
                        on_progress(total, total);
                        Ok(total)
                    }
                }
            }
        }

        let temp_dir = std::env::temp_dir().join(format!("sortlens-mobile-s6-orig-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);

        // 1. Mid-transfer progress + cooperative cancel.
        let started = Arc::new(AtomicBool::new(false));
        let aborted = Arc::new(AtomicBool::new(false));
        let mut link = DesktopLink::open("127.0.0.1", 1, "tok-orig", DEVICE).with_original_downloader(Arc::new(FakeDownloader {
            mode: Mode::BlockUntilCancel,
            started: Arc::clone(&started),
            aborted: Arc::clone(&aborted),
        }));
        assert!(link.view_original(PhotoId(1), "IMG_0001.jpg", 2048, &temp_dir));
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && !started.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && link.original_progress().is_none_or(|progress| progress.done == 0) {
            std::thread::sleep(Duration::from_millis(2));
        }
        let progress = link.original_progress().expect("progress reported");
        assert_eq!(
            progress,
            OriginalProgress {
                id: PhotoId(1),
                done: 512,
                total: 2048
            }
        );
        assert_eq!(link.cancel_original(), Some(PhotoId(1)));
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && !aborted.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(aborted.load(Ordering::SeqCst), "cancel tripped Abort inside downloader");

        // 2. Supported original decodes natively and deletes its temporary file.
        let mut link = DesktopLink::open("127.0.0.1", 1, "tok-orig", DEVICE).with_original_downloader(Arc::new(FakeDownloader {
            mode: Mode::WritePayload(tiny_webp(88)),
            started: Arc::new(AtomicBool::new(false)),
            aborted: Arc::new(AtomicBool::new(false)),
        }));
        assert!(link.view_original(PhotoId(2), "IMG_0002.webp", 64, &temp_dir));
        let mut outcome = None;
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Some(ans) = link.poll_original() {
                outcome = Some(ans);
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        match outcome.expect("original decoded") {
            OriginalOutcome::Decoded { id, picture } => {
                assert_eq!(id, PhotoId(2));
                assert!(picture.is_consistent());
            }
            other => panic!("expected Decoded, got {other:?}"),
        }

        // 3. Unsupported original format falls back cleanly to Full and deletes its temp file.
        let mut link = DesktopLink::open("127.0.0.1", 1, "tok-orig", DEVICE).with_original_downloader(Arc::new(FakeDownloader {
            mode: Mode::WritePayload(b"not-a-decodable-raw-file".to_vec()),
            started: Arc::new(AtomicBool::new(false)),
            aborted: Arc::new(AtomicBool::new(false)),
        }));
        assert!(link.view_original(PhotoId(3), "DSC_0003.cr3", 24, &temp_dir));
        let mut fallback = None;
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Some(ans) = link.poll_original() {
                fallback = Some(ans);
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        match fallback.expect("fallback outcome") {
            OriginalOutcome::FallbackToFull { id, reason } => {
                assert_eq!(id, PhotoId(3));
                assert!(!reason.is_empty());
            }
            other => panic!("expected FallbackToFull, got {other:?}"),
        }

        let leftover: Vec<_> = std::fs::read_dir(&temp_dir)
            .expect("temp dir exists")
            .filter_map(Result::ok)
            .collect();
        assert!(leftover.is_empty(), "all temporary original files were cleaned up: {leftover:?}");
        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
