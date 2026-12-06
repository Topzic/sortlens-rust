# Performance: what was measured, on what, and what was not

Every number here came from `cargo xtask perf`, run on the machine named below, in a release build. Nothing
is estimated, and nothing is copied from a plan. Run the same command on your own machine and you should get
numbers in the same shape, though not the same digits: fixtures are regenerated locally, the JPEG decoder is
scalar, and disc cache decides how fast a first scan goes.

```
hardware  Apple M4, 16 GB, macOS 27.0.1, 10 logical cores
toolchain rust 1.95.0, edition 2024, aarch64-linux-android and aarch64-apple-ios installed
command   cargo xtask perf --photos 2000 --thumbs 200 --frames 120
          cargo xtask perf --photos 10000 --thumbs 20 --frames 40
build     release (the binary prints a warning when it is a debug build, because those timings lie)
```

The fixtures are generated, not photographed: `1200×800` JPEGs at quality 85 with a gradient and
deterministic noise, so the decoder has coefficients to reconstruct and a Huffman stream to walk. A flat
colour would have compressed to nothing and produced a thumbnail rate for the easiest possible file. They
carry no EXIF, which is why "suggestions, as indexed" offers nothing and a second pass with camera, lens,
ISO and focal length set in memory is measured separately.

## Two thousand photos

| measurement | total | per item | rate |
|---|---:|---:|---:|
| scan (walk + stat) | 382 ms | 191 µs/file | 5 235 files/s |
| index (scan + EXIF + catalog op) | 379 ms | 190 µs/photo | 5 275 photos/s |
| open library (snapshot + log) | 6.2 ms | 3.1 µs/photo | 321 507 opens/s |
| thumbnail decode, cold, 128 px | 1 896 ms | 9.5 ms/thumb | 105 thumbs/s |
| thumbnail read, warm (cache hit) | 3.2 ms | 16 µs/thumb | 62 293 thumbs/s |
| thumbnail service, 2 workers | 1 000 ms | 5.0 ms/thumb | 200 thumbs/s |
| requests refused at the 4 096 bound | 0 of 200 | — | — |
| suggestions, with EXIF | 754 µs | 0.4 µs/photo | 2 653 252 photos/s |
| grid frame, 1440×900, headless, square | 0.28 ms median | p95 0.33 ms | 3 545 frames/s |
| grid frame, 1440×900, headless, justified | 0.14 ms median | p95 0.16 ms | 6 928 frames/s |
| first frame (fonts, first layout) | 4.3 ms | — | — |

Justified is cheaper per frame because its row pack is cached and only rebuilt when the width, filter, sort,
count or target height changes — the number measures painting at a steady state, not the pack. The pack itself
is one pass over the filtered library's aspect ratios (paged from the catalog), and its cost shows up on the
frame that changes one of those inputs, not in this median.

## Ten thousand photos

| measurement | total | per item | rate |
|---|---:|---:|---:|
| scan (walk + stat) | 8.2 s | 823 µs/file | 1 215 files/s |
| index (scan + EXIF + catalog op) | 11.2 s | 1.1 ms/photo | 889 photos/s |
| open library (snapshot + log) | 30 ms | 3.0 µs/photo | 332 306 opens/s |
| grid frame, 1440×900, headless, square | 1.40 ms median | p95 1.76 ms | 716 frames/s |

Scan drops from 5 200 to 1 200 files/s between two and ten thousand files because the walk also reads each
file to derive its content key: five gigabytes of JPEGs stop fitting in the page cache, and the number
becomes a disk number. That is worth knowing and not worth optimising yet — a scan is a background job with
a progress bar, and it is bounded by I/O rather than by anything this project controls.

## The bug the measurement found

The first ten-thousand-photo run took **78 seconds** to index, 7.8 ms per photo against 0.19 ms at two
thousand. That is not a slope, it is a different shape, so it was worth chasing rather than documenting.

Two defects, both in the snapshot policy:

1. `commit` took a snapshot every 256 operations, and a snapshot rewrites **every** photo in the library.
   Ten thousand files therefore meant 39 rewrites of a growing file — quadratic work for linear input.
2. `snapshot()` never reset the counter of operations since the last snapshot. Once a library crossed 256
   commits, `unlogged` stayed above the threshold forever, so *every single edit* rewrote the whole library.
   On a large library that turns an ordinary rating change into a full-file write.

The fix keeps the guarantee and drops the cost: a sync is a batch that takes one snapshot at its end (a
crash mid-import replays the log, which is what the log is for), the counter is reset by the snapshot, and
single interactive edits keep the 256-op cadence. Tests assert the work rather than a duration, so they
cannot pass by accident on a fast machine: `a_large_sync_takes_one_snapshot_instead_of_one_every_256_ops`
and `single_edits_still_snapshot_every_256_commits`.

After the fix, ten thousand photos index in 11.2 s at 1.1 ms per photo — the same per-photo cost as two
thousand, so the curve is linear. That is a 7× improvement on the same machine, same fixtures, same command.

## Four thousand photos: the questions a frame asks

The shell asks the library a handful of whole-library questions while it paints — the count beside each
root in the sidebar, the subfolders of the folder being browsed, the map's dots, the keyword packs on
disk, and the change log behind the Recent changes window. Each is answered from a memo keyed on the
catalog's revision (and, for packs, on the folder's own stamp), so the first ask does the work and every
frame after it is an `Arc` clone:

| question | first ask | every frame after |
|---|---:|---:|
| roots and their counts | 539 µs | 0.1 µs |
| subfolders of the root | 413 µs | 0.1 µs |
| map dots at zoom 6 | 78 µs | 0.0 µs |
| keyword packs on disk | 47 µs | 19.4 µs |
| change log, 60 entries | 4.6 ms | 0.1 µs |
| photos queued for a metadata retry | 68 µs | 0.0 µs |
| photos with no camera and no date | 71 µs | 0.0 µs |
| basemap, a tile folder with a credit | 449 µs | 84 µs |

The packs row is the one warm number that is not zero: a pack is a file, not an operation, so it is keyed
on the folder's contents (count, total bytes, newest mtime) and costs one `read_dir` per frame to be sure
it has not changed. The change log's first ask was **29.1 ms** before it read the log backwards: the newest
record is the last line, so it now stops once the window is full instead of decoding every record in the
file — of which the ones that touch the whole library carry every id they touched.

The two Health counters were asked for by the panel every frame, and both used to be answered by building
the list and reading its length: with four thousand photographs and not one of them carrying EXIF, that was
a clone and a sort of all four thousand, twice, per frame. The count is a walk with no allocation; the
measured 71 µs is that walk, and the memo means only a change pays it again.

The basemap is the last one: Places asks for the tile set on every frame, and `TileSet::open` reads the
credit and walks the zoom levels (or opens the MBTiles archive and queries its metadata). It is not part
of the catalog's revision — a credit written or an archive dropped in is not an operation — so it is
remembered against a stamp of its own: the folder's and the archive's length and modification, and the
credit's. The measured warm 84 µs is those three stats on this machine (Windows, a temp directory); the
449 µs cold is the open the frame used to pay every time.

What this does not measure: a library with a basemap installed. `Engine::tileset()` is still asked on
every frame of the Places view, and with a `tiles.mbtiles` archive beside the catalog that is a SQLite
open per frame. Nothing on this machine has one.

## Remote wire thumbnails (SL-J12)

Measured against a real `sortlens-server` child process over loopback (`127.0.0.1`), spawned by
`sortlens-perf` against a temporary library populated from `sortlens-testkit`:

```
host      macos aarch64, macOS 27.0.1 (26A434), 10 logical cores
toolchain rust 1.98.0, edition 2024
command   cargo run -p sortlens-perf --release
fixtures  13x 1200x800 detailed JPEG (396 kB each)
          1x 6000x4000 detailed JPEG (9.6 MB / 10 045 924 B)
          1x 40 MiB padded JPEG (40.0 MiB / 41 943 040 B: 1200x800 JPEG + trailing zeros)
```

### S0 baseline (before server derivative cache or WebP)

Every request sent `Accept: image/webp`; before S1 the server ignored `Accept`, carried no
derivative cache, sent no `ETag`, and re-decoded and PNG-encoded every request from scratch.

| measurement | cold | warm (2nd ask) | response bytes | content-type |
|---|---:|---:|---:|---|
| 1200×800 `/thumb` 320 px | 33.62 ms | 13.75 ms | 115.0 KiB | `image/png` |
| 1200×800 `/thumb` 1024 px | 61.69 ms | 61.64 ms | 1.11 MiB | `image/png` |
| 1200×800 `/thumb` 320 px `If-None-Match` | — | no `ETag` | — | — |
| 12-cell screen (320 px, fetch + decode) | 169.59 ms | 169.64 ms | 1.35 MiB (114.8 KiB/cell) | `image/png` |
| 12-cell first visible cell (320 px) | 14.22 ms | 14.14 ms | — | `image/png` |
| 12-cell breakdown (wire / client decode) | 163.25 ms / 6.34 ms | 163.41 ms / 6.24 ms | — | `image/png` |
| 6000×4000 still `/thumb` 320 px | 199.88 ms | 194.27 ms | 77.1 KiB | `image/png` |
| 6000×4000 still `/thumb` 1024 px | 262.12 ms | 263.85 ms | 1.01 MiB | `image/png` |
| 6000×4000 still `/thumb` 2048 px | `400` (> 1024 ceiling) | — | — | `application/json` |
| 40 MiB padded `/thumb` 320 px | 16.41 ms | 16.53 ms | 113.0 KiB | `image/png` |
| 40 MiB padded `/thumb` 1024 px | 65.34 ms | 64.23 ms | 1.08 MiB | `image/png` |

Three facts the baseline proves before any code changes:

1. **Zero caching**: cold and warm timings are identical (169.59 ms vs 169.64 ms for the 12-cell
   screen; 199.88 ms vs 194.27 ms for the 24 MP still). Every repeat scroll or reopen pays full
   read + decode + encode again.
2. **PNG blows the wire budget by 4–6×**: a 320 px thumbnail is ~115 KiB (1.35 MiB for 12 cells)
   and a 1024 px preview is ~1.1 MiB, because lossless PNG cannot compress photographic detail.
3. **Whole-file read scales with storage**: on warm loopback NVMe page cache, the 40 MiB padded
   file adds ~2.7 ms over the 396 kB still of the same image (`16.5 ms` vs `13.8 ms`), and on cold
   disk or a NAS/external drive that cost grows linearly with the full 40 MiB read on every request.

### S1 (server derivative cache, lossy WebP, ETag/304)

Same machine, same fixtures, same command (`cargo build --release -p sortlens-server && cargo run -p sortlens-perf --release`)
after adding the on-disk encoded derivative cache (`crates/thumbs/src/derived.rs`), lossy VP8 WebP
with JPEG fallback via `Accept`, tier mapping (`320 / 384 / 1024 / 2048`), and `ETag` / `304 Not Modified`:

| measurement | cold | warm (2nd ask) | response bytes | content-type | status |
|---|---:|---:|---:|---|---|
| 1200×800 `/thumb` 320 px | 36.34 ms | 495 µs | 3.6 KiB | `image/webp` | `200` (`t320`) |
| 1200×800 `/thumb` 1024 px | 83.30 ms | 353 µs | 81.7 KiB | `image/webp` | `200` (`t1024`) |
| 1200×800 `/thumb` 320 px `If-None-Match` | — | 204 µs | 0 B | — | `304` (`t320`) |
| 12-cell screen (320 px, fetch + decode) | 151.38 ms | 14.32 ms | 43.1 KiB (3.6 KiB/cell) | `image/webp` | 12× `200` |
| 12-cell first visible cell (320 px) | 12.62 ms | 1.19 ms | — | `image/webp` | `200` |
| 12-cell breakdown (wire / client decode) | 139.94 ms / 11.44 ms | 3.32 ms / 11.00 ms | — | `image/webp` | — |
| 6000×4000 still `/thumb` 320 px | 199.50 ms | 291 µs | 2.4 KiB | `image/webp` | `200` (`t320`) |
| 6000×4000 still `/thumb` 1024 px | 247.82 ms | 335 µs | 28.1 KiB | `image/webp` | `200` (`t1024`) |
| 6000×4000 still `/thumb` 2048 px | 775.30 ms | 580 µs | 236.1 KiB | `image/webp` | `200` (`t2048`) |
| 40 MiB padded `/thumb` 320 px | 15.52 ms | 273 µs | 3.6 KiB | `image/webp` | `200` (`t320`) |
| 40 MiB padded `/thumb` 1024 px | 73.09 ms | 410 µs | 82.5 KiB | `image/webp` | `200` (`t1024`) |

What changed between S0 and S1:

1. **Payload sizes dropped 14–32×**: a 320 px cell dropped from 115.0 KiB PNG to 3.6 KiB WebP
   (12-cell screen from 1.35 MiB to 43.1 KiB), and a 1024 px preview dropped from 1.11 MiB to
   81.7 KiB; the new 2048 px Full tier is 236.1 KiB on the 6000×4000 fixture. Every size is well
   inside the §6 targets below.
2. **Warm latency dropped 28–787×**: cache hits return in 273–580 µs with zero decode or encode,
   and `If-None-Match` returns `304 Not Modified` with 0 bytes in 204 µs. The warm 12-cell screen
   (fetch + client decode) fell from 169.64 ms to 14.32 ms (3.32 ms wire, 11.00 ms client decode).
3. **Cold misses remain decode-bound**: on a cold 6000×4000 still, `/thumb 1024` takes 247.82 ms
   and `/thumb 2048` takes 775.30 ms because full-resolution decode + lossy WebP encode still run
   synchronously on the first request; Slice 2 addresses cold RAW/JPEG decode cost and background
   pre-warming, and Slice 3 adds concurrency/caching on the phone side.

### S2 (post-scan pre-warm, in-flight dedupe, typed 415 refusals, bounded RAF reads)

After S2:

* **Background grid pre-warming:** when a scan completes (`Server::pump` collecting
  `Engine::poll() -> Some(ScanFinished)`), a single low-priority worker (`Prewarmer` in
  `crates/thumbs/src/derived.rs`) walks the catalog newest-first and fills `Tier::Grid` (320 px
  WebP) only, capped at 200 photos per quiet period so large libraries do not saturate a laptop.
  Foreground HTTP requests, desktop activity, or active engine jobs pause pre-warming immediately;
  it resumes only after 60 s of quiet. The first phone launch after a scan hits the warm `~300–500 µs`
  derivative cache above rather than paying cold decode latency.
* **In-flight deduplication:** `DerivativeCache::get_or_encode` tracks in-flight
  `(photo.key, tier, format)` slots via `Arc<OnceLock<_>>` so concurrent callers (including a live
  request racing background pre-warm) share one decode/encode and receive byte-identical output or
  the same typed error.
* **Typed RAW refusals:** a RAW file with no readable embedded preview (and not a mislabelled
  decodable still) returns `Error::UnsupportedFormat`, and `GET /thumb` answers `415 Unsupported
  Media Type` with a JSON reason; pre-warm records failed keys as skipped for the session so broken
  files never loop or stall valid photos beside them.
* **Bounded RAW preview reads:** `crates/thumbs/src/lib.rs` opens RAW files once, reads
  `craft_raw::PREVIEW_PREFIX` (4 KiB), and calls `craft_raw::bounded_preview` (growing the prefix
  progressively up to 16 MiB when a declared extent runs past the initial prefix) before
  `craft_raw::embedded_preview_from_range`. **Status at the pinned `craft-libs` revision
  (`23acc70`):** `bounded_preview` locates the preview for **Fujifilm RAF only**; TIFF-based raws
  (`.dng`, `.nef`, `.arw`, `.cr2`, `.orf`, `.rw2`) and Canon `.cr3` return `None` and fall back to
  reading the remainder of the open file cleanly.

### Confirmed current server behaviour for RAW thumbnails and previews

Verified by reading `apps/sortlens-server/src/api.rs` and `crates/thumbs/src/lib.rs`:

* At S0 baseline, `GET /thumb/<photo-id>/<edge>` (`apps/sortlens-server/src/api.rs`, `Server::thumb`,
  lines 292–340) bounded `edge` to `16..=1024` (`THUMB_MIN_EDGE..=THUMB_MAX_EDGE`), resolved
  `photo.root + photo.rel`, called `sortlens_thumbs::decode_file(&path, edge)`, and encoded the
  resulting RGBA buffer as lossless PNG (`craft_image_codecs::Format::Png`). S1 raises the ceiling
  to `2048`, maps `edge` to fixed tiers (`320 / 384 / 1024 / 2048`), caches encoded lossy WebP /
  JPEG derivatives on disk, and answers `304 Not Modified` on matching `ETag`. Neither S0, S1, nor
  S2 ever serves RAW sensor bytes on `/thumb` (originals are served by `Server::original`, which
  reads the whole file via `fs::read`).
* On a cache miss for a RAW extension (`sortlens_core::is_raw_path` in `crates/core/src/media.rs:136`),
  `sortlens_thumbs::decode_file` (`crates/thumbs/src/lib.rs`) now tries `craft_raw::bounded_preview`
  from a `craft_raw::PREVIEW_PREFIX` (4 KiB) read first (avoiding the sensor tail for Fujifilm RAF
  files). For TIFF-based raws and CR3 — where `bounded_preview` returns `None` at the pinned
  `craft-libs` revision — it reads the remainder of the open file and calls `decode_raw_preview`,
  which calls `craft_raw::embedded_preview(&bytes)` to extract the largest embedded JPEG (or DNG 1.7
  JPEG XL) preview without demosaicing sensor data, and decodes + box-filter resizes it to `max_edge`
  via `decode_image` / `decode_jpeg`. If no embedded preview is found, `decode_file` tries
  `decode_still(&bytes, max_edge)` for mislabelled stills and otherwise returns
  `Error::UnsupportedFormat`, which `Server::thumb` answers as `415 Unsupported Media Type`.
* **No real RAW fixture ships in this repository.** The 40 MiB padded JPEG above models only the
  whole-file `fs::read` cost; real `.dng`/`.raf`/`.cr3` preview timings require a manual run
  against real camera files.

### Remote wire budgets (targets, not CI assertions)

These are the SL-J12 targets (`docs/SL-J12_MEDIA_PERF.md` §6). Like the local numbers above, they
are measured for people to read, not asserted in `cargo xtask ci`:

| measure | target | cap |
|---|---:|---:|
| Grid answer, 320 px WebP | ≤ 25 KB | 40 KB |
| Preview answer, 1024 px WebP | ≤ 180 KB | 300 KB |
| Full tier, 2048 px WebP | ≤ 700 KB | 1.2 MB |
| First visible cell, warm cache, LAN | ≤ 150 ms | 400 ms |
| 12-cell screen, warm cache, LAN | ≤ 800 ms | 1.5 s |
| 12-cell screen, cold, RAW library, LAN | ≤ 3 s | 6 s |
| Viewer sharp (preview), warm | ≤ 400 ms | 1 s |
| Server CPU, one grid derivative from a 50 MB raw | ≤ 150 ms | 400 ms |
| Bytes moved for a 12-cell screen | ≤ 300 KB | 500 KB |

## What these numbers are not

| budget that matters | why it is not here |
|---|---|
| 100 000-photo scroll at 60 Hz | Not measured. Generating and indexing a hundred thousand fixtures takes half an hour on this machine, and the grid is virtualised — it paints the visible cells, not the library — so a frame cost measured at ten thousand is mostly a statement about the viewport, not the library. What would unblock it: a real library to test against, which this project deliberately does not ship. |
| GPU frame time | Not measured, and not measurable here. Frames are `Context::run_ui` without a GPU and without texture uploads, so they are layout and shape building only. There is no vsync in this harness and no 60 Hz budget to check against. What would unblock it: running the app on a machine with a display and reading a real frame timer. |
| Memory, RSS per thousand photos | Not measured. The harness reports resident textures, not process memory, because a headless context does not allocate what a window does. What would unblock it: a long single-process run of the real app, which is not something this loop can drive. |
| Mobile, or any device that is not this laptop | Not measured. The phone targets are checked in `cargo xtask mobile`, but a build compiling is not a build running at speed. |
| HEIC, RAW, video thumbnails | No decoder ships for the first two (`docs/ATTRIBUTION.md` lists what is linked), so there is nothing to time. |
| Cold start of the window, first paint on screen | Not measured: the harness has no window. The first headless frame costs 4.3 ms and installs fonts, which is a floor, not the answer. |

## How to reproduce, and how to read a difference

```sh
. scripts/env.sh
cargo xtask perf --photos 2000 --thumbs 200 --frames 120
```

The table is printed for a person to read, not asserted: `perf` is deliberately not part of
`cargo xtask ci`, because a timing that fails on a loaded CI box teaches people to ignore failures, and a
timing that passes there says nothing about a library on a laptop. If a number moves by more than a few
percent, run it twice before believing it — fixture generation itself is not measured, and the first run
after a build pays for cold caches.
