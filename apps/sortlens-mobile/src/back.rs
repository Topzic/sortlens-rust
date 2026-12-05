//! The phone's system back (SL-J10, M2).
//!
//! iOS's left-edge pan is the platform's back gesture, but this app draws an egui surface instead of
//! a `UINavigationController`, so UIKit has no stack to pop. The recognizer in `ios/main.m` records
//! the request here and wakes a frame; the app reads it once per pass and hands the shell a flag,
//! which closes the viewer's top layer first and then the viewer itself. Android's back key needs no
//! bridge of its own: winit delivers it as `Key::BrowserBack`, which the shell folds into the same
//! `system_back` request, so this module is only the iOS half of that promise.
//!
//! A request is counted rather than latched so two backs between frames stay two requests: the shell
//! answers the first and the second is still there for the next pass. The reader is a no-op on a host
//! with no recognizer (Android, the desktop, tests), and it never blocks a frame on a lock it cannot
//! take.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// Backs requested since the process started. Monotonic, so a watcher can tell "none" from "two".
static REQUESTS: AtomicU64 = AtomicU64::new(0);

/// Record that the system asked to go back.
///
/// Called from `ios/main.m` through
/// [`sortlens_mobile_system_back`](crate::entry::sortlens_mobile_system_back); the tests call it
/// directly because there is no UIKit in a host run.
pub fn request() {
    REQUESTS.fetch_add(1, Ordering::Relaxed);
    wake();
}

/// How many backs have been requested in this process.
fn count() -> u64 {
    REQUESTS.load(Ordering::Relaxed)
}

/// The backs a frame has not answered yet.
#[derive(Clone, Copy, Debug)]
pub struct Watch {
    last: u64,
}

impl Watch {
    /// Start from the count already reached, so a launch does not answer a back from before it.
    #[must_use]
    pub fn new() -> Self {
        Self { last: count() }
    }

    /// Whether a request arrived since the last call. The count is the answer, not a flag, so two
    /// backs in one frame are not collapsed into one.
    pub fn poll(&mut self) -> bool {
        let now = count();
        if now == self.last {
            false
        } else {
            self.last = now;
            true
        }
    }
}

impl Default for Watch {
    fn default() -> Self {
        Self::new()
    }
}

/// The egui context a back should wake.
///
/// The recognizer runs on UIKit's main thread between frames; the flag itself is read by the next
/// frame, so all this has to do is ask for one. A context is installed at launch and a request
/// before then is dropped rather than guessed.
static CONTEXT: OnceLock<Mutex<Option<egui::Context>>> = OnceLock::new();

/// Remember the context whose next frame reads a back.
pub fn remember(ctx: &egui::Context) {
    let slot = CONTEXT.get_or_init(|| Mutex::new(None));
    if let Ok(mut held) = slot.lock() {
        *held = Some(ctx.clone());
    }
}

/// Ask for a frame after the system recorded a back. A no-op before a context is known.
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
    use super::{Watch, request};

    #[test]
    fn a_system_back_is_reported_once() {
        let mut watch = Watch::new();
        assert!(!watch.poll(), "a fresh watch has no request");
        request();
        assert!(watch.poll(), "the host's back arrives");
        assert!(!watch.poll(), "and is answered once");
    }
}
