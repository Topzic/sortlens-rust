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

/// The app icon set in the asset catalog, and the catalog itself, which the build compiles into
/// Assets.car. The same `assets/icon.svg` the desktop dock and window use is the source; the
/// catalog holds the PNGs iOS asks for, including the opaque 1024 marketing icon.
pub const APP_ICON: &str = "AppIcon";
pub const ASSET_CATALOG: &str = "apps/sortlens-mobile/ios/Assets.xcassets";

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

/// The URL scheme a pairing link opens with (SL-J11.8). It is registered here so a link tapped in
/// Messages or Files reaches this app; the link's own grammar is `sortlens_remote::link`, which
/// refuses a scheme that is not exactly this one.
pub const URL_SCHEME: &str = "sortlens";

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
    "Network",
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
    add("CFBundleIconName", APP_ICON);
    add("CFBundlePackageType", "APPL");
    add("CFBundleShortVersionString", version);
    add("CFBundleVersion", "1");
    add("MinimumOSVersion", MINIMUM_OS);
    for (key, value) in USAGE_DESCRIPTIONS {
        add(key, value);
    }
    // The icon is one asset, not a list of loose files, so both idioms point at the catalog set.
    // iOS reads the modern name first and falls back to the dictionary for the iPad home screen.
    for key in ["CFBundleIcons", "CFBundleIcons~ipad"] {
        rows.push_str(&format!(
            "  <key>{key}</key>\n  <dict>\n    <key>CFBundlePrimaryIcon</key>\n    <dict>\n      <key>CFBundleIconName</key>\n      <string>{APP_ICON}</string>\n    </dict>\n  </dict>\n"
        ));
    }
    // A phone has no folder dialog, so the Files app is how photos reach the app's own Documents
    // folder: these two keys put "Sortlens" under "On My iPhone" and let a photo be opened in place.
    // Without them `Add photos` would scan a folder the person has no way to fill from the phone.
    // The Photos library itself is M3; this is the folder source M2 can finish first.
    rows.push_str("  <key>UIFileSharingEnabled</key>\n  <true/>\n");
    rows.push_str("  <key>LSSupportsOpeningDocumentsInPlace</key>\n  <true/>\n");
    // The pairing link (SL-J11.8) is how a desktop's address, certificate and one-time code reach
    // the phone without being typed: the scheme is this app's, and nothing else claims it.
    rows.push_str("  <key>CFBundleURLTypes</key>\n  <array><dict>\n");
    rows.push_str(&format!(
        "    <key>CFBundleURLName</key>\n    <string>{BUNDLE_ID}</string>\n    <key>CFBundleURLSchemes</key>\n    <array><string>{URL_SCHEME}</string></array>\n"
    ));
    rows.push_str("  </dict></array>\n");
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
    // A previous owner signing pass leaves its identity and provisioning profile beside the old
    // executable. This build overwrites that executable, so those files are now a signature over
    // bytes that no longer exist, and packing them would carry an old profile into a new phone.
    clear_stale_signing(&app)?;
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
    compile_assets(platform, &app, &root.join(ASSET_CATALOG))?;
    Ok(app)
}

/// The files a signing pass leaves inside a bundle. A rebuild produces a new executable, so any
/// of these from an earlier pass is stale, invalid and potentially somebody else's identity or
/// provisioning profile. The build removes them before it writes the new bundle; a package then
/// carries only a signature made after the build, never a leftover one.
pub const SIGNING_LEFTOVERS: &[&str] = &[
    "_CodeSignature",
    "CodeResources",
    "embedded.mobileprovision",
    "SC_Info",
    "archived-expanded-entitlements.xcent",
];

/// Remove a previous build's signature and provisioning profile from the bundle folder, in place.
/// A missing leaf is normal; a path that exists but cannot be removed is an error, because the
/// next package would otherwise carry a signature over bytes that no longer exist.
pub fn clear_stale_signing(app: &Path) -> Result<(), String> {
    for name in SIGNING_LEFTOVERS {
        let path = app.join(name);
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("{}: {error}", path.display())),
        };
        let removed = if metadata.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
        removed.map_err(|error| format!("could not remove the previous {}: {error}", path.display()))?;
    }
    Ok(())
}

/// The name a package is published under. The label says whether an Apple identity signed it;
/// this repository has none, so the only label it can produce by itself is "unsigned". The name
/// carries the version and no team, account, device or path.
#[must_use]
pub fn package_file_name(version: &str, label: &str) -> String {
    let label: String = label
        .chars()
        .map(|letter| {
            if letter.is_ascii_alphanumeric() || letter == '-' {
                letter
            } else {
                '-'
            }
        })
        .collect();
    format!("sortlens-{version}-ios-{label}.ipa")
}

/// How a device run leaves the tree: where the unsigned bundle is, where its package is, and the
/// one fact a person needs before they try to install it. The package is an IPA-shaped zip of
/// the app; it is not an installable IPA until the owner signs it with an Apple identity.
#[must_use]
pub fn device_summary(app: &Path, package: &Path) -> String {
    format!(
        "unsigned device bundle: {}\n\
         unsigned package: {}\n\
         The package's one app is Payload/{EXECUTABLE}.app. It is not an installable IPA: \
         installing needs an Apple identity and a provisioning profile, which this run did not \
         have (no certificate, no Apple account and no device were used).\n\
         Signing, distribution and the on-device pass remain the owner's.",
        app.display(),
        package.display()
    )
}

/// Pack the built bundle into the IPA-shaped zip a release keeps. The signature is deliberately
/// *not* stripped: a bundle the owner signed after the build must travel signed inside the
/// package. The zip is stored, not deflated, because the app's executable is already compressed
/// and a stored archive keeps the layout readable to any unpacker, and it goes through a
/// temporary in the target's own folder so an interrupted write cannot leave a half archive
/// under the name.
pub fn package_app(app: &Path, target: &Path) -> Result<(), String> {
    if !app.is_dir() {
        return Err(format!("{} is not an app bundle", app.display()));
    }
    let plist = app.join("Info.plist");
    if !plist.is_file() {
        return Err(format!(
            "{} has no Info.plist, which an install reads before anything else",
            app.display()
        ));
    }
    let files = bundle_files(app)?;
    let zip = stored_zip(&files)?;
    let folder = target.parent().ok_or_else(|| format!("{} has no folder", target.display()))?;
    fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let temporary = target.with_extension(format!("ipa.tmp-{}", std::process::id()));
    if let Err(error) = fs::write(&temporary, &zip) {
        let _ = fs::remove_file(&temporary);
        return Err(format!("{}: {error}", temporary.display()));
    }
    if target.exists()
        && let Err(error) = fs::remove_file(target)
    {
        let _ = fs::remove_file(&temporary);
        return Err(format!("{}: {error}", target.display()));
    }
    if let Err(error) = fs::rename(&temporary, target) {
        let _ = fs::remove_file(&temporary);
        return Err(format!("{}: {error}", target.display()));
    }
    Ok(())
}

/// The bundle's members, in the order an installer wants them: the Payload folder, the app, its
/// Info.plist, then every file below it in name order. Directories are entries too, so an
/// unpacker that trusts names does not have to invent them, and a symbolic link is refused
/// rather than followed: its target could be outside the bundle.
fn bundle_files(app: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    let app_name = format!("{EXECUTABLE}.app");
    let prefix = format!("Payload/{app_name}");
    let mut files = vec![("Payload".to_string(), Vec::new()), (prefix.clone(), Vec::new())];
    collect_bundle(app, &prefix, &mut files)?;
    Ok(files)
}

fn collect_bundle(folder: &Path, entry: &str, files: &mut Vec<(String, Vec<u8>)>) -> Result<(), String> {
    let mut children = fs::read_dir(folder)
        .map_err(|error| format!("{}: {error}", folder.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("{}: {error}", folder.display()))?;
    children.sort_by_key(std::fs::DirEntry::file_name);
    for child in children {
        let name = child.file_name().to_string_lossy().into_owned();
        if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\\') {
            return Err(format!("the bundle holds an entry this package will not name: {name:?}"));
        }
        if name.starts_with("._") || name == ".DS_Store" {
            // The volume's AppleDouble companions and Finder's folder notes describe the folder,
            // not the app: an install reads none of them, and a release package carries neither.
            continue;
        }
        let path = child.path();
        let entry = format!("{entry}/{name}");
        let kind = child.file_type().map_err(|error| format!("{}: {error}", path.display()))?;
        if kind.is_dir() {
            files.push((entry.clone(), Vec::new()));
            collect_bundle(&path, &entry, files)?;
        } else if kind.is_file() {
            let bytes = fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
            files.push((entry, bytes));
        } else {
            return Err(format!("{} is a link, which a package never follows", path.display()));
        }
    }
    Ok(())
}

/// One stored-member zip: local headers and their bytes, then the central directory, then the
/// end record. The app's Info.plist is already first because it is the first file the collector
/// names below the app, and all names are relative to Payload, never absolute.
fn stored_zip(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut directory = Vec::with_capacity(files.len());
    let (dos_date, dos_time) = dos_stamp(SystemTime::now());
    for (name, data) in files {
        let name = name.as_bytes();
        let offset = u32::try_from(out.len()).map_err(|_| "the package is larger than one zip holds".to_string())?;
        let size = u32::try_from(data.len()).map_err(|_| format!("{} is larger than one zip member", String::from_utf8_lossy(name)))?;
        let crc = crc32(data);
        let name_length = u16::try_from(name.len()).map_err(|_| "a member's name is longer than a zip header holds".to_string())?;
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // stored: no compression method
        out.extend_from_slice(&dos_time.to_le_bytes());
        out.extend_from_slice(&dos_date.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_length.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // no extra field
        out.extend_from_slice(name);
        out.extend_from_slice(data);
        directory.push((name.to_vec(), crc, size, offset));
    }
    let directory_offset = u32::try_from(out.len()).map_err(|_| "the package is larger than one zip holds".to_string())?;
    for (name, crc, size, offset) in &directory {
        let name_length = u16::try_from(name.len()).map_err(|_| "a member's name is longer than a zip header holds".to_string())?;
        out.extend_from_slice(b"PK\x01\x02");
        out.extend_from_slice(&20u16.to_le_bytes()); // made by
        out.extend_from_slice(&20u16.to_le_bytes()); // needed by
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&dos_time.to_le_bytes());
        out.extend_from_slice(&dos_date.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_length.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra
        out.extend_from_slice(&0u16.to_le_bytes()); // comment
        out.extend_from_slice(&0u16.to_le_bytes()); // disk
        out.extend_from_slice(&0u16.to_le_bytes()); // internal attributes
        out.extend_from_slice(&0u32.to_le_bytes()); // external attributes
        out.extend_from_slice(&offset.to_le_bytes());
        out.extend_from_slice(name);
    }
    let directory_size = u32::try_from(out.len()).map_err(|_| "the package is larger than one zip holds".to_string())? - directory_offset;
    let count = u16::try_from(directory.len()).map_err(|_| "the package holds more members than one zip can list".to_string())?;
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&directory_size.to_le_bytes());
    out.extend_from_slice(&directory_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

/// The CRC-32 every zip reader checks.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

/// The DOS date and time a zip header holds: 1980's epoch, two-second resolution.
fn dos_stamp(stamp: SystemTime) -> (u16, u16) {
    let seconds = stamp.duration_since(UNIX_EPOCH).map_or(0, |duration| duration.as_secs());
    let (year, month, day) = civil_from_days(i64::try_from(seconds / 86_400).unwrap_or(0));
    if year < 1980 {
        return (1 << 5 | 1, 0);
    }
    let hour = (seconds / 3_600) % 24;
    let minute = (seconds / 60) % 60;
    let second = seconds % 60;
    let date =
        ((u16::try_from(year - 1980).unwrap_or(0)) << 9) | ((u16::try_from(month).unwrap_or(0)) << 5) | u16::try_from(day).unwrap_or(1);
    let time =
        ((u16::try_from(hour).unwrap_or(0)) << 11) | ((u16::try_from(minute).unwrap_or(0)) << 5) | (u16::try_from(second / 2).unwrap_or(0));
    (date, time)
}

/// The UTC calendar date of a count of days since 1970-01-01 (Howard Hinnant's civil-from-days).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = year + i64::from(month <= 2);
    (year, u32::try_from(month).unwrap_or(1), u32::try_from(day).unwrap_or(1))
}

/// Build the device bundle and leave its unsigned IPA-shaped package beside it. The build clears
/// an earlier signature first, so the package never carries a profile this run did not choose.
pub fn package(platform: Platform) -> Result<(PathBuf, PathBuf), String> {
    let app = build(platform)?;
    let name = package_file_name(env!("CARGO_PKG_VERSION"), "unsigned");
    let target = app.parent().ok_or_else(|| format!("{} has no folder", app.display()))?.join(name);
    package_app(&app, &target)?;
    Ok((app, target))
}

/// Install the built bundle on the booted simulator and launch it. A previous copy is terminated
/// first so the new binary replaces the one still running.
///
/// `simctl launch` reports the process it started, not that the app reached a frame: the scene and
/// GPU fixes before this were both proved by hand because a build that quit at launch looked like a
/// launch. The app now writes [`LAUNCH_REPORT`] as it starts and if `run` fails, and this reads the
/// newest entry back. No report, or a failure as the newest entry, fails the command with the app's
/// own words instead of leaving a black screen.
///
/// A trap after that line writes nothing, so the pid `simctl` answered is looked up in the simulator's
/// own process list after the settle: a command that says "launched" has seen a running app, not just
/// its first line. The line also names the booted device and runtime `simctl` reports now, so a run's
/// OS is read rather than remembered.
pub fn install_and_launch(app: &Path) -> Result<(), String> {
    let app = app.to_str().ok_or_else(|| format!("{} is not a UTF-8 path", app.display()))?;
    let _ = Command::new("xcrun").args(["simctl", "terminate", "booted", BUNDLE_ID]).status();
    crate::run("xcrun", &["simctl", "install", "booted", app])?;
    let started = unix_now();
    let launched = Command::new("xcrun")
        .args(["simctl", "launch", "booted", BUNDLE_ID])
        .output()
        .map_err(|error| format!("could not run xcrun: {error}"))?;
    if !launched.status.success() {
        return Err(format!(
            "simctl could not launch {BUNDLE_ID}: {}",
            String::from_utf8_lossy(&launched.stderr).trim()
        ));
    }
    let stdout = String::from_utf8_lossy(&launched.stdout);
    let pid = parse_launch_pid(&stdout).ok_or_else(|| format!("simctl launched {BUNDLE_ID} but named no process: {stdout:?}"))?;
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
    // The app can trap after its first line without writing one: only the simulator's process list
    // can say the launch it reported is still a running app.
    let processes = Command::new("xcrun")
        .args(["simctl", "spawn", "booted", "launchctl", "list"])
        .output()
        .map_err(|error| format!("could not run xcrun: {error}"))?;
    if !processes.status.success() {
        return Err(format!(
            "the app wrote {} at {} but simctl could not list the booted simulator's processes",
            entry.event.name(),
            entry.at
        ));
    }
    if !app_is_running(&String::from_utf8_lossy(&processes.stdout), pid) {
        return Err(format!(
            "the app wrote {} at {} (pid {pid}) and then stopped; it is not running",
            entry.event.name(),
            entry.at
        ));
    }
    let runtime = booted_runtime().map(|runtime| format!(" on {runtime}")).unwrap_or_default();
    println!(
        "launched {BUNDLE_ID}{runtime} (pid {pid}); the newest report line is {} at {}; the process is still running",
        entry.event.name(),
        entry.at
    );
    Ok(())
}

/// The pid `simctl launch` answered for the app, e.g. `app.sortlens.mobile: 74452`.
fn parse_launch_pid(output: &str) -> Option<u32> {
    output.trim().strip_prefix(BUNDLE_ID)?.strip_prefix(": ")?.parse().ok()
}

/// Whether the simulator's process list still holds `pid` as this app's job. The job's label is
/// `UIKitApplication:<bundle id>[<number>]`; a bundle id that merely starts with ours is another app.
fn app_is_running(listing: &str, pid: u32) -> bool {
    let pid = pid.to_string();
    let job = format!("UIKitApplication:{BUNDLE_ID}[");
    listing.lines().any(|line| {
        let mut fields = line.split_whitespace();
        fields.next() == Some(pid.as_str()) && line.contains(&job)
    })
}

/// The booted simulator as the machine reports it now, e.g. `iPhone 17 (iOS 27.0)`.
fn booted_runtime() -> Option<String> {
    let output = Command::new("xcrun").args(["simctl", "list", "devices", "booted"]).output().ok()?;
    if !output.status.success() {
        return None;
    }
    booted_simulator(&String::from_utf8_lossy(&output.stdout))
}

/// Read the device and runtime out of `simctl list devices booted`: the `-- iOS 27.0 --` header
/// names the runtime, and the line ending `(Booted)` names the device.
fn booted_simulator(listing: &str) -> Option<String> {
    let mut runtime = None;
    for line in listing.lines() {
        let line = line.trim();
        if let Some(version) = line.strip_prefix("-- ").and_then(|rest| rest.strip_suffix(" --")) {
            runtime = Some(version);
        } else if let Some(rest) = line.strip_suffix("(Booted)") {
            let name = rest.split(" (").next()?.trim();
            return Some(format!("{name} ({})", runtime?));
        }
    }
    None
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

/// Compile the app icon catalog into the bundle. iOS reads the icon name in Info.plist and
/// resolves it from Assets.car; without this file the installed app shows the blank placeholder
/// even though the plist names an icon. The partial plist actool writes is a build artifact, not
/// bundle metadata, so it is removed after the compile. A failure is reported here, with the
/// tool's own words already on the terminal, rather than as an app that installs without a face.
pub fn compile_assets(platform: Platform, app: &Path, catalog: &Path) -> Result<(), String> {
    if !catalog.is_dir() {
        return Err(format!("{} is missing the app icon catalog", catalog.display()));
    }
    let partial = app
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", app.display()))?
        .join("asset-info.plist");
    let status = Command::new("xcrun")
        .args(["actool", "--compile"])
        .arg(app)
        .args(["--platform", platform.sdk()])
        .args(["--minimum-deployment-target", MINIMUM_OS])
        .args(["--target-device", "iphone", "--target-device", "ipad"])
        .args(["--app-icon", APP_ICON])
        .args(["--output-partial-info-plist"])
        .arg(&partial)
        .args(["--output-format", "human-readable-text", "--notices", "--warnings"])
        .arg(catalog)
        .status()
        .map_err(|error| format!("could not run actool: {error}"))?;
    let _ = fs::remove_file(&partial);
    if status.success() {
        Ok(())
    } else {
        Err(format!("actool could not compile {}", catalog.display()))
    }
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

    /// A pairing link is opened by this app or not at all (SL-J11.8): the scheme is registered
    /// under the bundle's own name, so the system hands the URL here instead of to a browser.
    #[test]
    fn the_bundle_claims_the_pairing_link_scheme() {
        let plist = plist("0.1.0");
        assert!(plist.contains("<key>CFBundleURLTypes</key>"));
        assert!(plist.contains(&format!("<key>CFBundleURLName</key>\n    <string>{BUNDLE_ID}</string>")));
        assert!(plist.contains(&format!("<array><string>{URL_SCHEME}</string></array>")), "{plist}");
        assert_eq!(URL_SCHEME, "sortlens", "the scheme sortlens-remote::link reads");
    }

    /// The installed app is the product, so it wears the product's face. The plist names the
    /// asset catalog's AppIcon set and the catalog holds the opaque 1024 marketing image actool
    /// turns into Assets.car; a name with no catalog is exactly the blank icon this fixes.
    #[test]
    fn the_bundle_names_the_sortlens_app_icon() {
        let plist = plist("0.1.0");
        assert!(plist.contains("<key>CFBundleIconName</key>\n  <string>AppIcon</string>"));
        assert!(plist.contains("<key>CFBundleIcons</key>"));
        assert!(plist.contains("<key>CFBundleIcons~ipad</key>"));
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("xtask is in the workspace");
        let catalog = root.join(ASSET_CATALOG).join("AppIcon.appiconset");
        assert!(catalog.join("Icon-1024.png").is_file(), "{}", catalog.display());
        let contents = fs::read_to_string(catalog.join("Contents.json")).expect("the catalog manifest");
        assert!(contents.contains("Icon-1024.png"), "{contents}");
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

    /// A Wi-Fi-only send needs the phone's own answer about its link (SL-J11.6): the host observes
    /// the path with Network.framework, hands Rust one integer, and starts the monitor before the
    /// event loop so the first frame already knows.
    #[test]
    fn the_host_reports_the_kind_of_network_the_phone_is_on() {
        let host = include_str!("../../apps/sortlens-mobile/ios/main.m");
        for needle in [
            "#import <Network/Network.h>",
            "nw_path_monitor_create()",
            "nw_path_uses_interface_type(path, nw_interface_type_wifi)",
            "nw_path_uses_interface_type(path, nw_interface_type_cellular)",
            "int sortlens_mobile_network_kind(void)",
            "SortlensStartNetworkMonitor();",
        ] {
            assert!(host.contains(needle), "ios/main.m is missing {needle}");
        }
        let start = host.find("SortlensStartNetworkMonitor();").expect("the monitor starts in the host");
        let run = host.find("sortlens_ios_main();").expect("the event loop starts");
        assert!(start < run, "the monitor starts before the first frame");
        assert!(FRAMEWORKS.contains(&"Network"), "the final link carries Network.framework");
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

    /// iOS draws the keyboard over the window, so a shell laid out against the whole window paints
    /// its bottom bar under the keys. The host measures the keyboard's end frame in the window it
    /// draws into and hands the height to Rust, whose next frame lays the shell above it. A
    /// floating keyboard is not a resize: its frame does not reach the window's bottom edge, so the
    /// observer reports zero rather than lifting the shell for a keyboard nobody is hiding behind.
    #[test]
    fn the_host_reports_the_keyboard_frame_to_rust() {
        let host = include_str!("../../apps/sortlens-mobile/ios/main.m");
        for needle in [
            "void sortlens_mobile_keyboard_inset(double points);",
            "UIKeyboardWillChangeFrameNotification",
            "UIKeyboardFrameEndUserInfoKey",
            "[strongWindow convertRect:value.CGRectValue fromWindow:nil]",
            "sortlens_mobile_keyboard_inset((double)height);",
            "SortlensWatchKeyboard((UIWindow *)window);",
        ] {
            assert!(host.contains(needle), "ios/main.m is missing {needle}");
        }
        let install = host
            .find("SortlensWatchKeyboard((UIWindow *)window);")
            .expect("the window installs the keyboard observer");
        let run = host.find("sortlens_ios_main();").expect("the event loop starts");
        assert!(install < run, "the observer exists before the event loop can show a window");
        let entry = include_str!("../../apps/sortlens-mobile/src/entry.rs");
        assert!(entry.contains("pub extern \"C\" fn sortlens_mobile_keyboard_inset(points: f64)"));
        assert!(entry.contains("crate::keyboard::set(points);"));
        let layout = include_str!("../../apps/sortlens-mobile/src/lib.rs");
        assert!(layout.contains("layout_insets(insets, keyboard)"));
        assert!(layout.contains("max_rect(content_rect(screen, layout))"));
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

    /// A device bundle that is handed to a person is a zip of itself, not a folder of loose files,
    /// and its signature has to survive the packing: Info.plist first as the archive's own rule asks,
    /// every file under the bundle, names without a leading slash, and nothing from outside it. The
    /// packer writes the archive from the paths it is given, so a test can read the whole layout back
    /// with a reader that implements only what it needs to trust it: one stored member, two.
    #[test]
    fn the_device_bundle_packs_into_a_zip_with_its_signature_inside() {
        let bundle = scratch("pack-source");
        let app = bundle.join("Sortlens.app");
        fs::create_dir_all(app.join("_CodeSignature")).expect("the bundle's signature folder");
        fs::write(app.join("Info.plist"), "plist bytes").expect("the bundle's Info.plist");
        fs::write(app.join("Sortlens"), "executable bytes").expect("the bundle's executable");
        fs::write(app.join("_CodeSignature").join("CodeResources"), "signature bytes").expect("the bundle's signature");
        fs::write(app.join("._Info.plist"), "macOS metadata").expect("the volume's metadata");
        fs::write(app.join(".DS_Store"), "finder metadata").expect("the folder's metadata");
        let target = bundle.join("Sortlens-0.1.0.ipa");
        package_app(&app, &target).expect("the bundle packs");

        let bytes = fs::read(&target).expect("the archive was written");
        assert_eq!(
            member_names(&bytes),
            vec![
                "Payload".to_string(),
                "Payload/Sortlens.app".to_string(),
                "Payload/Sortlens.app/Info.plist".to_string(),
                "Payload/Sortlens.app/Sortlens".to_string(),
                "Payload/Sortlens.app/_CodeSignature".to_string(),
                "Payload/Sortlens.app/_CodeSignature/CodeResources".to_string(),
            ]
        );
        assert!(
            !member_names(&bytes)
                .iter()
                .any(|name| name.contains("/._") || name.ends_with(".DS_Store")),
            "the volume's AppleDouble metadata and Finder's .DS_Store are not app content and never travel"
        );
        assert_eq!(member_data(&bytes, "Payload/Sortlens.app/Sortlens"), b"executable bytes");
        assert_eq!(
            member_data(&bytes, "Payload/Sortlens.app/_CodeSignature/CodeResources"),
            b"signature bytes",
            "the signature the owner made must travel inside the archive, not beside it"
        );
        assert_eq!(
            member_data(&bytes, "Payload/Sortlens.app/Info.plist"),
            b"plist bytes",
            "Info.plist goes first: an install reads it before anything else"
        );
        assert!(
            !member_names(&bytes).iter().any(|name| name.starts_with('/') || name.contains("..")),
            "a zip entry is a path relative to the unpack folder, never an absolute one"
        );
    }

    /// A folder that is not an app bundle (no Info.plist) is refused rather than packed: an install
    /// reads that file first, and an archive without one looks complete and fails on the phone.
    #[test]
    fn a_bundle_without_its_info_plist_is_not_packed() {
        let folder = scratch("pack-no-plist").join("Sortlens.app");
        fs::create_dir_all(&folder).expect("the folder");
        fs::write(folder.join("Sortlens"), "executable bytes").expect("an executable");
        let target = folder.parent().expect("a folder").join("Sortlens.ipa");
        let refused = package_app(&folder, &target).expect_err("a bundle without Info.plist is refused");
        assert!(refused.contains("Info.plist"), "the refusal names what is missing: {refused}");
        assert!(!target.exists(), "a refused pack writes no archive");
    }

    /// A package is private the way the bundle is: it holds a signed copy of the person's app, and
    /// nothing about it belongs to another account. It is written through a temporary in its own
    /// folder and renamed into place, so an interrupted pack never leaves a half archive under the
    /// final name.
    #[test]
    fn an_interrupted_pack_never_leaves_half_an_archive_under_its_name() {
        let bundle = scratch("pack-temporary");
        let app = bundle.join("Sortlens.app");
        fs::create_dir_all(&app).expect("the bundle");
        fs::write(app.join("Info.plist"), "plist bytes").expect("the bundle's Info.plist");
        fs::write(app.join("Sortlens"), "v1").expect("the bundle's executable");
        let target = bundle.join("Sortlens.ipa");
        package_app(&app, &target).expect("the first pack");
        fs::write(app.join("Sortlens"), "v2").expect("a rebuilt executable");
        package_app(&app, &target).expect("the second pack");
        assert_eq!(
            member_data(&fs::read(&target).expect("the archive"), "Payload/Sortlens.app/Sortlens"),
            b"v2",
            "a second pack replaces the first whole"
        );
        let leftovers: Vec<String> = fs::read_dir(&bundle)
            .expect("the folder reads")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".ipa"))
            .collect();
        assert_eq!(leftovers, vec!["Sortlens.ipa".to_string()], "one archive, no temporary beside it");
    }

    /// The IPAs the release keeps have no Apple identity because this repository has none: the
    /// package says so in its own name rather than pretending. A name never carries a team, an
    /// identity, a device or a path.
    #[test]
    fn the_packages_name_marks_what_it_is_and_carries_nothing_personal() {
        let name = package_file_name("0.1.0", "unsigned");
        assert_eq!(name, "sortlens-0.1.0-ios-unsigned.ipa");
        let name = package_file_name("0.1.0", "development");
        assert_eq!(name, "sortlens-0.1.0-ios-development.ipa");
    }

    /// The release workflow's iOS job and its publish job. A checkout on Windows may hand the file
    /// back with CRLF line endings, so the line ending is settled first and a job header is still one
    /// line.
    fn release_workflow_jobs(workflow: &str) -> (String, String) {
        let workflow = workflow.replace("\r\n", "\n");
        let ios = workflow.find("\n  ios:\n").expect("the release workflow has an iOS job");
        let publish = workflow.find("\n  publish:\n").expect("the release workflow has a publish job");
        (workflow[ios..publish].to_owned(), workflow[publish..].to_owned())
    }

    /// The release workflow reads the same from a Windows checkout: with CRLF line endings the iOS
    /// and publish jobs are still found, and the slices are the same text as the LF file.
    #[test]
    fn the_release_workflow_reads_with_windows_line_endings() {
        // A Windows checkout may already hold CRLF, so settle on LF before building the CRLF copy.
        let shipped = include_str!("../../.github/workflows/release.yml").replace("\r\n", "\n");
        let (lf_job, lf_attach) = release_workflow_jobs(&shipped);
        let windows = shipped.replace('\n', "\r\n");
        let (windows_job, windows_attach) = release_workflow_jobs(&windows);
        assert_eq!(windows_job, lf_job, "the iOS job is the same job with CRLF");
        assert_eq!(windows_attach, lf_attach, "the publish job is the same job with CRLF");
    }
    /// The release workflow publishes the packages a Mac without an Apple identity can make, with
    /// the same one-glob-per-line rule the APK follows: an unsigned bundle packed into the release
    /// is the artefact that proves the phone build, and the line that builds it runs on macOS.
    #[test]
    fn the_release_workflow_packs_and_attaches_the_ios_bundle() {
        let workflow = include_str!("../../.github/workflows/release.yml");
        let (job, attach) = release_workflow_jobs(workflow);

        for needle in [
            "runs-on: macos-latest",
            "cargo xtask ios device",
            "-ios-unsigned.ipa",
            "upload-artifact",
        ] {
            assert!(job.contains(needle), "the iOS release job never says {needle}");
        }

        for needle in ["dist/*.ipa", "dist/*.apk"] {
            assert!(attach.contains(needle), "the release does not attach {needle}");
        }
        assert!(
            !job.contains("SORTLENS_CODESIGN"),
            "the workflow has no Apple identity, so it must not pretend to sign"
        );
    }

    /// The output of a device run says what still stands between the bundle and a phone. Until now
    /// it said the signing was the owner's and stopped; a person reading it has to know the package
    /// beside the bundle is notation-wrong (an archive is not an installable IPA without an Apple
    /// identity), where it is, and that no Apple account, certificate or device was used.
    #[test]
    fn a_device_run_names_its_package_and_what_it_still_needs() {
        let sentence = device_summary(
            Path::new("/tmp/target/ios/device/Sortlens.app"),
            Path::new("/tmp/target/ios/device/sortlens-0.1.0-ios-unsigned.ipa"),
        );
        for needle in [
            "sortlens-0.1.0-ios-unsigned.ipa",
            "Payload/Sortlens.app",
            "not an installable IPA",
            "Apple identity",
            "no certificate",
            "no device",
        ] {
            assert!(sentence.contains(needle), "the device summary never says {needle}: {sentence}");
        }
    }

    /// A scratch folder of this test's own, so two tests never pack into each other's files. It is
    /// removed when the test ends.
    fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("sortlens-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).expect("the scratch folder");
        folder
    }

    /// The end of central directory's own bytes; a zip reader starts from here, going backwards.
    const END_OF_CENTRAL_DIRECTORY: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
    /// A central directory record's bytes.
    const CENTRAL_DIRECTORY: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];
    /// A local file header's bytes.
    const LOCAL_HEADER: [u8; 4] = [0x50, 0x4b, 0x03, 0x04];

    /// Walk the local headers from the front to the first central directory record. A reader that
    /// trusts offsets alone would start at byte zero if the writer put the directory first, which is
    /// why the archive is also checked from both ends.
    fn walk_local_headers(bytes: &[u8], mut at: usize) -> usize {
        loop {
            assert!(at + 30 <= bytes.len(), "a local header fits in the file");
            assert_eq!(bytes[at..at + 4], LOCAL_HEADER, "a local header begins where the last member ended");
            let size =
                usize::try_from(u32::from_le_bytes([bytes[at + 18], bytes[at + 19], bytes[at + 20], bytes[at + 21]])).expect("a size");
            let name = usize::from(u16::from_le_bytes([bytes[at + 26], bytes[at + 27]]));
            let extra = usize::from(u16::from_le_bytes([bytes[at + 28], bytes[at + 29]]));
            at += 30 + name + extra + size;
            if at + 4 <= bytes.len() && bytes[at..at + 4] == CENTRAL_DIRECTORY {
                return at;
            }
        }
    }

    /// Every member's central directory record, from its offset in the file: (name, crc, size, local).
    fn central_directory(bytes: &[u8]) -> Vec<(String, u32, u32, usize)> {
        let end_of_records = bytes
            .len()
            .checked_sub(22)
            .filter(|&end| bytes[end..end + 4] == END_OF_CENTRAL_DIRECTORY)
            .expect("the archive has an end of central directory record");
        let mut records = Vec::new();
        let mut at = 0;
        if at + 30 <= bytes.len() && bytes[at..at + 4] == LOCAL_HEADER {
            at = walk_local_headers(bytes, at);
        }
        while at + 46 <= bytes.len() && bytes[at..at + 4] == CENTRAL_DIRECTORY {
            let method = u16::from_le_bytes([bytes[at + 10], bytes[at + 11]]);
            assert_eq!(method, 0, "the packer writes stored members only");
            let crc = u32::from_le_bytes([bytes[at + 16], bytes[at + 17], bytes[at + 18], bytes[at + 19]]);
            let size = u32::from_le_bytes([bytes[at + 24], bytes[at + 25], bytes[at + 26], bytes[at + 27]]);
            let name_length = usize::from(u16::from_le_bytes([bytes[at + 28], bytes[at + 29]]));
            let extra_length = usize::from(u16::from_le_bytes([bytes[at + 30], bytes[at + 31]]));
            let comment_length = usize::from(u16::from_le_bytes([bytes[at + 32], bytes[at + 33]]));
            let local =
                usize::try_from(u32::from_le_bytes([bytes[at + 42], bytes[at + 43], bytes[at + 44], bytes[at + 45]])).expect("an offset");
            let name = String::from_utf8(bytes[at + 46..at + 46 + name_length].to_vec()).expect("a UTF-8 name");
            records.push((name, crc, size, local));
            at += 46 + name_length + extra_length + comment_length;
        }
        let end = end_of_records;
        assert_eq!(at, end, "the central directory runs exactly into the end record");
        let count = u16::from_le_bytes([bytes[end + 10], bytes[end + 11]]);
        assert_eq!(usize::from(count), records.len(), "the end record counts every member");
        records
    }

    /// The names of every member in a zip written by the packer, in the order written.
    fn member_names(bytes: &[u8]) -> Vec<String> {
        central_directory(bytes).into_iter().map(|(name, ..)| name).collect()
    }

    /// One member's bytes, read through its record's local offset. The local header's CRC and size
    /// are checked against the directory's, so a reader that believes the file is not fooled by a
    /// wrong offset.
    fn member_data<'a>(bytes: &'a [u8], name: &str) -> &'a [u8] {
        for (member, crc, size, local) in central_directory(bytes) {
            if member != name {
                continue;
            }
            assert_eq!(bytes[local..local + 4], LOCAL_HEADER, "{name}'s local header");
            let local_crc = u32::from_le_bytes([bytes[local + 14], bytes[local + 15], bytes[local + 16], bytes[local + 17]]);
            let local_size = u32::from_le_bytes([bytes[local + 22], bytes[local + 23], bytes[local + 24], bytes[local + 25]]);
            assert_eq!(
                (local_crc, local_size),
                (crc, size),
                "{name}: the local header agrees with the directory"
            );
            let local_name = usize::from(u16::from_le_bytes([bytes[local + 26], bytes[local + 27]]));
            let local_extra = usize::from(u16::from_le_bytes([bytes[local + 28], bytes[local + 29]]));
            let start = local + 30 + local_name + local_extra;
            return &bytes[start..start + usize::try_from(size).expect("a size")];
        }
        panic!("{name} is not in the archive");
    }

    /// A rebuild writes over the executable, so a signature and provisioning profile from an earlier
    /// owner pass no longer describe the bundle. They are removed in place before the new metadata is
    /// written; a normal file beside them is untouched.
    #[test]
    fn a_rebuild_drops_the_previous_signature_and_profile() {
        let app = scratch("stale-signing").join("Sortlens.app");
        fs::create_dir_all(app.join("_CodeSignature")).expect("the old signature folder");
        fs::write(app.join("_CodeSignature").join("CodeResources"), "old").expect("the old signature");
        fs::write(app.join("embedded.mobileprovision"), "old profile").expect("the old profile");
        fs::create_dir_all(app.join("SC_Info")).expect("the old encryption folder");
        fs::write(app.join("Info.plist"), "new plist").expect("a file this rebuild owns");
        clear_stale_signing(&app).expect("the previous signature is cleared");
        for leftover in ["_CodeSignature", "embedded.mobileprovision", "SC_Info"] {
            assert!(!app.join(leftover).exists(), "{leftover} survived the rebuild");
        }
        assert!(
            app.join("Info.plist").exists(),
            "clearing a signature must not clear the build's own files"
        );
    }

    /// The checksum a zip reader verifies. The standard check value for "123456789" is 0xCBF43926;
    /// a table-free implementation that gets this wrong makes every package unreadable.
    #[test]
    fn the_package_checksums_are_the_ones_zip_readers_verify() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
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

    /// `simctl launch` answers a pid, and a launch is only reported while that pid is still the
    /// app's job. A build that traps after its first report line writes no failure of its own, so
    /// the report alone cannot tell a launch from a process that quit.
    #[test]
    fn a_stopped_app_is_not_a_launch() {
        let listing = "70122\t0\tUIKitApplication:app.sortlens.mobile[9741][rb-legacy]\n";
        assert!(app_is_running(listing, 70122), "the job simctl started is the app to trust");
        assert!(!app_is_running(listing, 70123), "another process is not this launch");
        assert!(!app_is_running("", 70122), "no job is a process that stopped");
        let debug = "70122\t0\tUIKitApplication:app.sortlens.mobile.debug[1][rb-legacy]\n";
        assert!(!app_is_running(debug, 70122), "a bundle id merely starting with ours is not ours");
        assert_eq!(parse_launch_pid("app.sortlens.mobile: 74452\n"), Some(74452));
        assert_eq!(parse_launch_pid("app.sortlens.mobile: not a pid\n"), None);
        assert_eq!(parse_launch_pid(""), None);
    }

    /// The command's success line names the runtime it actually launched on, read from the booted
    /// simulator each time rather than from a note written on an earlier day.
    #[test]
    fn the_launch_names_the_runtime_it_ran_on() {
        let listing = "== Devices ==\n-- iOS 27.0 --\n    iPhone 17 (0A7A6B1A-0335-42B2-92E8-33F39DBC8283) (Booted) \n";
        assert_eq!(booted_simulator(listing).as_deref(), Some("iPhone 17 (iOS 27.0)"));
        let shutdown = "== Devices ==\n-- iOS 27.0 --\n    iPhone 17 (0A7A6B1A-0335-42B2-92E8-33F39DBC8283) (Shutdown)\n";
        assert_eq!(booted_simulator(shutdown), None);
        assert_eq!(booted_simulator(""), None);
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
