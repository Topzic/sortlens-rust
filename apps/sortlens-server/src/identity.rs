//! The server's own identity (M8): one key and certificate, minted once beside the library.
//!
//! A self-hosted desktop has no public name a certificate authority can vouch for, so the
//! server mints a self-signed identity on first start and prints its SHA-256. A device pins
//! that digest; a later start loads the same files, so the pin keeps working, and a host that
//! cannot prove the key is refused. The key never leaves this directory and is written `0600`.
//!
//! The identity is deliberately not regenerated when one of the two files is missing: a phone
//! may already pin the old certificate, and silently minting a replacement would look like the
//! host was replaced. The error names the directory so the owner can remove both files on
//! purpose and re-pair.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use sortlens_remote::tls::Identity;

/// Where the identity lives, under the library and outside the catalogue.
const DIR: &str = "server-identity";
const CERT: &str = "cert.der";
const KEY: &str = "key.der";

/// Load the server's identity, or mint it on the first start.
pub fn load_or_create(library: &Path) -> Result<Identity, String> {
    let dir = library.join(DIR);
    let cert = dir.join(CERT);
    let key = dir.join(KEY);
    match (cert.is_file(), key.is_file()) {
        (true, true) => load(&cert, &key),
        (false, false) => create(&dir, &cert, &key),
        _ => Err(format!(
            "the server identity in {} is incomplete; remove both files to mint a new one and re-pair the phones",
            dir.display()
        )),
    }
}

/// The directory the identity lives in, for the start-up line that names it.
#[must_use]
pub fn directory(library: &Path) -> PathBuf {
    library.join(DIR)
}

fn load(cert: &Path, key: &Path) -> Result<Identity, String> {
    let cert_der = fs::read(cert).map_err(|error| format!("could not read {}: {error}", cert.display()))?;
    let key_der = fs::read(key).map_err(|error| format!("could not read {}: {error}", key.display()))?;
    Identity::from_der(&cert_der, &key_der).map_err(|error| format!("could not use the server identity in {}: {error}", cert.display()))
}

fn create(dir: &Path, cert_path: &Path, key_path: &Path) -> Result<Identity, String> {
    let pair = rcgen::KeyPair::generate().map_err(|error| format!("the operating system could not mint an identity key: {error}"))?;
    let mut params = rcgen::CertificateParams::new(Vec::<String>::new())
        .map_err(|error| format!("the identity's certificate parameters are unusable: {error}"))?;
    params.distinguished_name.push(rcgen::DnType::CommonName, "Sortlens server");
    let certificate = params
        .self_signed(&pair)
        .map_err(|error| format!("the identity's certificate could not be signed: {error}"))?;
    let cert_der = certificate.der().to_vec();
    let key_der = pair.serialize_der();
    // Build the TLS configuration before writing: a key this build cannot use must fail here,
    // not leave a half-identity that every later start refuses.
    let identity = Identity::from_der(&cert_der, &key_der)?;
    fs::create_dir_all(dir).map_err(|error| format!("could not create {}: {error}", dir.display()))?;
    write_file(cert_path, &cert_der)?;
    write_private(key_path, &key_der)?;
    Ok(identity)
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    fs::write(path, bytes).map_err(|error| format!("could not write {}: {error}", path.display()))
}

/// Write the private key with no group or other permission from the first byte the file has.
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|error| format!("could not create {}: {error}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        // `mode` only applies when the file is created; setting it here also repairs a file
        // whose permissions were widened after an earlier start.
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("could not protect {}: {error}", path.display()))?;
    }
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| format!("could not write {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One identity per library: the second open is the same pin, and the key is private.
    #[test]
    fn the_identity_is_minted_once_and_kept_private() {
        let root = std::env::temp_dir().join(format!("sortlens-identity-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let first = load_or_create(&root).expect("the identity is minted");
        let second = load_or_create(&root).expect("the identity is loaded back");
        assert_eq!(first.pin(), second.pin());
        assert!(root.join(DIR).join(CERT).is_file());
        assert!(root.join(DIR).join(KEY).is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(root.join(DIR).join(KEY)).expect("key metadata").permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = fs::remove_dir_all(&root);
    }

    /// A half identity is an error that says what to do, not a silent remint.
    #[test]
    fn a_half_identity_is_refused_and_names_the_way_out() {
        let root = std::env::temp_dir().join(format!("sortlens-identity-half-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join(DIR)).expect("identity directory");
        fs::write(root.join(DIR).join(CERT), b"cert").expect("a lone certificate");
        let error = load_or_create(&root).err().expect("a half identity is refused");
        assert!(error.contains("incomplete") && error.contains("remove both"), "{error}");
        let _ = fs::remove_dir_all(&root);
    }
}
