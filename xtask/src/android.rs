//! The Android bundle metadata (SL-J10, M1; SL-J11.8): the manifest an APK is built from, and the
//! Java that reads a pairing link out of an intent.
//!
//! `cargo-apk` writes the manifest itself from Cargo.toml's metadata, and so does every equivalent;
//! neither can register a URL scheme. The pairing link needs one. So the bundle's manifest is
//! generated here from Rust data, the way `ios` generates its Info.plist, and `cargo test -p
//! xtask` can read it on a machine with no NDK.
//!
//! `android-activity`'s native backend hands the app a JNI handle and a looper, not a Java object:
//! nothing in it can read an intent. So the link arrives through a second, ordinary activity
//! (`LINK_ACTIVITY`) declared with the scheme's `VIEW` filter — the standard deep-link shape. It
//! draws nothing, hands the intent's data to the one C door the iOS scene delegate also calls
//! (`sortlens_mobile_open_url`), and finishes at once. Because it is a plain Java activity in the
//! same app, a link opened while Sortlens runs reaches the running process's statics: the page
//! that owns the form takes it on its next frame, exactly as on iOS.
//!
//! Two details the manifest has to get right, both asserted by the tests below. The trampoline
//! carries the filter but **not** `MAIN`/`LAUNCHER`, so it is a link target and never an icon on
//! the home screen (the native task root is). And it is skipped in the recent-tasks list and has
//! no history, so it can never be the app a person returns to: the shell underneath is.
use std::fs;
use std::path::{Path, PathBuf};

use crate::ios::URL_SCHEME;

/// The application id Gradle installs under; Cargo.toml's `package.metadata.android.package`.
pub const PACKAGE: &str = "app.sortlens.mobile";

/// The task root: the native activity eframe's `android-native-activity` feature creates its
/// window in. android-activity names it, and the manifest is the one place an APK can.
pub const TASK_ACTIVITY: &str = "android.app.NativeActivity";

/// The trampoline `java()` below declares. It draws nothing and finishes at once, so it is never
/// the task root and never stays in the back stack, but it is exported: a link arrives here.
pub const LINK_ACTIVITY: &str = "app.sortlens.mobile.SortlensActivity";

/// The theme the native task root wears: no action bar over the egui surface.
pub const APP_THEME: &str = "@android:style/Theme.Material.NoActionBar";

/// Permissions the app asks for. Android splits the media read: the 13 grant for images, and the
/// older external-storage one up to 32 where that grant still exists; the paired desktop needs
/// the network, and the Wi-Fi-only send reads the network state.
pub const PERMISSIONS: &[(&str, Option<u32>)] = &[
    ("android.permission.READ_MEDIA_IMAGES", None),
    ("android.permission.READ_EXTERNAL_STORAGE", Some(32)),
    ("android.permission.INTERNET", None),
    ("android.permission.ACCESS_NETWORK_STATE", None),
];

/// The manifest the APK is built from.
pub fn manifest() -> String {
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    xml.push_str(&format!(
        "<manifest xmlns:android=\"http://schemas.android.com/apk/res/android\" package=\"{PACKAGE}\">\n"
    ));
    for (permission, max_sdk) in PERMISSIONS {
        match max_sdk {
            Some(max) => xml.push_str(&format!(
                "    <uses-permission android:name=\"{permission}\" android:maxSdkVersion=\"{max}\" />\n"
            )),
            None => xml.push_str(&format!("    <uses-permission android:name=\"{permission}\" />\n")),
        }
    }
    xml.push_str("    <application android:label=\"Sortlens\" android:allowBackup=\"false\">\n");
    // The task root the launcher shows.
    xml.push_str(&format!(
        "        <activity\n            android:name=\"{TASK_ACTIVITY}\"\n            android:theme=\"{APP_THEME}\"\n            android:exported=\"true\"\n            android:configChanges=\"orientation|keyboardHidden|screenSize\">\n            <intent-filter>\n                <action android:name=\"android.intent.action.MAIN\" />\n                <category android:name=\"android.intent.category.LAUNCHER\" />\n            </intent-filter>\n        </activity>\n"
    ));
    // The pairing link's trampoline: a VIEW target, never a launcher entry.
    xml.push_str(&format!(
        "        <activity\n            android:name=\"{LINK_ACTIVITY}\"\n            android:exported=\"true\"\n            android:launchMode=\"standard\"\n            android:noHistory=\"true\"\n            android:excludeFromRecents=\"true\">\n            <intent-filter>\n                <action android:name=\"android.intent.action.VIEW\" />\n                <category android:name=\"android.intent.category.DEFAULT\" />\n                <category android:name=\"android.intent.category.BROWSABLE\" />\n                <data android:scheme=\"{URL_SCHEME}\" />\n            </intent-filter>\n        </activity>\n"
    ));
    xml.push_str("    </application>\n</manifest>\n");
    xml
}
/// The Java the manifest's trampoline needs. Generated rather than shipped, like the manifest, and
/// reaching Rust through the one C door in `crates/sortlens-mobile/src/entry.rs`
/// (`sortlens_mobile_open_url`), the same door iOS's scene delegate calls.
///
/// The answer is dropped on purpose. Android starts this activity for any `sortlens:` URL a person
/// taps, a mistyped or stale one included, and the door has already decided what to do with it: the
/// refusal becomes a sentence on the shell's next frame. Letting it raise would be the app
/// quitting on a stranger's string.
pub fn java() -> String {
    format!(
        r#"package {PACKAGE};

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;

/// Takes the intent that opened the link, hands its URL to Rust and finishes at once.
public class {SIMPLE} extends Activity {{
    /// entry.rs's door: 1 when the link is one this app reads, 0 otherwise.
    private static native int sortlensMobileOpenUrl(String url);

    @Override
    protected void onCreate(Bundle state) {{
        super.onCreate(state);
        Intent intent = getIntent();
        if (intent != null && intent.getData() != null) {{
            sortlensMobileOpenUrl(intent.getData().toString());
        }}
        finish();
    }}
}}
"#,
        SIMPLE = LINK_ACTIVITY.rsplit('.').next().unwrap_or(LINK_ACTIVITY),
    )
}

/// Where the generated bundle lives: `target/android-bundle/<package>`, never inside a Cargo
/// metadata field, because that would be a committed copy that can disagree with `manifest()`.
pub fn bundle_dir(target: &Path) -> PathBuf {
    target.join("android-bundle").join(PACKAGE)
}

/// Write the manifest and the Java source into `dir`.
pub fn write_bundle(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let manifest_path = dir.join("AndroidManifest.xml");
    fs::write(&manifest_path, manifest()).map_err(|error| format!("{}: {error}", manifest_path.display()))?;
    let java_path = dir.join("SortlensActivity.java");
    fs::write(&java_path, java()).map_err(|error| format!("{}: {error}", java_path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The link reaches this app or no app: the filter names exactly the scheme
    /// `sortlens_remote::link` reads, as a browsable VIEW.
    #[test]
    fn the_manifest_filters_the_pairing_link_scheme() {
        let xml = manifest();
        assert!(xml.contains(&format!("<data android:scheme=\"{URL_SCHEME}\" />")), "{xml}");
        assert!(xml.contains("<action android:name=\"android.intent.action.VIEW\" />"), "{xml}");
        assert!(
            xml.contains("<category android:name=\"android.intent.category.BROWSABLE\" />"),
            "{xml}"
        );
        assert_eq!(URL_SCHEME, "sortlens", "the scheme sortlens-remote::link reads");
    }

    /// The launcher still starts the native task, and the trampoline is a link target only.
    #[test]
    fn the_launcher_starts_the_native_task_and_the_trampoline_is_no_launcher_entry() {
        let xml = manifest();
        let task = xml.split(TASK_ACTIVITY).nth(1).unwrap_or_default();
        assert!(
            task.contains("<category android:name=\"android.intent.category.LAUNCHER\" />"),
            "the native task is the app the launcher shows: {xml}"
        );
        let trampoline = xml.split(LINK_ACTIVITY).nth(1).unwrap_or_default();
        assert!(!trampoline.contains("LAUNCHER"), "the trampoline is not an icon: {xml}");
        assert!(!trampoline.contains("android.intent.action.MAIN"), "it is a link target: {xml}");
        assert!(
            trampoline.contains("android:noHistory=\"true\""),
            "a link does not stay back: {xml}"
        );
        assert!(
            trampoline.contains("android:excludeFromRecents=\"true\""),
            "nor in the recent list: {xml}"
        );
    }

    /// The class the manifest names is the class the generated Java declares, and that Java calls
    /// the one C door with the intent's data.
    #[test]
    fn the_java_the_manifest_names_calls_the_rust_door() {
        let source = java();
        assert!(source.contains(&format!("package {PACKAGE};")), "{source}");
        let simple = LINK_ACTIVITY.rsplit('.').next().unwrap_or_default();
        assert!(source.contains(&format!("public class {simple} extends Activity")), "{source}");
        assert!(source.contains("static native int sortlensMobileOpenUrl"), "{source}");
        assert!(source.contains("sortlensMobileOpenUrl(intent.getData().toString())"), "{source}");
        assert!(source.contains("finish();"), "the trampoline never stays: {source}");
    }

    /// The permissions the photo library and the paired desktop need are declared once each, and
    /// the store-only read is capped where Android stopped granting it.
    #[test]
    fn the_manifest_declares_every_permission_once() {
        let xml = manifest();
        for (permission, _) in PERMISSIONS {
            assert_eq!(xml.matches(permission).count(), 1, "{permission}");
        }
        assert!(xml.contains("android:maxSdkVersion=\"32\""), "{xml}");
        assert!(xml.contains("android.permission.INTERNET"), "{xml}");
    }
}
