//! A pairing link the system opened (SL-J11.8).
//!
//! `sortlens_remote::link` owns the grammar; this module is the phone's door and the form fill.
//! The scene delegate in `ios/main.m` hands the URL UIKit opened to
//! [`sortlens_mobile_open_url`](crate::entry::sortlens_mobile_open_url), and Android's trampoline in
//! `android/main.rs` hands the intent's data, on a cold start and on every later open. Both call
//! [`claim`], which takes this app's links and swallows every other string here. The next frame
//! takes it once — two links between frames leave the later one, which is the one the person
//! opened last — and either fills the pairing form or says why it cannot.
//!
//! Nothing is paired by a link: it fills the address, the fingerprint and the code, and the person
//! still tests the connection and presses Pair, exactly as if they had typed it. A phone that is
//! already paired is not re-pointed by a link: forgetting the old computer is its own button.

use std::sync::{Mutex, OnceLock};

use sortlens_remote::link::PairingLink;
use sortlens_ui::UiState;

/// What a host handed over that no frame has read yet.
///
/// A refusal is remembered as itself rather than as a string, so nothing downstream can mistake it
/// for a link and parse it into a form. That is the whole point of the door below: a link this app
/// cannot use is a sentence, not a half-filled page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pending {
    /// A pairing link that the grammar accepted, waiting for the form.
    Link(String),
    /// Something this app was handed and will not use. The frame says so and changes nothing.
    Refused,
}

/// What the door made of the string a host handed over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    /// A pairing link: the next frame fills the form from it.
    Pairing,
    /// Text in this app's scheme that is not a pairing: refused before any field is touched.
    NotAPairing,
    /// Nothing to read — a blank string is not an open.
    Nothing,
}

/// What no frame has read yet.
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

/// Remember what a host handed over and ask for the frame that reads it.
///
/// The later of two opens between frames wins: both would fill the same form, and the one on top
/// is the one the person tapped.
fn offer(pending: Pending) {
    if let Ok(mut held) = PENDING.lock() {
        *held = Some(pending);
    }
    wake();
}

/// What a host handed over that no frame has read yet, if anything.
pub fn take() -> Option<Pending> {
    PENDING.lock().ok().and_then(|mut held| held.take())
}

/// The host's door: take a URL the system handed over, this app's or not (SL-J11.8).
///
/// The grammar is fixed, so the refusal is decided here rather than left to the caller — and it
/// must be. A link is checked *before* the form is touched, so a broken one cannot fill half of
/// it. The answer also has to be swallowed rather than raised: Android starts an activity for any
/// `sortlens:` URL a person taps through the scheme-only intent filter, a mistyped or stale one
/// included, and a refusal that travelled back to the host as an error would be the app quitting
/// on a stranger's string. A blank string is not an open and is dropped.
pub fn claim(url: &str) -> Claim {
    let url = url.trim();
    if url.is_empty() {
        return Claim::Nothing;
    }
    if PairingLink::from_uri(url).is_ok() {
        offer(Pending::Link(url.to_owned()));
        return Claim::Pairing;
    }
    offer(Pending::Refused);
    Claim::NotAPairing
}

/// What the frame says when the door refused a link and left the form alone.
///
/// It names nothing about the string: the person tapped a link and this app cannot use it, which
/// is the whole of what they need. The reason a *pairing* link is refused is the grammar's own
/// sentence and is said by the parser's caller.
pub const NOT_A_PAIRING_LINK: &str = "That link is not a pairing link; the form is unchanged.";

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
    use super::{Claim, FILLED, Pending, claim, fill, take};
    use sortlens_remote::link::PairingLink;
    use sortlens_ui::{ThemeKind, UiState};

    fn pin() -> String {
        format!("sha256:{}", "cd".repeat(32))
    }

    /// The door is read once and the last open wins; a blank string is not an open at all.
    #[test]
    fn a_link_is_read_once_and_the_last_open_wins() {
        let _ = take();
        assert_eq!(claim("   "), Claim::Nothing, "a blank string is not a link");
        assert_eq!(take(), None, "and it remembers nothing to say");
        let first = "sortlens://pair?host=127.0.0.1&port=1&code=000000";
        assert_eq!(claim(first), Claim::Pairing);
        assert_eq!(take(), Some(Pending::Link(first.to_owned())), "an opened link is remembered");
        assert_eq!(take(), None, "and only once");
        assert_eq!(claim("first"), Claim::NotAPairing);
        assert_eq!(claim(first), Claim::Pairing);
        assert_eq!(take(), Some(Pending::Link(first.to_owned())), "the link on top is the one read");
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

    /// Android's intent filter carries the scheme alone, so a start can be any `sortlens:` string:
    /// a mistyped link, a stale one, or another app's. The door reads it, refuses it, and remembers
    /// the refusal as itself — never as a link a frame could parse into a half-filled form — so a
    /// stranger's string costs a sentence rather than the app.
    #[test]
    fn a_link_that_is_not_a_pairing_is_refused_before_the_form_sees_it() {
        let _ = take();
        assert_eq!(claim("https://example.com/sortlens"), Claim::NotAPairing);
        assert_eq!(take(), Some(Pending::Refused), "the refusal carries no link to fill from");
        assert_eq!(claim("sortlens://pair?host=192.168.1.20&port=52114"), Claim::NotAPairing);
        assert_eq!(
            take(),
            Some(Pending::Refused),
            "a portable link without its pin would send the code unproven"
        );
        assert_eq!(
            claim("sortlens://pair?host=127.0.0.1&port=9&code=12"),
            Claim::NotAPairing,
            "a short code"
        );
        assert_eq!(take(), Some(Pending::Refused));
    }

    /// The grammar this app prints is the grammar its door reads: a real pairing link is a
    /// `Pairing`, and the frame is handed the very string the desktop wrote.
    #[test]
    fn the_door_reads_the_link_this_app_writes() {
        let _ = take();
        let link = PairingLink::new("192.168.1.20", 52_114, &pin(), "448821").expect("a pairing link");
        let uri = link.to_uri();
        assert_eq!(claim(&uri), Claim::Pairing, "its own link is read");
        assert_eq!(take(), Some(Pending::Link(uri.clone())));
        let loopback = PairingLink::new("127.0.0.1", 1, "", "000000").expect("a loopback link");
        assert_eq!(claim(&loopback.to_uri()), Claim::Pairing, "a plain loopback link is read too");
    }
}
