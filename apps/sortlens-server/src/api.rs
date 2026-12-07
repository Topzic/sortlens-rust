//! The routes: health, pairing, the allow-listed command call, and the upload protocol.

use crate::http::{Request, Response};
use crate::upload;
use serde_json::{Value, json};
use sortlens_core::PhotoId;
use sortlens_engine::Engine;
use sortlens_remote::allowlist;
use sortlens_remote::pairing::{PairError, PairingGate};
use sortlens_remote::tokens::{Permission, Permissions, TokenStore};
use sortlens_thumbs::derived::{self, DerivativeCache};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

/// The smallest edge a thumbnail request may ask for. Below it a browser is upscaling a
/// few pixels over a grid cell, which the client can do itself from a bigger answer.
const THUMB_MIN_EDGE: u32 = 16;
/// The largest edge: the full preview tier (`Tier::Full`, 2048 px). Anything larger belongs
/// on `/original`.
const THUMB_MAX_EDGE: u32 = derived::Tier::Full.edge();

/// Immutable projection of one catalog photograph used by read-only media routes (`/thumb`,
/// `/original`) so media workers never need to lock `&mut Engine` (SL-J12 S4).
#[derive(Debug, Clone)]
pub struct PhotoRow {
    pub root: PathBuf,
    pub rel: String,
    pub key: u64,
    #[allow(dead_code)]
    pub size: u64,
    #[allow(dead_code)]
    pub width: u32,
    #[allow(dead_code)]
    pub height: u32,
}

/// Immutable catalog projection swapped atomically after scans or catalog mutations.
pub type PhotoRows = Arc<HashMap<PhotoId, PhotoRow>>;

fn snapshot_rows(engine: &Engine) -> PhotoRows {
    let page = engine.page(&sortlens_engine::Filter::default(), sortlens_engine::Sort::Natural, 0, usize::MAX);
    let mut map = HashMap::with_capacity(page.photos.len());
    for photo in page.photos {
        map.insert(
            photo.id,
            PhotoRow {
                root: PathBuf::from(&photo.root),
                rel: photo.rel,
                key: photo.key,
                size: photo.size,
                width: photo.width,
                height: photo.height,
            },
        );
    }
    Arc::new(map)
}

/// The whole server: one engine behind a mutex for writes/queries, an immutable [`PhotoRows`]
/// snapshot for lock-free media reads, a token store, a pairing gate, and one derivative cache.
pub struct Server {
    engine: Mutex<Engine>,
    rows: RwLock<PhotoRows>,
    scanning: AtomicBool,
    tokens: RwLock<TokenStore>,
    gate: Mutex<PairingGate>,
    derivatives: DerivativeCache,
    prewarm: derived::Prewarmer,
    thumb_encodes: AtomicU64,
    /// Where uploads land.
    pub album: PathBuf,
    /// The scopes a newly paired device gets.
    pub grants: Permissions,
    /// The body cap the HTTP reader is given.
    pub max_upload: u64,
    /// Where the current pairing code is written, if the owner asked for the file.
    pub pairing_file: Option<PathBuf>,
}

/// The parts of a server that come from the command line.
pub struct ServerConfig {
    /// Where uploads land.
    pub album: PathBuf,
    /// Where encoded thumbnail derivatives live and their byte cap.
    pub derivatives: DerivativeCache,
    /// The scopes a newly paired device gets.
    pub grants: Permissions,
    /// The body cap the HTTP reader is given.
    pub max_upload: u64,
    /// Where the current pairing code is written, if the owner asked for the file.
    pub pairing_file: Option<PathBuf>,
}

impl Server {
    /// Assemble from the parts `main` parsed.
    pub fn new(mut engine: Engine, tokens: TokenStore, gate: PairingGate, config: ServerConfig) -> Self {
        engine.set_derivatives_dir(config.derivatives.dir().to_path_buf());
        let rows = snapshot_rows(&engine);
        let scanning = AtomicBool::new(engine.scan_progress().is_some());
        let prewarm = derived::Prewarmer::spawn(config.derivatives.clone(), derived::PrewarmConfig::default());
        Self {
            engine: Mutex::new(engine),
            rows: RwLock::new(rows),
            scanning,
            tokens: RwLock::new(tokens),
            gate: Mutex::new(gate),
            derivatives: config.derivatives,
            prewarm,
            thumb_encodes: AtomicU64::new(0),
            album: config.album,
            grants: config.grants,
            max_upload: config.max_upload,
            pairing_file: config.pairing_file,
        }
    }

    /// Notify the background pre-warmer that the desktop is active so it pauses until quiet.
    #[allow(dead_code)]
    pub fn report_desktop_activity(&self) {
        self.prewarm.pause_for_activity();
    }

    /// Run one non-blocking poll of the engine's scan worker: refreshes [`PhotoRows`] and triggers
    /// grid-tier pre-warming if a scan finished and the library is idle, without sleeping while
    /// holding the engine lock.
    pub fn pump_once(&self) -> bool {
        let (scan_completed, scanning, prewarm_items) = {
            let mut engine = self.engine.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut completed = false;
            while let Some(finished) = engine.poll() {
                if !finished.cancelled {
                    completed = true;
                }
            }
            let scanning = engine.scan_progress().is_some();
            self.scanning.store(scanning, Ordering::Relaxed);
            if completed {
                let fresh = snapshot_rows(&engine);
                if let Ok(mut guard) = self.rows.write() {
                    *guard = fresh;
                }
            }
            let items = if completed && !scanning && !engine.jobs().iter().any(|job| job.status.is_running()) {
                Some(collect_prewarm_items(&engine))
            } else {
                None
            };
            (completed, scanning, items)
        };
        if scanning {
            self.prewarm.pause_for_activity();
        } else if let Some(items) = prewarm_items {
            self.prewarm.enqueue_after_scan(items);
        } else if scan_completed {
            self.prewarm.pause_for_activity();
        }
        scanning
    }

    /// Drive the engine's finished background work until quiet and trigger grid-tier pre-warming
    /// after a completed scan whenever the library is idle.
    #[allow(dead_code)]
    pub fn pump(&self) {
        let mut quiet = 0u32;
        while quiet < 20 {
            if self.pump_once() {
                std::thread::sleep(std::time::Duration::from_millis(5));
                quiet = 0;
                continue;
            }
            quiet += 1;
        }
    }

    fn rows_snapshot(&self) -> PhotoRows {
        Arc::clone(&self.rows.read().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    /// How many thumbnail derivatives this server instance has decoded and encoded on cache misses.
    #[cfg(test)]
    #[must_use]
    pub fn thumb_encodes(&self) -> u64 {
        self.thumb_encodes.load(Ordering::Relaxed)
    }

    /// A fresh pairing code, printed and persisted.
    pub fn rotate_pairing(&self, code: String, now_unix: u64) {
        {
            let mut gate = self.gate.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            gate.rotate(code, now_unix);
        }
        self.write_pairing_file();
    }

    /// Record the current code in the pairing file, so the owner can find it without reading
    /// a terminal.
    fn write_pairing_file(&self) {
        let Some(path) = &self.pairing_file else { return };
        let gate = self.gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let text = format!("{}\n", gate.code());
        let tmp = path.with_extension("txt.tmp");
        let result = std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, path));
        if let Err(error) = result {
            eprintln!("could not write the pairing file: {error}");
        }
    }

    /// The pairing code, for the startup line and the tests.
    #[must_use]
    pub fn pairing_code(&self) -> String {
        self.gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).code().to_string()
    }

    /// Whether the current code is past its life.
    #[must_use]
    pub fn pairing_expired(&self, now_unix: u64) -> bool {
        self.gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).expired(now_unix)
    }

    /// How many devices are paired.
    #[must_use]
    pub fn paired_devices(&self) -> usize {
        self.tokens.read().unwrap_or_else(std::sync::PoisonError::into_inner).len()
    }

    /// Look up one photo's immutable row in tests.
    #[cfg(test)]
    #[must_use]
    pub fn photo_row(&self, id: PhotoId) -> Option<PhotoRow> {
        self.rows_snapshot().get(&id).cloned()
    }

    /// Serve one request concurrently across workers.
    pub fn handle(&self, request: &Request, now_unix: u64) -> Response {
        let user_activity = request.path != "/health";
        if user_activity {
            self.prewarm.begin_activity();
        }
        let response = self.route(request, now_unix);
        if user_activity {
            self.prewarm.end_activity();
        }
        response
    }

    fn route(&self, request: &Request, now_unix: u64) -> Response {
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/health") => self.health(),
            ("POST", "/pair") => self.pair(request, now_unix),
            ("POST", "/revoke") => self.revoke(request),
            ("POST", "/api") => self.api(request),
            ("POST", "/upload") => self.upload(request),
            ("GET", path) if path.starts_with("/upload/") => self.upload_status(request, &path["/upload/".len()..]),
            ("GET", path) if path.starts_with("/thumb/") => self.thumb(request, &path["/thumb/".len()..]),
            ("GET", path) if path.starts_with("/original/") => self.original(request, &path["/original/".len()..]),
            ("GET", path) if path.starts_with("/rendition/") => self.rendition(request, &path["/rendition/".len()..]),
            ("GET", "/") => Response::json(
                200,
                json!({ "ok": true, "name": "sortlens-server", "version": sortlens_remote::VERSION, "routes": ["/health", "/pair", "/revoke", "/api", "/upload", "/thumb", "/original", "/rendition"] }),
            ),
            ("GET", _) | ("POST", _) => Response::json(404, json!({ "ok": false, "error": "no such route" })),
            _ => Response::json(405, json!({ "ok": false, "error": "method not allowed" })),
        }
    }

    fn health(&self) -> Response {
        let scanning = self.scanning.load(Ordering::Relaxed);
        Response::json(
            200,
            json!({ "ok": true, "name": "sortlens-server", "version": sortlens_remote::VERSION, "scanning": scanning }),
        )
    }

    fn pair(&self, request: &Request, now_unix: u64) -> Response {
        let args: Value = match serde_json::from_slice(&request.body) {
            Ok(args) => args,
            Err(error) => return bad_request(format!("the body is not a JSON object: {error}")),
        };
        let code = args.get("code").and_then(Value::as_str).unwrap_or("");
        let device = args.get("device").and_then(Value::as_str).unwrap_or("device");
        // A phone states the installation it is pairing from, so a re-pair can replace that
        // installation's previous credential instead of leaving it valid. Older callers send
        // no field and keep the plain behaviour.
        let install = args.get("install").and_then(Value::as_str).unwrap_or("").trim();
        if !install.is_empty() && !sortlens_remote::tokens::install_id_is_valid(install) {
            return bad_request("an installation id is 32 to 64 lowercase hex characters".to_string());
        }
        // Draw the token's material before redeeming, so a host without a working random
        // source refuses to pair without spending the code.
        let entropy = match sortlens_remote::pairing::os_entropy() {
            Ok(entropy) => entropy,
            Err(error) => return Response::json(500, json!({ "ok": false, "error": error.to_string() })),
        };
        let redemption = {
            let mut gate = self.gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            gate.redeem(code, now_unix)
        };
        if let Err(error) = redemption {
            let status = match error {
                PairError::Expired => 410,
                PairError::Wrong { .. } | PairError::Locked => 401,
            };
            let left = if let PairError::Wrong { left } = error {
                json!(left)
            } else {
                Value::Null
            };
            return Response::json(status, json!({ "ok": false, "error": error.message(), "attempts_left": left }));
        }

        // The token draws 256 bits from the operating system's CSPRNG; the code itself is
        // only a human carrier and is never part of the token.
        let token = sortlens_remote::pairing::generate_token(&entropy);
        let issued = {
            let mut tokens = self.tokens.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            tokens.issue_for_install(token.clone(), device, install, self.grants, now_unix)
        };
        match issued {
            Ok(issued) => Response::json(
                200,
                json!({
                    "ok": true,
                    "token": token,
                    "device": issued.device,
                    "permissions": issued.permissions.to_list().iter().map(|p| p.id()).collect::<Vec<_>>(),
                }),
            ),
            Err(error) => Response::json(500, json!({ "ok": false, "error": error.to_string() })),
        }
    }

    /// `POST /revoke` (SL-J11.8): the device hands its own token back and the desktop removes
    /// exactly that row. The bearer names the row; there is no device list here and no field that
    /// could name another token. An unknown token is refused the same way the API refuses it, so
    /// the route cannot be used to ask which tokens exist.
    fn revoke(&self, request: &Request) -> Response {
        let Some(token) = request.bearer() else {
            return Response::json(401, json!({ "ok": false, "error": "no bearer token; pair first" }));
        };
        let revoked = {
            let mut tokens = self.tokens.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            tokens.revoke(token)
        };
        match revoked {
            Ok(true) => Response::json(200, json!({ "ok": true, "revoked": true })),
            Ok(false) => Response::json(401, json!({ "ok": false, "error": "unknown token" })),
            Err(error) => Response::json(500, json!({ "ok": false, "error": error.to_string() })),
        }
    }

    fn api(&self, request: &Request) -> Response {
        let Some(token) = request.bearer() else {
            return Response::json(401, json!({ "ok": false, "error": "no bearer token; pair first" }));
        };
        let device = {
            let tokens = self.tokens.read().unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(device) = tokens.find(token) else {
                return Response::json(401, json!({ "ok": false, "error": "unknown token" }));
            };
            device.clone()
        };
        let args: Value = match serde_json::from_slice(&request.body) {
            Ok(args) => args,
            Err(error) => return bad_request(format!("the body is not a JSON object: {error}")),
        };
        let method = args.get("method").and_then(Value::as_str).unwrap_or("");
        let params = args.get("params").cloned().unwrap_or(json!({}));
        let Some(permission) = allowlist::permission_for(method) else {
            // A method the wire does not accept says so without leaking whether it exists.
            return Response::json(403, json!({ "ok": false, "error": "the remote API does not accept this command" }));
        };
        if !device.permissions.covers(permission) {
            return Response::json(
                403,
                json!({ "ok": false, "error": format!("this token lacks the {} permission", permission.id()) }),
            );
        }
        // A cull applied from the wire stages only (SL-J11.5). `tag` writes the verdict and moves
        // no file; `trash` and `move` reach the owner's disk, which is the `delete` scope's
        // decision to grant, with the receipt that restores what it moved.
        if method == "cull.apply" {
            let mode = params.get("mode").and_then(Value::as_str).unwrap_or("trash");
            if mode != "tag" {
                return Response::json(
                    403,
                    json!({
                        "ok": false,
                        "error": "a cull over the wire stages only; removing originals needs a device paired with the delete scope",
                    }),
                );
            }
        }
        println!("remote {} {} ({})", device.device, method, permission.id());
        let outcome = {
            let mut engine = self.engine.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let outcome = engine.run(method, &params);
            self.scanning.store(engine.scan_progress().is_some(), Ordering::Relaxed);
            if outcome.is_ok() && may_mutate_rows(method) {
                let fresh = snapshot_rows(&engine);
                if let Ok(mut guard) = self.rows.write() {
                    *guard = fresh;
                }
            }
            outcome
        };
        match outcome {
            Ok(result) => Response::json(200, json!({ "ok": true, "result": result })),
            Err(error) => {
                let status = match &error {
                    sortlens_core::Error::StaleRevision { .. } => 409,
                    sortlens_core::Error::NoSuchPhoto(_) | sortlens_core::Error::NoSuchCollection(_) => 404,
                    _ => 200,
                };
                Response::json(status, json!({ "ok": false, "error": error.to_string() }))
            }
        }
    }

    fn upload(&self, request: &Request) -> Response {
        let device = match self.authorise(request, Permission::Upload) {
            Ok(device) => device,
            Err(response) => return response,
        };
        let range = upload::parse_range(request.header("content-range"));
        let id = request.header("x-upload-id").unwrap_or("");
        let name = request.header("x-filename").unwrap_or("");
        let sha = request.header("x-content-sha256");
        let chunk = upload::Chunk {
            id,
            raw_name: name,
            range,
            expected_sha: sha,
            body: &request.body,
            max_upload: self.max_upload,
        };
        let outcome = upload::ingest(&self.album, &chunk);
        println!("remote {} upload {} -> {}", device.device, id, outcome.status);
        Response::json(outcome.status, outcome.body)
    }

    fn upload_status(&self, request: &Request, id: &str) -> Response {
        if let Err(response) = self.authorise(request, Permission::Upload) {
            return response;
        }
        let outcome = upload::status(&self.album, id);
        Response::json(outcome.status, outcome.body)
    }

    /// One photograph's thumbnail derivative: `GET /thumb/<photo-id>/<edge>` under the paired
    /// token's `read` scope.
    ///
    /// Reads the immutable [`PhotoRows`] snapshot without touching the engine mutex, maps `edge`
    /// (`THUMB_MIN_EDGE..=THUMB_MAX_EDGE`) to the smallest quantised [`derived::Tier`] that covers
    /// it, negotiates lossy WebP or JPEG fallback, checks `If-None-Match` for `304 Not Modified`,
    /// and caches the encoded bytes keyed by `(photo.key, tier, format)`.
    fn thumb(&self, request: &Request, rest: &str) -> Response {
        let device = match self.authorise(request, Permission::Read) {
            Ok(device) => device,
            Err(response) => return response,
        };
        let (id, edge) = match parse_thumb_target(rest) {
            Ok(target) => target,
            Err(response) => return response,
        };
        let rows = self.rows_snapshot();
        let Some(photo) = rows.get(&id) else {
            return Response::json(404, json!({ "ok": false, "error": "no such photo" }));
        };
        let tier = derived::tier_for(edge);
        let format = derived::EncodedFormat::from_accept(request.header("accept"));
        let etag = derived::etag(photo.key, tier, format);
        let mut headers = vec![
            ("ETag", etag.clone()),
            ("Cache-Control", "immutable, max-age=31536000".to_string()),
            ("Vary", "Accept".to_string()),
            ("X-Sortlens-Tier", tier.edge().to_string()),
        ];

        if let Some(inm) = request.header("if-none-match")
            && derived::etag_matches(inm, &etag)
        {
            println!("remote {} thumb {} {}px tier={} 304", device.device, id, edge, tier.edge());
            return Response::not_modified(headers);
        }

        let path = photo.root.join(&photo.rel);
        if std::fs::metadata(&path).is_err() {
            return Response::json(404, json!({ "ok": false, "error": "the photo's file could not be read" }));
        }

        let (bytes, hit) = match self
            .derivatives
            .get_or_encode(photo.key, tier, format, || sortlens_thumbs::decode_file(&path, tier.edge()))
        {
            Ok(outcome) => outcome,
            Err(sortlens_core::Error::UnsupportedFormat(reason)) => {
                return Response::json(415, json!({ "ok": false, "error": format!("unsupported media format: {reason}") }));
            }
            Err(sortlens_core::Error::Invalid(reason)) => {
                return Response::json(
                    422,
                    json!({ "ok": false, "error": format!("the photo's file could not be decoded: {reason}") }),
                );
            }
            Err(_) => {
                return Response::json(404, json!({ "ok": false, "error": "the photo's file could not be read" }));
            }
        };
        if !hit {
            let encodes = self.thumb_encodes.fetch_add(1, Ordering::Relaxed) + 1;
            if encodes.is_multiple_of(32) || self.derivatives.budget() < 64 * 1024 * 1024 {
                let _ = self.derivatives.enforce_budget();
            }
        }
        let cache_state = if hit { "hit" } else { "miss" };
        headers.push(("X-Sortlens-Cache", cache_state.to_string()));
        println!(
            "remote {} thumb {} {}px tier={} {} {cache_state} ({} B)",
            device.device,
            id,
            edge,
            tier.edge(),
            format.ext(),
            bytes.len()
        );
        Response::bytes_with(200, format.mime(), bytes, headers)
    }

    /// One photograph's own file as the bytes the catalog holds: `GET /original/<photo-id>`
    /// under the paired token's `read` scope. Streams in 64 KiB chunks directly from disk without
    /// buffering the file in RAM, and honours HTTP `Range: bytes=<start>-[<end>]` for resume
    /// (SL-J12 S7a).
    fn original(&self, request: &Request, rest: &str) -> Response {
        let device = match self.authorise(request, Permission::Read) {
            Ok(device) => device,
            Err(response) => return response,
        };
        let Ok(id_value) = rest.parse::<u64>() else {
            return Response::json(400, json!({ "ok": false, "error": "the path is /original/<photo-id>" }));
        };
        let id = PhotoId(id_value);
        let rows = self.rows_snapshot();
        let Some(photo) = rows.get(&id) else {
            return Response::json(404, json!({ "ok": false, "error": "no such photo" }));
        };
        let path = photo.root.join(&photo.rel);
        let Ok(mut file) = std::fs::File::open(&path) else {
            return Response::json(404, json!({ "ok": false, "error": "the photo's file could not be read" }));
        };
        let Ok(meta) = file.metadata() else {
            return Response::json(404, json!({ "ok": false, "error": "the photo's file could not be read" }));
        };
        let total = meta.len();
        let content_type = original_content_type(&photo.rel);
        if let Some(range_header) = request.header("range") {
            match parse_byte_range(range_header, total) {
                ByteRange::Valid { start, end } => {
                    if file.seek(SeekFrom::Start(start)).is_err() {
                        return Response::json(404, json!({ "ok": false, "error": "the photo's file could not be read" }));
                    }
                    let len = end - start + 1;
                    println!("remote {} original {} bytes {start}-{end}/{total}", device.device, id);
                    return Response::stream_with(
                        206,
                        content_type,
                        len,
                        file.take(len),
                        vec![
                            ("Accept-Ranges", "bytes".to_string()),
                            ("Content-Range", format!("bytes {start}-{end}/{total}")),
                        ],
                    );
                }
                ByteRange::Unsatisfiable => {
                    return range_not_satisfiable(total);
                }
            }
        }
        println!("remote {} original {} {} bytes", device.device, id, total);
        Response::stream_with(
            200,
            content_type,
            total,
            file.take(total),
            vec![("Accept-Ranges", "bytes".to_string())],
        )
    }

    /// Share renditions (SL-J12 S7b):
    /// - `GET /rendition/<id>/sizes`: JSON describing Original, Full JPEG, and Reduced JPEG with
    ///   exact byte counts and pixel dimensions, caching the generated renditions for immediate
    ///   reuse when the person chooses a format.
    /// - `GET /rendition/<id>/<edge>?format=jpeg&q=<n>`: cached rendition bytes with `ETag`,
    ///   `If-None-Match` (`304`), `Cache-Control`, and `Range` (`206`/`416`) support.
    fn rendition(&self, request: &Request, rest: &str) -> Response {
        let Some((id_text, tail)) = rest.split_once('/') else {
            return Response::json(
                400,
                json!({ "ok": false, "error": "the path is /rendition/<photo-id>/sizes or /rendition/<photo-id>/<edge>" }),
            );
        };
        let Ok(id_value) = id_text.parse::<u64>() else {
            return Response::json(400, json!({ "ok": false, "error": "the photo id is not a number" }));
        };
        let id = PhotoId(id_value);
        if tail == "sizes" {
            return self.rendition_sizes(request, id);
        }
        let Ok(edge) = tail.parse::<u32>() else {
            return Response::json(400, json!({ "ok": false, "error": "the edge is not a number" }));
        };
        if !(derived::RENDITION_MIN_EDGE..=derived::RENDITION_MAX_EDGE).contains(&edge) {
            return Response::json(
                400,
                json!({
                    "ok": false,
                    "error": format!(
                        "the edge is {} to {} pixels",
                        derived::RENDITION_MIN_EDGE,
                        derived::RENDITION_MAX_EDGE
                    )
                }),
            );
        }
        self.rendition_bytes(request, id, edge)
    }

    fn rendition_sizes(&self, request: &Request, id: PhotoId) -> Response {
        let device = match self.authorise(request, Permission::Read) {
            Ok(device) => device,
            Err(response) => return response,
        };
        let rows = self.rows_snapshot();
        let Some(photo) = rows.get(&id) else {
            return Response::json(404, json!({ "ok": false, "error": "no such photo" }));
        };
        let path = photo.root.join(&photo.rel);
        let Ok(meta) = std::fs::metadata(&path) else {
            return Response::json(404, json!({ "ok": false, "error": "the photo's file could not be read" }));
        };
        let original_bytes = meta.len();
        let full_edge = derived::RENDITION_FULL_EDGE;
        let full_q = derived::RENDITION_FULL_QUALITY;
        let reduced_edge = derived::RENDITION_REDUCED_EDGE;
        let reduced_q = derived::RENDITION_REDUCED_QUALITY;

        let Ok((full_bytes, full_hit)) =
            self.derivatives
                .get_or_encode_rendition(photo.key, full_edge, full_q, derived::EncodedFormat::Jpeg, || {
                    sortlens_thumbs::decode_file(&path, full_edge)
                })
        else {
            return Response::json(404, json!({ "ok": false, "error": "the photo's file could not be read" }));
        };
        let Ok((reduced_bytes, reduced_hit)) =
            self.derivatives
                .get_or_encode_rendition(photo.key, reduced_edge, reduced_q, derived::EncodedFormat::Jpeg, || {
                    sortlens_thumbs::decode_file(&path, reduced_edge)
                })
        else {
            return Response::json(404, json!({ "ok": false, "error": "the photo's file could not be read" }));
        };
        if !full_hit || !reduced_hit {
            let _ = self.derivatives.enforce_budget();
        }

        let (full_w, full_h) = derived::jpeg_dimensions(&full_bytes).unwrap_or((photo.width, photo.height));
        let (reduced_w, reduced_h) = derived::jpeg_dimensions(&reduced_bytes).unwrap_or((full_w, full_h));
        let (orig_w, orig_h) = if photo.width > 0 && photo.height > 0 {
            (photo.width, photo.height)
        } else {
            (full_w, full_h)
        };
        let name = std::path::Path::new(&photo.rel)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| photo.rel.clone());
        let (orig_format, orig_ext) = original_format_and_ext(&photo.rel);
        let orig_mime = original_content_type(&photo.rel);

        println!(
            "remote {} rendition sizes {} orig={}B full={}B reduced={}B",
            device.device,
            id,
            original_bytes,
            full_bytes.len(),
            reduced_bytes.len()
        );
        Response::json(
            200,
            json!({
                "ok": true,
                "id": id.0,
                "name": name,
                "choices": [
                    {
                        "kind": "original",
                        "format": orig_format,
                        "extension": orig_ext,
                        "mime": orig_mime,
                        "width": orig_w,
                        "height": orig_h,
                        "bytes": original_bytes,
                        "edge": Value::Null,
                        "quality": Value::Null
                    },
                    {
                        "kind": "full_jpeg",
                        "format": "JPEG",
                        "extension": "jpg",
                        "mime": "image/jpeg",
                        "width": full_w,
                        "height": full_h,
                        "bytes": full_bytes.len() as u64,
                        "edge": full_edge,
                        "quality": full_q
                    },
                    {
                        "kind": "reduced_jpeg",
                        "format": "JPEG",
                        "extension": "jpg",
                        "mime": "image/jpeg",
                        "width": reduced_w,
                        "height": reduced_h,
                        "bytes": reduced_bytes.len() as u64,
                        "edge": reduced_edge,
                        "quality": reduced_q
                    }
                ]
            }),
        )
    }

    fn rendition_bytes(&self, request: &Request, id: PhotoId, edge: u32) -> Response {
        let device = match self.authorise(request, Permission::Read) {
            Ok(device) => device,
            Err(response) => return response,
        };
        let format = match parse_rendition_format(request.query_param("format")) {
            Ok(fmt) => fmt,
            Err(resp) => return resp,
        };
        let quality = match parse_rendition_quality(request.query_param("q")) {
            Ok(q) => q,
            Err(resp) => return resp,
        };
        let rows = self.rows_snapshot();
        let Some(photo) = rows.get(&id) else {
            return Response::json(404, json!({ "ok": false, "error": "no such photo" }));
        };
        let etag = derived::rendition_etag(photo.key, edge, quality, format);
        let mut headers = vec![
            ("ETag", etag.clone()),
            ("Cache-Control", "immutable, max-age=31536000".to_string()),
            ("Accept-Ranges", "bytes".to_string()),
        ];
        if request.header("range").is_none()
            && request
                .header("if-none-match")
                .is_some_and(|header| derived::etag_matches(header, &etag))
        {
            return Response::not_modified(headers);
        }
        let path = photo.root.join(&photo.rel);
        let Ok((bytes, hit)) = self
            .derivatives
            .get_or_encode_rendition(photo.key, edge, quality, format, || sortlens_thumbs::decode_file(&path, edge))
        else {
            return Response::json(404, json!({ "ok": false, "error": "the photo's file could not be read" }));
        };
        if !hit {
            let _ = self.derivatives.enforce_budget();
        }
        let cache_state = if hit { "hit" } else { "miss" };
        headers.push(("X-Sortlens-Cache", cache_state.to_string()));
        let total = bytes.len() as u64;
        if let Some(range_header) = request.header("range") {
            match parse_byte_range(range_header, total) {
                ByteRange::Valid { start, end } => {
                    let slice = bytes[start as usize..=end as usize].to_vec();
                    let len = slice.len() as u64;
                    headers.push(("Content-Range", format!("bytes {start}-{end}/{total}")));
                    return Response::stream_with(206, format.mime(), len, std::io::Cursor::new(slice), headers);
                }
                ByteRange::Unsatisfiable => return range_not_satisfiable(total),
            }
        }
        println!(
            "remote {} rendition {} {}px q={} {} {cache_state} ({total} B)",
            device.device,
            id,
            edge,
            quality,
            format.ext()
        );
        Response::stream_with(200, format.mime(), total, std::io::Cursor::new(bytes), headers)
    }

    /// The device behind a bearer token with `permission` granted, or the reply to send.
    fn authorise(&self, request: &Request, permission: Permission) -> Result<sortlens_remote::tokens::DeviceToken, Response> {
        let Some(token) = request.bearer() else {
            return Err(Response::json(401, json!({ "ok": false, "error": "no bearer token; pair first" })));
        };
        let tokens = self.tokens.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(device) = tokens.find(token) else {
            return Err(Response::json(401, json!({ "ok": false, "error": "unknown token" })));
        };
        if !device.permissions.covers(permission) {
            return Err(Response::json(
                403,
                json!({ "ok": false, "error": format!("this token lacks the {} permission", permission.id()) }),
            ));
        }
        Ok(device.clone())
    }
}

fn collect_prewarm_items(engine: &Engine) -> Vec<derived::PrewarmItem> {
    let page = engine.page(&sortlens_engine::Filter::default(), sortlens_engine::Sort::Newest, 0, usize::MAX);
    page.photos
        .into_iter()
        .filter(|photo| !photo.missing)
        .map(|photo| derived::PrewarmItem {
            key: photo.key,
            path: PathBuf::from(&photo.root).join(&photo.rel),
        })
        .collect()
}

fn may_mutate_rows(method: &str) -> bool {
    matches!(
        method,
        "library.addFolder" | "library.removeRoot" | "library.rescan" | "photo.delete" | "cull.apply" | "cull.restore"
    )
}

/// Parsed single-range `Range: bytes=...` specification (RFC 9110 §14.1.2).
enum ByteRange {
    Valid { start: u64, end: u64 },
    Unsatisfiable,
}

fn parse_byte_range(header: &str, total: u64) -> ByteRange {
    if total == 0 {
        return ByteRange::Unsatisfiable;
    }
    let Some(spec) = header.trim().strip_prefix("bytes=") else {
        return ByteRange::Unsatisfiable;
    };
    if spec.contains(',') {
        return ByteRange::Unsatisfiable;
    }
    let Some((start_str, end_str)) = spec.split_once('-') else {
        return ByteRange::Unsatisfiable;
    };
    let start_str = start_str.trim();
    let end_str = end_str.trim();
    if start_str.is_empty() {
        let Ok(suffix) = end_str.parse::<u64>() else {
            return ByteRange::Unsatisfiable;
        };
        if suffix == 0 {
            return ByteRange::Unsatisfiable;
        }
        let start = total.saturating_sub(suffix);
        return ByteRange::Valid { start, end: total - 1 };
    }
    let Ok(start) = start_str.parse::<u64>() else {
        return ByteRange::Unsatisfiable;
    };
    if start >= total {
        return ByteRange::Unsatisfiable;
    }
    let end = if end_str.is_empty() {
        total - 1
    } else {
        let Ok(parsed_end) = end_str.parse::<u64>() else {
            return ByteRange::Unsatisfiable;
        };
        if parsed_end < start {
            return ByteRange::Unsatisfiable;
        }
        parsed_end.min(total - 1)
    };
    ByteRange::Valid { start, end }
}

fn range_not_satisfiable(total: u64) -> Response {
    Response::json_with(
        416,
        json!({ "ok": false, "error": "range not satisfiable" }),
        vec![
            ("Accept-Ranges", "bytes".to_string()),
            ("Content-Range", format!("bytes */{total}")),
        ],
    )
}

/// The media type a catalogued file's extension names, for the original route. The row keeps
/// the name the file had, and whoever copies it needs a type to decide what to do with it; a
/// container this build does not know is `application/octet-stream`, never a guess.
fn original_content_type(rel: &str) -> &'static str {
    let extension = std::path::Path::new(rel)
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("tif" | "tiff") => "image/tiff",
        Some("heic" | "heif") => "image/heic",
        Some("dng") => "image/x-adobe-dng",
        Some("cr2") => "image/x-canon-cr2",
        Some("cr3") => "image/x-canon-cr3",
        Some("nef") => "image/x-nikon-nef",
        Some("arw") => "image/x-sony-arw",
        Some("raf") => "image/x-fuji-raf",
        Some("rw2") => "image/x-panasonic-rw2",
        Some("orf") => "image/x-olympus-orf",
        Some("mov") => "video/quicktime",
        Some("mp4") => "video/mp4",
        _ => "application/octet-stream",
    }
}

fn parse_rendition_format(raw: Option<&str>) -> Result<derived::EncodedFormat, Response> {
    match raw.map(str::to_ascii_lowercase).as_deref() {
        None | Some("jpeg" | "jpg") => Ok(derived::EncodedFormat::Jpeg),
        Some("webp") => Ok(derived::EncodedFormat::WebP),
        Some(_) => Err(Response::json(
            400,
            json!({ "ok": false, "error": "supported rendition formats are jpeg and webp" }),
        )),
    }
}

fn parse_rendition_quality(raw: Option<&str>) -> Result<u8, Response> {
    let Some(text) = raw else {
        return Ok(85);
    };
    let Ok(q) = text.parse::<u8>() else {
        return Err(Response::json(400, json!({ "ok": false, "error": "quality q must be 1 to 100" })));
    };
    if !(1..=100).contains(&q) {
        return Err(Response::json(400, json!({ "ok": false, "error": "quality q must be 1 to 100" })));
    }
    Ok(q)
}

fn original_format_and_ext(rel: &str) -> (String, String) {
    let ext = std::path::Path::new(rel)
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| "bin".to_string());
    let label = match ext.as_str() {
        "jpg" | "jpeg" => "JPEG".to_string(),
        "tif" | "tiff" => "TIFF".to_string(),
        "heic" | "heif" => "HEIC".to_string(),
        other => other.to_ascii_uppercase(),
    };
    (label, ext)
}

fn parse_thumb_target(rest: &str) -> Result<(PhotoId, u32), Response> {
    let Some((id_text, edge_text)) = rest.split_once('/') else {
        return Err(Response::json(
            400,
            json!({ "ok": false, "error": "the path is /thumb/<photo-id>/<edge>" }),
        ));
    };
    let Ok(id_value) = id_text.parse::<u64>() else {
        return Err(Response::json(400, json!({ "ok": false, "error": "the photo id is not a number" })));
    };
    let Ok(edge) = edge_text.parse::<u32>() else {
        return Err(Response::json(400, json!({ "ok": false, "error": "the edge is not a number" })));
    };
    if !(THUMB_MIN_EDGE..=THUMB_MAX_EDGE).contains(&edge) {
        return Err(Response::json(
            400,
            json!({ "ok": false, "error": format!("the edge is {THUMB_MIN_EDGE} to {THUMB_MAX_EDGE} pixels") }),
        ));
    }
    Ok((PhotoId(id_value), edge))
}

fn bad_request(message: String) -> Response {
    Response::json(400, json!({ "ok": false, "error": message }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sortlens_testkit::Fixture;
    use std::time::Duration;

    fn test_server(name: &str) -> (Fixture, Server, String) {
        let fixture = Fixture::new(name);
        fixture.jpeg_detailed("Photos/a.jpg", 640, 480, 11);
        let library = fixture.root().join("library");
        let photos = fixture.root().join("Photos");
        let mut engine = Engine::open(&library).expect("open");
        engine
            .run("library.addFolder", &json!({ "path": photos.to_string_lossy() }))
            .expect("scan");
        while engine.poll().is_some() || engine.scan_progress().is_some() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut tokens = TokenStore::load(library.join("remote-tokens.json")).expect("tokens");
        let token = "a".repeat(64);
        tokens
            .issue_for_install(token.clone(), "phone", "", Permissions::from_list(&[Permission::Read]), 100)
            .expect("issue");
        let gate = PairingGate::new("123456".to_string(), 100, 600);
        let config = ServerConfig {
            album: fixture.root().join("inbox"),
            derivatives: DerivativeCache::new(library.join("derivatives"), 64 * 1024 * 1024),
            grants: Permissions::from_list(&[Permission::Read]),
            max_upload: 1024 * 1024,
            pairing_file: None,
        };
        let server = Server::new(engine, tokens, gate, config);
        (fixture, server, token)
    }

    #[test]
    fn thumb_encodes_counter_stays_at_one_on_cache_hit_and_304() {
        let (_fixture, server, token) = test_server("api-thumb-counter");
        let photo = server.photo_row(PhotoId(1)).expect("photo 1");
        let expected_etag = derived::etag(photo.key, derived::Tier::Grid, derived::EncodedFormat::WebP);

        let req = Request {
            method: "GET".to_string(),
            path: "/thumb/1/320".to_string(),
            query: None,
            http10: false,
            headers: vec![
                ("authorization".to_string(), format!("Bearer {token}")),
                ("accept".to_string(), "image/webp".to_string()),
            ],
            body: Vec::new(),
        };
        let first = server.handle(&req, 100);
        assert_eq!(first.status(), 200);
        assert_eq!(server.thumb_encodes(), 1, "first miss decodes and encodes once");

        let second = server.handle(&req, 100);
        assert_eq!(second.status(), 200);
        assert_eq!(second.body(), first.body());
        assert_eq!(server.thumb_encodes(), 1, "cache hit does zero recomputation");

        let cond = Request {
            method: "GET".to_string(),
            path: "/thumb/1/320".to_string(),
            query: None,
            http10: false,
            headers: vec![
                ("authorization".to_string(), format!("Bearer {token}")),
                ("accept".to_string(), "image/webp".to_string()),
                ("if-none-match".to_string(), expected_etag),
            ],
            body: Vec::new(),
        };
        let third = server.handle(&cond, 100);
        assert_eq!(third.status(), 304);
        assert!(third.body().is_empty());
        assert_eq!(server.thumb_encodes(), 1, "304 does zero recomputation");
    }

    struct CountingWriter {
        buf: Vec<u8>,
        writes: usize,
        largest_write: usize,
    }

    impl CountingWriter {
        fn new() -> Self {
            Self {
                buf: Vec::new(),
                writes: 0,
                largest_write: 0,
            }
        }
    }

    impl std::io::Write for CountingWriter {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            self.writes += 1;
            self.largest_write = self.largest_write.max(data.len());
            self.buf.extend_from_slice(data);
            Ok(data.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn split_http_response(raw: &[u8]) -> (String, &[u8]) {
        let pos = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("HTTP header separator present");
        let head = String::from_utf8_lossy(&raw[..pos]).into_owned();
        (head, &raw[pos + 4..])
    }

    fn test_server_with_large_original(name: &str, target_len: usize) -> (Fixture, Server, String, Vec<u8>) {
        let fixture = Fixture::new(name);
        let photo_path = fixture.jpeg_detailed("Photos/big.jpg", 640, 480, 17);
        let mut bytes = std::fs::read(&photo_path).expect("read seed jpeg");
        let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
        while bytes.len() < target_len {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            bytes.extend_from_slice(&state.to_le_bytes());
        }
        bytes.truncate(target_len);
        std::fs::write(&photo_path, &bytes).expect("write 5MB fixture");

        let library = fixture.root().join("library");
        let photos = fixture.root().join("Photos");
        let mut engine = Engine::open(&library).expect("open");
        engine
            .run("library.addFolder", &json!({ "path": photos.to_string_lossy() }))
            .expect("scan");
        while engine.poll().is_some() || engine.scan_progress().is_some() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut tokens = TokenStore::load(library.join("remote-tokens.json")).expect("tokens");
        let token = "b".repeat(64);
        tokens
            .issue_for_install(token.clone(), "phone", "", Permissions::from_list(&[Permission::Read]), 100)
            .expect("issue");
        let gate = PairingGate::new("123456".to_string(), 100, 600);
        let config = ServerConfig {
            album: fixture.root().join("inbox"),
            derivatives: DerivativeCache::new(library.join("derivatives"), 64 * 1024 * 1024),
            grants: Permissions::from_list(&[Permission::Read]),
            max_upload: 1024 * 1024,
            pairing_file: None,
        };
        let server = Server::new(engine, tokens, gate, config);
        (fixture, server, token, bytes)
    }

    #[test]
    fn an_original_is_streamed_in_chunks_not_read_whole() {
        let five_mb = 5 * 1024 * 1024 + 1234;
        let (_fixture, server, token, expected) = test_server_with_large_original("api-stream-5mb", five_mb);
        let req = Request {
            method: "GET".to_string(),
            path: "/original/1".to_string(),
            query: None,
            http10: false,
            headers: vec![("authorization".to_string(), format!("Bearer {token}"))],
            body: Vec::new(),
        };
        let mut response = server.handle(&req, 100);
        assert_eq!(response.status(), 200);
        let mut sink = CountingWriter::new();
        response.write_to_keep_alive(&mut sink, true).expect("write streamed response");
        let (head, body) = split_http_response(&sink.buf);
        assert!(head.contains("200 OK"), "head: {head}");
        assert!(head.contains(&format!("Content-Length: {}", expected.len())), "head: {head}");
        assert!(head.contains("Accept-Ranges: bytes"), "head: {head}");
        assert!(
            sink.writes > 10,
            "5 MB original must stream in chunks (64 KiB), saw {} writes (largest {} bytes)",
            sink.writes,
            sink.largest_write
        );
        assert!(
            sink.largest_write <= 64 * 1024,
            "single write must not buffer whole 5 MB file, largest write was {} bytes",
            sink.largest_write
        );
        assert_eq!(body, expected.as_slice(), "streamed body must equal the file byte-for-byte");
    }

    #[test]
    fn a_range_request_answers_206_with_the_remaining_bytes() {
        let len = 200 * 1024 + 321;
        let (_fixture, server, token, expected) = test_server_with_large_original("api-range-206", len);

        let offset = 70_000_usize;
        let req = Request {
            method: "GET".to_string(),
            path: "/original/1".to_string(),
            query: None,
            http10: false,
            headers: vec![
                ("authorization".to_string(), format!("Bearer {token}")),
                ("range".to_string(), format!("bytes={offset}-")),
            ],
            body: Vec::new(),
        };
        let mut response = server.handle(&req, 100);
        assert_eq!(response.status(), 206);
        let mut sink = CountingWriter::new();
        response.write_to_keep_alive(&mut sink, true).expect("write 206");
        let (head, body) = split_http_response(&sink.buf);
        assert!(head.contains("206 Partial Content"), "head: {head}");
        assert!(head.contains("Accept-Ranges: bytes"), "head: {head}");
        assert!(
            head.contains(&format!("Content-Range: bytes {offset}-{}/{}", len - 1, len)),
            "head: {head}"
        );
        assert!(head.contains(&format!("Content-Length: {}", len - offset)), "head: {head}");
        assert_eq!(body, &expected[offset..], "206 body must carry the remaining bytes");

        // Explicit start-end range.
        let bounded = Request {
            method: "GET".to_string(),
            path: "/original/1".to_string(),
            query: None,
            http10: false,
            headers: vec![
                ("authorization".to_string(), format!("Bearer {token}")),
                ("range".to_string(), "bytes=100-199".to_string()),
            ],
            body: Vec::new(),
        };
        let mut response = server.handle(&bounded, 100);
        assert_eq!(response.status(), 206);
        let mut sink = CountingWriter::new();
        response.write_to_keep_alive(&mut sink, true).expect("write bounded 206");
        let (head, body) = split_http_response(&sink.buf);
        assert!(head.contains(&format!("Content-Range: bytes 100-199/{len}")), "head: {head}");
        assert_eq!(body, &expected[100..=199]);

        // Out-of-bounds range must return 416 with Content-Range: bytes */<total>.
        let oob = Request {
            method: "GET".to_string(),
            path: "/original/1".to_string(),
            query: None,
            http10: false,
            headers: vec![
                ("authorization".to_string(), format!("Bearer {token}")),
                ("range".to_string(), format!("bytes={len}-")),
            ],
            body: Vec::new(),
        };
        let mut response = server.handle(&oob, 100);
        assert_eq!(response.status(), 416);
        let mut sink = CountingWriter::new();
        response.write_to_keep_alive(&mut sink, true).expect("write 416");
        let (head, _) = split_http_response(&sink.buf);
        assert!(head.contains("416 Range Not Satisfiable"), "head: {head}");
        assert!(head.contains(&format!("Content-Range: bytes */{len}")), "head: {head}");
    }

    #[test]
    fn rendition_sizes_and_rendition_route_cache_and_stream() {
        let (_fixture, server, token) = test_server("api-renditions");
        let sizes_req = Request {
            method: "GET".to_string(),
            path: "/rendition/1/sizes".to_string(),
            query: None,
            http10: false,
            headers: vec![("authorization".to_string(), format!("Bearer {token}"))],
            body: Vec::new(),
        };
        let sizes_resp = server.handle(&sizes_req, 100);
        assert_eq!(sizes_resp.status(), 200);
        let parsed: Value = serde_json::from_slice(sizes_resp.body()).expect("sizes json");
        assert_eq!(parsed["ok"], true);
        let choices = parsed["choices"].as_array().expect("three choices");
        assert_eq!(choices.len(), 3);
        assert_eq!(choices[0]["kind"], "original");
        assert_eq!(choices[1]["kind"], "full_jpeg");
        assert_eq!(choices[2]["kind"], "reduced_jpeg");

        let full_edge = choices[1]["edge"].as_u64().expect("full edge");
        let full_q = choices[1]["quality"].as_u64().expect("full q");
        let full_bytes_reported = choices[1]["bytes"].as_u64().expect("full bytes");
        assert!(full_bytes_reported > 100);

        // Sharing after sizing must reuse cached bytes (`X-Sortlens-Cache: hit`) with exact length!
        let rend_req = Request {
            method: "GET".to_string(),
            path: format!("/rendition/1/{full_edge}"),
            query: Some(format!("format=jpeg&q={full_q}")),
            http10: false,
            headers: vec![("authorization".to_string(), format!("Bearer {token}"))],
            body: Vec::new(),
        };
        let mut rend_resp = server.handle(&rend_req, 100);
        assert_eq!(rend_resp.status(), 200);
        let mut sink = CountingWriter::new();
        rend_resp.write_to_keep_alive(&mut sink, true).expect("write rendition");
        let (head, body) = split_http_response(&sink.buf);
        assert!(
            head.contains("X-Sortlens-Cache: hit"),
            "must reuse rendition cached during /sizes: {head}"
        );
        assert!(head.contains("Content-Type: image/jpeg"), "head: {head}");
        assert!(head.contains("Accept-Ranges: bytes"), "head: {head}");
        assert!(body.starts_with(&[0xFF, 0xD8, 0xFF]), "valid JPEG magic");
        assert_eq!(body.len() as u64, full_bytes_reported, "exact byte match with /sizes");

        // Extract ETag and verify If-None-Match -> 304 Not Modified.
        let etag = head
            .lines()
            .find_map(|line| line.strip_prefix("ETag: "))
            .expect("ETag present")
            .trim()
            .to_string();
        let cond_req = Request {
            method: "GET".to_string(),
            path: format!("/rendition/1/{full_edge}"),
            query: Some(format!("format=jpeg&q={full_q}")),
            http10: false,
            headers: vec![
                ("authorization".to_string(), format!("Bearer {token}")),
                ("if-none-match".to_string(), etag),
            ],
            body: Vec::new(),
        };
        let cond_resp = server.handle(&cond_req, 100);
        assert_eq!(cond_resp.status(), 304);

        // Range request on /rendition returns 206 with the remaining bytes.
        let range_req = Request {
            method: "GET".to_string(),
            path: format!("/rendition/1/{full_edge}"),
            query: Some(format!("format=jpeg&q={full_q}")),
            http10: false,
            headers: vec![
                ("authorization".to_string(), format!("Bearer {token}")),
                ("range".to_string(), "bytes=128-".to_string()),
            ],
            body: Vec::new(),
        };
        let mut range_resp = server.handle(&range_req, 100);
        assert_eq!(range_resp.status(), 206);
        let mut range_sink = CountingWriter::new();
        range_resp.write_to_keep_alive(&mut range_sink, true).expect("write 206 rendition");
        let (rhead, rbody) = split_http_response(&range_sink.buf);
        assert!(rhead.contains("206 Partial Content"), "rhead: {rhead}");
        assert_eq!(rbody, &body[128..]);
    }
}
