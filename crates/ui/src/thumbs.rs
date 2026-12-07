//! Texture cache for the grid.
//!
//! The engine hands us photos; this module turns their files into GPU textures without blocking
//! the frame. Requests go to [`sortlens_thumbs::Service`], results come back through `poll`, and
//! a bounded texture map keeps the working set to what the user is looking at.

use egui::{ColorImage, TextureHandle, TextureOptions};
use sortlens_core::PhotoId;
use sortlens_engine::Photo;
use sortlens_thumbs::{Cache, Service, Urgency};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;

/// Size the grid asks for.
pub const GRID_SIZE: u32 = sortlens_thumbs::GRID;
/// Size the detail view will ask for.
pub const DETAIL_SIZE: u32 = sortlens_thumbs::DETAIL;

/// Duration in seconds over which a real thumbnail cross-fades in over its 8×8 hint (SL-J12 S5).
pub const HINT_CROSSFADE_SECS: f64 = 0.120;

/// Maximum number of 8×8 hint textures kept uploaded on the GPU at once (~512 KiB at 256 B each).
const MAX_HINT_TEXTURES: usize = 2048;

/// The smallest request that is a preview of the whole photograph rather than a grid cell.
///
/// It decides whether a request goes to the front of the queue: a 1600 or 2000 px decode is one
/// somebody is waiting to see, a 128 px cell is one that is already on screen.
const PREVIEW_SIZE: u32 = 512;

/// The smallest tier that is a preview rather than a grid cell, made public so a host that carries
/// the pictures over its own wire can tell which of its routes a painted cell needs (SL-J11.4).
pub const PREVIEW_TIER_FLOOR: u32 = PREVIEW_SIZE;

/// How many cells a remote library is asked for at once, at most.
///
/// Bounded like every other queue here: a person who scrolls faster than the wire answers leaves a
/// backlog, not a list that grows with every frame they paint.
const REMOTE_WANTED: usize = 512;

/// Why a cell has no picture when the computer refused to send it.
///
/// The badge is the one a file this phone cannot read gets; the sentence is what a diagnostic and
/// the hover read. It is written here because no decoder produced it.
const REMOTE_REFUSED: &str = "the computer did not send this picture";

/// How many textures stay resident at most.
///
/// A count alone cannot police this cache: the grid's 128 px tier is 64 KiB, and the detail view's
/// 2000 px preview is 12 MiB, so 900 of the former is 56 MiB while 900 of the latter is 10.7 GiB.
/// Culling a library asks for the 2000 px tier once per photo and prefetches the next at 1600 px, so
/// the count bound alone let a long session grow without bound. [`MAX_TEXTURE_BYTES`] is the real
/// bound; this one still applies to a screen of tiny tiers, which is the case it was written for.
const MAX_TEXTURES: usize = 900;

/// How many bytes of decoded texture stay resident.
///
/// Sixteen previews at the detail view's 2000 px tier, or several screens of grid tiers: enough to hold
/// the page the user is on and the neighbours a prefetch has already decoded, without holding the whole
/// session. The newest texture is never evicted, even when it alone is over budget, because the frame
/// that asked for it is about to paint it.
const MAX_TEXTURE_BYTES: usize = 192 * 1024 * 1024;

/// The bytes a resident texture costs, RGBA8 at four bytes a pixel.
fn texture_bytes(texture: &TextureHandle) -> usize {
    let [width, height] = texture.size();
    width.saturating_mul(height).saturating_mul(4)
}

/// Which resident tier to paint while the wanted one is still decoding.
///
/// The rule is: exactly the wanted size, else the largest resident size below it, else the smallest above it
/// (painting a bigger picture into a smaller hole is sharp, merely wasteful — never wrong). `None` when nothing
/// for this photo is resident, because an empty rectangle is not a blur: a placeholder that says what it is
/// beats a smear that pretends to be the photo.
///
/// Pure, and separate from the texture map, so the choice can be tested without a GPU.
pub fn blur_tier(resident: &[(u64, u32)], key: u64, wanted: u32) -> Option<u32> {
    let sizes = resident.iter().filter(|(k, _)| *k == key).map(|(_, size)| *size);
    let mut below: Option<u32> = None;
    let mut above: Option<u32> = None;
    for size in sizes {
        if size == wanted {
            return Some(size);
        }
        if size < wanted && below.is_none_or(|best| size > best) {
            below = Some(size);
        }
        if size > wanted && above.is_none_or(|best| size < best) {
            above = Some(size);
        }
    }
    below.or(above)
}

/// One picture a cell asked a remote library for and the answer has not arrived yet.
///
/// The host carries it over its own wire: `id` says which photograph in that library, `key` says
/// which catalogue key its tier is kept under, `size` says how large the cell painted it, and
/// `visible` distinguishes a cell painted on screen from a prefetch ahead of the viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoteWant {
    /// The photograph in the remote library.
    pub id: PhotoId,
    /// The key the answer is kept under, whatever the wire calls the picture.
    pub key: u64,
    /// The tier the cell asked for.
    pub size: u32,
    /// Whether the cell was painted on screen (`true`) or prefetched (`false`).
    pub visible: bool,
}

/// What a grid cell paints on the current frame (SL-J12 S5).
#[derive(Clone)]
pub enum CellPaint {
    /// The real thumbnail is resident and any cross-fade has completed.
    Ready(TextureHandle),
    /// The real thumbnail just landed over a painted 8×8 hint and is cross-fading in (`alpha` in `0.0..=1.0`).
    Crossfade {
        /// The stretched 8×8 RGB hint sitting underneath.
        hint: TextureHandle,
        /// The incoming real thumbnail fading in on top.
        texture: TextureHandle,
        /// Blend factor for `texture` in `0.0..=1.0`.
        alpha: f32,
    },
    /// The real thumbnail is absent; paint the stretched 8×8 RGB hint immediately.
    Hint(TextureHandle),
    /// Neither a real thumbnail nor a hint is available yet.
    Placeholder,
}

/// Decoded thumbnails, keyed by content and size.
pub struct Thumbnails {
    service: Service,
    /// The folder a tier is kept in. A remote library's answers are written here, beside its
    /// catalogue, which is what makes the second launch free.
    cache: Cache,
    /// Whether the pictures belong to another machine's library: there is no file here to decode,
    /// so a painted cell becomes an ask the host carries over the wire.
    remote: bool,
    /// The largest tier the wire's picture route serves, for a remote library (SL-J11.4).
    remote_max: u32,
    /// The cells asked for that have not been answered yet, oldest first.
    wanted: VecDeque<RemoteWant>,
    /// Remote grid cells painted during the current frame, in painted order (SL-J12 S3).
    frame_visible: Vec<PhotoId>,
    textures: HashMap<(u64, u32), TextureHandle>,
    /// Oldest first, so the front is the texture to drop when the cache is full.
    order: VecDeque<(u64, u32)>,
    /// What the resident textures cost, kept as they come and go rather than summed every frame.
    bytes: usize,
    /// The byte bound, a field so a test can set a budget small enough to bite inside a few inserts.
    budget: usize,
    failed: HashMap<u64, String>,
    histograms: HashMap<u64, sortlens_thumbs::Histogram>,
    /// The tiers asked for from the mirror's folder, with the photograph the wire names them by
    /// and whether the cell was on screen, so a kept copy that no longer reads can become a wire
    /// ask instead of a badge.
    read_back: HashMap<(u64, u32), (PhotoId, bool)>,
    /// Registered base64 8×8 RGB hints keyed by `photo.key` (SL-J12 S5).
    hint_strings: HashMap<u64, String>,
    /// Uploaded 8×8 hint textures (`TextureOptions::LINEAR`), keyed by `photo.key`.
    hint_textures: HashMap<u64, TextureHandle>,
    /// Eviction order for [`Self::hint_textures`], oldest first.
    hint_order: VecDeque<u64>,
    /// Content keys whose hint failed decoding so malformed strings are not re-parsed each frame.
    invalid_hints: HashSet<u64>,
    /// Active hint-to-thumbnail cross-fades, storing the egui frame timestamp (`Some(t0)`) once
    /// the first cross-fade frame paints, or `None` while waiting for that first paint frame.
    crossfade: HashMap<(u64, u32), Option<f64>>,
}

impl Thumbnails {
    /// Start the decode workers, caching under `cache_dir`.
    pub fn new(cache_dir: PathBuf) -> Self {
        let cache = Cache::new(cache_dir);
        Self {
            service: Service::new(cache.clone(), 2),
            cache,
            remote: false,
            remote_max: u32::MAX,
            wanted: VecDeque::new(),
            frame_visible: Vec::new(),
            textures: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            budget: MAX_TEXTURE_BYTES,
            failed: HashMap::new(),
            histograms: HashMap::new(),
            read_back: HashMap::new(),
            hint_strings: HashMap::new(),
            hint_textures: HashMap::new(),
            hint_order: VecDeque::new(),
            invalid_hints: HashSet::new(),
            crossfade: HashMap::new(),
        }
    }

    /// The same, for a library that lives on another machine (SL-J11.4).
    ///
    /// The rows are the computer's mirrored catalogue and their files are not here, so every tier a
    /// cell asks for is recorded for the host to fetch over the paired wire, and an answer is written
    /// into this cache's own folder — the mirror keeps its pictures apart from this phone's library —
    /// which is also where the file the viewer has already paid for is kept. Nothing is decoded here,
    /// and a picture that has not arrived yet is not recorded as one that cannot be made.
    ///
    /// The folder is written and read back on the next launch: a tier that is on disk is decoded by
    /// the workers, off the frame, so the launch after a sync paints what the last one paid for
    /// without asking the wire again.
    ///
    /// `wire_edge` is the largest edge that machine's picture route serves. The shell asks its own
    /// 2000 px preview of every library; the route serves at most 1024, so the edge is the top tier
    /// this cache can hold and a larger ask is the edge's picture rather than a refusal — or worse,
    /// a 1024 file kept under a 2000 px name.
    pub fn remote(cache_dir: PathBuf, wire_edge: u32) -> Self {
        let mut thumbs = Self::new(cache_dir);
        thumbs.remote = true;
        thumbs.remote_max = wire_edge.max(1);
        thumbs
    }

    /// The same, with an explicit queue bound.
    ///
    /// Only a test has a reason to say so: it is the only way to make a bound of four thousand requests bite
    /// inside a few frames, and a bound nobody has seen bite is a bound nobody has checked.
    pub fn with_queue_bound(cache_dir: PathBuf, workers: usize, capacity: usize) -> Self {
        let cache = Cache::new(cache_dir);
        Self {
            service: Service::with_capacity(cache.clone(), workers, capacity),
            cache,
            remote: false,
            remote_max: u32::MAX,
            wanted: VecDeque::new(),
            frame_visible: Vec::new(),
            textures: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            budget: MAX_TEXTURE_BYTES,
            failed: HashMap::new(),
            histograms: HashMap::new(),
            read_back: HashMap::new(),
            hint_strings: HashMap::new(),
            hint_textures: HashMap::new(),
            hint_order: VecDeque::new(),
            invalid_hints: HashSet::new(),
            crossfade: HashMap::new(),
        }
    }

    /// The tier this cache can actually hold for a requested size.
    ///
    /// A local library decodes whatever it is asked for. The computer's picture route serves at
    /// most its own largest edge, so a remote cache treats that edge as its top tier: the viewer's
    /// 2000 px ask is the edge's picture, filed under the edge, rather than a file the folder names
    /// 2000 while it holds 1024.
    fn tier(&self, size: u32) -> u32 {
        if self.remote { size.min(self.remote_max) } else { size }
    }

    /// Whether this cache holds another machine's library.
    pub fn is_remote(&self) -> bool {
        self.remote
    }

    /// The folder the tiers are kept in, so a host can bound it in bytes.
    pub fn cache(&self) -> &Cache {
        &self.cache
    }

    /// Take the cells the remote library has not answered, visible cells first and then prefetch
    /// cells, at most `max` of them.
    pub fn take_remote_wants(&mut self, max: usize) -> Vec<RemoteWant> {
        let mut taken = Vec::with_capacity(max.min(self.wanted.len()));
        let mut remaining = VecDeque::with_capacity(self.wanted.len());
        let mut deferred = VecDeque::new();
        for want in self.wanted.drain(..) {
            if want.visible && taken.len() < max {
                taken.push(want);
            } else if want.visible {
                remaining.push_back(want);
            } else {
                deferred.push_back(want);
            }
        }
        for want in deferred {
            if taken.len() < max {
                taken.push(want);
            } else {
                remaining.push_back(want);
            }
        }
        self.wanted = remaining;
        taken
    }

    /// Take the remote grid cells painted during the last frame, in painted order, clearing the
    /// list for the frame that follows (SL-J12 S3).
    pub fn take_visible_remote(&mut self) -> Vec<PhotoId> {
        std::mem::take(&mut self.frame_visible)
    }

    /// Look up a resident texture handle by content key and requested tier, if already uploaded.
    #[must_use]
    pub fn texture(&self, key: u64, size: u32) -> Option<TextureHandle> {
        let size = self.tier(size);
        self.textures.get(&(key, size)).cloned()
    }

    /// Keep the picture a remote library sent: painted on the next frame, and in the folder for the
    /// launch after this one.
    ///
    /// The viewer's bars for this library are measured here too, from the pixels in hand: the
    /// catalogue's files are on the other machine, so this answer is the only place the pixels of
    /// this photograph will ever be. Counting them now is the difference between a histogram and a
    /// sheet that says there is no preview to measure.
    ///
    /// Returns whether the folder took the copy. A folder that cannot be written still paints the
    /// picture — the answer is in hand, and dropping it would only make the cell ask again.
    pub fn put_remote(&mut self, ctx: &egui::Context, key: u64, size: u32, thumbnail: &sortlens_thumbs::Thumbnail) -> bool {
        let size = self.tier(size);
        if !thumbnail.is_consistent() {
            return false;
        }
        self.histograms.insert(key, sortlens_thumbs::Histogram::from_thumbnail(thumbnail));
        let kept = self.cache.put(key, size, thumbnail).is_ok();
        self.failed.remove(&key);
        let image = ColorImage::from_rgba_unmultiplied([thumbnail.width as usize, thumbnail.height as usize], &thumbnail.rgba);
        let handle = ctx.load_texture(format!("remote-thumb-{key}-{size}"), image, TextureOptions::LINEAR);
        self.keep((key, size), handle);
        kept
    }

    /// Record that the remote library will not send a picture, so the cell says so and stops asking.
    pub fn remote_refused(&mut self, key: u64) {
        self.failed.insert(key, REMOTE_REFUSED.to_owned());
    }

    /// Give back every texture this cache painted, keeping the folder.
    ///
    /// A switch to the other library asks this of the cache it leaves: the folder survives, so a
    /// return to this library is a file read, but the memory its pictures held goes back to the phone.
    pub fn drop_textures(&mut self) {
        self.textures.clear();
        self.order.clear();
        self.bytes = 0;
        self.histograms.clear();
        self.frame_visible.clear();
        self.hint_textures.clear();
        self.hint_order.clear();
        self.crossfade.clear();
    }

    /// Register one base64 8×8 RGB hint for `key` so a cell can paint it before thumbnail bytes arrive.
    pub fn register_hint(&mut self, key: u64, hint: &str) {
        if hint.len() != sortlens_thumbs::hint::HINT_BASE64_LEN {
            return;
        }
        self.invalid_hints.remove(&key);
        self.hint_strings.insert(key, hint.to_owned());
    }

    /// Register any 8×8 RGB hints carried by `photos` (for instance from the offline mirror on launch).
    pub fn register_hints<'a>(&mut self, photos: impl IntoIterator<Item = &'a Photo>) {
        for photo in photos {
            if let Some(hint) = photo.hint.as_deref() {
                self.register_hint(photo.key, hint);
            }
        }
    }

    /// Decode and upload the 8×8 RGB hint texture for `key` using [`TextureOptions::LINEAR`], if available.
    pub fn hint_texture(&mut self, ctx: &egui::Context, key: u64, inline_hint: Option<&str>) -> Option<TextureHandle> {
        if let Some(texture) = self.hint_textures.get(&key) {
            return Some(texture.clone());
        }
        if self.invalid_hints.contains(&key) {
            return None;
        }
        let encoded = inline_hint.or_else(|| self.hint_strings.get(&key).map(String::as_str))?;
        let Some(thumb) = sortlens_thumbs::hint::decode_to_rgba(encoded) else {
            self.invalid_hints.insert(key);
            return None;
        };
        let image = ColorImage::from_rgba_unmultiplied([thumb.width as usize, thumb.height as usize], &thumb.rgba);
        let handle = ctx.load_texture(format!("hint-{key}"), image, TextureOptions::LINEAR);
        self.keep_hint(key, handle.clone());
        Some(handle)
    }

    fn keep_hint(&mut self, key: u64, texture: TextureHandle) {
        if self.hint_textures.insert(key, texture).is_some() {
            self.hint_order.retain(|existing| *existing != key);
        }
        self.hint_order.push_back(key);
        while self.hint_order.len() > MAX_HINT_TEXTURES {
            if let Some(oldest) = self.hint_order.pop_front() {
                self.hint_textures.remove(&oldest);
            }
        }
    }

    /// Resolve what a grid cell should paint on this frame: its 8×8 hint while absent, a ~120 ms
    /// cross-fade when the real thumbnail lands over a painted hint, or the real thumbnail directly.
    pub fn cell_paint(&mut self, ctx: &egui::Context, photo: &Photo, size: u32) -> CellPaint {
        let tier = self.tier(size);
        let texture = self.get(ctx, photo, size).cloned();
        let Some(texture) = texture else {
            return match self.hint_texture(ctx, photo.key, photo.hint.as_deref()) {
                Some(hint) => CellPaint::Hint(hint),
                None => CellPaint::Placeholder,
            };
        };
        let key = (photo.key, tier);
        if !self.crossfade.contains_key(&key) {
            return CellPaint::Ready(texture);
        }
        let Some(hint) = self.hint_texture(ctx, photo.key, photo.hint.as_deref()) else {
            self.crossfade.remove(&key);
            return CellPaint::Ready(texture);
        };
        let now = ctx.input(|input| input.time);
        let start = self.crossfade.get_mut(&key).map(|slot| *slot.get_or_insert(now)).unwrap_or(now);
        let elapsed = (now - start).max(0.0);
        if elapsed < HINT_CROSSFADE_SECS {
            let alpha = (elapsed / HINT_CROSSFADE_SECS) as f32;
            ctx.request_repaint();
            CellPaint::Crossfade { hint, texture, alpha }
        } else {
            self.crossfade.remove(&key);
            CellPaint::Ready(texture)
        }
    }

    /// How much decode work is waiting, and how much was refused, for the activity stack and for tests.
    pub fn queued(&self) -> usize {
        self.service.queued()
    }

    /// How many requests have been refused because the queue was full of work at least as urgent.
    pub fn dropped(&self) -> u64 {
        self.service.dropped()
    }

    /// Number of textures currently resident, for diagnostics.
    pub fn resident(&self) -> usize {
        self.textures.len()
    }

    /// The texture for a photo at a given size, requesting it if needed.
    pub fn get(&mut self, ctx: &egui::Context, photo: &Photo, size: u32) -> Option<&TextureHandle> {
        let size = self.tier(size);
        if self.remote && size < PREVIEW_SIZE && !self.frame_visible.contains(&photo.id) {
            self.frame_visible.push(photo.id);
        }
        let key = (photo.key, size);
        if self.textures.contains_key(&key) {
            return self.textures.get(&key);
        }
        if !self.failed.contains_key(&photo.key) {
            if self.remote {
                // A tier the last launch kept is read from the mirror's folder by a worker; only a
                // tier the folder does not hold becomes an ask on the wire, and the answer to that
                // ask is painted when it lands.
                let urgency = if size >= PREVIEW_SIZE {
                    Urgency::Focused
                } else {
                    Urgency::OnScreen
                };
                if !self.read_kept(photo, size, urgency, true) {
                    self.want(photo, size, true);
                }
                ctx.request_repaint();
                return None;
            }
            // A preview is the one decode somebody is waiting for: it goes to the front of the queue,
            // ahead of the grid cells that are already painted at 128 px.
            let urgency = if size >= PREVIEW_SIZE {
                Urgency::Focused
            } else {
                Urgency::OnScreen
            };
            let _ = self.service.request_with(photo.key, PathBuf::from(photo.path()), size, urgency);
            // The window paints on demand, and this request was made *after* this frame's `poll`:
            // without a repaint asked for here, the frame ends, the window sleeps, and the decode
            // lands in a window that never paints it. That was the freeze — a photograph that only
            // appeared once the mouse moved.
            ctx.request_repaint();
        }
        None
    }

    /// The sharp texture for a photo if it is ready, otherwise the best tier that is — a blur-up.
    ///
    /// Returns the texture and the size it was actually decoded at, so the caller can say whether what it is
    /// painting is the real thing. Asking for a big tier (the detail view's 1600) waits on a full decode; the
    /// 128 tier the grid already made is in memory, and painting it scaled is the difference between a soft
    /// photograph and a "Loading preview…" line for a second.
    pub fn sharp_or_blur(&mut self, ctx: &egui::Context, photo: &Photo, size: u32) -> Option<(TextureHandle, u32)> {
        let size = self.tier(size);
        if let Some(texture) = self.textures.get(&(photo.key, size)) {
            return Some((texture.clone(), size));
        }
        // Ask for the sharp one whether or not a blur is resident: the blur is a bridge, not an answer.
        let resident: Vec<(u64, u32)> = self.textures.keys().copied().collect();
        let blur = blur_tier(&resident, photo.key, size);
        self.get(ctx, photo, size);
        blur.and_then(|tier| self.textures.get(&(photo.key, tier)).map(|texture| (texture.clone(), tier)))
    }

    /// Ask a decode worker for a tier the mirror's folder already holds.
    ///
    /// The service answers from the cache before it touches a path, so a kept picture costs one stat
    /// on the frame and a file read on a worker: the launch after a sync paints what the last one
    /// paid for instead of asking the computer for it again. Answers whether the folder held the
    /// tier; `false` leaves the wire as the only place the picture can come from.
    fn read_kept(&mut self, photo: &Photo, size: u32, urgency: Urgency, visible: bool) -> bool {
        let path = self.cache.path(photo.key, size);
        if !path.is_file() {
            return false;
        }
        if self.service.request_with(photo.key, path, size, urgency) {
            self.read_back.insert((photo.key, size), (photo.id, visible));
        }
        true
    }

    /// Remember one painted or prefetched cell's ask for a remote library, once.
    fn want(&mut self, photo: &Photo, size: u32, visible: bool) {
        self.want_id(photo.id, photo.key, size, visible);
    }

    /// The same, for a photograph the shell knows by id: a read from the mirror's folder that failed
    /// remembers the id so the wire can still be asked for it on the next frame.
    fn want_id(&mut self, id: PhotoId, key: u64, size: u32, visible: bool) {
        if let Some(pos) = self
            .wanted
            .iter()
            .position(|want| want.id == id && want.key == key && want.size == size)
        {
            if visible && !self.wanted[pos].visible {
                self.wanted.remove(pos);
                self.wanted.push_back(RemoteWant {
                    id,
                    key,
                    size,
                    visible: true,
                });
            }
            return;
        }
        if self.wanted.len() >= REMOTE_WANTED {
            if let Some(index) = self.wanted.iter().position(|want| !want.visible) {
                self.wanted.remove(index);
            } else {
                self.wanted.pop_front();
            }
        }
        self.wanted.push_back(RemoteWant { id, key, size, visible });
    }

    /// Ask for a thumbnail that is not on screen yet, at the "nearly visible" urgency.
    ///
    /// The detail view asks for the next photo with this, so arrowing forward finds it already decoded while a
    /// library-wide pass waits behind it. A refusal at the queue bound is not an error and need not be
    /// reported: the caller asks again when the photo is actually shown.
    pub fn prefetch(&mut self, photo: &Photo, size: u32) {
        let size = self.tier(size);
        if self.textures.contains_key(&(photo.key, size)) || self.failed.contains_key(&photo.key) {
            return;
        }
        if self.remote {
            // Nearly visible on the other machine too: a kept copy is decoded by a worker, and only
            // a tier the folder does not hold joins the bounded queue the host carries over the wire.
            if !self.read_kept(photo, size, Urgency::Nearby, false) {
                self.want(photo, size, false);
            }
            return;
        }
        let _ = self
            .service
            .request_with(photo.key, PathBuf::from(photo.path()), size, Urgency::Nearby);
    }

    /// How many decodes are waiting, and how many were refused at the bound — for diagnostics and for tests
    /// that want to prove the grid does not enqueue a whole library.
    pub fn queue(&self) -> (usize, u64) {
        (self.service.queued(), self.service.dropped())
    }

    /// Luminance histogram for a photo, or `None` while the decode that measures it is still running.
    ///
    /// Measuring needs pixels, and pixels have to be decoded: doing that here put a full file decode
    /// on the thread that paints, on the first frame of every photograph the detail view opened — 200 ms
    /// of frozen frame in a release build and seconds in a development one, which is what "opening an
    /// image freezes" was. Instead the ask goes to a worker as the smallest tier, where a cached 128 px
    /// copy is a file read and the histogram comes back with it on the next poll.
    pub fn histogram(&mut self, ctx: &egui::Context, photo: &Photo) -> Option<&sortlens_thumbs::Histogram> {
        if let Some(histogram) = self.histograms.get(&photo.key) {
            return Some(histogram);
        }
        if self.remote {
            // A remote library's pixels are not here to measure: the bars arrive with the picture,
            // counted by `put_remote` as it is filed, and asking the wire for a second read of the
            // same photograph to count it would be a round trip for bytes already in hand.
            return None;
        }
        if !self.failed.contains_key(&photo.key) {
            // The smallest tier is enough: 64 bins over a 128 px copy are the same bars as over the
            // file itself, and the copy is usually already in the disk cache because the grid made it.
            let _ = self
                .service
                .request_with(photo.key, PathBuf::from(photo.path()), GRID_SIZE, Urgency::Focused);
            // As in `get`: the ask was made while painting, so this frame has to be followed by one
            // that can paint the answer.
            ctx.request_repaint();
        }
        None
    }

    /// Whether a histogram this photo needs has been asked for and not yet arrived.
    ///
    /// A view uses it to say nothing rather than "No preview to measure" during the frame or two between
    /// the ask and the answer: the photo does have a preview, it is simply still being measured. A remote
    /// library's answer is a wire read rather than a decode, so there the wait lasts until the picture
    /// lands or the computer refuses it, whichever comes first.
    pub fn histogram_pending(&self, photo: &Photo) -> bool {
        if self.histograms.contains_key(&photo.key) {
            return false;
        }
        if self.remote {
            // The bar's pixels arrive with the picture, and a refusal is an answer of its own: while
            // the wire may still send it, the sheet waits instead of measuring a picture it has not
            // got, and a picture it will not send is the note rather than a wait with no end.
            return !self.failed.contains_key(&photo.key);
        }
        self.service.is_pending(photo.key, GRID_SIZE)
    }

    /// Upload everything that finished decoding.
    pub fn poll(&mut self, ctx: &egui::Context) -> usize {
        let loaded = self.service.poll();
        let count = loaded.len();
        for item in loaded {
            let read_back = self.read_back.remove(&(item.key, item.size));
            let Some(thumbnail) = item.thumbnail else {
                if let Some((id, visible)) = read_back {
                    // The folder's copy went away between the stat and the read, or the file is not
                    // a picture any more. Drop it and let the next frame ask the wire: neither is a
                    // refusal from the computer, so neither becomes the cell's badge.
                    let _ = std::fs::remove_file(self.cache.path(item.key, item.size));
                    self.want_id(id, item.key, item.size, visible);
                    ctx.request_repaint();
                } else if let Some(error) = item.error {
                    self.failed.insert(item.key, error);
                }
                continue;
            };
            if let Some(histogram) = item.histogram {
                self.histograms.insert(item.key, histogram);
            }
            if self.textures.contains_key(&(item.key, item.size)) {
                // A tier already resident: it was asked for its histogram, not to be painted again.
                continue;
            }
            let image = ColorImage::from_rgba_unmultiplied([thumbnail.width as usize, thumbnail.height as usize], &thumbnail.rgba);
            let handle = ctx.load_texture(format!("thumb-{}-{}", item.key, item.size), image, TextureOptions::LINEAR);
            self.keep((item.key, item.size), handle);
        }
        // Ask for another frame whenever a decode is still out there, not only when one arrived.
        // The window paints on demand: a frame that ends with work outstanding and no repaint
        // requested goes to sleep, and the preview it was waiting for lands in a window nobody
        // paints — the detail view then shows a blur until the next mouse move. Frames are cheap
        // (1-3 ms here); a preview that appears on its own is the whole point of decoding off the
        // frame's thread.
        if count > 0 || self.service.outstanding() > 0 || self.service.queued() > 0 {
            ctx.request_repaint();
        }
        count
    }

    /// Make a decoded texture resident, dropping the oldest until the cache fits both bounds.
    ///
    /// The newest entry is always kept, even when it alone is over the byte budget: the frame that asked
    /// for it is about to paint it, and evicting it on arrival would decode it again the next frame.
    fn keep(&mut self, key: (u64, u32), texture: TextureHandle) {
        let added = texture_bytes(&texture);
        let was_resident = self.textures.contains_key(&key);
        if let Some(previous) = self.textures.insert(key, texture) {
            // A re-decode of a tier already resident: its old cost and old place both have to go, or the
            // stale place would later evict the entry that replaced it.
            self.bytes = self.bytes.saturating_sub(texture_bytes(&previous));
            self.order.retain(|resident| *resident != key);
        } else if !was_resident && self.hint_textures.contains_key(&key.0) {
            // A real thumbnail just arrived for a cell that has already painted its 8×8 hint:
            // cross-fade over `HINT_CROSSFADE_SECS` starting on the next painted frame.
            self.crossfade.insert(key, None);
        }
        self.bytes += added;
        self.order.push_back(key);
        while self.order.len() > MAX_TEXTURES || (self.bytes > self.budget && self.order.len() > 1) {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(dropped) = self.textures.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(texture_bytes(&dropped));
                self.crossfade.remove(&oldest);
            }
        }
    }

    /// Why a photo has no thumbnail, if it failed.
    pub fn failure(&self, key: u64) -> Option<&str> {
        self.failed.get(&key).map(String::as_str)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    /// The blur-up picks the largest tier below the wanted one, and never a tier belonging to another photo.
    #[test]
    fn a_blur_up_picks_the_best_resident_tier() {
        let resident = vec![(7_u64, 128_u32), (7, 384), (8, 1024)];
        // Nothing for this photo: no blur, because an empty rectangle is not a blur.
        assert_eq!(blur_tier(&resident, 9, 1600), None);
        // No larger tier than 384: the largest below wins, which is the sharpest thing available.
        assert_eq!(blur_tier(&resident, 7, 1600), Some(384));
        // Exactly what was wanted, even when other tiers exist.
        assert_eq!(blur_tier(&resident, 7, 384), Some(384));
        // A tier below the request: still the best below.
        assert_eq!(blur_tier(&resident, 7, 1024), Some(384));
        // Only a bigger tier resident (the detail view zoomed back out): painting it down is sharp, not wrong.
        assert_eq!(blur_tier(&[(7_u64, 1600_u32)], 7, 128), Some(1600));
        // And another photo's tier is never borrowed.
        assert_eq!(blur_tier(&resident, 8, 1600), Some(1024));
    }

    /// Blur-up end to end: once a grid-sized tier is decoded, the detail view's big request paints that
    /// instead of waiting for the full decode.
    #[test]
    fn the_detail_view_paints_the_grid_tier_while_the_big_one_decodes() {
        let dir = std::env::temp_dir().join(format!("sortlens-blurup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let fixture = sortlens_testkit::Fixture::new("blurup");
        let path = fixture.jpeg("IMG_0001.jpg", [90, 140, 200], 96, 64);
        let photo = photo_for(&path);

        let ctx = egui::Context::default();
        // A separate instance with an empty texture map: the "nothing resident" case, without waiting on a
        // decode that would make the next assertion a race against a worker thread.
        let mut nothing = Thumbnails::new(dir.join("empty-cache"));
        assert!(
            nothing.sharp_or_blur(&ctx, &photo, 1600).is_none(),
            "nothing resident yet, so no blur: the placeholder is honest"
        );
        let mut thumbs = Thumbnails::new(dir.join("cache"));
        // The grid asks for its tier; wait for the real decoder to finish it.
        thumbs.get(&ctx, &photo, 128);
        for _ in 0..800 {
            if thumbs.poll(&ctx) > 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(thumbs.resident() >= 1, "the grid tier is now a texture");
        let (texture, tier) = thumbs.sharp_or_blur(&ctx, &photo, 1600).expect("the grid tier stands in");
        assert_eq!(tier, 128, "a 128 tier was painted where 1600 was asked for");
        assert!(texture.size()[0] <= 128, "and it is genuinely the small one");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Opening a photograph must not decode the file on the frame's thread.
    ///
    /// The detail view's histogram was measured by decoding the file a second time, on the thread that
    /// paints: 200 ms of frozen frame per photograph opened in a release build, and seconds in a
    /// development one. That is the freeze this test pins down — the first ask returns nothing and puts
    /// the work on a worker, and the measurement arrives with the decode.
    #[test]
    fn the_histogram_is_measured_by_a_worker_and_not_by_the_frame() {
        let dir = std::env::temp_dir().join(format!("sortlens-histogram-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let fixture = sortlens_testkit::Fixture::new("histogram");
        let path = fixture.jpeg("IMG_0002.jpg", [10, 200, 90], 320, 240);
        let photo = photo_for(&path);
        let ctx = egui::Context::default();
        let mut thumbs = Thumbnails::new(dir.join("cache"));

        assert!(
            thumbs.histogram(&ctx, &photo).is_none(),
            "nothing is measured on the frame that asks"
        );
        assert!(thumbs.histogram_pending(&photo), "the ask is in the queue instead");

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut histogram = thumbs.histogram(&ctx, &photo).cloned();
        while histogram.is_none() && std::time::Instant::now() < deadline {
            thumbs.poll(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
            histogram = thumbs.histogram(&ctx, &photo).cloned();
        }
        let histogram = histogram.expect("the worker measured it and it came back");
        assert!(histogram.total() > 0, "the bars are counts of real pixels");
        assert!(!thumbs.histogram_pending(&photo), "and the ask is no longer pending");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A frame that ends with a decode outstanding must ask to be painted again.
    ///
    /// The window is painted on demand, so a frame that asks for nothing is the last one until the
    /// next input: a preview decoded after it lands in a window that never repaints, and the detail
    /// view shows a blur until somebody moves the mouse. That is the freeze this pins down.
    #[test]
    fn a_frame_asks_to_be_painted_again_while_a_decode_is_outstanding() {
        let dir = std::env::temp_dir().join(format!("sortlens-repaint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let fixture = sortlens_testkit::Fixture::new("repaint");
        let path = fixture.jpeg("IMG_0003.jpg", [240, 30, 60], 256, 192);
        let photo = photo_for(&path);
        let mut thumbs = Thumbnails::new(dir.join("cache"));
        let ctx = egui::Context::default();
        thumbs.get(&ctx, &photo, 128);
        thumbs.poll(&ctx);
        assert!(
            ctx.has_requested_repaint(),
            "the decode it is waiting for needs a frame to arrive in"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The byte budget, not the count, is what bounds a cache holding preview tiers.
    ///
    /// Six grid tiers at 64 KiB against a 192 KiB budget: the three oldest go, the three newest stay.
    /// The count bound (900) would have kept all six, and a cull session's 12 MiB previews are where
    /// that adds up.
    #[test]
    fn the_texture_budget_drops_the_oldest_rather_than_holding_the_session() {
        let ctx = egui::Context::default();
        let mut thumbs = Thumbnails::new(std::env::temp_dir().join("sortlens-budget"));
        thumbs.budget = 3 * 64 * 1024;
        for key in 0..6_u64 {
            let texture = ctx.load_texture(
                format!("budget-{key}"),
                ColorImage::filled([128, 128], egui::Color32::BLACK),
                TextureOptions::LINEAR,
            );
            thumbs.keep((key, 128), texture);
        }
        assert_eq!(thumbs.resident(), 3, "the budget decided, not the 900-texture count");
        assert_eq!(thumbs.bytes, 3 * 64 * 1024, "and the byte count is what the budget is measured in");
        assert!(thumbs.textures.contains_key(&(5, 128)), "the newest is the one a frame is painting");
        assert!(!thumbs.textures.contains_key(&(0, 128)), "the oldest went first");
    }

    /// One texture over the whole budget is still kept: evicting it on arrival would decode it again
    /// next frame, which is a loop, not a cache.
    #[test]
    fn a_texture_bigger_than_the_whole_budget_is_still_kept() {
        let ctx = egui::Context::default();
        let mut thumbs = Thumbnails::new(std::env::temp_dir().join("sortlens-budget-one"));
        thumbs.budget = 16 * 1024;
        let big = ctx.load_texture("big", ColorImage::filled([256, 256], egui::Color32::BLACK), TextureOptions::LINEAR);
        thumbs.keep((1, 2000), big);
        assert_eq!(thumbs.resident(), 1, "the frame that asked for it is about to paint it");
    }

    /// A photo pointing at a real file, since the cache is keyed by content and the decoder by path.
    fn photo_for(path: &std::path::Path) -> Photo {
        Photo {
            id: sortlens_engine::PhotoId(1),
            root: path.to_string_lossy().to_string(),
            rel: String::new(),
            name: "IMG_0001.jpg".to_string(),
            size: 1,
            modified: None,
            kind: sortlens_engine::MediaKind::Image,
            key: 42,
            rating: 0,
            flag: sortlens_engine::Flag::None,
            label: None,
            missing: false,
            duration_ms: None,
            fps: None,
            video_codec: None,
            width: 96,
            height: 64,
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
        }
    }

    /// The computer's library is a catalogue without files. A cell the shell paints asks the host for
    /// the picture over the paired wire — once, not once per frame — and asks the frame after it to
    /// paint the answer.
    #[test]
    fn a_remote_cell_asks_the_computer_for_its_picture_once() {
        let dir = std::env::temp_dir().join(format!("sortlens-remote-ask-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let photo = photo_for(std::path::Path::new("/nowhere/the-computer/IMG_0001.jpg"));
        let ctx = egui::Context::default();
        let mut thumbs = Thumbnails::remote(dir.join("cache"), GRID_SIZE);
        assert!(
            thumbs.get(&ctx, &photo, GRID_SIZE).is_none(),
            "nothing has arrived on the first frame"
        );
        assert_eq!(thumbs.queue(), (0, 0), "the computer's path is never decoded here");
        assert!(thumbs.failure(photo.key).is_none(), "a picture on its way is not a refusal");
        assert!(ctx.has_requested_repaint(), "the answer needs a frame to arrive in");
        assert_eq!(
            thumbs.take_remote_wants(8),
            vec![RemoteWant {
                id: photo.id,
                key: photo.key,
                size: GRID_SIZE,
                visible: true,
            }],
            "the host is told which photograph, at which tier"
        );
        // A cell painted twice in one frame is one ask. A cell asked again on the next frame while
        // the picture is still out there is asked again, because the host may have had to drop the
        // last ask — an unpaired phone asks nothing on the wire at all.
        thumbs.get(&ctx, &photo, GRID_SIZE);
        thumbs.get(&ctx, &photo, GRID_SIZE);
        assert_eq!(thumbs.take_remote_wants(8).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A person scrolling faster than the wire answers leaves a backlog, not a list that grows with
    /// every cell they pass.
    #[test]
    fn a_scroll_faster_than_the_wire_leaves_a_bounded_backlog() {
        let dir = std::env::temp_dir().join(format!("sortlens-remote-bound-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ctx = egui::Context::default();
        let mut thumbs = Thumbnails::remote(dir.join("cache"), GRID_SIZE);
        let mut photo = photo_for(std::path::Path::new("/nowhere/the-computer/IMG_0001.jpg"));
        for index in 0..600_u64 {
            photo.key = index + 1;
            photo.id = sortlens_engine::PhotoId(index + 1);
            thumbs.get(&ctx, &photo, GRID_SIZE);
        }
        let wants = thumbs.take_remote_wants(1_000);
        assert_eq!(wants.len(), 512, "the backlog is bounded");
        assert!(wants.iter().all(|want| want.size == GRID_SIZE));
        assert_eq!(wants.last().map(|want| want.key), Some(600), "the newest cells are the ones kept");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What the computer sent is painted at once and kept in the mirror's own folder, so a launch that
    /// opens the computer's library again reads it instead of asking for it again.
    #[test]
    fn the_computers_picture_is_painted_and_kept_beside_its_catalogue() {
        let dir = std::env::temp_dir().join(format!("sortlens-remote-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let photo = photo_for(std::path::Path::new("/nowhere/the-computer/IMG_0001.jpg"));
        let ctx = egui::Context::default();
        let mut thumbs = Thumbnails::remote(dir.join("cache"), GRID_SIZE);
        let picture = sortlens_thumbs::Thumbnail {
            width: 2,
            height: 2,
            rgba: vec![200; 16],
        };
        assert!(
            thumbs.put_remote(&ctx, photo.key, GRID_SIZE, &picture),
            "the copy reached the folder"
        );
        assert!(
            thumbs.get(&ctx, &photo, GRID_SIZE).is_some(),
            "the cell paints it on the next frame"
        );
        assert_eq!(
            sortlens_thumbs::Cache::new(dir.join("cache"))
                .get(photo.key, GRID_SIZE)
                .map(|held| held.width),
            Some(2),
            "and the next launch finds it without the wire"
        );
        assert!(thumbs.take_remote_wants(8).is_empty(), "there is nothing left to ask for");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A picture the computer sent once is on this phone for good: the launch after it paints the
    /// kept copy from the mirror's folder instead of asking the wire for bytes it already paid for.
    ///
    /// The folder is written by `put_remote` and bounded by `enforce_budget`, but the shell's
    /// cache never read it back, so a relaunch asked the computer again for every cell. Reading it
    /// here is off the frame — the same decode workers a local library uses — and a kept tier
    /// carries its histogram, so the Info sheet's bars survive the relaunch too.
    #[test]
    fn the_mirrors_kept_picture_is_read_back_on_the_next_launch() {
        let dir = std::env::temp_dir().join(format!("sortlens-remote-readback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let photo = photo_for(std::path::Path::new("/nowhere/the-computer/IMG_0001.jpg"));
        let ctx = egui::Context::default();
        let picture = sortlens_thumbs::Thumbnail {
            width: 2,
            height: 2,
            rgba: vec![40, 80, 120, 255, 40, 80, 120, 255, 40, 80, 120, 255, 40, 80, 120, 255],
        };
        // The first launch receives the picture and keeps it beside the mirror's catalogue.
        let mut first = Thumbnails::remote(dir.join("cache"), GRID_SIZE);
        assert!(
            first.put_remote(&ctx, photo.key, GRID_SIZE, &picture),
            "the copy reached the folder"
        );
        drop(first);

        // The launch after it has the folder and no wire: the cell is painted from the kept copy.
        let mut second = Thumbnails::remote(dir.join("cache"), GRID_SIZE);
        assert!(
            second.get(&ctx, &photo, GRID_SIZE).is_none(),
            "the folder's copy is decoded off the frame, not read on it"
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while second.resident() == 0 && std::time::Instant::now() < deadline {
            second.poll(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(second.resident(), 1, "the kept copy became a texture");
        assert!(second.get(&ctx, &photo, GRID_SIZE).is_some(), "and the cell paints it");
        assert!(
            second.take_remote_wants(8).is_empty(),
            "the wire was not asked for a picture the phone already had"
        );
        assert!(
            second.histogram(&ctx, &photo).is_some(),
            "the bars are measured from the pixels the kept copy carried"
        );

        // A cell with no kept copy still asks the wire: the folder answers for what it holds, not
        // for what it does not.
        let mut absent = photo_for(std::path::Path::new("/nowhere/the-computer/IMG_0002.jpg"));
        absent.key = photo.key + 1;
        absent.id = sortlens_engine::PhotoId(2);
        assert!(second.get(&ctx, &absent, GRID_SIZE).is_none());
        assert_eq!(
            second.take_remote_wants(8).len(),
            1,
            "nothing on disk, so the computer is the only place the picture is"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The viewer asks its own 2000 px tier of every library, but the computer's picture route
    /// serves at most 1024. A remote cache is told that edge, so the ask becomes the largest picture
    /// the wire can send — not a 2000 px request the route refuses, and not a 1024 file kept under a
    /// 2000 px name for the next launch to trust.
    #[test]
    fn a_tier_above_the_wires_edge_is_asked_and_filed_at_the_edge() {
        let dir = std::env::temp_dir().join(format!("sortlens-remote-edge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let photo = photo_for(std::path::Path::new("/nowhere/the-computer/IMG_0001.jpg"));
        let ctx = egui::Context::default();
        let mut thumbs = Thumbnails::remote(dir.join("cache"), 1024);
        assert!(thumbs.sharp_or_blur(&ctx, &photo, 2000).is_none(), "nothing has arrived yet");
        assert_eq!(
            thumbs.take_remote_wants(8),
            vec![RemoteWant {
                id: photo.id,
                key: photo.key,
                size: 1024,
                visible: true,
            }],
            "the wire is asked for the largest edge its route serves, not a tier it would refuse"
        );
        let picture = sortlens_thumbs::Thumbnail {
            width: 2,
            height: 2,
            rgba: vec![90; 16],
        };
        assert!(thumbs.put_remote(&ctx, photo.key, 2000, &picture), "the answer reached the folder");
        let (_texture, tier) = thumbs
            .sharp_or_blur(&ctx, &photo, 2000)
            .expect("the viewer paints the edge the computer sent");
        assert_eq!(tier, 1024, "the viewer is told the tier it actually paints");
        assert!(thumbs.take_remote_wants(8).is_empty(), "the answer is not asked for again");
        let cache = sortlens_thumbs::Cache::new(dir.join("cache"));
        assert!(cache.get(photo.key, 1024).is_some(), "the folder holds the edge");
        assert!(
            cache.get(photo.key, 2000).is_none(),
            "and never claims pixels the route did not send"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A kept copy that no longer reads (a trim took it, or the file was damaged) asks the wire
    /// again instead of pinning a badge on a picture the computer would still send.
    #[test]
    fn a_kept_picture_that_no_longer_reads_asks_the_wire_instead_of_a_badge() {
        let dir = std::env::temp_dir().join(format!("sortlens-remote-readback-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let photo = photo_for(std::path::Path::new("/nowhere/the-computer/IMG_0001.jpg"));
        let ctx = egui::Context::default();
        let path = sortlens_thumbs::Cache::new(dir.join("cache")).path(photo.key, GRID_SIZE);
        std::fs::create_dir_all(path.parent().expect("a bucket folder")).expect("the bucket");
        std::fs::write(&path, b"not a picture").expect("the broken copy");
        let mut thumbs = Thumbnails::remote(dir.join("cache"), GRID_SIZE);
        assert!(
            thumbs.get(&ctx, &photo, GRID_SIZE).is_none(),
            "nothing is painted from a broken copy"
        );

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut wants = thumbs.take_remote_wants(8);
        while wants.is_empty() && std::time::Instant::now() < deadline {
            thumbs.poll(&ctx);
            wants = thumbs.take_remote_wants(8);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(wants.len(), 1, "the wire is asked, because the folder's copy is not a picture");
        assert!(
            thumbs.failure(photo.key).is_none(),
            "a broken copy is not a refusal: the computer may still send the picture"
        );
        assert!(!path.exists(), "the file that could not be read is dropped, not kept as a trap");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The viewer's bars for the computer's photographs are measured from the pixels the wire sent.
    ///
    /// The rows are the desktop's catalogue and no file of theirs is here to decode, so before this
    /// the Info sheet said "No preview to measure" for every photograph in the computer's library:
    /// a sentence about the picture while the picture was still on its way, and a sentence about it
    /// for good once it landed. The answer the wire lands is measured as it is filed.
    #[test]
    fn the_mirrors_histogram_is_measured_from_the_picture_the_wire_sends() {
        let dir = std::env::temp_dir().join(format!("sortlens-remote-histogram-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let photo = photo_for(std::path::Path::new("/nowhere/the-computer/IMG_0001.jpg"));
        let ctx = egui::Context::default();
        let mut thumbs = Thumbnails::remote(dir.join("cache"), GRID_SIZE);
        assert!(thumbs.histogram(&ctx, &photo).is_none(), "nothing has been measured yet");
        assert!(
            thumbs.histogram_pending(&photo),
            "the picture is on its way, so the sheet says nothing rather than that there is no preview"
        );
        // Half black, half white: the bars are counts of the pixels the computer sent.
        let picture = sortlens_thumbs::Thumbnail {
            width: 2,
            height: 2,
            rgba: vec![0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255],
        };
        thumbs.put_remote(&ctx, photo.key, GRID_SIZE, &picture);
        let histogram = thumbs
            .histogram(&ctx, &photo)
            .cloned()
            .expect("the answer is measured as it is filed");
        assert_eq!(histogram.total(), 4, "one count per pixel the wire sent");
        assert_eq!(histogram.bins[0], 2, "the black half is the first bin");
        assert_eq!(histogram.bins[63], 2, "the white half is the last");
        assert!(!thumbs.histogram_pending(&photo), "the bars are measured, not still coming");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A picture the computer will not send is the badge's sentence, not a histogram still coming:
    /// a sheet that waited for it would wait for ever.
    #[test]
    fn a_refused_picture_is_not_a_histogram_still_on_its_way() {
        let dir = std::env::temp_dir().join(format!("sortlens-remote-histogram-refused-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let photo = photo_for(std::path::Path::new("/nowhere/the-computer/IMG_0001.jpg"));
        let ctx = egui::Context::default();
        let mut thumbs = Thumbnails::remote(dir.join("cache"), GRID_SIZE);
        thumbs.remote_refused(photo.key);
        assert!(thumbs.histogram(&ctx, &photo).is_none(), "there are no pixels to count");
        assert!(
            !thumbs.histogram_pending(&photo),
            "a refusal is an answer: the sheet says there is no preview instead of waiting for one"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A picture the computer will not send is the badge a file this phone cannot read gets, and the
    /// cell stops asking for it.
    #[test]
    fn a_refused_picture_is_a_badge_and_the_cell_stops_asking() {
        let dir = std::env::temp_dir().join(format!("sortlens-remote-refused-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let photo = photo_for(std::path::Path::new("/nowhere/the-computer/IMG_0001.jpg"));
        let ctx = egui::Context::default();
        let mut thumbs = Thumbnails::remote(dir.join("cache"), GRID_SIZE);
        thumbs.remote_refused(photo.key);
        assert!(
            thumbs.failure(photo.key).is_some(),
            "the cell's badge says the picture could not be made"
        );
        assert!(thumbs.get(&ctx, &photo, GRID_SIZE).is_none());
        assert!(
            thumbs.take_remote_wants(8).is_empty(),
            "a refusal is an answer, not something to repeat every frame"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A switch to the other library drops the textures this one painted: the folder keeps them, so
    /// coming back is a file read rather than another trip over the wire.
    #[test]
    fn a_switch_drops_the_textures_the_other_library_painted() {
        let dir = std::env::temp_dir().join(format!("sortlens-remote-switch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let photo = photo_for(std::path::Path::new("/nowhere/the-computer/IMG_0001.jpg"));
        let ctx = egui::Context::default();
        let mut thumbs = Thumbnails::remote(dir.join("cache"), GRID_SIZE);
        let picture = sortlens_thumbs::Thumbnail {
            width: 2,
            height: 2,
            rgba: vec![10; 16],
        };
        thumbs.put_remote(&ctx, photo.key, GRID_SIZE, &picture);
        assert_eq!(thumbs.resident(), 1);
        thumbs.drop_textures();
        assert_eq!(thumbs.resident(), 0, "the library this phone no longer reads keeps no textures");
        assert_eq!(thumbs.bytes, 0, "and its texture bytes are given back");
        assert!(
            sortlens_thumbs::Cache::new(dir.join("cache")).get(photo.key, GRID_SIZE).is_some(),
            "the folder is what a return to this library reads"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Visible grid cells come out of the remote queue ahead of prefetch cells, a cell promoted
    /// from prefetch to visible jumps ahead, and the frame's visible cell list is reported in
    /// painted order so the wire pipeline can prioritise and cancel off-screen work.
    #[test]
    fn visible_remote_cells_are_taken_before_prefetch_and_reported_per_frame() {
        let dir = std::env::temp_dir().join(format!("sortlens-remote-visible-first-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ctx = egui::Context::default();
        let mut thumbs = Thumbnails::remote(dir.join("cache"), GRID_SIZE);

        let make = |n: u64| {
            let mut p = photo_for(std::path::Path::new("/nowhere/the-computer/IMG.jpg"));
            p.id = sortlens_engine::PhotoId(n);
            p.key = n * 10;
            p
        };
        let p1 = make(1);
        let p2 = make(2);
        let p3 = make(3);
        let p4 = make(4);

        // Prefetch cells are queued before visible cells arrive.
        thumbs.prefetch(&p3, GRID_SIZE);
        thumbs.prefetch(&p4, GRID_SIZE);
        // Now visible cells paint, and p3 is also promoted from prefetch to visible.
        assert!(thumbs.get(&ctx, &p1, GRID_SIZE).is_none());
        assert!(thumbs.get(&ctx, &p2, GRID_SIZE).is_none());
        assert!(thumbs.get(&ctx, &p3, GRID_SIZE).is_none());

        assert_eq!(
            thumbs.take_visible_remote(),
            vec![p1.id, p2.id, p3.id],
            "visible cells are reported in the exact order they were painted"
        );
        assert!(
            thumbs.take_visible_remote().is_empty(),
            "taking the frame's visible list clears it for the next frame"
        );

        let wants = thumbs.take_remote_wants(8);
        assert_eq!(wants.len(), 4);
        assert!(wants[0].visible && wants[0].id == p1.id, "visible cells come first: {wants:?}");
        assert!(wants[1].visible && wants[1].id == p2.id, "visible cells stay in order: {wants:?}");
        assert!(
            wants[2].visible && wants[2].id == p3.id,
            "promoted prefetch joins visible: {wants:?}"
        );
        assert!(
            !wants[3].visible && wants[3].id == p4.id,
            "prefetch waits behind visible: {wants:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn registered_hints_decode_to_eight_by_eight_and_survive_drop_textures() {
        let dir = std::env::temp_dir().join(format!("sortlens-hint-textures-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ctx = egui::Context::default();
        let mut thumbs = Thumbnails::remote(dir.join("cache"), GRID_SIZE);

        let valid = sortlens_thumbs::hint::encode_base64(&[120_u8; sortlens_thumbs::hint::HINT_RGB_LEN]);
        let mut p = photo_for(std::path::Path::new("/nowhere/the-computer/HINT.jpg"));
        p.key = 777;
        thumbs.register_hint(p.key, &valid);

        let handle = thumbs.hint_texture(&ctx, p.key, None).expect("registered hint uploads");
        assert_eq!(handle.size(), [8, 8]);

        // Malformed hints are ignored cleanly without panicking.
        assert!(thumbs.hint_texture(&ctx, 999, Some("not-valid-base64")).is_none());

        // Dropping GPU textures on source switch keeps the registered hint string so returning
        // to the computer's library re-uploads the 8×8 texture immediately.
        thumbs.drop_textures();
        let reloaded = thumbs.hint_texture(&ctx, p.key, None).expect("hint re-uploads after drop_textures");
        assert_eq!(reloaded.size(), [8, 8]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
