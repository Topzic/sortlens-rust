//! The iOS host (SL-J10, M1): the .app bundle a simulator or a device installs, and the path that
//! builds, links, installs and launches it.
//!
//! "cargo xtask ios sim" builds the phone crate for the host's simulator architecture, writes the
//! bundle metadata, links the Rust static library against ios/main.m with the SDK Xcode currently
//! ships, installs the bundle on the booted simulator and launches it. "cargo xtask ios device"
//! builds and links the same way for a device and stops there: signing is the owner's identity and
//! never happens here.
//!
//! The metadata is generated from Rust data rather than committed as a file, so "cargo test -p
//! xtask" can assert the keys iOS will not launch without on a machine with no Xcode. The link
//! names the SDK that xcrun reports and never overrides the platform version: the old launchable
//! build stamped sdk 18.0 while linking Xcode 27's SDK, which hid the very incompatibility the
//! scene manifest in this module fixes.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::font_manifest;

/// The bundle identifier the phone host installs under. The Android package in
/// apps/sortlens-mobile/Cargo.toml is the same name.
pub const BUNDLE_ID: &str = "app.sortlens.mobile";

/// The executable inside the bundle, which is also the name ios/main.m builds.
pub const EXECUTABLE: &str = "Sortlens";

/// The oldest iOS the host supports: what winit 0.30 and the shell already ask for.
pub const MINIMUM_OS: &str = "15.0";

/// The launch report the Rust entry point writes, relative to the app's data container. The file
/// and its directory are the mobile crate's contract (`launch::FILE`, `places::ios_data_dir`);
/// `cargo xtask ios sim` reads it back after launching so a black screen has a reason.
pub const LAUNCH_REPORT: &str = "Library/Application Support/Sortlens/launch-report.log";

/// How long a launched app has to write a report before the command calls it a silent death.
pub const LAUNCH_REPORT_WAIT: Duration = Duration::from_secs(10);

/// The delegate class ios/main.m implements and the scene manifest names.
pub const SCENE_DELEGATE: &str = "SortlensSceneDelegate";

/// The usage descriptions the host will need before it reads the photo library or talks to a paired
/// desktop. Both paths are still being built out (M2/M7); the strings are here so a permission is
/// never asked for under a placeholder.
pub const USAGE_DESCRIPTIONS: &[(&str, &str)] = &[
    (
        "NSPhotoLibraryUsageDescription",
        "Sortlens reads the photos you allow so it can show them and build its catalog on this device.",
    ),
    (
        "NSLocalNetworkUsageDescription",
        "Sortlens connects to the Sortlens desktop you pair with on your local network.",
    ),
];

/// The Objective-C files the host compiles into the bundle, in link order. `main.m` is the scene
/// bridge; `photos.m` is the PhotoKit bridge (SL-J10, M3), which is a separate file so the iOS
/// host's one unrelated fix is not the only place platform code lives.
pub const HOST_SOURCES: &[&str] = &["main.m", "photos.m"];

/// Frameworks the Rust static library leaves to the final link. Every one is public UIKit or a
/// framework the shell's crates already use; the list is spelled out so a missing one fails here
/// with a name instead of as an unexplained undefined symbol.
pub const FRAMEWORKS: &[&str] = &[
    "UIKit",
    "Foundation",
    "Metal",
    "QuartzCore",
    "CoreGraphics",
    "CoreText",
    "Security",
    "CoreFoundation",
    "AudioToolbox",
    "UniformTypeIdentifiers",
    "CoreServices",
    "SystemConfiguration",
    "Photos",
    "CoreLocation",
    "ImageIO",
    "MetalKit",
];

/// System libraries the static library's C dependencies link against: ICU for the map expression
/// evaluator, iconv and resolv for the network stack, objc and libc++ for the Rust runtime.
pub const SYSTEM_LIBRARIES: &[&str] = &["icucore", "iconv", "resolv", "objc", "c++"];

/// A build the host can be linked for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Platform {
    /// Apple Silicon or Intel simulator, installed on the booted device with simctl.
    Simulator,
    /// A physical device: linked here, signed by the owner, installed with Xcode.
    Device,
}

impl Platform {
    /// The name the command line takes.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "sim" | "simulator" => Some(Self::Simulator),
            "device" => Some(Self::Device),
            _ => None,
        }
    }

    /// The Rust target triple the crate is compiled for.
    pub fn rust_target(self) -> &'static str {
        match self {
            Self::Device => "aarch64-apple-ios",
            Self::Simulator => {
                if cfg!(target_arch = "aarch64") {
                    "aarch64-apple-ios-sim"
                } else {
                    "x86_64-apple-ios-sim"
                }
            }
        }
    }

    /// The architecture clang links.
    pub fn arch(self) -> &'static str {
        match self {
            Self::Device => "arm64",
            Self::Simulator => {
                if cfg!(target_arch = "aarch64") {
                    "arm64"
                } else {
                    "x86_64"
                }
            }
        }
    }

    /// The SDK xcrun names.
    pub fn sdk(self) -> &'static str {
        match self {
            Self::Device => "iphoneos",
            Self::Simulator => "iphonesimulator",
        }
    }

    /// The deployment target clang stamps, which is the minimum this host supports.
    pub fn minimum_flag(self) -> &'static str {
        match self {
            Self::Device => "-mios-version-min=15.0",
            Self::Simulator => "-mios-simulator-version-min=15.0",
        }
    }

    /// The directory under target/ios this platform's bundle is written to, so the two do not
    /// overwrite each other.
    pub fn directory(self) -> &'static str {
        match self {
            Self::Device => "device",
            Self::Simulator => "simulator",
        }
    }
}

/// The bundle's Info.plist. "version" is the workspace version, passed in rather than read here so
/// the test can fix it.
pub fn plist(version: &str) -> String {
    let mut rows = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    rows.push_str("<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n");
    rows.push_str("<plist version=\"1.0\">\n<dict>\n");
    let mut add = |key: &str, value: &str| {
        rows.push_str(&format!("  <key>{key}</key>\n  <string>{value}</string>\n"));
    };
    add("CFBundleDisplayName", EXECUTABLE);
    add("CFBundleExecutable", EXECUTABLE);
    add("CFBundleIdentifier", BUNDLE_ID);
    add("CFBundleName", EXECUTABLE);
    add("CFBundlePackageType", "APPL");
    add("CFBundleShortVersionString", version);
    add("CFBundleVersion", "1");
    add("MinimumOSVersion", MINIMUM_OS);
    for (key, value) in USAGE_DESCRIPTIONS {
        add(key, value);
    }
    // A phone has no folder dialog, so the Files app is how photos reach the app's own Documents
    // folder: these two keys put "Sortlens" under "On My iPhone" and let a photo be opened in place.
    // Without them `Add photos` would scan a folder the person has no way to fill from the phone.
    // The Photos library itself is M3; this is the folder source M2 can finish first.
    rows.push_str("  <key>UIFileSharingEnabled</key>\n  <true/>\n");
    rows.push_str("  <key>LSSupportsOpeningDocumentsInPlace</key>\n  <true/>\n");
    rows.push_str("  <key>UIDeviceFamily</key>\n  <array><integer>1</integer><integer>2</integer></array>\n");
    rows.push_str("  <key>UILaunchScreen</key>\n  <dict/>\n");
    rows.push_str("  <key>UISupportedInterfaceOrientations</key>\n  <array><string>UIInterfaceOrientationPortrait</string><string>UIInterfaceOrientationLandscapeLeft</string><string>UIInterfaceOrientationLandscapeRight</string></array>\n");
    rows.push_str("  <key>UISupportedInterfaceOrientations~ipad</key>\n  <array><string>UIInterfaceOrientationPortrait</string><string>UIInterfaceOrientationPortraitUpsideDown</string><string>UIInterfaceOrientationLandscapeLeft</string><string>UIInterfaceOrientationLandscapeRight</string></array>\n");
    rows.push_str("  <key>UIApplicationSceneManifest</key>\n  <dict>\n");
    rows.push_str("    <key>UIApplicationSupportsMultipleScenes</key>\n    <false/>\n");
    rows.push_str("    <key>UISceneConfigurations</key>\n    <dict>\n");
    rows.push_str("      <key>UIWindowSceneSessionRoleApplication</key>\n      <array><dict>\n");
    rows.push_str("        <key>UISceneConfigurationName</key>\n        <string>Default Configuration</string>\n");
    rows.push_str(&format!(
        "        <key>UISceneDelegateClassName</key>\n        <string>{SCENE_DELEGATE}</string>\n"
    ));
    rows.push_str("      </dict></array>\n    </dict>\n  </dict>\n");
    rows.push_str("</dict>\n</plist>\n");
    rows
}

/// The arguments that link the compiled host and the Rust static library into the bundle's
/// executable. Kept separate from the command so the test can read what a device would do.
pub fn link_arguments(platform: Platform, sdk: &str, objects: &[PathBuf], library: &Path, executable: &Path) -> Vec<String> {
    let mut args = vec![
        "-arch".to_string(),
        platform.arch().to_string(),
        "-isysroot".to_string(),
        sdk.to_string(),
        platform.minimum_flag().to_string(),
    ];
    args.extend(objects.iter().map(|object| object.display().to_string()));
    args.push(library.display().to_string());
    args.push("-o".to_string());
    args.push(executable.display().to_string());
    for framework in FRAMEWORKS {
        args.push("-framework".to_string());
        args.push((*framework).to_string());
    }
    for library in SYSTEM_LIBRARIES {
        args.push(format!("-l{library}"));
    }
    args
}

/// The cargo invocation that produces the iOS artefact the host links.
///
/// The crate also declares a `cdylib` for Android, and `cargo build` would link that dylib for the
/// iOS target too. Its Keychain calls are C symbols the iOS host defines in `ios/main.m` at the
/// final link, not in the Rust archive, so that unused dylib link fails on
/// `sortlens_mobile_secret_*`. The iOS host consumes only the static library, so ask cargo for
/// exactly that.
#[must_use]
pub fn cargo_arguments(platform: Platform) -> Vec<String> {
    vec![
        "rustc".to_string(),
        "-p".to_string(),
        "sortlens-mobile".to_string(),
        "--release".to_string(),
        "--target".to_string(),
        platform.rust_target().to_string(),
        "--lib".to_string(),
        "--crate-type".to_string(),
        "staticlib".to_string(),
    ]
}

/// Build the bundle for "platform" and return the .app path. The install and launch are a separate
/// step so a device build can stop after the link.
pub fn build(platform: Platform) -> Result<PathBuf, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or_else(|| "xtask has no workspace root".to_string())?;
    if !std_installed(platform.rust_target()) {
        return Err(format!(
            "the {} standard library is not installed; run `rustup target add {}` with this project's env",
            platform.rust_target(),
            platform.rust_target()
        ));
    }
    let target_dir = root.join("target");
    let work = target_dir.join("ios").join(platform.directory());
    let app = work.join(format!("{EXECUTABLE}.app"));
    fs::create_dir_all(&app).map_err(|error| format!("{}: {error}", app.display()))?;
    let plist_path = app.join("Info.plist");
    fs::write(&plist_path, plist(env!("CARGO_PKG_VERSION"))).map_err(|error| format!("{}: {error}", plist_path.display()))?;

    let mut cargo = Command::new("cargo");
    cargo
        .args(cargo_arguments(platform))
        .current_dir(root)
        // Without this, cc-rs stamps the C dependencies (ring, sqlite, tract's kernels) with the
        // SDK's own version, and the link warns that they were built for iOS 27.2 while the host
        // links for 15.0. The Rust objects already carry 14.0.
        .env("IPHONEOS_DEPLOYMENT_TARGET", MINIMUM_OS);
    if let Some(scripts) = font_trim() {
        cargo.env("CRAFT_FONTS_SCRIPTS", scripts);
    }
    let status = cargo.status().map_err(|error| format!("could not run cargo: {error}"))?;
    if !status.success() {
        return Err(format!("cargo build for {} failed", platform.rust_target()));
    }

    let sdk = sdk_path(platform)?;
    let mut objects = Vec::with_capacity(HOST_SOURCES.len());
    for name in HOST_SOURCES {
        let source = root.join("apps/sortlens-mobile/ios").join(name);
        let object = work.join(Path::new(name).with_extension("o"));
        compile(platform, &sdk, &source, &object)?;
        objects.push(object);
    }
    let library = target_dir.join(platform.rust_target()).join("release").join("libsortlens_mobile.a");
    if !library.is_file() {
        return Err(format!("{} was not built", library.display()));
    }
    let executable = app.join(EXECUTABLE);
    let args = link_arguments(platform, &sdk, &objects, &library, &executable);
    let status = Command::new("clang")
        .args(&args)
        .status()
        .map_err(|error| format!("could not run clang: {error}"))?;
    if !status.success() {
        return Err("clang could not link the iOS host".to_string());
    }
    Ok(app)
}

/// Install the built bundle on the booted simulator and launch it. A previous copy is terminated
/// first so the new binary replaces the one still running.
///
/// `simctl launch` reports the process it started, not that the app reached a frame: the scene and
/// GPU fixes before this were both proved by hand because a build that quit at launch looked like a
/// launch. The app now writes [`LAUNCH_REPORT`] as it starts and if `run` fails, and this reads the
/// newest entry back. No report, or a failure as the newest entry, fails the command with the app's
/// own words instead of leaving a black screen.
pub fn install_and_launch(app: &Path) -> Result<(), String> {
    let app = app.to_str().ok_or_else(|| format!("{} is not a UTF-8 path", app.display()))?;
    let _ = Command::new("xcrun").args(["simctl", "terminate", "booted", BUNDLE_ID]).status();
    crate::run("xcrun", &["simctl", "install", "booted", app])?;
    let started = unix_now();
    crate::run("xcrun", &["simctl", "launch", "booted", BUNDLE_ID])?;
    let report = data_container()?.join(LAUNCH_REPORT);
    let first = wait_for_report(&report, started)?;
    // A crash just after the first line would otherwise look healthy: let the app settle, then
    // let a newer failure win over the launch that was seen.
    std::thread::sleep(Duration::from_millis(1200));
    let text = fs::read_to_string(&report).unwrap_or_default();
    if let Some(failure) = report_failure(&text, started) {
        return Err(format!(
            "the app launched and then reported {}: {}",
            failure.event.name(),
            failure.message
        ));
    }
    let entry = newest_report(&text).filter(|entry| entry.at >= started).unwrap_or(first);
    println!(
        "launched {}; the newest report line is {} at {}",
        BUNDLE_ID,
        entry.event.name(),
        entry.at
    );
    Ok(())
}

/// What a launch report line says happened.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LaunchEvent {
    Launch,
    Run,
    Panic,
    Foreground,
    Background,
}

impl LaunchEvent {
    fn name(self) -> &'static str {
        match self {
            Self::Launch => "launch",
            Self::Run => "run",
            Self::Panic => "panic",
            Self::Foreground => "foreground",
            Self::Background => "background",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        match name {
            "launch" => Some(Self::Launch),
            "run" => Some(Self::Run),
            "panic" => Some(Self::Panic),
            "foreground" => Some(Self::Foreground),
            "background" => Some(Self::Background),
            _ => None,
        }
    }

    fn is_failure(self) -> bool {
        matches!(self, Self::Run | Self::Panic)
    }
}

/// One parsed line of the app's launch report.
#[derive(Clone, PartialEq, Eq, Debug)]
struct ReportEntry {
    at: u64,
    event: LaunchEvent,
    message: String,
}

/// A report line is `microseconds<TAB>event<TAB>message`; anything else is a line this build did not
/// write and is ignored, so a partial write cannot become a fake failure.
fn parse_report_line(line: &str) -> Option<ReportEntry> {
    let mut parts = line.splitn(3, '\t');
    let at = parts.next()?.parse().ok()?;
    let event = LaunchEvent::parse(parts.next()?)?;
    let message = parts.next().unwrap_or_default().to_string();
    Some(ReportEntry { at, event, message })
}

/// The report's newest parseable entry, or `None` for no report at all.
fn newest_report(report: &str) -> Option<ReportEntry> {
    report.lines().rev().find_map(parse_report_line)
}

/// The newest failure at or after `since`, if the launch wrote one. An older failure from a
/// previous run is not this launch's failure.
fn report_failure(report: &str, since: u64) -> Option<ReportEntry> {
    let entry = newest_report(report)?;
    (entry.at >= since && entry.event.is_failure()).then_some(entry)
}

/// Wait for a report line from this launch, because `simctl launch` returns before Rust runs.
fn wait_for_report(path: &Path, since: u64) -> Result<ReportEntry, String> {
    let deadline = Instant::now() + LAUNCH_REPORT_WAIT;
    loop {
        if let Some(entry) = read_newest(path).filter(|entry| entry.at >= since) {
            return Ok(entry);
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "the app was installed and launched but wrote no report within {} s at {}; it likely died before Rust ran",
                LAUNCH_REPORT_WAIT.as_secs(),
                path.display()
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn read_newest(path: &Path) -> Option<ReportEntry> {
    let report = fs::read_to_string(path).ok()?;
    newest_report(&report)
}

/// The app's data container on the booted simulator, as simctl names it.
fn data_container() -> Result<PathBuf, String> {
    let output = Command::new("xcrun")
        .args(["simctl", "get_app_container", "booted", BUNDLE_ID, "data"])
        .output()
        .map_err(|error| format!("could not run xcrun: {error}"))?;
    if !output.status.success() {
        return Err(format!("simctl could not name the data container of {BUNDLE_ID}"));
    }
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if path.is_empty() {
        return Err(format!("simctl named an empty data container for {BUNDLE_ID}"));
    }
    Ok(PathBuf::from(path))
}

/// Microseconds since the Unix epoch, finer than the second a relaunch can share with the
/// failure it replaces.
fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_micros()).unwrap_or(u64::MAX))
}

/// The font trim "cargo xtask mobile" already applies to phone builds, when there is a checkout to
/// embed from.
fn font_trim() -> Option<String> {
    std::env::var_os("CRAFT_FONTS_DIR")?;
    Some(font_manifest::PHONE_SCRIPTS.join(","))
}

/// Whether rustc can find the target's standard library. A missing one fails cargo with E0463 deep
/// inside a dependency; this turns it into the one command that fixes it.
fn std_installed(target: &str) -> bool {
    let Ok(output) = Command::new("rustc")
        .args(["--print", "target-libdir", "--target", target])
        .output()
    else {
        return true;
    };
    if !output.status.success() {
        return true;
    }
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    !path.is_empty() && Path::new(&path).is_dir()
}

fn sdk_path(platform: Platform) -> Result<String, String> {
    let output = Command::new("xcrun")
        .args(["--sdk", platform.sdk(), "--show-sdk-path"])
        .output()
        .map_err(|error| format!("could not run xcrun: {error}"))?;
    if !output.status.success() {
        return Err(format!("xcrun could not find the {} SDK", platform.sdk()));
    }
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if path.is_empty() {
        return Err(format!("xcrun reported an empty {} SDK path", platform.sdk()));
    }
    Ok(path)
}

fn compile(platform: Platform, sdk: &str, source: &Path, object: &Path) -> Result<(), String> {
    let args = [
        "-arch",
        platform.arch(),
        "-isysroot",
        sdk,
        platform.minimum_flag(),
        "-fobjc-arc",
        "-c",
    ];
    let status = Command::new("clang")
        .args(args)
        .arg(source)
        .arg("-o")
        .arg(object)
        .status()
        .map_err(|error| format!("could not run clang: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("clang could not compile {}", source.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundle_adopts_the_scene_lifecycle() {
        let plist = plist("0.1.0");
        assert!(plist.contains("<key>UIApplicationSceneManifest</key>"));
        assert!(plist.contains("<key>UISceneDelegateClassName</key>"));
        assert!(plist.contains(SCENE_DELEGATE));
        assert!(plist.contains("<key>UIApplicationSupportsMultipleScenes</key>\n    <false/>"));
        assert!(plist.contains(BUNDLE_ID));
        assert!(plist.contains(EXECUTABLE));
        assert!(plist.contains(MINIMUM_OS));
    }

    /// The iOS link needs `libsortlens_mobile.a`, not the Android dylib: the dylib leaves the
    /// Keychain bridge's C symbols undefined because they live in `ios/main.m`. This pins the
    /// command that asks cargo for the static library alone.
    #[test]
    fn the_ios_build_emits_only_the_static_library_the_host_links() {
        let args = cargo_arguments(Platform::Device);
        assert_eq!(args.first().map(String::as_str), Some("rustc"));
        assert!(
            args.windows(2).any(|pair| pair[0] == "--crate-type" && pair[1] == "staticlib"),
            "{args:?}"
        );
        assert!(args.iter().any(|arg| arg == "aarch64-apple-ios"));
        assert!(!args.iter().any(|arg| arg == "cdylib"));
    }

    #[test]
    fn every_permission_has_its_own_words() {
        let plist = plist("0.1.0");
        for (key, value) in USAGE_DESCRIPTIONS {
            assert!(plist.contains(&format!("<key>{key}</key>")), "{key} is not in the bundle");
            assert!(!value.is_empty(), "{key} has no description");
            assert!(value.len() > 20, "{key} has too few words to be honest");
        }
        let keys: Vec<&str> = USAGE_DESCRIPTIONS.iter().map(|(key, _)| *key).collect();
        assert!(keys.contains(&"NSPhotoLibraryUsageDescription"));
        assert!(keys.contains(&"NSLocalNetworkUsageDescription"));
    }

    /// The phone's folder source is the app's own Documents folder, and these are the two keys that
    /// put it in Files: without `UIFileSharingEnabled` the folder exists but no one can reach it, and
    /// without `LSSupportsOpeningDocumentsInPlace` a photo opened from Files is copied instead of
    /// read where it lies. Both are booleans, so a `<string>` here would be silently false.
    #[test]
    fn the_files_app_can_reach_the_phones_photo_folder() {
        let plist = plist("0.1.0");
        for key in ["UIFileSharingEnabled", "LSSupportsOpeningDocumentsInPlace"] {
            assert!(
                plist.contains(&format!("<key>{key}</key>\n  <true/>")),
                "{key} is not enabled in the bundle"
            );
        }
    }

    #[test]
    fn the_link_uses_the_sdk_it_is_given_and_stamps_no_other() {
        let args = link_arguments(
            Platform::Simulator,
            "/Applications/Xcode.app/SDKs/iPhoneSimulator.sdk",
            &[PathBuf::from("/tmp/main.o"), PathBuf::from("/tmp/photos.o")],
            Path::new("/tmp/libsortlens_mobile.a"),
            Path::new("/tmp/Sortlens.app/Sortlens"),
        );
        assert!(args.iter().any(|arg| arg == "/Applications/Xcode.app/SDKs/iPhoneSimulator.sdk"));
        assert!(args.iter().any(|arg| arg == "-mios-simulator-version-min=15.0"));
        assert!(!args.iter().any(|arg| arg.contains("platform_version")), "a stamped SDK lies");
        assert!(!args.iter().any(|arg| arg == "18.0"), "the old fake SDK version");
        for framework in FRAMEWORKS {
            let at = args.iter().position(|arg| arg == framework);
            assert!(at.is_some_and(|at| at > 0 && args[at - 1] == "-framework"), "{framework}");
        }
        for library in SYSTEM_LIBRARIES {
            assert!(args.iter().any(|arg| arg == &format!("-l{library}")), "-l{library} is missing");
        }
        let output = args.iter().position(|arg| arg == "/tmp/Sortlens.app/Sortlens");
        assert!(output.is_some_and(|at| at > 0 && args[at - 1] == "-o"));
    }

    #[test]
    fn a_device_build_links_against_the_device_sdk_and_architecture() {
        let args = link_arguments(
            Platform::Device,
            "/Applications/Xcode.app/SDKs/iPhoneOS.sdk",
            &[PathBuf::from("main.o"), PathBuf::from("photos.o")],
            Path::new("lib.a"),
            Path::new("Sortlens"),
        );
        assert!(args.iter().any(|arg| arg == "arm64"));
        assert!(!args.iter().any(|arg| arg == "simulator"));
        assert!(args.iter().any(|arg| arg == "-mios-version-min=15.0"));
        assert_eq!(Platform::Device.rust_target(), "aarch64-apple-ios");
        assert!(Platform::Simulator.rust_target().ends_with("-apple-ios-sim"));
    }

    #[test]
    fn the_host_implements_the_delegate_the_plist_names() {
        let host = include_str!("../../apps/sortlens-mobile/ios/main.m");
        assert!(host.contains("@implementation SortlensSceneDelegate"));
        assert!(host.contains("UIWindowSceneDelegate"));
        assert!(host.contains("method_setImplementation"));
        assert!(host.contains("sortlens_ios_main"));
    }

    /// Files writes into the sandbox without a notification, so the host counts every foreground
    /// activation and Rust compares the count on a frame. The counter is incremented by the scene
    /// delegate, and its reader is registered before the event loop starts; otherwise a launch's
    /// first resume would be invisible to the app.
    #[test]
    fn returning_from_files_is_a_counted_activation() {
        let host = include_str!("../../apps/sortlens-mobile/ios/main.m");
        for needle in [
            "static _Atomic uint64_t sortlens_activation_generation;",
            "atomic_fetch_add(&sortlens_activation_generation, 1);",
            "sortlens_mobile_register_activation(SortlensActivationGeneration);",
            "atomic_load(&sortlens_activation_generation)",
        ] {
            assert!(host.contains(needle), "ios/main.m is missing {needle}");
        }
        let counted = host
            .find("atomic_fetch_add(&sortlens_activation_generation, 1);")
            .expect("the activation counter is incremented");
        let delegate = host
            .find("- (void)sceneDidBecomeActive:(UIScene *)scene {")
            .expect("the scene delegate has an activation method");
        let end = host[delegate..]
            .find("@end")
            .map(|offset| delegate + offset)
            .expect("the scene delegate ends");
        assert!(
            counted > delegate && counted < end,
            "the activation is counted by the scene delegate"
        );
        let install = host
            .find("sortlens_mobile_register_activation(SortlensActivationGeneration);")
            .expect("the counter is registered with Rust");
        let run = host.find("sortlens_ios_main();").expect("the event loop starts");
        assert!(install < run, "the count is registered before the event loop can start");
    }

    /// A resume is invisible unless the host says so. The scene delegate already counts an
    /// activation for the app; the report must carry that count and the departure too, or
    /// `cargo xtask ios sim` can only ever show the launch. The host calls two Rust entry
    /// points, which keep the file's path and its capped, atomic replacement in one place.
    #[test]
    fn a_return_to_the_front_and_a_departure_reach_the_launch_report() {
        let host = include_str!("../../apps/sortlens-mobile/ios/main.m");
        let delegate = host
            .find("- (void)sceneDidBecomeActive:(UIScene *)scene {")
            .expect("the scene delegate has an activation method");
        let counted = host
            .find("uint64_t generation = SortlensActivationGeneration();")
            .expect("the activation the scene counted is kept as a number");
        let foreground = host
            .find("sortlens_mobile_scene_foreground(generation);")
            .expect("the scene delegate reports the activation it counted");
        let end = host[delegate..]
            .find("@end")
            .map(|offset| delegate + offset)
            .expect("the scene delegate ends");
        assert!(
            counted > delegate && counted < foreground && foreground < end,
            "the foreground report follows the count inside sceneDidBecomeActive"
        );
        let departure = host
            .find("- (void)sceneDidEnterBackground:(UIScene *)scene {")
            .expect("the scene delegate hears the app leave the front");
        let background = host
            .find("sortlens_mobile_scene_background(SortlensActivationGeneration());")
            .expect("the departure is reported with the last activation");
        let departure_end = host[departure..]
            .find("@end")
            .map(|offset| departure + offset)
            .expect("the scene delegate ends after the departure");
        assert!(
            background > departure && background < departure_end,
            "the background report lives in sceneDidEnterBackground"
        );

        let launch = include_str!("../../apps/sortlens-mobile/src/launch.rs");
        for needle in [
            "Self::Foreground => \"foreground\"",
            "Self::Background => \"background\"",
            "pub fn record_scene(",
            "ScenePhase::Foreground",
            "ScenePhase::Background",
        ] {
            assert!(launch.contains(needle), "launch.rs is missing {needle}");
        }
        let entry = include_str!("../../apps/sortlens-mobile/src/entry.rs");
        for needle in [
            "pub extern \"C\" fn sortlens_mobile_scene_foreground(",
            "pub extern \"C\" fn sortlens_mobile_scene_background(",
            "launch::remember_dir(&data_dir);",
        ] {
            assert!(entry.contains(needle), "entry.rs is missing {needle}");
        }
    }

    /// The phone's system back is the left-edge pan, not a UINavigationController pop: this app
    /// draws one egui surface. The host has to install the recognizer on the window it creates, and
    /// hand the ended pan to Rust through the back bridge; otherwise the viewer's own Back is the
    /// only way out and the platform gesture does nothing.
    #[test]
    fn a_system_back_gesture_dismisses_the_phone_viewer() {
        let host = include_str!("../../apps/sortlens-mobile/ios/main.m");
        for needle in [
            "UIScreenEdgePanGestureRecognizer",
            "edge.edges = UIRectEdgeLeft;",
            "edge.cancelsTouchesInView = YES;",
            "sortlens_mobile_system_back();",
            "SortlensInstallBackGesture(window);",
        ] {
            assert!(host.contains(needle), "ios/main.m is missing {needle}");
        }
        let install = host
            .find("SortlensInstallBackGesture((UIWindow *)window);")
            .expect("the window installs the edge recognizer");
        let run = host.find("sortlens_ios_main();").expect("the event loop starts");
        assert!(install < run, "the recognizer exists before the event loop can show a window");

        let entry = include_str!("../../apps/sortlens-mobile/src/entry.rs");
        for needle in ["pub extern \"C\" fn sortlens_mobile_system_back()", "crate::back::request();"] {
            assert!(entry.contains(needle), "entry.rs is missing {needle}");
        }
        let back = include_str!("../../apps/sortlens-mobile/src/back.rs");
        assert!(back.contains("pub fn request()"), "back.rs records the request");
        assert!(back.contains("pub fn poll(&mut self) -> bool"), "back.rs answers it once");
    }

    /// The phone's controls reach UIAccessibility only when eframe compiles AccessKit into the
    /// host. The feature cannot be global: `accesskit_winit` refuses Android's native-activity
    /// backend (eframe's own `compile_error!`), so a workspace-wide enable would break the APK.
    /// The phone crate therefore asks for it on the iOS target alone, and the Android section must
    /// keep it out. `cargo xtask ios sim` is what proves the resulting tree on the simulator.
    #[test]
    fn the_ios_host_builds_the_accessibility_tree_but_android_does_not() {
        let manifest = include_str!("../../apps/sortlens-mobile/Cargo.toml");
        let ios = dependency_section(manifest, "[target.'cfg(target_os = \"ios\")'.dependencies]");
        assert!(ios.contains("eframe"), "the iOS target names eframe");
        assert!(
            ios.contains("accesskit"),
            "the iOS target does not enable eframe's accesskit feature; VoiceOver would see one unnamed window"
        );
        for header in ["[dependencies]", "[target.'cfg(target_os = \"android\")'.dependencies]"] {
            let section = dependency_section(manifest, header);
            assert!(
                !section.contains("accesskit"),
                "{header} enables accesskit, which accesskit_winit rejects with android-native-activity"
            );
        }
    }

    /// One dependency table of a manifest, from its header to the next table header.
    fn dependency_section<'a>(manifest: &'a str, header: &str) -> &'a str {
        let rest = manifest
            .split(header)
            .nth(1)
            .unwrap_or_else(|| panic!("the manifest has no {header} table"));
        rest.split("\n[").next().unwrap_or(rest)
    }

    /// The Photos library is a separate host file because PhotoKit is the only way an iOS app may
    /// read it, and the shared engine can only read files. The bridge must ask before reading,
    /// export no more than the bounded set, and never silently download an iCloud-only original.
    #[test]
    fn the_photo_bridge_is_built_into_the_host() {
        assert!(HOST_SOURCES.contains(&"main.m"));
        assert!(HOST_SOURCES.contains(&"photos.m"), "the bridge is not compiled into the host");
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/sortlens-mobile/ios/photos.m");
        // A Windows checkout converts the bridge's line endings, and the registration assertion below
        // matches whole lines: read the source as the same text on every host.
        let bridge = std::fs::read_to_string(path)
            .expect("ios/photos.m exists and is the PhotoKit bridge")
            .replace("\r\n", "\n");
        for symbol in [
            "sortlens_photos_authorization_status",
            "sortlens_photos_request_authorization",
            "sortlens_photos_export_page",
            "sortlens_photos_export_state",
            "sortlens_photos_export_progress",
            "sortlens_photos_library_total",
            "sortlens_photos_export_cursor",
            "sortlens_photos_has_more",
            "sortlens_photos_cancel_export",
            "sortlens_photos_export_written",
            "sortlens_photos_library_changes",
            "sortlens_photos_library_names",
        ] {
            assert!(bridge.contains(symbol), "{symbol} is not exported by the bridge");
        }
        assert!(
            bridge.contains(
                "int sortlens_photos_export_page(const char *directory, double after_time, const char *after_identifier, int limit)"
            ),
            "a page is chosen by a capture-time key, so a library edited between pages moves nothing across the seam"
        );
        assert!(
            bridge.contains("SortlensFollows(") && bridge.contains("localIdentifier"),
            "the cursor's tie-break must be the asset's own identifier, not PhotoKit's fetch order"
        );
        assert!(
            bridge.contains("sortUsingComparator") && bridge.contains("SortlensOrder("),
            "the library order must be made explicit, because PhotoKit breaks equal dates arbitrarily"
        );
        assert!(
            !bridge.contains("options.fetchLimit"),
            "a page must be a window on the library, because the whole count is what offers the next one"
        );
        assert!(bridge.contains("authorizationStatusForAccessLevel"));
        assert!(bridge.contains("requestAuthorizationForAccessLevel"));
        assert!(bridge.contains("fetchAssetsWithOptions"));
        assert!(
            bridge.contains("    sortlens_mobile_register_photos(sortlens_photos_authorization_status,\n")
                && bridge.contains("sortlens_photos_export_page,\n")
                && bridge.contains("sortlens_photos_library_total,\n")
                && bridge.contains("sortlens_photos_export_cursor,\n")
                && bridge.contains("sortlens_photos_has_more,\n")
                && bridge.contains("sortlens_photos_cancel_export,\n")
                && bridge.contains("sortlens_photos_export_written,\n")
                && bridge.contains("sortlens_photos_library_changes,\n")
                && bridge.contains("sortlens_photos_library_names);"),
            "the host hands every bridge function to Rust in the order Rust registers them"
        );
        assert!(
            bridge.contains("void sortlens_photos_cancel_export(void)")
                && bridge.contains("atomic_store(&g_export_cancel, 1);")
                && bridge.contains("cancelImageRequest:request_id"),
            "a running page must be stoppable by the person's tap, including its in-flight reads"
        );
        assert!(
            bridge.contains("atomic_fetch_add(&g_export_issued, 1)")
                && bridge.contains("atomic_store(&g_export_sealed, 1)")
                && bridge.contains("SortlensFinishIfDone()"),
            "a page with requests in flight must still finish cleanly when it is cancelled"
        );
        assert!(
            bridge.contains("atomic_load(&g_export_cancel) ? 3 : 2") && bridge.contains("atomic_store(&g_cursor_ready, 0);"),
            "a cancelled page is its own state and never advances the cursor"
        );
        assert!(
            bridge.contains("sortlens_photos_install") && bridge.contains("sortlens_mobile_register_photos"),
            "the host must hand the bridge to Rust before the app runs"
        );
        let main =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/sortlens-mobile/ios/main.m")).expect("ios/main.m exists");
        assert!(main.contains("sortlens_photos_install();"), "main.m never installs the bridge");
        assert!(
            bridge.contains("asset.mediaType == PHAssetMediaTypeImage || asset.mediaType == PHAssetMediaTypeVideo"),
            "the page's library is images and videos in one order; audio has no still to show"
        );
        assert!(
            bridge.contains("networkAccessAllowed = NO"),
            "an iCloud-only asset must be counted as unreadable, not silently downloaded"
        );
        assert!(
            bridge.contains("<PHPhotoLibraryChangeObserver>")
                && bridge.contains("photoLibraryDidChange:")
                && bridge.contains("registerChangeObserver:g_library_observer")
                && bridge.contains("atomic_fetch_add(&g_library_changes, 1)")
                && bridge.contains("if (g_library_observer != nil)"),
            "an open app must hear the library change once, so a photo taken elsewhere is offered \
             without closing the app"
        );
        assert!(
            bridge.contains("void sortlens_photos_install(void) {\n    SortlensObserveLibrary();")
                && bridge.contains("int sortlens_photos_library_changes(void)")
                && bridge.contains("atomic_load(&g_library_changes)"),
            "the launch hook must start watching before any page runs — a session that only shows the \
             snapshot still has to hear the change — and the count must be readable by Rust, never reset \
             by a frame that could not act on it"
        );
    }

    /// A phone is told to be light or dark by the OS, and the app is expected to follow it: an
    /// appearance chosen at night and kept at noon is a desktop habit. The host reads the window's
    /// user interface style, hands the reader to Rust before the app runs, and wakes the app when
    /// the style changes, so the next frame opens the matching preset without a relaunch.
    #[test]
    fn the_phones_own_appearance_is_read_and_a_change_wakes_the_app() {
        let main =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/sortlens-mobile/ios/main.m")).expect("ios/main.m exists");
        assert!(
            main.contains("static int SortlensSystemStyle(void)"),
            "the host never reads the window's user interface style"
        );
        assert!(
            main.contains("UIUserInterfaceStyleLight") && main.contains("UIUserInterfaceStyleDark"),
            "the style must map both answers this build paints; anything else is no answer"
        );
        assert!(
            main.contains("sortlens_mobile_register_appearance(SortlensSystemStyle);"),
            "the style reader is not handed to Rust"
        );
        assert!(
            main.find("sortlens_mobile_register_appearance(SortlensSystemStyle);").unwrap() < main.find("sortlens_ios_main();").unwrap(),
            "the reader must be registered before the first frame asks for it"
        );
        assert!(
            main.contains("registerForTraitChanges:")
                && main.contains("UITraitUserInterfaceStyle.class")
                && main.contains("sortlens_mobile_appearance_changed();"),
            "a light/dark change while the app runs must wake it; polling every frame would cost a \
             wake-up a second on a phone that is doing nothing"
        );
        assert!(
            main.contains("SortlensWatchAppearance(window)") && main.contains("SortlensWatchAppearance("),
            "the window the style is read from is the one the trait handler is registered on"
        );
        let entry = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/sortlens-mobile/src/entry.rs"))
            .expect("apps/sortlens-mobile/src/entry.rs exists");
        assert!(
            entry.contains("pub extern \"C\" fn sortlens_mobile_appearance_changed()") && entry.contains("appearance::wake()"),
            "the host's trait handler calls a Rust symbol that asks for a frame"
        );
        let appearance = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/sortlens-mobile/src/appearance.rs"))
            .expect("apps/sortlens-mobile/src/appearance.rs exists");
        assert!(
            appearance.contains("sortlens_mobile_register_appearance")
                && appearance.contains("ThemeKind::Paper")
                && appearance.contains("ThemeKind::Charcoal"),
            "the reader's answers must reach the light and dark presets by name"
        );
    }

    /// A video is not a gap in the grid: the page fetches images and videos as one ordered
    /// library, and PhotoKit's image request hands back a video's poster frame, written as the
    /// same bounded JPEG derivative. There is no separate video count to explain away, and the
    /// names list walks the same assets, so a deleted video's preview is pruned too.
    #[test]
    fn a_video_is_a_photo_the_grid_can_show() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/sortlens-mobile/ios/photos.m");
        let bridge = std::fs::read_to_string(path).expect("ios/photos.m exists");
        assert!(
            bridge.contains("[PHAsset fetchAssetsWithOptions:options]"),
            "a page must fetch one library, not an images-only prefix"
        );
        let filter = bridge
            .find("asset.mediaType == PHAssetMediaTypeImage || asset.mediaType == PHAssetMediaTypeVideo")
            .expect("the page's fetch keeps images and videos, and no other media type");
        let total = bridge
            .find("atomic_store(&g_library_total,")
            .expect("the library's total is recorded for the next-page offer");
        assert!(
            filter < total,
            "the total must be the page's own merged list, so a video counts as one photo"
        );
        assert!(
            !bridge.contains("sortlens_photos_library_videos") && !bridge.contains("fetchAssetsWithMediaType:PHAssetMediaTypeVideo"),
            "a second video-only fetch and its count are the gap this page closes"
        );
        assert!(
            bridge.contains("requestImageForAsset:asset"),
            "images and videos share the one bounded request that yields a still"
        );
        assert!(
            bridge.contains("for (NSUInteger index = 0; index < library; index++) {") && bridge.contains("PHAsset *asset = assets[index];"),
            "the names list must walk the merged assets, so a video's preview is pruned with a photo's"
        );
    }

    /// A page finishes only when every asset it issued has answered, and it says it wrote only
    /// what it actually put on disk. Two answers broke that: a photo whose original lives only in
    /// iCloud arrives as a degraded stand-in when this page keeps the network off, and a
    /// cancelled or failed request arrives with nothing — treating those as "the final image
    /// follows" left the import running for ever with no answer left to wait for, and writing
    /// the un-oriented UIImage's frame counted a derivative that a full disk had refused.
    #[test]
    fn a_photo_the_page_cannot_deliver_still_finishes_the_page() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/sortlens-mobile/ios/photos.m");
        let bridge = std::fs::read_to_string(path).expect("ios/photos.m exists");
        let degraded = bridge
            .find("PHImageResultIsDegradedKey")
            .expect("the bridge reads PhotoKit's degraded flag");
        let early = bridge
            .find("return;  // The final image follows")
            .expect("a degraded answer still has its early return");
        let guard = &bridge[degraded..early];
        for key in ["PHImageResultIsInCloudKey", "PHImageCancelledKey", "PHImageErrorKey"] {
            assert!(
                guard.contains(key),
                "a degraded answer that is also terminal ({key}) must resolve the asset, not wait for a final image that never comes"
            );
        }
        let write = bridge
            .find("SortlensWriteJPEG(result, properties, url)")
            .expect("the derivative is written from the requested image");
        let guarded = bridge[write..]
            .find("if (written) {")
            .map(|offset| write + offset)
            .expect("the JPEG's own result must guard the written counter");
        let counted = bridge[guarded..]
            .find("atomic_fetch_add(&g_export_written, 1)")
            .map(|offset| guarded + offset)
            .expect("the written counter advances only after the JPEG reached disk");
        assert!(
            counted - guarded < 200,
            "the counter must advance inside the guard that says the derivative was written"
        );
    }

    /// A deleted photo's preview has to go, and only a complete list of the library's own names
    /// may say which previews those are. The newest page already walks the whole library, so it is
    /// the page that records the names; the list reports the size it needs rather than a ceiling
    /// this bridge would have to guess, and a page that is starting withdraws the previous list.
    #[test]
    fn the_newest_page_records_the_librarys_names_for_the_cache_to_compare() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/sortlens-mobile/ios/photos.m");
        let bridge = std::fs::read_to_string(path).expect("ios/photos.m exists");
        assert!(
            bridge.contains("int sortlens_photos_library_names(char *buffer, int capacity)")
                && bridge.contains("needed > (NSUInteger)capacity"),
            "the list must be handed over whole or report the room it needs, never truncate silently"
        );
        assert!(
            bridge.contains("g_library_names = nil;") && bridge.contains("g_library_names = names;"),
            "a starting page withdraws the previous list and the newest page records its own"
        );
        let reset = bridge.find("g_library_names = nil;").expect("the reset");
        let build = bridge.find("g_library_names = names;").expect("the build");
        let request = bridge.find("requestImageForAsset:").expect("the requests");
        assert!(
            reset < build && build < request,
            "the names must come from the page's own fetch, before any derivative is requested"
        );
        assert!(
            bridge.contains("stringByAppendingPathExtension:@\"jpg\"];")
                && bridge.contains("[SortlensFileName(asset.localIdentifier, asset.creationDate)"),
            "the list must carry the same names the derivatives are written under"
        );
    }

    /// A photo can appear in the library after a page has paged past it: a limited-selection edit
    /// adds an old asset, or an import carries an old capture date. It sorts below the seam the
    /// saved cursor names, so no later page would ever start at it. The newest page's fetch is the
    /// only one that sees the whole library at once, so it reads the difference against the list
    /// the previous newest page left — in memory for this process, in a file for the next launch —
    /// while the cursor stays the window's own last asset rather than the oldest photo it read.
    #[test]
    fn a_photo_that_appears_below_the_seam_is_read_by_the_newest_page() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/sortlens-mobile/ios/photos.m");
        let bridge = std::fs::read_to_string(path).expect("ios/photos.m exists");
        assert!(
            bridge.contains("sortlens-library-names") && bridge.contains("stringByDeletingLastPathComponent"),
            "the newest page's list must survive a relaunch beside the photo cache, not inside it"
        );
        let parse = bridge.find("SortlensNameSet(prior)").expect("the previous list is parsed");
        let record = bridge.find("g_library_names = names;").expect("the page records the list");
        assert!(
            parse < record,
            "the previous list must be read before the page replaces it, or nothing looks new"
        );
        assert!(
            bridge.contains("![previous containsObject:name] || [owed containsObject:name]")
                && bridge.contains("if (previous == nil || index < end)"),
            "only photos below the window may be a delta, and only ones the list does not already hold"
        );
        assert!(
            bridge.contains("NSMutableArray<PHAsset *> *run = [NSMutableArray arrayWithCapacity:end - start];")
                && bridge.contains("for (NSUInteger index = 0; index < run.count; index++)")
                && bridge.contains("PHAsset *asset = run[index];"),
            "the page must read its window plus the delta, not walk the window by index"
        );
        assert!(
            bridge.contains("NSUInteger room = maximum;") && bridge.contains("g_delta_after_run = leftover.count > 0 ? leftover : nil;"),
            "a page must stay bounded even when more photos appeared than it can read"
        );
        assert!(
            bridge.contains("g_delta_pending = delta_names.count > 0 ? delta_names : nil;")
                && bridge.contains("g_delta_pending = g_delta_after_run;"),
            "the whole delta waits until the page finishes, so a cancelled run loses nothing"
        );
        assert!(
            bridge.contains("PHAsset *seam = assets[end - 1];") && bridge.contains("atomic_store(&g_cursor_more, end < library ? 1 : 0);"),
            "the seam must stay the window's last asset, not the oldest photo the delta read"
        );
        assert!(
            bridge.contains("[g_page_names writeToFile:SortlensNamesPath(g_page_directory) atomically:YES];"),
            "a clean newest page saves the list the next launch compares against"
        );
        let finish = bridge.find("g_delta_pending = g_delta_after_run;").expect("the clean finish");
        let save = bridge.find("writeToFile:SortlensNamesPath(g_page_directory)").expect("the save");
        assert!(
            finish < save,
            "the page must settle what it still owes before it claims the list is complete"
        );
    }

    #[test]
    fn the_command_only_knows_the_two_platforms_it_builds() {
        assert_eq!(Platform::parse("sim"), Some(Platform::Simulator));
        assert_eq!(Platform::parse("simulator"), Some(Platform::Simulator));
        assert_eq!(Platform::parse("device"), Some(Platform::Device));
        assert_eq!(Platform::parse("watch"), None);
        assert_eq!(Platform::parse(""), None);
    }

    /// `simctl launch` only names a process. The app writes this report before the event loop and
    /// again if `run` fails, so the command can tell a launch from a process that quit. An older
    /// failure belongs to an earlier launch; only one at or after this launch's start counts.
    #[test]
    fn a_failure_after_this_launch_is_the_one_the_command_reports() {
        let failed = "10\tlaunch\tthe host reached Rust\n11\trun\tno Metal adapter\n";
        let failure = report_failure(failed, 10).expect("the run error is this launch's newest entry");
        assert_eq!(failure.event, LaunchEvent::Run);
        assert_eq!(failure.at, 11);
        assert_eq!(failure.message, "no Metal adapter");
        assert!(
            report_failure(failed, 12).is_none(),
            "a launch that started later is not the older failure"
        );
        let healthy = "10\tlaunch\tthe host reached Rust\n11\tlaunch\tthe host reached Rust\n";
        assert!(report_failure(healthy, 11).is_none(), "a launch is not a failure");
        let panicked = "10\tpanic\tpanicked at src/lib.rs:1\n";
        assert_eq!(
            "panicked at src/lib.rs:1",
            report_failure(panicked, 10).expect("the panic counts").message
        );
        let resumed = "10\tlaunch\tthe host reached Rust\n11\tforeground\tactivation 1\n12\tbackground\tleft the front at activation 1\n";
        assert!(report_failure(resumed, 11).is_none(), "coming back and leaving are not failures");
        let departure = newest_report(resumed).expect("the departure parses");
        assert_eq!(departure.event, LaunchEvent::Background);
        assert_eq!(departure.message, "left the front at activation 1");
    }

    #[test]
    fn a_line_this_build_did_not_write_is_never_a_failure() {
        assert_eq!(newest_report(""), None);
        assert_eq!(report_failure("garbage\n", 0), None);
        assert_eq!(report_failure("7\tunknown\twhatever\n", 0), None);
        assert_eq!(
            parse_report_line("7\tpanic\tboom"),
            Some(ReportEntry {
                at: 7,
                event: LaunchEvent::Panic,
                message: "boom".into()
            })
        );
    }

    /// The command reads one exact path. The mobile crate names the file and builds the data
    /// directory; if either moves, this test is where the command learns about it rather than a
    /// simulator launch timing out for ten seconds.
    #[test]
    fn the_command_reads_the_report_the_mobile_crate_writes() {
        let launch = include_str!("../../apps/sortlens-mobile/src/launch.rs");
        assert!(
            launch.contains("pub const FILE: &str = \"launch-report.log\";"),
            "the report's name moved; LAUNCH_REPORT is stale"
        );
        assert!(LAUNCH_REPORT.ends_with("launch-report.log"));
        let places = include_str!("../../apps/sortlens-mobile/src/places.rs");
        for segment in ["\"Library\"", "\"Application Support\"", "\"Sortlens\""] {
            assert!(
                places.contains(segment),
                "places::ios_data_dir no longer builds {segment}; LAUNCH_REPORT is stale"
            );
        }
        assert_eq!(LAUNCH_REPORT, "Library/Application Support/Sortlens/launch-report.log");
    }

    /// The entry point has to install the hook and record the launch before `run`, because a
    /// failure inside `run` is exactly what the report exists for.
    #[test]
    fn a_launch_is_recorded_before_the_event_loop_and_a_failure_after_it() {
        let entry = include_str!("../../apps/sortlens-mobile/src/entry.rs");
        let hook = entry
            .find("launch::install_panic_hook(&data_dir);")
            .expect("the entry point installs the panic hook");
        let launch = entry
            .find("crate::launch::record_now(&data_dir, crate::launch::Event::Launch")
            .expect("the entry point records the launch");
        let run = entry
            .find("crate::run(ios_native_options()")
            .expect("the entry point starts the event loop");
        let failure = entry
            .find("crate::launch::record_now(&data_dir, crate::launch::Event::Run")
            .expect("the entry point records a run that returned an error");
        assert!(hook < launch, "the hook is installed before the launch is recorded");
        assert!(launch < run, "the launch is recorded before the event loop can fail");
        assert!(run < failure, "a run failure is recorded after the run returns");
    }
}
