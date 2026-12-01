//! Texture cache for the grid.
//!
//! The engine hands us photos; this module turns their files into GPU textures without blocking
//! the frame. Requests go to [`sortlens_thumbs::Service`], results come back through `poll`, and
//! a bounded texture map keeps the working set to what the user is looking at.

use egui::{ColorImage, TextureHandle, TextureOptions};
use sortlens_engine::Photo;
use sortlens_thumbs::{Cache, Service, Urgency};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

/// Size the grid asks for.
pub const GRID_SIZE: u32 = sortlens_thumbs::GRID;
/// Size the detail view will ask for.
pub const DETAIL_SIZE: u32 = sortlens_thumbs::DETAIL;

/// The smallest request that is a preview of the whole photograph rather than a grid cell.
///
/// It decides whether a request goes to the front of the queue: a 1600 or 2000 px decode is one
/// somebody is waiting to see, a 128 px cell is one that is already on screen.
const PREVIEW_SIZE: u32 = 512;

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

/// Decoded thumbnails, keyed by content and size.
pub struct Thumbnails {
    service: Service,
    textures: HashMap<(u64, u32), TextureHandle>,
    /// Oldest first, so the front is the texture to drop when the cache is full.
    order: VecDeque<(u64, u32)>,
    /// What the resident textures cost, kept as they come and go rather than summed every frame.
    bytes: usize,
    /// The byte bound, a field so a test can set a budget small enough to bite inside a few inserts.
    budget: usize,
    failed: HashMap<u64, String>,
    histograms: HashMap<u64, sortlens_thumbs::Histogram>,
}

impl Thumbnails {
    /// Start the decode workers, caching under `cache_dir`.
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            service: Service::new(Cache::new(cache_dir), 2),
            textures: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            budget: MAX_TEXTURE_BYTES,
            failed: HashMap::new(),
            histograms: HashMap::new(),
        }
    }

    /// The same, with an explicit queue bound.
    ///
    /// Only a test has a reason to say so: it is the only way to make a bound of four thousand requests bite
    /// inside a few frames, and a bound nobody has seen bite is a bound nobody has checked.
    pub fn with_queue_bound(cache_dir: PathBuf, workers: usize, capacity: usize) -> Self {
        Self {
            service: Service::with_capacity(Cache::new(cache_dir), workers, capacity),
            textures: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            budget: MAX_TEXTURE_BYTES,
            failed: HashMap::new(),
            histograms: HashMap::new(),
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
        let key = (photo.key, size);
        if self.textures.contains_key(&key) {
            return self.textures.get(&key);
        }
        if !self.failed.contains_key(&photo.key) {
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
        if let Some(texture) = self.textures.get(&(photo.key, size)) {
            return Some((texture.clone(), size));
        }
        // Ask for the sharp one whether or not a blur is resident: the blur is a bridge, not an answer.
        let resident: Vec<(u64, u32)> = self.textures.keys().copied().collect();
        let blur = blur_tier(&resident, photo.key, size);
        self.get(ctx, photo, size);
        blur.and_then(|tier| self.textures.get(&(photo.key, tier)).map(|texture| (texture.clone(), tier)))
    }

    /// Ask for a thumbnail that is not on screen yet, at the "nearly visible" urgency.
    ///
    /// The detail view asks for the next photo with this, so arrowing forward finds it already decoded while a
    /// library-wide pass waits behind it. A refusal at the queue bound is not an error and need not be
    /// reported: the caller asks again when the photo is actually shown.
    pub fn prefetch(&mut self, photo: &Photo, size: u32) {
        if self.textures.contains_key(&(photo.key, size)) || self.failed.contains_key(&photo.key) {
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
    /// the ask and the answer: the photo does have a preview, it is simply still being measured.
    pub fn histogram_pending(&self, photo: &Photo) -> bool {
        !self.histograms.contains_key(&photo.key) && self.service.is_pending(photo.key, GRID_SIZE)
    }

    /// Upload everything that finished decoding.
    pub fn poll(&mut self, ctx: &egui::Context) -> usize {
        let loaded = self.service.poll();
        let count = loaded.len();
        for item in loaded {
            let Some(thumbnail) = item.thumbnail else {
                if let Some(error) = item.error {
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
        if let Some(previous) = self.textures.insert(key, texture) {
            // A re-decode of a tier already resident: its old cost and old place both have to go, or the
            // stale place would later evict the entry that replaced it.
            self.bytes = self.bytes.saturating_sub(texture_bytes(&previous));
            self.order.retain(|resident| *resident != key);
        }
        self.bytes += added;
        self.order.push_back(key);
        while self.order.len() > MAX_TEXTURES || (self.bytes > self.budget && self.order.len() > 1) {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(dropped) = self.textures.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(texture_bytes(&dropped));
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
        }
    }
}
