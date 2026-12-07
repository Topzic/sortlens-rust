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
            ("GET", "/") => Response::json(
                200,
                json!({ "ok": true, "name": "sortlens-server", "version": sortlens_remote::VERSION, "routes": ["/health", "/pair", "/revoke", "/api", "/upload", "/thumb", "/original"] }),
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
    /// under the paired token's `read` scope. Reads the immutable [`PhotoRows`] snapshot without
    /// locking the engine mutex.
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
        let Ok(bytes) = std::fs::read(&path) else {
            return Response::json(404, json!({ "ok": false, "error": "the photo's file could not be read" }));
        };
        println!("remote {} original {} {} bytes", device.device, id, bytes.len());
        Response::bytes(200, original_content_type(&photo.rel), bytes)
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
        Some("mov") => "video/quicktime",
        Some("mp4") => "video/mp4",
        _ => "application/octet-stream",
    }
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
}
