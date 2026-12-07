//! The TLS half of the loopback harness (M8): a real server process with its own generated
//! identity, and the device side pinned to that identity's SHA-256 digest. What this proves is
//! the property the plaintext wire did not have: a client refuses any server whose certificate
//! is not the one it pinned, and the protocol behind the handshake is the same one the
//! plaintext harness already exercises.

use serde_json::json;
use sortlens_engine::Engine;
use sortlens_remote::client::{Client, TcpTransport};
use sortlens_remote::tls::{Pin, TlsTransport};
use sortlens_testkit::Fixture;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// ---------------------------------------------------------------- the library

struct Library {
    _fixture: Fixture,
    library: PathBuf,
    album: PathBuf,
}

impl Library {
    /// Two photographs, scanned by the engine, then the lock released.
    fn build(name: &str) -> Self {
        let fixture = Fixture::new(name);
        fixture.jpeg("Photos/a.jpg", [210, 60, 40], 48, 32);
        fixture.jpeg("Photos/b.jpg", [40, 90, 210], 40, 40);
        let library = fixture.root().join("library");
        let photos = fixture.root().join("Photos");
        let album = fixture.root().join("inbox");
        {
            let mut engine = Engine::open(&library).expect("library opens");
            engine
                .run("library.addFolder", &json!({ "path": photos.to_string_lossy() }))
                .expect("scan starts");
            loop {
                if engine.poll().is_some() {
                    continue;
                }
                if engine.scan_progress().is_some() {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                break;
            }
            engine.close().expect("library closes");
        }
        Self {
            _fixture: fixture,
            library,
            album,
        }
    }

    fn identity_dir(&self) -> PathBuf {
        self.library.join("server-identity")
    }
}

// ---------------------------------------------------------------- the server process

struct Server {
    child: Child,
    addr: String,
    code: String,
    pin: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Server {
    fn spawn(library: &Library) -> Server {
        let mut child = Command::new(env!("CARGO_BIN_EXE_sortlens-server"))
            .arg("--library")
            .arg(&library.library)
            .arg("--album")
            .arg(&library.album)
            .arg("--port")
            .arg("0")
            .arg("--tls")
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("the server process starts");
        let stdout = child.stdout.take().expect("stdout is piped");
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let shared = lines.clone();
        std::thread::spawn(move || {
            use std::io::BufRead;
            for line in std::io::BufReader::new(stdout).lines().map_while(Result::ok) {
                shared.lock().expect("lines lock").push(line);
            }
        });
        let mut addr = None;
        let mut code = None;
        let mut pin = None;
        for _ in 0..500 {
            std::thread::sleep(Duration::from_millis(20));
            for line in lines.lock().expect("lines lock").clone() {
                if let Some(rest) = line.strip_prefix("listening https://") {
                    addr = Some(rest.trim().to_string());
                }
                if let Some(rest) = line.strip_prefix("tls fingerprint ") {
                    pin = Some(rest.trim().to_string());
                }
                if let Some(rest) = line.strip_prefix("pairing ") {
                    code = Some(rest.trim().to_string());
                }
            }
            if addr.is_some() && code.is_some() && pin.is_some() {
                break;
            }
        }
        Server {
            child,
            addr: addr.expect("the server announces its TLS port"),
            code: code.expect("the server prints a code"),
            pin: pin.expect("the server prints its pinned fingerprint"),
        }
    }

    fn pin(&self) -> Pin {
        Pin::parse(&self.pin).expect("the printed fingerprint parses")
    }

    fn device(&self) -> Client<TlsTransport> {
        Client::new(TlsTransport::new(&self.addr, self.pin()))
    }
}

// ---------------------------------------------------------------- the tests

/// A phone paired over TLS: health, pair and the snapshot behind the handshake are the same
/// protocol the plaintext harness proves, now under a certificate the device pinned.
#[test]
fn a_pinned_client_pairs_and_holds_the_library_over_tls() {
    let library = Library::build("tls-pair-hold");
    let server = Server::spawn(&library);
    let mut device = server.device();

    let health = device.health().expect("health over TLS");
    assert_eq!(health["ok"], true);

    device.pair(&server.code, "phone").expect("pair over TLS");
    assert!(device.token().is_some(), "the token arrived through the pinned channel");

    let snapshot = device.snapshot().expect("snapshot over TLS");
    let held = Engine::open_memory(Some(&snapshot)).expect("the client holds the library");
    assert_eq!(
        held.page(&sortlens_engine::Filter::default(), sortlens_engine::Sort::Natural, 0, 10)
            .total,
        2
    );
}

/// A server reached by a name, the way a person's VPN names it rather than a typed LAN address:
/// the name resolves, the handshake runs through that connection, and the answer is trusted only
/// because the certificate was the pinned one. A name is not an identity: the same name answering
/// with a certificate nobody minted is refused, so being reachable by name adds no trust.
#[test]
fn a_pinned_desktop_is_reached_by_name_not_only_by_its_typed_address() {
    let library = Library::build("tls-by-name");
    let server = Server::spawn(&library);
    assert!(
        server.addr.starts_with("127.0.0.1:"),
        "the fixture server serves loopback, so `localhost` is a name for the same host: {}",
        server.addr
    );
    let port = server.addr.rsplit_once(':').expect("an address with a port").1;
    // A name the system resolves, not the digits the server printed. `localhost` is the one
    // name every test host has; the wire does not care which name a second network gives it,
    // because the pinned digest is the authority.
    let named = format!("localhost:{port}");
    let typed = format!("127.0.0.1:{port}");

    let mut device = Client::new(TlsTransport::new(&named, server.pin()));
    device.health().unwrap_or_else(|error| panic!("health by name: {error}"));
    device
        .pair(&server.code, "phone")
        .expect("pair over the pinned wire, reached by name");
    let by_name = device.snapshot().expect("the library by name");

    let mut typed_device = Client::new(TlsTransport::new(&typed, server.pin()));
    typed_device.pair(&server.code, "phone").expect("pair over the typed address");
    let by_address = typed_device.snapshot().expect("the library by address");

    assert_eq!(by_name, by_address, "the name and the typed address reach one desktop");

    let mut wrong = Client::new(TlsTransport::new(named, Pin::of_der(b"an identity nobody minted")));
    let error = wrong.health().expect_err("a name is not an identity");
    assert!(
        error.to_string().contains("pinned"),
        "a name that answers with the wrong identity is refused: {error}"
    );
}

/// Two servers mint different identities, and a device that pinned one refuses the other before
/// any HTTP byte is trusted — the case a host impersonating the pinned desktop produces.
#[test]
fn a_different_server_identity_is_refused() {
    let expected_library = Library::build("tls-pinned-identity");
    let expected = Server::spawn(&expected_library);
    let impostor_library = Library::build("tls-other-identity");
    let impostor = Server::spawn(&impostor_library);
    assert_ne!(expected.pin, impostor.pin, "each server mints its own identity");

    let pinned = expected.pin();
    let seen = impostor.pin();
    let mut device = Client::new(TlsTransport::new(&impostor.addr, pinned));
    let error = device.health().expect_err("the identity is not pinned");
    let message = error.to_string();
    assert!(
        message.contains("pinned"),
        "the refusal says the identity was not the pinned one: {message}"
    );
    assert!(
        message.contains(&seen.hex()),
        "the refusal names the identity that answered: {message}"
    );
    assert!(message.contains(&pinned.hex()), "the refusal names what was pinned: {message}");
}

/// The server mints one identity and keeps it: a restart prints the same fingerprint, so a
/// phone that pinned the server keeps trusting it, and the key is private to its owner.
#[test]
fn the_server_identity_survives_a_restart() {
    let library = Library::build("tls-identity-restart");
    let first = {
        let server = Server::spawn(&library);
        let mut device = server.device();
        device.health().expect("the first server answers");
        server.pin.clone()
    };
    let second = Server::spawn(&library);
    assert_eq!(first, second.pin, "the identity is persisted, not reminted per start");
    assert!(library.identity_dir().join("cert.der").is_file());
    assert!(library.identity_dir().join("key.der").is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(library.identity_dir().join("key.der"))
            .expect("the key is readable")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "the identity's key is private to its owner");
    }
    let mut device = second.device();
    device
        .pair(&second.code, "phone")
        .expect("the restarted server pairs under the same pin");
}

/// A plaintext probe gets no HTTP answer from a TLS listener: the handshake is the gate, not a
/// route the old transport can still reach.
#[test]
fn a_plaintext_client_gets_no_http_answer_from_a_tls_server() {
    let library = Library::build("tls-refuses-plaintext");
    let server = Server::spawn(&library);
    let mut plain = Client::new(TcpTransport::new(&server.addr));
    let error = plain.health().expect_err("plain HTTP does not reach a TLS listener");
    let message = error.to_string();
    assert!(!message.contains("the health answer"), "no JSON was served in the clear: {message}");
}

/// The identity has its own directory under the library, beside the catalogue rather than
/// mixed into it, and it is the identity's only content a person could mistake for photos.
#[test]
fn the_identity_is_its_own_directory() {
    let library = Library::build("tls-identity-outside");
    let _server = Server::spawn(&library);
    let dir = library.identity_dir();
    assert!(dir.is_dir(), "the identity directory exists");
    assert_eq!(dir.file_name().and_then(|name| name.to_str()), Some("server-identity"));
    assert_eq!(
        std::fs::read_dir(&dir).expect("the identity directory reads").count(),
        2,
        "one certificate and one key, nothing else"
    );
}

/// A paired TLS client reuses its handshake across consecutive requests to the server
/// (SL-J12 S4).
#[test]
fn a_tls_client_reuses_its_handshake_across_requests() {
    let library = Library::build("tls-keep-alive");
    let server = Server::spawn(&library);
    let mut device = server.device();
    device.pair(&server.code, "phone").expect("the pairing succeeds over TLS");
    let before = device.transport().connect_count();
    assert_eq!(before, 1, "pairing opened one TLS connection");
    let _health = device.health().expect("health answers over the same TLS session");
    let _thumb = device
        .thumbnail(sortlens_core::PhotoId(1), 256)
        .expect("thumbnail answers over the same TLS session");
    assert_eq!(
        device.transport().connect_count(),
        1,
        "pair + health + thumbnail reused a single TLS handshake"
    );
}
