//! The device side of the remote protocol (SL-J02): what a paired client speaks, in one place.
//!
//! The rule is the same one `docs/ARCHITECTURE.md` §10 gives the server: one protocol, not a
//! second one. Pairing, the `/api` registry calls, the resumable chunked `/upload`, and the
//! keep-or-remove decision the client applies once the server acks (SL-J05) live here, so the
//! phone app and the native tests cannot drift from what `apps/sortlens-server` answers. The HTTP
//! face is a [`Transport`], so the tests run the real server over TCP while the app's own
//! transport backs the same protocol — the wire format is the crate's, not the transport's.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt;
use std::io::Write as _;
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::tls::TlsTransport;

/// Chunk size used when streaming download bodies from a socket to disk (SL-J12 S7a).
pub const DOWNLOAD_STREAM_CHUNK: usize = 64 * 1024;
/// Maximum automatic mid-stream resume attempts after forward progress on transient drop.
const DOWNLOAD_MAX_RESUMES: usize = 3;

/// The most photographs one `library.page` call may carry. The engine holds no ceiling of its
/// own, so the client that carries a page over a network is the one that bounds it (M8).
pub const MAX_PAGE: usize = 512;

/// The most stars a photograph may carry, the desktop engine's own ceiling (M9).
pub const MAX_STARS: u8 = 5;

/// The most content keys one `library.keys` call may carry (SL-J11.6). A selection larger than
/// this is asked in batches; the wire answers one list, so the client unions them.
pub const MAX_KEYS: usize = 4096;

/// The photographs one `library.snapshot` page carries (SL-J11.4). A larger library is read in
/// windows this size, so no single answer has to hold the whole catalogue.
pub const SNAPSHOT_PAGE: usize = 256;

/// The most pages one snapshot read follows. A wire that repeats a cursor is refused rather than
/// followed for ever; at `SNAPSHOT_PAGE` this covers more than a million photographs.
pub const MAX_SNAPSHOT_PAGES: usize = 4096;

/// Why a client call failed.
#[derive(Debug)]
pub enum ClientError {
    /// The server answered with a status the call does not accept, and said why.
    Server { status: u16, message: String },
    /// The transport could not reach the server at all.
    Connection(String),
    /// The address was a name this phone could not resolve on the network it is on (M8). It is
    /// its own answer, not a connection refusal: a person can fix a missing name, and a desktop
    /// reached from a second network by name is exactly what a typed LAN address cannot cover.
    Address {
        /// The host half of the address, without its port.
        host: String,
    },
    /// The server presented a certificate this device did not pin (M8), so the connection was
    /// ended before any request carried the bearer token. The digests say who answered.
    Identity {
        /// The digest the device kept, as `sha256:<hex>`.
        pinned: String,
        /// The digest the server presented, as `sha256:<hex>`.
        seen: String,
        /// rustls's own account of the ended handshake.
        reason: String,
    },
    /// The link to another machine would be plain HTTP (SL-J11.8). No fingerprint was pinned, so
    /// nothing would prove the computer, and a pairing code or a bearer token rides every call.
    Plaintext {
        /// The host half of the address, without its port.
        host: String,
    },
    /// The caller tripped its cooperative [`Abort`] handle (SL-J12 S7a).
    Cancelled,
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Server { status, message } => write!(f, "the server answered {status}: {message}"),
            Self::Connection(reason) => write!(f, "could not reach the server: {reason}"),
            Self::Address { host } => write!(f, "the desktop's name \u{201c}{host}\u{201d} could not be found on this network"),
            Self::Identity { pinned, seen, reason } => write!(
                f,
                "the server's identity is not the pinned one: pinned {pinned}, saw {seen} ({reason})"
            ),
            Self::Plaintext { host } => write!(
                f,
                "refusing an unencrypted link to \u{201c}{host}\u{201d}: pin its fingerprint, or reach it on this machine"
            ),
            Self::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for ClientError {}

/// Status line and parsed headers received before a streaming response body begins (SL-J12 S7a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamHead {
    /// HTTP status code (e.g. `200`, `206`, `416`).
    pub status: u16,
    /// Parsed `Content-Length` header, if present.
    pub content_length: Option<u64>,
    /// Raw `Content-Range` header value, if present.
    pub content_range: Option<String>,
    /// Raw `Content-Type` header value, if present.
    pub content_type: Option<String>,
    /// All response headers with lowercased names.
    pub headers: Vec<(String, String)>,
}

/// Progress reported as a resumable download writes chunks to disk (SL-J12 S7a).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownloadProgress {
    /// Total bytes written to the partial file so far, including any resumed prefix.
    pub received: u64,
    /// Full file length in bytes, if known from `Content-Range` or `Content-Length`.
    pub total: Option<u64>,
}

/// Outcome of a completed resumable download (SL-J12 S7a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Downloaded {
    /// Final file length in bytes on disk.
    pub bytes: u64,
    /// `Content-Type` answered by the server, if present.
    pub content_type: Option<String>,
    /// Whether this download resumed from an existing `.part` file via `206 Partial Content`.
    pub resumed: bool,
}

/// The sibling `.part` path a resumable download writes into before atomic rename onto `dest`.
#[must_use]
pub fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_os_string();
    name.push(".part");
    PathBuf::from(name)
}

/// Streaming receiver for [`Transport::request_stream`] (SL-J12 S7a).
pub trait StreamConsumer {
    /// Called once when the HTTP response status line and headers arrive.
    fn on_head(&mut self, head: &StreamHead) -> Result<(), ClientError>;
    /// Called for each non-empty body chunk arriving from the wire.
    fn on_chunk(&mut self, chunk: &[u8]) -> Result<(), ClientError>;
}

/// The HTTP face a client speaks through.
pub trait Transport {
    /// One request, one answer.
    fn request(&mut self, method: &str, path: &str, headers: &[(String, String)], body: &[u8]) -> Result<Response, ClientError>;

    /// Send one request and deliver response headers and body chunks directly to `consumer`
    /// without buffering the whole payload in memory (SL-J12 S7a).
    fn request_stream(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
        consumer: &mut dyn StreamConsumer,
    ) -> Result<StreamHead, ClientError> {
        let response = self.request(method, path, headers, body)?;
        let head = StreamHead {
            status: response.status,
            content_length: Some(response.body.len() as u64),
            content_range: None,
            content_type: None,
            headers: Vec::new(),
        };
        consumer.on_head(&head)?;
        if !response.body.is_empty() {
            consumer.on_chunk(&response.body)?;
        }
        Ok(head)
    }

    /// Update or clear the cooperative abort handle on transports that own sockets (SL-J12 S7a).
    fn set_abort(&mut self, _abort: Option<Abort>) {}
}

/// One fully built request: the transport's only job is to send it and bring the answer back.
///
/// The protocol is the crate's, not the transport's: every client builds its calls with these
/// functions, so a phone cannot drift from what the native tests and the two-process harness
/// prove.
#[derive(Debug, Clone)]
pub struct Request {
    /// The HTTP method.
    pub method: String,
    /// The path, any query already encoded.
    pub path: String,
    /// The request headers, in the order the call built them.
    pub headers: Vec<(String, String)>,
    /// The request body; empty on the GETs.
    pub body: Vec<u8>,
}

/// `GET /health`: the connection test takes no token, by design (SL-J07).
#[must_use]
pub fn health_request() -> Request {
    Request {
        method: "GET".to_string(),
        path: "/health".to_string(),
        headers: Vec::new(),
        body: Vec::new(),
    }
}

/// Interpret the answer to [`health_request`].
pub fn health_answer(response: Response) -> Result<Value, ClientError> {
    let body = response.json()?;
    if response.status == 200 && body.get("ok").and_then(Value::as_bool) == Some(true) {
        Ok(body)
    } else {
        Err(ClientError::Server {
            status: response.status,
            message: "the health answer did not say ok".to_string(),
        })
    }
}

/// What pairing left the client holding: the token every later call carries, and the device
/// name the server recorded.
#[derive(Debug, Clone)]
pub struct Pairing {
    /// The scoped bearer token. The code is a human carrier and is never kept.
    pub token: String,
    /// The device name the server recorded for this client.
    pub device: Option<String>,
}

/// `POST /pair`: trade a pairing code for a scoped token.
#[must_use]
pub fn pair_request(code: &str, device: &str) -> Request {
    pair_request_with_install(code, device, "")
}

/// `POST /pair` from an app installation. A non-empty `install` tells the server which
/// installation is pairing, so it can revoke the token that installation used before; an empty
/// one keeps the plain request, and the field is omitted rather than sent as a blank string.
#[must_use]
pub fn pair_request_with_install(code: &str, device: &str, install: &str) -> Request {
    let mut body = json!({ "code": code, "device": device });
    if !install.is_empty() {
        body["install"] = json!(install);
    }
    Request {
        method: "POST".to_string(),
        path: "/pair".to_string(),
        headers: vec![("Content-Type".to_string(), "application/json".to_string())],
        body: body.to_string().into_bytes(),
    }
}

/// Interpret the answer to [`pair_request`].
pub fn pair_answer(response: Response) -> Result<Pairing, ClientError> {
    let body = response.json()?;
    if response.status != 200 {
        return Err(server_error(response.status, &body));
    }
    let token = body.get("token").and_then(Value::as_str).unwrap_or("");
    if token.is_empty() {
        return Err(ClientError::Server {
            status: 200,
            message: "the pairing answer carried no token".to_string(),
        });
    }
    Ok(Pairing {
        token: token.to_string(),
        device: body.get("device").and_then(Value::as_str).map(str::to_string),
    })
}

/// `POST /revoke`: hand this device's own token back so the desktop stops accepting it
/// (SL-J11.8's revocation). The bearer names the row to remove; nothing in the body can name
/// another device's token.
#[must_use]
pub fn revoke_request(token: &str) -> Request {
    Request {
        method: "POST".to_string(),
        path: "/revoke".to_string(),
        headers: vec![("Authorization".to_string(), format!("Bearer {token}"))],
        body: Vec::new(),
    }
}

/// Interpret the answer to [`revoke_request`]: only a 200 that says the row is gone counts.
pub fn revoke_answer(response: Response) -> Result<(), ClientError> {
    let body = response.json()?;
    if response.status == 200 && body.get("revoked").and_then(Value::as_bool) == Some(true) {
        Ok(())
    } else {
        Err(server_error(response.status, &body))
    }
}

/// `POST /api`: one registry command through the allow-list, under the paired token's scopes.
#[must_use]
pub fn call_request(token: &str, method: &str, params: &Value) -> Request {
    Request {
        method: "POST".to_string(),
        path: "/api".to_string(),
        headers: vec![
            ("Authorization".to_string(), format!("Bearer {token}")),
            ("Content-Type".to_string(), "application/json".to_string()),
        ],
        body: json!({ "method": method, "params": params }).to_string().into_bytes(),
    }
}

/// Interpret the answer to [`call_request`]: the registry's result on success, the server's
/// own reason on a refusal.
pub fn call_answer(response: Response) -> Result<Value, ClientError> {
    let body = response.json()?;
    if response.status == 200 && body.get("ok").and_then(Value::as_bool) == Some(true) {
        Ok(body.get("result").cloned().unwrap_or(Value::Null))
    } else {
        Err(server_error(response.status, &body))
    }
}

/// The keys a `library.keys` answer says the desktop's library holds.
///
/// A row the answer cannot read is a refusal, not a key that silently vanishes: a key read as
/// "not held" would upload a file the computer already has.
pub fn held_keys_from_result(result: &Value) -> Result<Vec<u64>, ClientError> {
    let held = result.get("held").and_then(Value::as_array).ok_or_else(|| ClientError::Server {
        status: 200,
        message: "the keys answer carried no held list".to_string(),
    })?;
    let mut keys = Vec::with_capacity(held.len());
    for row in held {
        keys.push(row.as_u64().ok_or_else(|| ClientError::Server {
            status: 200,
            message: "the keys answer carried a key that is not a whole number".to_string(),
        })?);
    }
    Ok(keys)
}

/// What one `library.snapshot` answer carries (SL-J11.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SnapshotAnswer {
    /// The whole library, and the sequence it was taken at.
    Full {
        /// The state a client opens with [`sortlens_engine::Engine::open_memory`].
        snapshot: String,
        /// The library's log sequence when the snapshot was taken.
        seq: u64,
    },
    /// The library is still the edition the caller's `since` named: nothing to send.
    Same {
        /// The sequence the answer compared and found unchanged.
        seq: u64,
    },
}

/// The answer inside a `library.snapshot` result: the whole state, or the sequence the caller
/// already holds.
///
/// A desktop built before the sequence was answered sends neither `unchanged` nor `seq`; its
/// snapshot is still a full answer at sequence zero, which every later ask reads as "no edition
/// known" and asks for in full again.
pub fn snapshot_answer_from_result(result: &Value) -> Result<SnapshotAnswer, ClientError> {
    let seq = result.get("seq").and_then(Value::as_u64).unwrap_or(0);
    if result.get("unchanged").and_then(Value::as_bool) == Some(true) {
        return Ok(SnapshotAnswer::Same { seq });
    }
    Ok(SnapshotAnswer::Full {
        snapshot: snapshot_from_result(result)?,
        seq,
    })
}

/// The snapshot string inside a `library.snapshot` result — the state a client opens
/// with [`sortlens_engine::Engine::open_memory`] and saves back between sessions.
pub fn snapshot_from_result(result: &Value) -> Result<String, ClientError> {
    result
        .get("snapshot")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| ClientError::Server {
            status: 200,
            message: "the snapshot answer carried no snapshot".to_string(),
        })
}

/// `GET /thumb/<id>/<edge>` under the paired token's `read` scope.
#[must_use]
pub fn thumbnail_request(token: &str, id: sortlens_core::PhotoId, edge: u32) -> Request {
    Request {
        method: "GET".to_string(),
        path: format!("/thumb/{}/{}", id, edge),
        headers: vec![
            ("Authorization".to_string(), format!("Bearer {token}")),
            ("Accept".to_string(), "image/webp".to_string()),
        ],
        body: Vec::new(),
    }
}

/// Whether `bytes` begins with the magic header of a supported thumbnail wire image (WebP, JPEG,
/// or legacy PNG from older servers). Never matches camera raw containers or JSON refusals.
fn is_thumbnail_image(bytes: &[u8]) -> bool {
    let is_webp = bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP";
    let is_jpeg = bytes.starts_with(&[0xFF, 0xD8, 0xFF]);
    let is_png = bytes.starts_with(b"\x89PNG");
    is_webp || is_jpeg || is_png
}

/// Interpret the answer to [`thumbnail_request`]: WebP, JPEG or legacy PNG bytes returned
/// untouched — the bytes are what `sortlens_thumbs::decode_image` decodes — and every refusal
/// (JSON error or unexpected non-image / raw payload) as a typed error.
pub fn thumbnail_answer(response: Response) -> Result<Vec<u8>, ClientError> {
    if response.status == 200 && is_thumbnail_image(&response.body) {
        return Ok(response.body);
    }
    if let Ok(body) = response.json() {
        return Err(server_error(response.status, &body));
    }
    Err(ClientError::Server {
        status: response.status,
        message: "the thumbnail answer was not a supported image".to_string(),
    })
}

/// `GET /original/<id>` under the paired token's `read` scope: one photograph's own file,
/// for a copy between sources (SL-J11.7), where a thumbnail's edge is not the bytes.
#[must_use]
pub fn original_request(token: &str, id: sortlens_core::PhotoId) -> Request {
    Request {
        method: "GET".to_string(),
        path: format!("/original/{id}"),
        headers: vec![("Authorization".to_string(), format!("Bearer {token}"))],
        body: Vec::new(),
    }
}

/// Interpret the answer to [`original_request`]: the file's bytes untouched, and every
/// refusal — which the server answers in JSON, whatever the success body was — as a typed error.
pub fn original_answer(response: Response) -> Result<Vec<u8>, ClientError> {
    if response.status == 200 {
        return Ok(response.body);
    }
    Err(server_error(response.status, &response.json()?))
}

/// Which of the three share choices a rendition entry describes (SL-J12 S7b).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenditionKind {
    /// Original raw or source file from `/original/<id>`.
    Original,
    /// Full-quality JPEG derivative from `/rendition/<id>/<edge>?format=jpeg&q=<q>`.
    FullJpeg,
    /// Reduced JPEG derivative from `/rendition/<id>/<edge>?format=jpeg&q=<q>`.
    ReducedJpeg,
}

/// One shareable rendition option answered by `GET /rendition/<id>/sizes` (SL-J12 S7b).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenditionChoice {
    pub kind: RenditionKind,
    /// Human-facing format label (e.g. `"DNG"`, `"CR3"`, `"JPEG"`).
    pub format: String,
    /// Lowercase file extension without leading dot (e.g. `"dng"`, `"cr3"`, `"jpg"`).
    pub extension: String,
    /// HTTP MIME type (e.g. `"image/x-adobe-dng"`, `"image/jpeg"`).
    pub mime: String,
    /// Pixel width of this rendition.
    pub width: u32,
    /// Pixel height of this rendition.
    pub height: u32,
    /// Exact size in bytes.
    pub bytes: u64,
    /// Long-edge bound for `/rendition/<id>/<edge>` (`None` for [`RenditionKind::Original`]).
    pub edge: Option<u32>,
    /// Encoder quality (`1..=100`) for `/rendition/<id>/<edge>` (`None` for [`RenditionKind::Original`]).
    pub quality: Option<u8>,
}

/// The three share choices for one remote photograph (`GET /rendition/<id>/sizes`, SL-J12 S7b).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenditionSizes {
    pub id: sortlens_core::PhotoId,
    pub name: String,
    pub choices: Vec<RenditionChoice>,
}

/// `GET /rendition/<id>/sizes` under the paired token's `read` scope (SL-J12 S7b).
#[must_use]
pub fn rendition_sizes_request(token: &str, id: sortlens_core::PhotoId) -> Request {
    Request {
        method: "GET".to_string(),
        path: format!("/rendition/{id}/sizes"),
        headers: vec![("Authorization".to_string(), format!("Bearer {token}"))],
        body: Vec::new(),
    }
}

/// Interpret the answer to [`rendition_sizes_request`].
pub fn rendition_sizes_answer(response: Response) -> Result<RenditionSizes, ClientError> {
    let body = response.json()?;
    if response.status != 200 || body.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err(server_error(response.status, &body));
    }
    let id_value = body.get("id").and_then(Value::as_u64).ok_or_else(|| ClientError::Server {
        status: 200,
        message: "the rendition sizes answer carried no photo id".to_string(),
    })?;
    let name = body.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    let choices_val = body.get("choices").cloned().ok_or_else(|| ClientError::Server {
        status: 200,
        message: "the rendition sizes answer carried no choices".to_string(),
    })?;
    let choices: Vec<RenditionChoice> = serde_json::from_value(choices_val).map_err(|error| ClientError::Server {
        status: 200,
        message: format!("invalid rendition choices: {error}"),
    })?;
    Ok(RenditionSizes {
        id: sortlens_core::PhotoId(id_value),
        name,
        choices,
    })
}

/// `GET /rendition/<id>/<edge>?format=jpeg&q=<quality>` under the paired token's `read` scope.
#[must_use]
pub fn rendition_request(token: &str, id: sortlens_core::PhotoId, edge: u32, quality: u8) -> Request {
    let q = quality.clamp(1, 100);
    Request {
        method: "GET".to_string(),
        path: format!("/rendition/{id}/{edge}?format=jpeg&q={q}"),
        headers: vec![("Authorization".to_string(), format!("Bearer {token}"))],
        body: Vec::new(),
    }
}

/// Interpret the answer to [`rendition_request`].
pub fn rendition_answer(response: Response) -> Result<Vec<u8>, ClientError> {
    if response.status == 200 {
        return Ok(response.body);
    }
    Err(server_error(response.status, &response.json()?))
}

/// A response, split the way a client needs it.
#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Response {
    /// The body parsed as JSON, or a server error naming the status.
    pub fn json(&self) -> Result<Value, ClientError> {
        serde_json::from_slice(&self.body).map_err(|_| ClientError::Server {
            status: self.status,
            message: "the answer was not JSON".to_string(),
        })
    }
}

/// Connect to `addr`, trying every address the system returns for a host name.
///
/// A desktop reached from a second network is usually *named* — a MagicDNS name in a tailnet,
/// a `.local` name on a LAN — and one name may carry several addresses (IPv6 and IPv4, or a
/// round-robin record). The first address that accepts within `timeout` wins, so a name that
/// caches one stale address beside a live one still reaches the desktop instead of failing on
/// the stale one alone. A name the system cannot resolve is its own answer
/// ([`ClientError::Address`]), not a connection refusal: the person can fix a missing name.
pub fn connect(addr: &str, timeout: Duration) -> Result<TcpStream, ClientError> {
    let candidates = addr.to_socket_addrs().map_err(|_| ClientError::Address { host: host_of(addr) })?;
    let mut last = None;
    for candidate in candidates {
        match TcpStream::connect_timeout(&candidate, timeout) {
            Ok(stream) => return Ok(stream),
            Err(error) => last = Some(error),
        }
    }
    Err(ClientError::Connection(
        last.map_or_else(|| format!("{addr} named no address"), |error| error.to_string()),
    ))
}

/// The host half of `host:port`, for the sentence a failed name lookup earns. The app always
/// builds the address as a host and a port; a bare IPv6 literal is left whole rather than
/// split at one of its own colons.
fn host_of(addr: &str) -> String {
    match addr.rsplit_once(':') {
        Some((host, port)) if !host.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => {
            host.trim_start_matches('[').trim_end_matches(']').to_string()
        }
        _ => addr.to_string(),
    }
}

/// Whether `host` names this machine: a loopback literal (`127.0.0.1`, `::1`) or `localhost`.
///
/// This is the one address allowed to speak the plain HTTP wire (SL-J11.8). Every call on that
/// wire carries the pairing code or the bearer token, so anywhere else the wire must be pinned
/// TLS; a name is never taken as this machine without saying so, because a name resolves to
/// whatever the network answers.
#[must_use]
pub fn is_local_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<std::net::Ipv4Addr>().is_ok_and(|address| address.is_loopback())
        || host.parse::<std::net::Ipv6Addr>().is_ok_and(|address| address.is_loopback())
}

/// Whether `addr` (`host:port`) names this machine, the one address a plain wire may reach.
fn is_local(addr: &str) -> bool {
    is_local_host(&host_of(addr))
}

/// Cooperative cancel/abort handle for an in-flight socket (SL-J12 S3).
///
/// Calling [`Abort::trip`] marks the handle cancelled, shuts down any active TCP socket attached
/// to it (waking a blocked read without waiting for the response body), and notifies registered
/// condvar waiters.
#[derive(Clone, Default)]
pub struct Abort {
    inner: Arc<(Mutex<AbortInner>, Condvar)>,
}

#[derive(Default)]
struct AbortInner {
    tripped: bool,
    stream: Option<TcpStream>,
    wakers: Vec<Arc<Condvar>>,
}

impl Abort {
    /// Create an un-tripped abort handle.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether [`Abort::trip`] has been called.
    #[must_use]
    pub fn is_tripped(&self) -> bool {
        self.inner.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).tripped
    }

    /// Mark this handle cancelled, shut down any attached socket, and wake all waiters.
    pub fn trip(&self) {
        let (stream, wakers) = {
            let mut inner = self.inner.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            inner.tripped = true;
            (inner.stream.take(), std::mem::take(&mut inner.wakers))
        };
        if let Some(stream) = stream {
            let _ = stream.shutdown(Shutdown::Both);
        }
        self.inner.1.notify_all();
        for cv in wakers {
            cv.notify_all();
        }
    }

    /// Register a [`Condvar`] to be notified when [`Abort::trip`] runs.
    /// If already tripped, notifies `cv` immediately.
    pub fn notify_on_trip(&self, cv: Arc<Condvar>) {
        let tripped = {
            let mut inner = self.inner.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if inner.tripped {
                true
            } else {
                inner.wakers.push(Arc::clone(&cv));
                false
            }
        };
        if tripped {
            cv.notify_all();
        }
    }

    /// Attach a connected socket so [`Abort::trip`] can shut it down immediately.
    /// Returns `false` (and shuts `stream` down) if already tripped.
    pub(crate) fn attach(&self, stream: &TcpStream) -> bool {
        let mut inner = self.inner.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if inner.tripped {
            drop(inner);
            let _ = stream.shutdown(Shutdown::Both);
            return false;
        }
        inner.stream = stream.try_clone().ok();
        true
    }

    /// Detach any stored socket after the request completes.
    pub(crate) fn clear(&self) {
        let mut inner = self.inner.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.stream = None;
    }
}

/// How long an idle pooled socket stays open before the client drops it and connects fresh
/// (SL-J12 S4).
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(30);

/// Maximum HTTP response header size accepted from the server.
const MAX_RESPONSE_HEAD: usize = 64 * 1024;

struct PooledTcp {
    stream: TcpStream,
    last_used: Instant,
}

/// The native transport: a persistent HTTP/1.1 keep-alive TCP connection over `std::net` only,
/// with an idle timeout and a single automatic reconnect on a clean server EOF (SL-J12 S4).
pub struct TcpTransport {
    addr: String,
    timeout: Duration,
    idle_timeout: Duration,
    abort: Option<Abort>,
    pooled: Option<PooledTcp>,
    connects: u64,
}

impl TcpTransport {
    /// Speak to the server at `host:port` — the address its `listening` line announced.
    pub fn new(addr: impl Into<String>) -> Self {
        Self {
            addr: addr.into(),
            timeout: Duration::from_secs(15),
            idle_timeout: IDLE_TIMEOUT,
            abort: None,
            pooled: None,
            connects: 0,
        }
    }

    /// Override how long an idle pooled connection is kept before reconnecting fresh.
    #[must_use]
    pub fn with_idle_timeout(mut self, idle_timeout: Duration) -> Self {
        self.idle_timeout = idle_timeout;
        self
    }

    /// Attach a cooperative abort handle so a cancelled request closes its socket immediately.
    #[must_use]
    pub fn with_abort(mut self, abort: Abort) -> Self {
        self.abort = Some(abort);
        self
    }

    /// Replace or clear the cooperative abort handle on a persistent transport without dropping
    /// its pooled socket.
    pub fn set_abort(&mut self, abort: Option<Abort>) {
        self.abort = abort;
    }

    /// How many TCP connections this transport has opened (for keep-alive reuse diagnostics/tests).
    #[must_use]
    pub fn connect_count(&self) -> u64 {
        self.connects
    }

    fn take_live_pooled(&mut self) -> Option<TcpStream> {
        let pooled = self.pooled.take()?;
        if pooled.last_used.elapsed() >= self.idle_timeout {
            return None;
        }
        if !socket_still_open(&pooled.stream) {
            return None;
        }
        Some(pooled.stream)
    }

    fn exchange_on(
        &mut self,
        mut stream: TcpStream,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<Response, ExchangeError> {
        if let Some(abort) = &self.abort
            && !abort.attach(&stream)
        {
            return Err(ExchangeError::Connection("cancelled".to_string()));
        }
        let outcome = exchange_keep_alive(&mut stream, method, path, headers, body);
        if let Some(abort) = &self.abort {
            abort.clear();
        }
        match outcome {
            Ok(reply) => {
                if reply.keep_alive && !self.abort.as_ref().is_some_and(Abort::is_tripped) {
                    self.pooled = Some(PooledTcp {
                        stream,
                        last_used: Instant::now(),
                    });
                }
                Ok(reply.response)
            }
            Err(error) => Err(error),
        }
    }
    fn exchange_stream_on(
        &mut self,
        mut stream: TcpStream,
        call: &StreamCall<'_>,
        consumer: &mut dyn StreamConsumer,
    ) -> Result<StreamHead, StreamExchangeError> {
        if let Some(abort) = &self.abort
            && !abort.attach(&stream)
        {
            return Err(StreamExchangeError::Client(ClientError::Cancelled));
        }
        let outcome = exchange_stream_keep_alive(&mut stream, call, self.abort.as_ref(), consumer);
        if let Some(abort) = &self.abort {
            abort.clear();
        }
        match outcome {
            Ok(reply) => {
                if reply.keep_alive && !self.abort.as_ref().is_some_and(Abort::is_tripped) {
                    self.pooled = Some(PooledTcp {
                        stream,
                        last_used: Instant::now(),
                    });
                }
                Ok(reply.head)
            }
            Err(error) => Err(error),
        }
    }
}

impl Transport for TcpTransport {
    fn request(&mut self, method: &str, path: &str, headers: &[(String, String)], body: &[u8]) -> Result<Response, ClientError> {
        if self.abort.as_ref().is_some_and(Abort::is_tripped) {
            return Err(ClientError::Connection("cancelled".to_string()));
        }
        if let Some(stream) = self.take_live_pooled() {
            match self.exchange_on(stream, method, path, headers, body) {
                Ok(response) => return Ok(response),
                Err(ExchangeError::IdleClosed(_)) if !self.abort.as_ref().is_some_and(Abort::is_tripped) => {
                    // Clean EOF/reset on a reused idle connection: fall through to one reconnect.
                }
                Err(error) => return Err(ClientError::Connection(error.into_message())),
            }
        }
        if self.abort.as_ref().is_some_and(Abort::is_tripped) {
            return Err(ClientError::Connection("cancelled".to_string()));
        }
        let stream = connect(&self.addr, self.timeout)?;
        self.connects += 1;
        stream
            .set_read_timeout(Some(self.timeout))
            .and_then(|()| stream.set_write_timeout(Some(self.timeout)))
            .map_err(|error| ClientError::Connection(error.to_string()))?;
        self.exchange_on(stream, method, path, headers, body)
            .map_err(|error| ClientError::Connection(error.into_message()))
    }

    fn request_stream(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
        consumer: &mut dyn StreamConsumer,
    ) -> Result<StreamHead, ClientError> {
        if self.abort.as_ref().is_some_and(Abort::is_tripped) {
            return Err(ClientError::Cancelled);
        }
        let call = StreamCall {
            method,
            path,
            headers,
            body,
        };
        if let Some(stream) = self.take_live_pooled() {
            match self.exchange_stream_on(stream, &call, consumer) {
                Ok(head) => return Ok(head),
                Err(StreamExchangeError::IdleClosed(_)) if !self.abort.as_ref().is_some_and(Abort::is_tripped) => {}
                Err(error) => return Err(error.into_client_error()),
            }
        }
        if self.abort.as_ref().is_some_and(Abort::is_tripped) {
            return Err(ClientError::Cancelled);
        }
        let stream = connect(&self.addr, self.timeout)?;
        self.connects += 1;
        stream
            .set_read_timeout(Some(self.timeout))
            .and_then(|()| stream.set_write_timeout(Some(self.timeout)))
            .map_err(|error| ClientError::Connection(error.to_string()))?;
        self.exchange_stream_on(stream, &call, consumer)
            .map_err(StreamExchangeError::into_client_error)
    }

    fn set_abort(&mut self, abort: Option<Abort>) {
        TcpTransport::set_abort(self, abort);
    }
}

/// The device's socket: plaintext on this machine, or TLS whose server must present the
/// certificate the device pinned. The choice is made before the first byte, so a paired phone
/// with a fingerprint has no plaintext path at all, and a link to another machine without one is
/// refused ([`ClientError::Plaintext`]) rather than spoken in the clear (SL-J11.8).
pub enum Wire {
    /// No pin, and this machine: the plain HTTP wire the loopback harness and a simulator use.
    Plain(TcpTransport),
    /// A pin: TLS 1.3, and a certificate that does not match it is refused mid-handshake.
    Pinned(TlsTransport),
}

impl Wire {
    /// The wire for `addr`: TLS when `pin` is held; plaintext when it is not and `addr` is this
    /// machine; a refusal otherwise.
    ///
    /// # Errors
    ///
    /// A non-loopback address with no pin: every route on this wire carries the pairing code or
    /// the bearer token, and neither may cross a network that nothing proved.
    pub fn new(addr: impl Into<String>, pin: Option<crate::tls::Pin>) -> Result<Self, ClientError> {
        let addr = addr.into();
        match pin {
            Some(pin) => Ok(Self::Pinned(TlsTransport::new(addr, pin))),
            None if is_local(&addr) => Ok(Self::Plain(TcpTransport::new(addr))),
            None => Err(ClientError::Plaintext { host: host_of(&addr) }),
        }
    }

    /// Attach a cooperative abort handle so a cancelled request closes its socket without waiting
    /// for the response body.
    #[must_use]
    pub fn with_abort(self, abort: Abort) -> Self {
        match self {
            Self::Plain(inner) => Self::Plain(inner.with_abort(abort)),
            Self::Pinned(inner) => Self::Pinned(inner.with_abort(abort)),
        }
    }

    /// Update or clear the cooperative abort handle on a persistent wire without dropping its
    /// pooled connection.
    pub fn set_abort(&mut self, abort: Option<Abort>) {
        match self {
            Self::Plain(inner) => inner.set_abort(abort),
            Self::Pinned(inner) => inner.set_abort(abort),
        }
    }

    /// How many underlying connections this wire has established.
    #[must_use]
    pub fn connect_count(&self) -> u64 {
        match self {
            Self::Plain(inner) => inner.connect_count(),
            Self::Pinned(inner) => inner.connect_count(),
        }
    }
}

impl Transport for Wire {
    fn request(&mut self, method: &str, path: &str, headers: &[(String, String)], body: &[u8]) -> Result<Response, ClientError> {
        match self {
            Self::Plain(inner) => inner.request(method, path, headers, body),
            Self::Pinned(inner) => inner.request(method, path, headers, body),
        }
    }

    fn request_stream(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
        consumer: &mut dyn StreamConsumer,
    ) -> Result<StreamHead, ClientError> {
        match self {
            Self::Plain(inner) => inner.request_stream(method, path, headers, body, consumer),
            Self::Pinned(inner) => inner.request_stream(method, path, headers, body, consumer),
        }
    }

    fn set_abort(&mut self, abort: Option<Abort>) {
        Wire::set_abort(self, abort);
    }
}

/// One framed HTTP/1.1 response and whether the server left the socket open for reuse.
pub(crate) struct HttpReply {
    pub(crate) response: Response,
    pub(crate) keep_alive: bool,
}

/// Failure from one HTTP/1.1 request/response exchange on an open stream.
pub(crate) enum ExchangeError {
    /// Clean EOF or connection reset before any response byte arrived: safe to reconnect once on
    /// a reused idle socket.
    IdleClosed(String),
    /// Protocol or transport error that should surface directly.
    Connection(String),
}

impl ExchangeError {
    pub(crate) fn into_message(self) -> String {
        match self {
            Self::IdleClosed(reason) | Self::Connection(reason) => reason,
        }
    }
}

/// Probe whether an idle pooled TCP socket is still open (no EOF, error, or unexpected unread
/// bytes such as a TLS `close_notify` alert).
pub(crate) fn socket_still_open(stream: &TcpStream) -> bool {
    if stream.set_nonblocking(true).is_err() {
        return false;
    }
    let mut byte = [0u8; 1];
    let alive = matches!(
        stream.peek(&mut byte),
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock
    );
    if stream.set_nonblocking(false).is_err() {
        return false;
    }
    alive
}

fn is_idle_close_io(kind: std::io::ErrorKind) -> bool {
    matches!(
        kind,
        std::io::ErrorKind::BrokenPipe
            | std::io::ErrorKind::ConnectionReset
            | std::io::ErrorKind::ConnectionAborted
            | std::io::ErrorKind::UnexpectedEof
    )
}

fn has_connection_token(value: &str, token: &str) -> bool {
    value.split(',').any(|part| part.trim().eq_ignore_ascii_case(token))
}

/// Borrowed request parts for [`exchange_stream_keep_alive`].
pub(crate) struct StreamCall<'a> {
    pub(crate) method: &'a str,
    pub(crate) path: &'a str,
    pub(crate) headers: &'a [(String, String)],
    pub(crate) body: &'a [u8],
}

/// Framed streaming reply and whether the socket remained aligned for keep-alive reuse.
pub(crate) struct StreamReply {
    pub(crate) head: StreamHead,
    pub(crate) keep_alive: bool,
}

/// Failure from one streaming HTTP/1.1 exchange.
pub(crate) enum StreamExchangeError {
    /// Clean EOF/reset on a reused idle socket before any response byte arrived.
    IdleClosed(String),
    /// Consumer or abort returned a typed [`ClientError`].
    Client(ClientError),
    /// Transport or framing error.
    Connection(String),
}

impl StreamExchangeError {
    pub(crate) fn into_client_error(self) -> ClientError {
        match self {
            Self::Client(error) => error,
            Self::IdleClosed(reason) | Self::Connection(reason) => ClientError::Connection(reason),
        }
    }
}

fn write_http_request<S: std::io::Write>(
    stream: &mut S,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<(), ExchangeError> {
    let mut head = format!("{method} {path} HTTP/1.1\r\nHost: sortlens\r\nContent-Length: {}\r\n", body.len());
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    if let Err(error) = stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(body))
        .and_then(|()| stream.flush())
    {
        return if is_idle_close_io(error.kind()) {
            Err(ExchangeError::IdleClosed(error.to_string()))
        } else {
            Err(ExchangeError::Connection(error.to_string()))
        };
    }
    Ok(())
}

/// Send one fully built HTTP/1.1 request and read exactly one framed response over any stream —
/// the plain socket above, or the authenticated TLS stream `tls` hands it. Leaves the stream
/// aligned on the next response boundary when `keep_alive` is true.
pub(crate) fn exchange_keep_alive<S: std::io::Read + std::io::Write>(
    stream: &mut S,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<HttpReply, ExchangeError> {
    write_http_request(stream, method, path, headers, body)?;
    let raw_head = read_response_head(stream)?;
    let parsed = parse_response_head(&raw_head)?;
    let (body, keep_alive) = read_response_body(stream, &parsed)?;
    Ok(HttpReply {
        response: Response {
            status: parsed.status,
            body,
        },
        keep_alive,
    })
}

/// Streaming sibling of [`exchange_keep_alive`]: reads response chunks in 64 KiB steps straight
/// into `consumer` without buffering the whole payload in RAM (SL-J12 S7a).
pub(crate) fn exchange_stream_keep_alive<S: std::io::Read + std::io::Write>(
    stream: &mut S,
    call: &StreamCall<'_>,
    abort: Option<&Abort>,
    consumer: &mut dyn StreamConsumer,
) -> Result<StreamReply, StreamExchangeError> {
    write_http_request(stream, call.method, call.path, call.headers, call.body).map_err(|err| match err {
        ExchangeError::IdleClosed(reason) => StreamExchangeError::IdleClosed(reason),
        ExchangeError::Connection(reason) => StreamExchangeError::Connection(reason),
    })?;
    let raw_head = read_response_head(stream).map_err(|err| match err {
        ExchangeError::IdleClosed(reason) => StreamExchangeError::IdleClosed(reason),
        ExchangeError::Connection(reason) => StreamExchangeError::Connection(reason),
    })?;
    let parsed = parse_response_head(&raw_head).map_err(|err| StreamExchangeError::Connection(err.into_message()))?;
    let stream_head = parsed.to_stream_head();
    consumer.on_head(&stream_head).map_err(StreamExchangeError::Client)?;

    if parsed.status == 304 || parsed.status == 204 || (100..200).contains(&parsed.status) {
        return Ok(StreamReply {
            head: stream_head,
            keep_alive: parsed.keep_alive,
        });
    }

    let keep_alive = stream_response_body(stream, &parsed, abort, consumer)?;
    Ok(StreamReply {
        head: stream_head,
        keep_alive,
    })
}

fn stream_response_body<S: std::io::Read>(
    stream: &mut S,
    head: &ResponseHead,
    abort: Option<&Abort>,
    consumer: &mut dyn StreamConsumer,
) -> Result<bool, StreamExchangeError> {
    let mut buf = vec![0u8; DOWNLOAD_STREAM_CHUNK];
    if let Some(mut remaining) = head.content_length {
        while remaining > 0 {
            if abort.is_some_and(Abort::is_tripped) {
                return Err(StreamExchangeError::Client(ClientError::Cancelled));
            }
            let cap = usize::try_from(remaining.min(buf.len() as u64)).unwrap_or(buf.len());
            match stream.read(&mut buf[..cap]) {
                Ok(0) => {
                    return Err(StreamExchangeError::Connection("stream ended before Content-Length".to_string()));
                }
                Ok(n) => {
                    consumer.on_chunk(&buf[..n]).map_err(StreamExchangeError::Client)?;
                    remaining -= n as u64;
                }
                Err(error) if abort.is_some_and(Abort::is_tripped) => {
                    let _ = error;
                    return Err(StreamExchangeError::Client(ClientError::Cancelled));
                }
                Err(error) => return Err(StreamExchangeError::Connection(error.to_string())),
            }
        }
        return Ok(head.keep_alive);
    }

    loop {
        if abort.is_some_and(Abort::is_tripped) {
            return Err(StreamExchangeError::Client(ClientError::Cancelled));
        }
        match stream.read(&mut buf) {
            Ok(0) => return Ok(false),
            Ok(n) => consumer.on_chunk(&buf[..n]).map_err(StreamExchangeError::Client)?,
            Err(error) if abort.is_some_and(Abort::is_tripped) => {
                let _ = error;
                return Err(StreamExchangeError::Client(ClientError::Cancelled));
            }
            Err(error) => return Err(StreamExchangeError::Connection(error.to_string())),
        }
    }
}

struct ResponseHead {
    status: u16,
    content_length: Option<u64>,
    content_range: Option<String>,
    content_type: Option<String>,
    headers: Vec<(String, String)>,
    keep_alive: bool,
}

impl ResponseHead {
    fn to_stream_head(&self) -> StreamHead {
        StreamHead {
            status: self.status,
            content_length: self.content_length,
            content_range: self.content_range.clone(),
            content_type: self.content_type.clone(),
            headers: self.headers.clone(),
        }
    }
}

fn read_response_head<S: std::io::Read>(stream: &mut S) -> Result<Vec<u8>, ExchangeError> {
    let mut head = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    loop {
        if head.len() >= MAX_RESPONSE_HEAD {
            return Err(ExchangeError::Connection("the response head is past the limit".into()));
        }
        match stream.read(&mut byte) {
            Ok(0) if head.is_empty() => {
                return Err(ExchangeError::IdleClosed("the server closed an idle connection".into()));
            }
            Ok(0) => {
                return Err(ExchangeError::Connection("the answer had no header terminator".into()));
            }
            Ok(_) => {
                head.push(byte[0]);
                if head.len() >= 4 && &head[head.len() - 4..] == b"\r\n\r\n" {
                    return Ok(head);
                }
            }
            Err(error) if head.is_empty() && is_idle_close_io(error.kind()) => {
                return Err(ExchangeError::IdleClosed(error.to_string()));
            }
            Err(error) => return Err(ExchangeError::Connection(error.to_string())),
        }
    }
}

fn parse_response_head(raw_head: &[u8]) -> Result<ResponseHead, ExchangeError> {
    let text = String::from_utf8_lossy(&raw_head[..raw_head.len().saturating_sub(4)]);
    let mut lines = text.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| ExchangeError::Connection("missing HTTP status line".into()))?;
    let mut parts = status_line.split_whitespace();
    let version = parts
        .next()
        .ok_or_else(|| ExchangeError::Connection("missing HTTP version".into()))?;
    let status: u16 = parts
        .next()
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| ExchangeError::Connection("invalid HTTP status code".into()))?;

    let mut content_length = None;
    let mut content_range = None;
    let mut content_type = None;
    let mut headers = Vec::new();
    let mut saw_close = false;
    let mut saw_keep_alive = false;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim();
            let value = value.trim();
            let lower = name.to_ascii_lowercase();
            if lower == "content-length" {
                content_length = value.parse::<u64>().ok();
            } else if lower == "content-range" {
                content_range = Some(value.to_string());
            } else if lower == "content-type" {
                content_type = Some(value.to_string());
            } else if lower == "connection" {
                if has_connection_token(value, "close") {
                    saw_close = true;
                }
                if has_connection_token(value, "keep-alive") {
                    saw_keep_alive = true;
                }
            }
            headers.push((lower, value.to_string()));
        }
    }
    let http10 = version.eq_ignore_ascii_case("HTTP/1.0");
    let keep_alive = if saw_close {
        false
    } else if http10 {
        saw_keep_alive
    } else {
        true
    };
    Ok(ResponseHead {
        status,
        content_length,
        content_range,
        content_type,
        headers,
        keep_alive,
    })
}

fn read_response_body<S: std::io::Read>(stream: &mut S, head: &ResponseHead) -> Result<(Vec<u8>, bool), ExchangeError> {
    if head.status == 304 || head.status == 204 || (100..200).contains(&head.status) {
        return Ok((Vec::new(), head.keep_alive));
    }
    if let Some(len) = head.content_length {
        let len = usize::try_from(len).map_err(|_| ExchangeError::Connection("response too large".into()))?;
        let mut body = vec![0u8; len];
        stream
            .read_exact(&mut body)
            .map_err(|error| ExchangeError::Connection(error.to_string()))?;
        return Ok((body, head.keep_alive));
    }
    let mut body = Vec::new();
    stream
        .read_to_end(&mut body)
        .map_err(|error| ExchangeError::Connection(error.to_string()))?;
    Ok((body, false))
}

/// A photograph the device wants in the host's album.
#[derive(Debug, Clone)]
pub struct UploadItem {
    /// The transfer id, chosen when the item was queued: a resume — including after the app
    /// was backgrounded and the connection died — reuses it, so the server's partial and
    /// this item are the same file. Build items with [`UploadItem::new`].
    pub id: String,
    /// The file name it asks to land under. The server sanitises and never overwrites, so the
    /// published name in the ack is the truth, not this.
    pub name: String,
    /// The bytes, held by the client: an upload that outlives its connection resumes from the
    /// server's received count, not from a re-read.
    pub bytes: Vec<u8>,
    /// The keep-or-remove toggle (SL-J05), chosen up front and applied the moment the server
    /// acks the completed upload — including when the transfer needed a resume to get there.
    pub remove_after_upload: bool,
}

impl UploadItem {
    /// Queue an upload: the id is minted here, once, and stays with the item.
    pub fn new(name: impl Into<String>, bytes: Vec<u8>, remove_after_upload: bool) -> Self {
        let name = name.into();
        let id = upload_id(&name, &bytes);
        Self {
            id,
            name,
            bytes,
            remove_after_upload,
        }
    }
}

/// What the client does with its own copy once the server has the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalCopy {
    /// The ack arrived and the toggle said keep: nothing is deleted on the device.
    Keep,
    /// The ack arrived and the toggle said remove: the device drops its copy now.
    Remove,
}

impl LocalCopy {
    /// The id the wire-adjacent surfaces report.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::Remove => "remove",
        }
    }
}

/// The server's ack for a completed upload, with the client's own decision attached.
#[derive(Debug, Clone)]
pub struct UploadAck {
    /// The name the photograph actually landed under (sanitised, ` (n)` beside a collision).
    pub saved: String,
    /// The digest the server verified the completed file against.
    pub sha256: String,
    /// The keep-or-remove decision (SL-J05): what the client now does with its own copy.
    pub local_copy: LocalCopy,
}

/// A paired device talking to one server.
pub struct Client<T> {
    transport: T,
    token: Option<String>,
    device: Option<String>,
    /// Upload chunk size in bytes. A file at or under it goes in one shot; anything larger
    /// goes as `Content-Range` chunks that resume from the server's received count.
    chunk: usize,
}

/// The default chunk: large enough that a phone photograph is one request, small enough that
/// a dropped connection does not lose a whole album.
pub const CHUNK: usize = 512 * 1024;

impl<T: Transport> Client<T> {
    /// A client, not yet paired. The address lives in the transport, which is the thing
    /// that actually connects.
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            token: None,
            device: None,
            chunk: CHUNK,
        }
    }

    /// A client that is already paired: the token it saved from the session that paired it
    /// (the app keeps it on the device), carried straight back into the calls.
    pub fn paired(token: impl Into<String>, transport: T) -> Self {
        Self {
            transport,
            token: Some(token.into()),
            device: None,
            chunk: CHUNK,
        }
    }

    /// Override the chunk size, for tests that must see several chunks.
    #[must_use]
    pub fn with_chunk_size(mut self, chunk: usize) -> Self {
        if chunk > 0 {
            self.chunk = chunk;
        }
        self
    }

    /// The paired token, once [`Client::pair`] succeeded.
    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    /// The device name the server recorded for this client.
    pub fn device(&self) -> Option<&str> {
        self.device.as_deref()
    }

    /// Borrow the underlying transport (for connection reuse metrics or abort configuration).
    #[must_use]
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// Mutably borrow the underlying transport (e.g. to arm a cooperative abort handle per request).
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    /// The connection test: `GET /health` takes no token, by design (SL-J07).
    pub fn health(&mut self) -> Result<Value, ClientError> {
        health_answer(self.send(health_request())?)
    }

    /// Trade a pairing code for a scoped token. The code is a human carrier, never stored by
    /// the client; the token is, because every later call carries it.
    pub fn pair(&mut self, code: &str, device: &str) -> Result<(), ClientError> {
        self.pair_with_install(code, device, "")
    }

    /// Pair from an app installation. The same call as [`Client::pair`], with the installation id
    /// the server uses to replace this installation's previous token.
    pub fn pair_with_install(&mut self, code: &str, device: &str, install: &str) -> Result<(), ClientError> {
        let pairing = pair_answer(self.send(pair_request_with_install(code, device, install))?)?;
        self.token = Some(pairing.token);
        self.device = pairing.device;
        Ok(())
    }

    /// Hand this device's own token back to the desktop (SL-J11.8). The desktop's answer is the
    /// truth: on success the client drops the token, because the row it named no longer exists;
    /// on a refusal it keeps it, because the desktop still accepts it.
    pub fn revoke(&mut self) -> Result<(), ClientError> {
        let token = self
            .token
            .clone()
            .ok_or_else(|| ClientError::Connection("the client is not paired".into()))?;
        revoke_answer(self.send(revoke_request(&token))?)?;
        self.token = None;
        Ok(())
    }

    /// One registry command through `/api`, under the paired token's scopes.
    pub fn call(&mut self, method: &str, params: &Value) -> Result<Value, ClientError> {
        let token = self
            .token
            .clone()
            .ok_or_else(|| ClientError::Connection("the client is not paired".into()))?;
        let response = self.send(call_request(&token, method, params))?;
        call_answer(response)
    }

    /// The library as snapshot JSON — the state a client opens with `Engine::open_memory`
    /// and saves back between sessions.
    pub fn snapshot(&mut self) -> Result<String, ClientError> {
        match self.snapshot_answer()? {
            SnapshotAnswer::Full { snapshot, .. } => Ok(snapshot),
            SnapshotAnswer::Same { .. } => Err(ClientError::Server {
                status: 200,
                message: "the snapshot answer carried no snapshot".to_string(),
            }),
        }
    }

    /// The whole library and the sequence it was taken at.
    pub fn snapshot_answer(&mut self) -> Result<SnapshotAnswer, ClientError> {
        snapshot_answer_from_result(&self.call("library.snapshot", &json!({}))?)
    }

    /// The library asked for the sequence the caller already holds (SL-J11.4).
    ///
    /// A computer whose library is still that sequence answers `unchanged`, so a refresh after
    /// a quiet interval costs one small answer instead of the whole catalogue.
    pub fn snapshot_since(&mut self, since: u64) -> Result<SnapshotAnswer, ClientError> {
        snapshot_answer_from_result(&self.call("library.snapshot", &json!({ "since": since }))?)
    }

    /// The library read a page at a time (SL-J11.4), assembled into the one state a mirror stores.
    ///
    /// Each request asks for `page` photographs from an offset; the answer carries the
    /// catalogue's other state and the sequence it was taken at. A page from an edition other than
    /// the first one's is refused — two editions glued together are a catalogue no computer ever
    /// held — and the caller asks again. A desktop older than the page arguments answers the whole
    /// catalogue with no `next`, which is read as the whole catalogue, so this client still reads
    /// an older computer and an older client still reads a newer one.
    pub fn snapshot_pages(&mut self, since: Option<u64>, page: usize) -> Result<SnapshotAnswer, ClientError> {
        let page = page.max(1);
        let mut offset = 0usize;
        let mut seq: Option<u64> = None;
        let mut photos: Vec<Value> = Vec::new();
        let mut state: Option<Value> = None;
        for _ in 0..MAX_SNAPSHOT_PAGES {
            let mut params = json!({ "offset": offset, "limit": page });
            if let Some(since) = since {
                params["since"] = json!(since);
            }
            let result = self.call("library.snapshot", &params)?;
            if result.get("unchanged").and_then(Value::as_bool) == Some(true) {
                let seq = result.get("seq").and_then(Value::as_u64).unwrap_or(0);
                return Ok(SnapshotAnswer::Same { seq });
            }
            let Some(next) = result.get("next") else {
                // The desktop does not know the page arguments: its answer is the whole catalogue.
                let seq = result.get("seq").and_then(Value::as_u64).unwrap_or(0);
                return Ok(SnapshotAnswer::Full {
                    snapshot: snapshot_from_result(&result)?,
                    seq,
                });
            };
            let page_seq = result.get("seq").and_then(Value::as_u64).unwrap_or(0);
            if seq.is_some_and(|first| first != page_seq) {
                return Err(ClientError::Server {
                    status: 200,
                    message: "the computer’s library changed while it was being read; nothing was kept".to_string(),
                });
            }
            seq = Some(page_seq);
            let text = snapshot_from_result(&result)?;
            let mut document: Value = serde_json::from_str(&text).map_err(|error| ClientError::Server {
                status: 200,
                message: format!("a snapshot page is not JSON ({error})"),
            })?;
            let rows = document
                .get_mut("photos")
                .and_then(Value::as_array_mut)
                .ok_or_else(|| ClientError::Server {
                    status: 200,
                    message: "a snapshot page carries no photographs".to_string(),
                })?;
            photos.append(rows);
            if let Some(next) = next.as_u64() {
                if next as usize <= offset {
                    return Err(ClientError::Server {
                        status: 200,
                        message: "a snapshot page did not move forward".to_string(),
                    });
                }
                offset = next as usize;
            } else {
                let mut whole = state.take().unwrap_or(document);
                whole["photos"] = Value::Array(photos);
                let snapshot = serde_json::to_string(&whole).map_err(|error| ClientError::Server {
                    status: 200,
                    message: format!("the assembled snapshot could not be written ({error})"),
                })?;
                return Ok(SnapshotAnswer::Full {
                    snapshot,
                    seq: seq.unwrap_or(0),
                });
            }
            if state.is_none() {
                document["photos"] = Value::Array(Vec::new());
                state = Some(document);
            }
        }
        Err(ClientError::Server {
            status: 200,
            message: format!("the snapshot did not end within {MAX_SNAPSHOT_PAGES} pages"),
        })
    }

    /// Which of `keys` the desktop's library already holds (SL-J11.6), sorted and deduplicated.
    ///
    /// This is the upload dedupe's question: a phone that is about to send a selection asks once
    /// and skips the files the computer already has, instead of transferring the bytes again.
    /// A key the library does not hold is simply absent from the answer.
    pub fn held_keys(&mut self, keys: &[u64]) -> Result<Vec<u64>, ClientError> {
        let mut held = Vec::new();
        for batch in keys.chunks(MAX_KEYS) {
            let answer = self.call("library.keys", &json!({ "keys": batch }))?;
            held.extend(held_keys_from_result(&answer)?);
        }
        held.sort_unstable();
        held.dedup();
        Ok(held)
    }

    /// One photograph's stars, through the registry's own `photo.rate` under the token's
    /// `annotate` scope. The answer is the number of rows the desktop actually moved: a write
    /// that changed nothing did not land on the photograph the phone is showing, and the caller
    /// must say so rather than paint a rating the desktop never stored (M9's first rung).
    pub fn rate(&mut self, id: sortlens_core::PhotoId, stars: u8, expect: Option<u64>) -> Result<usize, ClientError> {
        let mut params = json!({ "ids": [id.0], "stars": stars.min(MAX_STARS) });
        with_expect(&mut params, expect);
        let answer = self.call("photo.rate", &params)?;
        changed_from_result(&answer)
    }

    /// One photograph's pick or reject, through the registry's own `photo.flag` under the same
    /// `annotate` scope. The count is the proof the row moved, exactly as [`Client::rate`]'s.
    pub fn flag(&mut self, id: sortlens_core::PhotoId, flag: sortlens_core::Flag, expect: Option<u64>) -> Result<usize, ClientError> {
        let mut params = json!({ "ids": [id.0], "flag": flag.id() });
        with_expect(&mut params, expect);
        let answer = self.call("photo.flag", &params)?;
        changed_from_result(&answer)
    }

    /// One photograph's colour label, through the registry's own `photo.label` under the same
    /// `annotate` scope. `None` clears the label and travels as a null, so the desktop is never
    /// asked to store a colour the catalogue does not have. The count is the proof it moved
    /// (M9's label and keyword rung).
    pub fn label(
        &mut self,
        id: sortlens_core::PhotoId,
        label: Option<sortlens_core::ColorLabel>,
        expect: Option<u64>,
    ) -> Result<usize, ClientError> {
        let label = label.map(sortlens_core::ColorLabel::id);
        let mut params = json!({ "ids": [id.0], "label": label });
        with_expect(&mut params, expect);
        let answer = self.call("photo.label", &params)?;
        changed_from_result(&answer)
    }

    /// One photograph's keyword, added or removed through `photo.keyword` under the same
    /// `annotate` scope. The desktop canonises the word (case, aliases), so the caller keeps
    /// the word it asked for and paints the answer's count. An empty word is not a write and
    /// makes no call, which the viewer treats as the same no-change answer as a count of zero.
    pub fn keyword(&mut self, id: sortlens_core::PhotoId, tag: &str, add: bool, expect: Option<u64>) -> Result<usize, ClientError> {
        let tag = tag.trim();
        if tag.is_empty() {
            return Ok(0);
        }
        let mut params = json!({ "ids": [id.0], "tag": tag, "add": add });
        with_expect(&mut params, expect);
        let answer = self.call("photo.keyword", &params)?;
        changed_from_result(&answer)
    }

    /// Add photographs to one of the desktop's collections through the registry's own
    /// `collection.addTo` under the token's `annotate` scope (SL-J11.5). Every row the person
    /// selected rides in the one call, and the answer is the number of rows the desktop moved, so
    /// a collection it does not hold is a refusal rather than a membership this phone would paint
    /// alone. `expect` is the catalogue revision the rows were painted from; a caller reading a
    /// mirror rather than a page passes `None`, because a copy holds no revision to claim.
    pub fn add_to_collection(
        &mut self,
        ids: &[sortlens_core::PhotoId],
        collection: sortlens_core::CollectionId,
        expect: Option<u64>,
    ) -> Result<usize, ClientError> {
        let rows: Vec<u64> = ids.iter().map(|id| id.0).collect();
        let mut params = json!({ "ids": rows, "id": collection.0 });
        with_expect(&mut params, expect);
        let answer = self.call("collection.addTo", &params)?;
        changed_from_result(&answer)
    }

    /// One page of the desktop's library (M8's paged remote library): `library.page` under
    /// the paired token's `read` scope. The limit is bounded here as well as on the server, so
    /// a phone that asks for everything still reads a page it can paint.
    ///
    /// This is the unfiltered page the loopback harness walks. The phone's own shelf asks with
    /// [`Self::page_filtered`], so a grid narrowed to four stars reads the desktop's four-star
    /// library rather than its whole one.
    pub fn page(&mut self, offset: usize, limit: usize) -> Result<RemotePage, ClientError> {
        self.page_filtered(offset, limit, &sortlens_catalog::Filter::default(), sortlens_catalog::Sort::Natural)
    }

    /// One page of the desktop's library as the phone's grid is asking for it: the filter and the
    /// sort ride with `library.page` in the desktop's own vocabulary, so the rows, the total and
    /// the order are the narrowed library's (M8's remote browse). A filter the phone's catalog
    /// cannot answer — a local root, a folder, a collection id — is the caller's to leave out;
    /// this call sends what it is given.
    pub fn page_filtered(
        &mut self,
        offset: usize,
        limit: usize,
        filter: &sortlens_catalog::Filter,
        sort: sortlens_catalog::Sort,
    ) -> Result<RemotePage, ClientError> {
        let filter = serde_json::to_value(filter).map_err(|error| ClientError::Connection(error.to_string()))?;
        let params = json!({
            "offset": offset,
            "limit": limit.clamp(1, MAX_PAGE),
            "sort": sort.id(),
            "filter": filter,
        });
        page_from_result(&self.call("library.page", &params)?)
    }

    /// One photograph's thumbnail as PNG bytes: `GET /thumb/<id>/<edge>` under the paired
    /// token's `read` scope. The server bounds the edge; a refusal here names its range.
    /// The bytes are what an egui `Image` decodes, and nothing on the wire is a second format.
    pub fn thumbnail(&mut self, id: sortlens_core::PhotoId, edge: u32) -> Result<Vec<u8>, ClientError> {
        let token = self
            .token
            .clone()
            .ok_or_else(|| ClientError::Connection("the client is not paired".into()))?;
        thumbnail_answer(self.send(thumbnail_request(&token, id, edge))?)
    }

    /// One photograph's own file: `GET /original/<id>` under the paired token's `read`
    /// scope. Where [`Client::thumbnail`] carries pixels at the detail tier, this carries the
    /// bytes a copy between sources (SL-J11.7) writes into the other library, so a photograph
    /// the computer holds can land on this phone unchanged. A refusal names its status and the
    /// server's own reason, exactly as the thumbnail route does.
    pub fn original(&mut self, id: sortlens_core::PhotoId) -> Result<Vec<u8>, ClientError> {
        let token = self
            .token
            .clone()
            .ok_or_else(|| ClientError::Connection("the client is not paired".into()))?;
        original_answer(self.send(original_request(&token, id))?)
    }

    /// Stream one photograph's original bytes straight to `dest` without buffering the file in
    /// RAM (SL-J12 S7a).
    ///
    /// Writes chunks to `dest.part`, resumes from an existing `dest.part` length with
    /// `Range: bytes=<offset>-` (handling `206` append, `200` restart, or `416` stale partial),
    /// honours cooperative [`Abort`], and atomically renames `dest.part` to `dest` on completion.
    pub fn download<F>(&mut self, id: sortlens_core::PhotoId, dest: &Path, progress: F, cancel: &Abort) -> Result<Downloaded, ClientError>
    where
        F: FnMut(DownloadProgress),
    {
        let path = format!("/original/{}", id.0);
        self.download_path(&path, dest, progress, cancel)
    }

    /// Ask the server for the three share rendition choices and their exact byte sizes
    /// (`GET /rendition/<id>/sizes`, SL-J12 S7b).
    pub fn rendition_sizes(&mut self, id: sortlens_core::PhotoId) -> Result<RenditionSizes, ClientError> {
        let token = self
            .token
            .clone()
            .ok_or_else(|| ClientError::Connection("the client is not paired".into()))?;
        rendition_sizes_answer(self.send(rendition_sizes_request(&token, id))?)
    }

    /// Fetch a JPEG share rendition into memory (`GET /rendition/<id>/<edge>?format=jpeg&q=<q>`).
    pub fn rendition(&mut self, id: sortlens_core::PhotoId, edge: u32, quality: u8) -> Result<Vec<u8>, ClientError> {
        let token = self
            .token
            .clone()
            .ok_or_else(|| ClientError::Connection("the client is not paired".into()))?;
        rendition_answer(self.send(rendition_request(&token, id, edge, quality))?)
    }

    /// Stream a JPEG share rendition straight to `dest` with `Range` resume, progress, and
    /// cooperative cancellation (`GET /rendition/<id>/<edge>?format=jpeg&q=<q>`, SL-J12 S7b).
    pub fn download_rendition<F>(
        &mut self,
        id: sortlens_core::PhotoId,
        edge: u32,
        quality: u8,
        dest: &Path,
        progress: F,
        cancel: &Abort,
    ) -> Result<Downloaded, ClientError>
    where
        F: FnMut(DownloadProgress),
    {
        let q = quality.clamp(1, 100);
        let path = format!("/rendition/{}/{edge}?format=jpeg&q={q}", id.0);
        self.download_path(&path, dest, progress, cancel)
    }

    /// Stream whichever choice the person picked in the share sheet (`Original` via `/original`,
    /// or `FullJpeg`/`ReducedJpeg` via `/rendition`) to `dest` (SL-J12 S7b).
    pub fn download_choice<F>(
        &mut self,
        id: sortlens_core::PhotoId,
        choice: &RenditionChoice,
        dest: &Path,
        progress: F,
        cancel: &Abort,
    ) -> Result<Downloaded, ClientError>
    where
        F: FnMut(DownloadProgress),
    {
        match choice.kind {
            RenditionKind::Original => self.download(id, dest, progress, cancel),
            RenditionKind::FullJpeg | RenditionKind::ReducedJpeg => {
                let edge = choice.edge.unwrap_or(2048);
                let quality = choice.quality.unwrap_or(85);
                self.download_rendition(id, edge, quality, dest, progress, cancel)
            }
        }
    }

    /// Stream any bearer-authenticated `GET <path>` to `dest` via `dest.part` with HTTP `Range`
    /// resume, progress updates, cooperative cancellation, and atomic rename (SL-J12 S7a/S7b).
    pub(crate) fn download_path<F>(&mut self, path: &str, dest: &Path, mut progress: F, cancel: &Abort) -> Result<Downloaded, ClientError>
    where
        F: FnMut(DownloadProgress),
    {
        let token = self
            .token
            .clone()
            .ok_or_else(|| ClientError::Connection("the client is not paired".into()))?;
        if cancel.is_tripped() {
            return Err(ClientError::Cancelled);
        }
        if let Some(parent) = dest.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|error| ClientError::Connection(error.to_string()))?;
        }
        let part = part_path(dest);
        self.transport.set_abort(Some(cancel.clone()));
        let outcome = self.download_loop(&token, path, dest, &part, &mut progress, cancel);
        self.transport.set_abort(None);
        outcome
    }

    fn download_loop(
        &mut self,
        token: &str,
        path: &str,
        dest: &Path,
        part: &Path,
        progress: &mut dyn FnMut(DownloadProgress),
        cancel: &Abort,
    ) -> Result<Downloaded, ClientError> {
        let mut resumes = 0usize;
        let mut reset_on_416 = false;
        loop {
            if cancel.is_tripped() {
                return Err(ClientError::Cancelled);
            }
            let existing = std::fs::metadata(part).map(|meta| meta.len()).unwrap_or(0);
            match self.download_once(token, path, part, existing, progress, cancel)? {
                DownloadAttempt::Done {
                    bytes,
                    content_type,
                    resumed,
                } => {
                    if cancel.is_tripped() {
                        return Err(ClientError::Cancelled);
                    }
                    std::fs::rename(part, dest).map_err(|error| ClientError::Connection(error.to_string()))?;
                    return Ok(Downloaded {
                        bytes,
                        content_type,
                        resumed,
                    });
                }
                DownloadAttempt::RetryConnection { advanced, reason } => {
                    if !cancel.is_tripped() && advanced && resumes < DOWNLOAD_MAX_RESUMES {
                        resumes += 1;
                        continue;
                    }
                    return Err(if cancel.is_tripped() {
                        ClientError::Cancelled
                    } else {
                        ClientError::Connection(reason)
                    });
                }
                DownloadAttempt::StalePart => {
                    if reset_on_416 {
                        return Err(ClientError::Server {
                            status: 416,
                            message: "range not satisfiable".to_string(),
                        });
                    }
                    reset_on_416 = true;
                    let _ = std::fs::remove_file(part);
                }
            }
        }
    }

    fn download_once(
        &mut self,
        token: &str,
        path: &str,
        part: &Path,
        existing: u64,
        progress: &mut dyn FnMut(DownloadProgress),
        cancel: &Abort,
    ) -> Result<DownloadAttempt, ClientError> {
        let mut headers = vec![("Authorization".to_string(), format!("Bearer {token}"))];
        if existing > 0 {
            headers.push(("Range".to_string(), format!("bytes={existing}-")));
        }

        let mut state = DownloadSink::new(part, existing, progress, cancel);
        let stream_result = self.transport.request_stream("GET", path, &headers, &[], &mut state);
        state.finish(stream_result)
    }

    /// Send one photograph, and apply the keep-or-remove decision on the ack.
    ///
    /// A file at or under the chunk size goes in one request; anything larger goes as
    /// `Content-Range` chunks. A `409` naming the server's received count is not a failure —
    /// it is where the transfer resumes, which is what "including background refresh" means
    /// for SL-J05: the toggle survives the resume, because it lives on the item, not on the
    /// connection. The completing chunk carries `X-Content-Sha256`, and the server refuses
    /// the file if the bytes that arrived do not match, leaving the partial where it was.
    ///
    /// Every answer is decoded through [`upload_step`], the one decision the blocking loop
    /// walks, so a second client cannot drift.
    pub fn upload(&mut self, item: &UploadItem) -> Result<UploadAck, ClientError> {
        self.upload_with_progress(item, &mut |_| {})
    }

    /// [`Client::upload`], reporting how many of this one file's bytes the desktop has
    /// acknowledged: the end of each ranged chunk as it lands, or the whole file for a one-shot
    /// upload. A run that paints a bar for the photograph in flight reads this instead of
    /// guessing at the transport's chunking; a resume reports the server's count, so the bar
    /// never falls back.
    pub fn upload_with_progress(&mut self, item: &UploadItem, progress: &mut dyn FnMut(u64)) -> Result<UploadAck, ClientError> {
        let Some(token) = self.token.as_deref() else {
            return Err(ClientError::Connection("the client is not paired".into()));
        };
        let total = item.bytes.len() as u64;
        if total == 0 {
            return Err(ClientError::Server {
                status: 400,
                message: "the upload is empty".to_string(),
            });
        }
        let id = &item.id;
        let sha = sortlens_ai::sha256::to_hex(&sortlens_ai::sha256::digest(&item.bytes));
        let chunk = self.chunk.max(1) as u64;

        // One request covers a file that fits a chunk: the server hashes the whole body
        // against `X-Content-Sha256` before it publishes.
        if total <= chunk {
            let headers = upload_headers(item, id, Some(&sha), token);
            let response = self.transport.request("POST", "/upload", &headers, &item.bytes)?;
            let ack = finish_upload(response, item.remove_after_upload)?;
            progress(total);
            return Ok(ack);
        }

        // Chunked, resuming from wherever the server says its copy ends. The ranges are
        // recomputed on every pass, so a resume that skips ahead picks up the same coverage.
        let mut cursor = 0u64;
        loop {
            let ranges = chunk_ranges(total, chunk);
            // Where to continue from: the server's own count when a 409 or an intermediate
            // ack moved it. A fresh transfer starts at zero.
            let from = cursor;
            let found = ranges.iter().find(|(from_range, _)| *from_range >= from).copied();
            let (start, end) = match found {
                Some(range) => range,
                // Every range is behind the cursor: the server has all the bytes and the
                // final ack was lost, and re-sending the completing chunk is the one way
                // to learn that — it either answers `saved` again or refuses harmlessly.
                None => {
                    let Some(&(last_start, last_end)) = ranges.last() else {
                        return Err(ClientError::Connection("the upload had no chunks".into()));
                    };
                    if from > last_end + 1 {
                        return Err(ClientError::Server {
                            status: 409,
                            message: "the upload did not advance".to_string(),
                        });
                    }
                    (last_start, last_end)
                }
            };
            let span = &item.bytes[start as usize..(end + 1) as usize];
            let completing = end + 1 == total;
            let mut headers = upload_headers(item, id, completing.then_some(sha.as_str()), token);
            headers.push(("Content-Range".to_string(), format!("bytes {start}-{end}/{total}")));
            let response = self.transport.request("POST", "/upload", &headers, span)?;
            match upload_step(response, start) {
                UploadStep::Saved { saved, sha256 } => {
                    progress(total);
                    return Ok(UploadAck {
                        saved,
                        sha256,
                        local_copy: local_copy(item.remove_after_upload),
                    });
                }
                // The next pass starts after what the server received; the bar moves by the
                // server's own count, so a resume continues from where it was rather than
                // restarting at the bytes this attempt happened to carry.
                UploadStep::Continue(received) => {
                    progress(received);
                    cursor = received;
                }
                UploadStep::Fail(error) => return Err(error),
            }
        }
    }

    /// Send one fully built request through the transport.
    fn send(&mut self, request: Request) -> Result<Response, ClientError> {
        self.transport
            .request(&request.method, &request.path, &request.headers, &request.body)
    }
}

/// One attempt inside [`Client::download_loop`].
enum DownloadAttempt {
    Done {
        bytes: u64,
        content_type: Option<String>,
        resumed: bool,
    },
    RetryConnection {
        advanced: bool,
        reason: String,
    },
    StalePart,
}

/// Stateful sink capturing headers, streaming chunks to `part`, or collecting small error bodies.
struct DownloadSink<'a> {
    part: &'a Path,
    existing: u64,
    progress: &'a mut dyn FnMut(DownloadProgress),
    cancel: &'a Abort,
    file: Option<std::fs::File>,
    received: u64,
    total: Option<u64>,
    resumed: bool,
    content_type: Option<String>,
    status: u16,
    already_complete_on_416: bool,
    stale_on_416: bool,
    error_body: Vec<u8>,
}

impl<'a> DownloadSink<'a> {
    fn new(part: &'a Path, existing: u64, progress: &'a mut dyn FnMut(DownloadProgress), cancel: &'a Abort) -> Self {
        Self {
            part,
            existing,
            progress,
            cancel,
            file: None,
            received: 0,
            total: None,
            resumed: false,
            content_type: None,
            status: 0,
            already_complete_on_416: false,
            stale_on_416: false,
            error_body: Vec::new(),
        }
    }

    fn finish(mut self, result: Result<StreamHead, ClientError>) -> Result<DownloadAttempt, ClientError> {
        if let Some(mut file) = self.file.take() {
            let _ = file.flush();
        }
        if let Err(error) = result {
            return match error {
                ClientError::Cancelled => Err(ClientError::Cancelled),
                ClientError::Connection(reason) => {
                    let advanced = if self.resumed {
                        self.received > self.existing
                    } else {
                        self.received > 0
                    };
                    Ok(DownloadAttempt::RetryConnection { advanced, reason })
                }
                other => Err(other),
            };
        }
        if self.cancel.is_tripped() {
            return Err(ClientError::Cancelled);
        }
        if self.already_complete_on_416 {
            return Ok(DownloadAttempt::Done {
                bytes: self.received,
                content_type: self.content_type,
                resumed: true,
            });
        }
        if self.stale_on_416 {
            return Ok(DownloadAttempt::StalePart);
        }
        if self.status != 200 && self.status != 206 {
            let parsed = serde_json::from_slice::<Value>(&self.error_body).unwrap_or(Value::Null);
            return Err(server_error(self.status, &parsed));
        }
        if let Some(expected) = self.total
            && self.received != expected
        {
            return Ok(DownloadAttempt::RetryConnection {
                advanced: self.received > self.existing,
                reason: format!("download ended at {} of {expected} bytes", self.received),
            });
        }
        Ok(DownloadAttempt::Done {
            bytes: self.received,
            content_type: self.content_type,
            resumed: self.resumed,
        })
    }
}

impl StreamConsumer for DownloadSink<'_> {
    fn on_head(&mut self, head: &StreamHead) -> Result<(), ClientError> {
        self.status = head.status;
        self.content_type = head.content_type.clone();
        match head.status {
            206 => {
                if self.existing == 0 {
                    return Err(ClientError::Connection("unexpected 206 without Range".into()));
                }
                if let Some(range) = head.content_range.as_deref()
                    && let Some(start) = parse_content_range_start(range)
                    && start != self.existing
                {
                    return Err(ClientError::Connection(format!(
                        "server answered Content-Range starting at {start}, expected {}",
                        self.existing
                    )));
                }
                self.total = head
                    .content_range
                    .as_deref()
                    .and_then(parse_content_range_total)
                    .or_else(|| head.content_length.map(|len| self.existing.saturating_add(len)));
                let file = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(self.part)
                    .map_err(|error| ClientError::Connection(error.to_string()))?;
                self.file = Some(file);
                self.received = self.existing;
                self.resumed = true;
                Ok(())
            }
            200 => {
                let file = std::fs::OpenOptions::new()
                    .create(true)
                    .write(true)
                    .truncate(true)
                    .open(self.part)
                    .map_err(|error| ClientError::Connection(error.to_string()))?;
                self.file = Some(file);
                self.received = 0;
                self.total = head.content_length;
                self.resumed = false;
                Ok(())
            }
            416 => {
                let server_total = head.content_range.as_deref().and_then(parse_content_range_total);
                if server_total == Some(self.existing) && self.existing > 0 {
                    self.already_complete_on_416 = true;
                    self.received = self.existing;
                    self.total = server_total;
                    self.resumed = true;
                } else {
                    self.stale_on_416 = true;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn on_chunk(&mut self, chunk: &[u8]) -> Result<(), ClientError> {
        if self.cancel.is_tripped() {
            return Err(ClientError::Cancelled);
        }
        if let Some(file) = self.file.as_mut() {
            file.write_all(chunk).map_err(|error| ClientError::Connection(error.to_string()))?;
            self.received = self.received.saturating_add(chunk.len() as u64);
            (self.progress)(DownloadProgress {
                received: self.received,
                total: self.total,
            });
            return Ok(());
        }
        if self.error_body.len() < 64 * 1024 {
            let room = (64 * 1024_usize).saturating_sub(self.error_body.len());
            self.error_body.extend_from_slice(&chunk[..chunk.len().min(room)]);
        }
        Ok(())
    }
}

fn parse_content_range_start(header: &str) -> Option<u64> {
    let rest = header.trim().strip_prefix("bytes ")?;
    let (range, _) = rest.split_once('/')?;
    let (start, _) = range.split_once('-')?;
    start.trim().parse::<u64>().ok()
}

fn parse_content_range_total(header: &str) -> Option<u64> {
    let rest = header.trim().strip_prefix("bytes ")?;
    let (_, total) = rest.split_once('/')?;
    total.trim().parse::<u64>().ok()
}

/// What one server answer to an upload chunk means, decoded once here for every client:
/// the blocking [`Client`]'s loop and a phone's own queue both walk their transfers through
/// this, so the two cannot drift from what the two-process harness proves.
pub(crate) enum UploadStep {
    /// The file landed: the published name, and the digest the server verified.
    Saved { saved: String, sha256: String },
    /// The transfer continues; the cursor moves to this count.
    Continue(u64),
    /// The server refused, and said why (or said nothing useful).
    Fail(ClientError),
}

/// Decode one answer to an upload chunk, from the position the chunk claimed (`start`).
/// A `200` that names `saved` ends the transfer; a `200` or `409` that names a count past
/// where the client already is moves the cursor; everything else is the server's own
/// refusal, carried as a typed error.
pub(crate) fn upload_step(response: Response, start: u64) -> UploadStep {
    let body = match response.json() {
        Ok(body) => body,
        Err(error) => return UploadStep::Fail(error),
    };
    match response.status {
        200 => {
            if let Some(saved) = body.get("saved").and_then(Value::as_str) {
                UploadStep::Saved {
                    saved: saved.to_string(),
                    sha256: body.get("sha256").and_then(Value::as_str).unwrap_or_default().to_string(),
                }
            } else {
                let received = body.get("received").and_then(Value::as_u64).unwrap_or(0);
                if received > start {
                    UploadStep::Continue(received)
                } else {
                    UploadStep::Fail(ClientError::Server {
                        status: 200,
                        message: body
                            .get("error")
                            .and_then(Value::as_str)
                            .unwrap_or("the server acknowledged nothing")
                            .to_string(),
                    })
                }
            }
        }
        // A refusal that names a count past the cursor is an instruction to resume; one
        // that names no progress at all is a real failure.
        409 => match resume_from(&body) {
            Some(received) if received > start => UploadStep::Continue(received),
            _ => UploadStep::Fail(server_error(409, &body)),
        },
        _ => UploadStep::Fail(server_error(response.status, &body)),
    }
}

/// Interpret the server's answer to a completed (one-shot) upload, with the client's
/// keep-or-remove decision attached — the blocking client uses it.
pub(crate) fn finish_upload(response: Response, remove_after_upload: bool) -> Result<UploadAck, ClientError> {
    match upload_step(response, 0) {
        UploadStep::Saved { saved, sha256 } => Ok(UploadAck {
            saved,
            sha256,
            local_copy: local_copy(remove_after_upload),
        }),
        UploadStep::Fail(error) => Err(error),
        UploadStep::Continue(_) => Err(ClientError::Server {
            status: 200,
            message: "the one-shot upload answered as a partial".to_string(),
        }),
    }
}

/// The ranges that cover `total` bytes in chunks of `chunk`: `(start, end)` inclusive, each
/// start exactly where the last ended, so the server's `start != received_now` guard never
/// refuses a fresh client's next chunk.
pub(crate) fn chunk_ranges(total: u64, chunk: u64) -> Vec<(u64, u64)> {
    let chunk = chunk.max(1);
    let mut ranges = Vec::new();
    let mut start = 0;
    while start < total {
        let end = (start + chunk).min(total) - 1;
        ranges.push((start, end));
        start = end + 1;
    }
    ranges
}

/// What a `409` tells the client to do: continue from the count the server received.
pub(crate) fn resume_from(body: &Value) -> Option<u64> {
    body.get("received").and_then(Value::as_u64)
}

/// The keep-or-remove decision (SL-J05), applied client-side on the server's ack.
pub(crate) fn local_copy(remove_after_upload: bool) -> LocalCopy {
    if remove_after_upload { LocalCopy::Remove } else { LocalCopy::Keep }
}

/// A transfer id the server will accept: 1–64 characters of its safe alphabet, unique enough
/// across a session and stable enough across a resume that both sides mean the same file.
fn upload_id(name: &str, bytes: &[u8]) -> String {
    let mut entropy = name.as_bytes().to_vec();
    entropy.extend(bytes.len().to_le_bytes());
    entropy.extend(clock_entropy().to_le_bytes());
    format!("u{}", &sortlens_ai::sha256::to_hex(&sortlens_ai::sha256::digest(&entropy))[..24])
}

/// The clock part of the upload id's entropy.
fn clock_entropy() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_nanos() as u64)
        .unwrap_or(0)
}

/// The headers every chunk carries: the bearer token, the file name and transfer id, and the
/// digest on the chunk that completes the file.
pub(crate) fn upload_headers(item: &UploadItem, id: &str, sha: Option<&str>, token: &str) -> Vec<(String, String)> {
    let mut headers = vec![
        ("Authorization".to_string(), format!("Bearer {token}")),
        ("X-Filename".to_string(), item.name.clone()),
        ("X-Upload-Id".to_string(), id.to_string()),
        ("Content-Type".to_string(), "application/octet-stream".to_string()),
    ];
    if let Some(sha) = sha {
        headers.push(("X-Content-Sha256".to_string(), sha.to_string()));
    }
    headers
}

/// One photograph as the server's catalogue lists it (M8's remote library).
///
/// Deliberately narrower than the catalog's whole `Photo`: the wire carries what a phone's grid
/// and viewer paint — the id it asks the thumbnail route with, the name, the pixels, the file's
/// size and the review state — and none of the machine's paths a remote device has no use for.
///
/// It serializes so the phone can keep the last page it read across a launch (the page cache);
/// the wire's `page_from_result` stays the only reader of the desktop's own JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemotePhoto {
    /// The id a thumbnail request names.
    pub id: sortlens_core::PhotoId,
    /// The file's name, for the cell's label and the screen reader.
    pub name: String,
    /// Pixel width, zero until the desktop's scan read the file's metadata.
    pub width: u32,
    /// Pixel height, zero until the desktop's scan read the file's metadata.
    pub height: u32,
    /// Size in bytes.
    pub size: u64,
    /// The desktop's content identity for the file: the scan's cheap key over the head, the
    /// tail and the size (SL-J11.6). The phone keeps it so a later upload can compare what this
    /// computer already holds instead of sending the same bytes again. A page cached before the
    /// field reads `0`, which matches no file, so an older cache stays honest rather than fatal.
    #[serde(default)]
    pub key: u64,
    /// Stars, 0–5.
    pub rating: u8,
    /// The pick or reject mark, as the wire spells it (`"none"`, `"pick"`, `"reject"`).
    pub flag: String,
    /// The colour label the desktop holds for this photograph, if any (M9's label and keyword
    /// writes). The page already carries it; the phone only has to read it.
    pub label: Option<sortlens_core::ColorLabel>,
    /// The keywords the desktop holds for this photograph, in its catalogue's order.
    pub tags: Vec<String>,
}

/// One page of the desktop's library: the photographs in this window and how many the whole
/// filtered library holds, so the phone can say `3 of 412` without walking every page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemotePage {
    /// The photographs in this window, in the server's order.
    pub photos: Vec<RemotePhoto>,
    /// How many photographs match the same filter in total.
    pub total: usize,
    /// The offset this window starts at.
    pub offset: usize,
    /// The catalogue revision this window was read at (SL-J11.5). A write made from this page
    /// carries it back, so a desktop that has moved on refuses the stale intent instead of
    /// overwriting an edit the person never saw. A page restored from an older cache carries `0`,
    /// which the write path reads as "no revision to defend".
    #[serde(default)]
    pub rev: u64,
}

impl RemotePage {
    /// Offset of the next page, if the library holds one.
    #[must_use]
    pub fn next_offset(&self) -> Option<usize> {
        let end = self.offset + self.photos.len();
        (end < self.total && !self.photos.is_empty()).then_some(end)
    }
}

/// Interpret the answer to a `library.page` call.
pub fn page_answer(response: Response) -> Result<RemotePage, ClientError> {
    page_from_result(&call_answer(response)?)
}

/// Read a `library.page` result into a page. A photograph the answer cannot read is a refusal
/// of the whole page rather than a cell that silently vanishes: a phone that dropped a row would
/// print a count the grid does not have.
pub fn page_from_result(result: &Value) -> Result<RemotePage, ClientError> {
    let refused = |message: &str| ClientError::Server {
        status: 200,
        message: message.to_string(),
    };
    let read_u64 = |photo: &Value, key: &str| photo.get(key).and_then(Value::as_u64);
    let total = read_u64(result, "total").ok_or_else(|| refused("the page answer carried no total"))? as usize;
    let offset = read_u64(result, "offset").ok_or_else(|| refused("the page answer carried no offset"))? as usize;
    // The engine stamps every answer with the revision it looked at. An older wire that does not
    // carry one leaves the page at 0, and a write from it then makes no revision claim.
    let rev = read_u64(result, "rev").unwrap_or(0);
    let photos = result
        .get("photos")
        .and_then(Value::as_array)
        .ok_or_else(|| refused("the page answer carried no photographs"))?;
    let mut rows = Vec::with_capacity(photos.len());
    for photo in photos {
        let id = read_u64(photo, "id").ok_or_else(|| refused("a photograph in the page carried no id"))?;
        let name = photo.get("name").and_then(Value::as_str).unwrap_or_default();
        let size = read_u64(photo, "size").unwrap_or(0);
        let key = read_u64(photo, "key").unwrap_or(0);
        let rating = u8::try_from(read_u64(photo, "rating").unwrap_or(0).min(5)).unwrap_or(0);
        let flag = photo.get("flag").and_then(Value::as_str).unwrap_or("none").to_string();
        let label = photo
            .get("label")
            .and_then(Value::as_str)
            .and_then(|name| sortlens_core::ColorLabel::ALL.into_iter().find(|label| label.id() == name));
        let tags = photo
            .get("tags")
            .and_then(Value::as_array)
            .map(|rows| rows.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();
        rows.push(RemotePhoto {
            id: sortlens_core::PhotoId(id),
            name: name.to_string(),
            width: u32::try_from(read_u64(photo, "width").unwrap_or(0)).unwrap_or(0),
            height: u32::try_from(read_u64(photo, "height").unwrap_or(0)).unwrap_or(0),
            size,
            key,
            rating,
            flag,
            label,
            tags,
        });
    }
    Ok(RemotePage {
        photos: rows,
        total,
        offset,
        rev,
    })
}

/// How many rows a registry annotation moved, from a `photo.rate` or `photo.flag` answer.
/// A write with no count is refused rather than assumed to have landed: the phone paints
/// the row it was told about, never the one it hoped for.
fn changed_from_result(answer: &Value) -> Result<usize, ClientError> {
    answer
        .get("changed")
        .and_then(Value::as_u64)
        .map(|changed| changed as usize)
        .ok_or_else(|| ClientError::Server {
            status: 200,
            message: "the annotation answer carried no changed count".to_string(),
        })
}

/// Stamp an annotation call with the revision it read (SL-J11.5), so the desktop can refuse a
/// write made against a state it has moved past. `None` sends no key at all: a write taken from a
/// held copy has no revision to defend, and the desktop applies it last-writer-wins rather than
/// refusing an intent that predates every answer this phone has heard.
fn with_expect(params: &mut Value, expect: Option<u64>) {
    if let Some(rev) = expect.filter(|rev| *rev > 0) {
        params["expect"] = json!(rev);
    }
}

/// The server's error shape, as a typed failure.
fn server_error(status: u16, body: &Value) -> ClientError {
    ClientError::Server {
        status,
        message: body
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("the server refused the call")
            .to_string(),
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::tls::Pin;

    /// A held fingerprint puts TLS on the wire before the first request byte, so a paired
    /// phone cannot be read by whoever answers at the address; no fingerprint sends the plain
    /// HTTP request the loopback harness proves.
    #[test]
    fn a_pin_puts_tls_on_the_wire_before_any_request_byte() {
        use std::io::Read as _;
        fn first_bytes(on_the_wire: impl FnOnce(String)) -> [u8; 3] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
            let addr = listener.local_addr().expect("local addr");
            let seen = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().expect("a client");
                let mut head = [0u8; 3];
                stream.read_exact(&mut head).expect("the first bytes");
                head
            });
            on_the_wire(addr.to_string());
            seen.join().expect("the listener")
        }
        let pinned = first_bytes(|addr| {
            let mut wire = Wire::new(addr, Some(Pin::of_der(b"a certificate nobody minted"))).expect("a pinned wire is never refused");
            assert!(
                wire.request("GET", "/health", &[], &[]).is_err(),
                "an unanswered handshake is a refused request"
            );
        });
        assert_eq!(
            pinned[0], 0x16,
            "the first byte is a TLS handshake record, not the ASCII of GET: {pinned:?}"
        );
        let plain = first_bytes(|addr| {
            let mut wire = Wire::new(addr, None).expect("the loopback address is this machine");
            assert!(wire.request("GET", "/health", &[], &[]).is_err());
        });
        assert_eq!(&plain, b"GET", "without a pin the request is the plain HTTP one");
    }

    /// The LAN rule, applied where every route meets the wire: a fingerprint turns the wire into
    /// pinned TLS, and without one only this machine may still speak the plain HTTP link. A
    /// pairing code or a bearer token rides every request, so an address nobody pinned is refused
    /// before a byte leaves the phone.
    #[test]
    fn a_plain_link_off_this_machine_is_refused() {
        let refused = match Wire::new("192.168.1.20:52114", None) {
            Ok(_) => panic!("a LAN address at plain HTTP is not a wire this phone speaks"),
            Err(error) => error,
        };
        match &refused {
            ClientError::Plaintext { host } => {
                assert_eq!(host, "192.168.1.20", "the sentence names the computer");
            }
            other => panic!("a plain link off this machine is its own refusal: {other:?}"),
        }
        let sentence = refused.to_string();
        assert!(sentence.contains("192.168.1.20"), "the sentence names the computer: {sentence}");
        assert!(sentence.contains("fingerprint"), "it says what to do instead: {sentence}");
        assert!(
            Wire::new("computer.local:52114", None).is_err(),
            "a name is not proven local either"
        );
        assert!(
            Wire::new("0.0.0.0:8080", None).is_err(),
            "the wildcard bind is no address a phone dials"
        );
        // This machine may still use the plain wire: the simulator and the loopback harness.
        for local in ["127.0.0.1:52114", "127.10.0.2:8080", "[::1]:8443", "LOCALHOST:52114"] {
            assert!(Wire::new(local, None).is_ok(), "{local} is this machine");
        }
        // Off this machine the same address is the LAN rule: TLS, and only the certificate the
        // phone holds answers.
        assert!(
            matches!(
                Wire::new("192.168.1.20:52114", Some(Pin::of_der(b"a certificate nobody minted"))),
                Ok(Wire::Pinned(_))
            ),
            "a fingerprint puts TLS on the wire"
        );
    }

    /// A desktop on a second network is reached by name, and a name this phone cannot resolve is
    /// one sentence that names the desktop rather than the resolver's own words (M8's second-network
    /// route). The red case is the old transport, which passed the resolver error through as a
    /// connection refusal.
    #[test]
    fn a_desktop_name_that_cannot_be_resolved_is_its_own_sentence() {
        let error = connect("sortlens.invalid:52114", Duration::from_millis(250)).expect_err("a reserved name resolves nowhere");
        match &error {
            ClientError::Address { host } => {
                assert_eq!(host, "sortlens.invalid", "the typed host is kept, without its port");
            }
            other => panic!("a name that does not resolve is not a refused connection: {other:?}"),
        }
        let sentence = error.to_string();
        assert!(sentence.contains("sortlens.invalid"), "the sentence names the desktop: {sentence}");
        assert!(
            sentence.contains("could not be found on this network"),
            "the sentence says what is missing: {sentence}"
        );
        assert!(!sentence.contains("52114"), "the port is not part of the name: {sentence}");
        assert!(
            !sentence.contains("lookup address"),
            "the resolver's words are not a phone sentence: {sentence}"
        );
    }

    /// The chunk plan covers the file exactly once, contiguously, ending one byte short of
    /// the total: the shape the server's `start != received_now` guard demands.
    #[test]
    fn chunk_ranges_cover_the_file_once() {
        let ranges = chunk_ranges(10_000, 4_000);
        assert_eq!(ranges, vec![(0, 3_999), (4_000, 7_999), (8_000, 9_999)]);
        // An exact fit is one range, not a zero-byte tail.
        assert_eq!(chunk_ranges(4_000, 4_000), vec![(0, 3_999)]);
        // A one-byte file is one range, never empty and never start-end reversed.
        assert_eq!(chunk_ranges(1, 512), vec![(0, 0)]);
    }

    /// A page of the desktop's library reads into rows a phone can paint, and a row it cannot
    /// read refuses the page rather than vanishing from a count (M8's remote library).
    #[test]
    fn a_page_of_the_desktop_library_reads_into_rows_a_phone_can_paint() {
        let answer = json!({
            "ok": true,
            "result": {
                "total": 412,
                "offset": 2,
                "sort": "natural",
                "photos": [
                    {
                        "id": 7,
                        "name": "IMG_0007.jpg",
                        "width": 4032,
                        "height": 3024,
                        "size": 4_800_000,
                        "key": 1_234_567_890_123_456_789_u64,
                        "rating": 3,
                        "flag": "pick",
                        "label": "purple",
                        "tags": ["dunes", "shore"]
                    },
                    { "id": 9, "name": "IMG_0009.heic" }
                ]
            }
        });
        let response = Response {
            status: 200,
            body: answer.to_string().into_bytes(),
        };
        let page = page_answer(response).expect("the page reads");
        assert_eq!(page.total, 412, "the whole filtered library, not the window");
        assert_eq!(page.offset, 2);
        assert_eq!(page.photos.len(), 2);
        assert_eq!(page.photos[0].id, sortlens_core::PhotoId(7));
        assert_eq!(page.photos[0].name, "IMG_0007.jpg");
        assert_eq!((page.photos[0].width, page.photos[0].height), (4032, 3024));
        assert_eq!(
            page.photos[0].key, 1_234_567_890_123_456_789,
            "the page carries the computer's content key, which upload dedupe compares"
        );
        assert_eq!(page.photos[0].rating, 3);
        assert_eq!(page.photos[0].flag, "pick");
        assert_eq!(
            page.photos[0].label,
            Some(sortlens_core::ColorLabel::Purple),
            "the page carries the desktop's label"
        );
        assert_eq!(
            page.photos[0].tags,
            vec!["dunes".to_string(), "shore".to_string()],
            "and its keywords"
        );
        assert_eq!(page.photos[1].name, "IMG_0009.heic");
        assert_eq!(
            page.photos[1].key, 0,
            "a row with no key reads none, so a page cached before the field still opens"
        );
        assert_eq!(page.photos[1].flag, "none", "a missing flag is no mark, not a refusal");
        assert_eq!(page.photos[1].label, None, "a row with no label carries none");
        assert!(page.photos[1].tags.is_empty(), "and no keywords");
        assert_eq!(page.next_offset(), Some(4), "the window's end, not the offset plus one");
    }

    /// The upload dedupe's question (SL-J11.6): the phone asks `library.keys` with the selection
    /// it is about to send and reads back only the keys the desktop already holds. A malformed
    /// answer is refused rather than read as "not held", which would upload the file again.
    #[test]
    fn the_dedupe_question_names_the_keys_the_desktop_holds() {
        let mut client = Client::new(Scripted::with(vec![
            ok_json(json!({ "ok": true, "result": { "held": [9, 7] } })),
            error_json(200, json!({ "ok": true, "result": { "held": ["not a key"] } })),
        ]));
        client.token = Some("t".to_string());
        let held = client.held_keys(&[9, 7, 42]).expect("the desktop answers");
        assert_eq!(held, vec![7, 9], "the held subset, sorted");
        let (_, path, _, body) = &client.transport.requests[0];
        assert_eq!(path, "/api");
        let call: Value = serde_json::from_slice(body).expect("a JSON call");
        assert_eq!(call["method"], "library.keys", "the catalogue's own command, not a second API");
        assert_eq!(call["params"]["keys"], json!([9, 7, 42]), "the selection, in the caller's order");

        let broken = client.held_keys(&[7]).expect_err("a malformed key is refused");
        assert!(
            broken.to_string().contains("whole number"),
            "the refusal says what is wrong: {broken}"
        );
    }

    /// The phone's own question rides with `library.page`: a grid filtered to four stars and
    /// sorted by rating asks the desktop for that page, not for the whole library. The count the
    /// shelf prints is then the desktop's filtered total, so a filter cannot look applied and be
    /// ignored (M8's remote browse).
    #[test]
    fn a_page_carries_the_phones_filter_and_sort() {
        let answer = json!({
        "ok": true,
        "result": {
        "total": 1,
        "offset": 0,
        "sort": "rating",
        "photos": [{ "id": 7, "name": "beach.jpg", "width": 6000, "height": 4000 }]
        }
        });
        let mut client = Client::new(Scripted::with(vec![ok_json(answer)]));
        client.token = Some("tok-page".to_string());
        let filter = sortlens_catalog::Filter {
            text: "beach".to_string(),
            min_rating: 4,
            tags: vec!["summer".to_string()],
            kind: Some(sortlens_core::MediaKind::Image),
            ..sortlens_catalog::Filter::default()
        };
        let page = client
            .page_filtered(24, 10, &filter, sortlens_catalog::Sort::Rating)
            .expect("the page reads");
        assert_eq!(page.total, 1, "the desktop's filtered total, not the phone's");
        let (method, path, _headers, body) = &client.transport.requests[0];
        assert_eq!((method.as_str(), path.as_str()), ("POST", "/api"));
        let call: Value = serde_json::from_slice(body).expect("the call body is JSON");
        assert_eq!(call["method"], "library.page");
        assert_eq!(call["params"]["offset"], 24);
        assert_eq!(call["params"]["limit"], 10);
        assert_eq!(call["params"]["filter"]["text"], "beach");
        assert_eq!(call["params"]["filter"]["min_rating"], 4);
        assert_eq!(call["params"]["filter"]["kind"], "image");
        assert_eq!(call["params"]["sort"], "rating");
    }

    /// A photograph the answer cannot identify refuses the page: a phone that dropped the row
    /// would print a count the grid does not have.
    #[test]
    fn a_page_with_an_unreadable_photograph_is_refused() {
        let answer = json!({
            "ok": true,
            "result": { "total": 2, "offset": 0, "photos": [{ "id": 7, "name": "a.jpg" }, { "name": "b.jpg" }] }
        });
        let response = Response {
            status: 200,
            body: answer.to_string().into_bytes(),
        };
        let error = page_answer(response).expect_err("no id, no page");
        assert!(error.to_string().contains("no id"), "the refusal names the missing field: {error}");
    }

    /// A `409` is an instruction, not a failure: it names where the server's copy ends.
    #[test]
    fn a_409_names_where_to_resume() {
        let body = json!({ "ok": false, "error": "the chunk does not start where the file ends", "received": 4096 });
        assert_eq!(resume_from(&body), Some(4_096));
        // A refusal that names no count cannot move the cursor.
        assert_eq!(resume_from(&json!({ "ok": false, "error": "unknown id" })), None);
    }

    /// The keep-or-remove toggle (SL-J05) maps to the decision the client applies on the ack.
    #[test]
    fn the_ack_maps_the_toggle_to_keep_or_remove() {
        assert_eq!(local_copy(false), LocalCopy::Keep);
        assert_eq!(local_copy(true), LocalCopy::Remove);
        assert_eq!(LocalCopy::Keep.id(), "keep");
        assert_eq!(LocalCopy::Remove.id(), "remove");
    }

    /// A transfer id is inside the server's safe alphabet: 1-64 characters of A-Z a-z 0-9 - _.
    #[test]
    fn an_upload_id_fits_the_server_alphabet() {
        let item = UploadItem::new("PXL_20261124.jpg", vec![1, 2, 3], false);
        let id = &item.id;
        assert_eq!(id.len(), 25, "u + 24 hex");
        assert!(id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    }

    /// A snapshot call returns the exact string the answer carried — the state
    /// `Engine::open_memory` reopens, untouched.
    #[test]
    fn a_snapshot_call_returns_the_wire_state() {
        let mut client = Client::new(Scripted::with(vec![ok_json(json!({
            "ok": true, "result": { "snapshot": "{\"version\":3}" }
        }))]));
        client.token = Some("t".to_string());
        let snapshot = client.snapshot().expect("snapshot");
        assert_eq!(snapshot, "{\"version\":3}");
    }

    /// A refresh asks with the sequence it already holds; an unchanged computer answers that
    /// nothing changed instead of the catalogue, and a changed one still carries the whole state
    /// with its new sequence (SL-J11.4's cheapest delta).
    #[test]
    fn a_snapshot_asked_for_its_sequence_answers_unchanged_or_the_catalogue() {
        let mut client = Client::new(Scripted::with(vec![
            ok_json(json!({ "ok": true, "result": { "unchanged": true, "seq": 7 } })),
            ok_json(json!({ "ok": true, "result": { "snapshot": "{\"version\":3}", "seq": 9 } })),
        ]));
        client.token = Some("t".to_string());

        let answer = client.snapshot_since(7).expect("unchanged");
        assert!(matches!(answer, SnapshotAnswer::Same { seq: 7 }), "{answer:?}");
        let body: Value = serde_json::from_slice(&client.transport.requests[0].3).expect("the request body");
        assert_eq!(body["params"]["since"], 7, "the ask carries the sequence it holds");

        let answer = client.snapshot_since(7).expect("changed");
        match answer {
            SnapshotAnswer::Full { snapshot, seq } => {
                assert_eq!(snapshot, "{\"version\":3}");
                assert_eq!(seq, 9, "the answer names the sequence the snapshot carries");
            }
            SnapshotAnswer::Same { .. } => panic!("a changed library is a full answer"),
        }

        // An answer that says neither is not a snapshot: a client that painted it would keep a
        // copy it cannot date.
        let broken = snapshot_answer_from_result(&json!({ "seq": 3 })).expect_err("no state");
        assert!(broken.to_string().contains("no snapshot"), "{broken}");
    }

    /// A snapshot larger than one answer is read a page at a time and assembled into the one
    /// state the mirror stores (SL-J11.4). The walk asks for windows, keeps the first page's
    /// other state, and returns the rows once each in order.
    #[test]
    fn a_snapshot_can_be_read_a_page_at_a_time() {
        fn page(ids: &[u64], seq: u64, next: Option<usize>) -> Result<Response, ClientError> {
            let rows: Vec<Value> = ids.iter().map(|id| json!({ "id": id })).collect();
            let document = json!({ "schema": 3, "seq": seq, "roots": ["/photos"], "photos": rows });
            let mut result = json!({ "snapshot": document.to_string(), "seq": seq, "total": 5 });
            result["next"] = next.map_or(Value::Null, |next| json!(next));
            ok_json(json!({ "ok": true, "result": result }))
        }
        let mut client = Client::new(Scripted::with(vec![
            page(&[1, 2], 9, Some(2)),
            page(&[3, 4], 9, Some(4)),
            page(&[5], 9, None),
        ]));
        client.token = Some("t".to_string());

        let answer = client.snapshot_pages(Some(7), 2).expect("the walk ends");
        let SnapshotAnswer::Full { snapshot, seq } = answer else {
            panic!("three pages are a full answer")
        };
        assert_eq!(seq, 9);
        let document: Value = serde_json::from_str(&snapshot).expect("the assembled snapshot parses");
        let ids: Vec<u64> = document["photos"]
            .as_array()
            .expect("photos")
            .iter()
            .filter_map(|row| row["id"].as_u64())
            .collect();
        assert_eq!(ids, vec![1, 2, 3, 4, 5], "the pages arrive in order, once each");
        assert_eq!(document["roots"], json!(["/photos"]), "the first page's other state is kept");
        assert_eq!(document["schema"], 3);
        for (index, request) in client.transport.requests.iter().enumerate() {
            let body: Value = serde_json::from_slice(&request.3).expect("the request body");
            assert_eq!(body["params"]["limit"], 2);
            assert_eq!(body["params"]["offset"], json!([0, 2, 4][index]));
            assert_eq!(body["params"]["since"], 7, "every page asks for the edition it wants");
        }
    }

    /// Pages from two editions are not a snapshot: a desktop that changed while the walk was in
    /// flight must be read again, not glued into a catalogue no edition ever held.
    #[test]
    fn a_snapshot_page_from_another_edition_refuses_the_walk() {
        fn page(seq: u64, next: usize) -> Result<Response, ClientError> {
            let document = json!({ "schema": 3, "seq": seq, "photos": [{ "id": seq }] });
            ok_json(json!({ "ok": true, "result": { "snapshot": document.to_string(), "seq": seq, "next": next, "total": 5 } }))
        }
        let mut client = Client::new(Scripted::with(vec![page(9, 1), page(10, 2)]));
        client.token = Some("t".to_string());
        let error = client.snapshot_pages(None, 1).expect_err("two editions");
        assert!(error.to_string().contains("changed while it was being read"), "{error}");
    }

    /// A desktop older than the page arguments answers the whole catalogue with no `next`, which
    /// is the wire's answer and is kept as one, so this client still reads an older computer.
    #[test]
    fn a_desktop_without_paged_snapshots_still_answers_whole() {
        let mut client = Client::new(Scripted::with(vec![ok_json(json!({
            "ok": true, "result": { "snapshot": "{\"schema\":3,\"photos\":[]}", "seq": 4 }
        }))]));
        client.token = Some("t".to_string());
        let answer = client.snapshot_pages(None, 2).expect("the older answer");
        assert!(
            matches!(answer, SnapshotAnswer::Full { seq: 4, .. }),
            "the whole catalogue is kept as the whole catalogue"
        );
        let body: Value = serde_json::from_slice(&client.transport.requests[0].3).expect("the request body");
        assert_eq!(body["params"]["limit"], 2, "the page size is asked for even of an older computer");
    }

    /// The wire builders are the protocol: what the client builds is what the server
    /// answers, and the answers parse the same way. Pairing first.
    #[test]
    fn the_pair_wire_builds_the_request_and_parses_the_answer() {
        let request = pair_request("369369", "tablet");
        assert_eq!(request.method, "POST");
        assert_eq!(request.path, "/pair");
        let body: Value = serde_json::from_slice(&request.body).expect("JSON body");
        assert_eq!(body["code"], "369369");
        assert_eq!(body["device"], "tablet");
        let pairing =
            pair_answer(ok_json(json!({ "ok": true, "token": "tok-1", "device": "tablet" })).expect("response")).expect("pairing");
        assert_eq!(pairing.token, "tok-1");
        assert_eq!(pairing.device.as_deref(), Some("tablet"));
        // A refusal is the server's own reason; a 200 without a token is not a pairing.
        let error = pair_answer(error_json(401, json!({ "ok": false, "error": "wrong code" })).expect("response")).expect_err("refused");
        assert!(error.to_string().contains("wrong code"), "{error}");
        let error = pair_answer(ok_json(json!({ "ok": true })).expect("response")).expect_err("no token");
        assert!(error.to_string().contains("no token"), "{error}");
    }

    /// An installation's pairing request names the installation; a plain one keeps the older
    /// shape, so a caller that has no id is not sending an empty one.
    #[test]
    fn an_installation_pairing_request_carries_its_id_only_when_there_is_one() {
        let install = "0123456789abcdef".repeat(2);
        let request = pair_request_with_install("369369", "phone", &install);
        let body: Value = serde_json::from_slice(&request.body).expect("JSON body");
        assert_eq!(body["install"], install);
        let plain = pair_request("369369", "phone");
        let body: Value = serde_json::from_slice(&plain.body).expect("JSON body");
        assert!(body.get("install").is_none(), "a caller with no installation sends no field");
    }

    /// The client's installation-aware pairing sends the id and keeps the answer's token.
    #[test]
    fn pairing_with_an_installation_sends_it_and_keeps_the_token() {
        let mut client = Client::new(Scripted::with(vec![ok_json(json!({
            "ok": true, "token": "tok-2", "device": "phone"
        }))]));
        let install = "fedcba9876543210".repeat(2);
        client.pair_with_install("123456", "phone", &install).expect("pair");
        assert_eq!(client.token(), Some("tok-2"));
        let (_, _, _, body) = &client.transport.requests[0];
        let body: Value = serde_json::from_slice(body).expect("JSON body");
        assert_eq!(body["install"], install);
    }

    /// The `/api` wire: the token rides on the request, the result is what the answer
    /// carried, and a refusal is the server's own reason.
    #[test]
    fn the_call_wire_carries_the_token_and_parses_the_result() {
        let request = call_request("tok-1", "library.snapshot", &json!({}));
        assert_eq!(request.method, "POST");
        assert_eq!(request.path, "/api");
        assert!(
            request
                .headers
                .iter()
                .any(|(name, value)| name == "Authorization" && value == "Bearer tok-1")
        );
        let body: Value = serde_json::from_slice(&request.body).expect("JSON body");
        assert_eq!(body["method"], "library.snapshot");
        let result = call_answer(ok_json(json!({ "ok": true, "result": { "n": 2 } })).expect("response")).expect("result");
        assert_eq!(result["n"], 2);
        let error = call_answer(error_json(403, json!({ "ok": false, "error": "lacks read" })).expect("response")).expect_err("refused");
        assert!(error.to_string().contains("lacks read"), "{error}");
    }

    /// The snapshot is the string inside the `library.snapshot` result, and a result without
    /// one is refused, not swallowed.
    #[test]
    fn the_snapshot_is_the_string_inside_the_result() {
        let snapshot = snapshot_from_result(&json!({ "snapshot": "{\"v\":1}" })).expect("snapshot");
        assert_eq!(snapshot, "{\"v\":1}");
        let error = snapshot_from_result(&json!({ "n": 2 })).expect_err("no snapshot");
        assert!(error.to_string().contains("no snapshot"), "{error}");
    }

    /// The thumbnail wire: WebP, JPEG and legacy PNG bytes pass through untouched, the request
    /// advertises `Accept: image/webp`, and a 200 that is not an image (a JSON refusal or raw
    /// camera bytes) is a typed error, not pixels.
    #[test]
    fn the_thumbnail_wire_answers_an_image_or_a_typed_refusal() {
        let webp: Vec<u8> = b"RIFF\x24\x00\x00\x00WEBPVP8 payload".to_vec();
        let got = thumbnail_answer(Response {
            status: 200,
            body: webp.clone(),
        })
        .expect("webp thumbnail");
        assert_eq!(got, webp, "WebP bytes pass through untouched");

        let jpeg: Vec<u8> = b"\xff\xd8\xff\xe0\x00\x10JFIFpayload".to_vec();
        let got = thumbnail_answer(Response {
            status: 200,
            body: jpeg.clone(),
        })
        .expect("jpeg thumbnail");
        assert_eq!(got, jpeg, "JPEG bytes pass through untouched");

        let png: Vec<u8> = b"\x89PNG\r\n\x1a\npixels".to_vec();
        let got = thumbnail_answer(Response {
            status: 200,
            body: png.clone(),
        })
        .expect("legacy png thumbnail");
        assert_eq!(got, png, "legacy PNG bytes still pass through for older servers");

        let request = thumbnail_request("tok-1", sortlens_core::PhotoId(7), 256);
        assert_eq!(request.method, "GET");
        assert_eq!(request.path, "/thumb/7/256");
        assert!(request.body.is_empty());
        assert!(
            request
                .headers
                .iter()
                .any(|(name, value)| name == "Authorization" && value == "Bearer tok-1")
        );
        assert!(
            request
                .headers
                .iter()
                .any(|(name, value)| name.eq_ignore_ascii_case("accept") && value.contains("image/webp")),
            "thumbnail requests advertise WebP support: {:?}",
            request.headers
        );

        let error = thumbnail_answer(Response {
            status: 200,
            body: json!({ "ok": false, "error": "no such photo" }).to_string().into_bytes(),
        })
        .expect_err("not pixels");
        assert!(error.to_string().contains("no such photo"), "{error}");

        // Raw camera bytes or arbitrary non-image payloads must be refused as a typed error.
        for raw_bytes in [
            b"FUJIFILMCCD-RAW 0201".as_slice(),
            b"II\x2a\x00\x08\x00\x00\x00".as_slice(),
            b"\x00\x00\x00\x18ftypcrx ".as_slice(),
            b"plain text garbage".as_slice(),
        ] {
            let error = thumbnail_answer(Response {
                status: 200,
                body: raw_bytes.to_vec(),
            })
            .expect_err("raw or non-image payload must be refused");
            assert!(
                matches!(error, ClientError::Server { status: 200, .. }),
                "expected typed server refusal for {raw_bytes:?}, got {error}"
            );
        }
    }

    /// The shared step decoder is the one decision both clients walk: a completing answer
    /// is `Saved` with the published name and digest, an intermediate answer moves the
    /// cursor, and every refusal is the server's own reason.
    #[test]
    fn upload_step_decides_saved_continue_and_fail() {
        let saved = upload_step(
            ok_json(json!({ "ok": true, "received": 5, "saved": "photo.jpg", "sha256": "abc" })).expect("response"),
            0,
        );
        match saved {
            UploadStep::Saved { saved, sha256 } => {
                assert_eq!(saved, "photo.jpg");
                assert_eq!(sha256, "abc");
            }
            _ => panic!("a completing answer is Saved"),
        }
        let step = upload_step(ok_json(json!({ "ok": true, "received": 4_096 })).expect("response"), 0);
        assert_eq!(
            match step {
                UploadStep::Continue(n) => n,
                _ => panic!("intermediate is Continue"),
            },
            4_096
        );
        // A count at or behind the cursor is not progress; the server's reason carries.
        let error = upload_step(ok_json(json!({ "ok": true, "received": 0 })).expect("response"), 0);
        assert!(matches!(error, UploadStep::Fail(_)));
        let step = upload_step(
            error_json(
                409,
                json!({ "ok": false, "error": "the chunk does not start where the file ends", "received": 8_192 }),
            )
            .expect("response"),
            4_096,
        );
        assert_eq!(
            match step {
                UploadStep::Continue(n) => n,
                _ => panic!("a 409 with progress resumes"),
            },
            8_192
        );
        let error = upload_step(error_json(409, json!({ "ok": false, "error": "unknown id" })).expect("response"), 0);
        match error {
            UploadStep::Fail(ClientError::Server { status, message }) => {
                assert_eq!(status, 409);
                assert_eq!(message, "unknown id");
            }
            _ => panic!("a refusal without progress fails with the server's reason"),
        }
        let error = upload_step(
            error_json(413, json!({ "ok": false, "error": "the upload is past the limit" })).expect("response"),
            0,
        );
        assert!(matches!(error, UploadStep::Fail(_)));
    }

    /// A one-shot upload whose answer is not a completion is the server's own refusal.
    #[test]
    fn a_one_shot_answer_is_a_completion_or_the_server_s_reason() {
        let ack = finish_upload(
            ok_json(json!({ "ok": true, "received": 3, "saved": "kept.jpg", "sha256": "abc" })).expect("response"),
            false,
        )
        .expect("completed");
        assert_eq!(ack.saved, "kept.jpg");
        assert_eq!(ack.local_copy, LocalCopy::Keep);
        let error = finish_upload(ok_json(json!({ "ok": true, "received": 3 })).expect("response"), false).expect_err("no saved");
        assert!(error.to_string().contains("partial"), "{error}");
        let error = finish_upload(
            error_json(413, json!({ "ok": false, "error": "the upload is past the limit" })).expect("response"),
            false,
        )
        .expect_err("refused");
        assert!(error.to_string().contains("past the limit"), "{error}");
    }

    /// A remote rating and flag are the registry's own one-row writes under the token's scope:
    /// the phone sends `photo.rate`/`photo.flag`, and the answer's changed count is what proves
    /// the desktop stored it (M9's first rung).
    #[test]
    fn a_remote_rating_and_flag_are_one_row_under_the_tokens_scope() {
        let mut client = Client::new(Scripted::with(vec![
            ok_json(json!({ "ok": true, "result": { "changed": 1 } })),
            ok_json(json!({ "ok": true, "result": { "changed": 1 } })),
            error_json(403, json!({ "ok": false, "error": "this token lacks the annotate permission" })),
        ]));
        client.token = Some("t".to_string());
        assert_eq!(client.rate(sortlens_core::PhotoId(7), 5, None).expect("rate"), 1);
        assert_eq!(
            client
                .flag(sortlens_core::PhotoId(7), sortlens_core::Flag::Pick, None)
                .expect("flag"),
            1
        );
        // A refused write is the desktop's own sentence, and the caller never sees a count.
        let error = client.rate(sortlens_core::PhotoId(7), 5, None).expect_err("a refused write");
        assert!(error.to_string().contains("annotate"), "the desktop's reason travels: {error}");

        let sent: Vec<Value> = client
            .transport
            .requests
            .iter()
            .map(|request| serde_json::from_slice(&request.3).expect("a JSON call"))
            .collect();
        assert_eq!(sent[0]["method"], "photo.rate");
        assert_eq!(sent[0]["params"]["ids"], json!([7]), "one row, named by the row it came from");
        assert_eq!(sent[0]["params"]["stars"], 5);
        assert_eq!(sent[1]["method"], "photo.flag");
        assert_eq!(sent[1]["params"]["ids"], json!([7]));
        assert_eq!(sent[1]["params"]["flag"], "pick", "the wire spells the flag as the catalog does");

        // An answer with no count is refused rather than read as a write that landed.
        let mut quiet = Client::new(Scripted::with(vec![ok_json(json!({ "ok": true, "result": {} }))]));
        quiet.token = Some("t".to_string());
        let error = quiet.rate(sortlens_core::PhotoId(7), 2, None).expect_err("no count");
        assert!(error.to_string().contains("changed count"), "{error}");
    }

    /// A collection add is the registry's own `collection.addTo` under the same `annotate`
    /// scope (SL-J11.5): every row the person selected, the collection they chose, and — when the
    /// caller read them from a page — the revision that page was read at. The answer is the count
    /// the desktop moved, so a collection it does not hold is a refusal rather than a membership
    /// this phone would paint alone.
    #[test]
    fn a_remote_collection_add_names_the_rows_and_the_revision() {
        let mut client = Client::new(Scripted::with(vec![
            ok_json(json!({ "ok": true, "result": { "changed": 2 } })),
            error_json(404, json!({ "ok": false, "error": "no such collection: 9" })),
        ]));
        client.token = Some("t".to_string());
        assert_eq!(
            client
                .add_to_collection(
                    &[sortlens_core::PhotoId(4), sortlens_core::PhotoId(7)],
                    sortlens_core::CollectionId(3),
                    Some(7),
                )
                .expect("add"),
            2
        );
        let error = client
            .add_to_collection(&[sortlens_core::PhotoId(4)], sortlens_core::CollectionId(9), None)
            .expect_err("a collection the desktop does not hold");
        assert!(
            error.to_string().contains("no such collection"),
            "the desktop's reason travels: {error}"
        );

        let sent: Vec<Value> = client
            .transport
            .requests
            .iter()
            .map(|request| serde_json::from_slice(&request.3).expect("a JSON call"))
            .collect();
        assert_eq!(sent[0]["method"], "collection.addTo");
        assert_eq!(sent[0]["params"]["ids"], json!([4, 7]), "every row the person selected");
        assert_eq!(sent[0]["params"]["id"], 3, "the collection by its id");
        assert_eq!(sent[0]["params"]["expect"], 7, "the revision the page was read at");
        assert!(
            sent[1]["params"].get("expect").is_none(),
            "a mirror holds no revision to claim: {sent:?}"
        );
    }

    /// A write made from a page the phone read carries that page's revision (SL-J11.5): the
    /// desktop refuses it with a 409 when it has moved past the state the rows were painted from,
    /// and the client hands that refusal back with the server's own sentence. A write with no
    /// revision sends no `expect` key at all, so a change held while the desktop was away is not
    /// refused for a state it never saw.
    #[test]
    fn a_write_can_carry_the_revision_it_read() {
        let mut client = Client::new(Scripted::with(vec![
            ok_json(json!({ "ok": true, "result": { "changed": 1 } })),
            error_json(409, json!({ "ok": false, "error": "stale revision: expected 7, current 9" })),
            ok_json(json!({ "ok": true, "result": { "changed": 1 } })),
        ]));
        client.token = Some("t".to_string());
        assert_eq!(client.rate(sortlens_core::PhotoId(7), 5, Some(7)).expect("current"), 1);
        let error = client.rate(sortlens_core::PhotoId(7), 4, Some(7)).expect_err("stale");
        match error {
            ClientError::Server { status, message } => {
                assert_eq!(status, 409, "the stale refusal is the server's conflict");
                assert!(message.contains("stale revision"), "the sentence travels: {message}");
            }
            other => panic!("a stale write is the server's refusal: {other}"),
        }
        assert_eq!(client.rate(sortlens_core::PhotoId(7), 3, None).expect("no claim"), 1);

        let sent: Vec<Value> = client
            .transport
            .requests
            .iter()
            .map(|request| serde_json::from_slice(&request.3).expect("a JSON call"))
            .collect();
        assert_eq!(sent[0]["params"]["expect"], 7, "the revision the page was read at");
        assert_eq!(sent[1]["params"]["expect"], 7);
        assert!(
            sent[2]["params"].get("expect").is_none(),
            "no revision is no claim, not a claim of zero: {sent:?}"
        );
    }

    /// A remote colour label and keyword are the same kind of write as the rating and the flag:
    /// one row, the registry's own `photo.label`/`photo.keyword`, and the answer's changed count
    /// as the proof the desktop stored it (M9's label and keyword rung). A label of `None` clears
    /// it, which the wire spells as a null rather than a colour the catalogue would have to invent.
    #[test]
    fn a_remote_label_and_keyword_are_one_row_under_the_tokens_scope() {
        let mut client = Client::new(Scripted::with(vec![
            ok_json(json!({ "ok": true, "result": { "changed": 1 } })),
            ok_json(json!({ "ok": true, "result": { "changed": 1 } })),
            ok_json(json!({ "ok": true, "result": { "changed": 1 } })),
        ]));
        client.token = Some("t".to_string());
        assert_eq!(
            client
                .label(sortlens_core::PhotoId(7), Some(sortlens_core::ColorLabel::Green), None)
                .expect("label"),
            1
        );
        assert_eq!(client.label(sortlens_core::PhotoId(7), None, None).expect("clear"), 1);
        assert_eq!(client.keyword(sortlens_core::PhotoId(7), "dunes", true, None).expect("keyword"), 1);

        let sent: Vec<Value> = client
            .transport
            .requests
            .iter()
            .map(|request| serde_json::from_slice(&request.3).expect("a JSON call"))
            .collect();
        assert_eq!(sent[0]["method"], "photo.label");
        assert_eq!(sent[0]["params"]["ids"], json!([7]), "one row, named by the row it came from");
        assert_eq!(sent[0]["params"]["label"], "green", "the wire spells the label as the catalog does");
        assert_eq!(sent[1]["params"]["label"], Value::Null, "no label is a null, not a colour");
        assert_eq!(sent[2]["method"], "photo.keyword");
        assert_eq!(sent[2]["params"]["ids"], json!([7]));
        assert_eq!(sent[2]["params"]["tag"], "dunes");
        assert_eq!(sent[2]["params"]["add"], true);
        // An empty keyword is not a write, so it makes no call and changes nothing.
        assert_eq!(client.keyword(sortlens_core::PhotoId(7), "  ", true, None).expect("empty"), 0);
        assert_eq!(client.transport.requests.len(), 3, "the empty keyword never reached the wire");
    }

    /// A transport that records what it was asked and answers from a script, so the client's
    /// flow is testable without a server.
    type RecordedRequest = (String, String, Vec<(String, String)>, Vec<u8>);

    struct Scripted {
        answers: Vec<Result<Response, ClientError>>,
        requests: Vec<RecordedRequest>,
    }

    impl Scripted {
        fn with(answers: Vec<Result<Response, ClientError>>) -> Self {
            Self {
                answers,
                requests: Vec::new(),
            }
        }
    }

    impl Transport for Scripted {
        fn request(&mut self, method: &str, path: &str, headers: &[(String, String)], body: &[u8]) -> Result<Response, ClientError> {
            self.requests
                .push((method.to_string(), path.to_string(), headers.to_vec(), body.to_vec()));
            if self.answers.is_empty() {
                Err(ClientError::Connection("script exhausted".into()))
            } else {
                self.answers.remove(0)
            }
        }
    }

    fn ok_json(body: Value) -> Result<Response, ClientError> {
        Ok(Response {
            status: 200,
            body: body.to_string().into_bytes(),
        })
    }

    fn error_json(status: u16, body: Value) -> Result<Response, ClientError> {
        Ok(Response {
            status,
            body: body.to_string().into_bytes(),
        })
    }

    fn item(bytes: usize, remove: bool) -> UploadItem {
        UploadItem::new("photo.jpg", (0..bytes).map(|step| (step % 251) as u8).collect(), remove)
    }

    /// A file at or under the chunk size is one request, and the ack carries the
    /// keep-or-remove decision the toggle chose.
    #[test]
    fn a_small_upload_is_one_request_and_the_ack_carries_the_decision() {
        let mut client = Client::new(Scripted::with(vec![ok_json(json!({
            "ok": true, "received": 5, "saved": "photo.jpg", "sha256": "abc"
        }))]));
        client.token = Some("t".to_string());
        let ack = client.upload(&item(5, true)).expect("upload");
        assert_eq!(ack.saved, "photo.jpg");
        assert_eq!(ack.local_copy, LocalCopy::Remove);
        assert_eq!(client.transport.requests.len(), 1, "one request");
        let (method, path, headers, _) = &client.transport.requests[0];
        assert_eq!(method, "POST");
        assert_eq!(path, "/upload");
        let names: Vec<&str> = headers.iter().map(|(name, _)| name.as_str()).collect();
        assert!(names.contains(&"X-Content-Sha256"), "the one-shot carries the digest");
        assert!(!names.contains(&"Content-Range"), "no span for a one-shot");
    }

    /// A larger file is chunked in order, and a 409 moves the cursor instead of failing.
    #[test]
    fn a_409_mid_transfer_resumes_from_the_server_count() {
        let mut client = Client::new(Scripted::with(vec![
            ok_json(json!({ "ok": true, "received": 4, "total": 10 })),
            ok_json(json!({ "ok": true, "received": 10, "saved": "photo.jpg", "sha256": "abc" })),
        ]))
        .with_chunk_size(4);
        client.token = Some("t".to_string());
        let ack = client.upload(&item(10, false)).expect("upload");
        assert_eq!(ack.local_copy, LocalCopy::Keep);
        assert_eq!(client.transport.requests.len(), 2, "two chunks, not three");
        let first = &client.transport.requests[0].3;
        assert_eq!(first.len(), 4, "the first chunk is the first four bytes");
        let second_headers = &client.transport.requests[1].2;
        let range = second_headers
            .iter()
            .find(|(name, _)| name == "Content-Range")
            .map(|(_, value)| value.clone())
            .expect("the chunked request carries a span");
        assert_eq!(range, "bytes 4-7/10", "the 409's count is where the next chunk starts");
    }

    /// A 409 that names no progress at all is a failure, not an infinite loop.
    #[test]
    fn a_409_without_progress_fails_instead_of_looping() {
        let mut client = Client::new(Scripted::with(vec![error_json(
            409,
            json!({ "ok": false, "error": "the total does not match the upload in progress", "received": 0 }),
        )]))
        .with_chunk_size(4);
        client.token = Some("t".to_string());
        let error = client.upload(&item(10, false)).expect_err("refused");
        assert!(error.to_string().contains("does not match"), "the server's reason carries: {error}");
        assert_eq!(client.transport.requests.len(), 1, "one attempt, no loop");
    }

    /// Nothing is sent before the client is paired.
    #[test]
    fn an_unpaired_client_refuses_without_talking() {
        let mut client = Client::new(Scripted::with(Vec::new()));
        let error = client.upload(&item(5, false)).expect_err("not paired");
        assert!(error.to_string().contains("not paired"), "the refusal says why: {error}");
        assert!(client.transport.requests.is_empty(), "nothing reached the wire");
    }

    /// Revoking asks the desktop to forget this device's own token and drops the client's copy:
    /// a client that kept calling with a token the desktop just removed would only earn refusals.
    #[test]
    fn revoke_asks_the_desktop_to_forget_this_token_and_clears_it() {
        let mut client = Client::paired("tok-1", Scripted::with(vec![ok_json(json!({ "ok": true, "revoked": true }))]));
        client.revoke().expect("revoke");
        let (method, path, headers, body) = &client.transport.requests[0];
        assert_eq!(method, "POST");
        assert_eq!(path, "/revoke");
        assert!(
            headers
                .iter()
                .any(|(name, value)| name == "Authorization" && value == "Bearer tok-1"),
            "the call names the caller's own token: {headers:?}"
        );
        assert!(body.is_empty(), "a self-revoke names no other device");
        assert_eq!(client.token(), None, "the revoked token is not kept");
        assert_eq!(client.transport.requests.len(), 1, "one request");
    }

    /// A refusal is the desktop's answer, not a silent success: the client keeps the token
    /// because the desktop still holds it.
    #[test]
    fn a_refused_revoke_says_why_and_keeps_the_token() {
        let mut client = Client::paired(
            "tok-1",
            Scripted::with(vec![error_json(401, json!({ "ok": false, "error": "unknown token" }))]),
        );
        let error = client.revoke().expect_err("refused");
        assert!(error.to_string().contains("unknown token"), "{error}");
        assert_eq!(client.token(), Some("tok-1"), "a refused revoke removed nothing");
    }

    /// Pairing stores the token and the device name the server recorded.
    #[test]
    fn pairing_stores_the_token_and_device() {
        let mut client = Client::new(Scripted::with(vec![ok_json(json!({
            "ok": true, "token": "tok-1", "device": "phone"
        }))]));
        client.pair("123456", "phone").expect("pair");
        assert_eq!(client.token(), Some("tok-1"));
        assert_eq!(client.device(), Some("phone"));
    }

    /// A thumbnail request is `GET /thumb/<id>/<edge>` carrying the paired token and
    /// `Accept: image/webp`, and the answer's WebP bytes come back untouched.
    #[test]
    fn a_thumbnail_request_carries_the_token_and_returns_the_image() {
        let webp: Vec<u8> = b"RIFF\x24\x00\x00\x00WEBPVP8 rest".to_vec();
        let mut client = Client::new(Scripted::with(vec![Ok(Response {
            status: 200,
            body: webp.clone(),
        })]));
        client.token = Some("tok-1".to_string());
        let got = client.thumbnail(sortlens_core::PhotoId(7), 128).expect("thumbnail");
        assert_eq!(got, webp, "the bytes are not re-wrapped");
        let (method, path, headers, body) = &client.transport.requests[0];
        assert_eq!(method, "GET");
        assert_eq!(path, "/thumb/7/128");
        assert!(
            headers
                .iter()
                .any(|(name, value)| name == "Authorization" && value == "Bearer tok-1"),
            "the paired token rides on the request"
        );
        assert!(
            headers
                .iter()
                .any(|(name, value)| name.eq_ignore_ascii_case("accept") && value.contains("image/webp")),
            "the client requests WebP thumbnails"
        );
        assert!(body.is_empty(), "a GET carries no body");
    }

    /// An original request is `GET /original/<id>` carrying the paired token, and the
    /// photograph's own bytes come back untouched — the route a copy between sources uses,
    /// where `/thumb` carries pixels only at the detail tier.
    #[test]
    fn an_original_request_carries_the_token_and_returns_the_file() {
        let file: Vec<u8> = b"\xff\xd8\xff\xe0jpeg-bytes".to_vec();
        let mut client = Client::new(Scripted::with(vec![Ok(Response {
            status: 200,
            body: file.clone(),
        })]));
        client.token = Some("tok-1".to_string());
        let got = client.original(sortlens_core::PhotoId(7)).expect("original");
        assert_eq!(got, file, "the bytes are not re-wrapped");
        let (method, path, headers, body) = &client.transport.requests[0];
        assert_eq!(method, "GET");
        assert_eq!(path, "/original/7");
        assert!(
            headers
                .iter()
                .any(|(name, value)| name == "Authorization" && value == "Bearer tok-1"),
            "the paired token rides on the request"
        );
        assert!(body.is_empty(), "a GET carries no body");
    }

    /// Nothing is fetched before the client is paired, and a JSON refusal is a typed error.
    #[test]
    fn an_unpaired_original_refuses_and_a_json_refusal_names_the_server() {
        let mut client = Client::new(Scripted::with(Vec::new()));
        let error = client.original(sortlens_core::PhotoId(1)).expect_err("not paired");
        assert!(error.to_string().contains("not paired"), "the refusal says why: {error}");
        assert!(client.transport.requests.is_empty(), "nothing reached the wire");

        let mut client = Client::new(Scripted::with(vec![error_json(
            404,
            json!({ "ok": false, "error": "no such photo" }),
        )]));
        client.token = Some("t".to_string());
        let error = client.original(sortlens_core::PhotoId(999)).expect_err("refused");
        assert!(
            error.to_string().contains("404") && error.to_string().contains("no such photo"),
            "{error}"
        );
    }

    /// Nothing is fetched before the client is paired, and a JSON refusal is a typed error.
    #[test]
    fn an_unpaired_thumbnail_refuses_and_a_json_refusal_names_the_server() {
        let mut client = Client::new(Scripted::with(Vec::new()));
        let error = client.thumbnail(sortlens_core::PhotoId(1), 128).expect_err("not paired");
        assert!(error.to_string().contains("not paired"), "the refusal says why: {error}");
        assert!(client.transport.requests.is_empty(), "nothing reached the wire");

        let mut client = Client::new(Scripted::with(vec![error_json(
            404,
            json!({ "ok": false, "error": "no such photo" }),
        )]));
        client.token = Some("t".to_string());
        let error = client.thumbnail(sortlens_core::PhotoId(999), 128).expect_err("refused");
        assert!(
            error.to_string().contains("404") && error.to_string().contains("no such photo"),
            "{error}"
        );
    }

    /// A client with a keep-alive transport reuses a single TCP connection across consecutive
    /// thumbnail fetches rather than opening a fresh socket per cell (SL-J12 S4).
    #[test]
    fn the_client_reuses_its_socket_for_the_next_thumbnail() {
        use std::io::{Read as _, Write as _};
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr").to_string();
        let accepts = Arc::new(AtomicUsize::new(0));
        let accepts_server = Arc::clone(&accepts);

        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept single keep-alive socket");
            accepts_server.fetch_add(1, Ordering::SeqCst);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            for n in 1..=4_u8 {
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).expect("read req") == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                let mut body = b"RIFF\x10\x00\x00\x00WEBP".to_vec();
                body.push(n);
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/webp\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",
                    body.len()
                );
                stream.write_all(reply.as_bytes()).expect("write head");
                stream.write_all(&body).expect("write body");
                stream.flush().expect("flush");
            }
        });

        let mut client = Client::paired("tok-reuse", TcpTransport::new(addr));
        for n in 1..=4_u64 {
            let bytes = client.thumbnail(sortlens_core::PhotoId(n), 320).expect("thumb succeeds");
            assert_eq!(bytes.last().copied(), Some(n as u8));
        }
        assert_eq!(client.transport().connect_count(), 1, "one TCP connect served all four thumbnails");
        drop(client);
        server.join().expect("server finishes");
        assert_eq!(accepts.load(Ordering::SeqCst), 1, "the server accepted exactly one socket");
    }

    /// When the server closes an idle keep-alive socket between requests, the client reconnects
    /// once transparently and succeeds on the retry without surfacing a transient EOF (SL-J12 S4).
    #[test]
    fn a_closed_idle_connection_reconnects_once_and_succeeds() {
        use std::io::{Read as _, Write as _};
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr").to_string();
        let accepts = Arc::new(AtomicUsize::new(0));
        let accepts_server = Arc::clone(&accepts);

        let server = std::thread::spawn(move || {
            for round in 1..=2_u8 {
                let (mut stream, _) = listener.accept().expect("accept");
                accepts_server.fetch_add(1, Ordering::SeqCst);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).expect("read req") == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                let mut body = b"RIFF\x10\x00\x00\x00WEBP".to_vec();
                body.push(round);
                // Advertise keep-alive, then drop `stream` right after answering round 1 to
                // simulate an idle server close between requests.
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/webp\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",
                    body.len()
                );
                stream.write_all(reply.as_bytes()).expect("write head");
                stream.write_all(&body).expect("write body");
                stream.flush().expect("flush");
            }
        });

        let mut client = Client::paired("tok-reconnect", TcpTransport::new(addr));
        let first = client.thumbnail(sortlens_core::PhotoId(1), 320).expect("first thumb");
        assert_eq!(first.last().copied(), Some(1));
        assert_eq!(client.transport().connect_count(), 1);

        // Give the server thread a brief beat to close socket #1 cleanly so socket #1 is dead.
        std::thread::sleep(Duration::from_millis(25));

        let second = client
            .thumbnail(sortlens_core::PhotoId(2), 320)
            .expect("second thumb reconnects once after idle EOF");
        assert_eq!(second.last().copied(), Some(2));
        assert_eq!(client.transport().connect_count(), 2, "reconnected exactly once");
        drop(client);
        server.join().expect("server finishes");
        assert_eq!(accepts.load(Ordering::SeqCst), 2, "server accepted original plus one reconnect");
    }

    /// A download that drops mid-stream leaves the received prefix in `dest.part`, resumes with
    /// `Range: bytes=<offset>-`, appends the `206` remainder, and atomically renames to `dest`
    /// byte-for-byte equal with no `.part` file left behind (SL-J12 S7a).
    #[test]
    fn an_interrupted_download_resumes_and_ends_byte_equal() {
        struct DropOnceTransport {
            payload: Vec<u8>,
            cut: usize,
            dropped: bool,
            seen_ranges: Vec<Option<String>>,
        }

        impl Transport for DropOnceTransport {
            fn request(
                &mut self,
                _method: &str,
                _path: &str,
                _headers: &[(String, String)],
                _body: &[u8],
            ) -> Result<Response, ClientError> {
                unreachable!("Client::download must use request_stream, not buffered request")
            }

            fn request_stream(
                &mut self,
                method: &str,
                path: &str,
                headers: &[(String, String)],
                _body: &[u8],
                consumer: &mut dyn StreamConsumer,
            ) -> Result<StreamHead, ClientError> {
                assert_eq!(method, "GET");
                assert_eq!(path, "/original/7");
                let range = headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("range"))
                    .map(|(_, v)| v.clone());
                self.seen_ranges.push(range.clone());

                let total = self.payload.len() as u64;
                if let Some(range_val) = range {
                    let start: usize = range_val
                        .strip_prefix("bytes=")
                        .and_then(|s| s.strip_suffix('-'))
                        .and_then(|s| s.parse().ok())
                        .expect("valid open-ended Range header");
                    let remaining = &self.payload[start..];
                    let head = StreamHead {
                        status: 206,
                        content_length: Some(remaining.len() as u64),
                        content_range: Some(format!("bytes {start}-{}/{total}", self.payload.len() - 1)),
                        content_type: Some("image/x-adobe-dng".to_string()),
                        headers: vec![
                            (
                                "content-range".to_string(),
                                format!("bytes {start}-{}/{total}", self.payload.len() - 1),
                            ),
                            ("content-type".to_string(), "image/x-adobe-dng".to_string()),
                        ],
                    };
                    consumer.on_head(&head)?;
                    for chunk in remaining.chunks(16 * 1024) {
                        consumer.on_chunk(chunk)?;
                    }
                    Ok(head)
                } else {
                    let head = StreamHead {
                        status: 200,
                        content_length: Some(total),
                        content_range: None,
                        content_type: Some("image/x-adobe-dng".to_string()),
                        headers: vec![("content-type".to_string(), "image/x-adobe-dng".to_string())],
                    };
                    consumer.on_head(&head)?;
                    if !self.dropped {
                        self.dropped = true;
                        for chunk in self.payload[..self.cut].chunks(16 * 1024) {
                            consumer.on_chunk(chunk)?;
                        }
                        return Err(ClientError::Connection("simulated mid-stream drop".to_string()));
                    }
                    for chunk in self.payload.chunks(16 * 1024) {
                        consumer.on_chunk(chunk)?;
                    }
                    Ok(head)
                }
            }
        }

        let payload: Vec<u8> = (0..(256 * 1024 + 777)).map(|i| ((i * 31 + 17) & 0xff) as u8).collect();
        let cut = 90_000;
        let dir = std::env::temp_dir().join(format!("sortlens-s7a-resume-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let dest = dir.join("IMG_0007.dng");

        let transport = DropOnceTransport {
            payload: payload.clone(),
            cut,
            dropped: false,
            seen_ranges: Vec::new(),
        };
        let mut client = Client::paired("tok-dl", transport);
        let cancel = Abort::new();
        let mut updates = Vec::new();
        let done = client
            .download(sortlens_core::PhotoId(7), &dest, |p| updates.push(p), &cancel)
            .expect("download resumes and succeeds");

        assert_eq!(done.bytes, payload.len() as u64);
        assert!(done.resumed, "second attempt resumed via 206");
        assert_eq!(done.content_type.as_deref(), Some("image/x-adobe-dng"));
        assert_eq!(
            client.transport().seen_ranges,
            vec![None, Some(format!("bytes={cut}-"))],
            "first request had no Range; retry resumed from exact partial length"
        );
        assert_eq!(std::fs::read(&dest).expect("dest readable"), payload);
        assert!(!part_path(&dest).exists(), "no .part file remains after atomic rename");
        assert!(updates.last().is_some_and(|p| p.received == payload.len() as u64));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
