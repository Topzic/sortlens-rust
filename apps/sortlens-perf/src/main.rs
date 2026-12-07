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
//!   and no 60 Hz budget to check against;
//! * remote wire measurements spawn a real `sortlens-server` on loopback and measure one-shot
//!   (`Connection: close`), serial HTTP/1.1 keep-alive, and 4-worker parallel keep-alive fetches at
//!   `320 px` (grid), `1024 px` (preview), and `2048 px` (full) WebP against SL-J12 §6 budgets.

#![forbid(unsafe_code)]

use sortlens_testkit::Fixture;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const HELP_TEXT: &str = "\
sortlens-perf — reproducible local and remote-wire measurements for docs/PERF.md

Usage:
  cargo run -p sortlens-perf --release -- [options]

Options:
  --photos N           local library fixture count (default: 400)
  --thumbs N           local thumbnail sample count (default: 40)
  --frames N           local headless UI frames per layout (default: 30)
  --only-remote        skip local measurements and run only the SL-J12 remote wire suite
  --throttle-kbps N    simulate a wire bandwidth cap in kilobits/sec (e.g. 10000 for 10 Mbps
                       LTE/Wi-Fi, 2000 for 2 Mbps cellular) on remote wire reads
  -h, --help           print this help and the macOS pfctl/dnctl throttling profile

Documented macOS kernel-level throttling profile (real RTT + bandwidth on loopback/LAN):
  # 1) Create a dummynet pipe (example: 10 Mbps, 40 ms RTT -> 20 ms each way):
  sudo dnctl pipe 1 config bw 10Mbit/s delay 20ms
  # 2) Route sortlens-server TCP traffic through pipe 1 (replace 7495 with server port):
  printf 'dummynet in proto tcp from any to any port 7495 pipe 1\\n\
dummynet out proto tcp from any port 7495 to any pipe 1\\n' | sudo pfctl -a sortlens_perf -f -
  sudo pfctl -E
  # 3) Run sortlens-perf or the iOS Simulator (or enable Network Link Conditioner in Xcode):
  # 4) Remove the profile when done:
  sudo pfctl -a sortlens_perf -F all && sudo dnctl -q flush
";

const MACOS_THROTTLE_NOTE: &str = "\
  macOS kernel throttling profile (dnctl/pfctl, e.g. 10 Mbps / 40 ms RTT):
    sudo dnctl pipe 1 config bw 10Mbit/s delay 20ms
    printf 'dummynet in proto tcp from any to any port 7495 pipe 1\\ndummynet out proto tcp from any port 7495 to any pipe 1\\n' | sudo pfctl -a sortlens_perf -f -
    sudo pfctl -E   # teardown: sudo pfctl -a sortlens_perf -F all && sudo dnctl -q flush
  (For simulator walks, Xcode's Additional Tools Network Link Conditioner applies the same profile.)";

/// What to measure. Small defaults so a run finishes while the coffee is still hot.
struct Options {
    photos: usize,
    thumbs: usize,
    frames: usize,
    only_remote: bool,
    throttle_kbps: Option<u64>,
    show_help: bool,
}

impl Options {
    fn parse() -> Result<Self, String> {
        let mut options = Options {
            photos: 400,
            thumbs: 40,
            frames: 30,
            only_remote: false,
            throttle_kbps: None,
            show_help: false,
        };
        let mut args = std::env::args().skip(1);
        while let Some(flag) = args.next() {
            match flag.as_str() {
                "-h" | "--help" => {
                    options.show_help = true;
                    return Ok(options);
                }
                "--only-remote" => options.only_remote = true,
                "--photos" => options.photos = parse_usize(&flag, args.next())?.max(1),
                "--thumbs" => options.thumbs = parse_usize(&flag, args.next())?.max(1),
                "--frames" => options.frames = parse_usize(&flag, args.next())?.max(1),
                "--throttle-kbps" => options.throttle_kbps = Some(parse_u64(&flag, args.next())?.max(1)),
                other => return Err(format!("unknown flag {other} (try --help)")),
            }
        }
        Ok(options)
    }
}

fn parse_usize(flag: &str, arg: Option<String>) -> Result<usize, String> {
    arg.ok_or_else(|| format!("{flag} needs a number"))?
        .parse::<usize>()
        .map_err(|error| format!("{flag}: {error}"))
}

fn parse_u64(flag: &str, arg: Option<String>) -> Result<u64, String> {
    arg.ok_or_else(|| format!("{flag} needs a number"))?
        .parse::<u64>()
        .map_err(|error| format!("{flag}: {error}"))
}

fn main() -> Result<(), String> {
    let options = Options::parse()?;
    if options.show_help {
        print!("{HELP_TEXT}");
        return Ok(());
    }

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
    if let Some(kbps) = options.throttle_kbps {
        println!("remote throttle: simulated {kbps} kbps ({:.2} MB/s)", kbps as f64 / 8000.0);
    }

    if !options.only_remote {
        measure_local(&options, &root)?;
    }
    measure_remote(&root, options.throttle_kbps)?;

    let _ = std::fs::remove_dir_all(&root);
    Ok(())
}

fn measure_local(options: &Options, root: &Path) -> Result<(), String> {
    // Fixtures: real JPEGs, one per photo, in four folders so the scan has a tree to walk rather than a list.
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

    // 2b. Cold open: what launching the app costs before it can draw anything.
    drop(engine);
    let started = Instant::now();
    let mut engine = sortlens_engine::Engine::open(&library).map_err(|error| error.to_string())?;
    let opened = started.elapsed();
    let counted = engine.stats().total;
    row("open library (snapshot + log)", opened, counted, "photos");
    println!();

    measure_local_thumbs(options, root, &files);
    measure_local_suggestions(&mut engine);
    measure_local_memos(&mut engine);
    measure_local_frames(options, root, &mut engine);
    Ok(())
}

fn measure_local_thumbs(options: &Options, root: &Path, files: &[PathBuf]) {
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

    // 4b. Two worker threads behind the service.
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
    println!(
        "{:<34} {:>12}",
        "  requests refused at the bound",
        format!("{} of {}", service.dropped(), options.thumbs)
    );
    println!();
}

fn measure_local_suggestions(engine: &mut sortlens_engine::Engine) {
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
        let hints = sortlens_ai::Hints::new(&photo.camera, &photo.lens, photo.iso, photo.shutter, photo.focal);
        proposals += sortlens_ai::merge(&sortlens_ai::hints(&hints), &photo.tags, sortlens_ai::Caps::default()).len();
    }
    let exif_pass = started.elapsed();
    row("suggestions, with EXIF", exif_pass, exif.len(), "photos");
    println!("{:<34} {:>12}", "  proposals offered", proposals);
    println!();
}

fn measure_local_memos(engine: &mut sortlens_engine::Engine) {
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
}

fn measure_local_frames(options: &Options, root: &Path, engine: &mut sortlens_engine::Engine) {
    let ctx = egui::Context::default();
    let mut state = sortlens_ui::UiState::new(sortlens_ui::ThemeKind::Midnight, 0.0);
    let mut thumbs = sortlens_ui::Thumbnails::new(root.join("ui-thumbs"));
    let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
    let input = egui::RawInput {
        screen_rect: Some(viewport),
        ..egui::RawInput::default()
    };
    for mode in sortlens_ui::GridMode::ALL {
        state.grid_mode = mode;
        let mut frame_times = Vec::with_capacity(options.frames);
        for _ in 0..options.frames {
            let started = Instant::now();
            let mut output = ctx.run_ui(input.clone(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let _ = sortlens_ui::show(ui, &mut state, engine, &mut thumbs);
                });
            });
            output.textures_delta.clear();
            frame_times.push(started.elapsed());
        }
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
    connection: Option<String>,
    body: Vec<u8>,
}

struct RemoteFixtures {
    _fixture: Fixture,
    library: PathBuf,
    album: PathBuf,
    single_id: u64,
    single_bytes: u64,
    grid_oneshot_ids: Vec<u64>,
    grid_keepalive_ids: Vec<u64>,
    grid_parallel_ids: Vec<u64>,
    large_id: u64,
    large_bytes: u64,
    padded_id: u64,
    padded_bytes: u64,
}

/// Persistent HTTP/1.1 keep-alive connection with optional simulated bandwidth throttling.
struct KeepAliveClient {
    addr: String,
    stream: Option<TcpStream>,
    connects: u64,
    throttle_kbps: Option<u64>,
}

impl KeepAliveClient {
    fn new(addr: impl Into<String>, throttle_kbps: Option<u64>) -> Self {
        Self {
            addr: addr.into(),
            stream: None,
            connects: 0,
            throttle_kbps,
        }
    }

    fn connects(&self) -> u64 {
        self.connects
    }

    fn request(&mut self, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<WireReply, String> {
        if let Some(mut stream) = self.stream.take() {
            match exchange_keep_alive(&mut stream, method, path, headers, body, self.throttle_kbps) {
                Ok(reply) => {
                    if !reply.connection.as_deref().is_some_and(|v| v.eq_ignore_ascii_case("close")) {
                        self.stream = Some(stream);
                    }
                    return Ok(reply);
                }
                Err(_) => {
                    // Server closed an idle socket: fall through to one fresh reconnect.
                }
            }
        }
        let mut stream = TcpStream::connect(&self.addr).map_err(|error| format!("connect {}: {error}", self.addr))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
        self.connects += 1;
        let reply = exchange_keep_alive(&mut stream, method, path, headers, body, self.throttle_kbps)?;
        if !reply.connection.as_deref().is_some_and(|v| v.eq_ignore_ascii_case("close")) {
            self.stream = Some(stream);
        }
        Ok(reply)
    }

    fn fetch_thumb(&mut self, token: &str, id: u64, edge: u32, if_none_match: Option<&str>) -> Result<(Duration, WireReply), String> {
        let auth = format!("Bearer {token}");
        let path = format!("/thumb/{id}/{edge}");
        let mut headers = vec![("Authorization", auth.as_str()), ("Accept", "image/webp")];
        if let Some(tag) = if_none_match {
            headers.push(("If-None-Match", tag));
        }
        let started = Instant::now();
        let reply = self.request("GET", &path, &headers, b"")?;
        Ok((started.elapsed(), reply))
    }
}

struct PairOutcome {
    cold_time: Duration,
    warm_time: Duration,
    warm_decode: Duration,
    bytes: u64,
}

struct ScreenOutcome {
    total: Duration,
    first_cell: Duration,
    wire_only: Duration,
    decode_total: Duration,
    total_bytes: u64,
    connects: u64,
}

struct BudgetSamples {
    grid_bytes_1200: u64,
    grid_bytes_6000: u64,
    preview_bytes_1200: u64,
    preview_bytes_6000: u64,
    full_bytes_6000: u64,
    first_cell_warm_4w: Duration,
    screen_12_warm_4w: Duration,
    screen_12_cold_4w: Duration,
    viewer_preview_warm_1200: Duration,
    viewer_preview_warm_6000: Duration,
    padded_cold_320: Duration,
    large_cold_320: Duration,
    screen_12_bytes: u64,
}

fn measure_remote(root: &Path, throttle_kbps: Option<u64>) -> Result<(), String> {
    println!("remote wire (loopback sortlens-server):");
    if let Some(kbps) = throttle_kbps {
        println!("  simulated wire bandwidth cap: {kbps} kbps");
    }
    let server_bin = locate_server_bin()?;
    let built = Instant::now();
    let fixtures = build_remote_fixtures(root)?;
    println!(
        "  remote fixtures: 37x 1200x800 ({} each: 1 single + 3x12 grid screens), 1x 6000x4000 ({}, {} B), 1x padded ({}, {} B) in {:?}",
        human_size(fixtures.single_bytes),
        human_size(fixtures.large_bytes),
        fixtures.large_bytes,
        human_size(fixtures.padded_bytes),
        fixtures.padded_bytes,
        built.elapsed()
    );

    let server = spawn_server(&server_bin, &fixtures.library, &fixtures.album)?;
    let token = pair_server(&server.addr, &server.code)?;
    let mut client = KeepAliveClient::new(&server.addr, throttle_kbps);

    println!(
        "{:<46} {:>10} {:>12} {:>14} {:>8}",
        "remote measurement", "time", "bytes", "content-type", "status"
    );

    // Single 1200x800 photo across all three tiers (keep-alive).
    let s1200_320 = measure_pair(&mut client, &token, fixtures.single_id, 320, "1200x800 /thumb 320 (keep-alive)")?;
    let s1200_1024 = measure_pair(&mut client, &token, fixtures.single_id, 1024, "1200x800 /thumb 1024 (keep-alive)")?;
    let _ = measure_pair(&mut client, &token, fixtures.single_id, 2048, "1200x800 /thumb 2048 (keep-alive)")?;
    measure_conditional(&mut client, &token, fixtures.single_id, 320)?;

    // 12-cell grid screen comparisons: one-shot close vs keep-alive serial vs 4-worker parallel keep-alive.
    let _ = measure_screen_12_oneshot(
        &server.addr,
        &token,
        &fixtures.grid_oneshot_ids,
        throttle_kbps,
        "12-cell screen, cold (one-shot close)",
    )?;
    let _ = measure_screen_12_oneshot(
        &server.addr,
        &token,
        &fixtures.grid_oneshot_ids,
        throttle_kbps,
        "12-cell screen, warm (one-shot close)",
    )?;

    let _ = measure_screen_12_keepalive(
        &server.addr,
        &token,
        &fixtures.grid_keepalive_ids,
        throttle_kbps,
        "12-cell screen, cold (1w keep-alive)",
    )?;
    let _ = measure_screen_12_keepalive(
        &server.addr,
        &token,
        &fixtures.grid_keepalive_ids,
        throttle_kbps,
        "12-cell screen, warm (1w keep-alive)",
    )?;

    let screen_cold_4w = measure_screen_12_parallel(
        &server.addr,
        &token,
        &fixtures.grid_parallel_ids,
        4,
        throttle_kbps,
        "12-cell screen, cold (4w keep-alive)",
    )?;
    let screen_warm_4w = measure_screen_12_parallel(
        &server.addr,
        &token,
        &fixtures.grid_parallel_ids,
        4,
        throttle_kbps,
        "12-cell screen, warm (4w keep-alive)",
    )?;

    // Large 24 MP 6000x4000 still across grid (320), preview (1024), and full (2048) tiers.
    let s6000_320 = measure_pair(&mut client, &token, fixtures.large_id, 320, "6000x4000 /thumb 320 (keep-alive)")?;
    let s6000_1024 = measure_pair(&mut client, &token, fixtures.large_id, 1024, "6000x4000 /thumb 1024 (keep-alive)")?;
    let s6000_2048 = measure_pair(&mut client, &token, fixtures.large_id, 2048, "6000x4000 /thumb 2048 (keep-alive)")?;

    // 40 MiB padded still modelling whole-file read cost across grid, preview, and full tiers.
    let padded_320 = measure_pair(
        &mut client,
        &token,
        fixtures.padded_id,
        320,
        "40 MiB padded /thumb 320 (keep-alive)",
    )?;
    let _ = measure_pair(
        &mut client,
        &token,
        fixtures.padded_id,
        1024,
        "40 MiB padded /thumb 1024 (keep-alive)",
    )?;
    let _ = measure_pair(
        &mut client,
        &token,
        fixtures.padded_id,
        2048,
        "40 MiB padded /thumb 2048 (keep-alive)",
    )?;

    println!(
        "  single-client keep-alive TCP connects across all single-tier checks: {}",
        client.connects()
    );
    println!();

    print_budget_summary(&BudgetSamples {
        grid_bytes_1200: s1200_320.bytes,
        grid_bytes_6000: s6000_320.bytes,
        preview_bytes_1200: s1200_1024.bytes,
        preview_bytes_6000: s6000_1024.bytes,
        full_bytes_6000: s6000_2048.bytes,
        first_cell_warm_4w: screen_warm_4w.first_cell,
        screen_12_warm_4w: screen_warm_4w.total,
        screen_12_cold_4w: screen_cold_4w.total,
        viewer_preview_warm_1200: s1200_1024.warm_time + s1200_1024.warm_decode,
        viewer_preview_warm_6000: s6000_1024.warm_time + s6000_1024.warm_decode,
        padded_cold_320: padded_320.cold_time,
        large_cold_320: s6000_320.cold_time,
        screen_12_bytes: screen_warm_4w.total_bytes,
    });

    println!("{MACOS_THROTTLE_NOTE}");
    drop(server);
    println!();
    Ok(())
}

fn print_budget_summary(samples: &BudgetSamples) {
    println!("SL-J12 §6 budget summary (informational — timings are not CI assertions):");
    println!("{:<44} {:>10} {:>10}   {:<34}", "measure", "target", "cap", "measured");
    println!(
        "{:<44} {:>10} {:>10}   {:<34}",
        "Grid answer, 320 px WebP",
        "<= 25 KB",
        "40 KB",
        format!(
            "{} (1200) / {} (6000)",
            format_bytes(samples.grid_bytes_1200),
            format_bytes(samples.grid_bytes_6000)
        )
    );
    println!(
        "{:<44} {:>10} {:>10}   {:<34}",
        "Preview answer, 1024 px WebP",
        "<= 180 KB",
        "300 KB",
        format!(
            "{} (1200) / {} (6000)",
            format_bytes(samples.preview_bytes_1200),
            format_bytes(samples.preview_bytes_6000)
        )
    );
    println!(
        "{:<44} {:>10} {:>10}   {:<34}",
        "Full tier, 2048 px WebP",
        "<= 700 KB",
        "1.2 MB",
        format!("{} (6000x4000)", format_bytes(samples.full_bytes_6000))
    );
    println!(
        "{:<44} {:>10} {:>10}   {:<34}",
        "First visible cell, warm, 4w",
        "<= 150 ms",
        "400 ms",
        format_ms(samples.first_cell_warm_4w)
    );
    println!(
        "{:<44} {:>10} {:>10}   {:<34}",
        "12-cell screen, warm, 4w",
        "<= 800 ms",
        "1.5 s",
        format_ms(samples.screen_12_warm_4w)
    );
    println!(
        "{:<44} {:>10} {:>10}   {:<34}",
        "12-cell screen, cold, 4w (JPEG stills*)",
        "<= 3 s",
        "6 s",
        format_ms(samples.screen_12_cold_4w)
    );
    println!(
        "{:<44} {:>10} {:>10}   {:<34}",
        "Viewer sharp (preview 1024), warm",
        "<= 400 ms",
        "1 s",
        format!(
            "{} (1200) / {} (6000)",
            format_ms(samples.viewer_preview_warm_1200),
            format_ms(samples.viewer_preview_warm_6000)
        )
    );
    println!(
        "{:<44} {:>10} {:>10}   {:<34}",
        "Cold 320 derivative (40 MiB pad / 24 MP*)",
        "<= 150 ms",
        "400 ms",
        format!("{} / {}", format_ms(samples.padded_cold_320), format_ms(samples.large_cold_320))
    );
    println!(
        "{:<44} {:>10} {:>10}   {:<34}",
        "Bytes moved for a 12-cell screen",
        "<= 300 KB",
        "500 KB",
        format_bytes(samples.screen_12_bytes)
    );
    println!("  * No real camera RAW fixture ships in this repo; 40 MiB padded JPEG models whole-file read only.");
    println!();
}

fn build_remote_fixtures(root: &Path) -> Result<RemoteFixtures, String> {
    let fixture = Fixture::new("perf-remote");
    let single_path = fixture.jpeg_detailed("single/still_1200x800.jpg", 1200, 800, 101);
    let single_bytes = file_size(&single_path);
    for index in 0..12usize {
        fixture.jpeg_detailed(&format!("grid_oneshot/IMG_{index:02}.jpg"), 1200, 800, 200 + index as u64);
        fixture.jpeg_detailed(&format!("grid_keepalive/IMG_{index:02}.jpg"), 1200, 800, 300 + index as u64);
        fixture.jpeg_detailed(&format!("grid_parallel/IMG_{index:02}.jpg"), 1200, 800, 400 + index as u64);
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
    let mut grid_oneshot_ids = Vec::with_capacity(12);
    let mut grid_keepalive_ids = Vec::with_capacity(12);
    let mut grid_parallel_ids = Vec::with_capacity(12);
    for photo in page.photos {
        let rel = photo.rel.replace('\\', "/");
        if rel == "single/still_1200x800.jpg" {
            single_id = Some(photo.id.0);
        } else if rel == "large/still_6000x4000.jpg" {
            large_id = Some(photo.id.0);
        } else if rel == "padded/pad_40mb.jpg" {
            padded_id = Some(photo.id.0);
        } else if rel.starts_with("grid_oneshot/IMG_") {
            grid_oneshot_ids.push(photo.id.0);
        } else if rel.starts_with("grid_keepalive/IMG_") {
            grid_keepalive_ids.push(photo.id.0);
        } else if rel.starts_with("grid_parallel/IMG_") {
            grid_parallel_ids.push(photo.id.0);
        }
    }
    engine.close().map_err(|error| error.to_string())?;

    if grid_oneshot_ids.len() != 12 || grid_keepalive_ids.len() != 12 || grid_parallel_ids.len() != 12 {
        return Err(format!(
            "expected 3x12 grid fixtures, indexed {}/{}/{}",
            grid_oneshot_ids.len(),
            grid_keepalive_ids.len(),
            grid_parallel_ids.len()
        ));
    }
    Ok(RemoteFixtures {
        _fixture: fixture,
        library,
        album,
        single_id: single_id.ok_or_else(|| "single fixture missing from catalog".to_string())?,
        single_bytes,
        grid_oneshot_ids,
        grid_keepalive_ids,
        grid_parallel_ids,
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
    let shared = Arc::clone(&lines);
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
    let reply = http_one_shot(
        addr,
        "POST",
        "/pair",
        &[("Content-Type", "application/json")],
        body.as_bytes(),
        None,
    )?;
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

fn apply_throttle(bytes: usize, throttle_kbps: Option<u64>) {
    if let Some(kbps) = throttle_kbps
        && bytes > 0
    {
        let secs = (bytes as f64 * 8.0) / (kbps as f64 * 1000.0);
        if secs > 0.0 {
            std::thread::sleep(Duration::from_secs_f64(secs));
        }
    }
}

fn http_one_shot(
    addr: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    throttle_kbps: Option<u64>,
) -> Result<WireReply, String> {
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
    let reply = parse_head(&head_text, path, raw[head_end + 4..].to_vec())?;
    apply_throttle(reply.body.len(), throttle_kbps);
    Ok(reply)
}

fn exchange_keep_alive(
    stream: &mut TcpStream,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    throttle_kbps: Option<u64>,
) -> Result<WireReply, String> {
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: sortlens\r\nConnection: keep-alive\r\nContent-Length: {}\r\n",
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

    let mut raw_head = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    while !raw_head.ends_with(b"\r\n\r\n") {
        let n = stream.read(&mut byte).map_err(|error| format!("read head {path}: {error}"))?;
        if n == 0 {
            return Err(format!("{path}: EOF before response head"));
        }
        raw_head.push(byte[0]);
    }
    let head_text = String::from_utf8_lossy(&raw_head[..raw_head.len() - 4]);
    let mut reply = parse_head(&head_text, path, Vec::new())?;
    let content_length = parse_content_length(&head_text);
    if reply.status != 304 && content_length > 0 {
        let mut response_body = vec![0u8; content_length];
        stream
            .read_exact(&mut response_body)
            .map_err(|error| format!("read body {path}: {error}"))?;
        apply_throttle(response_body.len(), throttle_kbps);
        reply.body = response_body;
    }
    Ok(reply)
}

fn parse_content_length(head_text: &str) -> usize {
    head_text
        .lines()
        .skip(1)
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0)
}

fn parse_head(head_text: &str, path: &str, body: Vec<u8>) -> Result<WireReply, String> {
    let mut lines = head_text.lines();
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| format!("{path}: missing status line"))?;
    let mut content_type = String::new();
    let mut etag = None;
    let mut tier = None;
    let mut connection = None;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let value = value.trim().to_string();
            if name.eq_ignore_ascii_case("content-type") {
                content_type = value;
            } else if name.eq_ignore_ascii_case("etag") {
                etag = Some(value);
            } else if name.eq_ignore_ascii_case("x-sortlens-tier") {
                tier = Some(value);
            } else if name.eq_ignore_ascii_case("connection") {
                connection = Some(value);
            }
        }
    }
    Ok(WireReply {
        status,
        content_type,
        etag,
        tier,
        connection,
        body,
    })
}

fn measure_pair(client: &mut KeepAliveClient, token: &str, id: u64, edge: u32, label: &str) -> Result<PairOutcome, String> {
    let (cold_time, cold) = client.fetch_thumb(token, id, edge, None)?;
    if cold.status != 200 {
        return Err(format!("{label} cold returned {}", cold.status));
    }
    print_wire_row(&format!("{label}, cold"), cold_time, &cold);

    let (warm_time, warm) = client.fetch_thumb(token, id, edge, None)?;
    if warm.status != 200 {
        return Err(format!("{label} warm returned {}", warm.status));
    }
    let decode_start = Instant::now();
    let _ = sortlens_thumbs::decode_image(&warm.body, edge).map_err(|error| error.to_string())?;
    let warm_decode = decode_start.elapsed();
    print_wire_row(&format!("{label}, warm"), warm_time, &warm);
    Ok(PairOutcome {
        cold_time,
        warm_time,
        warm_decode,
        bytes: warm.body.len() as u64,
    })
}

fn measure_conditional(client: &mut KeepAliveClient, token: &str, id: u64, edge: u32) -> Result<(), String> {
    let (_, probe) = client.fetch_thumb(token, id, edge, None)?;
    let Some(etag) = probe.etag else {
        println!("{:<46} {:>10}", "1200x800 /thumb 320, If-None-Match", "no ETag");
        return Ok(());
    };
    let (elapsed, reply) = client.fetch_thumb(token, id, edge, Some(&etag))?;
    print_wire_row("1200x800 /thumb 320, If-None-Match", elapsed, &reply);
    Ok(())
}

fn measure_screen_12_oneshot(
    addr: &str,
    token: &str,
    ids: &[u64],
    throttle_kbps: Option<u64>,
    label: &str,
) -> Result<ScreenOutcome, String> {
    let auth = format!("Bearer {token}");
    let headers = [("Authorization", auth.as_str()), ("Accept", "image/webp")];
    let started = Instant::now();
    let mut first_cell = Duration::ZERO;
    let mut total_bytes: u64 = 0;
    let mut decode_total = Duration::ZERO;
    let mut content_type = String::new();
    for (index, id) in ids.iter().enumerate() {
        let path = format!("/thumb/{id}/320");
        let reply = http_one_shot(addr, "GET", &path, &headers, b"", throttle_kbps)?;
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
    let outcome = ScreenOutcome {
        total,
        first_cell,
        wire_only: total.saturating_sub(decode_total),
        decode_total,
        total_bytes,
        connects: ids.len() as u64,
    };
    print_screen_outcome(label, &content_type, ids.len(), &outcome);
    Ok(outcome)
}

fn measure_screen_12_keepalive(
    addr: &str,
    token: &str,
    ids: &[u64],
    throttle_kbps: Option<u64>,
    label: &str,
) -> Result<ScreenOutcome, String> {
    let mut client = KeepAliveClient::new(addr, throttle_kbps);
    let started = Instant::now();
    let mut first_cell = Duration::ZERO;
    let mut total_bytes: u64 = 0;
    let mut decode_total = Duration::ZERO;
    let mut content_type = String::new();
    for (index, id) in ids.iter().enumerate() {
        let (_, reply) = client.fetch_thumb(token, *id, 320, None)?;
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
    let outcome = ScreenOutcome {
        total,
        first_cell,
        wire_only: total.saturating_sub(decode_total),
        decode_total,
        total_bytes,
        connects: client.connects(),
    };
    print_screen_outcome(label, &content_type, ids.len(), &outcome);
    Ok(outcome)
}

struct WorkerMetrics {
    bytes: u64,
    wire_total: Duration,
    decode_total: Duration,
    connects: u64,
    content_type: String,
}

fn measure_screen_12_parallel(
    addr: &str,
    token: &str,
    ids: &[u64],
    workers: usize,
    throttle_kbps: Option<u64>,
    label: &str,
) -> Result<ScreenOutcome, String> {
    let started = Instant::now();
    let next_idx = Arc::new(AtomicUsize::new(0));
    let first_cell_done: Arc<Mutex<Option<Duration>>> = Arc::new(Mutex::new(None));
    let ids = Arc::new(ids.to_vec());

    let mut handles = Vec::with_capacity(workers);
    for _ in 0..workers {
        let addr = addr.to_string();
        let token = token.to_string();
        let ids = Arc::clone(&ids);
        let next_idx = Arc::clone(&next_idx);
        let first_cell_done = Arc::clone(&first_cell_done);
        handles.push(std::thread::spawn(move || -> Result<WorkerMetrics, String> {
            let mut client = KeepAliveClient::new(addr, throttle_kbps);
            let mut bytes = 0u64;
            let mut wire_total = Duration::ZERO;
            let mut decode_total = Duration::ZERO;
            let mut content_type = String::new();
            loop {
                let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                if idx >= ids.len() {
                    break;
                }
                let id = ids[idx];
                let (wire, reply) = client.fetch_thumb(&token, id, 320, None)?;
                if reply.status != 200 {
                    return Err(format!("photo {id} returned {}", reply.status));
                }
                if content_type.is_empty() {
                    content_type = reply.content_type;
                }
                wire_total += wire;
                bytes += reply.body.len() as u64;
                let decode_start = Instant::now();
                let _ = sortlens_thumbs::decode_image(&reply.body, 320).map_err(|error| error.to_string())?;
                decode_total += decode_start.elapsed();
                if let Ok(mut guard) = first_cell_done.lock()
                    && guard.is_none()
                {
                    *guard = Some(started.elapsed());
                }
            }
            Ok(WorkerMetrics {
                bytes,
                wire_total,
                decode_total,
                connects: client.connects(),
                content_type,
            })
        }));
    }

    let mut total_bytes = 0u64;
    let mut wire_sum = Duration::ZERO;
    let mut decode_sum = Duration::ZERO;
    let mut connects = 0u64;
    let mut content_type = String::new();
    for handle in handles {
        let metrics = handle.join().map_err(|_| "parallel worker panicked".to_string())??;
        total_bytes += metrics.bytes;
        wire_sum += metrics.wire_total;
        decode_sum += metrics.decode_total;
        connects += metrics.connects;
        if content_type.is_empty() {
            content_type = metrics.content_type;
        }
    }

    let total = started.elapsed();
    let first_cell = first_cell_done.lock().ok().and_then(|g| *g).unwrap_or(total);
    let outcome = ScreenOutcome {
        total,
        first_cell,
        wire_only: wire_sum,
        decode_total: decode_sum,
        total_bytes,
        connects,
    };
    print_screen_outcome(label, &content_type, ids.len(), &outcome);
    Ok(outcome)
}

fn print_screen_outcome(label: &str, content_type: &str, count: usize, outcome: &ScreenOutcome) {
    println!(
        "{:<46} {:>10} {:>12} {:>14} {:>8}",
        label,
        format_ms(outcome.total),
        format_bytes(outcome.total_bytes),
        content_type,
        format!("{count}x 200")
    );
    println!(
        "  first visible cell: {}  (wire {}, decode {}, avg {}/cell, {} TCP connects)",
        format_ms(outcome.first_cell),
        format_ms(outcome.wire_only),
        format_ms(outcome.decode_total),
        format_bytes(outcome.total_bytes / count.max(1) as u64),
        outcome.connects
    );
}

fn print_wire_row(label: &str, elapsed: Duration, reply: &WireReply) {
    let tier_suffix = reply.tier.as_deref().map_or(String::new(), |t| format!(" (t{t})"));
    println!(
        "{:<46} {:>10} {:>12} {:>14} {:>8}{}",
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
