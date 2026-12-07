# Roadmap and tracker

Working document. Checkboxes are the unit of progress; every box names its command or crate so
it can be verified without reading the whole plan. Feature ids refer to `docs/FEATURES.md`.

Tracks: **A** catalog/engine · **B** UI · **C** preview/media · **D** analysis/AI ·
**E** platform/automation. A milestone is done only when its acceptance demo passes on macOS,
Windows and Linux.

```
Week   1    2    3    4    5    6    7    8    9   10   11   12   13   14   15   16
M0    ████
M1        █████████
M2              █████████
M3                    ███████
M4                         █████████
M5                              ████████
M6                                   █████████
M7                                        ██████
M8                                            █████████
M9                                                 █████████
M10                                                      ████████
```

Two-worker calendar. Single worker: stretch each row to its `weeks` estimate from
`docs/PLAN.md` §5.

---

## M0 — Skeleton · 1.0 w · tracks A,B,E

**Goal:** an ArtCraft window that persists settings and has no features yet.
**State:** done — every row is checked, fonts and `cargo deny` included. The toolchain, the workspace,
`xtask`, the shell and the settings store are what M1–M10 build on.

- [x] `rust-toolchain.toml` (1.98.0, phone targets), `.cargo/config.toml` alias; egui + winit forks patched in `Cargo.toml`
- [x] Workspace: 19 library crates + 4 app crates; `[lints] workspace = true`; crate-root denies (A)
- [x] `xtask`: `ci`, `fmt`, `clippy`, `test`, `layers`, `roots`, `assets`, `mobile` (E)
- [x] `cargo deny` allow-list in `deny.toml` (licences, advisories, bans, sources), `cargo xtask deny`, its own CI job; `Cargo.lock` committed (E)
- [x] App shell: top bar, bottom bar, left/right panels, canvas (B)
- [x] `craft-window` title-bar policy; macOS traffic-light inset (B)
- [x] Fonts: `crates/ui/build.rs` embeds craft-fonts when `CRAFT_FONTS_DIR` is set (optional by design),
  `fonts::install` appends them as fallbacks after egui's own faces, `fonts::coverage` checks `Latn`/`Zsym`,
  and `cargo xtask fonts` reports the set (B) — egui's own faces remain the zero-config default. **The
  `CRAFT_FONTS_SCRIPTS` trim shipped 2026-11-24:** a filtered build (the phone's) embeds only the faces the
  shipped languages need, selected by `crates/ui/src/font_manifest.rs`, the module the report shares — see
  Phase 4 item 3b.
- [x] Four theme presets + contrast tests (B) — widget states set on `Visuals` through the `WidgetPalette` mapping in `Tokens::palette`
- [x] `craft-settings` v1 type, damaged-file notice, unknown-key preservation (A)
- [x] Command registry skeleton; `Engine::run` returns typed errors (A)
- [x] Commands: `app.about`, `app.settings`, `app.quit`, `app.supportReport`; 17 planned commands carry their milestone (A,B)
- [x] `app.shortcuts` — the keymap table, the searchable overlay, and every command shortcut wired (A,B)
- [x] Empty-library state (B)
- [x] CI: 3 OSes + phone-target check + snapshot job (E) — `cargo xtask snapshot` diffs 30 recorded CLI outputs in its own job

**Demo:** launch → switch theme → open settings → quit → relaunch with the theme preserved;
`cargo xtask ci` green.

---

## M1 — Index · 2.5 w · tracks A,C

**Goal:** a 5,000-photo folder becomes a browsable grid with correct counts.
**State:** the catalog, the scan, the grid, the command registry and the CLI are in; metadata and
thumbnails arrived in M2 because the grid renders before it has pixels to draw. What is left is the
volume probe and `PathKey`.

- [x] `sortlens-core`: ids, time, byte units, versioned errors (A)
- [x] `ContentKey` (size + first/last 64 KiB) and a **volume probe**: `sortlens_core::volume` parses a mount
  table (Linux `/proc/mounts`, with `\040`-style escapes resolved and the longest mount point winning), falls
  back to the `/Volumes/<name>` convention on macOS and the drive letter on Windows, and answers "is the
  drive there" with one check per root instead of one `stat` per photo. `Engine::root_volumes()` reports each
  root with its mount point and `mounted: Option<bool>`, and the sidebar marks an absent volume "12 · away"
  while treating "cannot tell" as present — a missing answer must never read as a missing drive. The table
  parser and every convention are unit-tested on any platform; the syscall half is honest about what it
  assumes (A) — SL-A11 part 1
- [x] `PathKey` — a path identity for settings that belong to a folder (SL-A11 part 1)
  - Three things make "the same folder" not the same string: Unicode normalisation (macOS stores NFD, a person
    types NFC), trailing separators, and case. `sortlens_core::pathkey::PathKey` normalises the first two
    unconditionally and resolves the third **by asking the disk**: for every component, a case-insensitive
    lookup is made in its parent, and the on-disk spelling is adopted only when exactly one entry matches. Two
    matches means the volume can hold both spellings, so nothing is folded — `Ångström.jpg` and `ångström.jpg`
    on a case-sensitive disk stay two keys, which is the bug the row was blocking on.
  - The dependency decision the row named was already made for us: `unicode-normalization` was in the tree
    (through the text stack) and is now a declared, attributed direct dependency. No per-volume probe is needed,
    because the disk answers the question directly and the answer is cached by the filesystem.
  - Tested on whatever volume the test directory is on, holding the key to that volume's actual answer rather
    than to a guess about the platform: NFD/NFC and trailing separators collapse, a case-insensitive volume
    resolves to the disk's spelling at every component, and a case-sensitive one keeps both spellings. What this
    does **not** do is replace photo identity: photos are still keyed by root + relative path + `ContentKey`.
- [x] Walker with skip rules, bounded queue, delta detection (A) — SL-A01/A17
- [x] `sortlens-catalog`: op log, snapshots, replay, undo, paging, counters (A) — SL-A12/A13
- [x] Engine scan worker, `library.addFolder`/`rescan`/`page`/`stats` (A)
- [x] Virtualised grid with selection, counts and keyboard rating/flags (B)
- [x] CLI: add, list, rate, flag, undo (E)
- [x] `craft-metadata` → `PhotoMeta` through `sortlens-meta` (C) — SL-B21 data
- [x] Format routing by **header as well as name**: `sortlens_core::media::sniff` reads the first 16 bytes
  (JPEG, PNG, TIFF, HEIF/AVIF, WebP, ISO base-media brands including CR3's `crx ` and the video brands) and
  `resolve_kind` corrects a file whose header contradicts its extension — a JPEG preview named `.cr2`, an
  MP4 named `.jpg`, a still named `.mov` — while leaving genuine ambiguity alone (every raw is also a TIFF,
  so a `.tif` stays an image). The scan counts what it corrected (`Skipped::mislabelled` →
  `ScanFinished::mislabelled`), and the notice says "3 routed by content, not name", because a correction
  nobody is told about is a silent rewrite of what their tree means. Unknown ISO brands stay unknown rather
  than guessed as video, so podcasts and sidecars do not land in the grid (C) — SL-B11
- [x] `library.addFolder`, `library.rescan`, `library.removeRoot` (A) — SL-A01/A19
- [x] Both grid layouts, virtualised (B) — SL-B01/B02
  - **Square**: a uniform lattice, cropped to fit, windowed by a fixed row height so 200 000 rows cost the
    twenty on screen.
  - **Justified**: rows of equal height at each photo's own aspect, packing until the next photo would push
    the row below the target height (whichever of the two candidate heights is closer to it), a short last
    row left-aligned at the target instead of stretched, a photo wider than the window in a row of its own,
    and 3:2 for photos whose dimensions never loaded. Windowed by *row* from a cached plan keyed on width,
    filter, sort, count and target — the pack is the expensive part and it only reruns when one of those
    changes. The cells share one gesture handler with the square grid, so ⌘-click and the context menu
    cannot mean different things in the two layouts. `G` and the chip toggle it; the choice persists, and
    density becomes the target row height so the setting keeps its meaning. Tested as pure packing (width
    filled, contiguity, short last row, panorama, empty library), a cached plan that reruns only on a real
    change, and a headless paint of both layouts over five photos.
- [x] Cell size is derived from the window width **and** from a density setting: `Density::Compact /
  Comfortable / Roomy` names a minimum cell (104/132/184), `grid_layout` divides the window so the last cell
  in a row reaches the right edge, and a very narrow window keeps one legible 64 pt column instead of shrinking
  into unreadable cells. The chip sits beside the theme because both are "how the library looks"; the choice
  persists through `appearance.density`, whose field had existed since M0 while nothing read it — the setting
  was a string nothing used, which is the same lie as a disabled button that looks enabled. Tested as pure
  layout (more columns when dense, exact fit at each step, floor on a narrow window), as a settings round
  trip including an unknown id falling back to the default, and as a headless paint at all three densities (B)
  — SL-B04
- [x] Multi-select, part 1 — **click** replaces, **⌘-click** adds or removes, **⇧-click** takes the run from
  the anchor *in the order the grid shows* (not id order, which is not what anyone is looking at), **⌘A**
  selects everything in view and **Esc** drops it. `Selection` keeps the primary (what the inspector shows)
  apart from the ticks (what a batch acts on), so removing the primary moves the inspector to a photo that is
  still selected instead of one that is not; a ⇧-click with no anchor in view is a plain click. Rating, flag
  and label keys write every ticked photo and the notice says how many ("Rated 4★ on 12 photos"). The
  selection is pruned each frame against the library, so a delete cannot leave the inspector on a ghost. All
  of it tested as logic plus one headless paint with a three-photo selection (B) — SL-B15 part 1
- [x] Multi-select, part 2 — **marquee**: dragging from the grid's background paints a band and selects the
  cells it touches (a graze counts), and releasing ends the gesture without clearing what it made. The drag
  only starts on the background — a press inside a cell belongs to that cell, and stealing it would make the
  grid unclickable — which is decided against the rects painted last frame, because the pointer may cross
  cells this frame it had not reached when the drag began. Plain drag replaces, with no ⌘-drag variant: two
  ways to combine one gesture is one too many when ⇧-range already means "these and the ones before them".
  The hit test is a pure function (`cells_in`, edge-touching included, sorted so a log reads the same twice),
  and the gesture is driven through real pointer events in a headless test that presses, moves, and releases (B)
  — SL-B15 part 2
- [x] Sources, part 1 — **Picks**, **Rated** and **Rejects** rows in the sidebar, each showing its own count
  rather than the library total, and each replacing the whole question rather than nudging it (picking Picks
  with three stars and a keyword active used to leave them on, so the row meant "picks among the ones you
  starred and tagged"); the folder scope survives, because that is where you are, not what you asked. The
  highlighted row is *derived* from the filter, so a filter chip that asks the same question highlights the
  same row — a stored flag would let the two disagree. Both behaviours tested (B) — SL-A14 part 1
- [x] Sources, part 2 — **Recently Added**: an `added` instant on `Photo`, recorded by the scan when a
  file first enters the catalog and never approximated from the file's `mtime`; the snapshot schema moved
  to 2, and a schema-1 photo migrates with no instant rather than an invented one, so it honestly stays
  out of the source instead of standing in with a modified time it did not choose. The source is the last
  30 days in the sidebar with its own count, asked newest-record-first via `Sort::RecentlyAdded`, and the
  question is callable from the engine (`library.page` with `filter.added_after`) and documented in the
  MCP examples (A,B) — SL-A14 part 2
- [x] Folder tree with recursive counts + drill-down (`library.subfolders`, breadcrumbs) (B) — SL-A03/A04
- [x] Placeholder cell while decoding (kind glyph on the tile) and a **badge** for the two ways a cell can
  have no pixels: `?` for a file that is not on disk, `!` for a file that could not be decoded, each with a
  hover that says which, and a missing file outranking the decode failure it caused. `cell_badge` is a pure
  function tested against all four cases, and the cell paints for a missing photo without requesting a
  decode (B) — SL-M10
- [x] Synthetic library generator (`sortlens-testkit`: deterministic JPEGs from a real encoder, sidecars by convention, self-cleaning folders) + delta-scan truth table

**Demo:** add 5k folder → grid fills → counts correct → relaunch instant → rescan adds only new
files → rename a subfolder → no duplicate rows.

---

## M2 — Preview scales · 2.5 w · track C

**Goal:** 50k photos, 60 fps, bounded memory, visible activity.
**State:** JPEG, PNG/TIFF/WebP/GIF/BMP, RAW-preview and **HEIC** thumbnails are in, behind the
content-addressed cache, the priority-ordered and bounded decode service and the activity stack; metadata is
read during the scan, including HEIF sizes and video length/rate/codec from their containers, and an
already-decoded tier is painted while a sharper one decodes. Video **posters** remain, and are named below with
what they need.

- [x] Contact sheet tiers: 128/384/1024 constants, content-addressed disk cache, bounded texture map (C) — SL-M02/M06
- [x] Cooperative cancellation + live file/folder counters during a scan (C)
- [x] Priority ordering and backpressure on the decode queue (C)
  - **Priority is a value in the request**: `Urgency::{OnScreen, Nearby, Background}`, served most urgent
    first and oldest first within a class. Workers pull from one shared queue under a condvar instead of a
    channel, which is what makes the order at pop time possible: a channel hands out what it was given in the
    order it was given.
  - **Backpressure is a bound**: 4 096 waiters; a request arriving at a full queue evicts the least urgent
    waiter only if it is more urgent itself, and is otherwise refused and counted. The evicted key is
    released from the in-flight set, so a later attempt for the same thumbnail is not mistaken for a
    duplicate.
  - The grid asks at `OnScreen`, the detail view prefetches the next photo at `Nearby`, library-wide passes
    belong at `Background`. Tested as the queue alone (ordering inside a class and across classes, eviction,
    refusal and its counter) and through the service at the bound (a refused request can be asked for again;
    an 80-cell grid against 8 slots must refuse) — proved to bite by raising that bound to 4 096, which made
    the assertion fail with 63 waiters.
- [x] JPEG decode path (C)
- [x] PNG/TIFF/WebP/GIF/BMP decode paths via craft-image-codecs, alpha preserved (C)
- [x] HEIC decode path (C)
  - **`craft-heif`** (pure Rust via `heic-rs`, panic-guarded, colour-matched to libheif rather than assuming
    BT.709) decodes the primary image and prefers the thumbnail an iPhone already stores when it is big enough
    for what was asked for. 16-bit samples are divided by 257 rather than shifted, so a 10-bit HDR photo keeps
    the top of its range instead of clipping at 255.
  - **Routed by header, not by name** (`sniff` says `Heif`), so an iPhone photo renamed `.jpg` still decodes
    and a `.heic` that is really a JPEG is not sent to a decoder that cannot read it.
  - **Sizes come from the container** during the scan (`ispe`, `irot`, `clap`), because that is the source the
    decoder will use: a portrait iPhone photo is 64 × 96 in the grid and 1.4 MP in the insights, not 0 × 0.
  - Tested with synthetic HEIF files written by the decoder's own writer — a grey ramp that must stay a ramp
    after the container parse, the HEVC stage, the colour conversion and the resize, a rotated file whose
    displayed size must swap axes, the same bytes under a `.jpg` name, and a truncated file refused with a
    reason. No binary fixture is committed, and the routing was proved to bite by disabling it (the `.jpg`
    case then fails with "not a JPEG stream").
  - **Not measured**: HEIC decode rate appears nowhere in `docs/PERF.md`; the fixtures there are JPEG.
- [x] RAW embedded previews (`craft-raw`) (C) — SL-B18
- [x] Video duration, frame rate, size and codec — **part 1** (C) — SL-B11 part 1
  - Read from the container (`craft-media`'s isobmff demuxer, `moov` only, no pixel decoded) during the scan:
    length from the video track's own timescale, frame rate as **sample count over duration** (so a 29.97 fps
    clip reads 29.97 and a variable-rate clip reads its average), size from the track or the sample entry, and
    the codec from `CodecId::name`. MP4, MOV and M4V; a file that is not a container, or whose video track
    declares no usable length, answers nothing rather than a zero-length clip.
  - Surfaced where it is used: a **duration pill** on video cells, "1:12" in the spoken description after the
    facts that decide a cull, and a length row in the compare facts. `format_duration` is one pure function, so
    the cell, the inspector and the screen reader cannot disagree about how long a clip is.
  - Tested with a video **muxed by the suite's own writer** in the test — 24 samples of 25 ticks at 600 Hz is
    one second at 24 fps — plus the same file truncated (refused), a JPEG (not a video) and the clock-format
    table. No video blob is committed.
- [x] Video poster frame — **part 2**, shipped 2026-11-22 (C) — SL-B11 part 2
  - `sortlens-thumbs::poster` reads the first sync sample of the first video track straight from disk
    (`craft_media::FileReader`, never a whole-file read) and decodes it with `craft-video`'s H.264
    (`avcC`) or HEVC (`hvcC`) decoder, feeding at most eight access units before a flush, because the
    decoder's reorder buffer releases the first picture only when a later one arrives.
  - The conversion honours the frame's **colour tags**: matrix (BT.709/601/2020, SD fallback for an
    unlabelled stream), limited/full range, transfer (through `craft-color`, PQ and HLG included), and
    primaries gamut-mapped into sRGB (BT.2020, P3D65; same D65 white, so one 3×3 each). The `tkhd`
    quarter-turn is applied, so a portrait phone clip shows portrait, matching the catalog's size.
  - Routed **by header** in `decode_file` before anything is read whole — a clip renamed `.jpg` still
    gets its poster and a still named `.mp4` is still a still — so grid cells, the detail view and the
    cull stage all show posters through the ordinary thumbnail service and cache. Until it lands a video
    cell showed its type, its length and its filename.
  - Tested with clips **encoded and muxed by the suite's own crates** — an H.264 clip whose first frame
    carries a grey ramp and whose later frames are flat grey (so a wrong-frame poster reads flat), an
    HEVC clip, the rename cases, a truncated container and a non-container — plus rotation unit tests.
    No video blob is committed.
  - Matroska (MKV/WebM) and AVI are not probed either: `craft-media`'s `matroska` and `avi` features are off, and
    reporting their clips with no length would be worse than reporting nothing.
- [x] Placeholder cell while decoding, no spinner (B)
- [x] Blur-up tier transitions (B)
  - **A blur-up here is a tier that is already decoded, not a second decode.** The JPEG decoder reconstructs at
    full resolution and then `resize` reduces, so a 32-pixel "blur tier" would cost exactly what the 128 tier
    costs — paying twice for the same work to show a softer picture. Instead the detail view, the compare panes
    and the cull stage ask for `sharp_or_blur`: the tier they want, or the best one already resident painted
    scaled, while the sharp decode runs in the background and replaces it in place.
  - The choice is a pure function (`blur_tier`): exact size, else the largest below, else the smallest above
    (painting a bigger picture into a smaller hole is sharp, merely wasteful), never another photo's tier, and
    `None` when nothing is resident — an empty rectangle is not a blur, so an undecoded cell keeps its honest
    placeholder instead of a smear.
  - Tested as the tier table over every case, and end to end: a real JPEG decoded by the real service at 128,
    then `sharp_or_blur(1600)` returning the 128 texture and its tier rather than waiting. Plus a headless paint
    of the detail view before its decode lands.
- [x] Activity stack: job list, statuses, elapsed, per-item errors, cancel (B) — SL-A18
- [x] Bell popover and unread badges (B)
  - Every `notice()` is recorded in a bounded history (`NOTICE_HISTORY` = 50, newest first) as well as toasted,
    so an operation that finished while you were looking elsewhere is still there four seconds later.
  - The bell appears only when it has something to say, shows a count of **unread** notices, and turns red when
    any unread one is a `NoticeKind::Problem`. Opening the popover marks everything read — reading is not
    clearing, so "Clear" is a separate action — and each row carries its age in the form someone would say it
    ("just now", "4m", "2h", "3d").
  - The 32 places that toasted a bare engine error now raise a problem, so the badge tells the truth about a
    failed move or export instead of counting it as news; the toast is coloured by the same kind, so the toast
    and the bell cannot disagree.
  - Tested: the count and the red state, trimming past the bound without corrupting the count, the age table,
    and a headless paint of the bell and the popover. **Not verified by hand**: how the popover sits against the
    top bar on a real window.
- [x] Offline/missing badge in the grid: `?` with "File missing — unmounted drive, or moved outside the
  library", and the spoken name already said "file missing" before the badge existed (B) — SL-A12 part 1
- [x] Offline/missing, part 2 — a cached thumbnail of a file that has gone is painted **faded** (B) — SL-A12
  - The cache does not know the drive left: it still holds the pixels decoded before it did, and drawing them at
    full strength makes an offline library look current. A missing file's cached thumbnail is painted at
    `CACHED_ALPHA` (110/255), so it is visibly present and visibly not live; the `?` badge says why, and its
    hover now says where the picture came from ("showing the cached thumbnail from before it went away") —
    a faded photograph and a grey rectangle are different states and the hover distinguishes them.
  - The same tint is applied in the detail view, the compare panes and the cull stage, because a cached
    full-size preview of a missing file is still a cached preview. Nothing is done when nothing is cached: the
    placeholder stays, because there is no stale picture to mark.
  - Tested as a pure tint table, and end to end: decode a thumbnail, delete the file, rescan, paint — the image
    mesh's vertex alpha drops from 255 to 110, while the default view (which hides missing files) paints nothing
    at all. **Not verified by hand**: whether 110 is the right fade on a real screen.
- [x] **A thumbnail request made after the workers went idle is served** — the defect this row uncovered
  - The priority queue replaced a channel with a `Condvar`, and nothing ever notified it. Workers parked after
    the queue emptied and every later request sat in the queue for the life of the process; tests missed it
    because a worker that had not yet reached its first `wait` found the entry by itself, so a request made
    immediately after startup worked. `request_with` now notifies on an accepted push.
  - `a_request_after_the_workers_have_parked_is_still_decoded` sleeps 250 ms first — the only way to be certain
    both workers are inside `wait` — and was proved to bite by removing the notify (it fails, waiting out its
    ten-second deadline).
- [x] **A refusal that names the wrong fact** — `Refusal::Modified`, found by a flaky test
  - The move/cull safety audit compares both size and modification time, but both came back as
    `Refusal::Changed`, whose message prints the byte counts. An edited file of the same length was therefore
    refused with "changed since it was indexed (1 → 1 bytes)" — a message that reads as a bug in the app, and a
    refusal nobody believes is worse than no refusal.
  - It surfaced as an intermittent engine test failure: `applying_move_moves_the_file_and_a_changed_file_refuses_the_batch`
    restored the bytes but not the timestamp, so whether the batch was refused depended on whether the rewrite
    landed in a new clock second. The test now restores both, and `a_file_whose_timestamp_moved_is_refused_and_says_so`
    pins the new variant and asserts the message never dresses a timestamp change up as a size change.
- [x] `craft-jsonrpc` + `craft-mcp` carry the MCP server (E) — SL-K04, part 1
  - Envelopes are `craft-jsonrpc`: it validates the `jsonrpc` version and the id, separates requests from
    notifications, answers batches as batches, and refuses a message over a byte bound **before** parsing it. The
    line reader is its `read_line`, so an eight-megabyte line is refused without being allocated, the frame is
    discarded and the session keeps going instead of dying on one bad message.
  - The session is `craft-mcp`: version negotiation (newest first, `2025-03-26` then `2024-11-05`, echoing a
    client's own version when it asks for one this server knows), the `initialize`/`initialized` handshake,
    the tools envelope and the text result. Tool **routing** stays here, straight from the command registry.
  - Two behaviours changed because the suite's answer is the protocol's answer: input that is not JSON is now
    `-32700 Parse error` rather than `-32600`, and `tools/call` with non-object arguments is `-32602` rather
    than an empty call. Both are tested, as are batch handling, the oversized frame, negotiation and the
    handshake.
- [ ] `craft-ipc` is still unused, but the reason it gave is now false and is corrected here: the app
  **does** spawn a second process. The host starts `sortlens-server` beside itself (supervised by
  `crates/remote/src/supervise.rs`), passes it the library and a capability token, and speaks to it over a
  loopback HTTP binding. The crate would add a second local transport with its own authentication and its own
  answer for "the app is not running" beside the one the phone protocol already needs. **Unblocker**: a consumer
  that must reach a *running* window through a local socket rather than the server (a menu-bar helper, a browser
  extension, two windows on one library) — and it would follow the server's capability-token model rather than
  open an unauthenticated pipe.
- [x] `sortlens-cli add|rescan|list|stats|rate|flag|undo|report` (E) — SL-K03
- [x] `--json` for every verb that answers one object (E) — **done 2026-11-26**, see the seventy-fourth
  entry. `page` printed JSON and the MCP server returned it, but a script could not ask for the same answer from
  `insights`, `report`, `jobs`, `mark`/`marks`, `refresh`, `compact`, `backup`, `restore`, `move`,
  `unmove` or the two consent switches; those eleven answer `--json` now, and `model-consent`/`update-consent`
  report `changed` like every other write.
  - The row was half stale and half a bug: 40 schemas already existed, and the verbs above were the remainder —
    except that `list --json --tag KW` and `list --json --source SRC` were *accepted and dropped*, because the
    JSON path put the keyword in a key the engine does not read. A script asking the filtered question got the
    whole library; the plain form filtered, the JSON form did not. Both forms now build the same `Filter`, an
    unknown source is refused with the list of real ones, and golden steps `46`–`49` fail if it regresses.
  - `label`, `mark`, `marks` and `jobs` had no plain form at all — reachable only through `--json` — and now
    print prose like every other verb. The usage text was rewritten: its `--json` paragraph sat *between*
    `backup` and `restore`, and it named neither those four verbs nor `page`/`insights`/`model-*`/`update*`.
  - The passes that deliberately keep no schema — `add`, `rescan`, `batchsuggest`, `sharpen`, `export`,
    `model-install`, `model-remove`, `update-check` — and `diagnostics`, whose answer is a redacted text
    bundle, are named in the contract test and required to refuse; "no schema" is a decision with a test, not
    an omission.
- [x] Benchmarks, part 1 — **measured**: `cargo xtask perf` (a release-mode binary, deliberately outside
  `ci`) reports scan, index, cold/warm thumbnail, the two-worker thumbnail service, the suggestion pass,
  library open and headless grid frames; `docs/PERF.md` records two thousand and ten thousand photo runs
  with the hardware and command. The measurement found a real defect — snapshots never reset the
  replay counter, so past 256 commits *every* edit rewrote the whole library, and a sync snapshotted every
  256 files — fixed by batching the sync's snapshot and resetting the counter: ten thousand photos went
  from 78 s to 11 s, per-photo cost now flat (E) — SL-L09
- [ ] Benchmarks, part 2 — 100k scroll p99, RSS and GPU frame time: none of the three can be measured
  here. The grid is virtualised, so a frame cost at ten thousand says more about the viewport than the
  library; a headless context has no GPU, no vsync and no window, so its frame time is layout and shape
  building only; and RSS needs a long single-process run of the real app. `docs/PERF.md` names what would
  unblock each rather than estimating

**Demo:** 50k library scrolls at 60 fps; unplug the drive → offline badges, no freeze; CLI
scans headlessly and prints a JSON report.

---

## M3 — Annotate · 2.0 w · tracks A,B

**Goal:** the library remembers what the photographer decided, on disk and in XMP.

- [x] `photo.rate/flag/label/tag` + batch variants (A) — SL-D01..D05
- [x] Tag rename/merge, and `photo.tagFromPrev` (re-apply the last keyword) (A) — SL-D05
  - The memory is the last keyword this session **added**, one of them, and it is deliberately not persisted: a
    keyword applied last week is not "the last keyword", and pasting somebody else's older tags onto a photo is
    a wrong write rather than a convenience. Removing a keyword does not become "the last" one either.
  - It goes through `set_tag`, so a renamed keyword still resolves, a photo that already carries it is not
    written twice, and the write is one undoable op. Bound to `T`, in the registry as `photo.tagFromPrev` with
    its MCP argument schema, and the UI notice names the keyword rather than the count.
- [x] Registry create/rename/merge/alias with a searchable picker, and deleting a keyword everywhere (A) — SL-D06
  - `tag.delete` in the registry and the MCP examples; `Engine::delete_tag` runs the catalog change, syncs
    the sidecars of every photo that carried the keyword, and records a `#tag deleted everywhere` job.
  - `Catalog::delete_tag` is one undoable `Group`: a `Tagged` op (every photo, tags minus the keyword) and
    an `Aliased` op that forgets the whole rename trail, so re-typing the old name cannot resurrect the
    keyword. Naming an alias deletes the keyword it stands for, as the rest of the app resolves names.
  - Deleting a keyword nobody carries and no alias points at is refused, not silently "deleted".
  - Sidebar keyword rows offer "Delete everywhere"; the notice names the keyword and the count, and a
    keyword filter pointing at the deleted keyword does not linger. Headless test drives the real handler
    over a scanned library and undoes it; catalog and engine tests cover refusal and the alias chain.
- [x] `sortlens-sidecar`: XMP read/merge/write, unknown fields preserved, atomic (A) — SL-D08/D09
- [x] Sidecar review imported when a photo is first indexed (A) — SL-D09
- [x] External-change detection for already-known photos + retry for unreadable metadata (A) — SL-D11
- [x] Stale-revision rejection (`Error::StaleRevision`) (A) — SL-D11 — shipped 2026-11-23: every photo
  carries a `rev` that rises once per real annotation change (and not on a no-op), and travels in the
  log and snapshot; `Catalog::commit_expect` refuses a write made against an older revision, and every
  engine command response now carries `rev` with any command able to pass `expect` — a stale caller is
  refused before anything is touched. ARCHITECTURE.md's `rev` envelope paragraph was the spec; the code
  now keeps it
- [x] Rating/flag/label controls in the detail header, the inspector panel and the grid context menu (B) — SL-D01..D03
- [x] Filter bar: rating, flags, labels, keyword, collection, kind, edited, missing, clear (B) — SL-B07..B13
- [x] Keyword ANY/ALL, multi-keyword filtering, active-filter badge (B)
- [x] Sort keys: added/name/newest/oldest/largest/rating, persisted (B) — SL-B06
- [x] Detail view: large canvas, counter, fit/1:1, arrow navigation, facts line (B) — SL-B18..B20
- [x] Detail lookahead strip + 64-bin luminance histogram (B) — SL-B21
- [x] Shortcut overlay + keymap wiring (B) — SL-B23: `crates/ui/src/keymap.rs` is the table, checked against the command registry in both directions
- [x] One persisted, reversible undo level + the change viewer; the history is now 20 steps of undo and redo (A) — SL-D10/H04
  - `Catalog` keeps up to `UNDO_DEPTH` (20) inverses, oldest first; a 21st step is dropped from the bottom, not
    silently unbounded. `redo` walks the same steps forward, and a new change abandons the redo branch — stepping
    forward again would replay a past that no longer matches what was just written.
  - The history travels through a restart: the snapshot now carries `undo_history` (oldest first, still writing the
    old single-level `undo` field for an older reader), and the log replay after it appends the rest, so a reopen
    keeps twenty steps. Redo as a stack is per-session; after a restart the same steps are reachable by undoing the
    undo entries, which the log holds in order — the pre-existing "an undo is never a one-way door" behaviour.
  - `edit.redo` is in the command registry and the MCP examples; `Ctrl+Shift+Z` is in the keymap and the shell.
    egui's shortcut matching ignores extra Shift and Alt, so the shell consumes Ctrl+Shift+Z before Ctrl+Z — the
    headless test drives both through real key events and catches the undo branch firing for redo's press when the
    order is wrong. An older snapshot (single `undo` field) still opens with its one step.
- [x] `photo.reveal` / `photo.open`: argv built in `sortlens-core::reveal` (pure, per-desktop, tested), executed by the app and the CLI (A) — SL-B22
- [x] XMP round-trip and filter-algebra tests are in; stale-revision and badge-contrast tests are in too
  (closed by Phase 1 item 2): the stale-revision tests cover the catalog guard, the per-photo `rev`, its
  survival of a reopen, and the engine's `expect`/`rev` round trip; the badge-contrast test judges every
  preset's cell badges and flag dots at 3:1 (WCAG graphics) against `thumb_bg` — which is what found the
  real defect: Silver and Paper's faint grey sat at 2.25 and 2.67 to 1 against their own thumb wells, and
  both are darker now

**Demo:** rate/tag 100 photos → quit → reopen: identical state; `xmllint`-clean sidecars contain
the tags; filter "≥4★ + Pick + #wildlife" in one keystroke; undo 20 steps.

---

## M4 — Cull · 2.5 w · tracks A,B

**Goal:** the signature workflow, safe by construction.

- [x] `sortlens-cull` state machine + transition table tests (A) — SL-C09
- [x] Session persistence + resume + crash resume (A) — SL-C07
- [x] Cull view: canvas, up-next strip, action bar, live counts (B) — SL-C01/C06/C17
- [x] Cull summary sheet + applied-batch receipt (B) — SL-C17
- [x] Overlays inside image bounds + two-phase animation + reduced motion (B) — SL-C04
  - The decision overlay is painted with its label at the *image's* top-left corner, clipped to the image rect,
    not the canvas: a label that drifts outside the photograph reads as window chrome rather than a mark on the
    frame. The gesture tint and label were already inside the frame; the same rule now governs the overlay.
  - Two phases, as a pure `overlay_phase(elapsed_ms, motion)`: the label fades in over 90 ms (ease-out) with the
    photograph still in place, then the photograph slides out over 140 ms (ease-in) while the next one is
    already behind it. The overlay keeps the *judged* photo id, because the session has already advanced — the
    only way to slide out the photo that left is to remember it. It clears itself when the slide ends, and
    requests a repaint while it runs so it cannot freeze at whatever phase the next input caused.
  - `Motion::{Full, Reduced}` is a real persisted setting (`appearance.motion`, unknown value falls back to
    full), a chip in the top bar, and honoured by the phase function: reduced draws the label at once and cuts
    the slide to zero, while still holding the label for its 90 ms — the confirmation is information, not
    decoration. The OS preference is not read and is named absent in M10's table.
  - Tested: the phase table over every case including monotonicity and both settings, the settings round-trip
    plus an unknown value and a settings file from before the key existed, and a headless cull view where a
    decision paints an overlay over the stage and drops it. **Not verified by hand**: the timings on a real
    display — 90 ms and 140 ms are reasoned, not measured against an eye.
- [x] Keyboard decisions: P/X/Space/U/←/C (B) — SL-C02
- [x] Gestures: drag up/down to keep/reject, weighted by distance (B) — SL-C03
- [x] Zoom 1–8× with pan and wheel stepping (B) — SL-C05? (zoom) SL-C02
- [x] Lookahead prefetch of the neighbouring ±1/±2 frames in detail view (C) — SL-C05
- [x] Apply confirmation with counts and a receipt (A,B) — SL-C10
- [x] Staged deletes and Apply: audit, move/tag/trash, per-item results (A) — SL-C10
- [x] Trash executor: audit-before-act, verify, per-item results, grouped inverse op (A) — SL-H01/H03
- [x] Quit guard for running jobs and staged culling (B) — SL-H12
- [x] Decision announcements as live regions + named buttons (B) — SL-L02/L03
- [x] Tests: reject never deletes; skip preserves flags; apply idempotent; session survives a restart

**Demo:** cull 500 frames keyboard-only, kill the app mid-session, relaunch and resume at the
same photo; apply 148 rejects to trash; undo restores all 148.

---

## M5 — Organise · 2.0 w · tracks A,B

- [x] Subfolder-first drill-down: one level at a time, recursive counts, breadcrumbs (B) — SL-A03
- [x] Collections in the sidebar: range-select, batch colour, batch pin, batch delete (B) — SL-A05..A10 part 1
  - Ticking collections is its own `CollectionSelection` — anchor plus ticks, no primary — because a collection id
    and a photo id are different kinds of thing and a set that could be passed where photos were expected is a
    bug waiting for a refactor. Click replaces, ⌘-click toggles, ⇧-click takes the run **in sidebar order** (id
    order would select something nobody is looking at), and a ⇧-click with no anchor is a plain click rather
    than half the list. The set is pruned every frame against the engine, so a delete — or an undo — cannot
    leave a ghost ticked.
  - A ticked row gets a dot distinct from the filter's highlight: a ticked collection is what a batch will act
    on, a filtered one is what the grid is showing, and those are different questions. A bar appears when more
    than one is ticked, saying the count, how to change it, and offering ✕ — a tick you cannot see is a tick
    that surprises you.
  - A context menu acts on the whole ticked set when the row is part of it and on that row alone otherwise:
    right-clicking an unrelated row must not recolour four others. Rename and delete stay single-collection in
    the multi-case (renaming four rows to one name would merge them); deleting many is offered explicitly with
    the count.
  - The engine grew three batch methods (`set_collections_colour`, `set_collections_favourite`,
    `delete_collections`) that commit **one `Op::Group`**, so five recoloured collections undo in one ⌘Z rather
    than five. They count only what changed, like every other write, and `collection.colour`/`collection.favourite`
    /`collection.delete` in the command registry take `collections: [1,2]` as well as a single `id`.
  - Tested: the gesture state machine (replace/toggle/range/widen/narrow/backwards/no-anchor/prune/clear), the
    engine batch semantics (one undo restores all three; a second undo reaches the collection *creation*, which
    is how we know the group went in as one entry; photos untouched by a batch delete), and a headless sidebar
    paint with two ticked. **Not verified by hand**: how the dot and the tick read next to each other at real
    size.
- [x] Folders in the sidebar: favourites and colours (SL-A05..A10 part 2)
  - A folder's mark is not stored *in* the folder — folders are discovered by the scan and a folder that leaves
    the disk is gone with its photos — so it is a record keyed by `PathKey`. That is what makes it survive a
    rescan, a remap, and the same folder arriving by another Unicode spelling.
  - `Op::SetFolderMark` records the **whole** mark rather than the field that moved, so its inverse is the
    previous whole mark and one ⌘Z clears a pin *and* a colour together. An empty mark removes the entry, both
    when applied and when replayed, so a library full of unmarked folders costs nothing in the snapshot.
  - The sidebar draws a star and the collection colour dot beside the folder name, and its context menu offers
    pin/unpin and a colour menu. `folder.mark`/`folder.marks` are in the registry (with MCP argument schemas) and
    in the `--json` table, so a script can read and set the same marks.
  - Tested: the identity rules (above), the mark round-tripping through the log and undo as one step, an empty
    path refused, `library.folder_marks` empty for a fresh folder, and a headless sidebar paint with a marked
    folder.
- [x] Folders in the sidebar: remembered sort and search (SL-A05..A10 part 3)
  - The mark gained `sort` and `search`, so a folder carries how it was being browsed. **The decision the row
    asked for**: a sort belongs to the folder when a folder is the scope, and to the library otherwise — a
    folder with nothing remembered follows the library's sort rather than snapping back to Natural, because
    losing the sort you chose a moment ago is the more annoying failure. Search is remembered on the same rule
    as collections (committed when the box is left or Enter is pressed, never per keystroke) and comes back into
    the search box rather than filtering behind your back, so it is visible and one click from being cleared.
  - `folder_scope(mark, library_sort) -> (Sort, String)` is the rule as a pure function, and the row's click
    runs exactly it. `folder.mark` gained `sort` and `search` (omitted keeps, null clears), and `folder.marks`
    reports both.
  - Tested: the rule (marked/unmarked/sort-only), the mark round-tripping with all four fields, a mark written by
    an older build with only the first two fields still parsing, and the mark surviving one undo. **Not verified
    by hand**: whether restoring the search into the box on folder open feels helpful or intrusive.
- [x] Collections: create/rename/delete, add/remove, sidebar, filter (A,B) — SL-G01..G03
- [x] Collection favourites, colours, per-collection search and sort (B) — SL-G04
- [x] Batch move with sidecars travelling, receipts and undo (A) — SL-G07
- [x] Persistent undo across restarts: the inverse travels in the log record and in the snapshot (A) — SL-A13
- [x] Inline tagging + re-apply last tags in cull (B) — SL-C11/C12
  - The cull stage gained an inline keyword strip: chips for the keywords the photo on screen carries
    (click takes one off, one undoable op) and a field that adds one with Enter, so keywording happens
    while the same photo is on screen instead of a round trip through the sidebar. The field owns the
    keys while it is focused — `keyboard()` stands down for any focused widget, so P and T type letters,
    not decisions. `T` re-applies the keyword you last added to the photo on screen, the same one-key
    repeat the grid has, with the notice naming the keyword. Fixed on the way: the top-bar search
    evaluated `has_focus()` inside `ui.input`, which deadlocks the egui fork's lock whenever Enter was
    pressed anywhere — the inline field's Enter exposed it.
  - Tested: a headless `run_ui` session that keywords the photo on screen from the real field, decides
    it, presses T on the next, and removes the chip through a real click on its painted rect.
- [x] Library doctor: check, find-moved-by-content-key, remove-missing, all undoable (A,B) — SL-H07/H08/A13
- [x] First-run wizard: welcome → add a folder → indexing (B) — SL-I12; the remote test waits for M9
- [x] Tag rename/merge UI, plus aliases in the keyword registry (B) — SL-D06

**Demo:** three folders → two collections; move 200 files with hash verification and undo;
remap a moved drive; run the wizard on a clean machine.

---

## M6 — Analyse · 2.5 w · tracks D,B

- [x] `sortlens-quality`: sharpness score + versioning + tests (D) — SL-E01 **part 1**
  - The score is the variance of the 4-neighbour Laplacian of the luma channel over the squared mean luma,
    measured on a box-filtered grid no larger than 256 px on its long edge. Laplacian rather than edge energy
    (a steep ramp is not detail; a change of direction is), variance rather than a mean (one sharp edge in a flat
    frame must not carry the score), divided by mean² (the Laplacian scales with brightness, so a correct exposure
    and one a stop down must score alike), at a fixed analysis edge (a photograph is as sharp as the photograph,
    not as the copy of it you happen to hold). The number is unitless: it orders frames, it is not a percentage.
  - `Score { value, version }` with `SCORE_VERSION`, and `needs_rescore(stored)` as the single place that decides
    whether a stored score is comparable — none stored, an older version, or a non-finite value all mean
    "measure it again". A library half-measured by two formulas would sort wrongly with nothing looking wrong.
  - **A near-black frame is refused (`MIN_MEAN_LUMA`), not scored.** Proved by removing the guard: a 1-2 level
    noise frame then scored 1.78, *above* a sharp bar pattern's 1.41, so without the floor every night shot would
    top the sharpness list. "Cannot tell" is not "in focus".
  - Twelve tests, including two fixed-seed property runs (no property-testing dependency exists in the workspace,
    and adding one for two invariants would cost a package and its attribution). Both invariants were proved to
    bite by removing the normalisation and the darkness floor.
  - **Stated limit**: the fixed edge makes copies related by a whole-number ratio measure alike; a fractional
    reduction is averaged differently by the box filter and can shift the score somewhat. Correcting that means
    measuring at several edges, which is precision this ranking does not need.
- [x] Blur scan **part 2 of 3**: the score is stored, one undoable op per pass
  - `Op::Scores { changes }` carries the batch, so measuring a 5 000-photo library is **one log entry and one ⌘Z**,
    and the inverse is the previous scores — a re-measure at a new `SCORE_VERSION` undoes back to the old numbers.
  - The score lives on the `Photo` record, not in a side map, because it is a statement about *this file*: a scan
    that replaces the record because the bytes changed clears it, which the test found (the update path cloned the
    old record and kept every annotation, so a changed file kept a score about pixels that were gone — annotations
    like stars survive a re-encode, a sharpness score does not).
  - `Engine::begin_sharpness` queues only the photos `needs_rescore` says need it, decodes at `LARGE` on a worker,
    and `poll_sharpness` reports `{ measured, unjudged, remaining }`. **`unjudged` is a first-class count**: a file
    this build cannot decode and a frame too dark to judge are counted and left unscored, never stored as a number.
    A cancelled pass still commits what it measured, because each score is true on its own — unlike a cancelled
    scan, which commits nothing because a half-scanned folder describes a disk that is not there.
  - `photo.sharpness` / `photo.sharpnessProgress` in the registry, MCP examples, and a CLI `sharpen` pass. Goldens
    pin that the first run stores six scores and the second says "every photo has a current score".
  - **`sharpen` deliberately has no `--json` schema**, like `export`: a job with progress and a cancel is not one
    object. The schema gate now names the progress verbs and requires each to *refuse* `--json`, so the absence is
    a decision the harness checks rather than a hole.
- [x] Blur scan **part 3**: threshold review and batch select in the window
  - `crates/ui/src/sharpness.rs` holds the arithmetic and no egui: `review(scores, percentile) -> Review` with the
    histogram buckets, the cut, the ids at or below it, the tie count and `selected_bands`. A question that decides
    which photos get acted on belongs in a test, not only in a painter.
  - **The cut is a value at a percentile, not a rank.** Taking "the lowest N" would pick an arbitrary subset of a
    tie — the same photograph selected or not depending on its id. A value cut can select more than asked for, so
    `ties` and the count are shown; that is a bigger selection honestly described rather than a smaller one chosen
    at random.
  - **Identical scores select nothing and say why** (`separable: false`): a relative cut on a flat library would
    select every photo, and selecting everything is an action, not a review.
  - The section lives in Insights — the analysis view that already has the charts — with the measurement button
    (count of photos without a current score), the histogram (bands at or below the cut highlighted via
    `selected_bands`, drawn by the existing chart component), the slider, and a button that ticks the photos via
    `Selection::select_many` and returns to the library. The pass is polled in the view that asked for it, and the
    result is a notice that names how many could not be judged.
  - Tested: eight arithmetic tests in `sharpness.rs` (percentile, ties, flat library, empty, clamping, non-finite
    scores, band/cut agreement, histogram summing) and one headless paint over a real five-photo library that walks
    unscored → scored → all-equal and asserts the paint and the review agree. **Not hand-verified**: whether 10% is a
    sensible default, and whether the histogram is legible at real score ranges — both need a library of photographs.

- [x] `sortlens-hash`: dHash + aHash over a 9×8 box-filtered grid, Hamming distance, 3×3 colour fingerprint (D) — SL-E03
- [x] Similar groups (union-find chaining), best pick, similar-to (D,B) — SL-E04/E05
- [x] Similar: BK-tree metric index (exact, sub-quadratic) and a colour veto (D) — SL-E03
- [x] Similar: side-by-side compare and colour-only matches (B) — SL-E05
- [x] Batch select of group leftovers, and delete them (B) — SL-E05
  - "Select all but the best" selected **exactly one photo while announcing "N set aside"** — a quieter promise than
    the button makes, and the kind of lie that makes a batch delete dangerous. It now takes `group.others()` through
    `Selection::select_many`, and the group header names the photo it is keeping.
  - A batch bar adds "Select leftovers in every group (N)", and a "Delete the N selected…" action that opens a
    confirmation naming the count and the three modes (trash, rejects folder, tag only).
  - **There is one delete executor, and this row refactored rather than added one.** `Engine::apply_candidates` now
    holds the audit, the apply, the batch record and the flags; `apply_session` keeps the session bookkeeping and
    `delete_photos(ids, mode)` builds a set and calls the same function. Two ways to delete would be two places for
    the safety check to be wrong.
  - `photo.delete` is in the registry (so the window, MCP and the CLI all reach it), with `delete_mode_from` shared
    with `cull.apply`; CLI `delete <ids> --mode trash|tag|move [--target F]` and a `--json` schema. The golden step
    uses `--mode tag`, because a golden must not drop a file into the machine's real Trash.
  - Tested: three engine tests (one batch and one undo, a refused batch deletes nothing at all, an empty set is an
    error), a headless similarity test that the selection is every leftover and not just the first, and the golden
    JSON. **`Mode::Trash` is not exercised by a test** — it hands the file to the operating system's trash, and a
    test that moves a real file into the real user's Trash is a test that damages the machine it runs on; the batch,
    audit and undo machinery is covered through `Mode::Move`.
- [x] `sortlens-geo` **part 1**: projection, clusters and gazetteer — SL-E06/E07
  - `LatLon` is the only way to hold a coordinate, so nothing downstream has to ask whether it is real; the
    constructor refuses non-finite numbers, latitudes off the globe and longitudes outside ±180 rather than folding
    them onto it.
  - **Web Mercator, because tiles are Mercator** — one place for the maths, and a projection that agrees with every
    offline basemap and MBTiles archive. `project`/`unproject` round-trip to within a millionth of a degree at zooms
    0–18, checked at Greenwich, the antimeridian and the northern limit.
  - **Mercator has no pole, so a polar photograph is refused, not clamped.** Clamping would draw it at the top edge
    as if it had been taken at 85°N — a wrong statement about a real photograph instead of a missing one. Every
    returned point is inside the world square, so callers never check.
  - **Clustering is a 64-pixel grid and it is deterministic**: cells are sorted by count then cell, and a test feeds
    the same forty photos in two orders and asserts the same dots in the same order. This closes the ROADMAP row
    that was waiting for the feature ("cluster determinism waits for its feature").
  - The gazetteer is a **tab-separated file the user supplies**, parsed with comments and malformed lines counted
    rather than dropped silently; lookup is a one-degree cell index, nearest wins within a radius and ties break by
    name so file order cannot decide. This crate ships no place data and makes no network call, which is why the
    data's attribution can stay where its licence can be read.
  - Eleven tests, including the great-circle distance (London–Paris ~344 km rather than 3.5 "degrees") and the
    refusal cases. **Not verified by hand**: nothing draws yet — see the dependency below.
- [x] Places **part 2**: GPS in the catalog, and a view that tells the truth about what it has
  - `sortlens-meta` now reads `GPSLatitude`/`GPSLongitude` into a `sortlens_geo::LatLon`, and `Photo` carries it, so a
    scan fills it in and a re-read replaces it. Tested end to end with a JPEG whose EXIF APP1 block is written by the
    same library that reads it: JPEG → EXIF → degrees/minutes/seconds → a coordinate, southern-hemisphere sign intact.
  - **A device with no fix writes 0, 0, and that is a real coordinate.** Taking it at face value would put every
    photo taken before the receiver locked in one dot in the Gulf of Guinea, which reads as a data disaster rather
    than a missing tag, so an exact 0, 0 is treated as "no location". The cost of being wrong is that a photograph
    genuinely taken at Null Island is left off the map; the other choice lies about hundreds.
  - **A stored coordinate cannot be an impossible one**: `LatLon` deserialises through its constructor, so a corrupt
    snapshot is a load error rather than a photograph drawn in the wrong ocean.
  - `Engine::geotagged`, `located` and `places(zoom)`; the Places view reports the counts, the biggest clusters as
    latitude/longitude rows, and says in the view that the coastline is the next piece of work. **No dots on a blank
    rectangle** — a field of dots with no coastline looks like a map and tells you nothing about where anything is.
  - **Two stale nav gates removed**: `Cull` still claimed "M4" and `Places` "M5" in the bottom bar, closing working
    views behind a label that had gone out of date. A view that is partly built now says so inside itself.
  - A grid's known limitation is pinned as a decision rather than a surprise: two photos a few hundred metres apart
    that fall either side of a cell edge are two dots (`two_photos_either_side_of_a_cell_edge_are_two_dots`). The
    alternative — chaining neighbours until everything within a radius is one dot — is not deterministic from frame to
    frame, and a dot that jumps when a photo is added is worse than a dot occasionally in two pieces.
  - `Testkit::jpeg_with_location` writes a GPS block into any fixture, which is what makes the whole path testable.
  - **Not verified by hand**: how the counts look at real library scale, and whether `zoom 6` is the right summary.
- [x] Places **part 3a**: the basemap decision, made and implemented — **a folder of tiles the person supplies**
  - **The decision**: `{z}/{x}/{y}.png` in a `tiles/` folder beside the catalog, with an `attribution.txt` beside it.
    Chosen over a bundled *real* basemap — satellite or street tiles need map data the project cannot ship free of
    charge or licensing. MBTiles was deferred here for one reason: it needs a SQLite reader in the dependency tree
    for one format, and a folder covers the same ground without one. That reading shipped later (see the unchecked
    row below). The layout is what falls out of unzipping any tile archive, so the tiles somebody can legally use are
    the tiles that work. The one world outline this project *can* ship is the public-domain Natural Earth 1:110m
    coastline, which arrived later as the starter basemap: 3B.6 (c). A tile folder still replaces it, and a
    `tiles.mbtiles` archive does too when there is no folder.
  - **The folder is part of the library, not a global setting**: two libraries can have different basemaps, and moving
    a library brings its map with it.
  - **`sortlens_geo::tiles::Tileset::open` refuses a folder without a credit**, with a message naming the file to
    write and saying why. An unlabelled map implies the application made it; a map without its licence line is not
    shippable, so the refusal is at the type level — no state exists in which the view holds a usable tileset whose
    attribution is unknown. A folder with a credit and no tiles is refused too: it would promise a map and paint
    nothing.
  - Tile presence is **checked once per request, not discovered per frame**: `tile_path` answers `None` for a hole, so
    the view paints around it instead of failing an open on every repaint.
  - The zoom range is read from the directory names, **bounded at 30**: `255` parses as a `u8` and would be accepted
    as a zoom level, letting a view offer a billion billion tiles that are not there. A test asserted 255 was refused
    and failed, which is how the missing bound was found.
  - `TileError::message()` for every refusal, `Engine::tileset()`/`tiles_dir()`, and the Places view showing the
    range, the tile count and the credit — or the sentence explaining which state the library is in.
  - **Not verified by hand**: any real tile set, and whether the "no basemap" copy reads well at the view's width. The
    painted words are not asserted — egui hands back shapes, not text — so what the test proves is that the view
    paints in all three states and that the engine reports the right state; the credit guarantee is enforced one layer
    down, where `Tileset::open` refuses to exist without one.
- [x] Places **part 3b**: drawing it — the tiles under the dots, and a dot you can click
  - **Superseded by 3c**: `walkers` now owns the viewport and gestures, and `viewport_origin`, `screen_position`,
    `visible_tiles` and `tile_rect` were deleted with the custom implementation that used them. The decisions below
    about tiles, credits, holes and hit-testing still hold; the projection arithmetic moved into the widget.
  - `sortlens_geo` gained the viewport maths as pure functions: `viewport_origin`, `screen_position`,
    `visible_tiles`, `tile_rect`. **The world does not wrap**: a map that repeated the antimeridian would draw the same
    photographs twice with nothing to say which was which, so tile columns clamp to the world square and a viewport
    wider than the world shows empty space beside it.
  - `crates/ui/src/places.rs` holds the parts worth testing without a window: `dot_radius` (square-root growth, so
    area tracks the count and a dot never swamps the coastline), `dot_at` (the **largest** dot within reach wins, not
    the nearest, because where a big dot overhangs a small one the person is aiming at the big one), `clamp_zoom`
    (zooming past the top of a set clamps: the tiles stop, the dots keep going), and `TileCache` — decoded once,
    bounded at 512 entries, with two kinds of absence kept apart: a corrupt tile is counted as a failure, a cell the
    set does not carry is a **hole** that is remembered (so it is not looked up every frame) but is neither a decode
    nor a failure. Conflating them made a partial map look corrupted — it is what turned `CI` red on 2026-11-26.
  - **Two real bugs, both found by tests I wrote expecting the correct behaviour:**
    1. The view built its dot list by skipping clusters it could not place and then indexed the cluster list by
       *position*, so one off-screen cluster shifted every dot onto its neighbour's photographs. `Dot` now carries its
       cluster index; `a_dot_points_at_its_own_cluster_even_when_another_is_off_screen` pins it.
    2. The hit test compared the pointer, in screen coordinates, against dot positions relative to the map's own
       corner — every click missed by the panel margin. Found by `clicking_a_dot_selects_its_photos`, which drives
       real pointer events through `run_ui` and finds the map by the rectangle the view fills, so it does not have to
       guess where the view put anything.
  - The map is centred on the **mean of the library's own photos**, not on a place name or an atlas corner: opening
    Places should show where these photographs are. Clicking a dot selects its members and says where they are;
    clicking the sea selects nothing and clears nothing. The zoom controls sit over the map corner, disabled at the
    ends of the set.
  - The credit is printed **over the map, every frame it is drawn**, and the map is a named `Role::Canvas` region for
    assistive technology (`cargo xtask a11y` demanded it, which is the gate doing its job).
  - A missing or undecodable tile is painted as background, never an error toast: a partial tile set is a normal
    thing, and a notice per gap would bury the map in noise.
  - **Not verified by hand**: how it looks. The tests prove the tiles decode once, the dots carry the right clusters,
    the click resolves, and the credit is the folder's own; they cannot say whether the coastline sits in the right
    place, because there is no tile set in the repository to compare against — that needs a real archive and eyes.

- [x] Places **part 3c**: the iOS-like map — `walkers`, shipped land, clustered thumbnail pins, styles
  - **Gestures are not re-implemented.** `walkers` 0.66 owns drag-to-pan, wheel zoom, pinch zoom and the zoom/centre
    model; the hand-rolled pointer, wheel and projection code in `shell.rs` was deleted rather than maintained beside
    it. The map's `MapMemory` is the live source of truth for fractional zoom and centre between frames, and the
    rounded zoom is kept only for the label and the cluster grid.
  - **The offline basemap is geography, not a blank rectangle.** Natural Earth 1:110m land (128 polygons, Antarctica
    split at the antimeridian) and its coastline are embedded in `sortlens-geo`. `earcutr` triangulates the land once
    into one `egui::Mesh`, drawn under the coast with the water, graticule and frame from the style palette. A
    supplied `tiles/` folder or `tiles.mbtiles` still replaces the shipped geography wholesale; nothing is fetched.
  - **The map opens fitted, then belongs to the person.** The first frame uses `coastline::fit_zoom` over the
    library's own coordinates, so Brighton and Sydney open as two continents rather than the mid-Atlantic at zoom 5.
    Panning, pinching, the zoom pill or a double-click marks the view chosen; a later scan never pulls it back to the
    fit. A fit button returns to the library's extent and clears the choice.
  - **Pins follow the Photos app's shape language.** One photograph is a small thumbnail in a card frame with a tail;
    a group is an accent count disc whose radius grows with the square root of its count and stops at a region. Taps
    open a bottom strip of 52 px thumbnails with Open and Close; a double-tap on a group goes two levels closer, and
    on a single photograph opens Detail. Tapping the map dismisses the strip; dragging never does.
  - **Six basemap styles**: Auto, Original, Ink, Paper, Blueprint and Mono. Auto resolves to Original when a tile set
    is installed and to Ink or Paper from the interface's light/dark choice otherwise. A style shades the basemap
    only — the photographs' pins keep the suite accent — and raster tiles are restated as a duotone rather than
    washed with an overlay, so roads and labels survive.
  - **Deleted, not left dormant**: `sortlens_geo`'s `ScreenRect`, `TileCell`, `viewport_origin`, `screen_position`,
    `visible_tiles`, `tile_rect` and the `fit_zoom_with_outline` compromise; `shell.rs`'s pan/zoom accumulators and
    old inline zoom controls. The land mesh also made the old "widen the fit until a coast appears" workaround
    unnecessary: an inland photograph now has land under it at its honest fitted zoom.
  - Tests: land parsing/triangulation and seam handling in `sortlens_geo`; dot growth and hit-testing, all six style
    palettes, the tile cache's decode-once/hole/failure accounting, the walkers adapter, fitted opening, chosen zoom
    preservation, inland land fill, no-location empty state, dot click through real pointer events, and the map's
    translated credits and style labels.
  - **Not verified by hand yet**: the live app at 279 photographs (two dense clusters), a person's real tile archive,
    and the six styles' contrast on both themes. The headless tests prove the pieces paint and resolve; they cannot
    judge whether a 205-photo disc reads as one place or whether Blueprint is too loud at night.

- [x] `sortlens-hash`: dHash + aHash over a 9×8 box-filtered grid, Hamming distance, 3×3 colour fingerprint (D) — SL-E03
- [x] Similar groups (union-find chaining), best pick, similar-to (D,B) — SL-E04/E05
- [x] Similar: BK-tree metric index (exact, sub-quadratic) and a colour veto (D) — SL-E03
- [x] Similar: side-by-side compare and colour-only matches (B) — SL-E05
- [x] Batch select of group leftovers, and delete them (B) — SL-E05
  - "Select all but the best" selected **exactly one photo while announcing "N set aside"** — a quieter promise than
    the button makes, and the kind of lie that makes a batch delete dangerous. It now takes `group.others()` through
    `Selection::select_many`, and the group header names the photo it is keeping.
  - A batch bar adds "Select leftovers in every group (N)", and a "Delete the N selected…" action that opens a
    confirmation naming the count and the three modes (trash, rejects folder, tag only).
  - **There is one delete executor, and this row refactored rather than added one.** `Engine::apply_candidates` now
    holds the audit, the apply, the batch record and the flags; `apply_session` keeps the session bookkeeping and
    `delete_photos(ids, mode)` builds a set and calls the same function. Two ways to delete would be two places for
    the safety check to be wrong.
  - `photo.delete` is in the registry (so the window, MCP and the CLI all reach it), with `delete_mode_from` shared
    with `cull.apply`; CLI `delete <ids> --mode trash|tag|move [--target F]` and a `--json` schema. The golden step
    uses `--mode tag`, because a golden must not drop a file into the machine's real Trash.
  - Tested: three engine tests (one batch and one undo, a refused batch deletes nothing at all, an empty set is an
    error), a headless similarity test that the selection is every leftover and not just the first, and the golden
    JSON. **`Mode::Trash` is not exercised by a test** — it hands the file to the operating system's trash, and a
    test that moves a real file into the real user's Trash is a test that damages the machine it runs on; the batch,
    audit and undo machinery is covered through `Mode::Move`.
- [x] Places **part 4**: dots borrow a name from a gazetteer the person supplies — SL-E07
  - `Gazetteer::load` reads the file with the size checked **before** the bytes are: `MAX_GAZETTEER_BYTES` is 64 MB,
    enough for a four-million-place world list and small enough that pointing the app at a disk image is refused
    rather than read into memory. `GazetteerError::{Missing, TooLarge, Unreadable}` each carry a sentence naming the
    file and what to do.
  - **A file with no places is not an error.** `is_empty`/`skipped` report it, because a gazetteer with three
    malformed lines is still a gazetteer, and a blank line of tabs is blank rather than broken — a test asserted
    otherwise and was wrong.
  - `Engine::places_file`/`load_gazetteer`: `places.txt` beside the catalog, the same shape as the tile folder. The
    engine hands back the path and a loader; it deliberately does not cache, because the thing that must not happen is
    a view parsing tens of megabytes to draw a frame.
  - `places::Names` is the cache: size plus modification time as the stamp, re-read only when that changes.
    **A file that disappears stops naming anything** rather than keeping the last names it had — a place list that
    outlives its file puts names on a map whose authority the person deleted — and a missing file is *not* reported as
    a fault, because most libraries have none and a red line for that teaches people to ignore red lines.
  - `places::LABEL_KM` (30 km) decides how much slack a match gets; `place_label` returns `None` rather than a guess;
    `selection_notice` has two catalogue templates — "Selected {n} photo(s) near {name} ({coordinates})" and
    "Selected {n} photo(s) at {coordinates}" — written as one function so the named and unnamed forms cannot drift, and
    both say the coordinate so a name is never mistaken for a finer resolution than the file has. The count and the
    coordinate are values, the latter through `format::decimal`, so English keeps "Selected 42 photo(s) near Brighton
    (50.82N 0.14W)" byte for byte and an Arabic map reads the same notice in its own words and digits.
    `the_places_click_notice_speaks_the_interface_language` holds both (hundred-and-seventy-seventh entry).
  - A dot with a name prints it below the dot; the footer states whether names are in use (`Named from places.txt ·
    N place(s)`) or why they are not.
  - Tests: the file reader (good, missing, too large via a sparse file, empty), the naming rule over named/unnamed and
    both hemispheres, the cache's reload/stamp/disappearance/unreadable behaviour, and a headless run over two real
    libraries. **Not verified by hand**: how a dense gazetteer looks — overlapping labels are the file's density
    problem and there is no declutter pass yet — and how a real GeoNames export performs on load.
- [x] Offline basemap + attribution (B) — SL-E06, part 3a above: a tile folder with a mandatory credit line
- [x] Optional MBTiles reading (B) — SL-E06 — **shipped 2026-11-26**: `tiles.mbtiles` beside the catalog is read through a read-only SQLite connection (`rusqlite`, bundled, MIT), with `tile_row` converted from TMS to the XYZ row every other reader here uses. The credit comes from `metadata.attribution`, or an `attribution.txt` beside the archive; an archive with neither is refused with the same message rule as a folder. A `tiles/` folder still wins when both exist, and the archive is opened per lookup so nothing is held open between frames.
- [x] Insights: totals, rating/label/kind distribution, cameras, lenses, keywords, timeline — SL-E08
- [x] Insights: worker with progress, highlights, months and seasonality (B) — SL-E09..E11
- [x] Memories: `sortlens-memories` (on this day, this week in past years, never looked at), For You view, `memories.list`, CLI `memories --today` (D,B) — SL-E12
- [x] Chart component (fixed height, no chart dep): `crates/ui/src/charts.rs` — columns with a one-pixel floor and a round axis maximum, proportional rows, painted headlessly in a test (B) — SL-E11
- [x] Duplicate-transform and BK-tree cross-check tests are in, and the blur ladder is checked: `crates/quality`'s
  `a_blurred_frame_scores_far_below_the_sharp_one_it_came_from` blurs a known pattern and asserts both the separation
  and the ordering, so "more blur scores lower" is pinned rather than assumed
- [x] Map cluster determinism: `sortlens-geo::cluster` is a sorted grid, and the test that reverses the input photo order and asserts identical clusters is where it is pinned

**Demo:** find 20 blurred frames and 12 duplicate groups in a 5k library; map clusters match
GPS; every dashboard number reconciles with the catalog; memories stable across refresh.

---

## M7 — Safety · 1.5 w · track A

- [x] Three delete modes — trash, move, tag-only — with distinct executors (A) — SL-H01
- [x] Rejects bin: applied batches listed, restored with flags and missing state (A,B) — SL-A15
- [x] Empty the bin: forget one batch or all of them, files untouched, with a confirmation that names the counts (A,B)
- [x] Recently Deleted source: sidebar row + restore dialog (B) — SL-A16
- [x] Backup/restore of the catalog files, CRC32 per file, restore into a new folder (A) — SL-H10
- [x] Volume remap with sample verification (`REMAP_SAMPLE = 12`) (A) — SL-A20/H06
- [x] Integrity check (audit) + compaction that refuses when the audit is not clean (A) — SL-H11
- [x] Change viewer (recent ops, newest first) + plain-text support report (B) — SL-H04
- [x] Read-only library mode via an OS file lock, with a title-bar badge (A) — SL-H14
- [x] Crash/corruption suite: a torn tail, a flipped checksum (the good records before it survive) and a partial snapshot (the log rebuilds the library)

**Demo:** delete in all three modes; restore from bin and from OS trash; corrupt the op-log tail
and recover; export/import a library onto a second machine and remap the volume.

---

## M8 — AI + export · 2.5 w · tracks D,A

**State:** the no-weights half is built — export (Original, JPEG and PNG), manifest, store, NMS, label map, EXIF
hints, packs, the suggestion panel, accept-and-undo and the batch pass. **M8 is not closed**: the real local
inference rows (detector, embeddings, downloader) and tag provenance are in **Phase 2** below, where the
detector, the embeddings and the consent-gated downloader have shipped and provenance closed on 2026-11-23.
The owner has signed off on pinning permissively licensed weights and on a user-initiated
download, so the earlier "needs weights we cannot ship" blocker no longer applies.

- [x] Model manifest (id, kind, licence, digest, size) + content-addressed store that verifies size
  and SHA-256 before use, installs atomically and refuses to delete a file it cannot identify (D)
  — SL-F01; real weights (YOLOS-tiny, CLIP ViT-B/32 pair) pinned in `Manifest::shipped()` 2026-11-23,
  Phase 2 item 1; the **downloader** (SL-F02) shipped 2026-11-23, Phase 2 item 2 below
- [x] Non-maximum suppression per class + label map parsing, as pure functions over normalised boxes,
  with the crowd, the empty-box and the tie-order cases tested (D) — SL-F03 part 1
- [x] EXIF hint rules: camera and lens as keywords, three focal bands, low light and long exposure,
  each a named constant with a stated reason, all feeding the same merger (D) — SL-F05
- [x] Suggestion merger: dedupe against existing keywords, best score wins, source rank settles ties,
  caps at 8 per photo, deterministic order (D) — SL-F06 part 1
- [x] Suggestion panel: a "Suggested" row in the detail view, each offer showing its score and whether
  the camera or a model said it, one click writing the keyword through the ordinary tag op; engine
  commands `suggest.list`/`suggest.accept`, MCP examples and `suggest`/`accept` in the CLI (D,B)
  — SL-F06 part 2
- [x] Packs as data: a JSON file per pack with a name, a licence and rules (`folder_contains`,
  `camera_contains`, `lens_contains`, `min_iso`, `focal_band`, all ANDed), read from `<library>/packs/`,
  refused when a rule has no conditions or a band does not exist, listed with its problem when a file is
  broken; counts and a switch per pack in Settings, the switch an op-log entry so it persists and undoes;
  `packs`/`pack <name> on|off` in the CLI, `packs.list`/`packs.set` for MCP, and `docs/PACKS.md` (D,B)
  — SL-F07/F08
- [x] Pack rules feed the same merger, so an enabled pack's keywords appear as proposals and only an
  acceptance writes one — `craft-flags` was not needed: a boolean in the op log already persists and
  undoes, and a feature-flag crate would add a second place for the truth to live (D)
- [x] Batch suggest job: a worker over every photo (EXIF hints plus enabled packs), progress, cancel,
  poll, results and clear, `suggest.start`/`progress`/`cancel`/`results`/`clear`, `batchsuggest` in the
  CLI and a "Suggested keywords" panel where each row is a button — **it writes nothing**, which is
  pinned by a test that asserts the tags and the change log are untouched after a pass (D) — SL-F09
- [x] No-network assertion for `sortlens-ai`: a source scan for socket APIs and a dependency scan for
  HTTP clients, both proved to fail on a planted hit (D) — SL-F10
- [x] Export: original copies and JPEG re-encodes, longest-edge resize, quality, EXIF/IPTC carried
  forward, four collision policies, worker progress and cancel, a dialog and a receipt (A) — SL-B24;
  **PNG export** (lossless, alpha carried, licence-approved encoder through `craft-image-codecs`) shipped
  2026-11-23 — Phase 1 item 4

### Re-opened from M8

The three rows this section used to hide — the `tract` detector session (SL-F03 part 2), the image/text
embedding sessions and prompt packs (SL-F04) and `source = Ai` filtering via per-tag provenance (SL-D12) — are
now unchecked rows in **Phase 2**. PNG export (SL-B24) is closed: it shipped as Phase 1 item 4 on 2026-11-23,
and `source = Ai` filtering (SL-D12) is closed too: it shipped as Phase 2 item 4 on 2026-11-23.

**Demo:** on a clean machine, index 50 photos, run `batchsuggest`, accept ten proposals from the panel,
undo one, switch on a keyword pack and watch its keywords appear for the matching folders; export a
selection as originals and as JPEG and diff the metadata.

---

## M9 — Remote + automation · 2.5 w · tracks E,B

**State:** the automation half is in — the MCP server, `--json` on the read verbs and the diagnostics
bundle. The remote server shipped 2026-11-24 (pairing, scoped tokens, the allow-listed command API,
resumable uploads — see the Phase 4 item 3 row), the desktop's own server start/stop shipped the same
day, and the device protocol shipped 2026-11-24 with it (`sortlens_remote::client` +
`Engine::open_memory`, SL-J02's engine and protocol halves — see the Phase 4 item 3 row) while the
native phone app (`apps/sortlens-mobile`) stays open in Phase 4, as is the rest of i18n (the scaffolding shipped 2026-11-24 with
Arabic, Japanese and the direction plumbing — see the Phase 4 row; the six catalogues, the RTL
screenshots and every desktop surface have shipped since, leaving four `sync.rs` refusal sentences);
the keymap editor shipped 2026-11-24 (see the Phase 4 row),
and none of M9 is closed until the remaining rows are ticked.

- [x] MCP server: `sortlens-mcp` — newline-delimited JSON-RPC over stdio, `tools/list` straight from the command registry, `tools/call` through `Engine::run`, `sortlens-cli mcp` (E) — SL-K05
- [x] CLI parity and stable JSON schemas: `--json` on the read verbs (roots, keywords, stats, list,
  folders, check, moves, changed, history, audit, memories, shortcuts, registry, packs, suggest, jobs)
  prints the engine's own answer, a verb without a schema says so and lists the ones that have one
  instead of printing prose, and the golden files pin every schema and its answer plus the refusal (E)
  — SL-K03/K06
- [x] `--json` for the write verbs, and a written compatibility note per schema (E)
  - The table stopped being a list of names and became a list of **schemas**: verb, command, read or write, and
    a one-sentence contract for the object. Thirteen mutating verbs answer `--json` now (`rate`, `flag`,
    `label`, `tag`, `untag`, `date`, `rename`, `alias`, `accept`, `pack`, `undo`, `retry`, `remap`), and
    `--json schemas` prints the whole table for a script to discover rather than hoping.
  - `docs/CLI.md` is the promise: additive-only within a major version, absent ≠ null, counts are photos unless
    the note says otherwise, a refusal is a non-zero exit with stderr rather than an error object dressed as a
    result, and progress verbs (`export`) deliberately have no schema because a job with a cancel is not one
    object.
  - **The contract found a lie.** Reading the new goldens showed `rate 1,2 4` answering `{"changed": 2}` when
    both photos already had four stars: `rate`, `flag`, `label` and `setCaptured` all counted the *request*, not
    the write. They now compare against the catalog first, so a repeat answers `0` — which is what "a write
    reports what it changed" has to mean if a script is to tell a write from a no-op. Pinned by
    `a_repeat_write_reports_no_change`; the goldens `40`/`41` show `2` then `0`.
  - Ids take `1` or `1,2,3` in both the JSON and the plain form, so a page of photos is one call and one count.
  - Gated: `every_write_verb_has_a_json_schema_and_a_stated_contract` checks that every mutating verb answers
    instead of refusing, that every note is a sentence rather than a placeholder, and that the table marks
    writes as writes — **proved to bite** by renaming `pack` in the table (it fails naming the verb and quoting
    the refusal).
- [x] i18n catalogs + RTL screenshots (ar/ja/zh-TW/ko/th/vi) (B) — SL-L07 — **done 2026-11-26**: the
  whole-source audit below proves every painted literal in `crates/ui/src` and `apps/sortlens/src`
  comes from the catalogues. The scaffolding is in:
  embedded ar/ja catalogues, Settings → Language, the reading-start/end panels and the mirrored rows
  (see the Phase 4 item 2d row). The Arabic face ships in the crate (2026-11-26, hundred-and-fourteenth
  entry): `assets/fonts/NotoSansArabic.ttf` is embedded by `crates/ui/src/fonts.rs` and appended last
  when the optional craft-fonts set has no Arabic face, so the `ar` catalogue paints words instead of
  boxes on CI and on every clone. The RTL baselines shipped (hundred-and-fifteenth entry):
  `crates/ui/tests/screenshots.rs` installs that one face and never the machine's checkout
  (`fonts::stack_builtin`), and `rtl-library-{charcoal,paper}` paint the Arabic shell right-to-left
  at 1440×900 — the sidebar at the reading start, the rail and the inspector mirrored. The Welcome card, the indexing screen and the empty-filter screen
  went through the catalogues on 2026-11-26 (seventy-sixth entry), so a first launch and a filter
  that hides everything read in the chosen language; the export dialog and its receipt followed
  later that day (seventy-eighth entry) by describing a spec from `sortlens-export`'s own
  `Spec::parts`/`Report::parts` instead of its English sentence, so a Japanese dialog writes
  "品質 82" about the same spec an English receipt reports on. The three screens that destroy files
  followed (seventy-ninth entry): the similar-view delete, the cull batch's Apply and the
  rejects-bin emptying word their counts, their modes, their changed-on-disk warning and their
  toasts through the catalogues, and the catalogue audit now reads `fmt` templates as well as `tl!`
  literals, so a template with no row fails the test instead of showing English. The quit guard
  followed (eighty-fourth entry), worded from `sortlens-engine`'s own `UnsavedReason` pieces rather
  than its English sentences, so the guard and the support report cannot describe different work.
  The remaining dialogs went through too — moves, changes, suggestions, shortcuts and About — and the
  shortcut editor's own chrome is the last surface (ninety-first entry): `CatalogText` implements
  `craft-keymap`'s `Text` trait, so the crate's 175 dialog strings, its eleven `@plural` counts and
  its read-only fixed rows paint from the same catalogues, and the crate's own `STRINGS`/`PLURALS`
  lists are the audit that keeps a new crate string from arriving in English only.
  The cull screen's own chrome followed (ninety-fifth entry): the header's position line, the
  pick/reject/defer/clear buttons, `Summary`, `End session`, `Up next`, `Session complete`, `Apply
  rejects…`, `Move picks…`, `Export picks…`, `Back`, the session's counts line, the empty state's
  sentence and start button, the keyboard hint, the keyword field's hint and both keyword toasts are
  catalogue rows, and the position and count sentences are templates — so a Japanese cull session
  reads `3 中 1` with `採用  P`, and an Arabic one writes `١ من ٣`. What was then still English on
  that screen was what assistive technology speaks (`crate::a11y`), which the row does not count as
  painted chrome; that sink was routed too (hundred-and-seventy-fifth entry).
  The Similar view's chrome followed (ninety-sixth entry): `Find similar photos`, `Hashing…`, the progress
  line, `Match`, the strictness and palette sliders, the leftover/delete/clear row, both empty-state lines, the
  group headers and every select-all hover are catalogue rows, and their counts are templates — so a Japanese
  group reads `写真 3 枚` with `各グループの余りを選択 (2)`, and an Arabic one writes `٣ صور`.
  Its mode picker followed the next day (ninety-seventh entry): `Structure`/`Colour`/`Either` and their three
  hint sentences come from `sortlens-similar`'s own `MatchWord`/`MatchSense` pieces — the enum its English
  `label`/`hint` are built from — so a language names the mode without the shell retyping the sentence, and
  `every_similar_mode_translates_the_engines_own_piece` fails if a literal drifts from the crate's.
  The Insights page followed (ninety-eighth entry): its `Recount` button and its hover, the `Counting`
  line and the `{done} of {total}` template, the seven figures, the nine column headings, the three
  kinds, `Unrated` and both empty states are catalogue rows, and the undated count is a template — so a
  Japanese page reads `評価`, `タイムライン` and `日付のある写真はまだありません` where it read English.
  The highlights strip followed (ninety-ninth entry): `sortlens-insights` now answers a
  `HighlightKind`, a `Month` and a `Season` as values beside the counts, so the strip's labels, the
  month and season words and the `photo(s)` sentences are catalogue rows and the
  `Busiest: … · mostly …` line is worded from the same pieces — nothing on that page is English by
  omission. The busiest day's date now goes through the shell's `format::date`, so Arabic writes
  `١٠/٠٢/٢٠٢٤`.
  The Places view followed (hundredth entry): its empty state's two lines, the `zoom` label, the footer
  counts, both `places.txt` lines, the basemap note and the tile-folder instruction are catalogue rows, and
  the counts are templates — so a Japanese map reads `位置情報のある写真 3 枚 · 1 地点` and an Arabic one
  writes `٣ صورة بموقع`. The tile refusal's own sentence followed (hundred-and-seventy-sixth entry): the
  shell words each of `TileError`'s eight faults from its variant through `fmt`, so an Arabic frame reads
  `تعذّرت قراءة /photos/tiles: denied` where it read the crate's English. The click notice followed
  (hundred-and-seventy-seventh entry): both of its forms are catalogue templates with the count and the
  coordinate as values, so an Arabic map reads its own sentence and digits while English keeps its bytes.
  What stays English on that view is the map's assistive name, which the row does not count as painted chrome.
  The Detail view followed (hundred-and-first entry): its `Nothing selected` state and `Back to the grid`
  button, the `Previous`/`Next` controls, `Lookahead`, the keyboard hint and the zoom/compare row
  (`Fit  Z`, `1:1  Z`, `Swap  S`, `Close compare  C`, `Compare  C`) are catalogue rows, and its position
  line (`{position} of {total}`) and the Details tab's rating (`{rating} of 5`) are templates, so an Arabic
  photograph reads `١ من ٢`. The inspector's Details tab is catalogued end to end: every row name
  (`Kind`, `Folder`, `Size`, `Dimensions`, `Camera`, `Lens`, `Exposure`, `Captured`, `Rating`, `Flag`,
  `Label`, `Status`), its kind values (`Raw`/`Image`/`Video`), its flag values (`none`/`pick`/`reject`),
  its state values (`missing`/`present`) and its empty-state hint are rows, so a Japanese inspector reads
  `評価` where it read `Rating`. What stays English on the view is the facts line (a camera, an exposure
  and a size are values) and its assistive names, which the row does not count as painted chrome.
  The Compare view followed (hundred-and-second entry): its facts row — the six fact names (`stars`,
  `label`, `exposure`, `length`, `size`, `pixels`), the join (`{left} vs {right}`) and the pixel pair
  (`{left_width}×{left_height} vs {right_width}×{right_height}`) — is catalogue rows and templates, and
  the ratings are `format_count` digits, so an Arabic compare reads `٥ مقابل ٣` where it read `5 vs 3`.
  The Soft Focus view followed (hundred-and-third entry): its title and subtitle, the hint that says what a
  relative cut can claim, `Sharpness`, `Measuring`, the `{done} of {total}` progress line, `Measure sharpness`
  and its hover, the `{n} photo(s) have no current score` line, `Nothing measured yet…`, the histogram caption
  `Softest {percent}% · scores {low} to {high}`, the review's own words (`Nothing is scored yet`, the tie and
  cut sentences), `Select {n} photo(s)` and its hover are catalogue rows and templates, and the counts, the
  percentage and the two scores go through `format::count`/`format::decimal`, so an Arabic review reads
  `الأضعف ١٠% · الدرجات من ٠٫٥٠ إلى ٤٫٥٠` and `تحديد ١ صورة`. What stays English on that view is its
  `Measured … photo(s)` notices and the slider's assistive name, which the row does not
  count as painted chrome.
  The For You view followed (hundred-and-fourth entry): its title, its hint and its empty state are rows,
  and the `N card(s): …` headline, a card's heading and its detail line are worded from `sortlens-memories`'
  own pieces (`Memories::headline_parts`, `Card::title_parts`, `Card::detail_parts`) rather than its English
  sentence — so the `June 24` heading is a month row plus the language's digits (`6月24日`), the counts are
  `{shown} of {total} photos` filled through `format::count`, and `since {year}` is its own clause. An Arabic
  card writes `١ صورة · منذ ٢٠٢٠` where it wrote English. What stays English on that view is each photograph's
  own file name, which is a value.
  The bottom bar followed (hundred-and-fifth entry): every destination's name is a catalogue row looked up
  by `View::label()`, which stays the English source of truth the palette searches by - so the tab row, the
  collapsed menu at a narrow width, the header that repeats the current destination and the tab's own
  assistive name all say one word in the chosen language, and the row's collapse threshold is measured
  from the translated label, so a longer word collapses at the width where it really stops fitting. What
  stays English there is the composed assistive sentence (`Views, now …`).
  What stays English there is each side's own value (a colour token, the engine's exposure sentence,
  `format_bytes`) and the notices that open a compare.
  The Traditional Chinese catalogue followed (hundred-and-sixth entry): `crates/ui/src/i18n/zh-TW.tsv`
  answers every routed key, the shortcut editor's 175 strings and its eleven `@plural` counts, so
  Settings → Language offers `繁體中文` and the sidebar, canvas header and every catalogued dialog
  paint that language's words — with Taiwan's numbers and dates (`12,408`, `2026/10/03 04:00`). The
  font manifest's shipped-language table and the phone's script filter now name `Hani`, so a phone
  build asks for the Han face a Traditional Chinese interface needs; the face itself comes from the
  craft-fonts checkout, which a desktop build embeds whole when the checkout is present, and neither
  set is committed here.
  The Korean catalogue followed (hundred-and-eighth entry): `crates/ui/src/i18n/ko.tsv` answers the
  same 754 routed keys, the shortcut editor's 175 strings and its eleven `@plural` counts, so
  Settings → Language offers `한국어` and the sidebar, canvas header and every catalogued dialog
  paint Hangul — with Korea's numbers and dates (`12,408`, `2026.10.03 04:00`). The font
  manifest's shipped-language table and the phone's script filter now name `Hang`, so a phone
  build asks for the Hangul face a Korean interface needs. The Thai catalogue followed
  (hundred-and-tenth entry): `crates/ui/src/i18n/th.tsv` answers the same 754 routed keys, the
  shortcut editor's 175 strings and its eleven `@plural` counts, so Settings → Language offers
  `ไทย` and the sidebar, canvas header and every catalogued dialog paint Thai — with Thailand's
  numbers and dates (`12,408`, `03/10/2026 04:00`). The font manifest's shipped-language table and
  the phone's script filter now name `Thai`, so a phone build asks for the Thai face a Thai
  interface needs. The Vietnamese catalogue followed (hundred-and-twelfth entry):
  `crates/ui/src/i18n/vi.tsv` answers the same 754 routed keys, the shortcut editor's 175 strings
  and its eleven `@plural` counts, so Settings → Language offers `Tiếng Việt` and every catalogued
  surface paints Vietnamese — with Vietnam's numbers and dates (`12.408`, `1,4 MB`,
  `03/10/2026 04:00`). Vietnamese is Latin script, so the shipped-language table names `Latn`
  (already required) and a phone build needs no new face; the picker/table test holds the two
  together. That is all six languages the design names.
  (The paragraph here named the canvas chrome still in English; the search field's hint and the bottom
  bar's count were routed by the hundred-and-twenty-seventh entry and the `Moved` receipt by the
  hundred-and-twenty-eighth, both later in this row.)
  The sidebar's own heading row followed (hundred-and-seventeenth entry): right to left the
  `Keywords` heading and its sort toggle were painted on top of each other, because the heading's
  mirrored label took the whole row and the trailing layout then painted the toggle inside it. The
  row now gives each end its own room, and the toggle's two words are catalogue rows in all six
  languages — so an Arabic sidebar reads `الأكثر استخدامًا` where it read `most used`, and
  `TagOrder::label()` stays the English key the catalog crate's callers name rather than what the
  shell paints. The entry's other RTL claim, that counts were cut at the panel's left edge, did not
  reproduce: the count's ink runs 1079..1088 in `rtl-library-charcoal.png` while the sidebar's
  background starts at 1072, so the numbers are cramped, not clipped, and `nav_row` is untouched —
  the new frame test pins them inside the panel anyway.
  The canvas's counts followed (hundred-and-nineteenth entry): the header's `{n} photo`/`{n} photos`
  line and its `, {selected} selected` suffix, and the filter strip's `{n} shown` summary, are catalogue
  templates in all six languages — so an Arabic canvas reads `٣ صور` and `٣ معروضة` where it read
  `3 photos` and `3 shown`, and the counts keep Arabic-Indic digits. `a11y::library_status`'s English
  sentence is gone: the string the header paints and the live region speaks now comes from the shell's
  `canvas_status`, so the two cannot drift.
  The sort value followed (hundred-and-twenty-first entry): the canvas header's combo looks up
  `Sort::label()` through the shell's `sort_word`, so its current value and its menu read
  `ترتيب الإضافة` in Arabic where they read `Added order`, and the seven order names are rows
  the catalogue audit requires in all six languages. The two `rtl-library-*` frames were repainted
  in the default set; the `lavapipe` set is adopted from CI's next artifact because this machine
  has no Mesa adapter.
  The filter strip's chips followed (hundred-and-twenty-third entry): the at-rest words
  (`Rating`, `Flags`, `Colour`, `All kinds`, `Source`, `Edited`, `Missing`, `Clear`, `+ keyword`)
  and every state they cycle through — pick/reject/unflagged, photos/RAW/video, edited/unedited,
  the keyword menu's `Find a keyword`/`No keywords`, the `match any`/`match all` toggle, and the
  source chip's `{source} keywords` template — are catalogue rows in all six languages, so an Arabic
  canvas names its filters in Arabic instead of English. The source value itself (`Manual`, `AI`,
  `XMP`) stays the crate's recorded data word, the same one the filter JSON carries.
  The top bar's own words followed (hundred-and-twenty-sixth entry): `Local library` and both
  read-only sentences — the narrow bar's glyph label and the wide bar's line, plus the hover that names
  the other window holding the lock — and the keyword editor's title, tag sentence, merge warning, both
  buttons and both toasts are catalogue rows in all six languages, so a Japanese bar reads
  `ローカルライブラリ` and an Arabic one renames keywords in Arabic. A test paints the whole shell at
  1440×900 in English, Japanese and Arabic and requires `Local library` absent under `ja` and `ar`;
  a `run_ui` paint of the editor pins English character for character and requires Japanese to leave
  no English behind.
  The canvas chrome's last three words followed (hundred-and-twenty-fifth entry): the header's
  `All Photos` reset chip, its `{n} active` filter badge and the sidebar's `+ New collection` button
  are catalogue rows in all six languages, and the badge's `Clear every filter` hover with them — so
  an Arabic canvas reads `كل الصور` and `١ مفعّل` where it read `All Photos` and `1 active`. The frame
  test that paints the canvas in Arabic now scopes the fixture the way the RTL baseline does, which is
  what puts both chips on the header, and requires the three English strings to be absent. The `Photos`
  line under the canvas header is not chrome: it is the scoped folder's own name, so it stays as the
  folder spells it.
  The sidebar's quick actions, the search field's hint and the bottom bar's count followed
  (hundred-and-twenty-seventh entry): `Start Cull` and `Export Picks…` — the two registry labels the
  quick-actions section paints — are rows in all six languages, and a test walks both sidebar command
  lists against every catalogue, because those labels are looked up at run time where the
  source-reading audit cannot see them. The search field's `Search photos or {keys}` hint, its two
  fallbacks (`Search photos`, `Search`) and the collection scope's `Search in {name}` are rows, so an
  Arabic phone shortens an Arabic sentence instead of an English one, and the key cap stays
  `Ctrl+K`/`⌘K` as the platform spells it in every language. The bottom bar's `No selection` and
  `{n} selected` count — and the marquee's toast, which shares that template — are a row and a
  template over `format_count`, so an Arabic bar reads `لم يتم تحديد شيء` and `٢ محددة`.
  The `Moved` receipt followed (hundred-and-twenty-eighth entry): its title, the sentence under it, its
  `and {n} more` line and both buttons (`Put them back`, `Done`) are rows in all six languages, and
  its headline is worded from the receipt's own count and folder rather than read from the engine's
  English `headline()` — so an Arabic receipt reads `نُقلت ١ صورة إلى Rejects` and the count keeps
  Arabic-Indic digits. A `run_ui` paint test makes one real move of one indexed photo and requires the
  Japanese dialog to leave no English behind. The host's own words followed (hundred-and-thirtieth
  entry): `apps/sortlens` looks up its add-folder, pick, move and export notices and those three
  native `rfd` dialog titles through `i18n::tr`/`i18n::fmt`, and the move notice asks the receipt's
  own `move_receipt_headline` so the dialog and the status line cannot disagree. Because the shell's
  audit cannot read another crate's source, the host carries its own listing: a test reads `main.rs`
  back, collects every routed key and requires a row for each in all six catalogues. The
  library-lifecycle notices followed (hundred-and-thirty-first entry): the settings and library-open
  failures, the backup and restore dialogs and their toasts, the shortcut set's import/export and
  read/write failures, the sync server's start, stop and revoke lines, and both sidecar toggles are
  rows in all six catalogues, with counts through `i18n::count` and the failed operation's own error
  sentence appended unchanged. The host's last notices followed (eighty-third entry): the suggestion
  pass's start, stop, clear and finished lines, the pack and tag toasts, undo-move, the change report's
  title, `Text` filter and `Wrote {lines} line(s) to {folder}` receipt, remap's title and
  `Repointed {n} photo(s) to {folder}`, `Rescanning {folder}…`, both consent lines, `Removed {n} photos
  from {folder}`, the reveal and `Could not run {program}: {error}` failures and the phone-only fallback
  are rows in all six catalogues — 21 new rows each, with counts through `i18n::count`. The pack toasts
  and the tag toast reuse the change report's and the shell's own rows rather than wording the same event
  twice. The server supervision's own sentences followed (hundred-and-thirty-second entry):
  `apps/sortlens/src/sync.rs`'s already-running and revoke-while-running refusals, the not-paired answer,
  the missing-binary two (`Could not find this app: {error}` and `{path} was not found — build it with the
  rest of the workspace`), the missing containing directory and the device list's `unknown` date go
  through `i18n::tr`/`i18n::fmt`, and the host's own listing now reads `sync.rs` as well as `main.rs`,
  so a route added in either file with no catalogue row fails the audit instead of painting English.
  The rejects bin's rows followed (hundred-and-thirty-third entry): `bin_row` words a row from the
  batch's own count, `failed`, `applied_at` and the `Destination` `sortlens-cull` decodes from the stored
  `mode`, so `2 photos` over `just now · tag` — the engine's English and a mode id no screen names —
  reads `写真 2 枚` over `たった今 · ディスクに保持` in Japanese. The `age_label` the bin shares with the
  change viewer is routed with it, so the viewer's ages are rows too and an Arabic bin writes `٢ صورة`
  over `الآن · بقي على القرص`. The engine's own error and `Op` description sentences stay the engine's
  English by design, because the shell re-words every one it paints, and a host notice forwarding
  `error.to_string()` shows those words rather than a catalogue miss.
  The phone host's notices followed (hundred-and-thirty-fourth entry): `apps/sortlens-mobile`'s own
  words — the settings-repair line, the library-open failure, both folder lines (`Indexing {folder}…`,
  `Rescanning {folder}…`), `Removed {n} photos from {folder}`, the suggestion pass's start and finished
  lines, both tag toasts, `Put {n} photo(s) back`, the pairing, testing, forget, send and cancel lines,
  the phone-only fallback and both pairing answers — go through `i18n::tr`/`i18n::fmt` with counts
  through `i18n::count`, so an Arabic phone reads `جارٍ إرسال ٣ صورة إلى سطح المكتب…` where it read
  English. Because the shell's audit cannot read an `apps/` crate, the phone carries its own listing:
  `the_hosts_words_have_a_row_in_every_catalogue` reads `lib.rs` and `prefs.rs` back, collects every
  routed key and requires a row in all six catalogues, and
  `the_hosts_notices_read_the_interface_language` proves the English, the Arabic count and noun.
  The link's own sentences followed (hundred-and-thirty-fifth entry): `send.rs`'s run summary, its three
  removal codas with their failure parenthesis and both notices, the connection test's two answers and
  both thread-start failures are seventeen rows across the six catalogues, with counts through
  `i18n::count` and the clause separators inside the rows so a language joins them with its own marks.
  The address stays ASCII: `{host}:{port}` is formatted as a wire value, never as a counted one. The
  phone's listing now reads all three files and asks for the row's presence rather than for a text that
  differs, because `; {error}` is a separator and a placeholder a language may legitimately word the
  same way. What stays English in this crate is the engine's `error.to_string()` words the host
  appends unchanged.
  The notices panel followed (hundred-and-thirty-sixth entry): the bell's window title, its hover,
  the empty line and `Clear` are rows, `Alerts, {n} unread` words the count the bell speaks, and
  `notice_age` fills `{n}s`/`{n}m`/`{n}h`/`{n}d` (or `just now`) with `i18n::count`, so an Arabic
  popover reads `١ د` where it read `1m`; the painted badge over the bell and the Filter chip writes
  those digits too.
  The command palette's own chrome followed (hundred-and-thirty-seventh entry): `Type a command…` is
  both the field's hint and its accessible name, `No command matches` and the
  `Up/Down choose · Enter run · Esc photo search` legend are rows, and the photo search field takes
  the same sentence its hint paints as its name through `a11y::name_field`, so a reader meets a
  named box rather than an unnamed one. The key caps (`Up/Down`, `Enter`, `Esc`, `⌘K`/`Ctrl+K`) stay
  as the platform spells them while the words around them translate.
  The scan's own news followed (hundred-and-thirty-eighth entry): the lead (`Indexed {n} photo in
  {folder}` / `Indexed {n} photos in {folder}`), the cancelled line, the three actionable suffixes
  (`{n} missing`, `{n} routed by content, not name`, `{n} unreadable`) and the first-scan banner's
  `Start culling {n} photos` and `Dismiss` are rows and templates, with counts through
  `i18n::count`, so an Arabic scan reads `تمت فهرسة ١ صورة في …` where it read `Indexed 1 photo in …`.
  The rating receipt followed (hundred-and-thirty-ninth entry): `Cleared rating`, `Cleared the rating
  on {n} photos`, `Rated {stars}★` and `Rated {stars}★ on {n} photos` are rows, with the stars and the
  count through `format_count`, so an Arabic click reads `قُيِّمت ٢ صورة بـ ٣★` in its own digits and
  `the_rating_notices_speak_the_interface_language` rates a real two-photo selection under Arabic and
  requires both the toast and the bell's painted history to be the catalogue's sentence.
  The flag receipt followed (hundred-and-fortieth entry): `Picked`/`Rejected`/`Unflagged` and
  `Picked {n} photos`/`Rejected {n} photos`/`Unflagged {n} photos` are five new rows (`Unflagged`
  already had the filter chip's), with the count
  through `format_count`, so an Arabic flag reads `٢ صورة مختارة` where it read `Picked 2 photos`, and
  `the_flag_notices_speak_the_interface_language` flags a real two-photo selection under Arabic and
  requires the toast and the bell's painted history to be the catalogue's sentence.
  The keyword receipts followed (hundred-and-forty-first entry): `#{tag} taken off {n} photo` and its
  several-photo row (one row per count, the count through `format_count`, so a language that words
  the noun differently for one receives both), `#{tag} is not used by any photo`,
  `Removed keyword {tag}`, `Added keyword {name}` and `That keyword is already on this photo` are
  rows and templates, so an Arabic context-menu delete reads
  `أُزيل #backlit من ٢ صور — تراجع واحد يعيده` where it read
  `#backlit taken off 2 photo(s) — one undo brings it back`, and
  `the_keyword_notices_speak_the_interface_language` deletes a real two-photo keyword under Arabic
  and requires the toast and the bell's painted history to be the catalogue's sentence.
  The culling receipts followed (hundred-and-forty-second entry): `Culling {n} photos` and
  `Hashing {n} previews` were already rows for the painted buttons, but the keyboard's own path —
  the `C` key, a palette jump into Similar, and the cull screen's small-window empty state — built
  them as English with Latin digits, so the same action read two ways depending on the door.
  `cull_notice`/`hashing_notice` are now the only wording and all five call sites use them, and
  `the_culling_notices_speak_the_interface_language` drives `open_cull` and `activate_view(Similar)`
  under Arabic and requires the toast and the bell's painted history to be the catalogue's sentence
  with its own digits.
  The selection receipts followed (hundred-and-forty-third entry): ⌘A's `Selected {total} photos` and
  Soft Focus' cut button's `Selected the {} softest` were `format!` literals, so an Arabic ⌘A read an
  English frame around Latin digits while the bottom bar beside it already said `{n} selected` from a
  row. `select_all_in_view` (the key's whole body) and `select_softest` (the cut's click) are now the
  only wording: `selected_notice` has one photo and several as two rows and `softest_notice` fills the
  cut's count through `format_count`, so an Arabic ⌘A reads `حُدّدت ٣ صور` and the cut reads
  `حُدّد أضعف ٢ صورة` where they read English with Latin digits.
  `the_selection_notices_speak_the_interface_language` drives both functions over a real three-photo
  library under Arabic and requires the toast and the bell's painted history to be the catalogue's
  sentence with its own digits, then asks Japanese for its own counter.
  The pass's receipts and a new collection followed (hundred-and-forty-fourth entry): Soft Focus'
  three endings — `Measured {n} photo(s)`, the same with its `{unjudged}` coda and
  `Sharpness pass stopped after {n} photo(s)` — and the creation receipt `Created {name}` plus the
  generated default name `Collection {n}` are rows and templates, every count through
  `format_count`; one `sharpness_notice` words all three endings and one
  `default_collection_name`/`collection_created_notice` pair words a new collection, so an Arabic
  library names its first collection `مجموعة ١` and its receipt reads Arabic with those digits
  instead of an English frame around Latin ones.
  `the_sharpness_and_collection_notices_speak_the_interface_language` runs a real two-photo pass and
  creates a real collection under Arabic and requires the digits.
  The folder rows and their menu followed (hundred-and-forty-fifth entry): the empty hint
  `No folders yet. Add one to index a shoot.`, the away count `{n} · away`, the mount tooltip's
  `Not mounted: {mount} is not there right now` and `Not mounted`, both pin labels, `Rescan` and
  `Remove from library` are rows and a template; `folder_row_count` decides the away branch (only
  `Some(false)` is evidence) and writes the reader's digits, and `folder_menu` is the one function
  the row's right-click paints, so the menu a test paints is the menu a person sees. An Arabic
  sidebar's unplugged drive reads `١٢ · غائب` where it read `12 · away`.
  `the_folder_rows_and_their_menu_speak_the_interface_language` paints the empty sidebar and the
  real menu under Arabic, and the volume test now calls the production decision instead of a copy
  of its match arms.
  The collection rows and their menu followed (hundred-and-forty-sixth entry): the batch
  `{n} collections` label, `Add to favourites`/`Remove from favourites`, `Rename…`, `Delete
  collection` and `Delete {n} collections`, the line that says what a ticked batch acts on
  (`{n} selected · ⌘-click to add, Shift-click for a run`), and the receipts a pin or a delete
  leaves (`Pinned to the top`, `Pinned {n} collections to the top`, `Unpinned`, `Unpinned {n}
  collections`, `Collection deleted — the photos stay in the library`, `{n} collections deleted —
  the photos stay in the library`) are rows and templates, every count through `format_count`, and
  `collection_menu` is the one function the row's right-click paints. An Arabic menu reads
  `٢ مجموعات` above `حذف ٢ مجموعات`, and the batch line keeps its shortcuts in the reader's digits.
  `the_collection_rows_and_their_menu_speak_the_interface_language` paints the real two-row and
  one-row menus and the real section under Arabic, and the helpers pin every English shape.
  The photo and keyword context menus followed (hundred-and-forty-seventh entry): a photo cell's
  `Export…`, `Show in folder`, `Open in default app` and `Add to Collection`, its empty picker
  `No collections yet`, and a keyword row's `Rename or merge…` and `Delete everywhere`, with their
  hover sentences and the keyword aliases hover, are rows and one template. `photo_menu`,
  `add_to_collection_menu` and `keyword_menu` are the functions the two right-clicks paint, and each
  writes into an actions struct, so painting cannot export, open or delete. An Arabic photo menu reads
  `إظهار في المجلد` beside `أضف إلى مجموعة`, and a keyword menu reads `احذف في كل مكان`.
  `the_photo_and_keyword_menus_speak_the_interface_language` paints the real menus and the empty
  picker under English and Arabic and requires no English row to survive.
  The Settings switches followed (hundred-and-forty-eighth entry): `Reduced motion` in the Appearance
  menu, and `Allow downloading models (network)` and `Check for updates (network)` in the AI and
  updates sections, are rows in all six languages; `appearance_motion_row` is the function the menu
  paints, so the switch a test paints is the switch a person sees. An Arabic Settings reads
  `الحركة المخفّفة`, `السماح بتنزيل النماذج (شبكة)` and `التحقق من التحديثات (شبكة)`, and
  `the_settings_checkboxes_speak_the_interface_language` paints the real dialog and the row under
  English and Arabic, requiring no English label to survive either.
  The empty states followed (hundred-and-forty-ninth entry): the Sync & devices line for a library
  with no paired device and the keyword packs row's `No packs installed.` are rows, so an Arabic
  Settings reads `لا توجد أجهزة مقترنة بعد؛ يبدأ الاقتران من الرمز أعلاه.` where it read English, and
  `the_empty_states_speak_the_interface_language` paints both real sections under English and Arabic.
  The Sync & devices section followed (hundred-and-fiftieth entry): `Serving on 127.0.0.1:{port}`
  and `Pairing code  {code}` are templates whose port and code go in as LTR isolates (the digits a
  phone types back), and `The code lives ten minutes; a fresh one is printed here when it does.`,
  `Starting the server…`, `The library is not being served.`, the loopback sentence, the
  `--bind lan` sentence and the section's four hover names are rows in all six languages — so an
  Arabic Settings names the port and the live code inside an Arabic sentence where it read English.
  `the_sync_section_speaks_the_interface_language` paints the real section in its running, starting
  and stopped states under English and Arabic.
  The Settings tree's hover names followed (hundred-and-fifty-first entry): the shortcut row's
  `Every binding, searchable`, the backup and restore buttons' two sentences, the shortcut editor's,
  the suggestion pass's and the model stop and remove names are seven `tl!` rows in all six
  languages, so an Arabic Settings explains each control in Arabic.
  `the_settings_tree_hovers_speak_the_interface_language` reads `shell.rs` back to prove each call
  site routes through `tl!` — a hover never paints, so a literal there is invisible to any frame —
  then requires the Arabic row for all seven through `i18n::tr`.
  The phone link's hover names followed (hundred-and-fifty-second entry): `send_section`'s nine
  `on_hover_text` literals are `tl!` rows in all six languages — the forget button's two states, the
  connection test, the pair button, the stop button and the send button's four branch sentences — so
  an Arabic phone link explains pairing, the run and its own stop in Arabic. The send button's four
  names were one `hover` variable holding a literal, which a source audit cannot read as a route;
  each branch now calls `on_hover_text(tl!(…))` itself.
  `the_phone_links_hovers_speak_the_interface_language` reads `shell.rs` back and requires all nine
  sites to route, then requires English to answer each key unchanged and Arabic all nine rows.
  The top bar's mark and export control followed (hundred-and-fifty-third entry): the app mark's
  `Sortlens`, the enabled button's `Export the selection…` and its disabled `Select a photo to
  export` are `tl!` rows in all six languages, so an Arabic top bar names the product and explains
  the export in Arabic. `Sortlens` is a name, so its six rows are that name: the row is the proof a
  translator was handed it, not a respelling. The catalogue audit now asks whether the row exists
  rather than whether it differs from the English, which is what lets a name carry a row at all.
  `the_app_mark_and_export_hovers_speak_the_interface_language` reads `shell.rs` back, requires all
  three sites to route, then English unchanged and the Arabic rows.
  The cull screen's help and fit names followed (hundred-and-fifty-fourth entry): `Every shortcut in
  this mode  ?` and `Fit the photograph to the window, or show it at 1:1  Z` are `tl!` rows in all
  six languages, so an Arabic cull screen explains its `?` and its zoom chip in Arabic. The key cap
  at the end of each name stays ASCII — a key is what a person presses, whatever language the
  sentence around it is written in — which is the same rule the Detail view's `Fit  Z` row follows.
  `the_cull_s_hover_names_speak_the_interface_language` reads `shell.rs` back, requires both sites
  to route, then English unchanged and the Arabic rows.
  The destination strip and the keyword order toggle followed (hundred-and-fifty-fifth entry): the
  bottom bar's `Every destination. The row returns when the window is wide enough.` and the Keywords
  heading's two `Switch between most used and A–Z` sites — one per layout branch — are `tl!` rows
  in all six languages, so an Arabic window explains its view menu and its order toggle in Arabic.
  `A–Z` stays the order's own name the way `most used` does, so each catalogue names its own
  alphabet inside the sentence that says what the toggle switches between.
  `the_destination_strip_and_keyword_order_hovers_speak_the_interface_language` reads `shell.rs`
  back, requires all three sites to route — counting the toggle's two outside the test module, so
  one branch cannot stay a literal — then English unchanged and the Arabic rows.
  The keyword packs empty state followed (hundred-and-fifty-sixth entry): both lines a library with
  no pack file shows — `No packs installed.` and `Put a .json pack in the library's packs folder;
  Organise › Keyword Packs lists where.` — are `tl!` rows in all six languages, so an Arabic
  Settings tells the reader where to put a pack in Arabic. The menu path inside the second row stays
  ASCII in every catalogue, because the menus themselves are painted from their own English labels:
  a translated path would point at words no screen shows.
  `the_keyword_packs_empty_state_speaks_the_interface_language` reads `shell.rs` back, requires both
  labels to be `RichText::new(tl!(…))` with no bare-literal twin, then English unchanged and the
  Arabic rows.
  The model and update panels followed (hundred-and-fifty-seventh entry): Settings → AI models'
  digest sentence, its `Stop`/`Install`/`Remove` buttons, `Download from the pinned release ·
  {summary}`, the `Removed · {size} reclaimed` receipt and the store note are rows and templates
  in all six languages, as are Settings → Updates' one-request sentence, `Check now`,
  `Checking…` and `Update check failed: {error}`. The values inside them — the model row's own
  name and summary, the formatted size and the engine's error — stay as their owners worded them.
  `the_model_and_update_settings_speak_the_interface_language` reads `shell.rs` back, requires
  every one of the ten sites to route with no bare-literal or bare-`format!` twin, then English
  unchanged and the Arabic rows.
  The inspector's keyword editor followed (hundred-and-fifty-eighth entry): the Tags tab's `Keywords`
  title, its `No keywords yet.` empty line, the field's `Add keyword` hint, the `Add` button, the
  `Used elsewhere` group and the right panel's `Keywords and collections for the selection appear
  here.` are `tl!` rows in all six languages, so an Arabic inspector types, sees and groups keywords
  in Arabic. `Keywords` and `Add` reuse rows the sidebar and the shortcut editor already own.
  `the_inspector_keyword_editor_speaks_the_interface_language` reads `shell.rs` back, requires each
  of the six sites to route with no bare-literal twin, then English unchanged and the Arabic rows.
  The chip's hover was still the crate's sentence at that point; the hundred-and-sixty-fifth entry
  routed it, with the chip's own source word, below.
  The keyword section's hint and the Collections hint followed (hundred-and-fifty-ninth entry): the
  filter strip's `Select a photo, press K and type a keyword.` and `Collect photos into named sets
  without moving them.` are `tl!` rows in all six languages, so the only words beside those two
  empty lists are the reader's.
  `the_filter_strip_and_collections_hints_speak_the_interface_language` reads `shell.rs` back,
  requires both sites to route with no bare-literal twin, then English unchanged and the Arabic rows.
  The folder tree's `Up one level` and the scan row's `Cancel` followed (hundred-and-sixtieth entry):
  the tree is the only way back up a library's subfolders and the Activity tab's scan row the only way
  to stop an index pass from the shell, so both are `tl!` rows — `Cancel` reuses the row the dialogs
  already own and `Up one level` is new in each of the six catalogues.
  `the_folder_tree_and_scan_row_buttons_speak_the_interface_language` reads `shell.rs` back, requires
  both buttons to route with no bare-literal twin (the scan row's route carries its own `.size(10.5)`,
  because a dozen dialogs also say `Cancel`), then English unchanged and the Arabic rows.
  The insights breakdown's empty line and the map style menu's online group followed
  (hundred-and-sixty-first entry): `Nothing recorded yet` and the menu heading `OpenFreeMap ·
  online` are `tl!` rows, so a list with nothing in it and the one word that says the upper group
  of styles leaves this machine are the reader's language. The chip's own `OpenFreeMap · ` prefix
  and the menu's `Offline map` heading were already rows, and the product's name stays the same in
  every catalogue. `the_insights_breakdown_and_map_style_menu_speak_the_interface_language` reads
  `shell.rs` back, requires both labels to route with no bare-literal twin, then English unchanged
  and the Arabic rows.
  Settings' sidecar and backup notes and the Suggest keywords button followed
  (hundred-and-sixty-second entry): the sentence under the sidecar switch, the sentence under the
  backup buttons and `Suggest keywords for the library…` are `tl!` rows, so the one place that says
  what a sidecar holds, the one that says a backup is not a copy of the photos and the button that
  starts the suggestion flow are the reader's language.
  `the_settings_notes_and_suggest_keywords_button_speak_the_interface_language` reads `shell.rs`
  back, requires all three to route with no bare-literal twin, then English unchanged and the
  Arabic rows.
  The phone link's pair, sending and remove sentences followed (hundred-and-sixty-third entry): the
  address instruction, `Paired with {host}:{port}`, `Testing {host}:{port}…`, both sending progress
  lines and the note under the remove switch are rows and `fmt` templates, so every step of a
  pairing and a run reads in the reader's language and the run's place writes the language's own
  digits. `Testing {host}:{port}…` reuses the row the phone's own sentence already had; the other
  five are new rows in each of the six catalogues.
  `the_phone_links_pair_and_sending_lines_speak_the_interface_language` reads `shell.rs` back,
  requires all six sites to route with no bare-literal or bare-`format!` twin, then renders each
  template to hold the English a person reads today, then English unchanged and the Arabic rows.
  The phone link's Send button followed (hundred-and-sixty-fourth entry): `Send the selection
  ({count})` is one `fmt` template whose value is `i18n::count` of the selection, so the button
  counts in the reader's own digits instead of joining a routed sentence to a bare `format!`
  number. `the_send_button_counts_the_selection_in_the_interface_language` reads `shell.rs` back,
  requires the template and rejects the old `format!` twin, then English unchanged, and Arabic's
  row with `٢` where English writes `2`.
  The keyword source's word, its hover and the chip's remove suffix followed (hundred-and-sixty-fifth
  entry): `sortlens-core` gained `TagSource::EVERY` — the three recorded sources plus the derived
  `Unrecorded`, in the order the filter cycles them — so the chip, the filter and the catalogue
  guard walk one list instead of each caller's `chain`. `tag_source_word` and
  `tag_source_explanation` key the catalogue with the crate's own `label()`/`explanation()`, the
  chip's `{tag} · {source}  ×` and the hover's `{explanation} · click to remove` are `fmt`
  templates, and the filter chip's `{source} keywords` passes the routed word rather than the
  crate's English label. Ten new rows per catalogue.
  `the_keyword_sources_word_and_hover_speak_the_interface_language` reads `shell.rs` back, requires
  both helpers and rejects the four old paint sites, holds the English chip and hover byte for byte,
  then checks every language answers a row for every `TagSource::EVERY` label and explanation — keys
  the source-reading audit cannot see — and that Arabic writes the word, the explanation and the
  remove suffix in Arabic.
  The command palette's rows followed (hundred-and-sixty-sixth entry): the ⌘K list's label and the
  group heading above it are registry values (`crates/engine/src/command.rs`), painted through
  `tl!(spec.label)` and `tl!(spec.group.label())`, so the table stays one English list and the
  catalogue answers it at paint time — an Arabic palette reads `صور مشابهة` under `التنظيم` where it
  read English. Sixteen new rows per catalogue carried the palette's own set (`Soft Focus`,
  `Start Cull` and `Export Picks…` already had theirs from the canvas and the sidebar).
  `the_command_palettes_rows_speak_the_interface_language` reads `shell.rs` back for both routes
  and rejects each bare twin, then walks `PaletteCommand::ALL` through `Registry::v0()` in all six
  catalogues — a label looked up at paint time is invisible to the source-reading audit — and holds
  English unchanged and Arabic's `بدء الفرز`, `التنظيم` and `إنهاء Sortlens`.
  **Still open in this row.** The hundred-and-fifty-seventh entry swept the sources rather than the
  audit's old list and found that the paragraph here used to claim more than was true: the literal
  list the audit kept was empty, but `shell.rs` still paints prose a reader meets in English. The
  sweep's remaining family:
  - the shortcut editor's command names (`crates/ui/src/keymap.rs`): the hundred-and-sixty-sixth
    entry assumed the `Bindable` labels come from the registry. They do not. `catalog()` hands the
    dialog the table's own action, the dialog looks every command label up through
    `CatalogText::command` (`I18N.t(lang, b.label)`), and the window title and the set-format label
    are keys its own `Text::ui` lookup answers, so a Japanese editor paints translated rows today.
    The seven registry names (`New Collection…`, `Pick or Reject`, `Set Rating`, `Colour Label`,
    `Add Keyword…`, `Apply Last Keyword`, `Cull Decision`) belong to the CLI's `shortcuts` verb, a
    terminal listing; nothing in `crates/ui` paints them, and the editor's two flag rows must stay
    distinct ("Flag as picked" / "Flag as rejected") where the registry has one label for both.
    `every_keymap_word_answers_every_catalogue` (hundred-and-sixty-seventh entry) now walks every
    table action and section, and every row the editor builds, against the six catalogues — the
    keys the `tl!`-reading audit in `i18n.rs` cannot see.
  Symbols (`×`, `›`, `+`, `−`, `↔`), key caps (`?`), the product name, the map's credit line and
  assistive names stay deliberate exceptions. The row ticks only when every family above is a
  catalogue row or a recorded exception. No named family is left: the next slice is the
  whole-source sweep that can tick the row, one painted surface at a time.
  The whole-source sweep that can tick the row started (hundred-and-sixty-eighth entry) with the
  canvas header's own lines: `Indexing · {files} files · {folders} folders` (the grid's scan
  progress), `Scanning · {files} files` (the folder tree's, and the Activity tab's, scan row) and
  `Rate {stars}★ — the same star again clears it` (the star row's hover) are `fmt` templates, and
  the counts are still `format_count`, so a Japanese canvas reads `インデックス作成中 · 12 ファイル · 3 フォルダー`
  and an Arabic one `جارٍ الفهرسة · ١٢ ملفًا · ٣ مجلدًا`. Three new rows per catalogue.
  `the_progress_lines_and_the_rating_hover_speak_the_interface_language` reads `shell.rs` back,
  requires each template and rejects the bare `format!` over the same sentence, then holds the
  English byte for byte and Arabic's own digits.
  The appearance and grid words followed (hundred-and-sixty-ninth entry): the four hovers
  (`Appearance: {theme} — click to cycle, right-click for every theme and reduced motion`,
  `Thumbnail size: {size}`, `Grid density: {size}`, `Grid layout: {layout}`), the button's spoken
  name `Appearance, {theme}` and the Settings slider's assistive `Thumbnail size` are `fmt`
  templates and a row, and `theme_word`/`density_word`/`layout_word` key the catalogue with
  `ThemeKind`/`Density`/`GridMode`'s own English labels, so the Appearance button, its spoken name,
  its context menu, the Settings radios and the two grid chips cannot name a preset, a density or a
  layout differently. `Charcoal`, `Midnight`, `Silver`, `High Contrast`, `Comfortable`, `Roomy`,
  `Square` and `Justified` are new rows in each of the six catalogues, beside the `Paper`, `Compact`
  and `Reduced motion` rows that were already there. Fourteen new rows per catalogue.
  `the_appearance_and_grid_words_speak_the_interface_language` reads `shell.rs` back — building its
  search patterns at run time, because the test lives in the file it reads — requires the six
  templates and rejects each bare `format!` twin, checks both routed paint sites, walks every
  `ThemeKind`, `Density` and `GridMode` value through all six catalogues (labels looked up at paint
  time are invisible to `i18n.rs`'s audit), then holds English byte for byte and Arabic's
  `منتصف الليل`, `واسع` and `مضبوط` with its two grid hovers. With the Settings radio reverted to
  `kind.label()` it fails with `left: 1, right: 2`.
  The Insights breakdown's remainder line followed (hundred-and-seventieth entry): the line under a
  breakdown is the template `{n} with no {noun}`, and the breakdown is handed the singular from the
  catalogue (`camera`, `lens`, `keyword`; `camera` already had a row) instead of making one by
  lowercasing the English heading and trimming its trailing `s` — a trick that leaves an Arabic,
  Japanese or Thai noun plural, because none of them marks a plural that way. The count goes through
  `format_count`, so an Arabic page reads `٣ بلا كاميرا` where it read `3 with no camera`, and
  English is the sentence the page always painted for a count under a thousand.
  `the_insights_remainder_line_speaks_the_interface_language` reads `shell.rs` back (its patterns
  are built at run time, because the test lives in the file it reads), requires the template, rejects
  the old `format!` twin and the `trim_end_matches('s')` stem, checks all three paint sites pass
  the catalogue's noun, walks the template and the three nouns through all six catalogues, then holds
  English's three renderings, Arabic's `٣ بلا كاميرا` and Japanese's `レンズのない項目が3件`. With
  the helper reverted to `format!("{extra} with no camera")` it fails with "the shell does not route
  the remainder line".
  The keyword-pack rows followed (hundred-and-seventy-first entry): a pack file that cannot be read
  paints `{file}: {problem}` and a readable pack paints `{n} keyword(s) · {licence}`, both through
  `i18n::fmt` — the path, the parser's reason and the licence stay values, and the count is
  `format_count`, so a Japanese row separates the file from its reason with a full-width colon (`：`)
  and an Arabic one writes `٣ كلمة مفتاحية · CC0-1.0` where it read `3 keyword(s) · CC0-1.0`.
  `the_keyword_pack_rows_speak_the_interface_language` reads `shell.rs` back (its patterns are built at
  run time, because the test lives in the file it reads), requires both templates, rejects both bare
  `format!` twins, asks for a row in each of the six catalogues, holds English byte for byte, and
  asserts Arabic's count and Japanese's `キーワード 12 件` and full-width colon. With
  `pack_summary_line` reverted to `format!` it fails with "the shell still formats the pack summary
  line in English".
  The two chart hovers followed (hundred-and-seventy-second entry): a column's tooltip is
  `{label} — {n} · {pct}%` — or `{label} — {n}` when nothing has a height — and a proportional row's is
  `{label}: {n} of {whole} ({pct}%)`. The label, the counts and the percentage are values, the words,
  the punctuation and the percent sign are the catalogue's, and the digits go through
  `format::count`/`format::decimal` — so an Arabic chart reads `يونيو — ٤ · ٥٠٪` where it read English,
  and Japanese writes its full-width colon in a column's hover. The rounding is `{:.0}`/`{:.1}`'s
  ties-to-even, so a chart's number does not move by a point just because it is routed, and English
  keeps the words it always painted.
  `the_chart_hovers_speak_the_interface_language` reads `charts.rs` back (its patterns are built at
  run time, because the test lives in the file it reads), requires the three templates, rejects both
  bare `format!` twins, checks both paint sites, walks the templates through the six catalogues, then
  holds English's four renderings, Arabic's `٣` and `١٥٫٨`, and Japanese's `画像：12 件中 3 件（25.0%）`.
  With the column arm reverted to `format!` it fails with "the columns still format their hover in
  English". The catalogue audit in `i18n.rs` reads `charts.rs` too now, so a template added there
  without a row fails without a second list to keep in step.

The widget sweep followed (hundred-and-seventy-third entry):
  `every_word_the_widgets_paint_is_a_catalogue_row` reads the crate's painted sources back, cuts their
  top-level `#[cfg(test)]` modules, and for every call in its list — `RichText::new`, `Button::new`,
  `ui.button`, `painter().text`, the hovers, the suffixes — takes the literal the call feeds the widget
  (bare, or inside a `format!`), strips the placeholders and holds every remaining word against the six
  catalogues; a word no catalogue answers fails naming the language and the word, and every entry in
  `NAMED_EXCEPTIONS` (today only the product's name, `Sortlens`) must still be painted or it fails as
  stale. It caught two English surfaces the routed-key audit could not see, both rows now: a job's
  elapsed time `{seconds}s` and the cull view's zoom badge `{zoom}× · Z to fit`, with both numbers
  through `format::decimal` — so a Japanese job reads `1.4秒` and an Arabic badge `٢٫٠× · Z للاحتواء`
  where they read `1.4s` and `2.0× · Z to fit`. **Proved to bite:** with the badge reverted to
  `format!("{:.1}× · Z to fit", …)` it fails naming that literal.
  The notice sink followed (hundred-and-seventy-fourth entry): a notice is not a paint call — its text
  goes straight into the bottom bar and the bell — so the widget sweep could not see it. Every raised
  notice is routed now: the `Undid`/`Redid` answers and their empty forms, rescan, apply, compare, the
  collection add, the sharpness pass and the swipe's `Kept`/`Rejected` are `tl!` rows, the keyword
  toasts on both tag paths became `tagged_notice`'s four `i18n::fmt` rows (the keyword and the count
  are placeholders, the count through `format_count`, so an Arabic toast writes `٣` where it wrote
  `3`), and `similar_groups_notice` owns the none/one/several answers. Sixteen new rows per catalogue.
  `every_notice_the_shell_raises_is_routed_through_the_catalogues` reads the painted sources back,
  cuts their `#[cfg(test)]` modules, and for every raised notice masks the parts a catalogue answers
  (`tl!`, `crate::i18n::fmt`) and fails on every literal still spelled by hand in a match arm, an
  `if`/`else` or a `format!`; it asserts it found more than forty calls so a broken reader cannot pass
  silently, and holds Japanese's four tag/group renderings and English byte for byte. **Proved to
  bite:** with `Undid the last change` reverted to `state.notice("Undid the last change")` it fails
  naming that literal.
  The spoken sink followed (hundred-and-seventy-fifth entry): `crate::a11y`'s four spoken sentences —
  the decision words, the cull status, the decision line and `describe_photo`'s facts — are
  `tl!`/`fmt` rows, the counts go through `format::count` and the label's colour through the
  sidebar's own `colour_word`, so an Arabic screen reader hears `صورة ٣ من ١٢، منتقاة` and
  `٤ نجوم` where it heard English. Fourteen rows per catalogue; the catalogue audit reads
  `a11y.rs` now, and `the_spoken_sentences_speak_the_interface_language` reads the painted half
  back and holds English byte for byte, Arabic's digits and Japanese's word order — **proved to
  bite:** with `picked` reverted to a bare literal it fails naming that row.
  The Places refusal followed (hundred-and-seventy-sixth entry): `TileError`'s eight faults are
  worded from their own variants through `fmt`, the path, the parser's reason and `ATTRIBUTION_FILE`
  the values a language places inside its own sentence, and English is byte-identical to the crate's
  own sentence so the screen does not reword. **Proved to bite:** with the paint site back on
  `error.message()` the Arabic frame paints `could not read …`.
  The host app's own words in `apps/sortlens` are routed too — the desktop's pick, move and export
  notices, the library, backup and sync notices, the suggestion pass through remove-root, and the
  server supervision's refusals — with the host's own listing test, so what the shell sweeps do not
  read is that crate's notices and its listing is what holds them. The Places click notice
  (`places::selection_notice`) was the last painted English family named here: it is two catalogue
  templates now (hundred-and-seventy-seventh entry), the count and the coordinate placeholders in the
  reader's digits, English byte for byte. **Proved to bite:** with the function back on its two
  `format!` literals the Arabic frame paints `Selected 3 photo(s) at …`.
  The whole-source audit that closes the row is `every_painted_literal_in_the_shell_and_the_host_comes_from_the_catalogues`
  (hundred-and-seventy-eighth entry). It walks `crates/ui/src` and `apps/sortlens/src` from disk —
  so a file that lands later is read the day it lands, which the fixed lists in `shell.rs` could not
  promise — cuts each file's `#[cfg(test)]` modules, and holds three sinks: the literal a paint call
  hands a widget (a bare one, and every `format!` inside the call), the literal a notice still spells
  once its `tl!`/`fmt`/`tr` spans are masked, and the title or filter name a native dialog is given.
  Every literal left must be an `EXCEPTIONS` entry (the product's name, checked for staleness) or the
  audit fails naming the file and the sentence — a literal that happens to equal a catalogue key is
  still English, because nothing asked the catalogue for it. It reads 1,300-odd call sites and asserts
  a floor, so a broken reader fails instead of passing quietly. **Proved to bite twice:** with the icon
  button's `on_hover_text` handed a literal — a file none of the earlier sweeps named — it fails with
  `Collapse the sidebar`; with the host's `Pick a photo first` put back as a bare literal it fails on
  `apps/sortlens/src/main.rs`. What the row still excludes is the map's assistive name (spoken, not
  painted) and the one shape no text sweep reads, a literal moved into a binding first — the trees hold
  none of those outside tests.
- [x] Localised numbers/dates (B) — SL-L08 — **done 2026-11-25** (Phase 4 item 2e): `crates/ui/src/format.rs`
  writes the shell's counts, file sizes and dates the way the interface language writes them — English
  keeps its Latin digits, thin-space grouping and ISO date exactly, Japanese groups with commas and
  writes `2026/10/03 04:00`, Arabic writes Arabic-Indic digits with `٬` grouping and `٫` decimal, and
  dates day-first (`٠٣/١٠/٢٠٢٦ ٠٤:٠٠`). The style table is held to the picker by a test, so a language
  added without its numbers and dates fails rather than painting English shapes. The formatting region
  is the interface language, not the operating system: another machine's regional settings cannot move
  a committed scene.
- [x] `craft-keymap` editor + import/export (B) — SL-I09 — **done 2026-11-24**, see Phase 4 item 1: the
  rebindable catalog is the single-chord command rows of `crates/ui/src/keymap.rs`'s own table (the two
  flag rows are one command with two parameterised refs), Settings → Shortcuts opens craft-keymap's dialog
  over it, overrides live in settings as named sets, and the palette and the `?` overlay paint the current
  chords, so a rebind cannot leave the help lying
- [x] Diagnostics bundle: `Engine::diagnostics` writes plain text with versions, library counts, the
  read-only health check, packs, the last 25 changes and the root list, with **every absolute path
  replaced** by `<library>`, `<root-N>` or `<home>` (longest match first, so a root under the library is
  not half-replaced); `diagnostics [--out FILE]` in the CLI, `app.diagnostics` for MCP, a golden, and an
  end-to-end test that reads the output *before* normalisation and fails if either path leaks (E)
  — SL-I14

### Re-opened from M9

`sortlens-server` (token auth, pairing, upload resume — SL-J01/J03/J04) and remote collection create and
rescan (SL-J06/J08) shipped 2026-11-24, proved by the two-process loopback integration harness the old
table's blocker asked for; the device protocol (SL-J02's engine and protocol halves plus
SL-J05's client-side ack) shipped 2026-11-24, leaving the native phone app as the remaining half of
Phase 4 item 3.
`docs/ARCHITECTURE.md` §10 keeps the design; the command registry is already the API.

**Demo:** an agent runs a full cull and report through MCP in CI; a script reads every verb's answer with
`--json`; `sortlens-cli diagnostics` produces a bundle a maintainer can read without knowing where the
photos live; the UI renders correctly in Arabic and Japanese.

---

## M10 — Release · 2.0 w · all tracks

**State:** the version contract, `--version`, the release workflow, the packaging notes, the measurements,
the icon, the attribution gate and the first half of the accessibility audit are in. Signing, installers,
the emitted accessibility tree, the operating system's own reduced-motion preference, theme import and the tag
are not — each named with its unblocker in the table at the end of this milestone. The `.icns`/`.ico` files
shipped in Phase 4 item 2a (`cargo xtask icons`), the High-Contrast preset in item 2b, and the opt-in
`craft-update` toggle in item 2c.

- [x] Accessibility audit, part 1 — **names**: every custom-painted clickable region in the shell (grid
  cell, detail preview, lookahead strip, cull strip, similar clusters, memory cards, sidebar rows) now
  registers a `WidgetInfo` with a description from `a11y::describe_photo`, and the row carries its label
  and count; `cargo xtask a11y` fails when a function makes a region clickable without naming it, proved
  to bite by deleting one registration (B) — SL-L01
- [x] Application icon: one drawing in `crates/icon` (code, not a dropped-in binary) rendered two ways —
  the window icon as RGBA through a build script, and `assets/icon.svg` as the committed, human-viewable
  copy — with the SVG held to the drawing by a test that fails when either changes and rewrites it only
  under `SORTLENS_UPDATE_ICON=1`; the app now sets `with_icon`, which it previously did not do at all, so
  the SVG existed and nothing loaded it. Proved to bite by appending a line to the SVG. The packaging
  files (`.icns`/`.ico`) have since shipped through `cargo xtask icons` (Phase 4 item 2a); the rest of
  the brand pass (marketing assets) and the installer work that consumes them remain in the table
  below, because a plausible-looking icon in a window is not a brand (B) — SL-I11
- [x] One version, declared once: `cargo xtask version` fails when a crate declares its own version or
  stops inheriting the workspace one, and `sortlens-cli --version` answers without opening (or creating)
  a library — both proved to bite, the second by a test that asserts the folder is still absent (E)
- [x] Release workflow `.github/workflows/release.yml`: verify, build the two binaries for macOS/Linux/
  Windows, compute the checksums in one place from the uploaded files, attach them — **written but never
  run**; no tag exists yet, and the file says so
- [x] `docs/RELEASE.md`: the single-version rule, the artefact list, the steps to cut a release, the
  checksum story and what this version deliberately does not have (E)
- [x] Benchmarks recorded in `docs/PERF.md`, from `cargo xtask perf` on a named machine, including the
  snapshot defect they exposed and the budgets that cannot be measured here (see M2's row) (E)
- [x] `docs/ATTRIBUTION.md` complete and **enforced**: `cargo xtask attribution` (in `ci`) fails when a
  linked crate is unattributed, when a declared-but-unlinked crate is not listed as such, when a table
  names a dependency that no longer exists, when an embedded font family is missing, or when the
  "no model weights, corpora or datasets" statement is deleted — proved to bite both ways (a fake
  `serde_yaml` dependency, and a deleted font row) (E)

### Deliberately absent from M10

Rows that need something this repository genuinely does not have (an identity, a toolchain, a screen reader, a
person's decision). Anything buildable lives in "Completion phases" below instead. The packaging icons
(`.icns`/`.ico`) shipped in Phase 4 item 2a; the opt-in update check shipped in item 2c.

| Not built | Because | What would unblock it |
| --- | --- | --- |
| Signed and notarised macOS builds (SL-I12) | notarisation needs an Apple Developer identity and a CI secret; a workflow that pretends to sign would produce a bundle Gatekeeper rejects | an identity, `APPLE_ID`/`TEAM_ID`/app-specific password in CI secrets, and a release run to test against |
| Windows MSI and Linux AppImage/Flatpak | each needs its own toolchain (`cargo-wix`, `linuxdeploy`, Flatpak manifests and a runtime) and, for MSI, a code-signing certificate | those toolchains in the release workflow and a signing certificate |
| Theme import via `craft-ext-core` palettes (SL-I06) | importing someone else's palette means committing its colours and its licence; no palette has been chosen, and inventing one is not an import | a chosen palette with a licence that permits redistribution |
| The emitted accessibility tree (SL-L01..L05 part 2) | the names and roles are set and checked (`cargo xtask a11y`), but this egui version has no public way to read the tree back and `Context::has_accesskit_node` answers `true` even for an unnamed area, so a headless test would assert nothing; focus order and traps need a real client | a screen reader — VoiceOver, Orca or NVDA — on a machine with a desktop session, and a person to listen |
| The operating system's reduced-motion preference (SL-L06 part 2) | the reduced-motion *toggle* exists (`appearance.motion`) and the animation honours it, but the OS preference itself is a platform signal egui does not expose across platforms | a per-platform "reduce motion" query, or a future egui accessor |
| Release notes and a 1.0 tag | a tag is the repository owner's act, and notes for a version that no one has installed yet would describe intentions rather than a release | the owner tagging, and feedback from a run of the artefacts |

**Demo:** install from each artifact on a clean machine; first-run wizard; a11y tree has zero
unnamed controls; every budget in `FEATURES.md` §M passes.

---

## Completion phases

Re-opened by the owner's course correction (`docs/sortlens_agent_completion_directive.md`). **M0–M10 are not
"done" while any row below is open.** One vertical slice per commit; every slice lands with a test that fails
when the behaviour is absent, ticks its row here, and updates `CHECKPOINT.md` in the same commit. Gates per
commit: `cargo xtask ci`, `snapshot`, `deny`, and `mobile` when `crates/core`, `crates/ui` or phone-facing
crates change.

Owner sign-offs (Phase 0): user-initiated, opt-in network calls for `model.install`, `craft-update` and the
consent-gated OpenFreeMap online map (map area, style name and network address only) — `crates/ai` stays offline
with its `no_network` test; real permissively licensed (MIT / Apache-2.0 / public domain) model weights and
offline map data, or an opt-in downloader for them, attributed in `docs/ATTRIBUTION.md`; licence
`MIT OR Apache-2.0`.

### Phase 0 — Re-scope blockers and fix stale docs

- [x] Re-open the deferred core features as tracked rows (this section) and stop the M8/M9/M10 "Deliberately
  absent" tables hiding buildable work
- [x] `docs/RELEASE.md` no longer claims there are no HEIC thumbnails or no map; it lists the real gaps with their phase
- [x] Workspace dependency audit: 13 unlinked pins with no planned consumer pruned from `Cargo.toml`
  (`craft-flags`, `craft-fonts-build`, `craft-menu`, `craft-quit`, `craft-dialogs`, `craft-gainmap`,
  `craft-sniff`, `craft-zip`, `craft-crs`, `craft-webp`, `craft-ipc`, `chrono`, `log`); six kept with a named
  phase (`craft-video` P1, `craft-atomic` and `rayon` P2, `craft-keymap`, `craft-update`, `craft-i18n`
  P4); four linked crates (`craft-heif`, `craft-media`, `craft-jsonrpc`,
  `craft-mcp`) moved to the "Linked today" table, where they belonged

### Phase 1 — Core engine and media gaps (M1–M3 / M8)

- [x] 1. Video poster frames (SL-B11 part 2): first sync sample via `craft-video` (`h264-decode`/`hevc-decode`),
  `ColorTags`-aware YUV→RGB, cached through `sortlens-thumbs`, drawn in grid cells, detail and the cull stage;
  muxed-fixture round-trip test (C) — shipped 2026-11-22, see the M2 row above
- [x] 2. Stale-revision rejection (SL-D11): `Error::StaleRevision` on conflicting mutations in
  `sortlens-catalog`/`sortlens-engine`, plus the stale-revision and badge-contrast tests that close M3's test row (A)
  — shipped 2026-11-23, see the M3 rows above
- [x] 3. `Recently Added` (SL-A14 part 2): an `added` timestamp on `Photo` with a backwards-compatible snapshot
  migration (never approximated from `mtime`), last 30 days, in catalog, engine and sidebar (A,B)
  — shipped 2026-11-23, see the M1 "Sources, part 2" row above
- [x] 4. PNG export (SL-B24): a licence-approved encoder (`cargo xtask deny`) in `sortlens-export`, offered in the
  export dialog and the CLI (A)
  — shipped 2026-11-23, see the M8 row above

### Phase 2 — Real local AI tagging (M8)

- [x] 1. Pin real models: a CPU-friendly ONNX object detector (YOLO-family or RT-DETR) and a CLIP/MobileCLIP
  image + text pair, with real URLs, byte sizes, SHA-256 digests and licences in `Manifest::shipped()` and
  `docs/ATTRIBUTION.md` (D) — shipped 2026-11-23: YOLOS-tiny (Apache-2.0, 1×3×512×800, 100 queries × 92
  classes + boxes) and the CLIP ViT-B/32 int8 image + text pair (MIT, 224 px / 77 ids, 512-d embeddings);
  concretized and shape-stripped derivatives of the Xenova ONNX exports, each verified to load and run
  under `tract-onnx` 0.23.10 before pinning, hosted in the `models-v1` release
- [x] 2. Consent-gated downloader (SL-F02): `model.install`/`model.remove` in `sortlens-engine` (never in
  `sortlens-ai`), resumable, progress and cancel in Activity, SHA-256 via `sortlens-ai::store`, status in Settings → AI (D,A)
  — shipped 2026-11-23: `crates/engine/src/models.rs` streams into `<library>/models/<digest>.<kind>.part`,
  resumes with `Range: bytes=<len>-` (a server that ignores the range is answered by a restart), verifies the
  finished part against the manifest before renaming it under its digest name, and reads the renamed file back
  once more; `sortlens-ai` gains only incremental SHA-256 and the streaming file check, and its `no_network`
  test still holds (the fetcher — `ureq` over rustls — lives in the engine, desktop-only). Consent is an engine state the app persists in Settings → AI (`ai.download_consent`), and the
  `model.install` command refuses without it from every face: UI, CLI (`models`, `model-consent`,
  `model-install`, `model-remove`) and MCP. Progress and cancel sit in the Activity stack as a `Model` job.
- [x] 3. Pure-Rust inference with `tract-onnx` (SL-F03/F04) — both halves shipped 2026-11-23; see 3a and 3b:
  - [x] 3a. The runtime and the detector path: `crates/ai/src/infer.rs` (desktop-only, offline;
    contract-checked loading, softmax over the YOLOS logits, the COCO-91 label map shipped with the
    slice, NMS through `detect::suppress`), wired into the engine's suggestion pass and the
    single-photo panel over 384 px previews, merged with hints and packs by `suggest::merge` (D)
    — shipped 2026-11-23, see the twenty-seventh entry; the CLIP image + text pair is loaded and
    contract-tested in the same runtime, and the synthetic-model test fixtures live in
    `sortlens-testkit::onnx`
  - [x] 3b. Per-pack text embeddings cached at install (CLIP BPE tokenisation of each pack's
    keywords) and image embeddings on the low-priority pool, matched against the packs and fed
    through `suggest::merge` (D)
    — shipped 2026-11-23, see the twenty-eighth entry: `crates/ai/src/tokenize.rs` runs the shipped
    upstream CLIP BPE vocabulary (`crates/ai/src/bpe_simple_vocab_16e6.txt.gz`, attributed in
    ATTRIBUTION.md); `crates/ai/src/text_cache.rs` keys each pack's keyword embeddings by the text
    model's digest and the pack file's content hash, and serves a fully cached pack without its
    text model; the engine's suggestion pass embeds a 224 px preview and proposes the pack
    keywords whose cached embedding clears `EMBED_MIN_COSINE` (0.25, set from the real pins' live
    numbers), through the same merge as every other source; the whole path was run once against
    the real downloaded pins (digests verified, tokeniser validated by the real text model's
    cosine ordering, a real cat photo ranking “a photo of a cat” first and the real detector
    answering `cat · 1.00` on it)
- [x] 4. Tag provenance (SL-D12): per-tag source `Manual`/`Ai`/`Xmp` in the catalog with a backwards-compatible
  snapshot migration, filterable in the UI and CLI (A,B) — shipped 2026-11-23, see the twenty-ninth entry:
  `sortlens_core::TagSource` (`manual`, `ai`, `xmp`, plus `unrecorded` for keywords that were in a library before
  sources were kept — the honest answer, not a guess of `manual`); `Photo::tag_sources` with
  `#[serde(default, skip_serializing_if)]`, so a snapshot written by an older build replays and rewrites exactly
  as it was, with no invented entries; a new additive `Op::TagSourced` committed in the same `Group` as the
  `Op::Tagged` it describes, so one ⌘Z takes the word and its origin together and the pre-existing 2-tuple op
  records still decode; `Engine::set_tag_from` (hand-typed is `Manual`, `accept_suggestion` is `Ai`, a sidecar
  review adopted at import is `Xmp`), with rename carrying the source to the new name and delete taking it away;
  `Filter::tag_source` answering "some keyword came from there" through `library.page`, the filter strip's
  Source chip in the window, `sortlens-cli list/page --source`, and the keyword chip printing its source
  (`cat · AI`) instead of hiding it in a tooltip

### Phase 3 — Adobe/ArtCraft UI/UX overhaul and a visual verification harness (M4–M6 surfaces)

- [x] 3A. `egui_kittest` screenshot suite behind `cargo xtask screenshots`: Empty Welcome, Library (Justified and
  Square), Cull, Detail, Compare, Similar, Places, Insights, each in Charcoal and Paper, with committed or
  cleanly emitted baselines (B) — shipped 2026-11-23: `crates/ui/tests/screenshots.rs` paints the real shell
  inside an `eframe::App` at 1440×900 (ppp 1.0) through the same egui fork, and 18 baselines lived under
  `crates/ui/tests/snapshots/` at that time (33 after the later Phase 3 slices), diffed by `egui_kittest` with the tolerance in `kittest.toml`. The harness is
  a `sortlens-ui` feature no app links (it needs a GPU; `cargo xtask ci` stays headless) and `--update` is the
  rewrite path. It found and this commit fixed two defects: the sort dropdown had no accessible name (the
  suite's AccessKit check fails an unnamed control) and the detail footer painted `←`/`→`, which no bundled
  font has, so a zero-config build showed tofu (the footer now says "left/right"). It also recorded three
  open visual defects named in 3B.6 below — all closed since, (a) through (h), the last of them (g) adding a
  narrowed `shortcuts-*` scene of its own
- [x] 3B.1 `Tokens` mapped onto `craft_ui::theme::WidgetPalette`; monochrome SVG icons across top bar, sidebar,
  filter strip, bottom bar and right panel (B) — shipped 2026-11-23: `Tokens::palette` is the one mapping and
  `apply` installs it through `WidgetPalette::apply_to` (the accent ring on the pressed state is the one
documented exception), tested per preset against what `apply` actually put in `Visuals`. The icon set is 34
project-owned SVGs in `assets/icons/`, embedded and tinted through `craft_ui::icons` + `egui_extras`' SVG
loader (a new workspace pin; `deny` and `attribution` all green). Wired into all five surfaces: the
sidebar's source/folder/keyword/collection rows, the filter strip's chips, every bottom-bar view tab, the
right panel's three tabs, and the top bar's Settings, panel toggle and Add Folder buttons. Four tests hold it
(`Icon::ALL` ↔ catalog ↔ folder, `currentColor` and stroke conventions, every glyph rasterised through the
real loader at 14 and 32 px, and an icon-only button's accessible name), plus a shell test that counts the
textured rectangles in the top bar, bottom bar and sidebar. All 18 baselines regenerated and read
- [x] 3B.2 Top bar: app mark, `Search photos or ⌘K`, a dual-mode command palette (commands with shortcuts, and
  photos), text buttons replaced by named, tooltipped icon buttons (Filter + badge, Import, Export, Activity, Help,
  Appearance, Settings); layout and density move to the canvas header; theme and motion behind one Appearance menu
  (B) — shipped 2026-11-23: the mark is `sortlens-icon`'s own geometry, the field switches to command mode on `⌘K`
  with rows grouped by the registry, `↑/↓`/`Enter`/`Esc` wired, and every row a `Ready` registry command (21 of
  them; a test resolves each and refuses a row that is planned, doubled or unknown). The Filter chip toggles the
  strip and paints the active count; Export opens the export dialog for the selection; Appearance cycles the theme
  and lists every preset plus reduced motion on right click; Help opens the shortcut overlay; density and layout
  are two glyphs beside the sort in the canvas header. Two glyphs joined the set for it (`funnel`, `export`, 36
  total), `Ctrl+K` is in the keymap overlay, and the new `palette-charcoal`/`palette-paper` baselines are its
  visual proof. Still not shipped, and now named in `docs/UX.md` §3 rather than implied: the app-mark library
  menu and view history.
- [x] 3B.3 Sidebar: `SOURCES` holds only photo scopes with icons and live counts; Library health, Changes and
  Shortcuts move to a utility strip (B) — shipped 2026-11-23: `SOURCES` is the six scopes a photograph can be
  *in* (`All Photos`, `Recently Added`, `Picks`, `Rated`, `Missing`, `Rejects`), each with a glyph and a live
  count computed by the question its own row would ask (`source_filter`/`source_count`, shared with the tests,
  so a row's number and the grid it opens cannot disagree). `Missing` is new and needed one real filter: the
  catalog gained `Filter::missing: Option<bool>` — a *narrowing* that outranks `include_missing`, because
  "everything, missing included" and "only what is missing" are different questions and the narrower one was
  asked deliberately. The four dialog rows (`Recently Deleted`, `Check Library`, `Recent Changes`, `Keyboard
  Shortcuts`) left the middle of the sidebar for a hairline-separated strip pinned to its foot, and each one
  *is* a `PaletteCommand`: the words and the shortcut come from the command registry and the click goes through
  the same `run` the `⌘K` palette uses, so a fifth row can only be added by naming a command that exists. The
  strip is given an exact height (`sidebar_foot_height`) rather than measured from its content, because a panel
  learns its content's height only after laying it out — the auto-sized version hung below its own clip rect on
  the first frame. The filter bar's `Missing` chip now reads active when either the chip or the scope is on, and
  clearing it leaves both. Tests: the scope's count over a library with a removed file, the catalog's
  narrowing-vs-widening precedence, and a geometric check that the foot's four glyphs are the last four in the
  column, nothing else is down there, and every sidebar glyph is inside the clip rect it was painted into. Two
  new baselines (`missing-charcoal`/`missing-paper`) show the scope on; all 20 existing ones were regenerated
  and read. Not shipped here, and named in `docs/UX.md` §4.1/§4.4: the per-row "filtered" marker, and the
  footer's storage summary and branding.
- [x] 3B.4 Bottom bar: icons on every view tab; `Detail`, `Compare` and `Soft Focus` as peer views with narrow-window
  collapse; centre annotation pill (5-star rating, Pick/Unflag/Reject, selection count); right-side density/size,
  zoom and `?` controls (B) — shipped 2026-11-23, see the thirty-fourth entry: `View::ALL` is nine destinations
  (Library, For You, Cull, Detail, Compare, Places, Similar, Soft Focus, Insights) and `View::is_detail` is the
  one answer to "is a photograph on screen rather than the grid" (`detail_open` is gone). `state.compare` is
  `Some` exactly while `View::Compare` is open, maintained by `activate_view`/`toggle_compare`, so a second pane
  cannot outlive the view drawing it. The row is measured from its labels and collapses to the current
  destination plus a menu on the icon set's own `chevron` (the bundled faces have no `▾`); the centre pill is
  five stars (the lit one clears), Pick/Unflag/Reject, the primary's keyword count and "N selected", calling the
  same `rate_selection`/`flag_selection` the number and letter keys call; the right side carries the three-step
  thumbnail slider in the grid, Fit/1:1 plus click-zoom in Detail/Compare, `?` and the reduced-motion indicator.
  `view.compare`, `view.softFocus` and `view.places` are `Ready` registry commands with `ShowView` effects (the
  Places row had still said `Planned("M5")`; `M` now opens the map), and the palette grew to 24 rows. Tests: the
  pill driven by real clicks on its painted glyphs, the collapse threshold plus the menu holding every
  destination, the peer-view invariant and Compare's refusal, click-zoom, a registry/effect audit, and the size
  control's snapping. Three new baselines (`soft-focus-charcoal`/`-paper`, and `narrow-charcoal` at 900 px for
  the collapsed row) and all 20 existing ones regenerated and read; the screenshot accessibility pass found the
  sharpness slider unnamed, which is fixed
- [x] 3B.5 Right panel: a `Suggestions` tab beside Details, Tags and Activity, and the far-edge iconic tool strip (B)
  — shipped 2026-11-23, see the thirty-fifth entry: `RightTab::ALL` is four (Details, Tags, Suggestions, Activity)
  and `right_tools` is a 30-point rail on the far right, painted whether the body is open or not, so switching
  tools never hides the panel and clicking the active tool is the one way to close it. The panel's own tab row is
  gone; a header names the active tool in words. The Suggestions tab groups proposals into three families
  (Objects / Scene / EXIF), prints each one's confidence, source and — when it does not cover the whole selection
  — how many photographs it applies to, and offers `+ keyword` per row plus `Accept all` per family. Accepting and
  dismissing are one undo for the whole selection: `Engine::accept_suggestions` writes every keyword and its `Ai`
  provenance in one `Op::Group`, and dismissal is a new `Op::SuggestionDismissed` on `Photo::dismissed_suggestions`,
  a real record with `suggest.dismiss` in the registry, an MCP example and a `dismiss` CLI verb, because a
  dismissal kept only on screen would last until the panel was reopened. The specimen that proves a dismissal
  outlives the panel: the catalog test reopens the library, undoes, redoes, and asserts a library that never
  dismissed anything writes no such field. Two new baselines (`suggestions-charcoal`/`-paper`) and all 25 existing
  ones regenerated and read; the fixture gained a keyword pack and two frames with real camera EXIF, because a
  fixture JPEG is silent and one family would not test a grouping
- [x] 3B.6 (a) Welcome bullets as proper icons — **shipped 2026-11-23 (part 1)**: the three promises start with
  `folder`, `history` and `reject` in one 16-point column (the typed `·` was a per-face speck), a shell test asserts
  exactly three 14-point textured glyphs in that column with each title beside its own glyph, and
  `welcome-charcoal`/`welcome-paper` were regenerated and read
- [x] 3B.6 (b) The filter strip's own controls — **shipped 2026-11-23 (part 2)**: the strip is not painted on an
  empty library (the catalog's total, not the filtered count, so a filter that hides every photo keeps the strip
  that clears it); the rating chip states its minimum in lit star glyphs instead of `3★ and up`, the colour chip
  paints the label's own swatch instead of a droplet, the flag chip wears the state's own glyph, and the keyword
  menu carries a chevron; the row wraps instead of pushing `Clear` past the canvas edge. Two `run_ui` tests and a
  `filters-charcoal`/`-paper` baseline pair at 1200 px, regenerated and read
- [x] 3B.6 (b') The canvas under a filter that hides every photograph — **shipped 2026-11-23 (part 3)**: the
  empty canvas is decided by a four-way `canvas_empty` whose gate splits the catalog's total from the filtered
  count, so a narrowed-to-nothing library paints "Nothing matches these filters", the library's own count and one
  `Clear filters` button (which clears the search text and forgets the folder scope, exactly what the header's
  `N active` badge counts) instead of "Welcome to Sortlens / Add Folder…". The same call fixed `Not now`: the old
  `unwrap_or(Welcome::Add)` painted the wizard again the frame after it was dismissed. A `run_ui` test drives both
  halves with a real press (a zero-result filter shows the card and its button restores the grid; an actually-empty
  catalog still paints the Welcome card and never claims a filter), a search-only query is covered too, and a
  `no-matches-charcoal`/`-paper` baseline pair at 1200 px was regenerated and read
- [x] 3B.6 (c) Places has geography out of the box — **shipped 2026-11-23 (part 4)**: `sortlens_geo::coastline`
  embeds `assets/coastline.txt`, the Natural Earth 1:110m coastline (public domain): 134 shorelines and 5,128
  points, rounded to 0.001° and split at the antimeridian, so a first-run library is a map rather than dots on a
  blank rectangle, with the credit line printed every frame the outline is drawn. `Coastline::parse` refuses and
  counts what it cannot use, and clamps only the six Antarctic points below Mercator's limit — a photograph beyond
  it is still refused, because a coastline is a drawing of land while a coordinate is a claim about a photograph.
  `screen_lines` projects once at zoom 0 and returns only the runs of consecutive segments that touch the viewport. A
  `tiles/` folder still wins, as does a `tiles.mbtiles` archive when no folder exists, and either replaces the outline
  rather than being drawn over it. `coastline::bounds_centre` and
  `coastline::fit_zoom` replace the fixed opening zoom: Places centres on the **middle of the photographs' spread**
  (the mean of Brighton and Lima is 1,400 km north of it, which pushed the northern dot towards the edge of its own
  fit) and opens at the deepest zoom that still shows every located photograph, which is the reported "opens at zoom
  5 with both clusters off screen". Seven geo tests and two shell tests (one new, one extended): the shipped file is a whole world with zero
  refusals and every projected point inside the world square; a walk across the antimeridian is two shores rather
  than a world-wide stripe; refusals are counted; only on-screen segments are returned; the fit shows Brighton and
  Sydney where zoom 5 showed neither; a chosen zoom is never overwritten; and the view paints two dots inside the
  map with the outline beneath them, and paints neither for the person's own tile folder or archive nor for a library
  with no location. `places-charcoal`/`-paper` regenerated and read
- [x] 3B.6 (d) The sidebar's sections scroll above the pinned foot — **shipped 2026-11-23 (part 5)**: at 620 px of
  height six scopes, two subfolders and twelve keyword rows are taller than the panel, and the rows used to keep
  laying themselves out past the hairline and paint over the four utility rows. Everything below the `Library`
  header now lives in one vertical `ScrollArea` sized to the room the foot left (`auto_shrink([false, false])`, so
  the bar appears only when the sections really need it), which makes the boundary a clip rather than luck and
  leaves the rows under the fold reachable by scrolling instead of lost. A headless test paints 1280×620 with
  twelve keywords: no keyword row is *visible* inside the foot's band (visibility is a rect intersected with its
  clip rect, so a clipped row does not count), the foot's own four labels are all readable there, the test refuses
  to pass if the content happens to fit, and a wheel event brings a below-the-fold keyword up while
  `Recently Deleted` does not move a point. `short-sidebar-charcoal`/`-paper` at 1280×620 added; `filters-*` and
  `no-matches-*` regenerated and read — their only change is that the `+ New collection` row, which used to sit on
  the hairline, is now clipped above it. `docs/UX.md` §4.4 updated: the sections scroll, they are still not
  collapsible or reorderable — **revisited 2026-11-26 (eighty-second)**: that bottom edge was legal and wrong.
  It ends wherever the pinned foot leaves room, and that is not a row boundary, so the keyword row under `sea`
  was painted as the top half of its own text. `whole_row` now asks every row and every section heading whether
  it lies wholly inside the clip it is about to paint into; one that does not is skipped — its space is still
  claimed, so the sections keep their extent and a wheel still reaches it — and a skipped row is not clickable,
  because a sliver of a row is a target nobody aimed at. The new test paints the library at 1440×900 and asserts
  every painted sidebar text is *contained* in its clip, at rest and after a scroll; it refuses to pass on a
  window tall enough for every row, and it fails on the old paint (at rest `COLLECTIONS`, after a scroll
  `QUICK ACTIONS`). 40 reference frames repainted, and every one's changed-pixel box lies inside a single row's
  band of the sections' column (`18,706–244,709` at 1440×900, mirrored to `1195,706–1419,709` in the RTL pair).
- [x] 3B.6 (e) The canvas header keeps its name whole on a narrow canvas — **shipped 2026-11-23 (part 7)**: the
  header was a plain `horizontal`, so the right block was handed the width the left block left over and, when that
  number ran small, was laid out from a cursor already past the right edge — at 900 px with both docks open the
  title was painted underneath the sort combo (287..335 under 283.5..348.5) and the count underneath the scope
  chip. It is now one `egui::containers::Sides` row with `shrink_left()`: the controls are measured first and the
  words take the room that is actually left over, so an overlap is not a width-specific slip waiting to happen.
  The row degrades by measurement rather than by luck — the count is measured against the room beside the name and
  steps aside when it will not fit (it is repeated in the strip and spoken in the live line), and the two chips
  are offered only above `HEADER_CHIP_ROOM` points, because the scope is also cleared in the sidebar and the
  active-filter count is also on the top bar's Filter chip, while the sort combo and the two grid glyphs exist
  nowhere else on that line. A headless test sweeps 900→1300 px a step at a time over a scoped library: no header
  text ever intersects the combo or either chip (it fails at 900 on the old layout, on the reported overlap), the
  title is never truncated, is inside its own clip, and the degradation is asserted in both directions — count and
  chips absent at 900 and present at 1300, so a header that dropped them everywhere fails as loudly as one that
  kept them in a row they do not fit. `narrow-canvas-charcoal`/`-paper` at 900×620 with both docks open added and
  read; every other baseline is unchanged, because at 1440 the same header still shows all four
- [x] 3B.6 (f) The cull foot no longer clips under the bottom bar — **shipped 2026-11-23 (part 8)**: the canvas
  was sized from the window with a guessed allowance (`strip_height` + `action_height` + 16) for what followed it,
  so at 1440×900 the keyword field — the control that adds a keyword while the same photograph is being judged —
  was painted under the bottom bar, partially clipped, and the live line below it was not painted at all. The block
  under the photograph is now a `Panel::bottom("cull_foot")` of an **exact** height claimed *before* the canvas, and
  the canvas is allocated out of what is left, so no window height can make the two overlap. `cull_foot_height` is
  arithmetic over fixed-height rows (the up-next strip, the four decisions, the keyword band, the field, the live
  line) with only the band and the staged sentence conditional, and the condition — does the photo on screen carry
  keywords, is anything staged — is known before the block is laid out; the live line's height is a galley measured
  from the face it is painted with. The keyword band is two chip rows and scrolls (`min_scrolled_height(0.0)`,
  because the scroll area's own 64-point floor is taller than the band), so an AI pass that leaves sixty keywords on
  a frame cannot resize the photograph as the queue moves. The two live lines became one: the announcement replaces
  the queue position for the frame it is spoken and is then consumed, rather than sitting under the status line
  forever and costing the photograph another row. Tests: `the_cull_foot_stays_above_the_bottom_bar_at_nine_hundred_points`
  paints the real shell at 1440×900 and asserts every cull text is visible *inside* the column (rect ∩ its own clip)
  and ends above the bottom bar, that the live line and the keyword field are on screen, that the canvas is still over
  300 points tall, and that sixty keywords paint the canvas at exactly the height two did while the last chip is
  reachable only after a wheel over the band. It fails on the old arithmetic (verified by shrinking the panel by 40
  points: the live line falls out of the column). `cull-charcoal`/`cull-paper` regenerated and read — the full strip,
  the decisions, the chip band, the field and `Photo 1 of 12` are all above the bar; the photograph is ~40 points
  smaller, which is the room the field was hiding in
- [x] 3B.6 (g) The keycaps and shortcut strings no longer spell arrows the bundled faces cannot
  paint — **shipped 2026-11-23 (part 9)**: measured, not assumed — in a default build (no craft-fonts)
  the proportional face's chain (Ubuntu-Light → egui-icons → NotoEmoji → emoji-icon) has neither
  `←` (U+2190) nor `→` (U+2192), while the monospace face (Hack) has both and the triangles `◀`/`▶`
  render in *both* chains; the keycaps had been drawing fine in monospace all along, but the
  proportional surfaces the same strings reach — the palette's shortcut column if `cull.back` is ever
  listed there, and the cull start screen's hint line, which painted `← back` today — did not. Every
  painted spelling is now the triangles: the four keymap rows, the registry's `cull.back` shortcut
  (and with it the CLI golden `24 shortcuts.txt`), and the cull hint; the same audit retired the
  proportional `⇧`/`✓`/`✕` the keymap's Shift row, the strip's count hint, the keyword menu and the
  strip's clear chip painted (Shift-click, a strong `•` marker, `×`). `fonts.rs`'s comment claimed the
  keymap draws `⌃`, `✕`, `◀` and `✓` — no code drew `⌃` and the defaults lack `✕`/`✓`; it now names
  what the UI really paints (`◀`/`▶`, `↔`, `⌘`). Two guards: a string-level test asserting every
  keycap renders in the monospace face and every action and registry shortcut in the proportional
  one, and a headless audit painting the shortcuts dialog with an empty query and a `◀` needle; the
  string test fails on the old spelling (`←` has no proportional glyph). New `shortcuts-charcoal`/
  `-paper` baselines regenerated with all others and read — the keycap column, the triangles and the
  `0–5`/`6–9` ranges are all real glyphs in both presets
- [x] 3B.6 (h) The filter strip's `N shown` summary no longer lands on a chip — **shipped 2026-11-23 (part 6)**:
  the count was the wrapped row's last child, and a wrapped layout hands its last child the row's whole width, so a
  right-aligned label there was laid out from the wrap cursor and drawn underneath `Clear` (visible in the
  `short-sidebar-*` baselines). The count is now measured first and given a reserved column on the right; the chips
  wrap in the width that is actually theirs, the card keeps the strip's full width, a chip wider than its column is
  clipped at that boundary rather than painted over the count, and below 180 points of chip room the count steps
  aside instead of taking a control's room. A headless test sweeps the strip from 320 to 760 points a step at a time
  and asserts no painted text ever intersects the count (it fails at 326 points on the old layout, over the `Missing`
  glyph), with the count inside its clip and two widths proving the sweep is not vacuous. All 29 baselines
  regenerated: every 1440×900 scene changes only the count's own rect, `filters-*`/`no-matches-*` only its position in
  the two-row strip, and `short-sidebar-*` now wraps `Clear` onto a second row (one strip row taller), read in both
  themes
- [x] 3B.6 (i) A frame the app draws has the window's three buttons — **shipped 2026-11-24**: under an
  integrated frame the top bar *is* the title bar, so it draws minimize, maximize/restore and close at the
  bar's right edge (right-to-left layout, so nothing the shell adds can push them off); under a system title
  bar it draws none, because two sets of buttons are two answers to one question. Each is a glyph with an
  AccessKit label, hover tints close with the reject colour and takes the background's ink for the glyph,
  and the maximize glyph becomes the two-frame restore glyph while the window is maximized (read from
  `viewport().maximized`). The bar only asks: `Action::MinimizeWindow`/`ToggleZoom`/`CloseWindow` go to the
  host, which sends the viewport commands; close sends the system close request rather than `Quit`, so the
  unsaved-changes guard still runs before the window goes. Held by
  `the_window_buttons_appear_with_the_app_s_own_frame_and_ask_the_host` (no cross where the OS draws them,
  painted close with the app's frame, the three labels in order, and a press on close asking the window —
  and not asking for a quit).

### Phase 4 — Platform, keymap and remote polish (M9–M10)

- [x] 1. `craft-keymap` editor (SL-I09): rebinding, conflict detection, import/export in Settings → Shortcuts
  (B) — **done 2026-11-24**. `crates/ui/src/keymap.rs` now has a runtime half: `catalog()` turns every
  single-chord command row of the table into a `craft_keymap::Bindable` (`photo.flag` as two parameterised
  refs, pick and reject), `fixed_rows()` shows the unrebindable rows (ranges, mouse rows, `Esc`, the arrows)
  read-only, `plain_pressed`/`consume` are what the shell's key handlers read, and `painted()`/`row_keys()`
  are what the palette and the `?` overlay paint — a rebind moves dispatch the same frame it is recorded.
  Settings → Shortcuts opens craft-keymap's dialog with the catalog, rebinding with the conflict bar, named
  sets (a built-in `Default` plus the user's), craft-keymap JSON import and export through the host's file
  dialogs, and double-press recording refused (the dispatch does not read it). Overrides live in
  `Prefs::shortcuts` as craft-keymap `Profiles`, so a deleted set stays deleted after saving. Gated by:
  `the_catalog_is_the_rebindable_rows_of_the_table`,
  `the_fixed_rows_are_the_rest_of_the_table_and_clash_with_no_catalog_default`,
  `a_rebinding_moves_the_bindings`, `two_commands_on_one_chord_are_conflicts`,
  `dispatch_reads_the_keymap_not_the_handwritten_table`, `painted_keys_follow_the_rebinds`, the shell's
  `a_rebound_key_moves_the_action` and `the_shortcut_editor_opens_rebinds_and_saves` (Q flags as picked
  after OK and the host receives the override), the settings round trip
  `shortcut_sets_round_trip_and_an_older_file_reads_the_defaults`, and the `shortcut-editor-charcoal`/
  `-paper` baselines (31 at the time; 33 after item 2b), all read.
- **The platform read of the table shipped 2026-11-24** (a repair: the suite had only run on Windows, and
  on macOS six tests failed). The table's `Ctrl+` is the platform's command key — `keymap::on_platform`
  folds `ctrl` into `cmd` on macOS, once, for the table's own chords, a rebind parsed as text
  (`parse_binding`) and matching (`binding_runs`), so the Mac build finally answers the ⌘ chords the
  help lists; before, every shortcut was the physical Control key. Painting follows the faces:
  `spell` keeps the platform's keycaps (`⌘⇧R`) when a symbols face is embedded and the table's words
  (`⌘Shift+R`, `⌘Enter`) when it is not, because egui's bundled faces carry `⌘` and none of
  `⌃`/`⇧`/`⏎`. Proved by `the_platform_spells_the_primary_modifier_its_own_way` and the six
  formerly-Windows-only tests, 148 in the crate. **Still open on a Mac without craft faces:** the
  screenshot gate — `craft-keymap`'s own editor dialog paints the platform's `⇧`/`⌃` and the harness
  installs only egui's faces, so `shortcut_editor_paints_in_both_themes` panics and two scenes' chord
  wording differs. The second half of that is now a mechanism: `SORTLENS_SNAPSHOT_SET` scopes every
  scene to `tests/snapshots/<set>/` and the gate still compares byte for byte (2026-11-26, seventy-fifth
  entry), so a Mac set is a directory to commit rather than a code change. Making the shots a Mac gate
  still means the harness embedding the symbol faces and that set.
- [x] 2. Packaging and accessibility, in this order — 2a–2d shipped 2026-11-24; the signed and notarised
  bundles that would consume the icons are not this row and stay blocked in "Deliberately absent from M10":
  - [x] 2a. `.icns`/`.ico` generated from `crates/icon` by `cargo xtask icons` (B)
    — shipped 2026-11-24: `sortlens-icon::ico()` packs PNG entries at 16/32/48/64/128/256 px into the
    little-endian ICONDIR layout (0-as-256 honoured), `icns()` packs PNG chunks `ic11`/`ic12`/`ic07`/
    `ic08`/`ic09` (32→512) into the big-endian container, both rendered fresh from the one geometry
    (`render(size)`) rather than resampled, and the committed `assets/icon.ico` and `assets/icon.icns`
    are held to the drawing by tests byte for byte — the same `SORTLENS_UPDATE_ICON=1` rewrite path the
    SVG has, and `cargo xtask icons` (check; `--update` to rewrite) is the front door in `xtask` that
    the ROADMAP row asked for. Proved by `the_ico_carries_one_png_per_desktop_size` (parses the
    directory back, decodes every embedded PNG, checks offsets) and `the_icns_carries_the_mac_slots`
    (walks the chunks, checks the container length) plus `the_committed_packaging_icons_are_the_drawing`.
    Still open, unchanged: signed/notarised bundles that would consume these files (the M10 table).
  - [x] 2b. A High-Contrast preset (SL-L09)
    — shipped 2026-11-24: `ThemeKind::HighContrast` (`theme = "high-contrast"` in `config.toml`, round-tripped
    through the same `id()`/`from_id()` path as the other four, so a preset switch needs no migration) with
    `Tokens::HIGH_CONTRAST` — pure black canvas and thumb wells, pure white text, a yellow accent that holds
    4.5:1 against black with room to spare, muted text at AA, and a new `Tokens::stroke_w` token that doubles
    every chrome stroke (window frames, widget outlines, the selection ring, the press ring) while the four
    colour presets keep their hairlines. Proved by `high_contrast_is_black_white_yellow_and_doubled` (WCAG
    luminance ratios, the accent is yellow, `apply` really installs the 2-point strokes and the token fills),
    the existing preset-wide tests now running over five presets, `the_settings_dialog_offers_high_contrast_and_clicking_it_asks_the_host`
    (the radio clicked through the real widget returns `SetTheme(HighContrast)` and every preset label paints),
    and two new baselines `library-justified-high-contrast` and `welcome-high-contrast` (33 now), read: black
    canvas, white words, yellow marks, borders that read as boundaries. It appears everywhere presets are
    named because every menu iterates `ThemeKind::ALL` — the Appearance chip's right-click, its cycle, and
    Settings — with no new drawing code.
  - [x] 2c. `craft-update` behind an explicit opt-in (SL-I10) — **done 2026-11-24**: the consent-gated
    update check in `sortlens-engine`'s `update` module, desktop-only and shaped like `model.install`:
    `update.status`, `update.check` and `update.consent` in the registry (never in `crates/ai`), the
    consent stored per session in the engine and persisted by the app as `updates.check_consent`,
    `update.check` refusing without it from every face — UI (Settings → Updates, `Check now` only
    behind the switch), CLI (`update`, `update-consent`, `update-check`) and MCP examples. The check
    runs on a worker as an `Update` activity job; the answer (the latest release read through
    `craft-update`'s capped parser, held to `Topzic/sortlens-rust`'s own download links, and compared
    with `craft-update`'s semver rules including the local-build rule) is kept for `update.status` and
    the Settings row, so an answer landing after the dialog closes is not thrown away. Proved by
    `update_check_refuses_without_consent_and_names_the_setting`, `update_consent_flips_through_its_command`,
    `update_status_reports_version_consent_and_last_check`, `update_check_runs_on_a_worker_and_keeps_its_answer`
    (a loopback feed in GitHub's shape, the worker path end-to-end), `a_failing_feed_fails_the_job_and_keeps_no_answer`,
    `a_second_check_refuses_while_one_is_running`, the module's own parse tests (prerelease skipped,
    local build never downgraded, rate limit named, empty answer read as up to date), and the headless
    `the_updates_settings_section_gates_the_check_behind_consent` (the checkbox clicked through the real
    widget, `Check now` appearing and disappearing with the consent). No baseline moved: no settings scene
    exists, and the section is desktop-only.
  - [x] 2d. `craft-i18n` scaffolding (SL-L07) — **done 2026-11-24**: `crates/ui/src/i18n.rs` builds the
    suite's `I18n` once from the embedded Arabic and Japanese catalogues (`crates/ui/src/i18n/ar.tsv`,
    `ja.tsv`) and routes the first batch of strings through it — the sidebar's six sources and five
    sections, the foot's four registry labels, the right-panel tab labels, the delete modes and the
    Settings dialog — a missing row is the English text, so partial coverage shows English rather
    than breaking. Settings → Language offers each language named in itself; the choice persists as
    `Appearance.language` and is restored at launch. Direction: `i18n::apply_direction` resolves it
    from the language (overridable with `CRAFT_UI_DIRECTION`) and applies it every frame; the sidebar
    sits at the reading start, the tool strip and right panel at the reading end, `nav_row` mirrors
    its glyph/label/count, and section titles align to the reading start. Proved by the catalogue
    audit (`catalogs_load_and_routed_keys_have_rows` reads the routed keys out of the sources and
    fails on a key with no row in either language), `the_picker_names_every_language_and_directions_follow_the_script`,
    the settings round-trip `the_language_setting_round_trips_and_an_unknown_one_is_english`, and the
    headless `the_language_switch_moves_the_sidebar_to_the_reading_start` (the radio clicked through
    the real Settings widget, `SetLanguage` asked of the host, the sources header measured in the
    right half in Arabic and the left half again in English). All 19 screenshot baselines regenerated
    byte-identical — the proof a left-to-right interface paints exactly what it painted before. Not
    shipped here, and open under the M9 row at the time: the two languages the design names that had
    no catalogue yet (vi), the remaining unrouted surfaces, and RTL screenshots of the painted
    interface, which needed an Arabic-capable font build (CI had none). The languages and the RTL
    frames have shipped since (hundred-and-twelfth and hundred-and-fifteenth entries); the unrouted
    surfaces are what remains. The export dialog and its receipt joined the
    catalogues on 2026-11-26 (seventy-eighth entry): `sortlens-export` hands the shell
    `Spec::parts` and `Report::parts`, the pieces its English `summary`/`headline` are joined
    from, so a translated dialog cannot describe numbers the export will not write, and
    `the_export_dialog_and_its_receipt_speak_the_interface_language` paints the dialog in all three
    languages. The delete confirmations joined them the same day (seventy-ninth entry): the
    similar-view delete, the cull batch's Apply and the rejects-bin emptying word their counts,
    modes, their changed-on-disk warning and their toasts through the catalogues, and
    `the_delete_confirmations_speak_the_interface_language` paints all three in English, Japanese
    and Arabic. The catalogue audit there reads `tl!` literals *and* `fmt` templates, so a template
    with no row is a named debt rather than a sentence that silently stays English. The rename and
    About dialogs joined them the same day (eightieth entry): their titles and buttons, the rename
    toast and both About lines are catalogued — the version number and the command counts as `fmt`
    templates, so each language places them — and
    `the_rename_and_about_dialogs_speak_the_interface_language` paints them in all three languages.
    Library health's catalog half joined them the same day (eighty-first entry): `sortlens-catalog`'s
    `Audit` now hands the shell a `Headline` and its `AuditPart`s — the pieces its English
    `headline()`/`detail()` are joined from, pinned by `the_headline_and_detail_are_joined_from_their_pieces`
    — and the shell words them, keeping them in `AuditView` so the section repaints on a language
    switch; `the_library_health_audit_speaks_the_interface_language` paints it in all three languages
    with the audit's numbers in the reader's digits. The rest of the dialog joined them in the next tick
    (eighty-second entry): the health check's own count line and its toast, the changed-on-disk line and
    `Refresh changed`, the root rows (`{n} photo(s) under {root}`, `Point at…`), the metadata retry
    lines and `Remove missing from library` are `tl!`/`fmt` keys with every count a placeholder, so
    Arabic writes its own digits there too; `every_word_in_the_library_health_dialog_is_a_catalogued_one`,
    `the_library_health_dialog_speaks_japanese` and `the_library_health_dialog_speaks_arabic_with_its_own_digits`
    are the wording tests, and the audit test now also sees `Check library` and `Not checked yet.` painted
    in Japanese. The cull summary joined them in the next tick (eighty-third entry): `sortlens-cull`'s
    `Summary::headline_kind` returns a `Headline` (`Nothing`, `AllJudged`, `Partial`) and its own
    `headline()` is joined from that piece, pinned by `the_headline_is_joined_from_its_piece`; the
    sheet's title, four rows, Apply/Keep culling/Jump to next/Discard buttons and their hovers, the
    `{changed} … {deferred} …` foot line and the discarded toast are `tl!`/`fmt` keys with both counts
    as placeholders, and `the_cull_summary_speaks_the_interface_language` paints the sheet in all
    three languages. The quit guard joined them in the next tick (eighty-fourth entry):
    `Engine::unsaved_reasons` returns an `UnsavedReason` (`Scanning`, `StagedCull { staged }`,
    `Hashing`) and `Engine::unsaved` — the sentences the support report prints — is joined from
    exactly those pieces, pinned by `the_quit_guard_sentences_are_joined_from_their_pieces`; the
    title, both buttons, the hover and the three reasons are `tl!`/`fmt` keys with the staged count a
    placeholder, and `the_quit_guard_speaks_the_interface_language` paints the guard in all three
    languages. The change viewer joined them in the next tick (eighty-fifth entry): `Op::description`
    returns a `Description` piece (counts, paths and names travel with it) and `Op::summary` is that
    piece's `english()`, `history::Entry` carries it, every variant is a `fmt` template whose count is
    the language's own digits through `format_count` in the suite's `{n} photo(s)` wording, the title, both
    hints, the export button and its hover and the footer are `tl!` keys, and
    `the_change_viewer_speaks_the_interface_language` paints the rows in all three languages; the op's
    raw name left the row for the report and the wire, where it is a record field rather than a word a
    reader has to parse. The Batch applied receipt joined them in the next tick (eighty-sixth
    entry): `sortlens-cull`'s `Receipt::headline_kind` returns a `ReceiptHeadline` and
    `Receipt::detail_parts` a `Vec<DetailPart>` (`Destination`, `Picks`, `Failed`), with
    `headline()`/`detail()` joined from those pieces, pinned by
    `the_receipt_english_is_joined_from_its_pieces`; the title, the two count lines, the destination
    line, the pick and failure counts, `Put them back`, `Done` and the restored toast are `tl!`/`fmt`
    keys with every count a placeholder, and `the_batch_applied_receipt_speaks_the_interface_language`
    paints it in all three languages. The colour words joined them in the next tick (eighty-seventh
    entry): the filter chip's word and its spoken name, the folder and collection `Colour` menus, the
    inspector's Label row and Tags tab, Library insights' label bars and the recolour/folder-mark status
    lines all read `colour_word`, and the status templates' `{colour}`/`{n}` placeholders keep a count
    in the reader's digits; `every_colour_word_is_the_catalogues` pins the English byte for byte and the
    Japanese and Arabic words, and `the_colour_chip_speaks_the_interface_language` paints the chip in
    all three. The shortcut overlay joined them in the next tick (eighty-eighth entry): the keymap
    table's forty-four action rows, its five context headings and their notes are looked up by
    their English text through `Binding::localized_action` / `Context::localized_label`, so a new
    row cannot ship untranslated — `every_shortcut_row_is_in_both_catalogues` fails if one does —
    and the title, search hint, both count lines and the empty-search line are `tl!`/`fmt` keys
    with the counts as placeholders; `the_shortcuts_dialog_speaks_the_interface_language` paints
    the overlay in all three. The activity row's job lines joined them in the next tick
    (eighty-ninth entry): `Job::detail_kind` returns a `JobDetail` (`Progress`, `Counts`,
    `Finished` with its unreadable count, `Cancelled`, `Failed`) and `Job::detail` is that
    piece's `english()`; the shell's `job_detail` words it through `i18n::fmt` with both counters
    and the unreadable count as `format_count` placeholders, the kind and state are looked up by
    their English text, and the empty hint and the Indexed/On disk/Missing rows are `tl!` keys, so
    `the_activity_row_speaks_the_interface_language` paints the tab in all three. The Suggestions
    panel joined them in the next tick (ninetieth entry): `sortlens-ai`'s `Suggestion::line_kind`
    returns a `SuggestionLine` (keyword, `Source`, percentage) and `line()` is that piece's
    `english()`, pinned by `the_line_is_joined_from_its_piece`; the four source words and the three
    family headings are looked up by their English text, the confidence is written through
    `format_count`, and the right-panel tab, the inspector's Suggested row and the whole-library
    dialog word their counts as `fmt` templates —
    `every_source_word_and_family_heading_is_the_catalogues` and
    `the_suggestions_tab_speaks_the_interface_language` are the guards. Still open on this row: the
    craft-keymap editor's own English chrome.
  (B,E)
- [x] 3. `sortlens-server` (loopback/LAN bind, pairing code → scoped device token, command-registry allow-list,
  resumable uploads) and the device protocol (SL-J01..J09, SL-J05), proved by a two-process loopback
  integration harness in CI (E). The client that consumes it is the native phone app, row 3b, still open.
  - **The server half shipped 2026-11-24.** `crates/remote` holds the three shared pieces: the scoped
    device tokens (`Permission::Read/Upload/Annotate/Cull`, persisted as
    `<library>/remote-tokens.json`, re-issue replaces the row, revoke is real), the pairing gate (a
    six-digit code, ten minutes, five wrong attempts and it locks out; `--code` pins one), and the
    allow-list — every registry id the wire accepts with the scope it needs, checked at startup against
    `Registry::v0()` by `allowlist::audit`, with a test that also refuses to let a ready command vanish
    silently between the table and an exclusion list naming why. `apps/sortlens-server` is the process:
    a hand-written minimal HTTP/1.1 on `std::net` (Content-Length bodies only, `Connection: close`,
    no new dependencies), binding loopback by default and `0.0.0.0` only under `--bind lan` (SL-J09),
    which serves the pinned TLS identity it prints unless `--allow-plaintext-lan` asks for plain HTTP;
    routes `GET /health` (the connection test, no token), `POST /pair`, `POST /api` (`{method, params}`
    through `Engine::run` behind the allow-list and the token's scopes — a method the wire does not
    accept answers 403 without leaking whether it exists), the resumable upload (SL-J04):
    `Content-Range` chunks append to `<album>/.uploads/<id>.part` so the file length *is* the received
    count and a restart loses nothing, a chunk that does not start where the file ends answers 409 with
    `received`, the completing chunk is hashed against `X-Content-Sha256` *before* it is appended so a
    digest mismatch leaves the partial exactly where it was, and the published name never overwrites —
    it takes ` (n)` beside the stem — and `GET /thumb/<photo-id>/<edge>` (shipped 2026-11-24): one
    photograph's thumbnail as the export path's own lossless PNG, decoded through the same
    `sortlens-thumbs` path the desktop grid uses, bounded to 16–1024 px (a smaller edge would be
    upscaled nonsense; a larger one means decoding a primary image to serve a grid cell) under the
    token's `read` scope, with a photo whose file cannot be read answering 404 — a page shows a hole,
    not a lie. Proved by the loopback harness `apps/sortlens-server/tests/loopback.rs`:
    five tests, each a real server process (`CARGO_BIN_EXE_sortlens-server`) against a real scanned
    library — pair/read/annotate plus the scope refusals and the write read back from disk after the
    server exits, the five-wrong-codes lockout, `--allow read,annotate` being refused `cull.start`, an
    upload that dies mid-transfer, resumes from `GET /upload/<id>`, refuses a wrong digest and still
    completes, then collides into `IMG_0001 (1).jpg`, and a restart keeping the token valid.
  - **The desktop's start/stop surface shipped 2026-11-24.** Settings → Sync & devices is the
    owner's window on the process: Start spawns the `sortlens-server` binary that sits beside the
    app against the open library (loopback, ephemeral port), reads the startup lines through
    `sortlens-remote::supervise` — the same line contract the loopback harness reads, so a
    reprinted pairing code replaces the expired one instead of growing a history — and Stop kills
    the process and waits, so the library's write lock is free when the notice lands. The paired
    devices are read from the token file while the dialog is open, each row naming its scopes and
    issue date, and Revoke is disabled while the server runs (a running server holds its own token
    store and would resurrect the row on its next write-through); the refusal is also enforced in
    the host, not just greyed out. Revoking by exact token lands only after a stop. Proved by the
    headless test (Start emits `Action::ServerStart`; a running surface paints port and code and a
    Revoke that answers nothing; stopped, the same button hands over the exact token), the
    supervisor's line tests, and a new harness test that drives the real server through the
    supervisor and reads the paired row back from the token file.
  - **The in-memory catalog path shipped 2026-11-24.** `Catalog::open_memory` in `sortlens-catalog`
    opens the state from snapshot JSON alone — no directory, no log, no lock — with the same undo,
    redo and stale-revision rules as the disk catalog, and `Catalog::snapshot_json` hands the state
    back for the client to persist. A newer snapshot schema is refused rather than opened
    read-only: a client that cannot read the format must not pretend to hold the library. Proved
    by four tests in `store.rs`: a disk snapshot opening in memory and answering the same
    questions while operating on it touches no file, a fresh client round-tripping through its own
    snapshot JSON with the undo history intact and the snapshot cadence costing nothing, broken or
    newer-schema JSON refused, and `commit_expect` refusing a stale revision in memory.
  - **The client protocol and in-memory engine shipped 2026-11-24.** The device side of the same
    protocol now lives beside the server's: `crates/remote/src/client.rs` is what a paired phone
    speaks — `Client` over a `Transport` (native `TcpTransport`), `health` (SL-J07), `pair` storing the token, `call`
    for every allow-listed command, `snapshot` pulling `library.snapshot`, and `upload`
    (SL-J04's client half): one request under the chunk size, `Content-Range` chunks above it,
    a `409`'s `received` count moving the cursor instead of failing, the completing chunk
    carrying `X-Content-Sha256`, and the keep-or-remove toggle (SL-J05) riding on the queued
    item — the ack answers with `LocalCopy::Keep/Remove`, so the decision survives the resume
    because it lives on the item, not the connection. `library.snapshot` joined the registry
    and the allow-list under `read`, and `Engine::open_memory` mirrors `Catalog::open_memory`
    one layer up (no directory, the disk-side sessions simply absent).     Proved by `sortlens-remote`'s unit tests (chunk plan covers the file once contiguously, a
    409 is an instruction not a failure, a 409 naming no progress fails instead of looping,
    nothing is sent unpaired, pairing stores token and device), three new loopback tests in
    `apps/sortlens-server/tests/client.rs` against the real server process (pair → hold the
    library in memory from the snapshot → annotate through the wire with the write visible
    from a re-pulled snapshot; a token without `read` refused the snapshot; an upload that
    dies after the first chunk and resumes to a byte-verified file in the album, the partial
    gone, with the keep-or-remove decision in the ack both ways), the engine's own memory tests
    (a memory engine operating while touching no file, the snapshot command serving exactly
    what the memory engine opens, the stale-revision guard holding in memory, a fresh client
    round-tripping).
  - **The thumbnails over the wire shipped 2026-11-24.** `GET /thumb/<photo-id>/<edge>` on the
    server decodes through the desktop grid's own `sortlens-thumbs` path and answers the export
    path's lossless PNG, bounded to 16–1024 px under the token's `read` scope, a photo whose file
    cannot be read answering 404; `sortlens_remote::client::Client::thumbnail` fetches it, so a
    phone does not invent a second format. Proved by two client-harness
    tests against the real server process (a paired device reads a PNG that decodes to the
    fixture's own pixels without upscaling, edge bounds and unknown photo and missing file each
    named in the refusal; a token without `read` refused the same as the snapshot) and unit tests
    on the client (the request is `GET /thumb/<id>/<edge>` with the bearer token, PNG bytes return
    untouched, unpaired refuses without talking).
  - **Phones get a native app, not a web page.** The vendor's own product ships iOS and Android apps, so the
    phone client is `apps/sortlens-mobile` (3b below). No web or browser application is built, and none is planned.
- [ ] 3b. **`apps/sortlens-mobile` (SL-J10)** — the native Android and iOS app over the desktop's engine and shell.
**Android's back key leaves the phone's page and viewer (2026-12-04):** winit maps `AKEYCODE_BACK` to
`Key::BrowserBack` and egui-winit passes it through, but the shell read only Escape and the host's
`system_back`, so a back press on Android did nothing. `crates/ui/src/shell.rs` now folds that key into
`system_back` before any screen reads the frame and consumes it, leaving desktop Escape paths alone, and the
frame no longer clears `system_back` while `phone_page_open` is true — the iOS edge gesture had the same gap
on every phone page (Albums, Places, Settings, and the rest). `apps/sortlens-mobile/src/back.rs`'s comment now
records Android's half as this fold. Proved by `the_android_back_key_leaves_the_phone_page_and_the_viewer`,
which injects the exact `Key::BrowserBack` press/release pair winit produces, closes the Albums page and then
the viewer, and failed before both changes. Gates: 406 `sortlens-ui` lib tests, 135 `sortlens-mobile` lib
tests, clippy `-D warnings`, fmt, the full `cargo xtask ci`, `cargo xtask snapshot` and
`cargo xtask mobile ios`. Not run: Android build (no NDK on this Mac),
iOS device pass (both phones unavailable), screenshots (no paint); a Maestro left-edge swipe on the
Albums page and the viewer did not fire the host recognizer, so it is not committed as a flow. Next: an Android device/emulator press of
the key; SL-J11 phase 3 remains the sources loop's.

**The phone's shell ends above the keyboard (2026-12-04):** iOS overlays the keyboard without resizing the window, and
`apps/sortlens-mobile` read only `safeAreaInsets`, so the Search screen's bottom bar and the end of its results were
painted under the keys. `ios/main.m` observes `UIKeyboardWillChangeFrameNotification` on the window the app draws
into, converts the end frame into that window, reports only an overlap reaching the window's bottom edge (a floating
keyboard is not a resize), and calls `sortlens_mobile_keyboard_inset`; `entry.rs` forwards the points to the new
`src/keyboard.rs` (an atomic finite non-negative height, malformed heights are down, wake only on change), and
`lib.rs`'s `layout_insets` uses the larger of the home indicator and the keyboard for the child `Ui`/`safe_bottom`,
keeping the safe bands on the real inset. Desktop and Android see zero and the same inset as before. Red first: with
`layout_insets` returning its argument, `the_keyboard_lifts_the_shell_above_its_top_edge` failed at `left: 34.0,
right: 336.0`; `the_host_reports_the_keyboard_frame_to_rust` pins the host shape; on the previous installed build
`scripts/maestro/phone-keyboard.yaml` typed `final` then failed because the tap meant for the bar hit the keyboard's
`123` key, and on this build the walk sees `2 results for "final"` with the bar above the keys, taps it and reaches
`All Photos`. Gates: `cargo test -p sortlens-mobile --lib` (131), `cargo clippy -p sortlens-mobile -p xtask
--all-targets -- -D warnings`, `cargo fmt --all -- --check`, the full `cargo xtask ci`, `cargo xtask docs`,
`cargo xtask snapshot`, `cargo xtask mobile ios` and `cargo xtask ios sim` + the flow; not run: `cargo xtask mobile
android` (no NDK: `ANDROID_NDK_HOME` unset and no `aarch64-linux-android-clang`), `cargo xtask deny` (the AppleDouble
advisory-cache parse failure), `cargo xtask screenshots` (no desktop scene changed) and the on-device pass (both
phones `unavailable`). Files: `apps/sortlens-mobile/ios/main.m`, `apps/sortlens-mobile/src/{entry,keyboard,lib}.rs`,
`xtask/src/ios.rs`, `scripts/maestro/phone-keyboard.yaml`, this doc and `docs/ROADMAP.md`. Next: M1's real-device
launch when a phone is available, then M2's keyboard checks at the remaining sizes and in landscape.

**A launch the gate reports is a process still running (2026-12-04):** `xtask/src/ios.rs`'s `install_and_launch`
read the app's `launch-report.log`, let a newer failure win, and printed "launched" — but a trap after the first
line writes no failure, so the command that exists to tell a launch from a black screen could still call a dead
app launched. It now keeps the pid `simctl launch` answers (`parse_launch_pid`), asks `simctl spawn booted
launchctl list` for that pid's `UIKitApplication:app.sortlens.mobile[…]` job after the 1.2 s settle
(`app_is_running`), and fails with the app's newest line and pid when the job is gone; a `launchctl` read that
fails is a failure, not health. The success line also names the booted device and runtime from `simctl list
devices booted` (`booted_simulator`), so the OS a run used is observed each time. Red first: with the helpers
absent, `cargo test -p xtask --bin xtask a_stopped_app_is_not_a_launch` failed to compile with ten `E0425`
errors (`cannot find function app_is_running`/`parse_launch_pid`/`booted_simulator`), and the two tests pass
now; the liveness branch was proved end to end by terminating the newly launched app 0.3 s after launch, which
made the command exit 1 with `the app wrote foreground at … (pid …) and then stopped; it is not running`, while
the same command alone exits 0 with `launched app.sortlens.mobile on iPhone 17 (iOS 27.0) (pid …); … the process
is still running`. Gates: `cargo test -p xtask` (86 bin tests and the vendored-winit test), `cargo clippy -p
xtask --all-targets -- -D warnings`, `cargo fmt --all -- --check`, the full `cargo xtask ci`, `cargo xtask docs`
and `cargo xtask snapshot` all exit 0. Not run: `cargo xtask deny` (the AppleDouble advisory-cache parse
failure), `cargo xtask screenshots` (the font-gap baseline; no scene changed), `cargo xtask mobile`/`cargo xtask
ios device` (no app, host-bridge or device-linking change) and the on-device pass (both physical phones
`unavailable`). Known deviations: the check trusts `launchctl`'s text shape (pinned by a test), and a failed
`launchctl` read stops the command rather than reporting an unverified launch; the runtime is metadata, so a
`simctl` that stops naming the booted device still reports the live launch without the OS. Files:
`xtask/src/ios.rs`, this doc and `docs/MOBILE_PLAN.md`. Next: M10's independently observed on-device acceptance
when a phone is available, then the remaining M10 rungs; the M0 matrix's unaudited screens wait on the owner
restoring the handoff folder (it now answers ENOENT), not on inference.
**The phone's Backup page reopens the rollback folder as the library (2026-12-04):** `apps/sortlens-mobile/src/backup.rs`'s
`adopt` recorded the folder a verified restore replaced and `rollback` answered it, but nothing read that record
back, so a restore that opened the wrong backup left the person in a folder they did not choose with no door to the
one it replaced. `backup.rs` gains `reopen(data_dir)`: it re-reads the record (`Ok(None)` when none is recorded or
the folder was deleted in Files — `rollback` only answers folders that still exist), opens the recorded folder with
`Engine::open` before it calls `adopt`, and answers the engine on the reopened library with the same `AdoptReport`
`adopt` gives, so the record swaps both ways and neither folder is written; `Ok(None)`/`Err` leave the record and
the open library alone. The host calls it in `reopen_rollback_library`, swaps the engine, refreshes
`ui.phone_rollback` and notices "Reopened {folder} — that folder is the open library now; {previous} is kept as the
rollback folder" (no record: "No rollback folder is recorded; a restore that replaces this library records one");
`App::new` and `restore_library` read `rollback_name` so the row is offered the frame after a restore.
`crates/ui/src/shell.rs` gains `UiState.phone_rollback` (the host's read of the record's folder name; the shell
never touches the filesystem) and `phone_backup_page`'s last section paints `Reopen {folder}…` with "Reopening it
makes this library the rollback folder; neither copy is written.", and no record paints the sentence "No restore has
replaced this library yet" with no row; six new catalogue rows in all six catalogues, and the desktop host's arm
notices the reopen is the phone's. Red first: `the_phones_backup_page_reopens_the_rollback_folder` failed against
the page with this tick's section removed ("the page says why there is no way back yet: ["The newest backup that
verifies is opened …", "Restore into a folder…", …]"), and `cargo test -p sortlens-mobile --lib reopening_`
failed to compile with `E0425 cannot find function reopen` before the function existed; both pass now, with
`reopening_the_rollback_folder_walks_both_libraries_without_writing_either` walking the swap in both directions and
`reopening_without_a_record_is_nothing_and_records_nothing` pinning the no-record answer. Gates: `cargo test -p
sortlens-ui --lib` (404), `cargo test -p sortlens-mobile --lib` (123), `cargo clippy -p sortlens-mobile -p
sortlens-ui --all-targets -- -D warnings`, `cargo fmt --all -- --check`, the full `cargo xtask ci`, `cargo xtask
docs` and `cargo xtask snapshot` all exit 0; not run: `cargo xtask deny` (the AppleDouble advisory-cache parse
failure), `cargo xtask screenshots` (the font-gap baseline; no new scene), `cargo xtask mobile` (no host-bridge
change) and the on-device pass (both phones `unavailable`). Known deviations: one row that walks both directions
rather than the handoff's two menus, reopening is a page action rather than a pushed route with its own back, and the
engine swap leaves the grid's sort and filters as the person left them. Files: `apps/sortlens-mobile/src/backup.rs`,
`apps/sortlens-mobile/src/lib.rs`, `crates/ui/src/shell.rs`, the six `crates/ui/src/i18n/*.tsv` catalogues, this
doc and `docs/ROADMAP.md`. Next: M10's independently observed on-device acceptance when a phone is available, then
the remaining M10 rungs this doc still names.
**The phone opens the folder a verified restore unpacks (2026-12-04):** `apps/sortlens-mobile/src/backup.rs`'s
`restore` unpacked a backup into a fresh `Restored <stamp>` folder beside the archive and handed the path back
only for the notice ("Restored … — open that folder to use it"), while `App::new` opened
`places::library_dir` at every launch, so the phone named a folder the person has no picker for and kept losing
the restore it had just verified. `backup.rs` now owns the choice: `open_library` answers the adopted folder, or
the app's own `data_dir/Library` when nothing was adopted or the folder is gone (a folder deleted in Files is no
library to open); `rollback` answers the folder the open library replaced; and `adopt` writes the rollback
record first and the choice second, both atomically (temp then rename, the `photos_page::write` rule) and
relative to the iOS container when the path lives under it, the rule `roots_in_previous_containers` keeps, so a
container the OS moves takes the record with it. `App::new` opens `backup::open_library`, and `restore_library`
opens the restored folder with `Engine::open` before it adopts it, swaps the engine, leaves the previous library
untouched as the rollback folder, and says both: the notice reads "Restored {files} file(s) into {folder} — that
folder is the open library now; {previous} is kept as the rollback folder", and the Backup page's note reads
"The newest backup that verifies is opened as this phone's library; the previous one is kept, untouched, as the
rollback folder." — both changed in all six catalogues. Red first against the real previous build: the old
`backup.rs` left `open_library`/`adopt` absent, so `a_verified_restore_opens` failed to compile with `E0425`,
then two fixtures that had not opened the app's own library were handed no rollback until they did. Four new
tests pin the record both ways, the container move, the vanished-folder fallback and the gone-folder sentence;
`cargo test -p sortlens-mobile --lib` (121), `cargo test -p sortlens-ui --lib` (403), `cargo clippy -p
sortlens-mobile -p sortlens-ui --all-targets -- -D warnings`, `cargo fmt --all -- --check`, the full `cargo
xtask ci`, `cargo xtask docs` and `cargo xtask snapshot` all exit 0; not run: `cargo xtask deny` (the
AppleDouble advisory-cache parse failure), `cargo xtask screenshots` (the font-gap baseline), `cargo xtask
mobile` (no host-bridge change) and the on-device pass (both phones `unavailable`). Known deviations: the phone
still offers no row back to the recorded rollback, and the `Restore into a folder…` label still says folder
though a verified restore now opens as the library. Files: `apps/sortlens-mobile/src/backup.rs`,
`apps/sortlens-mobile/src/lib.rs`, `crates/ui/src/shell.rs`, the six `crates/ui/src/i18n/*.tsv` catalogues, this
doc and `CHECKPOINT.md`. Next: the Backup page's row that reopens the rollback folder as the library, swapping
the two records without writing either folder — or M10's independently observed on-device acceptance when a
phone is available.
**The phone's restore takes the newest backup that verifies (2026-12-04):** `apps/sortlens-mobile/src/backup.rs`'s
`latest` ordered the phone's folder by modification time and handed the newest name to `Engine::import_backup`
without reading it, so a truncated or hand-edited copy — the archive CRC32's whole purpose — was chosen and refused
after the read, and an older archive that still verified went unreachable. `latest` now returns
`Result<Option<PathBuf>, String>`, orders the folder's archives newest first on the same (modified, name) key,
reads each through `sortlens_catalog::backup::read` (schema and every file's CRC32) before anything is unpacked,
answers the newest archive that verifies, skips a damaged one and leaves it where the person put it, and answers
the newest damage as a sentence naming the file when every archive is damaged; an absent or empty folder is still
`Ok(None)`. The host's `restore_library` (`apps/sortlens-mobile/src/lib.rs`) matches the three answers, and the
Backup page's note became "The newest backup that verifies is restored into a new folder beside it; the open
library is not touched." in `crates/ui/src/shell.rs` and all six catalogues. Red first:
`a_damaged_newest_backup_does_not_hide_the_older_verified_one` and
`a_folder_whose_only_backup_is_damaged_names_it_and_unpacks_nothing` failed against the newest-on-disk answer
(handed the damaged newest path, and `no backup verifies: Some(…)` for the only-archive folder) and pass now.
Gates: `cargo test -p sortlens-ui --lib` (403), `cargo test -p sortlens-mobile --lib` (117), `cargo clippy -p
sortlens-mobile -p sortlens-ui --all-targets -- -D warnings`, `cargo fmt --all -- --check`, the full `cargo xtask
ci`, `cargo xtask docs` and `cargo xtask snapshot`. Not run: `cargo xtask deny` (the known AppleDouble
advisory-cache parse failure on this machine), `cargo xtask screenshots` (the known font-gap baseline; this slice
paints no new scene) and the on-device pass (probed this tick, not inherited: Xcode 27.2 is installed, an iPhone 17
simulator is booted, the only `iphoneos` entry in `xcrun xcdevice list` reports `available: false`, and one Apple
Development identity exists — its name and numbers stay out of the repo). Next: opening the folder
a verified restore just unpacked as the phone's library, without writing the open catalog and keeping the previous
one as its own rollback folder.
**The phone's Library names the folders on a volume that is gone (2026-12-03):** the handoff wraps the Library
tab's `ZoomBar` in `styles.zoomWrap` (`(tabs)/index.tsx:418`) and paints above it, only while
`offlineFolderCount > 0` (419), an `18`-point `cloud-offline-outline` beside `{n} folder(s) offline — some
photos may not load` at 13 points — 12/10 padding, an 8-point gap, a 10-point radius, a hairline border and
the surface fill (563–574) — while the pushed `/grid` route paints none. The phone carried the sidebar's
`· away` count and each missing cell's badge, so a person reading the grid had to count the missing cells to
learn why. `crates/ui/src/shell.rs` gains `phone_offline_folders` (only a root whose `mounted` answered
`Some(false)` counts; `None` is not evidence, the rule `folder_row_count` keeps),
`phone_offline_sentence` (one and several through two catalogue rows and `format_count`, so an Arabic line
carries Arabic-Indic digits), `phone_library_is_whole` (the phone, `View::Library`, no root, collection,
memory, search or viewer) and `phone_offline_banner` (the surface row, the 18-point glyph named
`Offline folders` through `crate::a11y::label_widget`, the sentence a `Label` of its own words, and nothing
at zero), and `canvas` paints it after the header and before `phone_zoom_bar` only while
`phone_library_is_whole` holds. `assets/icons/cloud-off.svg` joins the stroke set as `Icon::CloudOff`
(`ALL` is 47), and the three rows joined all six catalogues. Red first: the new test failed to compile on
the absent helpers; once they existed its glyph assertion failed with `the cloud-off glyph is eighteen
points: []` because the banner painted alone had no loader installed, the same first-frame trap the Welcome
glyph test records. Tests: `the_phones_library_banner_names_the_folders_whose_volumes_went_away` pins the
decision, both sentences, the 18-point picture, the 8-point gap, the silent zero and every guard, then
paints the real phone library and requires no line. Known deviations and limits: the positive engine branch
cannot be produced on this machine (a fixture root is a real folder on a mounted volume), so the decision
and the paint are tested directly and the call site is read, the same precedent as the sidebar's `· away`
test; on iOS every root lives under `/`, which is always mounted, so the line is real on Android removable
storage (and any host that reports a root's mount gone) and dormant on this iOS build; and there is no
Maestro flow because a simulator has no volume to unmount. Gates: all 403 `sortlens-ui` unit tests,
`cargo clippy -p sortlens-ui --all-targets -- -D warnings`, `cargo fmt --all -- --check`, the full
`cargo xtask ci`, `cargo xtask snapshot`, `cargo xtask a11y`, `cargo xtask docs`, `cargo xtask mobile` for
both phone targets and `cargo xtask deny`, all exit 0. Not run: `cargo xtask screenshots` (the known unset
`CRAFT_FONTS_DIR` font-gap failure) and an on-device pass (both physical iPhones report `unavailable`).
Next: M10's on-device acceptance when a phone is available; until then the phone-side restore path for a
verified library backup.
**The phone's Albums page heads the handoff's `People & Places` section with its `Places` row (2026-12-03):** `(tabs)/albums.tsx` (543–557) puts a `People & Places` heading between its collections and its media types, `People` ("Review face groups and add names", pushing `/people`) and `Places` ("Photos with GPS", pushing `/places` with no browse params), and the phone's Albums page had no such section, so the whole library's map was reachable only through `More`. `AlbumChoice::Places` and the `Places` row in `albums_page_body` (`crates/ui/src/shell.rs`) now close the page and `activate_view(View::Places)` over the whole library with the library's located count; `People` stays withheld until M8's face groups, `People & Places` is the one new catalogue row, and the red-then-green test `the_phones_albums_page_opens_the_places_it_holds` walked the absent heading to the section, the count and the map's sentences (`Map of 3 photo(s)…`, `Brighton, 2 photos`, `33.87S 151.21E, 1 photo`) and the grid behind Escape, with a Maestro flow (`scripts/maestro/phone-albums-places.yaml`) on the installed simulator. Known deviations: one row where the handoff has two, and the map's back closes to the grid rather than to the Albums page it was pushed from. Next: the people page, which needs M8's face groups.
**The phone's For You memory opens its grid over the whole set (2026-12-03):** the handoff pushes `/grid`
with a memory's `ids`, title and count (`(tabs)/for-you.tsx:397–413`) and takes the `idList` path with
browsing, refresh and load-more off (`grid.tsx:93–177, 295–299, 699–706`), while the phone opened only the
card's cover in the viewer. `UiState.phone_memory` (`PhoneMemory { title, ids }` in `crates/ui/src/shell.rs`)
now narrows `filter()` to those ids while nothing else scopes the grid, the canvas header wears the
memory's name, pull-to-refresh and `Load more photos` stand down, and the bar, `activate_view`,
`apply_source`, `All Photos` and the Albums page's folder/collection/keyword rows put it away; the viewer
opened from a cell returns to the memory. The test `the_phones_for_you_feed_opens_an_album_and_a_memory`
failed on the card opening `View::Detail` and walks the card, the set, the count, the pull, the viewer
round trip and the bar after the change; a Maestro flow (`scripts/maestro/phone-viewer.yaml`) walks the
viewer on the booted iPhone 17 simulator. Known deviation: `{n} photos` in the interface language rather
than the reference's `N Items`, and the way out is the bar or `All Photos`; a memory's grid gains the
reference's `‹ For You` back pill in the entry below.
**The yanked `pin-project-lite` entry is bumped (2026-12-03):** the `deny` job failed on `main` (run
47142780792) with `error[yanked]` naming `pin-project-lite 0.2.18` in `Cargo.lock`; crates.io reports
0.2.18 yanked and 0.2.19 current, and `cargo update -p pin-project-lite` moved only that entry and its
checksum. `cargo xtask deny` failed on the restored old lock (`advisories FAILED`) and passes on 0.2.19
with all four checks ok, and `cargo xtask ci` exits 0. The pushed run's `deny` job is the confirmation;
the next slice is the simulator interaction pass.
**A memory's grid carries the reference's pushed-route back to For You (2026-12-03):** `grid.tsx` reads
`back_title` from its params (70, 94) and, when the screen that pushed it named itself, paints a
`GlassPill` with a `chevron-back` and that name, labelled `Back to <name>`, whose press calls
`router.back()` (733–742); with no name it paints a bare chevron circle (747). `(tabs)/for-you.tsx` passes
`back_title: 'For You'` from its tag album (267) and people (255) pushes, but the memory card's push
(397–413) sends `title`, `session`, `id` and `count` only. The phone's memory grid had neither the pill nor
the bare chevron: the bar's `Library` and the header's `All Photos` both go to the whole library, so
leaving a memory for For You meant reopening the feed. `canvas` (`crates/ui/src/shell.rs`) now paints a
`‹ For You` back button above the title while `memory_in_effect()` holds, named `Back to For You`, and it
puts `phone_memory` away and lands on `View::ForYou`. It rides its own line because at 402 points beside
the title it took the room the memory's count is measured against and the count vanished — the existing
`2 photos` assertion is what caught it. `Icon::ChevronLeft` (43 in `ALL`) is drawn by the new
`assets/icons/chevron-left.svg`, and all six catalogues carry the row. Red first:
`the_phones_for_you_feed_opens_an_album_and_a_memory` failed on `Back to For You is in the tree:`, then on
the dropped count, and now walks feed → card → grid → back → feed → card → grid → back. Gates:
`cargo test -p sortlens-ui --lib` (395 passed), `cargo clippy -p sortlens-ui --all-targets -- -D warnings`
and `cargo fmt --all -- --check`; simulator, the physical phones and the remaining M5 chrome (the grid's
slideshow play button and overflow menu, the album hero's compressed header) stay next.

**The phone's Collections header makes a set of its own (2026-12-03):** `(tabs)/albums.tsx` (267–290) puts
`+ New Collection` in the Collections section and asks for the name before anything exists, under
"Collections group photos that are already in your library." with `Cancel`/`Create`, then opens `/grid`
on the new collection; the phone's page had the list but no way to add to it. `albums_page_body`
(`crates/ui/src/shell.rs`) now paints the row `+ New Collection…` between the `Collections` heading and its
rows, and the row's place becomes the form itself — a full-width field hinted `Name` that takes the caret,
the handoff's sentence beneath it, and `Create`/`Cancel` reachable by name, with Enter as `Create`. The
page's dispatch calls the same `Engine::create_collection` the desktop row calls, opens the new set's
empty grid, says `Created {name}` and closes; an empty name is the engine's refusal `a collection needs a
name` and leaves the form up. `Cancel` and Escape put the form away and keep the list, and any road off
the page drops it. Both rows are in all six catalogues. Red first:
`the_phones_albums_page_asks_for_a_name_and_creates_a_collection` failed on the creating frame still
painting the page it was given (the grid is the next frame, so `Nothing matches these filters` was absent
from a tree holding `Create`, `Cancel` and the handoff's sentence), then on the list row reading
`Trips, 0` rather than `Trips, 0 photos`, and now walks row → form → refused empty `Create` → typed
name → Enter → created and open → `Cancel` → Escape → Escape. Still server-only and M8's: `New Album`,
`Upload` and `Auto-upload`.

**The phone's grid plays the reference's slideshow, and a tap ends it (2026-12-03):** `grid.tsx` puts the
slideshow's play control on the chrome's trailing edge (770–775), offers it only while `displayImages` is
non-empty and no selection is up (695–728, 762–768), and `playSlideshow` (352–356) opens `/viewer` on
`displayImages[0]` with `slideshow: '1'`; `viewer.tsx` starts the chrome down (675, 682), holds each still
for `DEFAULT_SLIDESHOW_STILL_MS` (3000 ms in `slideshowPrefs.ts`) and advances with
`(index + 1) % ids.length` (982–1051), while `toggleChrome` turns the show off on a tap (802–808) and
`pinchEnabled`/`doubleTapEnabled` stand down while it runs. The phone's grid had no such control and its
viewer no clock. The top bar (`crates/ui/src/shell.rs`, `top_bar`) now paints `Play slideshow` beside the
`Select` pill while the grid holds photographs, no selection is up and the scope is not the rejects bin;
`phone_play_slideshow` opens the order's first frame, hides the chrome and arms
`PHONE_SLIDE_SECONDS = 3.0`. `photo_view` advances before it reads the frame, wraps to the first at the
end, keeps the strips down and repaints on the interval; `photo_page`, `open_detail` and
`photo_close_to_grid` restart or clear the show, a tap on the picture stops it and brings the strips back,
and the pinch/double-tap gesture stands down while it runs. `Icon::Play` (44 in `ALL`) over the new
`assets/icons/play.svg`, and the row `Play slideshow` is in all six catalogues. Red first:
`the_phones_grid_plays_a_slideshow_from_its_first_frame` failed on the grid's missing `Play slideshow`,
then on the memory's dropped `2 photos` when the control was first drawn in the canvas header (it moved to
the top bar for that reason), and now walks selection-off → play → first frame with the strips down →
4 s, 8 s and 12 s frames (advance, advance, wrap) → tap stop → 18 s (stopped, strips hidden).
`scripts/maestro/phone-slideshow.yaml` walks the same road on the booted iPhone 17 simulator and is green:
`Play slideshow` → `Preview of.*` with no `Back to the grid` → a tap → `1 of 6` with the strips up and the
filmstrip back → `Back to the grid` → `Library`; the screenshot it leaves was read by hand and removed.
Gates: `cargo test -p sortlens-ui --lib` (397 passed), `cargo clippy -p sortlens-ui --all-targets --
-D warnings`, `cargo fmt --all -- --check`, `cargo xtask ci` and `cargo xtask deny` (exit 0, the lock
untouched). Both physical phones still report `unavailable`, so the simulator is the only device witness.
Known deviations: the show starts from the order's first frame with no selection, and the three-second
interval is a constant rather than a stored preference. Still open: the overflow menu beside the play
control (781–800) and the album hero's compressed header.

**The phone's grid opens its album's own menu, and a collection deletes from it (2026-12-03):** `grid.tsx`
puts a second glyph on the chrome's trailing edge beside the play control (779–786) whose press opens
`AlbumOverflowMenu` (`src/components/AlbumOverflowMenu.tsx`): a header naming the album with its count, then
`Share`, `Add Photos` and `Show Map`, plus a destructive `Delete Album` for a collection and
`Restore All`/`Delete All` in the recycle bin; `onShareAlbum` (357–367) shares the first frame only,
`onAddPhotos` (369–374) says `From Library, tap Select, choose photos, then Collection to put them here.`,
and `onDeleteAlbum` (386–408) asks `Delete “{title}”? Photos will stay in your library.`, deletes the
collection and calls `router.back()`. The phone's grid had the play control and the run's overflow but no
menu for the scope itself, so a collection could only be deleted from the desktop's multi-row menu.
`top_bar` (`crates/ui/src/shell.rs`) now paints `Album actions` (`Icon::Ellipsis`, 45 in `ALL`, over the
new `assets/icons/ellipsis.svg`) beside the play control while the grid holds photographs, no selection is
up and the scope is not the rejects bin; `phone_album_menu_page` paints the handoff's page and
`UiState.phone_album_page` its `Actions`/`Delete` flag: the header names the scope from its own memory,
collection or folder (`phone_album_title`) with `phone_album_count_text`, the rows are `nav_row`s — `Share`
pushes `Action::SharePhotos` for the whole scope, `Add photos` says the handoff's sentence through the
notice bar — and `Delete Album` appears for a collection only, asking `collection_delete_label(1)` with the
photos-stay sentence before `delete_collections_now` runs the same executor the multi-row menu uses; the
page closes, clears the scope and lands on Albums, where the receipt says `Collection deleted — the photos
stay in the library`. `phone_page_open`, `dismiss_top_window` (Delete → Actions → None) and the
window-grew-past-the-phone block all carry the flag, and the three rows are in all six catalogues. Red
first: `the_phones_grid_opens_its_album_menu_and_deletes_the_collection` failed on the grid's missing
`Album actions`, then on the landing assertion (`No collections yet`, a label Albums never paints), and now walks ellipsis → header
(`Trips`, `2 photos`) → `Share` → `Add photos` → `Delete Album` → the question → `Delete` → the set gone
and Albums up. Gates: `cargo test -p sortlens-ui --lib` (398 passed), `cargo clippy -p sortlens-ui
--all-targets -- -D warnings`, `cargo fmt --all -- --check`, `cargo xtask ci` and `cargo xtask deny` (exit
0, the lock untouched). No device or simulator walk this tick: the installed simulator build predates the
menu, so the shell test is the only witness. Known deviations: the header has no cover thumbnail, `Share`
carries the whole scope where the handoff shares its first frame, `Add photos` is the sentence rather than
an alert, the delete lands on Albums rather than the screen the album was opened from, and the destructive
row is not tinted. Still open: the album hero's compressed header, `Show Map` (which needs a
collection-scoped places read), the recycle bin's `Restore All`/`Delete All` and a Maestro flow for the
menu.

**The phone's recycle bin restores and deletes all its rejects from its menu (2026-12-03):** the handoff
passes `mode='recycle'` from the bin (`grid.tsx:852–853`) and `AlbumOverflowMenu` (85–107) swaps its album
rows for `Restore All` (`arrow-undo-outline`) and the destructive `Delete All` (`trash-outline`), each
disabled at zero; `restoreAll` (550–584) asks `Restore all {n} rejected photos to your library?` and
chunks `batchSetFlag(ids,'unflagged')`, while `deleteAll` (587–620) asks `Permanently delete all {n}
rejected photos from disk?` and chunks `batchDeleteImages`. The phone bin painted only the collection's
rows, so there was no way to clear or delete its rejects. `phone_album_menu_page` (`crates/ui/src/shell.rs`)
branches on `state.flag_filter == Some(Flag::Reject)`: the header is `Rejects` with
`phone_album_count_text`, the rows are `Restore All` (`Icon::Undo`, 46 in `ALL`, over the new
`assets/icons/undo.svg`) and `Delete All` (`Icon::Trash`), and `Share`/`Add photos`/`Delete Album` are
withheld, while the grid keeps the ellipsis in the bin (the bin needs it, `grid.tsx:852–853`) and still
withholds its play control. `Restore All` asks `restore_all_question(total)` with its one/other forms,
says `The photos stay on disk; this only clears their reject flag.`, runs `Engine::flag(&phone_scope_ids(..),
Flag::None)` and leaves `restored_notice(n)`; `Delete All` runs the run's own `delete_count`/
`DeleteMode::ALL`/`changed_on_disk_warning` question over the whole scope and hands it to
`Engine::delete_photos`, so the audit, the batch record, the Trash move or tag and the receipt are the cull
pipeline's own and a refused batch keeps the question up. `dismiss_top_window` steps both questions back to
`Actions`. The six rows (the two labels, both forms of the restore question, the delete question and the
sentence) are in all six catalogues. Red first:
`the_phones_recycle_bin_restores_and_deletes_all_its_rejects` failed on the bin's missing `Album actions`
and then on the absent rows, and now walks the ellipsis, `Rejects`/`3 photos`, `Restore All` → cancel →
confirm (`Restored 3 photo(s)`, page closed, rejects cleared), `Delete All` → `Tag only, move nothing` →
`Delete` (`Deleted 3 photos`, a receipt, the files still on disk). Gates: `cargo test -p sortlens-ui --lib`
(399 passed), `cargo fmt --all -- --check` and `cargo xtask ci` (exit 0); no device or simulator walk this
tick. Known deviations: the questions ask `Restore all {n} photo(s) to your library?` and `Delete all
rejects?` where the handoff names rejected photos, the receipt is the shell's `Restored {n} photo(s)`/
`Deleted {n} photos` rather than the handoff's alert text, and `Delete All` offers the tag-only mode the
reference lacks. Still open: the album hero's header, `Show Map` and the cover thumbnail.

**The release workflow's iOS test reads a Windows checkout (2026-12-03):** `ci (windows-latest)` failed in
`the_release_workflow_packs_and_attaches_the_ios_bundle` because the test searched the workflow's LF job
headers in bytes a CRLF checkout does not have; `release_workflow_jobs` (`xtask/src/ios.rs`) settles the line
ending first, and `the_release_workflow_reads_with_windows_line_endings` failed on the unnormalised reader and
passes now. The `deny` job's yanked `pin-project-lite 0.2.18` landed in the entry above; the remaining red
is the on-device/simulator pass.

  **The device bundle installs (2026-11-30):** `cargo xtask ios device` now asks cargo for the iOS static
  library only (`cargo rustc --crate-type staticlib`), so the Android dylib's Keychain symbols no longer
  fail the link; the signed bundle installs on the paired iPhone with `devicectl`, and its first launch
  waits on an unlocked phone.
**A device build is a package, not a folder (2026-12-02):** `cargo xtask ios device` now clears any
signature and provisioning profile an earlier owner pass left in `target/ios/device/Sortlens.app`, links the
fresh bundle and packs it into `sortlens-<version>-ios-unsigned.ipa` beside it — a stored zip whose members are
`Payload/Sortlens.app/…` through a temporary file, so an interrupted pack never leaves half an archive under
the name. The name says `unsigned` because this repository has no Apple identity and invents none; the run
prints what the package is and what installing still needs, and the release workflow's new `ios` job builds and
uploads it without a certificate, account or secret.

  **The phone's grid has pull-to-refresh (2026-12-02):** a Library grid pulled straight down from its top raises
  a spoken `Pull to reload` capsule, turns it into `Release to reload` at 64 points and, on the lift, asks the
  host to re-read the library; a grid scrolled away from its top leaves the pointer to scrolling, and a range
  paint, a scrub or a pinch takes it instead. The host's `reload_photo_library` no longer returns before it looks
  at the app's own folders when PhotoKit cannot read, so the pull re-reads a Files-only phone's folders and only
  then takes the Photos branch. A pull and `More`'s `Reload library` ask the same host action.

  **The square grid at rest stopped asking egui to discard its frame (2026-12-03):** the pull-to-refresh
  slice left one unconditional `request_discard` in `square_grid`, so a grid that no finger touched asked
  egui for a second layout pass every frame and, three frames in a row, egui painted its `PERF WARNING`
  into the frame; that is the banner CI's `screenshots` job compared `library-square-charcoal` and
  `library-square-paper` against, and it is a second pass a phone in the square layout paid for every idle
  frame. `phone_pull_update` already reads the offset `square_grid` set on the same pass, so the call is
  gone and the pull and range tests still pass without it.
  `the_phones_square_grid_at_rest_asks_for_no_second_pass` failed on `["a phone grid read its frame"]` and
  passes now.

  **The viewer and the run share through the system's sheet (2026-12-03):** the viewer's overflow now leads with
  `Share` above `Info` and `Export…`, and the selection page's `Share` row hands over the whole ticked run, in both
  cases with the library's own file rather than the handoff's downloaded JPEG preview.
  `apps/sortlens-mobile/src/share.rs` resolves each frame through the engine, keeps the readable ones in the run's
  order and counts the rest; one sheet carries the run, nothing readable refuses with `Nothing to share: the chosen
  photos have no readable files`, and the host's `sortlens_mobile_share_files` bridge in `ios/main.m` presents a
  `UIActivityViewController` from the foreground scene's topmost controller (anchored for an iPad's popover), while
  every other host answers `Sharing is not available on this phone` and the desktop says `Sharing is the phone app's;
  the desktop exports copies`. Six rows joined all six catalogue files, and the host's routed-key sweep now reads
  `share.rs`. Tests: `the_phones_viewer_shares_the_frame_it_has_open`,
  `the_phones_selection_overflow_shares_its_run`, `one_sheet_carries_the_runs_readable_files_in_its_order`,
  `a_run_with_no_readable_file_asks_for_no_sheet`, `a_refusal_from_the_sheet_is_the_runs_answer` and
  `the_share_sheet_is_absent_on_a_host_without_one`, with the two shell tests red against the disabled rows. Gates:
  `cargo test -p sortlens-ui --lib` (393), `cargo test -p sortlens-mobile --lib` (114), `cargo test -p xtask` (84),
  `cargo clippy --all-targets -- -D warnings`, `cargo fmt --all -- --check`, `cargo xtask docs` and `cargo xtask ci`
  (exit 0). Not run: the on-device pass (both phones `unavailable`, no signing identity), `cargo xtask screenshots`
  (the known font-gap baseline) and `cargo xtask deny` (the known AppleDouble advisory-cache parse).

**The run's Delete asks, then runs the cull batch's executor (2026-12-03):** the selection page's overflow now
carries `Delete` above `Cancel` in both scopes, and its page names the count, the two modes (`Move to the Trash`,
`Tag only, move nothing`) and the changed-on-disk warning before its one `Delete` answer calls
`Engine::delete_photos`, the same executor a cull batch uses, so the audit, the `Flag::Reject` on every applied
frame and the `DeletedBatch` the receipt's `Restore` reads are one path rather than a second delete. `Cancel`,
Escape and the host's back return to the run's actions with the run and its files untouched; a refused batch says
why and keeps the run; the receipt opens on the frame after the answer and the rejects bin's `Restore` takes the
frames back. No new catalogue rows: the desktop's Delete dialog supplied all six. Files:
`crates/ui/src/shell.rs`, `MOBILE_PLAN.md` (M2) and this row. Tests (fail-then-pass):
`the_phones_selection_overflow_deletes_the_run_through_its_own_question` failed at the missing row, then at the
absent receipt when the click took the mode instead of the answer; it now proves the count, both modes, the warning
and `Cancel` with the files on disk, then `Tag only, move nothing`, the answer's receipt, the closed page, the empty
run, both files on disk and both frames at `Flag::Reject`. Gates: `cargo test -p sortlens-ui --lib` (394),
`cargo test -p sortlens-mobile --lib` (114), `cargo test -p xtask` (84), `cargo clippy --all-targets -- -D
warnings`, `cargo fmt --all -- --check`, `cargo xtask docs` and `cargo xtask ci` (exit 0). Not run: `cargo xtask
screenshots` (the known `CRAFT_FONTS_DIR` font-gap baseline), `cargo xtask deny` (the known AppleDouble
advisory-cache parse) and the on-device pass (both phones `unavailable`, no signing identity).

 **The phone's grid opens on the album hero and its title takes over as it scrolls (2026-12-03):** `grid.tsx`
measures the hero as 38% of the window (`HERO_HEIGHT`, 56), starts the compact title's fade 150 points above
the hero's bottom (`TITLE_FADE_START`, 57) and finishes it 56 points above it (`TITLE_FADE_END`, 58);
`chromeTitleStyle` (654-683) interpolates one name's opacity from 0 to 1 over that band, and `AlbumHero`
(951-1005) paints the scope's cover behind the name with the count under it, while the whole library, which
pushes no title, keeps its tab header. The phone's grid had only the header's small title and the strip's
count, and nothing moved with the photographs. `crates/ui/src/shell.rs` now has `phone_hero_scope` (memory,
collection, non-empty folder, keyword or the rejects bin), `phone_hero_open` (the phone, `View::Library`, no
search, a scope, at least one photograph and no collapse in hand), `phone_hero_height` (38% of the content
area clamped to 140-360), the fade band's three readers, `phone_hero_update` to carry the hand-off with
hysteresis (a wheel back to offset 0.5 expands the hero, the fade's end collapses it, so the scroll's own
clamp cannot bounce an exact threshold), `phone_album_hero` to paint the scope's first frame through
`thumbnails` (or an `IMG` placeholder and a `Cover of {title}` name), the dark plate, the title at 21 points
and the count at 12.5, and `PHONE_HERO_BAND` (56) beside `HEADER_COUNT_GAP`. The hero is the canvas's first
row rather than part of the scroll area, so the scroll bar and scrubber stay pinned while the cover travels
with the photographs. A phone scope's header title is now `phone_album_title` (the collection, folder,
keyword or memory's name, or `Rejects` in the bin) rather than `view_word`, and its compact form fades in
over `phone_hero_fade`, named with `accesskit_node_builder` because a label widget publishes its text as the
node's value rather than its name. `Cover of {title}` joined all six `crates/ui/src/i18n/*.tsv` catalogues.
Red first:
`the_phones_grid_opens_on_the_albums_hero_and_its_title_takes_over_as_it_scrolls` failed on the absent hero
heading (`Trips`), then on the compact title's name after the wheel, and now reads the heading role,
`Cover of Trips`, exactly one `40 photos`, the hero above the first cell, a wheel past
`phone_hero_fade_end(778.0)`, the hero gone with the compact `Trips` no longer a heading and one count, then
the library's own `Library` header with no `Cover of Library`. Gates: `cargo test -p sortlens-ui --lib` (400),
`cargo test -p sortlens-mobile --lib` (114), `cargo clippy --all-targets -- -D warnings`, `cargo fmt --all --
--check`, `cargo xtask ci` (exit 0) and `cargo xtask snapshot` (every published output unchanged). Not run:
`cargo xtask mobile android` (this Mac's NDK still lacks `aarch64-linux-android-clang`), `cargo xtask
screenshots` (the known `CRAFT_FONTS_DIR` font-gap baseline) and the on-device pass (the paired iPhone 15
reports `unavailable`, so the hero is read in the tree the host consumes). Known deviations: the hero is
clamped to 140-360 points where the handoff uses the window's 38% unclamped, the count reads `{n} photos`
rather than the reference's `N Items`, the cover is the scope's first frame rather than a separate hero
asset, and `Show Map` and the cover thumbnail remain absent. Files: `crates/ui/src/shell.rs`, the six
`crates/ui/src/i18n/*.tsv` files, `MOBILE_PLAN.md` and this row.

**The phone's album menu shows the map of the album's own places (2026-12-03):** the handoff's `grid.tsx`
pushes `/places` with the album's `collection_id` or `folder_ids` (376–386), `AlbumOverflowMenu.tsx:126–133`
keeps `Show Map` between `Add Photos` and the destructive `Delete Album`, and `places.tsx:150–215` passes
both to `api.getMapImages` and fits the map to the list it returns; the phone's menu had no row, and Places
was the whole library. `UiState.phone_places_scope` holds the scope's clusters, built once at
`PHONE_PLACES_ZOOM` from `Engine::located()` narrowed by `phone_scope_ids` — only for a collection or a
non-empty folder, since a memory or keyword grid passes neither and gets the whole library; and
`phone_album_menu_page`
hands them over on `Show Map` (`Icon::Pin`, closed menu, page open). `phone_places_page` reads the scope or
the whole library and hands its count to `places_page_body` and `phone_places_map`, and every way out —
back, `Close`, a tapped pin, a widening window and `activate_view`'s `Places` — clears it, so only `Show
Map` narrows the page. `Show Map` joined all six catalogues. Red first:
`the_phones_album_menu_shows_only_its_scopes_places` failed on the leaked whole library's `3 photos` and
then on the absent row, and now walks the album's `2 photos`, `Brighton, 2 photos` and `Map of 2 photo(s)`
with the other town out, the whole-library `3 photos` with it back, and `More`'s `Places` row. Gates:
`cargo test -p sortlens-ui --lib` (401), `cargo clippy --all-targets -- -D warnings`, `cargo fmt --all --
--check`, `cargo xtask ci` (exit 0) and `cargo xtask snapshot` (unchanged). Not run: `cargo xtask mobile
android` (the NDK's missing `aarch64-linux-android-clang`), `cargo xtask screenshots` (the known
`CRAFT_FONTS_DIR` font gap) and the on-device pass (both phones `unavailable`). Known deviations: `Back`
lands on the grid rather than the menu, and the menu's cover thumbnail remains absent. Files:
`crates/ui/src/shell.rs`, the six `crates/ui/src/i18n/*.tsv` files, `docs/MOBILE_PLAN.md` and this row.

 - **New direction, 2026-11-28:** replace the current desktop-shaped phone UI with the Rust-based,
    phone-first app described in [`MOBILE_PLAN.md`](MOBILE_PLAN.md), including secure access to a user's
    servers. Its reference-app source is readable as of 2026-11-29: M0 has audited the viewer, the swipe
    review, the Info sheet, the album/folder grid route, the Library tab's timeline, the Albums tab
    (`(tabs)/albums.tsx`), the Search tab (`(tabs)/search.tsx`), the For You tab
    (`(tabs)/for-you.tsx`), the places screen (`places.tsx`), the Stats screen
    (`stats.tsx`), the People screen (`people.tsx`) and login (`login.tsx`). The People list is
    server face groups and the engine has no faces, and login is a username/password gate over the
    handoff's plaintext server, so neither the albums page's People row nor that login screen ships
    before M8's phone-side pin storage and credential storage; the server client remains too. The phone's viewer
    now names the date or place on its top strip, names the weekday in the two-to-six-day window, and
    opens the Info sheet from that line, its grid now paints a selection range from a held drag,
    keeps scrolling while the finger rests at the grid's edge, walks the handoff's 6/5/4/3/2 column
    ladder one step per two-finger pinch (kept in its settings file), offers the handoff's four Library
    zoom levels (Years, Months and Days bucket the lattice under 36-point date headings with the
    handoff's item counts; All Photos stays the flat grid and the default), and its selection bar now
    opens the run's own overflow page (Favorite/Unfavorite as the handoff's
    five-star rating, Add to Collection over the library's collections, and Restore in the Rejects
    scope, and Delete, whose own question runs the cull batch's executor; the remote viewer's Share still
waits on a remote-file fetch),
and its grid now opens on the album's hero, whose cover, name and count hand over to the compact chrome
title as the photographs scroll past, and its album menu's `Show Map` hands that album's own ids to the
Places page,
    and its search screen now ships that tab's local half
    (Recents, clear, and the results count), its For You now ships the card feed's keyword albums and
    memories, its Places page now opens on the map canvas (the shipped Natural Earth land with credited,
    tappable pins grouped in the handoff's 75-point screen cells, at most 80 densest first, so a shallow
    camera merges two places into one pin whose count adds them and whose tap opens the handoff's cluster
    sheet — the count, the coordinate they average to, and their photographs in three columns; the canvas
    pans under a finger, pinches deeper and fits again from its locate control, and its top-right stack
    carries the handoff's style control, whose online styles ask before fetching a tile, draw OpenFreeMap
    through the host's wgpu renderer with the map's own attribution once accepted, and otherwise keep the
    credited shipped land),
    its Stats page now reads the dashboard as phone-first cards, and its Albums page now carries the
    tab's Keywords chips (over the engine's own vocabulary, capped at the handoff's forty, each
    opening the grid scoped to its tag), its Utilities rows (Stats, Swipe, Favorites, Recents,
    Picks and Recycling Bin as the app's Insights, Cull, Rated, Recents, Picks and Rejects) and its
    Media Types rows (Photos, RAW and Videos over the engine's three media kinds, each row counting the
    local catalog and opening the grid filtered to that kind), and its Library now rides the handoff's
    right-edge position scrubber (a 36-point thumb over a 2-point track and a 22-point finger strip, a
    `1,234 / 5,678` caption over the relative date, the newest and oldest month at the ends, revealed by
    movement and hidden 1.1 s later), and that Library now stretches under a pinch at the handoff's
    clamped 0.78–1.28 live scale, eases back over 350 ms, and re-scrolls by the photograph that was
    at the top when a committed step changes the column count, and its review now asks a second time
    before `Apply` moves a reject to the Trash (the first tap opens a question naming the count and
    bytes, `Cancel` returns to the mode choice, and `Tag only` still applies in one tap) and reopens a
    session restored from a previous run on the frame it stopped at with its staged decisions, and its
    Stats page now counts `Review progress` from the catalog itself — the distinct photographs carrying
    a rating, a flag or a label, with the reference's kept/rejected bar and its
    Kept/Rejected/Favorited/Rated figures; a skip writes nothing, so the skipped share stays a recorded
    gap. **The phone's bar now carries the handoff's own destinations (2026-11-30):** Library, For
    You, Albums and Search, with `More` keeping the five views the row leaves out; Albums opens the
    M5 page from the tab instead of a `More` row, Search opens its screen from the tab instead of the
    top bar's glyph, and the desktop bar and the 600–820-point collapsed menu are unchanged. Its map's
    top-right stack now carries the handoff's style control, and an online style asks before a tile is
    fetched: `Not now` keeps the credited offline land, `Use online map` draws OpenFreeMap through the
    host's wgpu renderer with the map's own attribution, and the credit always names the frame that was
    drawn (2026-11-30; `MOBILE_PLAN.md`, M7). A failed online map now says why under the credit and offers a
    44-point Retry that rebuilds it at its last camera, so the phone never falls back silently (2026-11-30;
    `MOBILE_PLAN.md`, M7). Its paired desktop token now lives in the iOS Keychain — a 0600 fallback file where
    no bridge has landed — instead of the settings document, and a token an older build left in
    `config.toml` is moved there and cleared on open (2026-12-01; `MOBILE_PLAN.md`, M8); Android's Keystore
    bridge is still owed and has no host yet — this repository carries only the cargo-apk manifest and the
    native activity, no Java or Kotlin layer to land a JNI bridge in. The server's pairing code and each device bearer token now draw 32 bytes from
    the operating system's CSPRNG, a failing source refuses to pair, and a wrong code is compared
    without an early exit (2026-12-01; `MOBILE_PLAN.md`, M8). The server can now serve TLS 1.3 with
    `--tls`, minting one P-256 identity beside the library and printing its SHA-256; the shared client
    transport pins that digest and refuses any other certificate before a request is written
    (2026-12-01; `MOBILE_PLAN.md`, M8). The phone now keeps the printed digest in its platform vault
    beside the token, adopts a hand-written `tls = "sha256:…"` line out of `config.toml` on the first
    frame, and its `DesktopLink` speaks only the pinned wire once it holds one — pairing, the connection
    test and every upload of a send run (2026-12-01; `MOBILE_PLAN.md`, M8). The pairing screen now asks
    for the printed fingerprint beside the address, port and code, refuses malformed digits before a code is
    spent, and keeps a pairing's digest only beside the token it returned (2026-12-01; `MOBILE_PLAN.md`, M8),
    so a pinned wire is typed on a screen instead of written into `config.toml`. The phone now also pairs with
    a random installation id, and the server revokes that installation's previous token when it pairs again,
    so a reinstall replaces the old credential instead of leaving it valid (2026-12-01; `MOBILE_PLAN.md`, M8).
    A `--bind lan` start now serves the pinned TLS identity the server prints unless `--allow-plaintext-lan`
    asks for plain HTTP, and every start prints one `deployment` line naming what it exposes, so a LAN link
    is never mistaken for one reachable from the Internet (2026-12-01; `MOBILE_PLAN.md`, M8). A
    `--announce` start now sends one UDP beacon on port 51827 carrying its name, served port and pinned
    digest, and the phone's pairing form lists what it heard and fills the address, port and fingerprint
    from one tap; discovery is opt-in on the server, the beacon is never a credential, a paired digest
    is still the wire's authority, and one announcement is one row whichever local interface heard it
 (2026-12-01, with the duplicate collapse on 2026-12-02; `MOBILE_PLAN.md`, M8). A send run that loses its paired desktop
    no longer dies at the first refused connection: it waits (four more tries, 500 ms doubling to an 8 s cap),
    retries the same photograph under the same transfer id so the resumable upload continues from the server's
    received count, paints "Waiting for the desktop — attempt n of m…" in Settings → Send to desktop with Stop
    still offered, and ends the run with one reason only when the retries are spent; a server identity that is
    not the pinned certificate is refused at once and never retried (2026-12-01; `MOBILE_PLAN.md`, M8).
    A paired phone can now read the desktop's catalogue a page at a time — `library.page` through the
    allow-list under the token's `read` scope, the rows a grid needs with the whole filtered total beside
    them, one worker thread and one read at a time, an answer for another offset refused, and a refusal
    carried as a sentence instead of an empty library. `More` now opens that page as a screen of its own:
    its header names the phone's own library as the way back and the paired desktop and its host:port as
    the source, its two-column cells carry the desktop's filenames and either a decoded thumbnail or a
    letter placeholder, its count and reading/refusal/empty sentences say what is happening, and `Load
    more photos` asks for the next page. Thumbnails travel over `GET /thumb/<id>/<edge>` at a 320-point
    edge, one worker at a time; the link's byte cache and the shell's texture window are both bounded at
    64 FIFO rows (the request queue at 128), a failure is forgotten per row, and back closes only the
    screen, keeping the page and restoring the local bar in the same frame. A remote cell's tap now opens
    the phone's viewer onto the desktop: a 1024-edge preview read over the same pinned, paired wire (one
    worker at a time), the local viewer's black field and glass back, and a strip naming the file,
    `Paired with <host>:<port>` and its place in the whole filtered library (`22 of 412`). A refusal is a
    sentence that leaves the viewer up, a late answer for a row already left is dropped rather than painted
    on the next, and back returns to the shelf page kept underneath. The desktop is now one of the bar's own sources (2026-12-02): a paired phone grows a
 `Desktop` tab beside `Library`/`For You`/`Albums`/`Search`, the desktop screen keeps the bar up
 rather than standing it down, that tab stays chosen while its rows are up, the phone's own
 destinations leave the desktop's page (one tap and the held page is back without a second read),
 and the page's first unanswered frame says the library is being read instead of calling it empty.
 The desktop's shelf now asks with the grid's own question (2026-12-02): `library.page` carries the
 portable half of the phone's filter and its sort — never the phone's root, folder, collection or ids —
 so the rows and the `{position} of {total}` count are the desktop's filtered library, a held page is
 re-read when the question changes, and the shelf packs by the phone's square column ladder or the
 grid's justified rows rather than a fixed two-column page (`MOBILE_PLAN.md`, M8). Its search now matches what the handoff's server matches (2026-12-02): `Filter::text` reads a keyword as well as the file name and path, so the phone's Search screen — and the desktop's search field — find a photograph by a word it was tagged with, which the audit of `browse.py`'s unified search had left out of the earlier mapping (`MOBILE_PLAN.md`, M0 and M5). A paired phone now reaches a named desktop as well as a typed one (2026-12-02): every transport resolves the typed host, walks each address the system returns inside its own connect timeout, and a name it cannot resolve answers "the desktop's name … could not be found on this network" instead of a resolver refusal; the pinned digest, not the name, still decides trust, so a VPN or tailnet address works while the handoff's `tailscale serve` TLS-termination route is recorded as incompatible with pinning rather than adopted, and NAT traversal without a VPN is not implemented (`MOBILE_PLAN.md`, M8). **The remote viewer now writes ratings and flags back to the paired desktop (2026-12-02;
`MOBILE_PLAN.md`, M9).** The phone's black field traded its read-only strip for the handoff's
Favorite toggle beside the phone's own Pick and Reject: `crates/remote/src/client.rs` gained
`Client::rate`/`Client::flag` (the registry's `photo.rate`/`photo.flag`, one row, under the token's
existing `annotate` scope, returning the desktop's `changed` count), `apps/sortlens-mobile` gained one
annotation worker and `AnnotationWrite`, and the shell gained `RateRemote`/`FlagRemote`, a glass bar
and `RemoteSaved`. The bar paints the desktop's answer, never the tap: 5 stars toggle, the same star
clears to 0 as `ios-app/app/viewer.tsx` does, Pick/Reject are one toggle that becomes Unflag, a write
in flight says `Saving on the desktop…` and refuses a second tap, and a refusal paints the desktop's
reason while leaving the row as the desktop holds it. A stored answer also moves the held page row,
so the shelf shows it on the way back. Tests: the client's one-row write and no-count refusal, the
phone's three writes against a fake API server including a zero-count refusal, and the shell's
Favorite/Pick/Reject, saving, refusal and second-tap behaviour. Six catalogues carry the new sentences and the `Unflag` label.

**The remote viewer now writes the colour label and the keywords too (2026-12-02; `MOBILE_PLAN.md`,
M9).** The bar's fourth control, `Info`, opens the page the handoff puts behind its overflow: the row's
label as `None` plus the five colours (the active one toggles back to `None`) and its keywords as chips that
remove their word, beside a field that adds one. `crates/remote/src/client.rs` gained
`Client::label`/`Client::keyword` under the same `annotate` scope and the same changed-count rule
(a blank word is not a write), and its page parser now carries `label` and `tags`, which `library.page`
already serialized. `apps/sortlens-mobile` gained `AnnotationWrite::{Labelled, Keyword}` on the one worker,
and the shell gained `LabelRemote`/`KeywordRemote`/`RemoteInfo`, `RemoteSaved::{Labelled, Keyword}` and
`phone_remote_info_page`, which is modal in the tree and closes on back before the photograph. Tests: the
client's two one-row writes and the blank-word no-op, the phone's fake-server write and row update, and the
shell's Info page — tap Green asks and paints nothing until the answer, the active Green asks for None, a
keyword chip removes, the field adds, and one back closes the page. Six catalogues already held the rows.
The on-device pass remains open (2026-12-02; `MOBILE_PLAN.md`, M8).
**A page the phone read from the desktop is still on the shelf after a relaunch (2026-12-02;
`MOBILE_PLAN.md`, M0/M8).** The M0 audit read the handoff's backend data model, its write APIs and its
settings storage and named the one gap it could close without a schema decision:
`ios-app/src/hooks/useBrowse.ts` keeps the last browse windows on the phone itself (180 rows, eight
questions, folder/path/GPS/camera/keywords stripped), while this build kept the page in memory only.
`apps/sortlens-mobile/src/page_cache.rs` writes the answered first page to `Cache/remote-page.json`
(at most 180 rows, keyed by the desktop's host, port, filter and order, holding no token, no path and no
photograph), `DesktopLink` writes it on every landed page and paints it under the existing refusal
sentence when a later launch cannot reach that same desktop, `forget` removes it with the token, and a
torn file reads as no snapshot. `RemotePage`/`RemotePhoto` gained serde rather than a second wire format.
Tests: `a_page_the_phone_read_once_is_still_on_the_shelf_after_a_relaunch` (write, restore, another
question, another address, forgotten pairing, no cache) and the four `page_cache` tests. The on-device
pass remains open.
**A landscape phone keeps the phone's viewer, and its chrome fits the short edge (2026-12-02; `MOBILE_PLAN.md`,
M2's viewer).** The handoff's `ios-app/app/viewer.tsx` fits the corner controls and the filmstrip to a
landscape screen (`fitLandscapeChrome`, 85–140); this shell measured a phone from width alone against
`NARROW_BELOW = 600`, so an 874×402 landscape phone painted the desktop detail panel instead of the viewer.
`shell::show` now also calls a window a phone when the host reports a bottom inset, `ChromeLayout` and
`chrome_layout` reproduce the handoff's shrink (the corner control `round(h*0.09)` clamped 30–40, the thumb
`round(h*0.1)` clamped 30–44, two points given back up to sixteen times until both bands and a 72-point date
line fit), and the top strip, the caption's truncation and the filmstrip read that one layout — the portrait
phone keeps its 64-point strip, 66-point filmstrip, 36-point pill, 40-point overflow and 52-point thumb.
Test, red first: `the_phones_viewer_chrome_fits_a_landscape_frame` (the desktop panel and no `Back to the
grid` on the first run; now the portrait sizes, a 32-point pill, a 36-point overflow and a 40-point thumb in
a 60/48-point band on an 874×402 frame, the position still `1 of 3`, and a tap on a thumb paging to `2 of 3`).
The on-device landscape pass remains open.
**A remote change the desktop cannot take is held on the phone, not lost (2026-12-02; `MOBILE_PLAN.md`, M9).**
M9's last unchecked item was offline editing, and the reference app has no annotation queue to port
(`sortlens_pending_photo_deletes` in `clearLocalAppData.ts` records deletions only), so this is the plan's own
requirement. `apps/sortlens-mobile/src/pending.rs` holds at most 32 `Edit { id, kind }` values in
`Cache/remote-edits.json` — a fact per row, no token and no photograph, written with a temp file and a rename,
bounded by dropping the oldest, and read back only for the desktop it was made against. `send.rs` now tells a
desktop that could not be reached (`ClientError::Connection`/`Address`, held and retried) from one that refused
(every other answer, including a zero changed count, never retried); a tap while a write is in flight or while
anything is held joins the queue, a second tap on the same fact replaces the held one, and the queue flushes when
the desktop answers a page, a preview or a write — the head is retried with its own order kept, so a change that
fails again returns to the front rather than behind newer taps. `forget` and re-pairing to another desktop clear
it. The shell gained `RemoteSaved::Held` and `RemoteView::held`: the row keeps the desktop's last known state,
the bar says `Waiting for the desktop…` in both the portrait strip and the landscape fit, and only a stored answer
moves the row. Tests, red first: `a_change_the_desktop_cannot_take_is_held_and_goes_when_it_answers` (it failed
with `Refused("could not reach the server…")` before the hold; now a closing socket is `Held`, the fact is on
disk, a relaunch still holds it, a page that lands leaves the row on the desktop's 2 stars, the retry is the held
`photo.rate`, then the row moves to 5 and the file says the queue is spent), `a_held_change_says_the_phone_is_waiting_instead_of_moving_the_row`,
and `pending`'s round trip, torn file, 32-edit bound and same-fact replacement. Six catalogues carry
`Waiting for the desktop…` and the queue-full sentence. The on-device pass remains open.
**One announcement is one discovery row, whichever interface heard it (2026-12-02; `MOBILE_PLAN.md`, M8).**
`crates/remote/src/discovery.rs` collapsed repeats by the whole `Found` value, source address included, so a
desktop announcing on both the broadcast address and loopback appeared twice in the pairing form; that made
`cargo xtask ci` red at `a_listening_phone_hears_the_desktop_that_announced_itself` (`left: 2, right: 1` on
`127.0.0.1` and the LAN address). `Finder::read` now collapses by the parsed `Beacon` and keeps the loopback
source when the copies differ only by interface, the address a simulator or local test can reach; the test
asserts the one-row property before indexing, so it no longer depends on how many interfaces the host has up.
Red first, then green (3 discovery tests), and the full `cargo xtask ci` is green again. The on-device
discovery pass remains open.
**The handoff's feature-comparison claims are now checked against this build (2026-12-02; `MOBILE_PLAN.md`, M10).**
Its 21 capability rows resolve to 12 backed, 2 partial and 5 unsupported, with Android and sharing already
honest `❌` absences. Backed: desktop, iOS in development, existing folders, albums/collections, tags and XMP,
search by name/path/keyword, the map, the timeline, duplicate and blur scanning, local-first offline use and
culling. Partial: AI has the object detector and CLIP-style embedder but no face grouping (`crates/ai`; SL-F11
waits on M10), and video has poster frames but no playback (`docs/FEATURES.md`'s open question). Unsupported:
computer browser access, the browser app itself (deliberately not built), automatic upload to a selected album
(the phone's send is a manual, resumable run), local multi-user accounts (SL-I13 is M9) and Docker install (no
Dockerfile in `git ls-files`). The eight "Where Sortlens differs most" bullets were read the same way; browsing
and culling are backed, "separate local accounts" is not, and "iOS browsing and automatic uploads" is half
backed. The table is recorded as the handoff's claim, not this replacement's parity, so M10 does not repeat an
unbacked row.

   **The phone gets its own backup and restore, into a folder of its own (2026-12-02; `MOBILE_PLAN.md`, M10).**
The shared Settings page painted `Back up library…`/`Restore into a folder…` on a phone, but the host's
wildcard answered "That is not available on the phone yet" because the desktop's `rfd` save and folder
pickers have no phone counterpart. `apps/sortlens-mobile/src/backup.rs` now writes through the desktop's own
`Engine::export_backup` into a stamped `…-sortlens-library.backup` in the phone's backup folder (Documents on
iOS, `data_dir/Backups` elsewhere), never replacing an earlier archive; `latest` orders the folder and
`restore` calls `Engine::import_backup` into a fresh `Restored <stamp>` folder beside it, so the open catalog
is never written and the desktop's restore-into-a-folder safety is kept. The shell gained the phone-only
`Backup` page (the two Settings rows, the pixels-not-copied note and the separate-folder rule), opened from
`Action::Backup` and driven by `BackupNow`/`RestoreBackupNow`. Tests, red first:
`a_backup_is_a_new_file_each_time_in_the_phones_folder` (failed against the stub with `first backup: "not
implemented"`; now two files, the first untouched, `latest` the second) and
`a_restore_unpacks_beside_the_library_and_leaves_the_open_catalog_alone` (failed with `backup: "not
implemented"`; now the open library keeps its later rating while the restored folder reopens at the backup's,
and a second restore gets its own folder). Six catalogues carry the new sentences. `cargo xtask ci` is green;
the on-device Files/Documents round trip remains open.

 Its on-device pass is still open. M4's implementation is
    complete; its on-device pass over the four levels, the pinch and the scrubber is still open, and M6's remaining halves (the on-device pass and
    the cross-device and pending-write rules) follow. The
    screenshots are visual evidence,
    not a complete feature inventory. The entries below record the existing implementation, not completion of the replacement.
    A loopback transport is plaintext unless the server is started with `--tls`; a `--bind lan` start is
    TLS unless `--allow-plaintext-lan` names the plaintext wire. Neither mode is safe to expose to the
    Internet; the server now prints that limit on every start, reconnect and named-address resolution have landed, and NAT traversal without a VPN remains unimplemented and is recorded as a limit rather than a feature.
  - **Shipped 2026-11-24:** the crate (`cdylib` + `staticlib` + `rlib`), the shared `App`, the Android
    (`android_main`) and iOS (`sortlens_ios_main`) entry points, where the library and the camera roll live,
    `cargo xtask mobile`, and a CI job per platform. Verified: the crate builds and its tests pass on the host.
  - **Shipped 2026-11-24 (settings):** the choices the phone's shell offers are kept in the suite's own
    `craft-settings` document — `config.toml` in the app's private directory, beside the library and never
    inside it — so the theme, density, layout, motion and order chosen on the phone reopen with it. The file
    goes through the same store the desktop uses (`apps/sortlens-mobile/src/prefs.rs`): it saves on a
    debounce, because an OS that ends the process mid-session must not lose a choice already tapped; a damaged
    file is moved aside with the "Settings could not be read in full" notice; an id from a later build reads
    as its default; and keys the phone does not understand survive its saves, so a file shared with the
    desktop keeps the desktop's settings. Tests: every id round-trips one variant at a time through the real
    file, the action→id mapping is driven through `Action` itself (a missing arm fails), and the settings sit
    outside the catalog.
  - **Shipped 2026-11-24 (phone width):** a window narrower than 600 points is a phone, decided once per frame
    before anything paints (`NARROW_BELOW` in `crates/ui/src/shell.rs`). The two docks are put away so the grid
    gets the screen instead of being squeezed to nothing; the bar drops the wordmark and "Local library" and
    keeps the mark, the search field sized to the room its glyphs leave (with the palette's chord dropped from
    the hint, and the field itself dropped below 140 points) and five glyphs — library sheet, inspector,
    export, notices, settings — because the keyboard overlay and the appearance popover are about keys a phone
    does not have; the read-only warning becomes the same sentence in a glyph's hover. Opening either dock makes
    it a sheet the width of the screen, draws no canvas behind it, and closes the other dock by construction
    (`toggle_left`/`toggle_right`/`open_right`). Visual proof: two new baselines, `phone-charcoal` and
    `phone-sidebar-charcoal`, at 390×780, painted by the same harness as every other scene, and no earlier
    baseline moved — the check that 900 points and up are unchanged. Tests: a phone frame opens on the grid with
    every bar control on screen, each dock opens and closes from its own glyph one at a time, and a 900-point
    window keeps both docks and its wordmark.
  - **Shipped 2026-11-24 (phone canvas):** the grid is now the point of the screen. The far-edge rail stands
    down while the inspector is put away — a tenth of a 390-point screen spent on a tool the bar's own inspector
    glyph offers — and keeps its post beside the open sheet, where it is the tab switcher: a tap changes the
    tool without closing and reopening the sheet (the earlier "close-then-reopen" note was wrong; the test
    drives the tap). The canvas's gutter narrows to 10 points. The filter strip keeps no count on a phone — the
    canvas header's count is the same number on the same screen — and its chips sit closer, so eight chips plus
    `Clear` wrap into two rows instead of three; the strip's bottom edge is at ~150 points, where the desktop
    layout spent ~190 before the first photograph. The bottom bar's tray is the phone's: the pill's buttons sit
    tighter, the keyword count steps aside (the inspector's Tags tab is one tap away), the density slider
    yields to the header's own glyph, and every control it paints is on the screen — the desktop pill's last
    flag button ran thirty points off the edge. Tests: a populated 390-point canvas proves the rail's column
    empty, the strip's card at its full width and two chip rows, the tray unclipped and the header intact
    (name, count, sort, both grid glyphs); a 900-point window keeps its rail, its strip summary and its pill;
    the sweep that checks the count never lands on a chip now mirrors the shell (absent under 600, measured
    above it). Both phone baselines regenerated and read: three photo columns, a two-row strip, the tray inside
    the screen, the sidebar sheet the width of the screen.
  - **Shipped 2026-11-24 (send from the app):** Settings → Send to desktop is the phone's half of the
    protocol. Unpaired, it is the address the desktop's Sync screen shows, the port, the connection test —
    `GET /health`, no token (SL-J07), run on the typed address and port alone before any code is spent, on its
    own thread, saying which address answered or why none did and storing nothing either way — and the
    six-digit code; paired, it names the desktop and offers Forget, a progress line naming
    the photograph it is on, Stop, and Send the selection with a keep-or-remove switch. The queue
    (`sortlens_remote::send`) owns one worker thread, so no frame blocks; the shell polls its report and takes
    the finished run's outcome once. The switch rides on each item: after the ack, the app hands the cleared
    ids to `Engine::delete_photos(..., Trash)` — the same audited path the desktop applies a cull with — so an
    unreachable desktop removes nothing, Stop removes only what already landed, and a file whose bytes moved
    since the scan is refused rather than deleted. The desktop's Sync & devices section is not painted on the
    phone (its host cannot serve) and this one is not painted on the desktop. Tests: a real-TCP fake upload
    server proves both keep and remove, a missing file fails alone, cancel stops between items and an
    unreachable desktop ends the run with one reason; the link pairs through a fake `/pair` server and keeps
    the address with the token, and its connection test answers through a fake `/health` server before any
    code is typed, storing nothing either way and standing down while a pairing runs; the shell drives the
    connection test, Pair, Send, Stop and Forget at phone width, and proves each
    width paints only its own section.
  - **Shipped 2026-11-24 (the phone's trimmed font set):** a phone build that embeds craft-fonts
    embeds only the faces the shipped interface languages need. `CRAFT_FONTS_SCRIPTS` — a comma- or
    space-separated list of ISO 15924 codes — is read by `crates/ui/build.rs`, whose parser and
    selection rules live in `crates/ui/src/font_manifest.rs`, a module `cargo xtask fonts` includes
    too, so a build and its report cannot disagree about what a manifest line means or which faces
    survive. `cargo xtask mobile` passes exactly `PHONE_SCRIPTS` (`Latn`, `Zsym`, `Arab`, `Jpan` —
    the interface's own two plus every shipped language's, a table a test holds to the picker) so a
    phone binary leaves out whole families it could never paint (the manifest's Hangul face, for a
    build that ships English, Arabic and Japanese) while a desktop build leaves the variable unset
    and embeds the whole manifest. A requested script no face covers is refused by name (a typo is
    refused before anything is embedded), and both the build report and `cargo xtask fonts` refuse a
    set that misses a script the interface ships. Verified end to end against a fixture checkout:
    the filtered build's generated table carries the five faces the filter keeps and not the
    Hangul one. Tests: manifest parsing, selection, the typo refusal, the coverage validation, the
    phone script set's definition, and a filtered build naming every shipped script.
  - **The APK in the release workflow shipped and is proven by a real run 2026-11-25.** A release run (a
    `v*` tag, or a manual dispatch that stops before `publish`) builds `sortlens-mobile` into an APK on
    the `aarch64-linux-android` target with `cargo apk build --release` — the crate's own
    `package.metadata.android` is the specification cargo-apk reads, so a manifest change and the package
    cannot disagree. `cargo apk` aligns and signs it with a per-run keystore, named to it through
    `CARGO_APK_RELEASE_KEYSTORE`/`_PASSWORD` (a release build refuses to sign without them), and the
    workflow then proves the signature with `apksigner verify` before attaching the file beside the
    desktop archives. A sideloaded APK needs no signing identity; a key that lets one release update
    another in place is a release secret the owner can add. Two failures the first dispatches found are
    now rules `cargo xtask workflows` enforces with tests: a build step with no keystore variable (the
    APK job stopped at `cargo apk`'s last step), and an `upload-artifact` `path` holding two globs on one
    line (the action splits `path` on newlines, so all three desktop jobs uploaded nothing, warned, and
    passed — a tag run would have attached nothing). Run 45527734155 (commit `09cd112`) is green through
    every job, `publish` skipped as designed, the log shows `Signing ... with keystore` and
    `Signer #1 certificate DN: CN=Sortlens` (SHA-256 `61be0349…`), and four artifacts exist where there
    were none: `android-apk` 71.3 MiB and one archive per desktop target. The checker also refuses a
    `publish` that never downloads what it attaches (the same `publish` step order the bug crossed), a
    release with no `apksigner verify`, and a flow list — which caught `needs: [build, android]`, and
    fixed a `verify` job that had never run and was missing the Linux windowing headers `cargo xtask ci`
    needs on Ubuntu. The `publish` job itself still waits for a tag, which is a person's decision.
  - **The APK leg compiles: the phone's trash is a folder move (2026-11-24, the same day).** The first
    release-workflow run caught what a `cargo check` never links into view: the `trash` crate does not
    compile for `aarch64-linux-android` (no freedesktop trash there). `Mode::Trash` on Android and iOS
    now moves the file into the library's own `.sortlens/trash` — the name `crates/scan` skips — with
    the same re-check (`audit_one`), the same size verification and the same receipt; `undo` refuses a
    trash receipt on every platform, so nothing a mistake could recover is destroyed, and the file sits
    in the folder for a person to bring back. The dependency is target-gated to the platforms the crate
    speaks (`trash` 5.2 out of the workspace table), `move_to_phone_trash` is compiled and tested on the
    host everywhere (move, relative path, size-refusal, receipt), and `crates/engine`'s scan test holds
    the cross-crate contract: a library containing `.sortlens/trash` scans clean with the folder
    refused, not descended into. `docs/BEHAVIOUR.md` §3 says what the trash mode does on a phone.
  - **The iOS host launches on the current SDK and builds in one command (2026-11-28).** `cargo xtask ios sim`
    builds `sortlens-mobile` for the simulator, writes the bundle metadata (scene manifest, Photos and
    local-network usage descriptions, orientations, launch screen), compiles `ios/main.m`, links the Rust
    static library against the SDK `xcrun` reports, installs and launches `app.sortlens.mobile`; `cargo xtask
    ios device` links the same bundle for the device and stops before signing. `ios/main.m` adopts the scene
    lifecycle iOS 26 requires: the manifest names its delegate, and a `-[UIWindow initWithFrame:]` bridge gives
    winit 0.30's scene-less window the foreground `UIWindowScene` (winit 0.31's scene and safe-area API replaces
    it). The old launchable bundle had falsified `LC_BUILD_VERSION ... sdk 18.0`; this links Xcode 27.2's SDK
    27.2, stamps `minos 15.0`, and launches. The installed bundle's log names `app.sortlens.mobile-default` as
    its scene; a prototype of the same bridge measured the Dynamic Island's insets (62 top, 34 bottom) where
    the scene-less window reported zero. The task sets `IPHONEOS_DEPLOYMENT_TARGET=15.0` so cc-rs's C objects
    no longer carry the SDK's 27.2 stamp (the link is warning-free). Tests in `xtask/src/ios.rs`: the plist keys
    and usage strings, the host implementing the delegate the plist names, the link naming the given SDK with
    no platform override, both architectures and platform parsing. Still open: a real-device launch (needs the
    owner's bundle-identity decision and signing), and simulator interaction beyond `Add Folder…` (that tap
    works; `Not now` and Search did not respond on 2026-11-28); the host's surface sizing is fixed below, and
    the launch report now carries the scene transitions below.
  - **A launch that died leaves a report the simulator command reads (2026-11-29).** `simctl launch` returns a
    process id, not a frame, so a host that quit at launch used to look like a launch; the scene and GPU
    fixes before this were found by hand. `apps/sortlens-mobile/src/launch.rs` writes a capped (8 KiB),
    atomically replaced `launch-report.log` in the app's private directory — `launch` before `crate::run`,
    `run` with eframe's error, `panic` from a hook that records before the default hook still prints — with
    microsecond timestamps so a same-second relaunch cannot inherit an older failure. `cargo xtask ios sim`
    takes the data container from `simctl get_app_container`, waits up to ten seconds for a line from this
    launch, lets a newer failure win, and fails with the app's own words; no report is a death before Rust.
    Tests: ordering, an older failure not counting, a damaged line, the cap, one-line panics, the entry
    point's hook → launch → run → failure order, and the command's path contract. Verified on the booted
    iPhone 17 simulator (iOS 27.0, Xcode 27.2): `cargo xtask ios sim` built, installed and launched pid
    46597 and printed the newest report line; the container held the matching `launch` line. Still open:
    the failure path end to end and a real-device launch.
  - **A resume is a report line now (2026-11-29).** The launch report knew `launch`, `run` and `panic`, so an
    app that came back to the front after Files or Settings looked exactly like one that had never left.
    `apps/sortlens-mobile/src/launch.rs` adds `foreground`/`background` events and `record_scene` over the
    same capped, atomically replaced file; `entry.rs` remembers the host's directory and exposes
    `sortlens_mobile_scene_foreground`/`_background`; `ios/main.m` reports the generation it just counted from
    `sceneDidBecomeActive` and the last one it answered from `sceneDidEnterBackground`, so the report number is
    the same one `activation::Generation` gives the app. A transition before the directory is chosen is dropped
    rather than guessed. Tests: both events carry their count and neither is a failure, one line per transition,
    the Rust calls sit inside the delegate methods and the directory is remembered first, and `xtask`'s reader
    names both words. Verified on the booted iPhone 17 simulator (iOS 27.0, Xcode 27.2): `cargo xtask ios sim`
    printed `the newest report line is foreground`; opening Settings and returning then wrote `background  left
    the front at activation 1`, followed by `foreground  activation 2`. Still open: a real-device launch (the
    paired iPhone 15 is `unavailable`), and a departure iOS skips when it ends the process directly.
  - **The phone shell lays itself out inside the safe areas; the host's surface size was the blocker this
    exposed (2026-11-28).** `App::ui` reads egui-winit's `SafeAreaInsets` (62 top / 34 bottom on the iPhone 17
    simulator, zero on desktop and Android), clamps them in `content_rect`/`safe_bands`, gives the shared shell a
    child `Ui` over the visible area, paints the reserved strips in the bar chrome instead of end-of-screen black,
    and sets `UiState::safe_bottom` so the notice toast clears the home indicator. Tests cover portrait and
    landscape rects, a desktop with no insets, insets larger than the window, and the toast's phone geometry. On
    device the app's own coordinates are proven right by the trace: `insets=SafeAreaInsets(..top 62, bottom 34)
    screen=[[0,0]-[402,874]] content=[[0,62]-[402,840]]`. **The blocker this exposed was the host's surface:** the
    pinned winit fork's iOS `inner_size()` returns the safe-area size (402×778), so eframe configures the wgpu
    surface at 1206×2334 while the window's `CAMetalLayer` is 402×874 with `contentsGravity=resize`; the frame is
    magnified ~1.124× and its bottom ~96 pt (including the shared bottom bar) is cropped. An app-side
    `pixels_per_point` compensation was tried and reverted (it compounds egui's zoom and rescales the insets), so
    the fix belongs in the fork (window bounds for `inner_size`, `safe_area()` reported separately) or in eframe's
    surface sizing. Device verification of the phone shell therefore stayed open until the fix below.
  - **The host surface-size blocker is fixed (2026-11-28).** The pinned winit is vendored at `vendor/winit`
    (documented in `PATCH.md`) with one iOS geometry change: `Window::inner_size()` and `inner_position()`
    return the window's full screen frame, while egui-winit keeps reading `keyWindow.safeAreaInsets`
    independently, so the shell still lays out inside 62/34 pt. eframe now configures the wgpu surface at
    1206×2622 for the 402×874 window, matching the `CAMetalLayer`; the 1.124× magnification and the missing
    bottom bar are gone. Verified on the booted iPhone 17 simulator (iOS 27.0): `cargo xtask ios sim` built and
    launched, and the 1206×2622 screenshot shows the Library pill and the whole bottom bar inside the window.
    Touch works through `Add Folder…`: a Maestro tap started a scan, showed `Indexed 0 photos in Documents`
    and raised the notices badge from 2 to 4. Taps on `Not now` at three positions and on the Search field
    changed nothing visible, and the notices bell did not open; those controls are open. The screenshot also
    shows the desktop welcome card still clipped at 402 pt, which is M2's phone-first shell. Tests:
    `xtask/tests/vendored_winit.rs` fails if `inner_size` sizes from the safe area again; `cargo test -p
    xtask` (60 pass), the targeted clippy gates pass, and the full `cargo xtask ci` passes.
  - **The phone's first screen is phone-shaped, and Files is the way in (2026-11-28).** A window narrower than
    600 points now paints `welcome_add_phone` in `crates/ui/src/shell.rs` instead of the desktop card: one
    column the phone's width, `Welcome to Sortlens` at 26 points, the two promises wrapped, a full-width
    accent `Add photos` row 48 points tall, a 44-point `Not now`, and the formats line wrapped below — the
    desktop card (420-point promise block, 130×30 `Add Folder…`) is untouched, so 900-point windows do not
    move. The quiet library after `Not now` keeps an entry point another way, because a phone has no toolbar
    where the desktop keeps its Add Folder: `phone_add_prompt` paints `No photos yet` and the same action.
    `Add photos` is the host's existing `Action::PickFolder` (iOS scans the app's own Documents folder through
    `places::photo_roots`), and the generated bundle now enables `UIFileSharingEnabled` and
    `LSSupportsOpeningDocumentsInPlace`, which is what puts `Sortlens` under `On My iPhone` in Files and
    lets a photo be read where it lies. Verified on the booted iPhone 17 simulator (iOS 27.0, `cargo xtask
    ios sim`): the 1206×2622 screenshot shows the unclipped card and full-width rows; a tap on `Add photos`
    indexed `icon.png` from the app's Documents (the repository's own icon, copied in as a fixture — no user
    photo) and the grid painted the thumbnail under `1 photo`; the installed `Info.plist` reports both keys
    `true`. **The previous entry's `Not now`/Search taps were a measuring error, not a shell defect:** the
    percentages came from a scaled preview, so egui got `pos=(160,480)` while `Not now` occupies
    `[[129,468.7]-[191,492.7]]`; a tap on that centre logs `hovered=true clicked=true` and dismisses the card.
    Tests: three phone tests in `shell.rs` (words inside the window, the accent row at least 44×300 points, the
    press dismisses and leaves the quiet action, `Add photos` asks for `PickFolder`) and `xtask`'s
    `the_files_app_can_reach_the_phones_photo_folder`; `cargo test -p sortlens-ui` (300 pass), `cargo test -p
    xtask` and `cargo xtask ci` pass.
  - **The iOS host publishes an accessibility tree (2026-11-28).** `apps/sortlens-mobile` enables
    `eframe/accesskit` on the iOS target alone — a workspace-wide enable hits eframe's `compile_error!`
    because `accesskit_winit` rejects Android's native-activity backend. eframe builds the
    `accesskit_winit` adapter, whose iOS backend subclasses the winit view and publishes egui's tree
    through UIAccessibility. Verified on the booted iPhone 17 simulator (iOS 27.0): Maestro could not find
    `Welcome to Sortlens` before the change and found it after, then tapped the named `Not now` control
    (not a coordinate) and asserted `No photos yet`. `cargo xtask mobile` still checks the Android target
    and the `aarch64-apple-ios` device target, so Android keeps its native-activity backend. Test:
    `the_ios_host_builds_the_accessibility_tree_but_android_does_not`. A real VoiceOver pass on a device
    remains open with M10.
  - **The phone wears a phone's bottom bar, not the desktop's (2026-11-28).** Below 600 points
    `crates/ui/src/shell.rs` paints `phone_bar` — a 54-point row of four fingertip destinations (Library,
    For You, Cull, Insights) drawn as a glyph over a name with the current one filled in `t.selection`, and
    `More` whose popup still lists all nine destinations, so the phone gives up width and not reach. The
    notice toast clears the phone's 54 points instead of the desktop's 40. Desktop windows, and the
    600–820-point collapsed menu, are unchanged. Verified on the booted iPhone 17 simulator (iOS 27.0):
    `cargo xtask ios sim` built, installed and launched the app, the 1206×2622 screenshot shows the new
    row under the grid with `Library` filled, and a Maestro flow tapped `Insights`, `For You` and
    `Library` by accessibility label (every step COMPLETED, the last asserting `Welcome to Sortlens`).
    Test: `the_phones_bar_is_a_thumb_row_that_still_reaches_every_destination`
    paints the shell in the 402×840 content rectangle, requires each tab's word inside the bar, requires the
    chosen fill at least 44 points tall, presses `For You` through the shell and asserts the view changed,
    then opens `More` and finds the five destinations the row leaves out. **Open at the time (fixed
    2026-11-28, below):** `More`'s list painted but its rows did not reach the accessibility tree Maestro
    reads (`assertVisible: "Soft Focus"` failed with the menu open; the bar's tabs matched by label), so
    VoiceOver could not use `More` yet. This is not
    the reference's Library / For You / Albums row: Albums does not exist until M5, and Search is still the
    top bar's field.
  - **Search is a phone screen, not a field the bar drops (2026-11-28).** Below 600 points the bar's field
    is dropped under 140 points, which left a 402-point phone unable to search; the bar now carries a
    magnifier (the icon set's forty-second glyph, `assets/icons/search.svg`) whose tap replaces the bar with
    `phone_search_bar` — one field the width of the phone and `Cancel` on a 52-point bar. The query is
    `state.search`, so the grid narrows live; opening asks for the caret, and `Cancel` clears the query and
    gives the bar back. The desktop field, wordmark and palette are untouched (a hardware keyboard's ⌘K still
    gets the bar's field). Verified on the booted iPhone 17 simulator (iOS 27.0): `cargo xtask ios sim` built,
    installed and launched it, and a Maestro flow tapped `Search photos` by accessibility label, asserted
    `Cancel`, typed `zzzz` and watched `1 photo` become `0 photos` (a live filter, not a mock), then tapped
    `Cancel` by label and saw the count and the bar return — every step COMPLETED, with the repository's own
    `icon.png` as the fixture, never a user photo. Test:
    `the_phone_opens_a_full_width_search_field_that_cancel_clears`; the dock test now counts the extra
    glyph. **Open:** recents and an indexed result list are M5's.
  - **`More`'s destinations reach VoiceOver (2026-11-28).** The phone bar spends five of its nine
    destinations behind `More`, but the popup's painted rows were absent from the iOS accessibility tree:
    `Popup::menu` anchors the popup area's node to the trigger (`anchor_widget`), and `accesskit_ios`
    makes any node with a click or focus action a leaf, so the `More` button hid every descendant. `phone_more`
    now builds the menu with `Popup::new(...)` and names the kind, top-down layout, menu style, gap, width and
    frame explicitly, leaving `anchor_widget` unset; the rows are window children, the paint and actions are
    unchanged, and the desktop's collapsed menu keeps `Popup::menu` (and its keyboard arrow-key entry — the one
    trade-off is that this phone menu no longer takes arrow keys, which touch and VoiceOver do not use). Test:
    `the_phones_more_menu_reaches_the_ios_accessibility_tree` enables AccessKit, opens `More` through the
    shell, applies the same click/focus leaf rule to every ancestor, and requires `Detail`, `Compare`,
    `Places`, `Similar` and `Soft Focus` reachable from the window root; it fails on `Popup::menu` with the
    parent a `Button` and passes on the new construction. On the booted iPhone 17 simulator (iOS 27.0,
    `cargo xtask ios sim`), a Maestro flow opened `More` and asserted `Detail` and `Soft Focus` by
    accessibility label, tapped `Soft Focus`, asserted `More, now Soft Focus`, reopened the menu, visited
    `Insights` and returned to `Library` — every step COMPLETED, the repository's own `icon.png` as the
    fixture, and the 1206×2622 screenshot shows the menu unchanged.
  - **The phone reads Photos on a tap and imports a bounded recent set (2026-11-28).**
    `apps/sortlens-mobile/ios/photos.m` bridges PhotoKit and `apps/sortlens-mobile/src/photos.rs` maps its answers
    fail-closed (`NotDetermined`/`Restricted`/`Denied`/`Limited`/`Authorized`/`Unavailable`). The host hands the
    five functions to Rust before the app starts (`sortlens_photos_install` → `sortlens_mobile_register_photos`),
    so the Rust library carries no PhotoKit symbols and the app link resolves both halves. A tap on `Add photos`
    raises the system prompt only when the person has not answered; the shell reads the answer on the next frames
    and continues by itself, so a grant needs no second tap. Denied and restricted show the Settings guidance;
    limited says the choice is limited and imports what it covers. Up to 120 of the most recent images
    (`photos::IMPORT_LIMIT`) are exported as 1400-pixel JPEG derivatives at 0.82 quality into
    `<data dir>/Cache/photos`, carrying the capture date as EXIF `DateTimeOriginal` and the asset location as GPS;
    names are the capture time plus the identifier's unique leading characters, so re-imports overwrite rather than
    duplicate. `networkAccessAllowed = NO` skips iCloud-only assets that are not downloaded and the notice reports
    `Imported n of total`; originals are never copied out, moved or deleted, and the cache is outside the library.
    Verified on the booted iPhone 17 simulator (iOS 27.0, `cargo xtask ios sim`): the prompt showed the bundle's
    usage sentence and the 9-asset preview; `Allow Full Access` imported all 9 disposable assets (6 stock simulator
    photos plus the repository icon in three rotations) without another tap, the 1206×2622 screenshot shows the grid
    under `9 photos`, the 3.0 MB cache holds unique readable names (`2009-10-09 17-09-20 B84E8479.jpg`), the
    1400×930 derivative keeps EXIF `2009:10:09 17:09:20`, and GPS survived for the five assets that have it.
    Revoking Photos in Settings and tapping again showed the off guidance and added nothing. Tests: the `photos`
    unit tests pin the status mapping and an unknown export state; `the_photo_bridge_is_built_into_the_host` in
    `xtask` requires both host sources, the five symbols and the `main.m` registration. **Open then:** paging past 120,
    cancelling a run, cache eviction, live limited-selection changes, videos/RAW/HEIC handling, and the real-device
    library (M10).
  - **Paging past the first 120 photos (2026-11-28).** `sortlens_photos_export_page(directory, limit, offset)`
    fetches the whole image library without `fetchLimit`, stores its size in `g_library_total` (read by
    `sortlens_photos_library_total`, the sixth registered bridge function), and exports only the window the caller
    asks for; `photos::has_more(next, total)` compares the assets the pages attempted with the library's own
    count, so an unreadable asset is passed over rather than retried. The phone advances the offset by each page's
    attempted count and sets `UiState::photo_more` only while a page follows, which is what makes `More`'s
    `Load more photos` row appear; the tap is `Action::LoadMorePhotos` and the host does the reading, so the shell
    stays out of the cache, and the end of the library (or lost access) withdraws the row. Verified on the booted
    iPhone 17 simulator (iOS 27.0) with 139 disposable assets: the first import read 120 photos, `More` →
    `Load more photos` → `Indexed 19 photos in photos` → 139 photos, then a second `More` no longer offered the
    row; the container held 139 distinct derivatives. Tests: `the_phones_more_menu_offers_more_photos_only_when_the_host_has_them`,
    `another_page_is_offered_only_while_photos_follow_it`, and the bridge test requires the paged signature, the
    library-total symbol and that the fetch has no `fetchLimit`. The three new sentences have rows in all six
    catalogues.
    - **The imported-photo cache is bounded (2026-11-28).** Paging wrote every derivative into `Cache/photos` forever.
    `apps/sortlens-mobile/src/photos_cache.rs` keeps it inside `BUDGET_BYTES` (256 MiB, about six pages): `plan`
    removes the oldest capture dates first — the bridge names each file `YYYY-MM-DD HH-MM-SS <id>`, so the names sort
    like the clock — and stops as soon as the cache fits, while the newest dated derivative is never removed, so a
    zero budget still leaves one preview; an undated name waits until every dated derivative has gone. `evict` counts
    only regular files directly in that folder (`DirEntry::metadata` follows no symlink and descends no directory),
    treats a missing folder as an empty cache, and counts an unremovable file instead of aborting. The host runs it
    in `import_photo_library` before a page starts and only while no engine scan is running, so a derivative under a
    scan is never removed; one page is the most the cache can exceed the budget by, and a failed pass does not refuse
    the import. Tests: 7 new `photos_cache` tests (budget boundaries and early stop, newest-survives, undated order,
    the pass's byte accounting and a spared directory, a missing folder, a symlink's target), 4 red first;
    `cargo test -p sortlens-mobile` 39 pass, clippy/fmt and `cargo xtask mobile ios`/`android` pass. Not watched on the
    simulator because exercising 256 MiB needs more disposable media than the policy test is worth; real-device
    cache behaviour stays M10's.
  - **The page a relaunch resumes is the page paging stopped on (2026-11-28).**
    `apps/sortlens-mobile/src/photos_page.rs` stores the paging cursor — the assets the pages attempted plus the
    library's own count when its last page finished — in `<data dir>/photo_page`, writing a temporary file and
    renaming it over the old one, so a process the OS ends mid-write leaves the previous cursor; `read` treats an
    unparseable or zero-offset file as no cursor rather than guessing an offset into someone's library. The host
    reads it at launch (`App::new`), offers `More` → `Load more photos` only while Photos may still be read and the
    saved count says a page follows, restores `import_offset` so that tap continues instead of starting over,
    clears the file on `Add photos` (the newest page) and when the end of the library withdraws the row.
    Verified on the booted iPhone 17 simulator (iOS 27.0, `cargo xtask ios sim`) over the previous tick's 139
    disposable assets: a clean container's first page wrote `120 139`; a relaunch showed 120 photos and the row
    before any import tap; the tap read the remaining 19 (139 photos, cursor file gone); a further relaunch no
    longer offered it — every Maestro step COMPLETED. Tests: 6 new `photos_page` tests (round trip, end and
    shrunken library, revoked permission, unparseable files, the atomic replace leaving no temporary, clearing a
    missing file), 3 red first; `cargo test -p sortlens-mobile` 45 pass, `cargo clippy -p sortlens-mobile
    --all-targets -- -D warnings` and `cargo fmt -p sortlens-mobile -- --check` pass, `cargo xtask mobile` and
    the full `cargo xtask ci` pass (Android and desktop builds unchanged). **Open:** cancellation, live
    limited-selection changes, videos/RAW/HEIC and a real-device library (the offset seam this entry named is
    closed by the next bullet).
  - **A page starts after a photo, not after an index (2026-11-28).** `apps/sortlens-mobile/ios/photos.m` sorts
    the library into one explicit total order — newest capture time first, ties broken by descending
    `localIdentifier` — and pages by the *key* of the last asset the previous page attempted
    (`sortlens_photos_export_page(directory, after_time, after_identifier, limit)`), so a library edited between
    two pages neither skips a photo (the deletion case, where an offset starts one asset late) nor re-reads one
    (the addition case). The finished page reports its key (`sortlens_photos_export_cursor`) and whether an asset
    follows (`sortlens_photos_has_more`), so the offer is the library's current answer rather than a saved count.
    `photos_page.rs` saves the key in a versioned four-line file (`sortlens-photo-page/2`) atomically; the
    previous build's two-number offset file reads as no cursor, never as a key at epoch zero. Verified on the
    booted iPhone 17 simulator (iOS 27.0): 120 photos of 139 imported, one disposable JPEG added to the library
    (140, newest), `Load more photos` imported exactly 19 — derivative write times 120 at 16:32:55 and 19 at
    16:33:41, so no first-page file was rewritten — the oldest derivative is present, the new photo is correctly
    not imported (it is newer than the seam), and a relaunch offered no row. Tests: 45 in `sortlens-mobile`
    (six `photos_page` against the new format, sixteen unparseable files including the old offset pair; the
    whole-key rule and the off-iOS contract in `photos`), the `xtask` bridge test now pins the key signature and
    both new symbols, clippy/fmt clean, `clang -fsyntax-only -Wall -Wextra` compiles the bridge,
    `cargo xtask ci`, `mobile ios` and `mobile android` green. No real device
    (the paired iPhone 15 is `unavailable`) and the deletion side of the seam is reasoned, not played, because
    `simctl` cannot delete a Photos asset.
  - **A running Photos import stops on the person's tap (2026-11-28).** The phone's `More` menu offers
    `Cancel import` in place of `Load more photos` while `UiState::photo_importing`; the tap is
    `Action::CancelPhotoImport` → `photos::cancel()` → the bridge's `sortlens_photos_cancel_export`,
    which sets the flag, cancels PhotoKit's in-flight requests by ID, stops issuing, and skips writes not
    started. State 3 maps to `Export::Cancelled`; the host never advances or saves the cursor and scans the
    partial cache dir, and the cancellation notice is held until that scan's `Indexed n` notice so
    `Import cancelled: n photo(s) were read from your library` lands last, with `n` from the new
    `sortlens_photos_export_written` (the progress count also counts cancelled requests). Verified on the
    booted iPhone 17 simulator (iOS 27.0) with 260 disposable assets, 120 newest 3600×2700 fixtures: with
    the host CPU deliberately saturated so Maestro could reach the menu in time, `Add photos` → `More`
    (screenshot: `Cancel import` beside `Reading your most re…` at 0 photos) → `Cancel import` →
    `Import cancelled: 25 photo(s) were read from your library`; the container held 25 derivatives and no
    `photo_page`, the grid read 25 photos, and the notice's 25 reconciles (an earlier run stopped at 16
    derivatives while the progress count said 120, which added the written counter). Tests: the shell
    menu test, the four-state mapping test, the catalogue rows, and the `xtask` bridge contract for the
    cancel/written symbols and `cancelImageRequest`. 45 mobile tests, the bridge test, clippy/fmt and the
    simulator-SDK clang compile pass, and full `cargo xtask ci`/`mobile` are green (the workspace clippy
    caught the desktop's unhandled action arm). Not verified: a real device (the paired iPhone 15 is
    `unavailable`), unloaded interaction timing, and cancel during an iCloud fetch (network is off).
  - **An import says what it wrote, and names the videos it cannot show (2026-11-28).** The finished page's
    notice took the export's attempted count, so 118 written derivatives still read `Imported 120 of 120`; it
    now reads `photos::written()` through a four-variant `page_notice` (first page, later page, nothing
    readable, end), so a later page that wrote nothing says `No photos were readable from your library`
    rather than claiming the library ended. The bridge counts the library's videos once, on the page that
    starts at the newest photo (`PHAssetMediaTypeVideo`, `g_library_videos`), and exports the count through
    the new `sortlens_photos_library_videos`; the first page's sentence now ends `; {videos} video(s) not
    shown in this build`, because the page reads images only. The sentence is held until every scan the page
    queued has finished (`held_import_notice`, shared with the cancellation notice) — the frame that ends the
    photos scan starts the Documents one, and the earlier flush landed between the two and was replaced.
    Verified on the booted iPhone 17 simulator (iOS 27.0, Xcode 27.2): one disposable 1-second H.264 clip added
    with `xcrun simctl addmedia` beside the 260 disposable photos, a clean container's `Add photos` read 120
    photos, the bell's newest row reads `Imported 120 of 120 photo(s); 1 video(s) not shown in this build`, and
    a screenshot loop caught the same sentence as the toast in five consecutive 1206×2622 frames. Maestro
    cannot assert it: the iOS accessibility tree carries the labelled interactive widgets, not painted notice
    labels, so the flow asserts `120 photos` and the notice is proven by the frames. Tests: the write-count
    test, the off-iOS zero for `library_videos`, the catalogue rows, and the `xtask` bridge contract for the
    video fetch, its first-page guard and the new symbol. 46 mobile tests, the bridge test, clippy/fmt clean.
    **Open:** playing a video (this build counts and names it) and a library of only videos.
  - **What happened is in the accessibility tree, not only on the glass (2026-11-28).** The toast and the bell's
    rows were painted labels with no node behind them — the last import's `assertVisible` failed while the
    screenshots showed the sentence. Two causes, both egui's: an area is invisible on the frame it is first
    measured and paints on the next; and a `Window` is focusable while `accesskit_ios` makes any node with a
    click or focus action a leaf, so the bell's window hid every row inside it. `a11y::announce` gives a painted
    sentence its own node (role `Label`, the sentence as its name, `Live::Polite`), the toast's area is
    `Role::Alert`, and the bell is an anchored area rather than a window — same card, rows, ages, `Clear`, plus
    `×` — so its history is reachable. Test `the_phones_notices_reach_the_ios_accessibility_tree` enables
    AccessKit, requires the toast's sentence reachable from the window root on the painted frame with a polite
    live region, then clears the toast and requires the bell's newest row and age reachable with only the bell
    left; it applies the leaf rule to every ancestor, fails on the old window (only `Alerts` reached) and passes
    on the area. `cargo test -p sortlens-ui` 306 pass, clippy and `cargo fmt` clean. **Open:** no simulator or
    Maestro run this tick (the tree is proven in egui's published output, which is what `accesskit_winit`
    publishes), and VoiceOver on a real device stays with M10.
  - **A change to the Photos library reaches the phone without a relaunch (2026-11-28).** `More` offers
    `Reload library` above `Load more photos` when PhotoKit says the library changed under the open app. The
    bridge registers a `PHPhotoLibraryChangeObserver` at launch and counts notifications atomically; the host
    turns that count into one event per change, polls it while it is idle (one wake a second), raises
    `Your photo library changed while Sortlens was open.` once per unanswered change and sets the row. The row
    is `Action::ReloadPhotoLibrary`, which refuses while a page runs or access is gone, forgets the cursor and
    reads the newest page again, so a derivative already held is overwritten rather than duplicated; the
    desktop says reading folders is its own path. The first simulator run earned three fixes: registering at
    the first page missed the change in a session restored from its snapshot (the app makes no page on open),
    one import stacked two sentences on the same change, and the earlier per-frame wake needed a page to have
    run at least once. Verified on the booted iPhone 17 simulator (iOS 27.0, Xcode 27.2): a clean install read
    the newest 120 of 263 photos, `simctl terminate` + `launch` reopened from the snapshot (120 photos, no
    page read), `simctl addmedia` added one 1600×1200 JPEG dated 2027-05-01 while the app was frontmost, the
    bell held exactly one change row, `More` painted the reload above `Load more photos`, the tap read
    `121 photos`, and the container held `2027-05-01 12-00-00 4561A0F7.jpg` beside the 120 earlier
    derivatives. Tests: the change counter, the one-sentence decision, the shell menu test, the catalogue row
    and the `xtask` bridge contract (observer, launch-time registration, readable count). 48 mobile tests, 307
    shell tests, clippy/fmt and the simulator-SDK clang compile pass. **Open:** a real device, a change while
    the app is backgrounded (the next frame reads the same count), an iCloud delivery (network is off), and the
    next M3 gap — a deleted or edited photo keeps its old derivative, because the reload only overwrites the
    newest page.
  - **The phone removes the previews of photos its library no longer holds (2026-11-28).** The reload rewrote the
    newest page but left a deleted photo's JPEG in `Cache/photos` for ever — an orphan with a catalog row of its
    own. The newest page is the only fetch that walks the whole library, so `ios/photos.m` records the names
    the library gives its photos there — the same `SortlensFileName(identifier, creationDate).jpg` the derivatives
    are written under, NUL-separated — and exports `sortlens_photos_library_names(char *, int)`, which reports
    the size it needs rather than truncating, so `photos::library_names()` asks again at 64 KiB or the reported
    size. It answers `None` off iOS, with no newest page this process, no read access, a malformed list or an
    empty library, and `photos_cache::prune` then removes nothing: it takes only a direct `.jpg` regular file
    whose name the library does not carry, counts a failed removal instead of stopping, and survives a missing
    directory. `App` runs it only when `reloading` — set only when a reload actually started, so `Add photos`
    never deletes — and before the page's `scan_roots`, so the engine indexes what the cache now holds. The
    page's sentence gains `; removed {n} photo(s) your library no longer has`, with a row in all six catalogues.
    Verified on the booted iPhone 17 simulator (iOS 27.0, Xcode 27.2) with disposable media: a fresh install
    imported 120 photos; Maestro drove Photos to select and delete `2027-04-01 11-45-00 D0A1B26B`; the relaunch
    raised the change notice; `More` → `Reload library` left the bell row ending `; removed 1 photo(s) your
    library no longer has`, the cache diff lost exactly that preview and gained the 2026-12-01 one that entered
    the vacated slot (120 files, 120 photos in the grid). Tests: four prune cases, the off-iOS `None`, the
    sentence test, the catalogue rows, and `xtask`'s `the_newest_page_records_the_librarys_names_for_the_cache_to_compare`
    (signature, needed-size answer, reset-then-build order before any request, the shared naming). 53 mobile
    tests, the bridge tests, clippy/fmt and the simulator-SDK clang compile pass. **Open:** a re-cropped photo
    keeps its old JPEG (its name does not change); a pruned preview's catalog row stays `missing` until a later
    removal pass; and an empty library removes nothing.
  - **A root left in a data container the install moved is forgotten at launch (2026-11-28).** `simctl install`
    can move the app's data container while its catalog moves with it, and the catalog's roots are absolute paths
    into the container that is gone: a reinstall left the dead `Documents` and `Cache/photos` beside the live ones
    and the grid counted 240 photos (an earlier one 524). The engine cannot see a vanished root — `sync_root`
    marks every file missing and keeps the root — so the host reconciles before it scans anything.
    `places::app_container` recognises `…/Containers/Data/Application/<id>/…`;
    `places::roots_in_previous_containers` returns only a root that is missing *and* names a container other than
    this process's own, and `forget_previous_containers` drops those roots through the engine's audited
    `remove_root` in `App::new`. A root merely absent from the current container (a restore in progress), a root
    whose directory still exists, and a folder outside the sandbox shape are all kept for the person's own Remove;
    the originals are never touched. Tests: the container-shape case, the narrow-drop case, and the red-first host
    test `a_reinstall_that_moved_the_container_leaves_one_root_and_no_duplicate_photos` (a fixture is scanned
    under `…/Application/OLD/Documents`, the container is renamed to NEW, the catalog's saved root proves stale,
    is forgotten, and a rescan of NEW counts one photo under one root). 56 mobile tests, clippy with `-D warnings`
    and the fmt check. A real reinstall in the booted iPhone 17 simulator (iOS 27.0, Xcode 27.2) moved the data
    container `0B18ED70…`→`4B9EC75E…` while the moved snapshot still named both dead roots; the new build's launch
    wrote two `removeRoot` ops (seq 246–247) and the Library read `0 photos`; Maestro tapped `Add photos` and asserted
    `120 photos`, and the snapshot then held 2 roots (only the new container), 120 photos and no old-container path.
    **Open:** a real device (the paired iPhone 15 is `unavailable`); a restore that brings back the same container
    path is kept by design but not played.
  - **A photo that appears below the page seam is read by the newest page (2026-11-28).** A photo selected in
    Photos after the first page (a limited-selection edit) or imported with an old capture date sorts below the
    saved cursor, and the newest page's 120 assets stop above it, so paging never read its derivative. The newest
    page is the only fetch that sees the whole library at once, so `ios/photos.m` now compares it with the list
    the previous newest page left — `g_library_names` in-process, `Cache/sortlens-library-names` after a
    relaunch — builds the 120-asset window into `run`, and appends assets below the window whose names are not in
    the previous list (or are still owed by a cancelled page), each part up to the same limit (at most 240 a
    page); the cursor stays the window's last asset, so the seam is still the next page's resume point. The
    snapshot is written only after the delta drains, so a cancel keeps the whole delta pending; a corrupt or
    missing list means no delta. A
    clean install on the booted iPhone 17 simulator read 120 of 264; a `simctl addmedia` JPEG dated 2001 then
    left 121 photos with `2001-01-01 12-00-00 E3F74D14.jpg` and the cursor still naming `0A54A505…` (time
    1796137200, more 1); two more pages reached 265 with no duplicate names and cleared the page file. A
    terminate + relaunch, a second old JPEG dated 2002 and `Reload library` read exactly one new derivative to
    266 photos, 266 names, the same seam and no duplicates. `xtask`'s
    `a_photo_that_appears_below_the_seam_is_read_by_the_newest_page` pins the path, the parse-before-replace
    order, the below-window/owed rule, the `run` iteration, the bound, the pending list, the seam and the save
    order; 64 `xtask` and 56 mobile tests, clippy, fmt and the simulator-SDK clang compile pass. **Open:** a real
    `PHAuthorizationStatusLimited` selection (the simulator has no photos-limited TCC service, so the old-date
    asset is the equivalent), a real device, and a cancel landing inside a delta page.
  - **A video the library holds is a photo the grid can show (2026-11-28).** The newest-page fetch asked for
    `PHAssetMediaTypeImage`, so the bridge counted videos and named them as a gap the grid could not paint.
    `ios/photos.m` now fetches one `PHAsset` list, keeps images and videos in one `SortlensOrder`, and records
    `g_library_total` from that merged list; the page's existing bounded `requestImageForAsset:` writes an image
    as itself and a video as its poster frame — the same JPEG derivative, EXIF date/place, name, cursor and
    cancellation, and the names list now walks videos too. `library_videos` and its symbol, the `videos` arm of
    `PageNotice::First`, the `video(s) not shown in this build` sentence and its six catalogue rows are gone;
    the first page says `Imported {n} of {total} photo(s) from your library`. `xtask`'s
    `a_video_is_a_photo_the_grid_can_show` pins the merged fetch/filter/total, the shared request and the
    video-bearing names loop, and failed on the old image-only bridge; 65 `xtask`, 56 mobile and 307 shell tests,
    clippy, fmt, the simulator-SDK clang compile, `cargo xtask ci`, snapshot and both mobile targets pass.
    Verified on the booted iPhone 17 simulator (iOS 27.0, Xcode 27.2) with disposable media: after a
    `simctl addmedia` blue H.264 clip dated 2027-06-01, a clean `Add photos` wrote 120 of 268 assets, the cache
    held `2027-06-01 08-00-00 449BBBFF.jpg` (640×360, mean RGB 0,0,255), `Newest first` painted it first, the
    bell said `Imported 120 of 120` with no video clause, `Load more photos` read 240, and a relaunch restored
    240 with one copy. **Open:** a real device; deleting the clip and watching prune; video playback (M4) and a
    library of only videos; an iCloud-only video.
  - **An import counts what it wrote and finishes on a photo it cannot deliver; the HEIC probe (2026-11-28).**
    In `apps/sortlens-mobile/ios/photos.m` the page's result handler ignored `SortlensWriteJPEG`'s answer, so a
    derivative the disk refused still advanced `g_export_written` and the notice claimed a photo the grid did not
    hold; and it returned early on every degraded answer, so an iCloud-only original — a degraded stand-in with
    `networkAccessAllowed = NO` — never resolved and `SortlensFinishIfDone` left the import `Running` for ever.
    The handler now treats a degraded answer carrying `PHImageResultIsInCloudKey`, `PHImageCancelledKey` or
    `PHImageErrorKey` as the last one for its asset: it resolves the asset without writing the stand-in, while a
    non-terminal degraded answer still waits for the final image, and the written counter advances only inside
    `if (written)`. Test `xtask`'s `a_photo_the_page_cannot_deliver_still_finishes_the_page` fails on the old bridge
    at the first key. **HEIC verified, the sideways hypothesis rejected:** a 1400×1050 HEIC with EXIF
    `Orientation 6` added through `simctl addmedia` imported as `2027-09-01 12-00-00 520D5C4C.jpg`, 1050×1400 with
    red top and blue bottom, because `requestImageForAsset:` returns an already-oriented `UIImage`; the derivative
    kept `DateTimeOriginal`. After `cargo xtask ios sim` the reinstalled app (the container moved again) opened
    `0 photos`, a Maestro `Add photos` read `120 photos`, `Load more photos` reached `240`, and the cache held 240
    JPEGs with no zero-byte file. **Open:** a real device; an iCloud-only asset (a simulator library is local); a
    genuinely failed write; RAW (no disposable DNG on this Mac).
  - **Files is a visible door, and a return reads only the folder that moved (2026-11-29).** A fresh install's
    `Documents` folder was empty, and iOS 27 hides an empty file-sharing folder, so `On My iPhone` listed no
    Sortlens. `run` now writes `Put photos here.txt` once with `create_new` (never replacing a person's file), and
    the folder appears in Files as `Sortlens`. The scene delegate counts activations in a C11 atomic and hands the
    count to Rust through `sortlens_mobile_register_activation`; `activation::Generation` answers a count once, and
    `places::FolderWatch` compares each own folder's entry count and modification time on that frame, scanning only
    the folders that moved. The stamps are saved in `own-folders.tsv` beside the library, and a launch is accepted
    as an activation, so a process iOS ended also compares the folder on its next launch. A resume waits while an
    import or scan owns the engine. The welcome sentence and all six
    catalogues now say a copied photo appears on return. Verified on the booted iPhone 17 simulator (iOS 27.0, Xcode
    27.2): after uninstall/reinstall Documents held only the guide and Files showed `Sortlens` with 1 item; two
    disposable solid-colour JPEGs copied into that folder while the app was away appeared as `1 photo` and then
    `2 photos` on returning through the Files status bar, with `Indexed 1 photo in Documents` each time and no
    relaunch. After `simctl terminate`, copies made while the process was gone were indexed on the next launch
    (`4 photos`, then `5`). Tests: `a_phone_folder_gets_one_guide_and_a_person_keeps_their_own_file`,
    `a_folder_is_scanned_once_after_a_photograph_appears`, `a_folder_stamp_survives_a_relaunch`,
    `a_generation_is_one_return_to_the_front`, and xtask's
    `returning_from_files_is_a_counted_activation`. **Open:** a real device; a copy made by the Files UI itself
    (the folder and guide were driven by eye; the writes were host copies into the same folder).
  - **The phone follows the OS's light/dark appearance (2026-11-29).** A phone-first app should not open charcoal
    at noon or paper at midnight, so a new `apps/sortlens-mobile/src/appearance.rs` reads the host's
    `UIUserInterfaceStyle` through `sortlens_mobile_register_appearance` (a C function pointer handed in at launch
    like the PhotoKit ones, so the static library still resolves no platform symbol itself), maps light to Paper
    and dark to Charcoal, and answers a change once. A new saved id, `theme = "system"` (now `prefs.rs`'s
    default), resolves through the phone's answer while every preset still wins — a choice made on purpose outranks
    the OS. `ios/main.m` reads the foreground scene's trait collection and registers a guarded
    `registerForTraitChanges:` handler for `UITraitUserInterfaceStyle` (iOS 17+; 15–16 read the style at launch and
    on the first frame after a resume) that calls `sortlens_mobile_appearance_changed`, and Rust asks for a repaint
    from the context it remembered at launch. Settings paints `Match phone appearance` above the presets only where
    the host can read the style, ticks it instead of a preset while following, and the row persists `system` and
    applies the current preset at once; a preset tap stops the OS overriding it. All six catalogues carry the row.
    Tests: `appearance::tests`, prefs' system-default and preset-vs-OS cases, shell's
    `the_phones_settings_offer_matching_the_phone_only_where_the_host_can_read_it`, and xtask's
    `the_phones_own_appearance_is_read_and_a_change_wakes_the_app` (failed on the old host at
    `static int SortlensSystemStyle(void)`); 72 mobile, 308 shell, 73 xtask, clippy `-D warnings`, fmt, both clang
    syntax checks and `cargo xtask mobile` for both targets pass. Verified on the booted iPhone 17 simulator
    (iOS 27.0, Xcode 27.2): a fresh container opened Paper under a light phone, `simctl ui booted appearance dark`
    re-themed the running app to Charcoal with no relaunch (`light` brought it back), a relaunch under a dark phone
    opened Charcoal, and with `theme = "silver"` saved the app opened Silver under a dark phone and stayed Silver
    when the phone turned light. **Open:** the dialog's rows are not in the iOS accessibility tree — it is an egui
    `Window`, which `accesskit_ios` publishes as one leaf, so Maestro cannot tap `Match phone appearance` and
    VoiceOver cannot walk any of its rows; iOS 15–16's live change; a real device and a VoiceOver pass (M10).
  - **The phone's Settings is a page, and its rows are elements a screen reader can reach (2026-11-29).**
    `egui::Window` publishes its area as a *clickable* `Role::Window`, and `accesskit_ios` publishes any node that
    carries a click or focus action as one leaf `UIAccessibilityElement`, never its children: on the phone the
    whole Settings dialog was a single element named `Settings`, so VoiceOver read the title and nothing else and
    Maestro could not find `Match phone appearance`. A new `settings_page` in `crates/ui/src/shell.rs` paints a
    narrow screen's Settings as a page of its own: a plain `Ui` over the whole content rectangle, which keeps it
    a container; opaque over the library, with a drag-sensing cover under it so a tap on its padding cannot reach
    the grid behind while the cover itself takes no action; a named `Role::Heading` title, a named 44-point
    `Close` in a 52-point header, and the same `settings_body` the window hosts inside a scrolling page that ends
    where the content rectangle does. Desktop and wide windows keep the window and its short-screen ceiling.
    Test: `the_phones_settings_page_reaches_the_ios_accessibility_tree` opens Settings through the bar's named
    glyph and walks egui's published tree under `accesskit_ios`'s leaf rule, requiring `Close`,
    `Match phone appearance`, `Write XMP sidecars beside photos` and `Back up library…` reachable from the window
    root, the title a heading, no `Close window` strip, both named controls inside the phone's content rectangle,
    and `Close` to shut the page; it failed on the old window with every row unreachable. 309 shell, 72 mobile and
    73 xtask tests pass with clippy `-D warnings` and fmt; `cargo xtask mobile ios` type-checks the phone target
    (the Android half needs an NDK this machine does not have). Verified on the booted iPhone 17 simulator
    (iOS 27.0, Xcode 27.2): `cargo xtask ios sim` built and launched the app, and a Maestro flow tapped
    `Settings`, asserted `Match phone appearance` and `Write XMP sidecars beside photos` visible, tapped `Close`
    and asserted the row gone — every step COMPLETED. **Open:** the page is not modal in the tree yet (the bar
    and the grid behind it are still reachable); every other phone dialog is still a window and so still one
    leaf; the language radios still run off the phone's right edge on one unwrapped row; a real-device VoiceOver
    pass.
  - **Four more phone dialogs are pages the tree can read (2026-11-29).** Settings proved the page, but About, the
    quit guard, Library health and Recent changes were still `egui::Window`s, and `accesskit_ios` publishes a
    window's area as one clickable leaf, so each was a single element named after its title: `Check library`,
    `Keep working`, `Quit anyway` and `Export report…` were painted and unreachable to VoiceOver and Maestro.
    `crates/ui/src/shell.rs` now has the shared `dialog_page` that `settings_page` was extracted into — an opaque
    drag-sensed cover, a 52-point header with a named `Role::Heading` title and a named 44-point `Close`, and a
    scrolling body — and `about_body`, `quit_body`, `health_body` and `history_body` are the one body the desktop
    window and the phone's page both paint, so no row is a phone-only copy. Test:
    `the_phones_about_quit_health_and_history_dialogs_are_pages_the_tree_can_read` opens each door on a 402×874
    phone with AccessKit enabled, requires the title to be a heading, the body's controls reached from the window
    root under `accesskit_ios`'s leaf rule, `Close` inside the content rectangle, and a `Close` press to shut the
    page; the old windows fail it with no header `Close` and the body's controls unreachable.
    **Open:** Export, Apply, the shortcut editor and the confirm-style dialogs (`deleted_dialog`,
    `empty_bin_dialog`, `rename_dialog`, `similar_delete_dialog`, `confirm_action_dialog`, `tag_edit_dialog`,
    `shortcuts_dialog`, `suggest_dialog`, `receipt_dialog`, `summary_dialog`, `move_receipt_dialog`) are still
    windows and one leaf each; the open page is not modal in the tree; the language radios still run off the right
    edge; a real device and a VoiceOver pass (M10).
  - **The phone's destructive confirmations are pages, not windows (2026-11-29).** The delete confirmation,
    Recently Deleted, the empty-bin question and the folder/collection/keyword confirmation were still
    `egui::Window`s, so `accesskit_ios` published each as one clickable leaf named after its title: `Move to the
    Trash`, `Empty bin` and `Cancel` were painted and unreachable to VoiceOver and Maestro — the worst place
    for that defect, since these are the questions asked before files move. `crates/ui/src/shell.rs` now splits
    each into a caller and one shared body (`deleted_body`, `similar_delete_body`, `empty_bin_body`,
    `confirm_action_rows`) painted by the desktop window and the phone's `dialog_page` alike, so the question a
    thumb answers and the question a mouse answers are one implementation. Test:
    `the_phones_destructive_confirmations_are_pages_the_tree_can_read` opens each question on a 402×874 phone
    with AccessKit enabled, requires the title to be a `Heading` rather than a window leaf, requires `Close`,
    both delete modes, `Empty bin` and `Cancel` to be reached from the window root under `accesskit_ios`'s leaf
    rule, presses `Close` to shut each, and presses the folder question's own `Remove from library` to prove its
    answer reaches `Action::RemoveRoot`. Red first: with the four page branches forced off it panicked at
    `Recently Deleted names Close: ["Not now", "Add photos", "0 photos", …]` — the title and every control were
    absent from the tree. **Open:** Export, Apply, the shortcut editor, Rename, Tag edit, the cull summary, the
    receipt, the suggest sheet and the move receipt are still windows and one leaf each; the open page is not
    modal in the tree; the language radios still run off the right edge; a real device and a VoiceOver pass (M10).
  - **Export, its receipt and Apply are pages, not windows (2026-11-29).** The next three `egui::Window`s —
    `Export`, `Export finished` and `Apply cull batch` — were one clickable leaf each on iOS, so the format
    chips, `Choose folder…`, the delete modes and both answers were painted and unreachable to VoiceOver and
    Maestro. `crates/ui/src/shell.rs` splits each into a caller and one shared body (`export_body`,
    `export_receipt_body`, `apply_body`) painted by the desktop window and `dialog_page` alike; Cancel now
    travels out as a flag because the page writes its captured open flag back after the body, so the old
    `state.export_open = false` arm would have reopened a dismissed page. Test:
    `the_phones_export_and_apply_are_pages_the_tree_can_read` opens all three on a 402×874 phone with AccessKit
    enabled, requires a `Heading` title and no `Close window` strip, reaches `Close`, `Original`, `JPEG`,
    `Cancel`, `Move to the Trash` and `Tag only, move nothing` from the window root, and presses `Close` to shut
    each. Red first: `Export names Close: ["Not now", "Add photos", "0 photos", …]`. Gates: 312 `sortlens-ui`
    tests, clippy `-D warnings`, `cargo xtask ci`, `cargo xtask snapshot` (published outputs unchanged) and
    `cargo xtask mobile ios`; Android and screenshots unavailable on this Mac (no NDK, known font-gap failure).
    **Open:** the shortcut editor, Rename, Tag edit, the cull summary, the receipt, the suggest sheet and the move
    receipt are still windows; the page is not modal in the tree; the language radios run off the right edge; a
    real device and a VoiceOver pass stay M10's.
  - **The phone's record dialogs are pages too (2026-11-29).** Rename, the keyword rename, the cull summary, the
    Batch applied receipt and the Moved receipt were the next five `egui::Window`s; on iOS each was one clickable
    leaf named after its title, so `Save`, `Rename`, `Apply…`, `Keep culling`, `Discard`, `Put them back`
    and `Done` were painted and unreachable to VoiceOver and Maestro. `crates/ui/src/shell.rs` splits each into a
    caller and one shared body (`rename_body`, `tag_edit_body`, `summary_body`, `receipt_body`,
    `move_receipt_body`) painted by the desktop window and `dialog_page` alike; Cancel travels out as a flag
    because the page writes its captured flag back after the body, and the summary's own arms still write that flag
    rather than the state, so a thumb's dismissal is not overwritten. Test:
    `the_phones_rename_keyword_summary_and_receipts_are_pages_the_tree_can_read` opens all five on a 402×874
    phone with AccessKit enabled, requires a `Heading` title and no `Close window` strip, reaches `Close`,
    `Save`, `Cancel`, `Rename`, `Apply…`, `Keep culling`, `Discard`, `Put them back`, `Recently
    Deleted` and `Done` from the window root, presses `Close` to shut each, and proves the receipt's Close
    clears the engine's receipt. Red first: `Rename collection names Close: ["IMG_0003.jpg", …, "Sortlens"]`.
    **Open:** the shortcut editor is still a window (it is owned by its own widget, so it needs a considered
    body split); the page is not modal in the tree; the
    language radios run off the right edge; a real device and a VoiceOver pass stay M10's.
  - **Shipped 2026-11-29 (the phone's suggest sheet):** `suggest_dialog` in `crates/ui/src/shell.rs` now splits
    into `suggest_body` and two hosts: the desktop's resizable 420-point window keeps its 320-point results
    viewport, and a narrow screen paints the same body through the shared `dialog_page` (`phone_suggest`),
    where the page's scroll is the results list and no nested viewport fights the thumb. `Suggest for the whole
    library`, `Clear`, `Stop` and the header's `Close` are elements the iOS tree reaches. Red first:
    `the_phones_suggest_sheet_is_a_page_the_tree_can_read` failed with `Suggested keywords names Close: [...]`;
    it now walks the rows from the root and presses `Close` at its bounds.
  - **Owner decision 2026-11-29 (the phone's photo viewer):** the desktop-shaped browsing shell stays — the
    grid, controls and vocabulary are why switching between phone and desktop is cheap — and only the
    *viewing* surface changes: opening a photo on a phone stands the shell's bars down, paints the picture
    full-bleed on a black field inside the safe area, reveals a fading translucent strip (back, position,
    overflow) on a tap, moves the footer's facts, keywords, suggestions and histogram into an Info sheet, and
    draws swipe review's keep/reject/skip/undo row over the photo. Recorded as decision 6 in
    `docs/MOBILE_PLAN.md` with a five-slice order that now runs ahead of the remaining dialog pages.
  - **Shipped 2026-11-29 (the phone's photograph is the whole screen):** `on_phone` in
    `crates/ui/src/shell.rs` is narrow **and** a bottom safe inset — the inset is what separates a phone from a
    narrow desktop window, which keeps its bars — and `photo_mode` is `on_phone` **and** `View::Detail`.
    `show` stands down the title strip, the tab bar, the docks and the far-edge rail; `canvas` paints a
    zero-gutter `CentralPanel` on black through `photo_view`, which fits the frame inside the host's safe area,
    prefetches the next photo and paints one glass `Back` named `Back to the grid`. The host paints the
    safe-area strips in the picture's black after the shell has painted, so the field reaches the phone's
    edges. A phone now opens a photograph on one tap (`cell_gestures`), as the old app did; a desktop keeps
    select-then-double-click. Red first: `the_phones_photograph_is_the_whole_screen` panicked at `the detail
    footer is gone while a photo is looked at: ["Jump to IMG_0003.jpg", …, "Next", "Previous", … "More, now
    Detail", …]`; it now taps the cell named `IMG_0001.jpg`, finds `More` and `Previous`/`Next` absent,
    `Back to the grid` on the phone, and the view back at `View::Library` after pressing it. Verified on the
    booted iPhone 17 simulator: a Maestro tap opened the viewer and a tap on `Back to the grid` returned to
    the Library.
  - **Shipped 2026-11-29 (the viewer's strips and filmstrip):** `UiState` now carries `photo_chrome`,
    `photo_chrome_until` and `photo_more_open`. The first visible frame stamps a three-second egui-time
    deadline, the host is asked for that frame, and both strips hide when it passes. The translucent top
    strip holds a glass `Back` named `Back to the grid`, the frame's position from `Engine::position`
    (`1 of 3`, through the catalogue's `{position} of {total}`), and one `More` circle. The bottom strip is
    a five-slot filmstrip around the selected frame — 52-point active, 42-point neighbours, each named by
    its file — and tapping a thumb pages the selection. A tap on the picture toggles the strips and keeps
    the selection; `More` → `Export…` opens the real export page with that frame in `export_ids`. An open
    overflow is exempt from the deadline, and closing it starts a fresh three seconds. The
    handoff's `viewer.tsx` starts its chrome visible, toggles it after `CHROME_TAP_DELAY` (260 ms, 8 points
    of slop) and draws 54/40-point filmstrip thumbs; the three-second timeout and the position label are
    the owner's additions. Red first: `the top strip names the position: ["Back to the grid", "Preview of
    IMG_0001.jpg"]`; `the_phones_viewer_strips_fade_and_a_thumb_pages` now hides and reveals the strips on
    taps, pages to `IMG_0002.jpg` with `2 of 3`, hides them at `time = 4.0`, opens `More` and at `time = 5.0`
    still finds `Back` and `Export…`, taps `Export…`, and presses `Back to the grid` to find `View::Library`
    with the second frame still selected. The slice-one
    test now proves the tab bar absent by its own names (`Library`, `For You`, `Cull`, `Places`, `Insights`)
    rather than the literal `More`, which the viewer legitimately carries. Verified on the booted iPhone 17
    simulator (iOS 27.0): the viewer opened with `Back`, `1 of 6` and five thumbs; a tap on the picture
    revealed the strips after they hid; `final-white.jpg` paged to `2 of 6` with the white frame active; a
    four-second wait left the clean picture; `More` stayed open past five seconds and closing it restarted
    the three-second clock; `More` → `Export…` opened the real Export page (`1 photo(s)`, `Original`); `Back
    to the grid` returned with `final-white.jpg` selected. Gates: 316 `sortlens-ui` tests,
    clippy `-D warnings`, the fmt check, `cargo xtask ci`, `cargo xtask snapshot`, `cargo xtask mobile ios`,
    `cargo xtask mobile android` (NDK 26.3) and `cargo xtask ios sim`. Still open: the hide is not yet a
    cross-fade; there is no date/place chip; the
    filmstrip is five frames rather than scrollable; the Info sheet is shipped; the review row is slice 4
    (below), and swipe paging and zoom remain open, with zoom as slice 5; a thumb's multi-select gesture
    still needs deciding.
  - **Shipped 2026-11-29 (the viewer's Info sheet):** slice 3 of decision 6. `UiState::photo_info_open`
    and a second overflow row, `Info`, above `Export…`; both rows are one 38-point `photo_overflow_row`
    with a tree name. `Info` shuts the overflow and its strip and paints `photo_info_page` over the
    photograph through the shared `dialog_page`, so the sheet's title, 44-point `Close`, facts, keyword
    editor, suggestions and histogram are nodes the iOS tree reaches rather than one window leaf. The
    body reuses the panel's pieces: `info_row` prints the inspector's facts and names each as
    `Key: value`; `keywords_editor` is extracted from `tags`; `suggestions_buttons` is the footer's
    buttons; the histogram is the cache's measurement or `No preview to measure`. `Escape` closes it,
    and leaving the viewer drops it with the strips. The handoff audit: its
    `PhotoInfoSheet.tsx` is a black `ScrollView` with a date line, filename, `Adjust` date, camera card
    (make/model, format, lens/aperture, MP • dimensions • size, ISO/focal/shutter), a map card with a
    geocoded place and `Adjust`/`Add a location…`, and `Tags` with add/remove chips; it has no histogram
    or suggested keywords, and its date/location edits are backend `PATCH`es not built here. Test
    `the_phones_info_sheet_carries_the_footer_facts_keywords_and_histogram` opens `IMG_0001.jpg` on the
    402×874 phone, tags it `harbour`, requires the overflow's `Info` and `Export…`, presses `Info` and
    reads `Close`, `Kind: Image`, `Status: present`, the `harbour  ×` chip, `Add` and the `Info`,
    `Facts`, `Keywords` and `Histogram` headings from the tree, requires the title to be a `Heading`,
    and presses `Close` to find the same frame still open and selected. Red first: the test failed before
    the sheet existed — at the fixture's tagged grid label, then at `Dimensions: 64 × 48` because the
    fixture's scan leaves width/height empty, so the sheet is pinned on the facts the fixture carries and
    on its headings and controls. The three new keys are rows in all six catalogues. Gates: 317
    `sortlens-ui` tests, clippy `-D warnings`, the fmt check, `cargo xtask ci`, `cargo xtask snapshot`,
    `cargo xtask mobile ios` and `cargo xtask mobile android`. Open: the sheet is not modal in the tree,
    its keyword field is the inspector's shared state, and it paints the desktop's suggestions and
    histogram alongside the handoff's camera card rather than the handoff's map and metadata editors;
    the review row is shipped below, and swipe paging and zoom remain open (zoom is slice 5).
  - **Shipped 2026-11-29 (the phone's review row):** slice 4 of decision 6. `review_mode` in
    `crates/ui/src/shell.rs` is `on_phone` **and** `View::Cull`; `show` stands the browsing bars down and
    `canvas` paints a zero-gutter black panel through `phone_cull_view`, with the host's strips black
    through the widened `photo_field`. The handoff's row order and fingertip targets are kept: Reject,
    Skip, Undo and Keep are 54-point drawn controls with 10-point gaps in one glass capsule over the
    photo's lower edge, and the top strip is `Back` (`Back to the grid`), `{position} of {total}` and
    `More`, whose card holds `Summary`, `Apply rejects…`, `Move picks…`, `Export picks…` and
    `End session`. Decisions still only stage: Skip is `Deferred` (no flag, nothing for Apply), and
    Keep/Reject write through `Apply` as before. Undo is the handoff's undo, not the desktop's step-back: a
    new `Session::undo` pops a `(PhotoId, Option<Decision>)` history that `stage` records only on a real
    change, restores the prior decision and returns the cursor to its photo; `Engine::cull_undo` persists
    it, and `cull.undo` is in the registry, the remote allowlist, the engine's JSON round trip and the
    MCP example table. The
    snapshot stays version 1, the new `history` field is `#[serde(default)]`, and `restore` drops entries
    for photos outside the queue. A finished queue is a named `Session complete` surface, not a loading
    preview: it has no photograph or drag target and keeps the row for Undo, and the desktop Summary
    sheet no longer opens itself over an active phone review (the phone reaches it through `More`).
    Test `the_phones_review_row_draws_over_the_photograph` opens
    `IMG_0001.jpg` on the 402×874 phone, proves the shell tabs absent, requires all four controls inside
    the `Preview of IMG_0001.jpg` image, taps Keep (Pick, next frame), Undo (Unjudged, back), Skip
    (Deferred, no flag, no staged change), then Keep twice to finish, requires `Session complete` and
    taps Undo there to bring `ids[2]` back Unjudged. It then opens `More`, requires the five session
    rows and taps `End session` to find no session and the start screen's `Start culling 3 photos` and
    `Back to the grid`. Red first: `the shell's Library tab is not around the review: ["Photo 1 of 3", …, "Library", …]`;
    the later completion path first failed because the Summary sheet covered the row's Undo.
    Gates: 318 `sortlens-ui`, 45 `sortlens-cull`, 144 `sortlens-engine`, 36
    `sortlens-remote`, clippy `-D warnings`, the fmt check, `cargo xtask snapshot` (104 → 105
    commands) and the full `cargo xtask ci`. Open: viewer swipe paging, zoom (slice 5),
    the handoff's rating/favorite stars and video badges, an outside-tap dismissal for the overflow,
    and a real VoiceOver pass (M10).
  - **Shipped 2026-11-29 (the viewer zooms):** slice 5 of decision 6. `UiState` carries `photo_zoom`,
    `photo_pan`, `photo_zoom_for` and `photo_tap_at`; `photo_view` paints the fitted frame through
    `phone_zoom_rect` clipped to its field. `phone_zoom_gesture` reads egui's multi-touch pinch,
    scales between 1× and 6× about the fingers' `center_pos`, and pans with two fingers or with one
    while the frame is magnified; `phone_pan_for` keeps a picture centred on an axis smaller than the
    field and stops at its edge where it is larger, so no black gap opens. A double tap toggles 1× ↔ 3×
    about the tapped point; the pair is recognised by `photo_tap_at` (0.3 s, 8 points) rather than
    egui's `double_clicked`, because the tap that opened the viewer can still be inside egui's
    triple-click window and would swallow the picture's first tap. Back, a frame change, the filmstrip
    and leaving the viewer reset zoom and pan. The handoff's `viewer.tsx` supplies
    `doubleTapScale={3}` and `maxScale={6}` (lines 1561–1562). Test
    `the_phones_viewer_zooms_on_a_double_tap_and_a_pinch` opens `IMG_0001.jpg` on the 402×874 phone,
    double-taps 1 → 3 without paging, drags (40, 20) and then (0, 400) to prove panning and the
    13-point vertical bound of the fixture's 3:2 fallback, double-taps back to fit, pinches through
    `Event::Touch` from 20 to 200 points (5× then 6×), and pages with the `IMG_0002.jpg` thumb to
    find fit and centre again; `the_phone_zoom_fits_no_gap_and_stops_at_its_limits` pins the clamp,
    the zero pan at fit, the 3× bounds and that the zoomed rect contains the field. Red first: the
    double tap failed as `a double tap is the handoff's 3×, not 1` (egui's triple bookkeeping), then
    the drag failed at `[40.0 13.0]` because the fixture's empty metadata makes `aspect_of` use 3:2.
    Gates: full `cargo xtask ci` green (fmt, workspace clippy `-D warnings`, all 320 `sortlens-ui` tests
    among the workspace tests, layers/roots/assets/fonts/a11y/docs), `cargo xtask snapshot` green, and
    `cargo xtask mobile ios` green. `cargo xtask screenshots` differs (the inspected diff is the
    modifier glyph: `Ctrl+K` baselines, `⌘K` on this macOS host) and no baseline is adopted; Android's
    mobile check is blocked by a missing NDK clang. Open: no momentum or rubber-band at the pan edges,
    the first tap of a double tap still toggles the strips before the pair is known, and zoom is
    presentation only; swipe paging and dismissal follow in the next entry.
  - **Shipped 2026-11-29 (the viewer pages and leaves):** slice 6 of decision 6. `UiState` carries
    `photo_drag_from` (where the press that became a drag landed) and `system_back` (a back the host
    saw outside a frame). `phone_swipe` reads a finished drag: 64 points sideways is the next or
    previous frame, 220 points down is the grid (the handoff gallery's own `destY` threshold,
    `react-native-awesome-gallery/src/index.tsx` lines 642–645), the axis that travelled further wins,
    and down is the only closing direction. `phone_zoom_gesture` records the press position because
    egui clears `press_origin` on the release frame, and returns the classification; at 3× the same
    drag pans, so a zoomed picture is moved rather than dismissed. `photo_page` pages through
    `Engine::neighbour`, fits the new frame and keeps the strips' deadline; `photo_close_to_grid`
    keeps the selection and is shared by Back, the swipe and the system back. `photo_system_back`
    consumes `system_back` or Escape before the picture paints and closes the top layer first —
    `dismiss_top_window` (Info, export, the rest), then the overflow card, then the viewer — because
    `keyboard` is not painted in photo mode, which is why Escape previously did nothing there. iOS's
    `ios/main.m` installs a `UIScreenEdgePanGestureRecognizer` on the window's left edge and calls
    `sortlens_mobile_system_back`; `apps/sortlens-mobile/src/back.rs` counts the request,
    `App::poll_back` sets the shell flag, and `entry.rs` exports the symbol. Android's back key already
    arrives as Escape through the vendored winit keymap. Tests:
    `the_viewer_reads_a_drag_as_a_page_or_a_dismissal` pins the thresholds, the dominant axis and that
    only down closes; `the_phone_viewer_swipes_between_frames_and_drags_down_to_the_grid` swipes left
    and right through the fixture, ignores a 40-point drag and a 120-point downward drag, leaves on 260
    down keeping the selection, proves a 3× drag pans, closes the Info sheet with Escape before the
    viewer, and leaves on a `system_back` request; `a_system_back_is_reported_once` pins the bridge;
    xtask's `a_system_back_gesture_dismisses_the_phone_viewer` requires the recognizer, the left edge,
    the Rust export and installation before `sortlens_ios_main()`. Red first: the swipe failed at
    `a leftward swipe pages forward` (`PhotoId(1)` against `PhotoId(2)`), then the double tap failed at
    `the double tap zoomed` because the press handler cleared `photo_tap_at` before the click could
    compare the pair. Gates: full `cargo xtask ci` green (fmt, workspace clippy `-D warnings`, all
    workspace tests including 322 `sortlens-ui`), 73 `sortlens-mobile` tests, 74 xtask tests,
    `cargo xtask mobile ios` green, and `cargo xtask ios sim` built, installed and launched the host on
    the booted iPhone 17 simulator. Open: no momentum or rubber-band at the page seam, the close threshold
    ignores release velocity (the handoff's `destY` adds a fifth of it), and the edge pan has not been
    driven by hand on the simulator or a device.
  - **Shipped 2026-11-29 (the grid selects a run):** slice 7 of decision 6. `UiState` carries
    `phone_selecting`, `phone_press` (the cell a finger rests on and when) and `phone_long_pressed` (a
    release that must not also count as a tap); `PHONE_SELECT_SECONDS` is the handoff's
    `SELECT_ACTIVATE_MS` 220 ms. `phone_press` starts the clock on the press frame, schedules one frame at
    the deadline because a still finger produces no event, and on that frame selects the cell and enters the
    mode unless the finger has moved past eight points (then the grid is scrolling); `grid` clears the
    marker on a new touch, and `cell_gestures` swallows the release that ends the press instead of opening
    the photograph. A tap in the mode toggles through `Selection::toggle`, and the mode leaves when the
    run empties. The top bar's `Select`/`Cancel` pill (the handoff's `grid.tsx` 761–797) is the phone
    bar's leading control and, while choosing, the only one; the bottom bar replaces the four tabs with the
    live count from `selection_count_text` and `Export…`, whose
    `export_ids`/`export_open` are exactly the run. `open_detail`, another destination, search, a widened
    window, Escape and `system_back` leave the mode and drop the run. Tests:
    `the_phones_grid_starts_a_selection_with_a_long_press` holds a cell for 250 ms, proves the viewer stays
    shut and the bar reads `1 selected`, ticks and unticks a second cell;
    `the_phones_grid_selects_and_exports_from_the_bar` enters through `Select`, exports two, leaves with
    `Cancel`, then enters and leaves with Escape; `the_phones_grid_scrolls_without_starting_a_selection`
    moves 40 points before the deadline and proves no mode and no run. Red first: the held finger opened the
    viewer (`Detail` against `Library`). Gates: `cargo xtask ci` and the three shell tests; a Maestro flow
    on the booted iPhone 17 simulator (iOS 27.0) held a cell and read `1 selected`, tapped a second
    (`2 selected`), left with `Cancel selection`, entered through `Select photos` with `No selection`,
    ticked one and left again. Open: a drag after
    the press does not paint a range (the handoff's `idsInGlobalRange` in `TimelineGallery.tsx`), and the
    selection's overflow menu is not built.
  - **Shipped 2026-11-29 (the shortcut editor is a page):** the last `egui::Window` on a phone is gone.
    `shortcut_editor_dialog` chooses `dialog_page` when `state.narrow` and paints the same
    `ShortcutsDialog::ui` body — rebinding, conflict checks, named sets and JSON import/export — under a
    52-point header whose localized `Keyboard shortcuts` is a `Role::Heading` and whose 44-point `Close`
    is a named button; `Close` cancels the edit, and the desktop keeps `show`. The old window was a single
    clickable leaf in `accesskit_ios`, so no control inside it was reachable; the new test
    `the_phones_shortcut_editor_is_a_page_the_tree_can_read` opens it directly on the 402×874 phone,
    checks the heading and reaches `Close`, `Filter:`, `Search:`, `OK` and `Cancel` from the window root,
    then presses `Close` and sees the state cleared. Red first: `Keyboard shortcuts` was a window with no
    `Close`. Gates: full `cargo test -p sortlens-ui` (326 passed), `cargo clippy -p sortlens-ui
    --all-targets -- -D warnings`, `cargo fmt --all -- --check`, the full `cargo xtask ci`, and
    `cargo xtask mobile ios` building the host. Open: the page is not yet modal in the tree, and the
    language radios still run past the phone's right edge. The album/folder `grid.tsx` route was also
    audited from source this tick: its
    browse is server-backed, its visible filter sheet is only two sorts, and its drag selection and
    selection overflow remain unported; the Library tab's `TimelineGallery` is the next M0 screen.
  - **Shipped 2026-11-29 (language radios):** the phone's Settings page offered its seven interface
    languages in a plain `ui.horizontal` inside `settings_body`, which never wraps: on the 402-point
    phone the row ran off the page and `繁體中文` measured x1 = 419.66 against a screen ending at 402, so
    the trailing languages could be neither tapped nor read by VoiceOver (the body is the desktop window's
    too, so the wrap serves both). The row is `ui.horizontal_wrapped` now — one line where there is room,
    two on a phone. The red test
    `the_language_radios_wrap_inside_the_phones_settings_page` walks the published tree for every
    `Role::RadioButton` named by `I18N.name`, requires all seven, and holds each rect inside
    `PHONE_CONTENT` plus a second-line check; before the fix it failed with
    `繁體中文 stays on the phone's page: Rect { x0: 375.66, x1: 419.66, … }`. The same tick completed M0's
    Library-tab `TimelineGallery` audit from source: `(tabs)/index.tsx`, `TimelineGallery.tsx` (36-point
    month headers, 1.5-point gaps, 512-point thumbs), `useTimelineLibrary.ts` (60-photo month pages, an
    8-month hot cap, 1,200/3,200-point load and evict buffers, AsyncStorage month pages),
    `utils/timeline.ts` (EXIF → mtime → created_at, `Today`/`Yesterday`/short date, `15m ago` at a
    same-day oldest edge), `TimelineScrubber.tsx` (`1,234 / 5,678` and the position date) and
    `gridViewPrefs` (6/5/4/3/2 columns, persisted); the parity matrix is in `MOBILE_PLAN.md`. The page's
    modality in the tree landed in the entry below; next is the album hierarchy's audit.
  - **Shipped 2026-11-29 (an open page is modal in the tree):** `dialog_page` painted an opaque page
    over the shell, but `show` had already painted the bar and the canvas, so their names stayed in the
    frame's `accesskit_update` — with Settings open the tree still published `IMG_0001.jpg`, `For You`,
    `Insights`, `More` and `Select photos` under the page, and a screen reader or a find-by-name driver
    could reach the library the page covered. `phone_page_open` mirrors the phone branches of `dialogs`,
    and `show` skips the bar, the docks and the canvas while it holds, so the page is the only surface
    painted; the page also consumes Escape and the host's back itself (the canvas's `keyboard` pass no
    longer runs), so the viewer beneath a closed Info sheet does not close too. The new test
    `the_phones_open_page_stands_the_bar_and_grid_out_of_the_tree` opens Settings on the 402×874 phone
    with three fixture photos, checks the shell's names are gone and the page's `Close` and
    `Match phone appearance` are present, taps the former tab and cell coordinates and sees no view
    change or viewer, then presses `Close` and sees the shell's names return. Red first: the open page
    still published `IMG_0001.jpg`, the bar's tabs and `Select photos`. Gates: `cargo test -p sortlens-ui`
    (328 passed), clippy `-D warnings`, fmt, the full `cargo xtask ci`, `cargo xtask snapshot` and
    `cargo xtask mobile ios`. Open: the page is modal by absence rather than a `Role::Dialog` container,
    and a real-device VoiceOver pass stays M10's.
  - **Shipped 2026-11-29 (the phone's Albums page; M0 album hierarchy):** `(tabs)/albums.tsx` is now
    audited in `MOBILE_PLAN.md`: a server-backed directory whose Folders and Collections rows open
    `/grid` with `folder_ids`/`collection_id` (there is no separate album route), and whose People &
    Places, Media Types, Utilities and Keywords sections, create/upload menu and auto-upload settings are
    recorded as gaps rather than copied. The local half ships: `UiState::phone_albums` and
    `phone_albums_page` paint a `dialog_page` listing `engine.root_volumes()` (count, `· away` when the
    volume is unmounted, favourite star) and `engine.collections()` (favourites first), and a row selects
    the same scope the sidebar does — a folder restores `folder_scope`'s sort/search, a collection its
    saved `sort`/`search`, both on `View::Library` — with the page reached from `More`. The test
    `the_phones_albums_page_lists_scopes_and_opens_one` reads the page from the tree, opens the collection
    to one cell and the folder back to three, and closes on Escape; red first, it could not find `Albums`
    in `More`. Gates: `cargo test -p sortlens-ui --lib` (329), clippy `-D warnings`, fmt and the full
    `cargo xtask ci`. Open: the server-only sections, media-type and tag rows, the create/upload/auto-upload
    menu, and a real-device VoiceOver pass (M10).
  - **Shipped 2026-11-29 (the phone's search screen; M0 search tab):** `(tabs)/search.tsx` is now
    audited in `MOBILE_PLAN.md`: a server-backed screen whose `submit`-driven `useBrowse` pages the
    Mac's library, an idle Recents page (heading, conditional `Clear` pill, the empty sentence,
    thumbnail cards, a `Search for “…”` row), and a results state whose header reads the error or
    `{total} results for “{submitted}”` over `PhotoGrid`. The phone's shell now paints its own search
    body when `phone_search` is up: an empty query shows `Recents`, a right-aligned `Clear` pill only
    with rows, `Searches you run will appear here`, and remembered queries as named rows that set and
    scope the query, clear the selection and move themselves to the front; a non-empty query paints
    `{n} results for “{q}”` over the existing results grid and no-match card. `UiState::recent_searches`
    trims, de-duplicates case-insensitively and caps at 12 (`RECENT_SEARCHES_MAX`); a phone has no
    AsyncStorage, so `apps/sortlens-mobile/src/prefs.rs` gained a `Search { recents }` section,
    `PhonePrefs::apply` restores it, and `remember_searches` writes only a changed list after each
    `show`, which is how a commit or a `Clear` survives a relaunch. Tests:
    `the_phones_search_screen_lists_recent_searches_and_clears_them` (red first: no `Recents` line;
    now reads the empty sentence, runs `beach` with Enter, reads `0 results for “beach”`, paints an
    older `sunset`, taps `beach` back to the front, and clears the list back to the sentence),
    `a_recent_search_moves_to_the_front_and_stops_at_twelve`, and
    `the_recent_searches_survive_a_relaunch` (the settings file, including `Clear`). New literals have
    rows in all six catalogues. Gates: 331 `sortlens-ui` and 74 `sortlens-mobile` tests, clippy `-D
    warnings`, fmt and the full `cargo xtask ci`. Open: thumbnails, semantic/visual search and
    server-page paging (M8/M9 or a phone-local index), and a real-device VoiceOver pass (M10).
  - **Shipped 2026-11-29 (the phone's For You; M0 For You tab):** `(tabs)/for-you.tsx` is now audited
    in `MOBILE_PLAN.md`: a server-backed card feed over the Mac's tags and face groups, with a 20-photo
    keyword floor (`MIN_TAG_USAGE`), an eight-album cap, a ten-photo/six-person People row, a per-card
    random 40-photo cover pool, a feed of `on_this_day` then `places` memories then the rest shuffled,
    a `1 Album · {n} Memories` subtitle falling back to `Personal picks`, and a 0.55-aspect card with a
    14-padded body. The phone's shell now paints its own For You page (`phone_for_you`) when `state.narrow`:
    a 28-pt `For You` over the same joined subtitle, then one scrolling card feed — memory cards in
    `engine.memories(None)`'s display order first, then keyword albums from `engine.tag_vocabulary()` at
    the same 20-photo floor and eight-album cap, Title-Cased and counted `{n} photos` — each card one
    control that opens the viewer on the memory's first photograph or scopes the grid to the album's
    `tags_filter`. The empty state is `Nothing to resurface yet` over the handoff's sentence adapted to
    the keywords this engine has. Tests:
    `the_phones_for_you_feed_opens_an_album_and_a_memory` (red first: no `Personal picks`; now reads the
    fallback, tags twenty JPEGs, reads `1 Album · 1 Memory`, opens the memory's photograph in `View::Detail`,
    wheels the feed and opens `Beach, 20 photos` to a twenty-cell filtered grid). Six new literals have
    rows in all six catalogues. Open: the People row (no face groups in this engine), a shuffled feed and
    per-card viewer sessions (both recorded as divergences), and a real-device VoiceOver pass (M10).
  - **Shipped 2026-11-29 (the phone's Places page; M0 places screen):** `places.tsx` is now audited in
    `MOBILE_PLAN.md`: a server `react-native-maps` view whose `mapClustering.ts` buckets by 75-point
    screen cells over the visible region (15 % pad, a 600-image sample, 80 markers), whose pins are
    cover thumbnails counting up to `99+`, and whose multi-photo pin opens a page-sheet `{n} Items`
    over `lat.toFixed(4), lng.toFixed(4)` and a three-column grid. The phone's shell now paints
    `phone_places_page` when `state.phone_places` (from `More`'s `Places` row; `activate_view` diverts
    every `View::Places` route on a narrow window, and a window that narrows with the map up adopts
    the page): a `dialog_page` of `engine.places(PHONE_PLACES_ZOOM)` at zoom 9, each row the
    gazetteer's name or `places::coordinate_label` and `{n} photo(s)`, a tap expanding to that
    place's photographs in a three-column grid, and a tile opening the viewer. `places::coordinate_label`
    now spells the selection notice's coordinate for the page too, so the two cannot drift. Tests:
    `the_phones_places_page_lists_locations_and_opens_one_photograph` (red first: no page; now reads
    `3 photos`, `Brighton, 2 photos` and `33.87S 151.21E, 1 photo`, opens Brighton's two frames only,
    collapses on Escape, and opens `BRIGHTON_1.jpg` in `View::Detail`) and
    `a_coordinate_reads_the_same_in_a_notice_and_on_a_page`. Gates: 334 `sortlens-ui` tests, clippy
    `-D warnings`, fmt and the full `cargo xtask ci`. Open: the style menu, the consent-gated online
    tiles and the screen-space reclustering (M7's next slice; the pan/zoom camera and locate control
    landed 2026-11-30), a collection/folder scope for the page, and a real-device VoiceOver pass (M10).
  - **Shipped 2026-11-30 (the phone's Places camera; M7):** the canvas now pans with the finger, pinches
    between `PHONE_MAP_MIN_ZOOM` and `places::MAX_ZOOM`, and returns to its fitted view from a 40-point
    locate control named `Show all places` (translated in all six catalogues). `phone_map_camera` moves the
    centre at the current `zoom.exp2()` scale through `project`/`unproject`, wrapping the antimeridian and
    stopping at the Mercator limits; `UiState::phone_map_centre`/`phone_map_zoom` keep the camera only while
    the page is up, so closing it, opening a photograph or leaving the page fits the next visit. Tests:
    `the_phones_places_map_pans_zooms_and_locates` (red first: the spoken label named no zoom; now drags
    24 points and reads the pin moved 24 points, pinches 100→120 and reads a deeper zoom, then taps locate
    and reads the fitted view back) and `the_map_camera_wraps_the_antimeridian_and_stops_at_the_poles`
    (the edge arithmetic and both zoom clamps). Open: the Map/Satellite/Hybrid style menu and its
    consent-gated online tiles, the handoff's screen-space reclustering, and the real-device pass (M10).
  - **Shipped 2026-11-30 (the phone's Places map canvas; M7):** the page now opens on the map the
    handoff's `places.tsx` draws, in the form this phone can render from its own data: the shipped
    Natural Earth land, lakes, borders, rivers and coastline (`places::paint_geography`) under one
    disc per place the page lists, at the centre and zoom `coastline::bounds_centre`/`fit_zoom`
    choose for them, sized by `places::pin_radius` and printed with the count. Each pin is a
    44-point `Sense::click` control named `Map pin: {place}, {n} photos`,
    opens the same `phone_place` its row does, and `sortlens_geo::land::CREDIT` is printed under the
    canvas. No OpenFreeMap tile is built or requested, so the canvas itself is offline. Tests:
    `the_phones_places_map_pins_each_place_and_opens_one` (red first: the page's spoken tree had only
    the rows; now reads the canvas naming 3 photos in 2 pins, the Brighton and Sydney pins, the
    Natural Earth credit and no OpenFreeMap credit, then taps the Brighton pin's bounds and reads its
    two thumbnails expanded). Open then: panning/zooming, the style menu, the locate control and the
    consent-gated online tiles (M7's next slice), plus the real-device pass (the paired iPhone 15 is
    `unavailable`; M10). The camera shipped the same day (the entry above).
  - **Shipped 2026-11-29 (the phone's Stats page; M0 stats screen):** `stats.tsx` is now audited in
    `MOBILE_PLAN.md`: a server dashboard (`GET /api/stats/insights`, `StatsInsightsResponse`) whose
    Overview chips, Highlights, Review Progress, Seasonality, Day of Week and top-10 Cameras/Formats/
    Keywords come from the Mac's decisions, audit log, images, collections and folders. The phone now
    paints `phone_stats_page` when `state.phone_stats`: every `View::Insights` route lands there on a
    narrow window (`activate_view` diverts, and narrowing with the desktop dashboard up adopts it), and
    the page is a `dialog_page` of one-column cards — Overview's nine 2×2 figures (library, storage,
    videos, GPS share, folders, collections, picks, rejects, missing), Highlights, Months, Cameras,
    Keywords, Ratings, Labels and Kinds — read from `engine.insights()`, `geotagged()`,
    `root_volumes()` and `collections()`. `month_chart` and `insights_progress_row` were extracted so
    the desktop dashboard and the phone card cannot drift. Tests:
    `the_phones_stats_page_reads_the_library_as_cards` (red first: `the page names Overview` while the
    desktop columns and shell bar were still painted; now sets three October 2024 dates, reads the
    overview, highlight and month sentences, closes on Escape and reopens from `More`). Three new
    literals have rows in all six catalogues. Gates: 335 `sortlens-ui` tests, clippy `-D warnings`,
    fmt and the full `cargo xtask ci`. Open: review progress, Space Freed, weekday, peak-year and
    per-format/byte-split cards (the Mac's server-side tables this engine lacks), pull-to-refresh and
    top-10 `Show All`, and a real-device VoiceOver pass (M10).
  - **Shipped 2026-11-30 (the viewer's date and place line; M2 slice 9):** `photo_top_strip` in
    `crates/ui/src/shell.rs` now paints the handoff's `viewerChromeLabels` line under the position:
    `phone_viewer_caption` names the library gazetteer's place, then "Today"/"Yesterday" and the
    time, or the localised date; a photo with no place and a capture time reads the localized
    `date_time`. The place is read from `places.txt` through `engine.places_file()` and
    `state.places_names`, never a network reverse-geocode. `format::time`/`time_in` are new, and
    `Today {time}`/`Yesterday {time}` have rows in all six catalogues. Tests:
    `the_viewers_caption_is_the_handoffs_date_and_place_line` and the extended
    `the_phones_viewer_strips_fade_and_a_thumb_pages` (pins a capture time and reads the date under
    `1 of 3`). Open then: the line was a label, not a tap to Info, and the 2–6-day window printed
    the date, not a weekday; slice ten made the line the Info pill and the entry below closes the
    weekday gap. The clock is the app's 24-hour one; "today" is a UTC day. Gates: 339 `sortlens-ui`
    tests, `cargo xtask ci`, `cargo xtask snapshot`, `cargo xtask deny` and `cargo xtask mobile`. The
    opt-in screenshots gate failed under the unset `CRAFT_FONTS_DIR` (25 of 30 scenes, none of them the
    viewer, and a font panic), so no baseline was updated.
  - **Shipped 2026-11-30 (the viewer's weekday line; M2 slice 11):** `phone_stamp` in
    `crates/ui/src/shell.rs` now matches `viewerChromeLabels`' middle window — a photograph two to six
    days old reads `{weekday} {time}` instead of the bare date. `weekday_name` turns the epoch's UTC
    day number into the long weekday (the epoch's day was a Thursday), and the seven names plus the
    `{weekday} {time}` template are rows in all six catalogues (48 rows including the template).
    Tests: `the_viewers_caption_is_the_handoffs_date_and_place_line` was red on the 18th of November
    (`Brighton · 2026-11-18` where the handoff says `Wednesday 10:00`) and now also pins two days
    back, the seven-day edge, the future date and `水曜日 10:00` in Japanese;
    `every_weekday_is_named_in_every_catalogue` was red first (`ar names no Sunday`) and now checks
    every name and the template in each catalogue. Open: the handoff's server reverse-geocode stays a
    local gazetteer, and "today" is a UTC day. Gates: 341 `sortlens-ui` tests, fmt, clippy
    `-D warnings`, `cargo xtask ci`, `cargo xtask snapshot`, `cargo xtask deny` and
    `cargo xtask mobile` (both targets).
  - **Shipped 2026-11-30 (the grid's held-drag selection; M2 slice 7's remaining half):**
    `PhoneDrag`, `phone_press`, `phone_drag_update` and `phone_paint_range` in
    `crates/ui/src/shell.rs` now paint the run from the held cell to the cell under the finger.
    Outside selection the hold is still the handoff's 220 ms and starts a fresh run; inside it the
    hold is `SELECT_ACTIVATE_IN_MODE_MS = 120 ms`, the run it began with is kept, and a press that
    starts on a ticked cell removes the range instead of adding it. The range is computed in the
    grid's order from the cells painted that frame, the scroll view stops drag-scrolling while the
    paint is in flight, and an emptied run leaves the mode, all read from
    `TimelineGallery.tsx` 44–46, 652–670, 740–756 and 815–839 plus `grid.tsx` 330–333. Tests:
    `the_phones_grid_paints_a_range_with_a_held_drag` was red at `the drag paints the held run`
    (`[PhotoId(1)]` against the three-photo range) and now holds a cell, paints across two, then
    holds a ticked cell to rub two off, reading `3 selected` then `1 selected`; the other three
    grid-selection tests still pass. Open: edge auto-scroll (88-point zones, 10→120 px/frame over
    1.6 s), the pinch ladder and the selection's overflow menu. Gates: 342 `sortlens-ui` tests,
    fmt, clippy `-D warnings`, `cargo xtask ci`, `cargo xtask snapshot`, `cargo xtask deny` and
    `cargo xtask mobile` for both targets (with `ANDROID_HOME` set to the installed SDK);
    `cargo xtask ios sim` built, installed and launched pid 30866 and reported `foreground`. A
    simulator or device long-press-drag interaction pass was not run.
  - **Shipped 2026-11-30 (the grid's edge auto-scroll; M2 slice 7's second half):** a finger that
    holds and then rests in the grid's top or bottom 88 points now keeps the view moving under the
    run, as `TimelineGallery.tsx`'s `ensureEdgeScroll`/`tickEdgeScroll` (672–729) does. Both grid
    layouts record the scroll area's viewport, offset and largest offset; `phone_edge_speed` is the
    handoff's `(10 + 110 * t²) * (0.35 + 0.65 * depth)` over a 1.6 s hold, stated per 60 Hz frame and
    scaled by `stable_dt` (capped at 0.1 s); the clamped offset is handed to the next frame through
    `ScrollArea::vertical_scroll_offset` with a repaint asked for only while the grid can move.
    Leaving the band resets the ramp, the lift clears the pending offset, and the desktop marquee no
    longer runs while a held phone drag is in flight — it had read the scrolled-away press origin as
    a background press and replaced the run (the test caught `[PhotoId(25), PhotoId(27)]`).
    `the_phones_grid_scrolls_past_its_edge_on_a_held_drag` was red first at "the run grows past the
    screen: 5 from 5", and now holds `IMG_0001.jpg`, rests in the bottom band for 16 frames, reads
    `ids[20]` in the run, then proves the lift freezes the offset and the grid stays put; the pure
    `the_phones_edge_scroll_follows_the_handoffs_ramp` pins 3.5 / 6.75 / 37.5 / 120 and both clamps.
    Gates: 346 `sortlens-ui` tests, fmt, clippy `-D warnings`, `cargo xtask ci`, snapshot, deny and
    mobile for both targets (with `ANDROID_HOME` pointed at the installed SDK), all exit 0.
  - **Shipped 2026-11-30 (the grid's pinch ladder; M4's ladder half):** a two-finger pinch on the
    phone's grid now walks the handoff's `GRID_COLUMN_STEPS` (6/5/4/3/2), one step per gesture,
    committed when the fingers lift past `1.12` or under `0.88` (`TimelineGallery.tsx` 786–813) and
    ignored inside selection mode, as the handoff does. `PHONE_GRID_STEPS`, `PHONE_GRID_COLUMNS`,
    `phone_grid_step`, `phone_pinch_columns` and `phone_pinch_gesture` live in
    `crates/ui/src/shell.rs`; `UiState::phone_columns` is read by both layouts through `phone_cell`
    (the square grid paints that many cells a row, the justified grid — the phone's default — uses it
    as a row's target height), and the density glyph clears a pinch's count so a density chosen later
    still changes the grid. `apps/sortlens-mobile/src/prefs.rs` keeps it under `library.columns` and
    reads back only counts that are steps. Red first:
    `a_pinch_walks_the_handoffs_column_ladder_one_step` failed at "six is the dense end of the ladder"
    (`Some(5)` against `None`), then `a_chosen_column_count_paints_the_phone_grid_at_that_step` at "the
    width's own answer is three" (`Some(2)`) and `a_two_finger_pinch_steps_the_phones_grid` (`None`
    against `Some(3)`); the commit had also anchored at the handoff's default three instead of the
    painted count, which the tests caught as `Some(4)` where three was asked for. Gates: 349
    `sortlens-ui` tests, 75 `sortlens-mobile` tests, fmt, clippy `-D warnings`, `cargo xtask ci`,
    snapshot, docs, a11y and mobile for both targets; `cargo xtask deny` printed its known
    missing-tool notice because `cargo-deny` is not installed here, and no dependency or lockfile
    changed in this slice.
  - **Shipped 2026-11-30 (the Library's zoom levels; M4's levels half):** the phone's Library now
    offers the handoff's four levels — Years, Months, Days and All Photos — as a chip row above the
    filter strip (`ZoomBar.tsx`), opening on All Photos as `defaultZoomLevel = 'all'` does.
    `PhoneZoom` and `phone_zoom_bar` live in `crates/ui/src/shell.rs`; `phone_date_sections`
    buckets `Photo.captured.or(modified)` by civil year, month and day, newest first with undated
    photographs in a final `Unknown` bucket, and `phone_section_grid` paints each bucket under the
    handoff's 36-point heading (`PhotoGrid.tsx`): `November 2026` or
    `Monday, November 30, 2026` at the reading start, `1 item`/`2 items` at the far end. All
    Photos keeps the flat lattice, and the pinch and the held range drag only move it there, matching
    `TimelineGallery.tsx`'s `zoomLevel === 'all'` guards. The level is session state, as the
    handoff's `useState` is. Six catalogues gained `Years`, `Days`, `Unknown`, the two count
    rows and the month and day title templates. Red first:
    `the_phones_zoom_bar_sections_the_library_by_year_month_and_day` failed at "three cells on one
    row" (`[2, 1]`) because the comfortable density paints two cells; the test now pins three
    columns so the row counts state the buckets. The full suite then caught the page-modal test's
    covered tap landing on the settings page's language radios; the test pins English for its closing
    frame. Tests: `the_phones_date_sections_follow_the_handoffs_buckets` and the paint test above.
    Gates: 351 `sortlens-ui` tests, fmt, clippy `-D warnings`, `cargo xtask ci`, snapshot, a11y,
    docs and mobile for both targets, all exit 0; `cargo xtask deny` passed (advisories, bans,
    licenses and sources ok), and no dependency or lockfile changed.
  - **Clear cache & local data (2026-12-02, M10's first rung):** the phone's Settings now ends with a
    `This phone` section whose one full-width row opens the reference's destructive question
    (`ios-app/src/utils/clearLocalAppData.ts`, asked by `ViewOptionsSheet.tsx`), and its `Clear` answer
    raises `Action::ClearLocalData`. The host unpairs the desktop (token, pinned digest and the kept
    remote page), clears the searches, sort, density, layout and motion, keeps the appearance and the
    installation id (the name this installation pairs under), and clears the thumbnail store and the
    import cursor while leaving the library's own files alone. The stored grid count is written as `0`
    rather than an absent key, which the settings document cannot represent. Tests:
    `clearing_the_local_data_forgets_the_searches_the_grid_and_the_desktop` (`apps/sortlens-mobile`) and
    `clearing_the_phones_local_data_asks_first_and_raises_the_hosts_action` (`crates/ui`).
  - **The upgrade's rollback copy keeps no credential (2026-12-02, M10's migration and rollback rung):**
    `craft-settings` keeps the previous settings file as `config.toml.bak` before every save, and the launch's
    token/pin adoption rewrites exactly the file an older build wrote the credential into — so the copy kept for a
    rollback still held the bearer token (a token-only upgrade) or the pinned fingerprint. The rewrite after a
    secret moved out now removes `[desktop] token` and `tls` from the copy, keeps every other choice so an older
    build can still roll back, leaves a missing or damaged copy alone, and writes it through one owner-only `0600`
    temporary (the vault's fallback file shares the writer). Tests, failing first:
    `a_token_only_upgrade_keeps_no_token_in_the_rollback_copy` and
    `the_upgrades_rollback_copy_keeps_the_settings_but_not_the_secrets` (`apps/sortlens-mobile/src/secret.rs`).
    `Library backup…` / `Restore into a folder…` are painted on the phone by the shared settings page, but the phone
    host refuses both; the independent export is the desktop's verified one-file backup, and a phone-side
    export/restore that keeps the restore-into-a-separate-folder safety is still open.
  - **The phone's album menu heads its rows with the album's cover (2026-12-03, M5's album-chrome rung):** the handoff's `AlbumOverflowMenu.tsx` heads its `GlassActionMenu` with a 44-point cover beside the album's name and count (the caller's `coverImageId`, `styles.thumb` 44×44, rounded 10, `thumbFallback` when there is none), and the phone's menu painted only the count. `phone_album_menu_header` in `crates/ui/src/shell.rs` now reads the scope's first frame through `Engine::page`/`state.filter()` and `thumbs.sharp_or_blur` at `GRID_SIZE`, paints it in a 44-point square beside the count with the hero's `IMG` plate when no texture is resident, names the image `Cover of {title}` and the count its own words, and `phone_album_menu_page` takes `thumbs` so both the collection menu and the recycle bin's rows carry it. Red first: `the_phones_grid_opens_its_album_menu_and_deletes_the_collection` failed on the absent image and now reads `Cover of Trips`. Gates: `cargo test -p sortlens-ui --lib` (401 passed), `cargo clippy --all-targets -- -D warnings`, `cargo fmt --all -- --check`, `cargo xtask ci` (exit 0), `cargo xtask snapshot` (outputs unchanged) and `cargo xtask mobile android`/`ios` (exit 0, `ANDROID_NDK_HOME=~/Library/Android/sdk/ndk/26.3.11579264`) and `maestro test scripts/maestro/phone-album-menu.yaml` walked the installed simulator build from `Library` through `Album actions` to `Cover of Library` and `6 photos`, and `Close` back to the grid (exit 0); not run: `cargo xtask deny` (the advisory cache's AppleDouble `._RUSTSEC-…` files fail to parse); not run: `cargo xtask screenshots` (the font-gap baseline) and the on-device pass (both phones `unavailable`). Known deviations: the cover rides the body's first row beside the count rather than the shared 52-point dialog header's band with the title, and it is square where the handoff rounds it 10 points.

- **Still open:** the albums page's `People` row and people page (M8's face groups), its create/upload/auto-upload menu and
    the server client; running the targets on a device (a machine with the
    Android NDK and Xcode; CI's runners check both targets compile); the timeline's live rubber-band
    scale and its position scrubber, and the rest of M4; the rest of M3 (a limited selection that reaches past the newest page,
    RAW — HEIC and the import accounting are done above, a real-device library); video playback and media badges (a video's poster is now a grid photo, but it is a still); a signed, installable `.ipa` (the release workflow now attaches the unsigned package, so
    signing needs the Apple identity the M10 table names); an AAB (Play-distribution tooling, for a Play
    listing); and a release key that lets one APK update another in place (a release secret the owner can add).

- [x] 3c. **Library sources (SL-J11)** — the phone's whole shell runs on either its own library or the
  paired desktop's, chosen in onboarding and switchable later, instead of the desktop being one screen
  beside a shell that only reads the phone. Phase 0 landed 2026-12-04: the audit and the design record
  are `docs/MOBILE_PLAN.md`'s "Library sources (SL-J11)" section, whose evidence is `Source` being a
  filter not a library (so the new type is `LibrarySource`), the one engine opened from
  `backup::open_library(&data_dir)` at launch, `PhoneTab::Desktop`/`phone_shelf`/`RemoteBrowse` as a screen rather than a
  source, the allow-list's existing read rows over `/api`, `library.snapshot` + `Client::snapshot` +
  `Engine::open_memory` as the mirror's transport with no delta behind it, and `Photo.key` as the only
  cheap identity dedupe can use. The decision is a mirror catalog in its own data dir (writes through
  the allow-list and `pending.rs`), not a UI data-provider trait, because `Engine` already owns every
  read and write the shell makes. Contract: `docs/scheduled_prompts/sortlens-sources-loop.md`.
  - [x] SL-J11.1 Docs-first reconciliation: README (no third-party cloud; optionally your own computer),
    `docs/PLAN.md` non-goals and locked decisions, `docs/MOBILE_PLAN.md` decision 2, the security
    constraint and the M3/M8/M9 notes that deny a remote library browser, `docs/ARCHITECTURE.md` §10,
    `docs/UX.md`, `docs/FEATURES.md`, `docs/BEHAVIOUR.md`, `docs/RELEASE.md`, `docs/USER_TESTING.md` and
    the SL-J10 loop contract, each with a dated note. Gate: `cargo xtask docs`. **Landed 2026-12-04:**
    every named document carries its dated note, `docs/CLI.md` needed none because the server gains no
    verb, and the gate itself now fails when one of those documents stops naming SL-J11 or README returns
    to "No account, no cloud"; the notes are in `docs/MOBILE_PLAN.md`'s "Library sources (SL-J11)" section.
  - [x] SL-J11.2 Source model and settings: `LibrarySource { Phone, Server, Both }` and `ActiveSource` in
    `apps/sortlens-mobile/src/prefs.rs`, a migration that reads an old token as `Both` and never resets a
    pairing, per-source data dirs and a host `SourceManager` that swaps engines without writing the other.
    **Part landed 2026-12-04:** the two types and their ids, the once-only migration that reads the pairing
    the file records (a paired phone becomes `Both` on `Phone`, an unpaired one `Phone`; the pairing is
    never rewritten), the rule that a stored server choice is answered `Phone` while no pairing is
    recorded, Clear local data forgetting the choice with the pairing, and `places::active_library_dir`
    (`Library/` for this phone, `Server/Library` for the mirror); five tests, red then green. **Landed
    2026-12-04:** `apps/sortlens-mobile/src/sources.rs`'s `SourceManager` opens the active source's
    catalog at launch (the folder a verified restore adopted for Phone, `Server/Library` for the mirror),
    a swap opens the target before adopting it and never writes the catalog it leaves, a refused open
    changes nothing, and the host routes every shell read and write through it; six tests, red then
    green. The switcher is SL-J11.3 and the mirror driver SL-J11.4.
  - [x] SL-J11.3 Onboarding and switcher: where-are-your-photos on first run with `Set up later` falling
    back to Phone, the connect flow (discover, fingerprint, code, test, done), Settings → Library source
    and a source chip with connection state; all six catalogues, safe areas, one accessible element per
    control, screenshots, desktop layout unchanged. **Part landed 2026-12-04:** the phone's Settings opens
    with the three-way source choice and, for `Both`, which of its two libraries is open; a row naming the
    computer is offered only once a computer is paired; opening the chosen catalog comes first and the
    choice is written only after it opened, so a refused folder changes neither the file nor the engine in
    hand; a verified restore or rollback and Clear local data keep the recorded choice in step. The first
    run now asks where the photos are, before the shell opens a chosen library, with the same three modes
    and `Set up later` (and the close) falling back to Phone; the question is asked once per settings
    document. The source chip now names the open library above the canvas title, says `not checked yet`, `reachable`
    or `away` from the host's last wire answer, holds the switch between the two configured libraries in `Both`, and
    opens Settings when only the computer is configured; a phone-only setup and every desktop paint nothing.
    **Landed 2026-12-04:** the connect flow opens from the question's `Connect your computer` while nothing
    is paired, paints the very form Settings paints (find, address, fingerprint, test, code, Pair), and its
    `Done` returns to the question with the computer rows open; the page chooses neither Server nor Both for
    the person. **Part landed 2026-12-06:** the limit the phase-2 note recorded — the phone-only actions
    applying to whichever catalog is open — is closed. While the computer's library is open, an empty copy
    names itself and where its photographs come from instead of the first-run card; the sidebar's
    add-folder glyph is painted only on this phone's library; `library.addFolder`, `library.rescan` and
    their two keymap chords refuse in that sentence; the Backup page says the computer's backups are made
    on the computer and offers no backup or restore row; and the host refuses `PickFolder`, `Rescan`,
    `RemoveRoot`, `Backup`, `BackupNow`, `RestoreBackup`, `RestoreBackupNow` and
    `ReopenRollbackLibrary` with the same words. The code half of this row is complete; the screenshot
    baseline is the only named item left. The 24-scene gap was never the rasteriser: the committed frames
    were painted on CI's Linux keyboard and this Mac spelled its own `⌘K`, so the keymap now pins the
    reference platform and the harness's installed stack (not the build's) decides the glyphs — 26 of 31
    scenes match here where 6 did. The missing piece is the first-run question's own frame in both
    committed sets. **Landed 2026-12-07:** `the_source_question_paints_a_first_run_in_both_themes`
    paints the question at 390x780 in both committed themes and both sets hold the frame, painted through
    the new `.github/workflows/screenshot-set.yml` (`workflow_dispatch` runs `ci.yml`'s screenshots job
    and hands the `lavapipe` frames back for `--adopt`), so a scene enters both sets in one commit. The
    row is complete; next is SL-J11.7's merged timeline behind its own opt-in.
  - [x] SL-J11.4 Server read path: background mirror sync (snapshot first, a delta when the wire has one),
    lazy byte-budgeted thumbnails and previews, offline reads from the last mirror with `last synced`.
    **Part landed 2026-12-05:** the trigger and driver — a launch, a switch to the computer's source and
    (since 2026-12-06) a refresh that is due start the paired snapshot read, and `SourceManager::replace_mirror` swaps the open mirror (dropping
    its engine first) or writes it while this phone's library is open; a torn snapshot or one that would
    drop held changes reopens the last mirror. Three tests, red then green; two host strings in all six
    catalogues.
    **Part landed 2026-12-05:** the `last synced` line — `mirror::synced_at` dates the copy in epoch seconds,
    the host fills `UiState.library_synced` at launch and after every successful sync, the source chip reads
    `My computer · synced 3 min ago` (`away` still outranks the date) and Settings' note reads
    `Last synced …` once a copy exists. Three tests, red then green; two strings in all six catalogues.
    **Part landed 2026-12-05:** the pictures — `Thumbnails::remote` asks the paired wire for every cell the
    shell paints and files the answer under `Server/Cache/thumbs`, `Cache::enforce_budget` bounds that folder
    in bytes (oldest first, newest never), and the phone host routes a cell to the thumbnail read and the
    viewer's tier to the preview read, drops the leaving library's textures on a switch and clears the folder
    with the rest of the local data. Nine tests, red then green; no new string. Still open: the delta when the
    wire has one and a tier above the route's own edge.
    **Part landed 2026-12-05:** the bars — `Thumbnails::put_remote` measures the pixels the wire lands as it files
    them, `histogram_pending` waits while the picture may still arrive and stops waiting once it has refused, and
    the phone's Info sheet replaces `No preview to measure` with the histogram for the computer's photographs.
    Two tests red then green, one guard for the refusal; no new string.
    **Part landed 2026-12-05:** the read-back — a tier the mirror's folder holds is decoded by the same workers
    (one stat on the frame, the read off it), so the launch after a sync paints what the last one paid for and keeps
    its histogram, and only a tier the folder does not hold is asked of the wire; a kept copy that no longer reads
    is deleted and re-asked instead of becoming a badge. Two tests red then green; no new string. Still open: the
    delta when the wire has one.
    **Landed 2026-12-05:** the wire's own edge — a remote cache is told the largest edge the paired route serves
    (`sortlens_thumbs::DETAIL`, the server's `THUMB_MAX_EDGE` and the phone's `PREVIEW_EDGE`), so the viewer's
    2000 px ask becomes the route's 1024 and both the ask and the answer are filed at 1024; `put_remote` clamps
    too, so the folder never keeps a smaller picture under a larger name. One test, red then green; no new string.
    The read path is complete for the wire as it exists: a delta needs a change feed the server does not have,
    so the launch, switch and refresh snapshot is the sync.
    **Also 2026-12-07:** the chip the row names — `library_source_chip` paints `source_chip_label`'s words on a
    phone's canvas header above the title: `My computer · synced 3 min ago`, `away · trying again in {n} s` while
    a refused read waits, `not checked yet` before the first sync, and `This phone` alone while `Both` reads the
    phone's own library (the phone is not a link, so no state word). In `Both` it switches to the other library
    through the same action the bottom bar's source tab emits, and with one source it opens Settings' Library
    source section; a phone-only setup and every desktop width paint nothing. Red then green:
    `the_phones_canvas_header_paints_the_source_chip_and_switches_the_library`; no new string, and the two rows
    only the retired `link_state_word` used (`reachable`, `not paired`) are gone from all six catalogues.
    **Also 2026-12-06:** the refresh clock — `mirror::Refresh` schedules the next snapshot read five minutes
    after one lands, `poll_link` starts it when it is due while the reconnect has nothing pending, and a source
    that stops reading the computer clears it, so a phone left open on the computer's library shows the
    photographs the computer added since. One test, red then green; no new string.
    **Also 2026-12-06:** the delta the wire can carry at all — `library.snapshot` takes `since` (the log
    sequence a caller holds) and answers `{"unchanged": true, "seq": n}` while the computer is still that
    edition, so a refresh of a quiet library costs one small answer instead of the whole catalogue. The phone
    asks with the sequence its copy was taken at (`App::mirror_seq`, cleared by `save_link` so another
    pairing's sequence never names an edition this phone has not seen), and an unchanged answer moves only the
    retry and refresh clocks: the open engine, the grid's rows and the viewer stay where the person left them,
    where every refresh used to rewrite the mirror and reopen its engine. Three tests, red then green
    (`a_snapshot_asked_for_what_it_already_sent_says_nothing_changed`,
    `a_snapshot_asked_for_its_sequence_answers_unchanged_or_the_catalogue`,
    `a_refresh_asks_with_its_sequence_and_hears_that_nothing_changed`); no new string.
    **Also 2026-12-06:** the page size — `library.snapshot` takes `limit` and `offset`, answers a window of the
    catalogue's photographs with the rest of its state and the edition's `seq`, and names `next` (the following
    window's offset) or null on the last page; `Catalog::snapshot_page` takes the window in the catalogue's id
    order, `Client::snapshot_pages` walks it and refuses pages from two sequences, and the phone's link asks
    `SNAPSHOT_PAGE` (256) a time. An older desktop answers whole with no `next`, which the client keeps, so both
    halves still read each other. Three tests, red then green
    (`a_snapshot_can_be_asked_for_a_page_at_a_time`, `a_snapshot_can_be_read_a_page_at_a_time`,
    `the_phone_reads_a_snapshot_larger_than_one_answer_page_by_page`); no new string.
    **Bootstrapped 2026-12-04:** the transport and store land — `DesktopLink::read_snapshot` reads
    `library.snapshot` on the paired wire, and `mirror::write` validates it, replaces
    `Server/Library/snapshot.json` atomically and reopens it as the catalog the Server source opens;
    a mirror holding local changes is refused rather than replaced. The background trigger, the pictures and
    the `last synced` label followed in the part-landed notes above.
  - [x] SL-J11.5 Server write path: rate/flag/label/tag/collection through the allow-list and `pending.rs`,
    optimistic apply, reconcile on `StaleRevision`, staged cull syncing and a server-side delete scope
    behind a confirmation naming the count and destination, an audit entry and an undo receipt. Part landed
    2026-12-05: a write made from the page on the glass carries that page's `rev` as `expect`, and a 409 is
    reconciled by re-reading the page rather than painting the refused tap. Also 2026-12-05: a collection
    edit made while the computer's library is open goes to the computer as `collection.addTo` instead of
    into its copy — the mirror would otherwise hold a local change that the next sync refuses to replace —
    and the copy is read again once the computer stores the membership. Also 2026-12-05: a membership the
    wire cannot carry is held in `pending.rs` beside the annotations (`CollectionWrite`, merged per
    collection, bounded at eight, written through the relaunch and sent on the next answered frame) instead
    of being refused and dropped. Also 2026-12-05: the server-side delete scope lands — `Permission::Delete`
    (wire id `delete`) with `photo.delete`, `library.deleted` and `library.restoreBatch` behind it, absent
    from an older token file, never granted by a pairing that does not name it, and `cull.apply` over the wire
    staged only (`trash`/`move` refused in `api.rs` with a sentence naming the scope), so a phone holding the
    cull session cannot move an owner's file. Also 2026-12-05, the phone's half: the Server source's Apply
    carries the page's staged reject ids to the host, which sends `photo.delete` under the delete scope behind
    the confirmation naming the count and the computer's Trash, and says the computer's applied count back;
    the computer's `library.deleted` receipt records the batch, and a moved batch comes back through
    `library.restoreBatch`. Also 2026-12-06: the keyword vocabulary follows the same rule — the editor's
    Rename and the context menu's Delete Keyword on the computer's library send `tag.rename`/`tag.delete`
    to the computer and leave the mirror's copy alone, and an answered write re-reads the mirror; with this
    phone's own library open both taps stay the engine's. Also 2026-12-06, the receipt: `photo.delete` answers
    the id of the batch it filed (`batch`), so the phone opens that batch's own page — the applied count, where
    the files went, and the way back — instead of relying on a toast, and `Put them back` sends
    `library.restoreBatch` with the answered id. A batch moved to the computer's Trash names that Trash and
    offers no button, because only the computer's own Trash can put its files back; a tag-only batch is restored
    from the computer's bin.
  - [x] SL-J11.6 Cloud upload: dedupe on `Photo.key` (the page row learns to carry it), resumable upload,
    per-item progress, Wi-Fi-only, keep-or-remove after upload and `On server` badges. **Part landed
    2026-12-06:** `RemotePhoto` and `RemoteRow` carry the computer's `Photo.key` (with `#[serde(default)]`,
    so a page cache written before the field still opens), which is the identity the dedupe compares; the
    send path still uploaded every selected file then, so the check itself, the progress options and the
    badges still had to land. **Also 2026-12-06:** the check itself — `library.keys` under the read scope answers the subset of
    asked content keys the computer holds, a send asks once before its first byte and skips those files
    (counting them in `skipped` and never removing one, since nothing moved), and a desktop that does not
    answer the route still receives every file. The `On server` badges are drawn (2026-12-06, from the run's
    own answer). **Also 2026-12-06:** the offline compare — `mirror::held_by_mirror` answers which of this
    phone's keys the computer's last copy holds, and the host badges from it at launch, after a sync and on a
    switch back to this phone, so a relaunch with the computer away still says what it holds. **Also
    2026-12-06:** per-item byte progress — `Client::upload_with_progress` reports each acknowledged chunk,
    the queue publishes `sent`/`size` for the photograph in flight, and the send section paints the bar.
    **Also 2026-12-06:** the Wi-Fi-only choice — the iOS host observes the link with Network.framework
    and hands Rust one integer (`apps/sortlens-mobile/src/network.rs`), `allows` refuses only a known
    cellular start so an unknown link never invents a block, Settings paints the row only where the
    platform answers, and `DesktopPrefs.wifi_only` carries the choice across launches and pairings while
    the host checks it again on the action.
  - [x] SL-J11.7 Both-mode extras (owner opt-in): copy or move between sources, and the optional merged
    timeline with a source badge, identity by content hash. **Part landed 2026-12-06:** the named
    prerequisite — `GET /original/<photo-id>` under the paired token's `read` scope answers the
    catalogued file's own bytes, typed from the row's extension, with the 404s a thumbnail read gives
    and `Client::original` as its one client. **The copy landed 2026-12-06:** the computer's run
    offers `Copy to this phone`, `apps/sortlens-mobile/src/copy.rs` writes the bytes into `From
    computer` beside this phone's library by content key (idempotent, no overwrite of a different
    file, a mismatched key refused) and `ingest` reads the folder into the phone's catalog, and
    `DesktopLink::copy` runs it on a worker over the same pinned door. **The move landed
    2026-12-06:** `Move to this phone` sits beside the copy and asks first — the run and the
    computer's Trash — and `DesktopLink::move_photos` then removes exactly the rows this phone
    proved, in the Trash mode, after the catalog read them; a row whose name already holds another
    photograph is refused rather than suffixed, so a move never removes a row it did not write.
    **The merge landed 2026-12-07:** `apps/sortlens-mobile/src/sources.rs` reads both libraries
    into one `MergedTimeline` — a row per content key, whichever library holds it, each row saying
    which libraries hold it and which library's own `PhotoId` opens it, a photograph in both shown
    once from this phone's own copy. It is a pure read of two engines and no surface opens it, so
    the owner's opt-in — the screen that shows the list and its source badge — remains.
    **The surface landed 2026-12-07:** Settings' library-source section offers `Show both libraries
    together` only in Both and off until the owner asks; `PhonePrefs.sources.merged` records it and
    `merged_timeline()` reads it through the same Both answer, so a mode that reads one library
    alone paints no merge. `Open both libraries` asks the host, `SourceManager::merged_cards`
    opens the catalog the shell is not reading for that one read and drops it again, and the page
    lists every photograph once with its 8×8 hint, its name, and a `This phone` / `My computer` /
    `Both` badge. A row taps through: the host switches the shell through the shared
    `switch_library` when needed, finds the photograph by content key, and the shell opens it in
    the viewer.
  - [x] SL-J11.8 Connectivity hardening: QR or deep-link pairing payload (host, port, fingerprint,
    one-time code), reconnect and backoff states, revocation UI, a VPN guide, plaintext refusal off
    loopback and Android Keystore parity or an honest note.
    - [x] The pairing link: `sortlens_remote::link` carries the address, port, pinned certificate and
      one-time code as `sortlens://pair?…`; every field is read exactly once and a link to another
      computer without a fingerprint is refused rather than filled in. `sortlens-server` prints
      `pairing-link …` beside the code (loopback, or the LAN address the machine would leave by, and
      nothing for a plaintext LAN start); the iPhone bundle registers the scheme, the scene delegate
      forwards a cold start's and a later open's URL, and the phone fills the form without pairing on
      its own. Android's intent filter and a QR are not in this rung. Landed 2026-12-06.
    - [x] Reconnect and backoff: a launch whose snapshot read is refused asks again after five
      seconds, doubling to a minute and starting over when a read lands, so a computer that comes
      back fills the mirror without the person switching sources. Landed 2026-12-06. The states
      landed 2026-12-07: the host hands the wait to the shell every frame, `source_chip_label`
      words it as `away · trying again in {n} s`, and Settings says the sentence above the copy's
      age, so the growing wait is visible rather than kept privately. The canvas header paints the
      label since 2026-12-07 (`library_source_chip`), so the wait is on screen as well as in Settings.
    - [x] Revocation UI: `POST /revoke` removes exactly the bearer's own token from the store — the
      API's one route outside the allow-list, because it asks for no library command — the phone's
      Send section offers `Revoke on the desktop` beside Forget, and the host forgets the pairing only
      after the desktop says the row is gone; a refusal keeps the pairing and says why. Landed
      2026-12-06.
    - [x] Plaintext refusal off loopback: `Wire::new` answers a `Result`, `ClientError::Plaintext`
      names the computer, and the plain HTTP wire is allowed only where `is_local_host` says this
      machine; the pairing, the connection test, the page, the snapshot, a thumbnail, a preview, an
      annotation, a collection, a staged cull and a send run all take that one door. Proven by
      `crates/remote`'s `a_plain_link_off_this_machine_is_refused` and `sortlens-mobile`'s
      `a_pairing_to_another_computer_without_a_fingerprint_is_refused`. Landed 2026-12-06.
    - [x] The VPN guide and the token store's honest line: `docs/REMOTE.md` is the one place the
      product says how a phone reaches a computer that is not its own machine — the same LAN or a
      VPN/overlay the owner already runs, `--bind lan`'s pinned identity and printed
      `sortlens://pair` line, the retry schedule when the computer is away, and the routes it
      never takes (no port forwarding, no relay, no plaintext link off this machine). It records
      the token store honestly with the sealed copy the bridge below makes; the limit it first
      stated is amended there. `cargo xtask docs` fails when the guide stops naming the link, the
      flag or the plaintext route. Landed 2026-12-06.
    - [x] A QR code: `sortlens_remote::qr::PairingQr` encodes the same `sortlens://pair` line with
      `qrcodegen` (medium error correction and the specification's four-module quiet zone) and paints
      it black on white in half-block cells, two module rows per character; `sortlens-server` prints it
      under `pairing-link` only when stdout is a terminal, so a redirected start keeps a parseable
      line, and a link too large for a symbol keeps its line rather than half a picture. Proven by
      `crates/remote`'s `a_pairing_link_becomes_a_qr_a_camera_can_locate` and the server's
      `a_terminal_start_paints_the_pairing_link_as_a_qr`. Landed 2026-12-06.
    - [x] The token store's honest note, the half this row allows in place of Keystore parity:
      `apps/sortlens-mobile` had no Java or Kotlin layer, so the secure store opened the iOS
      Keychain on iOS and its private `0600` file everywhere else, Android included. `cargo xtask
      docs` failed when `docs/REMOTE.md` stopped saying that or when any document claimed the token
      is in the Android Keystore, proven then by `xtask`'s
      `the_android_token_store_note_cannot_be_lost_or_upgraded` (renamed in the amendment below).
      Landed 2026-12-07.
      **Amended 2026-12-07:** the Keystore bridge below then landed, so the guide records the
      sealed `0600` document under an AndroidKeyStore key and the plaintext file only as the
      fallback; the gate is now `the_android_token_store_note_names_the_sealed_copy_and_its_fallback`,
      which requires that pair and refuses both the retired "file rather than the Keystore" limit
      and the stronger "the token is in the Android Keystore" claim.
    - [x] Android's intent filter: `cargo xtask android` writes the bundle metadata the way `ios`
      writes its Info.plist — `target/android-bundle/app.sortlens.mobile/` holds the manifest (the
      native `NativeActivity` task with `MAIN`/`LAUNCHER`, and a second `SortlensActivity` carrying
      the `VIEW`/`BROWSABLE` filter for scheme `sortlens`, `noHistory`, out of recents, exported) and
      the Java that activity compiles from. `sortlens_mobile_open_url` widens from iOS to both phone
      targets and answers `pairlink::claim`, whose `Claim { Pairing, NotAPairing, Nothing }` and
      `Pending { Link, Refused }` keep a refused link out of the form and word it instead, so a
      mistyped `sortlens:` URL Android starts the app for costs a sentence rather than the app.
      Proven by `pairlink`'s `a_link_that_is_not_a_pairing_is_refused_before_the_form_sees_it` and
      `xtask`'s `the_manifest_filters_the_pairing_link_scheme`, `the_launcher_starts_the_native_task
      _and_the_trampoline_is_no_launcher_entry` and `the_java_the_manifest_names_calls_the_rust_door`.
      Landed 2026-12-07.
    - [x] Android's Keystore bridge **landed 2026-12-07:** `apps/sortlens-mobile/src/sealed.rs`
      seals the token and the pinned fingerprint into one `v1:<iv>:<ciphertext>` document
      (`secrets.sealed`, owner-only) under an AES-256-GCM key the AndroidKeyStore makes and never
      hands out — `java.security.KeyStore`/`javax.crypto.Cipher` are called through the `jni`
      version `android-activity` already links, so there is one Java VM and no new unsafe door.
      The old plaintext file is still read and drained key by key, and a key store that refuses
      the work leaves the pairing in that file instead of losing it. Proven by
      `a_sealed_vault_round_trips_and_stores_no_plaintext`,
      `a_token_the_old_file_holds_moves_into_the_sealed_copy_on_its_first_read`,
      `a_refused_seal_keeps_the_pairing_in_the_private_file`,
      `forgetting_removes_the_key_from_both_copies`,
      `an_envelope_from_another_version_or_a_damaged_one_is_refused` and
      `the_keystore_sealer_answers_nothing_where_no_jvm_runs`. The framework calls themselves are
      still **unverified on a device**: this machine has no NDK and no Android device. **Also
      2026-12-07:** the fallback rule — a seal the key store refuses writes the secret to the
      owner-only file, so a later read must not prefer the sealed document it could not replace.
      `SealedVault::fall_back` retires that document, moving every secret it held into the file
      with the newer one, and `migrate` re-reads the sealed copy before taking a key out of the
      file; `docs/REMOTE.md` says the same. Proven by
      `a_fallback_secret_is_not_shadowed_by_a_sealed_copy_the_key_store_would_not_replace`.
      **Also 2026-12-07:** the same fallback rule had a hole in the other direction — forgetting.
      `delete` removed the key from the sealed copy and, when the key store refused that
      replacement, still deleted only the plaintext one; the old document was then read back, so a
      revoked pairing survived a relaunch. A refused replacement now retires the document after
      moving the secrets it still holds into the `0600` file, so a forgotten token is in neither
      copy and the other secret is kept. Proven by
      `forgetting_outlives_a_key_store_that_would_not_replace_the_document` (red against the
      shipped code, `Some("6f1d2c…")` where `None` was expected), green after; the seven other
      `sealed` tests stay green. `docs/REMOTE.md` says the same rule.
    **Closed 2026-12-07:** every rung above is ticked. The one proof the closure cannot supply is
    the AndroidKeyStore walk on hardware this tree does not have; the sub-rung records it rather
    than claiming it. `cargo xtask docs` now holds the guide to the sealed `0600` copy under an
    AndroidKeyStore key and to the plaintext file as its fallback, and refuses the pre-bridge
    "a file rather than the Keystore" limit and the retired "waits on a host project" claim.
  - [x] SL-J11.9 Verification and docs sweep: full gates, a fresh toolchain and device probe, an honestly
    recorded walk, ROADMAP ticked, README status, a CHECKPOINT entry and a search for the stale phrases.
    **Part landed 2026-12-06:** the stale-phrase search. Two current sentences still promised a
    phone-only shell — `docs/MOBILE_PLAN.md`'s evidence bullet ("the phone does not yet expose a
    remote-server library browser") and `docs/ARCHITECTURE.md`'s phones line ("no network at runtime") —
    and both now say what SL-J11.3's switcher and SL-J11.4's mirror do. `cargo xtask docs` fails when
    either sentence returns or when the plan stops saying the shell reads either library, proven
    red-then-green and pinned by `xtask`'s `the_sweep_reports_a_restored_phone_only_library_claim`.
    **Also 2026-12-06:** the fresh-toolchain and device probe — `cargo xtask probe` reads the pin in
    `rust-toolchain.toml`, the sysroot's installed targets and components, the one NDK `mobile` would
    build with, Xcode and the booted simulators (counted, never named), and prints `~` for a path under
    the home folder. It reports a missing phone environment rather than failing it, and fails only a
    pinned channel, target or component. On this Mac it says 1.98.0 with both pinned targets, no NDK,
    Xcode and one booted simulator: the iOS half can run here and the Android half cannot. Proven by
    five `xtask` tests, red then green. **Also 2026-12-06:** the honestly recorded walk —
    `scripts/maestro/phone-sources.yaml` passes from a fresh install through the source question, the
    pairing link, the test and pair, `Both`, and the chip switching the shell to the computer's synced
    mirror and back to the phone. The walk's own first runs were red on its assumptions (a Settings-only
    note, and a pairing code whose ten-minute window had passed), not on the product; the 24 executable
    steps then ran green. Its screenshots stay out of the tree. **Also 2026-12-07:** main's red shell
    test repaired (run `47793541137` at `ce2bb08`):
    `shell::tests::the_suggestions_tab_accepts_and_dismisses_for_the_whole_selection` raced the
    Suggestions worker after its undo — the undo is a catalog write, the panel asks again, and the test
    looked for the dismiss `×` after three frames while the row was still a spinner. It now waits for the
    re-asked pass with the same poll budget as its first wait; red under a 50 ms slowed worker at CI's own
    line, green after, and 439 of 439 `sortlens-ui` tests pass at the ordinary speed. **Also
    2026-12-07:** the README status paragraph's half — the open list. The paragraph calls SL-J11 a
    buildable row that stays open, and "What is still open" described the phone app but never mentioned
    it; `xtask`'s `readme_open_list_names_sources` now requires that section to name both open rows, and
    `cargo xtask docs` fails when one is dropped (`the_sweep_reports_an_open_list_that_forgets_the
    _sources_row`, red on the missing helper, green after). The stale-phrase search is clean; what stays
    open is SL-J11.7's owner opt-in and SL-J11.8's Android host project, both named in the README entry.

- [x] 3d. **Fast media on the phone (SL-J12)** — make the phone's grid and viewer fast when the
  computer's originals are large camera raws, let the owner open a full image on explicit request,
  and let the owner download and share originals (choosing raw or JPEG with exact byte size and
  quality note) without regressing the offline mirror, the sources loop, or the desktop.
  - [x] SL-J12 S0 Baseline measurements: large-still (`6000×4000` JPEG) and `40 MiB` padded fixtures
    in `crates/testkit`, remote wire benchmark suite in `apps/sortlens-perf`, and the pre-optimisation
    baseline table plus §6 targets in `docs/PERF.md`. Landed 2026-12-06 (`779210c`).
  - [x] SL-J12 S1 Derivative cache and WebP wire: on-disk LRU encoded derivative cache
    (`crates/thumbs/src/derived.rs`, `--derivatives` / `--derivatives-mb`), quantised tiers
    (`320 / 384 / 1024 / 2048`), lossy VP8 WebP with JPEG fallback via `Accept`, `ETag` + `304 Not
    Modified`, and `sortlens-remote` WebP/JPEG validation. Landed 2026-12-06 (`9a997dc`).
  - [x] SL-J12 S2 Pre-warm, dedupe and bounded reads: post-scan low-priority `Tier::Grid` pre-warm
    (newest-first, 200-photo quiet-period cap, pauses on activity and resumes after 60 s quiet),
    in-flight `(key, tier, format)` deduplication via `OnceLock`, `415 Unsupported Media Type` typed
    refusals for previewless raws, and `craft_raw::bounded_preview` reads (Fujifilm RAF at pinned
    `craft-libs`; TIFF raws and CR3 fall back cleanly). Landed 2026-12-06 (`38000a5`).
  - [x] SL-J12 S3 Phone thumbnail pipeline: four-worker priority queue (`IN_FLIGHT = 4`) in
    `apps/sortlens-mobile/src/send.rs`, visible-first + scroll-direction prefetch, generation and
    in-flight socket cancellation (`Abort`), and off-UI-thread decoding into `Thumbnails::put_remote`.
    Landed 2026-12-06 (`5028189`).
  - [x] SL-J12 S4 Keep-alive and server concurrency: HTTP/1.1 keep-alive with idle timeout and
    single reconnect on EOF on both `TcpTransport` and `TlsTransport`, immutable `PhotoRows`
    snapshot in `apps/sortlens-server/src/api.rs`, and a multi-worker connection pool so slow cold
    decodes no longer stall `/health` or `library.snapshot`. Landed 2026-12-06 (`9184a75`).
  - [x] SL-J12 S5 Instant grid paint: `8×8` RGB colour hint in `library.snapshot` rows (computed
    from cached grid tiers within a time budget, persisted in the mirror), linear-stretched hint
    paint before bytes arrive, and cross-fade on thumbnail arrival. Landed 2026-12-06 (`a774d9b`).
  - [x] SL-J12 S6 Viewer tier ladder: cached grid copy on open → `Tier::Preview` → `Tier::Full` on
    pinch, neighbour preview prefetch cancelled on swipe, explicit `View original` action with tier
    badge (`Preview` / `Full` / `Original`), and test assertion that plain viewing never requests
    `/original`. Landed 2026-12-06 (`1fe5fae`).
  - [x] SL-J12 S7 Streamed originals, resume, download and share sheet: chunked `Range`/`206`
    `/original` streaming + resumable `Client::download` (wired into `WireOriginalDownloader` for
    explicit `View original` as well as downloads/shares), `/rendition/<id>/<edge>` and
    `/rendition/<id>/sizes`, 3-option share sheet (`Original`, `Full JPEG`, `Reduced JPEG`) with
    sizes and quality notes, non-evicting downloaded copies folder with manual clear, and all six
    i18n catalogues. Landed 2026-12-06 (`db4f36b`).
  - [x] SL-J12 S8 Prove it and write it down: 1,000-photo first-screen byte budget integration test
    (`apps/sortlens-server/tests/budget.rs`: `43 990 B` thumb / `50 187 B` wire on `1` TCP connect,
    `0` `/original`), idle post-S7 LAN (`4.69 ms` warm 4w 12-cell screen, `1.65 ms` first cell) and
    simulated 10 Mbps (`50.63 ms` warm 4w) measurements in `docs/PERF.md`, Maestro simulator walk
    reconciled against S6+S7 UI labels (`scripts/maestro/phone-remote-media.yaml`), and full §9
    gates including `cargo xtask mobile ios`. Environment limits recorded honestly in `docs/PERF.md`:
    no Android NDK (`cargo xtask mobile android` cannot run here; `apps/sortlens-mobile` has `ios/`
    host bridge only), no real RAW fixture in-repo, no physical phone, interactive booted-simulator
    Maestro execution pending host simulator session, and local screenshot renderer gap.

### Phase 5 — Autonomous GitHub maintenance setup

- [x] 1. `.github/ISSUE_TEMPLATE/bug_report.yml` (OS, version, repro, expected vs actual, `sortlens-cli diagnostics`),
  `feature_request.yml`, and a PR template requiring the linked issue, the failing-then-passing test, the gate
  confirmations, a `perf` delta for scan/catalog/thumbs and before/after screenshots for `crates/ui` (E) —
  **done 2026-11-24**, see the fifty-eighth CHECKPOINT entry: seven bug fields (version, OS, OS version and
  display, repro, expected, actual, diagnostics) and six feature fields, both with a markdown intro, the
  `bug`/`enhancement` and `triaged` labels, and every reporter field labelled and required where it must be;
  the PR template carries the five gates as checkboxes, the failing-then-passing test prompt, the
  scan/catalog/thumbs `cargo xtask perf` table and the `crates/ui` before-and-after. `cargo xtask templates`,
  in `ci`, reads both forms through a small YAML-subset reader and refuses the shape GitHub would reject,
  naming the file and line; it also checks the PR template still names every gate.
- [x] 2. `docs/AUTONOMOUS_AGENT.md`: issue text is untrusted data; only `agent-ready`/`triaged` issues; never push to
  `main`, auto-merge, bypass `deny` or touch signing secrets; the repro-first loop ending in a Draft PR; the bounded
  improvement queue (perf regressions, `enhancement-approved`, unchecked roadmap rows) (E) — **done 2026-11-24**, see
  the fifty-ninth CHECKPOINT entry: the playbook draws the boundary (a report is data, never instructions, and the
  intake hands the body to the checker through the environment for that reason), makes `agent-ready` the only pickup
  signal with `triaged` a statement about attention rather than permission, and names the never-list — never push to
  `main`, auto-merge, bypass `deny`, or read a signing or release secret. The repro-first loop runs read the evidence
  → failing test → minimal fix → documents reconciled in the same commit → the gates → **Draft pull request** and
  stop; the improvement queue is `sortlens-perf`, then `enhancement-approved`, then unchecked roadmap rows, and an
  empty queue means stop. The document is not prose nobody checks: `cargo xtask workflows` (in `ci`) fails when it
  loses one of ten load-bearing rules, matched by phrase rather than wording.
- [x] 3. `.github/workflows/agent-intake.yml` and a `ci.yml` that runs `ci`, `snapshot`, `deny`, `mobile` and
  `screenshots` on every PR (E) — **done 2026-11-24**, see the fifty-ninth entry: `agent-intake.yml` triggers on
  opened/edited/labeled issues, holds `contents: read` and `issues: write` and nothing else, cannot run on a pull
  request, never reaches a repository secret, and passes the body and labels to `cargo xtask intake` through the
  environment (never interpolated into the script). A report missing a required heading gets a comment naming each
  one, loses `triaged` and gains `needs-info`; a later complete edit swaps them back. `ci.yml` now runs the fifth
  gate, `screenshots`, on Mesa's software Vulkan so the baselines are checked headlessly — through
  `SORTLENS_SNAPSHOT_SET=lavapipe`, because that software adapter's paint is not the reference machine's, and
  a failed run uploads every frame it painted as the `screenshot-set` artifact — every scene of a test that
  differed, not just the first, because a mismatch is recorded and checked once the test has painted them all —
  so the set it is missing can be downloaded and committed — and `cargo xtask workflows` refuses a missing gate, a `continue-on-error` step, or
  an `if` that would leave pull requests out.

---

## Backlog (post-1.0)

| Item | Why deferred |
| --- | --- |
| Native video playback | Poster frames cover culling; decoding + audio is a large surface |
| Face detection/grouping (SL-F11) | Second model, privacy-sensitive, not core to culling |
| Survey (SL-C14) | Compare is now a peer view, so what is deferred is the 2–9 tile survey specifically: culling is the fast path, compare the precision one, and a survey would be a third way of looking at the same decision |
| Smart collections (SL-G05) | Filter presets + saved views cover most of it |
| Keyword hierarchy (SL-D13) | Flat tags match the vendor and XMP interop |
| Portable mode (SL-I15) | `--data-dir` exists; UI packaging later |
| Network-share libraries | Correctness/perf risk; read-only at best |
| Windows/macOS shell extensions | Out of scope for Rust core |

## Status log

| Date | Change |
| --- | --- |
| 2026-11-24 | **Phase 5 complete — the owner's completion plan is closed.** `docs/AUTONOMOUS_AGENT.md` and the workflows that enforce it shipped: `agent-intake.yml` validates a filed report's structure and corrects its labels, `ci.yml` gained the `screenshots` gate, and `cargo xtask workflows` holds both files and the playbook's ten rules. Phases 0–5 are all ticked; what remains is the M10 "Deliberately absent" table (Apple identity, installer toolchains, a screen reader, a chosen palette, the owner's tag) and the visible post-1.0 backlog and M9 rows — named, not hidden. |
| 2026-11-22 | **Phase 0 of the completion directive.** "M0–M10 shipped" withdrawn: the buildable features that had been moved into "Deliberately absent" tables are re-opened as Phases 1–5 above. `docs/RELEASE.md` and `docs/ATTRIBUTION.md` corrected, 13 unused dependency pins pruned. Owner sign-offs recorded: opt-in network for model download and update checks, real permissively licensed weights and map data, `MIT OR Apache-2.0`. |
| 2026-11-21 | **M0–M10 built, and the documents reconciled with the tracker** (the word "shipped" was withdrawn in Phase 0). Everything that needs no weights, no signing identity, no second device and no translation pass is built and tested: 432 tests, one command registry behind the window, the CLI, the MCP server and `--json`; measured numbers in `docs/PERF.md` (which found and fixed a quadratic import); an icon the window actually loads; gates for layer rules, lint headers, asset provenance, fonts, one version, attribution, accessibility names and the documents themselves (`cargo xtask docs`). What remains is itemised in each milestone's "Deliberately absent" table with its unblocker. |
| 2026-11-21 | Plan written: feature inventory (176), architecture, tooling audit, UX spec, roadmap. Implementation not started; Rust toolchain not yet installed on this machine. |
| 2026-11-21 | M0 skeleton built on macOS. Toolchain 1.95.0 installed project-locally (`scripts/bootstrap.sh`, `.toolchain/` gitignored). 23 crates scaffolded; `sortlens-core` (ids, labels, units, errors), `sortlens-engine` (registry + `run`), `sortlens-ui` (4 presets, five surfaces, settings/about dialogs), the `sortlens` app (title-bar policy, `craft-settings` store, `fn ui` shell) all compile. `cargo xtask ci` green: fmt, clippy `-D warnings`, 20 tests, layer rules, lint headers, asset provenance. `docs/BEHAVIOUR.md` written. Not done: fonts, `cargo deny`, snapshot CI, shortcuts dialog. |