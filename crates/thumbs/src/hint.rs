//! 8×8 RGB preview hints for instant grid painting before thumbnail bytes arrive (SL-J12 S5).
//!
//! Each hint is 64 RGB8 pixels (`8 × 8 × 3 = 192` raw bytes) encoded as 256 characters of standard
//! RFC 4648 base64 (`A–Z`, `a–z`, `0–9`, `+`, `/`, no padding because 192 is divisible by 3).
//! Hints are computed strictly from an already-cached grid tier on disk — never by decoding an
//! original source photograph on the snapshot path.

use crate::Thumbnail;
use crate::derived::{DerivativeCache, EncodedFormat, Tier};

/// Width and height of a preview hint in pixels.
pub const HINT_EDGE: u32 = 8;

/// Raw byte length of an 8×8 RGB8 hint (`8 * 8 * 3`).
pub const HINT_RGB_LEN: usize = (HINT_EDGE as usize) * (HINT_EDGE as usize) * 3;

/// Base64 character length of an encoded 8×8 RGB8 hint (`192 / 3 * 4`).
pub const HINT_BASE64_LEN: usize = (HINT_RGB_LEN / 3) * 4;

const BASE64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Sample `thumbnail` into an exact 8×8 RGB8 pixel array via integer box-averaging.
///
/// Handles any non-empty dimensions including tiny images narrower than 8 pixels (such as a 3×1
/// colour strip) without upscaling artifacts or division by zero.
#[must_use]
pub fn sample_rgb(thumbnail: &Thumbnail) -> Option<[u8; HINT_RGB_LEN]> {
    if thumbnail.width == 0 || thumbnail.height == 0 || !thumbnail.is_consistent() {
        return None;
    }
    let width = u64::from(thumbnail.width);
    let height = u64::from(thumbnail.height);
    let edge = u64::from(HINT_EDGE);
    let mut rgb = [0u8; HINT_RGB_LEN];

    for out_y in 0..HINT_EDGE {
        let y0 = (u64::from(out_y) * height) / edge;
        let y1 = ((u64::from(out_y + 1) * height) / edge).max(y0 + 1).min(height);
        for out_x in 0..HINT_EDGE {
            let x0 = (u64::from(out_x) * width) / edge;
            let x1 = ((u64::from(out_x + 1) * width) / edge).max(x0 + 1).min(width);
            let pixel = average_box(
                &thumbnail.rgba,
                thumbnail.width as usize,
                x0 as usize..x1 as usize,
                y0 as usize..y1 as usize,
            );
            let out = ((out_y as usize) * (HINT_EDGE as usize) + (out_x as usize)) * 3;
            rgb[out] = pixel[0];
            rgb[out + 1] = pixel[1];
            rgb[out + 2] = pixel[2];
        }
    }
    Some(rgb)
}

fn average_box(rgba: &[u8], width: usize, xs: std::ops::Range<usize>, ys: std::ops::Range<usize>) -> [u8; 3] {
    let mut sums = [0u64; 3];
    let mut count = 0u64;
    for y in ys {
        let row = y * width;
        for x in xs.clone() {
            let offset = (row + x) * 4;
            if let Some(px) = rgba.get(offset..offset + 3) {
                sums[0] += u64::from(px[0]);
                sums[1] += u64::from(px[1]);
                sums[2] += u64::from(px[2]);
                count += 1;
            }
        }
    }
    let denom = count.max(1);
    [(sums[0] / denom) as u8, (sums[1] / denom) as u8, (sums[2] / denom) as u8]
}

/// Encode 192 raw RGB bytes as 256 characters of standard RFC 4648 base64.
#[must_use]
pub fn encode_base64(rgb: &[u8; HINT_RGB_LEN]) -> String {
    let mut out = String::with_capacity(HINT_BASE64_LEN);
    for &[r, g, b] in rgb.as_chunks::<3>().0 {
        let n = (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b);
        out.push(char::from(BASE64_ALPHABET[((n >> 18) & 0x3F) as usize]));
        out.push(char::from(BASE64_ALPHABET[((n >> 12) & 0x3F) as usize]));
        out.push(char::from(BASE64_ALPHABET[((n >> 6) & 0x3F) as usize]));
        out.push(char::from(BASE64_ALPHABET[(n & 0x3F) as usize]));
    }
    out
}

/// Decode a 256-character standard RFC 4648 base64 string into 192 raw RGB bytes.
///
/// Returns `None` for any wrong length or non-base64 byte.
#[must_use]
pub fn decode_base64(encoded: &str) -> Option<[u8; HINT_RGB_LEN]> {
    let bytes = encoded.as_bytes();
    if bytes.len() != HINT_BASE64_LEN {
        return None;
    }
    let mut rgb = [0u8; HINT_RGB_LEN];
    for (index, &[c0, c1, c2, c3]) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let a = decode_sextet(c0)?;
        let b = decode_sextet(c1)?;
        let c = decode_sextet(c2)?;
        let d = decode_sextet(c3)?;
        let n = (u32::from(a) << 18) | (u32::from(b) << 12) | (u32::from(c) << 6) | u32::from(d);
        let out = index * 3;
        rgb[out] = (n >> 16) as u8;
        rgb[out + 1] = (n >> 8) as u8;
        rgb[out + 2] = n as u8;
    }
    Some(rgb)
}

const fn decode_sextet(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Sample `thumbnail` to 8×8 RGB and base64-encode it into a 256-character hint.
#[must_use]
pub fn encode_from_thumbnail(thumbnail: &Thumbnail) -> Option<String> {
    sample_rgb(thumbnail).map(|rgb| encode_base64(&rgb))
}

/// Decode a base64 8×8 RGB hint into an 8×8 opaque RGBA8 [`Thumbnail`] ready for texture upload.
#[must_use]
pub fn decode_to_rgba(encoded: &str) -> Option<Thumbnail> {
    let rgb = decode_base64(encoded)?;
    let mut rgba = Vec::with_capacity((HINT_EDGE as usize) * (HINT_EDGE as usize) * 4);
    for &[r, g, b] in rgb.as_chunks::<3>().0 {
        rgba.push(r);
        rgba.push(g);
        rgba.push(b);
        rgba.push(255);
    }
    Some(Thumbnail {
        width: HINT_EDGE,
        height: HINT_EDGE,
        rgba,
    })
}

/// Build an 8×8 RGB base64 hint from an already-cached [`Tier::Grid`] derivative on disk.
///
/// Checks WebP first, then JPEG fallback. Returns `None` if neither cached grid tier exists on
/// disk or cannot be decoded — never reads or decodes the original source photograph.
#[must_use]
pub fn from_cached_grid(cache: &DerivativeCache, key: u64) -> Option<String> {
    let bytes = cache
        .get(key, Tier::Grid, EncodedFormat::WebP)
        .or_else(|| cache.get(key, Tier::Grid, EncodedFormat::Jpeg))?;
    let thumb = crate::decode_image(&bytes, Tier::Grid.edge()).ok()?;
    encode_from_thumbnail(&thumb)
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn three_distinct_colours_in_a_three_by_one_thumbnail_produce_three_distinct_hint_pixels() {
        let strip = Thumbnail {
            width: 3,
            height: 1,
            rgba: vec![
                240, 20, 20, 255, // left: red
                20, 230, 40, 255, // middle: green
                30, 50, 240, 255, // right: blue
            ],
        };
        let encoded = encode_from_thumbnail(&strip).expect("encode 3x1 hint");
        assert_eq!(encoded.len(), HINT_BASE64_LEN);
        let rgb = decode_base64(&encoded).expect("decode base64");
        let pixel = |x: usize, y: usize| -> [u8; 3] {
            let i = (y * 8 + x) * 3;
            [rgb[i], rgb[i + 1], rgb[i + 2]]
        };
        assert_eq!(pixel(0, 0), [240, 20, 20]);
        assert_eq!(pixel(4, 0), [20, 230, 40]);
        assert_eq!(pixel(7, 0), [30, 50, 240]);

        let rgba = decode_to_rgba(&encoded).expect("decode to rgba");
        assert_eq!((rgba.width, rgba.height), (8, 8));
        assert!(rgba.is_consistent());
        assert_eq!(&rgba.rgba[0..4], &[240, 20, 20, 255]);
    }

    #[test]
    fn invalid_base64_hints_are_rejected_cleanly() {
        assert!(decode_base64("").is_none());
        assert!(decode_base64(&"A".repeat(255)).is_none());
        assert!(decode_base64(&"A".repeat(257)).is_none());
        assert!(decode_base64(&format!("{}!", "A".repeat(255))).is_none());
        assert!(decode_to_rgba("not-a-hint").is_none());
    }
}
