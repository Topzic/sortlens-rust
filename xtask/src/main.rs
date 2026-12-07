//! Repository tasks.
//!
//! `cargo xtask ci` is what CI runs, so a green local run means a green build. Every check is
//! cheap enough to run on each commit; none of them need network access.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

mod android;
mod intake;
mod ios;
mod workflow;
mod yaml;

// The manifest reader crates/ui's build script uses, so the phone trim and the font report
// cannot disagree with the build about which faces a `CRAFT_FONTS_SCRIPTS` filter keeps.
#[path = "../../crates/ui/src/font_manifest.rs"]
mod font_manifest;

const LIB_CRATES: &[&str] = &[
    "core", "hash", "quality", "testkit", "meta", "media", "sidecar", "geo", "ai", "thumbs", "scan", "catalog", "cull", "insights",
    "similar", "remote", "engine", "ui", "mcp",
];

const APP_CRATES: &[&str] = &["sortlens", "sortlens-cli", "sortlens-mobile", "sortlens-server"];

/// Crates that only the shell may use. Format and platform craft crates (metadata, jpeg, tiff,
/// raw, settings, atomic) are allowed at any layer; these are the ones that assume a window.
const UI_ONLY: &[&str] = &[
    "egui",
    "eframe",
    "craft-ui",
    "craft-window",
    "craft-menu",
    "craft-dialogs",
    "craft-keymap",
    "craft-update",
    "craft-quit",
    "craft-extensions",
];

fn main() -> ExitCode {
    let task = std::env::args().nth(1).unwrap_or_else(|| "help".into());
    let result = match task.as_str() {
        "ci" => ci(),
        "fmt" => run("cargo", &["fmt", "--all", "--", "--check"]),
        "clippy" => run("cargo", &["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"]),
        "test" => run("cargo", &["test", "--workspace"]),
        "mobile" => mobile(),
        "ios" => ios_build(),
        "android" => android_bundle(),
        "probe" => probe(),
        "layers" => layers(),
        "roots" => roots(),
        "assets" => assets(),
        "icons" => icons(),
        "fonts" => fonts(),
        "deny" => deny(),
        "snapshot" => snapshot(),
        "screenshots" => screenshots(),
        "version" => version(),
        "attribution" => attribution(),
        "a11y" => a11y(),
        "perf" => perf(),
        "docs" => docs(),
        "templates" => templates(),
        "workflows" => workflows(),
        "intake" => intake_check(),
        _ => {
            help();
            return ExitCode::SUCCESS;
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("xtask: {message}");
            ExitCode::FAILURE
        }
    }
}

fn help() {
    println!(
        "cargo xtask <task>

  ci       fmt --check, clippy, tests, layer rules, crate roots, asset provenance, fonts
  fmt      check formatting
  clippy   lint every target with -D warnings
  test     run the workspace tests
  mobile   check the phone app and the crates under it for Android and iOS (`mobile android|ios` for one),
           asking the CRAFT_FONTS_SCRIPTS trim a phone build embeds with
  probe    what this machine can run of the phone gates: the pinned toolchain, the phone
           targets, the NDK and Xcode, and the halves it cannot run (SL-J11.9's walk record)
  ios      build the iOS host bundle: `ios sim` also installs and launches it on the booted
 simulator, `ios device` packs the unsigned device bundle into its IPA-shaped
 piece, `sortlens-<version>-ios-unsigned.ipa`, and stops before signing
  android  write the Android bundle metadata (the manifest and the link trampoline's Java,
           including the `sortlens` intent filter) under target/android-bundle and say how it
           is packaged; the APK itself needs this machine's Android host project
  layers   enforce the dependency layering rules
  roots    enforce the crate-level lint header
  assets   enforce that every asset has a provenance entry
  icons    check assets/icon.ico and assets/icon.icns against the drawing; --update rewrites them
  fonts    report the embedded face set and refuse one that misses a script the interface ships
  deny     check licences, advisories, bans and sources against deny.toml
  snapshot golden CLI output; --update rewrites the goldens, then read the diff
  screenshots  paint the shell through egui_kittest and diff the baselines; --update rewrites them,
               --adopt <dir> takes the frames a red CI run uploaded as this adapter's set
  version  one version for the workspace, declared once
  attribution  every dependency attributed, and the document honest about what is linked
  a11y     every custom-painted clickable region registers a name
  perf     measurements for docs/PERF.md (not in ci: a timing that fails on a loaded box gets ignored)
  docs     the documents agree with the tracker, and every crate and document is named
  templates  the GitHub issue forms and the pull-request checklist are the shape GitHub accepts
  workflows  the gates a pull request meets, the intake that reads a report, and the playbook's rules
  intake   check a filed report (SORTLENS_ISSUE_BODY, SORTLENS_ISSUE_LABELS) against its form"
    );
}

fn ci() -> Result<(), String> {
    run("cargo", &["fmt", "--all", "--", "--check"])?;
    run("cargo", &["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"])?;
    run("cargo", &["test", "--workspace"])?;
    layers()?;
    roots()?;
    assets()?;
    fonts()?;
    version()?;
    attribution()?;
    a11y()?;
    docs()?;
    templates()?;
    workflows()?;
    Ok(())
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    let status = Command::new(program)
        .args(args)
        .status()
        .map_err(|error| format!("could not run {program}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} {} failed", args.join(" ")))
    }
}

/// Check the phone app (SL-J10) for the targets it ships on: `cargo xtask mobile [android|ios]`, both
/// when no platform is named. The crates under it are the desktop's own, so a target that stops
/// compiling is a regression in shared code, caught here rather than at the release build. Android
/// needs the NDK (`ANDROID_NDK_HOME`) and iOS needs Xcode, because `ring` and `tract-linalg` compile
/// C and assembly; the Rust targets come from `scripts/bootstrap.sh`.
fn mobile() -> Result<(), String> {
    let platform = std::env::args().nth(2);
    let targets: &[&str] = match platform.as_deref() {
        None => &["aarch64-linux-android", "aarch64-apple-ios"],
        Some("android") => &["aarch64-linux-android"],
        Some("ios") => &["aarch64-apple-ios"],
        Some(other) => return Err(format!("mobile knows android and ios, not {other}")),
    };
    // The phone's trimmed font set (roadmap 3b): a phone build that embeds craft-fonts keeps only
    // the faces the shipped interface languages need, not the whole manifest — a desktop luxury
    // a phone binary does not pay for. Without a checkout to embed from this is a no-op.
    let env: Vec<(String, String)> = if std::env::var_os("CRAFT_FONTS_DIR").is_some() {
        vec![("CRAFT_FONTS_SCRIPTS".to_string(), font_manifest::PHONE_SCRIPTS.join(","))]
    } else {
        Vec::new()
    };
    for target in targets {
        let mut env = env.clone();
        if *target == "aarch64-linux-android" {
            env.extend(android_cc_env(target)?);
        }
        run_env("cargo", &["check", "-p", "sortlens-mobile", "--target", target], &env)?;
    }
    Ok(())
}

/// Build the iOS host (SL-J10, M1): `cargo xtask ios [sim|device]`. The bundle metadata, the
/// static-library link and the install/launch path live in `ios`; this only names the platform and
/// refuses to pretend a non-macOS host can run Xcode.
fn ios_build() -> Result<(), String> {
    let platform = std::env::args().nth(2).unwrap_or_else(|| "sim".into());
    let platform = ios::Platform::parse(&platform).ok_or_else(|| format!("ios builds a simulator or a device, not {platform}"))?;
    if !cfg!(target_os = "macos") {
        return Err("the iOS host needs macOS and Xcode; `cargo xtask mobile ios` type-checks it elsewhere".into());
    }
    if platform == ios::Platform::Device {
        // The device run leaves something a release can publish: the unsigned bundle packed into
        // the IPA-shaped zip, which a Mac without an Apple identity can build and no signing pass
        // this repository does not have could improve on. The summary says what it still needs.
        let (app, package) = ios::package(platform)?;
        println!("xtask: {}", ios::device_summary(&app, &package));
        return Ok(());
    }
    let app = ios::build(platform)?;
    println!("xtask: {}", app.display());
    ios::install_and_launch(&app)?;
    Ok(())
}

/// Write the Android bundle metadata: the manifest and the Java a pairing link needs (SL-J11.8).
/// `android` needs no NDK and no Gradle to answer, because the metadata is data this crate owns;
/// building an APK from it needs both, and the walk that installs one is recorded separately.
fn android_bundle() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().ok_or("xtask is in the workspace")?;
    let dir = android::bundle_dir(&root.join("target"));
    android::write_bundle(&dir)?;
    println!("xtask: {}", dir.join("AndroidManifest.xml").display());
    println!("xtask: {}", dir.join("SortlensLink.java").display());
    println!("xtask: an APK still needs a Gradle host project that compiles this Java beside the native library");
    Ok(())
}

/// The `cc` crate's view of the Android NDK: `CC_<target>` and `AR_<target>` pointing at the NDK's own
/// clang and `llvm-ar`. `ring` compiles C and assembly for the target, and `cc-rs` looks for a bare
/// `aarch64-linux-android-clang` that the NDK has not shipped since r23 — it ships
/// `aarch64-linux-android<api>-clang`, in a directory that is on no `PATH`. Without this the check fails
/// in `ring`'s build script before it reaches any of our code. The NDK is `ANDROID_NDK_HOME`, then
/// `ANDROID_NDK_ROOT`, then the newest under `$ANDROID_HOME/ndk`; one that is not found leaves the
/// environment alone, so a developer with their own `CC_aarch64_linux_android` still wins.
fn android_cc_env(target: &str) -> Result<Vec<(String, String)>, String> {
    let key = target.replace('-', "_");
    if std::env::var_os(format!("CC_{key}")).is_some() {
        return Ok(Vec::new());
    }
    let Some(ndk) = resolve_ndk() else {
        return Ok(Vec::new());
    };
    let host = match std::env::consts::OS {
        "linux" => "linux-x86_64",
        "macos" => "darwin-x86_64",
        "windows" => "windows-x86_64",
        other => return Err(format!("the Android NDK has no toolchain for {other}")),
    };
    let bin = ndk.join("toolchains").join("llvm").join("prebuilt").join(host).join("bin");
    Ok(android_cc_env_in(&bin, target, MIN_ANDROID_API, std::env::consts::OS == "windows"))
}

/// The phone's `min_sdk_version` (`apps/sortlens-mobile/Cargo.toml`): the API level the NDK's clang
/// wrapper for the target is named after.
const MIN_ANDROID_API: u32 = 26;

/// [`android_cc_env`] once the NDK's `bin` directory is known: the variables, as pure data.
fn android_cc_env_in(bin: &Path, target: &str, api: u32, windows: bool) -> Vec<(String, String)> {
    let key = target.replace('-', "_");
    let (clang, ar) = if windows {
        (format!("{target}{api}-clang.cmd"), "llvm-ar.exe".to_string())
    } else {
        (format!("{target}{api}-clang"), "llvm-ar".to_string())
    };
    vec![
        (format!("CC_{key}"), bin.join(clang).display().to_string()),
        (format!("AR_{key}"), bin.join(ar).display().to_string()),
    ]
}

/// Report what this machine can run of the phone gates (SL-J11.9): the pinned toolchain, the phone
/// targets, the NDK and Xcode. A walk recorded from this machine cites this answer instead of
/// guessing, so "the Android half was not run" is a probed fact rather than prose.
///
/// The phone environment is reported, never failed: a Mac without an NDK is a Mac without an NDK,
/// not a defect. A pinned channel, target or component that is missing is failed, because then the
/// build in hand is not the one `rust-toolchain.toml` pins and a gate's result would not mean what
/// the walk says it means. The command is deliberately outside `ci`: the answer is the machine's.
fn probe() -> Result<(), String> {
    let pin_text = fs::read_to_string("rust-toolchain.toml").map_err(|error| format!("rust-toolchain.toml: {error}"))?;
    let pin = Pin::parse(&pin_text);
    let rustc = command_line("rustc", &["--version"]);
    let sysroot = command_line("rustc", &["--print", "sysroot"])
        .map(PathBuf::from)
        .filter(|path| path.is_dir());
    let targets = sysroot.as_deref().map(installed_targets).unwrap_or_default();
    let components = sysroot.as_deref().map(installed_components).unwrap_or_default();
    let xcode = if cfg!(target_os = "macos") {
        command_line("xcode-select", &["-p"]).map(PathBuf::from)
    } else {
        None
    };
    let booted = if xcode.is_some() { booted_simulators() } else { 0 };
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    let probe = Probe {
        pin,
        rustc,
        targets,
        components,
        ndk: resolve_ndk(),
        xcode,
        booted,
        home,
    };
    print!("{}", probe.report());
    report("probe", probe.problems())
}

/// The toolchain `rust-toolchain.toml` pins, and the phone targets and components it names.
#[derive(Debug)]
struct Pin {
    channel: String,
    components: Vec<String>,
    targets: Vec<String>,
}

impl Pin {
    /// Read the `[toolchain]` section only: a `targets` key anywhere else is not this pin, and a
    /// list wrapped over two lines is one list (the file is allowed to be long).
    fn parse(text: &str) -> Pin {
        let section = toolchain_section(text);
        Pin {
            channel: pin_string(&section, "channel").unwrap_or_default(),
            components: pin_list(&section, "components"),
            targets: pin_list(&section, "targets"),
        }
    }
}

/// The `[toolchain]` table of a `rust-toolchain.toml`, folded onto one line so a wrapped array
/// parses like a short one.
fn toolchain_section(text: &str) -> String {
    let mut section = String::new();
    let mut inside = false;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.starts_with('[') {
            inside = line == "[toolchain]";
            continue;
        }
        if inside {
            section.push_str(line);
            section.push(' ');
        }
    }
    section
}

/// The first quoted string after `key =` in a folded section.
fn pin_string(section: &str, key: &str) -> Option<String> {
    let rest = section.split(&format!("{key} =")).nth(1)?;
    rest.split('"').nth(1).map(str::to_string)
}

/// The quoted strings of the array after `key =` in a folded section.
fn pin_list(section: &str, key: &str) -> Vec<String> {
    let Some(rest) = section.split(&format!("{key} =")).nth(1) else {
        return Vec::new();
    };
    let Some(list) = rest.split('[').nth(1).and_then(|rest| rest.split(']').next()) else {
        return Vec::new();
    };
    list.split('"')
        .skip(1)
        .step_by(2)
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}

/// What the probe found. Pure data, so the sentences a walk is recorded from are tested without
/// asking the machine to be wrong.
#[derive(Debug)]
struct Probe {
    pin: Pin,
    /// `rustc --version`'s line, when a compiler answered.
    rustc: Option<String>,
    /// Every target with a `lib/rustlib/<target>` folder in the sysroot.
    targets: Vec<String>,
    /// The pinned components whose program is in the sysroot's `bin`.
    components: Vec<String>,
    /// The NDK `mobile` would build with, when there is one.
    ndk: Option<PathBuf>,
    /// `xcode-select -p`, when Xcode is installed.
    xcode: Option<PathBuf>,
    /// Booted simulators, counted and never named: a probe line is not a device list.
    booted: usize,
    /// The user's home folder, so a path under it prints `~`.
    home: Option<PathBuf>,
}

impl Probe {
    /// The lines a person and the walk record read, one per fact, in a fixed order.
    fn report(&self) -> String {
        let mut out = String::new();
        let rustc = self.rustc.as_deref().unwrap_or("no rustc answered");
        out.push_str(&format!("probe: toolchain {} pinned; {rustc}\n", self.pin.channel));

        let installed: Vec<&str> = self
            .pin
            .targets
            .iter()
            .map(String::as_str)
            .filter(|target| self.targets.iter().any(|have| have == target))
            .collect();
        let missing: Vec<&str> = self
            .pin
            .targets
            .iter()
            .map(String::as_str)
            .filter(|target| !self.targets.iter().any(|have| have == target))
            .collect();
        out.push_str(&format!(
            "probe: targets {} of {} installed: {}\n",
            installed.len(),
            self.pin.targets.len(),
            names(&installed)
        ));
        if !missing.is_empty() {
            out.push_str(&format!("probe: targets missing {}\n", names(&missing)));
        }

        let present: Vec<&str> = self
            .pin
            .components
            .iter()
            .map(String::as_str)
            .filter(|component| self.components.iter().any(|have| have == component))
            .collect();
        let absent: Vec<&str> = self
            .pin
            .components
            .iter()
            .map(String::as_str)
            .filter(|component| !self.components.iter().any(|have| have == component))
            .collect();
        out.push_str(&format!("probe: components {} installed\n", names(&present)));
        if !absent.is_empty() {
            out.push_str(&format!("probe: components missing {}\n", names(&absent)));
        }

        match &self.ndk {
            Some(ndk) => out.push_str(&format!("probe: android NDK at {}; cargo xtask mobile android can run here\n", self.redact(ndk))),
            None => out.push_str(
                "probe: android no NDK: ANDROID_NDK_HOME, ANDROID_NDK_ROOT and $ANDROID_HOME/ndk name none; cargo xtask mobile android cannot run here\n",
            ),
        }
        match &self.xcode {
            Some(xcode) => out.push_str(&format!(
                "probe: ios Xcode at {}; booted simulators: {}; cargo xtask mobile ios can run here\n",
                self.redact(xcode),
                self.booted
            )),
            None => out.push_str("probe: ios no Xcode (xcode-select -p answered nothing); cargo xtask mobile ios cannot run here\n"),
        }

        let verdict = match (self.ios(), self.android()) {
            (true, true) => "the iOS half and the Android half can run here",
            (true, false) => "the iOS half can run here; the Android half cannot",
            (false, true) => "the Android half can run here; the iOS half cannot",
            (false, false) => "neither the iOS half nor the Android half can run here",
        };
        out.push_str(&format!("probe: verdict {verdict}\n"));
        out
    }

    /// The facts that are the repository's, not the machine's: a missing pin means the gates ran
    /// against a toolchain nobody chose.
    fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        match self.rustc.as_deref().and_then(rustc_channel) {
            None => problems.push("no rustc answered (`rustc --version`), so the pinned toolchain cannot be checked".to_string()),
            Some(channel) if channel != self.pin.channel => {
                problems.push(format!("rustc is {channel}, not the pinned {}", self.pin.channel));
            }
            Some(_) => {}
        }
        for target in &self.pin.targets {
            if !self.targets.contains(target) {
                problems.push(format!("the pinned target {target} is not installed"));
            }
        }
        for component in &self.pin.components {
            if !self.components.contains(component) {
                problems.push(format!("the pinned component {component} is not installed"));
            }
        }
        problems
    }

    fn android(&self) -> bool {
        self.ndk.is_some()
    }

    fn ios(&self) -> bool {
        self.xcode.is_some()
    }

    /// A path under the home folder as `~`, with forward slashes: a probe line names the shape of
    /// a machine, never a person's directory.
    fn redact(&self, path: &Path) -> String {
        if let Some(short) = self.home.as_deref().and_then(|home| path.strip_prefix(home).ok()) {
            let short = short.display().to_string().replace('\\', "/");
            return if short.is_empty() { "~".to_string() } else { format!("~/{short}") };
        }
        path.display().to_string()
    }
}

/// A list for a report line, `none` when it is empty.
fn names(items: &[&str]) -> String {
    if items.is_empty() { "none".to_string() } else { items.join(", ") }
}

/// The channel of a `rustc --version` line (`rustc 1.98.0 (…)`).
fn rustc_channel(line: &str) -> Option<&str> {
    line.trim().strip_prefix("rustc ")?.split_whitespace().next()
}

/// One line of a command's standard output, when it answered successfully.
fn command_line(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
}

/// Every target installed in the sysroot, from the `lib/rustlib/<target>` folders a target's
/// standard library is unpacked into.
fn installed_targets(sysroot: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(sysroot.join("lib").join("rustlib")) else {
        return Vec::new();
    };
    let mut targets: Vec<String> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.join("lib").is_dir())
        .filter_map(|path| path.file_name().map(|name| name.to_string_lossy().into_owned()))
        .collect();
    targets.sort();
    targets
}

/// The pinned components whose program is in the sysroot's `bin`: `clippy` ships as
/// `clippy-driver`, and that is what `cargo clippy` runs.
fn installed_components(sysroot: &Path) -> Vec<String> {
    let bin = sysroot.join("bin");
    [("rustfmt", "rustfmt"), ("clippy", "clippy-driver")]
        .into_iter()
        .filter(|(_, program)| bin.join(program).is_file())
        .map(|(name, _)| name.to_string())
        .collect()
}

/// Booted simulators, counted and never named. A machine that cannot answer counts zero.
fn booted_simulators() -> usize {
    Command::new("xcrun")
        .args(["simctl", "list", "devices", "booted"])
        .output()
        .map(|output| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .filter(|line| line.contains("(Booted)"))
                .count()
        })
        .unwrap_or(0)
}

/// The NDK this machine would build the phone for: `ANDROID_NDK_HOME`, then `ANDROID_NDK_ROOT`,
/// then the newest under `$ANDROID_HOME`/`$ANDROID_SDK_ROOT`'s `ndk` folder. `mobile` and `probe`
/// ask this one function, so a walk cannot be recorded against an NDK the build would not use.
fn resolve_ndk() -> Option<PathBuf> {
    ["ANDROID_NDK_HOME", "ANDROID_NDK_ROOT"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .find(|path| path.is_dir())
        .or_else(|| {
            let sdk = std::env::var_os("ANDROID_HOME").or_else(|| std::env::var_os("ANDROID_SDK_ROOT"))?;
            newest_ndk(&PathBuf::from(sdk).join("ndk"))
        })
}

/// The newest version folder under an SDK's `ndk` directory.
fn newest_ndk(ndk: &Path) -> Option<PathBuf> {
    let mut versions: Vec<PathBuf> = fs::read_dir(ndk).ok()?.filter_map(Result::ok).map(|entry| entry.path()).collect();
    versions.sort();
    versions.pop()
}

/// [`run`] with environment variables set for the child only.
fn run_env(program: &str, args: &[&str], env: &[(String, String)]) -> Result<(), String> {
    let mut command = Command::new(program);
    command.args(args);
    for (key, value) in env {
        command.env(key, value);
    }
    let status = command.status().map_err(|error| format!("could not run {program}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} {} failed", args.join(" ")))
    }
}

/// Read the dependency section of a crate manifest, excluding dev-dependencies and build-dependencies.
fn dependencies(manifest: &Path) -> Result<Vec<String>, String> {
    let text = fs::read_to_string(manifest).map_err(|error| format!("{}: {error}", manifest.display()))?;
    let mut deps = Vec::new();
    let mut in_deps = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_deps = line == "[dependencies]";
            continue;
        }
        if !in_deps || line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((name, _)) = line.split_once('=') {
            deps.push(name.trim().to_string());
        }
    }
    Ok(deps)
}

/// The layering rules from `docs/ARCHITECTURE.md`, enforced rather than documented.
fn layers() -> Result<(), String> {
    let mut problems = Vec::new();

    for name in LIB_CRATES {
        let manifest = PathBuf::from(format!("crates/{name}/Cargo.toml"));
        if !manifest.exists() {
            problems.push(format!("missing crate: {name}"));
            continue;
        }
        let deps = dependencies(&manifest)?;

        // Only the ui crate may know that a window exists. `craft-update` is not a window crate:
        // the engine takes it with default features (no egui) for the update check, and the pin's
        // egui feature is exactly what it must not enable.
        if *name != "ui" {
            for dep in &deps {
                if UI_ONLY.contains(&dep.as_str()) && !(*name == "engine" && dep == "craft-update") {
                    problems.push(format!("crates/{name} depends on {dep}; only crates/ui may"));
                }
            }
        }

        // An app crate may never be a dependency.
        for dep in &deps {
            if dep.starts_with("sortlens-app") || APP_CRATES.contains(&dep.as_str()) {
                problems.push(format!("crates/{name} depends on application crate {dep}"));
            }
        }
    }

    for name in APP_CRATES {
        let manifest = PathBuf::from(format!("apps/{name}/Cargo.toml"));
        if !manifest.exists() {
            problems.push(format!("missing app: {name}"));
        }
    }

    // Applications may not depend on other applications (the suite rule).
    for name in APP_CRATES {
        let manifest = PathBuf::from(format!("apps/{name}/Cargo.toml"));
        for dep in dependencies(&manifest)? {
            if dep != *name && APP_CRATES.contains(&dep.as_str()) {
                problems.push(format!("apps/{name} depends on app {dep}"));
            }
        }
    }

    report("layers", problems)
}

fn roots() -> Result<(), String> {
    let mut problems = Vec::new();
    for name in LIB_CRATES {
        let root = PathBuf::from(format!("crates/{name}/src/lib.rs"));
        let text = fs::read_to_string(&root).map_err(|error| format!("{}: {error}", root.display()))?;
        if !text.contains("forbid(unsafe_code)") {
            problems.push(format!("{} has no forbid(unsafe_code)", root.display()));
        }
        for lint in ["clippy::unwrap_used", "clippy::expect_used", "clippy::panic"] {
            if !text.contains(lint) {
                problems.push(format!("{} does not deny {}", root.display(), lint));
            }
        }
    }
    report("roots", problems)
}

/// Check the font stack: the family list, and whether the required scripts are covered.
///
/// The craft-fonts checkout is optional, so "not embedded" is a pass with a clear line rather than a
/// silent success — but a set that *does* embed faces and misses a script the interface ships (its
/// own two, or one a shipped translation is written in) is refused, and so is a `CRAFT_FONTS_SCRIPTS`
/// filter the manifest cannot satisfy. The rules are the manifest reader's, shared with the build
/// script so a report and a build cannot disagree.
fn fonts() -> Result<(), String> {
    let manifest = Path::new("fonts/embedded.txt");
    let dir = std::env::var_os("CRAFT_FONTS_DIR").map(std::path::PathBuf::from);
    let filter_value = std::env::var("CRAFT_FONTS_SCRIPTS").ok();
    let filter = font_manifest::parse_filter(filter_value.as_deref());
    let mut report = Vec::new();
    match &dir {
        None => {
            let trimmed = if filter.is_empty() {
                String::new()
            } else {
                format!("; CRAFT_FONTS_SCRIPTS={} would trim a checkout build", filter.join(","))
            };
            println!("xtask fonts: not embedded (CRAFT_FONTS_DIR is unset) — egui's own faces are used{trimmed}");
            println!("  to embed: git clone https://github.com/storytold/craft-fonts .fonts/craft-fonts");
            println!("            CRAFT_FONTS_DIR=$PWD/.fonts/craft-fonts cargo xtask fonts");
            return Ok(());
        }
        Some(dir) => {
            let checkout = dir.join("fonts/manifest.txt");
            if !checkout.exists() {
                return Err(format!("{} is not a craft-fonts checkout", dir.display()));
            }
            let text = fs::read_to_string(&checkout).map_err(|error| error.to_string())?;
            let parsed = font_manifest::parse(&text)?;
            let kept = font_manifest::select(&parsed, &filter).map_err(|error| format!("CRAFT_FONTS_SCRIPTS: {error}"))?;
            let mut families: Vec<&str> = kept.iter().map(|face| face.family).collect();
            families.sort_unstable();
            families.dedup();
            if filter.is_empty() {
                report.push(format!(
                    "{} face(s) in {} family(ies): {}",
                    kept.len(),
                    families.len(),
                    families.join(", ")
                ));
            } else {
                report.push(format!(
                    "{} of {} face(s) in {} family(ies) after the CRAFT_FONTS_SCRIPTS filter ({}): {}",
                    kept.len(),
                    parsed.len(),
                    families.len(),
                    filter.join(","),
                    families.join(", ")
                ));
            }
            // The same rule the build enforces on itself: the embedded set must cover the
            // interface's own scripts and every shipped language's — a release that offers a
            // language it cannot paint is a defect, not a note.
            if let Some(problem) = font_manifest::validate(&text, &filter)?.into_iter().next() {
                return Err(problem);
            }
        }
    }
    if let Ok(written) = fs::read_to_string(manifest) {
        report.push(format!("last written record: {}", written.trim()));
    }
    for line in &report {
        println!("  {line}");
    }
    println!("xtask fonts: ok ({} note(s))", report.len());
    Ok(())
}

/// Diff (or rewrite) the golden outputs in `apps/sortlens-cli/tests/golden`.
///
/// Read-only by default, because that is what CI runs: the goldens are a claim about what the tool
/// says, and a check that can update its own expectation checks nothing. `--update` exists for the
/// person making an intended change, and printing the diff is left to `git diff`.
fn snapshot() -> Result<(), String> {
    if std::env::args().any(|arg| arg == "--update") {
        println!("xtask snapshot: rewriting goldens — read `git diff` before committing");
        let status = Command::new("cargo")
            .args(["test", "-p", "sortlens-cli", "--test", "golden"])
            .env("SORTLENS_UPDATE_GOLDEN", "1")
            .status()
            .map_err(|error| format!("could not run cargo: {error}"))?;
        if !status.success() {
            return Err("rewriting the goldens failed".to_string());
        }
        return Ok(());
    }
    run("cargo", &["test", "-p", "sortlens-cli", "--test", "golden"])
}

/// Paint the shell and compare it with the committed baselines (ROADMAP Phase 3 item 9).
///
/// Opt-in on purpose: `cargo xtask ci` is headless, and this needs a GPU adapter. The test file is
/// gated on `sortlens-ui`'s `screenshots` feature, so it does not even compile into a normal run.
/// Tests run one at a time: each one creates a wgpu device, and six devices at once is a way to make
/// a screenshot fail for a reason that has nothing to do with the UI.
fn screenshots() -> Result<(), String> {
    let mut update = false;
    let mut adopt: Option<String> = None;
    // args[1] is the task itself; everything after it belongs to this one.
    let mut rest = std::env::args().skip(2);
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--update" => update = true,
            "--adopt" => {
                adopt = Some(
                    rest.next()
                        .ok_or("--adopt needs the directory `gh run download <run-id> -n screenshot-set -D <dir>` wrote")?,
                );
            }
            other => return Err(format!("screenshots does not take `{other}`")),
        }
    }
    if let Some(dir) = adopt {
        if update {
            return Err(
                "--adopt and --update disagree: one adopts the paint an adapter uploaded, the other rewrites from this machine's"
                    .to_string(),
            );
        }
        return adopt_screenshots(Path::new(&dir));
    }
    if update {
        println!("xtask screenshots: rewriting baselines — read `git diff --stat` and open the images");
    }
    let mut command = Command::new("cargo");
    command.args([
        "test",
        "-p",
        "sortlens-ui",
        "--features",
        "screenshots",
        "--test",
        "screenshots",
        "--",
        "--test-threads=1",
    ]);
    if update {
        command.env("UPDATE_SNAPSHOTS", "1");
    }
    let status = command.status().map_err(|error| format!("could not run cargo: {error}"))?;
    if !status.success() {
        return Err("the screenshot baselines do not match (see crates/ui/tests/snapshots)".to_string());
    }
    Ok(())
}

/// Adopt the frames a red CI run handed over as the baseline set this run names.
///
/// A run whose adapter paints differently from the committed set compares against
/// `tests/snapshots/<set>/` and, when a scene does not match, writes what it painted as
/// `<scene>.new.png` beside the baselines; the workflow uploads them. Downloading them and copying
/// them in by hand is four renames, a directory that has to be right, and a hash check to be sure the
/// file being adopted is the paint the run reported — the ritual that cost two red trunks. This is
/// that step, once, from the folder `gh run download` wrote:
///
/// ```text
/// gh run download <run-id> -n screenshot-set -D .ci-shots
/// SORTLENS_SNAPSHOT_SET=lavapipe cargo xtask screenshots --adopt .ci-shots
/// ```
fn adopt_screenshots(dir: &Path) -> Result<(), String> {
    let set = set_dir(&std::env::var("SORTLENS_SNAPSHOT_SET").unwrap_or_default());
    if set.is_empty() {
        return Err(
            "--adopt needs SORTLENS_SNAPSHOT_SET to name the set these frames were painted for, so one machine's paint cannot land in the committed baselines"
                .to_string(),
        );
    }
    if !dir.is_dir() {
        return Err(format!(
            "{} is not a directory: pass the folder `gh run download` wrote",
            dir.display()
        ));
    }
    let adopted = adopt_frames(Path::new(SNAPSHOT_ROOT), dir, &set)?;
    if adopted == 0 {
        return Err(format!(
            "no `.new.png` frame under {}: a run whose paint matched its baselines uploads none",
            dir.display()
        ));
    }
    println!("adopted {adopted} frame(s) into {SNAPSHOT_ROOT}/{set}; read `git diff --stat` and open the images");
    Ok(())
}

/// Copy every frame under `dir` into `root/<set>`, answering how many landed.
///
/// The root is a parameter so the rule can be tested without touching the committed baselines; the
/// command passes the crate's own directory.
fn adopt_frames(root: &Path, dir: &Path, set: &str) -> Result<usize, String> {
    let mut adopted = 0usize;
    for frame in frames_under(dir)? {
        let Some(destination) = adopted_baseline(root, set, &frame) else {
            continue;
        };
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|err| format!("could not make {}: {err}", parent.display()))?;
        }
        fs::copy(&frame, &destination).map_err(|err| format!("could not write {}: {err}", destination.display()))?;
        println!("adopted {} -> {}", frame.display(), destination.display());
        adopted += 1;
    }
    Ok(adopted)
}

/// Where one downloaded frame belongs: the set's own directory under the crate's baselines.
///
/// The harness names a baseline `tests/snapshots/<set>/<scene>.png` and hands a run that did not
/// match the paint as `<scene>.new.png` beside it, under the same set folder. So a frame keeps its own
/// name minus `.new`, and anything that is not a frame (`.diff.png`, a notes file) is not adopted.
fn adopted_baseline(root: &Path, set: &str, painted: &Path) -> Option<PathBuf> {
    let name = painted.file_name()?.to_str()?.strip_suffix(".new.png")?;
    // `.DS_Store`, `._name.png` and the like are a filesystem's luggage, not a paint: a name that
    // starts with a dot is never a scene, and `gh run download` unpacks whatever the archiver wrote.
    if name.is_empty() || name.starts_with('.') {
        return None;
    }
    Some(root.join(set).join(format!("{name}.png")))
}

/// The crate's baselines, where the harness reads them.
const SNAPSHOT_ROOT: &str = "crates/ui/tests/snapshots";

/// A set name as a directory, spelled exactly as the harness spells it.
///
/// The rule lives in `crates/ui/tests/screenshots.rs`, which is a test binary this crate cannot link,
/// so it is copied rather than shared — and `a_set_name_is_a_directory_like_the_harness_spells_it`
/// holds the same cases, because a frame adopted into a folder the comparing run never reads is a fix
/// that changes nothing.
fn set_dir(set: &str) -> String {
    let mut out = String::new();
    for ch in set.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

/// Every file under a directory, in a stable order, so one download adopts the same way twice.
fn frames_under(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        let entries = fs::read_dir(&next).map_err(|err| format!("could not read {}: {err}", next.display()))?;
        for entry in entries {
            let path = entry.map_err(|err| format!("could not read {}: {err}", next.display()))?.path();
            if path.is_dir() {
                pending.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

/// Run cargo-deny against the allow-list in `deny.toml`.
///
/// A missing cargo-deny is a failure, not a pass: a check that quietly does nothing when its tool is
/// absent is worse than no check, because the badge still goes green. CI installs it; locally it is
/// `cargo install cargo-deny --locked`.
fn deny() -> Result<(), String> {
    let installed = Command::new("cargo")
        .args(["deny", "--version"])
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false);
    if !installed {
        return Err("cargo-deny is not installed; run: cargo install cargo-deny --locked".to_string());
    }
    run("cargo", &["deny", "check"])
}

/// Every dependency is attributed, and the document says which ones are actually linked.
///
/// Two failure modes matter and this catches both. A crate can be linked into the app and missing from the
/// document, which is a licence nobody read; or the document can name crates that no longer appear in any
/// manifest, which is a table that has stopped describing the software. Crates declared for a later
/// milestone but not linked yet are listed separately, because "declared" and "shipped" are different
/// claims and a reader deserves to know which is which.
fn attribution() -> Result<(), String> {
    let doc = fs::read_to_string("docs/ATTRIBUTION.md").map_err(|error| format!("ATTRIBUTION.md: {error}"))?;
    let mut problems = Vec::new();

    let workspace = fs::read_to_string("Cargo.toml").map_err(|error| format!("Cargo.toml: {error}"))?;
    let mut declared: Vec<String> = Vec::new();
    let mut inside = false;
    for line in workspace.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            inside = trimmed == "[workspace.dependencies]";
            continue;
        }
        if inside
            && let Some((name, _)) = trimmed.split_once(" = ")
            && !name.starts_with("sortlens-")
        {
            declared.push(name.to_string());
        }
    }

    let mut manifests: Vec<String> = Vec::new();
    for folder in ["crates", "apps", "xtask"] {
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let manifest = entry.path().join("Cargo.toml");
            if let Ok(text) = fs::read_to_string(&manifest) {
                manifests.push(text);
            }
        }
    }
    // A crate is linked when some manifest asks for it from the workspace.
    let linked: Vec<&String> = declared
        .iter()
        .filter(|name| {
            manifests.iter().any(|text| {
                text.lines().any(|line| {
                    // Both spellings count: `name = { workspace = true }` and `name.workspace = true`.
                    let Some((key, rest)) = line.trim().split_once('=') else {
                        return false;
                    };
                    let key = key.trim();
                    if let Some(dotted) = key.strip_suffix(".workspace") {
                        return dotted == name.as_str() && rest.trim() == "true";
                    }
                    key == name.as_str() && rest.contains("workspace = true")
                })
            })
        })
        .collect();
    let pending: Vec<&String> = declared.iter().filter(|name| !linked.contains(name)).collect();

    for name in &linked {
        if !doc.contains(&format!("`{name}`")) {
            problems.push(format!("{name} is linked but docs/ATTRIBUTION.md does not attribute it"));
        }
    }
    // The "Data and models" section is a table of pinned model files, not dependencies; its names
    // are checked against the manifest's pinned URLs below instead of against Cargo.toml.
    let dependency_doc = doc
        .split("## ")
        .filter(|section| !section.trim_start().starts_with("Data and models"))
        .collect::<Vec<_>>()
        .join("## ");
    let (linked_section, pending_section) = split_attribution(&dependency_doc);
    for name in &pending {
        if !pending_section.contains(&format!("`{name}`")) {
            problems.push(format!(
                "{name} is declared in Cargo.toml but not linked; list it under \"Declared, not linked yet\""
            ));
        }
    }
    // The other direction: a table entry that no longer describes anything.
    for table in [&linked_section, &pending_section] {
        for name in crate_names_in(table) {
            if !declared.contains(&name) {
                problems.push(format!("docs/ATTRIBUTION.md lists `{name}`, which is not a dependency any more"));
            }
        }
    }

    // Pinned model weights: every release URL the manifest pins must be attributed, and a manifest
    // with no pins must say plainly that it has none.
    let manifest_source = fs::read_to_string("crates/ai/src/manifest.rs").map_err(|error| format!("manifest.rs: {error}"))?;
    let pinned: Vec<&str> = manifest_source
        .lines()
        .filter_map(|line| line.split("https://github.com/Topzic/sortlens-rust/releases/download/").nth(1))
        .filter_map(|rest| rest.split('"').next())
        .collect();
    for url in &pinned {
        let file = url.rsplit('/').next().unwrap_or("");
        if !file.is_empty() && !doc.contains(file) {
            problems.push(format!("the manifest pins {file}, but docs/ATTRIBUTION.md does not attribute it"));
        }
    }
    if !manifest_source.contains("models: Vec::new()") && pinned.is_empty() {
        problems.push(
            "the manifest pins real weights but none of their release URLs appear in crates/ai/src/manifest.rs's expected form".into(),
        );
    }

    // Every family an embedded build carried has to be attributed, once each.
    if let Ok(fonts) = fs::read_to_string("fonts/embedded.txt") {
        let mut families: Vec<&str> = fonts
            .lines()
            .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
            .map(|line| line.split('|').next().unwrap_or("").trim())
            .filter(|family| !family.is_empty())
            .collect();
        families.sort_unstable();
        families.dedup();
        for family in families {
            if !doc.contains(family) {
                problems.push(format!("the embedded font family \"{family}\" is not attributed"));
            }
        }
    }

    // And the honest entry for the half that ships no third-party data at all.
    if !doc.contains("No model weights") {
        problems.push("docs/ATTRIBUTION.md must say that no model weights, corpora or datasets ship with this project".into());
    }

    println!(
        "xtask attribution: {} linked, {} declared but not linked",
        linked.len(),
        pending.len()
    );
    report("attribution", problems)
}

/// The parts of the document the checks care about, split by heading.
fn split_attribution(doc: &str) -> (String, String) {
    let mut linked = String::new();
    let mut pending = String::new();
    let mut current: &mut String = &mut linked;
    for line in doc.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("## ") {
            current = if trimmed.to_lowercase().contains("not linked") {
                &mut pending
            } else {
                &mut linked
            };
        }
        current.push_str(line);
        current.push('\n');
    }
    (linked, pending)
}

/// Backticked names at the start of a table row, which is how a dependency row is written.
fn crate_names_in(section: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in section.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('|') {
            continue;
        }
        let Some(start) = trimmed.find('`') else {
            continue;
        };
        let rest = &trimmed[start + 1..];
        let Some(end) = rest.find('`') else {
            continue;
        };
        let name = &rest[..end];
        if name.chars().next().is_some_and(|c| c.is_ascii_lowercase())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            names.push(name.to_string());
        }
    }
    names
}

/// Every custom-painted clickable region has to say what it is.
///
/// A grid cell, a contact sheet and a cull strip are painted rather than built from widgets, so nothing
/// gives them a name: without `a11y::label_widget` a screen reader sees empty space where the photo is.
/// This walks the shell function by function — function granularity, because a line-level rule would break
/// the first time a call is reformatted — and fails when a region that can be clicked registers nothing.
///
/// It cannot check the emitted tree: this egui version has no public way to read accessibility nodes back,
/// so the labels themselves are tested as pure functions and this check covers the plumbing. Both halves
/// are named in ROADMAP so nobody mistakes one for the other.
fn a11y() -> Result<(), String> {
    let mut problems = Vec::new();
    for file in ["crates/ui/src/shell.rs"] {
        let text = fs::read_to_string(file).map_err(|error| format!("{file}: {error}"))?;
        let mut current: Option<(String, bool, bool)> = None;
        let mut functions: Vec<(String, bool, bool)> = Vec::new();
        for line in text.lines() {
            let trimmed = line.trim_start();
            let starts_function = (trimmed.starts_with("fn ") || trimmed.starts_with("pub fn ")) && trimmed.contains('(');
            if starts_function {
                if let Some(done) = current.take() {
                    functions.push(done);
                }
                let name = trimmed
                    .split('(')
                    .next()
                    .unwrap_or(trimmed)
                    .trim_start_matches("pub ")
                    .trim_start_matches("fn ")
                    .to_string();
                current = Some((name, false, false));
                continue;
            }
            if let Some((_, clickable, named)) = current.as_mut() {
                if line.contains("Sense::click()") || line.contains("Sense::click_and_drag()") {
                    *clickable = true;
                }
                if line.contains("a11y::label_widget(") {
                    *named = true;
                }
            }
        }
        if let Some(done) = current.take() {
            functions.push(done);
        }
        for (name, clickable, named) in functions {
            if clickable && !named {
                problems.push(format!(
                    "{file}: {name} makes a region clickable without naming it for assistive technology"
                ));
            }
        }
    }
    report("a11y", problems)
}

/// Run the measurement binary in release mode and let it print its own table.
///
/// Deliberately outside `ci`. A timing that fails on a loaded CI box teaches people to ignore the check,
/// and a timing that passes there says nothing about a library on someone's laptop. The numbers live in
/// `docs/PERF.md` next to the machine they came from; this only makes them reproducible.
fn perf() -> Result<(), String> {
    let passthrough: Vec<String> = std::env::args().skip(2).collect();
    let mut args = vec!["run", "-q", "--release", "-p", "sortlens-perf", "--"];
    args.extend(passthrough.iter().map(String::as_str));
    run("cargo", &args)
}

/// The documents must agree with the tracker, and every crate and document must be named.
///
/// Three drifts this exists to catch, all of which happened at least once while the plan ran:
///
/// 1. **README's status said M0–M8** while M10 had shipped. The milestone range is now computed from
///    `docs/ROADMAP.md` — the highest milestone with a ticked row — and required in both `README.md` and
///    `docs/PLAN.md`, so prose cannot quietly fall behind the checkboxes.
/// 2. **New crates and apps went unlisted** (`sortlens-icon`, `sortlens-perf` were added to the workspace
///    and the layer diagram in `docs/ARCHITECTURE.md` only by hand, if at all).
/// 3. **`docs/PERF.md` existed and the README's document table never mentioned it**, so the measurements
///    were reachable only if you already knew the file name.
///
/// Deliberately not a prose linter: it checks facts that have one right answer (a range, a path, a name),
/// not how they are phrased.
fn docs() -> Result<(), String> {
    let mut problems = Vec::new();
    let readme = fs::read_to_string("README.md").map_err(|error| format!("README.md: {error}"))?;
    let plan = fs::read_to_string("docs/PLAN.md").map_err(|error| format!("docs/PLAN.md: {error}"))?;
    let roadmap = fs::read_to_string("docs/ROADMAP.md").map_err(|error| format!("docs/ROADMAP.md: {error}"))?;
    let architecture = fs::read_to_string("docs/ARCHITECTURE.md").map_err(|error| format!("docs/ARCHITECTURE.md: {error}"))?;

    let Some(shipped) = shipped_through(&roadmap) else {
        problems.push("docs/ROADMAP.md has no milestone with a ticked row".to_string());
        return report("docs", problems);
    };
    let range = format!("M0–M{shipped}");
    // The badge is percent-encoded for the dash, which is how it silently kept saying M0–M7.
    let badge = format!("M0%E2%80%93M{shipped}");
    if !readme.contains(&range) {
        problems.push(format!("README.md never says {range}, which is what docs/ROADMAP.md has shipped"));
    }
    if !readme.contains(&badge) {
        problems.push(format!("README.md's status badge does not say {range} (encoded as {badge})"));
    }
    if !plan.contains(&range) {
        problems.push(format!("docs/PLAN.md §12 never says {range}"));
    }

    // SL-J11 lets the phone's whole shell run on the phone's own library or on the owner's computer.
    // That changes promises that live in these documents, so each one names the plan item that
    // governs the change: a later edit that deletes the cross-reference is the sweep coming undone.
    // README.md is also checked for the sentence the change retires, because the product's first
    // paragraph is where it was made.
    for path in [
        "README.md",
        "docs/PLAN.md",
        "docs/ARCHITECTURE.md",
        "docs/UX.md",
        "docs/FEATURES.md",
        "docs/BEHAVIOUR.md",
        "docs/RELEASE.md",
        "docs/USER_TESTING.md",
        "docs/scheduled_prompts/sortlens-continue-loop.md",
    ] {
        let text = fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
        if !text.contains("SL-J11") {
            problems.push(format!(
                "{path} does not name SL-J11, the plan item that changes the phone's library source"
            ));
        }
    }
    if readme.contains("No account, no cloud") {
        problems.push("README.md still says \"No account, no cloud\", which SL-J11's optional own computer makes untrue".to_string());
    }
    // The remote-access guide is the only place the product says how a phone reaches a computer
    // that is not on its own machine. Its three facts are the ones a rename or a security change
    // moves: the link a person opens, the flag that serves another machine at all, and the one
    // plaintext route, which the guide has to name so it can refuse it.
    let remote = fs::read_to_string("docs/REMOTE.md").map_err(|error| format!("docs/REMOTE.md: {error}"))?;
    for (fact, why) in [
        ("sortlens://pair", "the pairing link sortlens-server prints"),
        ("--bind lan", "the flag that serves a machine other than this one"),
        ("--allow-plaintext-lan", "the plaintext route the guide refuses off loopback"),
    ] {
        if !remote.contains(fact) {
            problems.push(format!("docs/REMOTE.md does not name {fact}, {why}"));
        }
    }

    // SL-J11.9's sweep: two documents promised a shell that could only read this phone, and one
    // of them still said so after the mirror and the two-source shell shipped. The sweep holds
    // only while the retired sentence stays out and the sentence that replaced it stays in.
    let mobile_plan = fs::read_to_string("docs/MOBILE_PLAN.md").map_err(|error| format!("docs/MOBILE_PLAN.md: {error}"))?;
    problems.extend(retired_library_claims(&mobile_plan, &architecture));
    // SL-J11.8's closure: the guide names the sealed copy the AndroidKeyStore makes and the file
    // only as its fallback, and the plan records the same.
    problems.extend(android_token_store(&remote, std::slice::from_ref(&mobile_plan)));
    // SL-J11's closing sweep: the status count and the open list are read from the roadmap, so a
    // ticked row cannot stay described as open and an open row cannot disappear from the list.
    problems.extend(readme_open_list_names_open_rows(&readme, &roadmap));
    problems.extend(readme_status_counts_open_rows(&readme, &roadmap));
    // The same list may not name a rung that has shipped as still missing: the merged timeline has
    // a door, Android opens the pairing link, and the Keystore bridge is in `sealed.rs`.
    problems.extend(retired_sources_limits(&readme));

    // Every crate and app in the workspace is named in the layer diagram.
    for entry in fs::read_dir("crates").map_err(|error| format!("crates: {error}"))? {
        let path = entry.map_err(|error| format!("crates: {error}"))?.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let package = format!("sortlens-{name}");
        if !architecture.contains(&package) {
            problems.push(format!("crates/{name} is not in docs/ARCHITECTURE.md's layer diagram ({package})"));
        }
    }
    for entry in fs::read_dir("apps").map_err(|error| format!("apps: {error}"))? {
        let path = entry.map_err(|error| format!("apps: {error}"))?.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !architecture.contains(name) {
            problems.push(format!("apps/{name} is not named in docs/ARCHITECTURE.md"));
        }
    }

    // Every document is reachable from the README.
    for entry in fs::read_dir("docs").map_err(|error| format!("docs: {error}"))? {
        let path = entry.map_err(|error| format!("docs: {error}"))?.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        // A non-native volume writes an AppleDouble sidecar for every file it touches; it is
        // metadata, not a document, and it must not turn the reachability check red.
        if name.starts_with("._") {
            continue;
        }
        if path.extension().and_then(|extension| extension.to_str()) != Some("md") {
            continue;
        }
        if !readme.contains(name) {
            problems.push(format!("docs/{name} is not mentioned anywhere in README.md"));
        }
    }
    report("docs", problems)
}

/// The claims about the phone's library that SL-J11 retired (SL-J11.9).
///
/// `docs/MOBILE_PLAN.md` promised a shell that could not read the computer's library and
/// `docs/ARCHITECTURE.md` promised a phone with no network at run time. Both are untrue since
/// the mirror and the two-source shell shipped, so the sweep is only finished while the retired
/// sentences stay out and the sentence that replaced the first one stays in. Both are facts — the
/// document either says the two-source shell or it does not — so this is a check, not a prose
/// linter, and whitespace and case are folded because a rewrapped line is not a different claim.
fn retired_library_claims(plan: &str, architecture: &str) -> Vec<String> {
    let flat = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    // The two sentences live in one line each; the rest of either document may discuss the old
    // wording (a progress note does), so only the line that states the fact is read.
    let evidence = flat(
        plan.lines()
            .find(|line| line.trim_start().starts_with("- `apps/sortlens-mobile/src/lib.rs`"))
            .unwrap_or(""),
    );
    let phones = flat(
        architecture
            .lines()
            .find(|line| line.trim_start().starts_with("- Phones:"))
            .unwrap_or(""),
    );
    let mut problems = Vec::new();
    if evidence.contains("does not yet expose a remote-server library browser") {
        problems.push(
            "docs/MOBILE_PLAN.md still says the phone does not expose the computer's library, which SL-J11.3 and SL-J11.4 shipped"
                .to_string(),
        );
    }
    if !evidence.contains("reads either library") {
        problems.push("docs/MOBILE_PLAN.md no longer says the phone's whole shell reads either library".to_string());
    }
    if phones.contains("no network at runtime") {
        problems.push(
            "docs/ARCHITECTURE.md still says the phone uses no network at run time, which the paired mirror makes untrue".to_string(),
        );
    }
    problems
}

/// The README's open list has to name the rows that are still open (SL-J11.9).
///
/// The status paragraph at the top of `README.md` names **SL-J10** and **SL-J11** as the two
/// buildable rows that stay open, and `docs/ROADMAP.md` confirms both are unticked. The
/// "What is still open" list further down is where a reader goes to find out what is left, and it
/// described the phone app but said nothing about the source feature — so the paragraph promised a
/// row the list never explained. This checks the one fact that has one right answer: both open rows
/// are named *inside that section*, not merely somewhere in the file.
///
/// A section ends at the next heading of the same or higher rank, so the "Deliberately absent"
/// paragraph that follows is not the open list and does not count. The rows are read as their
/// `(code)` label, which is how both are written, so a rewording of the prose is not a failure.
fn readme_open_list(readme: &str) -> Option<&str> {
    let heading = "### What is still open";
    let start = readme.find(heading)?;
    let body = &readme[start + heading.len()..];
    Some(body.find("\n### ").or_else(|| body.find("\n## ")).map_or(body, |end| &body[..end]))
}

/// The merged timeline got its door on 2026-12-07 — `Open both libraries` in Settings' library
/// source section, the page behind it, and a row that opens its photograph in the owning library —
/// Android opens the pairing link through the intent filter `cargo xtask android` generates the
/// same day, and `sealed.rs` seals the token under an AndroidKeyStore key. The list once said the
/// timeline "stays behind the owner's explicit opt-in, since nothing opens it yet" and named the
/// intent filter and a Keystore bridge that "waits on a host project"; all three rungs shipped, so
/// naming any of them as missing tells a reader the source row is less finished than it is.
/// This is a fact a later edit can quietly undo, so it is checked rather than left to prose.
///
/// Only the open list is read: the dated progress notes keep their history, and a note that records
/// what was blocked then is evidence, not a claim about the app today.
fn retired_sources_limits(readme: &str) -> Vec<String> {
    let Some(section) = readme_open_list(readme) else {
        return Vec::new();
    };
    let folded = fold_claims(section);
    let mut problems = Vec::new();
    if folded.contains("nothing opens it") {
        problems.push(
            "README.md's \"What is still open\" says nothing opens the merged timeline, which Settings' `Open both libraries` and its page do since 2026-12-07"
                .to_string(),
        );
    }
    if folded.contains("intent filter") {
        problems.push(
            "README.md's \"What is still open\" still names Android's intent filter, which `cargo xtask android` generates since 2026-12-07"
                .to_string(),
        );
    }
    if folded.contains("waits on a host project") {
        problems.push(
            "README.md's \"What is still open\" still says Android's Keystore bridge waits on a host project, which `sealed.rs` and `cargo xtask android` supply since 2026-12-07"
                .to_string(),
        );
    }
    problems
}

/// The two buildable rows README's status names, paired with the ROADMAP row that decides each.
const BUILDABLE_ROWS: [(&str, &str); 2] = [("SL-J10", "3b."), ("SL-J11", "3c.")];

/// Whether `docs/ROADMAP.md`'s `prefix` row is still open (`Some(true)`), ticked (`Some(false)`),
/// or absent (`None`), read from the checkbox the roadmap already uses.
fn roadmap_row_open(roadmap: &str, prefix: &str) -> Option<bool> {
    roadmap.lines().find_map(|line| {
        // The buildable rows are the top-level ones; indented `3b.`-numbered sub-items under a
        // phase are a different list, so only a marker at column zero counts.
        let line = line.trim_end();
        let (open, row) = if let Some(row) = line.strip_prefix("- [ ] ") {
            (true, row)
        } else {
            (false, line.strip_prefix("- [x] ")?)
        };
        row.starts_with(prefix).then_some(open)
    })
}

/// The first line of the open list's bullet for `row`, which is where its status word is written.
fn open_list_bullet<'a>(section: &'a str, row: &str) -> Option<&'a str> {
    section
        .lines()
        .find(|line| line.trim_start().starts_with("- **") && line.contains(&format!("({row})")))
}

/// The README's "What is still open" list has to agree with `docs/ROADMAP.md`.
///
/// Closing SL-J11.8 ticks `3c.` in the roadmap, so the source row may stay in the list only as a
/// dated "Closed" note; the phone row is still open and may not disappear. This is the fact a
/// later tick can quietly contradict, so it is read from the roadmap rather than restated.
fn readme_open_list_names_open_rows(readme: &str, roadmap: &str) -> Vec<String> {
    let Some(section) = readme_open_list(readme) else {
        return vec!["README.md has no \"What is still open\" section, where the open rows are listed".to_string()];
    };
    let mut problems = Vec::new();
    for (row, prefix) in BUILDABLE_ROWS {
        match roadmap_row_open(roadmap, prefix) {
            Some(true) => {
                if open_list_bullet(section, row).is_none() {
                    problems.push(format!(
                        "README.md's \"What is still open\" does not name {row}, a row docs/ROADMAP.md leaves open"
                    ));
                }
            }
            Some(false) => {
                if open_list_bullet(section, row).is_some_and(|bullet| !bullet.to_lowercase().contains("closed")) {
                    problems.push(format!(
                        "README.md's \"What is still open\" still carries {row}, which docs/ROADMAP.md ticks"
                    ));
                }
            }
            None => problems.push(format!("docs/ROADMAP.md has no {prefix} row for {row}")),
        }
    }
    problems
}

/// The status paragraph's count is the same fact from the other side: two rows while both are
/// open, one after the source row closes.
fn readme_status_counts_open_rows(readme: &str, roadmap: &str) -> Vec<String> {
    let open = BUILDABLE_ROWS
        .iter()
        .filter(|(_, prefix)| roadmap_row_open(roadmap, prefix) == Some(true))
        .count();
    let expected = match open {
        0 => "No buildable row stays open",
        1 => "One buildable row stays open",
        _ => "Two buildable rows stay open",
    };
    if readme.contains(expected) {
        Vec::new()
    } else {
        vec![format!(
            "README.md's status does not say \"{expected}\", which is what docs/ROADMAP.md shows ({open} open buildable row(s))"
        )]
    }
}

/// A claim as it reads once the wrapping is gone.
///
/// Prose wraps and quotes words, so a phrase a gate looks for has to be compared the way a reader
/// takes it: letters and digits, one space between words, case folded.
fn fold_claims(text: &str) -> String {
    let spaced = text
        .to_lowercase()
        .chars()
        .map(|character| if character.is_ascii_alphanumeric() { character } else { ' ' })
        .collect::<String>();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The Android token store's note (SL-J11.8).
///
/// The bridge landed: `sealed::SealedVault` seals the paired token and the pinned fingerprint
/// into one `0600` document under a key the AndroidKeyStore makes. The guide has to say that,
/// name the plaintext file only as the fallback a refusing key store leaves the secret in, and
/// not regress to the pre-bridge limit ("a file rather than the Keystore"). The token is sealed
/// under a Keystore key, not stored in the Keystore, so that stronger claim is still refused.
fn android_token_store(guide: &str, documents: &[String]) -> Vec<String> {
    let folded = fold_claims(guide);
    let retired = "rather than in the android keystore";
    let upgraded = "token is in the android keystore";
    let mut problems = Vec::new();
    if !(folded.contains("seal") && folded.contains("0600 document") && folded.contains("androidkeystore")) {
        problems.push(
            "docs/REMOTE.md no longer says Android has sealed its token and the pinned fingerprint into one 0600 document under an AndroidKeyStore key, which the bridge does"
                .to_string(),
        );
    }
    if !folded.contains("key store refuses to make the key") {
        problems.push(
            "docs/REMOTE.md no longer says a key store that refuses to make the key leaves the token in a 0600 file, the fallback that keeps a pairing".to_string(),
        );
    }
    if folded.contains(retired) {
        problems.push(
            "docs/REMOTE.md still says Android keeps its token in a file rather than the Keystore, which the Keystore bridge makes untrue"
                .to_string(),
        );
    }
    if folded.contains(upgraded) {
        problems.push(
            "docs/REMOTE.md says the token is in the Android Keystore; it is sealed in a document under a key the Keystore makes"
                .to_string(),
        );
    }
    let recorded = documents.iter().any(|text| {
        let folded = fold_claims(text);
        folded.contains("seal") && folded.contains("0600 document") && folded.contains("androidkeystore")
    });
    if !recorded {
        problems.push(
            "docs/MOBILE_PLAN.md no longer records that Android seals its token into one 0600 document under an AndroidKeyStore key (SL-J11.8)"
                .to_string(),
        );
    }
    problems
}

/// The highest milestone in `docs/ROADMAP.md` with at least one ticked row.
fn shipped_through(roadmap: &str) -> Option<u32> {
    let mut shipped = None;
    let mut current: Option<u32> = None;
    for line in roadmap.lines() {
        if let Some(rest) = line.strip_prefix("## M")
            && let Some(number) = rest
                .split_whitespace()
                .next()
                .and_then(|word| word.trim_end_matches('—').parse::<u32>().ok())
        {
            current = Some(number);
            continue;
        }
        if line.starts_with("## ") {
            current = None;
            continue;
        }
        if line.trim_start().starts_with("- [x]")
            && let Some(number) = current
        {
            shipped = Some(shipped.map_or(number, |best: u32| best.max(number)));
        }
    }
    shipped
}

/// Check the GitHub intake: the issue forms GitHub will parse, and the pull-request checklist.
///
/// A malformed issue form fails from the reporter's side, where nobody here sees it, and the
/// checklist is the only place the gates are written down for a contributor. Both are checked in
/// `ci` for the reason the documents are: a promise nobody verifies has already drifted.
fn templates() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let problems = intake::check(&root);
    report("templates", problems)
}

/// Check the GitHub workflows and the autonomous-agent playbook (ROADMAP Phase 5 items 2 and 3).
///
/// Two promises live only in these files: that every gate the pull-request template names is run by
/// a workflow that can fail, and that the intake that reads a stranger's issue can label it and
/// reach nothing else. The playbook is checked for the rules it is the only copy of. All three are
/// facts, not phrasing, and every one of them is a promise nobody would notice going stale.
fn workflows() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let problems = workflow::check(&root);
    report("workflows", problems)
}

/// Check a filed report against the form it came through, for `agent-intake.yml`.
///
/// The body and labels arrive through the environment because that is how a workflow can pass a
/// stranger's text without interpolating it into a script line. The output is the comment the
/// intake posts: which required headings are absent or empty. Exit status is the answer; the
/// workflow labels the issue rather than failing a run a reporter cannot act on.
fn intake_check() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let labels = std::env::var("SORTLENS_ISSUE_LABELS").unwrap_or_default();
    let body = std::env::var("SORTLENS_ISSUE_BODY").unwrap_or_default();
    if crate::intake::form_for_labels(&labels).is_none() {
        println!("intake: neither a bug nor a feature report; nothing to check");
        return Ok(());
    }
    let problems = crate::intake::report_problems(&root, &labels, &body);
    if problems.is_empty() {
        println!("intake: the report carries every field its form asks for");
        return Ok(());
    }
    println!("Thanks for the report. Its form asks for the fields below, and these are missing or empty:");
    for problem in &problems {
        println!("- {problem}");
    }
    Err(format!("intake: {} field(s) missing or incomplete", problems.len()))
}

fn assets() -> Result<(), String> {
    let dir = Path::new("assets");
    if !dir.exists() {
        return Ok(());
    }
    let attribution = fs::read_to_string("docs/ATTRIBUTION.md").unwrap_or_default();
    let mut problems = Vec::new();
    let entries = fs::read_dir(dir).map_err(|error| format!("assets: {error}"))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("assets: {error}"))?;
        if !entry.path().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if !attribution.contains(&name) && !attribution.contains("project-owned") {
            problems.push(format!("assets/{name} has no provenance entry in docs/ATTRIBUTION.md"));
        }
    }
    report("assets", problems)
}

/// Check the committed packaging icons against the drawing, or rewrite them with `--update`.
///
/// The Windows `.ico` and the macOS `.icns` are generated bytes — renders of the one drawing in
/// `crates/icon`, packed per format — so they are checked the way the SVG is: the `sortlens-icon`
/// tests compare them byte for byte and run in `cargo test --workspace`, meaning `cargo xtask ci`
/// already refuses a stale file. This task is the discoverable front door: without `--update` it
/// reports and fails on a mismatch, with `--update` it rewrites both files, and the diff is left to
/// `git diff` and a human eye, the way `snapshot --update` works.
fn icons() -> Result<(), String> {
    let update = std::env::args().any(|arg| arg == "--update");
    let mut problems = Vec::new();
    for (path, bytes) in [
        ("assets/icon.ico", sortlens_icon::ico()),
        ("assets/icon.icns", sortlens_icon::icns()),
    ] {
        match fs::read(path) {
            Ok(on_disk) if on_disk == bytes => println!("xtask icons: {path} matches the drawing ({} bytes)", bytes.len()),
            Ok(_) if update => {
                fs::write(path, &bytes).map_err(|error| format!("{}: {error}", path))?;
                println!(
                    "xtask icons: rewrote {path} ({} bytes) — read `git diff` and open the file",
                    bytes.len()
                );
            }
            Ok(_) => problems.push(format!(
                "{path} does not match the drawing in crates/icon; run: cargo xtask icons --update"
            )),
            Err(_) if update => {
                fs::write(path, &bytes).map_err(|error| format!("{}: {error}", path))?;
                println!("xtask icons: wrote {path} ({} bytes)", bytes.len());
            }
            Err(_) => problems.push(format!("{path} is missing; run: cargo xtask icons --update")),
        }
    }
    if update {
        println!("xtask icons: the committed copies live in git; a wrong file should be reverted, not re-edited");
        return Ok(());
    }
    report("icons", problems)
}

/// One version for the whole workspace, declared once.
///
/// A release is the moment a hand-written version string goes stale, and a crate that carries its own
/// number is a crate that will disagree with the app's About window a year later. This checks that every
/// member inherits the workspace version and that the constant the app prints comes from the same place —
/// a check that cannot fail would be worse than none, so it names the crate that broke the rule.
fn version() -> Result<(), String> {
    let mut problems = Vec::new();
    let workspace = fs::read_to_string("Cargo.toml").map_err(|error| format!("Cargo.toml: {error}"))?;
    let declared = workspace
        .lines()
        .find_map(|line| line.strip_prefix("version = "))
        .map(|value| value.trim().trim_matches('"').to_string());
    let Some(declared) = declared else {
        return Err("the workspace Cargo.toml declares no version".into());
    };

    let mut manifests: Vec<(String, String)> = Vec::new();
    manifests.push(("Cargo.toml".to_string(), workspace.clone()));
    for folder in ["crates", "apps", "xtask"] {
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let manifest = entry.path().join("Cargo.toml");
            if manifest.is_file()
                && let Ok(text) = fs::read_to_string(&manifest)
            {
                manifests.push((manifest.display().to_string(), text));
            }
        }
    }
    for (path, text) in &manifests {
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with("version = ") && !line.contains("workspace = true") && path != "Cargo.toml" {
                problems.push(format!("{path} declares its own version: {line}"));
            }
        }
        if !text.contains("version.workspace = true") && path != "Cargo.toml" {
            problems.push(format!("{path} does not inherit the workspace version"));
        }
    }

    let core = fs::read_to_string("crates/core/src/lib.rs").map_err(|error| format!("core: {error}"))?;
    if !core.contains("env!(\"CARGO_PKG_VERSION\")") {
        problems.push("sortlens-core::VERSION does not come from CARGO_PKG_VERSION".into());
    }

    println!("xtask version: {declared}");
    report("version", problems)
}

fn report(name: &str, problems: Vec<String>) -> Result<(), String> {
    if problems.is_empty() {
        println!("xtask {name}: ok");
        return Ok(());
    }
    for problem in &problems {
        eprintln!("  {problem}");
    }
    Err(format!("{name}: {} problem(s)", problems.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SL-J11.9's sweep: a restored phone-only claim, or a rewrite that drops the two-source
    /// fact, is a red gate rather than a harmless rewording.
    #[test]
    fn the_sweep_reports_a_restored_phone_only_library_claim() {
        let problems = retired_library_claims(
            "- `apps/sortlens-mobile/src/lib.rs` the phone does not yet expose a remote-server library browser; the whole shell reads either library",
            "- Phones: an APK; no network at runtime.",
        );
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].contains("docs/MOBILE_PLAN.md"), "{problems:?}");
        assert!(problems[1].contains("docs/ARCHITECTURE.md"), "{problems:?}");

        assert!(
            retired_library_claims(
                "- `apps/sortlens-mobile/src/lib.rs` the whole shell reads either library",
                "- Phones: the paired computer's mirror.",
            )
            .is_empty(),
            "the shipped wording passes"
        );
        // A note that discusses the sweep is not the evidence line: only the bullet counts.
        assert!(
            retired_library_claims(
                "- `apps/sortlens-mobile/src/lib.rs` nothing about sources\n\nA note that says reads either library.",
                "- Phones.",
            )
            .len()
                == 1,
            "a progress note does not stand in for the evidence line"
        );
        let missing = retired_library_claims("- `apps/sortlens-mobile/src/lib.rs` nothing about sources", "- Phones.");
        assert_eq!(missing.len(), 1, "{missing:?}");
        assert!(missing[0].contains("reads either library"), "{missing:?}");
    }

    /// SL-J11's closing sweep: a row `docs/ROADMAP.md` has ticked may stay in the README as a
    /// dated "Closed" note, but it may not still be listed as open; a row the roadmap leaves open
    /// must be listed. The source row's tick is the fact this moves.
    #[test]
    fn the_sweep_reports_a_readme_that_keeps_a_closed_source_row_open() {
        let roadmap = "- [ ] 3b. **`apps/sortlens-mobile` (SL-J10)** — the native app.\n- [x] 3c. **Library sources (SL-J11)** — the phone's library source.\n";
        let stale = "### What is still open\n\n- **Phone app (SL-J10).** Still open: a run on a device.\n- **Library source (SL-J11).** The phone's shell runs on either library.\n";
        let problems = readme_open_list_names_open_rows(stale, roadmap);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("SL-J11"), "{problems:?}");

        let closed = "### What is still open\n\n- **Phone app (SL-J10).** Still open: a run on a device.\n- **Library source (SL-J11).** Closed 2026-12-07 on every buildable rung; the Keystore walk needs a phone.\n";
        assert!(
            readme_open_list_names_open_rows(closed, roadmap).is_empty(),
            "the closed wording passes: {:?}",
            readme_open_list_names_open_rows(closed, roadmap)
        );

        // A row the roadmap leaves open may not disappear from the list.
        let missing = "### What is still open\n\n- **Library source (SL-J11).** Closed 2026-12-07.\n";
        let problems = readme_open_list_names_open_rows(missing, roadmap);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("SL-J10"), "{problems:?}");
    }

    /// The status paragraph's count is the same fact from the other side: two rows while both are
    /// open, one after the source row closes. A stale count sends a reader to a list that no longer
    /// describes it.
    #[test]
    fn the_sweep_reports_a_status_paragraph_that_counts_a_closed_row_as_open() {
        let roadmap = "- [ ] 3b. **`apps/sortlens-mobile` (SL-J10)**.\n- [x] 3c. **Library sources (SL-J11)**.\n";
        let two = "> Two buildable rows stay open in `docs/ROADMAP.md`: **SL-J10** and **SL-J11**.";
        let problems = readme_status_counts_open_rows(two, roadmap);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("One buildable row"), "{problems:?}");

        let one = "> One buildable row stays open in `docs/ROADMAP.md`: **SL-J10**.";
        assert!(readme_status_counts_open_rows(one, roadmap).is_empty());
    }

    /// SL-J11.9's open list may not deny a rung that shipped: the merged timeline has a door and
    /// Android opens the pairing link, so the list that said otherwise is a false limit and hides the
    /// one that is real.
    #[test]
    fn the_sweep_reports_an_open_list_that_retires_a_built_rung() {
        let stale = "### What is still open\n\n- **Library source (SL-J11).** The merged timeline stays behind the owner's explicit opt-in, since nothing opens it yet; and Android's intent filter and Keystore bridge, which need an Android host project.\n";
        let problems = retired_sources_limits(stale);
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].contains("merged timeline"), "{problems:?}");
        assert!(problems[1].contains("intent filter"), "{problems:?}");

        // The wording this tree ships: the source row is a dated closed note, and none of the
        // retired sentences is back. The wrapping and the quotes are the reader's, not the gate's.
        let kept = "### What is still open\n\n- **Library source (SL-J11).** Closed 2026-12-07: Android seals the\n  token under an AndroidKeyStore key; the walk needs a phone.\n";
        assert!(
            retired_sources_limits(kept).is_empty(),
            "the shipped wording passes: {:?}",
            retired_sources_limits(kept)
        );

        // The pre-bridge limit is history, not a current claim.
        let retired =
            "### What is still open\n\n- **Library source (SL-J11).** Android's Keystore bridge, which waits on a host project.\n";
        let problems = retired_sources_limits(retired);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("host project"), "{problems:?}");

        // A note above the list is history, not the open list.
        let above = "The timeline had no door: nothing opens it yet.\n\n### What is still open\n\n- **Library source (SL-J11).** Closed 2026-12-07.\n";
        assert!(retired_sources_limits(above).is_empty(), "the prose above the list is not the list");
    }

    /// SL-J11.8's closure: the guide names the copy the AndroidKeyStore seals, and the plaintext
    /// file only as the fallback. The retired sentence — a file *rather than* the Keystore — was the
    /// honest note before the bridge landed; a gate that still required it would send a reader to a
    /// limit this build no longer has. The token is sealed *under* a Keystore key, not stored in the
    /// Keystore, so that stronger claim stays refused.
    #[test]
    fn the_android_token_store_note_names_the_sealed_copy_and_its_fallback() {
        let guide = "Android keeps its token and the pinned fingerprint sealed together into one `0600` document beside its catalogue (`secrets.sealed`), under an AES-256-GCM key the AndroidKeyStore makes. Where a phone's key store refuses to make the key it keeps its token in a `0600` file beside its catalogue instead of losing the pairing.";
        let plan = "a plan note that records Android seals the token into one `0600` document under an AndroidKeyStore key.";
        let documents = [plan.to_owned()];
        assert!(
            android_token_store(guide, &documents).is_empty(),
            "the shipped wording passes: {:?}",
            android_token_store(guide, &documents)
        );

        let retired = "Android keeps its token in a 0600 file beside its catalogue, rather than in the Android Keystore.";
        let problems = android_token_store(retired, &documents);
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert!(problems.iter().any(|problem| problem.contains("sealed")), "{problems:?}");
        assert!(problems.iter().any(|problem| problem.contains("untrue")), "{problems:?}");

        let no_fallback =
            "Android seals its token and the pinned fingerprint together into one `0600` document under an AndroidKeyStore key.";
        let problems = android_token_store(no_fallback, &documents);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("fallback"), "{problems:?}");

        let missing = android_token_store(guide, &[]);
        assert_eq!(missing.len(), 1, "{missing:?}");
        assert!(missing[0].contains("docs/MOBILE_PLAN.md"), "{missing:?}");

        let in_document = android_token_store("Android keeps the token in the Android Keystore.", &documents);
        assert!(in_document.iter().any(|problem| problem.contains("sealed")), "{in_document:?}");
    }

    #[test]
    fn the_android_check_names_the_ndk_s_clang_for_the_api_the_phone_ships() {
        let env = android_cc_env_in(Path::new("/ndk/bin"), "aarch64-linux-android", 26, false);
        assert_eq!(env[0].0, "CC_aarch64_linux_android");
        assert!(
            env[0]
                .1
                .replace(std::path::MAIN_SEPARATOR, "/")
                .ends_with("/ndk/bin/aarch64-linux-android26-clang")
        );
        assert_eq!(env[1].0, "AR_aarch64_linux_android");
        assert!(env[1].1.replace(std::path::MAIN_SEPARATOR, "/").ends_with("/ndk/bin/llvm-ar"));
        let win = android_cc_env_in(Path::new("/ndk/bin"), "aarch64-linux-android", 26, true);
        assert!(win[0].1.ends_with("aarch64-linux-android26-clang.cmd"));
    }

    /// The set name the harness turns into a folder is the folder a frame is adopted into.
    ///
    /// The cases are `crates/ui/tests/screenshots.rs`'s own, because this copy must land a frame where
    /// that run reads it: a capital letter, a space, a dot or `../..` must not become a second folder.
    #[test]
    fn a_set_name_is_a_directory_like_the_harness_spells_it() {
        assert_eq!(set_dir("lavapipe"), "lavapipe");
        assert_eq!(set_dir("  LavaPipe  "), "lavapipe");
        assert_eq!(set_dir("Mesa LLVM 15.0"), "mesa-llvm-15-0");
        assert_eq!(set_dir("   "), "", "a blank name is no set");
        assert_eq!(set_dir("../.."), "", "a set cannot climb out of the baselines");
        assert_eq!(set_dir("  //  "), "", "a name with no letter or digit is no set");
    }

    /// A frame keeps its scene's name and loses `.new`; a diff image or a note is not a frame.
    #[test]
    fn an_adopted_frame_lands_where_the_comparing_run_looks() {
        let root = Path::new("crates/ui/tests/snapshots");
        assert_eq!(
            adopted_baseline(root, "lavapipe", Path::new(".ci-shots/lavapipe/settings-sync-charcoal.new.png")),
            Some(root.join("lavapipe").join("settings-sync-charcoal.png"))
        );
        assert_eq!(
            adopted_baseline(root, "lavapipe", Path::new("settings-sync-charcoal.new.png")),
            Some(root.join("lavapipe").join("settings-sync-charcoal.png")),
            "a frame with no folder still lands in the set this run names"
        );
        assert_eq!(
            adopted_baseline(root, "lavapipe", Path::new(".ci-shots/lavapipe/x.diff.png")),
            None,
            "a diff image is a report, not a baseline"
        );
        assert_eq!(
            adopted_baseline(root, "lavapipe", Path::new(".ci-shots/lavapipe/x.png")),
            None,
            "a committed baseline is not a hand-over"
        );
        assert_eq!(
            adopted_baseline(root, "lavapipe", Path::new(".ci-shots/._x.new.png")),
            None,
            "an archiver's metadata file is not a paint"
        );
    }

    /// One download is adopted once: only the frames land, and they land as the set's files.
    #[test]
    fn adopting_a_downloaded_folder_writes_the_sets_baselines() {
        let workspace = std::env::temp_dir().join(format!("sortlens-adopt-{}", std::process::id()));
        let root = workspace.join("snapshots");
        let download = workspace.join("download").join("lavapipe");
        fs::create_dir_all(&download).expect("the download folder");
        fs::write(download.join("settings-short-charcoal.new.png"), b"painted charcoal").expect("the frame");
        fs::write(download.join("settings-short-charcoal.diff.png"), b"a diff report").expect("the diff");
        fs::write(workspace.join("download").join("notes.txt"), b"not a frame").expect("the note");

        let adopted = adopt_frames(&root, &workspace.join("download"), "lavapipe").expect("the folder adopts");
        assert_eq!(adopted, 1, "one frame, not the diff image and not the note");
        assert_eq!(
            fs::read(root.join("lavapipe").join("settings-short-charcoal.png")).expect("the baseline"),
            b"painted charcoal",
            "the adopted file is the run's own paint, byte for byte"
        );
        assert!(!root.join("lavapipe").join("settings-short-charcoal.diff.png").exists());

        fs::remove_dir_all(&workspace).ok();
    }

    /// A folder that is not there names itself instead of adopting nothing quietly.
    #[test]
    fn a_missing_download_folder_names_the_folder_it_was_given() {
        let missing = std::env::temp_dir().join("sortlens-adopt-not-really-here");
        let err = frames_under(&missing).expect_err("a missing folder is an error");
        assert!(err.contains("sortlens-adopt-not-really-here"), "{err}");
    }
    /// SL-J11.9's probe: the halves this machine cannot run are named, not implied, so a walk
    /// recorded from it says what was actually possible instead of what the repository wishes.
    #[test]
    fn the_probe_names_the_halves_this_machine_cannot_run() {
        let probe = probe_fixture();
        let report = probe.report();
        assert!(report.contains("toolchain 1.98.0 pinned"), "{report}");
        assert!(
            report.contains("targets 2 of 2 installed: aarch64-apple-ios, aarch64-linux-android"),
            "{report}"
        );
        assert!(report.contains("android no NDK"), "{report}");
        assert!(report.contains("mobile android cannot run here"), "{report}");
        assert!(report.contains("Xcode at /Applications/Xcode.app"), "{report}");
        assert!(report.contains("booted simulators: 1"), "{report}");
        assert!(report.contains("mobile ios can run here"), "{report}");
        assert!(report.contains("the iOS half can run here; the Android half cannot"), "{report}");
        assert!(probe.problems().is_empty(), "{:?}", probe.problems());
    }

    /// A personal home path never leaves the probe: the NDK and the sysroot live under it.
    #[test]
    fn the_probe_writes_a_home_directory_as_a_tilde() {
        let home = PathBuf::from("/home/example");
        let mut probe = probe_fixture();
        probe.home = Some(home.clone());
        probe.ndk = Some(home.join("Library").join("Android").join("sdk").join("ndk").join("26.1"));
        let report = probe.report();
        assert!(report.contains("~/Library/Android/sdk/ndk/26.1"), "{report}");
        assert!(!report.contains("/home/example"), "{report}");
    }

    /// The phone environment is reported, never failed: no NDK and no Xcode is this Mac's truth.
    #[test]
    fn the_probe_fails_on_the_pinned_toolchain_not_the_phones_environment() {
        let mut probe = probe_fixture();
        probe.ndk = None;
        probe.xcode = None;
        assert!(probe.problems().is_empty(), "a machine with no NDK and no Xcode is still valid");

        probe.rustc = Some("rustc 1.97.0 (abc 2026-07-01)".into());
        probe.targets.retain(|target| target != "aarch64-linux-android");
        probe.components.retain(|component| component != "clippy");
        let problems = probe.problems();
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert!(problems.iter().any(|problem| problem.contains("1.98.0")), "{problems:?}");
        assert!(
            problems.iter().any(|problem| problem.contains("aarch64-linux-android")),
            "{problems:?}"
        );
        assert!(problems.iter().any(|problem| problem.contains("clippy")), "{problems:?}");
    }

    /// The pin is read from the file the build reads, including a list wrapped over two lines.
    #[test]
    fn the_pin_comes_from_the_toolchain_file_the_build_uses() {
        let pin = Pin::parse(
            "[toolchain]\nchannel = \"1.98.0\"\ncomponents = [\"rustfmt\", \"clippy\"]\n\
             targets = [\"aarch64-linux-android\",\n    \"aarch64-apple-ios\"]\nprofile = \"minimal\"\n",
        );
        assert_eq!(pin.channel, "1.98.0");
        assert_eq!(pin.components, ["rustfmt", "clippy"]);
        assert_eq!(pin.targets, ["aarch64-linux-android", "aarch64-apple-ios"]);
    }

    /// The NDK the probe names is the one `mobile` would build with: the newest under the SDK.
    #[test]
    fn the_newest_ndk_under_an_sdk_is_the_one_the_phone_builds_with() {
        let workspace = std::env::temp_dir().join(format!("sortlens-ndk-{}", std::process::id()));
        let ndk = workspace.join("ndk");
        fs::create_dir_all(ndk.join("25.2")).expect("an older NDK");
        fs::create_dir_all(ndk.join("26.1")).expect("a newer NDK");
        assert_eq!(newest_ndk(&ndk), Some(ndk.join("26.1")));
        assert_eq!(newest_ndk(&workspace.join("none")), None, "an SDK with no NDK names nothing");
        fs::remove_dir_all(&workspace).ok();
    }

    /// A machine that can run both halves: each test moves the one fact it is about.
    fn probe_fixture() -> Probe {
        Probe {
            pin: Pin {
                channel: "1.98.0".into(),
                components: vec!["rustfmt".into(), "clippy".into()],
                targets: vec!["aarch64-apple-ios".into(), "aarch64-linux-android".into()],
            },
            rustc: Some("rustc 1.98.0 (88d9e12ae 2026-08-18)".into()),
            targets: vec!["aarch64-apple-ios".into(), "aarch64-linux-android".into()],
            components: vec!["rustfmt".into(), "clippy".into()],
            ndk: None,
            xcode: Some(PathBuf::from("/Applications/Xcode.app")),
            booted: 1,
            home: None,
        }
    }
}
