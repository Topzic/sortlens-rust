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
    crate::launch::install_panic_hook(&data_dir);
    crate::launch::record_now(&data_dir, crate::launch::Event::Launch, "the host reached Rust");
    if let Err(error) = crate::run(ios_native_options(), data_dir.clone()) {
        crate::launch::record_now(&data_dir, crate::launch::Event::Run, &error.to_string());
        eprintln!("sortlens: {error}");
    }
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
