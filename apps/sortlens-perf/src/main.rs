//! Developer measurements, printed as a table: `cargo run -p sortlens-perf --release`.
//!
//! This exists so `docs/PERF.md` can quote numbers that anyone can reproduce with the same command on
//! their own machine, rather than numbers typed from memory. It is deliberately not part of `cargo xtask
//! ci`: a timing that fails on a loaded CI box teaches people to ignore failures.
//!
//! What it measures, and what it therefore cannot claim:
//!
//! * scan and index are real files on disk, through the same functions the app uses;
//! * thumbnails are decoded cold (empty cache) and read back warm (cache hit), through `sortlens-thumbs`;
//! * suggestions are the real per-photo pass over `sortlens-ai`, with no model — EXIF hints and packs
//!   only, which is all that ships;
//! * frames are `Context::run_ui` over the real `show()`, without a GPU and without texture uploads, so
//!   they measure layout and shape building, not what a display does with them. There is no vsync here
//!   and no 60 Hz budget to check against.

#![forbid(unsafe_code)]

use sortlens_testkit::Fixture;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What to measure. Small defaults so a run finishes while the coffee is still hot.
struct Options {
    photos: usize,
    thumbs: usize,
    frames: usize,
    only_remote: bool,
}

impl Options {
    fn parse() -> Result<Self, String> {
        let mut options = Options {
            photos: 400,
            thumbs: 40,
            frames: 30,
            only_remote: false,
        };
        let mut args = std::env::args().skip(1);
        while let Some(flag) = args.next() {
            if flag == "--only-remote" {
                options.only_remote = true;
                continue;
            }
            let value = args
                .next()
                .ok_or_else(|| format!("{flag} needs a number"))?
                .parse::<usize>()
                .map_err(|error| format!("{flag}: {error}"))?;
            match flag.as_str() {
                "--photos" => options.photos = value.max(1),
                "--thumbs" => options.thumbs = value.max(1),
                "--frames" => options.frames = value.max(1),
                other => return Err(format!("unknown flag {other}")),
            }
        }
        Ok(options)
    }
}

fn main() -> Result<(), String> {
    let options = Options::parse()?;
    let root = std::env::temp_dir().join(format!("sortlens-perf-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).map_err(|error| format!("{}: {error}", root.display()))?;

    println!(
        "sortlens-perf: {} photos, {} thumbnails, {} frames",
        options.photos, options.thumbs, options.frames
    );
    println!("host: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    match std::thread::available_parallelism() {
        Ok(threads) => println!("logical cores: {}", threads.get()),
        Err(error) => println!("logical cores: unknown ({error})"),
    }
    println!(
        "build: {}",
        if cfg!(debug_assertions) {
            "debug (timings are not representative)"
        } else {
            "release"
        }
    );

    if !options.only_remote {
        measure_local(&options, &root)?;
    }
    measure_remote(&root)?;

    let _ = std::fs::remove_dir_all(&root);
    Ok(())
}

fn measure_local(options: &Options, root: &Path) -> Result<(), String> {
    // Fixtures: real JPEGs, one per photo, in two folders so the scan has a tree to walk rather than a list.
    let fixture = Fixture::new("perf");
    let built = Instant::now();
    let mut files = Vec::with_capacity(options.photos);
    for index in 0..options.photos {
        let rel = format!("shoot-{}/IMG_{index:05}.jpg", index % 4);
        let jpeg = noisy_jpeg(index, 1200, 800);
        files.push(fixture.write(&rel, &jpeg));
    }
    println!("fixtures: {} in {:?}", options.photos, built.elapsed());
    println!();

    println!("{:<34} {:>12} {:>14} {:>10}", "measurement", "time", "per item", "items/s");

    // 1. Scan: directory walk plus metadata, no decoding.
    let started = Instant::now();
    let report = sortlens_scan::scan_root(fixture.root()).map_err(|error| error.to_string())?;
    let scan = started.elapsed();
    row("scan (walk + stat)", scan, report.files.len(), "files");

    // 2. Index: scan through the engine, which also reads EXIF and applies the catalog op.
    let library = root.join("library");
    // A basemap, so the Places view has one to ask about: a tile folder with a credit and one zoom
    // level is all a frame needs to open.
    let tiles = library.join("tiles");
    std::fs::create_dir_all(tiles.join("2")).map_err(|error| format!("{}: {error}", tiles.display()))?;
    std::fs::write(tiles.join("attribution.txt"), "perf fixture tiles, CC0").map_err(|error| format!("{}: {error}", tiles.display()))?;
    let mut engine = sortlens_engine::Engine::open(&library).map_err(|error| error.to_string())?;
    let started = Instant::now();
    engine
        .begin_scan(fixture.root().to_string_lossy().to_string())
        .map_err(|error| error.to_string())?;
    let indexed = poll_scan(&mut engine)?;
    let index = started.elapsed();
    row("index (scan + exif + catalog)", index, indexed, "photos");
    println!("{:<34} {:>12}", "  photos in catalog", engine.stats().total);

    // 2b. Cold open: what launching the app costs before it can draw anything. The library is dropped
    // first, so this reads the snapshot and the recent log rather than reusing what is in memory.
    drop(engine);
    let started = Instant::now();
    let mut reopened = sortlens_engine::Engine::open(&library).map_err(|error| error.to_string())?;
    let opened = started.elapsed();
    let counted = reopened.stats().total;
    row("open library (snapshot + log)", opened, counted, "photos");
    engine = reopened;
    println!();

    // 3. Cold thumbnails: empty cache, so every decode is real work.
    let cache = root.join("thumbs");
    let started = Instant::now();
    let mut cold = 0;
    for path in files.iter().take(options.thumbs) {
        if sortlens_thumbs::decode_file(path, sortlens_thumbs::GRID).is_ok() {
            cold += 1;
        }
    }
    let cold_time = started.elapsed();
    if let Some(first) = files.first() {
        let _ = sortlens_thumbs::decode_file(first, sortlens_thumbs::GRID);
        println!("{:<34} {:>12}", "  sample file", human_size(file_size(first)));
    }
    row("thumbnail decode, cold (128 px)", cold_time, cold, "thumbs");

    // 4. Warm thumbnails: the cache path the grid actually hits after the first scroll.
    let cache = sortlens_thumbs::Cache::new(&cache);
    let mut keys = Vec::new();
    for (index, path) in files.iter().take(options.thumbs).enumerate() {
        if let Ok(thumbnail) = sortlens_thumbs::decode_file(path, sortlens_thumbs::GRID) {
            let key = index as u64 + 1;
            if cache.put(key, sortlens_thumbs::GRID, &thumbnail).is_ok() {
                keys.push(key);
            }
        }
    }
    let started = Instant::now();
    let mut warm = 0;
    for key in &keys {
        if cache.get(*key, sortlens_thumbs::GRID).is_some() {
            warm += 1;
        }
    }
    row("thumbnail read, warm (cache hit)", started.elapsed(), warm, "thumbs");
    let _ = sortlens_thumbs::Cache::clear(&cache);

    // 4b. The path the grid actually uses: two worker threads behind the service, so this is the rate at
    // which a first scroll fills, including the handoff and the cache write.
    let mut service = sortlens_thumbs::Service::new(sortlens_thumbs::Cache::new(root.join("service-thumbs")), 2);
    let started = Instant::now();
    for (index, path) in files.iter().take(options.thumbs).enumerate() {
        service.request(index as u64 + 11, path.clone(), sortlens_thumbs::GRID);
    }
    let mut loaded = 0;
    let deadline = Instant::now() + Duration::from_secs(600);
    while loaded < options.thumbs && Instant::now() < deadline {
        loaded += service.poll().len();
        if loaded < options.thumbs {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    row("thumbnail service, 2 workers", started.elapsed(), loaded, "thumbs");
    // The bound is the point of the queue: how much was allowed to wait, and how much was refused rather than
    // held. A number nobody prints is a bound nobody has checked.
    println!(
        "{:<34} {:>12}",
        "  requests refused at the bound",
        format!("{} of {}", service.dropped(), options.thumbs)
    );
    println!();

    // 5. Suggestions: the no-model half, which is what ships for every photo.
    let ids: Vec<sortlens_core::PhotoId> = engine
        .page(
            &sortlens_engine::Filter::default(),
            sortlens_engine::Sort::Name,
            0,
            engine.count(&sortlens_engine::Filter::default()),
        )
        .photos
        .iter()
        .map(|photo| photo.id)
        .collect();
    let started = Instant::now();
    let suggested = engine.suggestions_for_all(&ids);
    let suggest = started.elapsed();
    let offered: usize = suggested.iter().map(|(_, list)| list.len()).sum();
    row("suggestions, as indexed", suggest, suggested.len(), "photos");
    println!("{:<34} {:>12}", "  proposals offered", offered);
    println!(
        "  fixtures carry no EXIF, so that pass had nothing to read; the cost below is a pass \n  \
         with real camera, lens, ISO and focal length on every photo"
    );
    let exif: Vec<sortlens_engine::Photo> = (0..suggested.len().max(1))
        .map(|index| {
            let mut photo = photo_with_exif(sortlens_core::PhotoId(index as u64 + 1), index);
            photo.camera = "X-T5".to_string();
            photo.lens = "XF 23mm f/1.4".to_string();
            photo.iso = Some(6400);
            photo.focal = Some(23.0);
            photo.shutter = Some(1.0 / 30.0);
            photo
        })
        .collect();
    let started = Instant::now();
    let mut proposals = 0;
    for photo in &exif {
        // The same composition the engine performs, spelled out here because `Engine::suggestions` reads
        // from the catalog and these photos exist only in memory.
        let hints = sortlens_ai::Hints::new(&photo.camera, &photo.lens, photo.iso, photo.shutter, photo.focal);
        proposals += sortlens_ai::merge(&sortlens_ai::hints(&hints), &photo.tags, sortlens_ai::Caps::default()).len();
    }
    let exif_pass = started.elapsed();
    row("suggestions, with EXIF", exif_pass, exif.len(), "photos");
    println!("{:<34} {:>12}", "  proposals offered", proposals);
    println!();

    // 6. The whole-library questions a frame asks, cold and warm. The second call is the one every
    // frame after the first makes: it is answered from the memo, and a frame that paid the cold number
    // again is what made the sidebar, the map and the change window feel heavy on a large library.
    let started = Instant::now();
    let counts = engine.counts_by_root();
    let cold = started.elapsed();
    let started = Instant::now();
    let _ = engine.counts_by_root();
    pair("roots and their counts", cold, started.elapsed());
    let top_root = counts.first().map(|(root, _)| root.clone()).unwrap_or_default();
    let started = Instant::now();
    let _ = engine.subfolders(&top_root, "");
    let cold = started.elapsed();
    let started = Instant::now();
    let _ = engine.subfolders(&top_root, "");
    pair("subfolders of the root", cold, started.elapsed());
    let started = Instant::now();
    let _ = engine.places(6);
    let cold = started.elapsed();
    let started = Instant::now();
    let _ = engine.places(6);
    pair("map dots at zoom 6", cold, started.elapsed());
    let started = Instant::now();
    let _ = engine.packs();
    let cold = started.elapsed();
    let started = Instant::now();
    let _ = engine.packs();
    pair("keyword packs on disk", cold, started.elapsed());
    let started = Instant::now();
    let _ = engine.history(60);
    let cold = started.elapsed();
    let started = Instant::now();
    let _ = engine.history(60);
    pair("change log, 60 entries", cold, started.elapsed());
    let started = Instant::now();
    let queued = engine.retry_count();
    let cold = started.elapsed();
    let started = Instant::now();
    let _ = engine.retry_count();
    pair("photos queued for a metadata retry", cold, started.elapsed());
    let started = Instant::now();
    let _ = engine.tileset();
    let cold = started.elapsed();
    // The first three stats pay for a cold directory entry; the second ask is the steady state.
    let _ = engine.tileset();
    let started = Instant::now();
    let _ = engine.tileset();
    pair("basemap, opened then remembered", cold, started.elapsed());
    let started = Instant::now();
    let exifless = engine.exifless_count();
    let cold = started.elapsed();
    let started = Instant::now();
    let _ = engine.exifless_count();
    pair("photos with no camera and no date", cold, started.elapsed());
    println!("{:<34} {:>12} {:>14}", "  queued / without EXIF", queued, exifless);
    println!();

    // 7. Headless frames: the real shell, one frame per measurement, no GPU, no texture uploads.
    let ctx = egui::Context::default();
    let mut state = sortlens_ui::UiState::new(sortlens_ui::ThemeKind::Midnight, 0.0);
    let mut thumbs = sortlens_ui::Thumbnails::new(root.join("ui-thumbs"));
    let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
    let input = egui::RawInput {
        screen_rect: Some(viewport),
        ..egui::RawInput::default()
    };
    // Both layouts, labelled: the two have different costs (one packs rows, the other divides a width), and
    // an unlabelled number would silently change meaning the day the default layout changed.
    for mode in sortlens_ui::GridMode::ALL {
        state.grid_mode = mode;
        let mut frame_times = Vec::with_capacity(options.frames);
        for _ in 0..options.frames {
            let started = Instant::now();
            let mut output = ctx.run_ui(input.clone(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let _ = sortlens_ui::show(ui, &mut state, &mut engine, &mut thumbs);
                });
            });
            // No window means nowhere for a texture to go; drop it rather than leak it into the timing.
            output.textures_delta.clear();
            frame_times.push(started.elapsed());
        }
        // The first frame installs the fonts and allocates every area, so it is reported on its own rather
        // than folded into a percentile that would then describe startup rather than scrolling.
        let first = frame_times.remove(0);
        frame_times.sort_unstable();
        let median = frame_times[frame_times.len() / 2];
        let p95 = frame_times[(frame_times.len() * 95 / 100).min(frame_times.len() - 1)];
        println!(
            "{:<34} {:>12} {:>14} {:>10}",
            format!("grid frame, {mode:?}, 1440x900"),
            format!("{:.2} ms", median.as_secs_f64() * 1000.0),
            format!("p95 {:.2} ms", p95.as_secs_f64() * 1000.0),
            format!("{:.0}/s", 1.0 / median.as_secs_f64().max(f64::MIN_POSITIVE))
        );
        println!(
            "{:<34} {:>12}",
            "  first frame (fonts, first layout)",
            format!("{:.2} ms", first.as_secs_f64() * 1000.0)
        );
    }
    println!("{:<34} {:>12}", "  textures resident", thumbs.resident());
    println!();
    Ok(())
}

// ---------------------------------------------------------------- remote wire measurements

struct ServerGuard {
    child: Child,
    addr: String,
    code: String,
}

impl Drop for ServerGuard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct WireReply {
    status: u16,
    content_type: String,
    etag: Option<String>,
    tier: Option<String>,
    body: Vec<u8>,
}

struct RemoteFixtures {
    _fixture: Fixture,
    library: PathBuf,
    album: PathBuf,
    single_id: u64,
    single_bytes: u64,
    grid_ids: Vec<u64>,
    large_id: u64,
    large_bytes: u64,
    padded_id: u64,
    padded_bytes: u64,
}

fn measure_remote(root: &Path) -> Result<(), String> {
    println!("remote wire (loopback sortlens-server):");
    let server_bin = locate_server_bin()?;
    let built = Instant::now();
    let fixtures = build_remote_fixtures(root)?;
    println!(
        "  remote fixtures: 13x 1200x800 ({} each), 1x 6000x4000 ({}, {} B), 1x padded ({}, {} B) in {:?}",
        human_size(fixtures.single_bytes),
        human_size(fixtures.large_bytes),
        fixtures.large_bytes,
        human_size(fixtures.padded_bytes),
        fixtures.padded_bytes,
        built.elapsed()
    );

    let server = spawn_server(&server_bin, &fixtures.library, &fixtures.album)?;
    let token = pair_server(&server.addr, &server.code)?;

    println!(
        "{:<38} {:>10} {:>12} {:>14} {:>8}",
        "remote measurement", "time", "bytes", "content-type", "status"
    );

    measure_pair(&server.addr, &token, fixtures.single_id, 320, "1200x800 /thumb 320")?;
    measure_pair(&server.addr, &token, fixtures.single_id, 1024, "1200x800 /thumb 1024")?;
    measure_conditional(&server.addr, &token, fixtures.single_id, 320)?;

    measure_screen_12(&server.addr, &token, &fixtures.grid_ids, "12-cell screen, cold (320)")?;
    measure_screen_12(&server.addr, &token, &fixtures.grid_ids, "12-cell screen, warm (320)")?;

    measure_pair(&server.addr, &token, fixtures.large_id, 320, "6000x4000 /thumb 320")?;
    measure_pair(&server.addr, &token, fixtures.large_id, 1024, "6000x4000 /thumb 1024")?;
    measure_optional_full(&server.addr, &token, fixtures.large_id)?;

    measure_pair(&server.addr, &token, fixtures.padded_id, 320, "40 MiB padded /thumb 320")?;
    measure_pair(&server.addr, &token, fixtures.padded_id, 1024, "40 MiB padded /thumb 1024")?;

    drop(server);
    println!();
    Ok(())
}

fn build_remote_fixtures(root: &Path) -> Result<RemoteFixtures, String> {
    let fixture = Fixture::new("perf-remote");
    let single_path = fixture.jpeg_detailed("single/still_1200x800.jpg", 1200, 800, 101);
    let single_bytes = file_size(&single_path);
    for index in 0..12usize {
        let rel = format!("grid/IMG_{index:02}.jpg");
        fixture.jpeg_detailed(&rel, 1200, 800, 200 + index as u64);
    }
    let large_path = fixture.large_still("large/still_6000x4000.jpg");
    let large_bytes = file_size(&large_path);
    let padded_path = fixture.padded_still("padded/pad_40mb.jpg");
    let padded_bytes = file_size(&padded_path);

    let library = root.join("remote-library");
    let album = root.join("remote-album");
    let mut engine = sortlens_engine::Engine::open(&library).map_err(|error| error.to_string())?;
    engine
        .begin_scan(fixture.root().to_string_lossy().to_string())
        .map_err(|error| error.to_string())?;
    let _ = poll_scan(&mut engine)?;

    let total = engine.count(&sortlens_engine::Filter::default());
    let page = engine.page(&sortlens_engine::Filter::default(), sortlens_engine::Sort::Name, 0, total);
    let mut single_id = None;
    let mut large_id = None;
    let mut padded_id = None;
    let mut grid_ids = Vec::with_capacity(12);
    for photo in page.photos {
        let rel = photo.rel.replace('\\', "/");
        if rel == "single/still_1200x800.jpg" {
            single_id = Some(photo.id.0);
        } else if rel == "large/still_6000x4000.jpg" {
            large_id = Some(photo.id.0);
        } else if rel == "padded/pad_40mb.jpg" {
            padded_id = Some(photo.id.0);
        } else if rel.starts_with("grid/IMG_") {
            grid_ids.push(photo.id.0);
        }
    }
    engine.close().map_err(|error| error.to_string())?;

    if grid_ids.len() != 12 {
        return Err(format!("expected 12 grid fixtures, indexed {}", grid_ids.len()));
    }
    Ok(RemoteFixtures {
        _fixture: fixture,
        library,
        album,
        single_id: single_id.ok_or_else(|| "single fixture missing from catalog".to_string())?,
        single_bytes,
        grid_ids,
        large_id: large_id.ok_or_else(|| "large still fixture missing from catalog".to_string())?,
        large_bytes,
        padded_id: padded_id.ok_or_else(|| "padded fixture missing from catalog".to_string())?,
        padded_bytes,
    })
}

fn locate_server_bin() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("SORTLENS_SERVER_BIN") {
        return Ok(PathBuf::from(path));
    }
    let exe_name = if cfg!(windows) { "sortlens-server.exe" } else { "sortlens-server" };
    let current = std::env::current_exe().map_err(|error| format!("current_exe: {error}"))?;
    let candidate = current
        .parent()
        .ok_or_else(|| "current_exe has no parent directory".to_string())?
        .join(exe_name);
    if candidate.is_file() {
        return Ok(candidate);
    }
    let mut build = Command::new("cargo");
    build.args(["build", "-p", "sortlens-server"]);
    if !cfg!(debug_assertions) {
        build.arg("--release");
    }
    if let Some(workspace_root) = Path::new(env!("CARGO_MANIFEST_DIR")).parent().and_then(Path::parent) {
        build.current_dir(workspace_root);
    }
    let status = build
        .status()
        .map_err(|error| format!("could not build sortlens-server: {error}"))?;
    if !status.success() {
        return Err("cargo build -p sortlens-server failed".to_string());
    }
    if candidate.is_file() {
        Ok(candidate)
    } else {
        Err(format!("sortlens-server binary not found at {}", candidate.display()))
    }
}

fn spawn_server(bin: &Path, library: &Path, album: &Path) -> Result<ServerGuard, String> {
    let mut child = Command::new(bin)
        .arg("--library")
        .arg(library)
        .arg("--album")
        .arg(album)
        .arg("--port")
        .arg("0")
        .arg("--code")
        .arg("123456")
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|error| format!("spawn {}: {error}", bin.display()))?;
    let stdout = child.stdout.take().ok_or_else(|| "server stdout was not piped".to_string())?;
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let shared = lines.clone();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(mut guard) = shared.lock() {
                guard.push(line);
            }
        }
    });
    let mut addr = None;
    let mut code = None;
    for _ in 0..500 {
        std::thread::sleep(Duration::from_millis(20));
        let snapshot = lines.lock().map(|guard| guard.clone()).unwrap_or_default();
        for line in snapshot {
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
    let addr = addr.ok_or_else(|| "sortlens-server never printed listening address".to_string())?;
    let code = code.ok_or_else(|| "sortlens-server never printed pairing code".to_string())?;
    Ok(ServerGuard { child, addr, code })
}

fn pair_server(addr: &str, code: &str) -> Result<String, String> {
    let body = format!("{{\"code\":\"{code}\",\"device\":\"perf\"}}");
    let reply = http_request(addr, "POST", "/pair", &[("Content-Type", "application/json")], body.as_bytes())?;
    if reply.status != 200 {
        return Err(format!("POST /pair returned {}", reply.status));
    }
    let text = String::from_utf8_lossy(&reply.body);
    extract_json_string(&text, "token").ok_or_else(|| format!("POST /pair carried no token: {text}"))
}

fn extract_json_string(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\":\"");
    let rest = json.split_once(&needle)?.1;
    let value = rest.split('"').next()?;
    Some(value.to_string())
}

fn http_request(addr: &str, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<WireReply, String> {
    let mut stream = TcpStream::connect(addr).map_err(|error| format!("connect {addr}: {error}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: sortlens\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(body))
        .and_then(|()| stream.flush())
        .map_err(|error| format!("write {path}: {error}"))?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(|error| format!("read {path}: {error}"))?;
    let head_end = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| format!("{path}: response had no header terminator"))?;
    let head_text = String::from_utf8_lossy(&raw[..head_end]);
    let mut lines = head_text.lines();
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| format!("{path}: missing status line"))?;
    let mut content_type = String::new();
    let mut etag = None;
    let mut tier = None;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let value = value.trim().to_string();
            if name.eq_ignore_ascii_case("content-type") {
                content_type = value;
            } else if name.eq_ignore_ascii_case("etag") {
                etag = Some(value);
            } else if name.eq_ignore_ascii_case("x-sortlens-tier") {
                tier = Some(value);
            }
        }
    }
    Ok(WireReply {
        status,
        content_type,
        etag,
        tier,
        body: raw[head_end + 4..].to_vec(),
    })
}

fn fetch_thumb(addr: &str, token: &str, id: u64, edge: u32, if_none_match: Option<&str>) -> Result<(Duration, WireReply), String> {
    let auth = format!("Bearer {token}");
    let path = format!("/thumb/{id}/{edge}");
    let mut headers = vec![("Authorization", auth.as_str()), ("Accept", "image/webp")];
    if let Some(tag) = if_none_match {
        headers.push(("If-None-Match", tag));
    }
    let started = Instant::now();
    let reply = http_request(addr, "GET", &path, &headers, b"")?;
    Ok((started.elapsed(), reply))
}

fn measure_pair(addr: &str, token: &str, id: u64, edge: u32, label: &str) -> Result<(), String> {
    let (cold_time, cold) = fetch_thumb(addr, token, id, edge, None)?;
    if cold.status != 200 {
        return Err(format!("{label} cold returned {}", cold.status));
    }
    print_wire_row(&format!("{label}, cold"), cold_time, &cold);

    let (warm_time, warm) = fetch_thumb(addr, token, id, edge, None)?;
    if warm.status != 200 {
        return Err(format!("{label} warm returned {}", warm.status));
    }
    print_wire_row(&format!("{label}, warm"), warm_time, &warm);
    Ok(())
}

fn measure_conditional(addr: &str, token: &str, id: u64, edge: u32) -> Result<(), String> {
    let (_, probe) = fetch_thumb(addr, token, id, edge, None)?;
    let Some(etag) = probe.etag else {
        println!("{:<38} {:>10}", "1200x800 /thumb 320, If-None-Match", "no ETag");
        return Ok(());
    };
    let (elapsed, reply) = fetch_thumb(addr, token, id, edge, Some(&etag))?;
    print_wire_row("1200x800 /thumb 320, If-None-Match", elapsed, &reply);
    Ok(())
}

fn measure_optional_full(addr: &str, token: &str, id: u64) -> Result<(), String> {
    let (cold_time, cold) = fetch_thumb(addr, token, id, 2048, None)?;
    if cold.status == 400 {
        println!("{:<38} {:>10}", "6000x4000 /thumb 2048", "400 (>max)");
        return Ok(());
    }
    if cold.status != 200 {
        return Err(format!("6000x4000 /thumb 2048 returned {}", cold.status));
    }
    print_wire_row("6000x4000 /thumb 2048, cold", cold_time, &cold);
    let (warm_time, warm) = fetch_thumb(addr, token, id, 2048, None)?;
    print_wire_row("6000x4000 /thumb 2048, warm", warm_time, &warm);
    Ok(())
}

fn measure_screen_12(addr: &str, token: &str, ids: &[u64], label: &str) -> Result<(), String> {
    let started = Instant::now();
    let mut first_cell = Duration::ZERO;
    let mut total_bytes: u64 = 0;
    let mut decode_total = Duration::ZERO;
    let mut content_type = String::new();
    for (index, id) in ids.iter().enumerate() {
        let (_, reply) = fetch_thumb(addr, token, *id, 320, None)?;
        if reply.status != 200 {
            return Err(format!("{label} photo {id} returned {}", reply.status));
        }
        if index == 0 {
            content_type = reply.content_type.clone();
        }
        total_bytes += reply.body.len() as u64;
        let decode_start = Instant::now();
        let _ = sortlens_thumbs::decode_image(&reply.body, 320).map_err(|error| error.to_string())?;
        decode_total += decode_start.elapsed();
        if index == 0 {
            first_cell = started.elapsed();
        }
    }
    let total = started.elapsed();
    let wire_only = total.saturating_sub(decode_total);
    println!(
        "{:<38} {:>10} {:>12} {:>14} {:>8}",
        label,
        format_ms(total),
        format_bytes(total_bytes),
        content_type,
        "12x 200"
    );
    println!(
        "  first visible cell: {}  (wire {}, client decode {}, avg {}/cell)",
        format_ms(first_cell),
        format_ms(wire_only),
        format_ms(decode_total),
        format_bytes(total_bytes / ids.len().max(1) as u64)
    );
    Ok(())
}

fn print_wire_row(label: &str, elapsed: Duration, reply: &WireReply) {
    let tier_suffix = reply.tier.as_deref().map_or(String::new(), |t| format!(" (t{t})"));
    println!(
        "{:<38} {:>10} {:>12} {:>14} {:>8}{}",
        label,
        format_ms(elapsed),
        format_bytes(reply.body.len() as u64),
        reply.content_type,
        reply.status,
        tier_suffix
    );
}

fn format_ms(duration: Duration) -> String {
    let ms = duration.as_secs_f64() * 1000.0;
    if ms < 1.0 {
        format!("{:.0} µs", duration.as_secs_f64() * 1_000_000.0)
    } else {
        format!("{ms:.2} ms")
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.2} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

/// Print the two halves of one remembered question: what the first ask cost, and what every frame
/// after it costs.
fn pair(label: &str, cold: Duration, warm: Duration) {
    println!(
        "{:<34} {:>12} {:>14}",
        label,
        format!("{:.1} µs", cold.as_secs_f64() * 1_000_000.0),
        format!("warm {:.1} µs", warm.as_secs_f64() * 1_000_000.0)
    );
}

/// Print one measured row: total time, time per item and items per second, all from the same run.
///
/// Microunits when the number is small: a suggestion pass costs microseconds per photo, and printing
/// `0.00 ms` for it would look like a measurement that did not run.
fn row(label: &str, elapsed: Duration, items: usize, noun: &str) {
    let seconds = elapsed.as_secs_f64();
    let per_item = if items == 0 { 0.0 } else { seconds / items as f64 };
    let rate = if seconds == 0.0 { 0.0 } else { items as f64 / seconds };
    let total = if seconds < 0.010 {
        format!("{:.1} µs", seconds * 1_000_000.0)
    } else {
        format!("{:.0} ms", seconds * 1000.0)
    };
    let each = if per_item < 0.010 {
        format!("{:.1} µs/{noun}", per_item * 1_000_000.0)
    } else {
        format!("{:.2} ms/{noun}", per_item * 1000.0)
    };
    println!("{label:<34} {total:>12} {each:>14} {rate:>10.0}");
}

/// A JPEG with real detail in it.
///
/// `Fixture::jpeg` paints one colour, which compresses to almost nothing and decodes without doing any
/// real work — a thumbnail rate measured on it would be a rate for the easiest possible file. This draws a
/// gradient with deterministic noise, so the decode has coefficients to reconstruct and a Huffman stream
/// to walk, and the same seed gives the same file on every machine.
fn noisy_jpeg(seed: usize, width: usize, height: usize) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(width * height * 3);
    let mut state = 0x2545_f491_4f6c_dd1d_u64 ^ (seed as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    for y in 0..height {
        for x in 0..width {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let noise = (state >> 33) as u8 / 4;
            let base = ((x * 255 / width.max(1)) + (y * 255 / height.max(1))) / 2;
            let base = u8::try_from(base).unwrap_or(u8::MAX);
            pixels.push(base.wrapping_add(noise));
            pixels.push(base.wrapping_add(noise / 2).wrapping_add(40));
            pixels.push(255_u8.saturating_sub(base).wrapping_add(noise / 3));
        }
    }
    // Valid input, fixed parameters: an encoder failure here would be a bug in the measurement, and the
    // caller has no better answer than an empty file, which the scan would then skip and silently shrink
    // every number below. So it is an error, not a default.
    match craft_jpeg::encode_baseline(&pixels, width, height, 3, 85, craft_jpeg::ChromaSubsampling::S444, &[]) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("cannot encode the measurement fixtures: {error}");
            std::process::exit(1);
        }
    }
}

/// A photo carrying the EXIF the hint pass reads, built in memory: the fixtures are encoded without it.
fn photo_with_exif(id: sortlens_core::PhotoId, index: usize) -> sortlens_engine::Photo {
    let name = format!("IMG_{index:05}.jpg");
    sortlens_engine::Photo {
        id,
        root: "/photos".to_string(),
        rel: name.clone(),
        name,
        size: 1024,
        modified: None,
        kind: sortlens_core::MediaKind::Image,
        key: index as u64 + 1,
        rating: 0,
        flag: sortlens_core::Flag::None,
        label: None,
        missing: false,
        duration_ms: None,
        fps: None,
        video_codec: None,
        width: 1200,
        height: 800,
        captured: None,
        camera: String::new(),
        lens: String::new(),
        iso: None,
        aperture: None,
        shutter: None,
        focal: None,
        tags: Vec::new(),
        tag_sources: std::collections::BTreeMap::new(),
        dismissed_suggestions: std::collections::BTreeSet::new(),
        edited: false,
        retry: false,
        sharpness: None,
        location: None,
        rev: 0,
        added: None,
        hint: None,
    }
}

fn poll_scan(engine: &mut sortlens_engine::Engine) -> Result<usize, String> {
    let deadline = Instant::now() + Duration::from_secs(600);
    loop {
        if let Some(done) = engine.poll() {
            return Ok(done.added + done.updated);
        }
        if Instant::now() > deadline {
            return Err("scan did not finish within ten minutes".to_string());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn file_size(path: &Path) -> u64 {
    std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

fn human_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.0} kB", bytes as f64 / 1024.0)
    }
}
