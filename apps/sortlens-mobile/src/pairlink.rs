//! A pairing link the system opened (SL-J11.8).
//!
//! `sortlens_remote::link` owns the grammar; this module is the phone's door and the form fill.
//! The scene delegate in `ios/main.m` hands the URL UIKit opened to
//! [`sortlens_mobile_open_url`](crate::entry::sortlens_mobile_open_url), which remembers it here and
//! wakes a frame. The next frame takes it once — two links between frames leave the later one, which
//! is the one the person opened last — and either fills the pairing form or says why it cannot.
//!
//! Nothing is paired by a link: it fills the address, the fingerprint and the code, and the person
//! still tests the connection and presses Pair, exactly as if they had typed it. A phone that is
//! already paired is not re-pointed by a link: forgetting the old computer is its own button.

use std::sync::{Mutex, OnceLock};

use sortlens_remote::link::PairingLink;
use sortlens_ui::UiState;

/// The link the system opened and no frame has read yet.
static PENDING: Mutex<Option<String>> = Mutex::new(None);

/// Remember an opened URL and ask for the frame that reads it.
///
/// A blank string is not a link and is dropped. The later of two opens between frames wins: both
/// would fill the same form, and the one on top is the one the person tapped.
pub fn offer(url: &str) {
    let url = url.trim();
    if url.is_empty() {
        return;
    }
    if let Ok(mut held) = PENDING.lock() {
        *held = Some(url.to_owned());
    }
    wake();
}

/// The link a frame has not read yet, if the system opened one.
pub fn take() -> Option<String> {
    PENDING.lock().ok().and_then(|mut held| held.take())
}

/// The sentence a link that filled the form leaves, or none on a phone already paired.
pub const FILLED: &str = "The pairing link filled the form; test the connection, then pair.";

/// Fill the pairing form from a link and open the page that holds it.
///
/// The port goes in as the digits the fields hold (the form parses them back), and the fingerprint
/// is the normalized `sha256:…` line the pin parser accepted. Nothing here spends the code: the
/// form's own Test and Pair are still the two taps, so a link cannot pair a phone on its own.
pub fn fill(ui: &mut UiState, link: &PairingLink) -> Option<&'static str> {
    if ui.send.paired {
        return None;
    }
    ui.send_host = link.host().to_owned();
    ui.send_port = link.port().to_string();
    ui.send_fingerprint = link.fingerprint().to_owned();
    ui.send_code = link.code().to_owned();
    ui.connect_open = true;
    ui.settings_open = false;
    Some(FILLED)
}

/// The egui context a link should wake, installed at launch like the back recognizer's.
static CONTEXT: OnceLock<Mutex<Option<egui::Context>>> = OnceLock::new();

/// Remember the context whose next frame reads a link.
pub fn remember(ctx: &egui::Context) {
    let slot = CONTEXT.get_or_init(|| Mutex::new(None));
    if let Ok(mut held) = slot.lock() {
        *held = Some(ctx.clone());
    }
}

/// Ask for a frame after the system recorded a link. A no-op before a context is known.
fn wake() {
    let Some(slot) = CONTEXT.get() else { return };
    if let Ok(held) = slot.lock()
        && let Some(ctx) = held.as_ref()
    {
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::{FILLED, fill, offer, take};
    use sortlens_remote::link::PairingLink;
    use sortlens_ui::{ThemeKind, UiState};

    fn pin() -> String {
        format!("sha256:{}", "cd".repeat(32))
    }

    /// The door is read once and the last open wins; a blank string is not an open at all.
    #[test]
    fn a_link_is_read_once_and_the_last_open_wins() {
        let _ = take();
        offer("   ");
        assert_eq!(take(), None, "a blank string is not a link");
        offer("sortlens://pair?host=127.0.0.1&port=1&code=000000");
        assert!(take().is_some(), "an opened link is remembered");
        assert_eq!(take(), None, "and only once");
        offer("first");
        offer("second");
        assert_eq!(take().as_deref(), Some("second"), "the link on top is the one read");
    }

    /// A link fills exactly the fields a person would have typed, and pairs nothing.
    #[test]
    fn a_link_fills_the_form_and_spends_nothing() {
        let link = PairingLink::new("192.168.1.20", 52_114, &pin(), "448821").expect("a pairing link");
        let mut ui = UiState::new(ThemeKind::Charcoal, 0.0);
        assert_eq!(fill(&mut ui, &link), Some(FILLED));
        assert_eq!(ui.send_host, "192.168.1.20");
        assert_eq!(ui.send_port, "52114", "the field holds the digits it parses");
        assert_eq!(ui.send_fingerprint, pin());
        assert_eq!(ui.send_code, "448821");
        assert!(ui.connect_open, "the page holding the form is the one that opens");
        assert!(!ui.settings_open);
        assert!(!ui.send.paired, "a link is not a pairing");
    }

    /// A phone that already has a computer is not silently re-pointed at another one.
    #[test]
    fn a_paired_phone_is_not_repointed_by_a_link() {
        let link = PairingLink::new("127.0.0.1", 1, "", "000000").expect("a loopback link");
        let mut ui = UiState::new(ThemeKind::Charcoal, 0.0);
        ui.send.paired = true;
        ui.send_host = "kept.example".to_owned();
        assert_eq!(fill(&mut ui, &link), None);
        assert_eq!(ui.send_host, "kept.example", "the paired computer stays where it was");
    }
}
