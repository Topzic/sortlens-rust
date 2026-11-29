//! The host's foreground count, so the app can tell a resume from any other frame (SL-J10, M1).
//!
//! iOS does not tell a file-reading app that the Files app changed its Documents folder, and a
//! backgrounded app may not run a frame while it is away. The scene delegate counts each
//! activation at the host; this module turns that count into "the person came back", which the
//! app uses to look at its own folders again.

#![allow(unsafe_code)]

/// The last activation this process answered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Generation {
    seen: u64,
}

impl Generation {
    #[must_use]
    pub const fn new(seen: u64) -> Self {
        Self { seen }
    }

    /// Answer whether `current` is an activation this process has not answered yet. The first
    /// caller for a generation is the only one that hears `true`.
    pub fn accept(&mut self, current: u64) -> bool {
        if current == self.seen {
            return false;
        }
        self.seen = current;
        true
    }
}

#[cfg(target_os = "ios")]
mod bridge {
    use std::sync::OnceLock;

    pub type Activation = unsafe extern "C" fn() -> u64;

    static ACTIVATION: OnceLock<Activation> = OnceLock::new();

    /// Called once from `ios/main.m` before the event loop starts. A second call is ignored, as
    /// with the photo bridge.
    #[unsafe(no_mangle)]
    pub extern "C" fn sortlens_mobile_register_activation(generation: Activation) {
        let _ = ACTIVATION.set(generation);
    }

    pub fn current() -> u64 {
        match ACTIVATION.get() {
            // SAFETY: the pointer was handed in by `ios/main.m`; it loads a counter.
            Some(generation) => unsafe { generation() },
            None => 0,
        }
    }
}

/// The host's activation count, or 0 on a build whose host has none.
#[must_use]
pub fn current() -> u64 {
    #[cfg(target_os = "ios")]
    {
        bridge::current()
    }
    #[cfg(not(target_os = "ios"))]
    {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A resume is a changed count, answered once: the frame that follows the same activation is
    /// not a second resume, and a count that skipped numbers is still one return.
    #[test]
    fn a_generation_is_one_return_to_the_front() {
        let mut generation = Generation::new(7);
        assert!(!generation.accept(7), "a frame with no activation in between is not a resume");
        assert!(generation.accept(8), "the host's count moved");
        let mut launched = Generation::new(0);
        assert!(launched.accept(1), "a process that starts at zero hears its launch");
        assert!(!generation.accept(8), "the same activation is answered once");
        assert!(generation.accept(10), "a skipped count is still one return");
    }
}
