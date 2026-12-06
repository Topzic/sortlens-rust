//! A pairing link as a QR code, for the camera a person already has (SL-J11.8).
//!
//! The link module already writes the one line that carries the address, the port, the pinned
//! certificate and the one-time code. This module carries that same line to a screen a phone's
//! camera can read, so the four fields never have to be typed. The encoder is `qrcodegen` (MIT,
//! no dependencies, no unsafe) rather than a second payload format: what a scanner opens is the
//! exact string the terminal prints on its `pairing-link` line.

use qrcodegen::{QrCode, QrCodeEcc};

/// Light modules kept around the symbol, in modules. The specification's minimum is four; a
/// scanner needs the margin as much as it needs the finder squares.
pub const QUIET_ZONE: usize = 4;

/// The colours every painted row states for itself: a black foreground on a white background,
/// so a dark terminal theme cannot invert a code a camera is meant to read.
pub const DARK_ON_WHITE: &str = "\x1b[30;47m";

/// Ends the colours [`DARK_ON_WHITE`] started.
pub const RESET: &str = "\x1b[0m";

/// One pairing link's symbol, with the quiet zone composed in.
///
/// The module grid is the encoder's; the border is this module's, and both are read through
/// [`PairingQr::dark`] so a painter never has to know the difference. A link is a bounded string
/// by construction (a host, a port, a 64-digit digest and a six-digit code), so the symbol is
/// small; a payload that no symbol can hold is refused rather than truncated, because half a
/// link is not a pairing.
pub struct PairingQr {
    code: QrCode,
}

impl PairingQr {
    /// Encode `link` as a QR code at medium error correction, or `None` when it does not fit.
    ///
    /// Medium is the level a dense, scannable pairing line wants: it survives a smudged screen
    /// without pushing the symbol to a version whose modules a terminal cell cannot resolve.
    pub fn of_link(link: &str) -> Option<Self> {
        QrCode::encode_text(link, QrCodeEcc::Medium).ok().map(|code| Self { code })
    }

    /// The painted side, in modules: the symbol plus both quiet-zone margins.
    ///
    /// Every QR version has an odd module count and the margin is four on each side, so this
    /// stays odd — the property the terminal painter uses for its last, half-empty line.
    pub fn side(&self) -> usize {
        self.code.size() as usize + 2 * QUIET_ZONE
    }

    /// Whether the module at `(x, y)` is dark, border included; outside the painted side, false.
    pub fn dark(&self, x: usize, y: usize) -> bool {
        let side = self.side();
        if x >= side || y >= side {
            return false;
        }
        let inner = side - 2 * QUIET_ZONE;
        if x < QUIET_ZONE || y < QUIET_ZONE {
            return false;
        }
        let (x, y) = (x - QUIET_ZONE, y - QUIET_ZONE);
        if x >= inner || y >= inner {
            return false;
        }
        self.code.get_module(x as i32, y as i32)
    }

    /// The symbol as terminal lines, two module rows per line.
    ///
    /// Each character cell holds two square modules, so a terminal whose font is taller than it
    /// is wide still paints square modules: `█` both, `▀` the upper, `▄` the lower, a space
    /// neither. The row states black-on-white itself rather than trusting the terminal's theme,
    /// because an inverted symbol is what a camera may refuse. Callers print these only to a
    /// terminal; a redirected start keeps the plain `pairing-link` line and writes no escapes.
    pub fn terminal_lines(&self) -> Vec<String> {
        let side = self.side();
        (0..side.div_ceil(2))
            .map(|row| {
                let mut line = String::with_capacity(DARK_ON_WHITE.len() + side + RESET.len());
                line.push_str(DARK_ON_WHITE);
                for column in 0..side {
                    let upper = self.dark(column, row * 2);
                    let lower = self.dark(column, row * 2 + 1);
                    line.push(match (upper, lower) {
                        (true, true) => '█',
                        (true, false) => '▀',
                        (false, true) => '▄',
                        (false, false) => ' ',
                    });
                }
                line.push_str(RESET);
                line
            })
            .collect()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::{PairingQr, QUIET_ZONE};
    use crate::link::PairingLink;

    /// The shape every start prints: a LAN address, the port, a certificate and a live code.
    fn uri() -> String {
        let pin = format!("sha256:{}", "ab".repeat(32));
        let made = PairingLink::new("192.168.1.20", 52_114, &pin, "448821");
        assert!(made.is_ok(), "the fixture is a link: {made:?}");
        let Ok(link) = made else { return String::new() };
        link.to_uri()
    }

    /// A scanner locates a code by its three finder squares, its timing runs and the quiet zone
    /// around them. Those are the parts this module is responsible for; the encoder owns the rest.
    #[test]
    fn a_pairing_link_becomes_a_qr_a_camera_can_locate() {
        let link = uri();
        let made = PairingQr::of_link(&link);
        assert!(made.is_some(), "a pairing link fits in a QR");
        let Some(qr) = made else { return };
        assert_eq!(qr.side() % 2, 1, "every QR version has an odd module count, and the border is even");
        assert!(qr.side() > 2 * QUIET_ZONE, "there is a code inside the border");

        for at in 0..qr.side() {
            for edge in [0, qr.side() - 1] {
                assert!(!qr.dark(edge, at), "the quiet zone is light at ({edge}, {at})");
                assert!(!qr.dark(at, edge), "the quiet zone is light at ({at}, {edge})");
            }
        }
        assert!(!qr.dark(qr.side(), 0), "past the border is not a module");

        let origin = QUIET_ZONE;
        for down in 0..7 {
            for across in 0..7 {
                let ring = down == 0 || down == 6 || across == 0 || across == 6;
                let core = (2..=4).contains(&down) && (2..=4).contains(&across);
                assert_eq!(
                    qr.dark(origin + across, origin + down),
                    ring || core,
                    "the finder at the top left is a ring around a core, cell ({across}, {down})"
                );
            }
        }

        let modules = qr.side() - 2 * QUIET_ZONE;
        for module in 8..modules - 8 {
            assert_eq!(
                qr.dark(origin + module, origin + 6),
                module % 2 == 0,
                "the horizontal timing run alternates at module {module}"
            );
            assert_eq!(
                qr.dark(origin + 6, origin + module),
                module % 2 == 0,
                "the vertical timing run alternates at module {module}"
            );
        }

        let same = PairingQr::of_link(&link).map(|other| other.terminal_lines());
        assert_eq!(same, Some(qr.terminal_lines()), "the same link is the same code");
        let changed = PairingQr::of_link(&link.replace("448821", "448822"));
        assert!(
            changed.map(|other| other.terminal_lines()) != Some(qr.terminal_lines()),
            "a different code is a different picture"
        );
        assert!(
            PairingQr::of_link(&"x".repeat(5_000)).is_none(),
            "a payload past what any symbol holds is refused instead of truncated"
        );
    }

    /// The painting is what a camera sees: light modules as the white background and dark ones as
    /// the foreground, two module rows per character cell, and a cell column per module.
    #[test]
    fn the_terminal_paints_black_on_white_square_cells() {
        let made = PairingQr::of_link(&uri());
        assert!(made.is_some(), "a pairing link fits in a QR");
        let Some(qr) = made else { return };
        let lines = qr.terminal_lines();
        assert_eq!(lines.len(), qr.side().div_ceil(2), "two module rows per line");
        for (row, line) in lines.iter().enumerate() {
            assert!(
                line.starts_with(super::DARK_ON_WHITE) && line.ends_with(super::RESET),
                "the line states the colours it needs: {line:?}"
            );
            let body = &line[super::DARK_ON_WHITE.len()..line.len() - super::RESET.len()];
            let glyphs: Vec<char> = body.chars().collect();
            assert_eq!(glyphs.len(), qr.side(), "one cell per module column");
            for (column, glyph) in glyphs.into_iter().enumerate() {
                let expected = match (qr.dark(column, row * 2), qr.dark(column, row * 2 + 1)) {
                    (true, true) => '█',
                    (true, false) => '▀',
                    (false, true) => '▄',
                    (false, false) => ' ',
                };
                assert_eq!(glyph, expected, "the cell at column {column} of line {row}");
            }
        }
    }
}
