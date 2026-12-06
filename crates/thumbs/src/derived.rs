//! Encoded server-side thumbnail derivatives and their byte-bounded disk cache.
//!
//! The desktop and phone grids store raw RGBA in [`crate::Cache`] because they upload textures
//! directly. The server must never cache RGBA on disk: a 2048 px RGBA frame is 16 MiB, whereas
//! its lossy WebP derivative is a few hundred kilobytes. Every entry here is encoded bytes
//! (WebP VP8 or JPEG fallback), addressed by `(photo.key, tier, format, ENCODER_VERSION)`.

use crate::{Pruned, Thumbnail};
use sortlens_core::{Error, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Bumped whenever the encoder or quality targets change so stale derivatives are bypassed.
pub const ENCODER_VERSION: &str = "v1";

/// Default server derivative cache cap in MiB (2 GiB).
pub const DEFAULT_CACHE_MB: u64 = 2048;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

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
    if !thumbnail.is_consistent() || thumbnail.width == 0 || thumbnail.height == 0 {
        return Err(Error::Invalid("thumbnail buffer does not match its dimensions".into()));
    }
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
                webp_quality: tier.quality(),
                embed_icc: false,
                embed_metadata: false,
                ..craft_image_codecs::EncodeOptions::default()
            };
            craft_image_codecs::encode(&image, craft_image_codecs::Format::WebP, &options)
                .map_err(|error| Error::Invalid(format!("webp encode: {error}")))
        }
        EncodedFormat::Jpeg => {
            let options = craft_image_codecs::EncodeOptions {
                jpeg_quality: tier.jpeg_quality(),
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
#[derive(Debug, Clone)]
pub struct DerivativeCache {
    dir: PathBuf,
    budget: u64,
}

impl DerivativeCache {
    /// A derivative cache rooted at `dir` with a `budget`-byte cap.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>, budget: u64) -> Self {
        Self { dir: dir.into(), budget }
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

    /// Return cached bytes on hit, or invoke `produce`, encode, store, and return `(bytes, hit)`.
    pub fn get_or_encode<F>(&self, key: u64, tier: Tier, format: EncodedFormat, produce: F) -> Result<(Vec<u8>, bool)>
    where
        F: FnOnce() -> Result<Thumbnail>,
    {
        if let Some(cached) = self.get(key, tier, format) {
            return Ok((cached, true));
        }
        let thumbnail = produce()?;
        let encoded = encode_format(tier, format, &thumbnail)?;
        let _ = self.put(key, tier, format, &encoded);
        Ok((encoded, false))
    }

    /// Delete the oldest cached derivative files (by mtime) until total size fits within `budget`.
    ///
    /// Walks only `.webp` and `.jpg` files inside bucket folders. The newest file is never
    /// deleted, matching [`crate::Cache::enforce_budget`], so a single entry over a tiny budget
    /// is not evicted the moment it is written.
    pub fn enforce_budget(&self) -> std::io::Result<Pruned> {
        let mut held: Vec<(std::time::SystemTime, String, PathBuf, u64)> = Vec::new();
        let mut total: u64 = 0;
        let Ok(buckets) = fs::read_dir(&self.dir) else {
            return Ok(Pruned::default());
        };
        for bucket in buckets.flatten() {
            let Ok(entries) = fs::read_dir(bucket.path()) else {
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
}
