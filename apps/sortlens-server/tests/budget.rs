//! SL-J12 Slice 8 end-to-end byte-budget test: a 1,000-photo library served by a real
//! `sortlens-server` process must paint a 12-cell first screen over a single keep-alive TCP
//! connection using `320 px` WebP thumbnails, with zero `/original` requests and total wire bytes
//! well under the §6 budget (`500 KB` cap, `≤ 300 KB` target; each cell `≤ 40 KB` cap, `≤ 25 KB`
//! target).

#![forbid(unsafe_code)]

use serde_json::json;
use sortlens_engine::Engine;
use sortlens_remote::client::{Client, ClientError, Response, TcpTransport, Transport};
use sortlens_testkit::Fixture;
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const LIBRARY_PHOTOS: usize = 1_000;
const FIRST_SCREEN_CELLS: usize = 12;
const GRID_EDGE: u32 = 320;
const GRID_CELL_TARGET_BYTES: usize = 25_000;
const GRID_CELL_CAP_BYTES: usize = 40_000;
const FIRST_SCREEN_TARGET_BYTES: usize = 300_000;
const FIRST_SCREEN_CAP_BYTES: usize = 500_000;

struct BudgetLibrary {
    _fixture: Fixture,
    library: PathBuf,
    album: PathBuf,
}

struct BudgetServer {
    child: Child,
    addr: String,
    code: String,
}

impl Drop for BudgetServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Recording wrapper around [`TcpTransport`] that logs every wire path and response body size
/// without altering keep-alive pooling or protocol framing.
struct RecordingTransport {
    inner: TcpTransport,
    paths: Vec<String>,
    total_body_bytes: usize,
}

impl RecordingTransport {
    fn new(addr: impl Into<String>) -> Self {
        Self {
            inner: TcpTransport::new(addr),
            paths: Vec::new(),
            total_body_bytes: 0,
        }
    }

    fn connect_count(&self) -> u64 {
        self.inner.connect_count()
    }
}

impl Transport for RecordingTransport {
    fn request(&mut self, method: &str, path: &str, headers: &[(String, String)], body: &[u8]) -> Result<Response, ClientError> {
        self.paths.push(path.to_string());
        let response = self.inner.request(method, path, headers, body)?;
        self.total_body_bytes += response.body.len();
        Ok(response)
    }
}

/// Build a 1,000-photo fixture library quickly:
/// - The first 12 photos (`IMG_0000.jpg`..`IMG_0011.jpg`) are distinct `1200x800` detailed JPEGs
///   so the first screen measures genuine photographic WebP compression rather than solid fills.
/// - The remaining 988 photos clone a small valid detailed JPEG with a distinct 4-byte suffix
///   after EOI (`FF D9`) so every file has a unique content key and the full library builds and
///   scans in a couple of seconds.
fn build_thousand_photo_library(name: &str) -> BudgetLibrary {
    let fixture = Fixture::new(name);
    for idx in 0..FIRST_SCREEN_CELLS {
        let rel = format!("Photos/IMG_{idx:04}.jpg");
        fixture.jpeg_detailed(&rel, 1200, 800, 1_000 + idx as u64);
    }

    let seed_path = fixture.jpeg_detailed("seed/template.jpg", 64, 48, 9_999);
    let template = std::fs::read(&seed_path).expect("template JPEG readable");
    let _ = std::fs::remove_dir_all(fixture.root().join("seed"));

    let photos_dir = fixture.root().join("Photos");
    let mut buf = Vec::with_capacity(template.len() + 4);
    for idx in FIRST_SCREEN_CELLS..LIBRARY_PHOTOS {
        buf.clear();
        buf.extend_from_slice(&template);
        buf.extend_from_slice(&(idx as u32).to_le_bytes());
        let path = photos_dir.join(format!("IMG_{idx:04}.jpg"));
        std::fs::write(&path, &buf).expect("write fixture photo");
    }

    let library = fixture.root().join("library");
    let album = fixture.root().join("inbox");
    {
        let mut engine = Engine::open(&library).expect("library opens");
        engine
            .run("library.addFolder", &json!({ "path": photos_dir.to_string_lossy() }))
            .expect("scan starts");
        while engine.poll().is_some() || engine.scan_progress().is_some() {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(engine.stats().total, LIBRARY_PHOTOS, "all 1,000 fixtures indexed");
        engine.close().expect("library closes");
    }

    BudgetLibrary {
        _fixture: fixture,
        library,
        album,
    }
}

fn spawn_server(library: &BudgetLibrary, code: &str) -> BudgetServer {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sortlens-server"))
        .arg("--library")
        .arg(&library.library)
        .arg("--album")
        .arg(&library.album)
        .arg("--port")
        .arg("0")
        .arg("--code")
        .arg(code)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("sortlens-server starts");
    let stdout = child.stdout.take().expect("stdout piped");
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let shared = Arc::clone(&lines);
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            shared.lock().expect("lines lock").push(line);
        }
    });

    let mut addr = None;
    let mut announced_code = None;
    for _ in 0..500 {
        std::thread::sleep(Duration::from_millis(20));
        let buffer = lines.lock().expect("lines lock").clone();
        for line in buffer {
            if let Some(rest) = line.strip_prefix("listening http://") {
                addr = Some(rest.trim().to_string());
            }
            if let Some(rest) = line.strip_prefix("pairing ") {
                announced_code = Some(rest.trim().to_string());
            }
        }
        if addr.is_some() && announced_code.is_some() {
            break;
        }
    }

    BudgetServer {
        child,
        addr: addr.expect("server printed listening address"),
        code: announced_code.expect("server printed pairing code"),
    }
}

fn header_value(head: &str, name: &str) -> Option<String> {
    head.lines().skip(1).find_map(|line| {
        let (k, v) = line.split_once(':')?;
        k.trim().eq_ignore_ascii_case(name).then(|| v.trim().to_string())
    })
}

fn read_framed_response(stream: &mut TcpStream) -> (u16, String, Vec<u8>) {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        let n = stream.read(&mut byte).expect("read response header");
        assert!(n > 0, "keep-alive stream stayed open for response headers");
        head.push(byte[0]);
    }
    let head_text = String::from_utf8_lossy(&head[..head.len() - 4]).into_owned();
    let status: u16 = head_text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .expect("status line");
    let len = header_value(&head_text, "content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = vec![0u8; len];
    if status != 304 && len > 0 {
        stream.read_exact(&mut body).expect("read Content-Length body");
    }
    (status, head_text, body)
}

/// Verify on a single raw HTTP/1.1 keep-alive socket that every first-screen grid answer carries
/// `Content-Type: image/webp`, `X-Sortlens-Tier: 320`, `Connection: keep-alive`, a warm cache hit,
/// and stays inside the per-cell and 12-cell wire budgets.
fn assert_keep_alive_webp_headers(addr: &str, token: &str, ids: &[u64]) {
    let mut stream = TcpStream::connect(addr).expect("connect for header verification");
    stream.set_read_timeout(Some(Duration::from_secs(10))).expect("read timeout");

    let mut total_bytes = 0usize;
    for &id in ids {
        let req = format!(
            "GET /thumb/{id}/{GRID_EDGE} HTTP/1.1\r\nHost: sortlens\r\nAuthorization: Bearer {token}\r\nAccept: image/webp\r\n\r\n"
        );
        stream.write_all(req.as_bytes()).expect("write request");
        stream.flush().expect("flush request");

        let (status, head, body) = read_framed_response(&mut stream);
        assert_eq!(status, 200, "photo {id} answered 200: {head}");
        assert_eq!(
            header_value(&head, "content-type").as_deref(),
            Some("image/webp"),
            "photo {id} must answer image/webp: {head}"
        );
        assert_eq!(
            header_value(&head, "x-sortlens-tier").as_deref(),
            Some("320"),
            "photo {id} must answer tier 320: {head}"
        );
        assert_eq!(
            header_value(&head, "x-sortlens-cache").as_deref(),
            Some("hit"),
            "second pass over first screen must hit server derivative cache: {head}"
        );
        assert_eq!(
            header_value(&head, "connection").as_deref().map(str::to_ascii_lowercase).as_deref(),
            Some("keep-alive"),
            "server must preserve HTTP/1.1 keep-alive: {head}"
        );
        assert!(body.len() <= GRID_CELL_CAP_BYTES, "photo {id} exceeded 40 KB cap: {} B", body.len());
        total_bytes += body.len();
    }
    assert!(
        total_bytes <= FIRST_SCREEN_TARGET_BYTES,
        "12-cell warm screen exceeded 300 KB target: {total_bytes} B"
    );
}

#[test]
fn a_thousand_photo_library_first_screen_stays_under_the_byte_budget() {
    let library = build_thousand_photo_library("budget-1000-photos");
    let server = spawn_server(&library, "918273");

    let mut setup = Client::new(TcpTransport::new(&server.addr));
    setup.pair(&server.code, "phone").expect("pair setup client");
    let token = setup.token().expect("paired token").to_string();

    let mut device = Client::paired(token.clone(), RecordingTransport::new(&server.addr));

    // Step 1: fetch the first page of 12 rows from the 1,000-photo library.
    let page = device.page(0, FIRST_SCREEN_CELLS).expect("first screen page");
    assert_eq!(page.total, LIBRARY_PHOTOS, "library reports all 1,000 photos");
    assert_eq!(page.photos.len(), FIRST_SCREEN_CELLS, "first screen carries 12 grid cells");
    let distinct_keys: HashSet<u64> = page.photos.iter().map(|p| p.key).collect();
    assert_eq!(
        distinct_keys.len(),
        FIRST_SCREEN_CELLS,
        "all 12 first-screen cells must have distinct content keys"
    );

    // Step 2: fetch all 12 grid cells at 320 px WebP over the same keep-alive connection.
    let mut thumb_total_bytes = 0usize;
    let mut max_cell_bytes = 0usize;
    let mut ids = Vec::with_capacity(FIRST_SCREEN_CELLS);
    for photo in &page.photos {
        ids.push(photo.id.0);
        let bytes = device.thumbnail(photo.id, GRID_EDGE).expect("grid thumbnail");
        assert!(
            bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP",
            "photo {} must be valid WebP, got {:02x?}",
            photo.id.0,
            &bytes[..12.min(bytes.len())]
        );
        let decoded = sortlens_thumbs::decode_image(&bytes, GRID_EDGE).expect("WebP decodes cleanly");
        assert!(
            decoded.width <= GRID_EDGE && decoded.height <= GRID_EDGE,
            "decoded grid thumbnail fits within 320 px: {}x{}",
            decoded.width,
            decoded.height
        );
        assert!(
            bytes.len() <= GRID_CELL_CAP_BYTES,
            "photo {} grid cell {} B exceeds 40 KB cap",
            photo.id.0,
            bytes.len()
        );
        assert!(
            bytes.len() <= GRID_CELL_TARGET_BYTES,
            "photo {} grid cell {} B exceeds 25 KB target",
            photo.id.0,
            bytes.len()
        );
        max_cell_bytes = max_cell_bytes.max(bytes.len());
        thumb_total_bytes += bytes.len();
    }

    let transport = device.transport();
    assert!(
        thumb_total_bytes < FIRST_SCREEN_CAP_BYTES,
        "12-cell first screen ({thumb_total_bytes} B) exceeded 500 KB cap"
    );
    assert!(
        thumb_total_bytes <= FIRST_SCREEN_TARGET_BYTES,
        "12-cell first screen ({thumb_total_bytes} B) exceeded 300 KB target"
    );
    assert!(
        transport.total_body_bytes < FIRST_SCREEN_CAP_BYTES,
        "entire first screen including library.page JSON ({} B) exceeded 500 KB cap",
        transport.total_body_bytes
    );
    assert!(
        !transport.paths.iter().any(|path| path.starts_with("/original")),
        "first screen must never request /original: {:?}",
        transport.paths
    );
    assert_eq!(
        transport.paths.iter().filter(|path| path.starts_with("/thumb/")).count(),
        FIRST_SCREEN_CELLS,
        "exactly 12 /thumb requests made: {:?}",
        transport.paths
    );
    assert_eq!(
        transport.connect_count(),
        1,
        "keep-alive must reuse one TCP connection across library.page + 12 thumbnails"
    );

    // Step 3: verify HTTP response headers (`Content-Type: image/webp`, `X-Sortlens-Tier: 320`,
    // `Connection: keep-alive`, warm cache hit) on a single persistent stream.
    assert_keep_alive_webp_headers(&server.addr, &token, &ids);

    println!(
        "budget-1000: library={} photos, first_screen={} cells, thumb_bytes={} B (avg {} B, max {} B), total_wire_body={} B, connects={}",
        LIBRARY_PHOTOS,
        FIRST_SCREEN_CELLS,
        thumb_total_bytes,
        thumb_total_bytes / FIRST_SCREEN_CELLS,
        max_cell_bytes,
        transport.total_body_bytes,
        transport.connect_count()
    );
}
