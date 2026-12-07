//! The bearer token a pairing leaves: kept in the phone's secure store, never in `config.toml`.
//!
//! The reference app keeps its session token in `expo-secure-store` (`ios-app/src/auth/
//! AuthContext.tsx`: `TOKEN_KEY = 'sortlens_auth_token'`, written on login and deleted on logout
//! and on a 401), which is the iOS Keychain and, on Android, its Keystore-backed store. This
//! phone build used to write the same secret into the settings document, where any reader of the
//! app's container could take it. The token now lives behind [`Vault`]: the Keychain on iOS, an
//! AndroidKeyStore-sealed document on Android ([`crate::sealed`]), and a 0600 file beside the
//! catalogue only where a seal is refused or on a host with no key store at all.
//!
//! The address and the device name are not secrets; they stay in `config.toml`. The token is read
//! by the link that sends, and [`adopt`] moves a token an older build left in the file and clears
//! it, so the upgrade does not strand a pairing.

#![allow(unsafe_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use craft_settings::{SettingsStore, document, recovery};

use crate::prefs::PhonePrefs;

/// The key the handoff's `AuthContext` uses, kept so the same name means the same secret.
pub const TOKEN_KEY: &str = "sortlens_auth_token";

/// The vault key the desktop's pinned certificate fingerprint lives under (M8). It sits beside
/// the token because a token is only the right server's token when the certificate is pinned:
/// without one, whatever answers at the address can ask for the bearer token.
pub const PIN_KEY: &str = "sortlens_tls_fingerprint";

/// The fallback file, beside the catalogue and outside it.
#[cfg_attr(target_os = "ios", allow(dead_code))]
const VAULT_FILE: &str = "secrets.json";

/// A small keyed secret store.
pub trait Vault {
    /// The secret under `key`, if this vault holds one.
    fn get(&self, key: &str) -> Option<String>;
    /// Store `value`; false when the platform store refused it.
    fn set(&self, key: &str, value: &str) -> bool;
    /// Remove `key`; a missing key is not an error.
    fn delete(&self, key: &str);
}

/// Open the platform's vault under the app's private directory.
#[must_use]
pub fn open(_data_dir: &Path) -> Box<dyn Vault> {
    #[cfg(target_os = "ios")]
    {
        Box::new(Keychain)
    }
    #[cfg(target_os = "android")]
    {
        // The token and the pinned fingerprint are one sealed document under a hardware-backed
        // key; the old 0600 file is still read and drained for a pairing the previous build made.
        Box::new(crate::sealed::SealedVault::new(
            _data_dir.join(crate::sealed::SEALED_FILE),
            crate::sealed::KeystoreSealer,
            FileVault::new(_data_dir.join(VAULT_FILE)),
        ))
    }
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    {
        Box::new(FileVault::new(_data_dir.join(VAULT_FILE)))
    }
}

/// Move a token an older build left in the settings document into the vault.
///
/// The file is only rewritten once the vault has accepted the secret, so a refused Keychain write
/// cannot lose the pairing. Returns whether a token moved.
pub fn adopt(store: &mut SettingsStore<PhonePrefs>, vault: &dyn Vault) -> bool {
    let legacy = store.get().desktop.token.clone();
    if legacy.is_empty() {
        return false;
    }
    if !vault.set(TOKEN_KEY, &legacy) {
        return false;
    }
    store.update(|prefs| prefs.desktop.token.clear());
    // The file is rewritten now, not at the next save: a crash before that save must not leave the
    // secret on disk after the vault already has it.
    flush_after_secret(store);
    true
}

/// Rewrite the settings after a secret moved out, then take the same secret out of the rollback
/// copy the rewrite just refreshed.
///
/// The store keeps the file it replaces as `config.toml.bak`, and adoption replaces exactly the
/// file an older build wrote the credential into. A rollback copy is a rollback path, not a second
/// secret store: it keeps the person's other choices, so an older build can still be rolled back
/// to, but never the bearer token or the pinned fingerprint.
fn flush_after_secret(store: &mut SettingsStore<PhonePrefs>) {
    store.flush().ok();
    scrub_rollback(store);
}

/// Remove the two credential fields from the settings store's rollback copy.
///
/// Only a non-empty one is rewritten over, so a launch that adopted nothing does not churn the
/// file; a missing or unparsable copy is left alone rather than guessed at.
fn scrub_rollback(store: &SettingsStore<PhonePrefs>) -> bool {
    let Some(path) = store.path() else {
        return false;
    };
    let backup = recovery::backup_path(path);
    let Ok(text) = std::fs::read_to_string(&backup) else {
        return false;
    };
    let Ok(mut doc) = document::parse(&text) else {
        return false;
    };
    let Some(desktop) = doc.get_mut("desktop").and_then(|item| item.as_table_mut()) else {
        return false;
    };
    let mut changed = false;
    for field in ["token", "tls"] {
        let holds = desktop
            .get(field)
            .and_then(|item| item.as_str())
            .is_some_and(|value| !value.is_empty());
        if holds && desktop.remove(field).is_some() {
            changed = true;
        }
    }
    if !changed {
        return false;
    }
    write_private(&backup, document::render(&doc).as_bytes())
}

/// Write `bytes` to `path` through an owner-only temporary in the same directory.
///
/// Both writers here (the vault's fallback file and the settings rollback copy) hold material that
/// must not be readable by anyone else, so the temporary is created `0600` on Unix and renamed
/// over the target, which leaves neither a half-written file nor a looser one.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return false;
    }
    let mut name = path.file_name().map(|name| name.to_os_string()).unwrap_or_default();
    name.push(".tmp");
    let tmp = path.with_file_name(name);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let Ok(mut file) = options.open(&tmp) else {
        return false;
    };
    use std::io::Write as _;
    if file.write_all(bytes).is_err() {
        return false;
    }
    drop(file);
    std::fs::rename(&tmp, path).is_ok()
}

/// Write the pairing's token and clear the legacy copy the settings file may still hold.
pub fn remember(data_dir: &Path, store: &mut SettingsStore<PhonePrefs>, token: &str) {
    let vault = open(data_dir);
    if token.is_empty() {
        vault.delete(TOKEN_KEY);
    } else {
        vault.set(TOKEN_KEY, token);
    }
    if !store.get().desktop.token.is_empty() {
        store.update(|prefs| prefs.desktop.token.clear());
        flush_after_secret(store);
    }
}

/// The token the next link opens with.
#[must_use]
pub fn token(data_dir: &Path) -> String {
    open(data_dir).get(TOKEN_KEY).unwrap_or_default()
}

/// The fingerprint the next link opens with, as the desktop printed it (sha256:<hex>), or an
/// empty string when this phone holds no pin.
#[must_use]
pub fn pin(data_dir: &Path) -> String {
    open(data_dir).get(PIN_KEY).unwrap_or_default()
}

/// Move a fingerprint an older build left in the settings document into the vault, beside the
/// token. Returns whether one moved; the file is only rewritten once the vault accepted it.
pub fn adopt_pin(store: &mut SettingsStore<PhonePrefs>, vault: &dyn Vault) -> bool {
    let legacy = store.get().desktop.tls.clone();
    if legacy.is_empty() {
        return false;
    }
    if !vault.set(PIN_KEY, &legacy) {
        return false;
    }
    store.update(|prefs| prefs.desktop.tls.clear());
    flush_after_secret(store);
    true
}

/// Store the fingerprint a pairing pinned, or clear it when the pairing is forgotten.
pub fn remember_pin(data_dir: &Path, fingerprint: Option<&str>) {
    let vault = open(data_dir);
    match fingerprint {
        Some(text) if !text.is_empty() => {
            vault.set(PIN_KEY, text);
        }
        _ => vault.delete(PIN_KEY),
    }
}

/// The host without a secure-store bridge: one JSON map in a file only the app may read.
#[derive(Debug, Clone)]
pub struct FileVault {
    path: PathBuf,
}

impl FileVault {
    /// A vault at `path`; the directory is made on the first write.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    fn read(&self) -> BTreeMap<String, String> {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn write(&self, values: &BTreeMap<String, String>) -> bool {
        let Ok(text) = serde_json::to_string_pretty(values) else {
            return false;
        };
        write_private(&self.path, text.as_bytes())
    }
}

impl Vault for FileVault {
    fn get(&self, key: &str) -> Option<String> {
        self.read().get(key).cloned()
    }

    fn set(&self, key: &str, value: &str) -> bool {
        let mut values = self.read();
        values.insert(key.to_owned(), value.to_owned());
        self.write(&values)
    }

    fn delete(&self, key: &str) {
        let mut values = self.read();
        if values.remove(key).is_some() {
            self.write(&values);
        }
    }
}

/// iOS: the token is a Keychain row, read and written through the host's bridge in `ios/main.m`.
#[cfg(target_os = "ios")]
struct Keychain;

#[cfg(target_os = "ios")]
impl Vault for Keychain {
    fn get(&self, key: &str) -> Option<String> {
        bridge::get(key)
    }

    fn set(&self, key: &str, value: &str) -> bool {
        bridge::set(key, value)
    }

    fn delete(&self, key: &str) {
        bridge::delete(key);
    }
}

#[cfg(target_os = "ios")]
mod bridge {
    use std::ffi::{CStr, CString, c_char};

    /// The Keychain call's buffer. A bearer token is 64 hex characters; the room is for any
    /// server that issues more.
    const CAP: usize = 4096;

    unsafe extern "C" {
        fn sortlens_mobile_secret_get(key: *const c_char, out: *mut c_char, cap: usize) -> isize;
        fn sortlens_mobile_secret_set(key: *const c_char, value: *const c_char) -> bool;
        fn sortlens_mobile_secret_delete(key: *const c_char);
    }

    pub fn get(key: &str) -> Option<String> {
        let account = CString::new(key).ok()?;
        let mut out = [0 as c_char; CAP];
        // SAFETY: the account is NUL-terminated and `out` is a live buffer of `CAP` bytes, which
        // the host only writes to when the row fits (it refuses a value of `CAP` bytes or more).
        let written = unsafe { sortlens_mobile_secret_get(account.as_ptr(), out.as_mut_ptr(), CAP) };
        if written <= 0 {
            return None;
        }
        // SAFETY: the host NUL-terminates the bytes it wrote, so the buffer is a valid C string.
        let value = unsafe { CStr::from_ptr(out.as_ptr()) };
        value.to_str().ok().map(ToOwned::to_owned)
    }

    pub fn set(key: &str, value: &str) -> bool {
        let (Ok(account), Ok(secret)) = (CString::new(key), CString::new(value)) else {
            return false;
        };
        // SAFETY: both arguments are NUL-terminated strings the host only reads.
        unsafe { sortlens_mobile_secret_set(account.as_ptr(), secret.as_ptr()) }
    }

    pub fn delete(key: &str) {
        let Ok(account) = CString::new(key) else {
            return;
        };
        // SAFETY: the account is a NUL-terminated string the host only reads.
        unsafe { sortlens_mobile_secret_delete(account.as_ptr()) };
    }
}

#[cfg(test)]
mod tests {
    use super::{FileVault, PIN_KEY, TOKEN_KEY, Vault, adopt, adopt_pin, pin, remember, remember_pin};
    use crate::prefs::{self, DesktopPrefs};
    use sortlens_testkit::Fixture;

    const TOKEN: &str = "6f1d2c3b4a5968778695a4b3c2d1e0f16f1d2c3b4a5968778695a4b3c2d1e0f1";

    /// A phone that paired under the old build has its token in `config.toml`. Opening must move
    /// it into the vault and leave the file without the secret, while the address stays readable.
    #[test]
    fn a_paired_token_moves_out_of_the_settings_file() {
        let fixture = Fixture::new("phone-secret-adopt");
        let (mut store, _) = prefs::open(fixture.root());
        store.update(|prefs: &mut crate::prefs::PhonePrefs| {
            prefs.desktop = DesktopPrefs {
                host: "192.168.1.10".into(),
                port: 52_114,
                token: TOKEN.into(),
                device: "phone".into(),
                tls: String::new(),
                wifi_only: false,
            };
        });
        store.flush().expect("the settings file is writable");

        let vault = FileVault::new(fixture.root().join("secrets.json"));
        assert!(adopt(&mut store, &vault), "the legacy token moved");
        assert_eq!(vault.get(TOKEN_KEY).as_deref(), Some(TOKEN));
        assert!(store.get().desktop.token.is_empty(), "the settings field is cleared");
        let text = std::fs::read_to_string(prefs::path(fixture.root())).expect("the file is readable");
        assert!(!text.contains(TOKEN), "the bearer token must not survive in config.toml: {text}");
        assert!(text.contains("192.168.1.10"), "the address is not a secret and stays");
        assert_eq!(store.get().desktop.host, "192.168.1.10");
    }

    /// A fingerprint an older build left in the settings document moves into the vault beside
    /// the token, and the file keeps no copy.
    #[test]
    fn a_pinned_fingerprint_moves_out_of_the_settings_file() {
        const PIN: &str = "sha256:00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
        let fixture = Fixture::new("phone-secret-pin-adopt");
        let (mut store, _) = prefs::open(fixture.root());
        store.update(|prefs: &mut crate::prefs::PhonePrefs| {
            prefs.desktop = DesktopPrefs {
                host: "192.168.1.10".into(),
                port: 52_114,
                token: TOKEN.into(),
                device: "phone".into(),
                tls: PIN.into(),
                wifi_only: false,
            };
        });
        store.flush().expect("the settings file is writable");
        let vault = FileVault::new(fixture.root().join("secrets.json"));
        assert!(adopt_pin(&mut store, &vault), "the legacy fingerprint moved");
        assert_eq!(vault.get(PIN_KEY).as_deref(), Some(PIN));
        assert!(store.get().desktop.tls.is_empty(), "the settings field is cleared");
        assert_eq!(pin(fixture.root()), PIN);
        let text = std::fs::read_to_string(prefs::path(fixture.root())).expect("the file is readable");
        assert!(!text.contains(PIN), "the fingerprint must not survive in config.toml: {text}");
    }

    /// The store keeps the file it is about to replace as `config.toml.bak`. Adoption replaces
    /// exactly the file an older build wrote the token into, so that rollback copy would otherwise
    /// hold the bearer token the upgrade exists to take out of plaintext. A token-only upgrade is
    /// the case where nothing overwrites that copy afterwards.
    #[test]
    fn a_token_only_upgrade_keeps_no_token_in_the_rollback_copy() {
        let fixture = Fixture::new("phone-secret-rollback-token");
        let (mut store, _) = prefs::open(fixture.root());
        store.update(|prefs: &mut crate::prefs::PhonePrefs| {
            prefs.desktop = DesktopPrefs {
                host: "192.168.1.10".into(),
                port: 52_114,
                token: TOKEN.into(),
                device: "phone".into(),
                tls: String::new(),
                wifi_only: false,
            };
        });
        store.flush().expect("the settings file is writable");
        let vault = FileVault::new(fixture.root().join("secrets.json"));
        assert!(adopt(&mut store, &vault), "the legacy token moved");
        let backup = craft_settings::recovery::backup_path(&prefs::path(fixture.root()));
        let text = std::fs::read_to_string(&backup).expect("the upgrade left a rollback copy");
        assert!(!text.contains(TOKEN), "the rollback copy must not hold the token: {text}");
    }

    /// The rollback copy is a rollback path, not a secret store: after both upgrades it keeps the
    /// person's choices but neither credential, so it can still restore the settings without
    /// handing a reader the pairing.
    #[test]
    fn the_upgrades_rollback_copy_keeps_the_settings_but_not_the_secrets() {
        const PIN: &str = "sha256:00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
        let fixture = Fixture::new("phone-secret-rollback-both");
        let (mut store, _) = prefs::open(fixture.root());
        store.update(|prefs: &mut crate::prefs::PhonePrefs| {
            prefs.appearance.theme = "paper".into();
            prefs.desktop = DesktopPrefs {
                host: "192.168.1.10".into(),
                port: 52_114,
                token: TOKEN.into(),
                device: "phone".into(),
                tls: PIN.into(),
                wifi_only: false,
            };
        });
        store.flush().expect("the settings file is writable");
        let vault = FileVault::new(fixture.root().join("secrets.json"));
        assert!(adopt(&mut store, &vault), "the legacy token moved");
        assert!(adopt_pin(&mut store, &vault), "the legacy fingerprint moved");
        let backup = craft_settings::recovery::backup_path(&prefs::path(fixture.root()));
        let text = std::fs::read_to_string(&backup).expect("the upgrade left a rollback copy");
        assert!(!text.contains(TOKEN), "the rollback copy must not hold the token: {text}");
        assert!(!text.contains(PIN), "nor the pinned fingerprint: {text}");
        assert!(text.contains("paper"), "but it still rolls the person's theme back: {text}");
    }

    /// Forgetting the desktop clears the fingerprint with the token: a pin left behind would
    /// vouch for a server this phone no longer pairs with.
    #[test]
    fn forgetting_a_pairing_clears_the_fingerprint() {
        const PIN: &str = "sha256:ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100";
        let fixture = Fixture::new("phone-secret-pin-forget");
        remember_pin(fixture.root(), Some(PIN));
        assert_eq!(pin(fixture.root()), PIN);
        remember_pin(fixture.root(), None);
        assert!(pin(fixture.root()).is_empty());
    }

    /// A file without a legacy token adopts nothing, so an unpaired phone writes no vault.
    #[test]
    fn an_unpaired_phone_adopts_nothing() {
        let fixture = Fixture::new("phone-secret-unpaired");
        let (mut store, _) = prefs::open(fixture.root());
        let vault = FileVault::new(fixture.root().join("secrets.json"));
        assert!(!adopt(&mut store, &vault));
        assert!(!fixture.root().join("secrets.json").exists());
    }

    /// The token outlives the process (the link reopens paired) and Forget removes it from the vault
    /// as well as the file, so a re-pair does not inherit the old secret.
    #[test]
    fn the_vault_survives_a_restart_and_forgetting_removes_the_token() {
        let fixture = Fixture::new("phone-secret-restart");
        let (mut store, _) = prefs::open(fixture.root());
        store.flush().expect("the settings file is writable");
        remember(fixture.root(), &mut store, TOKEN);
        assert_eq!(super::token(fixture.root()), TOKEN);
        let text = std::fs::read_to_string(prefs::path(fixture.root())).expect("the file is readable");
        assert!(!text.contains(TOKEN));

        remember(fixture.root(), &mut store, "");
        assert!(super::token(fixture.root()).is_empty());
    }

    /// The fallback file is the app's own: mode 0600 on a Unix host, so another account cannot read
    /// the token even where there is no Keychain.
    #[cfg(unix)]
    #[test]
    fn the_fallback_file_is_private() {
        use super::open;
        use std::os::unix::fs::PermissionsExt;
        let fixture = Fixture::new("phone-secret-mode");
        let vault = open(fixture.root());
        assert!(vault.set(TOKEN_KEY, TOKEN));
        let mode = std::fs::metadata(fixture.root().join("secrets.json"))
            .expect("the file exists")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "the secret file must be owner-only: {mode:o}");
    }
}
