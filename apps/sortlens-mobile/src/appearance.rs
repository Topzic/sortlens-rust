//! The phone's own light or dark appearance (SL-J10, M2).
//!
//! iOS tells an app how it should look through the window's user interface style, and a phone that
//! ignores it opens charcoal at noon and paper at midnight. This module reads the host's answer, maps
//! it to the suite's neutral pair — Paper for light, Charcoal for dark — and watches it so a change
//! while the app is frontmost reaches the frame that repaints. A preset the person chose explicitly
//! is never overridden; only `theme = "system"` follows the phone.
//!
//! The reader lives in `ios/main.m` and is handed to Rust at launch, like the PhotoKit functions, so
//! this library has no platform symbols of its own to resolve. Off iOS there is no reader and the
//! style is [`Style::Unspecified`], which resolves to the suite's default preset.
#![allow(unsafe_code)]

use std::sync::{Mutex, OnceLock};

use sortlens_ui::ThemeKind;

/// The phone's light/dark setting as the host reports it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Style {
    /// No answer: not iOS, or a build launched before the window has a trait collection.
    #[default]
    Unspecified,
    /// The phone is in light mode.
    Light,
    /// The phone is in dark mode.
    Dark,
}

impl Style {
    /// Map the host's integer without trusting a value it did not define: zero is iOS's own
    /// `UIUserInterfaceStyleUnspecified`, one is light, two is dark, and anything else is no answer
    /// rather than a guess that would pick a theme for the person.
    #[must_use]
    pub fn from_bridge(raw: i32) -> Self {
        match raw {
            1 => Self::Light,
            2 => Self::Dark,
            _ => Self::Unspecified,
        }
    }

    /// The preset this style asks for, or `None` when the host has no answer.
    ///
    /// The neutral pair of the suite's five: Paper is the near-white light preset, Charcoal the
    /// neutral dark one. Silver and Midnight stay the person's own choice.
    #[must_use]
    pub fn theme(self) -> Option<ThemeKind> {
        match self {
            Self::Light => Some(ThemeKind::Paper),
            Self::Dark => Some(ThemeKind::Charcoal),
            Self::Unspecified => None,
        }
    }
}

/// The id `config.toml` stores when the phone follows its own appearance rather than one preset.
pub const FOLLOW_PHONE: &str = "system";

/// The theme a saved theme id names under `style`.
///
/// `"system"` resolves through the phone's answer and falls back to the suite's default when there
/// is none (Android, the desktop, the frames before iOS has a trait collection); every other id is
/// the preset it spells, because a choice made on purpose outranks the OS.
#[must_use]
pub fn resolve(saved: &str, style: Style) -> ThemeKind {
    if saved == FOLLOW_PHONE {
        style.theme().unwrap_or_default()
    } else {
        ThemeKind::from_id(saved)
    }
}

/// The phone's appearance on this launch, or [`Style::Unspecified`] where no host reports one.
#[must_use]
pub fn style() -> Style {
    #[cfg(target_os = "ios")]
    {
        match bridge::get() {
            // SAFETY: the pointer was handed in by `ios/main.m` and returns a plain
            // `UIUserInterfaceStyle` integer.
            Some(read) => unsafe { Style::from_bridge(read()) },
            None => Style::Unspecified,
        }
    }
    #[cfg(not(target_os = "ios"))]
    {
        Style::Unspecified
    }
}

/// Whether this host can report the phone's appearance at all.
///
/// The phone's Settings dialog offers `Match phone appearance` only where this is true: a row that
/// promises a setting the host cannot read would be a lie, and Android has no reader yet.
#[must_use]
pub fn available() -> bool {
    #[cfg(target_os = "ios")]
    {
        bridge::get().is_some()
    }
    #[cfg(not(target_os = "ios"))]
    {
        false
    }
}

/// The appearance this process last painted, so a change can be told from every other frame.
#[derive(Clone, Copy, Debug)]
pub struct Watch {
    last: Style,
}

impl Watch {
    /// Start from the style `App::new` already used for the first frame.
    #[must_use]
    pub fn new(last: Style) -> Self {
        Self { last }
    }

    /// The host's style now, if it has changed since the last answer.
    pub fn poll(&mut self) -> Option<Style> {
        self.observe(style())
    }

    /// Answer `now` once: the same style twice is not a change, so a frame that already matches is
    /// not re-themed on every pass.
    pub fn observe(&mut self, now: Style) -> Option<Style> {
        if now == self.last {
            None
        } else {
            self.last = now;
            Some(now)
        }
    }
}

/// The egui context a trait change should wake.
///
/// The host's handler runs on UIKit's main thread outside a frame; the style itself is read by the
/// next frame, so all this has to do is ask for one. A context is installed on the first launch and
/// a late change before then is dropped rather than guessed.
static CONTEXT: OnceLock<Mutex<Option<egui::Context>>> = OnceLock::new();

/// Remember the context whose next frame reads the style.
pub fn remember(ctx: &egui::Context) {
    let slot = CONTEXT.get_or_init(|| Mutex::new(None));
    if let Ok(mut held) = slot.lock() {
        *held = Some(ctx.clone());
    }
}

/// Ask for a frame after the phone's appearance changed. Called from `ios/main.m` through
/// [`sortlens_mobile_appearance_changed`](crate::entry); a no-op before a context is known.
pub fn wake() {
    let Some(slot) = CONTEXT.get() else { return };
    if let Ok(held) = slot.lock()
        && let Some(ctx) = held.as_ref()
    {
        ctx.request_repaint();
    }
}

/// The reader `ios/main.m` hands in at launch.
#[cfg(target_os = "ios")]
mod bridge {
    use std::os::raw::c_int;
    use std::sync::OnceLock;

    /// Reads the window's `userInterfaceStyle`; 1 is light, 2 is dark, 0 is no answer.
    pub type StyleFn = unsafe extern "C" fn() -> c_int;

    static STYLE: OnceLock<StyleFn> = OnceLock::new();

    /// Called once from `ios/main.m` before the app runs. A second call is ignored, so one frame
    /// can never read a different reader from the next.
    #[unsafe(no_mangle)]
    pub extern "C" fn sortlens_mobile_register_appearance(read: StyleFn) {
        let _ = STYLE.set(read);
    }

    pub fn get() -> Option<StyleFn> {
        STYLE.get().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_phones_style_maps_light_and_dark_and_refuses_a_number_it_does_not_know() {
        assert_eq!(Style::from_bridge(1), Style::Light);
        assert_eq!(Style::from_bridge(2), Style::Dark);
        assert_eq!(Style::from_bridge(0), Style::Unspecified);
        assert_eq!(
            Style::from_bridge(7),
            Style::Unspecified,
            "a value this build does not know is no answer"
        );
        assert_eq!(Style::from_bridge(-1), Style::Unspecified);
    }

    #[test]
    fn a_phone_that_follows_its_appearance_opens_paper_by_day_and_charcoal_by_night() {
        assert_eq!(
            resolve(FOLLOW_PHONE, Style::Light),
            ThemeKind::Paper,
            "the light preset is the near-white one"
        );
        assert_eq!(
            resolve(FOLLOW_PHONE, Style::Dark),
            ThemeKind::Charcoal,
            "the dark preset is the neutral one"
        );
        assert_eq!(
            resolve(FOLLOW_PHONE, Style::Unspecified),
            ThemeKind::default(),
            "a host with no answer opens the suite's default, as every phone did before this module"
        );
    }

    #[test]
    fn a_chosen_preset_outranks_the_phone() {
        for kind in ThemeKind::ALL {
            if kind == ThemeKind::Paper || kind == ThemeKind::Charcoal {
                continue;
            }
            for style in [Style::Light, Style::Dark, Style::Unspecified] {
                assert_eq!(resolve(kind.id(), style), kind, "{} must survive {style:?}", kind.id());
            }
        }
        assert_eq!(
            resolve("paper", Style::Dark),
            ThemeKind::Paper,
            "a person who chose Paper at night keeps it"
        );
    }

    #[test]
    fn a_style_is_answered_once_and_the_same_style_is_not_a_change() {
        let mut watch = Watch::new(Style::Dark);
        assert_eq!(watch.observe(Style::Dark), None, "the frame that painted it is not a change");
        assert_eq!(
            watch.observe(Style::Light),
            Some(Style::Light),
            "a change is answered on the frame that sees it"
        );
        assert_eq!(watch.observe(Style::Light), None, "and only once");
        assert_eq!(
            watch.observe(Style::Unspecified),
            Some(Style::Unspecified),
            "iOS can lose its answer too"
        );
    }

    #[test]
    fn a_trait_change_wakes_the_frame_that_will_read_the_style() {
        let ctx = egui::Context::default();
        // A fresh context runs a couple of passes of its own; drain them so the question below is
        // only about the wake-up, not about egui's first frame.
        assert!(!drained(&ctx), "a context with nothing to do asks for no frame");
        remember(&ctx);
        wake();
        assert!(drained(&ctx), "the change asked for the frame that reads the style");
    }

    /// Run one empty pass and report whether the pass before it asked for an immediate repaint.
    fn drained(ctx: &egui::Context) -> bool {
        let mut asked = false;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ctx| {
            asked = ctx.requested_repaint_last_pass();
        });
        output.textures_delta.clear();
        asked
    }
}
