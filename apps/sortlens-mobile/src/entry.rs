//! The entry points a phone host calls.
//!
//! These are the only unsafe-adjacent items in the application: a C symbol the platform looks up by
//! name. Each does the minimum — find the app's private directory, build the options — and hands over
//! to [`crate::run`].
#![allow(unsafe_code)]

/// Android: the native activity's entry. `android-activity` calls it on the app's main thread with
/// the handle the window system needs.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    let data_dir = app
        .internal_data_path()
        .unwrap_or_else(|| std::path::PathBuf::from("/data/local/tmp/sortlens"));
    let options = eframe::NativeOptions {
        android_app: Some(app),
        ..Default::default()
    };
    if let Err(error) = crate::run(options, data_dir) {
        eprintln!("sortlens: {error}");
    }
}

/// iOS: called from the app's `main` (`ios/main.m` is one line: `sortlens_ios_main();`). The
/// event loop owns the thread from here and does not return.
///
/// Rust's stderr is not a place a phone can show, so the launch and any failure that ends it are
/// written to [`crate::launch`] under the app's private directory. `cargo xtask ios sim` reads the
/// newest entry back after launching, which turns a silent black screen into the reason for it.
#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub extern "C" fn sortlens_ios_main() {
    let data_dir = crate::places::ios_data_dir();
    let _ = std::fs::create_dir_all(&data_dir);
    crate::launch::remember_dir(&data_dir);
    crate::launch::install_panic_hook(&data_dir);
    crate::launch::record_now(&data_dir, crate::launch::Event::Launch, "the host reached Rust");
    if let Err(error) = crate::run(ios_native_options(), data_dir.clone()) {
        crate::launch::record_now(&data_dir, crate::launch::Event::Run, &error.to_string());
        eprintln!("sortlens: {error}");
    }
}

/// iOS: the scene delegate calls this when the app becomes active, with the count it just took.
/// Recording here rather than in the delegate keeps the capped, atomic report in one owner; a
/// build that has not chosen its directory yet drops the event instead of guessing a path.
///
/// The five functions below are the host's only other entry points besides `sortlens_ios_main`.
#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub extern "C" fn sortlens_mobile_scene_foreground(generation: u64) {
    if let Some(directory) = crate::launch::remembered_dir() {
        crate::launch::record_scene(directory, generation, crate::launch::ScenePhase::Foreground);
    }
}

/// iOS: the scene delegate calls this as the app enters the background, with the activation it
/// last answered. A departure followed by a foreground line is what a resume looks like in the
/// report, so a stuck app is distinguishable from one that never left the front.
#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub extern "C" fn sortlens_mobile_scene_background(generation: u64) {
    if let Some(directory) = crate::launch::remembered_dir() {
        crate::launch::record_scene(directory, generation, crate::launch::ScenePhase::Background);
    }
}

/// iOS: the window's trait handler calls this when the phone switches between light and dark. The
/// integer is not trusted here to be a theme — the next frame reads it through the bridge and
/// maps it — so this only asks for that frame, and a change made while the app is frontmost never
/// waits for a tap. Before the first context is remembered, the call is dropped rather than guessed.
#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub extern "C" fn sortlens_mobile_appearance_changed() {
    crate::appearance::wake();
}

/// iOS: the window's left-edge recognizer calls this when a back pan ends. This app is not a
/// `UINavigationController`, so there is no stack to pop; the request is remembered and the viewer
/// closes its top layer, then itself, on the next frame. A no-op before the app remembers a context.
#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub extern "C" fn sortlens_mobile_system_back() {
    crate::back::request();
}

/// The URL the system opened, from either phone host (SL-J11.8): iOS's scene delegate on a cold
/// start through the scene's connection options and on every later open through
/// `openURLContexts`, and Android's trampoline for the intent that started the activity and for
/// every intent delivered while it runs. The grammar and the form fill live in Rust, so this only
/// copies the string.
///
/// iOS routes by the scheme the bundle declares, so nothing else reaches here. Android starts an
/// activity for any `sortlens:` URL a person taps through its intent filter, which carries only the
/// scheme, so a mistyped or older link does reach here: the door swallows it (it is not a pairing
/// link) and the next frame says so. A refusal that travelled back to the host would be a
/// non-zero exit, which is the app quitting on a stranger's string.
///
/// # Safety
///
/// `url` must be a NUL-terminated UTF-8 string the caller owns for the duration of the call.
#[cfg(any(target_os = "ios", target_os = "android"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sortlens_mobile_open_url(url: *const std::ffi::c_char) -> i32 {
    if url.is_null() {
        return 0;
    }
    // SAFETY: the caller passes the UTF-8 bytes of a string it owns for this call.
    let text = unsafe { std::ffi::CStr::from_ptr(url) };
    let claim = text.to_str().map(crate::pairlink::claim).unwrap_or(crate::pairlink::Claim::Nothing);
    i32::from(claim == crate::pairlink::Claim::Pairing)
}

/// iOS: the window's keyboard observer calls this with the height, in points, of the part of the
/// window the keyboard covers, and zero when it is down. UIKit delivers the frame between the
/// app's frames, so the keyboard is read as a layout inset by the frame that follows.
#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub extern "C" fn sortlens_mobile_keyboard_inset(points: f64) {
    crate::keyboard::set(points);
}

/// eframe's default asks the GPU for wgpu's default limits, and the iOS Simulator's Metal adapter
/// offers fewer (15 inter-stage shader variables against the default 16), so the default device
/// request fails and the app quits at launch. Asking for the default limits clamped to what the
/// adapter reports starts everywhere; a device that offers the defaults gets exactly them.
#[cfg(target_os = "ios")]
fn ios_native_options() -> eframe::NativeOptions {
    use eframe::egui_wgpu::{WgpuSetup, WgpuSetupCreateNew};
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    let request = setup.device_descriptor.clone();
    setup.device_descriptor = std::sync::Arc::new(move |adapter| {
        let mut descriptor = request(adapter);
        descriptor.required_limits = descriptor.required_limits.or_worse_values_from(&adapter.limits());
        descriptor
    });
    let mut options = eframe::NativeOptions::default();
    options.wgpu_options.wgpu_setup = WgpuSetup::CreateNew(setup);
    options
}
