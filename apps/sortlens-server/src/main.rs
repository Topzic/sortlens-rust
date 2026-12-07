//! `sortlens-server`: the library, served to a paired device.
//!
//! Opt-in by construction: the process only runs when someone starts it, it binds loopback
//! unless `--bind lan` is passed explicitly (SL-J09), and a LAN bind is served over the pinned TLS
//! identity this process prints unless `--allow-plaintext-lan` says otherwise — the pairing code
//! and every bearer token would otherwise cross the network unencrypted. The first thing it
//! prints is the pairing code a device exchanges for a scoped bearer token (SL-J01/J03). The API is the
//! command registry behind an allow-list (`sortlens-remote`), not a second API, and uploads
//! are resumable and verified (SL-J04). No cloud, no account server, no telemetry.

#![forbid(unsafe_code)]

mod api;
mod http;
mod identity;
mod upload;

use api::Server;
use serde_json::json;
use sortlens_engine::Engine;
use sortlens_remote::discovery::{Announcer, Beacon, DEFAULT_NAME, PORT as DISCOVERY_PORT};
use sortlens_remote::pairing::{CODE_TTL_SECS, PairingGate};
use sortlens_remote::qr::PairingQr;
use sortlens_remote::tokens::{Permissions, TokenStore};
use std::io::IsTerminal;
use std::net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How long an idle keep-alive socket waits for the next request before the server closes it
/// (SL-J12 S4).
const KEEP_ALIVE_IDLE: Duration = Duration::from_secs(30);

/// Minimum connection worker count so four concurrent phone thumbnail sockets plus API, preview,
/// upload, and `/health` never starve each other even on small dual-core machines.
const MIN_WORKERS: usize = 8;

/// Worker pool size: `max(MIN_WORKERS, cores - 1)` so media decodes scale with cores while keeping
/// enough concurrent keep-alive slots for an active phone.
fn worker_pool_size() -> usize {
    std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(2)
        .saturating_sub(1)
        .max(MIN_WORKERS)
}

const USAGE: &str = "\
sortlens-server --library DIR [options]

Options:
  --library DIR        the library to serve (required)
  --bind loopback|lan  loopback is the default; `lan` exposes the port on every interface over
                       the pinned TLS identity this process prints
  --allow-plaintext-lan  serve a `--bind lan` link over plain HTTP instead: codes and tokens then
                       cross the network unencrypted, so never expose or forward the port to the
                       Internet
  --port N             the port to listen on (default: an ephemeral one, printed on start)
  --album DIR          where uploads land (default: <library>/inbox)
  --derivatives DIR    where encoded thumbnail derivatives are cached (default: <library>/derivatives)
  --derivatives-mb N   byte cap for the derivative cache in MiB (default: 2048)
  --tokens FILE        the token store (default: <library>/remote-tokens.json)
  --code NNNNNN        pin the pairing code (default: generated and printed)
  --pair-ttl-secs N    how long a pairing code lives (default: 600)
  --allow LIST         scopes for newly paired devices, comma-separated
                       (default: read,upload,annotate,cull). Name `delete` to let a device
                       move this library's originals to its Trash or reject folder, with the
                       receipt that restores them; grant it only to a device you mean to
                       delete from, and never on a plaintext link you expose.
  --tls                serve TLS with a self-signed identity minted beside the library, print
                       its SHA-256, and refuse clients that did not pin it (a `--bind lan` start
                       does this already)
  --announce           announce this desktop over UDP so a phone on the LAN can list it (needs
                       --bind lan); the beacon carries the name and, under TLS, the printed
                       fingerprint
  --name NAME          the name an announcement carries (default: Sortlens desktop)
  --max-upload-mb N    the upload body cap in MiB (default: 512)
  --help               this text

Routes:
  GET  /health          the connection test (no token)
  POST /pair            {code, device} -> {token, permissions}
  POST /api             {method, params} with a bearer token -> the registry's answer
  POST /upload          a resumable chunk into the album folder
  GET  /upload/<id>     how much of an upload the host already holds
  GET  /thumb/<id>/<n>  one photograph's thumbnail as WebP (or JPEG fallback), edge n pixels (16 to 2048)
";

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{USAGE}");
        return std::process::ExitCode::SUCCESS;
    }
    match run(args) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sortlens-server: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run(args: Vec<String>) -> Result<(), String> {
    let mut library: Option<PathBuf> = None;
    let mut bind_lan = false;
    let mut allow_plaintext_lan = false;
    let mut port = 0u16;
    let mut album: Option<PathBuf> = None;
    let mut derivatives: Option<PathBuf> = None;
    let mut derivatives_mb: u64 = sortlens_thumbs::derived::DEFAULT_CACHE_MB;
    let mut tokens: Option<PathBuf> = None;
    let mut code: Option<String> = None;
    let mut ttl = CODE_TTL_SECS;
    let mut grants: Option<Permissions> = None;
    let mut max_upload = 512 * 1024 * 1024;
    let mut tls = false;
    let mut announce = false;
    let mut name = DEFAULT_NAME.to_owned();

    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |what: &str| -> Result<String, String> { iter.next().cloned().ok_or_else(|| format!("{what} needs a value")) };
        match arg.as_str() {
            "--library" => library = Some(PathBuf::from(value("--library")?)),
            "--bind" => match value("--bind")?.as_str() {
                "loopback" => bind_lan = false,
                "lan" => bind_lan = true,
                other => return Err(format!("--bind is loopback or lan, not {other}")),
            },
            "--port" => port = value("--port")?.parse::<u16>().map_err(|_| "--port is a number".to_string())?,
            "--album" => album = Some(PathBuf::from(value("--album")?)),
            "--derivatives" => derivatives = Some(PathBuf::from(value("--derivatives")?)),
            "--derivatives-mb" => {
                derivatives_mb = value("--derivatives-mb")?
                    .parse::<u64>()
                    .map_err(|_| "--derivatives-mb is a number".to_string())?;
            }
            "--tokens" => tokens = Some(PathBuf::from(value("--tokens")?)),
            "--code" => {
                let pinned = value("--code")?;
                sortlens_remote::pairing::validate_pinned(&pinned).map_err(|error| error.to_string())?;
                code = Some(pinned);
            }
            "--pair-ttl-secs" => {
                ttl = value("--pair-ttl-secs")?
                    .parse::<u64>()
                    .map_err(|_| "--pair-ttl-secs is a number".to_string())?;
            }
            "--allow" => {
                let list = value("--allow")?;
                let mut parsed = Vec::new();
                for scope in list.split(',') {
                    let scope = scope.trim();
                    if scope.is_empty() {
                        continue;
                    }
                    parsed.push(
                        sortlens_remote::tokens::Permission::parse(scope)
                            .ok_or_else(|| format!("--allow knows read, upload, annotate, cull, delete — not {scope}"))?,
                    );
                }
                grants = Some(Permissions::from_list(&parsed));
            }
            "--allow-plaintext-lan" => allow_plaintext_lan = true,
            "--tls" => tls = true,
            "--announce" => announce = true,
            "--name" => name = value("--name")?,
            "--max-upload-mb" => {
                max_upload = value("--max-upload-mb")?
                    .parse::<u64>()
                    .map_err(|_| "--max-upload-mb is a number".to_string())?
                    .saturating_mul(1024 * 1024);
            }
            other => return Err(format!("unknown argument {other}; --help lists them")),
        }
    }
    let library = library.ok_or("--library DIR is required")?;
    let tokens = tokens.unwrap_or_else(|| library.join("remote-tokens.json"));
    let album = album.unwrap_or_else(|| library.join("inbox"));
    let derivatives = derivatives.unwrap_or_else(|| library.join("derivatives"));
    let derivatives_budget = derivatives_mb.saturating_mul(1024 * 1024);
    // How far this start exposes the library, decided before a catalogue is opened or a socket
    // is bound: a LAN bind serves the pinned identity unless plaintext was asked for by name.
    let exposure = deployment(bind_lan, tls, allow_plaintext_lan);

    sortlens_remote::allowlist::audit().map_err(|error| error.to_string())?;
    let engine = Engine::open(&library).map_err(|error| format!("could not open {}: {error}", library.display()))?;
    let token_store = TokenStore::load(&tokens).map_err(|error| error.to_string())?;
    let now = unix_now();
    let gate = match &code {
        Some(pinned) => PairingGate::new(pinned.clone(), now, ttl),
        None => {
            let entropy = sortlens_remote::pairing::os_entropy().map_err(|error| error.to_string())?;
            PairingGate::new(sortlens_remote::pairing::generate_code(&entropy), now, ttl)
        }
    };
    let config = api::ServerConfig {
        album: album.clone(),
        derivatives: sortlens_thumbs::derived::DerivativeCache::new(derivatives.clone(), derivatives_budget),
        // A pairing grants the browsing and cull scopes, never `delete`: removing originals from
        // this library is asked for by name with `--allow delete`, so no phone is handed it by
        // installing (SL-J11.5).
        grants: grants.unwrap_or_else(granted_by_default),
        max_upload,
        pairing_file: None,
    };
    let server = Arc::new(Server::new(engine, token_store, gate, config));

    let tls_identity = if exposure.tls {
        Some(Arc::new(identity::load_or_create(&library)?))
    } else {
        None
    };
    let host = exposure.host();
    let listener = TcpListener::bind((host, port)).map_err(|error| format!("could not bind {host}:{port}: {error}"))?;
    let port = listener.local_addr().map_err(|error| error.to_string())?.port();
    println!("sortlens-server {}", sortlens_remote::VERSION);
    println!(
        "listening {}://{host}:{port}",
        if tls_identity.is_some() { "https" } else { "http" }
    );
    if let Some(tls) = &tls_identity {
        println!("tls fingerprint {}", tls.pin());
        println!("tls identity {}", identity::directory(&library).display());
    }
    println!("{}", deployment_line(exposure));
    // The announcement is opt-in and lasts as long as the process: the value lives in this
    // scope so the beacon stops when the server does, and a failed bind is said rather than
    // silently leaving the phone unable to find a desktop the owner asked it to find.
    if announce && !exposure.lan {
        return Err("--announce needs --bind lan: a loopback start's beacon would name a port the phone cannot reach".into());
    }
    let _announcement = if announce {
        let beacon = Beacon::new(&name, port, tls_identity.as_deref().map(sortlens_remote::tls::Identity::pin))
            .map_err(|error| format!("--name cannot be announced: {error}"))?;
        let announcer = Announcer::spawn(beacon, DISCOVERY_PORT, std::time::Duration::from_secs(1))
            .map_err(|error| format!("could not announce on UDP: {error}"))?;
        println!("discovery udp {DISCOVERY_PORT} as {name}");
        Some(announcer)
    } else {
        None
    };
    println!("album {}", album.display());
    println!("derivatives {} ({derivatives_mb} MiB cap)", derivatives.display());
    println!("tokens {}", tokens.display());
    let fingerprint = tls_identity.as_ref().map(|identity| identity.pin().to_string());
    println!("pairing {}", server.pairing_code());
    // The link is the same three fields on one line the phone can open (SL-J11.8). It is printed
    // beside the code because the code is what expires: a fresh code gets a fresh link. A start
    // on a terminal prints the same link as a QR as well, so a camera can carry it across.
    if let Some(link) = pairing_link(exposure, port, fingerprint.as_deref(), &server.pairing_code()) {
        for line in pairing_lines(&link, std::io::stdout().is_terminal()) {
            println!("{line}");
        }
    }
    println!("paired devices: {}", if server_is_empty(&server) { "none yet" } else { "some" });
    use std::io::Write;
    let _ = std::io::stdout().flush();

    let workers = worker_pool_size();
    let busy = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = mpsc::channel::<TcpStream>();
    let rx = Arc::new(Mutex::new(rx));
    for slot in 0..workers {
        let rx_w = Arc::clone(&rx);
        let server_w = Arc::clone(&server);
        let tls_w = tls_identity.clone();
        let busy_w = Arc::clone(&busy);
        let _ = std::thread::Builder::new().name(format!("sortlens-http-{slot}")).spawn(move || {
            loop {
                let stream = {
                    let guard = rx_w.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    guard.recv()
                };
                let Ok(stream) = stream else { return };
                let _guard = BusyGuard::enter(&busy_w);
                serve(stream, &server_w, tls_w.as_deref(), &busy_w, workers);
            }
        });
    }

    // Background maintenance: collects completed scans, refreshes immutable `PhotoRows`, triggers
    // idle grid pre-warming, and rotates expired pairing codes even while keep-alive connections
    // stay open.
    {
        let server_p = Arc::clone(&server);
        let fp_p = fingerprint.clone();
        let _ = std::thread::Builder::new().name("sortlens-pump".into()).spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(100));
                let _ = server_p.pump_once();
                if server_p.pairing_expired(unix_now())
                    && let Ok(entropy) = sortlens_remote::pairing::os_entropy()
                {
                    let fresh = sortlens_remote::pairing::generate_code(&entropy);
                    server_p.rotate_pairing(fresh, unix_now());
                    println!("pairing {}", server_p.pairing_code());
                    if let Some(link) = pairing_link(exposure, port, fp_p.as_deref(), &server_p.pairing_code()) {
                        for line in pairing_lines(&link, std::io::stdout().is_terminal()) {
                            println!("{line}");
                        }
                    }
                    let _ = std::io::stdout().flush();
                }
            }
        });
    }

    for stream in listener.incoming() {
        let stream = match stream {
            Ok(stream) => stream,
            Err(error) => {
                eprintln!("a connection failed: {error}");
                continue;
            }
        };
        if tx.send(stream).is_err() {
            break;
        }
    }
    Ok(())
}

struct BusyGuard<'a>(&'a AtomicUsize);

impl<'a> BusyGuard<'a> {
    fn enter(counter: &'a AtomicUsize) -> Self {
        counter.fetch_add(1, Ordering::AcqRel);
        Self(counter)
    }
}

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// How far a start exposes the library: which address it binds and whether the wire is the
/// pinned TLS identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Deployment {
    lan: bool,
    tls: bool,
}

impl Deployment {
    /// The address this deployment binds.
    fn host(self) -> &'static str {
        if self.lan { "0.0.0.0" } else { "127.0.0.1" }
    }
}

/// Decide a start's exposure from its flags.
///
/// `--bind lan` is the CLI's way of serving other devices (SL-J09), and it used to mean "plaintext
/// on every interface": the pairing code, every bearer token and every upload crossed the network
/// unencrypted with nothing said about it. A LAN bind is now served over the pinned TLS identity
/// this process prints; `--allow-plaintext-lan` is the one explicit way back to plain HTTP, for an
/// owner who trusts the private network in front of it. Loopback is unchanged and is the default,
/// and an explicit `--tls` still serves a pinned identity there.
/// The scopes a pairing gets when `--allow` is not given (SL-J11.5).
///
/// Everything a browsing, culling and annotating phone needs — and nothing that removes a file
/// from this library. `delete` is opted into by name, because it is the one scope whose mistake
/// the owner cannot undo from another device: the batch is in the reject bin, but a phone granted
/// it by default would have been handed it by installing.
fn granted_by_default() -> Permissions {
    let paired = [
        sortlens_remote::tokens::Permission::Read,
        sortlens_remote::tokens::Permission::Upload,
        sortlens_remote::tokens::Permission::Annotate,
        sortlens_remote::tokens::Permission::Cull,
    ];
    Permissions::from_list(&paired)
}

fn deployment(bind_lan: bool, tls: bool, allow_plaintext_lan: bool) -> Deployment {
    Deployment {
        lan: bind_lan,
        tls: tls || (bind_lan && !allow_plaintext_lan),
    }
}

/// What this start exposes, on one line, so the limit is read rather than assumed. A phone
/// can find a start that passed `--announce`, and otherwise types the printed address (and
/// fingerprint) by hand.
fn deployment_line(exposure: Deployment) -> &'static str {
    match (exposure.lan, exposure.tls) {
        (false, _) => "deployment loopback only; nothing on the network can reach this library",
        (true, true) => {
            "deployment your LAN only, over the pinned TLS identity printed above; the phone finds this \
desktop when it is started with --announce, or types this address and fingerprint, and the port must never be forwarded \
or exposed to the Internet"
        }
        (true, false) => {
            "deployment your LAN only, over plaintext HTTP at your request; the pairing code and bearer tokens \
cross the network unencrypted, so trust only a private network and never forward or expose this port to the Internet"
        }
    }
}

/// The pairing link this start offers, when it can name an address a phone reaches.
///
/// The fields are the settings screen's — address, port, certificate, code — on the one line a
/// phone opens. A LAN bind names every interface, so the address has to be learned; a plaintext
/// LAN start has no certificate to pin and `PairingLink::new` refuses it here, so no link is ever
/// printed that would send a code across an unproven wire.
fn pairing_link(exposure: Deployment, port: u16, fingerprint: Option<&str>, code: &str) -> Option<String> {
    let host = if exposure.lan { lan_address()? } else { "127.0.0.1".to_string() };
    let link = sortlens_remote::link::PairingLink::new(&host, port, fingerprint.unwrap_or(""), code).ok()?;
    Some(link.to_uri())
}

/// The lines a start prints for a pairing link: the line itself, then — only when the output is
/// a terminal — the same link as a QR a camera can open (SL-J11.8).
///
/// The picture is black on white and states its own colours, so it reads on either terminal
/// theme; a redirected start writes only the parseable line, and a link too large for a symbol
/// keeps its line rather than printing half a code.
fn pairing_lines(link: &str, painted: bool) -> Vec<String> {
    let mut lines = vec![format!("pairing-link {link}")];
    if let (true, Some(qr)) = (painted, PairingQr::of_link(link)) {
        lines.extend(qr.terminal_lines());
    }
    lines
}

/// The IPv4 address this machine would leave its network from, or none when it has no route.
///
/// `connect` on a UDP socket asks the routing table for the source address and sends nothing; the
/// destination is TEST-NET-1 (RFC 5737), which is documentation, not a host.
fn lan_address() -> Option<String> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    let address = socket.local_addr().ok()?.ip();
    if address.is_loopback() || address.is_unspecified() {
        None
    } else {
        Some(address.to_string())
    }
}

/// Answer one accepted connection, keeping it open across HTTP/1.1 requests until the client
/// closes, asks for `Connection: close`, goes idle past [`KEEP_ALIVE_IDLE`], or the worker pool
/// is saturated (SL-J12 S4). A failed TLS handshake never reaches the HTTP parser.
fn serve(stream: TcpStream, server: &Server, tls: Option<&sortlens_remote::tls::Identity>, busy: &AtomicUsize, workers: usize) {
    let _ = stream.set_read_timeout(Some(KEEP_ALIVE_IDLE));
    let _ = stream.set_write_timeout(Some(KEEP_ALIVE_IDLE));
    match tls {
        Some(identity) => match identity.accept(stream) {
            Ok(mut stream) => {
                // Complete the handshake before the HTTP parser sees a byte: a client that did
                // not pin this host is refused here, with its own line, not as a broken request.
                if let Err(error) = stream.conn.complete_io(&mut stream.sock) {
                    eprintln!("a TLS handshake failed: {error}");
                    return;
                }
                answer(&mut stream, server, busy, workers);
                stream.conn.send_close_notify();
                let _ = std::io::Write::flush(&mut stream);
            }
            Err(error) => eprintln!("a TLS connection could not start: {error}"),
        },
        None => {
            let mut stream = stream;
            answer(&mut stream, server, busy, workers);
        }
    }
}

/// Serve consecutive HTTP/1.1 requests on one stream until closed, idle timeout, or error.
fn answer<S: std::io::Read + std::io::Write>(stream: &mut S, server: &Server, busy: &AtomicUsize, workers: usize) {
    loop {
        match http::read_request(stream, server.max_upload) {
            Ok(request) => {
                // Shed keep-alive if every worker slot is currently occupied so an idle socket
                // cannot starve new arrivals in the accept queue.
                let keep_alive = request.keep_alive() && busy.load(Ordering::Acquire) < workers;
                let mut response = server.handle(&request, unix_now());
                if response.write_to_keep_alive(stream, keep_alive).is_err() || !keep_alive {
                    return;
                }
            }
            Err(http::ReadError::Bad(reason)) => {
                let mut response = http::Response::json(400, json!({ "ok": false, "error": reason }));
                let _ = response.write_to_keep_alive(stream, false);
                return;
            }
            Err(http::ReadError::TooLarge) => {
                let mut response = http::Response::json(413, json!({ "ok": false, "error": "the head or body is past the limit" }));
                let _ = response.write_to_keep_alive(stream, false);
                return;
            }
            Err(http::ReadError::Closed) => return,
            Err(http::ReadError::Io(error)) => {
                eprintln!("a socket failed: {error}");
                return;
            }
        }
    }
}

fn server_is_empty(server: &Server) -> bool {
    server.paired_devices() == 0
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::{USAGE, deployment, deployment_line, pairing_lines, pairing_link};

    #[test]
    fn a_lan_bind_serves_pinned_tls_unless_plaintext_is_asked_for_by_name() {
        let loopback = deployment(false, false, false);
        assert_eq!((loopback.lan, loopback.tls), (false, false), "loopback is unchanged");
        assert_eq!(loopback.host(), "127.0.0.1");

        let implied = deployment(true, false, false);
        assert!(implied.lan, "a LAN bind still serves the LAN");
        assert!(implied.tls, "and it serves the pinned identity without being asked");
        assert_eq!(implied.host(), "0.0.0.0");

        let asked = deployment(true, false, true);
        assert_eq!((asked.lan, asked.tls), (true, false), "the opt-in is the one plaintext route");
        assert_eq!(asked.host(), "0.0.0.0");

        let both = deployment(true, true, true);
        assert!(both.tls, "an explicit --tls wins over the plaintext opt-in");

        let loopback_tls = deployment(false, true, false);
        assert_eq!(
            (loopback_tls.lan, loopback_tls.tls),
            (false, true),
            "TLS on loopback is still loopback"
        );
        assert_eq!(loopback_tls.host(), "127.0.0.1");
    }

    #[test]
    fn the_deployment_line_states_what_a_start_exposes() {
        let loopback = deployment_line(deployment(false, false, false));
        assert!(loopback.contains("loopback only") && loopback.contains("network"), "{loopback}");
        let pinned = deployment_line(deployment(true, false, false));
        assert!(pinned.contains("pinned TLS") && pinned.contains("Internet"), "{pinned}");
        assert!(
            !pinned.contains("plaintext"),
            "the pinned line does not claim a plaintext wire: {pinned}"
        );
        let plaintext = deployment_line(deployment(true, false, true));
        assert!(plaintext.contains("plaintext") && plaintext.contains("Internet"), "{plaintext}");
        assert!(
            plaintext.contains("unencrypted"),
            "the plaintext line says what crosses it: {plaintext}"
        );
    }

    /// The line a start prints is the line the phone reads back: the host it can dial, the port it
    /// serves, the certificate the wire pins and the code that is live right now. A plaintext LAN
    /// start, which has no certificate, prints no link at all.
    #[test]
    fn a_start_prints_a_link_the_phone_reads_back() {
        let fingerprint = format!("sha256:{}", "ab".repeat(32));
        let uri = pairing_link(deployment(false, true, false), 52_114, Some(fingerprint.as_str()), "448821").expect("a loopback link");
        let link = sortlens_remote::link::PairingLink::from_uri(&uri).expect("its own printed line");
        assert_eq!(link.host(), "127.0.0.1");
        assert_eq!(link.port(), 52_114);
        assert_eq!(link.fingerprint(), fingerprint);
        assert_eq!(link.code(), "448821");
        assert!(
            pairing_link(deployment(false, false, false), 1, None, "448821").is_some(),
            "the plain loopback link needs no certificate"
        );
        assert_eq!(
            pairing_link(deployment(true, false, true), 1, None, "448821"),
            None,
            "a plaintext LAN start has no certificate to pin, so it prints no link"
        );
    }

    /// The QR is the link again, for a camera: a terminal gets the same line it always got and
    /// the picture under it, a redirected start gets only the line, and a payload too large for a
    /// symbol still gets its line rather than a broken picture.
    #[test]
    fn a_terminal_start_paints_the_pairing_link_as_a_qr() {
        let link = "sortlens://pair?host=127.0.0.1&port=52114&code=448821";
        let painted = pairing_lines(link, true);
        assert_eq!(painted.first().map(String::as_str), Some(format!("pairing-link {link}").as_str()));
        assert!(painted.len() > 1, "the picture follows its line: {painted:?}");
        assert!(
            painted[1..].iter().all(|line| line.starts_with("\x1b[30;47m")),
            "every printed row is black on white"
        );
        assert_eq!(
            pairing_lines(link, false),
            vec![format!("pairing-link {link}")],
            "a redirected start gets the line it can parse and no escape codes"
        );
        let long = format!("sortlens://pair?host=127.0.0.1&code={}", "9".repeat(5_000));
        assert_eq!(
            pairing_lines(&long, true),
            vec![format!("pairing-link {long}")],
            "a payload no symbol holds is not a half picture"
        );
    }

    #[test]
    fn the_usage_names_the_plaintext_opt_in_and_the_deployment_limit() {
        assert!(USAGE.contains("--allow-plaintext-lan"), "the usage lists the opt-in: {USAGE}");
        assert!(USAGE.contains("--tls"), "the usage names the pinned identity: {USAGE}");
        assert!(USAGE.contains("never expose"), "the usage states the deployment limit: {USAGE}");
    }
}
