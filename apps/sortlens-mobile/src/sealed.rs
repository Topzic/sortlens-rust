//! The Android Keystore-backed secret store (SL-J11.8): the bearer token and the pinned
//! fingerprint, encrypted under a hardware-backed key before either reaches the disk.
//!
//! The vault is one small JSON map, sealed whole. The AndroidKeyStore holds the AES key and never
//! leaves it: Rust asks the framework to encrypt or decrypt through JNI, so no key material and no
//! plaintext of the token is written under the app's data directory. A phone whose key store
//! refuses the work keeps today's owner-only file rather than losing the pairing; a secret an
//! older build left in that file moves into the sealed copy on its first read.

use std::collections::BTreeMap;
use std::path::PathBuf;

use jni::objects::{JByteArray, JObject, JObjectArray};
use jni::{Env, JValue, JavaVM, jni_sig, jni_str};

use crate::secret::{FileVault, Vault, write_private};

/// The file beside the settings document that holds the sealed map.
pub const SEALED_FILE: &str = "secrets.sealed";

/// The only document format this build writes; a later version is refused rather than guessed at.
const ENVELOPE: &str = "v1";

/// The key name the AndroidKeyStore holds the AES key under. One key for the whole document, so
/// the token and the pinned certificate are sealed together.
const KEY_ALIAS: &str = "sortlens.secrets.v1";

/// The key store provider the framework ships.
const KEYSTORE: &str = "AndroidKeyStore";

/// AES/GCM with a 128-bit tag is the recommendation for this keystore and is available from the
/// app's minimum SDK.
const TRANSFORMATION: &str = "AES/GCM/NoPadding";

/// `KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT`.
const PURPOSES: i32 = 3;

/// `Cipher.ENCRYPT_MODE`.
const ENCRYPT_MODE: i32 = 1;

/// `Cipher.DECRYPT_MODE`.
const DECRYPT_MODE: i32 = 2;

/// The GCM authentication tag length in bits.
const TAG_BITS: i32 = 128;

/// A secret store's encryption: the bytes the framework holds the key for, or no answer when the
/// key store refused (a phone too old for the key, a key the person removed, a host with no JVM).
pub trait Sealer {
    /// The initialisation vector and the ciphertext for `plaintext`, or nothing.
    fn seal(&self, plaintext: &[u8]) -> Option<(Vec<u8>, Vec<u8>)>;
    /// The plaintext `ciphertext` hides under `iv`, or nothing when the tag does not verify.
    fn unseal(&self, iv: &[u8], ciphertext: &[u8]) -> Option<Vec<u8>>;
}

/// The phone's secrets in one sealed document beside the catalogue.
///
/// The old plaintext file is read as a fallback and drained key by key: the first read of a key
/// moves it under the key store, so an upgrade does not strand a pairing. A refused seal writes
/// that key to the old file instead — the honest fallback `docs/REMOTE.md` names — so a key store
/// failure cannot cost a pairing the person already made. Because both copies can then hold a
/// secret, the fallback is the newer one: a seal the key store refuses retires the document it
/// would not replace and moves every secret that document held into the fallback, so a re-pair's
/// token is the one read back, never a sealed token it already replaced.
pub struct SealedVault<S> {
    path: PathBuf,
    sealer: S,
    legacy: FileVault,
}

impl<S: Sealer> SealedVault<S> {
    /// The vault at `path`, sealing with `sealer` and reading `legacy` for a secret the previous
    /// build left in the plaintext file.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>, sealer: S, legacy: FileVault) -> SealedVault<S> {
        SealedVault {
            path: path.into(),
            sealer,
            legacy,
        }
    }

    /// The document, when it is there and its tag verifies under the key store's key.
    fn read(&self) -> Option<BTreeMap<String, String>> {
        let text = std::fs::read_to_string(&self.path).ok()?;
        let (iv, ciphertext) = open_envelope(&text)?;
        let plain = self.sealer.unseal(&iv, &ciphertext)?;
        serde_json::from_slice(&plain).ok()
    }

    /// Write `values` sealed; false when the key store refused or the file could not be replaced.
    fn write(&self, values: &BTreeMap<String, String>) -> bool {
        let Ok(plain) = serde_json::to_string(values) else {
            return false;
        };
        let Some((iv, ciphertext)) = self.sealer.seal(plain.as_bytes()) else {
            return false;
        };
        write_private(&self.path, seal_envelope(&iv, &ciphertext).as_bytes())
    }

    /// Put `key` under the key store, then take its plaintext copy out; the legacy file is only
    /// cleared once the sealed document holds the secret, so a failed write loses nothing.
    fn migrate(&self, key: &str, value: &str) {
        let mut values = self.read().unwrap_or_default();
        values.insert(key.to_owned(), value.to_owned());
        self.write(&values);
        // Read the fallback only now: an interrupted seal may have reset the file just read, and the
        // key must leave this file only if that write carried it.
        if self.read().and_then(|sealed| sealed.get(key).cloned()) == Some(value.to_owned()) {
            self.legacy.delete(key);
        }
    }

    /// A seal the key store refused is not a lost secret, but the document it refused to replace
    /// would still be the one an older, sealed key was read from — so that document is retired and
    /// every secret it held moves into the fallback, which is the copy this vault then reads.
    fn fall_back(&self) -> FileVault {
        if let Some(sealed) = self.read() {
            for (key, value) in sealed {
                self.legacy.set(&key, &value);
            }
        }
        let _ = std::fs::remove_file(&self.path);
        self.legacy.clone()
    }
}

impl<S: Sealer> Vault for SealedVault<S> {
    fn get(&self, key: &str) -> Option<String> {
        if let Some(value) = self.read().and_then(|values| values.get(key).cloned()) {
            return Some(value);
        }
        // A refused seal moves the rest of the document into the fallback, so the newer secret
        // then written there is the one this reads back rather than the older sealed one.
        let value = self.fall_back().get(key)?;
        self.migrate(key, &value);
        Some(value)
    }

    fn set(&self, key: &str, value: &str) -> bool {
        let mut values = self.read().unwrap_or_default();
        values.insert(key.to_owned(), value.to_owned());
        if self.write(&values) {
            self.legacy.delete(key);
            true
        } else {
            self.fall_back().set(key, value)
        }
    }

    fn delete(&self, key: &str) {
        if self.path.exists() {
            match self.read() {
                Some(mut values) => {
                    if values.remove(key).is_some() && !self.write(&values) {
                        // A key store that will not replace the document would leave the secret
                        // this call forgets readable in the copy it outlived, so that copy is
                        // retired and the other secrets it held move to the fallback first —
                        // forgetting takes the key out of both copies.
                        for (held, value) in values {
                            self.legacy.set(&held, &value);
                        }
                        let _ = std::fs::remove_file(&self.path);
                    }
                }
                // A document this key can no longer open still has to be forgettable: keeping a
                // secret nobody can name would make `Revoke` a promise the phone breaks.
                None => {
                    let _ = std::fs::remove_file(&self.path);
                }
            }
        }
        self.legacy.delete(key);
    }
}

/// `v1:<iv hex>:<ciphertext hex>`: a version tag, the initialisation vector and the sealed map.
#[must_use]
pub fn seal_envelope(iv: &[u8], ciphertext: &[u8]) -> String {
    format!("{ENVELOPE}:{}:{}", hex(iv), hex(ciphertext))
}

/// The two byte strings in `text`, or nothing for another version, a missing field or bad hex.
#[must_use]
pub fn open_envelope(text: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    let rest = text.trim().strip_prefix(ENVELOPE)?.strip_prefix(':')?;
    let (iv, ciphertext) = rest.split_once(':')?;
    if iv.is_empty() || ciphertext.is_empty() {
        return None;
    }
    Some((unhex(iv)?, unhex(ciphertext)?))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() || !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok())
        .collect()
}

/// The phone's key store, reached through the framework's own `java.security` classes.
///
/// Every call answers `None` where no JVM runs or where the framework refuses; the vault then
/// keeps its owner-only file. The classes are looked up on each call because a key can be added
/// or removed by the system behind the app's back, and the Java VM is the same singleton
/// `android-activity` already links.
#[derive(Debug, Default, Clone, Copy)]
pub struct KeystoreSealer;

impl Sealer for KeystoreSealer {
    fn seal(&self, plaintext: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        java(|env| encrypt(env, plaintext))
    }

    fn unseal(&self, iv: &[u8], ciphertext: &[u8]) -> Option<Vec<u8>> {
        java(|env| decrypt(env, iv, ciphertext))
    }
}

/// Attach the calling thread to the Java VM for one answer, then clear any exception the
/// framework raised so the thread stays usable for the next call.
fn java<T>(work: impl FnOnce(&mut Env<'_>) -> Option<T>) -> Option<T> {
    let vm = JavaVM::singleton().ok()?;
    vm.attach_current_thread(|env| -> jni::errors::Result<Option<T>> {
        let answer = work(env);
        if env.exception_check() {
            env.exception_clear();
        }
        Ok(answer)
    })
    .ok()
    .flatten()
}

fn encrypt(env: &mut Env<'_>, plaintext: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let key = key(env, true)?;
    let cipher = cipher(env)?;
    env.call_method(
        &cipher,
        jni_str!("init"),
        jni_sig!((int, java.security.Key) -> void),
        &[JValue::Int(ENCRYPT_MODE), JValue::Object(&key)],
    )
    .ok()?;
    let input = env.byte_array_from_slice(plaintext).ok()?;
    let output = env
        .call_method(
            &cipher,
            jni_str!("doFinal"),
            jni_sig!(([byte]) -> [byte]),
            &[JValue::Object(&input)],
        )
        .ok()?
        .l()
        .ok()?;
    let output = JByteArray::cast_local(env, output).ok()?;
    let iv = env
        .call_method(&cipher, jni_str!("getIV"), jni_sig!(() -> [byte]), &[])
        .ok()?
        .l()
        .ok()?;
    let iv = JByteArray::cast_local(env, iv).ok()?;
    Some((env.convert_byte_array(&iv).ok()?, env.convert_byte_array(&output).ok()?))
}

fn decrypt(env: &mut Env<'_>, iv: &[u8], ciphertext: &[u8]) -> Option<Vec<u8>> {
    let key = key(env, false)?;
    let cipher = cipher(env)?;
    let iv_array = env.byte_array_from_slice(iv).ok()?;
    let spec_class = env.find_class(jni_str!("javax/crypto/spec/GCMParameterSpec")).ok()?;
    let spec = env
        .new_object(
            &spec_class,
            jni_sig!((int, [byte]) -> void),
            &[JValue::Int(TAG_BITS), JValue::Object(&iv_array)],
        )
        .ok()?;
    env.call_method(
        &cipher,
        jni_str!("init"),
        jni_sig!((int, java.security.Key, java.security.spec.AlgorithmParameterSpec) -> void),
        &[JValue::Int(DECRYPT_MODE), JValue::Object(&key), JValue::Object(&spec)],
    )
    .ok()?;
    let input = env.byte_array_from_slice(ciphertext).ok()?;
    let output = env
        .call_method(
            &cipher,
            jni_str!("doFinal"),
            jni_sig!(([byte]) -> [byte]),
            &[JValue::Object(&input)],
        )
        .ok()?
        .l()
        .ok()?;
    let output = JByteArray::cast_local(env, output).ok()?;
    env.convert_byte_array(&output).ok()
}

/// The key store, then the key under [`KEY_ALIAS`]; `create` makes it on the first seal.
fn key<'local>(env: &mut Env<'local>, create: bool) -> Option<JObject<'local>> {
    let class = env.find_class(jni_str!("java/security/KeyStore")).ok()?;
    let provider = env.new_string(KEYSTORE).ok()?;
    let store = env
        .call_static_method(
            &class,
            jni_str!("getInstance"),
            jni_sig!((java.lang.String) -> java.security.KeyStore),
            &[JValue::Object(&provider)],
        )
        .ok()?
        .l()
        .ok()?;
    let none = JObject::null();
    env.call_method(
        &store,
        jni_str!("load"),
        jni_sig!((java.security.KeyStore::LoadStoreParameter) -> void),
        &[JValue::Object(&none)],
    )
    .ok()?;
    let alias = env.new_string(KEY_ALIAS).ok()?;
    let present = env
        .call_method(
            &store,
            jni_str!("containsAlias"),
            jni_sig!((java.lang.String) -> boolean),
            &[JValue::Object(&alias)],
        )
        .ok()?
        .z()
        .ok()?;
    if !present {
        if !create {
            return None;
        }
        generate(env, &alias)?;
    }
    let none = JObject::null();
    let key = env
        .call_method(
            &store,
            jni_str!("getKey"),
            jni_sig!((java.lang.String, [char]) -> java.security.Key),
            &[JValue::Object(&alias), JValue::Object(&none)],
        )
        .ok()?
        .l()
        .ok()?;
    if key.is_null() {
        return None;
    }
    Some(key)
}

/// Make the AES key: 256 bits, GCM only, no padding, no user authentication prompt.
fn generate(env: &mut Env<'_>, alias: &jni::objects::JString<'_>) -> Option<()> {
    let class = env.find_class(jni_str!("javax/crypto/KeyGenerator")).ok()?;
    let algorithm = env.new_string("AES").ok()?;
    let provider = env.new_string(KEYSTORE).ok()?;
    let generator = env
        .call_static_method(
            &class,
            jni_str!("getInstance"),
            jni_sig!((java.lang.String, java.lang.String) -> javax.crypto.KeyGenerator),
            &[JValue::Object(&algorithm), JValue::Object(&provider)],
        )
        .ok()?
        .l()
        .ok()?;
    let builder_class = env
        .find_class(jni_str!("android/security/keystore/KeyGenParameterSpec$Builder"))
        .ok()?;
    let builder = env
        .new_object(
            &builder_class,
            jni_sig!((java.lang.String, int) -> void),
            &[JValue::Object(alias), JValue::Int(PURPOSES)],
        )
        .ok()?;
    let modes = string_array(env, "GCM")?;
    let paddings = string_array(env, "NoPadding")?;
    let builder = env
        .call_method(
            &builder,
            jni_str!("setBlockModes"),
            jni_sig!(([java.lang.String]) -> android.security.keystore.KeyGenParameterSpec::Builder),
            &[JValue::Object(&modes)],
        )
        .ok()?
        .l()
        .ok()?;
    let builder = env
        .call_method(
            &builder,
            jni_str!("setEncryptionPaddings"),
            jni_sig!(([java.lang.String]) -> android.security.keystore.KeyGenParameterSpec::Builder),
            &[JValue::Object(&paddings)],
        )
        .ok()?
        .l()
        .ok()?;
    let builder = env
        .call_method(
            &builder,
            jni_str!("setKeySize"),
            jni_sig!((int) -> android.security.keystore.KeyGenParameterSpec::Builder),
            &[JValue::Int(256)],
        )
        .ok()?
        .l()
        .ok()?;
    let spec = env
        .call_method(
            &builder,
            jni_str!("build"),
            jni_sig!(() -> android.security.keystore.KeyGenParameterSpec),
            &[],
        )
        .ok()?
        .l()
        .ok()?;
    env.call_method(
        &generator,
        jni_str!("init"),
        jni_sig!((java.security.spec.AlgorithmParameterSpec) -> void),
        &[JValue::Object(&spec)],
    )
    .ok()?;
    env.call_method(&generator, jni_str!("generateKey"), jni_sig!(() -> javax.crypto.SecretKey), &[])
        .ok()?;
    Some(())
}

fn string_array<'local>(env: &mut Env<'local>, value: &str) -> Option<JObjectArray<'local>> {
    let array = env.new_object_array(1, jni_str!("java/lang/String"), JObject::null()).ok()?;
    let value = env.new_string(value).ok()?;
    array.set_element(env, 0, &value).ok()?;
    Some(array)
}

fn cipher<'local>(env: &mut Env<'local>) -> Option<JObject<'local>> {
    let class = env.find_class(jni_str!("javax/crypto/Cipher")).ok()?;
    let transformation = env.new_string(TRANSFORMATION).ok()?;
    let cipher = env
        .call_static_method(
            &class,
            jni_str!("getInstance"),
            jni_sig!((java.lang.String) -> javax.crypto.Cipher),
            &[JValue::Object(&transformation)],
        )
        .ok()?
        .l()
        .ok()?;
    Some(cipher)
}

#[cfg(test)]
mod tests {
    use super::{KeystoreSealer, SealedVault, Sealer, open_envelope, seal_envelope};
    use crate::secret::{FileVault, PIN_KEY, TOKEN_KEY, Vault};
    use sortlens_testkit::Fixture;

    const TOKEN: &str = "6f1d2c3b4a5968778695a4b3c2d1e0f16f1d2c3b4a5968778695a4b3c2d1e0f1";
    const PIN: &str = "sha256:00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

    /// The framework's answer without a device: a reversible stand-in that keeps the vault's
    /// file, migration and fallback rules testable on a host with no Java VM.
    struct FakeSealer {
        refuses: bool,
    }

    impl Sealer for FakeSealer {
        fn seal(&self, plaintext: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
            if self.refuses {
                return None;
            }
            Some((b"fakeiv-12by!".to_vec(), plaintext.iter().map(|byte| byte ^ 0x5a).collect()))
        }

        fn unseal(&self, _iv: &[u8], ciphertext: &[u8]) -> Option<Vec<u8>> {
            if self.refuses {
                return None;
            }
            Some(ciphertext.iter().map(|byte| byte ^ 0x5a).collect())
        }
    }

    /// A sealer whose seal can start refusing while its unseal keeps working, which is the state a
    /// test needs to reach an older sealed document that the key store will not replace.
    struct SwitchableSealer {
        accepts_seals: std::rc::Rc<std::cell::Cell<bool>>,
    }

    impl Sealer for SwitchableSealer {
        fn seal(&self, plaintext: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
            if !self.accepts_seals.get() {
                return None;
            }
            Some((b"fakeiv-12by!".to_vec(), plaintext.iter().map(|byte| byte ^ 0x5a).collect()))
        }

        fn unseal(&self, _iv: &[u8], ciphertext: &[u8]) -> Option<Vec<u8>> {
            Some(ciphertext.iter().map(|byte| byte ^ 0x5a).collect())
        }
    }

    fn sealed(name: &str) -> (Fixture, std::path::PathBuf, std::path::PathBuf) {
        let fixture = Fixture::new(name);
        let path = fixture.root().join("secrets.sealed");
        let legacy = fixture.root().join("secrets.json");
        (fixture, path, legacy)
    }

    /// The token is the secret the file must not hold: a sealed document keeps every key, survives
    /// a restart and is not the settings file's plaintext map.
    #[test]
    fn a_sealed_vault_round_trips_and_stores_no_plaintext() {
        let (_fixture, path, legacy) = sealed("phone-sealed-roundtrip");
        let vault = SealedVault::new(&path, FakeSealer { refuses: false }, FileVault::new(&legacy));
        assert!(vault.set(TOKEN_KEY, TOKEN));
        assert!(vault.set(PIN_KEY, PIN));
        let text = std::fs::read_to_string(&path).expect("the sealed file exists");
        assert!(text.starts_with("v1:"), "{text}");
        assert!(!text.contains(TOKEN), "the token must not be on disk in the clear: {text}");
        assert!(!text.contains(PIN), "nor the pinned fingerprint: {text}");
        let reopened = SealedVault::new(&path, FakeSealer { refuses: false }, FileVault::new(&legacy));
        assert_eq!(reopened.get(TOKEN_KEY).as_deref(), Some(TOKEN));
        assert_eq!(reopened.get(PIN_KEY).as_deref(), Some(PIN));
    }

    /// A phone that paired under the previous build has its token in the owner-only file. The
    /// first read moves it under the key and takes the plaintext copy out.
    #[test]
    fn a_token_the_old_file_holds_moves_into_the_sealed_copy_on_its_first_read() {
        let (_fixture, path, legacy) = sealed("phone-sealed-migrate");
        let old = FileVault::new(&legacy);
        assert!(old.set(TOKEN_KEY, TOKEN));
        let vault = SealedVault::new(&path, FakeSealer { refuses: false }, FileVault::new(&legacy));
        assert_eq!(vault.get(TOKEN_KEY).as_deref(), Some(TOKEN));
        assert!(
            FileVault::new(&legacy).get(TOKEN_KEY).is_none(),
            "the plaintext copy is removed once the sealed one holds it"
        );
        let text = std::fs::read_to_string(&path).expect("the sealed file exists");
        assert!(!text.contains(TOKEN), "{text}");
    }

    /// A key store that refuses the work is not a lost pairing: the owner-only file stays the
    /// fallback, exactly as the honest note in `docs/REMOTE.md` describes it.
    #[test]
    fn a_refused_seal_keeps_the_pairing_in_the_private_file() {
        let (_fixture, path, legacy) = sealed("phone-sealed-refused");
        let vault = SealedVault::new(&path, FakeSealer { refuses: true }, FileVault::new(&legacy));
        assert!(vault.set(TOKEN_KEY, TOKEN), "a refused seal still keeps the pairing");
        assert!(!path.exists(), "nothing is sealed when the key store refused");
        assert_eq!(FileVault::new(&legacy).get(TOKEN_KEY).as_deref(), Some(TOKEN));
        assert_eq!(vault.get(TOKEN_KEY).as_deref(), Some(TOKEN));
    }

    /// A key store that refuses to replace an older sealed document must not leave that document
    /// to be read over the newer secret the fallback just took: the pairing would keep opening with
    /// the token a re-pair replaced, and the pin would look like the old one.
    #[test]
    fn a_fallback_secret_is_not_shadowed_by_a_sealed_copy_the_key_store_would_not_replace() {
        let (_fixture, path, legacy) = sealed("phone-sealed-fallback-shadow");
        let accepts_seals = std::rc::Rc::new(std::cell::Cell::new(true));
        let vault = SealedVault::new(
            &path,
            SwitchableSealer {
                accepts_seals: accepts_seals.clone(),
            },
            FileVault::new(&legacy),
        );
        assert!(vault.set(TOKEN_KEY, TOKEN));
        assert!(vault.set(PIN_KEY, PIN));
        assert!(path.exists(), "both secrets sealed on the first writes");

        accepts_seals.set(false);
        let renewed = "f0e1d2c3b4a5968778695a4b3c2d1e0f1f0e1d2c3b4a5968778695a4b3c2d1e0f";
        assert!(
            vault.set(TOKEN_KEY, renewed),
            "a refused seal still writes the newer secret to the fallback"
        );
        assert_eq!(
            vault.get(TOKEN_KEY).as_deref(),
            Some(renewed),
            "the fallback's newer secret is the one read back"
        );
        assert_eq!(
            vault.get(PIN_KEY).as_deref(),
            Some(PIN),
            "the refused seal moves the other secret into the fallback rather than losing it"
        );
        assert!(
            !path.exists(),
            "the sealed copy the key store would not replace is retired, not left to shadow"
        );
        assert_eq!(
            FileVault::new(&legacy).get(TOKEN_KEY).as_deref(),
            Some(renewed),
            "the fallback holds the newer token"
        );
    }

    /// Forgetting takes the key out of both copies, so a re-pair cannot inherit the old token.
    #[test]
    fn forgetting_removes_the_key_from_both_copies() {
        let (_fixture, path, legacy) = sealed("phone-sealed-forget");
        let old = FileVault::new(&legacy);
        assert!(old.set(TOKEN_KEY, TOKEN));
        let vault = SealedVault::new(&path, FakeSealer { refuses: false }, FileVault::new(&legacy));
        assert!(vault.set(PIN_KEY, PIN));
        assert_eq!(vault.get(TOKEN_KEY).as_deref(), Some(TOKEN));
        vault.delete(TOKEN_KEY);
        assert!(vault.get(TOKEN_KEY).is_none());
        assert_eq!(vault.get(PIN_KEY).as_deref(), Some(PIN), "the other secret stays");
        assert!(FileVault::new(&legacy).get(TOKEN_KEY).is_none());
    }

    /// Forgetting has to outlive a key store that will read the old document but not replace it:
    /// the copy that still names the forgotten token is retired rather than read back, and the
    /// other secret it held moves to the fallback instead of being lost with it.
    #[test]
    fn forgetting_outlives_a_key_store_that_would_not_replace_the_document() {
        let (_fixture, path, legacy) = sealed("phone-sealed-forget-refused-write");
        let accepts_seals = std::rc::Rc::new(std::cell::Cell::new(true));
        let vault = SealedVault::new(
            &path,
            SwitchableSealer {
                accepts_seals: accepts_seals.clone(),
            },
            FileVault::new(&legacy),
        );
        assert!(vault.set(TOKEN_KEY, TOKEN));
        assert!(vault.set(PIN_KEY, PIN));
        assert!(path.exists(), "both secrets sealed on the first writes");

        accepts_seals.set(false);
        vault.delete(TOKEN_KEY);
        assert_eq!(
            vault.get(TOKEN_KEY),
            None,
            "the token a refused re-seal could not remove from the document must not come back"
        );
        assert_eq!(
            vault.get(PIN_KEY).as_deref(),
            Some(PIN),
            "the other secret the retired document held is kept, not lost with it"
        );
        assert_eq!(
            FileVault::new(&legacy).get(TOKEN_KEY),
            None,
            "the fallback does not hold the forgotten token either"
        );
    }

    /// The envelope is versioned so a later format cannot be read as this one, and damaged or
    /// half-written text is refused rather than guessed at.
    #[test]
    fn an_envelope_from_another_version_or_a_damaged_one_is_refused() {
        assert_eq!(seal_envelope(&[1, 2, 3], &[9, 8]), "v1:010203:0908");
        assert_eq!(open_envelope("v1:010203:0908"), Some((vec![1, 2, 3], vec![9, 8])));
        assert!(open_envelope("v2:010203:0908").is_none());
        assert!(open_envelope("v1:zz:0908").is_none());
        assert!(open_envelope("v1:010203").is_none());
        assert!(open_envelope("v1::0908").is_none());
        assert!(open_envelope("v1:010203:").is_none());
    }

    /// The framework's sealer must report an absent Java VM rather than panic, which is what lets
    /// the vault fall back on a host (or a launch before the JVM is up).
    #[cfg(not(target_os = "android"))]
    #[test]
    fn the_keystore_sealer_answers_nothing_where_no_jvm_runs() {
        assert!(KeystoreSealer.seal(b"a token").is_none());
        assert!(KeystoreSealer.unseal(&[0; 12], &[1, 2, 3]).is_none());
    }
}
