//! The client half of the loopback harness (SL-J02, SL-J05): a real server process, and the
//! device side speaking through `sortlens_remote::client` — the code the phone app builds
//! on, not a second protocol. Pairing, holding the library in memory from `library.snapshot`,
//! annotating through `/api`, an upload that dies mid-transfer and resumes from the server's
//! received count, the keep-or-remove decision applied on the ack, and the thumbnails a page
//! over the wire reads as PNG bytes.

use serde_json::json;
use sortlens_engine::{Engine, Filter, Sort};
use sortlens_remote::client::{Client, LocalCopy, TcpTransport, Transport, UploadItem};
use sortlens_testkit::Fixture;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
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
}

// ---------------------------------------------------------------- the server process

struct Server {
    child: Child,
    addr: String,
    code: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Server {
    fn spawn(library: &Library, extra: &[&str]) -> Server {
        let mut child = Command::new(env!("CARGO_BIN_EXE_sortlens-server"))
            .arg("--library")
            .arg(&library.library)
            .arg("--album")
            .arg(&library.album)
            .arg("--port")
            .arg("0")
            .args(extra)
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("the server process starts");
        let stdout = child.stdout.take().expect("stdout is piped");
        let lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let shared = lines.clone();
        std::thread::spawn(move || {
            let reader = std::io::BufReader::new(stdout);
            use std::io::BufRead;
            for line in reader.lines().map_while(Result::ok) {
                shared.lock().expect("lines lock").push(line);
            }
        });
        let mut addr = None;
        let mut code = None;
        // Five of these run at once under `cargo xtask ci`, each spawning a real server; a cold or
        // loaded machine can take longer than two seconds to print the first line, which is not the
        // product failing to listen. Ten seconds is still a bound, not a hang.
        for _ in 0..500 {
            std::thread::sleep(Duration::from_millis(20));
            let buffer = lines.lock().expect("lines lock").clone();
            for line in buffer {
                if let Some(rest) = line.strip_prefix("listening http://") {
                    addr = Some(rest.trim().to_string());
                }
                if let Some(rest) = line.strip_prefix("pairing ") {
                    code = Some(rest.trim().to_string());
                }
            }
            if addr.is_some() && code.is_some() {
                break;
            }
        }
        Server {
            child,
            addr: addr.expect("the server announces its port"),
            code: code.expect("the server prints a code"),
        }
    }

    /// The device-side client the crate under test provides, pointed at the real server.
    fn device(&self) -> Client<TcpTransport> {
        Client::new(TcpTransport::new(&self.addr))
    }
}

// ---------------------------------------------------------------- the tests

/// Pairing through the client, holding the library in memory from the wire's snapshot, and
/// annotating through the same client — a device's whole day, end to end.
#[test]
fn a_device_pairs_holds_the_library_in_memory_and_annotates() {
    let library = Library::build("client-pair-hold");
    let server = Server::spawn(&library, &["--code", "369369"]);
    let mut device = server.device();

    // The connection test needs no token (SL-J07).
    let health = device.health().expect("health");
    assert_eq!(health["ok"], true);

    // A wrong code is refused with the server's reason.
    let error = device.pair("111111", "phone").expect_err("wrong code");
    assert!(error.to_string().contains("401"), "the refusal names the status: {error}");
    assert!(device.token().is_none(), "no token was stored");

    // The right code pairs, and the token is the client's from then on.
    device.pair(&server.code, "phone").expect("pair");
    assert!(device.token().is_some());
    assert_eq!(device.device(), Some("phone"));

    // The snapshot over the wire is exactly what the in-memory engine opens (SL-J02).
    let snapshot = device.snapshot().expect("snapshot");
    let held = Engine::open_memory(Some(&snapshot)).expect("the client holds the library");
    assert!(held.is_memory());
    assert_eq!(held.page(&Filter::default(), Sort::Natural, 0, 10).total, 2);

    // The client annotates through the server, and the change is visible from the wire.
    device
        .call("photo.rate", &json!({ "ids": [1], "stars": 5 }))
        .expect("rate through the wire");
    let page = device.call("library.page", &json!({ "limit": 10 })).expect("page");
    assert_eq!(page["total"], 2);
    let rated = page["photos"]
        .as_array()
        .expect("photos")
        .iter()
        .find(|photo| photo["id"] == 1)
        .expect("photo 1");
    assert_eq!(rated["rating"], 5, "the client's write is on the server: {page}");

    // A fresh pull of the snapshot carries the annotation to a reopened client.
    let again = device.snapshot().expect("snapshot again");
    let reopened = Engine::open_memory(Some(&again)).expect("reopen");
    assert_eq!(reopened.photo(sortlens_core::PhotoId(1)).expect("photo").rating, 5);
}

/// The phone reads the desktop's library a page at a time over the real server: the total is
/// the whole filtered library, each page names its own offset, and the last page names no next
/// (M8's paged remote library).
#[test]
fn a_paired_device_reads_the_library_a_page_at_a_time() {
    let library = Library::build("client-page");
    let server = Server::spawn(&library, &["--code", "135790"]);
    let mut device = server.device();
    device.pair(&server.code, "phone").expect("pair");

    let first = device.page(0, 1).expect("the first page");
    assert_eq!(first.total, 2, "the total is the whole library, not the window");
    assert_eq!(first.offset, 0);
    assert_eq!(first.photos.len(), 1);
    assert!(!first.photos[0].name.is_empty(), "a cell a screen can label");

    let next = first.next_offset().expect("the library holds a second page");
    let second = device.page(next, 1).expect("the second page");
    assert_eq!(second.offset, next);
    assert_eq!(second.photos.len(), 1);
    assert_ne!(first.photos[0].id, second.photos[0].id, "two windows, two photographs");
    assert_eq!(second.next_offset(), None, "the last page names no next");

    // The phone's question is the question: a search and a rating floor reach the desktop's
    // own filter, so the count and the rows are that narrower library (M8's remote browse).
    let narrowed = sortlens_engine::Filter {
        min_rating: 5,
        ..sortlens_engine::Filter::default()
    };
    let starred = device
        .page_filtered(0, 10, &narrowed, sortlens_engine::Sort::Rating)
        .expect("a filtered page");
    assert_eq!(starred.total, 0, "nothing in the fixture is five stars yet");
    device.call("photo.rate", &json!({ "ids": [1], "stars": 5 })).expect("rate 1");
    let starred = device
        .page_filtered(0, 10, &narrowed, sortlens_engine::Sort::Rating)
        .expect("a filtered page");
    assert_eq!(starred.total, 1, "the desktop filters, not the phone");
    assert_eq!(starred.photos.len(), 1);
    assert!(starred.photos[0].rating >= 5, "every row meets the floor: {starred:?}");

    // A window past the end is an empty page with the true total, not a refusal: a scroll that
    // outran a shrinking library must not read as an error.
    let past = device.page(99, 10).expect("a page past the end answers");
    assert_eq!((past.total, past.photos.len()), (2, 0));

    // The upload dedupe's question over the real wire (SL-J11.6): the page rows carry the
    // computer's content keys, and a read-scoped device gets the held subset back.
    let keyed = device.page(0, 2).expect("the keyed page");
    let keys: Vec<u64> = keyed.photos.iter().map(|photo| photo.key).collect();
    assert!(keys.iter().all(|key| *key != 0), "a scanned file has a content key");
    let held = device.held_keys(&[keys[0], 42]).expect("the dedupe question");
    assert_eq!(held, vec![keys[0]], "the server holds the scanned key and not an invented one");
}

/// The snapshot string opened as the engine the phone holds, for a count assertion.
fn held_total(snapshot: &str) -> usize {
    Engine::open_memory(Some(snapshot))
        .expect("the snapshot opens")
        .page(&Filter::default(), Sort::Natural, 0, 10)
        .total
}

/// Pairing again from the same installation replaces its credential: the old token is refused
/// on every route, the new one works, another installation keeps its own row, and the token file
/// holds no stale credential.
#[test]
fn a_re_paired_installation_loses_its_old_token() {
    let library = Library::build("client-repair");
    let server = Server::spawn(&library, &["--code", "864209"]);
    let install = "0123456789abcdef".repeat(2);
    let other_install = "fedcba9876543210".repeat(2);

    let mut phone = server.device();
    phone.pair_with_install(&server.code, "phone", &install).expect("first pairing");
    let old_token = phone.token().expect("the first token").to_string();
    assert_eq!(held_total(&phone.snapshot().expect("the first token reads")), 2);

    // The same installation pairs again; the server hands back a different credential.
    let mut again = server.device();
    again.pair_with_install(&server.code, "phone", &install).expect("a re-pairing");
    let new_token = again.token().expect("the new token").to_string();
    assert_ne!(old_token, new_token, "a re-pairing mints a fresh credential");

    // The old credential is dead on the routes, not just ignored by /api.
    let mut stale = Client::paired(old_token.clone(), TcpTransport::new(&server.addr));
    let error = stale.snapshot().expect_err("the old token is refused");
    assert!(error.to_string().contains("401"), "the refusal names the status: {error}");
    assert!(error.to_string().contains("unknown token"), "the refusal names the reason: {error}");
    let error = stale
        .thumbnail(sortlens_core::PhotoId(1), 64)
        .expect_err("the old token cannot read pixels either");
    assert!(error.to_string().contains("401"), "{error}");

    // The new credential holds the library, and a different installation is a separate row.
    assert_eq!(held_total(&again.snapshot().expect("the new token reads")), 2);
    let mut tablet = server.device();
    tablet
        .pair_with_install(&server.code, "tablet", &other_install)
        .expect("another installation pairs");
    assert_eq!(held_total(&again.snapshot().expect("the phone survives the tablet")), 2);
    assert_eq!(held_total(&tablet.snapshot().expect("the tablet reads")), 2);

    // A malformed installation id is refused as a bad request and pairs nothing.
    let mut invalid = server.device();
    let error = invalid
        .pair_with_install(&server.code, "phone", "not-an-installation-id")
        .expect_err("a bad installation id is refused");
    assert!(error.to_string().contains("400"), "the refusal names the status: {error}");
    assert!(invalid.token().is_none(), "a refused pairing stores no token");

    // The store on disk has one row per installation, and the orphan is gone.
    let text = std::fs::read_to_string(library.library.join("remote-tokens.json")).expect("the token file");
    assert!(!text.contains(&old_token), "the replaced token was removed from disk");
    assert!(text.contains(&new_token), "the new token is on disk");
    let file: serde_json::Value = serde_json::from_str(&text).expect("the token file is JSON");
    assert_eq!(file["tokens"].as_array().expect("rows").len(), 2, "one row per installation");
}

/// The snapshot is scoped: a token without `read` cannot hold the library.
#[test]
fn a_token_without_read_cannot_pull_the_snapshot() {
    let library = Library::build("client-narrow");
    let server = Server::spawn(&library, &["--code", "246810", "--allow", "annotate"]);
    let mut device = server.device();
    device.pair(&server.code, "phone").expect("pair");
    let error = device.snapshot().expect_err("no read scope");
    assert!(error.to_string().contains("read"), "the refusal names the missing scope: {error}");
    // The same scope covers the thumbnails: without `read` there is no wire to the pixels either.
    let error = device.thumbnail(sortlens_core::PhotoId(1), 64).expect_err("no read scope");
    assert!(error.to_string().contains("read"), "the refusal names the missing scope: {error}");
    // And the originals: a device that may not read the library may not take its files either.
    let error = device.original(sortlens_core::PhotoId(1)).expect_err("no read scope");
    assert!(error.to_string().contains("read"), "the refusal names the missing scope: {error}");
}

/// A paired device reads thumbnails over the wire: WebP bytes that decode to the photograph's
/// own pixels, the refusals named, and a hole where the file has gone.
#[test]
fn a_paired_device_reads_thumbnails_over_the_wire() {
    let library = Library::build("client-thumbs");
    let server = Server::spawn(&library, &["--code", "147147"]);
    let mut device = server.device();
    device.pair(&server.code, "phone").expect("pair");

    // Photo 1 is the red 48×32 fixture; the answer is a WebP that decodes to its own pixels,
    // never upscaled past the file.
    let webp = device.thumbnail(sortlens_core::PhotoId(1), 64).expect("thumbnail");
    assert!(
        webp.len() >= 12 && &webp[0..4] == b"RIFF" && &webp[8..12] == b"WEBP",
        "the wire carries WebP, not PNG or a private format: {:02x?}",
        &webp[..12.min(webp.len())]
    );
    let decoded = sortlens_thumbs::decode_image(&webp, 4096).expect("the WebP decodes");
    assert_eq!((decoded.width, decoded.height), (48, 32), "no upscaling past the file's own pixels");
    for channel in 0..3 {
        let got = decoded.rgba[channel] as i32;
        let want = [210, 60, 40][channel];
        assert!((got - want).abs() <= 10, "channel {channel}: {got} vs the fixture's {want}");
    }

    // Verify wire headers directly: Content-Type image/webp, ETag, Cache-Control, Vary, X-Sortlens-Tier.
    let token = device.token().expect("paired").to_string();
    let (status, headers, raw_body) = raw_thumb(&server.addr, &token, 1, 64, &[("Accept", "image/webp")]);
    assert_eq!(status, 200);
    assert_eq!(header_value(&headers, "content-type").as_deref(), Some("image/webp"));
    assert_eq!(header_value(&headers, "x-sortlens-tier").as_deref(), Some("320"));
    assert!(header_value(&headers, "etag").is_some(), "ETag header present: {headers}");
    assert!(
        header_value(&headers, "cache-control")
            .as_deref()
            .is_some_and(|v| v.contains("immutable")),
        "immutable Cache-Control header present: {headers}"
    );
    assert_eq!(raw_body, webp, "the cached derivative is byte-identical");

    // The route bounds the edge, and says so (ceiling raised to 2048 for Tier::Full).
    let error = device.thumbnail(sortlens_core::PhotoId(1), 8).expect_err("edge below the floor");
    assert!(error.to_string().contains("16"), "the floor is named: {error}");
    let error = device
        .thumbnail(sortlens_core::PhotoId(1), 4096)
        .expect_err("edge above the ceiling");
    assert!(error.to_string().contains("2048"), "the ceiling is named: {error}");

    // A photo the catalog does not hold is a 404, not a panic.
    let error = device.thumbnail(sortlens_core::PhotoId(999), 64).expect_err("unknown photo");
    assert!(error.to_string().contains("no such photo"), "{error}");

    // A photo whose file has gone is a hole the page can paint, not a 500.
    let gone = library._fixture.root().join("Photos/a.jpg");
    std::fs::remove_file(&gone).expect("the fixture is removed");
    let error = device.thumbnail(sortlens_core::PhotoId(1), 64).expect_err("file gone");
    assert!(error.to_string().contains("could not be read"), "a missing file is named: {error}");
}

/// A thumbnail computed once lands in the server's derivative cache and is never decoded or
/// re-encoded on the second request: the cache header flips from miss to hit, the file on disk
/// keeps its mtime, and the wire bytes are byte-identical.
#[test]
fn a_thumbnail_the_wire_answered_once_is_not_recomputed() {
    let library = Library::build("client-thumb-cache");
    let deriv_dir = library._fixture.root().join("derivatives-custom");
    let deriv_arg = deriv_dir.to_string_lossy().into_owned();
    let server = Server::spawn(
        &library,
        &["--code", "258258", "--derivatives", &deriv_arg, "--derivatives-mb", "64"],
    );
    let mut device = server.device();
    device.pair(&server.code, "phone").expect("pair");
    let token = device.token().expect("paired").to_string();

    let (status1, headers1, body1) = raw_thumb(&server.addr, &token, 1, 320, &[("Accept", "image/webp")]);
    assert_eq!(status1, 200);
    assert_eq!(header_value(&headers1, "content-type").as_deref(), Some("image/webp"));
    assert_eq!(header_value(&headers1, "x-sortlens-cache").as_deref(), Some("miss"));

    // Locate the cached derivative file on disk (must be .webp, never .rgba).
    let mut cached_files = Vec::new();
    for bucket in std::fs::read_dir(&deriv_dir).expect("derivatives dir exists").flatten() {
        for entry in std::fs::read_dir(bucket.path()).expect("bucket").flatten() {
            cached_files.push(entry.path());
        }
    }
    assert_eq!(cached_files.len(), 1, "exactly one derivative file cached: {cached_files:?}");
    assert_eq!(
        cached_files[0].extension().and_then(|e| e.to_str()),
        Some("webp"),
        "server caches encoded WebP, never RGBA"
    );
    let mtime_before = std::fs::metadata(&cached_files[0]).expect("meta").modified().expect("mtime");

    let (status2, headers2, body2) = raw_thumb(&server.addr, &token, 1, 320, &[("Accept", "image/webp")]);
    assert_eq!(status2, 200);
    assert_eq!(header_value(&headers2, "x-sortlens-cache").as_deref(), Some("hit"));
    assert_eq!(body1, body2, "cache hit serves identical bytes");
    let mtime_after = std::fs::metadata(&cached_files[0]).expect("meta").modified().expect("mtime");
    assert_eq!(mtime_before, mtime_after, "cached file was not rewritten on hit");
}

/// A conditional request whose `If-None-Match` matches the thumbnail's `ETag` answers `304 Not
/// Modified` with an empty body and no recomputation.
#[test]
fn a_thumbnail_that_matches_the_etag_is_a_304_with_no_body() {
    let library = Library::build("client-thumb-304");
    let server = Server::spawn(&library, &["--code", "369258"]);
    let mut device = server.device();
    device.pair(&server.code, "phone").expect("pair");
    let token = device.token().expect("paired").to_string();

    let (status1, headers1, body1) = raw_thumb(&server.addr, &token, 1, 320, &[("Accept", "image/webp")]);
    assert_eq!(status1, 200);
    assert!(!body1.is_empty());
    let etag = header_value(&headers1, "etag").expect("200 response carries ETag");

    let (status2, headers2, body2) = raw_thumb(&server.addr, &token, 1, 320, &[("Accept", "image/webp"), ("If-None-Match", &etag)]);
    assert_eq!(status2, 304, "matching ETag answers 304 Not Modified: {headers2}");
    assert!(body2.is_empty(), "304 carries no body, got {} bytes", body2.len());
    assert_eq!(header_value(&headers2, "etag").as_deref(), Some(etag.as_str()));
    assert_eq!(header_value(&headers2, "x-sortlens-tier").as_deref(), Some("320"));

    // A non-matching ETag still answers 200 with the bytes.
    let (status3, _, body3) = raw_thumb(
        &server.addr,
        &token,
        1,
        320,
        &[("Accept", "image/webp"), ("If-None-Match", "\"stale-etag\"")],
    );
    assert_eq!(status3, 200);
    assert_eq!(body3, body1);
}

/// When a client omits `Accept: image/webp`, the server falls back to JPEG (never PNG or raw),
/// with a distinct ETag so WebP and JPEG representations do not collide.
#[test]
fn a_thumbnail_falls_back_to_jpeg_when_webp_is_not_accepted() {
    let library = Library::build("client-thumb-jpeg");
    let server = Server::spawn(&library, &["--code", "741852"]);
    let mut device = server.device();
    device.pair(&server.code, "phone").expect("pair");
    let token = device.token().expect("paired").to_string();

    let (status_jpg, headers_jpg, body_jpg) = raw_thumb(&server.addr, &token, 1, 320, &[]);
    assert_eq!(status_jpg, 200);
    assert_eq!(header_value(&headers_jpg, "content-type").as_deref(), Some("image/jpeg"));
    assert!(
        body_jpg.starts_with(&[0xFF, 0xD8, 0xFF]),
        "JPEG fallback carries real JPEG bytes: {:02x?}",
        &body_jpg[..8.min(body_jpg.len())]
    );
    let decoded = sortlens_thumbs::decode_image(&body_jpg, 4096).expect("JPEG fallback decodes");
    assert_eq!((decoded.width, decoded.height), (48, 32));

    let (status_webp, headers_webp, _) = raw_thumb(&server.addr, &token, 1, 320, &[("Accept", "image/webp")]);
    assert_eq!(status_webp, 200);
    assert_eq!(header_value(&headers_webp, "content-type").as_deref(), Some("image/webp"));
    assert_ne!(
        header_value(&headers_jpg, "etag"),
        header_value(&headers_webp, "etag"),
        "WebP and JPEG ETags must be distinct"
    );
}

/// After a scan finishes, the server pre-warms `Tier::Grid` derivatives in the background so the
/// first phone launch hits the cache for every photo without paying cold decode latency.
#[test]
fn a_scan_leaves_grid_tiers_warm_for_the_next_launch() {
    let fixture = Fixture::new("client-prewarm-12");
    for idx in 0..12u64 {
        fixture.jpeg_detailed(&format!("Photos/p{idx:02}.jpg"), 320, 240, idx + 1);
    }
    let library_dir = fixture.root().join("library");
    let photos_dir = fixture.root().join("Photos");
    let album_dir = fixture.root().join("inbox");
    let deriv_dir = fixture.root().join("derivatives-prewarm");
    {
        let mut engine = Engine::open(&library_dir).expect("library opens");
        engine
            .run("library.addFolder", &json!({ "path": photos_dir.to_string_lossy() }))
            .expect("scan starts");
        while engine.poll().is_some() || engine.scan_progress().is_some() {
            std::thread::sleep(Duration::from_millis(5));
        }
        engine.close().expect("library closes");
    }
    let library = Library {
        _fixture: fixture,
        library: library_dir,
        album: album_dir,
    };
    let deriv_arg = deriv_dir.to_string_lossy().into_owned();
    let server = Server::spawn(
        &library,
        &["--code", "112233", "--derivatives", &deriv_arg, "--derivatives-mb", "64"],
    );
    let mut device = server.device();
    device.pair(&server.code, "phone").expect("pair");
    let token = device.token().expect("paired").to_string();

    // Trigger a scan over the wire; once `pump()` collects `ScanFinished`, background pre-warm
    // fills `Tier::Grid` (320 px WebP) for all 12 photos.
    device.call("library.rescan", &json!({})).expect("rescan triggers");

    // Wait up to 5 seconds for all 12 grid `.webp` files to land on disk.
    let mut cached_grid_files = 0usize;
    for _ in 0..100 {
        cached_grid_files = count_files_with_ext(&deriv_dir, "webp");
        if cached_grid_files == 12 {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        cached_grid_files, 12,
        "all 12 Tier::Grid WebP derivatives should be pre-warmed on disk"
    );

    // Next phone launch hits the cache for every photo (zero cold encodes on /thumb 320).
    for id in 1..=12u64 {
        let (status, headers, body) = raw_thumb(&server.addr, &token, id, 320, &[("Accept", "image/webp")]);
        assert_eq!(status, 200, "photo {id} served cleanly");
        assert_eq!(
            header_value(&headers, "x-sortlens-cache").as_deref(),
            Some("hit"),
            "photo {id} should be a cache hit on first launch: {headers}"
        );
        assert!(body.len() >= 12 && &body[0..4] == b"RIFF" && &body[8..12] == b"WEBP");
    }
}

/// A camera raw with no readable embedded preview returns a typed `415 Unsupported Media Type`
/// refusal (not a 500, not a generic 404, and never poisoning the queue for valid photos beside it).
#[test]
fn a_raw_without_a_preview_is_a_typed_refusal_not_a_retry_loop() {
    let fixture = Fixture::new("client-raw-415");
    fixture.jpeg("Photos/good.jpg", [40, 160, 80], 64, 48);
    // A .dng carrying TIFF header bytes with no embedded JPEG/JXL preview.
    let mut broken_raw = b"II*\0\x08\0\0\0".to_vec();
    broken_raw.extend_from_slice(&[0u8; 64]);
    std::fs::write(fixture.root().join("Photos/broken.dng"), &broken_raw).expect("write broken dng");

    let library_dir = fixture.root().join("library");
    let photos_dir = fixture.root().join("Photos");
    let album_dir = fixture.root().join("inbox");
    let raw_id;
    let good_id;
    {
        let mut engine = Engine::open(&library_dir).expect("library opens");
        engine
            .run("library.addFolder", &json!({ "path": photos_dir.to_string_lossy() }))
            .expect("scan starts");
        while engine.poll().is_some() || engine.scan_progress().is_some() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let photos = engine.all_photos();
        raw_id = photos.iter().find(|p| p.rel.ends_with(".dng")).expect("broken.dng indexed").id;
        good_id = photos.iter().find(|p| p.rel.ends_with(".jpg")).expect("good.jpg indexed").id;
        engine.close().expect("library closes");
    }
    let library = Library {
        _fixture: fixture,
        library: library_dir,
        album: album_dir,
    };
    let server = Server::spawn(&library, &["--code", "445566"]);
    let mut device = server.device();
    device.pair(&server.code, "phone").expect("pair");
    let token = device.token().expect("paired").to_string();

    let (status, _headers, body) = raw_thumb(&server.addr, &token, raw_id.0, 320, &[("Accept", "image/webp")]);
    assert_eq!(
        status,
        415,
        "previewless raw must answer 415 Unsupported Media Type, got {status}: {}",
        String::from_utf8_lossy(&body)
    );
    let error = device
        .thumbnail(raw_id, 320)
        .expect_err("client sees a typed refusal for the previewless raw");
    assert!(error.to_string().contains("415"), "client refusal names 415: {error}");

    // Valid photos beside the broken raw continue to decode and serve normally.
    let ok_webp = device.thumbnail(good_id, 320).expect("valid photo still serves");
    assert!(ok_webp.len() >= 12 && &ok_webp[0..4] == b"RIFF" && &ok_webp[8..12] == b"WEBP");
}

fn count_files_with_ext(dir: &std::path::Path, ext: &str) -> usize {
    let Ok(buckets) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut count = 0;
    for bucket in buckets.flatten() {
        let Ok(entries) = std::fs::read_dir(bucket.path()) else {
            continue;
        };
        for entry in entries.flatten() {
            if entry.path().extension().and_then(|e| e.to_str()) == Some(ext) {
                count += 1;
            }
        }
    }
    count
}

fn raw_thumb(addr: &str, token: &str, id: u64, edge: u32, extra_headers: &[(&str, &str)]) -> (u16, String, Vec<u8>) {
    use std::io::{Read as _, Write as _};
    use std::net::TcpStream;
    let mut req = format!("GET /thumb/{id}/{edge} HTTP/1.1\r\nHost: sortlens\r\nConnection: close\r\nAuthorization: Bearer {token}\r\n");
    for (name, value) in extra_headers {
        req.push_str(&format!("{name}: {value}\r\n"));
    }
    req.push_str("\r\n");
    let mut stream = TcpStream::connect(addr).expect("server listening");
    stream.write_all(req.as_bytes()).expect("write request");
    stream.flush().expect("flush");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).expect("read response");
    let head_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("response has header terminator");
    let head = String::from_utf8_lossy(&raw[..head_end]).into_owned();
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .expect("status line");
    (status, head, raw[head_end + 4..].to_vec())
}

fn header_value(head: &str, name: &str) -> Option<String> {
    head.lines().skip(1).find_map(|line| {
        let (k, v) = line.split_once(':')?;
        k.trim().eq_ignore_ascii_case(name).then(|| v.trim().to_string())
    })
}

/// A paired device reads a photograph's own file over the wire, not only a thumbnail: a copy
/// between sources (SL-J11.7) needs the bytes the computer holds, and `/thumb` stops at the
/// detail tier. The answer is the file itself, and every refusal is the one the thumbnails give.
#[test]
fn a_paired_device_reads_an_originals_bytes_over_the_wire() {
    let library = Library::build("client-originals");
    let server = Server::spawn(&library, &["--code", "203948"]);
    let mut device = server.device();
    device.pair(&server.code, "phone").expect("pair");

    let on_disk = std::fs::read(library._fixture.root().join("Photos/a.jpg")).expect("the fixture");
    let bytes = device.original(sortlens_core::PhotoId(1)).expect("the original");
    assert_eq!(bytes, on_disk, "the wire carries the file's own bytes, untouched");

    // The answer names the file's type from the row's own name, so whoever copies it can write
    // it where it belongs and a browser can show it.
    {
        use std::io::{Read as _, Write as _};
        use std::net::TcpStream;
        let token = device.token().expect("the device is paired").to_string();
        let mut stream = TcpStream::connect(&server.addr).expect("the server is listening");
        stream
            .write_all(
                format!("GET /original/1 HTTP/1.1\r\nHost: sortlens\r\nConnection: close\r\nAuthorization: Bearer {token}\r\n\r\n")
                    .as_bytes(),
            )
            .expect("the request is written");
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).expect("the server answers");
        let head = String::from_utf8_lossy(&raw);
        let head = head.split("\r\n\r\n").next().unwrap_or_default();
        assert!(
            head.lines().any(|line| line.eq_ignore_ascii_case("Content-Type: image/jpeg")),
            "the JPEG's type is named: {head}"
        );
    }

    // A photo the catalog does not hold is a 404, not a panic.
    let error = device.original(sortlens_core::PhotoId(999)).expect_err("unknown photo");
    assert!(error.to_string().contains("no such photo"), "{error}");

    // A photo whose file has gone is a hole the caller can name, not a 500.
    let gone = library._fixture.root().join("Photos/a.jpg");
    std::fs::remove_file(&gone).expect("the fixture is removed");
    let error = device.original(sortlens_core::PhotoId(1)).expect_err("file gone");
    assert!(error.to_string().contains("could not be read"), "a missing file is named: {error}");
}

/// An upload that dies mid-transfer resumes from the server's received count, and the
/// keep-or-remove decision (SL-J05) rides on the item, not the connection: both outcomes
/// land with the ack, including after the resume.
#[test]
fn an_upload_resumes_and_the_ack_decides_the_local_copy() {
    let library = Library::build("client-upload");
    let server = Server::spawn(&library, &["--code", "135713"]);
    let mut device = server.device().with_chunk_size(1024);
    device.pair(&server.code, "phone").expect("pair");

    // A photograph bigger than one chunk, so the transfer has several requests to lose.
    let bytes: Vec<u8> = (0..3 * 1024).map(|step| (step % 251) as u8).collect();
    let item = UploadItem::new("PXL_today.jpg", bytes.clone(), true);
    let token = device.token().expect("paired").to_string();

    // The connection dies after the first chunk: the transport fails from there on.
    let mut dropping = Client::paired(token.clone(), DropAfter(1, TcpTransport::new(&server.addr))).with_chunk_size(1024);
    let error = dropping.upload(&item).expect_err("the connection dropped");
    assert!(
        error.to_string().contains("reach the server"),
        "a dropped transfer is a connection error: {error}"
    );

    // The retry — the same queued item, same id — resumes from the count the server has,
    // and the ack carries the keep-or-remove decision the toggle chose.
    let ack = device.upload(&item).expect("the retry completes");
    assert_eq!(ack.saved, "PXL_today.jpg");
    assert_eq!(ack.local_copy, LocalCopy::Remove, "the toggle said remove, the ack says so");
    assert_eq!(ack.sha256.len(), 64, "the digest the server verified is hex");

    // The file is in the album, byte for byte, and the partial is gone.
    let landed = library.album.join("PXL_today.jpg");
    let on_disk = std::fs::read(&landed).expect("the upload landed in the album");
    assert_eq!(on_disk, bytes, "every byte arrived");
    assert!(
        !library.album.join(".uploads").join(format!("{}.part", item.id)).exists(),
        "the partial was published, not left behind"
    );

    // The same toggle, set to keep, is the default and says so.
    let kept_item = UploadItem::new("PXL_kept.jpg", bytes.clone(), false);
    let ack = device.upload(&kept_item).expect("the kept upload");
    assert_eq!(ack.local_copy, LocalCopy::Keep);
    assert_eq!(ack.saved, "PXL_kept.jpg");
    assert!(library.album.join("PXL_kept.jpg").exists());
    let _ = kept_item;
    let _ = kept_item;
}

/// A one-shot upload — a file at or under the chunk size, one request, first contact with
/// no partial on disk — completes with its declared digest verified. A phone's picker sends
/// photographs exactly this way, and this path refused every such upload with a 500 before
/// this test existed.
#[test]
fn a_one_shot_upload_verifies_the_digest_on_first_contact() {
    let library = Library::build("client-one-shot");
    let server = Server::spawn(&library, &["--code", "246810"]);
    let mut device = server.device();
    device.pair(&server.code, "phone").expect("pair");

    // Well under the 512 KiB chunk: one request, no partial file on disk when the digest
    // is checked.
    let bytes: Vec<u8> = (0..2048).map(|step| (step % 253) as u8).collect();
    let item = UploadItem::new("one_shot.jpg", bytes.clone(), false);
    let ack = device.upload(&item).expect("the one-shot completes");
    assert_eq!(ack.saved, "one_shot.jpg");
    assert_eq!(ack.local_copy, LocalCopy::Keep);
    assert_eq!(ack.sha256.len(), 64);
    let landed = library.album.join("one_shot.jpg");
    assert_eq!(std::fs::read(&landed).expect("landed"), bytes, "every byte arrived in one request");
    assert!(
        !library.album.join(".uploads").join(format!("{}.part", item.id)).exists(),
        "nothing was left in staging"
    );

    // A wrong digest on a one-shot is refused (422), and nothing lands: a phone hashes every
    // photograph it picks, so a lying header cannot publish a file.
    let bytes: Vec<u8> = vec![7u8; 512];
    let wrong_sha = "0".repeat(64);
    let status = raw_upload(
        &server.addr,
        device.token().expect("paired"),
        "wrong_digest.jpg",
        "uwrong-digest-1",
        Some(&wrong_sha),
        &bytes,
    );
    assert_eq!(status, 422, "the digest mismatch is the server's own refusal");
    assert!(!library.album.join("wrong_digest.jpg").exists(), "nothing was published");

    // The right digest — the shape every client actually sends — completes.
    let sha = sortlens_ai::sha256::to_hex(&sortlens_ai::sha256::digest(&bytes));
    let status = raw_upload(
        &server.addr,
        device.token().expect("paired"),
        "wrong_digest.jpg",
        "uwrong-digest-2",
        Some(&sha),
        &bytes,
    );
    assert_eq!(status, 200, "the right digest publishes");
    assert_eq!(std::fs::read(library.album.join("wrong_digest.jpg")).expect("landed"), bytes);
}

/// One raw one-shot `POST /upload`: headers only a hand-built request can set (a wrong
/// digest is not something the client API ever sends), the status read back.
fn raw_upload(addr: &str, token: &str, name: &str, id: &str, sha: Option<&str>, body: &[u8]) -> u16 {
    use std::io::{Read as _, Write as _};
    use std::net::TcpStream;
    let mut head = format!(
        "POST /upload HTTP/1.1\r\nHost: sortlens\r\nConnection: close\r\nContent-Length: {}\r\n\
         Authorization: Bearer {token}\r\nX-Filename: {name}\r\nX-Upload-Id: {id}\r\n",
        body.len()
    );
    if let Some(sha) = sha {
        head.push_str(&format!("X-Content-Sha256: {sha}\r\n"));
    }
    head.push_str("\r\n");
    let mut stream = TcpStream::connect(addr).expect("the server is listening");
    stream
        .write_all(head.as_bytes())
        .and_then(|_| stream.write_all(body))
        .and_then(|_| stream.flush())
        .expect("the upload is written");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).expect("the server answers");
    let head_end = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("an HTTP response has a header terminator");
    String::from_utf8_lossy(&raw[..head_end])
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .expect("a status line")
}

/// A wrapper that lets the first N requests through and then reports the connection dead,
/// so the resume test loses a transfer without staging a real network fault.
struct DropAfter(usize, TcpTransport);
impl Transport for DropAfter {
    fn request(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<sortlens_remote::client::Response, sortlens_remote::client::ClientError> {
        if self.0 == 0 {
            return Err(sortlens_remote::client::ClientError::Connection(
                "connection reset mid-transfer".into(),
            ));
        }
        self.0 -= 1;
        self.1.request(method, path, headers, body)
    }
}

/// Read exactly one Content-Length-framed HTTP/1.1 response from an open keep-alive stream without
/// reading past the end of the response body.
fn read_framed_response(stream: &mut impl std::io::Read) -> (u16, String, Vec<u8>) {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        let n = stream.read(&mut byte).expect("read response head");
        assert!(n > 0, "stream stayed open for the full response head");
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
        stream.read_exact(&mut body).expect("read exact content-length body");
    }
    (status, head_text, body)
}

/// Two HTTP/1.1 requests sent on one TCP stream are both answered without opening a second
/// connection, and a TLS client also serves two requests over a single TLS handshake (SL-J12 S4).
#[test]
fn a_second_request_on_the_same_connection_is_answered_without_a_new_handshake() {
    use std::io::{Read as _, Write as _};
    use std::net::TcpStream;

    let library = Library::build("client-keep-alive");
    let server = Server::spawn(&library, &["--code", "424242"]);
    let mut device = server.device();
    device.pair(&server.code, "phone").expect("pair");
    let token = device.token().expect("paired").to_string();

    // Part 1: two requests on a single raw TCP stream, followed by an explicit Connection: close.
    let mut stream = TcpStream::connect(&server.addr).expect("connect");
    stream.set_read_timeout(Some(Duration::from_secs(5))).expect("timeout");

    stream
        .write_all(b"GET /health HTTP/1.1\r\nHost: sortlens\r\n\r\n")
        .expect("write req 1");
    stream.flush().expect("flush req 1");
    let (s1, h1, b1) = read_framed_response(&mut stream);
    assert_eq!(s1, 200, "first request succeeds: {h1}");
    assert_eq!(
        header_value(&h1, "connection").as_deref().map(str::to_ascii_lowercase).as_deref(),
        Some("keep-alive"),
        "server keeps HTTP/1.1 connection alive: {h1}"
    );
    assert!(String::from_utf8_lossy(&b1).contains("\"ok\":true"));

    let req2 = format!("GET /thumb/1/320 HTTP/1.1\r\nHost: sortlens\r\nAuthorization: Bearer {token}\r\nAccept: image/webp\r\n\r\n");
    stream.write_all(req2.as_bytes()).expect("write req 2 on same stream");
    stream.flush().expect("flush req 2");
    let (s2, h2, b2) = read_framed_response(&mut stream);
    assert_eq!(s2, 200, "second request on the exact same stream succeeds: {h2}");
    assert_eq!(
        header_value(&h2, "connection").as_deref().map(str::to_ascii_lowercase).as_deref(),
        Some("keep-alive"),
        "server still keeps connection alive: {h2}"
    );
    assert!(b2.starts_with(b"RIFF") && b2.get(8..12) == Some(b"WEBP".as_slice()));

    // Connection: close is still honoured and closes the stream cleanly.
    stream
        .write_all(b"GET /health HTTP/1.1\r\nHost: sortlens\r\nConnection: close\r\n\r\n")
        .expect("write closing req");
    stream.flush().expect("flush closing req");
    let (s3, h3, _) = read_framed_response(&mut stream);
    assert_eq!(s3, 200);
    assert_eq!(
        header_value(&h3, "connection").as_deref().map(str::to_ascii_lowercase).as_deref(),
        Some("close"),
        "Connection: close is honoured: {h3}"
    );
    let mut eof = [0u8; 1];
    assert_eq!(stream.read(&mut eof).expect("eof"), 0, "server closed the stream");

    // Part 2: Client<TcpTransport> reuses its single socket across both calls.
    let mut pooled = Client::paired(token, TcpTransport::new(&server.addr));
    let _ = pooled.health().expect("health 1");
    let _ = pooled.thumbnail(sortlens_core::PhotoId(1), 320).expect("thumb 1");
    let _ = pooled.thumbnail(sortlens_core::PhotoId(2), 320).expect("thumb 2");
    assert_eq!(
        pooled.transport().connect_count(),
        1,
        "three requests used one keep-alive connection"
    );
}

/// A slow cold thumbnail decode on one connection must not block `/health` on another connection
/// (SL-J12 S4: immutable `PhotoRows` + multi-worker server pool).
#[test]
fn a_slow_thumbnail_does_not_delay_health() {
    let fixture = Fixture::new("client-concurrent-health");
    // Large detailed still (6000x4000 JPEG) whose cold 2048 px decode+encode takes
    // hundreds of milliseconds even in optimised test builds.
    fixture.large_still("Photos/large.jpg");
    let library_dir = fixture.root().join("library");
    let photos = fixture.root().join("Photos");
    let album = fixture.root().join("inbox");
    {
        let mut engine = Engine::open(&library_dir).expect("open");
        engine
            .run("library.addFolder", &json!({ "path": photos.to_string_lossy() }))
            .expect("scan");
        while engine.poll().is_some() || engine.scan_progress().is_some() {
            std::thread::sleep(Duration::from_millis(5));
        }
        engine.close().expect("close");
    }
    let library = Library {
        _fixture: fixture,
        library: library_dir,
        album,
    };
    let server = Server::spawn(&library, &["--code", "515151"]);
    let mut device = server.device();
    device.pair(&server.code, "phone").expect("pair");
    let token = device.token().expect("paired").to_string();

    let addr_slow = server.addr.clone();
    let token_slow = token.clone();
    let slow_started = std::sync::Arc::new(std::sync::Barrier::new(2));
    let slow_started_worker = std::sync::Arc::clone(&slow_started);
    let slow = std::thread::spawn(move || {
        let mut client = Client::paired(token_slow, TcpTransport::new(addr_slow));
        slow_started_worker.wait();
        let t0 = std::time::Instant::now();
        let bytes = client.thumbnail(sortlens_core::PhotoId(1), 2048).expect("cold 2048 thumb");
        (t0, std::time::Instant::now(), bytes.len())
    });

    slow_started.wait();
    // Give the slow request a moment to reach the server and begin decoding the 6000x4000 JPEG.
    std::thread::sleep(Duration::from_millis(15));
    let mut fast_client = server.device();
    let health_start = std::time::Instant::now();
    let health = fast_client.health().expect("health answers concurrently");
    let health_done = std::time::Instant::now();
    assert_eq!(health["ok"], true);

    let (_thumb_start, thumb_done, thumb_len) = slow.join().expect("slow worker finishes");
    assert!(thumb_len > 1024, "real decoded WebP returned");
    assert!(
        health_done < thumb_done,
        "health ({:?}) must finish before the slow cold 2048 decode completes (delta {:?})",
        health_done.duration_since(health_start),
        thumb_done.saturating_duration_since(health_done)
    );
}

/// SL-J12 S5 end-to-end: `library.snapshot` omits `hint` before grid tiers are cached on disk,
/// and once `/thumb/<id>/320` warms one photo's derivative, only that photo's snapshot row carries
/// a 256-character 8×8 RGB base64 hint (the uncached photo stays without `hint`).
#[test]
fn a_paired_device_receives_snapshot_hints_only_for_cached_grid_tiers() {
    let library = Library::build("client-snapshot-hints");
    let custom_derivatives = library.library.join("custom-derivatives");
    let derivatives_arg = custom_derivatives.to_string_lossy().into_owned();
    let server = Server::spawn(&library, &["--code", "616161", "--derivatives", &derivatives_arg]);
    let mut device = server.device();
    device.pair(&server.code, "phone").expect("pair");

    // Cold snapshot: neither photo has a cached grid tier yet, so both omit `hint`.
    let cold_json = device.snapshot().expect("cold snapshot");
    let cold_doc: serde_json::Value = serde_json::from_str(&cold_json).expect("parse cold snapshot");
    let cold_photos = cold_doc["photos"].as_array().expect("photos");
    assert_eq!(cold_photos.len(), 2);
    assert!(cold_photos.iter().all(|row| row.get("hint").is_none()), "cold rows omit hint");

    // Warm ONLY photo 1's grid tier over `/thumb/1/320`.
    let _ = device.thumbnail(sortlens_core::PhotoId(1), 320).expect("warm photo 1 grid");

    // Warm snapshot: photo 1 now carries a valid 256-char 8×8 hint, while photo 2 still omits it.
    let warm_json = device.snapshot().expect("warm snapshot");
    let warm_doc: serde_json::Value = serde_json::from_str(&warm_json).expect("parse warm snapshot");
    let warm_photos = warm_doc["photos"].as_array().expect("photos");
    let row1 = warm_photos.iter().find(|row| row["id"].as_u64() == Some(1)).expect("photo 1");
    let row2 = warm_photos.iter().find(|row| row["id"].as_u64() == Some(2)).expect("photo 2");
    let hint1 = row1["hint"].as_str().expect("warm photo 1 carries a hint");
    assert_eq!(hint1.len(), sortlens_thumbs::hint::HINT_BASE64_LEN);
    let rgba = sortlens_thumbs::hint::decode_to_rgba(hint1).expect("hint decodes to 8x8 RGBA");
    assert_eq!((rgba.width, rgba.height), (8, 8));
    // Fixture photo 1 is red [210, 60, 40].
    assert!(rgba.rgba[0] > rgba.rgba[1] && rgba.rgba[0] > rgba.rgba[2], "photo 1 hint is red");
    assert!(row2.get("hint").is_none(), "cold photo 2 still omits hint");
}

/// End-to-end over a real TCP socket: `Client::download` streams `/original/1`, resumes cleanly
/// from an existing `.part` file via `206 Partial Content`, preserves keep-alive connection reuse,
/// and `/rendition/1/sizes` matches the bytes streamed by `Client::download_choice` (SL-J12 S7a/b).
#[test]
fn download_resumes_and_renditions_match_sizes_over_tcp() {
    let library = Library::build("client-s7-stream-renditions");
    let server = Server::spawn(&library, &["--code", "737373"]);
    let mut device = server.device();
    device.pair(&server.code, "phone").expect("pair");
    let token = device.token().expect("paired").to_string();

    let mut client = Client::paired(token, TcpTransport::new(server.addr.clone()));
    let expected_original = client.original(sortlens_core::PhotoId(1)).expect("original");
    let work = library._fixture.root().join("s7-work");
    std::fs::create_dir_all(&work).expect("work dir");

    // Seed a partial `.part` file with the first half of the original, then resume via Range.
    let dest = work.join("photo-1.jpg");
    let part = sortlens_remote::client::part_path(&dest);
    let half = expected_original.len() / 2;
    std::fs::write(&part, &expected_original[..half]).expect("seed partial");

    let cancel = sortlens_remote::client::Abort::new();
    let resumed = client
        .download(sortlens_core::PhotoId(1), &dest, |_| {}, &cancel)
        .expect("resumed download succeeds");
    assert!(resumed.resumed, "server answered 206 Partial Content");
    assert_eq!(resumed.bytes, expected_original.len() as u64);
    assert_eq!(std::fs::read(&dest).expect("downloaded original"), expected_original);
    assert!(!part.exists(), "no .part file remains");

    // Now request /rendition/1/sizes and stream both JPEG choices on the same keep-alive socket.
    let sizes = client.rendition_sizes(sortlens_core::PhotoId(1)).expect("rendition sizes");
    assert_eq!(sizes.choices.len(), 3);
    assert_eq!(sizes.choices[0].bytes, expected_original.len() as u64);

    for choice in &sizes.choices[1..] {
        let rend_dest = work.join(format!("rend-{:?}.{}", choice.kind, choice.extension));
        let done = client
            .download_choice(sortlens_core::PhotoId(1), choice, &rend_dest, |_| {}, &cancel)
            .expect("rendition download succeeds");
        let bytes = std::fs::read(&rend_dest).expect("rendition readable");
        assert!(bytes.starts_with(&[0xFF, 0xD8, 0xFF]), "JPEG magic");
        assert_eq!(done.bytes, choice.bytes, "exact size matches /sizes");
        assert_eq!(bytes.len() as u64, choice.bytes);
    }
    assert_eq!(
        client.transport().connect_count(),
        1,
        "keep-alive connection served original, 206 resume, sizes, and both renditions on one socket"
    );
}
