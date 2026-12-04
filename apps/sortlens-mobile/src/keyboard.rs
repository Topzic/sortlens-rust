//! The phone's on-screen keyboard (SL-J10, M1 host bridge; M2's keyboard gate consumes it).
//!
//! iOS draws the keyboard over the window instead of resizing it, so an app laid out against the
//! whole window paints its bottom bar and the end of its list underneath the keys. The host reports
//! the height the keyboard takes from the window's bottom edge, in points, and the frame after it
//! lays the shell out above that edge. A hardware keyboard, a floating iPad keyboard that does not
//! reach the bottom edge, and every non-iOS host report zero, leaving their layout unchanged.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

/// The height in points the host last reported, as `f32` bits (zero means no keyboard).
static INSET: AtomicU32 = AtomicU32::new(0);

/// The height the keyboard covers at the bottom of the window, in points; zero when it is down.
#[must_use]
pub fn inset() -> f32 {
    f32::from_bits(INSET.load(Ordering::Relaxed))
}

/// Record the height the host's keyboard covers and ask for a frame when it changed.
///
/// The host calls this from UIKit's main thread between frames. A number that is not finite and
/// positive is the keyboard down: a NaN would empty every rectangle derived from it. UIKit may
/// repeat the same end frame while the keyboard animates, so only a changed height wakes the app.
pub fn set(points: f64) {
    let height = sanitize(points as f32);
    let previous = INSET.swap(height.to_bits(), Ordering::Relaxed);
    if f32::from_bits(previous) != height {
        wake();
    }
}

/// A reported height as a layout inset: points above zero, or zero.
fn sanitize(points: f32) -> f32 {
    if points.is_finite() && points > 0.0 { points } else { 0.0 }
}

/// The context whose next frame reads a keyboard height.
static CONTEXT: OnceLock<Mutex<Option<egui::Context>>> = OnceLock::new();

/// Remember the context whose next frame reads a keyboard height.
pub fn remember(ctx: &egui::Context) {
    let slot = CONTEXT.get_or_init(|| Mutex::new(None));
    if let Ok(mut held) = slot.lock() {
        *held = Some(ctx.clone());
    }
}

/// Ask for a frame after the keyboard moved. A no-op before a context is known.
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
    use super::{inset, sanitize, set};

    #[test]
    fn a_keyboard_height_is_a_finite_number_of_points_or_zero() {
        assert_eq!(sanitize(336.0), 336.0);
        assert_eq!(sanitize(0.0), 0.0, "no keyboard is no inset");
        assert_eq!(sanitize(-12.0), 0.0, "a keyboard cannot take negative room");
        assert_eq!(sanitize(f32::NAN), 0.0, "a broken frame must not empty the layout");
        assert_eq!(sanitize(f32::INFINITY), 0.0);
    }

    #[test]
    fn the_frame_reads_the_height_the_host_last_reported() {
        set(0.0);
        assert_eq!(inset(), 0.0);
        set(336.0);
        assert_eq!(inset(), 336.0);
        set(f64::NAN);
        assert_eq!(inset(), 0.0, "a broken frame reports the keyboard down");
        set(0.0);
    }
}
