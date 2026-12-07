//! Encoded server-side thumbnail derivatives and their byte-bounded disk cache.
//!
//! The desktop and phone grids store raw RGBA in [`crate::Cache`] because they upload textures
//! directly. The server must never cache RGBA on disk: a 2048 px RGBA frame is 16 MiB, whereas
//! its lossy WebP derivative is a few hundred kilobytes. Every entry here is encoded bytes
//! (WebP VP8 or JPEG fallback), addressed by `(photo.key, tier, format, ENCODER_VERSION)`.

use crate::{Pruned, Thumbnail};
use sortlens_core::{Error, Result};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Bumped whenever the encoder or quality targets change so stale derivatives are bypassed.
pub const ENCODER_VERSION: &str = "v1";

/// Default server derivative cache cap in MiB (2 GiB).
pub const DEFAULT_CACHE_MB: u64 = 2048;

/// Long-edge bound for the Full JPEG share rendition (SL-J12 S7b / D2).
pub const RENDITION_FULL_EDGE: u32 = 4096;
/// Quality target for the Full JPEG share rendition (SL-J12 S7b / D2).
pub const RENDITION_FULL_QUALITY: u8 = 92;
/// Long-edge bound for the Reduced JPEG share rendition (SL-J12 S7b / D2).
pub const RENDITION_REDUCED_EDGE: u32 = 2048;
/// Quality target for the Reduced JPEG share rendition (SL-J12 S7b / D2).
pub const RENDITION_REDUCED_QUALITY: u8 = 80;
/// Minimum accepted edge on `GET /rendition/<id>/<edge>`.
pub const RENDITION_MIN_EDGE: u32 = 16;
/// Maximum accepted edge on `GET /rendition/<id>/<edge>`.
pub const RENDITION_MAX_EDGE: u32 = 8192;

/// Hard cap on photos pre-warmed per quiet period so a 50k library does not chew a laptop for hours.
pub const DEFAULT_PREWARM_CAP: usize = 200;

/// Quiet time required after user or desktop activity before background pre-warming resumes.
pub const DEFAULT_PREWARM_QUIET: Duration = Duration::from_secs(60);

/// Gentle yield between pre-warmed photos so background work stays low priority.
pub const DEFAULT_PREWARM_STEP_PAUSE: Duration = Duration::from_millis(5);

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

type DerivativeKey = (u64, Tier, EncodedFormat);
type RenditionKey = (u64, u32, u8, EncodedFormat);
type InFlightSlot = Arc<OnceLock<std::result::Result<Vec<u8>, CachedError>>>;
type InFlightMap = Arc<Mutex<HashMap<DerivativeKey, InFlightSlot>>>;
type RenditionInFlightMap = Arc<Mutex<HashMap<RenditionKey, InFlightSlot>>>;

/// Cloneable error summary shared among waiters deduplicated onto one in-flight decode.
#[derive(Debug, Clone)]
enum CachedError {
    UnsupportedFormat(String),
    Invalid(String),
    Io(String),
}

impl CachedError {
    fn from_error(error: &Error) -> Self {
        match error {
            Error::UnsupportedFormat(reason) => Self::UnsupportedFormat(reason.clone()),
            Error::Io { path, source } => Self::Io(format!("{path}: {source}")),
            other => Self::Invalid(other.to_string()),
        }
    }

    fn into_error(self) -> Error {
        match self {
            Self::UnsupportedFormat(reason) => Error::UnsupportedFormat(reason),
            Self::Io(message) => Error::Io {
                path: message,
                source: std::io::Error::other("derivative read failed"),
            },
            Self::Invalid(reason) => Error::Invalid(reason),
        }
    }
}

/// RAII guard for the leader of an in-flight derivative encode.
///
/// Guarantees that waiters are always unblocked and the map entry is always removed — even if
/// the producer closure returns early or panics.
struct InFlightGuard<K: Eq + std::hash::Hash> {
    map: Arc<Mutex<HashMap<K, InFlightSlot>>>,
    key: K,
    slot: InFlightSlot,
    finished: bool,
}

impl<K: Eq + std::hash::Hash> InFlightGuard<K> {
    fn finish(mut self, outcome: std::result::Result<Vec<u8>, CachedError>) {
        let _ = self.slot.set(outcome);
        self.finished = true;
        self.remove_entry();
    }

    fn remove_entry(&self) {
        let mut map = self.map.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        map.remove(&self.key);
    }
}

impl<K: Eq + std::hash::Hash> Drop for InFlightGuard<K> {
    fn drop(&mut self) {
        if !self.finished {
            let _ = self
                .slot
                .set(Err(CachedError::Invalid("derivative worker did not complete".into())));
            self.remove_entry();
        }
    }
}

enum SlotClaim<K: Eq + std::hash::Hash> {
    Hit(Vec<u8>),
    Wait(InFlightSlot),
    Lead(InFlightGuard<K>),
}

/// Quantised derivative tiers. Arbitrary edges fragment every cache, so callers asking for any
/// edge map to the smallest tier that covers it, clamped to [`Tier::Full`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tier {
    /// Phone grid cells (320 px, WebP q72).
    Grid,
    /// Large grid / desktop filmstrip (384 px, WebP q74).
    Large,
    /// Viewer's first sharp image (1024 px, WebP q80).
    Preview,
    /// Viewer pinch / full-tier render (2048 px, WebP q85).
    Full,
}

impl Tier {
    /// Every tier, smallest to largest.
    pub const ALL: [Tier; 4] = [Self::Grid, Self::Large, Self::Preview, Self::Full];

    /// Long-edge pixel bound for this tier.
    #[must_use]
    pub const fn edge(self) -> u32 {
        match self {
            Self::Grid => 320,
            Self::Large => 384,
            Self::Preview => 1024,
            Self::Full => 2048,
        }
    }

    /// Lossy WebP VP8 quality target (0..=100).
    #[must_use]
    pub const fn quality(self) -> u8 {
        match self {
            Self::Grid => 72,
            Self::Large => 74,
            Self::Preview => 80,
            Self::Full => 85,
        }
    }

    /// Fallback JPEG quality target (1..=100) for clients without `Accept: image/webp`.
    #[must_use]
    pub const fn jpeg_quality(self) -> u8 {
        match self {
            Self::Grid => 76,
            Self::Large => 78,
            Self::Preview => 82,
            Self::Full => 86,
        }
    }
}

/// Smallest [`Tier`] whose long edge covers `edge`, clamped to [`Tier::Full`].
#[must_use]
pub const fn tier_for(edge: u32) -> Tier {
    if edge <= Tier::Grid.edge() {
        Tier::Grid
    } else if edge <= Tier::Large.edge() {
        Tier::Large
    } else if edge <= Tier::Preview.edge() {
        Tier::Preview
    } else {
        Tier::Full
    }
}

/// Wire encoding for a photograph derivative. Photographs are never sent as PNG or raw bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EncodedFormat {
    /// Lossy VP8 WebP — primary wire format.
    WebP,
    /// Baseline 4:2:0 JPEG — fallback when the client does not send `Accept: image/webp`.
    Jpeg,
}

impl EncodedFormat {
    /// HTTP `Content-Type` for this format.
    #[must_use]
    pub const fn mime(self) -> &'static str {
        match self {
            Self::WebP => "image/webp",
            Self::Jpeg => "image/jpeg",
        }
    }

    /// On-disk extension (without leading dot).
    #[must_use]
    pub const fn ext(self) -> &'static str {
        match self {
            Self::WebP => "webp",
            Self::Jpeg => "jpg",
        }
    }

    /// Choose the wire format from an HTTP `Accept` header.
    ///
    /// Returns [`EncodedFormat::WebP`] when `Accept` explicitly lists `image/webp` with a non-zero
    /// quality weight, otherwise [`EncodedFormat::Jpeg`].
    #[must_use]
    pub fn from_accept(accept: Option<&str>) -> Self {
        let Some(header) = accept else {
            return Self::Jpeg;
        };
        for item in header.split(',') {
            let mut parts = item.split(';');
            let Some(media) = parts.next().map(str::trim) else {
                continue;
            };
            if !media.eq_ignore_ascii_case("image/webp") {
                continue;
            }
            if !has_zero_quality(parts) {
                return Self::WebP;
            }
        }
        Self::Jpeg
    }

    /// Whether `bytes` carries this format's container magic.
    #[must_use]
    fn matches_magic(self, bytes: &[u8]) -> bool {
        match self {
            Self::WebP => bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP",
            Self::Jpeg => bytes.starts_with(&[0xFF, 0xD8, 0xFF]),
        }
    }
}

fn has_zero_quality<'a>(params: impl Iterator<Item = &'a str>) -> bool {
    for param in params {
        let Some((key, val)) = param.split_once('=') else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("q")
            && let Ok(q) = val.trim().parse::<f32>()
            && q <= 0.0
        {
            return true;
        }
    }
    false
}

/// Strong HTTP `ETag` for `(content_key, tier, format)` under [`ENCODER_VERSION`].
///
/// Format is included so content-negotiated WebP and JPEG representations never share an ETag.
#[must_use]
pub fn etag(key: u64, tier: Tier, format: EncodedFormat) -> String {
    format!("\"{key:016x}-{}-{ENCODER_VERSION}-{}\"", tier.edge(), format.ext())
}

/// Strong HTTP `ETag` for a share rendition `(content_key, edge, quality, format)` (SL-J12 S7b).
#[must_use]
pub fn rendition_etag(key: u64, edge: u32, quality: u8, format: EncodedFormat) -> String {
    format!("\"{key:016x}-r{edge}-q{quality}-{ENCODER_VERSION}-{}\"", format.ext())
}

/// Read `(width, height)` directly from a JPEG byte slice's SOF marker without decoding pixels.
#[must_use]
pub fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut i = 2usize;
    while i + 3 < bytes.len() {
        while i < bytes.len() && bytes[i] != 0xFF {
            i += 1;
        }
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        let marker = *bytes.get(i)?;
        i += 1;
        if marker == 0xD9 || marker == 0xDA {
            return None;
        }
        if matches!(marker, 0x01 | 0xD0..=0xD8) {
            continue;
        }
        let seg_len = u16::from_be_bytes([*bytes.get(i)?, *bytes.get(i + 1)?]) as usize;
        if seg_len < 2 || i + seg_len > bytes.len() {
            return None;
        }
        if matches!(marker, 0xC0..=0xC3) && seg_len >= 7 {
            let height = u32::from(u16::from_be_bytes([*bytes.get(i + 3)?, *bytes.get(i + 4)?]));
            let width = u32::from(u16::from_be_bytes([*bytes.get(i + 5)?, *bytes.get(i + 6)?]));
            return Some((width, height));
        }
        i += seg_len;
    }
    None
}

/// Whether an HTTP `If-None-Match` header matches `expected_etag` (weak comparison per RFC 9110).
#[must_use]
pub fn etag_matches(if_none_match: &str, expected_etag: &str) -> bool {
    let expected = strip_weak(expected_etag.trim());
    for candidate in if_none_match.split(',') {
        let trimmed = candidate.trim();
        if trimmed == "*" || strip_weak(trimmed) == expected {
            return true;
        }
    }
    false
}

fn strip_weak(tag: &str) -> &str {
    tag.strip_prefix("W/").or_else(|| tag.strip_prefix("w/")).unwrap_or(tag)
}

/// Encode `thumbnail` as lossy VP8 WebP at `tier`'s quality target.
pub fn encode(tier: Tier, thumbnail: &Thumbnail) -> Result<Vec<u8>> {
    encode_format(tier, EncodedFormat::WebP, thumbnail)
}

/// Encode `thumbnail` in `format` at `tier`'s quality target.
///
/// Lossy VP8 is used for WebP (`webp_lossless: false` — `EncodeOptions::default()` enables
/// lossless VP8L, which produces PNG-sized outputs for photographs). Baseline 4:2:0 is used for
/// JPEG fallback.
pub fn encode_format(tier: Tier, format: EncodedFormat, thumbnail: &Thumbnail) -> Result<Vec<u8>> {
    let quality = match format {
        EncodedFormat::WebP => tier.quality(),
        EncodedFormat::Jpeg => tier.jpeg_quality(),
    };
    encode_rendition(format, quality, thumbnail)
}

/// Encode `thumbnail` in `format` at an explicit `quality` (`1..=100`) for share renditions
/// (SL-J12 S7b).
pub fn encode_rendition(format: EncodedFormat, quality: u8, thumbnail: &Thumbnail) -> Result<Vec<u8>> {
    if !thumbnail.is_consistent() || thumbnail.width == 0 || thumbnail.height == 0 {
        return Err(Error::Invalid("thumbnail buffer does not match its dimensions".into()));
    }
    let quality = quality.clamp(1, 100);
    let image = craft_image_codecs::Image::from_u8(
        thumbnail.width,
        thumbnail.height,
        craft_image_codecs::ChannelLayout::Rgba,
        thumbnail.rgba.clone(),
    )
    .map_err(|error| Error::Invalid(format!("derivative wrap: {error}")))?;
    match format {
        EncodedFormat::WebP => {
            let options = craft_image_codecs::EncodeOptions {
                webp_lossless: false,
                webp_quality: quality,
                embed_icc: false,
                embed_metadata: false,
                ..craft_image_codecs::EncodeOptions::default()
            };
            craft_image_codecs::encode(&image, craft_image_codecs::Format::WebP, &options)
                .map_err(|error| Error::Invalid(format!("webp encode: {error}")))
        }
        EncodedFormat::Jpeg => {
            let options = craft_image_codecs::EncodeOptions {
                jpeg_quality: quality,
                jpeg_chroma_subsampling: true,
                embed_icc: false,
                embed_metadata: false,
                ..craft_image_codecs::EncodeOptions::default()
            };
            craft_image_codecs::encode(&image, craft_image_codecs::Format::Jpeg, &options)
                .map_err(|error| Error::Invalid(format!("jpeg encode: {error}")))
        }
    }
}

/// On-disk byte-bounded LRU cache of encoded derivatives, keyed by `(content_key, tier, format, ENCODER_VERSION)`.
///
/// Clones share an in-flight deduplication table so two concurrent requests (or a live request
/// racing a background pre-warm) encode each `(key, tier, format)` only once.
#[derive(Debug, Clone)]
pub struct DerivativeCache {
    dir: PathBuf,
    budget: u64,
    in_flight: InFlightMap,
    rendition_in_flight: RenditionInFlightMap,
}

impl DerivativeCache {
    /// A derivative cache rooted at `dir` with a `budget`-byte cap.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>, budget: u64) -> Self {
        Self {
            dir: dir.into(),
            budget,
            in_flight: Arc::new(Mutex::new(HashMap::new())),
            rendition_in_flight: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Directory holding the cached derivative files.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Configured byte budget.
    #[must_use]
    pub fn budget(&self) -> u64 {
        self.budget
    }

    /// Path for one encoded derivative (never `.rgba`, never keyed by photo id).
    #[must_use]
    pub fn path(&self, key: u64, tier: Tier, format: EncodedFormat) -> PathBuf {
        let bucket = key % 256;
        self.dir
            .join(format!("{bucket:02x}"))
            .join(format!("{key:016x}-{}-{ENCODER_VERSION}.{}", tier.edge(), format.ext()))
    }

    /// Load cached encoded bytes, if present and matching the expected format magic.
    #[must_use]
    pub fn get(&self, key: u64, tier: Tier, format: EncodedFormat) -> Option<Vec<u8>> {
        let bytes = fs::read(self.path(key, tier, format)).ok()?;
        format.matches_magic(&bytes).then_some(bytes)
    }

    /// Store encoded bytes atomically via temp file + rename.
    pub fn put(&self, key: u64, tier: Tier, format: EncodedFormat, bytes: &[u8]) -> std::io::Result<()> {
        let path = self.path(key, tier, format);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = path.with_extension(format!("tmp.{}.{seq}", std::process::id()));
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, &path)
    }

    /// Return cached bytes on hit, wait on an identical in-flight decode if one is already running,
    /// or invoke `produce`, encode, store, and return `(bytes, hit_or_deduped)`.
    pub fn get_or_encode<F>(&self, key: u64, tier: Tier, format: EncodedFormat, produce: F) -> Result<(Vec<u8>, bool)>
    where
        F: FnOnce() -> Result<Thumbnail>,
    {
        if let Some(cached) = self.get(key, tier, format) {
            return Ok((cached, true));
        }
        match self.claim_slot((key, tier, format)) {
            SlotClaim::Hit(cached) => Ok((cached, true)),
            SlotClaim::Wait(slot) => match slot.wait() {
                Ok(bytes) => Ok((bytes.clone(), true)),
                Err(error) => Err(error.clone().into_error()),
            },
            SlotClaim::Lead(guard) => self.produce_and_store(key, tier, format, produce, guard),
        }
    }

    fn claim_slot(&self, k: DerivativeKey) -> SlotClaim<DerivativeKey> {
        let mut map = self.in_flight.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        match map.entry(k) {
            Entry::Occupied(entry) => SlotClaim::Wait(Arc::clone(entry.get())),
            Entry::Vacant(entry) => {
                // Re-check disk under lock to close the window where a previous leader just wrote
                // the derivative and removed its in-flight entry.
                if let Some(cached) = self.get(k.0, k.1, k.2) {
                    return SlotClaim::Hit(cached);
                }
                let slot = Arc::new(OnceLock::new());
                entry.insert(Arc::clone(&slot));
                SlotClaim::Lead(InFlightGuard {
                    map: Arc::clone(&self.in_flight),
                    key: k,
                    slot,
                    finished: false,
                })
            }
        }
    }

    fn produce_and_store<F>(
        &self,
        key: u64,
        tier: Tier,
        format: EncodedFormat,
        produce: F,
        guard: InFlightGuard<DerivativeKey>,
    ) -> Result<(Vec<u8>, bool)>
    where
        F: FnOnce() -> Result<Thumbnail>,
    {
        let encoded = match produce().and_then(|thumbnail| encode_format(tier, format, &thumbnail)) {
            Ok(encoded) => encoded,
            Err(error) => {
                guard.finish(Err(CachedError::from_error(&error)));
                return Err(error);
            }
        };
        let _ = self.put(key, tier, format, &encoded);
        guard.finish(Ok(encoded.clone()));
        Ok((encoded, false))
    }

    /// Separate rendition namespace path: `<dir>/renditions/<bucket>/<key>-r<edge>-q<q>-<ver>.<ext>`.
    #[must_use]
    pub fn rendition_path(&self, key: u64, edge: u32, quality: u8, format: EncodedFormat) -> PathBuf {
        let bucket = key % 256;
        self.dir
            .join("renditions")
            .join(format!("{bucket:02x}"))
            .join(format!("{key:016x}-r{edge}-q{quality}-{ENCODER_VERSION}.{}", format.ext()))
    }

    /// Load a cached rendition from the rendition namespace, verifying format magic bytes.
    #[must_use]
    pub fn get_rendition(&self, key: u64, edge: u32, quality: u8, format: EncodedFormat) -> Option<Vec<u8>> {
        let bytes = fs::read(self.rendition_path(key, edge, quality, format)).ok()?;
        format.matches_magic(&bytes).then_some(bytes)
    }

    /// Atomically write encoded rendition bytes into the rendition namespace.
    pub fn put_rendition(&self, key: u64, edge: u32, quality: u8, format: EncodedFormat, bytes: &[u8]) -> std::io::Result<()> {
        let path = self.rendition_path(key, edge, quality, format);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = path.with_extension(format!("tmp.{}.{seq}", std::process::id()));
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, &path)
    }

    /// Return cached rendition bytes on hit, wait on an identical in-flight rendition encode, or
    /// produce, encode, cache, and return `(bytes, hit_or_deduped)` (SL-J12 S7b).
    pub fn get_or_encode_rendition<F>(&self, key: u64, edge: u32, quality: u8, format: EncodedFormat, produce: F) -> Result<(Vec<u8>, bool)>
    where
        F: FnOnce() -> Result<Thumbnail>,
    {
        let quality = quality.clamp(1, 100);
        if let Some(cached) = self.get_rendition(key, edge, quality, format) {
            return Ok((cached, true));
        }
        match self.claim_rendition_slot((key, edge, quality, format)) {
            SlotClaim::Hit(cached) => Ok((cached, true)),
            SlotClaim::Wait(slot) => match slot.wait() {
                Ok(bytes) => Ok((bytes.clone(), true)),
                Err(error) => Err(error.clone().into_error()),
            },
            SlotClaim::Lead(guard) => self.produce_and_store_rendition(key, edge, quality, format, produce, guard),
        }
    }

    fn claim_rendition_slot(&self, k: RenditionKey) -> SlotClaim<RenditionKey> {
        let mut map = self.rendition_in_flight.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        match map.entry(k) {
            Entry::Occupied(entry) => SlotClaim::Wait(Arc::clone(entry.get())),
            Entry::Vacant(entry) => {
                if let Some(cached) = self.get_rendition(k.0, k.1, k.2, k.3) {
                    return SlotClaim::Hit(cached);
                }
                let slot = Arc::new(OnceLock::new());
                entry.insert(Arc::clone(&slot));
                SlotClaim::Lead(InFlightGuard {
                    map: Arc::clone(&self.rendition_in_flight),
                    key: k,
                    slot,
                    finished: false,
                })
            }
        }
    }

    fn produce_and_store_rendition<F>(
        &self,
        key: u64,
        edge: u32,
        quality: u8,
        format: EncodedFormat,
        produce: F,
        guard: InFlightGuard<RenditionKey>,
    ) -> Result<(Vec<u8>, bool)>
    where
        F: FnOnce() -> Result<Thumbnail>,
    {
        let encoded = match produce().and_then(|thumbnail| encode_rendition(format, quality, &thumbnail)) {
            Ok(encoded) => encoded,
            Err(error) => {
                guard.finish(Err(CachedError::from_error(&error)));
                return Err(error);
            }
        };
        let _ = self.put_rendition(key, edge, quality, format, &encoded);
        guard.finish(Ok(encoded.clone()));
        Ok((encoded, false))
    }

    /// Delete the oldest cached derivative files (by mtime) until total size fits within `budget`.
    ///
    /// Walks only `.webp` and `.jpg` files inside bucket folders (including the `renditions/`
    /// namespace). The newest file is never deleted, matching [`crate::Cache::enforce_budget`],
    /// so a single entry over a tiny budget is not evicted the moment it is written.
    pub fn enforce_budget(&self) -> std::io::Result<Pruned> {
        let mut held: Vec<(std::time::SystemTime, String, PathBuf, u64)> = Vec::new();
        let mut total: u64 = 0;
        let Ok(buckets) = fs::read_dir(&self.dir) else {
            return Ok(Pruned::default());
        };
        for bucket in buckets.flatten() {
            let path = bucket.path();
            if bucket.file_name().to_str() == Some("renditions") {
                if let Ok(rend_buckets) = fs::read_dir(&path) {
                    for rend_bucket in rend_buckets.flatten() {
                        if let Ok(entries) = fs::read_dir(rend_bucket.path()) {
                            collect_bucket(entries, &mut held, &mut total);
                        }
                    }
                }
                continue;
            }
            let Ok(entries) = fs::read_dir(&path) else {
                continue;
            };
            collect_bucket(entries, &mut held, &mut total);
        }
        if total <= self.budget || held.len() <= 1 {
            return Ok(Pruned::default());
        }
        held.sort();
        let mut pruned = Pruned::default();
        for (_, _, path, len) in held.iter().take(held.len() - 1) {
            if total <= self.budget {
                break;
            }
            if fs::remove_file(path).is_ok() {
                total = total.saturating_sub(*len);
                pruned.removed += 1;
                pruned.freed += *len;
            }
        }
        Ok(pruned)
    }
}

fn collect_bucket(entries: fs::ReadDir, held: &mut Vec<(std::time::SystemTime, String, PathBuf, u64)>, total: &mut u64) {
    let webp = std::ffi::OsStr::new("webp");
    let jpg = std::ffi::OsStr::new("jpg");
    for entry in entries.flatten() {
        let path = entry.path();
        let ext = path.extension();
        if ext != Some(webp) && ext != Some(jpg) {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let age = metadata.modified().unwrap_or(std::time::UNIX_EPOCH);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        *total = total.saturating_add(metadata.len());
        held.push((age, name, path, metadata.len()));
    }
}

/// One photograph scheduled for background grid-tier pre-warming.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrewarmItem {
    /// Content key (`photo.key`), matching [`DerivativeCache`].
    pub key: u64,
    /// On-disk path of the source file.
    pub path: PathBuf,
}

/// Bounds for background grid-tier pre-warming.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrewarmConfig {
    /// Hard cap on newly encoded photos per quiet period (default 200).
    pub cap_per_period: usize,
    /// Quiet period required after user/desktop activity before resuming (default 60 s).
    pub quiet_period: Duration,
    /// Low-priority pause between consecutive photos (default 5 ms).
    pub step_pause: Duration,
}

impl Default for PrewarmConfig {
    fn default() -> Self {
        Self {
            cap_per_period: DEFAULT_PREWARM_CAP,
            quiet_period: DEFAULT_PREWARM_QUIET,
            step_pause: DEFAULT_PREWARM_STEP_PAUSE,
        }
    }
}

struct PrewarmState {
    queue: VecDeque<PrewarmItem>,
    skipped: HashSet<u64>,
    paused_until: Option<Instant>,
    busy: bool,
    warmed_in_period: usize,
    warmed_total: u64,
    working: bool,
    shutdown: bool,
}

/// Low-priority single-worker background pre-warmer for [`Tier::Grid`] WebP derivatives.
///
/// Triggered when a scan finishes, walks the catalog newest-first, decodes at most one photo at a
/// time, caps work at [`PrewarmConfig::cap_per_period`] photos per quiet period, skips corrupt or
/// unsupported files without retrying them, and pauses immediately on user or desktop activity
/// until [`PrewarmConfig::quiet_period`] of quiet has passed.
pub struct Prewarmer {
    shared: Arc<(Mutex<PrewarmState>, Condvar)>,
    config: PrewarmConfig,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Prewarmer {
    /// Spawn the single low-priority background pre-warm worker sharing `cache`.
    #[must_use]
    pub fn spawn(cache: DerivativeCache, config: PrewarmConfig) -> Self {
        let state = PrewarmState {
            queue: VecDeque::new(),
            skipped: HashSet::new(),
            paused_until: None,
            busy: false,
            warmed_in_period: 0,
            warmed_total: 0,
            working: false,
            shutdown: false,
        };
        let shared = Arc::new((Mutex::new(state), Condvar::new()));
        let thread_shared = Arc::clone(&shared);
        let worker = std::thread::Builder::new()
            .name("sortlens-prewarm".into())
            .spawn(move || run_prewarm_loop(&cache, config, &thread_shared))
            .ok();
        Self { shared, config, worker }
    }

    /// Replace the pending batch with `items` (ordered newest-first) after a scan finishes.
    ///
    /// Resets the per-period cap and starts warming immediately if no foreground activity is active.
    pub fn enqueue_after_scan(&self, items: Vec<PrewarmItem>) {
        let (lock, cvar) = &*self.shared;
        let mut state = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        state.queue = items.into();
        state.warmed_in_period = 0;
        if !state.busy {
            state.paused_until = None;
        }
        cvar.notify_all();
    }

    /// Mark foreground user/server activity as started: pause pre-warm immediately.
    pub fn begin_activity(&self) {
        let (lock, cvar) = &*self.shared;
        let mut state = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        state.busy = true;
        state.paused_until = Some(Instant::now() + self.config.quiet_period);
        cvar.notify_all();
    }

    /// Mark foreground activity as ended: stay paused until [`PrewarmConfig::quiet_period`] elapses.
    pub fn end_activity(&self) {
        let (lock, cvar) = &*self.shared;
        let mut state = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        state.busy = false;
        state.paused_until = Some(Instant::now() + self.config.quiet_period);
        cvar.notify_all();
    }

    /// Pause pre-warm due to desktop or non-idle library activity until [`PrewarmConfig::quiet_period`] of quiet.
    pub fn pause_for_activity(&self) {
        let (lock, cvar) = &*self.shared;
        let mut state = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        state.paused_until = Some(Instant::now() + self.config.quiet_period);
        cvar.notify_all();
    }

    /// Total grid derivatives newly encoded by this pre-warmer.
    #[must_use]
    pub fn warmed_total(&self) -> u64 {
        let (lock, _) = &*self.shared;
        lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).warmed_total
    }

    /// Number of content keys skipped because decoding failed (e.g. corrupt or previewless raws).
    #[must_use]
    pub fn skipped_count(&self) -> usize {
        let (lock, _) = &*self.shared;
        lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).skipped.len()
    }

    /// Block until the current batch finishes (or is parked at its cap) or `timeout` expires.
    #[must_use]
    pub fn wait_until_idle(&self, timeout: Duration) -> bool {
        let (lock, cvar) = &*self.shared;
        let deadline = Instant::now() + timeout;
        let mut state = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        while !state.queue.is_empty() || state.working {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return false;
            };
            if remaining.is_zero() {
                return false;
            }
            let (next, _) = cvar.wait_timeout(state, remaining).unwrap_or_else(|poisoned| poisoned.into_inner());
            state = next;
        }
        true
    }
}

impl Drop for Prewarmer {
    fn drop(&mut self) {
        {
            let (lock, cvar) = &*self.shared;
            let mut state = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            state.shutdown = true;
            cvar.notify_all();
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn run_prewarm_loop(cache: &DerivativeCache, config: PrewarmConfig, shared: &Arc<(Mutex<PrewarmState>, Condvar)>) {
    let mut encodes_since_trim = 0usize;
    while let Some(item) = next_prewarm_item(shared, config.cap_per_period) {
        let outcome = warm_one_item(cache, &item);
        let should_trim = finish_prewarm_item(shared, item.key, outcome, &mut encodes_since_trim);
        if should_trim {
            let _ = cache.enforce_budget();
            encodes_since_trim = 0;
        }
        pause_between_items(shared, config.step_pause);
    }
}

fn next_prewarm_item(shared: &Arc<(Mutex<PrewarmState>, Condvar)>, cap: usize) -> Option<PrewarmItem> {
    let (lock, cvar) = &**shared;
    let mut state = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    loop {
        if state.shutdown {
            return None;
        }
        if state.busy || state.queue.is_empty() {
            state = cvar.wait(state).unwrap_or_else(|poisoned| poisoned.into_inner());
            continue;
        }
        if state.warmed_in_period >= cap {
            state.queue.clear();
            cvar.notify_all();
            continue;
        }
        if let Some(until) = state.paused_until {
            if let Some(remaining) = until.checked_duration_since(Instant::now())
                && !remaining.is_zero()
            {
                let (next, _) = cvar.wait_timeout(state, remaining).unwrap_or_else(|poisoned| poisoned.into_inner());
                state = next;
                continue;
            }
            state.paused_until = None;
        }
        let Some(item) = state.queue.pop_front() else {
            continue;
        };
        if state.skipped.contains(&item.key) {
            if state.queue.is_empty() {
                cvar.notify_all();
            }
            continue;
        }
        state.working = true;
        return Some(item);
    }
}

enum WarmOutcome {
    AlreadyCached,
    Encoded,
    Failed,
}

fn warm_one_item(cache: &DerivativeCache, item: &PrewarmItem) -> WarmOutcome {
    if cache.get(item.key, Tier::Grid, EncodedFormat::WebP).is_some() {
        return WarmOutcome::AlreadyCached;
    }
    match cache.get_or_encode(item.key, Tier::Grid, EncodedFormat::WebP, || {
        crate::decode_file(&item.path, Tier::Grid.edge())
    }) {
        Ok((_, true)) => WarmOutcome::AlreadyCached,
        Ok((_, false)) => WarmOutcome::Encoded,
        Err(_) => WarmOutcome::Failed,
    }
}

fn finish_prewarm_item(
    shared: &Arc<(Mutex<PrewarmState>, Condvar)>,
    key: u64,
    outcome: WarmOutcome,
    encodes_since_trim: &mut usize,
) -> bool {
    let (lock, cvar) = &**shared;
    let mut state = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    match outcome {
        WarmOutcome::AlreadyCached => {}
        WarmOutcome::Encoded => {
            state.warmed_in_period += 1;
            state.warmed_total += 1;
            *encodes_since_trim += 1;
        }
        WarmOutcome::Failed => {
            state.skipped.insert(key);
        }
    }
    let batch_done = state.queue.is_empty();
    state.working = false;
    cvar.notify_all();
    *encodes_since_trim >= 32 || (batch_done && *encodes_since_trim > 0)
}

fn pause_between_items(shared: &Arc<(Mutex<PrewarmState>, Condvar)>, step_pause: Duration) {
    if step_pause.is_zero() {
        std::thread::yield_now();
        return;
    }
    let (lock, cvar) = &**shared;
    let state = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if !state.shutdown && !state.busy && state.paused_until.is_none() && !state.queue.is_empty() {
        let _ = cvar.wait_timeout(state, step_pause);
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// A realistic noisy-gradient RGBA frame so compression ratios reflect photographs rather than flat colour.
    fn noisy_thumb(width: u32, height: u32, seed: u64) -> Thumbnail {
        let mut rgba = Vec::with_capacity((width as usize) * (height as usize) * 4);
        let mut state = 0x2545_f491_4f6c_dd1d_u64 ^ seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        for y in 0..height {
            for x in 0..width {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let grain = (state >> 33) as u8 / 5;
                let base = ((x * 255 / width.max(1)) + (y * 255 / height.max(1))) / 2;
                let base = base as u8;
                rgba.push(base.wrapping_add(grain));
                rgba.push(base.wrapping_add(grain / 2).wrapping_add(30));
                rgba.push(255_u8.saturating_sub(base).wrapping_add(grain / 3));
                rgba.push(255);
            }
        }
        Thumbnail { width, height, rgba }
    }

    #[test]
    fn a_second_derivative_is_not_encoded_again() {
        let dir = std::env::temp_dir().join(format!("sortlens-derived-reuse-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cache = DerivativeCache::new(&dir, 10 * 1024 * 1024);
        let calls = AtomicUsize::new(0);

        let (first, first_hit) = cache
            .get_or_encode(0x1234_5678, Tier::Grid, EncodedFormat::WebP, || {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok(noisy_thumb(320, 213, 1))
            })
            .expect("first encode");
        assert!(!first_hit, "first request is a cache miss");
        assert_eq!(calls.load(Ordering::SeqCst), 1, "decoder ran once");

        let path = cache.path(0x1234_5678, Tier::Grid, EncodedFormat::WebP);
        assert!(path.is_file(), "encoded derivative landed on disk");
        let mtime_before = fs::metadata(&path).expect("meta").modified().expect("mtime");

        let (second, second_hit) = cache
            .get_or_encode(0x1234_5678, Tier::Grid, EncodedFormat::WebP, || {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok(noisy_thumb(320, 213, 1))
            })
            .expect("second read");
        assert!(second_hit, "second request is a cache hit");
        assert_eq!(calls.load(Ordering::SeqCst), 1, "second call did not touch the decoder");
        assert_eq!(first, second, "cached bytes are byte-identical");
        let mtime_after = fs::metadata(&path).expect("meta").modified().expect("mtime");
        assert_eq!(mtime_before, mtime_after, "cache hit did not rewrite the file");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_webp_derivative_is_smaller_than_its_png() {
        let thumb = noisy_thumb(320, 213, 42);
        let webp = encode(Tier::Grid, &thumb).expect("encode webp");
        assert!(
            webp.len() >= 12 && &webp[0..4] == b"RIFF" && &webp[8..12] == b"WEBP",
            "expected RIFF....WEBP magic, got {:02x?}",
            &webp[..12.min(webp.len())]
        );

        let image = craft_image_codecs::Image::from_u8(
            thumb.width,
            thumb.height,
            craft_image_codecs::ChannelLayout::Rgba,
            thumb.rgba.clone(),
        )
        .expect("wrap image");
        let png = craft_image_codecs::encode(
            &image,
            craft_image_codecs::Format::Png,
            &craft_image_codecs::EncodeOptions::default(),
        )
        .expect("encode png");

        assert!(
            webp.len() < png.len() / 2,
            "lossy WebP ({} B) must be well under half of PNG ({} B)",
            webp.len(),
            png.len()
        );
        // Must decode cleanly back through the suite's image decoder with matching dimensions.
        let decoded = crate::decode_image(&webp, 4096).expect("webp decodes");
        assert_eq!((decoded.width, decoded.height), (320, 213));

        // JPEG fallback also encodes and decodes cleanly.
        let jpeg = encode_format(Tier::Grid, EncodedFormat::Jpeg, &thumb).expect("encode jpeg");
        assert!(jpeg.starts_with(&[0xFF, 0xD8, 0xFF]));
        let decoded_jpeg = crate::decode_image(&jpeg, 4096).expect("jpeg decodes");
        assert_eq!((decoded_jpeg.width, decoded_jpeg.height), (320, 213));
    }

    #[test]
    fn an_evicted_derivative_is_gone_and_the_newest_survives() {
        let dir = std::env::temp_dir().join(format!("sortlens-derived-evict-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let sample = encode(Tier::Grid, &noisy_thumb(320, 213, 99)).expect("encode");
        let entry_len = sample.len() as u64;
        // Budget holds two entries comfortably, forcing the two oldest out of four to be evicted.
        let cache = DerivativeCache::new(&dir, entry_len * 2 + 64);

        for key in 1..=4u64 {
            cache.put(key, Tier::Grid, EncodedFormat::WebP, &sample).expect("put derivative");
            let path = cache.path(key, Tier::Grid, EncodedFormat::WebP);
            let file = fs::File::options().write(true).open(&path).expect("open");
            file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000 + key))
                .expect("set mtime");
        }

        let pruned = cache.enforce_budget().expect("enforce budget");
        assert_eq!(pruned.removed, 2, "two oldest derivatives evicted: {pruned:?}");
        assert_eq!(pruned.freed, entry_len * 2);
        assert!(cache.get(1, Tier::Grid, EncodedFormat::WebP).is_none(), "oldest evicted");
        assert!(cache.get(2, Tier::Grid, EncodedFormat::WebP).is_none(), "second oldest evicted");
        assert!(cache.get(3, Tier::Grid, EncodedFormat::WebP).is_some(), "newer survives");
        assert!(cache.get(4, Tier::Grid, EncodedFormat::WebP).is_some(), "newest survives");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tiers_and_accept_negotiation_and_etag_matching_work() {
        assert_eq!(tier_for(16), Tier::Grid);
        assert_eq!(tier_for(128), Tier::Grid);
        assert_eq!(tier_for(320), Tier::Grid);
        assert_eq!(tier_for(321), Tier::Large);
        assert_eq!(tier_for(384), Tier::Large);
        assert_eq!(tier_for(512), Tier::Preview);
        assert_eq!(tier_for(1024), Tier::Preview);
        assert_eq!(tier_for(1025), Tier::Full);
        assert_eq!(tier_for(2048), Tier::Full);
        assert_eq!(tier_for(4096), Tier::Full);

        assert_eq!(EncodedFormat::from_accept(Some("image/webp")), EncodedFormat::WebP);
        assert_eq!(
            EncodedFormat::from_accept(Some("image/avif, image/webp, image/jpeg;q=0.8")),
            EncodedFormat::WebP
        );
        assert_eq!(EncodedFormat::from_accept(Some("image/webp;q=0")), EncodedFormat::Jpeg);
        assert_eq!(EncodedFormat::from_accept(Some("image/jpeg")), EncodedFormat::Jpeg);
        assert_eq!(EncodedFormat::from_accept(None), EncodedFormat::Jpeg);

        let webp_tag = etag(42, Tier::Grid, EncodedFormat::WebP);
        let jpeg_tag = etag(42, Tier::Grid, EncodedFormat::Jpeg);
        assert_ne!(webp_tag, jpeg_tag, "WebP and JPEG ETags must not collide");
        assert!(etag_matches(&webp_tag, &webp_tag));
        assert!(etag_matches(&format!("W/{webp_tag}"), &webp_tag));
        assert!(etag_matches(&format!("\"other\", {webp_tag}"), &webp_tag));
        assert!(etag_matches("*", &webp_tag));
        assert!(!etag_matches(&jpeg_tag, &webp_tag));
    }

    #[test]
    fn two_requests_for_one_derivative_share_a_single_decode() {
        let dir = std::env::temp_dir().join(format!("sortlens-derived-dedupe-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cache = DerivativeCache::new(&dir, 10 * 1024 * 1024);
        let calls = std::sync::Arc::new(AtomicUsize::new(0));
        let (started_tx, started_rx) = std::sync::mpsc::channel::<()>();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();

        let cache_a = cache.clone();
        let calls_a = std::sync::Arc::clone(&calls);
        let worker_a = std::thread::spawn(move || {
            cache_a
                .get_or_encode(0xCAFE_BABE, Tier::Grid, EncodedFormat::WebP, || {
                    calls_a.fetch_add(1, Ordering::SeqCst);
                    let _ = started_tx.send(());
                    let _ = release_rx.recv_timeout(std::time::Duration::from_secs(5));
                    Ok(noisy_thumb(320, 213, 7))
                })
                .expect("first caller succeeds")
        });

        // Wait until worker A is definitely inside the decode closure before worker B starts.
        started_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("worker A entered decode");

        let cache_b = cache.clone();
        let calls_b = std::sync::Arc::clone(&calls);
        let (b_done_tx, b_done_rx) = std::sync::mpsc::channel::<(Vec<u8>, bool)>();
        let worker_b = std::thread::spawn(move || {
            let outcome = cache_b
                .get_or_encode(0xCAFE_BABE, Tier::Grid, EncodedFormat::WebP, || {
                    calls_b.fetch_add(1, Ordering::SeqCst);
                    Ok(noisy_thumb(320, 213, 7))
                })
                .expect("second caller succeeds");
            let _ = b_done_tx.send(outcome);
        });

        // Give worker B time to enter `get_or_encode` and block on A's in-flight slot.
        std::thread::sleep(std::time::Duration::from_millis(40));
        let _ = release_tx.send(());

        let (bytes_a, hit_a) = worker_a.join().expect("worker A joined");
        let (bytes_b, hit_b) = b_done_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("worker B answered");
        worker_b.join().expect("worker B joined");

        assert_eq!(calls.load(Ordering::SeqCst), 1, "two concurrent requests share a single decode");
        assert!(!hit_a, "leader performed the decode");
        assert!(hit_b, "waiter reused the leader's result");
        assert_eq!(bytes_a, bytes_b, "both callers receive byte-identical WebP");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_requests_for_a_failing_derivative_share_the_error_without_deadlock() {
        let dir = std::env::temp_dir().join(format!("sortlens-derived-dedupe-err-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cache = DerivativeCache::new(&dir, 10 * 1024 * 1024);
        let calls = Arc::new(AtomicUsize::new(0));
        let (started_tx, started_rx) = std::sync::mpsc::channel::<()>();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();

        let cache_a = cache.clone();
        let calls_a = Arc::clone(&calls);
        let worker_a = std::thread::spawn(move || {
            cache_a.get_or_encode(0xDEAD_BEEF, Tier::Grid, EncodedFormat::WebP, || {
                calls_a.fetch_add(1, Ordering::SeqCst);
                let _ = started_tx.send(());
                let _ = release_rx.recv_timeout(Duration::from_secs(5));
                Err(Error::UnsupportedFormat("raw file has no embedded preview".into()))
            })
        });

        started_rx.recv_timeout(Duration::from_secs(5)).expect("worker A entered");
        let cache_b = cache.clone();
        let calls_b = Arc::clone(&calls);
        let worker_b = std::thread::spawn(move || {
            cache_b.get_or_encode(0xDEAD_BEEF, Tier::Grid, EncodedFormat::WebP, || {
                calls_b.fetch_add(1, Ordering::SeqCst);
                Ok(noisy_thumb(320, 213, 1))
            })
        });

        std::thread::sleep(Duration::from_millis(30));
        let _ = release_tx.send(());

        let err_a = worker_a.join().expect("A joined").expect_err("A fails");
        let err_b = worker_b.join().expect("B joined").expect_err("B shares error");
        assert_eq!(calls.load(Ordering::SeqCst), 1, "only the leader attempted decode");
        assert!(matches!(err_a, Error::UnsupportedFormat(_)), "{err_a:?}");
        assert!(matches!(err_b, Error::UnsupportedFormat(_)), "{err_b:?}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prewarm_caps_work_newest_first_pauses_on_activity_and_skips_broken_raws() {
        let dir = std::env::temp_dir().join(format!("sortlens-prewarm-unit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("dir");

        let mut items = Vec::new();
        // Item 0 is a broken raw with no preview (must be skipped without poisoning the queue).
        let broken_path = dir.join("broken.dng");
        let mut fake_raw = b"II*\0\x08\0\0\0".to_vec();
        fake_raw.extend_from_slice(&[0u8; 64]);
        fs::write(&broken_path, &fake_raw).expect("write broken dng");
        items.push(PrewarmItem {
            key: 999,
            path: broken_path,
        });

        // Items 1..=5 are valid JPEGs ordered newest-first; cap is 3, so keys 1, 2, 3 warm and 4, 5 do not.
        for key in 1..=5u64 {
            let path = dir.join(format!("p{key}.jpg"));
            let samples = vec![((key * 40) % 255) as u8; 64 * 48 * 3];
            let jpeg = craft_jpeg::encode_baseline(&samples, 64, 48, 3, 85, craft_jpeg::ChromaSubsampling::S420, &[]).expect("encode jpeg");
            fs::write(&path, &jpeg).expect("write jpeg");
            items.push(PrewarmItem { key, path });
        }

        let cache = DerivativeCache::new(dir.join("derivatives"), 10 * 1024 * 1024);
        let prewarmer = Prewarmer::spawn(
            cache.clone(),
            PrewarmConfig {
                cap_per_period: 3,
                quiet_period: Duration::from_millis(250),
                step_pause: Duration::ZERO,
            },
        );

        // Activity pauses pre-warm until quiet_period elapses.
        prewarmer.begin_activity();
        prewarmer.enqueue_after_scan(items);
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(prewarmer.warmed_total(), 0, "pre-warm does not run while busy");

        prewarmer.end_activity();
        assert_eq!(prewarmer.warmed_total(), 0, "pre-warm does not immediately resume on end_activity");
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(prewarmer.warmed_total(), 0, "pre-warm waits for quiet_period before resuming");

        assert!(
            prewarmer.wait_until_idle(Duration::from_secs(5)),
            "pre-warm resumes after quiet_period and drains up to cap"
        );
        assert_eq!(prewarmer.warmed_total(), 3, "capped at 3 newly encoded photos");
        assert_eq!(prewarmer.skipped_count(), 1, "broken raw skipped once and recorded");
        assert!(cache.get(1, Tier::Grid, EncodedFormat::WebP).is_some(), "newest warmed");
        assert!(cache.get(2, Tier::Grid, EncodedFormat::WebP).is_some(), "2nd newest warmed");
        assert!(cache.get(3, Tier::Grid, EncodedFormat::WebP).is_some(), "3rd newest warmed");
        assert!(cache.get(4, Tier::Grid, EncodedFormat::WebP).is_none(), "beyond cap stays cold");
        assert!(cache.get(5, Tier::Grid, EncodedFormat::WebP).is_none(), "beyond cap stays cold");
        assert!(
            cache.get(1, Tier::Preview, EncodedFormat::WebP).is_none(),
            "only Tier::Grid is warmed"
        );

        drop(prewarmer);
        let _ = fs::remove_dir_all(&dir);
    }
}
